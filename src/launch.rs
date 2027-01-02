//! An explicit, single trusted Cargo request. No shell, discovery or process control.
use crate::collect::watch::{Load, Session};
use std::{
    os::windows::{fs::MetadataExt, process::CommandExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::mpsc::{self, TryRecvError},
    time::Instant,
};
use windows_sys::Win32::{
    Storage::FileSystem::*, System::Threading::CREATE_NO_WINDOW, UI::Shell::FOLDERID_Profile,
};

fn valid_path(path: &str) -> bool {
    path.len() < 3000
        && path.to_ascii_lowercase().starts_with("c:\\")
        && path[3..].split('\\').all(|x| {
            !x.is_empty()
                && !x.ends_with(['.', ' '])
                && !x.contains(['/', ':', '*', '?', '"', '<', '>', '|'])
                && !x.chars().any(|c| {
                    c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}')
                })
        })
}
const UNSAFE: u32 = FILE_ATTRIBUTE_REPARSE_POINT
    | FILE_ATTRIBUTE_OFFLINE
    | FILE_ATTRIBUTE_RECALL_ON_OPEN
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
fn stamp(p: &Path, folder: bool) -> Option<(u64, u64, u64)> {
    let m = p.symlink_metadata().ok()?;
    if m.file_attributes() & UNSAFE != 0 || m.is_dir() != folder {
        return None;
    }
    Some((
        m.creation_time(),
        if folder { 0 } else { m.last_write_time() },
        if folder { 0 } else { m.file_size() },
    ))
}
fn clear_chain(root: &Path) -> bool {
    root.ancestors()
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .all(|d| stamp(d, true).is_some())
}
fn optional(p: &Path, folder: bool) -> Option<Option<(u64, u64, u64)>> {
    if matches!(p.symlink_metadata(),Err(e) if e.kind()==std::io::ErrorKind::NotFound) {
        Some(None)
    } else {
        stamp(p, folder).map(Some)
    }
}
#[derive(PartialEq)]
struct Plan {
    root: PathBuf,
    cargo: PathBuf,
    jobs: u8,
    delay: bool,
    signatures: Vec<Option<(u64, u64, u64)>>,
}
impl Plan {
    fn read(path: &str, jobs: u8, delay: bool) -> Option<Self> {
        if !valid_path(path) || !matches!(jobs, 1 | 2) {
            return None;
        }
        let root = PathBuf::from(path);
        let cargo = crate::host::known(&FOLDERID_Profile)?.join(r".cargo\bin\cargo.exe");
        if !valid_path(cargo.to_str()?) || !clear_chain(&root) || !clear_chain(cargo.parent()?) {
            return None;
        }
        // Never traverse an arbitrary link. A rustup proxy may be a relative
        // symlink. Execute the validated sibling itself with explicit arguments.
        let cargo = if cargo.symlink_metadata().ok()?.is_symlink() {
            let link = cargo.read_link().ok()?;
            let rustup = cargo.with_file_name("rustup.exe");
            if link != Path::new("rustup.exe") && link != rustup {
                return None;
            }
            rustup
        } else {
            cargo
        };
        let mut signatures = vec![
            Some(stamp(&root, true)?),
            Some(stamp(&cargo, false)?),
            Some(stamp(&root.join("Cargo.toml"), false)?),
            Some(stamp(&root.join("Cargo.lock"), false)?),
        ];
        for p in [".cargo", "target", r"target\boost-build"] {
            signatures.push(optional(&root.join(p), true)?);
        }
        for p in [
            "build.rs",
            "rust-toolchain",
            "rust-toolchain.toml",
            r".cargo\config",
            r".cargo\config.toml",
        ] {
            signatures.push(optional(&root.join(p), false)?);
        }
        Some(Self {
            root,
            cargo,
            jobs,
            delay,
            signatures,
        })
    }
    fn unchanged(&self) -> bool {
        Self::read(
            self.root.to_str().unwrap_or_default(),
            self.jobs,
            self.delay,
        )
        .as_ref()
            == Some(self)
    }
    fn summary(&self) -> String {
        format!(
            "{}\n{}\n빌드 전용 출력   target\\boost-build\ncargo build --offline --locked --jobs {}\n{}",
            self.root.display(),
            if self.rustup() {
                format!("{} run stable", self.cargo.display())
            } else {
                self.cargo.display().to_string()
            },
            self.jobs,
            if self.delay {
                "최대 120초 대기 · 승인 후 두 표본과 15초 여유 조건"
            } else {
                "승인 후 즉시 한 번"
            }
        )
    }
    fn rustup(&self) -> bool {
        self.cargo.file_name().is_some_and(|n| n == "rustup.exe")
    }
    fn command(&self) -> Command {
        let mut c = Command::new(&self.cargo);
        if self.rustup() {
            c.args(["run", "stable", "cargo"]);
        }
        c.current_dir(&self.root)
            .args(["build", "--offline", "--locked", "--jobs"])
            .arg(self.jobs.to_string())
            .arg("--target-dir")
            .arg(self.root.join(r"target\boost-build"))
            .env("CARGO_NET_OFFLINE", "true")
            .env("RUSTUP_AUTO_INSTALL", "0")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW);
        c
    }
}
// Only resolved, explicitly approved conditional waits count. A handoff is
// not a successful build. No paths, project identities or samples are kept.
#[derive(Default)]
struct WaitSummary {
    resolved: u64,
    expired: u64,
    cancelled: u64,
    blocked: u64,
    waited_ms: u128,
}

