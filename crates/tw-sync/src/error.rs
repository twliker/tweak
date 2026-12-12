//! 동기화 오류. 종류에 따라 다시 시도하는 방법이 다르다.

use tw_store::profiles::{ProfileError, ProfileStore};

#[derive(Clone, Debug, PartialEq)]
pub enum SyncError {
    /// Google이 거절한 요청 (HTTP 상태, 서버가 지시한 대기)
    Drive {
        message: String,
        status: u16,
        retry_after_ms: f64,
    },
    /// 그 파일만 보류할 손상된 파일
    InvalidFile(String),
    /// 연결 실패. 다시 이어지면 바로 다시 시도한다.
    Network(String),
    /// 편집 중인 도구 창 때문에 다른 PC의 변경 반영만 미룬다 (실패가 아니다). 값은 창 이름.
    ApplyDeferred(String),
    /// 실행 중에 사용자가 자동 동기화를 껐다 (실패가 아니다)
    Stopped,
    Message(String),
}

impl SyncError {
    pub fn msg(m: impl Into<String>) -> Self {
        SyncError::Message(m.into())
    }

    pub fn offline() -> Self {
        SyncError::Network("Google에 연결하지 못했습니다. 네트워크를 확인해 주세요.".into())
    }

    pub fn cancelled() -> Self {
        SyncError::msg("동기화 작업이 취소되었습니다. 로컬 변경은 보존됩니다.")
    }

    pub fn drive(message: impl Into<String>, status: u16) -> Self {
        SyncError::Drive {
            message: message.into(),
            status,
            retry_after_ms: 0.0,
        }
    }
}

impl std::fmt::Display for SyncError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            SyncError::Drive { message, .. }
            | SyncError::InvalidFile(message)
            | SyncError::Network(message)
            | SyncError::Message(message) => f.write_str(message),
            SyncError::ApplyDeferred(editor) => write!(
                f,
                "{editor}에서 작성 중인 내용이 있어 Google 동기화 반영을 미뤘습니다."
            ),
            SyncError::Stopped => f.write_str("자동 동기화가 꺼졌습니다."),
        }
    }
}

impl std::error::Error for SyncError {}

/// 쓰기 묶음. 동기화 오류를 그대로 돌려준다.
pub fn transaction<T>(
    store: &ProfileStore<'_>,
    f: impl FnOnce() -> Result<T, SyncError>,
) -> Result<T, SyncError> {
    /// 저장소 오류와 동기화 오류를 함께 나른다.
    struct Failure(SyncError);
    impl<E: std::fmt::Display> From<E> for Failure {
        fn from(e: E) -> Self {
            Failure(SyncError::msg(format!("프로필 저장소 오류: {e}")))
        }
    }
    store.transaction(|| f().map_err(Failure)).map_err(|e| e.0)
}

impl From<ProfileError> for SyncError {
    fn from(e: ProfileError) -> Self {
        SyncError::Message(e.to_string())
    }
}
