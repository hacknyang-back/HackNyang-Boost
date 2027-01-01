use super::{paint::*, *};
use crate::{
    diagnose::{by_slot, windows},
    host::Overview,
    report::LABELS,
};
pub(super) const LIGHT: [u32; 10] = [
    0xfffcf5, 0x2e2822, 0x695c4d, 0xdacfba, 0xa93c17, 0xfffcf5, 0xf5e5d1, 0x432c25, 0xfffaf2,
    0x195e66,
];
pub(super) const DARK: [u32; 10] = [
    0x251e1a, 0xfff4e5, 0xd6c5b1, 0x57463a, 0xffa47b, 0x3b1809, 0x493427, 0x43352c, 0xfff2e0,
    0x81d9df,
];

pub(super) fn place_controls(w: HWND, page: Page) {
    match page {
        Page::Home => {
            place(w, START, 212, 309, 328, 60);
            place(w, WORK, 45, 437, 199, 43);
            place(w, HOST, 257, 437, 194, 43);
            place(w, POWER, 464, 437, 243, 43);
        }
        Page::Active => {
            place(w, MARK, 72, 375, 360, 62);
            place(w, STOP, 473, 375, 207, 62);
        }
        Page::Result => {
            place(w, SAVE, 45, 408, 208, 55);
            for (i, id) in [WHY, TRACE, PREVIEW, START].iter().enumerate() {
                place(w, *id, 263 + 112 * i as i32, 408, 105, 55)
            }
        }
        _ => {
            place(w, BACK, 55, 433, 146, 47);
            place(w, GUIDE, 211, 433, 242, 47);
            place(w, MORE, 463, 433, 234, 47);
        }
    }
}
pub(super) fn screen(c: &Canvas, s: &State) {
    let center = |y, h, sz, ink, t: &str| c.label([40, y, 672, h], sz, sz >= 18, ink, DT_CENTER, t);
    match s.page {
        Page::Home => {
            let (h, b) = home(s);
            center(116, 36, 16, ACCENT, "내 컴퓨터의 현재 상태");
            center(154, 70, 42, INK, h);
            center(222, 35, 17, SOFT, b);
            center(261, 30, 16, ACCENT, &s.quick_line);
            center(
                383,
                28,
                15,
                SOFT,
                "느려질 때 측정하고, 끊긴 순간을 표시하세요.",
            );
        }
        Page::Active => {
            c.fill([449, 111, 1, 221], LINE);
            c.label([69, 135, 360, 29], 16, true, ACCENT, DT_CENTER, "남은 시간");
            countdown(c, s);
            c.txt(
                [481, 114, 208, 36],
                19,
                INK,
                &format!("끊김 기록  {}회", s.marks.len()),
            );
            if s.marks.is_empty() {
                c.txt([481, 172, 199, 31], 15, SOFT, "아직 표시가 없어요.")
            }
            for (i, (n, t)) in s.marks.iter().enumerate().rev().take(4).enumerate() {
                let y = 160 + i as i32 * 41;
                c.txt([482, y, 76, 32], 14, SOFT, &format!("{}번째", n + 1));
                c.label(
                    [557, y, 117, 32],
                    17,
                    true,
                    INK,
                    DT_RIGHT,
                    &format!("+{t:.1}초"),
                );
                c.fill([482, y + 34, 194, 1], LINE);
            }
            center(454, 36, 16, INK, instruction(s));
        }
        Page::Result => {
            let r = s.report.as_ref().unwrap();
            center(81, 41, 25, INK, &r.verdict.title);
            center(123, 28, 15, SOFT, &r.verdict.next);
            let width = WIDTH - 90;
            c.fill([45, 162, width, 1], LINE);
            for (i, (k, v)) in LABELS.iter().zip(&r.stats).enumerate() {
                let x = 45 + i as i32 * width / 4;
                let col = width / 4;
                if i > 0 {
                    c.fill([x, 174, 1, 48], LINE);
                }
                c.label([x + 5, 168, col - 10, 23], 14, false, SOFT, DT_CENTER, k);
                c.label([x + 5, 190, col - 10, 36], 21, true, INK, DT_CENTER, &v.0);
            }
            c.txt([45, 233, 230, 27], 14, INK, "CPU 사용률   0~100%");
            c.label([280, 233, 427, 27], 14, false, SOFT, DT_RIGHT, &results(r));
            chart(c, r, [45, 273, width, 79]);
            center(
                378,
                24,
                13,
                SOFT,
                "세로선은 표시한 순간, 음영은 그 전후, ×는 측정하지 못한 구간입니다.",
            );
        }
        _ => {
            let o = s.overview.as_ref().unwrap();
            let (label, p) = memory(o);
            center(86, 42, 25, INK, "내 PC 상세 진단");
            center(131, 35, 19, ACCENT, &label);
            for i in 0..50 {
                c.fill(
                    [77 + 12 * i, 177, 10, 14],
                    if i * 2 < p { ACCENT } else { LINE },
                );
            }
            for (i, (k, v)) in numbers(o).iter().enumerate() {
                let x = 55 + 216 * (i as i32 % 3);
                let y = 211 + 90 * (i as i32 / 3);
                c.label([x, y, 208, 30], 14, false, SOFT, DT_CENTER, k);
                c.label([x, y + 30, 208, 38], 20, true, INK, DT_CENTER, v);
            }
            c.fill([55, 398, 642, 1], LINE);
        }
    }
    center(501, 32, 14, SOFT, foot(s));
}

