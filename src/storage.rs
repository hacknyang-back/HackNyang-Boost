//! C: metadata only. Each open is relative to an already verified directory handle.
use std::{
    collections::HashSet,
    fmt::Write,
    fs::{File, OpenOptions},
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::{AsRawHandle, FromRawHandle},
    },
    path::{Component, Path, PathBuf, Prefix},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicUsize, Ordering},
        mpsc::{self, Receiver},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::{
    Wdk::{
        Foundation::OBJECT_ATTRIBUTES,
        Storage::FileSystem::{
            FILE_DIRECTORY_FILE, FILE_NON_DIRECTORY_FILE, FILE_OPEN_NO_RECALL,
            FILE_OPEN_REPARSE_POINT, FILE_SYNCHRONOUS_IO_NONALERT, NtOpenFile,
        },
    },
    Win32::{
        Foundation::*,
        Storage::FileSystem::*,
        System::{IO::IO_STATUS_BLOCK, Power::*},
    },
    w,
};
const GIB: f64 = 1073741824.;
const LIMIT: usize = 131072;
const SKIP: u32 = FILE_ATTRIBUTE_REPARSE_POINT
    | FILE_ATTRIBUTE_OFFLINE
    | FILE_ATTRIBUTE_RECALL_ON_OPEN
    | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
