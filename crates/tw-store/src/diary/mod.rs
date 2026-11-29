//! 기능 계약 — 모험일지 SQLite 저장소 (기존 TW-Overlay `modules/diaryDb.ts`)
//!
//! - 파일은 기존 앱과 같은 `app-data.db` 구조다(`schema.sql`, user_version 9). 일지 테이블과 프로필 저장소
//!   테이블이 한 파일에 있다. TWeak은 3.4.2 브리지 릴리즈가 마이그레이션을 끝낸 이 스키마만 읽고 쓴다.
//! - 기록 귀속: 활동·숙제·알람·스톱워치 행이 들어가면 기존과 같은 TEMP 트리거가 현재 프로필·기기·세션과
//!   임의 `record_uuid`를 채운다. 기존 행을 현재 프로필로 추정하지 않는다. 귀속 값은
//!   [`DiaryDb::set_record_context`]로 바꾼다.
//! - 조회의 프로필 범위는 [`ProfileFilter`]로 정한다. 기본은 전체다. 미배정에는 삭제·무시 처리한 프로필의
//!   기록도 들어간다(기존 `diaryProfilePredicate`, includeArchived).
//! - 현재 시각·로컬 날짜는 바깥에서 받는다.
//! - 이 묶음(도구 기록): 알람 이력, 스톱워치 기록, 외치기 기록, 지정 단어 알림과 전후 대화, 사냥터 경로,
//!   오래된 일지 정리. 일지 본체(날짜별 일지·활동·숙제·일합계)는 다음 묶음.
//! - 회귀: `tests/diary_golden.rs` (기존 diaryDb.ts를 실제 SQLite로 돌린 결과와 비교).

mod tools;

use std::path::Path;
use std::sync::{Arc, Mutex};

use rusqlite::functions::FunctionFlags;
use rusqlite::{Connection, params};

pub use tools::{
    AlarmLog, AlarmMeta, ContextLine, HuntingGroundRow, ShoutRow, TimerRecord, TimerRecordInput,
    WordAlarmContext, WordAlarmRow,
};

/// 기존 앱 스키마 버전. 이 버전의 DB만 연다.
pub const SCHEMA_VERSION: i64 = 9;
const SCHEMA_SQL: &str = include_str!("schema.sql");
const ATTRIBUTED_TABLES: [&str; 4] = [
    "activity_logs",
    "homework_logs",
    "alarm_logs",
    "timer_records",
];

/// 새 기록에 붙일 귀속 (현재 선택된 프로필·이 기기·이 실행 세션).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RecordContext {
    pub profile_id: Option<String>,
    pub device_id: Option<String>,
    pub session_id: Option<String>,
}

/// 조회의 프로필 범위.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ProfileFilter {
    All,
    /// 귀속 없음 + 삭제·무시 처리한 프로필
    Unassigned,
    Profile(String),
}

#[derive(Debug)]
pub enum DiaryError {
    Sql(rusqlite::Error),
    /// 기존 앱 최신 버전이 아닌 DB
    UnsupportedVersion(i64),
    InvalidFilter,
}

impl std::fmt::Display for DiaryError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DiaryError::Sql(e) => write!(f, "모험일지 저장소 오류: {e}"),
            DiaryError::UnsupportedVersion(v) => write!(
                f,
                "기존 TW-Overlay를 최신 버전으로 한 번 실행한 뒤 다시 시도해 주세요 (DB 버전 {v})"
            ),
            DiaryError::InvalidFilter => f.write_str("조회할 프로필을 다시 선택하세요."),
        }
    }
}

impl std::error::Error for DiaryError {}

impl From<rusqlite::Error> for DiaryError {
    fn from(e: rusqlite::Error) -> Self {
        DiaryError::Sql(e)
    }
}

pub type Result<T> = std::result::Result<T, DiaryError>;

pub struct DiaryDb {
    conn: Connection,
    // SQLite 함수는 Send여야 해서 Arc<Mutex>로 둔다. 연결은 한 스레드에서만 쓴다.
    context: Arc<Mutex<RecordContext>>,
}

impl DiaryDb {
    /// 새 DB를 만든다 (스키마, 기본 사냥터, 버전).
    pub fn create(path: impl AsRef<Path>) -> Result<Self> {
        Self::create_on(Connection::open(path)?)
    }

    /// 테스트용 메모리 DB.
    pub fn create_in_memory() -> Result<Self> {
        Self::create_on(Connection::open_in_memory()?)
    }

