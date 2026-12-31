use crate::model::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
};

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Metric {
    Total,
    Core(usize),
    Memory,
    Disk(u32),
    Link(u32),
}
#[derive(Clone, Copy)]
struct Value {
    x: f64,
    weight: f64,
    active: bool,
}
impl Value {
    fn new(x: f64, active: bool) -> Self {
        Self {
            x,
            weight: 1.,
            active,
        }
    }
}
type Series = BTreeMap<Metric, Vec<Option<Value>>>;
impl Metric {
    fn label(self) -> String {
        match self {
            Self::Total => "전체 CPU 부하".into(),
            Self::Core(i) => format!("논리 CPU {i} 사용률"),
            Self::Memory => "메모리 페이지 출력".into(),
            Self::Disk(i) => format!("디스크 {i} 대기"),
            Self::Link(i) => format!("연결 {i} 오류·드롭"),
        }
    }
    fn unit(self) -> &'static str {
        match self {
            Self::Memory => "쪽/초",
            Self::Disk(_) => "ms",
            Self::Link(_) => "건/구간",
            _ => "%",
        }
    }
    fn read(self, f: &Frame) -> Option<Value> {
        if f.gap.is_some() {
            return None;
        }
        Some(match self {
            Self::Total => {
                let x = f.cpu.as_ref().ok()?.total;
                Value::new(x, x >= 85.)
            }
            Self::Core(i) => {
                let x = *f.cpu.as_ref().ok()?.cores.get(i)?;
                Value::new(x, x >= 90.)
            }
            Self::Disk(id) => {
                let d = f.disks.as_ref().ok()?.get(&id)?;
                let io = d.both()?;
                let q = d.queue.as_ref().ok()?;
                let x = if io.count > 0 {
                    io.millis / io.count as f64
                } else {
                    0.
                };
                Value {
                    x,
                    weight: io.count as f64,
                    active: x >= 20. && *q >= 1. && io.count >= 3,
                }
            }
            Self::Memory => {
                let m = f.mem.as_ref().ok()?;
                let out = *f.pages_out.as_ref().ok()?;
                let slow = f
                    .disks
                    .as_ref()
                    .ok()?
                    .values()
                    .filter_map(|d| d.both())
                    .any(|i| i.count >= 3 && i.millis >= 20. * i.count as f64);
                Value::new(
                    out,
                    m.avail < m.total * 0.08 && m.commit > m.limit * 0.85 && out >= 100. && slow,
                )
            }
            Self::Link(i) => {
                let t = f.links.as_ref().ok()?.get(&i)?.stats.as_ref().ok()?;
                let x = t.errors as f64 + t.drops as f64;
                Value::new(x, x >= 1.)
            }
        })
    }
    fn increased(self, v: f64, base: f64) -> bool {
        match self {
            Self::Total | Self::Core(_) => v >= base + 15.,
            Self::Disk(_) => v >= base * 2. && v >= base + 5.,
            Self::Memory => v >= base * 2. && v >= base + 30.,
            Self::Link(_) => v > base * 2.,
        }
    }
}
pub type Window = (usize, usize);
pub fn windows(marks: &[f64]) -> Vec<Window> {
    let mut ranges: Vec<Window> = Vec::new();
    for &mark in marks {
        let lo = (mark - 10.).max(0.).floor() as usize;
        let hi = (mark + 5.).min(SECONDS as f64).ceil() as usize;
        if let Some(prev) = ranges.last_mut()
            && prev.1 >= lo
        {
            prev.1 = prev.1.max(hi)
        } else {
            ranges.push((lo, hi))
        }
    }
    ranges
}
pub fn by_slot(run: &Run) -> Vec<Option<&Frame>> {
    let mut frames = vec![None; SECONDS as usize];
    for f in &run.frames {
        if f.gap.is_none() {
            frames[f.slot as usize - 1] = Some(f)
        }
    }
    frames
}
struct Input {
    series: Series,
    valid: Vec<bool>,
    work: Vec<Option<usize>>,
    ranges: Vec<Window>,
}
impl Input {
    fn from(run: &Run) -> Self {
        let frames = by_slot(run);
        let mut metrics = BTreeSet::from([Metric::Total, Metric::Memory]);
        let mut names = BTreeMap::new();
        for f in frames.iter().flatten() {
            if let Ok(c) = &f.cpu {
                metrics.extend((0..c.cores.len()).map(Metric::Core))
            }
            if let Ok(d) = &f.disks {
                metrics.extend(d.keys().copied().map(Metric::Disk))
            }
            if let Ok(l) = &f.links {
                metrics.extend(
                    l.iter()
                        .filter(|(_, v)| v.up)
                        .map(|(k, _)| Metric::Link(*k)),
                )
            }
        }
        let mut series: Series = metrics
            .into_iter()
            .map(|m| {
                (
                    m,
                    frames.iter().map(|f| f.and_then(|f| m.read(f))).collect(),
                )
            })
            .collect();
        // 출력 증가와 동시에 실제 가용량 감소가 있어야 메모리 압박 신호로 센다.
        if let Some(series) = series.get_mut(&Metric::Memory) {
            for (i, point) in series.iter_mut().enumerate() {
                if let Some(value) = point {
                    let free =
                        |x: usize| frames[x].and_then(|f| f.mem.as_ref().ok()).map(|m| m.avail);
                    value.active &= i > 0
                        && free(i - 1)
                            .zip(free(i))
                            .is_some_and(|(before, after)| before > after);
                }
            }
        }
        let work = frames
            .iter()
            .map(|f| {
                let top = (*f)?.apps.as_ref().ok()?.top.first()?;
                if top.cpu < 5. {
                    return None;
                }
                let n = names.len();
                Some(*names.entry(&top.name).or_insert(n))
            })
            .collect();
        Self {
            series,
            valid: frames.iter().map(Option::is_some).collect(),
            work,
            ranges: windows(&run.marks),
        }
    }
}
#[derive(Default, Debug, PartialEq)]
pub struct Verdict {
    pub title: String,
    pub observations: Vec<String>,
    pub next: String,
    pub evidence: String,
}
fn average<'a>(points: impl Iterator<Item = &'a Value>) -> Option<(f64, usize)> {
    let (mut sum, mut weight, mut n) = (0., 0., 0);
    for p in points.filter(|v| v.weight > 0.) {
        sum += p.x * p.weight;
        weight += p.weight;
        n += 1
    }
    (weight > 0.).then(|| (sum / weight, n))
}
fn persistent(points: &[Option<Value>]) -> bool {
    points
        .windows(2)
        .any(|w| w.iter().all(|v| v.is_some_and(|v| v.active)))
}
pub fn analyze(run: &Run) -> Verdict {
    let mut v = decide(&Input::from(run));
    if run.marks.is_empty()
        && run.frames.iter().any(|f| {
            f.gap.is_none()
                && (f.cpu.is_err()
                    || f.mem.is_err()
                    || f.apps.is_err()
                    || f.disks.is_err()
                    || f.links.is_err())
        })
    {
        v.title = "일부 지표를 확인할 수 없어요".into();
        v.observations
            .push("빠진 값은 전체 기록에서 확인하세요.".into());
    }
    v
}

