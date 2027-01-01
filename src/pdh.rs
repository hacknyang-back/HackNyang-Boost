use crate::model::*;
use std::{
    collections::{BTreeMap, BTreeSet},
    ptr::{null, null_mut},
    slice,
};
use windows_sys::Win32::System::Performance::*;

struct Counter(Reading<PDH_HCOUNTER>);
impl Counter {
    fn open(query: Reading<PDH_HQUERY>, path: &str) -> Self {
        Self(query.and_then(|q| {
            let text: Vec<u16> = path.encode_utf16().chain([0]).collect();
            let mut c = null_mut();
            let status = unsafe { PdhAddEnglishCounterW(q, text.as_ptr(), 0, &mut c) };
            if status == 0 {
                Ok(c)
            } else {
                Err(error(status))
            }
        }))
    }
    fn base(&self) -> Reading<f64> {
        let mut freq = 0;
        let status = unsafe { PdhGetCounterTimeBase(self.0.clone()?, &mut freq) };
        if status == 0 && freq > 0 {
            Ok(freq as f64)
        } else {
            Err(error(status))
        }
    }
    fn single(&self) -> Reading<u64> {
        let mut v = PDH_RAW_COUNTER::default();
        let s = unsafe { PdhGetRawCounterValue(self.0.clone()?, null_mut(), &mut v) };
        if s != 0 {
            return Err(error(s));
        }
        if v.CStatus > 1 {
            return Err(error(v.CStatus));
        }
        v.FirstValue.try_into().map_err(|_| "잘못된 누적값".into())
    }
    fn array(&self, disk: bool) -> Reading<Values> {
        let h = self.0.clone()?;
        let (mut bytes, mut count) = (0, 0);
        let status = unsafe { PdhGetRawCounterArrayW(h, &mut bytes, &mut count, null_mut()) };
        if status != PDH_MORE_DATA {
            return Err(error(status));
        }
        if bytes == 0 || bytes > 4 * 1024 * 1024 {
            return Err("PDH 배열 크기 오류".into());
        }
        // PDH 버퍼는 항목과 UTF-16 인스턴스 이름을 함께 소유한다.
        let mut buf = vec![0u64; (bytes as usize).div_ceil(8)];
        let ptr = buf.as_mut_ptr().cast::<PDH_RAW_COUNTER_ITEM_W>();
        let s = unsafe { PdhGetRawCounterArrayW(h, &mut bytes, &mut count, ptr) };
        if s != 0 {
            return Err(error(s));
        }
        let len = buf.len() * 8;
        if count as usize > len / size_of::<PDH_RAW_COUNTER_ITEM_W>() {
            return Err("PDH 항목 범위 초과".into());
        }
        let mut map = Values::new();
        let mut occurrence = BTreeMap::<String, usize>::new();
        for x in unsafe { slice::from_raw_parts(ptr, count as usize) } {
            let addr = x.szName as usize;
            let Some(off) = addr.checked_sub(ptr as usize) else {
                continue;
            };
            if off >= len || off % 2 != 0 {
                continue;
            }
            let tail = unsafe { slice::from_raw_parts(x.szName, (len - off) / 2) };
            let Some(n) = tail.iter().position(|v| *v == 0) else {
                continue;
            };
            let name = String::from_utf16_lossy(&tail[..n]);
            if disk && !name.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
            if !disk && family(&name).is_none() {
                continue;
            }
            // 같은 쿼리 안에서 공급자가 같은 이름의 항목을 여러 번 반환한다.
            // 회차 간 동일성은 아래 PID와 생성 시각의 쌍만으로 판별한다.
            let name = if disk {
                name
            } else {
                let index = occurrence.entry(name.clone()).or_default();
                *index += 1;
                format!("{name}#{index}")
            };
            let v = x.RawValue;
            map.insert(
                name,
                if v.CStatus <= 1 {
                    Ok((v.FirstValue as u64, v.SecondValue as u64))
                } else {
                    Err(error(v.CStatus))
                },
            );
        }
        if map.is_empty() {
            Err(if disk {
                "물리 디스크 인스턴스 없음"
            } else {
                "대상 앱 없음"
            }
            .into())
        } else {
            Ok(map)
        }
    }
}
type Values = BTreeMap<String, Reading<(u64, u64)>>;
pub struct Query {
    q: Reading<PDH_HQUERY>,
    disk: [Counter; 5],

