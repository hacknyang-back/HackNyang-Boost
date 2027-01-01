//! Only five small summaries survive the live two-minute ring.
//! A user annotation is not an OS action or proof of causality.
use super::*;
use std::fmt::Write;

const AT: [f64; 5] = [0., 0., 60., 300., 600.];
const LABEL: [&str; 5] = ["전", "직후", "1분", "5분", "10분"];
#[derive(Default)]
struct Point {
    time: f64,
    free: f64,
    commit: f64,
    cpu: f64,
    read: Option<f64>,
    pages: Option<f64>,
    latency: Option<f64>,
    vm: Option<Vec<(u32, u64)>>,
    group: Option<f64>,
    power: Option<u8>,
}
fn ac() -> Option<u8> {
    use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};
    let mut p = SYSTEM_POWER_STATUS::default();
    (unsafe { GetSystemPowerStatus(&mut p) } != 0 && p.ACLineStatus <= 1).then_some(p.ACLineStatus)
}
impl Point {
    fn from(f: &Frame, origin: f64, mask: u16) -> Option<Self> {
        if f.gap.is_some() || f.cost > 50. {
            return None;
        }
        let m = f.mem.as_ref().ok()?;
        let ds = f.disks.as_ref().ok().filter(|d| !d.is_empty());
        let read = ds.and_then(|v| {
            v.values()
                .try_fold(0., |sum, d| Some(sum + d.read_bps.as_ref().ok()? / MIB))
        });
        let latency = ds
            .and_then(|v| {
                v.values().try_fold((0., 0.), |(n, t), d| {
                    let io = d.read.as_ref().ok()?;
                    Some((n + io.count as f64, t + io.millis))
                })
            })
            .and_then(|(n, t)| (n > 0.).then_some(t / n));
        let book = f
            .apps
            .as_ref()
            .ok()
            .map(|a| &a.book)
            .filter(|b| b.truncated == 0);
        let group = book.filter(|_| mask != 0).and_then(|b| {
            b.groups
                .iter()
                .enumerate()
                .filter(|(i, _)| mask & (1 << i) != 0)
                .try_fold(0., |sum, (_, g)| Some(sum + g.resident()?))
        });
        Some(Self {
            time: f.at - origin,
            free: m.avail,
            commit: m.commit,
            cpu: f.cpu.as_ref().ok()?.total,
            read,
            pages: f.pages_in.as_ref().ok().copied(),
            latency,
            group,
            power: ac(),
            vm: book.map(|b| b.vm.clone()),
        })
    }
}
#[derive(Clone, Copy, Debug)]
struct Trial {
    seconds: f64,
    units: f64,
    resume: f64,
    input: f64,
}
impl Trial {
    fn parse(raw: &str) -> Option<Self> {
        let mut v = raw.split_whitespace();
        let mut next = || {
            v.next()?
                .parse::<f64>()
                .ok()
                .filter(|n| n.is_finite() && *n >= 0.001 && *n <= 1e9)
        };
        let t = Self {
            seconds: next()?,
            units: next()?,
            resume: next()?,
            input: next()?,
        };
        (v.next().is_none() && t.units.fract() == 0.).then_some(t)
    }
    fn change(self, base: Self) -> i8 {
        if self.seconds > base.seconds * 1.03
            || self.resume > base.resume * 1.1
            || self.input > base.input * 1.1
        {
            -1
        } else {
            i8::from(self.seconds <= base.seconds * 0.9)
                | i8::from(self.resume <= base.resume * 0.9) << 1
                | i8::from(self.input <= base.input * 0.9) << 2
        }
    }
}
#[derive(Default)]
pub struct Study {
    origin: Option<f64>,
    mask: u16,
    points: [Option<Point>; 5],
    trials: [Option<Trial>; 5],
    interrupted: bool,
    pub index: usize,
    pub confirmed: bool,
    pub note: String,
}
impl Study {
    pub fn started(&self) -> bool {
        self.origin.is_some()
    }
    pub fn begin(&mut self, f: Option<&Frame>, now: f64, seconds_left: u64, mask: u16) {
        if self.started() {
            return;
        }
        if seconds_left < 607 {
            self.note = "남은 시간이 짧아요. 30분 또는 60분 관찰에서 시작하세요.".into();
            return;
        }
        let Some(p) = f
            .filter(|f| (0. ..=5.).contains(&(now - f.at)))
            .and_then(|f| Point::from(f, now, mask))
        else {
            self.note = "최근 정상 표본을 기다린 뒤 다시 누르세요.".into();
            return;
        };
        self.points[0] = Some(p);
        self.mask = mask;
        self.origin = Some(now);
        self.note = "조치 시점을 표시했어요. 다른 앱을 바꾸지 않습니다.".into();
    }
    pub fn observe(&mut self, f: &Frame) {
        let Some(start) = self.origin else { return };
        let dt = f.at - start;
        if !(0. ..=606.).contains(&dt) || self.points[4].is_some() {
            return;
        }
        if f.gap.is_some() {
            self.interrupted = true;
            return;
        }
        for (i, &target) in AT.iter().enumerate().skip(1) {
            // The first delta spanning the action mixes before/after traffic.
            if self.points[i].is_none()
                && (target..=target + if i == 1 { 10. } else { 6. }).contains(&dt)
                && dt >= f.dt
            {
                self.points[i] = Point::from(f, start, self.mask);
            }
        }
    }
    pub fn set(&mut self, raw: &str) {
        if let Some(t) = Trial::parse(raw) {
            self.trials[self.index] = Some(t);
            self.confirmed = false;
            self.note = format!("{} 기록 반영 · 조건을 다시 확인하세요.", LABEL[self.index]);
        } else {
            self.note = "양수 네 개를 공백으로 구분하세요. 건수는 정수입니다.".into()
        }
    }
    fn verdict(&self) -> &'static str {
        let Some(base) = self.trials[0] else {
            return "효과 미확인 · 같은 작업의 실측값을 입력할 수 있어요.";
        };
        let Some(first) = &self.points[0] else {
            return "효과 미확인 · 조치 전 자료 없음";
        };
        if self.interrupted
            || first.power.is_none()
            || first.vm.is_none()
            || self
                .points
                .iter()
                .flatten()
                .any(|p| p.vm != first.vm || p.power != first.power)
        {
            return "효과 미확인 · 공백 또는 전원·VM 조건 변동/미확인";
        }
        if self.trials.iter().flatten().any(|t| t.units != base.units) || !self.confirmed {
            return "효과 미확인 · 작업량과 동일 조건을 확인하세요.";
        }
        if self
            .trials
            .iter()
            .zip(&self.points)
            .any(|(t, p)| p.is_some() && t.is_some_and(|t| t.change(base) < 0))
        {
            return "부작용 후보 · 완료 시간 또는 지연 증가";
        }
        if self.points.iter().any(Option::is_none) || self.trials.iter().any(Option::is_none) {
            return "효과 미확인 · 다섯 시점 자료가 필요해요.";
        }
        let d = self.trials.map(|t| t.unwrap().change(base));
        if d[1..].iter().fold(7, |a, &b| a & b) > 0 {
            "효과 유지 후보 · 10분까지 각 시점 개선"
        } else if d[1..4].iter().any(|&v| v > 0) && d[4] == 0 {
            "일시적인 변화 · 10분 시점 개선 없음"
        } else {
            "효과 미확인 · 변화가 작거나 일관되지 않아요."
        }
    }
    pub fn text(&self, active: bool) -> String {
        let mut s = format!("{}\n{}\n", self.verdict(), self.note);
        if !self.started() {
            s.push_str("하던 일은 그대로 두고 새 작업의 시작을 미루는 등 한 가지만 바꿀 때 ‘조치 표시’를 누르세요. 10분간 관찰합니다.\n")
        } else if !active && self.points[4].is_none() {
            s.push_str("관찰 종료 · 빠진 시점은 추정하지 않습니다.\n")
        }
        let _ = writeln!(
            s,
            "입력 대상  {}  ·  완료 초 / 처리 건수 / 복귀 ms / 입력 지연 ms\n예시  12 100 80 5   (선택 입력 · 같은 성공 작업만)",
            LABEL[self.index]
        );
        s.push_str("시점  ·  경과 초  /  CPU %  /  가용·커밋·선택 그룹 전용 상주 MiB\n           디스크 읽기 MiB/s  /  읽기 ms  /  페이지 입력 수/s\n");
        let val = |v: Option<f64>| v.map_or_else(|| "—".into(), |x| format!("{x:.2}"));
        for (i, label) in LABEL.iter().enumerate() {
            if let Some(p) = &self.points[i] {
                let _ = writeln!(
                    s,
                    "{label}  {:+.1}초  /  {:.1}%  /  {:.0}  /  {:.0}  /  {}\n           {}  /  {}  /  {}",
                    p.time,
                    p.cpu,
                    p.free,
                    p.commit,
                    val(p.group),
                    val(p.read),
                    val(p.latency),
                    val(p.pages)
                );
            } else {
                let _ = writeln!(s, "{label}  —");
            }
            if let Some(t) = self.trials[i] {
                let _ = writeln!(
                    s,
                    "직접 기록  {}초 · {}건 · {:.2}건/초 · 복귀 {}ms · 입력 {}ms",
                    t.seconds,
                    t.units,
                    t.units / t.seconds,
                    t.resume,
                    t.input
                );
            }
        }
        if let Some(p) = &self.points[1]
            && let Some(q) = self.points[2..].iter().rev().flatten().next()
        {
            let _ = writeln!(
                s,
                "직후 → 최근  가용 {:+.1} MiB · 커밋 {:+.1} MiB",
                q.free - p.free,
                q.commit - p.commit
            );
        }
        let _ = writeln!(
            s,
            "표시 당시 그룹 {}개 · 구성원이 바뀔 수 있어요. — 미확인 또는 대기 중",
            self.mask.count_ones()
        );
        s.push_str("읽기와 페이지 입력은 PC 전체입니다. 같은 파일 재읽기인지 알 수 없어요. 앱 복귀와 입력은 자동 수집하지 않습니다.\n성공·작업량·VM·전원 등 동일 조건을 직접 확인하세요. 지연 또는 시간 10% 감소를 개선 후보로, 완료 3% 초과 또는 지연 10% 초과 증가를 부작용 후보로 봅니다. 단일 비교로 원인이나 반복 효과는 입증되지 않습니다.\n새 관찰을 시작하면 지워집니다.");
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn c02_trials() {
        for value in [
            "0 4 1 2",
            "NaN 1 2 3",
            "1 3.5 6 7",
            "1 2 3 4 5",
            "1 2 3 inf",
            "1 2 3",
        ] {
            assert!(Trial::parse(value).is_none());
        }
        let t = Trial::parse("1 100 10 5").unwrap();
        let mut s = Study {
            confirmed: true,
            points: std::array::from_fn(|i| {
                Some(Point {
                    power: Some(1),
                    vm: Some(vec![(1, 1)]),
                    free: 1000. * i as f64,
                    ..Default::default()
                })
            }),
            ..Default::default()
        };
        assert!(s.verdict().contains("미확인"));
        s.trials = [Some(t); 5];
        assert!(s.verdict().contains("미확인"));
        s.trials[0] = Trial::parse("2 100 10 5");
        assert!(s.verdict().contains("유지"));
        s.trials[4] = s.trials[0];
        assert!(s.verdict().contains("일시"));
        s.trials[3] = Trial::parse("1 100 10 7");
        assert!(s.verdict().contains("부작용"));
        s.trials[3] = Trial::parse("1 200 10 7");
        assert!(s.verdict().contains("미확인"));
        s.trials[3] = Some(t);
        s.points[2].as_mut().unwrap().vm = Some(vec![(1, 2)]);
        assert!(s.verdict().contains("미확인"));
        s.points[2] = None;
        assert!(s.verdict().contains("미확인"));
    }
    #[test]
    fn c03_time_windows() {
        let mut f = crate::tests::fixture().frames.remove(0);
        let mut s = Study::default();
        s.begin(Some(&f), 9., 1000, 0);
        assert!(!s.started());
        s.begin(Some(&f), 1.2, 600, 0);
        assert!(!s.started());
        s.begin(Some(&f), 1.2, 1000, 0);
        assert!(s.started());
        for time in [2., 3., 58., 68., 301.4, 601.5] {
            f.at = time;
            s.observe(&f);
        }
        assert!((s.points[1].as_ref().unwrap().time - 1.8).abs() < 1e-6);
        assert!(s.points[2].is_none() && s.points[3].is_some() && s.points[4].is_some());
        assert_eq!(s.points[1].as_ref().unwrap().latency, Some(1.));
    }
}
