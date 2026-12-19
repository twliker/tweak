//! 레지스트리 읽기·지우기 (기존 앱 제거 정보, 로그인 자동 실행 등록).

use windows::Win32::Foundation::{ERROR_SUCCESS, WIN32_ERROR};
use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, KEY_READ, KEY_SET_VALUE, REG_SZ,
    RRF_RT_REG_EXPAND_SZ, RRF_RT_REG_SZ, RegCloseKey, RegDeleteValueW, RegEnumKeyExW,
    RegEnumValueW, RegGetValueW, RegOpenKeyExW, RegSetValueExW,
};
use windows::core::{HSTRING, PCWSTR, PWSTR};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const UNINSTALL: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall";
const UNINSTALL_WOW: &str = r"Software\WOW6432Node\Microsoft\Windows\CurrentVersion\Uninstall";

/// 프로그램 제거 정보 하나.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UninstallKey {
    /// `HKCU` 또는 `HKLM`
    pub hive: &'static str,
    /// 하위 키 이름 (electron-builder는 appId로 만든 GUID)
    pub key: String,
    pub display_name: String,
    pub display_version: String,
    pub uninstall_string: String,
    pub quiet_uninstall_string: String,
}

struct Key(HKEY);
impl Drop for Key {
    fn drop(&mut self) {
        // SAFETY: 이 구조체가 연 키만 닫는다.
        unsafe {
            let _ = RegCloseKey(self.0);
        }
    }
}

fn open(root: HKEY, path: &str, write: bool) -> Option<Key> {
    let mut key = HKEY::default();
    let access = if write {
        KEY_READ | KEY_SET_VALUE
    } else {
        KEY_READ
    };
    // SAFETY: 경로는 이 호출 동안 살아 있는 HSTRING이고, 결과 핸들은 Key가 닫는다.
    let r = unsafe { RegOpenKeyExW(root, &HSTRING::from(path), Some(0), access, &mut key) };
    (r == ERROR_SUCCESS).then_some(Key(key))
}

fn string(key: &Key, sub: Option<&str>, name: &str) -> Option<String> {
    let sub = sub.map(HSTRING::from);
    let sub_ptr = sub.as_ref().map_or(PCWSTR::null(), |s| PCWSTR(s.as_ptr()));
    let name = HSTRING::from(name);
    let flags = RRF_RT_REG_SZ | RRF_RT_REG_EXPAND_SZ;
    let mut size = 0u32;
    // SAFETY: 크기만 묻는 첫 호출과, 그 크기의 버퍼를 넘기는 두 번째 호출.
    unsafe {
        let r: WIN32_ERROR =
            RegGetValueW(key.0, sub_ptr, &name, flags, None, None, Some(&mut size));
        if r != ERROR_SUCCESS || size == 0 {
            return None;
        }
        let mut buf = vec![0u16; (size as usize).div_ceil(2)];
        let r = RegGetValueW(
            key.0,
            sub_ptr,
            &name,
            flags,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        );
        if r != ERROR_SUCCESS {
            return None;
        }
        let len = buf.iter().position(|c| *c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..len]))
    }
}

