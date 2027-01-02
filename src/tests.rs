use crate::{
    diagnose::{analyze, windows},
    model::*,
    report::Report,
};
use std::collections::BTreeMap;

pub(crate) fn fixture() -> Run {
    let frames = (1..=60)
        .map(|slot| Frame {
            activity: Activity::default(),
            slot,
            at: slot as f64,
            dt: 1.,
            cost: 0.,
            gap: None,
            cpu: Ok(Cpu {
                total: 12.,
                cores: vec![20., 4.],
            }),
            mem: Ok(Memory {
                total: 16000.,
                avail: 1200.,
                commit: 13000.,
                limit: 18000.,
            }),
            pages_in: Ok(0.),
            pages_out: Ok(0.),
            disks: Ok(BTreeMap::from([(
                1,
                Disk {
                    read: Ok(Io {
                        count: 5,
                        millis: 5.,
                    }),
                    write: Ok(Io {
                        count: 0,
                        millis: 0.,
                    }),
                    queue: Ok(0.1),
                    read_bps: Ok(80.),
                    write_bps: Ok(0.),
                },
            )])),
            links: Ok(BTreeMap::from([(
                1,
                Link {
                    physical: true,
                    up: true,
                    speed: 1000000000,
                    stats: Ok(Traffic {
                        incoming: 100.,
                        outgoing: 32.,
                        errors: 0,
                        drops: 0,
                    }),
                },
            )])),
            apps: Ok(Apps {
                book: Default::default(),
                valid: 1,
                denied: 1,
                failed: 0,
                top: vec![App {
                    name: r"C:\Private\민감표식.exe".into(),
                    cpu: 2.,
                    memory: None,
                }],
            }),
        })
        .collect();
    Run {
        frames,
        marks: vec![15., 41.],
        elapsed: 60.,
        logical: 2,
        ..Default::default()
    }
}
fn overload(r: &mut Run) {
    for f in &mut r.frames {
        if (6..=20).contains(&f.slot) || (32..=46).contains(&f.slot) {
            f.cpu.as_mut().unwrap().cores[0] = 99.;
            let d = f.disks.as_mut().unwrap().get_mut(&1).unwrap();
            d.queue = Ok(1.2);
            d.read = Ok(Io {
                count: 10,
                millis: 400.,
            });
        }
    }
}
#[test]
fn no_marks() {
    let mut r = fixture();
    overload(&mut r);
    r.marks.clear();
    assert!(analyze(&r).observations[0].contains("표시한 순간이 없어"));
}
#[test]
fn incomplete_unmarked_run() {
    let mut r = fixture();
    r.marks.clear();
    r.frames.clear();
    let report = Report::new(r);
    assert_eq!(report.valid, 0);
    assert!(report.shared.contains("측정이 중간에 끊겼어요"));
    assert!(!report.shared.contains("바꿀 설정이 없습니다"));
}
#[test]
fn unmarked_access_denied() {
    let mut r = fixture();
    r.marks.clear();
    r.frames[10].apps = Err(error(5));
    assert_eq!(analyze(&r).title, "일부 지표를 확인할 수 없어요");
}
#[test]
fn early_late_and_overlapping() {
    assert_eq!(windows(&[0.1, 2.5, 4.5, 59.9]), vec![(0, 10), (49, 60)]);
    let mut r = fixture();
    overload(&mut r);
    r.marks = vec![15., 15.1, 15.2];
    let v = analyze(&r);
    assert!(v.observations[0].contains("관찰 1회"));
    assert!(!v.observations.join("").contains("후보"));
}
#[test]
fn competing_causes() {
    let mut r = fixture();
    overload(&mut r);
    let v = analyze(&r);
    assert_eq!(v.observations.len(), 2);
    assert!(v.observations[0].contains("후보 2회"));
    assert!(v.observations[1].contains("디스크"));
    assert!(v.evidence.contains("전체 CPU"));
    assert!(v.evidence.contains("배제하지 못합니다"));
}
#[test]
fn gap_never_interpolated() {
    let mut r = fixture();
    overload(&mut r);
    r.frames.remove(14);
    let v = analyze(&r);
    assert!(v.title.contains("확인할 수 없어요"));
    assert!(!v.observations.join("").contains("후보"));
}
#[test]
fn counter_failure_excludes_signal() {
    let mut r = fixture();
    overload(&mut r);
    for f in &mut r.frames {
        f.disks = Err(error(5));
    }
    let report = Report::new(r);
    assert_eq!(report.stats[2].0, "확인 불가");
    assert!(!report.verdict.observations.join("").contains("디스크"));
    assert!(report.timeline.contains("접근 거부"));
}
#[test]
fn high_ram_without_paging() {
    let mut r = fixture();
    for f in &mut r.frames {
        f.mem.as_mut().unwrap().avail = 320.;
    }
    let v = analyze(&r);
    assert_eq!(v.title, "지금은 바꿀 설정이 없습니다");
    assert!(!v.next.contains("정리"));
}
#[test]
fn one_spike_is_not_persistent() {
    let mut r = fixture();
    r.frames[13].cpu.as_mut().unwrap().total = 100.;
    assert_eq!(analyze(&r).title, "지금은 바꿀 설정이 없습니다");
}
#[test]
fn idle_disk_excluded() {
    let mut r = fixture();
    for f in &mut r.frames {
        f.disks.as_mut().unwrap().get_mut(&1).unwrap().read = Ok(Io {
            count: 0,
            millis: 0.,
        });
    }
    assert_eq!(Report::new(r).stats[2].0, "요청 없음");
}
#[test]
fn weighted_disk_latency() {
    let mut r = fixture();
    r.frames[0]
        .disks
        .as_mut()
        .unwrap()
        .get_mut(&1)
        .unwrap()
        .read = Ok(Io {
        count: 295,
        millis: 885.,
    });
    assert_eq!(Report::new(r).stats[2].0, "2.00 ms");
}
#[test]
fn insufficient_baseline() {
    let mut r = fixture();
    r.marks = vec![10., 25., 40., 55.];
    assert!(analyze(&r).title.contains("부족"));
}
#[test]
fn different_work() {
    let mut r = fixture();
    overload(&mut r);
    for f in &mut r.frames {
        if f.cpu.as_ref().unwrap().cores[0] > 90. {
            f.apps.as_mut().unwrap().top[0].cpu = 10.;
        }
    }
    assert!(analyze(&r).title.contains("조건"));
}
#[test]
fn summary_allowlist() {
    let r = Report::new(fixture());
    assert!(r.timeline.contains("민감표식"));
    for field in [
        "Monitor Mode 미확인",
        "VMware Workstation",
        "VBS 미확인",
        "물리 CPU 코어",
        "전체 RAM(Windows 인식) 16000 MiB",
        "켜진 VM 미확인",
    ] {
        assert!(r.shared.contains(field));
    }
    for s in ["민감표식", "Private", ".exe", ":\\", "접근 거부"] {
        assert!(!r.shared.contains(s))
    }
}
#[test]
fn maximum_three_and_no_duplicate_cpu() {
    let mut r = fixture();
    overload(&mut r);
    for f in &mut r.frames {
        let c = f.cpu.as_mut().unwrap();
        if c.cores[0] > 90. {
            c.total = 99.;
            c.cores[1] = 99.;
            f.pages_out = Ok(125.);
            f.mem.as_mut().unwrap().commit = 17000.;
            f.mem.as_mut().unwrap().avail = 1200. - f64::from(f.slot);
            f.links
                .as_mut()
                .unwrap()
                .get_mut(&1)
                .unwrap()
                .stats
                .as_mut()
                .unwrap()
                .errors = 1;
        }
    }
    let v = analyze(&r);
    assert_eq!(v.observations.len(), 3);
    assert_eq!(
        v.observations.iter().filter(|s| s.contains("CPU")).count(),
        1
    );
}
#[test]
fn link_errors_are_separate() {
    let mut r = fixture();
    for f in &mut r.frames {
        if f.slot == 14 || f.slot == 15 || f.slot == 40 || f.slot == 41 {
            f.links
                .as_mut()
                .unwrap()
                .get_mut(&1)
                .unwrap()
                .stats
                .as_mut()
                .unwrap()
                .drops = 2;
        }
    }
    assert!(analyze(&r).title.contains("오류·드롭"));
}
mod replay;

