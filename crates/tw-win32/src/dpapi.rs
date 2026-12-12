//! 이 Windows 사용자만 풀 수 있는 암호화 (DPAPI). 기존 Electron `safeStorage` 대신 로그인 토큰 파일에 쓴다.

use windows::Win32::Foundation::{HLOCAL, LocalFree};
use windows::Win32::Security::Cryptography::{
    CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
};
use windows::core::PCWSTR;

fn blob(data: &[u8]) -> Result<CRYPT_INTEGER_BLOB, String> {
    Ok(CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(data.len()).map_err(|_| "암호화할 내용이 너무 큽니다.")?,
        pbData: data.as_ptr().cast_mut(),
    })
}

/// 결과를 복사하고 Windows가 준 메모리를 돌려준다.
///
/// # Safety
/// `out`은 성공한 DPAPI 호출이 채운 것이어야 한다.
unsafe fn take(out: CRYPT_INTEGER_BLOB) -> Vec<u8> {
    if out.pbData.is_null() {
        return Vec::new();
    }
    // SAFETY: DPAPI가 `cbData` 바이트를 `LocalAlloc`으로 잡아 준다. 지우고 한 번만 풀어 준다.
    unsafe {
        let data = std::slice::from_raw_parts_mut(out.pbData, out.cbData as usize);
        let copy = data.to_vec();
        data.fill(0);
        LocalFree(Some(HLOCAL(out.pbData.cast())));
        copy
    }
}

pub fn protect(data: &[u8]) -> Result<Vec<u8>, String> {
    let input = blob(data)?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: 입력은 호출 동안 살아 있고 읽기만 한다.
    unsafe {
        CryptProtectData(
            &input,
            PCWSTR::null(),
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
        .map_err(|e| e.to_string())?;
        Ok(take(out))
    }
}

pub fn unprotect(data: &[u8]) -> Result<Vec<u8>, String> {
    let input = blob(data)?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    // SAFETY: 입력은 호출 동안 살아 있고 읽기만 한다.
    unsafe {
        CryptUnprotectData(
            &input,
            None,
            None,
            None,
            None,
            CRYPTPROTECT_UI_FORBIDDEN,
            &mut out,
        )
        .map_err(|e| e.to_string())?;
        Ok(take(out))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trips_and_rejects_changed_data() {
        let secret = "토큰 value".as_bytes();
        let sealed = protect(secret).unwrap();
        assert_ne!(sealed, secret);
        assert!(!sealed.windows(5).any(|w| w == b"value"));
        assert_eq!(unprotect(&sealed).unwrap(), secret);
        let mut broken = sealed.clone();
        let last = broken.len() - 1;
        broken[last] ^= 0xff;
        assert!(unprotect(&broken).is_err());
        assert!(unprotect(b"plain").is_err());
    }
}
