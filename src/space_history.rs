//! Fixed-size local history, encrypted with the existing user vault. No paths or app names.
use super::*;
use std::io::Write;
use windows_sys::Win32::Storage::FileSystem::{
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_OPEN_REPARSE_POINT,
};
const BAD: &str = "이력 확인 실패 · 기존 기록을 보존하고 이번 창에서만 비교합니다.";
const MAGIC: &[u8] = b"BoostSpace1\n";
const AGE: u64 = 30 * 86400;
pub type Point = [u64; 12];
fn decode(bytes: &[u8], now: u64) -> Result<Vec<Point>> {
    let data = bytes.strip_prefix(MAGIC).ok_or(BAD)?;
    if !data.len().is_multiple_of(96) || data.len() > 96 * 120 {
        return Err(BAD);
    }
    let mut result = Vec::new();
    for row in data.as_chunks::<96>().0 {
        let mut p = [0; 12];
        for (cell, word) in p.iter_mut().zip(row.as_chunks::<8>().0) {
            *cell = u64::from_le_bytes(*word);
        }
        if p[0] > now || p[4] > 1 {
            return Err(BAD);
        }
        if now - p[0] <= AGE {
            result.push(p)
        }
    }
    Ok(result)
}
pub fn remember(dir: &Path, p: Point) -> Result<Option<Point>> {
    if !dir.starts_with(r"C:\") || p[0] == 0 || p[4] > 1 {
        return Err(BAD);
    }
    vault::private(dir)?;
    let file = dir.join("space-v1.bin");
    let _lock = OpenOptions::new()
        .write(true)
        .create(true)
        .truncate(false)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(dir.join("space.lock"))
        .map_err(|_| BAD)?;
    let mut old = match OpenOptions::new()
        .read(true)
        .share_mode(0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(&file)
    {
        Ok(f) => {
            let m = f.metadata().map_err(|_| BAD)?;
            if m.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 || m.len() > 16384 {
                return Err(BAD);
            }
            let mut data = vec![];
            f.take(16385).read_to_end(&mut data).map_err(|_| BAD)?;
            decode(&vault::protect(&data, false)?, p[0])?
        }
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => vec![],
        _ => return Err(BAD),
    };
    let last = old.iter().rev().find(|x| x[1..5] == p[1..5]).copied();
    if old.len() == 120 {
        old.remove(0);
    }
    old.push(p);
    let mut bytes = MAGIC.to_vec();
    for record in old {
        for n in record {
            bytes.extend(n.to_le_bytes())
        }
    }
    let sealed = vault::protect(&bytes, true)?;
    let tmp = dir.join("space.pending");
    let mut f = OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(&tmp)
        .map_err(|_| BAD)?;
    f.write_all(&sealed)
        .and_then(|_| f.sync_all())
        .map_err(|_| BAD)?;
    drop(f);
    fs::rename(&tmp, &file).map_err(|_| BAD)?;
    Ok(last)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn b17_rotation() {
        let dir = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!("history-{}", session::stamp().unwrap()));
        let mut p = [0; 12];
        p[0] = 1234;
        assert_eq!(remember(&dir, p), Ok(None));
        assert_eq!(remember(&dir, p), Ok(Some(p)));
        p[0] += AGE + 1;
        assert_eq!(remember(&dir, p), Ok(None));
        let file = dir.join("space-v1.bin");
        let original = fs::read(&file).unwrap();
        let lock = OpenOptions::new()
            .write(true)
            .share_mode(0)
            .open(dir.join("space.lock"))
            .unwrap();
        assert!(remember(&dir, p).is_err());
        drop(lock);
        fs::write(dir.join("space.pending"), b"partial").unwrap();
        assert!(remember(&dir, p).is_err());
        assert_eq!(fs::read(&file).unwrap(), original);
        fs::write(&file, b"corrupt").unwrap();
        assert!(remember(&dir, p).is_err());
        assert_eq!(fs::read(file).unwrap(), b"corrupt");
        assert!(decode(b"BoostSpace0", p[0]).is_err());
    }
}
