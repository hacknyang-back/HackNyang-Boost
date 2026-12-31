use crate::{
    PRODUCT,
    collect::Job,
    model::SECONDS,
    report::{self, Report},
};
use std::{
    cell::RefCell,
    ptr::{null, null_mut},
    sync::mpsc::{self, Receiver, TryRecvError},
    time::Instant,
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Graphics::Gdi::*,
        System::LibraryLoader::GetModuleHandleW,
        UI::{Controls::*, HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
    },
    w,
};
mod paint;
const START: i32 = 101;
const STOP: i32 = 102;
const WHY: i32 = 103;
const TRACE: i32 = 104;
const PREVIEW: i32 = 105;
const BACK: i32 = 106;
const SAVE: i32 = 107;
const MARK: i32 = 108;
const EDIT: i32 = 109;
const HOST: i32 = 110;
const COMPARE: i32 = 111;
const WIDTH: i32 = 752;
const HEIGHT: i32 = 554;
fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
fn child(w: HWND, id: i32) -> HWND {
    unsafe { GetDlgItem(w, id) }
}
fn caption(w: HWND, text: &str) {
    unsafe {
        SetWindowTextW(w, wide(text).as_ptr());
    }
}
fn redraw(w: HWND) {
    unsafe {
        InvalidateRect(w, null(), 0);
    }
}
fn scale(w: HWND) -> f64 {
    let mut r = RECT::default();
    unsafe {
        GetClientRect(w, &mut r);
    }
    (r.right as f64 / WIDTH as f64)
        .min(r.bottom as f64 / HEIGHT as f64)
        .max(0.1)
}
fn place(w: HWND, id: i32, x: i32, y: i32, dx: i32, dy: i32) {
    let s = scale(w);
    let px = |a| (a as f64 * s).round() as i32;
    unsafe {
        let h = child(w, id);
        MoveWindow(h, px(x), px(y), px(dx), px(dy), 1);
        ShowWindow(h, SW_SHOWNA);
    }
}
#[derive(Default, PartialEq, Clone, Copy)]
enum Page {
    #[default]
    Home,
    Active,
    Result,
    Why,
    Trace,
    Preview,
    Host,
    Compare,
}
#[derive(Default)]
struct State {
    page: Page,
    host: String,
    history: crate::compare::History,
    comparison: String,
    query: Option<Receiver<String>>,
    job: Option<Job>,
    started: Option<Instant>,
    marks: Vec<f64>,
    remaining: u32,
    tick: Option<Instant>,
    delay: f64,
    stopping: bool,
    report: Option<Report>,
    notice: String,
    font: HFONT,
    saving: Option<Receiver<std::io::Result<String>>>,
}
thread_local! {static STATE:RefCell<State>=RefCell::new(State::default());}

