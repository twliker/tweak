//! 임시 파일을 원본 경로로 바꾸는 rename (기존 `modules/atomicRename.ts`).
//!
//! 기능 계약
//! - Windows에서는 백신·검색 색인·동기화 도구가 방금 쓴 임시 파일이나 원본을 잠깐 열어 두면 rename이
//!   접근 거부·공유 위반으로 실패한다. 그대로 실패하면 설정 저장·프로필 선택이 취소되므로, 이런 잠깐 잠금만
//!   0·25·75·150·300ms(합계 약 0.55초) 기다려 다시 시도한다. 다른 오류(경로 없음 등)는 바로 돌려준다.
//! - 정상 경로에는 지연이 없고, 끝내 잠겨 있으면 마지막 오류를 돌려준다.

use std::io;
use std::path::Path;
use std::time::Duration;

/// 다시 시도하기 전에 기다리는 간격 (기존 `ATOMIC_RENAME_RETRY_DELAYS_MS`)
pub const RETRY_DELAYS_MS: [u64; 5] = [0, 25, 75, 150, 300];

/// 잠깐 잠금으로 보는 오류 (기존 EPERM·EACCES·EBUSY)
fn transient(e: &io::Error) -> bool {
    // Windows: ERROR_ACCESS_DENIED(5)·ERROR_SHARING_VIOLATION(32)·ERROR_LOCK_VIOLATION(33)
    matches!(e.raw_os_error(), Some(5 | 32 | 33))
        || matches!(
            e.kind(),
            io::ErrorKind::PermissionDenied | io::ErrorKind::ResourceBusy
        )
}

/// `from`을 `to`로 바꾼다. 잠깐 잠금이면 짧게 기다려 다시 시도한다.
pub fn rename_with_retry(from: &Path, to: &Path) -> io::Result<()> {
    retry(|| std::fs::rename(from, to), std::thread::sleep)
}

/// 다시 시도하는 규칙 (검사에서 rename과 기다림을 바꿔 끼운다).
pub(crate) fn retry(
    mut rename: impl FnMut() -> io::Result<()>,
    mut wait: impl FnMut(Duration),
) -> io::Result<()> {
    let mut last = None;
    for delay in RETRY_DELAYS_MS {
        if delay > 0 {
            wait(Duration::from_millis(delay));
        }
        match rename() {
            Ok(()) => return Ok(()),
            Err(e) => {
                let again = transient(&e);
                last = Some(e);
                if !again {
                    break;
                }
            }
        }
    }
    Err(last.unwrap_or_else(|| io::Error::other("rename 실패")))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locked() -> io::Error {
        io::Error::from_raw_os_error(32)
    }

    #[test]
    fn waits_out_a_short_lock() {
        let mut calls = 0;
        let mut waited = Vec::new();
        let r = retry(
            || {
                calls += 1;
                if calls < 3 { Err(locked()) } else { Ok(()) }
            },
            |d| waited.push(d.as_millis() as u64),
        );
        assert!(r.is_ok());
        assert_eq!(calls, 3);
        assert_eq!(waited, [25, 75]);
    }

    #[test]
    fn gives_up_after_about_half_a_second() {
        let mut calls = 0;
        let mut waited = Vec::new();
        let r = retry(
            || {
                calls += 1;
                Err(io::Error::from(io::ErrorKind::PermissionDenied))
            },
            |d| waited.push(d.as_millis() as u64),
        );
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::PermissionDenied);
        assert_eq!(calls, 5);
        assert_eq!(waited.iter().sum::<u64>(), 550);
    }

    #[test]
    fn other_errors_are_not_retried() {
        let mut calls = 0;
        let r = retry(
            || {
                calls += 1;
                Err(io::Error::from(io::ErrorKind::NotFound))
            },
            |_| panic!("기다리지 않는다"),
        );
        assert_eq!(r.unwrap_err().kind(), io::ErrorKind::NotFound);
        assert_eq!(calls, 1);
    }

    #[test]
    fn renames_a_real_file() {
        let dir = std::env::temp_dir().join(format!("tweak-atomic-rename-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.tmp"), dir.join("b.json"));
        std::fs::write(&a, "{}").unwrap();
        std::fs::write(&b, "old").unwrap();
        rename_with_retry(&a, &b).unwrap();
        assert_eq!(std::fs::read_to_string(&b).unwrap(), "{}");
        assert!(!a.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
