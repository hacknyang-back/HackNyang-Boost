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
                Value::new(out, m.total > 0. && m.avail < m.total * 0.08 && out >= 100.)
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
                let a = (*f)?.apps.as_ref().ok()?;
                if a.valid == 0 || a.book.truncated > 0 {
                    return None;
                }
                let g = &a.book.groups;
                let signature = (
                    &a.book.vm,
                    g[0].n / 5,
                    g[2].n / 3,
                    g[3].n.min(2),
                    g[4].n.min(2),
                    a.top
                        .first()
                        .filter(|p| p.cpu >= 5. && g.iter().all(|g| g.n == 0))
                        .map(|p| &p.name),
                );
                let n = names.len();
                Some(*names.entry(signature).or_insert(n))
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
    (weight > 0.).then_some((sum / weight, n))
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
                    || (f.disks.is_err() && !run.frames.iter().any(|s| s.disks.is_ok()))
                    || f.links.is_err())
        })
    {
        v.title = "일부 지표를 확인할 수 없어요".into();
        v.observations
            .push("빠진 값은 전체 기록에서 확인하세요.".into());
    }
    sustained(run, &mut v);
    v
}

// 연속 5개 유효 표본에서만 지속 상태를 보고한다. 사건 연관성은 별도로 판정한다.
fn sustained(run: &Run, v: &mut Verdict) {
    let mut found = [false; 6];
    for w in run.frames.windows(5) {
        if w.iter().any(|f| f.gap.is_some()) || w[4].slot != w[0].slot + 4 {
            continue;
        }
        let all = |p: fn(&Frame) -> bool| w.iter().all(p);
        found[0] |= all(|f| {
            f.mem
                .as_ref()
                .is_ok_and(|m| m.limit > 0. && m.commit >= m.limit * 0.95)
        });
        found[1] |= all(|f| Metric::Memory.read(f).is_some_and(|p| p.active))
            && w.windows(2)
                .filter(|p| p[0].mem.as_ref().unwrap().avail > p[1].mem.as_ref().unwrap().avail)
                .count()
                >= 3;
        found[2] |= all(|f| {
            f.cpu.as_ref().is_ok_and(|c| c.total >= 85.) && f.activity.queue.is_some_and(|q| q >= 2)
        });
        found[3] |= w[0].disks.as_ref().is_ok_and(|ds| {
            ds.keys().any(|&id| {
                w.iter()
                    .all(|f| Metric::Disk(id).read(f).is_some_and(|p| p.active))
            })
        });
        found[4] |= w[0].cpu.as_ref().is_ok_and(|c| {
            (0..c.cores.len()).any(|k| {
                w.iter()
                    .all(|f| Metric::Core(k).read(f).is_some_and(|p| p.active))
            })
        });
        found[5] |= all(|f| {
            f.pages_in.as_ref().is_ok_and(|&n| n >= 100.)
                && f.pages_out.as_ref().is_ok_and(|&n| n < 100.)
        });
    }
    let hints = [
        (
            "새 메모리 할당에 여유가 적어요",
            "커밋 한도 95% 이상 · 물리 RAM 여유와 별개입니다.",
            "작업 화면에서 전용 커밋이 늘어난 그룹을 확인하세요.",
        ),
        (
            "물리 메모리 압박이 이어졌어요",
            "가용 8% 미만, 반복 하락과 페이지 출력 100쪽/초 이상 · 디스크가 빨라도 나타납니다.",
            "현재 작업을 유지하고 다음 대형 작업만 늦춰 보세요.",
        ),
        (
            "CPU 작업이 줄을 섰어요",
            "전체 CPU 85% 이상과 대기 스레드 2개 이상",
            "다음 무거운 작업 하나만 시차를 두고 시작해 보세요.",
        ),
        (
            "저장장치 응답이 늦어졌어요",
            "같은 장치에서 20ms 이상, 요청 3건 이상과 대기열 1 이상 · 남은 용량과 별개입니다.",
            "다음 대량 복사만 나중에 시작해 보세요.",
        ),
        (
            "한 논리 CPU에 일이 몰렸어요",
            "같은 논리 CPU 90% 이상 · 실행 흐름의 이동과 원인은 미확인입니다.",
            "같은 일을 할 때 끊긴 순간을 표시하세요.",
        ),
        (
            "페이지 입력이 이어졌어요",
            "입력 100쪽/초 이상 · 앱 시작이나 파일 매핑도 가능해요. 페이지 파일 부족은 미확인입니다.",
            "앱을 연 직후였는지 확인하세요.",
        ),
    ];
    let mut first = true;
    for (i, (title, reason, next)) in hints.into_iter().enumerate() {
        if !found[i] || (i == 4 && found[2]) {
            continue;
        }
        let _ = writeln!(v.evidence, "\n지속 관측 (5초 이상)  {reason}");
        if first
            && run.marks.is_empty()
            && (v.title == "지금은 바꿀 설정이 없습니다"
                || v.title == "일부 지표를 확인할 수 없어요")
        {
            v.title = title.into();
            v.next = next.into();
            first = false;
        }
        if run.marks.is_empty() && v.observations.len() < 3 {
            v.observations.push(format!("지속 관측  ·  {reason}"))
        }
    }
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
        "표시 전 10초부터 이후 5초까지를 제외한 {}개 구간에서 비교 대상을 골랐습니다. 같은 VM 호스트 프로세스와 비슷한 브라우저·개발·컴파일·시험 프로세스 수를 비교합니다. 활동량과 작업 내용 일치는 미확인입니다.",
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
        let unknown = dominant.is_none() || input.work[a..b].contains(&None);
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
        if unknown {
            v.evidence
                .push_str("작업 구성 미확인 · 아래 차이는 참고용이며 후보에서 제외합니다.\n");
        }
        if baseline.len() < 5 {
            other = true;
            v.evidence
                .push_str("다른 조건 · 작업 구성이 유사한 비교 구간이 부족합니다.\n");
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
            if !unknown && persistent(target) && m.increased(x, base) {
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
            Metric::Memory => "기존 작업은 유지하고 다음 작업 시작만 늦춰 보세요.",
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