impl State {
    fn status(&self) -> String {
        match self.page {
            Page::Active if self.stopping => "중단하는 중".into(),
            Page::Active if self.started.is_none() => "첫 표본을 준비하고 있어요".into(),
            Page::Active => format!(
                "{}초 남음   ·   표시 {}회",
                self.remaining,
                self.marks.len()
            ),
            Page::Host => "호스트 상세 진단".into(),
            Page::Compare => "최근 세 회차 비교".into(),
            Page::Home => "1분 진단".into(),
            Page::Result => self.report.as_ref().unwrap().verdict.title.clone(),
            Page::Why => "판단 근거와 수집 품질".into(),
            Page::Trace => "초 단위 전체 기록".into(),
            Page::Preview => "공유용 요약 미리보기".into(),
        }
    }
    fn update(&self, w: HWND) {
        caption(w, &format!("{PRODUCT}  ·  {}", self.status()));
        redraw(w);
    }
    fn show(&mut self, w: HWND, page: Page) {
        self.page = page;
        if page == Page::Home || page == Page::Active || page == Page::Result {
            caption(child(w, EDIT), "");
        }
        unsafe {
            for i in START..=COMPARE {
                ShowWindow(child(w, i), SW_HIDE);
            }
            let focus = match page {
                Page::Home => {
                    caption(child(w, START), "지금 느려요");
                    place(w, START, 119, 399, 275, 57);
                    place(w, HOST, 407, 399, 226, 57);
                    START
                }
                Page::Active => {
                    place(w, MARK, 149, 395, 289, 57);
                    place(w, STOP, 450, 395, 153, 57);
                    EnableWindow(
                        child(w, MARK),
                        i32::from(self.started.is_some() && !self.stopping),
                    );
                    if self.started.is_some() { MARK } else { STOP }
                }
                Page::Result => {
                    caption(child(w, START), "다시 측정");
                    for (i, id) in [WHY, TRACE, PREVIEW, START].iter().enumerate() {
                        place(w, *id, 30 + i as i32 * 176, 482, 164, 47)
                    }
                    WHY
                }
                Page::Why | Page::Trace | Page::Preview | Page::Host | Page::Compare => {
                    let text = if page == Page::Compare {
                        &self.comparison
                    } else if page == Page::Host {
                        &self.host
                    } else {
                        let r = self.report.as_ref().unwrap();
                        match page {
                            Page::Why => &r.details,
                            Page::Trace => &r.timeline,
                            _ => &r.shared,
                        }
                    };
                    let edit = child(w, EDIT);
                    let font = paint::font(scale(w), 15, false);
                    SendMessageW(edit, WM_SETFONT, font as usize, 0);
                    if !self.font.is_null() {
                        DeleteObject(self.font);
                    }
                    self.font = font;
                    caption(edit, &text.replace('\n', "\r\n"));
                    SendMessageW(edit, EM_SETSEL, 0, 0);
                    place(w, EDIT, 30, 103, 692, 330);
                    caption(
                        child(w, BACK),
                        if page == Page::Host && self.report.is_none() {
                            "처음으로"
                        } else if page == Page::Host {
                            "판단 근거로"
                        } else {
                            "결과로 돌아가기"
                        },
                    );
                    place(w, BACK, 30, 482, 156, 47);
                    EnableWindow(child(w, BACK), i32::from(self.query.is_none()));
                    if page == Page::Why {
                        place(w, COMPARE, 294, 482, 210, 47);
                        place(w, HOST, 516, 482, 206, 47);
                    }
                    if page == Page::Preview {
                        place(w, SAVE, 516, 482, 206, 47);
                    }
                    BACK
                }
            };
            self.update(w);
            SetFocus(child(w, focus));
        }
    }
    fn command(&mut self, w: HWND, id: i32) {
        match (self.page, id) {
            (Page::Why, COMPARE) => {
                self.comparison = self.history.display();
                self.show(w, Page::Compare);
            }
            (Page::Home | Page::Why, HOST) if self.query.is_none() => {
                self.host = "Windows와 연결된 장치를 확인하고 있습니다. 잠시 기다려 주세요.".into();
                let (tx, rx) = mpsc::sync_channel(1);
                self.query = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(crate::host::read());
                });
                self.show(w, Page::Host);
                unsafe {
                    SetTimer(w, 3, 150, None);
                }
            }
            (Page::Host, BACK | 2) if self.query.is_none() => {
                self.show(
                    w,
                    if self.report.is_some() {
                        Page::Why
                    } else {
                        Page::Home
                    },
                );
            }
            (Page::Home | Page::Result, START) => {
                if self.saving.is_some() {
                    return;
                }
                match Job::start() {
                    Ok(job) => {
                        self.job = Some(job);
                        self.started = None;
                        self.stopping = false;
                        self.marks.clear();
                        self.remaining = SECONDS;
                        self.delay = 0.;
                        self.tick = None;
                        self.notice.clear();
                        self.report = None;
                        self.show(w, Page::Active);
                        unsafe {
                            SetTimer(w, 1, 100, None);
                        }
                    }
                    Err(_) => {
                        self.notice = "수집기를 시작할 수 없습니다. 다시 시도해 주세요.".into();
                        self.show(w, Page::Home);
                    }
                }
            }
            (Page::Active, MARK) if !self.stopping => {
                if let Some(t) = self.started {
                    let elapsed = t.elapsed().as_secs_f64();
                    if elapsed < SECONDS as f64 && self.marks.len() < 600 {
                        self.marks.push(elapsed);
                        self.update(w);
                    }
                }
            }
            (Page::Active, STOP | 2) => {
                self.stopping = true;
                if let Some(job) = &self.job {
                    job.cancel()
                }
                self.update(w);
            }
            (Page::Result, WHY) => self.show(w, Page::Why),
            (Page::Result, TRACE) => self.show(w, Page::Trace),
            (Page::Result, PREVIEW) => {
                self.notice.clear();
                self.show(w, Page::Preview)
            }
            (Page::Trace | Page::Preview | Page::Why | Page::Compare, BACK | 2)
                if self.saving.is_none() =>
            {
                self.show(w, Page::Result)
            }
            (Page::Preview, SAVE) if self.saving.is_none() => {
                let summary = self.report.as_ref().unwrap().shared.clone();
                let (tx, rx) = mpsc::sync_channel(1);
                self.saving = Some(rx);
                std::thread::spawn(move || {
                    let _ = tx.send(report::save(&summary));
                });
                self.notice = "요약 저장 중".into();
                redraw(w);
                unsafe {
                    SetTimer(w, 2, 100, None);
                }
            }
            _ => {}
        }
    }
    fn timer(&mut self, w: HWND, id: usize) {
        if id == 3 {
            if let Some(rx) = &self.query {
                self.host = match rx.try_recv() {
                    Ok(s) => s,
                    Err(TryRecvError::Empty) => return,
                    _ => "조회 실패".into(),
                };
                self.query = None;
                unsafe {
                    KillTimer(w, 3);
                }
                if self.page == Page::Host {
                    self.show(w, Page::Host);
                }
            }
            return;
        }
        if id == 2 {
            let Some(rx) = &self.saving else { return };
            self.notice = match rx.try_recv() {
                Err(TryRecvError::Empty) => return,
                Ok(Ok(name)) => format!("실행 파일 옆에 저장했어요.   {name}"),
                _ => "저장하지 못했습니다. 폴더 쓰기 권한과 여유 공간을 확인하세요.".into(),
            };
            self.saving = None;
            unsafe {
                KillTimer(w, 2);
            }
            redraw(w);
            return;
        }
        let Some(job) = &self.job else { return };
        if let Some(t) = self.tick.replace(Instant::now()) {
            self.delay = self.delay.max(t.elapsed().as_secs_f64() * 1000. - 100.);
        }
        if self.started.is_none()
            && let Ok(t) = job.ready.try_recv()
        {
            self.started = Some(t);
            unsafe {
                EnableWindow(child(w, MARK), 1);
                SetFocus(child(w, MARK));
            }
            self.update(w);
        }
        if let Some(t) = self.started {
            let remaining = SECONDS.saturating_sub(t.elapsed().as_secs() as u32);
            if self.remaining != remaining {
                self.remaining = remaining;
                self.update(w);
            }
        }
        let result = job.result.try_recv();
        if matches!(result, Err(TryRecvError::Empty)) {
            return;
        }
        unsafe {
            KillTimer(w, 1);
        }
        self.job = None;
        if !self.stopping
            && let Ok(mut run) = result
        {
            run.marks = std::mem::take(&mut self.marks);
            run.ui_delay = self.delay;
            self.history.record(&run);
            self.report = Some(Report::new(run));
            self.show(w, Page::Result);
        } else {
            self.notice = if self.stopping {
                "측정을 중단했습니다. 기록은 저장하지 않았어요."
            } else {
                "수집이 종료되었습니다. 다시 시도해 주세요."
            }
            .into();
            self.show(w, Page::Home);
        }
    }
}
fn controls(w: HWND) {
    unsafe {
        for (i, title) in [
            "지금 느려요",
            "중단",
            "판단 근거",
            "전체 기록",
            "공유용 요약",
            "결과로 돌아가기",
            "요약 파일 저장",
            "방금 끊겼어요",
            "",
            "호스트 상세 진단",
            "최근 세 회차 비교",
        ]
        .iter()
        .enumerate()
        {
            let id = START + i as i32;
            let (class, style) = if id == EDIT {
                (
                    w!("EDIT"),
                    WS_VSCROLL | (ES_READONLY | ES_MULTILINE | ES_AUTOVSCROLL) as u32,
                )
            } else {
                (w!("BUTTON"), BS_OWNERDRAW as u32)
            };
            let c = CreateWindowExW(
                0,
                class,
                wide(title).as_ptr(),
                WS_CHILD | WS_TABSTOP | style,
                0,
                0,
                1,
                1,
                w,
                id as HMENU,
                GetModuleHandleW(null()),
                null(),
            );
            if id == EDIT {
                SendMessageW(c, EM_SETLIMITTEXT, 4 * 1024 * 1024, 0);
            }
        }
    }
}
fn resize(w: HWND, x: i32, y: i32, dpi: u32) {
    unsafe {
        let mut mi = MONITORINFO {
            cbSize: size_of::<MONITORINFO>() as u32,
            ..Default::default()
        };
        GetMonitorInfoW(
            MonitorFromPoint(POINT { x, y }, MONITOR_DEFAULTTONEAREST),
            &mut mi,
        );
        let r = mi.rcWork;
        let mut border = RECT::default();
        AdjustWindowRectExForDpi(&mut border, STYLE, 0, 0, dpi);
        let bx = border.right - border.left;
        let by = border.bottom - border.top;
        let s = (dpi as f64 / 96.)
            .min((r.bottom - r.top - by - 8) as f64 / HEIGHT as f64)
            .min((r.right - r.left - bx - 8) as f64 / WIDTH as f64);
        let dx = (WIDTH as f64 * s) as i32 + bx;
        let dy = (HEIGHT as f64 * s) as i32 + by;
        let (left, top) = if x == 0 && y == 0 {
            ((r.left + r.right - dx) / 2, (r.top + r.bottom - dy) / 2)
        } else {
            (
                x.min(r.right - dx).max(r.left),
                y.min(r.bottom - dy).max(r.top),
            )
        };
        SetWindowPos(
            w,
            null_mut(),
            left,
            top,
            dx,
            dy,
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}
const STYLE: u32 = WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN;
unsafe extern "system" fn window(w: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // 컨트롤 메시지가 동기적으로 재진입할 수 있어 상태 변경 중에는 중복 처리를 건너뛴다.
    unsafe {
        match msg {
            WM_ERASEBKGND => 1,
            WM_DEVICECHANGE if wp == 7 => {
                // DBT_DEVNODES_CHANGED
                STATE.with(|s| {
                    if let Ok(a) = s.try_borrow()
                        && let Some(j) = &a.job
                    {
                        j.device_changed();
                    }
                });
                0
            }
            WM_PAINT => {
                paint::window(w);
                0
            }
            WM_DRAWITEM if lp != 0 => {
                paint::button(&*(lp as *const DRAWITEMSTRUCT));
                1
            }
            WM_COMMAND | WM_TIMER => {
                STATE.with(|s| {
                    if let Ok(mut a) = s.try_borrow_mut() {
                        if msg == WM_COMMAND && wp >> 16 == 0 {
                            a.command(w, wp as i32)
                        } else if msg == WM_TIMER {
                            a.timer(w, wp)
                        }
                    }
                });
                0
            }
            WM_DPICHANGED => {
                let r = &*(lp as *const RECT);
                resize(w, r.left, r.top, wp as u16 as u32);
                STATE.with(|s| {
                    if let Ok(mut a) = s.try_borrow_mut() {
                        let page = a.page;
                        a.show(w, page)
                    }
                });
                0
            }
            WM_CLOSE => {
                let close = STATE.with(|s| s.try_borrow().is_ok_and(|a| a.saving.is_none()));
                if close {
                    DestroyWindow(w);
                }
                0
            }
            WM_DESTROY => {
                KillTimer(w, 1);
                KillTimer(w, 2);
                STATE.with(|s| {
                    if let Ok(mut a) = s.try_borrow_mut() {
                        a.job = None;
                        if !a.font.is_null() {
                            DeleteObject(a.font);
                            a.font = null_mut();
                        }
                    }
                });
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(w, msg, wp, lp),
        }
    }
}
pub fn run() {
    unsafe {
        let module = GetModuleHandleW(null());
        let class = w!("HackNyangBoostLocal");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(window),
            hInstance: module,
            hIcon: LoadIconW(module, 1 as _),
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            lpszClassName: class,
            ..Default::default()
        };
        RegisterClassW(&wc);
        let w = CreateWindowExW(
            0,
            class,
            wide(PRODUCT).as_ptr(),
            STYLE,
            0,
            0,
            WIDTH,
            HEIGHT,
            null_mut(),
            null_mut(),
            module,
            null(),
        );
        if w.is_null() {
            return;
        }
        resize(w, 0, 0, GetDpiForWindow(w));
        controls(w);
        STATE.with(|s| s.borrow_mut().show(w, Page::Home));
        ShowWindow(w, SW_SHOWNORMAL);
        SetFocus(child(w, START));
        UpdateWindow(w);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
                SendMessageW(w, WM_COMMAND, 2, 0);
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == VK_RETURN as usize {
                let id = GetDlgCtrlID(GetFocus());
                if (START..EDIT).contains(&id) || id == HOST || id == COMPARE {
                    SendMessageW(w, WM_COMMAND, id as usize, 0);
                    continue;
                }
            }
            if IsDialogMessageW(w, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
    }
}
