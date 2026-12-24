//! 기능 계약 — 플레이 프로필 저장소 (기존 TW-Overlay `modules/applicationData.ts`의 프로필·설정·숙제·도구 부분)
//!
//! - 일지와 같은 `app-data.db` 연결을 쓴다([`DiaryDb`]). 프로필·설정·숙제와 변경 이력, 동기화 전송 대기를 같은
//!   SQLite 묶음으로 확정한다. 실패하면 함께 되돌린다.
//! - 바깥 묶음(쓰기 동작) 끝에서 한 번 동기화 전송 대기를 기록한다(`capture`). 다른 PC의 기존 앱이 같은 Drive 데이터를
//!   읽으므로 JSON은 기존 앱과 바이트 단위로 같게 쓴다.
//! - 변경 이력(`profile_change_log`)은 항목(범위·프로필·필드)별 최신 행만 둔다. 숙제 삭제는 영구 표식으로도 남긴다.
//! - 시각·ID는 바깥에서 받는다([`ProfileClock`], [`IdSource`]). 기존 앱이 연 적 없는 DB(이전 표식 없음)는 열지 않는다.
//! - 동기화 모델(`sync_model`): 다른 기기·복원본 DB 다시 기록, 전송 묶음·확인, 병합, 확인할 변경, 반영. 검증은 `validate`.
//! - 대기 기록(`pending_events`)과 원본 로그 파일·처리 구간·줄 귀속(`ranges`). 파일 표본은 `crate::logfiles`.
//! - 회귀: `tests/profile_golden.rs` (기존 ApplicationData를 실제 SQLite로 돌린 결과와 비교).

mod capture;
pub mod create;
pub mod device_selection;
pub mod keys;
pub mod lifecycle;
mod log_source;
pub mod missed_logs;
pub mod parser_events;
mod pending_events;
mod ranges;
pub mod service;
mod store;
mod sync_model;
pub mod validate;

use std::cell::Cell;

use serde_json::{Map, Value};

use crate::diary::{DiaryDb, DiaryError};
use crate::js;

pub use create::{DEFAULT_PROFILE_ID, create_new_store, parse_profile_defaults};
pub use log_source::{log_fingerprint, sync_state_key};
pub use pending_events::{
    ApplyPending, BatchOutcome, EventDurability, EventRecordState, PendingCursor, PendingEvent,
    PendingSession, PendingSnapshot, UnassignedScope,
};
pub use ranges::{AppliedRange, AppliedRangeQuery, LogSource, RuntimeRange};
pub use store::{PlayProfile, ProfileProjection, ProfileUpdate};
pub use sync_model::{
    RemoteProfile, ReviewCandidate, SyncContext, SyncReview, UploadPlan, parse_sync_json,
    remote_preview, same_json, sync_json,
};

/// JS 숫자를 SQLite 값으로 (정수면 정수, 아니면 실수).
pub(crate) fn store_sql_number(f: f64) -> rusqlite::types::Value {
    if f.fract() == 0.0 && f.abs() < 9.2e18 {
        rusqlite::types::Value::Integer(f as i64)
    } else {
        rusqlite::types::Value::Real(f)
    }
}

/// JSON 값을 SQLite 값으로 (better-sqlite3의 묶기와 같다).
pub(crate) fn store_sql_json(v: &Value) -> rusqlite::types::Value {
    match v {
        Value::Null => rusqlite::types::Value::Null,
        Value::Number(n) => store_sql_number(n.as_f64().unwrap_or(f64::NAN)),
        Value::String(s) => rusqlite::types::Value::Text(s.clone()),
        Value::Bool(b) => rusqlite::types::Value::Integer(i64::from(*b)),
        other => rusqlite::types::Value::Text(js::stringify(other)),
    }
}

/// 동기화 시각 (기존 `ProfileClockStamp`).
#[derive(Clone, Debug, PartialEq)]
pub struct ClockStamp {
    pub utc_ms: i64,
    /// `internet` 또는 `unverified`
    pub source: String,
    pub uncertainty_ms: Option<f64>,
}

