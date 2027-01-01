use super::*;
use crate::{
    collect::watch::{self, Command, Load, METHODS, TYPES},
    storage,
};
use std::fmt::Write;
use std::sync::atomic::Ordering::{Acquire, Release};
pub(super) const WORK: i32 = 118;
pub(super) const INPUT: i32 = 125;
pub(super) const ALIAS: i32 = 126;
const A: i32 = 119;
const B: i32 = 120;
const C: i32 = 121;
const D: i32 = 122;
const E: i32 = 123;
const F: i32 = 124;

#[derive(Default)]
pub(super) struct Tools {
    pub session: watch::Session,
    pub desk: tune::Desk,
    pub launch: crate::launch::Launch,
    ram: usize,
    cores: usize,
    pub scan: Option<storage::Scan>,
    pub selected: u16,
    later: u16,
    idx: usize,
    aliases: [String; 9],
    eco: bool,
    deep: bool,
    save_history: bool,
    path: String,
    planned: bool,
    storage_text: String,
    progress: Option<(&'static str, usize)>,
    previous: Option<storage::ResultSet>,
    seen: [u8; 9],
    last_click: Option<(Page, i32, Instant)>,
    pub hidden: bool,
}
impl Tools {
    pub fn record(&mut self, run: &crate::model::Run) {
        for (i, n) in self.seen.iter_mut().enumerate() {
            let count = run
                .frames
                .iter()
                .filter(|f| {
                    f.gap.is_none()
                        && f.apps
                            .as_ref()
                            .is_ok_and(|a| a.book.groups[i].total[0].is_some_and(|x| x >= 2.))
                })
                .count();
            if count >= 5 {
                *n = n.saturating_add(1)
            }
        }
    }
    pub fn busy(&self, measure: bool) {
        if let Some(s) = &self.scan {
            let session = &self.session;
            let own = session.recent.back().is_some_and(|f| {
                f.cost > 50.
                    || f.apps
                        .as_ref()
                        .is_ok_and(|a| a.book.groups[7].total[0].is_some_and(|v| v > 1.))
            });
            s.set_busy(
                measure
                    || self.launch.busy()
                    || self.hidden
                    || (session.watch.is_some() && (session.gate.state != Load::Clear || own)),
            );
        }
    }
    fn poll(&mut self, measure: bool, page: Page) -> bool {
        let session_changed = self.session.poll();
        let build_changed = self
            .launch
            .poll(&self.session, self.hidden || measure || page != Page::Build);
        let mut update = false;
        self.busy(measure);
        if let Some(scan) = &self.scan {
            /* worker reports only transitions and file count */
            let ctl = &scan.control;
            match scan.rx.try_recv() {
                Ok(mut r) => {
                    let history = r.saved.take();
                    let older = history
                        .as_ref()
                        .and_then(|h| h.as_ref().ok())
                        .and_then(|v| v.as_deref());
                    self.storage_text = r.display(older.or(self.previous.as_ref()));
                    if ctl.cancel.load(Acquire) {
                        self.storage_text.insert_str(
                            0,
                            if r.done {
                                "취소 요청 전에 분석이 끝났습니다.\n"
                            } else {
                                "취소 요청으로 분석을 중단했습니다.\n"
                            },
                        );
                    }
                    match history {
                        Some(Ok(_)) => self.storage_text.push_str("\n사용자 보호 이력 저장 완료"),
                        Some(Err(e)) => self.storage_text.push_str(&format!("\n{e}")),
                        _ => {}
                    }
                    if r.complete() {
                        self.previous = Some(r)
                    }
                    self.scan = None;
                    update = true;
                }
                Err(TryRecvError::Disconnected) => {
                    self.storage_text =
                        "분석기를 종료했습니다. 범위를 확인하고 다시 시도하세요.".into();
                    self.scan = None;
                    update = true;
                }
                Err(TryRecvError::Empty) => {
                    let msg = if ctl.cancel.load(Acquire) {
                        "취소 요청 · 작업자 종료 확인 중"
                    } else if ctl.manual.load(Acquire) {
                        "직접 일시정지"
                    } else if self.hidden {
                        "창이 숨겨져 분석만 양보 요청"
                    } else if measure {
                        "1분 측정에 양보 요청"
                    } else if self.launch.busy() {
                        "새 빌드에 양보 요청"
                    } else if ctl.busy.load(Acquire) {
                        "작업 안정 또는 수집 지연 해소까지 양보 요청"
                    } else if ctl.waiting.load(Acquire) {
                        "양보 중 · 전원·메모리·C 여유 확인 중 (90초 한도)"
                    } else {
                        "분석 중"
                    };
                    let n = ctl.count.load(Acquire);
                    if self.progress != Some((msg, n)) {
                        self.progress = Some((msg, n));
                        self.storage_text = format!("{msg} · {n}개 확인 · 자동 대기 최대 90초");
                        update = true
                    }
                }
            }
        }
        if page == Page::Build {
            build_changed
        } else if page == Page::Space {
            update
        } else {
            session_changed
        }
    }
}
impl State {
    fn tools_text(&self) -> String {
        let tools = &self.tools;
        let session = &tools.session;
        match self.page {
            Page::Build => tools.launch.text(),
            Page::Capacity => crate::context::capacity(
                session,
                self.report.as_ref().map(|r| &r.run),
                [4, 8, 12, 16, 2][tools.ram],
                [2, 4, 6, 8, 12, 1][tools.cores],
            ),
            Page::Settings => {
                let mut text = tools.desk.summary.clone();
                let k = tools.desk.index;
                if k == 0 {
                    let list = self
                        .host
                        .split_once("■ 시작 앱 등록\n")
                        .and_then(|(_, tail)| tail.split_once("\n■ ").map(|x| x.0));
                    if let Some(list) = list {
                        let _ = write!(
                            text,
                            "\n\n상세 조회 당시 · 이름이 같아도 시작 경로나 자동 실행 여부는 다를 수 있어요.\n{list}"
                        );
                    } else {
                        text.push_str("\n등록 수 미확인 · 첫 화면의 상세 조회 후 다시 보세요.");
                    }
                }
                if k < 4 {
                    let _ = write!(
                        text,
                        "\n\n{}",
                        crate::context::background(
                            session,
                            self.report.as_ref().map(|r| &r.run),
                            k == 3
                        )
                    );
                }
                text
            }
            Page::Effect => session.study.text(session.watch.is_some()),
            Page::Space => {
                let depth = if tools.deep {
                    "하위 32단계까지"
                } else {
                    "바로 아래 파일만"
                };
                let mut text = if tools.scan.is_some() {
                    "C 드라이브 분석 중 · 끝나면 남은 공간을 갱신합니다.\n\n".into()
                } else {
                    format!("{}\n\n", storage::summary())
                };
                if tools.eco && tools.scan.is_none() {
                    text.push_str("한 번만 절전 양보 · 이 검사 작업자에만 EcoQoS를 요청합니다. 느려질 수 있고 절감 효과는 미확인입니다.\n");
                }
                if tools.planned {
                    let _ = writeln!(
                        text,
                        "선택 범위  {}  ·  {depth}\n경로를 확인한 뒤 분석하세요. 링크와 클라우드 파일은 건너뜁니다.",
                        tools.path
                    );
                } else if tools.scan.is_none() {
                    text.push_str("아래에 C 드라이브 폴더 경로를 입력한 뒤 범위를 확인하세요.\n");
                }
                let _ = writeln!(
                    text,
                    "{depth} · 파일 내용은 열지 않아요. {}\n{}",
                    if tools.save_history {
                        "완료 시 보호된 합계 저장 · 최대 30일, 120회"
                    } else {
                        "이번 창에서만 비교합니다."
                    },
                    tools.storage_text
                );
                if tools.storage_text.is_empty() {
                    text.push_str("\n하드 링크는 한 번만 계산합니다. 숨겨진 파일도 범위에 포함되며 접근이 제한된 파일은 제외합니다.\n폴더 전체 사용량과 지워도 되는 양은 다릅니다. 모든 파일은 보존해요.\n\nWindows 임시 항목 검토 경로   설정 → 시스템 → 저장소 → 임시 파일");
                }
                text
            }
            Page::Task => {
                let t = &session.task;
                let mut s = format!(
                    "{}   ·   {}   ·   최대 {}초\n{}\n{}\n\n",
                    TYPES[t.kind],
                    METHODS[t.method],
                    t.limit,
                    session.advice(),
                    t.message
                );
                if let Some(latest) = session.recent.back() {
                    if session.admission() != Load::Clear {
                        s.push_str(&crate::collect::pulse::describe(
                            session.recent.iter().filter(|v| v.at > latest.at - 15.),
                        ));
                    }
                    let queue = latest
                        .activity
                        .queue
                        .map_or_else(|| "미확인".into(), |n| n.to_string());
                    let _ = writeln!(
                        s,
                        "현재 CPU 대기 {queue} · 논리 CPU 포화나 느린 I/O가 보이면 다시 기다립니다."
                    );
                }
                s.push_str("처음 요청한 시각부터 직접 시작과 완료를 표시합니다. 완료까지의 시간에 대기도 포함해요. 한 번에 한 조건만 바꿔 보세요.\n");
                for r in &t.results {
                    let _ = writeln!(s, "\n{r}");
                }
                s.push_str("\n\n최근 3회 · 업무량, 전원, VM 구성과 성공 여부가 다를 수 있어 효과 판단은 보류합니다.");
                s
            }
            Page::Groups => {
                let mut s = String::from(
                    "그룹을 고르고 ‘지금 필요’로 표시해 주세요. 최대 6개입니다.\n‘나중에 검토’는 메모입니다. 실행 중인 앱은 그대로 둡니다.\n\n",
                );
                s.push_str("아래에 이 창에서 쓸 별칭을 적고 ‘별칭 저장’을 누르세요. 빈칸으로 저장하면 지워집니다.\n");
                for (i, name) in crate::ledger::NAMES.iter().enumerate() {
                    let name = if tools.aliases[i].is_empty() {
                        name.to_string()
                    } else {
                        format!("{name} ({})", tools.aliases[i])
                    };
                    let _ = writeln!(
                        s,
                        "{}  {name}   {}  {}",
                        if i == tools.idx { "▶" } else { "　" },
                        if tools.selected & (1 << i) != 0 {
                            "★ 지금 필요"
                        } else if tools.later & (1 << i) != 0 {
                            "나중에 검토"
                        } else {
                            "미지정"
                        },
                        if tools.seen[i] >= 2 {
                            "여러 측정에서 CPU 2% 이상 5초 이상"
                        } else {
                            ""
                        }
                    );
                }
                s.push_str("\n시작 앱 등록은 상세 진단에서 확인하세요. 실행 여부와 중요도는 별도입니다.\nWindows 검토 경로   설정 → 앱 → 시작 프로그램");
                s
            }
            _ => {
                if session.watch.is_some() || (!session.recent.is_empty() && self.report.is_none())
                {
                    let mut text = session.text(tools.selected);
                    for (i, alias) in tools.aliases.iter().enumerate() {
                        if !alias.is_empty() {
                            let _ = writeln!(text, "{} · {alias}", crate::ledger::NAMES[i]);
                        }
                    }
                    text
                } else if let Some(f) = self
                    .report
                    .as_ref()
                    .and_then(|r| r.run.frames.iter().rev().find(|f| f.gap.is_none()))
                {
                    format!(
                        "최근 1분 측정 · 마지막 유효 표본\n{}",
                        watch::frame_text(f, tools.selected)
                    )
                } else {
                    format!(
                        "지금 하던 일은 그대로 두세요. 무엇을 확인할까요?\n\n  평소 점검과 수업 준비    Windows 점검에서 항목별로 확인\n  VM과 개발을 함께 할 때    10분 관찰 → VM 여유\n  빌드가 밀릴 때    10분 관찰 → 다음 작업 또는 새 빌드\n  공간이 줄었을 때    저장소에서 폴더별 사용량 확인\n  바꾼 뒤 비교할 때    30분 이상 관찰 → 효과 비교\n\n{}  관찰할 그룹 {}개 · 끊길 때 표시하세요.",
                        session.note,
                        tools.selected.count_ones()
                    )
                }
            }
        }
    }
    fn tool_buttons(&self) -> Vec<(i32, &'static str)> {
        let t = &self.tools;
        let task = &t.session.task;
        let mut v = vec![(
            BACK,
            if self.page == Page::Work {
                if self.report.is_some() {
                    "결과로"
                } else {
                    "처음으로"
                }
            } else {
                "작업으로"
            },
        )];
        match self.page {
            Page::Capacity => v.extend([(A, "추가 RAM"), (B, "추가 vCPU"), (C, "다시 보기")]),
            Page::Settings => {
                v.extend([(A, "이전"), (B, "다음")]);
                match t.desk.index {
                    8 | 9 => {
                        if t.desk.pending() {
                            v.extend([(E, "한 건 승인"), (F, "취소")]);
                        } else {
                            v.extend([(C, "적용 검토"), (D, "원복 검토")]);
                        }
                    }
                    3 => v.push((F, "다시 보기")),
                    6 => v.extend([(C, "설정 열기"), (F, "값 확인")]),
                    _ => {
                        let (has, compare) = t.desk.comparison();
                        v.extend([
                            (C, "설정 열기"),
                            (D, if compare { "현재 켬" } else { "원래 켬" }),
                            (E, if compare { "현재 끔" } else { "원래 끔" }),
                            (
                                F,
                                if has && !compare {
                                    "값 대조"
                                } else if compare {
                                    "기록 지움"
                                } else {
                                    "다시 보기"
                                },
                            ),
                        ]);
                    }
                }
            }
            Page::Build => {
                if t.launch.waiting() {
                    v.push((D, "대기 취소"))
                } else if t.launch.busy() {
                    v.push((F, "결과 확인"))
                } else if t.launch.planned() {
                    v.extend([(D, "취소"), (E, "한 건 승인")]);
                } else {
                    v.extend([(A, "작업자 변경"), (B, "실행 검토"), (C, "시점 변경")]);
                }
            }
            Page::Effect => {
                if t.session.watch.is_some() && !t.session.study.started() {
                    v.push((A, "조치 표시"));
                } else if t.session.watch.is_some() && !t.session.study.returned() {
                    v.push((E, "원복 표시"));
                }
                v.extend([
                    (B, "시점 변경"),
                    (
                        C,
                        if t.session.study.confirmed {
                            "조건 해제"
                        } else {
                            "동일 조건 확인"
                        },
                    ),
                    (F, "수치 입력"),
                ]);
            }
            Page::Space => {
                if let Some(s) = &t.scan {
                    v.extend([
                        (
                            C,
                            if s.control.manual.load(Acquire) {
                                "재개"
                            } else {
                                "일시정지"
                            },
                        ),
                        (D, "검사 취소"),
                    ]);
                } else {
                    v.extend([
                        (
                            A,
                            if t.deep {
                                "얕게 보기"
                            } else {
                                "하위 포함"
                            },
                        ),
                        (
                            B,
                            if t.planned {
                                "분석 시작"
                            } else {
                                "범위 확인"
                            },
                        ),
                        (
                            C,
                            if t.eco {
                                "일반 검사"
                            } else {
                                "절전 양보"
                            },
                        ),
                        (E, "임시 파일"),
                        (
                            F,
                            if t.save_history {
                                "기록 끄기"
                            } else {
                                "기록 켜기"
                            },
                        ),
                    ]);
                }
            }
            Page::Groups => v.extend([
                (A, "다음 그룹"),
                (B, "지금 필요"),
                (C, "나중에 검토"),
                (D, "선택 해제"),
                (E, "시작 앱 안내"),
                (F, "별칭 저장"),
            ]),
            Page::Task => {
                if !task.active() {
                    v.extend([
                        (A, "유형 변경"),
                        (B, "조건 변경"),
                        (C, "대기 변경"),
                        (D, "대기 시작"),
                    ]);
                } else {
                    v.extend([
                        (
                            if task.running() { F } else { E },
                            if task.running() {
                                "완료 표시"
                            } else {
                                "시작 표시"
                            },
                        ),
                        (C, "끊김 표시"),
                        (D, "취소"),
                    ]);
                }
            }
            _ => {
                v.push((A, "저장소"));
                v.push((B, "그룹 선택"));
                if t.session.watch.is_some() {
                    v.extend([
                        (C, "관찰 중지"),
                        (D, "효과 비교"),
                        (E, "끊김 표시"),
                        (F, "다음 작업"),
                    ]);
                } else {
                    v.extend([(C, "10분 관찰"), (D, "30분 관찰"), (E, "60분 관찰")]);
                    if t.session.study.started() {
                        v.push((F, "비교 결과"));
                    }
                }
            }
        }
        v
    }
    pub(super) fn tool_view(&mut self, w: HWND) {
        let field = child(w, EDIT);
        if self.page == Page::Settings {
            self.tools.desk.refresh(w);
        }
        let build = self.page == Page::Build && self.tools.launch.preparing();
        let input = self.page == Page::Space && self.tools.scan.is_none();
        unsafe {
            let font = paint::font(scale(w), 16, false);
            for id in [EDIT, INPUT, ALIAS, 130] {
                SendMessageW(child(w, id), WM_SETFONT, font as usize, 0);
            }
            if !self.font.is_null() {
                DeleteObject(self.font);
            }
            self.font = font;
        }
        caption(field, &self.tools_text().replace('\n', "\r\n"));
        let groups = matches!(self.page, Page::Groups | Page::Effect);
        place(
            w,
            EDIT,
            45,
            136,
            662,
            if input || groups || build || self.page == Page::Work {
                232
            } else {
                282
            },
        );
        if groups {
            let effect = self.page == Page::Effect;
            unsafe {
                SendMessageW(
                    child(w, ALIAS),
                    EM_SETCUEBANNER,
                    1,
                    wide(if effect {
                        "완료 초   건수   복귀 ms   입력 지연 ms"
                    } else {
                        "선택한 그룹의 별칭 · 이 창에서만 사용"
                    })
                    .as_ptr() as isize,
                );
            }
            caption(
                child(w, ALIAS),
                if effect {
                    ""
                } else {
                    &self.tools.aliases[self.tools.idx]
                },
            );
            place(w, ALIAS, 45, 380, 662, 34);
        }
        if input {
            place(w, INPUT, 45, 380, 662, 34);
        }
        if self.page == Page::Work {
            for i in 0..3 {
                place(w, 127 + i, 45 + 224 * i, 377, 214, 41);
            }
        }
        if build {
            place(w, 130, 45, 380, 662, 34);
        }
        let buttons = self.tool_buttons();
        let dx = 672 / buttons.len() as i32;
        for (i, (id, label)) in buttons.iter().enumerate() {
            caption(child(w, *id), label);
            place(w, *id, 45 + i as i32 * dx, 482, dx - 10, 47);
        }
        self.update(w);
        unsafe {
            SetFocus(child(
                w,
                if build {
                    130
                } else if input {
                    INPUT
                } else if self.page == Page::Effect {
                    ALIAS
                } else {
                    buttons[1].0
                },
            ));
        }
    }
    pub(super) fn tool_tick(&mut self, w: HWND) {
        let before = (
            self.tools.scan.is_some(),
            self.tools.session.watch.is_some(),
            self.tools.session.task.active(),
        );
        let build_was_busy = (self.tools.launch.waiting(), self.tools.launch.busy());
        let changed = self.tools.poll(self.job.is_some(), self.page);
        let after = (
            self.tools.scan.is_some(),
            self.tools.session.watch.is_some(),
            self.tools.session.task.active(),
        );
        if after == (false, false, false) && !self.tools.launch.busy() {
            unsafe {
                KillTimer(w, 6);
            }
        }
        if self.page == Page::Task && !after.1 {
            self.show(w, Page::Work);
            return;
        }
        if !matches!(
            self.page,
            Page::Capacity | Page::Build | Page::Work | Page::Effect | Page::Task | Page::Space
        ) {
            return;
        }
        if (self.page == Page::Build
            && build_was_busy != (self.tools.launch.waiting(), self.tools.launch.busy()))
            || (self.page == Page::Space && before.0 != after.0)
            || (matches!(self.page, Page::Work | Page::Effect) && before.1 != after.1)
            || (self.page == Page::Task && before.2 != after.2)
        {
            self.show(w, self.page)
        } else if changed && !self.tools.hidden {
            let field = child(w, EDIT);
            let scroll = unsafe { SendMessageW(field, EM_GETFIRSTVISIBLELINE, 0, 0) };
            caption(field, &self.tools_text().replace('\n', "\r\n"));
            unsafe {
                SendMessageW(field, EM_LINESCROLL, 0, scroll);
            }
        }
    }
    pub(super) fn tool_command(&mut self, w: HWND, id: i32) {
        let page = self.page;
        if id == BACK || id == 2 {
            self.show(
                w,
                if page != Page::Work {
                    Page::Work
                } else if self.report.is_some() {
                    Page::Result
                } else {
                    Page::Home
                },
            );
            return;
        }
        if page == Page::Work && (127..=129).contains(&id) {
            self.show(
                w,
                match id {
                    127 => Page::Settings,
                    128 => Page::Capacity,
                    _ => Page::Build,
                },
            );
            return;
        }
        if !self.tool_buttons().iter().any(|b| b.0 == id) {
            return;
        }
        let t = &mut self.tools;
        let now = Instant::now();
        if matches!(
            (page, id),
            (Page::Task, D | E | F) | (Page::Work, C | D | E) | (Page::Space, B)
        ) && t
            .last_click
            .is_some_and(|(p, i, v)| p == page && i == id && v.elapsed().as_millis() < 350)
            && !(page == Page::Work && t.session.watch.is_some())
            && !(page == Page::Task && t.session.task.active())
        {
            return;
        }
        t.last_click = Some((page, id, now));
        let s = &mut t.session;
        let mask = 1 << t.idx;
        match (page, id) {
            (Page::Settings, _) => t.desk.command(w, id),
            (Page::Capacity, A) => t.ram = (t.ram + 1) % 5,
            (Page::Capacity, B) => t.cores = (t.cores + 1) % 6,
            (Page::Capacity, C) => {}
            (Page::Build, A) => t.launch.jobs_index = t.launch.jobs_index % 2 + 1,
            (Page::Build, C) => t.launch.delay = !t.launch.delay,
            (Page::Build, B) => {
                let mut buf = [0u16; 3001];
                let n = unsafe { GetWindowTextW(child(w, 130), buf.as_mut_ptr(), 3001) };
                t.launch
                    .review(&String::from_utf16_lossy(&buf[..n as usize]));
            }
            (Page::Build, D) => t.launch.cancel(),
            (Page::Build, E) => {
                if let Some(question) = t.launch.prompt()
                    && !t.hidden
                    && unsafe {
                        MessageBoxW(
                            w,
                            wide(&question).as_ptr(),
                            w!("신뢰한 프로젝트 한 건"),
                            MB_YESNO | MB_DEFBUTTON2 | MB_ICONWARNING,
                        ) == IDYES
                    }
                    && unsafe { IsIconic(w) == 0 && IsWindowVisible(w) != 0 }
                {
                    t.launch.approve(s);
                }
            }
            (Page::Build, F) => {}
            (Page::Work, A) => {
                self.show(w, Page::Space);
                return;
            }
            (Page::Work, B) => {
                self.show(w, Page::Groups);
                return;
            }
            (Page::Work, C) if s.watch.is_some() => s.stop(),
            (Page::Work, D) if s.watch.is_some() => {
                self.show(w, Page::Effect);
                return;
            }
            (Page::Work, F) if s.watch.is_none() => {
                self.show(w, Page::Effect);
                return;
            }
            (Page::Effect, A) => {
                if let Some(a) = &s.watch {
                    s.study.begin(
                        s.recent.back(),
                        a.start.elapsed().as_secs_f64(),
                        a.end.saturating_duration_since(now).as_secs(),
                        t.selected,
                    );
                    if s.study.started() {
                        let _ = a.tx.try_send(Command::Mark(now));
                    }
                }
            }
            (Page::Effect, B) => {
                s.study.advance();
            }
            (Page::Effect, E) => {
                if let Some(watch) = &s.watch {
                    s.study
                        .revert(now.duration_since(watch.start).as_secs_f64());
                }
            }
            (Page::Effect, C) => {
                s.study.confirmed = !s.study.confirmed;
            }
            (Page::Effect, F) => {
                let mut buf = [0u16; 33];
                let n = unsafe { GetWindowTextW(child(w, ALIAS), buf.as_mut_ptr(), 33) };
                s.study.set(&String::from_utf16_lossy(&buf[..n as usize]));
            }
            (Page::Work, C | D | E) if s.watch.is_none() => {
                let n = if id == C {
                    10
                } else if id == D {
                    30
                } else {
                    60
                };
                match watch::Watch::start(n) {
                    Ok(watch) => {
                        let task = std::mem::take(&mut s.task);
                        *s = watch::Session {
                            watch: Some(watch),
                            task,
                            ..Default::default()
                        };
                        s.task.limit = 120;
                        s.task.message.clear();
                    }
                    Err(_) => s.note = "수집기 시작 실패".into(),
                }
            }
            (Page::Work, E) | (Page::Task, C) if id == E || s.task.active() => {
                if let Some(a) = &s.watch
                    && a.tx.try_send(Command::Mark(now)).is_ok()
                {
                    s.marked_at = Some(now.duration_since(a.start).as_secs_f64());
                    s.scan_overlap = t
                        .scan
                        .as_ref()
                        .is_some_and(|v| !v.control.waiting.load(Acquire));
                    s.gate = Default::default();
                    s.marks += 1
                }
            }
            (Page::Work, F) => {
                self.show(w, Page::Task);
                return;
            }
            (Page::Task, A) => s.task.kind = (s.task.kind + 1) % 3,
            (Page::Task, B) => s.task.method = (s.task.method + 1) % 3,
            (Page::Task, C) => {
                s.task.limit = match s.task.limit {
                    60 => 120,
                    120 => 300,
                    _ => 60,
                }
            }
            (Page::Task, D) => {
                if s.task.active() {
                    s.task.cancel()
                } else {
                    s.task.arm(now)
                }
            }
            (Page::Task, E) => s.task.start(now, s.marks),
            (Page::Task, F) => s.task.finish(now, s.marks),
            (Page::Groups, A) => t.idx = (t.idx + 1) % 9,
            (Page::Groups, F) => {
                let mut buf = [0u16; 33];
                let n = unsafe { GetWindowTextW(child(w, ALIAS), buf.as_mut_ptr(), 33) };
                t.aliases[t.idx] = String::from_utf16_lossy(&buf[..n as usize])
                    .trim()
                    .chars()
                    .filter(|c| {
                        !c.is_control()
                            && !matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                    })
                    .collect();
            }
            (Page::Groups, B) if t.selected.count_ones() < 6 => {
                t.selected |= mask;
                t.later &= !mask
            }
            (Page::Groups, C) => {
                t.selected &= !mask;
                t.later |= mask
            }
            (Page::Groups, D) => {
                t.selected &= !mask;
                t.later &= !mask
            }
            (Page::Space, A) => {
                t.deep = !t.deep;
                t.planned = false;
            }
            (Page::Space, B) => {
                let mut buf = [0u16; 4097];
                let n = unsafe { GetWindowTextW(child(w, INPUT), buf.as_mut_ptr(), 4097) };
                let path = String::from_utf16_lossy(&buf[..n as usize])
                    .trim()
                    .trim_matches('"')
                    .to_string();
                if !path.to_ascii_lowercase().starts_with("c:\\")
                    || path.len() <= 3
                    || path[2..].contains([':', '/'])
                    || path.split('\\').any(|p| matches!(p, "." | ".."))
                {
                    t.planned = false;
                    t.storage_text = "C 드라이브의 하위 폴더 하나를 입력하세요.".into()
                } else if !t.planned || path != t.path {
                    t.path = path;
                    t.planned = true;
                    t.storage_text =
                        "삭제 대상 없음 · 취소 시 그때까지 확인한 범위만 표시합니다.".into()
                } else {
                    t.planned = false;
                    // A one-shot thread message has no path, handle or payload.
                    // Timer 6 remains the fallback during a modal dialog.
                    let thread =
                        unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
                    match storage::scan_with_mode(
                        path.into(),
                        t.deep,
                        s.watch.is_some() || t.launch.busy(),
                        t.save_history,
                        t.eco,
                        move || unsafe {
                            PostThreadMessageW(thread, SCAN_READY, 0, 0);
                        },
                    ) {
                        Ok(scan) => {
                            t.eco = false;
                            t.progress = None;
                            t.scan = Some(scan);
                            t.storage_text = "분석 준비 중".into()
                        }
                        Err(_) => t.storage_text = "분석기 시작 실패".into(),
                    }
                }
            }
            (Page::Space, C) if t.scan.is_none() => {
                t.eco = !t.eco;
                t.planned = false;
            }
            (Page::Space, C) => {
                if let Some(a) = &t.scan {
                    a.control.manual.fetch_xor(true, Release);
                    a.wake();
                }
            }
            (Page::Space, D) => {
                if let Some(a) = &t.scan {
                    a.control.cancel.store(true, Release);
                    a.wake();
                    t.storage_text = "취소 요청 · 작업자 종료 확인 중".into()
                }
            }
            (Page::Space, F) => {
                t.planned = false;
                if t.save_history {
                    t.save_history = false;
                    t.storage_text = "저장을 껐어요. 이전 기록은 그대로 둡니다.".into()
                } else if unsafe {
                    MessageBoxW(
                        w,
                        w!(
                            "이 창에서 다음 분석부터 폴더 식별값·시각·범주 합계·여유만 보호해 저장합니다. 경로와 파일명은 저장하지 않아요. 최대 120회, 다음 저장 시 30일 초과 이력을 제외합니다. 켤까요?"
                        ),
                        w!("로컬 비교 기록"),
                        MB_YESNO | MB_DEFBUTTON2,
                    )
                } == IDYES
                {
                    t.save_history = true;
                }
            }
            (Page::Space | Page::Groups, E) => settings(w, page == Page::Space),
            _ => return,
        }
        t.busy(false);
        if t.scan.is_some() || t.session.watch.is_some() || t.launch.busy() {
            unsafe {
                SetTimer(w, 6, 200, None);
            }
        }
        self.show(w, page)
    }
}
fn settings_target(space: bool) -> (&'static str, &'static str) {
    if space {
        (
            "ms-settings:storagesense",
            "설정 → 시스템 → 저장소 → 임시 파일에서 제외할 항목을 살펴보세요. 다운로드와 복구 파일은 보존하세요.",
        )
    } else {
        (
            "ms-settings:startupapps",
            "설정 → 앱 → 시작 프로그램에서 등록 항목을 확인하세요. 등록만으로 부하를 알 수 없습니다.",
        )
    }
}
#[test]
fn b24_settings_allowlist() {
    for (space, target) in [
        (false, "ms-settings:startupapps"),
        (true, "ms-settings:storagesense"),
    ] {
        let (uri, help) = settings_target(space);
        assert_eq!(uri, target);
        assert!(help.starts_with("설정 →"));
    }
}
fn settings(w: HWND, space: bool) {
    let (uri, help) = settings_target(space);
    open_settings(w, uri, help)
}
pub(super) fn open_settings(w: HWND, uri: &str, help: &str) {
    unsafe {
        if MessageBoxW(
            w,
            wide(&format!(
                "{help}\n\nWindows 설정을 열까요? 자동 변경은 없습니다."
            ))
            .as_ptr(),
            w!("검토할 항목"),
            MB_YESNO | MB_DEFBUTTON2,
        ) == IDYES
            && windows_sys::Win32::UI::Shell::ShellExecuteW(
                w,
                w!("open"),
                wide(uri).as_ptr(),
                null(),
                null(),
                SW_SHOWNORMAL,
            ) as isize
                <= 32
        {
            MessageBoxW(w, wide(help).as_ptr(), w!("직접 확인해 주세요"), MB_OK);
        }
    }
}
