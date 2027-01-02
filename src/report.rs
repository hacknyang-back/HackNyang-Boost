use crate::{diagnose::*, model::*};
use std::{collections::BTreeMap, fmt::Write};

pub struct Report {
    pub run: Run,
    pub verdict: Verdict,
    pub stats: [(String, String); 4],
    pub details: String,
    pub shared: String,
    pub timeline: String,
    pub valid: usize,
}
fn fmt<T>(r: &Reading<T>, f: impl FnOnce(&T) -> String) -> String {
    match r {
        Ok(x) => f(x),
        Err(e) => e.clone(),
    }
}
fn avg(iter: impl Iterator<Item = f64>) -> Option<f64> {
    let (sum, n) = iter.fold((0., 0), |(s, n), x| (s + x, n + 1));
    (n > 0).then_some(sum / n as f64)
}
fn number(n: Option<f64>, precision: usize, unit: &str) -> String {
    n.map(|x| format!("{x:.precision$}{unit}"))
        .unwrap_or_else(|| "확인 불가".into())
}
fn io_label(i: &Io) -> String {
    if i.count == 0 {
        "요청 없음".into()
    } else {
        format!("{:.3} ms ({}건)", i.millis / i.count as f64, i.count)
    }
}
fn stats(frames: &[&Frame]) -> [(String, String); 4] {
    let cpu = avg(frames
        .iter()
        .filter_map(|f| Some(f.cpu.as_ref().ok()?.total)));
    let m = frames.last().and_then(|f| f.mem.as_ref().ok());
    let mut requests = 0.;
    let mut ms = 0.;
    let mut observed = false;
    let mut nets: BTreeMap<u32, (f64, f64)> = BTreeMap::new();
    for f in frames {
        for io in f
            .disks
            .iter()
            .flat_map(|ds| ds.values())
            .filter_map(Disk::both)
        {
            observed = true;
            if io.count > 0 {
                requests += io.count as f64;
                ms += io.millis;
            }
        }
        for (id, l) in f.links.iter().flatten().filter(|(_, l)| l.physical) {
            if let Ok(t) = &l.stats {
                let v = nets.entry(*id).or_default();
                v.0 += t.incoming * f.dt;
                v.1 += f.dt;
            }
        }
    }
    let net = nets.iter().max_by(|(_, a), (_, b)| a.0.total_cmp(&b.0));
    [
        (number(cpu, 1, "%"), "전체 논리 CPU 평균".into()),
        (
            number(m.map(|m| m.avail / 1024.), 1, " GiB"),
            m.map(|m| format!("커밋 {:.1}/{:.1} GiB", m.commit / 1024., m.limit / 1024.))
                .unwrap_or_else(|| "커밋 확인 불가".into()),
        ),
        (
            if observed && requests == 0. {
                "요청 없음".into()
            } else {
                number((requests > 0.).then_some(ms / requests), 2, " ms")
            },
            if observed {
                format!("총 {requests:.0}건 가중 평균")
            } else {
                "유효 요청 수 미확인".into()
            },
        ),
        (
            number(net.map(|(_, s)| s.0 / s.1 / 1024.), 1, " KiB/s"),
            net.map(|(i, _)| format!("물리 연결 {i} 수신 평균"))
                .unwrap_or_else(|| "물리 연결 미확인".into()),
        ),
    ]
}
pub const LABELS: [&str; 4] = ["CPU 사용률", "가용 메모리", "디스크 지연", "네트워크"];
fn quality(run: &Run, valid: &[&Frame]) -> String {
    let mut s = String::new();
    for (idx, label) in ["브라우저", "VM 호스트"].iter().enumerate() {
        let values = valid
            .iter()
            .filter_map(|f| f.activity.cpu[idx])
            .collect::<Vec<_>>();
        if let Some(v) = avg(values.iter().copied()) {
            let _ = writeln!(
                s,
                "{label} CPU 평균 {v:.2}%   최대 {:.2}%   유효 {}개",
                values.iter().copied().fold(0., f64::max),
                values.len()
            );
        } else {
            let _ = writeln!(s, "{label} · 대상 없음 또는 확인 불가");
        }
    }
    let together = valid
        .iter()
        .filter(|f| f.activity.cpu.iter().all(|v| v.is_some_and(|x| x > 0.)))
        .count();
    let queue = valid.iter().filter_map(|f| f.activity.queue).max();
    let _ = writeln!(
        s,
        "동시 CPU 활동 확인 {together}개 구간    대기 스레드 최대 {}\n같은 시각의 활동만으로 자원 경합을 확정할 수 없습니다.",
        queue
            .map(|q| q.to_string())
            .unwrap_or_else(|| "미확인".into())
    );
    let _ = writeln!(
        s,
        "수집 시작  {}    경과 {:.3}초    표본 {}개 / 유효 구간 {}개",
        run.utc,
        run.elapsed,
        run.frames.len(),
        valid.len()
    );
    let _ = writeln!(
        s,
        "논리 CPU {}개   ·   수집 최장 {:.1} ms   ·   화면 타이머 최대 초과 {:.1} ms",
        run.logical,
        run.frames.iter().map(|f| f.cost).fold(0., f64::max),
        run.ui_delay
    );
    let _ = writeln!(
        s,
        "원본 표시  {}   ·   묶은 사건 {}개",
        if run.marks.is_empty() {
            "없음".into()
        } else {
            run.marks
                .iter()
                .map(|x| format!("{x:.2}초"))
                .collect::<Vec<_>>()
                .join(", ")
        },
        windows(&run.marks).len()
    );
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for f in valid {
        for (key, ok) in [
            ("CPU", f.cpu.is_ok()),
            ("메모리", f.mem.is_ok()),
            ("페이지 입력", f.pages_in.is_ok()),
            ("페이지 출력", f.pages_out.is_ok()),
            ("앱 목록", f.apps.is_ok()),
            ("디스크 목록", f.disks.is_ok()),
            ("연결 목록", f.links.is_ok()),
        ] {
            *counts.entry(key.into()).or_default() += usize::from(ok);
        }
        for (id, d) in f.disks.iter().flatten() {
            for (key, ok) in [
                ("읽기", d.read.is_ok()),
                ("쓰기", d.write.is_ok()),
                ("대기열", d.queue.is_ok()),
                ("읽은 양", d.read_bps.is_ok()),
                ("쓴 양", d.write_bps.is_ok()),
            ] {
                *counts.entry(format!("디스크 {id} {key}")).or_default() += usize::from(ok);
            }
        }
        for (id, l) in f.links.iter().flatten() {
            *counts
                .entry(format!(
                    "{} 연결 {id}",
                    if l.physical {
                        "물리"
                    } else {
                        "가상·기타"
                    }
                ))
                .or_default() += usize::from(l.stats.is_ok());
        }
    }
    s.push_str("\n유효 표본 수   ·   누락 사유는 전체 기록에서 확인하세요.\n");
    for (key, count) in counts {
        let _ = write!(s, "{key} {count}개     ");
    }
    s.push_str("\n\n자료 출처\nCPU는 Windows 프로세서 시간 차분, 앱은 GetProcessTimes와 시작 시각, 메모리는 GetPerformanceInfo 기준이며 결과 카드에는 마지막 유효 구간의 값이 표시됩니다. 앱은 전체 논리 CPU 대비 비율입니다. 상주 메모리에는 공유 페이지가 겹칠 수 있습니다.\n디스크와 페이지는 PDH 영문 카운터입니다. 지연은 요청당 구간 평균입니다. 요청이 없는 구간은 지연 비교에서 뺐습니다. 연결은 GetIfTable2로 읽었으며 서로 더하지 않았습니다. 링크 속도와 실제 전송량은 다릅니다.\n");
    s
}

