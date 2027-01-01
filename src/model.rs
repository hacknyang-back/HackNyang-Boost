use std::collections::BTreeMap;

pub const SECONDS: u32 = 60;
pub const MIB: f64 = 1048576.;
pub type Reading<T> = Result<T, String>;
#[derive(Debug, Clone, Copy)]
pub struct Memory {
    pub total: f64,
    pub avail: f64,
    pub commit: f64,
    pub limit: f64,
}
#[derive(Debug)]
pub struct Cpu {
    pub total: f64,
    pub cores: Vec<f64>,
}
#[derive(Debug, Clone, Copy)]
pub struct Io {
    pub count: u64,
    pub millis: f64,
}
#[derive(Debug)]
pub struct Disk {
    pub read: Reading<Io>,
    pub write: Reading<Io>,
    pub queue: Reading<f64>,
    pub read_bps: Reading<f64>,
    pub write_bps: Reading<f64>,
}
impl Disk {
    pub fn both(&self) -> Option<Io> {
        let (r, w) = (self.read.as_ref().ok()?, self.write.as_ref().ok()?);
        Some(Io {
            count: r.count.checked_add(w.count)?,
            millis: r.millis + w.millis,
        })
    }
}
#[derive(Debug)]
pub struct Link {
    pub physical: bool,
    pub up: bool,
    pub speed: u64,
    pub stats: Reading<Traffic>,
}
#[derive(Debug, Clone, Copy)]
pub struct Traffic {
    pub incoming: f64,
    pub outgoing: f64,
    pub errors: u64,
    pub drops: u64,
}
#[derive(Debug)]
pub struct App {
    pub name: String,
    pub cpu: f64,
    pub memory: Option<(f64, f64)>,
}
#[derive(Debug, Default)]
pub struct Apps {
    pub book: crate::ledger::Book,
    pub top: Vec<App>,
    pub denied: usize,
    pub failed: usize,
    pub valid: usize,
}

#[derive(Debug, Default)]
pub struct Activity {
    pub cpu: [Option<f64>; 2],
    pub n: [usize; 2],
    pub queue: Option<u64>,
}
#[derive(Debug)]
pub struct Frame {
    pub activity: Activity,
    pub slot: u32,
    pub at: f64,
    pub dt: f64,
    pub cost: f64,
    pub gap: Option<String>,
    pub cpu: Reading<Cpu>,
    pub mem: Reading<Memory>,
    pub pages_in: Reading<f64>,
    pub pages_out: Reading<f64>,
    pub disks: Reading<BTreeMap<u32, Disk>>,
    pub links: Reading<BTreeMap<u32, Link>>,
    pub apps: Reading<Apps>,
}

#[derive(Debug, Clone, Copy)]
pub struct Beat {
    pub at: f64,
    pub dt: f64,
    pub peak: f64,
    pub core: usize,
    pub total: f64,
}
#[derive(Debug, Default)]
pub struct Run {
    pub utc: String,
    pub elapsed: f64,
    pub frames: Vec<Frame>,
    pub marks: Vec<f64>,
    pub ui_delay: f64,
    pub beats: Vec<Beat>,
    pub stalls: Vec<(f64, f64)>,
    pub fine_ms: f64,
    pub logical: u32,
}
pub fn error(code: u32) -> String {
    let kind = match code {
        5 | 0xc0000022 | 0x80070005 => "접근 거부",
        50 | 120 | 0xc0000003 => "미지원",
        0xc0000bb8 | 0xc0000bb9 => "카운터 없음",
        0x800007d1 => "대상 없음",
        _ => "조회 실패",
    };
    format!("{kind} ({code:08X})")
}
pub fn delta(a: u64, b: u64) -> Reading<u64> {
    b.checked_sub(a).ok_or_else(|| "카운터 초기화".into())
}