#[test]
fn three_rounds_and_baseline() {
    let mut h = crate::compare::History::default();
    for value in [10., 17., 12.] {
        let mut r = fixture();
        for f in &mut r.frames {
            f.cpu.as_mut().unwrap().total = value;
        }
        h.record(&r);
    }
    assert!(h.display().contains("(+6.00)"));
}
#[test]
fn comparison_stops_at_discontinuity() {
    let mut r = fixture();
    r.marks = vec![1.0];
    r.frames[6].gap = Some("절전".into());
    assert!(analyze(&r).title.contains("조건"));
}

#[test]
fn b03_fast_disk_pressure() {
    let mut r = fixture();
    r.marks.clear();
    for f in &mut r.frames {
        f.mem.as_mut().unwrap().avail = 1150. - f64::from(f.slot);
        f.pages_out = Ok(150.);
    }
    assert!(analyze(&r).title.contains("물리 메모리"));
}
#[test]
fn b02_commit_alone() {
    let mut r = fixture();
    r.marks.clear();
    for f in &mut r.frames {
        let m = f.mem.as_mut().unwrap();
        m.avail = 8000.;
        m.commit = 17500.;
    }
    assert!(analyze(&r).title.contains("할당"));
}
#[test]
fn b07_unknown_not_idle() {
    let mut r = fixture();
    overload(&mut r);
    for f in &mut r.frames {
        if f.cpu.as_ref().unwrap().cores[0] > 90. {
            f.apps = Err(error(5));
        }
    }
    assert!(!analyze(&r).observations.join("").contains("후보"));
}
#[test]
fn b18_no_raw_trace() {
    let report = Report::new(fixture());
    assert!(!report.shared.contains("초 | 전체 CPU"));
}