    queue: Counter,
    pages: [Counter; 2],
    bases: [Reading<f64>; 2],
}
pub struct Raw {
    bases: [Reading<f64>; 2],
    disks: [Reading<Values>; 5],
    #[cfg(test)]
    processes: [Reading<Values>; 3],
    queue: Reading<u64>,
    pages: [Reading<u64>; 2],
}
impl Query {
    pub fn new() -> Self {
        let mut handle = null_mut();
        let status = unsafe { PdhOpenQueryW(null(), 0, &mut handle) };
        let q = if status == 0 {
            Ok(handle)
        } else {
            Err(error(status))
        };
        let disk = [
            "Avg. Disk sec/Read",
            "Avg. Disk sec/Write",
            "Avg. Disk Queue Length",
            "Disk Read Bytes/sec",
            "Disk Write Bytes/sec",
        ]
        .map(|s| Counter::open(q.clone(), &format!(r"\PhysicalDisk(*)\{s}")));
        let pages = ["Pages Input/sec", "Pages Output/sec"]
            .map(|s| Counter::open(q.clone(), &format!(r"\Memory\{s}")));
        let queue = Counter::open(q.clone(), r"\System\Processor Queue Length");
        let bases = [disk[0].base(), disk[1].base()];
        Self {
            q,
            disk,
            queue,
            pages,
            bases,
        }
    }
    pub fn sample(&self) -> Raw {
        let ok = self.q.clone().and_then(|q| {
            let s = unsafe { PdhCollectQueryData(q) };
            if s == 0 { Ok(()) } else { Err(error(s)) }
        });
        Raw {
            bases: self.bases.clone(),
            #[cfg(test)]
            processes: std::array::from_fn(|_| Err("도구 스냅샷 사용".into())),
            queue: ok.clone().and_then(|_| self.queue.single()),
            disks: self
                .disk
                .each_ref()
                .map(|c| ok.clone().and_then(|_| c.array(true))),
            pages: self
                .pages
                .each_ref()
                .map(|c| ok.clone().and_then(|_| c.single())),
        }
    }
    pub fn disks(a: &Raw, b: &Raw, dt: f64) -> Reading<BTreeMap<u32, Disk>> {
        let names: BTreeSet<_> = a
            .disks
            .iter()
            .chain(&b.disks)
            .flatten()
            .flat_map(|x| x.keys())
            .collect();
        if names.is_empty() {
            return Err(b.disks[0]
                .as_ref()
                .err()
                .cloned()
                .unwrap_or_else(|| "장치 없음".into()));
        }
        let mut out = BTreeMap::new();
        for name in names {
            let Some(next) = name
                .split_whitespace()
                .next()
                .and_then(|x| x.parse::<u32>().ok())
            else {
                continue;
            };
            let id = next;
            let pair = |r: &Raw, i: usize| {
                r.disks[i]
                    .as_ref()
                    .map_err(Clone::clone)?
                    .get(name)
                    .cloned()
                    .unwrap_or_else(|| Err("장치 변경 또는 누락".into()))
            };
            let diff = |i| -> Reading<_> {
                let (x, y) = pair(a, i)?;
                let (u, v) = pair(b, i)?;
                Ok((delta(x, u)?, delta(y, v)?))
            };
            let io = |i: usize| -> Reading<Io> {
                let (ticks, count) = diff(i)?;
                Ok(Io {
                    count,
                    millis: ticks as f64 * 1000. / b.bases[i].clone()?,
                })
            };
            let queue = diff(2).and_then(|(x, y)| {
                if y > 0 {
                    Ok(x as f64 / y as f64)
                } else {
                    Err("시간 차분 불가".into())
                }
            });
            let rate = |i| diff(i).map(|(n, _)| n as f64 / dt);
            out.insert(
                id,
                Disk {
                    read: io(0),
                    write: io(1),
                    queue,
                    read_bps: rate(3),
                    write_bps: rate(4),
                },
            );
        }
        Ok(out)
    }
}
fn family(name: &str) -> Option<usize> {
    let s = name.split('#').next()?.to_ascii_lowercase();
    match s.as_str() {
        "vmware-vmx" => Some(1),
        "chrome" | "msedge" | "firefox" | "opera" | "brave" => Some(0),
        _ => None,
    }
}
impl Raw {
    pub fn present(&self) -> bool {
        self.disks.iter().any(Result::is_ok)
    }
    pub fn changed(&self, other: &Self) -> bool {
        self.disks
            .iter()
            .zip(&other.disks)
            .any(|(a, b)| match (a, b) {
                (Ok(a), Ok(b)) => a.keys().ne(b.keys()),
                (Err(_), Err(_)) => false,
                _ => true,
            })
    }
    pub fn queue(&self) -> Option<u64> {
        self.queue.clone().ok()
    }
    #[cfg(test)]
    fn group(&self) -> Option<BTreeMap<(u64, u64), (usize, u64)>> {
        let [pid, created, busy] = &self.processes;
        let mut map = BTreeMap::new();
        for (name, v) in pid.as_ref().ok()? {
            let birth = created.as_ref().ok()?.get(name)?.as_ref().ok()?.0;
            let key = (v.as_ref().ok()?.0, birth);
            let ticks = busy.as_ref().ok()?.get(name)?.as_ref().ok()?.0;
            if key.0 == 0 || birth == 0 || map.insert(key, (family(name)?, ticks)).is_some() {
                return None;
            }
        }
        Some(map)
    }
    #[cfg(test)]
    pub fn activity(&self, b: &Raw, dt: f64, logical: u32) -> Activity {
        let mut result = Activity {
            queue: b.queue.clone().ok(),
            ..Default::default()
        };
        if let (Some(old), Some(new)) = (self.group(), b.group()) {
            for (id, (kind, time)) in new {
                if let Some(&(prev, t)) = old.get(&id)
                    && prev == kind
                    && let Some(d) = time.checked_sub(t)
                {
                    *result.cpu[kind].get_or_insert(0.) += d as f64 / (dt * 1e5 * logical as f64);
                    result.n[kind] += 1;
                }
            }
        }
        result
    }
    pub fn pages(&self, b: &Raw, dt: f64) -> [Reading<f64>; 2] {
        [0, 1].map(|i| Ok(delta(self.pages[i].clone()?, b.pages[i].clone()?)? as f64 / dt))
    }
}
impl Drop for Query {
    fn drop(&mut self) {
        if let Ok(q) = self.q {
            unsafe {
                PdhCloseQuery(q);
            }
        }
    }
}