fn subkeys(key: &Key) -> Vec<String> {
    let mut out = Vec::new();
    for index in 0.. {
        let mut buf = [0u16; 256];
        let mut len = buf.len() as u32;
        // SAFETY: 버퍼와 길이를 함께 넘긴다.
        let r = unsafe {
            RegEnumKeyExW(
                key.0,
                index,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if r != ERROR_SUCCESS {
            break;
        }
        out.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    out
}

/// 현재 사용자의 로그인 자동 실행 등록 (이름, 값).
pub fn run_entries() -> Vec<(String, String)> {
    let Some(key) = open(HKEY_CURRENT_USER, RUN, false) else {
        return Vec::new();
    };
    let mut names = Vec::new();
    for index in 0.. {
        let mut buf = [0u16; 16_384];
        let mut len = buf.len() as u32;
        // SAFETY: 이름 버퍼와 길이만 넘기고 값은 아래에서 따로 읽는다.
        let r = unsafe {
            RegEnumValueW(
                key.0,
                index,
                Some(PWSTR(buf.as_mut_ptr())),
                &mut len,
                None,
                None,
                None,
                None,
            )
        };
        if r != ERROR_SUCCESS {
            break;
        }
        names.push(String::from_utf16_lossy(&buf[..len as usize]));
    }
    names
        .into_iter()
        .filter_map(|n| Some((n.clone(), string(&key, None, &n)?)))
        .collect()
}

/// 현재 사용자의 로그인 자동 실행 등록 하나를 지운다.
pub fn delete_run_entry(name: &str) -> std::io::Result<()> {
    let key = open(HKEY_CURRENT_USER, RUN, true)
        .ok_or_else(|| std::io::Error::other("자동 실행 등록을 열지 못했습니다."))?;
    // SAFETY: 연 키에서 이 이름의 값만 지운다.
    let r = unsafe { RegDeleteValueW(key.0, &HSTRING::from(name)) };
    if r == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(r.0 as i32))
    }
}

/// 현재 사용자의 로그인 자동 실행에 하나를 등록한다 (같은 이름이면 바꾼다).
pub fn set_run_entry(name: &str, value: &str) -> std::io::Result<()> {
    let key = open(HKEY_CURRENT_USER, RUN, true)
        .ok_or_else(|| std::io::Error::other("자동 실행 등록을 열지 못했습니다."))?;
    let wide: Vec<u16> = value.encode_utf16().chain(std::iter::once(0)).collect();
    // SAFETY: 끝에 0을 붙인 UTF-16 버퍼를 바이트로 넘긴다.
    let bytes = unsafe { std::slice::from_raw_parts(wide.as_ptr().cast::<u8>(), wide.len() * 2) };
    // SAFETY: 연 키에 이 이름의 문자열 값을 쓴다.
    let r = unsafe { RegSetValueExW(key.0, &HSTRING::from(name), None, REG_SZ, Some(bytes)) };
    if r == ERROR_SUCCESS {
        Ok(())
    } else {
        Err(std::io::Error::from_raw_os_error(r.0 as i32))
    }
}

/// 설치된 프로그램 제거 정보 (현재 사용자와 이 컴퓨터, 32비트 포함).
pub fn uninstall_keys() -> Vec<UninstallKey> {
    let mut out = Vec::new();
    for (root, hive, path) in [
        (HKEY_CURRENT_USER, "HKCU", UNINSTALL),
        (HKEY_LOCAL_MACHINE, "HKLM", UNINSTALL),
        (HKEY_LOCAL_MACHINE, "HKLM", UNINSTALL_WOW),
    ] {
        let Some(key) = open(root, path, false) else {
            continue;
        };
        for sub in subkeys(&key) {
            let get = |name: &str| string(&key, Some(&sub), name).unwrap_or_default();
            let display_name = get("DisplayName");
            if display_name.is_empty() {
                continue;
            }
            out.push(UninstallKey {
                hive,
                display_version: get("DisplayVersion"),
                uninstall_string: get("UninstallString"),
                quiet_uninstall_string: get("QuietUninstallString"),
                key: sub,
                display_name,
            });
        }
    }
    out
}

/// 테일즈위버 설치 폴더 (`HKLM\…\WOW6432Node\…\Uninstall\TalesWeaver`의 `InstallLocation`). 읽기만 한다.
pub fn talesweaver_install_location() -> Option<String> {
    let key = open(HKEY_LOCAL_MACHINE, UNINSTALL_WOW, false)?;
    string(&key, Some("TalesWeaver"), "InstallLocation").filter(|s| !s.trim().is_empty())
}

/// 지금 사용자의 문서 폴더 (`User Shell Folders`의 `Personal`, 환경 변수는 풀어서). 읽기만 한다.
pub fn documents_folder() -> Option<String> {
    let key = open(
        HKEY_CURRENT_USER,
        r"Software\Microsoft\Windows\CurrentVersion\Explorer\User Shell Folders",
        false,
    )?;
    string(&key, None, "Personal").filter(|s| !s.trim().is_empty())
}
