// 실제 장치 기록을 포함하지 않는 합성 입력으로 표시 형식과 판정 회귀를 검증한다.
// 프로세스별 비교 조건은 제외한 회귀 시험이다. 배포 코드에는 파서가 없다.
use super::*;
fn number(s: &str) -> f64 {
    s.trim_end_matches('%').parse().unwrap()
}
fn io(parts: &[&str]) -> Reading<Io> {
    if parts.starts_with(&["요청", "없음"]) {
        return Ok(Io {
            count: 0,
            millis: 0.,
        });
    }
    assert_eq!(parts[1], "ms");
    let count = parts[2]
        .trim_start_matches('(')
        .trim_end_matches("건)")
        .parse()
        .unwrap();
    Ok(Io {
        count,
        millis: number(parts[0]) * count as f64,
    })
}
#[test]
fn synthetic_replay() {
    let mut r = Run::default();
    let mut data = String::from("표시 3 33 58\n");
    let row = "CPU 전체 10% 논리 CPU 순서 10% 10% 10% 10% 10% 10% 10% 10% 10% 10% 10% 10%
메모리 가용 8192 MiB 사용 8192 / 총 16384 MiB 커밋 12345 / 20480 MiB
페이지 입력 1 출력 0 쪽/초
디스크 3 읽기 1 ms (2건) 쓰기 요청 없음 평균 대기열 0.01
물리 연결 1 1000 Mbps 수신 1024 B/s 송신 2048 B/s 오류 +0 드롭 +0\n";
    data.push_str(&row.repeat(60));
    for line in data.lines() {
        let parts = line.split_whitespace().collect::<Vec<_>>();
        match parts[0] {
            "표시" => r.marks = parts[1..].iter().map(|s| number(s)).collect(),
            "CPU" => {
                let cores = parts[6..].iter().map(|s| number(s)).collect::<Vec<_>>();
                r.logical = cores.len() as u32;
                r.frames.push(Frame {
                    activity: Activity::default(),
                    slot: r.frames.len() as u32 + 1,
                    at: f64::NAN,
                    dt: f64::NAN,
                    cost: f64::NAN,
                    gap: None,
                    cpu: Ok(Cpu {
                        total: number(parts[2]),
                        cores,
                    }),
                    mem: Err("미기록".into()),
                    pages_in: Err("미기록".into()),
                    pages_out: Err("미기록".into()),
                    disks: Ok(BTreeMap::new()),
                    links: Ok(BTreeMap::new()),
                    apps: Err("비식별화".into()),
                });
            }
            "메모리" => {
                r.frames.last_mut().unwrap().mem = Ok(Memory {
                    avail: number(parts[2]),
                    total: number(parts[8]),
                    commit: number(parts[11]),
                    limit: number(parts[13]),
                })
            }
            "페이지" => {
                let f = r.frames.last_mut().unwrap();
                f.pages_in = Ok(number(parts[2]));
                f.pages_out = Ok(number(parts[4]));
            }
            "디스크" => {
                let i = parts.iter().position(|v| *v == "쓰기").unwrap();
                r.frames.last_mut().unwrap().disks.as_mut().unwrap().insert(
                    parts[1].parse().unwrap(),
                    Disk {
                        read: io(&parts[3..i]),
                        write: io(&parts[i + 1..]),
                        queue: Ok(number(parts.last().unwrap())),
                        read_bps: Err("미기록".into()),
                        write_bps: Err("미기록".into()),
                    },
                );
            }
            "물리" => {
                r.frames.last_mut().unwrap().links.as_mut().unwrap().insert(
                    parts[2].parse().unwrap(),
                    Link {
                        physical: true,
                        up: true,
                        speed: (number(parts[3]) * 1e6) as u64,
                        stats: Ok(Traffic {
                            incoming: number(parts[6]),
                            outgoing: number(parts[9]),
                            errors: parts[12].parse().unwrap(),
                            drops: parts[14].parse().unwrap(),
                        }),
                    },
                );
            }
            _ => panic!("알 수 없는 기록"),
        }
    }
    assert_eq!(r.frames.len(), 60);
    assert_eq!(r.logical, 12);
    let v = analyze(&r);
    assert_eq!(v.title, "지금은 바꿀 설정이 없습니다");
    assert_eq!(v, analyze(&r));
    assert!(v.evidence.contains("디스크 3"));
    assert!(v.evidence.contains("연결 1"));
}
