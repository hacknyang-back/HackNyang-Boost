//! 기본 배포는 읽기 전용이며 별도 격리 빌드는 프로젝트 내 시험 파일에만 쓴다.
#[cfg(feature = "authorized-t01")]
pub mod elevated;
pub mod session;
pub mod space_history;
mod vault;
#[cfg(all(feature = "authorized-t01", feature = "isolated"))]
compile_error!("격리 시험과 운영용 경로는 동시에 포함할 수 없습니다.");
mod native;
use std::{
    fs::{self, File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    time::SystemTime,
};

pub type Result<T> = std::result::Result<T, &'static str>;
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Setting {
    Scheme(u128),
    Throttle {
        exe: PathBuf,
        size: u64,
        modified: u64,
        disabled: bool,
    },
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Plan {
    before: Setting,
    after: Setting,
}
impl Plan {
    pub fn before(&self) -> &Setting {
        &self.before
    }
    pub fn after(&self) -> &Setting {
        &self.after
    }
    fn valid(&self) -> bool {
        match (&self.before, &self.after) {
            (Setting::Scheme(x), Setting::Scheme(y)) => x != y && *x != 0 && *y != 0,
            (
                Setting::Throttle {
                    exe,
                    size,
                    modified,
                    disabled: false,
                },
                Setting::Throttle {
                    exe: p,
                    size: s,
                    modified: m,
                    disabled: true,
                },
            ) => exe == p && size == s && modified == m,
            _ => false,
        }
    }
}
pub use native::{active_scheme, inspect_t01, inspect_t11, schemes};
pub const BALANCED: u128 = 0x381b4222_f694_41f0_9685_ff5bb260df2e;
pub const HIGH: u128 = 0x8c5e7fda_e8bf_4a96_9a85_a6e23a8c635c;
pub fn label(id: u128) -> &'static str {
    match id {
        BALANCED => "균형 조정",
        HIGH => "고성능",
        0xa1841308_3541_4fab_bc81_f71556f20b4a => "절전",
        _ => "다른 계획",
    }
}
trait Adapter {
    fn read(&mut self, p: &Plan) -> Result<Setting>;
    fn set(&mut self, value: &Setting) -> Result<()>;
}
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State {
    Original,
    Applied,
    Uncertain,
    Restored,
    Conflict,
}
pub struct Approval {
    plan: Plan,
    // 사용자·장치·OS 빌드와 실행 ID를 승인 시점의 보호된 범위에 고정한다.
    scope: String,
    run: u128,
    dir: PathBuf,
}
pub fn apply(a: &Approval) -> Result<State> {
    execute(&mut native::Windows, a, Step::Apply)
}
pub fn recover(a: &Approval) -> Result<State> {
    execute(&mut native::Windows, a, Step::Inspect)
}
pub fn restore(a: &Approval) -> Result<State> {
    execute(&mut native::Windows, a, Step::Restore)
}
// 중단 후 현재값이 목표와 같아도 자동 복원하지 않는다. 별도 대조·승인된 복구만 허용한다.
pub struct RecoveryApproval(Approval);
pub fn restore_interrupted(a: &RecoveryApproval) -> Result<State> {
    execute(&mut native::Windows, &a.0, Step::ConfirmRecovery)
}
#[derive(Clone, Copy, PartialEq)]
enum Step {
    Apply,
    Inspect,
    Restore,
    ConfirmRecovery,
}
const JOURNAL: &str = "변경 기록 쓰기 또는 검증 실패";
fn safe_dir(dir: &Path) -> Result<()> {
    if !dir.is_absolute()
        || dir.ancestors().any(|p| {
            fs::symlink_metadata(p)
                .map_or(true, |m| !m.is_dir() || m.file_attributes() & 0x400 != 0)
        })
    {
        return Err("기록 경로 거부");
    }
    Ok(())
}
// 보호된 전용 폴더에서 동시 실행은 한 건만 허용한다. 로그에서 행동이나 경로를 역직렬화하지 않는다.
fn execute(io: &mut impl Adapter, a: &Approval, step: Step) -> Result<State> {
    let plan = &a.plan;
    if !plan.valid() || a.run == 0 || a.scope.is_empty() || a.scope.contains(['\n', '\r']) {
        return Err("승인 범위 불일치");
    }
    safe_dir(&a.dir)?;
    let _lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(a.dir.join("exclusive.lock"))
        .map_err(|_| "기록 잠금 실패")?;
    let path = a.dir.join(format!("{:032x}.journal", a.run));
    let at = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|_| JOURNAL)?
        .as_secs();
    let action = match plan.before {
        Setting::Scheme(_) => "T01",
        Setting::Throttle { .. } => "T11",
    };
    let identity = format!(
        "HN1|{action}.1|{:032x}|{}|{:?}|{:?}",
        a.run, a.scope, plan.before, plan.after
    );
    let mut options = OpenOptions::new();
    options
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(0x00200000);
    if step == Step::Apply {
        if io.read(plan)? != plan.before {
            return Ok(State::Conflict);
        }
        let mut file = options.create_new(true).open(path).map_err(|_| JOURNAL)?;
        let intent = format!("{identity}\n1 준비 {at}\n");
        persist(&mut file, "", &intent)?;
        if io.read(plan)? != plan.before {
            return Ok(State::Conflict);
        }
        let outcome = io.set(&plan.after);
        let actual = io.read(plan)?;
        if actual != plan.after {
            return if actual == plan.before {
                outcome?;
                Err("적용 후 원값 유지")
            } else {
                Ok(State::Conflict)
            };
        }
        if outcome.is_err() {
            return Ok(State::Uncertain);
        }
        persist(&mut file, &intent, "2 적용 확인\n")?;
        return Ok(State::Applied);
    }
    let mut file = options.open(path).map_err(|_| JOURNAL)?;
    let log = read(&mut file)?;
    let mut lines = log.lines();
    if lines.next() != Some(&identity)
        || !log.ends_with('\n')
        || lines
            .next()
            .and_then(|s| s.strip_prefix("1 준비 "))
            .and_then(|s| s.parse::<u64>().ok())
            .is_none()
    {
        return Err(JOURNAL);
    }
    let rest = lines.collect::<Vec<_>>();
    let (verified, undoing, closed) = match rest.as_slice() {
        [] => (false, false, false),
        ["2 복구 재승인"] | ["2 적용 확인"] => (true, false, false),
        ["2 복구 재승인", "3 복원 준비"] | ["2 적용 확인", "3 복원 준비"] => {
            (true, true, false)
        }
        ["2 복구 재승인", "3 복원 준비", "4 복원 확인"]
        | ["2 적용 확인", "3 복원 준비", "4 복원 확인"] => (true, true, true),
        _ => return Err(JOURNAL),
    };
    let actual = io.read(plan)?;
    if actual == plan.before {
        return Ok(if closed {
            State::Restored
        } else {
            State::Original
        });
    }
    if actual != plan.after || closed {
        return Ok(State::Conflict);
    }
    // 완료 기록이 없는 쓰기는 외부 변경과 구별할 수 없다. 재승인 전에는 덮어쓰지 않는다.
    let log = if !verified {
        if step != Step::ConfirmRecovery {
            return Ok(State::Uncertain);
        }
        persist(&mut file, &log, "2 복구 재승인\n")?
    } else {
        log
    };
    if step == Step::Inspect {
        return Ok(if undoing {
            State::Uncertain
        } else {
            State::Applied
        });
    }
    if undoing && step != Step::ConfirmRecovery {
        return Ok(State::Uncertain);
    }
    let prefix = if undoing {
        log
    } else {
        persist(&mut file, &log, "3 복원 준비\n")?
    };
    if io.read(plan)? != plan.after {
        return Ok(State::Conflict);
    }
    let outcome = io.set(&plan.before);
    let actual = io.read(plan)?;
    if actual != plan.before {
        return if actual == plan.after {
            outcome?;
            Err("복원 재조회 불일치")
        } else {
            Ok(State::Conflict)
        };
    }
    outcome?;
    persist(&mut file, &prefix, "4 복원 확인\n")?;
    Ok(State::Restored)
}
fn read(f: &mut File) -> Result<String> {
    if f.metadata().map_err(|_| JOURNAL)?.len() > 16384 {
        return Err(JOURNAL);
    }
    f.rewind().map_err(|_| JOURNAL)?;
    let mut bytes = Vec::new();
    f.read_to_end(&mut bytes).map_err(|_| JOURNAL)?;
    vault::decode(&bytes)
}
fn persist(f: &mut File, old: &str, line: &str) -> Result<String> {
    if read(f)? != old {
        return Err(JOURNAL);
    }
    let bytes = vault::protect(format!("{old}{line}").as_bytes(), true)?;
    f.seek(SeekFrom::End(0))
        .and_then(|_| f.write_all(&(bytes.len() as u32).to_le_bytes()))
        .and_then(|_| f.write_all(&bytes))
        .and_then(|_| f.sync_all())
        .map_err(|_| JOURNAL)?;
    let current = read(f)?;
    if current != format!("{old}{line}") {
        return Err(JOURNAL);
    }
    Ok(current)
}
#[cfg(test)]
mod power_tests;