fn decide(input: &Input) -> Verdict {
    let mut v = Verdict {
        title: "지금은 바꿀 설정이 없습니다".into(),
        next: "같은 작업을 하다가 끊기면 그 순간을 표시해 주세요.".into(),
        ..Default::default()
    };
    let ranges = &input.ranges;
    if ranges.is_empty() && input.valid.contains(&false) {
        v.title = "측정이 중간에 끊겼어요".into();
        v.next = "연결과 전원 상태가 안정되면 다시 측정해 주세요.".into();
        v.observations
            .push("빠진 구간을 앞뒤 값으로 채우지 않았어요.".into());
        return v;
    }
    if ranges.is_empty() {
        v.observations
            .push("표시한 순간이 없어 증상과의 관련성을 판단할 수 없어요.".into());
        return v;
    }
    // 절전·시계 변경·장치 교체로 끊긴 구간을 가로질러 비교하지 않는다.
    let control: Vec<_> = (0..input.valid.len())
        .filter(|i| input.valid[*i] && !ranges.iter().any(|&(a, b)| (a..b).contains(i)))
        .collect();
    let _ = writeln!(
        v.evidence,
        "표시 전 10초부터 이후 5초까지를 제외한 {}개 구간에서 비교 대상을 골랐습니다. 전체 CPU의 5% 이상을 쓴 상위 앱이 표시 구간의 절반 이상에서 같으면 그 앱이 바쁜 구간끼리 비교합니다. 그 외에는 상위 앱이 5% 미만인 구간을 사용합니다.",
        control.len()
    );
    if ranges
        .iter()
        .any(|&(a, b)| input.valid[a..b].contains(&false))
    {
        v.title = "표시한 구간을 확인할 수 없어요".into();
        v.observations
            .push("수집 공백이 있어 앞뒤 값으로 판단하지 않았습니다.".into());
        return v;
    }
    if control.len() < 5 {
        v.title = "비교할 구간이 부족해요".into();
        v.observations
            .push("표시하지 않은 구간이 5개 이상 필요합니다.".into());
        return v;
    }
    let mut hits: BTreeMap<Metric, Vec<String>> = BTreeMap::new();
    let mut other = false;
    let mut comparison = None;
    let mut missing = BTreeSet::new();
    if !input.series.keys().any(|x| matches!(x, Metric::Disk(_))) {
        missing.insert("물리 디스크".into());
    }
    if !input.series.keys().any(|x| matches!(x, Metric::Link(_))) {
        missing.insert("활성 연결".into());
    }
    for &(a, b) in ranges {
        let mut jobs = BTreeMap::<usize, usize>::new();
        for j in input.work[a..b].iter().flatten() {
            *jobs.entry(*j).or_default() += 1
        }
        let dominant = jobs
            .into_iter()
            .max_by_key(|p| p.1)
            .filter(|p| p.1 * 2 >= b - a)
            .map(|p| p.0);
        let baseline: Vec<_> = control
            .iter()
            .copied()
            .filter(|i| input.valid[a.min(*i)..b.max(*i + 1)].iter().all(|x| *x))
            .filter(|i| input.work[*i] == dominant)
            .collect();
        let _ = writeln!(
            v.evidence,
            "\n{}~{}초  ·  표시 전후 표본 {}개 / 유사 부하 표본 {}개",
            a,
            b,
            b - a,
            baseline.len()
        );
        if baseline.len() < 5 {
            other = true;
            v.evidence
                .push_str("다른 조건 · 상위 앱 부하가 유사한 비교 구간이 부족합니다.\n");
            continue;
        }
        for (&m, points) in &input.series {
            let target = &points[a..b];
            if target.iter().any(Option::is_none) {
                missing.insert(m.label());
                continue;
            }
            let Some((x, n)) = average(target.iter().flatten()) else {
                continue;
            };
            let Some((base, k)) = average(baseline.iter().filter_map(|&i| points[i].as_ref()))
            else {
                missing.insert(m.label());
                continue;
            };
            if k < 5 {
                let _ = writeln!(v.evidence, "{} 비교 표본 부족 ({k}개)", m.label());
                missing.insert(m.label());
                continue;
            }
            if m == Metric::Total {
                comparison = Some(format!(
                    "표시 전후 {a}~{b}초  ·  CPU 평균 {x:.1}% ({n}개)   /   비교 {base:.1}% ({k}개)"
                ));
            }
            let unit = m.unit();
            let line = format!(
                "{}   {x:.2}{unit} ({n}개) / 비교 {base:.2}{unit} ({k}개)",
                m.label()
            );
            let _ = writeln!(v.evidence, "{line}");
            if persistent(target) && m.increased(x, base) {
                hits.entry(m).or_default().push(line);
            }
        }
    }
    if !missing.is_empty() {
        let _ = writeln!(
            v.evidence,
            "누락으로 제외한 항목  {}",
            missing.iter().cloned().collect::<Vec<_>>().join(", ")
        );
    }
    let mut ranked = hits.into_iter().collect::<Vec<_>>();
    ranked.sort_by_key(|(m, lines)| (std::cmp::Reverse(lines.len()), *m));
    let mut cpu_seen = false;
    let mut selected = Vec::new();
    let mut repeated = false;
    for (m, lines) in ranked {
        if matches!(m, Metric::Core(_) | Metric::Total) {
            if cpu_seen {
                continue;
            }
            cpu_seen = true;
        }
        let n = lines.len();
        let status = if n >= 2 { "후보" } else { "관찰" };
        repeated |= n >= 2;
        selected.push(m);
        v.observations
            .push(format!("{status} {n}회  ·  {}", lines[0]));
        if v.observations.len() == 3 {
            break;
        }
    }
    if let Some(&m) = selected.first() {
        v.title = if repeated {
            format!("{} 신호가 반복됐어요", m.label())
        } else {
            "표시한 시각에 변화가 있었어요".into()
        };
        v.next = match m {
            Metric::Total | Metric::Core(_) => {
                "같은 작업에서 상위 앱의 CPU 사용이 다시 겹치는지 확인하세요."
            }
            Metric::Memory => "동시에 쓰는 앱 수만 달리해 다시 측정해 보세요.",
            Metric::Disk(_) => "다음 측정에서 저장 작업이 겹친 시각을 확인하세요.",
            Metric::Link(_) => "같은 연결에서 오류와 끊김이 다시 겹치는지 확인하세요.",
        }
        .into();
        v.evidence.push_str("한 번의 동시 발생은 관찰입니다. 다른 작업이나 외부 서비스의 영향은 배제하지 못합니다.\n");
    } else if other {
        v.title = "작업 조건이 달라 비교하기 어려워요".into();
        v.observations
            .push("다른 조건에서 얻은 수치는 원인 판단에서 제외했어요.".into());
    } else if !missing.is_empty() {
        v.title = "일부 지표를 확인할 수 없어요".into();
        v.observations
            .push("확인 가능한 지표에서는 뚜렷한 차이를 찾지 못했어요.".into());
    } else {
        v.observations
            .push("비교한 지표에서 끊김과 함께 반복되는 신호를 찾지 못했어요.".into());
    }
    if selected.is_empty()
        && let Some(line) = comparison
    {
        v.observations.push(line);
    }
    v
}
