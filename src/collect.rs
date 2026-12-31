use crate::{model::*, pdh};
use std::{
    collections::{BTreeMap, HashMap},
    ptr::null_mut,
    slice,
    sync::mpsc::{self, Receiver, SyncSender},
    thread,
    time::{Duration, Instant, SystemTime},
};
use windows_sys::{
    Wdk::System::SystemInformation::*,
    Win32::{
        Foundation::*,
        NetworkManagement::{IpHelper::*, Ndis::IfOperStatusUp},
        System::{
            Diagnostics::ToolHelp::*, ProcessStatus::*, SystemInformation::GetSystemTime,
            Threading::*, WindowsProgramming::SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION,
        },
    },
};

pub fn utc() -> String {
    let mut t = SYSTEMTIME::default();
    unsafe { GetSystemTime(&mut t) };
    format!(
        "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}.{:03}Z",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}
pub(crate) fn memory() -> Reading<Memory> {
    let mut p = PERFORMANCE_INFORMATION::default();
    if unsafe { K32GetPerformanceInfo(&mut p, size_of_val(&p) as u32) } == 0 {
        return Err(last_error());
    }
    let mib = |pages: usize| pages as f64 * p.PageSize as f64 / MIB;
    Ok(Memory {
        total: mib(p.PhysicalTotal),
        avail: mib(p.PhysicalAvailable),
        commit: mib(p.CommitTotal),
        limit: mib(p.CommitLimit),
    })
}
fn last_error() -> String {
    error(unsafe { GetLastError() })
}
fn ticks(t: FILETIME) -> u64 {
    (u64::from(t.dwHighDateTime) << 32) | u64::from(t.dwLowDateTime)
}

fn processors(n: u32) -> Reading<Vec<u64>> {
    let mut input = vec![SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION::default(); n as usize];
    let size = size_of_val(input.as_slice()) as u32;
    let mut returned = 0;
    let status = unsafe {
        NtQuerySystemInformation(
            SystemProcessorPerformanceInformation,
            input.as_mut_ptr().cast(),
            size,
            &mut returned,
        )
    };
    if status != 0 {
        return Err(error(status as u32));
    }
    if returned != size || n == 0 {
        return Err("논리 CPU 구성 변경".into());
    }
    input
        .iter()
        .map(|c| {
            c.KernelTime
                .checked_add(c.UserTime)
                .and_then(|t| t.checked_sub(c.IdleTime))
                .and_then(|t| t.try_into().ok())
                .ok_or_else(|| "CPU 시간 오류".into())
        })
        .collect()
}
fn cpu(a: &Reading<Vec<u64>>, b: &Reading<Vec<u64>>, dt: f64) -> Reading<Cpu> {
    let a = a.as_ref().map_err(Clone::clone)?;
    let b = b.as_ref().map_err(Clone::clone)?;
    if a.len() != b.len() || b.is_empty() {
        return Err("코어 구성 변경".into());
    }
    let busy = a
        .iter()
        .zip(b)
        .map(|(&x, &y)| delta(x, y).map(|d| d as f64 / (dt * 100000.)))
        .collect::<Reading<Vec<_>>>()?;
    let total = (busy.iter().sum::<f64>() / busy.len() as f64).min(100.);
    Ok(Cpu {
        total,
        cores: busy.into_iter().map(|x| x.min(100.)).collect(),
    })
}

// 첫 화면은 약 1초간의 CPU·메모리만 다룬다. 60초 분석과 섞지 않는다.
pub struct Quick(Instant, Reading<Vec<u64>>);
impl Quick {
    pub fn start() -> Self {
        Self(
            Instant::now(),
            processors(unsafe { GetActiveProcessorCount(0xffff) }),
        )
    }
    pub fn result(&self) -> (&'static str, &'static str) {
        let b = processors(unsafe { GetActiveProcessorCount(0xffff) });
        let elapsed = self.0.elapsed().as_secs_f64();
        if (0.8..=2.).contains(&elapsed)
            && let (Ok(cpu), Ok(mem)) = (cpu(&self.1, &b, elapsed), memory())
            && mem.total > 0.
            && mem.limit > 0.
        {
            if mem.avail / mem.total < 0.08 || mem.commit / mem.limit > 0.9 {
                return (
                    "메모리 여유가 적어요",
                    "잠깐의 변화일 수 있어요. 평소 작업 중에 1분간 확인해 보세요.",
                );
            }
            if cpu.total >= 90. {
                return (
                    "지금 컴퓨터가 바빠요",
                    "잠깐의 변화일 수 있어요. 느린 순간을 표시해 주세요.",
                );
            }
            return ("지금 괜찮아요", "방금 확인한 CPU와 메모리에 여유가 있어요.");
        }
        (
            "1분 동안 확인해 볼까요?",
            "짧은 확인만으로는 상태를 알기 어려워요.",
        )
    }
}
struct Handle(HANDLE);
impl Drop for Handle {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
}
struct Process {
    time: u64,
    name: String,
    mem: Option<(f64, f64)>,
}
#[derive(Default)]
struct Tasks {
    by_key: HashMap<(u32, u64), Process>,
    denied: usize,
    failed: usize,
}
fn process(id: u32, exe: &[u16]) -> Result<((u32, u64), Process), u32> {
    // 읽기 제한 핸들 한 개로 생성 시각과 CPU 시간을 함께 가져온다.
    let h = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) });
    if h.0.is_null() {
        return Err(unsafe { GetLastError() });
    }
    let [mut created, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    if unsafe { GetProcessTimes(h.0, &mut created, &mut exit, &mut kernel, &mut user) } == 0 {
        return Err(unsafe { GetLastError() });
    }
    let mut info = PROCESS_MEMORY_COUNTERS_EX::default();
    let size = size_of_val(&info) as u32;
    let mem = (unsafe { K32GetProcessMemoryInfo(h.0, (&raw mut info).cast(), size) } != 0)
        .then_some((
            info.PrivateUsage as f64 / MIB,
            info.WorkingSetSize as f64 / MIB,
        ));
    let len = exe.iter().position(|v| *v == 0).unwrap_or(exe.len());
    let name = String::from_utf16_lossy(&exe[..len])
        .chars()
        .filter(|c| !c.is_control())
        .take(48)
        .collect();
    Ok((
        (id, ticks(created)),
        Process {
            time: ticks(kernel) + ticks(user),
            name,
            mem,
        },
    ))
}
fn tasks() -> Reading<Tasks> {
    let handle = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if handle == INVALID_HANDLE_VALUE {
        return Err(last_error());
    }
    let snap = Handle(handle);
    let mut entry = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Process32FirstW(snap.0, &mut entry) } == 0 {
        return Err(last_error());
    }
    let mut out = Tasks::default();
    loop {
        if entry.th32ProcessID != 0 {
            match process(entry.th32ProcessID, &entry.szExeFile) {
                Ok((id, p)) => {
                    out.by_key.insert(id, p);
                }
                Err(ERROR_ACCESS_DENIED) => out.denied += 1,
                Err(_) => out.failed += 1,
            }
        }
        if unsafe { Process32NextW(snap.0, &mut entry) } == 0 {
            let code = unsafe { GetLastError() };
            if code != ERROR_NO_MORE_FILES {
                return Err(error(code));
            }
            break;
        }
    }
    Ok(out)
}
fn apps(a: &Reading<Tasks>, b: &Reading<Tasks>, dt: f64, logical: u32) -> Reading<Apps> {
    let a = a.as_ref().map_err(Clone::clone)?;
    let b = b.as_ref().map_err(Clone::clone)?;
    let mut result = Apps {
        denied: b.denied,
        failed: b.failed,
        ..Default::default()
    };
    for (id, p) in &b.by_key {
        let Some(prev) = a.by_key.get(id) else {
            continue;
        };
        let Ok(d) = delta(prev.time, p.time) else {
            result.failed += 1;
            continue;
        };
        result.valid += 1;
        if d > 0 {
            result.top.push(App {
                name: p.name.clone(),
                cpu: d as f64 / (dt * 100000. * logical as f64),
                memory: p.mem,
            });
        }
    }
    result
        .top
        .sort_by(|x, y| y.cpu.total_cmp(&x.cpu).then(x.name.cmp(&y.name)));
    result.top.truncate(3);
    Ok(result)
}
#[derive(Clone, Copy, Default)]
struct Adapter {
    up: bool,
    physical: bool,
    speed: u64,
    values: [u64; 6],
}
type Interfaces = BTreeMap<(u64, u128), Adapter>;
pub fn vm_hosts() -> Reading<Vec<(u32, u64)>> {
    Ok(tasks()?
        .by_key
        .into_iter()
        .filter(|(_, p)| p.name.eq_ignore_ascii_case("vmware-vmx.exe"))
        .map(|(id, _)| id)
        .collect())
}
pub fn network_info() -> Option<String> {
    let mut out = String::new();
    adapters(Some(&mut out)).ok()?;
    Some(out)
}
fn adapters(mut detail: Option<&mut String>) -> Reading<Interfaces> {
    let mut ptr = null_mut();
    let status = unsafe { GetIfTable2(&mut ptr) };
    if status != 0 {
        return Err(error(status));
    }
    if ptr.is_null() {
        return Err("인터페이스 목록 없음".into());
    }
    let mut out = Interfaces::new();
    // GetIfTable2가 반환한 가변 길이 Table의 수명은 FreeMibTable까지이다.
    unsafe {
        let rows = slice::from_raw_parts(
            (&raw const (*ptr).Table).cast::<MIB_IF_ROW2>(),
            (*ptr).NumEntries as usize,
        );
        for r in rows {
            if r.Type == IF_TYPE_SOFTWARE_LOOPBACK
                || (detail.is_none() && r.InterfaceAndOperStatusFlags._bitfield & 0x82 != 0)
            {
                continue;
            }
            if let Some(s) = detail.as_mut() {
                use std::fmt::Write;
                let virtual_net = [&r.Description[..], &r.Alias[..]].iter().find_map(|v| {
                    let text = String::from_utf16_lossy(v);
                    let suffix = text.split_once("VMnet")?.1;
                    let n: String = suffix.chars().take_while(char::is_ascii_digit).collect();
                    (!n.is_empty()).then_some(format!("VMnet{n}"))
                });
                if virtual_net.is_none() && r.InterfaceAndOperStatusFlags._bitfield & 0x82 != 0 {
                    continue;
                }
                if virtual_net.is_none()
                    && r.InterfaceAndOperStatusFlags._bitfield & 1 == 0
                    && r.ReceiveLinkSpeed == 0
                {
                    continue;
                }
                let label = virtual_net.unwrap_or_else(|| {
                    if r.InterfaceAndOperStatusFlags._bitfield & 1 != 0 {
                        "물리 연결".into()
                    } else {
                        "기타 연결".into()
                    }
                });
                let _ = writeln!(
                    s,
                    "{label}    {}    {} Mbps    오류 {}    드롭 {}",
                    if r.OperStatus == IfOperStatusUp {
                        "연결"
                    } else {
                        "미연결 또는 미확인"
                    },
                    r.ReceiveLinkSpeed / 1_000_000,
                    r.InErrors.saturating_add(r.OutErrors),
                    r.InDiscards.saturating_add(r.OutDiscards)
                );
            }
            let g = r.InterfaceGuid;
            let guid = (g.data1 as u128) << 96
                | (g.data2 as u128) << 80
                | (g.data3 as u128) << 64
                | u64::from_be_bytes(g.data4) as u128;
            out.insert(
                (r.InterfaceLuid.Value, guid),
                Adapter {
                    physical: r.InterfaceAndOperStatusFlags._bitfield & 1 != 0,
                    up: r.OperStatus == IfOperStatusUp,
                    speed: r.ReceiveLinkSpeed,
                    values: [
                        r.InOctets,
                        r.OutOctets,
                        r.InErrors,
                        r.OutErrors,
                        r.InDiscards,
                        r.OutDiscards,
                    ],
                },
            );
        }
        FreeMibTable(ptr.cast());
    }
    if out.is_empty() {
        Err("네트워크 장치 없음".into())
    } else {
        Ok(out)
    }
}
fn traffic(a: Option<&Adapter>, b: &Adapter, dt: f64) -> Reading<Traffic> {
    if !b.up {
        return Err("연결 안 됨".into());
    }
    let a = a
        .filter(|a| a.up && a.physical == b.physical && a.speed == b.speed)
        .ok_or("연결 또는 장치 변경")?;
    let d = |i: usize| delta(a.values[i], b.values[i]);
    Ok(Traffic {
        incoming: d(0)? as f64 / dt,
        outgoing: d(1)? as f64 / dt,
        errors: d(2)?.checked_add(d(3)?).ok_or("범위 초과")?,
        drops: d(4)?.checked_add(d(5)?).ok_or("범위 초과")?,
    })
}
fn links(
    ids: &mut BTreeMap<(u64, u128), u32>,
    a: &Reading<Interfaces>,
    b: &Reading<Interfaces>,
    dt: f64,
) -> Reading<BTreeMap<u32, Link>> {
    let a = a.as_ref().map_err(Clone::clone)?;
    let b = b.as_ref().map_err(Clone::clone)?;
    let mut out = BTreeMap::new();
    for (id, x) in b {
        let next = ids.len() as u32 + 1;
        let key = *ids.entry(*id).or_insert(next);
        out.insert(
            key,
            Link {
                up: x.up,
                physical: x.physical,
                speed: x.speed,
                stats: traffic(a.get(id), x, dt),
            },
        );
    }
    for (id, x) in a {
        if !b.contains_key(id)
            && let Some(&key) = ids.get(id)
        {
            out.insert(
                key,
                Link {
                    up: false,
                    physical: x.physical,
                    speed: x.speed,
                    stats: Err("장치 제거".into()),
                },
            );
        }
    }
    Ok(out)
}
struct Snapshot {
    at: Instant,
    wall: SystemTime,
    cores: Reading<Vec<u64>>,
    mem: Reading<Memory>,
    net: Reading<Interfaces>,
    disk: pdh::Raw,
    tasks: Reading<Tasks>,
}
impl Snapshot {
    fn capture(q: &pdh::Query, n: u32) -> Self {
        Self {
            at: Instant::now(),
            wall: SystemTime::now(),
            cores: processors(n),
            mem: memory(),
            net: adapters(None),
            disk: q.sample(),
            tasks: tasks(),
        }
    }
}
fn links_changed(a: &Reading<Interfaces>, b: &Reading<Interfaces>) -> bool {
    match (a, b) {
        (Ok(a), Ok(b)) => {
            a.len() != b.len()
                || a.iter().any(|(k, x)| {
                    b.get(k).is_none_or(|y| {
                        x.up != y.up || x.physical != y.physical || x.speed != y.speed
                    })
                })
        }
        (Err(_), Err(_)) => false,
        _ => true,
    }
}
fn interruption(dt: f64, wall: Option<Duration>, missed: bool) -> Option<String> {
    if wall.is_none_or(|d| (d.as_secs_f64() - dt).abs() > 0.5) {
        Some("시계 변경 또는 절전".into())
    } else if missed || !(0.65..=1.35).contains(&dt) {
        Some("수집 지연 또는 절전".into())
    } else {
        None
    }
}