// Local only. A group can participate without being the cause of a stall.
fn overlap(run: &Run) -> String {
    let mut s = String::from("\n작업이 겹친 구간 · 호스트에서 확인한 범위\n");
    let mut spans = windows(&run.marks);
    if spans.is_empty() {
        spans.push((0, SECONDS as usize));
    }
    let frames = by_slot(run);
    for (start, end) in spans {
        let span = &frames[start..end];
        if !run.marks.is_empty() {
            let _ = writeln!(s, "{start}~{end}초 · 끊김 주변");
            s.push_str(&crate::collect::pulse::describe(
                span.iter().flatten().copied(),
            ));
        }
        if span.iter().any(Option::is_none) {
            let _ = writeln!(s, "{start}~{end}초 · 공백으로 비교 제외");
            continue;
        }
        let mut counts = [0usize; 9];
        let mut cpu = [0.; 9];
        let mut together = 0;
        let mut pressure = 0;
        for f in span.iter().flatten() {
            let Ok(a) = &f.apps else { continue };
            let mut active = 0;
            for (k, g) in a.book.groups.iter().enumerate() {
                if let Some(v) = g.complete_cpu() {
                    counts[k] += 1;
                    cpu[k] += v;
                    if v >= 1. && k != 7 {
                        active += 1;
                    }
                }
            }
            if active >= 2 {
                together += 1;
                if f.cpu.as_ref().is_ok_and(|v| v.total >= 85.)
                    && f.activity.queue.is_some_and(|q| q >= 2)
                {
                    pressure += 1
                }
            }
        }
        let _ = writeln!(
            s,
            "{start}~{end}초 · 2그룹 이상이 각각 CPU 1% 이상인 표본 {together}개 · 그중 CPU 85% 이상과 대기 2개 이상 동반 {pressure}개"
        );
        for (k, n) in counts.into_iter().enumerate() {
            if n > 0 {
                let _ = write!(
                    s,
                    "{} {:.2}% ({}개)  ",
                    crate::ledger::NAMES[k],
                    cpu[k] / n as f64,
                    n
                );
            }
        }
        s.push('\n');
    }
    s.push_str("그룹별 유효 표본 평균입니다. 점유율은 낭비나 원인을 뜻하지 않아요. 프로세스 순위는 작업 화면에서 확인하세요.\n");
    s
}

