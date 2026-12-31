//! 실제 Windows 조회에서 VMware 설치와 프로세스 검색 조건만 격리한다.
#[test]
fn inventory_without_vmware() {
    use std::{path::PathBuf, process::Command};
    let mut dir = [0u16; 1024];
    let n = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemDirectoryW(
            dir.as_mut_ptr(),
            dir.len() as u32,
        )
    } as usize;
    assert!(n > 0 && n < dir.len());
    let sys = PathBuf::from(String::from_utf16(&dir[..n]).unwrap());
    let shell = sys.join(r"WindowsPowerShell\v1.0");
    let script = include_str!("../src/host.ps1")
        .trim_start_matches('\u{feff}')
        .replace(r"VMware, Inc.\VMware Workstation", "Boost-Test-Absent-VM")
        .replace("^vmware-vmx(", "^vmware-nonexistent-boost-test(")
        .lines()
        .map(|line| {
            if line.contains("& $runner") {
                "throw '도구 실행 경로 진입 금지'"
            } else {
                line
            }
        })
        .collect::<Vec<_>>()
        .join("\n");
    assert!(!script.contains("& $runner"));
    let result = Command::new(shell.join("powershell.exe"))
        .current_dir(sys)
        .env("PSModulePath", shell.join("Modules"))
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    assert!(result.status.success());
    let data = String::from_utf8(result.stdout).unwrap();
    for token in [
        "설치 정보 없음 · 일반 PC 진단 유지",
        "VM 호스트    조회 대상 없음",
        "Windows 메모리",
        "프로세스별 전용 상주",
        "조회 완료",
    ] {
        assert!(data.contains(token), "필수 항목 누락  {token}");
    }
}
