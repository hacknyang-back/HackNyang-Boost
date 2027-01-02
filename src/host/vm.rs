use std::{
    collections::HashMap,
    fmt::Write,
    fs,
    io::{BufRead, BufReader, Read},
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf},
    process::Command,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Storage::FileSystem::GetDriveTypeW,
        System::{Registry::*, Time::SystemTimeToFileTime},
    },
    core::w,
};
fn allowed(p: &Path) -> bool {
    let Some(Component::Prefix(prefix)) = p.components().next() else {
        return false;
    };
    let std::path::Prefix::Disk(letter) = prefix.kind() else {
        return false;
    };
    if !letter.eq_ignore_ascii_case(&b'C') {
        return false;
    }
    let drive = [letter as u16, 58, 92, 0];
    p.is_absolute()
        && !p.components().any(|c| matches!(c, Component::ParentDir))
        && !p.to_string_lossy()[2..].contains(':')
        && unsafe { GetDriveTypeW(drive.as_ptr()) } == 3
        && p.ancestors()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .all(|a| fs::symlink_metadata(a).is_ok_and(|m| m.file_attributes() & 0x441400 == 0))
}
fn reg(name: &[u16]) -> Option<String> {
    for view in [RRF_SUBKEY_WOW6432KEY, RRF_SUBKEY_WOW6464KEY] {
        let mut data = [0; 1024];
        let mut len = 2048;
        if unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                w!("SOFTWARE\\VMware, Inc.\\VMware Workstation"),
                name.as_ptr(),
                RRF_RT_REG_SZ | view,
                std::ptr::null_mut(),
                data.as_mut_ptr().cast(),
                &mut len,
            )
        } == 0
            && len >= 4
        {
            return String::from_utf16(&data[..(len / 2 - 1) as usize]).ok();
        }
    }
    None
}
fn value(key: &str) -> Option<String> {
    reg(&key.encode_utf16().chain([0]).collect::<Vec<_>>())
}
fn fields(p: &Path) -> Option<HashMap<String, String>> {
    if !allowed(p) || fs::metadata(p).ok()?.len() > 1048576 {
        return None;
    }
    let mut out = HashMap::new();
    let mut bytes = Vec::new();
    fs::File::open(p)
        .ok()?
        .take(1048576)
        .read_to_end(&mut bytes)
        .ok()?;
    for line in String::from_utf8_lossy(&bytes).lines() {
        let Some((name, value)) = line.split_once('=') else {
            continue;
        };
        let name = name.trim().to_ascii_lowercase();
        if !matches!(
            name.as_str(),
            "numvcpus" | "memsize" | "snapshot.numsnapshots"
        ) && !name.ends_with(".filename")
            && !name.ends_with(".present")
            && !name.ends_with(".connectiontype")
        {
            continue;
        }
        let Some(val) = value
            .trim()
            .strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
        else {
            continue;
        };
        if val.contains(char::REPLACEMENT_CHARACTER) {
            continue;
        }
        if out.insert(name, val.to_owned()).is_some() {
            return None;
        }
    }
    Some(out)
}
fn log_time(t: &str) -> Option<u64> {
    if !t.ends_with('Z') {
        return None;
    }
    let mut a = t
        .split(|c: char| !c.is_ascii_digit())
        .map(|s| s.parse::<u16>().ok());
    let st = SYSTEMTIME {
        wYear: a.next()??,
        wMonth: a.next()??,
        wDay: a.next()??,
        wHour: a.next()??,
        wMinute: a.next()??,
        wSecond: a.next()??,
        ..Default::default()
    };
    let mut f = FILETIME::default();
    (unsafe { SystemTimeToFileTime(&st, &mut f) } != 0)
        .then_some((f.dwHighDateTime as u64) << 32 | f.dwLowDateTime as u64)
}
fn mode(p: &Path, procs: &[(u32, u64)]) -> Option<(&'static str, u32, u64)> {
    let log = p.parent()?.join("vmware.log");
    if !allowed(&log) {
        return None;
    }
    let mut matched = None;
    for l in BufReader::new(fs::File::open(log).ok()?.take(4 * 1048576))
        .lines()
        .take(4000)
    {
        let l = l.ok()?;
        if l.contains("Log for VMware") && l.contains("pid=") {
            let id = l
                .split_once("pid=")?
                .1
                .split(|c: char| !c.is_ascii_digit())
                .next()?
                .parse::<u32>()
                .ok()?;
            let time = log_time(l.split_whitespace().next()?)?;
            matched = procs
                .iter()
                .find(|(pid, b)| *pid == id && b.abs_diff(time) < 120 * 10_000_000);
        }
        if let Some((_, suffix)) = l.split_once("Monitor Mode:") {
            let &(id, birth) = matched?;
            let name = match suffix.split_whitespace().next()? {
                "ULM" => "ULM",
                "CPL0" => "CPL0",
                _ => return None,
            };
            return Some((name, id, birth));
        }
    }
    None
}
#[cfg(test)]
#[test]
fn b08_log_identity() {
    let base = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!(
            "vm-test-{}",
            hacknyang_boost::session::stamp().unwrap()
        ));
    fs::create_dir(&base).unwrap();
    let p = base.join("same.vmx");
    let stamp = "2026-12-31T00:00:00.000Z";
    let time = log_time(stamp).unwrap();
    for label in ["ULM", "CPL0", "invalid"] {
        fs::write(
            base.join("vmware.log"),
            format!("{stamp} Log for VMware pid=321\nMonitor Mode: {label}"),
        )
        .unwrap();
        assert!(mode(&p, &[]).is_none());
        assert!(mode(&p, &[(321, time + 121 * 10_000_000)]).is_none());
        assert!(mode(&p, &[(1, time)]).is_none());
        assert_eq!(
            mode(&p, &[(321, time)]).map(|r| r.0),
            (label != "invalid").then_some(label)
        );
    }
}
fn volume(p: &Path) -> String {
    p.to_string_lossy().chars().take(2).collect()
}
fn details(s: &mut String, p: &Path, runner: &Path, procs: &[(u32, u64)]) -> Option<()> {
    if !p.extension()?.eq_ignore_ascii_case("vmx") {
        return None;
    }

    let data = fields(p)?;
    let num = |key: &str| {
        data.get(key)
            .and_then(|v| v.parse::<u32>().ok())
            .map_or("미확인".into(), |v| v.to_string())
    };
    let _ = writeln!(
        s,
        "구성 {} vCPU    {} MiB    VMX 볼륨 {}",
        num("numvcpus"),
        num("memsize"),
        volume(p)
    );
    for (k, v) in &data {
        if k.starts_with("ethernet")
            && k.ends_with(".connectiontype")
            && matches!(v.as_str(), "nat" | "bridged" | "hostonly" | "custom")
        {
            let _ = writeln!(s, "  가상 연결  {v}");
        }
        let Some(slot) = k.strip_suffix(".filename") else {
            continue;
        };
        if !["scsi", "nvme", "ide", "sata"].iter().any(|a| {
            slot.strip_prefix(a)
                .is_some_and(|d| d.chars().all(|c| c.is_ascii_digit() || c == ':'))
        }) || !v.to_ascii_lowercase().ends_with(".vmdk")
            || !data
                .get(&format!("{slot}.present"))
                .is_some_and(|v| v.eq_ignore_ascii_case("true"))
        {
            continue;
        }
        let disk = p.parent()?.join(v);
        if allowed(&disk)
            && let Ok(meta) = fs::metadata(&disk)
        {
            let _ = writeln!(
                s,
                "  {slot}    VMDK 볼륨 {}    참조 파일 길이 {} 바이트",
                volume(&disk),
                meta.len()
            );
        } else {
            s.push_str("  VMDK 위치 또는 크기 확인 불가\n")
        }
    }
    let snap = fields(&p.with_extension("vmsd"))
        .and_then(|v| v.get("snapshot.numsnapshots")?.parse::<u32>().ok());
    let official = super::run(
        Command::new(runner)
            .args(["-T", "ws", "listSnapshots"])
            .arg(p),
    )
    .and_then(|v| {
        v.lines()
            .next()?
            .strip_prefix("Total snapshots: ")?
            .trim()
            .parse::<u32>()
            .ok()
    });
    for (source, n) in [("VMSD 기록", snap), ("공식 목록", official)] {
        let _ = writeln!(
            s,
            "  {source} 스냅샷 {}",
            n.map(|n| format!("{n}개")).unwrap_or("미확인".into())
        );
    }
    let (name, pid, birth) = mode(p, procs)?;
    let status =
        super::scheduling(&format!("{pid} {birth}")).unwrap_or_else(|| "  현재 제한 미확인".into());
    let _ = writeln!(s, "  Monitor Mode  {name}    PID·생성 시각 대조\n{status}");
    Some(())
}
fn version(raw: &str) -> Option<String> {
    let mut parts = raw.split('.');
    let [a, b, c, d] = [parts.next()?, parts.next()?, parts.next()?, parts.next()?];
    if parts.next().is_some() || !raw.bytes().all(|v| v.is_ascii_digit() || v == b'.') {
        return None;
    }
    Some(format!(
        "{}.{}.{}.{}",
        a.parse::<u16>().ok()?,
        b.parse::<u16>().ok()?,
        c.parse::<u16>().ok()?,
        d.parse::<u32>().ok()?
    ))
}
#[test]
fn version_only() {
    assert_eq!(
        version("17.6.3.24583834").as_deref(),
        Some("17.6.3.24583834")
    );
    for s in ["", "17.1.1.1\n개인", "17.2.3.4.5", "VM.exe"] {
        assert!(version(s).is_none())
    }
}
pub fn read(present: bool, mut summary: Option<&mut super::Environment>) -> String {
    if !present || std::env::var_os("BOOST_TEST_NO_VM").is_some() {
        return "설치 정보 없음 · 일반 PC 진단 유지\n".into();
    }
    let Some(root) = value("InstallPath") else {
        return "설치 정보 없음 또는 조회 제한 · 일반 PC 진단 유지\n".into();
    };
    let version = value("ProductVersion")
        .and_then(|s| version(&s))
        .unwrap_or("미확인".into());
    if let Some(e) = summary.as_deref_mut() {
        e.version = Some(version.clone())
    }
    let mut s = format!("설치 버전  {version}\n");
    let runner = PathBuf::from(root).join("vmrun.exe");
    let procs = crate::collect::vm_hosts().ok();
    if let Some(rows) = &procs {
        let _ = writeln!(s, "호스트 VM 프로세스 {}개", rows.len());
    }
    if !allowed(&runner)
        || ![
            super::known(&windows_sys::Win32::UI::Shell::FOLDERID_ProgramFiles),
            super::known(&windows_sys::Win32::UI::Shell::FOLDERID_ProgramFilesX86),
        ]
        .into_iter()
        .flatten()
        .any(|dir| runner.starts_with(dir))
    {
        s.push_str("공식 도구 경로 확인 불가\n");
        return s;
    }
    let Some(list) = super::run(Command::new(&runner).args(["-T", "ws", "list"])) else {
        s.push_str("공식 목록 확인 불가\n");
        return s;
    };
    let mut lines = list.lines();
    let count = lines
        .next()
        .and_then(|h| h.strip_prefix("Total running VMs: ")?.trim().parse().ok());
    let files = lines.collect::<Vec<_>>();
    if count != Some(files.len()) {
        s.push_str("목록 불일치\n");
        return s;
    }
    if let Some(e) = summary {
        e.running = count;
        for f in files.iter().take(64) {
            if super::cancelled() {
                break;
            }
            let p = Path::new(f);
            if allowed(p) && p.extension().is_some_and(|x| x.eq_ignore_ascii_case("vmx")) {
                match mode(p, procs.as_deref().unwrap_or_default()) {
                    Some(("ULM", ..)) => e.ulm += 1,
                    Some(("CPL0", ..)) => e.cpl += 1,
                    _ => {}
                }
            }
        }
        return s;
    }
    let _ = writeln!(s, "공식 실행 목록  {}대", files.len());
    let mut sums = (0u64, 0u64, 0usize);
    for (i, file) in files.iter().take(64).enumerate() {
        if super::cancelled() {
            break;
        }
        let path = Path::new(file);
        if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("vmx"))
            && let Some(data) = fields(path)
        {
            let num = |key: &str| data.get(key)?.parse::<u32>().ok().filter(|x| *x != 0);
            if let (Some(c), Some(m)) = (num("numvcpus"), num("memsize")) {
                sums.0 += c as u64;
                sums.1 += m as u64;
                sums.2 += 1;
            }
        }
        let _ = write!(s, "VM {}    ", i + 1);
        if details(
            &mut s,
            Path::new(file),
            &runner,
            procs.as_deref().unwrap_or_default(),
        )
        .is_none()
        {
            s.push_str("세부 정보 일부 미확인 · 구성 또는 현재 로그 연결 불가\n");
        }
    }
    if sums.2 > 0 {
        let _ = writeln!(
            s,
            "설정 확인 {}대 합계  {} vCPU · {} MiB (호스트 실사용량과 다릅니다.)",
            sums.2, sums.0, sums.1
        );
    }
    s.push_str("게스트 CPU 대기와 내부 여유 공간, 가상 논리 용량은 미확인입니다.\n");
    if files.len() > 64 {
        s.push_str("세부 표시는 앞 64대까지입니다.\n");
    }
    s.push_str(
        "참조 파일은 전체 체인 용량과 다를 수 있어요. 스냅샷 수만으로 지연을 판단하지 않습니다.\n",
    );
    s
}
