pub mod effect;
pub mod pulse;
pub mod watch;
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
    if n > 64 || n == 0 || n != unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) } {
        return Err("CPU 구성 또는 간격 미지원".into());
    }
    let mut scratch = [SYSTEM_PROCESSOR_PERFORMANCE_INFORMATION::default(); 64];
    let input = &mut scratch[..n as usize];
    let size = size_of_val(input) as u32;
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
    pub fn result(&self) -> ((&'static str, &'static str), String) {
        let b = processors(unsafe { GetActiveProcessorCount(0xffff) });
        let elapsed = self.0.elapsed().as_secs_f64();
        if (0.8..=2.).contains(&elapsed)
            && let (Ok(cpu), Ok(mem)) = (cpu(&self.1, &b, elapsed), memory())
            && mem.total > 0.
            && mem.limit > 0.
        {
            let space = crate::storage::volume().map_or("미확인".into(), |v| {
                format!("{:.1} GiB", v[0] as f64 / 1073741824.)
            });
            let line = format!(
                "CPU {:.0}%    ·    가용 RAM {:.1} GiB    ·    C 여유 {space}",
                cpu.total,
                mem.avail / 1024.
            );
            let health = if mem.avail / mem.total < 0.08 || mem.commit / mem.limit > 0.9 {
                (
                    "메모리 여유가 적어요",
                    "잠깐의 변화일 수 있어요. 평소 작업 중에 1분간 확인해 보세요.",
                )
            } else if cpu.total >= 90. {
                (
                    "CPU가 바빠요",
                    "잠깐의 변화일 수 있어요. 느린 순간을 표시해 주세요.",
                )
            } else {
                (
                    "CPU와 메모리에 여유가 있어요",
                    "방금 1초 동안 확인한 값입니다.",
                )
            };
            return (health, line);
        }
        (
            (
                "1분 동안 확인해 볼까요?",
                "짧은 확인만으로는 상태를 알기 어려워요.",
            ),
            String::new(),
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
#[derive(Default)]
struct Process {
    parent: u32,
    private: Option<f64>,
    io: Option<u64>,
    time: u64,
    name: String,
    mem: Option<(f64, f64)>,
}
#[derive(Default)]
struct Tasks {
    truncated: usize,
    by_key: HashMap<(u32, u64), Process>,
    denied: usize,
    failed: usize,
}
fn process(id: u32, exe: &[u16], parent: u32, cutoff: u64) -> Result<((u32, u64), Process), u32> {
    // 읽기 제한 핸들 한 개로 생성 시각과 CPU 시간을 함께 가져온다.
    let h = Handle(unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, id) });
    if h.0.is_null() {
        return Err(unsafe { GetLastError() });
    }
    let [mut created, mut exit, mut kernel, mut user] = [FILETIME::default(); 4];
    if unsafe { GetProcessTimes(h.0, &mut created, &mut exit, &mut kernel, &mut user) } == 0 {
        return Err(unsafe { GetLastError() });
    }
    if ticks(created) > cutoff || ticks(exit) != 0 {
        return Err(ERROR_INVALID_DATA);
    }
    let mut info = PROCESS_MEMORY_COUNTERS_EX2 {
        PrivateWorkingSetSize: usize::MAX,
        ..Default::default()
    };
    let size = size_of_val(&info) as u32;
    let ex = unsafe { K32GetProcessMemoryInfo(h.0, (&raw mut info).cast(), size) } != 0
        && info.cb == size;
    let private = (ex && info.PrivateWorkingSetSize <= info.WorkingSetSize)
        .then_some(info.PrivateWorkingSetSize as f64 / MIB);
    let mem = (ex
        || unsafe {
            K32GetProcessMemoryInfo(
                h.0,
                (&raw mut info).cast(),
                size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            )
        } != 0)
        .then_some((
            info.PrivateUsage as f64 / MIB,
            info.WorkingSetSize as f64 / MIB,
        ));
    let mut bytes = IO_COUNTERS::default();
    let io = (unsafe { GetProcessIoCounters(h.0, &mut bytes) } != 0)
        .then(|| {
            bytes
                .ReadTransferCount
                .checked_add(bytes.WriteTransferCount)
        })
        .flatten();
    let len = exe.iter().position(|v| *v == 0).unwrap_or(exe.len());
    let mut name = String::from_utf16_lossy(&exe[..len]);
    name.retain(|c| !c.is_control());
    Ok((
        (id, ticks(created)),
        Process {
            time: ticks(kernel)
                .checked_add(ticks(user))
                .ok_or(ERROR_INVALID_DATA)?,
            parent,
            private,
            io,
            name,
            mem,
        },
    ))
}
// Windows 11 26100.4770+. Query only the process directory, without thread
// arrays. Continue to use the same access checks and creation-time identity.
// A different ABI or a partial response falls back to Toolhelp.
#[cfg(target_pointer_width = "64")]
fn basic_tasks(cutoff: u64) -> Option<Tasks> {
    const BASIC: i32 = 252;
    let mut words = vec![0u64; 8192];
    let mut used = 0;
    loop {
        let size = size_of_val(words.as_slice()) as u32;
        let status =
            unsafe { NtQuerySystemInformation(BASIC, words.as_mut_ptr().cast(), size, &mut used) };
        if status == 0 && used <= size {
            break;
        }
        if status != STATUS_INFO_LENGTH_MISMATCH || used <= size || used > 2097152 {
            return None;
        }
        words.resize((used as usize).div_ceil(8), 0);
    }
    // Read the aligned header as words. The UTF-16 address is an offset into
    // this response, never an independently trusted pointer.
    let mut pos = 0usize;
    let mut out = Tasks::default();
    let end = used as usize;
    loop {
        if pos + 48 > end {
            return None;
        }
        let header = &words[pos / 8..][..6];
        let next = header[0] as u32 as usize;
        let stop = if next == 0 { end } else { pos + next };
        if stop > end || stop < pos + 48 || !next.is_multiple_of(8) {
            return None;
        }
        let pid = u32::try_from(header[1]).ok()?;
        let parent = u32::try_from(header[2]).ok()?;
        if pid != 0 {
            let len = header[4] as u16 as usize;
            let offset = (header[5] as usize).checked_sub(words.as_ptr() as usize)?;
            if !len.is_multiple_of(2)
                || !offset.is_multiple_of(2)
                || len == 0
                || len > 520
                || offset < pos + 48
                || offset.checked_add(len)? > stop
            {
                return None;
            }
            let exe = unsafe {
                slice::from_raw_parts(words.as_ptr().cast::<u16>().add(offset / 2), len / 2)
            };
            out.sample(pid, exe, parent, cutoff);
        }
        if next == 0 {
            break;
        }
        pos = stop;
    }
    out.by_key
        .keys()
        .any(|id| id.0 == std::process::id())
        .then_some(out)
}
impl Tasks {
    fn sample(&mut self, id: u32, name: &[u16], parent: u32, cutoff: u64) {
        if self.by_key.len() >= 4096 {
            self.truncated += 1;
            return;
        }
        match process(id, name, parent, cutoff) {
            Ok((key, p)) => {
                self.by_key.insert(key, p);
            }
            Err(ERROR_ACCESS_DENIED) => self.denied += 1,
            Err(_) => self.failed += 1,
        }
    }
}
fn tasks() -> Reading<Tasks> {
    let mut now = FILETIME::default();
    unsafe { windows_sys::Win32::System::SystemInformation::GetSystemTimeAsFileTime(&mut now) };
    #[cfg(target_pointer_width = "64")]
    if let Some(v) = basic_tasks(ticks(now)) {
        return Ok(v);
    }
    tool_tasks(ticks(now))
}
fn tool_tasks(cutoff: u64) -> Reading<Tasks> {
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
            out.sample(
                entry.th32ProcessID,
                &entry.szExeFile,
                entry.th32ParentProcessID,
                cutoff,
            );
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
pub(crate) fn host_processes(
    seen: &mut HashMap<String, crate::ledger::Group>,
) -> Option<(String, String)> {
    use std::fmt::Write;
    let logical = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    let start = Instant::now();
    let baseline = tasks().ok()?;
    thread::sleep(Duration::from_millis(500));
    let dt = start.elapsed().as_secs_f64();
    let now = tasks().ok()?;
    let mut rows = now.by_key.iter().collect::<Vec<_>>();
    rows.sort_by(|(_, a), (_, b)| {
        b.mem
            .map(|x| x.0)
            .unwrap_or(-1.)
            .total_cmp(&a.mem.map(|x| x.0).unwrap_or(-1.))
    });
    let top = rows.first()?.1;
    let display = |x: Option<f64>| x.map_or_else(|| "미확인".to_string(), |n| format!("{n:.1}"));
    let mut intro = format!(
        "접근한 앱 중 전용 커밋이 가장 큰 항목    {}    {} MiB\n현재 전용 상주 {} MiB · 커밋은 모두 RAM에 올라와 있지 않을 수 있어요. 큰 수치만으로 앱을 종료할 필요는 없어요.\n",
        top.name,
        display(top.mem.map(|v| v.0)),
        display(top.private)
    );
    if top.name.eq_ignore_ascii_case("oracle.exe") {
        intro.push_str("Oracle 데이터베이스에서 쓰는 이름입니다. 출처는 별도 확인이 필요합니다.\n");
    }
    let mut s = format!(
        "전용 커밋 내림차순 · 공유 부분 중복 가능 · CPU는 약 {dt:.2}초 간격\n접근 거부 {} · 조회 누락 {} · 상한 초과 {}\n",
        now.denied, now.failed, now.truncated
    );
    for (k, label) in [(0, "브라우저"), (1, "VM 호스트")] {
        let group = rows
            .iter()
            .map(|(_, p)| *p)
            .filter(|p| crate::ledger::kind(&p.name, None, false) == k)
            .collect::<Vec<_>>();
        if group.is_empty() {
            let _ = writeln!(s, "{label}    확인한 대상 없음");
            continue;
        }
        let _ = writeln!(
            s,
            "{label}  {}개    전용 상주 {}    전용 커밋 {}",
            group.len(),
            display(group.iter().map(|p| p.private).sum()),
            display(group.iter().map(|p| p.mem.map(|v| v.0)).sum())
        );
    }
    for (key, p) in rows {
        let rate = baseline
            .by_key
            .get(key)
            .filter(|prev| {
                prev.name == p.name && (1..=64).contains(&logical) && (0.4..=2.).contains(&dt)
            })
            .and_then(|prev| p.time.checked_sub(prev.time))
            .map(|n| n as f64 / 100000. / dt / logical as f64)
            .filter(|n| *n <= 100.);
        let image = p.name.to_ascii_lowercase();
        let stem = image.strip_suffix(".exe").unwrap_or(&image);
        seen.entry(stem.into())
            .or_default()
            .add([rate, p.mem.map(|v| v.0), p.private, None, None]);
        let cpu = rate.map_or("미확인".into(), |v| format!("{v:.2}%"));
        let _ = writeln!(
            s,
            "{}  [{}]    {} / {} / {}    CPU {cpu}",
            p.name,
            key.0,
            display(p.private),
            display(p.mem.map(|v| v.0)),
            display(p.mem.map(|v| v.1))
        );
    }
    Some((intro, s))
}

pub(crate) fn pool_summary() -> String {
    let mut p = PERFORMANCE_INFORMATION::default();
    if unsafe { K32GetPerformanceInfo(&mut p, size_of_val(&p) as u32) } == 0 {
        return "기본 메모리 조회 불가\n".into();
    }
    let mib = |n: usize| n as f64 * p.PageSize as f64 / MIB;
    format!(
        "비페이징 풀 {:.1}    페이징 풀 전체 {:.1}    시스템 캐시 {:.1}\n가용 {:.1}    커밋 {:.1} / {:.1}\n풀·캐시·공유 페이지가 겹칠 수 있어 합산하지 않습니다.\n",
        mib(p.KernelNonpaged),
        mib(p.KernelPaged),
        mib(p.SystemCache),
        mib(p.PhysicalAvailable),
        mib(p.CommitTotal),
        mib(p.CommitLimit)
    )
}
fn apps(a: &Reading<Tasks>, b: &Reading<Tasks>, dt: f64, logical: u32) -> Reading<Apps> {
    let a = a.as_ref().map_err(Clone::clone)?;
    let b = b.as_ref().map_err(Clone::clone)?;
    let mut result = Apps {
        denied: b.denied,
        failed: b.failed,
        ..Default::default()
    };
    if !(1..=64).contains(&logical) || !dt.is_finite() || dt <= 0. {
        return Err("CPU 구성 또는 간격 미지원".into());
    }
    let index: HashMap<_, _> = b
        .by_key
        .iter()
        .map(|(&(pid, t), p)| (pid, (t, p)))
        .collect();
    result.book.truncated = b.truncated;
    for (id, p) in &b.by_key {
        let parent = index
            .get(&p.parent)
            .filter(|(t, _)| {
                *t < id.1 && id.0 != p.parent && a.by_key.contains_key(&(p.parent, *t))
            })
            .map(|(_, p)| p.name.as_str());
        let k = crate::ledger::kind(&p.name, parent, id.0 == std::process::id());
        let prev = a.by_key.get(id).filter(|v| v.name == p.name);
        let d = prev.and_then(|q| p.time.checked_sub(q.time));
        let io = prev
            .and_then(|q| p.io?.checked_sub(q.io?))
            .map(|d| d as f64 / MIB / dt);
        let growth = prev.and_then(|q| Some(p.mem?.0 - q.mem?.0));
        result.book.add(
            *id,
            &p.name,
            k,
            [
                d.map(|x| x as f64 / (dt * 1e5 * logical as f64)),
                p.mem.map(|m| m.0),
                p.private,
                growth,
                io,
            ],
        );
        let Some(d) = d else {
            result.failed += 1;
            continue;
        };
        result.valid += 1;
        if d > 0 {
            let cpu = d as f64 / (dt * 1e5 * logical as f64);
            let pos = result
                .top
                .partition_point(|x| x.cpu > cpu || (x.cpu == cpu && x.name <= p.name));
            if pos >= 5 {
                continue;
            }
            if result.top.len() == 5 {
                result.top.pop();
            }
            result.top.insert(
                pos,
                App {
                    name: p.name.clone(),
                    cpu,
                    memory: p.mem,
                },
            );
        }
    }
    result.book.vm.sort_unstable();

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
// 같은 순회의 생성 시각을 사용해 PDH 인스턴스 순번 혼합을 피한다.
fn activity(apps: &Reading<Apps>, queue: Option<u64>) -> Activity {
    let mut a = Activity {
        queue,
        ..Default::default()
    };
    if let Ok(apps) = apps
        && apps.book.truncated == 0
    {
        for i in 0..2 {
            let g = apps.book.groups[i];
            a.n[i] = g.n;
            a.cpu[i] = g.complete_cpu();
        }
    }
    a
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
    fn capture(n: u32) -> Self {
        Self::sample(n, true)
    }
    fn sample(n: u32, network: bool) -> Self {
        let at = Instant::now();
        let wall = SystemTime::now();
        let request = pdh::Raw::begin();
        Self {
            at,
            wall,
            cores: processors(n),
            mem: memory(),
            net: if network {
                adapters(None)
            } else {
                Err("관찰 제외".into())
            },
            tasks: tasks(),
            disk: pdh::Pending::finish(request),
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
fn beat(
    out: &mut Vec<Beat>,
    left: &Reading<Vec<u64>>,
    right: &Reading<Vec<u64>>,
    at: f64,
    dt: f64,
) {
    if !(0.18..=0.32).contains(&dt) {
        return;
    }
    if let Ok(c) = cpu(left, right, dt)
        && let Some((core, &peak)) = c.cores.iter().enumerate().max_by(|a, b| a.1.total_cmp(b.1))
    {
        out.push(Beat {
            at,
            dt,
            core,
            peak,
            total: c.total,
        });
    }
}
fn measure(tx: SyncSender<Instant>, rx: &Receiver<()>, changed: &AtomicBool) -> Option<Run> {
    let logical = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    let mut ids = BTreeMap::new();
    let mut run = Run {
        utc: utc(),
        logical,
        frames: Vec::with_capacity(SECONDS as usize),
        beats: Vec::with_capacity(4 * SECONDS as usize),
        ..Default::default()
    };
    let mut prev = Snapshot::capture(logical);
    let start = prev.at;
    tx.send(start).ok()?;
    let mut last = 0;
    while last < SECONDS {
        let target = Duration::from_secs((last + 1) as u64);
        let mut from = prev.at;
        let ticks = &mut run.beats;
        let anchor = ticks.len();
        let mut base = None;
        // No extra PDH/process queries. Skip expired slots rather than catching up.
        for ms in [750, 500, 250] {
            let point = target - Duration::from_millis(ms);
            if start.elapsed() >= point {
                continue;
            }
            if !matches!(
                rx.recv_timeout(point.saturating_sub(start.elapsed())),
                Err(mpsc::RecvTimeoutError::Timeout)
            ) {
                return None;
            }
            let now = Instant::now();
            if now.duration_since(start) >= target {
                break;
            }
            let v = processors(logical);
            beat(
                ticks,
                base.as_ref().unwrap_or(&prev.cores),
                &v,
                now.duration_since(start).as_secs_f64(),
                now.duration_since(from).as_secs_f64(),
            );
            from = now;
            base = Some(v);
            run.fine_ms += now.elapsed().as_secs_f64() * 1000.;
        }
        if !matches!(
            rx.recv_timeout(target.saturating_sub(start.elapsed())),
            Err(mpsc::RecvTimeoutError::Timeout)
        ) {
            return None;
        }
        let curr = Snapshot::capture(logical);
        let at = curr.at.duration_since(start).as_secs_f64();
        let slot = if at >= SECONDS as f64 {
            SECONDS
        } else {
            (at.round() as u32).max(last + 1).min(SECONDS - 1)
        };
        let dt = curr.at.duration_since(prev.at).as_secs_f64();
        let gap = if changed.swap(false, Ordering::Relaxed)
            || prev.disk.changed(&curr.disk) && prev.disk.present() && curr.disk.present()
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
        let apps = apps(&prev.tasks, &curr.tasks, dt, logical);
        let mut frame = Frame {
            activity: activity(&apps, curr.disk.queue()),
            slot,
            at,
            dt,
            gap,
            cost: 0.,
            mem: curr.mem.clone(),
            cpu: cpu(&prev.cores, &curr.cores, dt),
            pages_in,
            pages_out,
            disks: pdh::Query::disks(&prev.disk, &curr.disk, dt),
            links: links(&mut ids, &prev.net, &curr.net, dt),
            apps,
        };
        frame.cost = curr.at.elapsed().as_secs_f64() * 1000.;
        if frame.cost > 350. {
            frame.gap = Some("수집기 지연".into())
        }
        if frame.gap.is_none() {
            beat(
                ticks,
                base.as_ref().unwrap_or(&prev.cores),
                &curr.cores,
                at,
                curr.at.duration_since(from).as_secs_f64(),
            );
        } else {
            ticks.truncate(anchor)
        }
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
                        ..Default::default()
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
        let n = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
        let a = Snapshot::capture(n);
        thread::sleep(Duration::from_secs(1));
        let b = Snapshot::capture(n);
        let dt = b.at.duration_since(a.at).as_secs_f64();
        let c = cpu(&a.cores, &b.cores, dt).unwrap();
        let activity = activity(&apps(&a.tasks, &b.tasks, dt, n), b.disk.queue());
        println!("브라우저와 VM 표본 {activity:?}");
        let disks = pdh::Query::disks(&a.disk, &b.disk, dt);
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

#[cfg(test)]
#[test]
#[ignore = "실제 Windows 단계별 프로파일"]
fn b21_profile() {
    let n = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    fn ticks_now() -> u64 {
        let mut t = [FILETIME::default(); 4];
        let [start, exit, kernel, user] = &mut t;
        assert_ne!(
            unsafe { GetThreadTimes(GetCurrentThread(), start, exit, kernel, user) },
            0
        );
        ticks(*kernel) + ticks(*user)
    }
    let mut last = Instant::now();
    let init = ticks_now();
    let q = pdh::Query::new();
    println!(
        "cold query {:?}, thread CPU {} us",
        last.elapsed(),
        (ticks_now() - init) / 10
    );
    let mut cpu = [0u64; 6];
    let mut prev = tasks();
    #[cfg(target_pointer_width = "64")]
    println!(
        "basic count {:?}",
        basic_tasks(u64::MAX).map(|a| a.by_key.len())
    );
    let mut phases = [[0u128; 16]; 6];
    for i in 0..16 {
        let mut prev_cpu = ticks_now();
        last = Instant::now();
        let _ = (processors(n), memory());
        phases[0][i] = last.elapsed().as_micros();
        let now = ticks_now();
        cpu[0] += now - prev_cpu;
        prev_cpu = now;
        last = Instant::now();
        let _ = q.sample();
        phases[1][i] = last.elapsed().as_micros();
        let now = ticks_now();
        cpu[1] += now - prev_cpu;
        prev_cpu = now;
        last = Instant::now();
        let _ = adapters(None);
        phases[2][i] = last.elapsed().as_micros();
        let now = ticks_now();
        cpu[2] += now - prev_cpu;
        prev_cpu = now;
        last = Instant::now();
        let next = tasks();
        phases[3][i] = last.elapsed().as_micros();
        let now = ticks_now();
        cpu[3] += now - prev_cpu;
        prev_cpu = now;
        last = Instant::now();
        let _ = apps(&prev, &next, 1., n);
        phases[4][i] = last.elapsed().as_micros();
        let now = ticks_now();
        cpu[4] += now - prev_cpu;
        prev_cpu = now;
        last = Instant::now();
        let old = tool_tasks(u64::MAX);
        phases[5][i] = last.elapsed().as_micros();
        let now = ticks_now();
        cpu[5] += now - prev_cpu;
        if let (Ok(a), Ok(b)) = (&old, &next) {
            let same = a
                .by_key
                .iter()
                .filter(|(k, v)| {
                    b.by_key
                        .get(k)
                        .is_some_and(|p| p.name == v.name && p.parent == v.parent)
                })
                .count();
            println!("same {same} old {} new {}", a.by_key.len(), b.by_key.len());
        }
        prev = next;
        thread::sleep(Duration::from_millis(100));
    }
    println!("thread CPU us per sample {:?}", cpu.map(|t| t / 160));
    for (phase, mut times) in ["core", "PDH", "net", "process", "rank", "toolhelp"]
        .into_iter()
        .zip(phases)
    {
        times.sort_unstable();
        println!("{phase} us {times:?}");
    }
}
#[cfg(test)]
#[test]
fn b21_start_cost() {
    let n = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
    let now = Instant::now();
    let q = pdh::Query::new();
    println!("query {:?}", now.elapsed());
    let _ = q.sample();
    println!("sample {:?}", now.elapsed());
    let _ = adapters(None);
    println!("net {:?}", now.elapsed());
    let snap = Snapshot::capture(n);
    println!(
        "all {:?} tasks {:?} private known {:?}",
        now.elapsed(),
        snap.tasks.as_ref().ok().map(|t| t.by_key.len()),
        snap.tasks
            .ok()
            .map(|t| t.by_key.values().filter(|p| p.private.is_some()).count())
    );
}