    fn create_on(conn: Connection) -> Result<Self> {
        conn.execute_batch(SCHEMA_SQL)?;
        let mut insert = conn.prepare(
            "INSERT OR IGNORE INTO hunting_grounds (id, name, image_path, zoom, s, ox, oy, fx, fy, is_swap)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )?;
        for (id, name, image) in [
            (
                "forge",
                "시오칸하임 대장간",
                "assets/img/field-map/대장간.png",
            ),
            (
                "golgotha",
                "골고다의 협곡",
                "assets/img/field-map/골고다의협곡.png",
            ),
            ("void", "공허의 영역", "assets/img/field-map/공허의영역.png"),
        ] {
            insert.execute(params![
                id, name, image, 2.0, 1.0, -340.0, 300.0, -1.0, 1.0, 1
            ])?;
        }
        drop(insert);
        conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        Self::attach(conn)
    }

    /// 기존 앱이 만든 DB를 연다. 최신 스키마(버전 9)가 아니면 열지 않는다.
    pub fn open_existing(path: impl AsRef<Path>) -> Result<Self> {
        let conn = Connection::open(path)?;
        let version: i64 = conn.pragma_query_value(None, "user_version", |r| r.get(0))?;
        if version != SCHEMA_VERSION {
            return Err(DiaryError::UnsupportedVersion(version));
        }
        Self::attach(conn)
    }

    /// 연결마다 하는 준비: PRAGMA, 귀속용 SQL 함수와 TEMP 트리거 (기존 `ensureDiaryAttribution`).
    fn attach(conn: Connection) -> Result<Self> {
        conn.pragma_update(None, "foreign_keys", "ON")?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "FULL")?;
        let context = Arc::new(Mutex::new(RecordContext::default()));
        for (name, pick) in [
            ("app_record_profile", 0usize),
            ("app_record_device", 1),
            ("app_record_session", 2),
        ] {
            let ctx = context.clone();
            conn.create_scalar_function(name, 0, FunctionFlags::SQLITE_UTF8, move |_| {
                let c = ctx.lock().unwrap_or_else(|e| e.into_inner());
                Ok(match pick {
                    0 => c.profile_id.clone(),
                    1 => c.device_id.clone(),
                    _ => c.session_id.clone(),
                })
            })?;
        }
        for table in ATTRIBUTED_TABLES {
            conn.execute_batch(&format!(
                "UPDATE {table} SET record_uuid=lower(hex(randomblob(16))) WHERE record_uuid IS NULL;
                 CREATE TEMP TRIGGER IF NOT EXISTS attribute_{table} AFTER INSERT ON main.{table}
                 WHEN NEW.record_uuid IS NULL BEGIN
                   UPDATE {table} SET record_uuid=lower(hex(randomblob(16))),
                     profile_id=COALESCE(NEW.profile_id,app_record_profile()),
                     record_device_id=COALESCE(NEW.record_device_id,app_record_device()),
                     record_session_id=COALESCE(NEW.record_session_id,app_record_session()) WHERE rowid=NEW.rowid;
                 END;"
            ))?;
        }
        Ok(Self { conn, context })
    }

    pub fn set_record_context(&self, context: RecordContext) {
        *self.context.lock().unwrap_or_else(|e| e.into_inner()) = context;
    }

    pub fn record_context(&self) -> RecordContext {
        self.context
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    /// 앱 내부·테스트용 직접 접근 (프로필 저장소가 같은 연결을 쓴다).
    pub fn connection(&self) -> &Connection {
        &self.conn
    }

    /// 프로필 범위 SQL 조각과 인자 (기존 `diaryProfilePredicate(filter, includeArchived=true)`).
    pub(crate) fn profile_predicate(filter: &ProfileFilter) -> Result<(String, Vec<String>)> {
        const ARCHIVED: &str = "SELECT substr(m.key,length('unassigned-profile:')+1) FROM diary_profile_meta m
    WHERE m.key LIKE 'unassigned-profile:%' AND NOT EXISTS(SELECT 1 FROM play_profiles p WHERE p.id=substr(m.key,length('unassigned-profile:')+1) AND p.deleted_at IS NULL)";
        Ok(match filter {
            ProfileFilter::All => (String::new(), vec![]),
            ProfileFilter::Unassigned => (
                format!(" AND (profile_id IS NULL OR profile_id IN ({ARCHIVED}))"),
                vec![],
            ),
            ProfileFilter::Profile(id) => {
                if id.is_empty() || id.chars().count() > 128 {
                    return Err(DiaryError::InvalidFilter);
                }
                (
                    format!(" AND profile_id = ? AND profile_id NOT IN ({ARCHIVED})"),
                    vec![id.clone()],
                )
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_path(name: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("tw-diary-{name}-{}-{nanos}.db", std::process::id()))
    }

    #[test]
    fn create_then_open_existing() {
        let path = temp_path("roundtrip");
        {
            let db = DiaryDb::create(&path).unwrap();
            db.set_record_context(RecordContext {
                profile_id: Some("p1".into()),
                device_id: Some("d1".into()),
                session_id: None,
            });
            assert!(db.add_alarm_log("boss", "제목", "내용", &AlarmMeta::default(), 1_000));
        }
        let db = DiaryDb::open_existing(&path).unwrap();
        let logs = db.alarm_logs(10, &ProfileFilter::All, None).unwrap();
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].profile_id.as_deref(), Some("p1"));
        assert_eq!(logs[0].record_uuid.as_ref().map(|u| u.len()), Some(32));
        assert_eq!(db.hunting_grounds().len(), 3);
        drop(db);
        for suffix in ["", "-wal", "-shm"] {
            let _ = std::fs::remove_file(format!("{}{suffix}", path.display()));
        }
    }

    #[test]
    fn rejects_other_schema_versions() {
        let path = temp_path("old");
        {
            let conn = Connection::open(&path).unwrap();
            conn.pragma_update(None, "user_version", 8).unwrap();
        }
        assert!(matches!(
            DiaryDb::open_existing(&path),
            Err(DiaryError::UnsupportedVersion(8))
        ));
        let _ = std::fs::remove_file(&path);
    }
}
