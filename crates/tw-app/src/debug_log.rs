//! 진단 로그 `debug.log` (기존 `logger.ts`). 남길 줄·파일 돌리기 규칙은 [`tw_core::debug_log`].
//!
//! 창 앱은 콘솔이 없어 `eprintln!`(오류·진단 줄)이 사라진다. 표준 오류를 파이프로 돌려 받아
//! 데이터 폴더의 `debug.log`에 남긴다. 개발판은 원래 콘솔에도 그대로 낸다.

use std::io::{BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::sync::OnceLock;

use tw_core::debug_log::DebugLog;

/// 파이프 쓰는 쪽 (표준 오류 핸들로 쓰는 동안 살려 둔다)
static WRITER: OnceLock<std::io::PipeWriter> = OnceLock::new();

/// 앱을 켤 때 한 번 부른다.
#[cfg(windows)]
pub fn install(data_dir: &Path) {
    use std::os::windows::io::{AsRawHandle as _, FromRawHandle as _};

    if WRITER.get().is_some() {
        return;
    }
    let Ok((reader, writer)) = std::io::pipe() else {
        return;
    };
    let raw = writer.as_raw_handle() as isize;
    if WRITER.set(writer).is_err() {
        return;
    }
    let Some(old) = tw_win32::swap_stderr(raw) else {
        return;
    };
    let dev = cfg!(debug_assertions);
    let mut log = DebugLog::new(data_dir, dev);
    let spawned = std::thread::Builder::new()
        .name("debug-log".into())
        .spawn(move || {
            // 읽는 쪽은 표준 오류를 되돌린 뒤에 닫는다.
            let mut reader = BufReader::new(reader);
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                // 개발판: 원래 콘솔에도 낸다 (핸들은 닫지 않는다)
                let mut console = (dev && old != 0).then(|| {
                    // SAFETY: 원래 표준 오류 핸들. ManuallyDrop이라 닫지 않는다.
                    std::mem::ManuallyDrop::new(unsafe {
                        std::fs::File::from_raw_handle(old as *mut std::ffi::c_void)
                    })
                });
                let mut buf = Vec::new();
                while reader.read_until(b'\n', &mut buf).is_ok_and(|n| n > 0) {
                    if let Some(c) = console.as_mut() {
                        let _ = c.write_all(&buf);
                    }
                    let line = String::from_utf8_lossy(&buf);
                    log.write(&line, now_ms());
                    buf.clear();
                }
            }));
            // 기존 `logger.ts`: 로그를 남기지 못해도 기능을 부른 쪽에 오류를 넘기지 않는다. 읽는 쪽이 끝나면
            // `eprintln!`이 끊긴 파이프에 쓰다 패닉하므로 원래 표준 오류(콘솔이 없으면 버려지는 핸들)로 되돌린다.
            let _ = tw_win32::swap_stderr(old);
            drop(reader);
        });
    if spawned.is_err() {
        // 읽는 쪽이 없으면 파이프가 막히므로 되돌린다
        let _ = tw_win32::swap_stderr(old);
    }
}

#[cfg(not(windows))]
pub fn install(_: &Path) {}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}
