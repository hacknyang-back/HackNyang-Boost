mod inventory;

use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, Ordering},
};
static SERIAL: Mutex<()> = Mutex::new(());
thread_local! {
 static REQUEST:std::cell::RefCell<Option<(Arc<AtomicBool>,std::time::Instant)>>=const {std::cell::RefCell::new(None)};
}
fn cancelled() -> bool {
    REQUEST.with(|r| {
        r.borrow().as_ref().is_some_and(|(c, until)| {
            c.load(Ordering::Acquire) || std::time::Instant::now() >= *until
        })
    })
}
pub struct Request {
    pub rx: std::sync::mpsc::Receiver<Info>,
    pub preview: std::sync::mpsc::Receiver<String>,
    cancel: Arc<AtomicBool>,
    until: std::time::Instant,
}
impl Drop for Request {
    fn drop(&mut self) {
        self.cancel.store(true, Ordering::Release);
    }
}
impl Request {
    pub fn expired(&self) -> bool {
        std::time::Instant::now() >= self.until
    }
    pub fn start() -> Self {
        let (tx, rx) = std::sync::mpsc::sync_channel(1);
        let (early, preview) = std::sync::mpsc::sync_channel(1);
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = cancel.clone();
        let until = std::time::Instant::now() + std::time::Duration::from_secs(40);
        let _ = std::thread::Builder::new()
            .name("상세 조회".into())
            .spawn(move || {
                REQUEST.with(|v| v.replace(Some((flag, until))));
                let _guard = loop {
                    if cancelled() {
                        return;
                    }
                    if let Ok(g) = SERIAL.try_lock() {
                        break g;
                    }
                    std::thread::sleep(std::time::Duration::from_millis(80))
                };
                if cancelled() {
                    return;
                }
                let result = inventory(true, Some(early));
                if !cancelled() {
                    let _ = tx.send(result);
                }
            });
        Self {
            rx,
            preview,
            cancel,
            until,
        }
    }
}

