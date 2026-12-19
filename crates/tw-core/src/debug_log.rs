//! 진단 로그 `debug.log` 규칙 (기존 `logger.ts`).
//!
//! 계약:
//! - 줄마다 `[ISO 시각][DEV|PROD] 내용`으로 남긴다.
//! - 개발판은 모든 줄을, 배포판은 오류 낱말(fail·error·err·실패·오류·critical·exception·fatal, 대소문자 무시)이 든 줄과
//!   배포판에서도 남기기로 한 줄(분석 시작·시작 프로그램 상태·프로필 진단·창 복구)만 남긴다.
//! - 파일이 1MB를 넘으면 `debug.old.log`로 돌린다(있던 것은 지운다). 100줄마다 한 번 크기를 본다.
//! - 로그를 못 남겨도 앱은 멈추지 않는다.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;

pub const FILE_NAME: &str = "debug.log";
pub const OLD_FILE_NAME: &str = "debug.old.log";
pub const MAX_SIZE: u64 = 1024 * 1024;
pub const SIZE_CHECK_INTERVAL: u64 = 100;

/// 배포판에서도 늘 남기는 줄의 머리 (기존 `log(.., true)`)
const ALWAYS: [&str; 4] = [
    "[Analytics] 시작",
    "[AUTOSTART]",
    "[PROFILE_DIAG]",
    "[RENDERER_HEALTH]",
];

static ERROR_WORDS: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)(fail|error|err|실패|오류|critical|exception|fatal)").expect("오류 낱말")
});

/// 이 줄을 파일에 남기는지
pub fn keep(line: &str, dev: bool) -> bool {
    dev || ALWAYS.iter().any(|p| line.trim_start().starts_with(p)) || ERROR_WORDS.is_match(line)
}

/// 파일에 쓸 한 줄 (`utc_ms`는 1970년부터의 밀리초)
pub fn format(line: &str, utc_ms: i64, dev: bool) -> String {
    let env = if dev { "DEV" } else { "PROD" };
    format!("[{}][{env}] {line}\n", crate::discord::iso_utc(utc_ms))
}

/// `debug.log`에 차례로 쓰는 것
pub struct DebugLog {
    path: PathBuf,
    dev: bool,
    writes: u64,
}

impl DebugLog {
    pub fn new(dir: &Path, dev: bool) -> Self {
        Self {
            path: dir.join(FILE_NAME),
            dev,
            writes: 0,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 한 줄을 남긴다. 남겼으면 true.
    pub fn write(&mut self, line: &str, utc_ms: i64) -> bool {
        let line = line.trim_end_matches(['\r', '\n']);
        if line.trim().is_empty() || !keep(line, self.dev) {
            return false;
        }
        if self.writes.is_multiple_of(SIZE_CHECK_INTERVAL) {
            self.rotate();
        }
        self.writes += 1;
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)
            .and_then(|mut f| f.write_all(format(line, utc_ms, self.dev).as_bytes()))
            .is_ok()
    }

    fn rotate(&self) {
        if fs::metadata(&self.path).is_ok_and(|m| m.len() > MAX_SIZE) {
            let old = self.path.with_file_name(OLD_FILE_NAME);
            let _ = fs::remove_file(&old);
            let _ = fs::rename(&self.path, old);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prod_keeps_errors_and_forced_lines() {
        assert!(keep("[설정] 저장하지 못했습니다: Error 5", false));
        assert!(keep("[클라우드] 실패", false));
        assert!(keep("[AUTOSTART] Store startup state: enabled", false));
        assert!(keep("[PROFILE_DIAG] parser=waiting", false));
        assert!(!keep("[업데이트] 새 버전 없음", false));
        assert!(keep("[업데이트] 새 버전 없음", true));
    }

    #[test]
    fn writes_formats_and_rotates() {
        let dir = std::env::temp_dir().join(format!("tweak-debug-log-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let mut log = DebugLog::new(&dir, false);
        assert!(!log.write("평범한 줄", 0));
        assert!(!log.write("   \n", 0));
        assert!(log.write("저장 오류\r\n", 1_000));
        assert_eq!(
            fs::read_to_string(log.path()).unwrap(),
            "[1970-01-01T00:00:01.000Z][PROD] 저장 오류\n"
        );
        // 1MB를 넘으면 다음 크기 확인 때 돌린다
        fs::write(log.path(), vec![b'x'; MAX_SIZE as usize + 1]).unwrap();
        fs::write(dir.join(OLD_FILE_NAME), "예전").unwrap();
        log.writes = SIZE_CHECK_INTERVAL;
        assert!(log.write("error 새 줄", 0));
        assert_eq!(
            fs::metadata(dir.join(OLD_FILE_NAME)).unwrap().len(),
            MAX_SIZE + 1
        );
        assert_eq!(
            fs::read_to_string(log.path()).unwrap(),
            "[1970-01-01T00:00:00.000Z][PROD] error 새 줄\n"
        );
        let _ = fs::remove_dir_all(&dir);
    }
}
