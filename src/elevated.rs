//! 별도 승인 빌드의 T01 전용 단기 진입점. 파일 경로나 명령을 인자로 받지 않는다.
use super::*;
use std::{
    os::windows::{
        ffi::OsStrExt,
        io::{FromRawHandle, OwnedHandle},
    },
    ptr::null_mut,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        System::{Power::*, Threading::*},
        UI::{Shell::*, WindowsAndMessaging::*},
    },
    core::w,
};
const SYNCHRONIZE: u32 = 0x0010_0000;
const DENY: &str = "관리자 작업 거부 또는 승인 만료";
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn allowed(id: u128) -> Result<u128> {
    let from = match id {
        HIGH => BALANCED,
        BALANCED => HIGH,
        _ => return Err(DENY),
    };
    if inspect_t01(id)?.before != Setting::Scheme(from)
        || unsafe { PowerSettingAccessCheck(ACCESS_ACTIVE_SCHEME, std::ptr::null()) } != 0
    {
        return Err("전원 정책 또는 현재 값 확인 필요");
    }
    Ok(from)
}
fn live_name(pid: u32, t: u128, id: u128) -> Vec<u16> {
    wide(&format!("Local\\HackNyang-T01-{pid}-{t}-{id}"))
}
fn guard(h: HANDLE) -> Result<OwnedHandle> {
    if h.is_null() {
        Err(DENY)
    } else {
        Ok(unsafe { OwnedHandle::from_raw_handle(h) })
    }
}
pub(super) fn set_one(id: u128) -> Result<()> {
    allowed(id)?;
    let status = native::Windows.set(&Setting::Scheme(id));
    if status != Err("권한 필요") {
        return status;
    }
    allowed(id)?;
    let pid = std::process::id();
    let t = session::stamp()?;
    let seal = vault::protect(format!("T01:{pid}:{t}:{id}").as_bytes(), true)?;
    let hex = seal.iter().map(|b| format!("{b:02x}")).collect::<String>();
    let path = std::env::current_exe().map_err(|_| DENY)?;
    safe_dir(path.parent().ok_or(DENY)?)?;
    let exe = path
        .as_os_str()
        .encode_wide()
        .chain([0])
        .collect::<Vec<_>>();
    let args = wide(&format!("--confirm-t01 {hex}"));
    unsafe {
        if IsUserAnAdmin() != 0
            || MessageBoxW(
                null_mut(),
                w!(
                    "Windows가 일반 권한의 요청을 거부했습니다. 같은 전원 계획 한 건에만 관리자 권한을 요청할까요?"
                ),
                w!("부스트냥 · T01"),
                MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
            ) != IDYES
        {
            return Err(DENY);
        }
        let h = CreateEventW(std::ptr::null(), 0, 1, live_name(pid, t, id).as_ptr());
        let _event = guard(h)?;
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return Err(DENY);
        }
        let mut op = SHELLEXECUTEINFOW {
            cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
            fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI,
            lpVerb: w!("runas"),
            lpFile: exe.as_ptr(),
            lpParameters: args.as_ptr(),
            nShow: SW_SHOWNORMAL,
            ..Default::default()
        };
        if ShellExecuteExW(&mut op) == 0 {
            return Err(DENY);
        }
        let _child = guard(op.hProcess)?;
        let mut code = 1;
        if WaitForSingleObject(op.hProcess, INFINITE) != WAIT_OBJECT_0
            || GetExitCodeProcess(op.hProcess, &mut code) == 0
            || code != 0
        {
            return Err(DENY);
        }
    }
    Ok(())
}
fn parse(arg: &str) -> Result<(u32, u128, u128)> {
    if arg.len() > 4096
        || !arg.len().is_multiple_of(2)
        || !arg.bytes().all(|c| c.is_ascii_hexdigit())
    {
        return Err(DENY);
    }
    let bytes = (0..arg.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&arg[i..i + 2], 16))
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| DENY)?;
    let plain = String::from_utf8(vault::protect(&bytes, false)?).map_err(|_| DENY)?;
    let parts = plain.split(':').collect::<Vec<_>>();
    let ["T01", p, t, n] = parts[..] else {
        return Err(DENY);
    };
    Ok((
        p.parse().map_err(|_| DENY)?,
        t.parse().map_err(|_| DENY)?,
        n.parse().map_err(|_| DENY)?,
    ))
}
pub fn helper(arg: &str) -> Result<()> {
    let (pid, t, id) = parse(arg)?;
    let fresh = || {
        session::stamp()
            .ok()
            .and_then(|now| now.checked_sub(t))
            .is_some_and(|age| age < 120_000_000_000)
    };
    unsafe {
        if IsUserAnAdmin() == 0 || !fresh() {
            return Err(DENY);
        }
        let parent = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION | SYNCHRONIZE, 0, pid);
        let _owner = guard(parent)?;
        let mut name = [0u16; 32768];
        let mut size = name.len() as u32;
        if QueryFullProcessImageNameW(parent, 0, name.as_mut_ptr(), &mut size) == 0
            || !std::env::current_exe()
                .map_err(|_| DENY)?
                .as_os_str()
                .encode_wide()
                .eq(name[..size as usize].iter().copied())
        {
            return Err(DENY);
        }
        let event = OpenEventW(SYNCHRONIZE, 0, live_name(pid, t, id).as_ptr());
        let _guard = guard(event)?;
        if WaitForSingleObject(event, 0) != WAIT_OBJECT_0 {
            return Err(DENY);
        }
        let from = allowed(id)?;
        let body = wide(&format!(
            "현재 {} → {} 한 건을 승인하시겠습니까?\n발열과 전력 사용량이 바뀔 수 있습니다.\n원복은 균형 조정 계획을 다시 선택하세요.",
            label(from),
            label(id)
        ));
        if MessageBoxW(
            null_mut(),
            body.as_ptr(),
            w!("부스트냥 · 관리자 최종 확인"),
            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
        ) != IDYES
            || !fresh()
            || WaitForSingleObject(parent, 0) != WAIT_TIMEOUT
        {
            return Err(DENY);
        }
        allowed(id)?;
        native::Windows.set(&Setting::Scheme(id))?;
        if active_scheme()? != id {
            return Err(DENY);
        }
    }
    Ok(())
}
#[test]
fn forged_ticket() {
    for x in ["", "abcd", "--path", "00", "T11:12", "902"] {
        assert!(parse(x).is_err());
    }
}
