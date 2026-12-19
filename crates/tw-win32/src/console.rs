//! 표준 오류 출력 돌리기. 창 앱은 콘솔이 없어 `eprintln!`이 어디에도 남지 않으므로
//! 진단 로그(`debug.log`)로 받으려고 표준 오류 핸들을 바꾼다. Rust 표준 출력은 쓸 때마다 핸들을 다시 읽는다.

use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Console::{GetStdHandle, STD_ERROR_HANDLE, SetStdHandle};

/// 표준 오류 핸들을 `handle`로 바꾸고 예전 핸들을 돌려준다 (없었으면 0). 못 바꾸면 `None`.
pub fn swap_stderr(handle: isize) -> Option<isize> {
    // SAFETY: 핸들 값만 읽고 바꾼다. 받은 핸들은 부르는 쪽이 살려 둔다.
    unsafe {
        let old = GetStdHandle(STD_ERROR_HANDLE).map_or(0, |h| h.0 as isize);
        SetStdHandle(STD_ERROR_HANDLE, HANDLE(handle as *mut _)).ok()?;
        Some(old)
    }
}
