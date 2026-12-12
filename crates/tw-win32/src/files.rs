//! 파일 정체 (`tw_core::files::FileIdentity`)의 Win32 구현.
//!
//! 기존 앱(Node/libuv `fs.Stats`)과 같은 `{dev}:{ino}:{birthtimeMs}`를 만든다. libuv는 볼륨 일련번호, 파일 인덱스,
//! 만든 시각(100ns 단위를 초·나노초로 나눈 뒤 `초*1e3 + 나노초/1e6`)을 쓰고, 숫자는 JS `Number` 표기다.

use std::fs::File;
use std::io;
use std::os::windows::io::AsRawHandle;

use tw_core::files::FileIdentity;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{BY_HANDLE_FILE_INFORMATION, GetFileInformationByHandle};

/// 1601-01-01부터 1970-01-01까지 (100ns).
const UNIX_EPOCH_FILETIME: i64 = 116_444_736_000_000_000;

/// 파일 번호를 JS 실수로 적어 끝자리가 잘리므로, 지우고 바로 다시 만든 파일이 드물게 같은 값이 된다. 기존 앱이 저장한
/// 읽은 위치와 비교해야 해서 모양을 바꾸지 않는다. 쓰는 쪽은 위치 앞의 바이트도 함께 비교한다.
pub struct Win32FileIdentity;

impl FileIdentity for Win32FileIdentity {
    fn identity(&self, file: &File) -> io::Result<String> {
        let mut info = BY_HANDLE_FILE_INFORMATION::default();
        // SAFETY: 열린 파일 핸들과 쓸 수 있는 구조체를 넘긴다.
        unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut info) }
            .map_err(io::Error::other)?;
        let ino = (u64::from(info.nFileIndexHigh) << 32) | u64::from(info.nFileIndexLow);
        let created = ((u64::from(info.ftCreationTime.dwHighDateTime) << 32)
            | u64::from(info.ftCreationTime.dwLowDateTime)) as i64;
        let since = created - UNIX_EPOCH_FILETIME;
        let (sec, nsec) = (
            since.div_euclid(10_000_000),
            since.rem_euclid(10_000_000) * 100,
        );
        let ms = sec as f64 * 1e3 + nsec as f64 / 1e6;
        Ok(format!(
            "{}:{}:{}",
            info.dwVolumeSerialNumber,
            js_number(ino as f64),
            js_number(ms)
        ))
    }
}

/// JS `Number` 표기 (이 값들의 범위 1e-6 ~ 1e21에서는 가장 짧은 왕복 표기와 같다).
fn js_number(f: f64) -> String {
    format!("{f}")
}