#[test]
fn b01_b24_stable_usage() {
    for percent in [74., 90.] {
        let mut r = fixture();
        r.marks.clear();
        for f in &mut r.frames {
            f.mem.as_mut().unwrap().avail = 16000. * (1. - percent / 100.);
        }
        let v = analyze(&r);
        assert!(v.next.contains("표시"));
        assert!(!v.next.contains("종료"));
    }
}
#[test]
fn b02_input_only_and_threshold() {
    let mut r = fixture();
    r.marks.clear();
    for f in &mut r.frames {
        let m = f.mem.as_mut().unwrap();
        m.avail = 1280.;
        m.commit = 17099.;
        f.pages_in = Ok(500.);
    }
    let v = analyze(&r);
    assert!(v.title.contains("입력"));
    assert!(v.evidence.contains("파일 부족은 미확인"));
}
#[test]
fn b06_b07_core_only_and_gap() {
    let mut r = fixture();
    r.marks.clear();
    for f in &mut r.frames[..5] {
        f.cpu.as_mut().unwrap().cores[1] = 96.;
    }
    assert!(analyze(&r).title.contains("한 논리 CPU"));
    r.frames[2].gap = Some("절전".into());
    assert!(!analyze(&r).evidence.contains("같은 논리 CPU"));
}
#[test]
fn b08_b09_vm_mix() {
    for n in [0, 1, 5, 6] {
        let mut r = fixture();
        overload(&mut r);
        for f in &mut r.frames {
            let count = if f.cpu.as_ref().unwrap().cores[0] > 90. {
                n
            } else {
                1
            };
            for id in 0..count {
                f.apps.as_mut().unwrap().book.add(
                    (id, 1),
                    "vmware-vmx.exe",
                    1,
                    [Some(0.), Some(65536.), None, None, None],
                );
            }
        }
        let v = analyze(&r);
        assert_eq!(v.title.contains("조건"), n != 1);
        assert!(!v.title.contains("메모리"));
    }
}
#[test]
fn b18_book_private() {
    let mut r = fixture();
    for f in &mut r.frames {
        f.apps
            .as_mut()
            .unwrap()
            .book
            .add((12345, 9), "로컬표식", 2, [Some(22.); 5]);
    }
    let report = Report::new(r);
    assert!(!report.shared.contains("로컬표식"));
    assert!(!report.details.contains("로컬표식"));
    assert!(!report.shared.contains("12345"));
}
#[test]
fn b22_default() {
    #[cfg(not(any(feature = "isolated", feature = "authorized-t01")))]
    assert!(!std::hint::black_box(hacknyang_boost::session::ENABLED));
}

#[test]
fn c04_stutter_and_admission() {
    use crate::collect::{
        pulse,
        watch::{Load, load},
    };
    let mut run = fixture();
    let f = &mut run.frames[2];
    f.mem.as_mut().unwrap().avail = 8000.;
    f.activity.queue = Some(0);
    assert_eq!(load(f), Load::Clear);
    f.cpu.as_mut().unwrap().cores[0] = 97.;
    assert_eq!(load(f), Load::Unknown);
    f.disks
        .as_mut()
        .unwrap()
        .get_mut(&1)
        .unwrap()
        .read
        .as_mut()
        .unwrap()
        .millis = 120.;
    let book = &mut f.apps.as_mut().unwrap().book;
    for k in [0, 1, 3, 3, 5] {
        book.add((k as u32, 1), "private", k, [Some(2.); 5]);
    }
    let msg = pulse::describe(std::iter::once(&*f));
    for word in ["논리 CPU", "24.0ms", "브라우저와 VM", "컴파일", "Windows"] {
        assert!(msg.contains(word), "{msg}");
    }
    f.cost = 52.;
    assert!(pulse::describe(std::iter::once(&*f)).contains("자체 수집"));
    f.gap = Some("gap".into());
    assert!(!pulse::describe(std::iter::once(&*f)).contains("24.0ms"));
}
