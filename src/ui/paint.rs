use super::*;
// 색상은 시스템 고대비 설정을 우선한다. 시험용 전환은 이 프로세스의 그리기에만 적용한다.
use std::cell::Cell;
pub(super) const BG: u32 = 0;
pub(super) const INK: u32 = 1;
pub(super) const SOFT: u32 = 2;
pub(super) const LINE: u32 = 3;
pub(super) const ACCENT: u32 = 4;
pub(super) const ON: u32 = 5;
pub(super) const TINT: u32 = 6;
pub(super) const BAND: u32 = 7;
pub(super) const PAPER: u32 = 8;
pub(super) const ALERT: u32 = 9;
thread_local! {
    static COLORS: Cell<[u32;10]>=const{Cell::new([0;10])};
    static TEST: Cell<Option<bool>>=const{Cell::new(None)};
    static CLIPPED: Cell<u32>=const{Cell::new(0)};
}
fn rgb(n: u32) -> u32 {
    (n & 255) << 16 | (n & 0xff00) | (n >> 16)
}
pub(super) fn color(id: u32) -> u32 {
    COLORS.get()[id as usize]
}
pub(super) fn test_screen() -> Option<bool> {
    TEST.get()
}
pub(super) fn overflow() -> u32 {
    CLIPPED.get()
}
pub(super) fn init_theme(sample: usize) {
    use windows_sys::Win32::{System::Registry::*, UI::Accessibility::*};
    TEST.set((sample != 0).then_some(sample >= 10));
    unsafe {
        let mut hc = HIGHCONTRASTW {
            cbSize: size_of::<HIGHCONTRASTW>() as u32,
            ..Default::default()
        };
        let high = SystemParametersInfoW(SPI_GETHIGHCONTRAST, hc.cbSize, (&raw mut hc).cast(), 0)
            != 0
            && hc.dwFlags & HCF_HIGHCONTRASTON != 0;
        let mut light = 1u32;
        let mut len = 4;
        RegGetValueW(
            HKEY_CURRENT_USER,
            w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"),
            w!("AppsUseLightTheme"),
            RRF_RT_REG_DWORD,
            null_mut(),
            (&raw mut light).cast(),
            &mut len,
        );
        let mode = if sample != 0 {
            sample % 10
        } else if high {
            4
        } else if light == 0 {
            2
        } else {
            1
        };
        let values = match mode {
            4 => {
                let bg = GetSysColor(COLOR_WINDOW);
                let fg = GetSysColor(COLOR_WINDOWTEXT);
                [
                    bg,
                    fg,
                    fg,
                    fg,
                    GetSysColor(COLOR_HIGHLIGHT),
                    GetSysColor(COLOR_HIGHLIGHTTEXT),
                    bg,
                    bg,
                    fg,
                    fg,
                ]
            }
            3 => [
                0, 0xffffff, 0xffffff, 0xffffff, 0xffff00, 0, 0, 0, 0xffffff, 0x00ffff,
            ]
            .map(rgb),
            2 => layout::DARK.map(rgb),
            _ => layout::LIGHT.map(rgb),
        };
        COLORS.set(values);
    }
}
pub(super) fn edit_colors(dc: HDC) -> LRESULT {
    unsafe {
        SetTextColor(dc, color(INK));
        SetBkColor(dc, color(BG));
        SetDCBrushColor(dc, color(BG));
        GetStockObject(DC_BRUSH) as LRESULT
    }
}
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
pub(super) struct Canvas {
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
            let brush = CreateSolidBrush(self::color(color));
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
    pub(super) fn label(
        &self,
        area: [i32; 4],
        size: i32,
        bold: bool,
        ink: u32,
        align: u32,
        text: &str,
    ) {
        if text.is_empty() {
            return;
        }
        let [x, y, w, h] = area;
        let mut r = self.rect(x, y, w, h);
        let s = wide(text);
        unsafe {
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, color(ink));
            let mut pt = size;
            loop {
                let f = font(self.s, pt, bold);
                let prev = SelectObject(self.dc, f);
                let mut extent = SIZE::default();
                GetTextExtentPoint32W(self.dc, s.as_ptr(), (s.len() - 1) as i32, &mut extent);
                let fits = extent.cx <= r.right - r.left && extent.cy <= r.bottom - r.top;
                if fits || pt <= 12 {
                    if !fits {
                        CLIPPED.set(CLIPPED.get() + 1);
                    }
                    DrawTextW(
                        self.dc,
                        s.as_ptr(),
                        -1,
                        &mut r,
                        DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | align,
                    );
                }
                SelectObject(self.dc, prev);
                DeleteObject(f);
                if fits || pt <= 12 {
                    break;
                }
                pt -= 1;
            }
        }
    }
    pub(super) fn txt(&self, area: [i32; 4], pt: i32, ink: u32, s: &str) {
        self.label(area, pt, pt >= 18, ink, DT_LEFT, s)
    }
    pub(super) fn fill(&self, area: [i32; 4], ink: u32) {
        self.panel(area, 0, ink)
    }
    pub(super) fn icon(&self, x: i32, y: i32) {
        unsafe {
            DrawIconEx(
                self.dc,
                self.px(x),
                self.px(y),
                LoadIconW(GetModuleHandleW(null()), 1 as _),
                self.px(30),
                self.px(30),
                0,
                null_mut(),
                DI_NORMAL,
            );
        }
    }
    pub(super) fn line(&self, points: [i32; 4], ink: u32, width: i32) {
        let [x, y, a, b] = points;
        unsafe {
            let pen = CreatePen(PS_SOLID, self.px(width).max(1), color(ink));
            let prev = SelectObject(self.dc, pen);
            MoveToEx(self.dc, self.px(x), self.px(y), null_mut());
            LineTo(self.dc, self.px(a), self.px(b));
            SelectObject(self.dc, prev);
            DeleteObject(pen);
        }
    }
    fn body(&self, state: &State) {
        self.fill([0, 0, WIDTH + 2, HEIGHT + 2], BG);
        self.fill([0, 0, WIDTH + 2, 74], BAND);
        self.fill([0, 0, WIDTH + 2, 4], ACCENT);
        self.icon(311, 23);
        self.txt([352, 19, 124, 39], 21, PAPER, PRODUCT);
        let mode = if hacknyang_boost::session::ISOLATED {
            "격리 연습"
        } else if hacknyang_boost::session::ENABLED {
            "승인 필요"
        } else {
            "설정 변경 잠김"
        };
        self.label([512, 23, 195, 33], 13, true, PAPER, DT_RIGHT, mode);
        if matches!(state.page, Page::Home | Page::Active | Page::Result)
            || (state.page == Page::Host && !state.expanded && state.overview.is_some())
        {
            layout::screen(self, state);
            return;
        }
        self.label([45, 81, 662, 40], 23, true, INK, DT_CENTER, &state.status());
        self.fill([45, 126, 662, 1], LINE);
        self.fill([45, 429, 662, 1], LINE);
        let note = match state.page {
            Page::Settings => "Windows 설정은 직접 확인합니다. 창 전용 옵션은 닫을 때 해제됩니다.",
            Page::Capacity => {
                "관측값은 호스트 기준입니다. 실제 VM을 추가하거나 설정을 바꾸지 않습니다."
            }
            Page::Build => {
                "신뢰하는 프로젝트만 선택하세요. 승인 후 실행되는 코드는 격리되지 않습니다."
            }
            Page::Effect => {
                "실제 동작은 직접 결정하세요. 이 창의 기록은 공유 요약에 포함되지 않습니다."
            }
            Page::Work if state.tools.session.watch.is_some() => {
                "사용자가 시작한 관찰입니다. 처음으로 돌아가도 계속합니다."
            }
            Page::Work => "1분 측정을 시작하면 관찰은 끝나고 폴더 분석은 잠시 멈춥니다.",
            Page::Space => "선택한 C 폴더만 확인합니다. 분석을 시작해도 파일은 지워지지 않습니다.",
            Page::Groups => {
                "관찰한 그룹과 직접 고른 그룹을 구분합니다. 실행 중인 앱은 그대로 둡니다."
            }
            Page::Task => "자동 실행은 없습니다. 관측이 끊기면 대기 안내를 취소합니다.",
            Page::Compare => "회차별 차이만 보여 줍니다. 동일 작업과 부작용을 별도로 확인하세요.",
            Page::Power | Page::Consent if hacknyang_boost::session::ISOLATED => {
                "격리된 시험 파일만 사용합니다."
            }
            Page::Power | Page::Consent if hacknyang_boost::session::ENABLED => {
                "실제 변경과 복구는 별도 승인이 필요합니다."
            }
            Page::Power | Page::Consent => "이 시험판은 설정을 바꾸거나 복구하지 않습니다.",
            Page::Guide => "자동 설치나 보안 설정 변경은 하지 않습니다.",
            Page::Host => {
                "별도 시점의 조회입니다. 이 화면의 앱 정보는 공유 요약에 포함되지 않습니다."
            }
            Page::Why => "관찰과 원인 후보를 구분합니다. 권한이 없는 앱은 분석에서 제외합니다.",
            Page::Trace => "앱 이름이 보이는 화면입니다. 공유할 때는 공유용 요약을 이용하세요.",
            _ if !state.notice.is_empty() => &state.notice,
            _ => "저장을 누르면 위 내용만 실행 파일 옆에 저장됩니다. 외부 전송은 없습니다.",
        };
        self.label([45, 438, 662, 27], 14, false, SOFT, DT_CENTER, note);
    }
}
pub(super) fn window(w: HWND) {
    unsafe {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(w, &mut ps);
        let r = ps.rcPaint;
        let (width, height) = (r.right - r.left, r.bottom - r.top);
        if width <= 0 || height <= 0 {
            EndPaint(w, &ps);
            return;
        }
        let temp = CreateCompatibleDC(dc);
        let bitmap = CreateCompatibleBitmap(dc, width, height);
        if temp.is_null()
            || bitmap.is_null()
            || SetViewportOrgEx(temp, -r.left, -r.top, null_mut()) == 0
        {
            STATE.with(|s| {
                if let Ok(a) = s.try_borrow() {
                    Canvas { dc, s: scale(w) }.body(&a);
                }
            });
            if !bitmap.is_null() {
                DeleteObject(bitmap);
            }
            if !temp.is_null() {
                DeleteDC(temp);
            }
            EndPaint(w, &ps);
            return;
        }
        let old = SelectObject(temp, bitmap);
        STATE.with(|s| {
            if let Ok(a) = s.try_borrow() {
                let c = Canvas {
                    dc: temp,
                    s: scale(w),
                };
                if a.page == Page::Active
                    && r.left >= c.px(59)
                    && r.top >= c.px(164)
                    && r.right <= c.px(437)
                    && r.bottom <= c.px(311)
                {
                    c.fill([58, 163, 380, 150], BG);
                    layout::countdown(&c, &a);
                } else {
                    c.body(&a);
                }
                BitBlt(
                    dc, r.left, r.top, width, height, temp, r.left, r.top, SRCCOPY,
                );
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
        let id = d.CtlID as i32;
        let primary = matches!(id, MARK | SAVE | MORE | APPROVE)
            || (id == START && IsWindowVisible(child(GetParent(d.hwndItem), WHY)) == 0);
        let (fill, fg) = if d.itemState & ODS_DISABLED != 0 {
            (BG, SOFT)
        } else if d.itemState & ODS_SELECTED != 0 {
            (INK, BG)
        } else if primary {
            (ACCENT, ON)
        } else {
            (BG, INK)
        };
        c.fill([0, 0, w + 1, h + 1], if primary { fill } else { SOFT });
        c.fill([1, 1, w - 2, h - 2], fill);
        c.label(
            [7, 0, w - 14, h],
            if primary && h > 50 { 19 } else { 15 },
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