mod vm;
mod wmi;
use std::{
    io::Read,
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

pub fn known(id: &windows_sys::core::GUID) -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    unsafe {
        let mut p = std::ptr::null_mut();
        if windows_sys::Win32::UI::Shell::SHGetKnownFolderPath(id, 0, std::ptr::null_mut(), &mut p)
            != 0
        {
            return None;
        }
        let mut len = 0;
        while *p.add(len) != 0 {
            len += 1;
        }
        let path = std::ffi::OsString::from_wide(std::slice::from_raw_parts(p, len));
        windows_sys::Win32::System::Com::CoTaskMemFree(p.cast());
        Some(path.into())
    }
}
// The job has one local non-inheritable handle. A closed UI cannot leave an attached query running.
fn query_job() -> Option<std::os::windows::io::OwnedHandle> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
    use windows_sys::Win32::System::JobObjects::*;
    let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
    if raw.is_null() {
        return None;
    }
    let job = unsafe { OwnedHandle::from_raw_handle(raw) };
    let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
    limits.BasicLimitInformation.LimitFlags = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE;
    let ok = unsafe {
        SetInformationJobObject(
            job.as_raw_handle(),
            JobObjectExtendedLimitInformation,
            (&raw const limits).cast(),
            size_of_val(&limits) as u32,
        )
    };
    (ok != 0).then_some(job)
}
fn attach(job: &std::os::windows::io::OwnedHandle, child: &mut std::process::Child) -> bool {
    use std::os::windows::io::AsRawHandle;
    if unsafe {
        windows_sys::Win32::System::JobObjects::AssignProcessToJobObject(
            job.as_raw_handle(),
            child.as_raw_handle(),
        )
    } != 0
    {
        return true;
    }
    if let Ok(Some(_)) = child.try_wait() {
        return true;
    }
    let _ = child.kill();
    let _ = child.wait();
    false
}
#[cfg(test)]
#[test]
fn b19_owned_child() {
    if std::env::var_os("BOOST_SYNTHETIC_WAIT").is_some() {
        println!("ready-for-job-close");
        std::io::Write::flush(&mut std::io::stdout()).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(12));
        println!("finished-normally");
        return;
    }
    let job = query_job().unwrap();
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "host::b19_owned_child", "--nocapture"])
        .env("BOOST_SYNTHETIC_WAIT", "1")
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    assert!(attach(&job, &mut child));
    use std::io::BufRead;
    let mut pipe = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut log = String::new();
    while !log.contains("ready-for-job-close") {
        assert_ne!(pipe.read_line(&mut log).unwrap(), 0);
    }
    assert!(child.try_wait().unwrap().is_none());
    // Windows can return exit status zero for job closure. Verify the process handle and markers.
    let start = std::time::Instant::now();
    drop(job);
    child.wait().unwrap();
    assert!(start.elapsed().as_secs() < 5);
    pipe.read_to_string(&mut log).unwrap();
    assert!(!log.contains("finished-normally"));
}
fn run(cmd: &mut Command) -> Option<String> {
    use std::time::{Duration, Instant};
    if cancelled() {
        return None;
    }
    let job = query_job()?;
    let mut child = cmd
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        // 조회 명령은 표준 입출력을 모두 지정한다. 별도의 콘솔 호스트는 필요 없다.
        .creation_flags(windows_sys::Win32::System::Threading::DETACHED_PROCESS)
        .spawn()
        .ok()?;
    if !attach(&job, &mut child) {
        return None;
    }
    let mut pipe = child.stdout.take()?.take(1048577);
    let reader = std::thread::Builder::new()
        .spawn(move || {
            let mut bytes = vec![];
            pipe.read_to_end(&mut bytes).ok()?;
            (bytes.len() <= 1048576).then_some(bytes)
        })
        .ok()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().ok()? {
            if !status.success() {
                return None;
            }
            // 자손이 출력 파이프를 물고 있어도 화면 갱신을 무한히 기다리지 않는다.
            while !reader.is_finished() {
                if start.elapsed() >= Duration::from_secs(8) {
                    return None;
                }
                std::thread::sleep(Duration::from_millis(5));
            }
            return String::from_utf8(reader.join().ok()??).ok();
        }
        if cancelled() || start.elapsed() > Duration::from_secs(8) {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
}
fn power() -> String {
    let mut s = String::new();
    if let Ok(scheme) = hacknyang_boost::active_scheme() {
        s.push_str(&format!(
            "T01 현재    {}    {:032x}\n",
            hacknyang_boost::label(scheme),
            scheme
        ));
    } else {
        s.push_str("T01 현재 계획 미확인\n")
    }
    if let Ok(plans) = hacknyang_boost::schemes() {
        for g in plans {
            s.push_str(&format!(
                "  설치된 계획    {}    {g:032x}\n",
                hacknyang_boost::label(g)
            ))
        }
    }
    let mut dir = [0; 1024];
    let n = unsafe { GetSystemDirectoryW(dir.as_mut_ptr(), 1024) } as usize;
    let list = n > 0
        && n < 1024
        && run(Command::new(
            PathBuf::from(String::from_utf16_lossy(&dir[..n])).join("powercfg.exe"),
        )
        .args(["/powerthrottling", "list"]))
        .is_some_and(|v| !v.trim().is_empty());
    s.push_str(if list {
        "T11  예외 목록 응답 있음 · 적용 보류\n"
    } else {
        "T11  예외 목록 확인 불가 · 적용 보류\n"
    });
    s
}
#[derive(Default, Debug)]
pub struct Environment {
    version: Option<String>,
    running: Option<usize>,
    ulm: usize,
    cpl: usize,
    cores: Option<u64>,
    vbs: Option<u64>,
}
impl Environment {
    pub fn summary(&self, run: &crate::model::Run) -> String {
        let missing = "미확인";
        let total = run
            .frames
            .iter()
            .rev()
            .find_map(|f| f.mem.as_ref().ok())
            .map_or(missing.into(), |m| format!("{:.0} MiB", m.total));
        let cores = self.cores.map_or(missing.into(), |n| n.to_string());
        let version = self
            .version
            .as_deref()
            .unwrap_or("설치 정보 없음 또는 미확인");
        let count = self.running.map_or(missing.into(), |n| format!("{n}대"));
        let modes = match self.running {
            None => missing.into(),
            Some(0) => "해당 없음".into(),
            Some(n) => format!(
                "ULM {}대 · CPL0 {}대 · 미확인 {}대",
                self.ulm,
                self.cpl,
                n.saturating_sub(self.ulm + self.cpl)
            ),
        };
        format!(
            "\n환경 · 측정 종료 무렵\n물리 CPU 코어 {cores} · 논리 CPU {} · 전체 RAM(Windows 인식) {total}\nVMware Workstation {version} · 켜진 VM {count}\nMonitor Mode {modes} · VBS {}\n",
            run.logical,
            inventory::vbs(self.vbs)
        )
    }
}
fn environment() -> Environment {
    let mut e = Environment::default();
    vm::read(true, Some(&mut e));
    if let Some(com) = wmi::Com::init() {
        e.cores = com
            .connect(r"ROOT\CIMV2")
            .ok()
            .and_then(|d| d.rows("SELECT NumberOfCores FROM Win32_Processor"))
            .and_then(|rows| {
                rows.iter()
                    .try_fold(0u64, |n, r| n.checked_add(r.num("NumberOfCores")?))
            })
            .filter(|n| *n > 0);
        e.vbs = com
            .connect(r"ROOT\Microsoft\Windows\DeviceGuard")
            .ok()
            .and_then(|d| d.one("Win32_DeviceGuard"))
            .and_then(|r| r.num("VirtualizationBasedSecurityStatus"));
    }
    e
}
// 관리 서비스가 멈춰도 완료된 표본을 보존한다. 지연된 조회는 겹쳐 실행하지 않는다.
pub fn bounded_environment(stop: &std::sync::mpsc::Receiver<()>) -> Environment {
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    };
    static BUSY: AtomicBool = AtomicBool::new(false);
    if BUSY.swap(true, Ordering::AcqRel) {
        return Environment::default();
    }
    struct Guard;
    impl Drop for Guard {
        fn drop(&mut self) {
            BUSY.store(false, Ordering::Release)
        }
    }
    let guard = Guard;
    let cancel = Arc::new(AtomicBool::new(false));
    let flag = cancel.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    let _ = std::thread::Builder::new().spawn(move || {
        let _guard = guard;
        let Ok(_permit) = SERIAL.try_lock() else {
            return;
        };
        REQUEST.with(|v| {
            v.replace(Some((
                flag,
                std::time::Instant::now() + std::time::Duration::from_secs(5),
            )))
        });
        let _ = tx.send(environment());
    });
    for _ in 0..50 {
        match rx.recv_timeout(std::time::Duration::from_millis(100)) {
            Ok(e) => return e,
            Err(mpsc::RecvTimeoutError::Timeout) if stop.try_recv().is_err() => continue,
            _ => break,
        }
    }
    cancel.store(true, Ordering::Release);
    Environment::default()
}
// 요약은 화면에 필요한 수치만 다룬다. 앱 목록은 원래 상세 글에서만 제공한다.
pub struct Overview {
    pub memory: Option<crate::model::Memory>,
    pub cores: String,
    pub version: String,
    pub count: String,
    pub mode: String,
    pub vbs: String,
}
fn overview(hardware: &str, sec: &str, db: &wmi::Db) -> Overview {
    let unknown = || "미확인".to_owned();
    let version = hardware
        .lines()
        .next()
        .and_then(|l| l.strip_prefix("설치 버전  "))
        .map_or_else(unknown, str::to_owned);
    let count = hardware
        .lines()
        .find_map(|l| l.strip_prefix("공식 실행 목록  "))
        .map_or_else(unknown, str::to_owned);
    let ulm = hardware.matches("Monitor Mode  ULM").count();
    let cpl = hardware.matches("Monitor Mode  CPL0").count();
    let mode = match (ulm, cpl) {
        (0, 0) if count == "0대" => "해당 없음".into(),
        (0, 0) => unknown(),
        (0, c) => format!("CPL0 {c}대"),
        (u, 0) => format!("ULM {u}대"),
        (u, c) => format!("ULM {u} · CPL0 {c}"),
    };
    let vbs = sec
        .strip_prefix("VBS  ")
        .and_then(|v| v.split_once("    "))
        .map_or_else(unknown, |s| s.0.to_string());
    let cores = db
        .rows("SELECT NumberOfCores FROM Win32_Processor")
        .and_then(|rows| {
            rows.iter()
                .try_fold(0u64, |n, r| n.checked_add(r.num("NumberOfCores")?))
        })
        .filter(|n| *n > 0)
        .map_or_else(unknown, |n| format!("{n}코어"));
    Overview {
        memory: crate::collect::memory().ok(),
        cores,
        version,
        count,
        mode,
        vbs,
    }
}
pub struct Info {
    pub overview: Option<Overview>,
    pub text: String,
    pub guide: String,
}
fn inventory(with_vm: bool, preview: Option<std::sync::mpsc::SyncSender<String>>) -> Info {
    // VMware 공식 도구가 끝난 후 WMI를 초기화해 두 작업의 메모리 정점이 겹치지 않게 한다.
    let started = crate::collect::utc();
    let mut seen = std::collections::HashMap::new();
    let (intro, apps) = crate::collect::host_processes(&mut seen).unzip();
    let mut text = format!("조회 시작  {started}    ·    별도 시점의 호스트 상태\n");
    if let Some(first) = intro {
        text.push_str(&first);
    }
    let basic = format!(
        "{text}\n■ Windows 메모리  ·  MiB\n{}\n■ 프로세스별 전용 상주 / 전용 커밋 / 전체 상주  ·  MiB\n{}",
        crate::collect::pool_summary(),
        apps.as_deref().unwrap_or("미확인")
    );
    if let Some(tx) = preview {
        let _ = tx.try_send(format!(
            "기본 조회 · 추가 장치와 VM 정보를 확인 중입니다.\n{basic}"
        ));
    }
    let hardware = vm::read(with_vm, None);
    let Some(com) = wmi::Com::init() else {
        return Info {
            overview: None,
            text: format!("로컬 조회 초기화 실패\n{basic}\n{hardware}"),
            guide: String::new(),
        };
    };
    let Ok(db) = com.connect(r"ROOT\CIMV2") else {
        return Info {
            overview: None,
            text: format!("Windows 관리 정보 조회 실패\n{basic}\n{hardware}"),
            guide: String::new(),
        };
    };
    let sec = inventory::security(&com, &db);
    let overview = Some(overview(&hardware, &sec, &db));
    let guide = format!(
        "VMware Workstation    {}\n{sec}\n{}\n\nULM은 Windows의 가상화 기능을 거쳐 VM을 실행하는 방식이에요.\nVBS는 Windows의 가상화 기반 보안 기능입니다.\nULM은 조사할 단서이며, 느려졌다는 증거가 아닙니다.\n같은 작업에서 끊김이 반복되는지 먼저 비교해 보세요. VBS는 그대로 두세요.\n\n업그레이드를 검토한다면\n25H2부터 Hyper-V 사용 여부를 보여 주는 기능이 추가됐습니다.\nWindows 호환성과 변경 사항을 공식 출시 문서에서 확인하세요.\n현재 작업을 마친 뒤 백업과 점검 일정을 따로 잡으세요. 자동 설치는 하지 않습니다.\n\n공식 자료    VMware Workstation & Fusion 26H1\nhttps://blogs.vmware.com/cloud-foundation/2026/05/14/announcing-vmware-workstation-and-fusion-26h1/",
        hardware.lines().next().unwrap_or("미확인"),
        if hardware.contains("Monitor Mode  ULM") {
            "현재 실행 목록에서 ULM을 확인했어요."
        } else {
            "이번 조회에서 ULM은 확인되지 않았습니다."
        }
    );
    for (title, body) in [
        ("Windows 메모리  ·  MiB", inventory::memory(&db)),
        ("가상화와 CPU 스케줄링", Some(sec)),
        ("물리 저장장치와 볼륨  ·  GiB", inventory::storage(&com)),
        (
            "물리 NIC와 VMnet  ·  누적값",
            crate::collect::network_info(),
        ),
        ("전원 계획과 실행 제한", Some(power())),
        ("VMware Workstation", Some(hardware)),
        ("시작 앱 등록", inventory::startup(&db, &seen)),
        ("프로세스별 전용 상주 / 전용 커밋 / 전체 상주  ·  MiB", apps),
    ] {
        text.push_str(&format!(
            "\n■ {title}\n{}",
            body.as_deref().unwrap_or("조회 불가\n")
        ));
    }
    text.push_str("조회 완료 · 각 항목은 수집 시각이 다를 수 있습니다.");
    Info {
        text,
        guide,
        overview,
    }
}