fn home(s: &State) -> (&'static str, &'static str) {
    s.health
        .unwrap_or(("상태를 살펴보고 있어요", "CPU와 메모리를 잠깐 확인합니다."))
}
fn instruction(s: &State) -> &str {
    if s.stopping {
        "측정을 정리하고 있어요."
    } else if s.remaining == 0 {
        "측정 환경을 확인하고 있어요."
    } else if s.started.is_none() {
        "첫 표본을 준비하고 있어요."
    } else if s.marks.len() >= 600 {
        "표시 한도에 도달했습니다."
    } else {
        "평소처럼 작업하다가 끊길 때마다 표시하세요."
    }
}
fn foot(s: &State) -> &str {
    if !s.notice.is_empty() {
        return &s.notice;
    }
    match s.page {
        Page::Home if s.tools.session.watch.is_some() => {
            "작업 관찰 중 · ‘작업 · 저장소’에서 중지할 수 있어요. 1분 측정 시 자동 종료됩니다."
        }
        Page::Home if s.tools.scan.is_some() => {
            "저장 공간 분석 중 · 1분 측정 시 분석부터 잠시 멈춥니다."
        }
        Page::Active if s.tools.scan.is_some() => "저장 공간 분석에 일시정지를 요청했어요.",
        Page::Home => "설정을 바꾸지 않아요. 측정 자료는 이 PC에만 남습니다.",
        Page::Active => "중단하면 이번 기록은 저장되지 않아요.",
        Page::Result => "이름과 경로를 뺀 파일 하나를 실행 파일 옆에 저장합니다.",
        _ => "별도 시점에 읽은 값입니다. 전체 보기에는 앱 이름이 표시됩니다.",
    }
}
fn numbers(o: &Overview) -> [(&str, String); 6] {
    [
        ("물리 CPU", o.cores.clone()),
        (
            "전체 RAM",
            o.memory.as_ref().map_or("미확인".into(), |m| {
                format!("{:.1} GiB", m.total / 1024.)
            }),
        ),
        ("VMware 버전", o.version.clone()),
        ("켜진 VM", o.count.clone()),
        ("실행 방식 확인", o.mode.clone()),
        ("보안 기능 VBS", o.vbs.clone()),
    ]
}
fn memory(o: &Overview) -> (String, i32) {
    let Some(m) = o.memory.as_ref().filter(|m| m.total > 0.) else {
        return ("메모리 미확인".into(), 0);
    };
    (
        format!("{:.1} GiB 사용 가능", m.avail / 1024.),
        (100. * m.avail / m.total).round().clamp(0., 100.) as i32,
    )
}
fn results(r: &Report) -> String {
    format!(
        "{:.1}초   /   표시 {}회   /   유효 {}개",
        r.run.elapsed,
        r.run.marks.len(),
        r.valid
    )
}
pub(super) fn countdown(c: &Canvas, s: &State) {
    c.label(
        [66, 169, 365, 108],
        85,
        true,
        INK,
        DT_CENTER,
        &format!("{}초", s.remaining),
    );
    progress(c, s, [85, 298, 330, 5]);
}
fn progress(c: &Canvas, s: &State, [x, y, w, h]: [i32; 4]) {
    let elapsed = (SECONDS - s.remaining) as i32;
    let at = |t: i32| x + w * t / 60;
    c.fill([x, y, w, h], LINE);
    c.fill([x, y, w * elapsed / 60, h], ACCENT);
    let edge = at(elapsed);
    if elapsed > 0 && elapsed < 60 {
        c.fill([edge - 1, y - 3, 2, h + 6], INK);
    }
    for t in &s.marks {
        let a = x + (w as f64 * t / 60.).round() as i32;
        c.fill([a - 1, y - 6, 3, h + 12], ALERT);
    }
}
fn chart(c: &Canvas, r: &Report, [x, y, w, h]: [i32; 4]) {
    let pos = |t: i32| x + w * t / 60;
    let at = |i: i32| y + h - i * h / 100;
    for (a, b) in windows(&r.run.marks) {
        let (left, right) = (pos(a as i32), pos(b as i32));
        c.fill([left, y, right - left, h], TINT);
        if color(TINT) == color(BG) {
            // 고대비에서 바탕색과 음영이 같으면 구간 안에 사선을 더한다.
            for d in (0..right - left + h).step_by(14) {
                let start = (d - h).max(0);
                let end = d.min(right - left);
                c.line(
                    [left + start, y + d - start, left + end, y + d - end],
                    SOFT,
                    1,
                );
            }
        }
    }
    for t in [0, 50, 100] {
        c.fill([x, at(t), w, 1], LINE)
    }

    for (i, f) in by_slot(&r.run).iter().enumerate() {
        let a = pos(i as i32);
        let b = pos(i as i32 + 1);
        let mid = (a + b) / 2;
        if let Some(v) = f.and_then(|f| f.cpu.as_ref().ok()) {
            let py = at(v.total.round() as i32);
            c.fill([mid, py, 1, y + h - py], SOFT);
            c.fill([mid - 2, py - 2, 5, 5], ACCENT);
        } else {
            c.line([mid - 3, y + 3, mid + 3, y + 10], ALERT, 2);
            c.line([mid + 3, y + 3, mid - 3, y + 10], ALERT, 2);
        }
    }
    for t in &r.run.marks {
        let a = x + (w as f64 * t / 60.).round() as i32;
        c.fill([a - 1, y - 3, 2, h + 6], ALERT);
        c.line([a - 4, y - 5, a, y], ALERT, 2);
        c.line([a + 4, y - 5, a, y], ALERT, 2);
    }
    for i in 0..=4 {
        c.label(
            [pos(i * 15) - 20, y + h + 5, 40, 22],
            12,
            false,
            SOFT,
            DT_CENTER,
            &format!("{}초", i * 15),
        );
    }
}
