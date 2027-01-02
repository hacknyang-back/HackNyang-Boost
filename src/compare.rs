use crate::{diagnose::by_slot, model::*};
use std::{collections::VecDeque, fmt::Write};

#[derive(Default)]
pub struct History(VecDeque<Sample>);
struct Sample {
    elapsed: f64,
    vm_range: Option<(usize, usize)>,
    mains: Option<bool>,
    utc: String,
    valid: usize,
    marks: usize,
    cpu: Option<f64>,
    min_free: Option<f64>,
    out: Option<f64>,
    delay: Option<f64>,
    browser: Option<f64>,
    vm: Option<f64>,
}
fn mean(it: impl Iterator<Item = Option<f64>>) -> Option<f64> {
    let xs = it.collect::<Option<Vec<_>>>()?;
    (!xs.is_empty()).then(|| xs.iter().sum::<f64>() / xs.len() as f64)
}
impl History {
    pub fn record(&mut self, run: &Run) {
        let frames = by_slot(run).into_iter().flatten().collect::<Vec<_>>();
        let cpu = mean(frames.iter().map(|f| f.cpu.as_ref().ok().map(|v| v.total)));
        let min_free = frames
            .iter()
            .map(|f| f.mem.as_ref().ok().map(|v| v.avail))
            .collect::<Option<Vec<_>>>()
            .and_then(|v| v.into_iter().reduce(f64::min));
        let out = mean(frames.iter().map(|f| f.pages_out.as_ref().ok().copied()));
        let group = |i: usize| mean(frames.iter().map(|f| f.activity.cpu[i]));
        let mut ms = 0.;
        let mut n = 0.;
        let complete = frames.iter().all(|f| {
            f.disks.as_ref().is_ok_and(|d| {
                d.values().all(|d| {
                    if let Some(io) = d.both() {
                        if io.count > 0 {
                            ms += io.millis;
                            n += io.count as f64;
                        }
                        true
                    } else {
                        false
                    }
                })
            })
        });
        if self.0.len() == 3 {
            self.0.pop_front();
        }
        let sizes = frames
            .iter()
            .map(|f| f.apps.as_ref().ok().map(|a| a.book.vm.len()))
            .collect::<Option<Vec<_>>>();
        let vm_range = sizes.and_then(|v| Some((*v.iter().min()?, *v.iter().max()?)));
        let mut power = windows_sys::Win32::System::Power::SYSTEM_POWER_STATUS::default();
        let mains =
            (unsafe { windows_sys::Win32::System::Power::GetSystemPowerStatus(&mut power) } != 0
                && power.ACLineStatus <= 1)
                .then_some(power.ACLineStatus == 1);
        self.0.push_back(Sample {
            elapsed: run.elapsed,
            vm_range,
            mains,
            utc: run.utc.clone(),
            valid: frames.len(),
            marks: run.marks.len(),
            cpu,
            min_free,
            out,
            delay: (complete && n > 0.).then_some(ms / n),
            browser: group(0),
            vm: group(1),
        });
    }
    pub fn display(&self) -> String {
        let mut s = String::from(
            "최근 3회 비교   ·   앱을 닫으면 지워집니다.\nA 원래 상태 → B 시험 상태 → A′ 원래 상태 재확인 순으로 같은 작업을 반복하세요.\n이 화면은 측정 순서만 보여 줍니다. 실제 변경·복원과 작업 일치 여부는 별도 확인이 필요합니다.\n\n",
        );
        for (i, r) in self.0.iter().enumerate() {
            let _ = writeln!(
                s,
                "{}회   {}   유효 {}개   표시 {}회",
                i + 1,
                r.utc,
                r.valid,
                r.marks
            );
            let _ = writeln!(
                s,
                "  경과 {:.2}초  ·  VM 호스트 프로세스 {}  ·  종료 시 전원 {}",
                r.elapsed,
                r.vm_range
                    .map_or("미확인".into(), |(a, b)| format!("{a}~{b}개")),
                match r.mains {
                    Some(true) => "AC",
                    Some(false) => "배터리",
                    None => "미확인",
                }
            );
        }
        let complete = self.0.len() == 3 && self.0.iter().all(|r| r.valid == SECONDS as usize);
        if complete
            && self.0.iter().any(|r| {
                r.vm_range != self.0[0].vm_range
                    || r.mains != self.0[0].mains
                    || r.vm_range.is_none_or(|(a, b)| a != b)
                    || r.mains.is_none()
            })
        {
            s.push_str("환경 변경 또는 미확인 · 수치 차이만 제공합니다.\n");
        }
        s.push_str("\n지표   ·   시간순   ·   괄호는 두 번째와 양쪽 평균의 차이\n");
        let mut row = |name: &str, read: fn(&Sample) -> Option<f64>| {
            let vals = self.0.iter().map(read).collect::<Vec<_>>();
            let _ = write!(s, "{name}    ");
            for x in &vals {
                match x {
                    Some(v) => {
                        let _ = write!(s, "{v:.2}    ");
                    }
                    None => s.push_str("미확인    "),
                }
            }
            if complete && let [Some(a), Some(b), Some(c)] = vals[..] {
                let _ = write!(s, "({:+.2})", b - (a + c) / 2.);
            }
            s.push('\n');
        };
        row("전체 CPU %", |r| r.cpu);
        row("브라우저 CPU %", |r| r.browser);
        row("VM 호스트 CPU %", |r| r.vm);
        row("최소 가용 MiB", |r| r.min_free);
        row("페이지 출력/초", |r| r.out);
        row("디스크 평균 ms", |r| r.delay);
        s.push_str(if complete {
            "\n설정·작업 완료 시간·부작용 검증 전입니다. 효과 판정 보류."
        } else {
            "\n각 60개 구간을 확보한 세 회차가 필요합니다. 결측값은 차이를 계산하지 않습니다."
        });
        s
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rolling_history_and_missing() {
        let mut h = History::default();
        for i in 0..4 {
            h.record(&Run {
                utc: format!("시험{i}"),
                ..Default::default()
            });
        }
        let s = h.display();
        assert!(!s.contains("시험0"));
        assert!(s.contains("시험3"));
        assert!(s.contains("미확인"));
        assert!(!s.contains("(+"));
    }
}
