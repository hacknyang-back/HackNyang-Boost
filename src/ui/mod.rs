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
mod layout;
mod tools;
mod tune;
use tools::{ALIAS, INPUT, WORK};
mod paint;
const SCAN_READY: u32 = WM_APP + 41;
const MORE: i32 = 117;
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
const GUIDE: i32 = 112;
const POWER: i32 = 113;
const APPLY: i32 = 114;
const RESTORE: i32 = 115;
const APPROVE: i32 = 116;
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
    Work,
    Settings,
    Capacity,
    Build,
    Effect,
    Space,
    Groups,
    Task,
    Active,
    Result,
    Why,
    Trace,
    Preview,
    Host,
    Compare,
    Guide,
    Power,
    Consent,
}
#[derive(Default)]
struct State {
    tools: tools::Tools,
    quick_line: String,
    page: Page,
    quick: Option<crate::collect::Quick>,

    overview: Option<crate::host::Overview>,
    expanded: bool,
    health: Option<(&'static str, &'static str)>,
    review: Option<hacknyang_boost::session::Review>,
    action_text: String,
    undo: bool,
    host: String,
    history: crate::compare::History,
    comparison: String,
    guide: String,
    query: Option<crate::host::Request>,
    job: Option<Job>,
    started: Option<Instant>,
    marks: Vec<f64>,
    remaining: u32,
    tick: Option<Instant>,
    delay: f64,
    stalls: Vec<(f64, f64)>,
    personal: crate::personal::Diary,
    reference_view: bool,
    stopping: bool,
    report: Option<Report>,
    notice: String,
    font: HFONT,
    save_started: Option<Instant>,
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
            Page::Guide => "VMware 실행 방식 알아보기".into(),
            Page::Power => "전원 계획 확인과 복구".into(),
            Page::Consent => "한 항목만 최종 확인".into(),
            Page::Compare if self.reference_view => "내 기준과 비교".into(),
            Page::Compare => "최근 세 회차 비교".into(),
            Page::Home => "1분 진단".into(),
            Page::Effect => "조치 후 10분 · 변화 비교".into(),
            Page::Settings => "Windows 환경 점검".into(),
            Page::Capacity => "VMware와 호스트 여유".into(),
            Page::Build => "새 빌드 한 건 시작".into(),
            Page::Work => "작업 중 지켜보기".into(),
            Page::Space => "정리냥  ·  저장 공간".into(),
            Page::Task => "다음 작업을 언제 시작할까요?".into(),
            Page::Groups => "관찰할 작업 그룹".into(),
            Page::Result => self.report.as_ref().unwrap().verdict.title.clone(),
            Page::Why => "판단 근거와 수집 품질".into(),
            Page::Trace => "초 단위 전체 기록".into(),
            Page::Preview => "공유용 요약 미리보기".into(),
        }
    }
    fn update(&self, w: HWND) {
        caption(w, &format!("{PRODUCT}  ·  {}", self.status()));
        if !self.tools.hidden {
            redraw(w);
        }
    }
    fn show(&mut self, w: HWND, page: Page) {
        if page != Page::Home {
            unsafe {
                if child(w, EDIT).is_null() {
                    controls(w, false);
                }
                KillTimer(w, 4);
                KillTimer(w, 5);
            }

            self.health = None;
            self.quick = None;
        }
        if self.page == Page::Build && page != Page::Build {
            self.tools.launch.cancel();
        }
        if page != Page::Settings {
            self.tools.desk.clear();
        }
        self.page = page;
        if matches!(page, Page::Home | Page::Active | Page::Result) && !child(w, EDIT).is_null() {
            caption(child(w, EDIT), "");
        }
        unsafe {
            for i in START..=130 {
                ShowWindow(child(w, i), SW_HIDE);
            }
            if matches!(
                page,
                Page::Settings
                    | Page::Capacity
                    | Page::Build
                    | Page::Work
                    | Page::Effect
                    | Page::Space
                    | Page::Groups
                    | Page::Task
            ) {
                self.tool_view(w);
                return;
            }
            let focus = match page {
                Page::Settings
                | Page::Capacity
                | Page::Build
                | Page::Work
                | Page::Effect
                | Page::Space
                | Page::Groups
                | Page::Task => return,
                Page::Host if self.overview.is_some() && !self.expanded => {
                    caption(
                        child(w, BACK),
                        if self.report.is_some() {
                            "판단 근거로"
                        } else {
                            "처음으로"
                        },
                    );
                    caption(child(w, MORE), "앱과 장치 전체 보기");
                    layout::place_controls(w, page);
                    BACK
                }
                Page::Home => {
                    caption(child(w, START), "1분 측정 시작");
                    layout::place_controls(w, page);
                    if self.quick.is_none() && !self.tools.hidden {
                        self.quick_line.clear();
                        self.quick = Some(crate::collect::Quick::start());
                        SetTimer(w, 4, 1050, None);
                    }
                    START
                }
                Page::Active => {
                    layout::place_controls(w, page);
                    EnableWindow(
                        child(w, MARK),
                        i32::from(self.started.is_some() && self.remaining > 0 && !self.stopping),
                    );
                    if self.started.is_some() && self.remaining > 0 && !self.stopping {
                        MARK
                    } else {
                        STOP
                    }
                }
                Page::Result => {
                    caption(child(w, START), "다시 측정");
                    layout::place_controls(w, page);
                    WHY
                }
                Page::Why
                | Page::Trace
                | Page::Preview
                | Page::Host
                | Page::Compare
                | Page::Guide
                | Page::Power
                | Page::Consent => {
                    let text = if matches!(page, Page::Power | Page::Consent) {
                        &self.action_text
                    } else if page == Page::Guide {
                        &self.guide
                    } else if page == Page::Compare {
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
                    place(w, EDIT, 45, 137, 662, 282);
                    caption(
                        child(w, BACK),
                        if page == Page::Guide {
                            "상세로 돌아가기"
                        } else if page == Page::Consent {
                            "취소"
                        } else if page == Page::Power
                            || (page == Page::Host && self.report.is_none())
                        {
                            "처음으로"
                        } else if page == Page::Host {
                            "판단 근거로"
                        } else {
                            "결과로 돌아가기"
                        },
                    );
                    place(w, BACK, 45, 482, 156, 47);
                    EnableWindow(child(w, BACK), 1);
                    if page == Page::Host && self.expanded {
                        caption(child(w, BACK), "상세 요약으로");
                    }
                    if page == Page::Host && self.query.is_none() && !self.guide.is_empty() {
                        place(w, GUIDE, 420, 482, 287, 47);
                    }
                    if page == Page::Power {
                        place(w, APPLY, 267, 482, 208, 47);
                        place(w, RESTORE, 485, 482, 222, 47);
                        EnableWindow(
                            child(w, APPLY),
                            i32::from(self.review.as_ref().is_some_and(|r| r.can_apply)),
                        );
                        EnableWindow(
                            child(w, RESTORE),
                            i32::from(self.review.as_ref().is_some_and(|r| r.can_restore)),
                        );
                    }
                    if page == Page::Consent {
                        caption(
                            child(w, APPROVE),
                            if self.undo {
                                "복구 한 건 승인"
                            } else {
                                "적용 한 건 승인"
                            },
                        );
                        place(w, APPROVE, 218, 482, 218, 47);
                    }
                    if page == Page::Compare {
                        let switch = if self.reference_view {
                            "세 회차 보기"
                        } else {
                            "내 기준 보기"
                        };
                        for (i, label) in [switch, "평소로 등록", "기준 지우기"].iter().enumerate()
                        {
                            let id = 119 + i as i32;
                            caption(child(w, id), label);
                            place(w, id, 212 + i as i32 * 167, 482, 156, 47);
                        }
                    }
                    if page == Page::Why {
                        place(w, WORK, 212, 482, 156, 47);
                        place(w, COMPARE, 379, 482, 155, 47);
                        place(w, HOST, 545, 482, 162, 47);
                    }
                    if page == Page::Preview {
                        place(w, SAVE, 501, 482, 206, 47);
                    }
                    BACK
                }
            };
            self.update(w);
            SetFocus(child(w, focus));
        }
    }
    fn review(&mut self, w: HWND, note: &str) {
        self.review = match hacknyang_boost::session::inspect() {
            Ok(r) => {
                self.action_text = format!(
                    "{note}{}{}",
                    if note.is_empty() { "" } else { "\n" },
                    r.text
                );
                Some(r)
            }
            Err(e) => {
                self.action_text =
                    format!("{note}\n{e}\n기록 또는 현재 값을 확인할 수 없어 작업을 잠갔습니다.");
                None
            }
        };
        self.show(w, Page::Power);
    }
    fn command(&mut self, w: HWND, id: i32) {
        if self.saving.is_some() {
            return;
        }
        match (self.page, id) {
            (
                Page::Settings
                | Page::Capacity
                | Page::Build
                | Page::Work
                | Page::Effect
                | Page::Space
                | Page::Task
                | Page::Groups,
                _,
            ) => self.tool_command(w, id),
            (Page::Home | Page::Why, WORK) => self.show(w, Page::Work),
            (Page::Home, POWER) => self.review(w, ""),
            (Page::Power, BACK | 2) => self.show(w, Page::Home),
            (Page::Host, MORE) if self.overview.is_some() => {
                self.expanded = true;
                self.show(w, Page::Host);
            }
            (Page::Host, BACK | 2) if self.expanded => {
                self.expanded = false;
                self.show(w, Page::Host);
            }
            (Page::Host, GUIDE) if self.query.is_none() => self.show(w, Page::Guide),
            (Page::Guide, BACK | 2) => self.show(w, Page::Host),
            (Page::Power, APPLY | RESTORE) => {
                self.undo = id == RESTORE;
                if let Some(r) = &self.review
                    && if self.undo {
                        r.can_restore
                    } else {
                        r.can_apply
                    }
                {
                    self.action_text = format!(
                        "{}\n{}",
                        if self.undo {
                            "원래 값으로 복구할까요?"
                        } else {
                            "고성능 계획을 적용할까요?"
                        },
                        r.text
                    );
                    self.show(w, Page::Consent);
                }
            }
            (Page::Consent, BACK | 2) => self.review(w, "취소했습니다. 변경하지 않았습니다."),
            (Page::Consent, APPROVE) => {
                if let Some(review) = self.review.take() {
                    let msg =
                        hacknyang_boost::session::confirm(&review, self.undo).unwrap_or_else(|s| s);
                    self.review(w, msg);
                }
            }
            (Page::Compare, 119) if self.reference_view => {
                self.reference_view = false;
                self.comparison = self.history.display();
                self.comparison.push_str(&self.personal.summary());
                self.show(w, Page::Compare);
            }
            (Page::Compare, 119..=121) => {
                self.reference_view = true;
                self.comparison = self.personal.display(id);
                self.show(w, Page::Compare);
            }
            (Page::Why, COMPARE) => {
                self.reference_view = false;
                self.comparison = self.history.display();
                self.comparison.push_str(&self.personal.summary());
                self.show(w, Page::Compare);
            }
            (Page::Home | Page::Why, HOST) => {
                if self.query.is_some() {
                    self.show(w, Page::Host);
                    return;
                }
                self.guide.clear();
                self.expanded = false;
                self.overview = None;
                self.host = "Windows와 연결된 장치를 확인하고 있습니다. 잠시 기다려 주세요.".into();
                self.query = Some(crate::host::Request::start());
                self.show(w, Page::Host);
                unsafe {
                    SetTimer(w, 3, 150, None);
                }
            }
            (Page::Host, BACK | 2) => {
                self.query = None;
                unsafe {
                    KillTimer(w, 3);
                }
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
                        if self.tools.session.watch.is_some() {
                            self.tools.session.stop();
                        }
                        self.tools.session.recent.clear();
                        self.tools.busy(true);
                        self.job = Some(job);
                        self.started = None;
                        self.stopping = false;
                        self.marks.clear();
                        self.remaining = SECONDS;
                        self.delay = 0.;
                        self.stalls.clear();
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
            (Page::Preview | Page::Result, SAVE) if self.saving.is_none() => {
                let summary = self.report.as_ref().unwrap().shared.clone();
                let (tx, rx) = mpsc::sync_channel(1);
                self.saving = Some(rx);
                self.save_started = Some(Instant::now());
                let _ = std::thread::Builder::new().spawn(move || {
                    let _ = tx.send(report::save(&summary));
                });
                self.notice = "결과 파일 한 개를 저장하고 있어요.".into();
                redraw(w);
                unsafe {
                    SetTimer(w, 2, 100, None);
                }
            }
            _ => {}
        }
    }
    fn timer(&mut self, w: HWND, id: usize) {
        if id == 6 {
            self.tool_tick(w);
            return;
        }
        if matches!(id, 4 | 5) && self.tools.hidden {
            return;
        }
        if id == 4 {
            unsafe {
                KillTimer(w, 4);
            }
            if let Some(q) = self.quick.take()
                && self.page == Page::Home
            {
                let (health, line) = q.result();
                self.health = Some(health);
                self.quick_line = line;
                redraw(w);
                unsafe {
                    SetTimer(w, 5, 15000, None);
                }
            }
            return;
        }
        if id == 5 {
            unsafe {
                KillTimer(w, 5);
            }

            self.health = None;
            if self.page == Page::Home {
                self.quick = Some(crate::collect::Quick::start());
                unsafe {
                    SetTimer(w, 4, 1050, None);
                }
            }
            return;
        }
        if id == 3 {
            if let Some(rx) = &self.query {
                self.host = match rx.rx.try_recv() {
                    Ok(s) => {
                        self.overview = s.overview;
                        self.guide = s.guide;
                        s.text
                    }
                    Err(TryRecvError::Empty) if !rx.expired() => {
                        if let Ok(basic) = rx.preview.try_recv() {
                            self.host = basic;
                            if self.page == Page::Host {
                                caption(child(w, EDIT), &self.host.replace('\n', "\r\n"));
                            }
                        }
                        return;
                    }
                    _ => {
                        let basic = rx
                            .preview
                            .try_recv()
                            .unwrap_or_else(|_| std::mem::take(&mut self.host));
                        format!(
                            "추가 조회 실패 또는 시간 초과 · 늦은 응답은 반영하지 않습니다.\n{}",
                            basic.lines().skip(1).collect::<Vec<_>>().join("\n")
                        )
                    }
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
                Err(TryRecvError::Empty) => {
                    if self
                        .save_started
                        .is_some_and(|t| t.elapsed().as_secs() >= 10)
                    {
                        self.save_started = None;
                        self.notice =
                            "저장 지연 · 완료 여부 미확인. 닫으면 파일이 불완전할 수 있어요."
                                .into();
                        redraw(w);
                    }
                    return;
                }
                Ok(Ok(name)) => format!("실행 파일 옆에 저장했어요.   {name}"),
                _ => "저장하지 못했습니다. 폴더 쓰기 권한과 여유 공간을 확인하세요.".into(),
            };
            self.saving = None;
            self.save_started = None;
            unsafe {
                KillTimer(w, 2);
            }
            redraw(w);
            return;
        }
        let Some(job) = &self.job else { return };
        if let Some(t) = self.tick.replace(Instant::now()) {
            let late = (t.elapsed().as_secs_f64() * 1000. - 100.).max(0.);
            self.delay = self.delay.max(late);
            if late >= 50.
                && let Some(start) = self.started
                && start.elapsed().as_secs() < 60
                && self.stalls.len() < 600
            {
                self.stalls.push((start.elapsed().as_secs_f64(), late));
            }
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
                if remaining == 0 {
                    unsafe {
                        EnableWindow(child(w, MARK), 0);
                    }
                }
                if remaining == 0 || self.stopping {
                    self.update(w);
                } else {
                    caption(w, &format!("{PRODUCT}  ·  {}", self.status()));
                    if !self.tools.hidden {
                        let px = |n: f64| (scale(w) * n).round() as i32;
                        let rect = RECT {
                            left: px(60.),
                            top: px(165.),
                            right: px(436.),
                            bottom: px(310.),
                        };
                        unsafe {
                            InvalidateRect(w, &rect, 0);
                        }
                    }
                }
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
        self.tools.busy(false);
        if !self.stopping
            && let Ok((mut run, environment)) = result
        {
            run.marks = std::mem::take(&mut self.marks);
            run.ui_delay = self.delay;
            run.stalls = std::mem::take(&mut self.stalls);
            self.personal.record(&run);
            self.tools.record(&run);
            self.history.record(&run);
            self.report = Some(Report::with_environment(run, environment));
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
fn controls(w: HWND, home: bool) {
    unsafe {
        for (i, title) in [
            "1분 측정 시작",
            "중단",
            "판단 근거",
            "전체 기록",
            "공유용 요약",
            "결과로 돌아가기",
            "결과 파일 저장",
            "방금 끊겼어요",
            "",
            "호스트 상세 진단",
            "최근 세 회차 비교",
            "VMware 실행 방식 · ULM",
            "전원 계획 확인과 복구",
            "고성능 적용 검토",
            "원래대로 복구",
            "한 건 승인",
            "앱과 장치 전체 보기",
            "작업 · 저장소",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "",
            "Windows 점검",
            "VM 여유",
            "새 빌드",
            "",
        ]
        .iter()
        .enumerate()
        {
            let id = START + i as i32;
            if matches!(id, START | HOST | WORK | POWER) != home {
                continue;
            }
            let (class, style) = if id == INPUT || id == ALIAS || id == 130 {
                (w!("EDIT"), WS_BORDER | ES_AUTOHSCROLL as u32)
            } else if id == EDIT {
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
            if id == ALIAS {
                SendMessageW(c, EM_SETLIMITTEXT, 32, 0);
                SendMessageW(
                    c,
                    EM_SETCUEBANNER,
                    1,
                    wide("선택한 그룹의 별칭 · 이 창에서만 사용").as_ptr() as isize,
                );
            }
            if id == 130 {
                SendMessageW(c, EM_SETLIMITTEXT, 3000, 0);
                SendMessageW(
                    c,
                    EM_SETCUEBANNER,
                    1,
                    wide("신뢰하는 독립 Rust 프로젝트의 C 폴더").as_ptr() as isize,
                );
            }
            if id == INPUT {
                SendMessageW(c, EM_SETLIMITTEXT, 4095, 0);
                SendMessageW(
                    c,
                    EM_SETCUEBANNER,
                    1,
                    wide("C 드라이브 폴더 경로 입력").as_ptr() as isize,
                );
            }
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
        let mut r = mi.rcWork;
        if let Some(small) = paint::test_screen() {
            r = RECT {
                left: 0,
                top: 0,
                right: if small { 1366 } else { 1920 },
                bottom: if small { 728 } else { 1040 },
            };
        }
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
            WM_CTLCOLORSTATIC | WM_CTLCOLOREDIT if lp as HWND == child(w, EDIT) => {
                paint::edit_colors(wp as HDC)
            }
            WM_THEMECHANGED | WM_SETTINGCHANGE | WM_SYSCOLORCHANGE => {
                paint::init_theme(0);
                RedrawWindow(w, null(), null_mut(), RDW_INVALIDATE | RDW_ALLCHILDREN);
                DefWindowProcW(w, msg, wp, lp)
            }
            // 시험 실행에서만 앱의 배율과 색을 바꾼다. Windows 설정에는 쓰지 않는다.
            0x8051
                if std::env::var_os("BOOST_LAYOUT_TEST").is_some()
                    && matches!(wp,1..=3|11..=13)
                    && matches!(lp, 96 | 120 | 144 | 168 | 192 | 240) =>
            {
                paint::init_theme(wp);
                resize(w, 0, 0, lp as u32);
                STATE.with(|s| {
                    if let Ok(mut a) = s.try_borrow_mut() {
                        let p = a.page;
                        a.show(w, p);
                    }
                });
                RedrawWindow(
                    w,
                    null(),
                    null_mut(),
                    RDW_INVALIDATE | RDW_ALLCHILDREN | RDW_UPDATENOW,
                );
                1
            }
            0x8052 => paint::overflow() as isize,
            WM_DEVICECHANGE | WM_POWERBROADCAST
                if (msg == WM_DEVICECHANGE && matches!(wp, 7 | 0x8000 | 0x8004))
                    || (msg == WM_POWERBROADCAST && matches!(wp, 4 | 7 | 18)) =>
            {
                STATE.with(|s| {
                    if let Ok(a) = s.try_borrow() {
                        if let Some(j) = &a.job {
                            j.device_changed();
                        }
                        if let Some(obs) = &a.tools.session.watch {
                            let _ = obs.tx.try_send(crate::collect::watch::Command::Device);
                        }
                    }
                });
                isize::from(msg == WM_POWERBROADCAST)
            }
            WM_SIZE | WM_SHOWWINDOW => {
                STATE.with(|s| {
                    if let Ok(mut a) = s.try_borrow_mut() {
                        let hidden = if msg == WM_SIZE {
                            wp == SIZE_MINIMIZED as usize || IsWindowVisible(w) == 0
                        } else {
                            wp == 0 || IsIconic(w) != 0
                        };
                        if a.tools.hidden != hidden {
                            a.tools.hidden = hidden;
                            if hidden {
                                a.tools.launch.cancel();
                                a.tools.desk.clear();
                            }
                            a.tools.busy(a.job.is_some());
                            KillTimer(w, 4);
                            KillTimer(w, 5);
                            a.health = None;
                            a.quick = None;
                            a.quick_line.clear();
                            if !hidden {
                                if a.page == Page::Home {
                                    a.quick = Some(crate::collect::Quick::start());
                                    SetTimer(w, 4, 1050, None);
                                }
                                if matches!(
                                    a.page,
                                    Page::Settings
                                        | Page::Capacity
                                        | Page::Build
                                        | Page::Work
                                        | Page::Effect
                                        | Page::Space
                                        | Page::Task
                                ) {
                                    let p = a.page;
                                    a.show(w, p)
                                }
                                redraw(w)
                            }
                        }
                    }
                });
                DefWindowProcW(w, msg, wp, lp)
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
                let close = STATE.with(|s| s.try_borrow().is_ok_and(|a| a.save_started.is_none()));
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
                        a.query = None;
                        a.tools.scan = None;
                        a.tools.session.watch = None;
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
        paint::init_theme(0);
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
        controls(w, true);
        STATE.with(|s| s.borrow_mut().show(w, Page::Home));
        ShowWindow(w, SW_SHOWNORMAL);
        SetFocus(child(w, START));
        UpdateWindow(w);
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            if msg.hwnd.is_null() && msg.message == SCAN_READY {
                STATE.with(|s| {
                    if let Ok(mut a) = s.try_borrow_mut()
                        && a.tools.scan.is_some()
                    {
                        a.tool_tick(w);
                    }
                });
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == VK_ESCAPE as usize {
                SendMessageW(w, WM_COMMAND, 2, 0);
                continue;
            }
            if msg.message == WM_KEYDOWN
                && msg.wParam == VK_RETURN as usize
                && matches!(GetDlgCtrlID(msg.hwnd), INPUT | ALIAS | 130)
                && IsWindowVisible(msg.hwnd) != 0
            {
                if msg.lParam & (1 << 30) == 0 {
                    SendMessageW(
                        w,
                        WM_COMMAND,
                        if GetDlgCtrlID(msg.hwnd) == ALIAS {
                            124
                        } else {
                            120
                        },
                        0,
                    );
                }
                continue;
            }
            if msg.message == WM_KEYDOWN && msg.wParam == VK_RETURN as usize {
                // 실제 키 이벤트는 메시지가 전달된 자식 컨트롤에 귀속한다.
                // 설정 작업에는 활성 창의 실제 초점과 키 반복 방지를 추가로 요구한다.
                let id = GetDlgCtrlID(msg.hwnd);
                if msg.lParam & (1 << 30) != 0
                    || GetParent(msg.hwnd) != w
                    || IsWindowVisible(msg.hwnd) == 0
                    || IsWindowEnabled(msg.hwnd) == 0
                    || ((APPLY..=APPROVE).contains(&id)
                        && (GetFocus() != msg.hwnd || GetActiveWindow() != w))
                {
                    continue;
                }
                if (START..EDIT).contains(&id)
                    || (HOST..INPUT).contains(&id)
                    || (127..=129).contains(&id)
                {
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
