//! 기존 TW-Overlay 데이터 가져오기.
//!
//! 기능 계약 (전체는 `docs/stage-3.md`)
//! - 원본은 읽기만 한다. SQLite도 원본을 열지 않고 파일째 복사한 사본을 연다.
//! - 기존 앱이 실행 중이면 가져오지 않는다. 복사 전후로 원본 파일이 바뀌지 않았어야 한다.
//! - 가져오기 전에 원본 전체를 백업 ZIP으로 남긴다(다시 만들 수 있는 Chromium 캐시만 뺀다).
//! - 원본은 기존 앱 3.4.x가 `app-data.db`로 옮긴 상태여야 한다.

pub mod backup;
pub mod cleanup;
pub mod data_backup;
pub mod install;
pub mod renderer;
pub mod report;
pub mod settings;
pub mod snapshot;
pub mod sources;
pub mod zip_read;

use std::fmt;

/// 기존 앱 실행 파일 이름 (GitHub·Store 설치본 공통).
pub const OLD_APP_EXES: &[&str] = &["twOverlay.exe"];

/// 실행 중인 프로세스 확인 포트.
pub trait ProcessProbe {
    /// 실행 중인 실행 파일 이름. 확인할 수 없으면 `None`.
    fn running(&self) -> Option<Vec<String>>;
}

/// 기존 앱이 실행 중인지. 확인할 수 없으면 실행 중으로 본다(쓰는 중인 DB를 복사하지 않게).
pub fn old_app_running(probe: &dyn ProcessProbe) -> bool {
    probe.running().is_none_or(|names| {
        names
            .iter()
            .any(|n| OLD_APP_EXES.iter().any(|e| n.eq_ignore_ascii_case(e)))
    })
}

#[derive(Debug)]
pub enum ImportError {
    Io(std::io::Error),
    Sql(rusqlite::Error),
    /// 기존 앱이 실행 중
    OldAppRunning,
    /// 원본에 `app-data.db`가 없음
    NoDatabase,
    /// 복사하는 동안 원본이 바뀜
    SourceChanged,
    /// 기존 앱 3.4.x가 아직 `app-data.db`로 옮기지 않음
    NotMigrated,
    /// DB 사본의 무결성 검사 실패
    Corrupt(String),
    /// ZIP에 담을 수 없는 크기·개수
    TooLarge(String),
    /// TWeak에 다른 데이터가 있어 사용자 확인이 필요함
    NeedsConfirmation,
    /// 아직 가져오기에 성공하지 않음 (제거 도우미)
    NotImported,
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ImportError::Io(e) => write!(f, "파일을 읽거나 쓰지 못했습니다: {e}"),
            ImportError::Sql(e) => write!(f, "기존 데이터를 열지 못했습니다: {e}"),
            ImportError::OldAppRunning => {
                f.write_str("TW-Overlay가 실행 중입니다. 종료한 뒤 다시 가져와 주세요.")
            }
            ImportError::NoDatabase => f.write_str("가져올 TW-Overlay 데이터가 없습니다."),
            ImportError::SourceChanged => f.write_str(
                "가져오는 동안 TW-Overlay 데이터가 바뀌었습니다. TW-Overlay를 종료한 뒤 다시 시도해 주세요.",
            ),
            ImportError::NotMigrated => f.write_str(
                "TW-Overlay 데이터가 이전 형식입니다. TW-Overlay 3.4.3을 한 번 실행한 뒤 다시 가져와 주세요.",
            ),
            ImportError::Corrupt(m) => write!(f, "기존 데이터가 손상되었습니다: {m}"),
            ImportError::TooLarge(m) => write!(f, "백업 파일을 만들 수 없습니다: {m}"),
            ImportError::NotImported => f.write_str(
                "TW-Overlay 데이터를 먼저 가져와 주세요. 가져오기에 성공한 뒤에 기존 앱을 정리할 수 있습니다.",
            ),
            ImportError::NeedsConfirmation => f.write_str(
                "TWeak에 이미 다른 데이터가 있습니다. 지금 데이터를 백업하고 바꿀지 확인해 주세요.",
            ),
        }
    }
}

impl std::error::Error for ImportError {}

impl From<std::io::Error> for ImportError {
    fn from(e: std::io::Error) -> Self {
        ImportError::Io(e)
    }
}

impl From<rusqlite::Error> for ImportError {
    fn from(e: rusqlite::Error) -> Self {
        ImportError::Sql(e)
    }
}

pub type Result<T> = std::result::Result<T, ImportError>;
