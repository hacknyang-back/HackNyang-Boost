//! Local observations only. Co-occurrence is not attribution.
use super::*;
use std::fmt::Write;

pub fn describe<'a>(frames: impl Iterator<Item = &'a Frame>) -> String {
    let mut peaks = [0.; 3];
    let mut busy = [0usize; 9];
    let mut n = 0;
    let mut missing = 0;
    let mut delayed = 0;
    for f in frames {
        delayed += usize::from(f.cost > 50.);
        if f.gap.is_some() {
            missing += 1;
            continue;
        }
        n += 1;
        if f.apps.is_err()
            || f.cpu.is_err()
            || f.mem.is_err()
            || f.pages_out.is_err()
            || f.disks.as_ref().map_or(true, |d| {
                d.is_empty() || d.values().any(|v| v.both().is_none())
            })
        {
            missing += 1;
        }
        if let Ok(c) = &f.cpu {
            let max = c.cores.iter().copied().fold(0., f64::max);
            if max >= 95. && c.total < 80. {
                busy[0] += 1;
                peaks[0] = max.max(peaks[0]);
            }
            if c.total >= 85. && f.activity.queue.is_some_and(|q| q >= 2) {
                busy[1] += 1;
            }
        }
        if let Ok(ds) = &f.disks {
            let mut slow: f64 = 0.;
            for d in ds.values() {
                if let Some(io) = d.both().filter(|v| v.count > 0) {
                    slow = slow.max(io.millis / io.count as f64)
                }
            }
            if slow >= 20. {
                busy[2] += 1;
                peaks[2] = slow.max(peaks[2]);
            }
        }
        if let Ok(m) = &f.mem
            && ((m.limit > 0. && m.commit >= m.limit * 0.95)
                || (m.avail < m.total * 0.08 && f.pages_out.as_ref().is_ok_and(|v| *v >= 100.)))
        {
            busy[3] += 1;
        }
        if let Ok(a) = &f.apps {
            let g = &a.book.groups;
            let active = |i: usize| g[i].complete_cpu().is_some_and(|v| v >= 1.);
            if active(0) && active(1) {
                busy[4] += 1
            }
            if active(3) && g[3].n >= 2 {
                busy[5] += 1;
            }
            if active(2) && active(3) {
                busy[7] += 1
            }
            if active(1) && (active(0) || active(4)) && (active(2) || active(3)) {
                busy[8] += 1
            }
            if active(5) || active(6) {
                busy[6] += 1
            }
        }
    }
    let mut s = String::new();
    if missing + delayed > 0 {
        let _ = writeln!(
            s,
            "공백·부분 자료 {missing}개 · 자체 수집 50ms 초과 {delayed}개. 놓친 순간이 있을 수 있어요."
        );
    }
    if n == 0 {
        return s;
    }
    let _ = writeln!(
        s,
        "{}  ·  {}표본",
        if busy[3] > 0 {
            "메모리 여유와 커밋 한도를 먼저 확인하세요."
        } else if busy[2] > 0 {
            "느린 디스크 요청이 있었어요. 새 복사·빌드는 조금 미뤄 보세요."
        } else if busy[1] > 0 {
            "CPU 대기가 있어요. 새 빌드의 시작을 늦추고 대기가 풀리는지 보세요."
        } else if busy[0] > 0 {
            "전체 CPU에 여유가 있어도 한 스레드는 기다릴 수 있어요."
        } else if busy[5] > 0 {
            "빌드 도구가 여럿이지만 함께 실행됐다는 이유만으로 바꿀 필요는 없어요."
        } else if busy[4] > 0 {
            "브라우저와 VM이 같이 활동했어요. 불편이 없다면 유지하세요."
        } else {
            "뚜렷한 병목은 미확인입니다. 짧은 끊김은 1분 측정에서 표시하세요."
        },
        n
    );
    if busy[0] > 0 {
        let _ = writeln!(
            s,
            "논리 CPU 최고 {:.1}% · 전체 80% 미만에서 95% 이상 {}회",
            peaks[0], busy[0]
        );
    }
    if busy[2] > 0 {
        let _ = writeln!(
            s,
            "디스크 구간 평균 최대 {:.1}ms · 20ms 이상 {}회",
            peaks[2], busy[2]
        );
    }
    let mut labels = Vec::new();
    for (label, i) in [
        ("CPU 대기", 1),
        ("메모리 압박", 3),
        ("브라우저와 VM 동시 활동", 4),
        ("컴파일·링크 여러 개", 5),
        ("Windows·보안·동기화 활동", 6),
        ("개발과 빌드", 7),
        ("VM·브라우저·개발 동시 활동", 8),
    ] {
        if busy[i] > 0 {
            labels.push(format!("{label} {}회", busy[i]));
        }
    }
    if !labels.is_empty() {
        let _ = writeln!(s, "{} · 원인 단정 불가", labels.join(" / "));
    }
    s
}
