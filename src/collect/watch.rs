//! UI 스레드와 수집기의 유일한 연결은 이 회차의 제한 채널이다.
use super::*;
use std::collections::VecDeque;
use std::fmt::Write;

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum Load {
    #[default]
    Unknown,
    Busy,
    Clear,
}

pub fn load(f: &Frame) -> Load {
    if f.gap.is_some() || f.cost > 50. {
        return Load::Unknown;
    }
    let (Ok(c), Ok(m), Some(q), Ok(ds), Ok(p)) =
        (&f.cpu, &f.mem, f.activity.queue, &f.disks, &f.pages_out)
    else {
        return Load::Unknown;
    };
    if m.limit <= 0.
        || m.total <= 0.
        || ds.is_empty()
        || ds.values().any(|d| d.both().is_none() || d.queue.is_err())
    {
        return Load::Unknown;
    }
    let io = ds.values().any(|d| {
        d.both()
            .is_some_and(|v| v.count >= 3 && v.millis >= 20. * v.count as f64)
            && d.queue.as_ref().is_ok_and(|&v| v >= 1.)
    });
    if (c.total >= 85. && q >= 2)
        || m.commit >= m.limit * 0.95
        || (m.avail < m.total * 0.08 && *p >= 100.)
        || io
    {
        Load::Busy
    } else if c.cores.iter().any(|v| *v >= 95.)
        || q >= 2
        || m.avail < m.total * 0.1
        || ds.values().any(|d| {
            d.both()
                .is_some_and(|io| io.count > 0 && io.millis >= 20. * io.count as f64)
        })
    {
        Load::Unknown
    } else if c.total < 80. && m.commit < m.limit * 0.9 && m.avail >= m.total * 0.1 {
        Load::Clear
    } else {
        Load::Unknown
    }
}
#[derive(Default)]
pub struct Gate {
    pub state: Load,
    stable: f64,
    busy: f64,
    pub fine: bool,
    burst: f64,
    cooldown: f64,
}
impl Gate {
    fn update(&mut self, value: Load, dt: f64) {
        self.cooldown = (self.cooldown - dt).max(0.);
        if self.fine {
            self.burst += dt;
            if self.burst >= 120. {
                self.fine = false;
                self.burst = 0.;
                self.cooldown = 60.;
            }
        }
        self.stable = if value == Load::Clear {
            self.stable + dt
        } else {
            0.
        };
        self.busy = if value == Load::Busy {
            self.busy + dt
        } else {
            0.
        };
        if self.busy >= 3. {
            self.fine = self.cooldown == 0.;
            self.state = Load::Busy
        } else if self.stable >= 15. {
            self.state = Load::Clear;
            if self.stable >= 30. {
                self.fine = false;
                self.burst = 0.;
            }
        } else if value == Load::Unknown || self.state != Load::Busy {
            self.state = Load::Unknown
        }
    }
    pub fn hint(&self) -> &'static str {
        match self.state {
            Load::Clear => "15초 이상 여유 · 추가 부하를 검토할 수 있어요.",
            Load::Busy => "경합 또는 한도 접근 · 새 대형 작업은 잠시 기다리세요.",
            Load::Unknown => "판단 자료 부족 · 연속으로 안정된 표본을 기다립니다.",
        }
    }
}
pub enum Command {
    Mark(Instant),
    Stop,
    Device,
}
pub struct Watch {
    pub tx: SyncSender<Command>,
    pub rx: Receiver<Frame>,
    pub end: Instant,
    pub start: Instant,
    stop: Arc<AtomicBool>,
}
impl Drop for Watch {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = self.tx.try_send(Command::Stop);
    }
}
fn mark_deadline(prev: Instant, now: Instant, target: Instant) -> Instant {
    target.min(now.max(prev + Duration::from_secs(1)))
}
impl Watch {
    pub fn start(minutes: u64) -> std::io::Result<Self> {
        let (tx, cmd) = mpsc::sync_channel(4);
        let (frames, rx) = mpsc::sync_channel(3);
        let stop = Arc::new(AtomicBool::new(false));
        let flag = stop.clone();
        let begin = Instant::now();
        let end = begin + Duration::from_secs(minutes * 60);
        thread::Builder::new()
            .name("작업 관찰".into())
            .spawn(move || {
                let n = unsafe { GetActiveProcessorCount(ALL_PROCESSOR_GROUPS) };
                let mut prev = Snapshot::sample(n, false);
                let start = begin;
                let finish = prev.at + Duration::from_secs(minutes * 60);
                let mut gate = Gate::default();
                let mut changed = false;
                let mut last_sent = true;
                while prev.at < finish && !flag.load(Ordering::Acquire) {
                    let mut target =
                        (prev.at + Duration::from_secs(if gate.fine { 1 } else { 4 })).min(finish);
                    loop {
                        if flag.load(Ordering::Acquire) {
                            return;
                        }
                        if finish.saturating_duration_since(target) < Duration::from_millis(650) {
                            target = finish;
                        }
                        let now = Instant::now();
                        if now >= target {
                            break;
                        }
                        match cmd.recv_timeout(target - now) {
                            Ok(Command::Mark(marked)) => {
                                gate.fine = gate.cooldown == 0.;
                                gate.stable = 0.;
                                target = mark_deadline(prev.at, marked, target);
                            }
                            Ok(Command::Device) => changed = true,
                            Err(mpsc::RecvTimeoutError::Timeout) => break,
                            _ => return,
                        }
                    }
                    if flag.load(Ordering::Acquire) {
                        return;
                    }
                    let curr = Snapshot::sample(n, false);
                    let dt = curr.at.duration_since(prev.at).as_secs_f64();
                    let gap = if changed
                        || (prev.disk.present()
                            && curr.disk.present()
                            && prev.disk.changed(&curr.disk))
                    {
                        Some("장치 변경 또는 절전 알림".into())
                    } else if !last_sent {
                        Some("화면 처리 지연 · 표본 누락".into())
                    } else if curr
                        .wall
                        .duration_since(prev.wall)
                        .map_or(true, |v| (v.as_secs_f64() - dt).abs() > 0.5)
                    {
                        Some("시계 변동 또는 절전".into())
                    } else if dt < 0.65
                        || curr.at.saturating_duration_since(target).as_millis() > 500
                    {
                        Some(format!(
                            "수집 간격 {dt:.2}초 · 기한 초과 {}ms",
                            curr.at.saturating_duration_since(target).as_millis()
                        ))
                    } else {
                        None
                    };
                    let [pages_in, pages_out] = prev.disk.pages(&curr.disk, dt);
                    let at = curr.at.duration_since(start).as_secs_f64();
                    let apps = apps(&prev.tasks, &curr.tasks, dt, n);
                    let mut f = Frame {
                        slot: at.round() as u32,
                        at,
                        dt,
                        gap,
                        cost: 0.,
                        activity: activity(&apps, curr.disk.queue()),
                        cpu: cpu(&prev.cores, &curr.cores, dt),
                        mem: curr.mem.clone(),
                        pages_in,
                        pages_out,
                        disks: pdh::Query::disks(&prev.disk, &curr.disk, dt),
                        links: Err("관찰 제외".into()),
                        apps,
                    };
                    f.cost = curr.at.elapsed().as_secs_f64() * 1000.;
                    if f.cost > 350. {
                        f.gap = Some("수집 지연".into())
                    }
                    gate.update(load(&f), dt);
                    last_sent = frames.try_send(f).is_ok();
                    prev = curr;
                    changed = false;
                }
            })?;
        Ok(Self {
            tx,
            rx,
            end,
            stop,
            start: begin,
        })
    }
}
#[derive(Default)]
pub struct Session {
    pub watch: Option<Watch>,
    pub recent: VecDeque<Frame>,
    pub gate: Gate,
    pub marks: usize,
    pub marked_at: Option<f64>,
    pub scan_overlap: bool,
    pub samples: usize,
    pub fine: usize,
    pub task: Task,
    pub note: String,
    pub last: Option<Instant>,
    pub interruptions: usize,
    pub valid_seconds: f64,
    pub missing: usize,
    pub gap_note: String,
    pub study: super::effect::Study,
}
impl Session {
    pub fn stop(&mut self) {
        self.watch = None;
        self.task.cancel();
        self.note = "관찰 종료 · 대기 해제 · 기록은 이 창에만 남아요.".into();
        self.gate = Gate::default();
    }
    pub fn poll(&mut self) -> bool {
        let mut update = false;
        while let Some(w) = &self.watch {
            match w.rx.try_recv() {
                Ok(f) => {
                    let stale = w.start.elapsed().as_secs_f64() - f.at > 5.;
                    let load = if stale { Load::Unknown } else { load(&f) };
                    self.study.observe(&f);
                    if f.disks.as_ref().map_or(true, |d| {
                        d.is_empty() || d.values().any(|x| x.both().is_none())
                    }) || f.pages_in.is_err()
                        || f.pages_out.is_err()
                        || f.activity.queue.is_none()
                    {
                        self.missing += 1;
                    }
                    self.gate.update(load, f.dt);
                    if self
                        .marked_at
                        .is_some_and(|t| w.start.elapsed().as_secs_f64() - t < 15.)
                    {
                        self.gate = Gate::default()
                    }
                    self.last = Some(w.start + Duration::from_secs_f64(f.at));
                    self.samples += 1;
                    if f.dt < 1.5 {
                        self.fine += 1
                    }
                    if f.gap.is_some() {
                        self.interruptions += 1;
                        self.gap_note =
                            format!("+{:.1}초 · {}", f.at, f.gap.as_deref().unwrap_or_default());
                    } else {
                        self.valid_seconds += f.dt;
                    }
                    let invalid = f.gap.is_some() || stale;
                    while self.recent.front().is_some_and(|old| f.at - old.at >= 120.)
                        || self.recent.len() >= 120
                    {
                        self.recent.pop_front();
                    }
                    self.recent.push_back(f);
                    if self.task.active() {
                        self.task.tick(Instant::now(), self.admission(), invalid);
                    }
                    update = true;
                }
                Err(mpsc::TryRecvError::Empty) => {
                    let stale = self.last.unwrap_or(w.start).elapsed().as_secs_f64() > 5.;
                    if stale && self.gate.state != Load::Unknown {
                        update = true;
                        self.gate = Gate::default()
                    }
                    if !self.task.active() {
                        return update;
                    }
                    let old = (self.task.ready, self.task.active());
                    // No new frame arrived. Only the timeout and a stale sample can change readiness.
                    let state = if self.task.ready && self.gate.state == Load::Clear {
                        Load::Clear
                    } else {
                        Load::Unknown
                    };
                    self.task.tick(Instant::now(), state, stale);
                    return update || (self.task.ready, self.task.active()) != old;
                }
                Err(_) => {
                    self.stop();
                    return true;
                }
            }
        }
        update
    }
    pub fn admission(&self) -> Load {
        self.for_kind(self.task.kind)
    }
    pub fn for_kind(&self, kind: usize) -> Load {
        if self.gate.state != Load::Clear {
            return self.gate.state;
        }
        let Some(end) = self.recent.back() else {
            return Load::Unknown;
        };
        let samples = self.recent.iter().rev().take_while(|f| end.at - f.at < 15.);
        let mut stable = 0.;
        for f in samples {
            if load(f) != Load::Clear || !headroom(f, kind) {
                break;
            }
            stable += f.dt;
        }
        if stable >= 15. {
            Load::Clear
        } else {
            Load::Unknown
        }
    }
    pub fn advice(&self) -> String {
        let hint = match self.admission() {
            Load::Clear => "현재 15초 이상 여유 · 새로운 일 하나만 시작해 보세요.",
            Load::Busy => "압박이 가라앉기 전에는 대형 작업을 미루세요.",
            Load::Unknown => "최근 15초가 안정되기 전에는 시작 판단을 보류합니다.",
        };
        let tip = match self.task.kind {
            0 => {
                "빌드 · 컴파일 CPU 15% 미만을 확인해요. 기존 빌드가 바쁘면 기다리세요. 병렬도를 줄이면 전체 시간이 길어질 수 있어요."
            }
            1 => {
                "복사 · 각 디스크 대기열 1 미만과 평균 10ms 미만을 확인해요. 대상 볼륨과 복사 크기는 직접 확인하세요."
            }
            _ => {
                "앱 실행 · 가용 15% 이상과 커밋 85% 미만을 확인해요. 필요한 앱을 닫거나 강제로 비우지 마세요."
            }
        };
        format!("{hint}\n{tip}")
    }
    pub fn text(&self, selected: u16) -> String {
        let mut s = if let Some(w) = &self.watch {
            format!(
                "{}   ·   남은 시간 약 {}초\n",
                self.gate.hint(),
                w.end.saturating_duration_since(Instant::now()).as_secs()
            )
        } else {
            format!("{}\n", self.note)
        };
        let _ = writeln!(
            s,
            "표시 {}회 · {}표본 (짧은 간격 {}개) · 공백 {}개 · 유효 {:.2}초 · 카운터 불완전 {}개",
            self.marks,
            self.samples,
            self.fine,
            self.interruptions,
            self.valid_seconds,
            self.missing
        );
        if !self.gap_note.is_empty() {
            let _ = writeln!(s, "최근 공백 · {}", self.gap_note);
        }
        if let Some(at) = self
            .marked_at
            .filter(|&t| self.recent.back().is_none_or(|f| f.at - t < 120.))
        {
            let _ = writeln!(
                s,
                "최근 표시 +{at:.1}초{} ",
                if self.scan_overlap {
                    " · 자체 폴더 검사와 겹쳐 양보 요청"
                } else {
                    ""
                }
            );
            if self.recent.back().is_some_and(|f| f.at - at < 120.) {
                s.push_str(&super::pulse::describe(
                    self.recent
                        .iter()
                        .filter(|f| f.at > at - 10. && f.at <= at + 5.),
                ));
            }
        } else if let Some(f) = self.recent.back() {
            s.push_str(&super::pulse::describe(
                self.recent.iter().filter(|v| v.at > f.at - 15.),
            ));
        }
        if let Some(f) = self.recent.back() {
            s.push_str(&frame_text(f, selected));
        }
        s
    }
}
pub fn frame_text(f: &Frame, selected: u16) -> String {
    let mut s = format!(
        "+{:.1}초   간격 {:.2}초   수집 {:.1}ms\n",
        f.at, f.dt, f.cost
    );
    if let Some(e) = &f.gap {
        return format!("{s}{e} · 이 간격은 판단에서 제외합니다.");
    }
    if let (Ok(c), Ok(m)) = (&f.cpu, &f.mem) {
        let _ = writeln!(
            s,
            "CPU {:.1}%  ·  가용 {:.1} / {:.1} GiB  ·  커밋 {:.1} / {:.1} GiB",
            c.total,
            m.avail / 1024.,
            m.total / 1024.,
            m.commit / 1024.,
            m.limit / 1024.
        );
    }
    if let Ok(a) = &f.apps {
        let _ = writeln!(
            s,
            "접근 거부 {} · 차분 누락 등 {}\n{}",
            a.denied,
            a.failed,
            a.book.describe(selected)
        );
    } else {
        s.push_str("앱 목록 미확인")
    }
    s
}
fn headroom(f: &Frame, kind: usize) -> bool {
    match kind {
        0 => f.apps.as_ref().is_ok_and(|a| {
            let g = a.book.groups[3];
            a.book.truncated == 0 && (g.n == 0 || g.complete_cpu().is_some_and(|v| v < 15.))
        }),
        1 => f.disks.as_ref().is_ok_and(|ds| {
            !ds.is_empty()
                && ds.values().all(|d| {
                    d.queue.as_ref().is_ok_and(|&v| v < 1.)
                        && d.both()
                            .is_some_and(|io| io.count == 0 || io.millis < 10. * io.count as f64)
                })
        }),
        _ => f
            .mem
            .as_ref()
            .is_ok_and(|m| m.avail >= m.total * 0.15 && m.commit < m.limit * 0.85),
    }
}
pub const TYPES: [&str; 3] = ["새 빌드", "대용량 복사", "무거운 앱 열기"];
pub const METHODS: [&str; 3] = ["이전처럼 시작", "시차 두기", "병렬도 줄이기"];
#[derive(Default)]
pub struct Task {
    pub kind: usize,
    pub method: usize,
    pub limit: u64,
    pub message: String,
    pub results: VecDeque<String>,
    request: Option<Instant>,
    started: Option<Instant>,
    ready: bool,
    pressure: bool,
    marks: usize,
    invalid: bool,
}
impl Task {
    pub fn active(&self) -> bool {
        self.request.is_some()
    }
    pub fn running(&self) -> bool {
        self.started.is_some()
    }
    pub fn arm(&mut self, now: Instant) {
        if self.active() {
            return;
        }
        self.request = Some(now);
        self.ready = false;
        self.invalid = false;
        self.pressure = false;
        self.message = "직접 시작할 때 ‘시작 표시’를 누르세요. 자동 실행은 없습니다.".into()
    }
    pub fn cancel(&mut self) {
        if self.request.take().is_some() {
            self.message = "대기와 진행 기록을 취소했습니다.".into()
        }
        self.started = None;
    }
    pub fn tick(&mut self, now: Instant, state: Load, gap: bool) {
        let Some(t) = self.request else { return };
        if self.running() {
            self.pressure |= state == Load::Busy;
            self.invalid |= gap;
            return;
        }
        if gap || now.duration_since(t).as_secs() >= self.limit {
            self.cancel();
            self.message = "기한 만료 또는 관측 공백 · 권장 없이 종료했습니다.".into()
        } else if state == Load::Clear && !self.ready {
            self.ready = true;
            self.message = "지금 시작을 검토하세요. 직접 시작한 뒤 표시해 주세요.".into()
        } else if self.ready && state != Load::Clear {
            self.cancel();
            self.message = "여유 조건이 사라져 안내를 해제했어요.".into()
        }
    }
    pub fn start(&mut self, now: Instant, marks: usize) {
        if self.running()
            || self
                .request
                .is_none_or(|t| now.duration_since(t).as_secs() >= self.limit)
        {
            return;
        }
        self.started = Some(now);
        self.marks = marks;
        self.message = "시작 기록 중 · 실제로 끝나면 완료를 표시하세요.".into()
    }
    pub fn finish(&mut self, now: Instant, marks: usize) {
        if let (Some(t), Some(a)) = (self.started.take(), self.request.take()) {
            let row = format!(
                "{} · {} · 대기 {:.1}초 + 실행 {:.1}초 = {:.1}초 · 끊김 {}회 {} {}",
                TYPES[self.kind],
                METHODS[self.method],
                t.duration_since(a).as_secs_f64(),
                now.duration_since(t).as_secs_f64(),
                now.duration_since(a).as_secs_f64(),
                marks.saturating_sub(self.marks),
                if self.pressure { "압박 재발" } else { "" },
                if self.invalid { "공백 있음" } else { "" }
            );
            if self.results.len() == 3 {
                self.results.pop_front();
            }
            self.results.push_back(row);
            self.message = "완료 표시를 기록했어요. 성공 여부와 작업량은 직접 확인하세요.".into()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn c01_no_short_interval_on_mark() {
        let a = Instant::now();
        let end = a + Duration::from_secs(4);
        for ms in [0, 5, 600, 799, 1200, 2500, 3999] {
            let t = mark_deadline(a, a + Duration::from_millis(ms), end);
            assert_eq!(t, a + Duration::from_millis(ms.max(1000)));
        }
    }
    #[test]
    fn d04_admission() {
        let mut s = Session::default();
        s.gate.state = Load::Clear;
        for mut f in crate::tests::fixture().frames.into_iter().take(15) {
            f.activity.queue = Some(0);
            f.mem.as_mut().unwrap().avail = 1800.;
            f.apps
                .as_mut()
                .unwrap()
                .book
                .add((9, 1), "test", 3, [Some(20.); 5]);
            s.recent.push_back(f);
        }
        assert_eq!(s.admission(), Load::Unknown);
        s.task.kind = 1;
        assert_eq!(s.admission(), Load::Clear);
        s.task.kind = 2;
        assert_eq!(s.admission(), Load::Unknown);
    }
    #[test]
    fn b14_transition() {
        let mut g = Gate::default();
        g.update(Load::Busy, 4.);
        assert!(g.fine);
        for _ in 0..15 {
            g.update(Load::Clear, 1.)
        }
        assert_eq!(g.state, Load::Clear);
        assert!(g.fine);
        g.update(Load::Unknown, 1.);
        assert_eq!(g.state, Load::Unknown);
        for _ in 0..30 {
            g.update(Load::Clear, 1.)
        }
        assert!(!g.fine)
    }
    #[test]
    fn b21_sampling_budget() {
        let mut gate = Gate::default();
        gate.update(Load::Busy, 4.);
        for _ in 0..120 {
            gate.update(Load::Busy, 1.);
        }
        assert!(!gate.fine);
        assert_eq!(gate.state, Load::Busy);
        for _ in 0..14 {
            gate.update(Load::Busy, 4.);
        }
        assert!(!gate.fine);
        gate.update(Load::Busy, 4.);
        assert!(gate.fine);
    }
    #[test]
    fn b23_expiry() {
        let mut t = Task {
            limit: 60,
            ..Default::default()
        };
        let n = Instant::now();
        let later = n + Duration::from_secs(60);
        t.arm(n);
        t.arm(later);
        t.tick(later, Load::Clear, false);
        assert!(!t.active());
        t.arm(n);
        t.tick(n, Load::Clear, true);
        assert!(!t.active());
        t.arm(n);
        t.start(n, 2);
        t.start(later, 3);
        t.finish(later, 4);
        assert!(t.results[0].contains("60.0초 · 끊김 2회"));
        t.cancel();
    }
}
