// 검증기가 얻은 두 독립 기록을 초별로 대조한다. 앱에는 포함하지 않는다.
use std::{env, fs, path::PathBuf};
fn n(s: &str) -> f64 {
    s.trim_end_matches('%').parse().unwrap()
}
fn mean(v: &[f64]) -> f64 {
    v.iter().sum::<f64>() / v.len() as f64
}
fn main() {
    let dir = PathBuf::from(env::args().nth(1).expect("회차 폴더 필요"));
    let trace = fs::read_to_string(dir.join("timeline.txt")).unwrap();
    let csv = fs::read_to_string(dir.join("counter.csv")).unwrap();
    let mut observed: [Vec<f64>; 10] = Default::default();
    let mut reference: [Vec<f64>; 10] = Default::default();
    let mut counts = [0.; 60];
    let mut ms = [0.; 60];
    let mut disk_valid = [true; 60];
    let mut page_valid = [[false; 60]; 2];
    let mut slot = 0;
    let mut dt = Vec::new();
    for line in trace.lines() {
        let t: Vec<_> = line.split_whitespace().collect();
        if t.is_empty() {
            continue;
        }
        if t.contains(&"간격") && t.contains(&"경과") {
            slot = t[0].trim_end_matches('초').parse::<usize>().unwrap() - 1;
            dt.push(n(
                t[t.iter().position(|&x| x == "간격").unwrap() + 1].trim_end_matches('초')
            ));
        }
        match t[0] {
            "CPU" => observed[0].push(n(t[2])),
            "메모리" => {
                observed[1].push(n(t[2]));
                observed[2].push(n(t[11]));
                observed[3].push(n(t[13]));
            }
            "디스크" => {
                if t.get(1).is_none_or(|s| s.parse::<u32>().is_err())
                    || t.contains(&"실패")
                    || t.contains(&"누락")
                    || t.contains(&"준비")
                {
                    disk_valid[slot] = false;
                }
                for i in 0..t.len() {
                    if t[i] == "ms" {
                        let count = n(t[i + 1].trim_start_matches('(').trim_end_matches("건)"));
                        counts[slot] += count;
                        ms[slot] += n(t[i - 1]) * count;
                    }
                }
            }
            "페이지" => {
                if let Some(v) = t.get(2).and_then(|v| v.parse::<f64>().ok()) {
                    page_valid[0][slot] = true;
                    observed[6].push(v)
                }
                if let Some(v) = t
                    .iter()
                    .position(|v| *v == "출력")
                    .and_then(|i| t.get(i + 1))
                    .and_then(|v| v.parse::<f64>().ok())
                {
                    page_valid[1][slot] = true;
                    observed[7].push(v)
                }
            }
            "물리" if t.contains(&"수신") => {
                observed[8].push(n(t[6]));
                observed[9].push(n(t[9]));
            }
            _ => {}
        }
    }
    assert_eq!(dt.len(), 60, "공백 또는 구간 수 다름");
    for i in 0..60 {
        if counts[i] > 0. {
            observed[4].push(ms[i] / counts[i]);
        }
        if disk_valid[i] {
            observed[5].push(counts[i] / dt[i]);
        } else {
            counts[i] = 0.;
            ms[i] = 0.;
        }
    }
    let (mut weight, mut total) = (0., 0.);
    for (j, line) in csv.lines().skip(1).enumerate() {
        let row = line.split(',').skip(2).map(n).collect::<Vec<_>>();
        for (i, &x) in row.iter().enumerate() {
            if j >= 60
                || ((i == 4 || i == 5) && !disk_valid[j])
                || ((6..=7).contains(&i) && !page_valid[i - 6][j])
            {
                continue;
            }
            reference[i].push(match i {
                2 | 3 => x / 1048576.,
                4 => x * 1000.,
                _ => x,
            });
        }
        if j >= 60 || !disk_valid[j] {
            continue;
        }
        weight += row[5];
        total += row[5] * row[4] * 1000.;
    }
    println!("지표 | 앱 | 별도 Windows 조회 | 차이(앱에서 조회값을 뺀 값)");
    let labels = [
        "CPU %",
        "가용 MiB",
        "커밋 MiB",
        "한도 MiB",
        "요청당 지연 ms",
        "IOPS",
        "페이지 입력/초",
        "페이지 출력/초",
        "수신 B/s",
        "송신 B/s",
    ];
    for i in 0..10 {
        if i == 4 {
            if weight <= 0. || counts.iter().sum::<f64>() <= 0. {
                println!("요청량 부족");
                continue;
            }
            let a = ms.iter().sum::<f64>() / counts.iter().sum::<f64>();
            let b = total / weight;
            println!("{} | {a:.4} | {b:.4} | {:+.4}", labels[i], a - b);
            continue;
        }
        if i == 5 {
            println!("디스크 동시 유효 {}개", observed[i].len());
        }
        if matches!(i, 6 | 7) {
            println!("{} 동시 유효 {}개", labels[i], observed[i].len());
        }
        if observed[i].is_empty()
            || observed[i].len() != reference[i].len()
            || (!(5..=7).contains(&i) && observed[i].len() != 60)
        {
            println!("{} | 비교 보류 (장치 또는 유효 표본 수 확인)", labels[i]);
            continue;
        }
        let a = mean(&observed[i]);
        let b = mean(&reference[i]);
        println!("{} | {a:.3} | {b:.3} | {:+.3}", labels[i], a - b);
    }
    println!(
        "실제 간격 {:.3}~{:.3}초",
        dt.iter().copied().fold(f64::INFINITY, f64::min),
        dt.iter().copied().fold(0., f64::max)
    );
}
