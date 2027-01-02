//! Per-window state never outlives its HWND. Windows preferences are user-managed.
use super::*;
use windows_sys::{
    Wdk::System::SystemServices::RtlGetVersion, Win32::System::SystemInformation::*,
};
pub const ITEMS: [(&str, &str, &str); 10] = [
    (
        "평소 점검 · 시작 프로그램",
        "ms-settings:startupapps",
        "로그인 때 자동으로 여는 앱입니다. 작업 관리자의 시작 영향과 상세 조회의 등록 목록을 함께 보세요. 등록만으로 부하를 확정하지 않습니다.\n자주 쓰지 않는 항목 하나만 검토하세요. 자동 연결이 늦어질 수 있어요. 로그인 뒤 같은 항목을 다시 켜면 복귀합니다. 보안·입력·백업 도구는 유지하세요.",
    ),
    (
        "개발 집중 · 백그라운드 앱",
        "ms-settings:appsfeatures",
        "알림과 새 자료를 받는 기능입니다. 설치된 앱 → 고급 옵션에서 지원 앱만 확인하세요. 기존 데스크톱 앱은 자체 옵션을 사용합니다.\n제한하면 알림이나 작업이 늦을 수 있어요. 기본값과 직접 선택한 값을 구분해 적어 두고 같은 메뉴에서 이전 권한으로 돌리세요.",
    ),
    (
        "상주 프로그램과 알림",
        "ms-settings:notifications",
        "많이 떠 있어도 CPU·디스크가 조용하면 유지하세요. 알림만 줄이면 방해가 덜할 수 있지만 상주 메모리가 줄어든다는 보장은 없습니다.\n업무 알림을 놓칠 수 있습니다. 선택한 앱의 알림을 같은 화면에서 이전 값으로 복구하세요.",
    ),
    (
        "빌드와 동기화",
        "",
        "클라우드 사본을 최신으로 유지하는 작업입니다. 백업은 유지하세요. 새 빌드와 전송이 겹치면 다음 빌드 시점만 바꿔 보세요.\n빌드 결과 폴더 분리는 재생성 가능한 별도 복제본에서만 검토하세요. 원본과 동기화 대상은 바꾸지 않습니다. 다음 빌드부터 원래 경로를 쓰면 됩니다.",
    ),
    (
        "추천 · 광고 개인 설정",
        "ms-settings:privacy-general",
        "개인 정보 및 보안 → 추천 및 제안 또는 일반에서 맞춤 제안을 확인하세요. 개인화를 줄여도 모든 광고가 없어지지 않습니다.\n관련성 있는 제안이 줄 수 있어요. 되돌리려면 같은 옵션을 원래 상태로 바꾸세요. 광고 ID를 끈 뒤 이전 식별자까지 복구되는 것은 아닙니다. ID 자체는 수집하지 않아요.",
    ),
    (
        "선택적 진단 정보",
        "ms-settings:privacy-feedback",
        "Windows 문제 분석을 돕는 선택적 데이터입니다. 전송 범위와 개인 정보가 판단 기준입니다. 성능 이득은 미확인입니다.\n제한하면 진단에 쓸 정보가 줄고 일부 사전 참가 기능이 영향을 받을 수 있어요. 같은 화면에서 원래 선택으로 돌아가세요. 필수 데이터·보안·업데이트는 유지합니다.",
    ),
    (
        "Windows 시각 효과",
        "ms-settings:easeofaccess-visualeffects",
        "애니메이션은 창 전환을 이해하는 데 도움이 됩니다. 전환만 느릴 때 애니메이션 효과를 하나씩 비교하세요. 빌드 처리량 개선은 미확인입니다.\n움직임이 줄면 전환 단서를 잃을 수 있습니다. 이전 값을 남기고 같은 화면에서 다시 설정하세요. 접근성 요구를 우선합니다.",
    ),
    (
        "수업 · 방해 금지",
        "ms-settings:notifications",
        "발표 중 알림 노출을 줄입니다. 우선 알림과 일정 규칙은 따로 확인하세요. 녹화나 다른 앱의 정보 노출까지 막지 않습니다.\n중요한 알림을 놓칠 수 있어요. 수업 후 원래 상태로 되돌리고 놓친 알림을 확인하세요.",
    ),
    (
        "수업 · 부스트냥 창 공유 제외",
        "",
        "지원되는 Windows 캡처에서 이 창을 제외하도록 요청합니다. 다른 앱, 카메라나 모든 공유 방식까지 보호하지는 못합니다. 공유 전 반드시 미리보기로 확인하세요.\n수강생에게 이 창이 안 보일 수 있습니다. 이 창만 원복하거나 닫으면 해제됩니다. 속도 개선 목적은 없습니다.",
    ),
    (
        "개발 집중 · 이 창 맨 위",
        "",
        "빌드와 VM을 보면서 진단 창을 찾아 전환하는 수고를 줄입니다. 다른 창을 가릴 수 있어요. 이 창만 원복하거나 닫으면 해제됩니다. 처리 속도에 대한 효과는 미확인입니다.",
    ),
];
fn platform() -> (u32, String) {
    let mut v = OSVERSIONINFOW {
        dwOSVersionInfoSize: size_of::<OSVERSIONINFOW>() as u32,
        ..Default::default()
    };
    let mut product = 0;
    if unsafe { RtlGetVersion(&mut v) } != 0 {
        return (0, "Windows 버전 미확인".into());
    }
    unsafe {
        GetProductInfo(v.dwMajorVersion, v.dwMinorVersion, 0, 0, &mut product);
    }
    let edition = match product {
        PRODUCT_CORE | PRODUCT_CORE_SINGLELANGUAGE | PRODUCT_CORE_N => "Home",
        PRODUCT_PROFESSIONAL | PRODUCT_PROFESSIONAL_N => "Pro",
        PRODUCT_ENTERPRISE | PRODUCT_ENTERPRISE_N => "Enterprise",
        PRODUCT_EDUCATION | PRODUCT_EDUCATION_N => "Education",
        _ => "에디션 미확인",
    };
    let build = v.dwBuildNumber;
    (build, format!("Windows 빌드 {build} · {edition}"))
}
fn diagnostic_policy() -> String {
    use windows_sys::Win32::System::Registry::*;
    let read = |root| {
        let mut v = 0u32;
        let mut size = 4;
        let result = unsafe {
            RegGetValueW(
                root,
                w!("Software\\Policies\\Microsoft\\Windows\\DataCollection"),
                w!("AllowTelemetry"),
                RRF_RT_REG_DWORD,
                null_mut(),
                (&raw mut v).cast(),
                &mut size,
            )
        };
        if result == 0 && size == 4 {
            match v {
                3 => "선택 포함",
                1 => "필수 수준",
                0 => "0 · 에디션별 차이",
                2 => "2 · 버전별 차이",
                _ => "미확인",
            }
        } else {
            "미설정 또는 조회 불가"
        }
    };
    format!(
        "진단 정책 단서 · 장치 {} / 사용자 {}\n정책 값은 현재 전송 상태를 보장하지 않아요.\n",
        read(HKEY_LOCAL_MACHINE),
        read(HKEY_CURRENT_USER)
    )
}
fn state(w: HWND, k: usize) -> Option<u32> {
    let mut n = 0;
    unsafe {
        match k {
            6 => (SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut n).cast(), 0)
                != 0)
                .then_some(n),
            8 if platform().0 >= 19041 => (GetWindowDisplayAffinity(w, &mut n) != 0).then_some(n),
            9 => {
                SetLastError(0);
                let bits = GetWindowLongW(w, GWL_EXSTYLE);
                (bits != 0 || GetLastError() == 0)
                    .then_some(u32::from(bits as u32 & WS_EX_TOPMOST != 0))
            }
            _ => None,
        }
    }
}
fn set(w: HWND, k: usize, v: u32) -> bool {
    unsafe {
        match k {
            8 if matches!(v, 0 | WDA_EXCLUDEFROMCAPTURE) => SetWindowDisplayAffinity(w, v) != 0,
            9 if v <= 1 => {
                SetWindowPos(
                    w,
                    if v == 1 { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                ) != 0
            }
            _ => false,
        }
    }
}
#[derive(Clone, Copy)]
struct Plan {
    from: u32,
    to: u32,
    undo: bool,
}
#[derive(Default)]
struct Entry {
    before: Option<u32>,
    owned: Option<Plan>,
    pending: Option<Plan>,
    manual: Option<bool>,
    checked: Option<bool>,
    comparing: bool,
}
impl Entry {
    fn prepare(&mut self, current: Option<u32>, to: u32, undo: bool) -> &'static str {
        self.pending = None;
        let Some(v) = current else {
            return "현재 상태 미확인 · 변경을 차단했습니다.";
        };
        if undo {
            let Some(p) = self.owned else {
                return "이 창에서 적용한 기록이 없습니다.";
            };
            if v != p.to {
                return "외부 변경과 충돌 · 덮어쓰지 않습니다.";
            }
            self.pending = Some(Plan {
                from: v,
                to: p.from,
                undo: true,
            });
        } else {
            if self.owned.is_some() {
                return "앞선 변경을 먼저 원복하세요.";
            }
            if v != 0 {
                return "이미 켜져 있거나 다른 보호가 있습니다. 유지하세요.";
            }
            self.pending = Some(Plan {
                from: v,
                to,
                undo: false,
            });
        }
        "현재 값과 선택을 확인하고 한 번만 승인하세요."
    }
    fn confirm(
        &mut self,
        read: impl Fn() -> Option<u32>,
        write: impl Fn(u32) -> bool,
    ) -> &'static str {
        let Some(p) = self.pending.take() else {
            return "먼저 검토하세요.";
        };
        if read() != Some(p.from) {
            return "외부 변경 또는 조회 실패 · 변경하지 않았습니다.";
        }
        let ok = write(p.to);
        match read() {
            Some(v) if v == p.to && ok => {
                self.owned = (!p.undo).then_some(p);
                if p.undo {
                    "원복 후 이전 값 확인 완료"
                } else {
                    "적용 후 값 확인 완료"
                }
            }
            Some(v) if v == p.from => "적용 실패 · 이전 값 유지 확인",
            Some(v)
                if v == p.to && read() == Some(p.to) && write(p.from) && read() == Some(p.from) =>
            {
                "적용 오류 · 직전 값으로 복구 확인"
            }
            _ => {
                if !p.undo {
                    self.owned = Some(p)
                }
                "확인 실패 또는 충돌 · 추가 변경 중단. 이 창을 닫아 해제하세요."
            }
        }
    }
}
#[derive(Default)]
pub(super) struct Desk {
    pub index: usize,
    cards: [Entry; 10],
    pub notice: String,
    pub summary: String,
}
fn on(n: Option<u32>) -> &'static str {
    match n {
        Some(0) => "끔",
        Some(1 | 17) => "켬",
        _ => "미확인",
    }
}
impl Desk {
    pub fn comparison(&self) -> (bool, bool) {
        let card = &self.cards[self.index];
        (card.manual.is_some(), card.comparing)
    }
    pub fn pending(&self) -> bool {
        self.cards[self.index].pending.is_some()
    }
    pub fn clear(&mut self) {
        self.cards[self.index].pending = None;
        self.cards[self.index].comparing = false;
        self.notice.clear();
    }
    pub fn refresh(&mut self, w: HWND) {
        let i = self.index;
        let (ver, os) = platform();
        let entry = &mut self.cards[i];
        let (title, _, help) = ITEMS[i];
        let cur = state(w, i);
        let mut t = format!("{} / {}   {title}\n{os}\n", i + 1, ITEMS.len());
        if i >= 8 || i == 6 {
            if entry.before.is_none() {
                entry.before = cur;
            }
            t.push_str(&format!(
                "{} · 처음 {} / 현재 {}  {}\n",
                if i == 6 {
                    "클라이언트 영역 애니메이션"
                } else {
                    "부스트냥 창"
                },
                on(entry.before),
                on(cur),
                if entry.owned.is_some_and(|p| Some(p.to) != cur) {
                    "외부 변경 또는 미확인"
                } else {
                    ""
                }
            ));
            if let Some(p) = entry.pending {
                t.push_str(&format!(
                    "{} 검토   {} → {}\n",
                    if p.undo { "원복" } else { "적용" },
                    on(Some(p.from)),
                    on(Some(p.to))
                ));
            }
        } else if i != 3 {
            t.push_str(
                "설정값은 Windows에서 확인하세요. 관리 정책·에디션에 따라 메뉴가 다릅니다.\n",
            );
            if let Some(v) = entry.manual {
                t.push_str(&format!(
                    "한 항목 직접 기록 · 처음 {} / 최근 {} · {}\n",
                    on(Some(v as u32)),
                    on(entry.checked.map(u32::from)),
                    if entry.comparing {
                        "같은 항목의 현재 값을 선택하세요."
                    } else if entry.checked == Some(v) {
                        "원래 값과 같아요."
                    } else if entry.checked.is_some() {
                        "차이가 있어요. 외부 변경을 확인하고 직접 복귀하세요."
                    } else {
                        "변경 후 값 대조를 누르세요."
                    }
                ));
            }
        }
        if i == 5 {
            t.push_str(&diagnostic_policy());
        }
        if ver < 22000 && matches!(i, 1 | 4 | 6 | 7) {
            t.push_str("이 버전에서는 설정 검색으로 항목을 확인하세요.\n");
        }
        if !self.notice.is_empty() {
            t.push_str(&self.notice);
            t.push('\n');
        }
        t.push_str(help);
        self.summary = t;
    }
    pub fn command(&mut self, w: HWND, id: i32) {
        let i = self.index;
        let entry = &mut self.cards[i];
        let value = state(w, i);
        self.notice = match id {
            119 | 120 => {
                entry.pending = None;
                entry.comparing = false;
                self.index = (i + if id == 119 { 9 } else { 1 }) % 10;
                ""
            }
            121 if i >= 8 => entry.prepare(value, if i == 8 { 17 } else { 1 }, false),
            122 if i >= 8 => entry.prepare(value, 0, true),
            123 if i >= 8 => entry.confirm(|| state(w, i), |v| set(w, i, v)),
            121 if !ITEMS[i].1.is_empty() => {
                let uri = if i == 1 && matches!(platform().0, 10240..=21999) {
                    "ms-settings:privacy-backgroundapps"
                } else {
                    ITEMS[i].1
                };
                super::tools::open_settings(w, uri, ITEMS[i].2);
                "설정에서 직접 확인한 뒤 다시 조회하세요."
            }
            122 | 123 if i < 8 && i != 3 && i != 6 => {
                if entry.comparing {
                    entry.checked = Some(id == 122);
                    entry.comparing = false;
                    "직접 확인한 값을 대조했습니다. Windows 설정은 변경하지 않습니다."
                } else if entry.manual.is_some() {
                    "원래 기록은 덮어쓰지 않습니다. 확인 후 기록만 지울 수 있어요."
                } else {
                    entry.manual = Some(id == 122);
                    "처음 상태만 메모했습니다. 이 창을 닫으면 지워집니다."
                }
            }
            124 if entry.manual.is_some() && !entry.comparing => {
                entry.comparing = true;
                "처음 기록한 한 항목만 확인하세요. 기록을 지워도 설정은 복원되지 않습니다."
            }
            124 => {
                entry.comparing = false;
                entry.checked = None;
                entry.pending = None;
                entry.manual = None;
                "검토나 직접 기록만 해제했습니다."
            }
            _ => "",
        }
        .into();
        self.refresh(w);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    #[test]
    fn e06_compare() {
        let mut d = Desk::default();
        for i in [122, 123, 124, 123] {
            d.command(null_mut(), i);
        }
        assert!(d.summary.contains("처음 켬 / 최근 끔"));
        for i in [124, 122] {
            d.command(null_mut(), i);
        }
        assert!(d.summary.contains("원래 값과 같아요"));
        for i in [124, 124] {
            d.command(null_mut(), i);
        }
        assert_eq!(d.comparison(), (false, false));
    }
    #[test]
    fn e03_conflict() {
        let mut t = Entry::default();
        let v = Cell::new(0);
        let read = || Some(v.get());
        let write = |n| {
            v.set(n);
            true
        };
        t.prepare(read(), 1, false);
        v.set(7);
        assert!(t.confirm(read, write).contains("외부"));
        v.set(0);
        t.prepare(read(), 1, false);
        assert!(t.confirm(read, write).contains("적용 후"));
        assert!(t.confirm(read, write).contains("먼저"));
        v.set(3);
        assert!(t.prepare(read(), 0, true).contains("충돌"));
        assert_eq!(v.get(), 3);
        v.set(1);
        t.prepare(read(), 0, true);
        assert!(t.confirm(read, write).contains("원복 후"));
        assert_eq!(v.get(), 0);
        t.prepare(read(), 1, false);
        assert!(
            t.confirm(read, |n| {
                v.set(n);
                n == 0
            })
            .contains("복구 확인")
        );
        assert_eq!(v.get(), 0);
    }
}
