//! 사용자 DPAPI로 각 기록의 전체 누적 상태를 보호한다. 잘린 기록은 자동 복구하지 않는다.
use super::*;
use std::{
    os::windows::ffi::OsStrExt,
    ptr::{null, null_mut},
};
use windows_sys::{
    Win32::{
        Foundation::*,
        Security::{Authorization::*, Cryptography::*, *},
        Storage::FileSystem::*,
    },
    core::w,
};
pub(super) fn protect(data: &[u8], seal: bool) -> Result<Vec<u8>> {
    if data.is_empty() || data.len() > 16384 {
        return Err(JOURNAL);
    }
    let input = CRYPT_INTEGER_BLOB {
        cbData: data.len() as u32,
        pbData: data.as_ptr().cast_mut(),
    };
    let mut out = CRYPT_INTEGER_BLOB::default();
    unsafe {
        let ok = if seal {
            CryptProtectData(
                &input,
                null(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                null(),
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 || out.pbData.is_null() {
            return Err(JOURNAL);
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(bytes)
    }
}
pub(super) fn private(dir: &Path) -> Result<()> {
    safe_dir(dir.parent().ok_or(JOURNAL)?)?;
    let path = dir.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let mut descriptor = null_mut();
    // 소유자와 SYSTEM에만 허용한다. 기존 폴더의 권한은 수정하지 않는다.
    unsafe {
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            w!("D:P(A;OICI;FA;;;SY)(A;OICI;FA;;;OW)"),
            1,
            &mut descriptor,
            null_mut(),
        ) == 0
        {
            return Err(JOURNAL);
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor,
            bInheritHandle: 0,
        };
        let made =
            CreateDirectoryW(path.as_ptr(), &sa) != 0 || GetLastError() == ERROR_ALREADY_EXISTS;
        if !made || safe_dir(dir).is_err() {
            LocalFree(descriptor);
            return Err(JOURNAL);
        }
        let mut sd = null_mut();
        let mut actual = null_mut();
        let mut wanted = null_mut();
        let (mut present, mut def, mut control, mut revision) = (0, 0, 0u16, 0);
        let ok = GetNamedSecurityInfoW(
            path.as_ptr(),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            null_mut(),
            null_mut(),
            &mut actual,
            null_mut(),
            &mut sd,
        ) == 0
            && !actual.is_null()
            && GetSecurityDescriptorControl(sd, &mut control, &mut revision) != 0
            && control & SE_DACL_PROTECTED != 0
            && GetSecurityDescriptorDacl(descriptor, &mut present, &mut wanted, &mut def) != 0
            && !wanted.is_null()
            && (*actual).AceCount == (*wanted).AceCount
            && (0..(*actual).AceCount as u32).all(|i| {
                let (mut left, mut right) = (null_mut(), null_mut());
                if GetAce(actual, i, &mut left) == 0 || GetAce(wanted, i, &mut right) == 0 {
                    return false;
                }
                let bytes = |p: *mut std::ffi::c_void| {
                    std::slice::from_raw_parts(
                        p.cast::<u8>(),
                        (*(p.cast::<ACE_HEADER>())).AceSize as usize,
                    )
                };
                bytes(left) == bytes(right)
            });
        LocalFree(descriptor);
        if !sd.is_null() {
            LocalFree(sd);
        }
        if !ok {
            return Err("기록 폴더 보호 권한 불일치");
        }
    }
    Ok(())
}
pub(super) fn decode(bytes: &[u8]) -> Result<String> {
    let mut raw = bytes;
    let mut previous = String::new();
    while !raw.is_empty() {
        let n = u32::from_le_bytes(
            raw.get(..4)
                .ok_or(JOURNAL)?
                .try_into()
                .map_err(|_| JOURNAL)?,
        ) as usize;
        let data = raw.get(4..4 + n).ok_or(JOURNAL)?;
        let plain = String::from_utf8(protect(data, false)?).map_err(|_| JOURNAL)?;
        if !plain.starts_with(&previous) || plain.len() == previous.len() {
            return Err(JOURNAL);
        }
        previous = plain;
        raw = &raw[4 + n..];
    }
    Ok(previous)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn protected_folder_and_seal() {
        let dir = std::env::current_dir()
            .unwrap()
            .join("target")
            .join(format!(
                "보호-{}-{}",
                std::process::id(),
                super::super::session::stamp().unwrap()
            ));
        private(&dir).unwrap();
        private(&dir).unwrap();
        let mut blob = protect(b"sample", true).unwrap();
        assert_eq!(protect(&blob, false).unwrap(), b"sample");
        let n = blob.len();
        blob[n - 1] ^= 1;
        assert!(protect(&blob, false).is_err());
        assert!(decode(&[0, 0, 0, 33, 7]).is_err());
    }
}
