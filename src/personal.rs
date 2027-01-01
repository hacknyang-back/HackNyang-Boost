//! Session-only references. A normal workload is labelled by its user.
use crate::model::*;
use std::{collections::VecDeque, fmt::Write};
use windows_sys::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

fn hot(b: &Beat) -> bool {
    b.peak >= 95. && b.total < 80.
}
fn overlaps(f: &Frame) -> bool {
    f.apps.as_ref().is_ok_and(|a| {
        a.book.groups[..5]
            .iter()
            .filter(|g| g.complete_cpu().is_some_and(|v| v >= 1.))
            .count()
            >= 2
    })
}
pub fn bursts(run: &Run) -> String {
    let mut s = String::new();
    let mut hidden = 0;
    let mut together = 0;
    let mut near = 0;
    let mut event = None;
    for b in run.beats.iter().filter(|b| hot(b)) {
        let Some(frame) = run
            .frames
            .iter()
            .find(|f| f.gap.is_none() && f.at >= b.at && f.at - f.dt < b.at)
        else {
            continue;
        };
        if !frame
            .cpu
            .as_ref()
            .is_ok_and(|c| c.cores.iter().all(|&x| x < 95.))
        {
            continue;
        }
        hidden += 1;
        together += usize::from(overlaps(frame));
        let marked = run.marks.iter().any(|&t| (t - b.at).abs() <= 1.);
        near += usize::from(marked);
        if marked || event.is_none() {
            event = Some(b);
        }
    }
    if let Some(b) = event {
        let _ = writeln!(
            s,
            "1초 평균에 가려진 포화 {hidden}구간 · 표시 ±1초 {near} · 여러 작업 활동과 겹침 {together}\n예시 +{:.2}초 · {:.0}ms 동안 논리 CPU {} {:.1}% / 전체 {:.1}%",
            b.at,
            b.dt * 1000.,
            b.core,
            b.peak,
            b.total
        );
        s.push_str(if near>0 {"끊긴 시각과 가까워요. 같은 작업에서 반복되는지 보세요. 특정 앱이 원인인지는 알 수 없어요.\n"} else {"포화만으로 작업을 바꾸지 마세요. 불편한 순간을 표시하면 전후를 비교합니다.\n"});
    } else if run.beats.len() < 216 {
        s.push_str("짧은 포화 판단 자료가 부족해요.\n");
    } else {
        s.push_str("1초 평균에 가려진 짧은 CPU 포화는 관측되지 않았어요.\n");
    }
    let _ = writeln!(
        s,
        "250ms 목표 {}/240구간 · 추가 조회 총 {:.1}ms · 부스트냥 화면 타이머 50ms 이상 지각 {}회",
        run.beats.len(),
        run.fine_ms,
        run.stalls.len()
    );
    if let Some((at, delay)) = run.stalls.iter().max_by(|a, b| a.1.total_cmp(&b.1)) {
        let _ = writeln!(
            s,
            "창 타이머 최대 지각 +{at:.1}초에 {delay:.1}ms · 키 입력 지연은 미측정"
        );
    }
    s
}
#[derive(PartialEq)]
struct Context {
    logical: u32,
    ac: u8,
    vm: Vec<(u32, u64)>,
    groups: u8,
}
struct Sample {
    key: Context,
    metrics: [f64; 5],
    marks: usize,
    number: u64,
}
const LABELS: [&str; 5] = [
    "CPU 평균 %",
    "짧은 포화 비율 %",
    "CPU 대기 비율 %",
    "느린 I/O 비율 %",
    "메모리 압박 비율 %",
];
const FLOOR: [f64; 5] = [10., 3., 5., 5., 5.];
impl Sample {
    fn build(run: &Run, ac: u8, number: u64) -> Option<Self> {
        if run.logical == 0 || run.frames.len() != 60 || run.beats.len() < 216 || ac > 1 {
            return None;
        }
        let vm = run.frames.first()?.apps.as_ref().ok()?.book.vm.clone();
        let mut seen = [0; 5];
        let mut v = [0.; 5];
        let mut known = 0;
        for f in &run.frames {
            let a = f.apps.as_ref().ok()?;
            if f.gap.is_some() || a.book.truncated > 0 || a.book.vm != vm || a.valid == 0 {
                return None;
            }
            for (n, g) in seen.iter_mut().zip(&a.book.groups) {
                *n += usize::from(g.n > 0);
            }
            let cpu = f.cpu.as_ref().ok()?.total;
            let m = f.mem.as_ref().ok()?;
            if m.total <= 0. || m.limit <= 0. {
                return None;
            }
            v[0] += cpu / 60.;
            if let (Some(q), Ok(ds), Ok(out)) = (f.activity.queue, &f.disks, &f.pages_out)
                && !ds.is_empty()
                && ds.values().all(|d| d.both().is_some() && d.queue.is_ok())
            {
                known += 1;
                if cpu >= 85. && q >= 2 {
                    v[2] += 1.;
                }
                if ds.values().any(|d| {
                    d.both()
                        .is_some_and(|io| io.count >= 3 && io.millis >= 20. * io.count as f64)
                        && d.queue.as_ref().is_ok_and(|&q| q >= 1.)
                }) {
                    v[3] += 1.;
                }
                if m.commit >= 0.95 * m.limit || (m.avail < 0.08 * m.total && *out >= 100.) {
                    v[4] += 1.;
                }
            }
        }
        if known < 54 {
            return None;
        }
        for x in &mut v[2..] {
            *x *= 100. / known as f64;
        }
        v[1] = run.beats.iter().filter(|b| hot(b)).count() as f64 * 100. / run.beats.len() as f64;
        let groups = seen
            .iter()
            .enumerate()
            .fold(0, |mask, (i, n)| mask | (((*n >= 5) as u8) << i));
        Some(Self {
            key: Context {
                logical: run.logical,
                ac,
                vm,
                groups,
            },
            metrics: v,
            marks: run.marks.len(),
            number,
        })
    }
}
fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    (v[(v.len() - 1) / 2] + v[v.len() / 2]) / 2.
}
#[derive(Default)]
pub struct Diary {
    recent: VecDeque<Sample>,
    normal: VecDeque<u64>,
    number: u64,
}
impl Diary {
    pub fn record(&mut self, run: &Run) {
        let mut p = SYSTEM_POWER_STATUS::default();
        let ac = if unsafe { GetSystemPowerStatus(&mut p) } != 0 {
            p.ACLineStatus
        } else {
            255
        };
        self.record_power(run, ac);
    }
    fn record_power(&mut self, run: &Run, ac: u8) {
        self.number += 1;
        if let Some(s) = Sample::build(run, ac, self.number) {
            if self.recent.len() == 16 {
                self.recent.pop_front();
            }
            self.recent.push_back(s);
            self.normal
                .retain(|n| self.recent.iter().any(|s| s.number == *n));
        }
    }
    fn current(&self) -> Option<&Sample> {
        self.recent.back().filter(|s| s.number == self.number)
    }
    pub fn summary(&self) -> String {
        let Some(now) = self.current() else {
            return "\n\n내 기준 · 표본 부족, 공백 또는 구성 변동으로 이번 비교를 건너뜁니다.\n"
                .into();
        };
        let matched: Vec<_> = self
            .recent
            .iter()
            .filter(|s| s.number != now.number && s.key == now.key)
            .collect();
        let refs: Vec<_> = matched
            .iter()
            .filter(|s| self.normal.contains(&s.number))
            .collect();
        let mut out = format!(
            "\n\n내 기준 · 이번 측정을 제외한 유사 조건 {}회 / 평소로 등록한 비교 대상 {}회\n",
            matched.len(),
            refs.len()
        );
        let mut differences = [0usize; 4];
        for sample in self
            .recent
            .iter()
            .filter(|s| self.normal.contains(&s.number) && s.number != now.number)
        {
            let key = &sample.key;
            for (n, changed) in differences.iter_mut().zip([
                key.logical != now.key.logical,
                key.ac != now.key.ac,
                key.vm != now.key.vm,
                key.groups != now.key.groups,
            ]) {
                *n += usize::from(changed);
            }
        }
        if differences.iter().any(|&n| n > 0) {
            let [cpu, power, vm, groups] = differences;
            let _ = writeln!(
                out,
                "등록했지만 조건이 달라 제외 · 논리 CPU 수 {cpu}회 / 전원 {power}회 / VM {vm}회 / 작업 그룹 {groups}회 (중복 가능)"
            );
        }
        let repeats = matched
            .iter()
            .filter(|s| (2..5).any(|i| now.metrics[i] >= 5. && s.metrics[i] >= 5.))
            .count();
        let pressure = now.metrics[2..].iter().any(|&v| v >= 5.);
        if pressure && repeats > 0 {
            let _ = writeln!(
                out,
                "이전 {repeats}회와 이번에 압박 신호가 반복됐어요. 다음 큰 일은 여유가 돌아온 뒤 검토하세요."
            );
        } else if !pressure && now.marks == 0 {
            out.push_str("지속 압박이 뚜렷하지 않아요. 불편이 없다면 그대로 사용하세요.\n");
        }
        if refs.len() < 3 {
            out.push_str("편하게 일한 1분을 세 번 등록하면 평소 범위와 비교합니다.\n");
        } else {
            out.push_str("이번 / 평소 중앙값 / 주의선 · 평소 값도 자원 한도를 보장하지 않아요.\n");
            for i in 0..5 {
                let mut values: Vec<_> = refs.iter().map(|s| s.metrics[i]).collect();
                let mid = median(&mut values);
                for x in &mut values {
                    *x = (*x - mid).abs();
                }
                let threshold = mid + (3. * median(&mut values)).max(FLOOR[i]);
                let _ = writeln!(
                    out,
                    "{}  {:.1} / {:.1} / {:.1}  {}",
                    LABELS[i],
                    now.metrics[i],
                    mid,
                    threshold,
                    if now.metrics[i] > threshold {
                        "평소보다 높음"
                    } else {
                        ""
                    }
                );
            }
        }
        out
    }
    pub fn display(&mut self, id: i32) -> String {
        let note = match id {
            120 => match self.current() {
                None => "자료가 불충분해 등록하지 않았어요.",
                Some(s) if s.marks != 0 => "끊김 표시가 있는 측정은 등록하지 않아요.",
                Some(_) if self.normal.contains(&self.number) => "이미 등록한 측정입니다.",
                Some(_) => {
                    self.normal.push_back(self.number);
                    "이번 1분을 평소로 등록했어요."
                }
            },
            121 => {
                self.normal.clear();
                "평소 등록만 지웠습니다."
            }
            _ => "편하게 일한 측정에서만 ‘평소로 등록’을 누르세요.",
        };
        format!(
            "{note}{}\n최근 유효 16회까지 · 앱을 닫으면 지워져요.\n논리 CPU 수, 종료 시 전원, VM 프로세스, 5초 이상 보인 작업 그룹을 맞춥니다. 업무량과 앱 내부 상태는 알 수 없어요.\n주의선은 평소 중앙값에 중앙 절대 편차의 3배 또는 지표별 최소 차이 중 큰 값을 더합니다. 자동 조치에 사용하지 않습니다.",
            self.summary()
        )
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn run() -> Run {
        let mut r = crate::tests::fixture();
        r.marks.clear();
        for f in &mut r.frames {
            f.activity.queue = Some(0);
        }
        r.beats = (1..=240)
            .map(|i| Beat {
                at: i as f64 / 4.,
                dt: 0.25,
                peak: 20.,
                total: 10.,
                core: 0,
            })
            .collect();
        r
    }
    #[test]
    fn d01_personal() {
        let mut r = run();
        let mut d = Diary::default();
        for _ in 0..3 {
            d.record_power(&r, 1);
            d.display(120);
            assert!(d.display(120).contains("이미 등록"));
        }
        assert!(!d.summary().contains("주의선"));
        for b in &mut r.beats[..18] {
            b.peak = 100.;
        }
        d.record_power(&r, 1);
        assert!(d.summary().contains("평소보다 높음"));
        d.record_power(&r, 0);
        assert!(!d.summary().contains("주의선"));
        assert!(d.summary().contains("전원 3회"));
        r.frames[0].gap = Some("g".into());
        d.record_power(&r, 1);
        assert!(d.display(120).contains("등록하지"));
        d.display(121);
        assert!(d.normal.is_empty());
    }
    #[test]
    fn d05_reference_boundary() {
        let mut d = Diary::default();
        let mut r = run();
        d.record_power(&r, 1);
        d.display(120);
        for _ in 0..16 {
            d.record_power(&r, 1);
        }
        assert_eq!(d.recent.len(), 16);
        assert!(d.normal.is_empty());
        r.frames[12].apps.as_mut().unwrap().book.vm.push((100, 1));
        d.record_power(&r, 1);
        assert!(d.current().is_none());
        r.frames[12].apps.as_mut().unwrap().book.vm.clear();
        r.beats.truncate(215);
        d.record_power(&r, 1);
        assert!(d.current().is_none());
    }
    #[test]
    fn d02_hidden() {
        let mut r = run();
        r.beats[5].peak = 98.;
        r.marks.push(1.5);
        assert!(bursts(&r).contains("1구간 · 표시 ±1초 1"));
        r.frames[1].gap = Some("gap".into());
        assert!(!bursts(&r).contains("1구간"));
    }
}
