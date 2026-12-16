//! 과거 로그 동기화 (기존 `chatLogSyncManager.ts`·`chatLogSyncWorker.ts`·`chatLogSyncState.ts`·`profileLogRestore.ts`).
//!
//! - [`model`]: 파일 진행 상태·대상 파일·파일 검사
//! - [`analyzer`]: 로그를 읽어 묶음을 만드는 분석 (백그라운드 스레드)

pub mod analyzer;
pub mod homework;
pub mod model;
pub mod restore;
pub mod run;
