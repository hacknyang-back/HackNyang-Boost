use super::*;
use std::{
    cell::Cell,
    sync::atomic::{AtomicUsize, Ordering},
};
struct Fake {
    value: Setting,
    writes: usize,
    fail: bool,
    missing: bool,
    ignore: bool,
    switch_on_read: Cell<u32>,
}
impl Adapter for Fake {
    fn read(&mut self, _: &Plan) -> Result<Setting> {
        if self.missing {
            return Err("계획 소실");
        }
        let remaining = self.switch_on_read.get();
        if remaining > 0 {
            self.switch_on_read.set(remaining - 1);
            if remaining == 1 {
                self.value = Setting::Scheme(3)
            }
        }
        Ok(self.value.clone())
    }
    fn set(&mut self, v: &Setting) -> Result<()> {
        self.writes += 1;
        if !self.ignore {
            self.value = v.clone();
        }
        if self.fail {
            return Err("오류");
        }
        Ok(())
    }
}
fn setup(vm: bool) -> (Approval, Fake) {
    static COUNT: AtomicUsize = AtomicUsize::new(0);
    let dir = std::env::current_dir()
        .unwrap()
        .join("target")
        .join(format!(
            "격리-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(SystemTime::UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
    fs::create_dir(&dir).unwrap();
    let setting = |b| {
        if vm {
            Setting::Throttle {
                exe: PathBuf::from(r"C:\시험 폴더\vmware-vmx.exe"),
                size: 100,
                modified: 1,
                disabled: b,
            }
        } else {
            Setting::Scheme(if b { 2 } else { 1 })
        }
    };
    let plan = Plan {
        before: setting(false),
        after: setting(true),
    };
    (
        Approval {
            plan,
            scope: "테스트 사용자·장치·빌드".into(),
            run: 1,
            dir,
        },
        Fake {
            value: setting(false),
            writes: 0,
            fail: false,
            missing: false,
            ignore: false,
            switch_on_read: Cell::new(0),
        },
    )
}
fn cycle(vm: bool) {
    let (a, mut f) = setup(vm);
    assert_eq!(execute(&mut f, &a, Step::Apply), Ok(State::Applied));
    assert_eq!(f.value, a.plan.after);
    assert_eq!(execute(&mut f, &a, Step::Inspect), Ok(State::Applied));
    assert_eq!(execute(&mut f, &a, Step::Restore), Ok(State::Restored));
    assert_eq!(f.value, a.plan.before);
    assert_eq!(execute(&mut f, &a, Step::Restore), Ok(State::Restored));
    assert!(execute(&mut f, &a, Step::Apply).is_err());
    assert_eq!(f.writes, 2);
}
#[test]
fn t01_round_trip() {
    cycle(false)
}
#[test]
fn t11_round_trip() {
    cycle(true)
}
#[test]
fn preexisting_or_same() {
    let (mut a, mut f) = setup(true);
    f.value = a.plan.after.clone();
    assert_eq!(execute(&mut f, &a, Step::Apply), Ok(State::Conflict));
    a.plan.before = a.plan.after.clone();
    assert!(execute(&mut f, &a, Step::Apply).is_err());
    assert_eq!(f.writes, 0);
}
#[test]
fn changes_between_reads() {
    let (a, mut f) = setup(false);
    f.switch_on_read.set(2);
    assert_eq!(execute(&mut f, &a, Step::Apply), Ok(State::Conflict));
    assert_eq!(f.writes, 0)
}
#[test]
fn conflict() {
    for vm in [true, false] {
        let (a, mut f) = setup(vm);
        execute(&mut f, &a, Step::Apply).unwrap();
        match &mut f.value {
            Setting::Scheme(id) => *id = 3,
            Setting::Throttle { modified, .. } => *modified = 999,
        }
        let external = f.value.clone();
        assert_eq!(execute(&mut f, &a, Step::Restore), Ok(State::Conflict));
        assert_eq!(external, f.value);
        assert_eq!(f.writes, 1);
    }
}
#[test]
fn original_deleted() {
    let (a, mut f) = setup(false);
    execute(&mut f, &a, Step::Apply).unwrap();
    f.missing = true;
    assert!(execute(&mut f, &a, Step::Restore).is_err());
    assert_eq!(f.writes, 1)
}
#[test]
fn failure_to_persist() {
    let (a, mut f) = setup(false);
    fs::create_dir(a.dir.join(format!("{:032x}.journal", a.run))).unwrap();
    assert!(execute(&mut f, &a, Step::Apply).is_err());
    assert_eq!(f.writes, 0)
}
#[test]
fn lock_exclusion() {
    let (a, mut f) = setup(false);
    let _held = OpenOptions::new()
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(a.dir.join("exclusive.lock"))
        .unwrap();
    assert!(execute(&mut f, &a, Step::Apply).is_err());
    assert_eq!(f.writes, 0)
}
#[test]
fn corrupt_or_different_scope() {
    let (mut a, mut f) = setup(true);
    execute(&mut f, &a, Step::Apply).unwrap();
    a.scope.push('2');
    assert!(execute(&mut f, &a, Step::Restore).is_err());
    a.scope.pop();
    fs::write(a.dir.join(format!("{:032x}.journal", a.run)), b"bad").unwrap();
    assert!(execute(&mut f, &a, Step::Restore).is_err());
    assert_eq!(f.writes, 1);
}
#[test]
fn read_back_mismatch() {
    let (a, mut f) = setup(false);
    f.ignore = true;
    assert!(execute(&mut f, &a, Step::Apply).is_err());
    assert_eq!(execute(&mut f, &a, Step::Inspect), Ok(State::Original));
}
#[test]
fn error_after_write() {
    let (a, mut f) = setup(true);
    f.fail = true;
    assert_eq!(execute(&mut f, &a, Step::Apply), Ok(State::Uncertain));
    assert_eq!(execute(&mut f, &a, Step::Restore), Ok(State::Uncertain));
    assert_eq!(f.writes, 1)
}
#[test]
fn retry_undo() {
    let (a, mut f) = setup(true);
    execute(&mut f, &a, Step::Apply).unwrap();
    f.ignore = true;
    assert!(execute(&mut f, &a, Step::Restore).is_err());
    f.ignore = false;
    assert_eq!(execute(&mut f, &a, Step::Restore), Ok(State::Uncertain));
    assert_eq!(
        execute(&mut f, &a, Step::ConfirmRecovery),
        Ok(State::Restored)
    );
}
// 복구를 검증하는 부모도 디스크에서만 시험값을 읽는다.
struct DiskFake {
    path: PathBuf,
    crash: bool,
    writes: usize,
}
impl Adapter for DiskFake {
    fn read(&mut self, p: &Plan) -> Result<Setting> {
        let text = fs::read_to_string(&self.path).map_err(|_| "시험 파일 읽기 실패")?;
        [&p.before, &p.after]
            .into_iter()
            .find(|s| format!("{s:?}") == text)
            .cloned()
            .ok_or("시험값 손상")
    }
    fn set(&mut self, v: &Setting) -> Result<()> {
        self.writes += 1;
        let mut file = OpenOptions::new()
            .write(true)
            .truncate(true)
            .share_mode(0)
            .custom_flags(0x00200000)
            .open(&self.path)
            .unwrap();
        write!(file, "{v:?}").unwrap();
        file.sync_all().unwrap();
        if self.crash {
            std::process::exit(73)
        }
        Ok(())
    }
}
#[test]
fn child_exit_after_write() {
    crash_cycle(false, "power_tests::child_exit_after_write")
}
#[test]
fn t11_child_exit_after_write() {
    crash_cycle(true, "power_tests::t11_child_exit_after_write")
}
fn crash_cycle(vm: bool, test: &str) {
    let (mut a, _) = setup(vm);
    if let Ok(root) = std::env::var("BOOST_TEST_CHILD") {
        let path = PathBuf::from(root);
        assert_eq!(
            path.parent(),
            Some(std::env::current_dir().unwrap().join("target").as_path())
        );
        assert!(
            path.file_name()
                .unwrap()
                .to_str()
                .unwrap()
                .starts_with("격리-")
        );
        a.dir = path;
        let mut f = DiskFake {
            path: a.dir.join("fake.state"),
            crash: true,
            writes: 0,
        };
        execute(&mut f, &a, Step::Apply).unwrap();
        panic!();
    }
    let mut f = DiskFake {
        path: a.dir.join("fake.state"),
        crash: false,
        writes: 0,
    };
    let original = format!("{:?}", a.plan.before);
    fs::write(&f.path, &original).unwrap();
    let status = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", test])
        .env("BOOST_TEST_CHILD", &a.dir)
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(73));
    assert_eq!(f.read(&a.plan).unwrap(), a.plan.after);
    assert_eq!(execute(&mut f, &a, Step::Inspect), Ok(State::Uncertain));
    assert_eq!(execute(&mut f, &a, Step::Restore), Ok(State::Uncertain));
    assert_eq!(f.writes, 0);
    assert_eq!(
        execute(&mut f, &a, Step::ConfirmRecovery),
        Ok(State::Restored)
    );
    assert_eq!(fs::read_to_string(&f.path).unwrap(), original);
    assert_eq!(execute(&mut f, &a, Step::Inspect), Ok(State::Restored));
    assert_eq!(f.writes, 1);
}
#[test]
fn list_parser() {
    let path = r"C:\Program Files (x86)\VMware\vmware-vmx.exe";
    let text = format!(
        "Battery Usage Settings By App\n=============================\nApplication: {path}\n Never On\n"
    );
    assert_eq!(native::parse_list(&text, path), Ok(true));
    assert_eq!(
        native::parse_list(&text, r"C:\elsewhere\vmware-vmx.exe"),
        Ok(false)
    );
    for invalid in [
        "",
        "권한 없음",
        "Battery Usage Settings By App\n========\n",
        &text.replace("Never On", "Always On"),
        &text.replace("Never On", ""),
    ] {
        assert!(native::parse_list(invalid, path).is_err())
    }
}
#[test]
fn host_read_only() {
    let plans = schemes().unwrap();
    assert!(!plans.is_empty());
    println!("실제 전원 계획 {}개", plans.len());
    for id in plans {
        if let Ok(p) = inspect_t01(id) {
            println!("조회 전용 {:?} → {:?}", p.before(), p.after())
        }
    }
    println!(
        "T11 사전 확인 {:?}",
        inspect_t11().map(|_| "대상 조회 가능")
    );
}

#[test]
fn reject_changed_binary_before_apply() {
    let (a, mut f) = setup(true);
    if let Setting::Throttle { exe, .. } = &mut f.value {
        *exe = PathBuf::from(r"C:\다른 폴더\vmware-vmx.exe");
    }
    assert_eq!(execute(&mut f, &a, Step::Apply), Ok(State::Conflict));
    assert_eq!(f.writes, 0);
}
#[test]
fn denied_preflight() {
    let (a, mut f) = setup(true);
    f.missing = true;
    assert!(execute(&mut f, &a, Step::Apply).is_err());
    assert_eq!(f.writes, 0);
}