impl ClockStamp {
    pub(crate) fn to_map(&self) -> Map<String, Value> {
        let mut m = Map::new();
        m.insert("utcMs".into(), Value::from(self.utc_ms));
        m.insert("source".into(), Value::from(self.source.clone()));
        m.insert(
            "uncertaintyMs".into(),
            self.uncertainty_ms.map_or(Value::Null, js::num),
        );
        m
    }
}

/// 시각 포트: 동기화 시각과 PC 시각(`Date.now`).
pub trait ProfileClock {
    fn stamp(&self) -> ClockStamp;
    fn now_ms(&self) -> i64;
}

/// 새 ID 포트 (기존 `randomUUID`).
pub trait IdSource {
    fn new_uuid(&self) -> String;
}

/// 무작위 v4 UUID.
pub struct RandomIds;

impl IdSource for RandomIds {
    fn new_uuid(&self) -> String {
        uuid::Uuid::new_v4().to_string()
    }
}

/// 기본값 (배포 설정과 기본 숙제).
#[derive(Clone, Debug, Default)]
pub struct ProfileDefaults {
    /// 프로필·공통 설정 기본값 (키 → 값)
    pub values: Map<String, Value>,
    /// 기본 숙제 항목 (`completedState`가 있어도 정의만 쓴다)
    pub homework: Vec<Value>,
}

pub struct ProfileOptions {
    /// 이 기기 ID
    pub device_id: String,
    pub defaults: ProfileDefaults,
    pub clock: Box<dyn ProfileClock>,
    pub ids: Box<dyn IdSource>,
}