#[derive(Clone, Copy)]
enum WaitEnd {
    Handoff,
    Expired,
    Cancelled,
    Blocked,
}

const WAIT_LIMIT: u64 = 120;

// A thread can be scheduled late. Only its final pre-launch check resolves
// a conditional wait. No path or project data crosses this channel.
enum Worker {
    Checked(WaitEnd, Instant),
    Done(String),
}
struct Active {
    from: Option<Instant>,
    events: mpsc::Receiver<Worker>,
}
fn check_at(valid: bool, seconds: u64) -> WaitEnd {
    if seconds >= WAIT_LIMIT {
        WaitEnd::Expired
    } else if !valid {
        WaitEnd::Blocked
    } else {
        WaitEnd::Handoff
    }
}
impl WaitSummary {
    fn record(&mut self, end: WaitEnd, ms: u128) {
        self.resolved += 1;
        self.waited_ms += ms;
        match end {
            WaitEnd::Handoff => {}
            WaitEnd::Expired => self.expired += 1,
            WaitEnd::Cancelled => self.cancelled += 1,
            WaitEnd::Blocked => self.blocked += 1,
        }
    }
}

#[derive(Default)]
pub struct Launch {
    summary: WaitSummary,
    pub jobs_index: usize,
    pub delay: bool,
    plan: Option<Plan>,
    approved: Option<Instant>,
    started_at: f64,
    last_second: u64,
    interruptions: usize,
    marks: usize,
    rx: Option<Active>,
    pub note: String,
    history: std::collections::VecDeque<String>,
}
fn safe() -> bool {
    crate::storage::volume().is_some_and(|v| v[0] >= 10 * 1024 * 1024 * 1024)
        && crate::collect::memory()
            .is_ok_and(|m| m.avail >= 3072. && m.limit > 0. && m.commit < m.limit * 0.85)
}
impl Launch {
    pub fn busy(&self) -> bool {
        self.rx.is_some() || self.approved.is_some()
    }
    pub fn waiting(&self) -> bool {
        self.approved.is_some()
    }
    pub fn planned(&self) -> bool {
        self.plan.is_some()
    }
    pub fn preparing(&self) -> bool {
        !self.planned() && !self.busy()
    }
    fn settle(&mut self, end: WaitEnd) {
        if let Some(request) = self.approved.take()
            && self.delay
        {
            self.summary.record(end, request.elapsed().as_millis());
        }
    }
    fn stop_wait(&mut self, end: WaitEnd, reason: &str) {
        let seconds = self.approved.map_or(0, |t| t.elapsed().as_secs());
        self.settle(end);
        self.plan = None;
        self.note = format!("{reason} · {seconds}초 대기 후 취소 · 실행하지 않았습니다.");
    }
    pub fn cancel(&mut self) {
        if self.approved.is_some() {
            self.stop_wait(WaitEnd::Cancelled, "사용자 취소 또는 화면 이탈");
            return;
        }
        if self.plan.take().is_some() {
            self.note = "검토·대기 해제 · 실행하지 않았습니다.".into();
        }
    }
    pub fn review(&mut self, path: &str) {
        if !self.preparing() {
            return;
        }
        if self.jobs_index == 0 {
            self.note = "작업자 변경으로 1개 또는 2개를 직접 선택하세요.".into();
            return;
        }
        self.plan = Plan::read(
            path.trim().trim_matches('"'),
            self.jobs_index as u8,
            self.delay,
        );
        self.note=if self.planned(){"프로젝트 전체와 도구를 신뢰할 때만 승인하세요."}else{"일반 C 폴더와 Cargo.toml·Cargo.lock, 사용자 기본 Cargo 경로를 확인하세요. 링크와 클라우드 경로는 지원하지 않아요."}.into();
    }
    pub fn text(&self) -> String {
        let mut s = format!(
            "{} · 작업자 {}\n{}\n",
            if self.delay {
                "여유 시 시작"
            } else {
                "즉시 시작"
            },
            ["선택 필요", "1개", "2개"][self.jobs_index],
            self.note
        );
        let a = &self.summary;
        if a.resolved > 0 {
            use std::fmt::Write;
            let _ = writeln!(
                s,
                "조건부 대기 {}건 · 작업자 전달 {}건 · 만료 {}건({:.1}%) · 취소 {}건 · 차단 {}건 · 평균 {}ms",
                a.resolved,
                a.resolved - a.expired - a.cancelled - a.blocked,
                a.expired,
                100. * a.expired as f64 / a.resolved as f64,
                a.cancelled,
                a.blocked,
                a.waited_ms / u128::from(a.resolved)
            );
        }
        for row in self.history.iter().rev() {
            s.push_str(row);
            s.push('\n');
        }
        if let Some(p) = &self.plan {
            s.push_str(&p.summary());
            s.push('\n');
        } else if self.preparing() {
            s.push_str("직접 관리하는 독립 Rust 프로젝트의 루트 폴더를 입력하세요. 같은 프로젝트를 다른 곳에서 빌드 중이면 기다리세요.\n두 조건의 효과는 작업마다 다릅니다. 대기하려면 먼저 관찰을 시작하세요.\n");
        }
        s.push_str("빌드는 프로젝트 코드와 의존성 스크립트를 실행합니다. 오프라인 옵션은 Cargo에만 적용됩니다. 별도 공간이 필요해요. 도구와 설정이 없는 프로젝트는 실패할 수 있습니다.\n검토·대기는 화면을 떠나면 취소됩니다. 실행 뒤에는 창을 닫아도 강제로 중단하지 않습니다. 다음 실행에서 조건을 바꾸세요.\n");
        s
    }
    pub fn prompt(&self) -> Option<String> {
        self.plan.as_ref().filter(|_|!self.busy()).map(|p|format!("{}\n\n이 프로젝트의 코드·도구·빌드 스크립트를 신뢰하고 실행을 승인할까요?\n스크립트는 파일을 변경하거나 네트워크에 접근할 수 있습니다. 실행한 뒤에는 강제 중지하지 않아요.",p.summary()))
    }
    pub fn approve(&mut self, s: &Session) {
        if !self.planned() || self.busy() {
            return;
        }
        if self.delay && s.watch.is_none() {
            self.note = "먼저 관찰을 시작하세요.".into();
            return;
        }
        self.started_at = s
            .watch
            .as_ref()
            .map_or(0., |w| w.start.elapsed().as_secs_f64());
        self.last_second = 0;
        self.interruptions = s.interruptions;
        self.marks = s.marks;
        self.approved = Some(Instant::now());
        self.note = "새 표본과 컴파일 여유를 기다립니다. 이 화면에서 취소할 수 있어요.".into();
        self.poll(s, false);
    }
    pub fn poll(&mut self, s: &Session, hidden: bool) -> bool {
        if let Some(active) = &mut self.rx {
            let mut changed = false;
            let row = loop {
                match active.events.try_recv() {
                    Ok(Worker::Checked(end, at)) => {
                        if let Some(from) = active.from.take() {
                            self.summary
                                .record(end, at.saturating_duration_since(from).as_millis());
                            changed = true;
                        }
                    }
                    Ok(Worker::Done(row)) => break row,
                    Err(TryRecvError::Empty) => return changed,
                    Err(TryRecvError::Disconnected) => {
                        // A lost worker cannot be counted as a successful handoff.
                        break "결과 미확인 · 다시 시작하기 전에 직접 확인하세요.".into();
                    }
                }
            };
            self.rx = None;
            if self.history.len() == 3 {
                self.history.pop_front();
            }
            self.history.push_back(row);
            self.note = "최근 빌드 결과는 아래에서 확인하세요.".into();
            return true;
        }
        let Some(request) = self.approved else {
            return false;
        };
        if request.elapsed().as_secs() >= WAIT_LIMIT {
            self.stop_wait(WaitEnd::Expired, "120초 기한 만료");
            return true;
        }
        if hidden {
            self.stop_wait(WaitEnd::Cancelled, "화면 이탈 또는 다른 측정 시작");
            return true;
        }
        if self.delay {
            let reason = if s.watch.as_ref().is_none_or(|w| w.end <= Instant::now()) {
                Some("관찰 종료")
            } else if s.interruptions != self.interruptions || s.marks != self.marks {
                Some("관찰 공백 또는 끊김 표시")
            } else if s.last.is_some_and(|t| t.elapsed().as_secs_f64() > 5.) {
                Some("새 표본 지연")
            } else {
                None
            };
            if let Some(reason) = reason {
                self.stop_wait(WaitEnd::Cancelled, reason);
                return true;
            }
            let n = s
                .recent
                .iter()
                .rev()
                .take(2)
                .filter(|f| f.at > self.started_at)
                .count();
            let reason = if n < 2 || s.last.is_none_or(|t| t <= request) {
                "승인 후 새 표본 두 개를 확인합니다."
            } else if s.gate.state != Load::Clear {
                s.gate.hint()
            } else if s.for_kind(0) != Load::Clear {
                "컴파일 부하가 15% 미만인 연속 15초를 기다립니다."
            } else {
                ""
            };
            if !reason.is_empty() {
                let secs = request.elapsed().as_secs();
                if secs == self.last_second {
                    return false;
                }
                self.last_second = secs;
                self.note = format!("대기 {secs} / 120초 · {reason}");
                return true;
            }
        }
        let Some(plan) = self.plan.take() else {
            self.cancel();
            return true;
        };
        if !plan.unchanged() {
            self.stop_wait(WaitEnd::Blocked, "프로젝트 또는 도구 변경");
            return true;
        }
        if !safe() {
            self.stop_wait(WaitEnd::Blocked, "메모리·디스크 여유 확인 실패");
            return true;
        }
        if request.elapsed().as_secs() >= WAIT_LIMIT {
            self.stop_wait(WaitEnd::Expired, "재확인 중 120초 기한 만료");
            return true;
        }
        let (tx, rx) = mpsc::sync_channel(2);
        if std::thread::Builder::new()
            .name("새 빌드".into())
            .spawn(move || {
                let mut cmd = plan.command();
                let unchanged = plan.unchanged();
                let t = Instant::now();
                let wait = t.duration_since(request);
                let end = check_at(unchanged, wait.as_secs());
                let _ = tx.send(Worker::Checked(end, t));
                if !matches!(end, WaitEnd::Handoff) {
                    let reason = if matches!(end, WaitEnd::Expired) {
                        "전달 후 기한 만료"
                    } else {
                        "전달 후 경로 변경"
                    };
                    let _ = tx.send(Worker::Done(format!(
                        "{reason} · 실행하지 않음 · {}ms",
                        wait.as_millis()
                    )));
                    return;
                }
                let code = cmd.status().ok();
                let sec = t.elapsed().as_millis();
                let total = request.elapsed().as_millis();
                let status = match code {
                    Some(c) if c.success() => "성공".into(),
                    Some(c) => format!("실패 {c}"),
                    None => "시작 실패".into(),
                };
                let _ = tx.send(Worker::Done(format!(
                    "{} · {}개 · {status} · 대기 {} + 실행 {sec} = {total} ms",
                    if plan.delay { "조건부" } else { "즉시" },
                    plan.jobs,
                    total - sec
                )));
            })
            .is_ok()
        {
            let approved = self.approved.take();
            self.rx = Some(Active {
                from: approved.filter(|_| self.delay),
                events: rx,
            });
            self.note = "새 빌드 한 건 실행 중 · 기존 작업은 유지합니다.".into();
        } else {
            self.stop_wait(WaitEnd::Blocked, "작업자 준비 실패");
        }
        true
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn e07_expired() {
        let mut q = Launch {
            approved: Some(Instant::now() - std::time::Duration::from_secs(120)),
            delay: true,
            ..Default::default()
        };
        assert!(q.poll(&Session::default(), false));
        assert!(q.preparing() && q.note.contains("취소"));
    }
    #[test]
    fn resolved_waits_exclude_immediate_and_pending_requests() {
        let mut q = Launch {
            approved: Some(Instant::now()),
            ..Default::default()
        };
        q.settle(WaitEnd::Handoff);
        assert_eq!(q.summary.resolved, 0);
        q.delay = true;
        for end in [WaitEnd::Blocked, WaitEnd::Handoff, WaitEnd::Cancelled] {
            q.approved = Some(Instant::now() - std::time::Duration::from_secs(1));
            q.settle(end);
            q.cancel();
        }
        q.approved = Some(Instant::now() - std::time::Duration::from_secs(120));
        assert!(q.poll(&Session::default(), false));
        assert!(!q.poll(&Session::default(), false));
        q.approved = Some(Instant::now());
        assert_eq!(q.summary.resolved, 4);
        assert_eq!(q.summary.cancelled, 1);
        assert_eq!(q.summary.blocked, 1);
        assert_eq!(q.summary.expired, 1);
        assert!(q.summary.waited_ms >= 123_000);
        assert!(q.text().contains("25.0%"));
        assert!(q.poll(&Session::default(), true));
        q.cancel();
        assert_eq!(q.summary.resolved, 5);
        assert_eq!(q.summary.cancelled, 2);
    }
    #[test]
    fn late_worker_records_actual_outcome_once() {
        let mut q = Launch::default();
        let s = Session::default();
        for (valid, seconds, delay) in [
            (true, 119, true),
            (true, 120, true),
            (false, 120, true),
            (false, 119, true),
            (true, 1, false),
        ] {
            let (tx, events) = mpsc::sync_channel(2);
            let from = Instant::now();
            q.rx = Some(Active {
                events,
                from: delay.then_some(from),
            });
            let before = q.summary.resolved;
            assert!(!q.poll(&s, false));
            assert_eq!(before, q.summary.resolved);
            tx.send(Worker::Checked(
                check_at(valid, seconds),
                from + std::time::Duration::from_secs(seconds),
            ))
            .unwrap();
            tx.send(Worker::Done("result".into())).unwrap();
            assert!(q.poll(&s, false));
            assert!(!q.poll(&s, false));
            assert_eq!(q.summary.resolved, before + u64::from(delay));
        }
        assert_eq!(
            (
                q.summary.expired,
                q.summary.blocked,
                q.summary.cancelled,
                q.summary.waited_ms
            ),
            (2, 1, 0, 478000)
        );
        assert!(q.text().contains("작업자 전달 1건 · 만료 2건(50.0%)"));
        assert_eq!(q.history.len(), 3);
    }
    #[test]
    fn worker_handoff_is_not_build_success() {
        let (tx, events) = mpsc::sync_channel(2);
        let at = Instant::now();
        let mut q = Launch {
            rx: Some(Active {
                events,
                from: Some(at),
            }),
            ..Default::default()
        };
        let s = Session::default();
        tx.send(Worker::Checked(WaitEnd::Handoff, at)).unwrap();
        assert!(q.poll(&s, false) && q.busy());
        assert_eq!(q.summary.resolved, 1);
        tx.send(Worker::Done("시작 실패".into())).unwrap();
        assert!(q.poll(&s, false) && q.preparing());
        assert!(q.text().contains("시작 실패"));
        assert_eq!(q.summary.resolved, 1);
    }
    #[test]
    fn e04_boundaries() {
        for path in [
            r"C:\",
            r"D:\work",
            r"C:\..\test",
            r"C:\x:stream",
            r"\\server\share",
            r"C:\a.\x",
        ] {
            assert!(!valid_path(path))
        }
        assert!(valid_path(r"C:\테스트\folder x"));
        let p = Plan {
            root: PathBuf::from(r"C:\example folder"),
            cargo: PathBuf::from("cargo.exe"),
            jobs: 1,
            delay: true,
            signatures: vec![],
        };
        let cmd = p.command();
        assert_eq!(cmd.get_args().next(), Some(std::ffi::OsStr::new("build")));
        let mut q = Launch {
            plan: Some(p),
            delay: true,
            ..Default::default()
        };
        q.approve(&Session::default());
        assert!(!q.busy());
        q.cancel();
        assert!(q.preparing());
    }
}
