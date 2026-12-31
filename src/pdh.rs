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
    fn array(&self) -> Reading<Values> {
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
            if !name.starts_with(|c: char| c.is_ascii_digit()) {
                continue;
            }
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
            Err("물리 디스크 인스턴스 없음".into())
        } else {
            Ok(map)
        }
    }
}
type Values = BTreeMap<String, Reading<(u64, u64)>>;
pub struct Query {
    q: Reading<PDH_HQUERY>,
    disk: [Counter; 5],
    pages: [Counter; 2],
    bases: [Reading<f64>; 2],
    ids: BTreeMap<String, u32>,
}
pub struct Raw {
    disks: [Reading<Values>; 5],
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
        let bases = [disk[0].base(), disk[1].base()];
        Self {
            q,
            disk,
            pages,
            bases,
            ids: BTreeMap::new(),
        }
    }
    pub fn sample(&self) -> Raw {
        let ok = self.q.clone().and_then(|q| {
            let s = unsafe { PdhCollectQueryData(q) };
            if s == 0 { Ok(()) } else { Err(error(s)) }
        });
        Raw {
            disks: self
                .disk
                .each_ref()
                .map(|c| ok.clone().and_then(|_| c.array())),
            pages: self
                .pages
                .each_ref()
                .map(|c| ok.clone().and_then(|_| c.single())),
        }
    }
    pub fn disks(&mut self, a: &Raw, b: &Raw, dt: f64) -> Reading<BTreeMap<u32, Disk>> {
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
            let next = self.ids.len() as u32 + 1;
            let id = *self.ids.entry(name.clone()).or_insert(next);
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
                    millis: ticks as f64 * 1000. / self.bases[i].clone()?,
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
impl Raw {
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
