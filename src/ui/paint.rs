use super::*;
use crate::diagnose::{by_slot, windows};

const fn rgb(n: u32) -> u32 {
    (n & 255) << 16 | (n & 0xff00) | (n >> 16)
}
const BG: u32 = rgb(0xf1f5f4);
const WHITE: u32 = rgb(0xffffff);
const INK: u32 = rgb(0x142e32);
const SOFT: u32 = rgb(0x49646b);
const GREEN: u32 = rgb(0x006d60);
const MINT: u32 = rgb(0xdcf3eb);
const ORANGE: u32 = rgb(0xcd571d);
const LINE: u32 = rgb(0xdbe6e4);

pub(super) fn font(scale: f64, size: i32, bold: bool) -> HFONT {
    unsafe {
        CreateFontW(
            -((size as f64 * scale).round() as i32),
            0,
            0,
            0,
            if bold { 700 } else { 400 },
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            0,
            0,
            CLEARTYPE_QUALITY as u32,
            0,
            w!("맑은 고딕"),
        )
    }
}
struct Canvas {
    dc: HDC,
    s: f64,
}
impl Canvas {
    fn px(&self, n: i32) -> i32 {
        (self.s * n as f64).round() as i32
    }
    fn rect(&self, x: i32, y: i32, w: i32, h: i32) -> RECT {
        RECT {
            left: self.px(x),
            top: self.px(y),
            right: self.px(x + w),
            bottom: self.px(y + h),
        }
    }
    fn panel(&self, area: [i32; 4], radius: i32, color: u32) {
        let [x, y, dx, dy] = area;
        let r = self.rect(x, y, dx, dy);
        unsafe {
            let brush = CreateSolidBrush(color);
            if radius == 0 {
                FillRect(self.dc, &r, brush);
            } else {
                let old = SelectObject(self.dc, brush);
                let pen = SelectObject(self.dc, GetStockObject(NULL_PEN));
                RoundRect(
                    self.dc,
                    r.left,
                    r.top,
                    r.right + 1,
                    r.bottom + 1,
                    self.px(radius * 2),
                    self.px(radius * 2),
                );
                SelectObject(self.dc, old);
                SelectObject(self.dc, pen);
            }
            DeleteObject(brush);
        }
    }
    fn label(&self, area: [i32; 4], size: i32, bold: bool, color: u32, align: u32, text: &str) {
        let [x, y, w, h] = area;
        let mut r = self.rect(x, y, w, h);
        unsafe {
            let f = font(self.s, size, bold);
            let prev = SelectObject(self.dc, f);
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, color);
            let s = wide(text);
            DrawTextW(
                self.dc,
                s.as_ptr(),
                -1,
                &mut r,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | DT_END_ELLIPSIS | align,
            );
            SelectObject(self.dc, prev);
            DeleteObject(f);
        }
    }
    fn center(&self, y: i32, size: i32, bold: bool, color: u32, text: &str) {
        self.label(
            [40, y, WIDTH - 80, size + 14],
            size,
            bold,
            color,
            DT_CENTER,
            text,
        )
    }
    fn header(&self, tag: &str) {
        unsafe {
            let icon = LoadIconW(GetModuleHandleW(null()), 1 as _);
            DrawIconEx(
                self.dc,
                self.px(28),
                self.px(17),
                icon,
                self.px(34),
                self.px(34),
                0,
                null_mut(),
                DI_NORMAL,
            );
        }
        self.label([69, 15, 135, 36], 21, true, INK, DT_LEFT, PRODUCT);
        self.label([162, 20, 380, 30], 14, false, SOFT, DT_LEFT, tag);
        self.panel([598, 19, 124, 30], 15, MINT);
        self.label(
            [598, 19, 124, 30],
            13,
            true,
            GREEN,
            DT_CENTER,
            if hacknyang_boost::session::ISOLATED {
                "격리 연습"
            } else if hacknyang_boost::session::ENABLED {
                "승인 필요"
            } else {
                "읽기 전용"
            },
        );
    }
    fn body(&self, state: &State) {
        self.panel([0, 0, WIDTH + 2, HEIGHT + 2], 0, BG);
        let tag = match state.page {
            Page::Host => "내 PC  /  시스템 정보",
            Page::Guide => "내 PC  /  VMware 안내",
            Page::Power | Page::Consent => "내 PC  /  전원 계획",
            Page::Compare => "측정 결과  /  회차 비교",
            Page::Home => "내 PC  /  1분 진단",
            Page::Active => "내 PC  /  측정 중",
            Page::Result => "내 PC  /  측정 결과",
            Page::Why => "측정 결과  /  판단 근거",
            Page::Trace => "측정 결과  /  전체 기록",
            Page::Preview => "측정 결과  /  공유용 요약",
        };
        self.header(tag);
        match state.page {
            Page::Home | Page::Active => {
                self.panel([30, 68, 692, 409], 22, WHITE);
                if state.page == Page::Home {
                    let (headline, sub) = state.health.unwrap_or((
                        "잠시 상태를 확인할게요",
                        "CPU와 메모리를 먼저 살펴보고 있어요.",
                    ));
                    self.center(98, 16, true, GREEN, "내 컴퓨터 빠른 확인");
                    self.center(133, 32, true, INK, headline);
                    self.center(190, 17, false, SOFT, sub);
                    self.panel([89, 244, 574, 49], 13, BG);
                    self.center(
                        254,
                        15,
                        false,
                        INK,
                        "평소 작업을 1분간 계속하고, 끊길 때마다 버튼을 눌러 주세요.",
                    );
                    self.center(
                        495,
                        14,
                        false,
                        SOFT,
                        if state.notice.is_empty() {
                            "설정을 바꾸거나 측정 자료를 외부로 보내지 않습니다."
                        } else {
                            &state.notice
                        },
                    );
                } else {
                    self.center(
                        103,
                        17,
                        true,
                        GREEN,
                        if state.stopping {
                            "측정을 정리하고 있어요"
                        } else if state.remaining == 0 {
                            "측정 환경을 확인하고 있어요"
                        } else if state.started.is_none() {
                            "기준값을 읽고 있어요"
                        } else {
                            "측정이 끝날 때까지"
                        },
                    );
                    self.center(141, 53, true, INK, &format!("{}초 남음", state.remaining));
                    self.panel([98, 237, 556, 10], 5, LINE);
                    let filled = 556 * (SECONDS - state.remaining) as i32 / SECONDS as i32;
                    if filled > 0 {
                        self.panel([98, 237, filled, 10], 5, GREEN)
                    }
                    for &t in &state.marks {
                        self.panel(
                            [98 + (556. * t / SECONDS as f64) as i32, 230, 3, 24],
                            1,
                            ORANGE,
                        )
                    }
                    self.center(
                        271,
                        19,
                        true,
                        INK,
                        &format!("끊김 표시   {}회", state.marks.len()),
                    );
                    self.center(
                        315,
                        16,
                        false,
                        SOFT,
                        if state.marks.len() >= 600 {
                            "표시 한도에 도달했습니다."
                        } else {
                            "불편한 순간마다 아래 버튼을 눌러 주세요."
                        },
                    );
                    self.center(
                        495,
                        14,
                        false,
                        SOFT,
                        "중단하면 이번 측정 기록은 저장되지 않습니다.",
                    );
                }
            }
            Page::Result => {
                let report = state.report.as_ref().unwrap();
                let v = &report.verdict;
                self.panel([30, 65, 692, 144], 16, WHITE);
                self.label([49, 74, 502, 36], 23, true, INK, DT_LEFT, &v.title);
                self.label(
                    [553, 75, 149, 32],
                    14,
                    true,
                    GREEN,
                    DT_RIGHT,
                    &format!(
                        "{:.1}초  ·  {}회 표시",
                        report.run.elapsed,
                        report.run.marks.len()
                    ),
                );
                let simple = if v.title == "지금은 바꿀 설정이 없습니다" {
                    if report.run.marks.is_empty() {
                        "표시한 순간이 없어 끊김의 원인을 판단하기 어려워요."
                    } else {
                        "표시한 순간에 반복해서 나타난 문제를 찾지 못했어요."
                    }
                } else if v.title.contains("반복") {
                    "느려짐과 함께 나타난 단서예요. 원인을 확정하려면 다시 확인해 주세요."
                } else {
                    "확인한 내용과 비교 조건은 ‘판단 근거’에서 볼 수 있어요."
                };
                self.label([50, 116, 650, 28], 16, false, SOFT, DT_LEFT, simple);
                self.label([50, 161, 652, 29], 15, true, GREEN, DT_LEFT, &v.next);
                self.panel([30, 219, 692, 88], 12, WHITE);
                self.label(
                    [49, 228, 412, 28],
                    16,
                    true,
                    INK,
                    DT_LEFT,
                    "이름과 경로를 뺀 결과 한 파일",
                );
                self.label(
                    [49, 261, 417, 29],
                    14,
                    false,
                    SOFT,
                    DT_LEFT,
                    "실행 파일 옆에 저장합니다. 자동 전송은 없어요.",
                );
                if !state.notice.is_empty() {
                    self.center(303, 13, true, GREEN, &state.notice);
                }
                self.panel([30, 329, 692, 137], 14, WHITE);
                self.label(
                    [49, 335, 330, 26],
                    14,
                    true,
                    INK,
                    DT_LEFT,
                    &format!("전체 CPU  ·  0~100%  ·  유효 구간 {}개", report.valid),
                );
                self.label(
                    [372, 335, 330, 26],
                    13,
                    false,
                    SOFT,
                    DT_RIGHT,
                    "주황선  끊김 표시     음영  표시 전후     ×  누락",
                );
                for (a, b) in windows(&report.run.marks) {
                    self.panel(
                        [49 + a as i32 * 11, 367, (b - a) as i32 * 11, 65],
                        0,
                        rgb(0xffecdd),
                    )
                }
                for i in 0..=2 {
                    self.panel([49, 367 + 32 * i, 660, 1], 0, LINE)
                }
                for (i, frame) in by_slot(&report.run).iter().enumerate() {
                    let x = 50 + i as i32 * 11;
                    if let Some(c) = frame.and_then(|f| f.cpu.as_ref().ok()) {
                        let h = (c.total * 0.64).round() as i32;
                        if h > 0 {
                            self.panel([x, 431 - h, 8, h], 1, GREEN);
                        }
                    } else {
                        self.label([x - 1, 408, 13, 22], 14, true, ORANGE, DT_LEFT, "×");
                    }
                }
                for &t in &report.run.marks {
                    self.panel([49 + (t * 11.).round() as i32, 363, 2, 71], 0, ORANGE);
                }
                for i in 0..=4 {
                    self.label(
                        [33 + i * 163, 435, 40, 23],
                        12,
                        false,
                        SOFT,
                        DT_CENTER,
                        &format!("{}초", 15 * i),
                    );
                }
            }
            _ => {
                self.panel([23, 60, 706, 412], 14, WHITE);
                self.label([36, 65, 675, 32], 18, true, INK, DT_LEFT, &state.status());
                let note = match state.page {
                    Page::Compare => {
                        "회차별 차이만 보여 줍니다. 동일 작업과 부작용을 별도로 확인하세요."
                    }
                    Page::Power | Page::Consent => "실제 변경과 복구는 별도 승인이 필요합니다.",
                    Page::Guide => "자동 설치나 보안 설정 변경은 하지 않습니다.",
                    Page::Host => {
                        "별도 시점의 조회입니다. 이 화면의 앱 정보는 공유 요약에 포함되지 않습니다."
                    }
                    Page::Why => {
                        "관찰과 원인 후보를 구분합니다. 권한이 없는 앱은 분석에서 제외합니다."
                    }
                    Page::Trace => {
                        "앱 이름은 이 화면에만 표시됩니다. 공유할 때는 공유용 요약을 이용하세요."
                    }
                    _ if !state.notice.is_empty() => &state.notice,
                    _ => "저장을 누르면 위 내용만 실행 파일 옆에 저장됩니다. 외부 전송은 없습니다.",
                };
                self.label([35, 438, 684, 27], 14, false, SOFT, DT_LEFT, note);
            }
        }
    }
}
pub(super) fn window(w: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(w, &mut ps);
        let mut r = RECT::default();
        GetClientRect(w, &mut r);
        let temp = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, r.right, r.bottom);
        let old = SelectObject(temp, bitmap);
        STATE.with(|s| {
            if let Ok(a) = s.try_borrow() {
                let c = Canvas {
                    dc: temp,
                    s: scale(w),
                };
                c.body(&a);
                BitBlt(dc, 0, 0, r.right, r.bottom, temp, 0, 0, SRCCOPY);
            }
        });
        SelectObject(temp, old);
        DeleteObject(bitmap);
        DeleteDC(temp);
        EndPaint(w, &ps);
    }
}
pub(super) fn button(d: &DRAWITEMSTRUCT) {
    unsafe {
        let mut buf = [0u16; 80];
        let len = GetWindowTextW(d.hwndItem, buf.as_mut_ptr(), 80);
        let label = String::from_utf16_lossy(&buf[..len as usize]);
        let c = Canvas {
            dc: d.hDC,
            s: scale(GetParent(d.hwndItem)),
        };
        let w = (d.rcItem.right as f64 / c.s).round() as i32;
        let h = (d.rcItem.bottom as f64 / c.s).round() as i32;
        let primary = matches!(d.CtlID as i32, START | MARK | SAVE);
        let disabled = d.itemState & ODS_DISABLED != 0;
        let down = d.itemState & ODS_SELECTED != 0;
        let bg = if h > 50 || d.CtlID as i32 == POWER {
            WHITE
        } else {
            BG
        };
        let (fill, fg) = if disabled {
            (LINE, SOFT)
        } else if primary {
            (if down { INK } else { GREEN }, WHITE)
        } else {
            (
                if down {
                    MINT
                } else if h > 50 || d.CtlID as i32 == POWER {
                    BG
                } else {
                    WHITE
                },
                INK,
            )
        };
        c.panel([0, 0, w + 1, h + 1], 0, bg);
        c.panel([0, 0, w - 1, h - 1], 10, fill);
        c.label(
            [0, 0, w, h],
            if h > 50 { 19 } else { 16 },
            true,
            fg,
            DT_CENTER,
            &label,
        );
        if d.itemState & ODS_FOCUS != 0 {
            DrawFocusRect(c.dc, &c.rect(5, 5, w - 10, h - 10));
        }
    }
}
