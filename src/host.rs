use std::{os::windows::process::CommandExt, path::PathBuf, process::Command};
use windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW;

pub fn system() -> Option<PathBuf> {
    use std::os::windows::ffi::OsStringExt;
    let mut buf = [0; 1024];
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    (n > 0 && n < buf.len()).then(|| PathBuf::from(std::ffi::OsString::from_wide(&buf[..n])))
}
pub fn read() -> String {
    let fail = "호스트 상세 조회 불가 · Windows PowerShell 또는 조회 권한을 확인하세요.";
    let Some(dir) = system() else {
        return fail.into();
    };
    let shell = dir.join(r"WindowsPowerShell\v1.0");
    let script = include_str!("host.ps1").trim_start_matches('\u{feff}');
    let result = Command::new(shell.join("powershell.exe"))
        .current_dir(&dir)
        .env("PSModulePath", shell.join("Modules"))
        .args([
            "-NoLogo",
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            script,
        ])
        .creation_flags(0x08000000)
        .output();
    match result {
        Ok(r) if r.status.success() && !r.stdout.is_empty() => {
            let mut text = String::new();
            for line in String::from_utf8_lossy(&r.stdout).lines() {
                if let Some(pair) = line.strip_prefix("@VM ") {
                    text.push_str(
                        &scheduling(pair).unwrap_or_else(|| "  실행 속도·CPU 배정 미확인".into()),
                    );
                } else {
                    text.push_str(line);
                }
                text.push('\n');
            }
            text
        }
        _ => fail.into(),
    }
}
// CIM 생성 시각은 마이크로초까지 표시된다. 같은 읽기 전용 핸들에서 재검증한다.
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
            "  사용 가능 논리 CPU  {affinity}    실행 속도  {status}\n  현재 프로세스 값입니다. T11 영구 예외 여부는 별도입니다."
        ))
    }
}
#[cfg(test)]
#[test]
fn local_inventory() {
    let text = read();
    for l in text.lines().take_while(|l| !l.contains("시작 앱 등록")) {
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
