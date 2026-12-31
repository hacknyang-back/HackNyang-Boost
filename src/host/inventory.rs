use super::wmi::*;
use std::fmt::Write;
pub fn memory(db: &Db) -> Option<String> {
    let m = db.one("Win32_PerfFormattedData_PerfOS_Memory")?;
    let mut s = format!(
        "비페이징 풀 {}    상주 페이징 풀 {}    시스템 캐시 상주 {}\n커널 코드 상주 {}    드라이버 상주 {}\n공유·캐시가 겹칠 수 있어 Windows 전체 점유량으로 더하지 않습니다.\n가용 {}    커밋 {} / {}\n",
        m.mib("PoolNonpagedBytes"),
        m.mib("PoolPagedResidentBytes"),
        m.mib("SystemCacheResidentBytes"),
        m.mib("SystemCodeResidentBytes"),
        m.mib("SystemDriverResidentBytes"),
        m.text("AvailableMBytes"),
        m.mib("CommittedBytes"),
        m.mib("CommitLimit")
    );
    if let Some(r) = db.one("Win32_ComputerSystem") {
        let _ = writeln!(
            s,
            "페이지 파일 자동 관리  {}    하이퍼바이저 실행  {}",
            r.flag("AutomaticManagedPagefile"),
            r.flag("HypervisorPresent")
        );
    }
    if let Some(rows) = db.rows("SELECT * FROM Win32_PageFileUsage") {
        if rows.is_empty() {
            s.push_str("활성 페이지 파일 조회 결과 없음\n")
        }
        for f in rows {
            let _ = writeln!(
                s,
                "현재 {} / 할당 {}    부팅 후 최대 {}",
                f.text("CurrentUsage"),
                f.text("AllocatedBaseSize"),
                f.text("PeakUsage")
            );
        }
    } else {
        s.push_str("페이지 파일 미확인\n")
    }
    Some(s)
}
pub fn vbs(code: Option<u64>) -> &'static str {
    match code {
        Some(0) => "사용 안 함",
        Some(1) => "구성됨 · 미실행",
        Some(2) => "실행 중",
        _ => "미확인",
    }
}
pub fn security(com: &Com, db: &Db) -> String {
    let hv = match db
        .one("Win32_OptionalFeature WHERE Name='Microsoft-Hyper-V-All'")
        .and_then(|r| r.num("InstallState"))
    {
        Some(1) => "사용",
        Some(2) => "사용 안 함",
        Some(3) => "없음",
        _ => "미확인",
    };
    let queue = db
        .one("Win32_PerfFormattedData_PerfOS_System")
        .map(|r| r.text("ProcessorQueueLength"))
        .unwrap_or("미확인".into());
    let dg = com
        .connect(r"ROOT\Microsoft\Windows\DeviceGuard")
        .ok()
        .and_then(|d| d.one("Win32_DeviceGuard"));
    let vbs = vbs(dg
        .as_ref()
        .and_then(|r| r.num("VirtualizationBasedSecurityStatus")));
    let integrity = |k| yes(dg.as_ref().and_then(|r| r.integrity(k)));
    format!(
        "VBS  {vbs}    메모리 무결성 구성  {}    실행  {}\nHyper-V 전체 기능  {hv}    실행 대기 스레드  {queue}\n",
        integrity("SecurityServicesConfigured"),
        integrity("SecurityServicesRunning")
    )
}
pub fn storage(com: &Com) -> Option<String> {
    let store = com.connect(r"ROOT\Microsoft\Windows\Storage").ok()?;
    let media = store.rows("SELECT UniqueId,MediaType FROM MSFT_PhysicalDisk")?;
    let parts = store.rows("SELECT DiskNumber,DriveLetter FROM MSFT_Partition")?;
    let mut s = String::new();
    for d in store.rows("SELECT UniqueId,Number,Size FROM MSFT_Disk")? {
        let id = d.text("UniqueId");
        let types = media
            .iter()
            .filter(|r| !id.is_empty() && id != "미확인" && r.text("UniqueId") == id)
            .map(|r| r.num("MediaType"))
            .collect::<Vec<_>>();
        let kind = match types.as_slice() {
            [Some(4)] => "SSD",
            [Some(3)] => "HDD",
            _ => "매핑 미확인",
        };
        let n = d.num("Number")?;
        let _ = writeln!(
            s,
            "디스크 {n}    {kind}    장치 용량 {:.1}",
            d.num("Size")? as f64 / 1073741824.
        );
        for p in parts.iter().filter(|r| r.num("DiskNumber") == Some(n)) {
            let Some(ch) = p
                .num("DriveLetter")
                .and_then(|x| char::from_u32(x as u32))
                .filter(char::is_ascii_uppercase)
            else {
                continue;
            };
            let root = [ch as u16, 58, 92, 0];
            let (mut avail, mut size) = (0, 0);
            if unsafe {
                windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW(
                    root.as_ptr(),
                    &mut avail,
                    &mut size,
                    std::ptr::null_mut(),
                )
            } != 0
                && size > 0
            {
                let _ = writeln!(
                    s,
                    "  {ch}:    여유 {:.2} / {:.2}    {:.1}%",
                    avail as f64 / 1073741824.,
                    size as f64 / 1073741824.,
                    avail as f64 * 100. / size as f64
                );
            }
        }
    }
    (!s.is_empty()).then_some(s)
}
pub fn startup(db: &Db) -> Option<String> {
    let rows = db.rows("SELECT Name,Location FROM Win32_StartupCommand")?;
    let mut s = format!("등록 {}건 · 실제 실행 여부와 영향은 미확인\n", rows.len());
    for row in rows {
        let loc = row.text("Location");
        let _ = writeln!(
            s,
            "{}    {}",
            if loc.starts_with("HKLM") {
                "컴퓨터"
            } else if loc.starts_with("HK") {
                "사용자"
            } else {
                "시작 폴더 등"
            },
            row.text("Name")
        );
    }
    Some(s)
}
pub fn processes(db: &Db) -> Option<(String, String)> {
    let mut rows=db.rows("SELECT IDProcess,Name,PrivateBytes,WorkingSetPrivate,WorkingSet,PercentProcessorTime FROM Win32_PerfFormattedData_PerfProc_Process WHERE IDProcess > 0")?;
    rows.sort_by_cached_key(|p| std::cmp::Reverse(p.num("PrivateBytes")));
    let top = rows.first()?;
    let name = top.text("Name");
    let image = name.split('#').next()?;
    let note = if image.eq_ignore_ascii_case("oracle") {
        "Oracle 데이터베이스에서 쓰는 프로세스 이름입니다. 실행 파일의 출처는 별도 확인이 필요합니다.\n"
    } else {
        ""
    };
    let intro = format!(
        "메모리 할당이 가장 큰 앱    {image}.exe    전용 커밋 {:.1} GiB\n{note}커밋은 Windows가 이 앱에 보장한 용량입니다. 전부 RAM에 올라와 있지는 않을 수 있어요.\n현재 이 앱만 쓰는 RAM은 {} MiB입니다. 큰 수치만으로 앱을 종료할 필요는 없어요.\n",
        top.num("PrivateBytes")? as f64 / 1073741824.,
        top.mib("WorkingSetPrivate")
    );
    let mut s = String::new();
    for (label, group) in [
        (
            "브라우저",
            &["chrome", "msedge", "firefox", "opera", "brave"][..],
        ),
        ("VM 호스트", &["vmware-vmx"][..]),
    ] {
        let apps: Vec<_> = rows
            .iter()
            .filter(|p| {
                group.contains(
                    &p.text("Name")
                        .to_ascii_lowercase()
                        .split('#')
                        .next()
                        .unwrap_or(""),
                )
            })
            .collect();
        if apps.is_empty() {
            let _ = writeln!(s, "{label}    조회 대상 없음");
            continue;
        }
        let sum = |k| {
            apps.iter()
                .map(|r| r.num(k))
                .sum::<Option<u64>>()
                .map(|n| format!("{:.1}", n as f64 / 1048576.))
                .unwrap_or("미확인".into())
        };
        let _ = writeln!(
            s,
            "{label}  {}개    전용 상주 {}    전용 커밋 {}",
            apps.len(),
            sum("WorkingSetPrivate"),
            sum("PrivateBytes")
        );
    }
    s.push_str("전용 커밋 내림차순 · 공유 부분은 중복될 수 있습니다.\n");
    let cpus = std::thread::available_parallelism().ok()?.get();
    for p in rows {
        let cpu = p
            .num("PercentProcessorTime")
            .map(|x| format!("{:.2}%", x as f64 / cpus as f64))
            .unwrap_or_else(|| "미확인".into());
        let _ = writeln!(
            s,
            "{}  [{}]    {} / {} / {}    CPU {cpu}",
            p.text("Name"),
            p.text("IDProcess"),
            p.mib("WorkingSetPrivate"),
            p.mib("PrivateBytes"),
            p.mib("WorkingSet")
        );
    }
    Some((intro, s))
}
