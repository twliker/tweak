//! 기능 계약 — 파일 정체 포트
//!
//! - 채팅 로그 감시 북마크는 파일이 바뀌었는지를 정체 문자열로 확인한다. 기존 앱(Node `fs.Stats`)은
//!   `{dev}:{ino}:{birthtimeMs}`를 저장했으므로, 기존 북마크를 이어 받으려면 같은 문자열을 만들어야 한다.
//! - Windows 구현은 `tw-win32`가 한다(볼륨 일련번호·파일 인덱스·만든 시각). 테스트는 고정 값을 쓸 수 있다.

use std::fs::File;
use std::io;

/// 열린 파일의 정체 (기존 `chatLogFileIdentity(stat)`).
pub trait FileIdentity {
    fn identity(&self, file: &File) -> io::Result<String>;
}
