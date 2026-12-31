#![windows_subsystem = "windows"]
use windows_sys::Win32::{System::ProcessStatus::*, UI::WindowsAndMessaging::*};

fn main() {
    let mut info = PERFORMANCE_INFORMATION::default();
    let size = size_of_val(&info) as u32;
    let label = if unsafe { K32GetPerformanceInfo(&mut info, size) } != 0 {
        format!(
            "가용 메모리 {} MiB · 읽기 전용",
            info.PhysicalAvailable * info.PageSize / 1048576
        )
    } else {
        "메모리 확인 불가".into()
    };
    let msg: Vec<u16> = label.encode_utf16().chain([0]).collect();
    unsafe {
        MessageBoxW(
            std::ptr::null_mut(),
            msg.as_ptr(),
            windows_sys::w!("부스트냥 · 환경 확인"),
            MB_OK,
        );
    }
}