fn timeline(run: &Run) -> String {
    let mut s =
        String::from("전체 기록   ·   각 구간이 끝난 시각 기준   ·   ◆ 표시는 증상 시각입니다.\n");
    let ranges = windows(&run.marks);
    for i in 0..SECONDS as usize {
        let Some(f) = run.frames.iter().find(|f| f.slot as usize == i + 1) else {
            let _ = writeln!(s, "{}초   수집 공백", i + 1);
            continue;
        };
        if let Some(cause) = &f.gap {
            let _ = writeln!(
                s,
                "{:.3}초   확인 불가 · {cause} (간격 {:.3}초)",
                f.at, f.dt
            );
            continue;
        }
        let region = if run
            .marks
            .iter()
            .any(|&m| m >= i as f64 && m < (i + 1) as f64)
        {
            "◆ 표시"
        } else if ranges.iter().any(|&(a, b)| (a..b).contains(&i)) {
            "표시 전후"
        } else {
            "비교 영역"
        };
        let _ = writeln!(
            s,
            "\n{:02}초   {}   경과 {:.3}초   간격 {:.3}초   수집 {:.1} ms",
            i + 1,
            region,
            f.at,
            f.dt,
            f.cost
        );
        let _ = writeln!(
            s,
            "CPU   {}",
            fmt(&f.cpu, |c| format!(
                "전체 {:.2}%   논리 CPU 순서(0부터)  {}",
                c.total,
                c.cores
                    .iter()
                    .map(|x| format!("{x:.1}%"))
                    .collect::<Vec<_>>()
                    .join("  ")
            ))
        );
        let _ = writeln!(
            s,
            "메모리   {}",
            fmt(&f.mem, |m| format!(
                "가용 {:.2} MiB   사용 {:.2} / 총 {:.2} MiB   커밋 {:.2} / {:.2} MiB",
                m.avail,
                m.total - m.avail,
                m.total,
                m.commit,
                m.limit
            ))
        );
        let a = &f.activity;
        let _ = writeln!(
            s,
            "동시 활동   브라우저 {} ({}개)   VM 호스트 {} ({}개)   대기 스레드 {}",
            number(a.cpu[0], 2, "%"),
            a.n[0],
            number(a.cpu[1], 2, "%"),
            a.n[1],
            number(a.queue.map(|x| x as f64), 0, "")
        );
        let num = |x: &Reading<f64>| fmt(x, |n| format!("{n:.2}"));
        let _ = writeln!(
            s,
            "페이지   입력 {}   출력 {} 쪽/초",
            num(&f.pages_in),
            num(&f.pages_out)
        );
        if let Err(e) = &f.disks {
            let _ = writeln!(s, "디스크   {e}");
        }
        for (id, d) in f.disks.iter().flatten() {
            let _ = writeln!(
                s,
                "디스크 {id}   읽기 {}   쓰기 {}   평균 대기열 {}",
                fmt(&d.read, io_label),
                fmt(&d.write, io_label),
                num(&d.queue)
            );
            let _ = writeln!(
                s,
                "   읽기 {} B/s   쓰기 {} B/s   {}",
                num(&d.read_bps),
                num(&d.write_bps),
                number(d.both().map(|x| x.count as f64 / f.dt), 2, " IOPS")
            );
        }
        if let Err(e) = &f.links {
            let _ = writeln!(s, "네트워크   {e}");
        }
        for (id, l) in f.links.iter().flatten() {
            let kind = if l.physical {
                "물리"
            } else {
                "가상·기타"
            };
            let speed = if l.up && l.speed != 0 && l.speed != u64::MAX {
                format!("{:.1} Mbps", l.speed as f64 / 1e6)
            } else {
                "속도 미확인".into()
            };
            let _ = writeln!(
                s,
                "{kind} 연결 {id}   {speed}   {}",
                fmt(&l.stats, |t| format!(
                    "수신 {:.1} B/s   송신 {:.1} B/s   오류 +{}   드롭 +{}",
                    t.incoming, t.outgoing, t.errors, t.drops
                ))
            );
        }
        match &f.apps {
            Ok(a) => {
                let _ = writeln!(
                    s,
                    "앱 CPU 상위   유효 {}개   접근 거부 {}개   기타 실패 {}개",
                    a.valid, a.denied, a.failed
                );
                for p in &a.top {
                    let mem = p
                        .memory
                        .map(|(x, y)| format!("전용 커밋 {x:.1} MiB   공유 포함 상주 {y:.1} MiB"))
                        .unwrap_or_else(|| "메모리 확인 불가".into());
                    let _ = writeln!(s, "   {}   {:.2}%   {mem}", p.name, p.cpu);
                }
            }
            Err(e) => {
                let _ = writeln!(s, "앱   {e}");
            }
        }
    }
    s
}
impl Report {
    #[cfg(test)]
    pub fn new(run: Run) -> Self {
        Self::with_environment(run, crate::host::Environment::default())
    }
    pub fn with_environment(run: Run, environment: crate::host::Environment) -> Self {
        let verdict = analyze(&run);
        let frames = by_slot(&run).into_iter().flatten().collect::<Vec<_>>();
        let stats = stats(&frames);
        let valid = frames.len();
        let details = format!(
            "왜 이렇게 판단했나요?   ·   규칙 2\n{}\n\n{}{}\n짧은 CPU 포화는 아래에 별도로 표시합니다. 다른 앱의 입력·화면 지연과 외부 서비스 상태는 미확인입니다. 단일 관찰은 원인 확정의 근거가 되지 않습니다.",
            verdict.observations.join("\n"),
            verdict.evidence,
            quality(&run, &frames)
        );
        let env = environment.summary(&run);
        let mut details = format!("{}\n{}{}", crate::personal::bursts(&run), details, env);
        let mut costs: Vec<_> = run
            .frames
            .iter()
            .map(|f| f.cost)
            .filter(|x| x.is_finite())
            .collect();
        costs.sort_by(f64::total_cmp);
        if let Some(p) = costs.get((costs.len() * 95).div_ceil(100).saturating_sub(1)) {
            let _ = writeln!(
                details,
                "수집 비용 p95 {p:.2} ms ({}개) · 공백 {:.1}%",
                costs.len(),
                (60 - valid) as f64 / 0.6
            );
        }
        details.push_str(&overlap(&run));
        let mut shared = format!(
            "{product}   ·   읽기 전용 진단 요약\n경과 {:.2}초   유효 구간 {valid}개   표시 {}회   사건 {}개\n\n{}\n{}\n{}\n\n",
            run.elapsed,
            run.marks.len(),
            windows(&run.marks).len(),
            verdict.title,
            verdict.observations.join("\n"),
            verdict.next,
            product = crate::PRODUCT
        );
        shared.push_str(&env);
        for (label, (value, sub)) in LABELS.iter().zip(&stats) {
            let _ = writeln!(shared, "{label}   {value}   {sub}");
        }
        shared.push_str("\n1초 간격 관찰입니다. 짧은 끊김과 외부 서비스 지연은 확인할 수 없습니다. 이 측정은 설정을 바꾸지 않습니다.");
        let _ = writeln!(
            shared,
            "\n측정 공백 {}개 · 개별 시각과 앱별 기록은 제외했습니다.",
            SECONDS as usize - valid
        );
        let timeline = timeline(&run);
        Self {
            run,
            verdict,
            stats,
            details,
            shared,
            timeline,
            valid,
        }
    }
}
pub fn save(summary: &str) -> std::io::Result<String> {
    use std::time::{SystemTime, UNIX_EPOCH};
    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let name = format!("Boost-summary-{stamp}.txt");
    let folder = std::env::current_exe()?
        .parent()
        .ok_or(std::io::ErrorKind::NotFound)?
        .to_owned();
    save_in(&folder, name, summary)
}
fn save_in(folder: &std::path::Path, name: String, summary: &str) -> std::io::Result<String> {
    save_with(folder, name, summary, |p| {
        std::fs::OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(p)
    })
}
fn save_with(
    folder: &std::path::Path,
    name: String,
    summary: &str,
    create: impl FnOnce(&std::path::Path) -> std::io::Result<std::fs::File>,
) -> std::io::Result<String> {
    use std::io::Write;
    if folder.metadata()?.is_dir() {
        let mut file = create(&folder.join(&name))?;
        file.write_all(summary.replace('\n', "\r\n").as_bytes())?;
        file.sync_all()?;
        return Ok(name);
    }
    Err(std::io::ErrorKind::NotFound.into())
}
#[test]
fn denied_save_is_an_error() {
    use std::io::ErrorKind;
    let r = save_with(std::path::Path::new("."), "test".into(), "", |_| {
        Err(ErrorKind::PermissionDenied.into())
    });
    assert_eq!(r.unwrap_err().kind(), ErrorKind::PermissionDenied);
}
#[test]
fn invalid_destination() {
    let exe = std::env::current_exe().unwrap();
    assert!(save_in(&exe, "test".into(), "").is_err());
    assert!(
        save_in(
            exe.parent().unwrap(),
            exe.file_name().unwrap().to_str().unwrap().into(),
            ""
        )
        .is_err()
    );
}