use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
pub struct Job {
    changed: Arc<AtomicBool>,
    pub ready: Receiver<Instant>,
    pub result: Receiver<(Run, crate::host::Environment)>,
    stop: SyncSender<()>,
    worker: Option<thread::JoinHandle<()>>,
}
impl Job {
    pub fn start() -> std::io::Result<Self> {
        let (tx, ready) = mpsc::sync_channel(1);
        let (done, result) = mpsc::sync_channel(1);
        let (stop, rx) = mpsc::sync_channel(1);
        let changed = Arc::new(AtomicBool::new(false));
        let devices = changed.clone();
        let worker = thread::Builder::new().name("수집".into()).spawn(move || {
            if let Some(run) = measure(tx, &rx, &devices) {
                let info = crate::host::bounded_environment(&rx);
                let _ = done.send((run, info));
            }
        })?;
        Ok(Self {
            ready,
            changed,
            result,
            stop,
            worker: Some(worker),
        })
    }
    pub fn device_changed(&self) {
        self.changed.store(true, Ordering::Relaxed);
    }
    pub fn cancel(&self) {
        let _ = self.stop.try_send(());
    }
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancel();
        if let Some(t) = self.worker.take()
            && t.is_finished()
        {
            let _ = t.join();
        }
    }
}
fn measure(tx: SyncSender<Instant>, rx: &Receiver<()>, changed: &AtomicBool) -> Option<Run> {
    let mut query = pdh::Query::new();
    let logical = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    let mut ids = BTreeMap::new();
    let mut run = Run {
        utc: utc(),
        logical,
        frames: Vec::with_capacity(SECONDS as usize),
        ..Default::default()
    };
    let mut prev = Snapshot::capture(&query, logical);
    let start = prev.at;
    tx.send(start).ok()?;
    let mut last = 0;
    while last < SECONDS {
        let target = Duration::from_secs((last + 1) as u64);
        if !matches!(
            rx.recv_timeout(target.saturating_sub(start.elapsed())),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            return None;
        }
        let curr = Snapshot::capture(&query, logical);
        let at = curr.at.duration_since(start).as_secs_f64();
        let slot = if at >= SECONDS as f64 {
            SECONDS
        } else {
            (at.round() as u32).max(last + 1).min(SECONDS - 1)
        };
        let dt = curr.at.duration_since(prev.at).as_secs_f64();
        let gap = if changed.swap(false, Ordering::Relaxed)
            || prev.disk.changed(&curr.disk)
            || links_changed(&prev.net, &curr.net)
        {
            Some("장치 변경 또는 절전 알림".into())
        } else {
            interruption(
                dt,
                curr.wall.duration_since(prev.wall).ok(),
                slot != last + 1,
            )
        };
        let [pages_in, pages_out] = prev.disk.pages(&curr.disk, dt);
        let mut frame = Frame {
            activity: prev.disk.activity(&curr.disk, dt, logical),
            slot,
            at,
            dt,
            gap,
            cost: 0.,
            mem: curr.mem.clone(),
            cpu: cpu(&prev.cores, &curr.cores, dt),
            pages_in,
            pages_out,
            disks: query.disks(&prev.disk, &curr.disk, dt),
            links: links(&mut ids, &prev.net, &curr.net, dt),
            apps: apps(&prev.tasks, &curr.tasks, dt, logical),
        };
        frame.cost = curr.at.elapsed().as_secs_f64() * 1000.;
        run.frames.push(frame);
        run.elapsed = at;
        prev = curr;
        last = slot;
    }
    Some(run)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pid_reuse() {
        let snapshot = |t| {
            Ok(Tasks {
                by_key: HashMap::from([(
                    (3, t),
                    Process {
                        name: "시험".into(),
                        time: t,
                        mem: None,
                    },
                )]),
                ..Default::default()
            })
        };
        assert_eq!(apps(&snapshot(3), &snapshot(4), 1., 4).unwrap().valid, 0);
    }
    #[test]
    fn reset_device_and_rate() {
        let a = Adapter {
            up: true,
            values: [20, 0, 0, 0, 0, 0],
            ..Default::default()
        };
        let b = Adapter {
            values: [30, 0, 1, 2, 1, 1],
            ..a
        };
        let v = traffic(Some(&a), &b, 2.).unwrap();
        assert_eq!((v.incoming, v.errors, v.drops), (5., 3, 2));
        assert!(traffic(None, &b, 1.).is_err());
        assert!(traffic(Some(&b), &a, 1.).is_err());
        assert!(traffic(Some(&a), &Adapter::default(), 1.).is_err());
    }
    #[test]
    fn suspend_or_clock_change() {
        assert!(interruption(10., Some(Duration::from_secs(10)), true).is_some());
        assert!(interruption(1., None, false).is_some());
        assert!(interruption(1., Some(Duration::from_secs(10)), false).is_some());
    }
    #[test]
    fn disconnected_or_denied() {
        let denied = Err(error(ERROR_ACCESS_DENIED));
        assert!(apps(&denied, &Ok(Tasks::default()), 1., 1).is_err());
        let a = Ok(Interfaces::from([((1, 1), Adapter::default())]));
        let mut b = a.clone();
        assert!(!links_changed(&a, &b));
        b.as_mut().unwrap().get_mut(&(1, 1)).unwrap().up = true;
        assert!(links_changed(&a, &b));
        assert!(links_changed(&a, &Ok(Interfaces::new())));
        assert!(links_changed(&a, &Err(error(ERROR_ACCESS_DENIED))));
    }
    #[test]
    fn native_pair() {
        let mut q = pdh::Query::new();
        let n = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
        let a = Snapshot::capture(&q, n);
        thread::sleep(Duration::from_secs(1));
        let b = Snapshot::capture(&q, n);
        let dt = b.at.duration_since(a.at).as_secs_f64();
        let c = cpu(&a.cores, &b.cores, dt).unwrap();
        let activity = a.disk.activity(&b.disk, dt, n);
        println!("브라우저와 VM 표본 {activity:?}");
        let disks = q.disks(&a.disk, &b.disk, dt);
        let net = links(&mut BTreeMap::new(), &a.net, &b.net, dt);
        let apps = apps(&a.tasks, &b.tasks, dt, n).unwrap();
        println!(
            "CPU {c:?} RAM {:?} {:?} {disks:?} {net:?} 접근 가능 {} 거부 {} 기타 {}",
            b.mem,
            a.disk.pages(&b.disk, dt),
            apps.valid,
            apps.denied,
            apps.failed
        );
        assert!(b.mem.unwrap().total > 0.);
        assert!(c.total <= 100.);
        assert_eq!(c.cores.len(), n as usize);
    }
}
