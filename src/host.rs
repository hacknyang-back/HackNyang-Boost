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
            String::from_utf8_lossy(&r.stdout).replace('\r', "")
        }
        _ => fail.into(),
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
