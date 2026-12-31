use super::*;
use std::{
    os::windows::process::CommandExt,
    process::Command,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{
            Diagnostics::ToolHelp::*, Power::*, Registry::*,
            SystemInformation::GetSystemDirectoryW, Threading::*,
        },
    },
    core::GUID,
    w,
};

pub(super) struct Windows;
fn uuid(g: GUID) -> u128 {
    (g.data1 as u128) << 96
        | (g.data2 as u128) << 80
        | (g.data3 as u128) << 64
        | u64::from_be_bytes(g.data4) as u128
}
pub fn active_scheme() -> Result<u128> {
    let mut p = null_mut();
    unsafe {
        if PowerGetActiveScheme(null_mut(), &mut p) != 0 || p.is_null() {
            return Err("현재 계획 조회 실패");
        }
        let v = uuid(*p);
        LocalFree(p.cast());
        Ok(v)
    }
}
pub fn schemes() -> Result<Vec<u128>> {
    let mut list = Vec::new();
    for i in 0..1024 {
        let mut guid = GUID::from_u128(0);
        let mut bytes = 16;
        let rc = unsafe {
            PowerEnumerate(
                null_mut(),
                null(),
                null(),
                ACCESS_SCHEME,
                i,
                (&raw mut guid).cast(),
                &mut bytes,
            )
        };
        match rc {
            ERROR_NO_MORE_ITEMS => return Ok(list),
            0 if bytes == 16 => list.push(uuid(guid)),
            _ => return Err("계획 열거 실패"),
        }
    }
    Err("계획 수 초과")
}
pub fn inspect_t01(target: u128) -> Result<Plan> {
    let before = active_scheme()?;
    let p = Plan {
        before: Setting::Scheme(before),
        after: Setting::Scheme(target),
    };
    if !p.valid() {
        return Err("이미 같은 계획");
    }
    if Windows.read(&p)? != p.before {
        return Err("계획 변경 충돌");
    }
    Ok(p)
}
fn policy() -> Result<()> {
    for name in [
        w!("SYSTEM\\CurrentControlSet\\Control\\Power\\PowerThrottling"),
        w!("SOFTWARE\\Policies\\Microsoft\\Windows\\System\\Power"),
    ] {
        let mut val = 0u32;
        let mut size = 4;
        let rc = unsafe {
            RegGetValueW(
                HKEY_LOCAL_MACHINE,
                name,
                w!("PowerThrottlingOff"),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&raw mut val).cast(),
                &mut size,
            )
        };
        if rc != ERROR_FILE_NOT_FOUND && (rc != 0 || val != 0) {
            return Err("전역 정책 또는 조회 제한");
        }
    }
    Ok(())
}
fn vm_path() -> Result<PathBuf> {
    let mut path = [0u16; 1024];
    let mut bytes = size_of_val(&path) as u32;
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\VMware, Inc.\\VMware Workstation"),
            w!("InstallPath"),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6432KEY,
            null_mut(),
            path.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if rc != 0 || bytes < 4 {
        return Err("설치 경로 미확인");
    }
    let root = PathBuf::from(
        String::from_utf16(&path[..bytes as usize / 2 - 1]).map_err(|_| "경로 인코딩")?,
    );
    let binary = root.join("x64").join("vmware-vmx.exe");
    if !matches!(binary.components().next(),Some(std::path::Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
    {
        return Err("로컬 경로만 지원");
    }
    safe_dir(binary.parent().ok_or("경로 오류")?)?;
    Ok(binary)
}
struct Owned(HANDLE);
impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
fn verify_running(exe: &Path) -> Result<()> {
    let raw = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if raw == INVALID_HANDLE_VALUE {
        return Err("프로세스 목록 실패");
    }
    let snap = Owned(raw);
    let mut e = PROCESSENTRY32W {
        dwSize: size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    if unsafe { Process32FirstW(snap.0, &mut e) } == 0 {
        return Err("실행 확인 실패");
    }
    let mut found = false;
    loop {
        let n = e
            .szExeFile
            .iter()
            .position(|&c| c == 0)
            .unwrap_or(e.szExeFile.len());
        if String::from_utf16_lossy(&e.szExeFile[..n]).eq_ignore_ascii_case("vmware-vmx.exe") {
            let handle =
                unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, e.th32ProcessID) };
            if handle.is_null() {
                return Err("실행 파일 조회 권한 없음");
            }
            let h = Owned(handle);
            let mut path = [0u16; 2048];
            let mut len = path.len() as u32;
            if unsafe { QueryFullProcessImageNameW(h.0, 0, path.as_mut_ptr(), &mut len) } == 0
                || !String::from_utf16_lossy(&path[..len as usize])
                    .eq_ignore_ascii_case(exe.to_str().ok_or("경로 오류")?)
            {
                return Err("실행 경로 불일치");
            }
            found = true;
        }
        if unsafe { Process32NextW(snap.0, &mut e) } == 0 {
            if unsafe { GetLastError() } != ERROR_NO_MORE_FILES {
                return Err("목록 중단");
            }
            break;
        }
    }
    if !found {
        return Err("실행 대상 없음");
    }
    Ok(())
}
fn powercfg() -> Result<Command> {
    let mut buf = [0; 1024];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err("시스템 경로 오류");
    }
    let sys = PathBuf::from(String::from_utf16(&buf[..n]).map_err(|_| "경로 오류")?);
    let mut cmd = Command::new(sys.join("powercfg.exe"));
    cmd.current_dir(sys)
        .creation_flags(0x08000000)
        .arg("/powerthrottling");
    Ok(cmd)
}
// 확인한 영문 예외 형식만 허용한다. 미확인 로캘, 빈 목록, 다른 상태는 보류한다.
pub(super) fn parse_list(text: &str, exe: &str) -> Result<bool> {
    let mut lines = text.lines().map(str::trim).filter(|s| !s.is_empty());
    if lines.next() != Some("Battery Usage Settings By App")
        || !lines
            .next()
            .is_some_and(|x| x.len() >= 5 && x.bytes().all(|b| b == b'='))
    {
        return Err("목록 형식 미지원");
    }
    let mut seen = false;
    let mut target = false;
    while let Some(line) = lines.next() {
        let app = line.strip_prefix("Application: ").ok_or("대상 형식 불명")?;
        if !app.is_ascii()
            || !Path::new(app).is_absolute()
            || app.contains('/')
            || app.contains("..")
            || app.contains('~')
            || lines.next() != Some("Never On")
        {
            return Err("기존 예외 상태 불명");
        }
        seen = true;
        if app.eq_ignore_ascii_case(exe) {
            if target {
                return Err("대상 중복");
            }
            target = true
        }
    }
    if !seen {
        return Err("빈 목록");
    }
    Ok(target)
}
fn t11() -> Result<Setting> {
    policy()?;
    let exe = vm_path()?;
    verify_running(&exe)?;
    let m = fs::symlink_metadata(&exe).map_err(|_| "대상 없음")?;
    if !m.is_file() || m.file_attributes() & 0x400 != 0 {
        return Err("대상 재검증 실패");
    }
    let output = powercfg()?.arg("list").output().map_err(|_| "목록 실패")?;
    if !output.status.success() || !output.stderr.is_empty() {
        return Err("전력 제한 조회 실패");
    }
    let path = exe
        .to_str()
        .filter(|s| s.is_ascii())
        .ok_or("대상 인코딩 미검증")?;
    let disabled = parse_list(
        std::str::from_utf8(&output.stdout).map_err(|_| "로캘 미검증")?,
        path,
    )?;
    Ok(Setting::Throttle {
        exe,
        size: m.len(),
        modified: m.last_write_time(),
        disabled,
    })
}
pub fn inspect_t11() -> Result<Plan> {
    let before = t11()?;
    let mut after = before.clone();
    if let Setting::Throttle { disabled, .. } = &mut after {
        if *disabled {
            return Err("이미 예외 등록됨");
        }
        *disabled = true
    }
    Ok(Plan { before, after })
}
impl Adapter for Windows {
    fn read(&mut self, p: &Plan) -> Result<Setting> {
        match (&p.before, &p.after) {
            (Setting::Scheme(a), Setting::Scheme(b)) => {
                let available = schemes()?;
                if !available.contains(a) || !available.contains(b) {
                    return Err("원래 계획 또는 시험 계획 소실");
                }
                Ok(Setting::Scheme(active_scheme()?))
            }
            (Setting::Throttle { .. }, Setting::Throttle { .. }) => t11(),
            _ => Err("허용되지 않은 대상"),
        }
    }
    fn set(&mut self, value: &Setting) -> Result<()> {
        match value {
            Setting::Scheme(id) => {
                if !schemes()?.contains(id) {
                    return Err("계획 없음");
                }
                let status = unsafe { PowerSetActiveScheme(null_mut(), &GUID::from_u128(*id)) };
                if status == ERROR_ACCESS_DENIED {
                    return Err("권한 필요");
                }
                if status != 0 {
                    return Err("계획 지정 실패");
                }
            }
            Setting::Throttle { exe, disabled, .. } => {
                let mut expected = value.clone();
                if let Setting::Throttle { disabled: d, .. } = &mut expected {
                    *d = !*d
                }
                if t11()? != expected {
                    return Err("전력 제한 예외 충돌");
                }
                let out = powercfg()?
                    .arg(if *disabled { "disable" } else { "reset" })
                    .arg("/path")
                    .arg(exe)
                    .output()
                    .map_err(|_| "전력 제한 명령 실패")?;
                if !out.status.success() || !out.stderr.is_empty() {
                    return Err("전력 제한 명령 거부");
                }
            }
        }
        Ok(())
    }
}