fn scheduling(pair: &str) -> Option<String> {
    use std::os::windows::io::{FromRawHandle, OwnedHandle};
    use windows_sys::Win32::{Foundation::*, System::Threading::*};
    let (id, time) = pair.split_once(' ')?;
    let expected = time.parse::<u64>().ok()?;
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id.parse().ok()?);
        if h.is_null() {
            return None;
        }
        let _guard = OwnedHandle::from_raw_handle(h);
        let [mut start, mut end, mut kernel, mut user] = [FILETIME::default(); 4];
        if GetProcessTimes(h, &mut start, &mut end, &mut kernel, &mut user) == 0 {
            return None;
        }
        let birth = ((start.dwHighDateTime as u64) << 32) | start.dwLowDateTime as u64;
        if birth.abs_diff(expected) >= 10 || end.dwHighDateTime != 0 || end.dwLowDateTime != 0 {
            return None;
        }
        let (mut app, mut system) = (0, 0);
        let affinity = if GetProcessAffinityMask(h, &mut app, &mut system) != 0 && system != 0 {
            format!(
                "{} / {}개 (그룹 기준)",
                app.count_ones(),
                system.count_ones()
            )
        } else {
            "미확인".into()
        };
        let mut state = PROCESS_POWER_THROTTLING_STATE {
            Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
            ..Default::default()
        };
        let bit = PROCESS_POWER_THROTTLING_EXECUTION_SPEED;
        let status = if GetProcessInformation(
            h,
            ProcessPowerThrottling,
            (&raw mut state).cast(),
            size_of_val(&state) as u32,
        ) == 0
        {
            "미확인"
        } else if state.ControlMask & bit == 0 {
            "Windows 관리"
        } else if state.StateMask & bit == 0 {
            "제한 해제 명시"
        } else {
            "제한 명시"
        };
        Some(format!(
            "  우선순위 클래스 코드 {}    사용 가능 논리 CPU  {affinity}    실행 속도  {status}\n  현재 프로세스 값입니다. T11 영구 예외 여부는 별도입니다.",
            GetPriorityClass(h)
        ))
    }
}
#[cfg(test)]
#[test]
fn inventory_without_vmware() {
    let info = inventory(false, None);
    assert!(info.text.contains("설치 정보 없음 · 일반 PC 진단 유지"));
    assert!(info.text.contains("Windows 메모리"));
    assert!(info.text.contains("프로세스별 전용 상주"));
    assert!(info.text.contains("조회 완료"));
}
#[test]
fn local_inventory() {
    let text = inventory(true, None).text;
    for l in text
        .lines()
        .skip_while(|l| !l.starts_with("■ Windows"))
        .take_while(|l| !l.contains("시작 앱 등록"))
    {
        println!("{l}")
    }
    for l in text
        .lines()
        .filter(|l| l.starts_with("VM 호스트 ") || l.starts_with("브라우저 "))
    {
        println!("{l}")
    }
    assert!(text.contains("조회 완료"));
}