#[derive(Debug)]
pub enum ProfileError {
    Sql(rusqlite::Error),
    Json(serde_json::Error),
    Diary(DiaryError),
    /// 기존 앱이 마이그레이션을 마치지 않은 DB
    UnsupportedStore,
    NotFound,
    InvalidName,
    InvalidServer,
    /// 이름과 서버를 먼저 정해야 함
    Incomplete,
    InvalidOrder,
    OrderChanged,
    UnsupportedTool,
    ToolTooLarge,
    /// 현재 프로필과 다른 캐릭터의 설정
    ForeignProfile,
    DuplicateHomework,
    InvalidHomeworkRule,
    /// 같은 변경 ID의 내용이 다름 (원격 데이터 보존)
    ConflictingChange,
    CorruptSync,
    /// 받은 동기화 파일 형식 오류 (사용자에게 보일 문구)
    InvalidEnvelope(String),
    /// 확인할 변경이 바뀜
    ReviewChanged,
    CandidateMissing,
    HomeworkRuleMissing,
    DeletedCannotRestore,
    InvalidPending,
    /// 같은 이벤트 ID에 서로 다른 대기 기록
    ConflictingPending,
    /// 확인한 뒤 대기 기록이 바뀜 (동작별 문구)
    PendingChanged(&'static str),
    InvalidLogSource,
    /// 기록 경로·소비자가 돌려준 문구 (기존 `new Error(message)`)
    Message(String),
}

impl std::fmt::Display for ProfileError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        use ProfileError::*;
        match self {
            Sql(e) => write!(f, "프로필 저장소 오류: {e}"),
            Json(e) => write!(f, "프로필 저장 값 오류: {e}"),
            Diary(e) => write!(f, "{e}"),
            UnsupportedStore => f.write_str("지원하지 않는 프로필 저장소 버전입니다. 기존 TW-Overlay를 최신 버전으로 한 번 실행해 주세요."),
            NotFound => f.write_str("프로필을 찾을 수 없습니다."),
            InvalidName => write!(f, "프로필 이름은 1~{}자로 입력하세요.", keys::MAX_PROFILE_NAME_LENGTH),
            InvalidServer => f.write_str("서버를 선택하세요."),
            Incomplete => f.write_str("이름과 서버를 먼저 설정하세요."),
            InvalidOrder => f.write_str("프로필 순서가 올바르지 않습니다."),
            OrderChanged => f.write_str("프로필 목록이 변경되었습니다. 목록을 확인한 뒤 다시 순서를 바꿔 주세요."),
            UnsupportedTool => f.write_str("지원하지 않는 계산기 저장 값입니다."),
            ToolTooLarge => f.write_str("계산기 프리셋이 저장 한도를 초과했습니다. 기존 값은 보존했습니다."),
            ForeignProfile => f.write_str("현재 프로필과 다른 캐릭터의 설정은 저장할 수 없습니다."),
            DuplicateHomework => f.write_str("숙제 ID가 중복되었습니다."),
            InvalidHomeworkRule => f.write_str("숙제 초기화 규칙이 올바르지 않습니다."),
            ConflictingChange => f.write_str("동일 변경 ID의 내용이 다릅니다. 원격 데이터를 보존하고 중지했습니다."),
            CorruptSync => f.write_str("동기화 기록이 손상되었습니다."),
            InvalidEnvelope(m) => f.write_str(m),
            ReviewChanged => f.write_str("변경 항목을 다시 확인해 주세요."),
            CandidateMissing => f.write_str("선택한 값을 찾을 수 없습니다. 다시 확인해 주세요."),
            HomeworkRuleMissing => f.write_str("숙제 초기화 주기를 먼저 확인해 주세요."),
            DeletedCannotRestore => f.write_str("삭제된 항목은 복구할 수 없습니다. 새 프로필/숙제로 복사해 주세요."),
            InvalidPending => f.write_str("대기 기록 정보가 올바르지 않습니다."),
            ConflictingPending => f.write_str("같은 이벤트 ID에 서로 다른 대기 기록이 있습니다."),
            PendingChanged(m) => f.write_str(m),
            InvalidLogSource => f.write_str("로그 원본 위치가 올바르지 않습니다."),
            Message(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for ProfileError {}

impl From<rusqlite::Error> for ProfileError {
    fn from(e: rusqlite::Error) -> Self {
        ProfileError::Sql(e)
    }
}

impl From<serde_json::Error> for ProfileError {
    fn from(e: serde_json::Error) -> Self {
        ProfileError::Json(e)
    }
}

impl From<DiaryError> for ProfileError {
    fn from(e: DiaryError) -> Self {
        ProfileError::Diary(e)
    }
}

pub type Result<T> = std::result::Result<T, ProfileError>;

/// 프로필 저장소. 일지 DB 연결을 빌려 쓴다.
pub struct ProfileStore<'a> {
    pub(crate) db: &'a DiaryDb,
    pub(crate) options: &'a ProfileOptions,
    sync_depth: Cell<u32>,
    automatic: Cell<bool>,
    /// 경험치 줄만 읽은 동안 메모리에 늘리는 반영 구간
    pub(crate) deferred: std::cell::RefCell<Option<ranges::DeferredRange>>,
    /// 실시간 읽기가 저장하는 동안 함께 쓰는 열린 로그 파일
    pub(crate) live_file: std::cell::RefCell<Option<(std::path::PathBuf, std::fs::File)>>,
    /// 여러 구간을 한꺼번에 쓰는 동안 재사용하는 파일 핸들
    pub(crate) file_probe: std::cell::RefCell<Option<crate::logfiles::LogFileProbe>>,
    pub(crate) direct_live_depth: Cell<u32>,
    /// 대기 배정 한 묶음의 시간 조각 (없으면 묶음 크기까지 다 한다)
    pub(crate) replay_slice: Cell<Option<std::time::Duration>>,
}

impl<'a> ProfileStore<'a> {
    /// 대기 배정 한 묶음의 시간 조각을 바꾼다. 기본 12ms. 골든 테스트는 끈다(실행 속도로 묶음 경계가 바뀌지 않게).
    pub fn set_replay_slice(&self, slice: Option<std::time::Duration>) {
        self.replay_slice.set(slice);
    }

    /// 기존 앱이 마이그레이션을 마친 저장소를 연다. 다시 열 때 하는 일(이력 압축 표식 확인, 이 기기 확인,
    /// 빠진 기본 숙제 보충, 전송 대기 기록)을 기존 앱과 같게 한다.
    pub fn open(db: &'a DiaryDb, options: &'a ProfileOptions) -> Result<Self> {
        let store = ProfileStore {
            db,
            options,
            sync_depth: Cell::new(0),
            automatic: Cell::new(false),
            deferred: Default::default(),
            live_file: Default::default(),
            file_probe: Default::default(),
            direct_live_depth: Cell::new(0),
            replay_slice: Cell::new(Some(pending_events::PENDING_REPLAY_SLICE)),
        };
        store.check_initialized()?;
        store.prepare_sync_schema()?;
        db.savepoint_with(|| -> Result<()> {
            if !store.app_meta_exists("profile_tool_history_compacted")? {
                store.conn().execute_batch(
                    "DELETE FROM profile_change_log WHERE scope='profile-tool' AND rowid NOT IN (
                       SELECT MAX(rowid) FROM profile_change_log WHERE scope='profile-tool' GROUP BY profile_id,field);
                     INSERT INTO app_meta VALUES('profile_tool_history_compacted','true');",
                )?;
            }
            if !store.app_meta_exists("profile_change_history_compacted")? {
                store.backfill_deleted_homework()?;
                store.conn().execute_batch(
                    "DELETE FROM profile_change_log WHERE rowid NOT IN (
                       SELECT MAX(rowid) FROM profile_change_log GROUP BY scope,profile_id,field);
                     INSERT INTO app_meta VALUES('profile_change_history_compacted','true');",
                )?;
            }
            store.conn().execute_batch(
                "UPDATE pending_profile_events SET session_id='unassigned:legacy:' ||
                   CASE WHEN json_extract(payload,'$.data.date') GLOB '[0-9][0-9][0-9][0-9]-[0-9][0-9]-[0-9][0-9]'
                     THEN json_extract(payload,'$.data.date')
                     ELSE COALESCE(date(occurred_at/1000,'unixepoch'),'unknown') END || ':' ||
                   COALESCE(json_extract(payload,'$.source.lineKey'),
                     json_extract(payload,'$.source.fingerprint') || ':' || json_extract(payload,'$.source.start'),CAST(rowid AS TEXT))
                 WHERE session_id='outside-game-unassigned' AND resolved_at IS NULL",
            )?;
            store.merge_unassigned_line_sessions()?;
            // 이 표식 이전에 무시한 대기 기록도 과거 로그 복원에서 제외한다 (한 번).
            if !store.app_meta_exists("ignored_log_ranges_backfilled")? {
                store.save_ignored_exclusions_resolved()?;
                store.conn().execute("INSERT INTO app_meta VALUES('ignored_log_ranges_backfilled','true')", [])?;
            }
            store.bind_local_device()?;
            let repaired = store.fill_missing_default_homework()?;
            store.capture(&options.clock.stamp(), repaired > 0, None)
        })?;
        store.vacuum_if_requested();
        Ok(store)
    }