// The Windows counter provider can block during initialization. Keep QPC/CPU,
// memory and process collection independent of that provider. One outstanding
// request per process. A late reply belongs only to the requesting sample.
type Request = (std::time::Instant, std::sync::mpsc::SyncSender<Raw>);
static PROVIDER: std::sync::Mutex<Option<std::sync::mpsc::SyncSender<Request>>> =
    std::sync::Mutex::new(None);
pub struct Pending(std::time::Instant, std::sync::mpsc::Receiver<Raw>);
impl Pending {
    pub fn finish(request: Option<Self>) -> Raw {
        if let Some(Self(start, rx)) = request
            && let Ok(reply) = rx
                .recv_timeout(std::time::Duration::from_millis(24).saturating_sub(start.elapsed()))
        {
            return reply;
        }
        Raw::missing()
    }
}
impl Raw {
    fn missing() -> Self {
        let error = || "성능 카운터 준비 중 또는 시간 초과".to_string();
        Self {
            queue: Err(error()),
            disks: std::array::from_fn(|_| Err(error())),
            pages: std::array::from_fn(|_| Err(error())),
            bases: std::array::from_fn(|_| Err(error())),
            #[cfg(test)]
            processes: std::array::from_fn(|_| Err(error())),
        }
    }
    pub fn begin() -> Option<Pending> {
        use std::{
            sync::mpsc,
            time::{Duration, Instant},
        };
        let mut provider = PROVIDER.try_lock().ok()?;
        let (tx, rx) = mpsc::sync_channel(1);
        let start = Instant::now();
        let mut request = (start, tx);
        if let Some(p) = provider.as_ref() {
            match p.try_send(request) {
                Ok(()) => {
                    return Some(Pending(start, rx));
                }
                Err(mpsc::TrySendError::Full(_)) => return None,
                Err(mpsc::TrySendError::Disconnected(r)) => request = r,
            }
        }
        let (send, receive) = mpsc::sync_channel::<Request>(1);
        let _ = send.try_send(request);
        if std::thread::Builder::new()
            .name("디스크와 페이지".into())
            .spawn(move || {
                let q = Query::new();
                while let Ok((start, reply)) = receive.recv_timeout(Duration::from_secs(7)) {
                    if start.elapsed() <= Duration::from_millis(20) {
                        let sample = q.sample();
                        if start.elapsed() <= Duration::from_millis(24) {
                            let _ = reply.send(sample);
                        }
                    }
                }
            })
            .is_ok()
        {
            *provider = Some(send);
        }
        Some(Pending(start, rx))
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn fixture(time: u64) -> Raw {
        let values = |xs: [u64; 2]| {
            Ok(Values::from([
                ("chrome#1".into(), Ok((xs[0], 0))),
                ("chrome#2".into(), Ok((xs[1], 0))),
            ]))
        };
        Raw {
            bases: [Ok(1.), Ok(1.)],
            disks: std::array::from_fn(|_| Err("없음".into())),
            pages: [Ok(0), Ok(0)],
            queue: Ok(1),
            processes: [values([1, 2]), values([5, 7]), values([time, 2 * time])],
        }
    }
    #[test]
    fn disk_replaced() {
        let mut a = fixture(1);
        a.disks[0] = Ok(Values::from([("0 C:".into(), Ok((100, 1)))]));
        let mut b = fixture(2);
        assert!(a.changed(&b));
        b.disks[0] = Ok(Values::from([("0 C:".into(), Ok((101, 1)))]));
        assert!(!a.changed(&b));
        b.disks[0] = Ok(Values::from([("1 E:".into(), Ok((101, 1)))]));
        assert!(a.changed(&b));
    }
    #[test]
    fn two_browser_processes_without_vm() {
        let a = fixture(100000);
        let b = fixture(200000);
        let r = a.activity(&b, 1., 2);
        assert_eq!(r.n, [2, 0]);
        assert_eq!(r.cpu, [Some(1.5), None]);
    }
    #[test]
    fn process_reuse_does_not_join() {
        let a = fixture(100000);
        let mut b = fixture(200000);
        b.processes[1]
            .as_mut()
            .unwrap()
            .insert("chrome#1".into(), Ok((9, 0)));
        let r = a.activity(&b, 1., 2);
        assert_eq!(r.n, [1, 0]);
        assert_eq!(r.cpu, [Some(1.), None]);
    }
}
