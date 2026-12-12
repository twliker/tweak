//! 프로필 Google Drive 동기화 (기존 `profileClock`·`googleAuth`·`profileSyncDrive`·`profileSyncCoordinator`).
//!
//! - [`clock`]: 인터넷 시각 보정 (Google NTP). OS 시계는 바꾸지 않는다.
//! - [`auth`]·[`login`]: OAuth 2.0 PKCE 로그인과 토큰 보관. 토큰은 [`auth::Cipher`]로 암호화해 파일에 둔다.
//! - [`drive`]: 앱 전용 숨김 폴더(`appDataFolder`) 전송. 막히는 함수라 백그라운드 스레드에서 부른다.
//! - [`coordinator`]: 언제 확인하고 무엇을 보낼지 정한다. 화면 스레드에서 돈다.
//!
//! 네트워크는 [`http::Http`], 화면·기록 엔진은 [`coordinator::Hooks`] 뒤에 있다. 이 crate의 테스트는 인터넷에 나가지 않는다.

pub mod auth;
pub mod clock;
pub mod coordinator;
pub mod drive;
pub mod error;
pub mod http;
pub mod login;

pub use error::{SyncError, transaction};