    /// 실시간 대기 원문을 구간으로 다 바꾼 뒤 남긴 표식이 있으면 DB 파일을 한 번 줄인다 (기존 `vacuumIfRequested`).
    /// 표식을 먼저 지워, 디스크가 모자라 실패해도 다시 시도하지 않고 그대로 쓴다.
    fn vacuum_if_requested(&self) {
        let cleared = self
            .conn()
            .execute("DELETE FROM app_meta WHERE key='vacuum_on_next_start'", []);
        if matches!(cleared, Ok(n) if n > 0) {
            let _ = self.conn().execute_batch("VACUUM");
        }
    }

    fn app_meta_exists(&self, k: &str) -> Result<bool> {
        use rusqlite::OptionalExtension;
        Ok(self
            .conn()
            .prepare_cached("SELECT 1 FROM app_meta WHERE key=?")?
            .query_row([k], |_| Ok(()))
            .optional()?
            .is_some())
    }

    fn check_initialized(&self) -> Result<()> {
        use rusqlite::OptionalExtension;
        let version: Option<String> = self
            .conn()
            .query_row(
                "SELECT value FROM app_meta WHERE key='schema_version'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        let complete = self.app_meta_exists("legacy_migration_complete")?;
        let chat_state = self.app_meta_exists("legacy_chat_log_sync_state")?;
        if version.as_deref() != Some("1") || !complete || !chat_state {
            return Err(ProfileError::UnsupportedStore);
        }
        Ok(())
    }

    /// 기존 `prepareProfileSyncSchema`의 한 번만 하는 정리 (표는 스키마에 이미 있다).
    fn prepare_sync_schema(&self) -> Result<()> {
        use rusqlite::OptionalExtension;
        let legacy: Option<String> = self
            .conn()
            .query_row(
                "SELECT value FROM profile_sync_meta WHERE key='materialized'",
                [],
                |r| r.get(0),
            )
            .optional()?;
        if let Some(t) = legacy {
            return Err(if js::parse(&t).is_ok() {
                ProfileError::UnsupportedStore
            } else {
                ProfileError::CorruptSync
            });
        }
        if self
            .meta("separateHomeworkExpiry")?
            .is_none_or(|v| v == Value::Bool(false))
        {
            self.db.savepoint_with(|| -> Result<()> {
                self.conn().execute_batch(
                    "INSERT OR IGNORE INTO profile_homework_expiry
                       SELECT profile_id,item_id,json_extract(state,'$.lastCompletedAt'),json_extract(state,'$.progressExpiresAt') FROM profile_homework
                       WHERE json_type(state,'$.lastCompletedAt')='integer' AND json_type(state,'$.progressExpiresAt')='integer';
                     UPDATE profile_homework SET state=json_remove(state,'$.progressExpiresAt') WHERE json_type(state,'$.progressExpiresAt') IS NOT NULL;",
                )?;
                self.set_meta("separateHomeworkExpiry", &Value::Bool(true))
            })?;
        }
        Ok(())
    }

    /// 쓰기 묶음. 가장 바깥 묶음 끝에서 동기화 전송 대기를 기록한다 (기존 `syncTransaction`).
    pub(crate) fn sync_transaction<T>(
        &self,
        profile_id: Option<&str>,
        f: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        self.db.savepoint_with(|| {
            self.sync_depth.set(self.sync_depth.get() + 1);
            let result = f();
            self.sync_depth.set(self.sync_depth.get() - 1);
            let value = result?;
            if self.sync_depth.get() == 0 {
                self.capture(
                    &self.options.clock.stamp(),
                    self.automatic.get(),
                    profile_id,
                )?;
            }
            Ok(value)
        })
    }

    /// 자동 감지로 생긴 변경으로 표시한다 (기존 `withAutomaticSyncChange`).
    pub fn with_automatic_change<T>(
        &self,
        automatic: bool,
        f: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let before = self.automatic.replace(automatic);
        let result = f();
        self.automatic.set(before);
        result
    }

    /// 이 동안만 새 기록을 이 프로필·세션으로 귀속한다 (기존 `withRecordContext`).
    pub fn with_record_context<T>(
        &self,
        profile_id: Option<&str>,
        session_id: Option<&str>,
        f: impl FnOnce() -> Result<T>,
    ) -> Result<T> {
        let previous = self.db.record_context();
        self.set_record_context(profile_id, session_id)?;
        let result = f();
        self.db.set_record_context(previous);
        result
    }

    /// 지금 귀속 프로필 (기존 `getRecordContext().profileId`).
    pub fn record_profile(&self) -> Option<String> {
        self.db.record_context().profile_id
    }

    /// 쓰기 묶음 안인지 (기존 `database.inTransaction`).
    pub fn in_transaction(&self) -> bool {
        !self.conn().is_autocommit()
    }

    /// 쓰기 묶음 (기존 `database.transaction(fn)()`). 안에 있으면 SAVEPOINT로 겹친다.
    pub fn transaction<T, E: From<rusqlite::Error>>(
        &self,
        f: impl FnOnce() -> std::result::Result<T, E>,
    ) -> std::result::Result<T, E> {
        self.db.savepoint_with(f)
    }
}