const CATEGORIES: [&str; 5] = [
    "Windows·앱 임시 후보",
    "개발 도구 후보",
    "가상 디스크·VM 보호",
    "선택 폴더·기타",
    "Git·기록·백업 보호",
];
pub fn volume() -> Option<[u64; 3]> {
    let mut a = [0; 3];
    if unsafe { GetDiskFreeSpaceExW(w!("C:\\"), &mut a[0], &mut a[1], &mut a[2]) } == 0 {
        None
    } else {
        Some(a)
    }
}
pub fn summary() -> String {
    volume().map_or("C 드라이브 여유 미확인".into(), |v| {
        format!(
            "C  내 여유 {:.2} / 사용 한도 {:.2} GiB   ·   볼륨 여유 {:.2} GiB",
            v[0] as f64 / GIB,
            v[1] as f64 / GIB,
            v[2] as f64 / GIB
        )
    })
}
fn info<T: Default>(file: &File, kind: i32) -> Option<T> {
    let mut data = T::default();
    (unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            kind,
            (&raw mut data).cast(),
            size_of::<T>() as u32,
        )
    } != 0)
        .then_some(data)
}
type Id = (u64, [u8; 16]);
fn identity(f: &File) -> Option<Id> {
    let v: FILE_ID_INFO = info(f, FileIdInfo)?;
    (v.FileId.Identifier != [0; 16]).then_some((v.VolumeSerialNumber, v.FileId.Identifier))
}
fn open(parent: &File, name: &[u16], dir: bool) -> Option<File> {
    if name.is_empty()
        || name.len() > 255
        || name.iter().any(|c| matches!(c, 0 | 47 | 58 | 92))
        || name == [46]
        || name == [46, 46]
    {
        return None;
    }
    let len = (name.len() * 2) as u16;
    let u = UNICODE_STRING {
        Buffer: name.as_ptr().cast_mut(),
        Length: len,
        MaximumLength: len,
    };
    let a = OBJECT_ATTRIBUTES {
        Length: size_of::<OBJECT_ATTRIBUTES>() as u32,
        RootDirectory: parent.as_raw_handle(),
        ObjectName: &u,
        Attributes: OBJ_DONT_REPARSE,
        ..Default::default()
    };
    let mut io = IO_STATUS_BLOCK::default();
    let mut h = std::ptr::null_mut();
    let access = SYNCHRONIZE | FILE_READ_ATTRIBUTES | if dir { FILE_LIST_DIRECTORY } else { 0 };
    let options = (if dir { 0 } else { FILE_OPEN_NO_RECALL })
        | FILE_OPEN_REPARSE_POINT
        | FILE_SYNCHRONOUS_IO_NONALERT
        | if dir {
            FILE_DIRECTORY_FILE
        } else {
            FILE_NON_DIRECTORY_FILE
        };
    // A single component, no case folding or reparsing. Share read/write/delete with the owner.
    let status = unsafe { NtOpenFile(&mut h, access, &a, &mut io, 7, options) };
    if status != 0 || h.is_null() {
        #[cfg(test)]
        eprintln!("child error {status:X} dir {dir}");
        return None;
    }
    let file = unsafe { File::from_raw_handle(h) };
    // A non-directory handle is never traversed. account() already checks
    // its handle attributes, type and size before counting it.
    if !dir {
        return Some(file);
    }
    let m = file
        .metadata()
        .inspect_err(|_e| {
            #[cfg(test)]
            eprintln!("meta {_e}")
        })
        .ok()?;
    (m.file_attributes() & SKIP == 0 && m.is_dir() == dir).then_some(file)
}
fn root(path: &Path) -> Option<File> {
    let mut c = path.components();
    if !matches!(c.next(),Some(Component::Prefix(p)) if matches!(p.kind(),Prefix::Disk(b'C')))
        || c.next() != Some(Component::RootDir)
        || c.clone().next().is_none()
        || path.as_os_str().len() > 4096
    {
        return None;
    }
    if unsafe { GetDriveTypeW(w!("C:\\")) } != 3 {
        return None;
    }
    let mut f = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES | FILE_LIST_DIRECTORY)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .open("C:\\")
        .inspect_err(|_e| {
            #[cfg(test)]
            eprintln!("root {_e}")
        })
        .ok()?;
    for p in c {
        let Component::Normal(n) = p else { return None };
        f = open(&f, &n.encode_wide().collect::<Vec<_>>(), true)?;
    }
    Some(f)
}
fn disk_image(n: &str) -> bool {
    [".vmdk", ".vhdx", ".vhd", ".vmx", ".vmsn", ".vmsd", ".avhdx"]
        .iter()
        .any(|e| n.ends_with(e))
}
fn entry_category(name: &[u16], folder: bool, parent: usize) -> usize {
    if matches!(parent, 2 | 4) {
        return parent;
    }
    if folder {
        return category(&String::from_utf16_lossy(name), parent);
    }
    // Preserve protected names such as a worktree's .git file. A file named
    // "target" on its own does not establish a build directory.
    let mut buf = [0u8; 12];
    let tail = &name[name.len().saturating_sub(buf.len())..];
    for (out, &ch) in buf.iter_mut().zip(tail) {
        *out = if ch < 128 {
            (ch as u8).to_ascii_lowercase()
        } else {
            b'?'
        };
    }
    let n = std::str::from_utf8(&buf[..tail.len()]).unwrap_or_default();
    if name.len() == tail.len() && protected(n) {
        4
    } else if disk_image(n) {
        2
    } else {
        parent
    }
}
fn protected(n: &str) -> bool {
    matches!(
        n,
        ".git"
            | ".codex"
            | ".claude"
            | "backup"
            | "onedrive"
            | "downloads"
            | "documents"
            | "pictures"
            | "user data"
            | ".ssh"
    )
}
fn category(name: &str, parent: usize) -> usize {
    if parent == 4 || parent == 2 {
        return parent;
    }
    let n = name.to_ascii_lowercase();
    match n.as_str() {
        _ if protected(&n) => 4,
        "target" | ".venv" | "venv" | "node_modules" | "npm-cache" | ".pnpm-store" | "pip"
        | "uv" | "ms-playwright" | "go-build" | ".cargo" => 1,
        "temp" | "tmp" => 0,
        _ if disk_image(&n) => 2,
        _ => parent,
    }
}
const KINDS: [&str; 6] = [
    "Rust 산출물",
    "Node 의존성",
    "Python 환경",
    "패키지 캐시",
    "브라우저 시험",
    "기타 개발 환경",
];
fn development(n: &str) -> Option<usize> {
    match n {
        "target" => Some(0),
        "node_modules" => Some(1),
        ".venv" | "venv" => Some(2),
        "npm-cache" | ".pnpm-store" | "pip" | "uv" | "go-build" => Some(3),
        "ms-playwright" => Some(4),
        ".cargo" => Some(5),
        _ => None,
    }
}
fn classify_old(last: i64, now: u64) -> bool {
    last >= 116444736000000000
        && now.checked_sub(30 * 86400).is_some_and(|cutoff| {
            (last - 116444736000000000) as u64 <= cutoff.saturating_mul(10_000_000)
        })
}
#[derive(Default, Clone, Debug)]
pub struct ResultSet {
    scope: Option<Id>,
    deep: bool,
    logical: u64,
    allocated: u64,
    unique: u64,
    linked: u64,
    duplicates: u64,
    pub count: usize,
    pub skipped: usize,
    shallow: usize,
    // 절대 경로를 모으지 않고 이 창에서만 큰 바로 아래 폴더를 보여 준다.
    largest: Vec<(u64, String)>,
    by: [u64; 5],
    free: Option<u64>,
    seconds: u64,
    wall_ms: u64,
    pause_ms: u64,
    eco: Option<&'static str>,
    thin: usize,
    dev: [(usize, u64); 6],
    old: (usize, u64),
    git: usize,
    protected_skips: usize,
    when: u64,
    pub done: bool,
    pub saved: Option<Result<Option<Box<ResultSet>>, &'static str>>,
}
impl ResultSet {
    fn rank_folder(&mut self, name: &[u16], bytes: u64) {
        let pos = self.largest.partition_point(|(b, _)| *b >= bytes);
        if pos >= 5 {
            return;
        }
        let label = String::from_utf16_lossy(name)
            .chars()
            .map(|c| {
                if c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}') {
                    '�'
                } else {
                    c
                }
            })
            .collect();
        self.largest.insert(pos, (bytes, label));
        self.largest.truncate(5);
    }
    pub fn complete(&self) -> bool {
        self.done && self.skipped == 0 && self.scope.is_some()
    }
    fn comparable(&self, prev: &Self) -> bool {
        self.complete()
            && prev.complete()
            && self.deep == prev.deep
            && self.scope == prev.scope
            && self.when >= prev.when
    }
    pub fn display(&self, prev: Option<&Self>) -> String {
        let mib = |n: u64| n as f64 / 1048576.;
        let mut s = format!(
            "{} · {}개 파일 · 제외·누락 {}개 · 얕은 검사에서 생략한 폴더 {}개\n논리 {:.2} MiB  /  할당 {:.2} MiB  /  고유 할당 {:.2} MiB\n하드 링크 파일 {:.2} MiB 보호 · 중복 {}건 제외\n",
            if self.complete() {
                "선택 범위 완료"
            } else {
                "일부 집계"
            },
            self.count,
            self.skipped,
            self.shallow,
            mib(self.logical),
            mib(self.allocated),
            mib(self.unique),
            mib(self.linked),
            self.duplicates
        );
        let _ = writeln!(
            s,
            "경과 {}ms · 일시정지·양보 대기 {}ms · 압축·희소 {}개 · 링크 경계·오프라인 등 제외 {}개",
            self.wall_ms, self.pause_ms, self.thin, self.protected_skips
        );
        if let Some(status) = self.eco {
            let _ = writeln!(
                s,
                "이 검사만 절전 양보 · {status} · 작업자 종료로 해제됩니다."
            );
        }
        if self.duplicates > 0 {
            let _ = writeln!(
                s,
                "중복 링크 할당 {:.2} MiB는 고유 합계에서 한 번만 셉니다. 범주별 증감은 링크 순서에 따라 달라질 수 있어요.",
                mib(self.allocated.saturating_sub(self.unique))
            );
        }
        if self.logical > self.allocated && self.thin > 0 {
            let _ = writeln!(
                s,
                "논리 크기가 할당보다 {:.2} MiB 큽니다. 압축을 풀거나 다른 곳에 복사할 때 주의하세요.",
                mib(self.logical - self.allocated)
            );
        }
        if let Some(p) = prev.filter(|p| self.comparable(p)) {
            let delta = self.unique as f64 - p.unique as f64;
            let _ = writeln!(
                s,
                "{}초 전 같은 범위 대비 고유 할당 {:+.2} MiB",
                self.when - p.when,
                delta / 1048576.
            );
            if let Some((i, growth)) = self
                .by
                .iter()
                .zip(p.by.iter())
                .enumerate()
                .filter_map(|(i, (&new, &old))| Some((i, new.checked_sub(old)?)))
                .max_by_key(|x| x.1)
                .filter(|x| x.1 > 0)
            {
                let _ = writeln!(
                    s,
                    "먼저 확인할 범주  {}  +{:.2} MiB · 증가량은 삭제 가능량과 다릅니다.",
                    CATEGORIES[i],
                    mib(growth)
                );
            }
            if self.seconds.max(p.seconds) <= 30
                && self.when - p.when >= self.seconds
                && let (Some(a), Some(b)) = (p.free, self.free)
            {
                let _ = writeln!(
                    s,
                    "볼륨 여유 변화 {:+.2} MiB · 설명되지 않은 사용량 차이 {:+.2} MiB",
                    mib(b) - mib(a),
                    mib(a) - mib(b) - delta / 1048576.
                );
            }
        } else {
            s.push_str(if self.complete() {
                "첫 기준 · 같은 범위를 다시 분석하면 비교합니다.\n"
            } else {
                "완료 전이거나 누락이 있어 비교하지 않습니다.\n"
            });
        }
        for (i, &n) in self.by.iter().enumerate() {
            let _ = write!(s, "{}   {:.2} MiB", CATEGORIES[i], mib(n));
            if let Some(p) = prev.filter(|p| self.comparable(p)) {
                let _ = write!(s, "   ({:+.2})", mib(n) - mib(p.by[i]));
            }
            s.push('\n');
        }
        for (kind, (count, bytes)) in self.dev.iter().copied().enumerate().filter(|x| x.1.0 != 0) {
            let _ = writeln!(
                s,
                "{}  {}곳 · 고유 할당 {:.2} MiB{}",
                KINDS[kind],
                count,
                mib(bytes),
                if count > 1 {
                    " · 여러 위치, 같은 내용인지 미확인"
                } else {
                    ""
                }
            );
        }
        if self.old.0 > 0 {
            let _ = writeln!(
                s,
                "임시 폴더에서 마지막 쓰기 30일 이상 {}개 · {:.2} MiB (단일 링크) · 사용 여부 미확인",
                self.old.0,
                mib(self.old.1)
            );
        }
        if self.git > 0 {
            let _ = writeln!(
                s,
                "Git 경계 단서 {}개 · 미커밋·미추적 자료와 복구 기록은 모두 보존하세요.",
                self.git
            );
        }
        s.push_str("하위 환경은 가장 가까운 분류 한 번만 집계합니다. 경로 이름은 단서이며 원본, 실행 여부, 중복 내용과 Git 보존 상태는 확인하지 않습니다.\n");
        if !self.largest.is_empty() {
            s.push_str("\n큰 하위 폴더 최대 5개 · 이 창에서만 표시\n같은 파일의 여러 링크는 처음 확인한 폴더에만 계산했습니다.\n");
            for (bytes, name) in &self.largest {
                let _ = writeln!(s, "{:.2} MiB   {name}", mib(*bytes));
            }
        }
        s.push_str("\n정리 계획 · 직접 삭제 후보 0건 · 삭제 0건 · 확보량 미확인\n폴더 이름은 단서입니다. 백업·세션·브라우저·Git·가상 디스크와 개인 자료는 보호합니다.\nWindows 임시 파일은 설정에서 검토할 수 있어요. 저장장치 지연은 1분 측정으로 따로 확인하세요.\n빌드 결과(target), node_modules, npm·pnpm, pip·uv, Playwright, Go 캐시는 다시 받거나 빌드할 수 있어야 합니다. 오프라인 실행과 다음 빌드가 느려지거나 실패할 수 있어요.\n공유 블록·폴더 정보·동시 쓰기로 볼륨 변화와 다를 수 있습니다.");
        s
    }
}
#[derive(Default)]
pub struct Control {
    pub manual: AtomicBool,
    pub busy: AtomicBool,
    pub cancel: AtomicBool,
    pub count: AtomicUsize,
    pub waiting: AtomicBool,
}
pub struct Scan {
    pub control: Arc<Control>,
    pub rx: Receiver<ResultSet>,
    worker: thread::Thread,
}
impl Scan {
    pub fn wake(&self) {
        self.worker.unpark();
    }
    pub fn set_busy(&self, busy: bool) {
        if self.control.busy.swap(busy, Ordering::AcqRel) != busy {
            self.wake();
        }
    }
}
impl Drop for Scan {
    fn drop(&mut self) {
        self.control.cancel.store(true, Ordering::Release);
        self.wake();
    }
}
struct Worker<'a> {
    ctl: &'a Control,
    seen: HashSet<[u8; 16]>,
    out: ResultSet,
    ticks: usize,
    previous_free: Option<u64>,
    check: Instant,
    blocked: bool,
    slice: Instant,
    chunk: usize,
    env: Option<usize>,
}
fn powered() -> bool {
    let mut a = SYSTEM_POWER_STATUS::default();
    unsafe { GetSystemPowerStatus(&mut a) != 0 && a.ACLineStatus == 1 && a.SystemStatusFlag == 0 }
}
impl Worker<'_> {
    fn step(&mut self) -> bool {
        let since = Instant::now();
        loop {
            if self.ctl.cancel.load(Ordering::Acquire) || since.elapsed().as_secs() >= 90 {
                return false;
            }
            if self.check.elapsed().as_secs() >= 1 {
                let free = volume().map(|v| v[0]);
                self.blocked = !powered()
                    || free.is_none_or(|f| {
                        f < 1024 * 1024 * 1024
                            || self
                                .previous_free
                                .is_some_and(|p| p.saturating_sub(f) > 512 * 1024 * 1024)
                    })
                    || !crate::collect::memory().is_ok_and(|m| {
                        m.total > 0.
                            && m.limit > 0.
                            && m.avail > m.total * 0.08
                            && m.commit < m.limit * 0.9
                    });
                self.previous_free = free;
                self.check = Instant::now();
            }
            if !(self.blocked
                || self.ctl.manual.load(Ordering::Acquire)
                || self.ctl.busy.load(Ordering::Acquire))
            {
                self.ctl.waiting.store(false, Ordering::Release);
                // Recheck pause/cancel after waking, before starting the next entry.
                // Windows may round a timed park up to an entire timer tick.
                // Offer the core frequently, but only pay a timed park per batch.
                if self.chunk >= 192 {
                    thread::park_timeout(Duration::from_millis(2));
                    self.slice = Instant::now();
                    self.chunk = 0;
                    continue;
                }
                if self.slice.elapsed() >= Duration::from_millis(4) {
                    thread::yield_now();
                    self.slice = Instant::now();
                    continue;
                }
                self.ticks += 1;
                self.chunk += 1;
                return self.ticks <= 250000;
            }
            self.ctl.waiting.store(true, Ordering::Release);
            let waited = Instant::now();
            thread::park_timeout(Duration::from_millis(75));
            self.out.pause_ms += waited.elapsed().as_millis() as u64;
            self.slice = Instant::now();
            self.chunk = 0;
        }
    }
    fn walk(&mut self, dir: &File, depth: usize, group: usize) -> bool {
        if depth > 32 {
            self.out.skipped += 1;
            return true;
        }
        let before = dir.metadata().and_then(|m| m.modified()).ok();
        let mut block = vec![0u64; if depth == 0 { 8192 } else { 2048 }];
        loop {
            if !self.step() {
                return false;
            }
            let bytes = block.len() * 8;
            if unsafe {
                GetFileInformationByHandleEx(
                    dir.as_raw_handle(),
                    FileIdExtdDirectoryInfo,
                    block.as_mut_ptr().cast(),
                    bytes as u32,
                )
            } == 0
            {
                if unsafe { GetLastError() } != ERROR_NO_MORE_FILES {
                    self.out.skipped += 1
                }
                break;
            }
            let mut off = 0;
            loop {
                if !self.step() {
                    return false;
                }
                if off + size_of::<FILE_ID_EXTD_DIR_INFO>() > bytes || !off.is_multiple_of(8) {
                    return false;
                }
                // The provider returns variable-length, aligned records. Never read outside the buffer.
                let ptr = unsafe { block.as_ptr().cast::<u8>().add(off) };
                let row = unsafe { &*ptr.cast::<FILE_ID_EXTD_DIR_INFO>() };
                let n = row.FileNameLength as usize;
                let start = std::mem::offset_of!(FILE_ID_EXTD_DIR_INFO, FileName);
                if off + start + n > bytes || !n.is_multiple_of(2) {
                    return false;
                }
                let name =
                    unsafe { std::slice::from_raw_parts(ptr.add(start).cast::<u16>(), n / 2) };
                if name != [46] && name != [46, 46] {
                    let folder = row.FileAttributes & FILE_ATTRIBUTE_DIRECTORY != 0;
                    if row.FileAttributes & SKIP != 0 {
                        self.out.protected_skips += 1;
                        self.out.skipped += 1
                    } else if folder && !self.out.deep {
                        self.out.shallow += 1
                    } else if let Some(f) = open(dir, name, folder)
                        && let Some(id) = identity(&f)
                        && id.1 == row.FileId.Identifier
                        && Some(id.0) == self.out.scope.map(|s| s.0)
                    {
                        let k = entry_category(name, folder, group);
                        if name.len() == 4
                            && name[0] == 46
                            && name
                                .iter()
                                .zip(b".git")
                                .all(|(&a, &b)| a < 128 && (a as u8).eq_ignore_ascii_case(&b))
                        {
                            self.out.git += 1;
                        }
                        if folder {
                            let parent = self.env;
                            if matches!(k, 2 | 4 | 0) {
                                self.env = None
                            } else if let Some(index) =
                                development(&String::from_utf16_lossy(name).to_ascii_lowercase())
                            {
                                self.out.dev[index].0 += 1;
                                self.env = Some(index);
                            }
                            let prior = self.out.unique;
                            if !self.walk(&f, depth + 1, k) {
                                return false;
                            }
                            self.env = parent;
                            if depth == 0 {
                                self.out.rank_folder(name, self.out.unique - prior);
                            }
                        } else if !self.account(&f, id.1, k, row) {
                            self.out.skipped += 1
                        }
                    } else {
                        self.out.skipped += 1
                    }
                }
                if row.NextEntryOffset == 0 {
                    break;
                }
                off += row.NextEntryOffset as usize;
            }
        }
        if before.is_none() || before != dir.metadata().and_then(|m| m.modified()).ok() {
            self.out.skipped += 1
        }
        true
    }
    fn account(&mut self, f: &File, id: [u8; 16], k: usize, row: &FILE_ID_EXTD_DIR_INFO) -> bool {
        let Some(v): Option<FILE_STANDARD_INFO> = info(f, FileStandardInfo) else {
            return false;
        };
        let Some(b): Option<FILE_BASIC_INFO> = info(f, FileBasicInfo) else {
            return false;
        };
        if v.EndOfFile != row.EndOfFile
            || v.EndOfFile < 0
            || v.NumberOfLinks == 0
            || b.LastWriteTime != row.LastWriteTime
            || b.FileAttributes & (SKIP | FILE_ATTRIBUTE_DIRECTORY) != 0
            || self.seen.len() >= LIMIT
        {
            return false;
        }
        let size =
            if b.FileAttributes & (FILE_ATTRIBUTE_COMPRESSED | FILE_ATTRIBUTE_SPARSE_FILE) != 0 {
                let Some(c): Option<FILE_COMPRESSION_INFO> = info(f, FileCompressionInfo) else {
                    return false;
                };
                self.out.thin += 1;
                c.CompressedFileSize
            } else {
                v.AllocationSize
            };
        let Ok(size) = u64::try_from(size) else {
            return false;
        };
        if self.out.logical.checked_add(v.EndOfFile as u64).is_none()
            || self.out.allocated.checked_add(size).is_none()
        {
            return false;
        }
        self.out.logical += v.EndOfFile as u64;
        self.out.allocated += size;
        if self.seen.insert(id) {
            self.out.unique += size;
            self.out.by[k] += size;
            if k == 1
                && let Some(index) = self.env
            {
                self.out.dev[index].1 += size;
            }
            if k == 0 && v.NumberOfLinks == 1 && classify_old(b.LastWriteTime, self.out.when) {
                self.out.old.0 += 1;
                self.out.old.1 += size;
            }
            if v.NumberOfLinks > 1 {
                self.out.linked += size
            }
        } else {
            self.out.duplicates += 1
        }
        self.out.count += 1;
        self.ctl.count.store(self.out.count, Ordering::Relaxed);
        true
    }
}
fn remember(r: &ResultSet) -> Result<Option<Box<ResultSet>>, &'static str> {
    const BAD: &str = "기록 저장 불가 · 세션 비교만 사용";
    let dir = crate::host::known(&windows_sys::Win32::UI::Shell::FOLDERID_LocalAppData)
        .ok_or(BAD)?
        .join("HackNyangBoost-Space");
    let (volume, id) = r.scope.ok_or(BAD)?;
    let id = u128::from_le_bytes(id);
    let mut point = [
        r.when,
        volume,
        id as u64,
        (id >> 64) as u64,
        u64::from(r.deep),
        r.seconds,
        r.free.ok_or(BAD)?,
        0,
        0,
        0,
        0,
        0,
    ];
    point[7..].copy_from_slice(&r.by);
    let Some(p) = hacknyang_boost::space_history::remember(&dir, point)? else {
        return Ok(None);
    };
    let by: [u64; 5] = p[7..].try_into().map_err(|_| BAD)?;
    Ok(Some(Box::new(ResultSet {
        scope: r.scope,
        deep: r.deep,
        done: true,
        by,
        unique: by
            .iter()
            .try_fold(0u64, |a, &n| a.checked_add(n))
            .ok_or(BAD)?,
        when: p[0],
        seconds: p[5],
        free: Some(p[6]),
        ..Default::default()
    })))
}
fn request_eco() -> &'static str {
    use windows_sys::Win32::System::Threading::*;
    let bit = THREAD_POWER_THROTTLING_EXECUTION_SPEED;
    let mut state = THREAD_POWER_THROTTLING_STATE {
        Version: THREAD_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: bit,
        StateMask: bit,
    };
    let len = size_of::<THREAD_POWER_THROTTLING_STATE>() as u32;
    // This is a dedicated, non-pooled thread. Its policy dies with the scan.
    unsafe {
        let thread = GetCurrentThread();
        if SetThreadInformation(
            thread,
            ThreadPowerThrottling,
            (&raw const state).cast(),
            len,
        ) == 0
        {
            return "미지원 또는 실패 · 일반 검사";
        }
        state.ControlMask = 0;
        state.StateMask = 0;
        if GetThreadInformation(thread, ThreadPowerThrottling, (&raw mut state).cast(), len) != 0
            && state.StateMask & state.ControlMask & bit == bit
        {
            "EcoQoS 요청 확인"
        } else {
            "요청 성공 · 실제 상태 미확인"
        }
    }
}
#[cfg(test)]
fn scan(path: PathBuf, deep: bool, busy: bool, save: bool) -> std::io::Result<Scan> {
    scan_with_mode(path, deep, busy, save, false, || {})
}
pub fn scan_with_mode(
    path: PathBuf,
    deep: bool,
    busy: bool,
    save: bool,
    eco: bool,
    notify: impl FnOnce() + Send + 'static,
) -> std::io::Result<Scan> {
    let control = Arc::new(Control::default());
    control.busy.store(busy, Ordering::Release);
    let ctl = control.clone();
    let (tx, rx) = mpsc::sync_channel(1);
    let handle = thread::Builder::new()
        .name("공간 분석".into())
        .spawn(move || {
            let start = Instant::now();
            let mut w = Worker {
                ctl: &ctl,
                seen: HashSet::new(),
                out: ResultSet {
                    eco: eco.then(request_eco),
                    deep,
                    ..Default::default()
                },
                ticks: 0,
                previous_free: None,
                check: start - Duration::from_secs(2),
                blocked: true,
                slice: start,
                chunk: 0,
                env: None,
            };
            if w.step()
                && let Some(dir) = root(&path)
                && let Some(id) = identity(&dir)
            {
                w.out.scope = Some(id);
                w.out.when = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_secs();
                let name = path
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .to_ascii_lowercase();
                let group = category(&name, 3);
                if group == 1
                    && let Some(k) = development(&name)
                {
                    w.env = Some(k);
                    w.out.dev[k].0 = 1;
                }
                if name == ".git" {
                    w.out.git = 1;
                }
                w.out.done = w.walk(&dir, 0, group)
                    && root(&path).and_then(|f| identity(&f)) == Some(id)
                    && !ctl.cancel.load(Ordering::Acquire);
            } else {
                w.out.skipped += 1
            }
            w.out.free = volume().map(|v| v[2]);
            w.out.seconds = start.elapsed().as_secs();
            w.out.wall_ms = start.elapsed().as_millis() as u64;
            w.out.when = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap_or_default()
                .as_secs();
            if save && w.out.complete() && !ctl.cancel.load(Ordering::Acquire) {
                w.out.saved = Some(remember(&w.out));
            }
            if tx.send(w.out).is_ok() {
                notify();
            }
        })?;
    Ok(Scan {
        control,
        rx,
        worker: handle.thread().clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn folder() -> PathBuf {
        let p = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!(
                "공간-{}-{}",
                std::process::id(),
                hacknyang_boost::session::stamp().unwrap()
            ));
        fs::create_dir(&p).unwrap();
        p
    }
    #[test]
    fn e08_wake_after_result() {
        let (tx, rx) = mpsc::sync_channel(1);
        let job = scan_with_mode(folder(), false, false, false, false, move || {
            tx.send(()).unwrap()
        })
        .unwrap();
        rx.recv_timeout(Duration::from_secs(8)).unwrap();
        assert!(job.rx.try_recv().unwrap().complete());
        assert!(rx.recv_timeout(Duration::from_secs(1)).is_err());
    }
    #[test]
    fn e05_age_and_env() {
        let now = 1800000000u64;
        let cutoff = ((now - 30 * 86400 + 11644473600) * 10000000) as i64;
        assert!(classify_old(cutoff, now));
        assert!(!classify_old(cutoff + 1, now));
        assert!(!classify_old(116444736000000000, 0));
        assert!(!classify_old(0, now));
        let parent = folder();
        for name in ["a", "b"] {
            let p = parent.join(name).join(".venv");
            fs::create_dir_all(&p).unwrap();
            fs::write(p.join("a"), [0; 8192]).unwrap();
        }
        fs::create_dir(parent.join(".git")).unwrap();
        let job = scan(parent, true, false, false).unwrap();
        let r = job.rx.recv_timeout(Duration::from_secs(8)).unwrap();
        assert!(r.complete());
        assert_eq!(r.dev[2].0, 2);
        assert_eq!(r.git, 1);
        assert_eq!(r.dev[2].1, r.unique);
    }
    #[test]
    fn d06_entry_categories() {
        let kind = |n: &str, dir, parent| {
            entry_category(&n.encode_utf16().collect::<Vec<_>>(), dir, parent)
        };
        assert_eq!(kind("target", false, 3), 3);
        assert_eq!(kind("TARGET", true, 3), 1);
        assert_eq!(kind(".git", false, 1), 4);
        assert_eq!(kind("긴이름이붙는가상머신.AVHDX", false, 1), 2);
        assert_eq!(kind("test.VMDK", false, 4), 4);
    }
    #[test]
    fn b10_scope() {
        let mut a = ResultSet {
            scope: Some((1, [1; 16])),
            done: true,
            ..Default::default()
        };
        let mut b = a.clone();
        assert!(a.comparable(&b));
        b.scope = Some((2, [1; 16]));
        assert!(!a.comparable(&b));
        b.scope = a.scope;
        a.skipped = 1;
        assert!(!a.comparable(&b));
    }
    #[test]
    fn b11_hard_links() {
        let dir = folder();
        let p = dir.join("큰 파일");
        fs::write(&p, [1; 8192]).unwrap();
        fs::hard_link(&p, dir.join("연결")).unwrap();
        let scan = scan(dir, true, false, false).unwrap();
        let r = scan.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(r.complete(), "{r:?}");
        assert_eq!(r.duplicates, 1);
        assert_eq!(r.logical, 16384);
        assert_eq!(r.allocated, r.unique * 2);
        assert_eq!(r.linked, r.unique);
    }
    #[test]
    fn b11_sparse() {
        let dir = folder();
        let f = OpenOptions::new()
            .create_new(true)
            .write(true)
            .open(dir.join("sparse.bin"))
            .unwrap();
        let mut n = 0;
        // FSCTL_SET_SPARSE on a new, zero-length synthetic file only.
        let ok = unsafe {
            windows_sys::Win32::System::IO::DeviceIoControl(
                f.as_raw_handle(),
                0x900c4,
                std::ptr::null(),
                0,
                std::ptr::null_mut(),
                0,
                &mut n,
                std::ptr::null_mut(),
            )
        };
        assert_ne!(ok, 0);
        f.set_len(1024 * 1024).unwrap();
        drop(f);
        let scan = scan(dir, false, false, false).unwrap();
        let r = scan.rx.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(r.complete());
        assert_eq!(r.logical, 1024 * 1024);
        assert!(r.allocated < r.logical);
    }
    #[test]
    fn b12_long_nested_and_replaced() {
        let dir = folder();
        let a = dir.join("target");
        let b = a.join("임시로만든합성데이터".repeat(24));
        fs::create_dir_all(&b).unwrap();
        fs::write(b.join("작업.bin"), [4; 8192]).unwrap();
        let run = |path: PathBuf| {
            scan(path, true, false, false)
                .unwrap()
                .rx
                .recv_timeout(Duration::from_secs(12))
                .unwrap()
        };
        let before = run(dir.clone());
        assert!(before.complete());
        assert_eq!(before.count, 1);
        assert_eq!(before.largest[0].0, before.unique);
        assert_eq!(before.by[1], before.unique);
        let old = run(a.clone());
        fs::rename(&a, dir.join("보존")).unwrap();
        fs::create_dir(&a).unwrap();
        let new = run(a);
        assert!(new.complete());
        assert!(!old.comparable(&new));
    }
    #[test]
    fn b12_bounds() {
        for s in [
            "C:\\",
            r"C:\foo\..\bar",
            r"\\remote\foo",
            r"\\?\C:\foo",
            "foo",
        ] {
            assert!(root(Path::new(s)).is_none())
        }
        for attr in [0x400, 0x1000, 0x40000, 0x400000] {
            assert_ne!(attr & SKIP, 0)
        }
    }
    #[test]
    fn b14_yield() {
        let dir = folder();
        let scan = scan(dir, false, true, false).unwrap();
        thread::sleep(Duration::from_millis(180));
        assert!(scan.control.waiting.load(Ordering::Acquire));
        scan.control.manual.store(true, Ordering::Release);
        scan.control.busy.store(false, Ordering::Release);
        assert!(scan.rx.recv_timeout(Duration::from_millis(200)).is_err());
        scan.control.cancel.store(true, Ordering::Release);
        assert!(
            !scan
                .rx
                .recv_timeout(Duration::from_secs(2))
                .unwrap()
                .complete()
        )
    }
    #[test]
    fn b13_top_folders_local() {
        let mut r = ResultSet::default();
        for i in 1..=100_000 {
            r.rank_folder(&[65, 10, 66], i);
        }
        assert_eq!(r.largest.len(), 5);
        assert_eq!(r.largest[4].0, 99_996);
        assert_eq!(r.largest[0].1, "A�B");
    }
    #[test]
    fn b13_bounds() {
        let mut seen = HashSet::new();
        for n in 0..200000u128 {
            if seen.len() < LIMIT {
                seen.insert(n.to_le_bytes());
            }
        }
        assert_eq!(seen.len(), LIMIT)
    }
}
