//! T01 한 건의 확인 화면과 작업을 같은 스냅샷에 연결한다.
use super::*;
pub const ISOLATED: bool = cfg!(feature = "isolated");
pub const ENABLED: bool = ISOLATED || cfg!(feature = "authorized-t01");
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Review {
    pub text: String,
    pub can_apply: bool,
    pub can_restore: bool,
    latest: Option<u128>,
    state: State,
    dir: PathBuf,
}
pub fn stamp() -> Result<u128> {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_err(|_| JOURNAL)
        .map(|x| x.as_nanos())
}
fn folder() -> Result<PathBuf> {
    if ISOLATED {
        return Ok(std::env::current_exe()
            .map_err(|_| JOURNAL)?
            .parent()
            .ok_or(JOURNAL)?
            .join("격리-설정"));
    }
    use windows_sys::Win32::{System::Com::CoTaskMemFree, UI::Shell::*};
    unsafe {
        let mut p = std::ptr::null_mut();
        if SHGetKnownFolderPath(&FOLDERID_LocalAppData, 0, std::ptr::null_mut(), &mut p) != 0 {
            return Err(JOURNAL);
        }
        let mut n = 0;
        while *p.add(n) != 0 {
            n += 1
        }
        let value = String::from_utf16(std::slice::from_raw_parts(p, n));
        CoTaskMemFree(p.cast());
        Ok(PathBuf::from(value.map_err(|_| JOURNAL)?).join("HackNyangBoost-T01"))
    }
}
fn approval(dir: &Path, run: u128) -> Result<Approval> {
    use windows_sys::{Win32::System::Registry::*, core::w};
    let mut raw = [0u16; 32];
    let mut len = 64;
    let rc = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"),
            w!("CurrentBuildNumber"),
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            raw.as_mut_ptr().cast(),
            &mut len,
        )
    };
    if rc != 0 || len < 4 {
        return Err("Windows 빌드 미확인");
    }
    let build = String::from_utf16(&raw[..len as usize / 2 - 1]).map_err(|_| JOURNAL)?;
    Ok(Approval {
        run,
        dir: dir.to_owned(),
        scope: format!("사용자 DPAPI·빌드 {build}·격리 {ISOLATED}"),
        plan: Plan {
            before: Setting::Scheme(BALANCED),
            after: Setting::Scheme(HIGH),
        },
    })
}
fn latest(dir: &Path) -> Result<Option<u128>> {
    if !dir.try_exists().map_err(|_| JOURNAL)? {
        return Ok(None);
    }
    safe_dir(dir)?;
    let mut last = None;
    for item in fs::read_dir(dir).map_err(|_| JOURNAL)? {
        let path = item.map_err(|_| JOURNAL)?.path();
        if path.extension().is_some_and(|x| x == "journal") {
            let id = u128::from_str_radix(
                path.file_stem().and_then(|x| x.to_str()).ok_or(JOURNAL)?,
                16,
            )
            .map_err(|_| JOURNAL)?;
            last = last.max(Some(id));
        }
    }
    Ok(last)
}
struct Target {
    dir: PathBuf,
}
impl Adapter for Target {
    fn read(&mut self, _: &Plan) -> Result<Setting> {
        if ISOLATED {
            let path = self.dir.join("시험값");
            if !path.try_exists().map_err(|_| JOURNAL)? {
                return Ok(Setting::Scheme(BALANCED));
            }
            let f = OpenOptions::new()
                .read(true)
                .custom_flags(0x00200000)
                .open(path)
                .map_err(|_| JOURNAL)?;
            let mut s = String::new();
            f.take(40).read_to_string(&mut s).map_err(|_| JOURNAL)?;
            return Ok(Setting::Scheme(
                u128::from_str_radix(&s, 16).map_err(|_| JOURNAL)?,
            ));
        }
        Ok(Setting::Scheme(active_scheme()?))
    }
    fn set(&mut self, value: &Setting) -> Result<()> {
        let Setting::Scheme(id @ (BALANCED | HIGH)) = *value else {
            return Err("작업 범위 오류");
        };
        if !ENABLED {
            return Err("실제 적용 미승인");
        }
        if ISOLATED {
            let path = self.dir.join("시험값");
            let temp = self.dir.join(format!("{:032x}.tmp", stamp()?));
            let mut f = OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temp)
                .map_err(|_| JOURNAL)?;
            write!(f, "{id:032x}")
                .and_then(|_| f.sync_all())
                .map_err(|_| JOURNAL)?;
            drop(f);
            return fs::rename(temp, path).map_err(|_| JOURNAL);
        }
        #[cfg(feature = "authorized-t01")]
        {
            super::elevated::set_one(id)
        }
        #[cfg(not(feature = "authorized-t01"))]
        Err("실제 적용 미승인")
    }
}
fn review(dir: &Path) -> Result<Review> {
    let mut io = Target {
        dir: dir.to_owned(),
    };
    let latest = if ENABLED { latest(dir)? } else { None };
    let a = approval(dir, latest.unwrap_or(1))?;
    let Setting::Scheme(current) = io.read(&a.plan)? else {
        return Err(JOURNAL);
    };
    let state = if latest.is_some() {
        vault::private(dir)?;
        execute(&mut io, &a, Step::Inspect)?
    } else {
        State::Original
    };
    let ready = ISOLATED || schemes().is_ok_and(|s| s.contains(&BALANCED) && s.contains(&HIGH));
    let can_apply = ENABLED
        && ready
        && current == BALANCED
        && matches!(state, State::Original | State::Restored);
    let can_restore =
        ENABLED && ready && current == HIGH && matches!(state, State::Applied | State::Uncertain);
    let note = if !ENABLED {
        "이 배포판은 실사용 변경 미승인으로 잠겨 있습니다."
    } else if !ready {
        "두 전원 계획을 모두 확인하지 못해 작업을 중지합니다."
    } else if state == State::Conflict {
        "다른 변경과 충돌합니다. 현재 설정을 유지합니다."
    } else if state == State::Uncertain {
        "이전 작업이 중단됐습니다. 다른 프로그램의 변경인지 확인한 후 복구를 승인하세요."
    } else if can_restore {
        "원래 값 기록을 확인했습니다. 복구를 누르면 균형 조정으로 돌아갑니다."
    } else if !can_apply {
        "현재 상태에서는 변경할 수 없습니다. 저장된 원래 값이 없으면 복구하지 않습니다."
    } else if state == State::Restored {
        "원래 값으로 복구한 뒤 다시 확인했습니다."
    } else {
        "직접 승인한 항목 한 건만 처리합니다. 이 변경의 성능 효과는 확인되지 않았습니다."
    };
    let text = format!(
        "{}    ·    T01 전원 계획 한 건\n\n현재    {}   {current:032x}\n시험    고성능   {HIGH:032x}\n복구    균형 조정   {BALANCED:032x}\n\n부하가 커질 때 반응이 빨라질 수 있지만 효과는 보장되지 않습니다.\n모든 앱과 VM에 영향을 주며 발열·소음·배터리 소모가 늘 수 있어요.\n창을 닫아도 변경은 유지됩니다. 이 화면의 ‘원래대로 복구’를 누르세요.\n앱을 열 수 없다면 Windows 전원 옵션에서 원래 계획을 확인하세요.\n\n{note}\nT11 VMware 전력 제한 예외는 보류 상태입니다.",
        if ISOLATED {
            "격리 연습용 · 시험 파일만 변경"
        } else {
            "이 PC 전체"
        },
        label(current)
    );
    let text = if !ENABLED {
        format!(
            "T01    전원 계획     ·     현재 {}\n{current:032x}\n\n{note}\n\n균형 조정에서 고성능으로 바꾸면 전력 사용량과 발열이 늘 수 있고,\n실행 중인 모든 앱과 가상 머신에 영향을 줍니다. 개선 효과는 미확인입니다.\n\n이번 판은 전원 계획을 바꾸지 않습니다. 복구할 변경도 만들지 않습니다.\nT11 VMware 전력 제한 예외도 보류 상태입니다.",
            label(current)
        )
    } else {
        text
    };
    Ok(Review {
        text,
        can_apply,
        can_restore,
        latest,
        state,
        dir: dir.into(),
    })
}
pub fn inspect() -> Result<Review> {
    review(&folder()?)
}
pub fn confirm(before: &Review, restore: bool) -> Result<&'static str> {
    if !ENABLED
        || !(if restore {
            before.can_restore
        } else {
            before.can_apply
        })
    {
        return Err("승인 범위 밖입니다.");
    }
    let dir = &before.dir;
    vault::private(dir)?;
    let _lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .share_mode(0)
        .custom_flags(0x00200000)
        .open(dir.join("review.lock"))
        .map_err(|_| "다른 작업 진행 중")?;
    if review(dir)? != *before {
        return Err("검토 뒤 상태가 달라졌습니다. 변경하지 않았습니다.");
    }
    let mut io = Target { dir: dir.clone() };
    let run = if restore {
        before.latest.ok_or(JOURNAL)?
    } else {
        let id = stamp()?;
        if Some(id) <= before.latest {
            return Err("기록 시간 충돌");
        }
        id
    };
    let a = approval(dir, run)?;
    let step = if !restore {
        Step::Apply
    } else if before.state == State::Uncertain {
        Step::ConfirmRecovery
    } else {
        Step::Restore
    };
    match execute(&mut io, &a, step)? {
        State::Applied => Ok("고성능 적용 후 현재 값을 확인했습니다."),
        State::Restored | State::Original => Ok("원래 전원 계획을 확인했습니다."),
        State::Uncertain => Err("결과 미확인 · 중복 실행하지 말고 복구 화면을 확인하세요."),
        State::Conflict => Err("외부 설정과 충돌했습니다. 현재 상태를 다시 확인하세요."),
    }
}
#[cfg(all(test, feature = "isolated"))]
#[test]
fn isolated_review_restart_and_conflict() {
    let dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!("승인시험-{}", stamp().unwrap()));
    let preview = review(&dir).unwrap();
    assert!(!dir.exists());
    assert!(confirm(&preview, true).is_err());
    confirm(&preview, false).unwrap();
    assert!(confirm(&preview, false).is_err());
    let recovery = review(&dir).unwrap();
    assert!(recovery.can_restore);
    fs::write(dir.join("시험값"), "1234").unwrap();
    assert!(confirm(&recovery, true).is_err());
    assert_eq!(fs::read_to_string(dir.join("시험값")).unwrap(), "1234");
    fs::write(dir.join("시험값"), format!("{HIGH:x}")).unwrap();
    confirm(&review(&dir).unwrap(), true).unwrap();
    assert_eq!(review(&dir).unwrap().state, State::Restored);
}
