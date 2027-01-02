//! Local-only workload evidence. Never copied into the share report.
use crate::{
    collect::watch::{self, Load, Session},
    ledger::Group,
    model::Frame,
};
use std::fmt::Write;
#[derive(Default)]
struct Peak {
    count: usize,
    samples: usize,
    cpu: f64,
    memory: Option<f64>,
    commit: Option<f64>,
    io: Option<f64>,
    active: usize,
}
fn number(v: Option<f64>) -> String {
    v.map_or_else(|| "—".into(), |x| format!("{x:.1}"))
}
impl Peak {
    fn add(&mut self, g: Group) {
        self.count = self.count.max(g.n);
        if let Some(cpu) = g.complete_cpu() {
            self.samples += 1;
            self.cpu += cpu;
            self.active += usize::from(cpu >= 1.);
        }
        for (d, value) in [
            (&mut self.memory, g.resident()),
            (&mut self.commit, g.complete(1)),
            (&mut self.io, g.complete(4)),
        ] {
            if let Some(v) = value {
                *d = Some(d.unwrap_or_default().max(v));
            }
        }
    }
    fn line(&self, name: &str) -> String {
        if self.count == 0 {
            return format!("{name} · 관측한 프로세스 없음\n");
        }
        format!(
            "{name} 최대 {}개 · 활동 {}/{}표본 · CPU 평균 {}%\n전용 상주/커밋 최고 {} / {} MiB · I/O 최고 {} MiB/s\n",
            self.count,
            self.active,
            self.samples,
            number((self.samples > 0).then_some(self.cpu / self.samples.max(1) as f64)),
            number(self.memory),
            number(self.commit),
            number(self.io)
        )
    }
}
fn slow(f: &Frame) -> Option<bool> {
    let ds = f.disks.as_ref().ok()?;
    if ds.is_empty() {
        return None;
    }
    let mut yes = false;
    for d in ds.values() {
        let io = d.both()?;
        yes |= io.count >= 3 && io.millis >= 20. * io.count as f64 && *d.queue.as_ref().ok()? >= 1.;
    }
    Some(yes)
}
#[derive(Default)]
struct Window {
    groups: [Peak; 9],
    sync: Peak,
    frames: usize,
    missing: usize,
    slow: usize,
    io: usize,
    synced: usize,
    vm_io: usize,
    vm_build: usize,
    cpu_queue: usize,
    mem: usize,
    pressure: usize,
    vms: Option<usize>,
    changed: bool,
    worst_free: Option<f64>,
    margin: Option<f64>,
    logical: usize,
    total: f64,
}
impl Window {
    fn summarize<'a>(frames: impl Iterator<Item = &'a Frame>) -> Self {
        let mut out = Self::default();
        let mut vm = None;
        for f in frames {
            let (Ok(apps), Ok(m), Ok(c)) = (&f.apps, &f.mem, &f.cpu) else {
                out.missing += 1;
                continue;
            };
            if f.gap.is_some()
                || apps.book.truncated > 0
                || m.limit <= 0.
                || m.total <= 0.
                || c.cores.is_empty()
            {
                out.missing += 1;
                continue;
            }
            let book = &apps.book;
            if let Some(prev) = vm {
                out.changed |= prev != &book.vm
            }
            vm = Some(&book.vm);
            out.vms = Some(book.vm.len());
            out.frames += 1;
            out.logical = c.cores.len();
            out.total = m.total;
            out.worst_free = Some(out.worst_free.map_or(m.avail, |v| v.min(m.avail)));
            let remaining = m.limit - m.commit;
            out.margin = Some(out.margin.map_or(remaining, |v| v.min(remaining)));
            out.cpu_queue +=
                usize::from(c.total >= 85. && f.activity.queue.is_some_and(|q| q >= 2));
            out.mem += usize::from(
                m.commit >= 0.95 * m.limit
                    || (m.avail < 0.08 * m.total && f.pages_out.as_ref().is_ok_and(|&p| p >= 100.)),
            );
            out.pressure += usize::from(watch::load(f) == Load::Busy);
            for (p, g) in out.groups.iter_mut().zip(book.groups) {
                p.add(g)
            }
            out.sync.add(book.sync);
            let active = |i: usize| book.groups[i].complete_cpu().is_some_and(|v| v >= 1.);
            out.vm_build += usize::from(active(1) && active(3));
            if let Some(slow) = slow(f) {
                out.io += 1;
                if slow {
                    out.slow += 1;
                    let transfer = |g: Group| g.complete(4).is_some_and(|v| v >= 1.);
                    out.synced += usize::from(transfer(book.sync) && transfer(book.groups[3]));
                    out.vm_io += usize::from(transfer(book.groups[1]));
                }
            }
        }
        out
    }
}
fn data(s: &Session, run: Option<&crate::model::Run>) -> (Window, &'static str) {
    if s.watch.is_some() || run.is_none() {
        let end = s.recent.back().map_or(0., |f| f.at);
        (
            Window::summarize(s.recent.iter().filter(|f| f.at > end - 60.)),
            if s.watch.is_some() {
                "최근 관찰 최대 60초"
            } else {
                "종료한 관찰"
            },
        )
    } else {
        (
            Window::summarize(run.into_iter().flat_map(|r| r.frames.iter())),
            "지난 1분 진단",
        )
    }
}
pub fn background(s: &Session, run: Option<&crate::model::Run>, sync: bool) -> String {
    let (w, when) = data(s, run);
    if w.frames == 0 {
        return "작업 부하 미확인 · 1분 진단 또는 관찰 후 다시 확인하세요.".into();
    }
    let mut t = format!(
        "{when} · {}표본, 제외 {} · 활동 기준 CPU 1% 이상\n",
        w.frames, w.missing
    );
    if sync {
        t.push_str(&w.sync.line("동기화 후보"));
        t.push_str(&w.groups[3].line("컴파일"));
        let _ = writeln!(
            t,
            "느린 디스크 {}/{}표본 · 양쪽 I/O가 각 1 MiB/s 이상 겹친 경우 {}표본",
            w.slow, w.io, w.synced
        );
        if w.synced >= 2 {
            t.push_str("새 빌드부터 미루고 동기화가 끝날 때 같은 작업을 비교하세요.\n");
        } else {
            t.push_str("동기화를 멈출 근거가 부족합니다.\n");
        }
    } else {
        for (k, name) in [
            (2, "개발"),
            (0, "브라우저"),
            (5, "Windows 후보"),
            (6, "보안·동기화"),
        ] {
            t.push_str(&w.groups[k].line(name));
        }
    }
    t.push_str("그룹 기준이며 등록 항목별 비용이나 백그라운드 여부는 단정할 수 없어요. — 미확인");
    t
}
pub fn capacity(s: &Session, run: Option<&crate::model::Run>, ram: u32, vcpu: u32) -> String {
    let (w, when) = data(s, run);
    let plan = format!("추가 가정  {ram} GiB · {vcpu} vCPU  /  실행·설정 변경 없음");
    let Some(n) = w.vms else {
        return format!(
            "{plan}\n\n관찰을 시작하고 VM과 개발 작업을 함께 쓰는 동안 다시 보세요. 이전 VM을 켜거나 끄지 않아도 됩니다."
        );
    };
    let fresh = s
        .watch
        .as_ref()
        .is_some_and(|v| v.end > std::time::Instant::now())
        && s.last.is_some_and(|t| t.elapsed().as_secs_f64() <= 5.);
    let free = w.worst_free.unwrap_or_default() - ram as f64 * 1024.;
    let commit = w.margin.unwrap_or_default() - ram as f64 * 1024.;
    let risk = free < w.total * 0.15 || commit < 2048.;
    let opinion = if !fresh {
        "지난 기록입니다. 지금 시작할지는 관찰 중에만 안내합니다."
    } else if risk {
        "가정한 양을 더 쓰면 여유가 작아요. 추가 VM은 미루세요."
    } else if w.changed || w.missing > 0 || w.frames != w.io {
        "구성 변동 또는 자료 누락 · 안정된 표본을 기다리세요."
    } else if w.pressure >= 2 || s.gate.state == Load::Busy {
        "압박 신호가 있어요. 새 빌드와 VM을 동시에 시작하지 마세요."
    } else if s.for_kind(2) != Load::Clear || vcpu as usize > w.logical / 2 {
        "시작 판단 보류 · 최근 15초의 여유와 vCPU 가정을 확인하세요."
    } else {
        "최근 여유가 있습니다. 한 작업만 검토하고 먼저 반응을 확인하세요."
    };
    let kind = match n {
        0 => "미관측",
        1 => "단일 후보",
        _ => "다중 후보",
    };
    format!(
        "{opinion}\n{plan}\n{when} · 유효 {} / 제외 {} · VM 호스트 프로세스 {n}개 ({kind}){}\n{}{}CPU 대기 {} · 메모리 압박 {} · 디스크 대기 {}/{}표본\n디스크 대기 중 VM I/O 1 MiB/s 이상 {} · VM과 빌드 CPU 각 1% 이상 {}표본\n\n추가 RAM을 전부 쓴다고 가정한 최소 여유\n물리 {:.1} GiB / 커밋 {:.1} GiB · 호스트 논리 CPU {}개\n가용 15%와 커밋 잔여 2 GiB를 남기는 보수적 검토입니다. VM 부가 비용은 미포함입니다. vCPU 요청이 논리 CPU 절반을 넘으면 안내를 보류합니다.\n\n전용 상주량은 VM에 준 전체 메모리와 다릅니다. 실행 대수와 설정 합계는 상세 조회에서 확인하세요. 게스트 CPU·페이징·가상 디스크별 지연은 미측정입니다. 동시 활동은 원인이나 과할당의 증거가 아닙니다. 기존 VM과 스냅샷은 그대로 두세요.",
        w.frames,
        w.missing,
        if w.changed { " · 구성 변동" } else { "" },
        w.groups[1].line("VM"),
        w.groups[3].line("빌드"),
        w.cpu_queue,
        w.mem,
        w.slow,
        w.io,
        w.vm_io,
        w.vm_build,
        free / 1024.,
        commit / 1024.,
        w.logical
    )
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn e01_capacity() {
        let mut s = Session::default();
        for mut f in crate::tests::fixture().frames.into_iter().take(4) {
            let a = f.apps.as_mut().unwrap();
            for k in 1..=3 {
                a.book.add((k, 1), "vmware-vmx.exe", 1, [Some(2.); 5]);
            }
            a.book.add((8, 1), "rustc.exe", 3, [Some(2.); 5]);
            s.recent.push_back(f);
        }
        let text = capacity(&s, None, 4, 2);
        assert!(text.contains("다중 후보") && text.contains("지난 기록"));
        assert_eq!(data(&s, None).0.vm_build, 4);
        s.recent
            .back_mut()
            .unwrap()
            .apps
            .as_mut()
            .unwrap()
            .book
            .vm
            .clear();
        assert!(data(&s, None).0.changed);
    }
    #[test]
    fn e02_sync() {
        let mut f = crate::tests::fixture().frames.remove(0);
        let a = f.apps.as_mut().unwrap();
        a.book.add((1, 1), "OneDrive.exe", 6, [Some(3.); 5]);
        a.book.add((2, 1), "msmpeng.exe", 6, [Some(7.); 5]);
        a.book.add((3, 1), "rustc.exe", 3, [Some(4.); 5]);
        let d = f.disks.as_mut().unwrap().get_mut(&1).unwrap();
        d.queue = Ok(2.);
        d.read.as_mut().unwrap().millis = 150.;
        let w = Window::summarize([&f].into_iter());
        assert_eq!(w.synced, 1);
        assert_eq!(w.sync.cpu, 3.);
        assert_eq!(w.groups[6].cpu, 10.);
    }
}
