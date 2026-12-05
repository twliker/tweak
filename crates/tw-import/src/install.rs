//! 스냅샷 DB를 TWeak 데이터 폴더에 설치한다.
//!
//! 기능 계약
//! - 순서: 스냅샷 지문([`fingerprint`]) → 앱이 TWeak 저장소로 열어 검증 → 요약([`summarize`]) → 설치 판단([`decide`]) → 설치([`install`]).
//!   지문은 검증(열면서 정리가 일어날 수 있다) 전에 잰다.
//! - TWeak에 데이터가 없으면 바로 설치한다. 같은 원본(같은 지문)을 이미 가져왔으면 아무것도 바꾸지 않는다.
//!   다른 데이터가 있으면 사용자 확인이 있어야 바꾸고, 바꾸기 전에 TWeak의 지금 DB를 `backups/before-import-<시각>`에 남긴다.
//!   TWeak에서 그 뒤에 쓴 기록은 합치지 않는다(백업으로만 남는다).
//! - 설치한 DB에는 가져온 원본 표시(`app_meta.tweak_import`)를 남긴다. 기존 앱의 기기 ID(`device-state.json`)를 이어받는다
//!   (DB의 기기 순번·동기화 기록이 그 ID를 쓴다).
//! - 설치는 임시 이름으로 다 쓴 뒤 바꾼다. 바꾸기 전에 TWeak의 오래된 WAL·SHM을 지운다(새 DB에 엉뚱한 WAL이 붙지 않게).
//!   부르는 쪽은 TWeak 저장소를 닫은 뒤 부른다.

use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::{Connection, OpenFlags, OptionalExtension, params};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::snapshot::Snapshot;
use crate::sources::{DATABASE, LegacySource, SourceKind};
use crate::{ImportError, Result};

const RECORD_KEY: &str = "tweak_import";
static DEVICE_ID: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9:_-]{1,200}$").unwrap());

/// 파일 내용 지문 (SHA-256).
pub fn fingerprint(path: &Path) -> Result<String> {
    let mut file = File::open(path)?;
    let mut h = Sha256::new();
    let mut buf = vec![0; 1 << 20];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(h.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

/// 기존 앱의 기기 ID (`device-state.json`). 파일이 없으면 `None`, 읽지 못하면 오류.
pub fn read_device_id(source_dir: &Path) -> Result<Option<String>> {
    let path = source_dir.join("device-state.json");
    let text = match fs::read_to_string(&path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let value: Value = serde_json::from_str(&text)
        .map_err(|_| ImportError::Corrupt("기기 식별 정보를 읽지 못했습니다.".into()))?;
    match (
        value.get("version").and_then(Value::as_i64),
        value.get("deviceId").and_then(Value::as_str),
    ) {
        (Some(1), Some(id)) if DEVICE_ID.is_match(id) => Ok(Some(id.to_string())),
        _ => Err(ImportError::Corrupt(
            "기기 식별 정보를 읽지 못했습니다.".into(),
        )),
    }
}

/// 가져온 데이터 요약.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ImportSummary {
    /// (이름, 서버) — 지운 프로필은 빼고 만든 순서
    pub profiles: Vec<(String, Option<String>)>,
    /// 일지가 있는 날 수와 첫날·마지막 날
    pub diary_days: i64,
    pub diary_first: Option<String>,
    pub diary_last: Option<String>,
    pub activities: i64,
    /// 아직 배정하지 않은 플레이 기록 세션 수
    pub pending_sessions: i64,
}

/// 스냅샷 DB 요약. 외래 키 위반이 있으면 손상으로 본다.
pub fn summarize(database: &Path) -> Result<ImportSummary> {
    let conn = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut fk = conn.prepare("PRAGMA foreign_key_check")?;
    if fk.query([])?.next()?.is_some() {
        return Err(ImportError::Corrupt("외래 키 검사 실패".into()));
    }
    let mut stmt = conn.prepare(
        "SELECT p.name, s.value FROM play_profiles p
         LEFT JOIN profile_settings s ON s.profile_id=p.id AND s.key='userServer'
         WHERE p.deleted_at IS NULL ORDER BY p.created_at, p.id",
    )?;
    let profiles = stmt
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?))
        })?
        .collect::<rusqlite::Result<Vec<_>>>()?;
    let (diary_days, diary_first, diary_last) = conn.query_row(
        "SELECT COUNT(*), MIN(date), MAX(date) FROM diaries",
        [],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let activities = conn.query_row("SELECT COUNT(*) FROM activity_logs", [], |r| r.get(0))?;
    let pending_sessions = conn.query_row(
        "SELECT COUNT(DISTINCT session_id) FROM pending_profile_events WHERE resolved_at IS NULL",
        [],
        |r| r.get(0),
    )?;
    Ok(ImportSummary {
        profiles,
        diary_days,
        diary_first,
        diary_last,
        activities,
        pending_sessions,
    })
}

/// 설치 판단.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// TWeak에 데이터가 없다
    Fresh,
    /// 같은 원본을 이미 가져왔다 (바꾸지 않는다)
    AlreadyImported,
    /// TWeak에 다른 데이터가 있다 (사용자 확인 뒤 백업하고 바꾼다). 전에 가져온 표시가 있으면 그 값
    Replace { previous: Option<Value> },
}

fn import_record(database: &Path) -> Result<Option<Value>> {
    let conn = Connection::open_with_flags(database, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let has_meta: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='app_meta')",
        [],
        |r| r.get(0),
    )?;
    if !has_meta {
        return Ok(None);
    }
    let text: Option<String> = conn
        .query_row(
            "SELECT value FROM app_meta WHERE key=?",
            [RECORD_KEY],
            |r| r.get(0),
        )
        .optional()?;
    Ok(text.and_then(|t| serde_json::from_str(&t).ok()))
}

/// TWeak 데이터 폴더에 남은 가져온 표시. DB가 없거나 표시가 없으면 `None`.
pub fn decide_record(target: &Path) -> Result<Option<Value>> {
    let database = target.join(DATABASE);
    if !database.is_file() {
        return Ok(None);
    }
    import_record(&database)
}

/// TWeak 데이터 폴더(`target`)에 이 지문의 스냅샷을 설치할지 정한다.
pub fn decide(target: &Path, fingerprint: &str) -> Result<Decision> {
    let database = target.join(DATABASE);
    if !database.is_file() {
        return Ok(Decision::Fresh);
    }
    let previous = import_record(&database)?;
    if previous
        .as_ref()
        .and_then(|p| p.get("fingerprint"))
        .and_then(Value::as_str)
        == Some(fingerprint)
    {
        return Ok(Decision::AlreadyImported);
    }
    Ok(Decision::Replace { previous })
}

/// 설치 결과.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Installed {
    /// 바꾸지 않았다 (같은 원본)
    Unchanged,
    /// 설치했다. 바꾼 TWeak DB의 백업 폴더
    Done { backup: Option<PathBuf> },
}

fn sync_file(path: &Path) -> Result<()> {
    // Windows는 쓰기 권한으로 연 핸들만 디스크에 내릴 수 있다.
    fs::OpenOptions::new().write(true).open(path)?.sync_all()?;
    Ok(())
}

fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let tmp = path.with_extension("tmp");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
    }
    fs::rename(&tmp, path)?;
    Ok(())
}

/// 스냅샷을 TWeak 데이터 폴더에 설치한다. TWeak에 다른 데이터가 있으면 `confirmed_replace`가 있어야 한다.
pub fn install(
    source: &LegacySource,
    snapshot: &Snapshot,
    fingerprint: &str,
    device_id: Option<&str>,
    target: &Path,
    confirmed_replace: bool,
    now_ms: i64,
) -> Result<Installed> {
    let decision = decide(target, fingerprint)?;
    if decision == Decision::AlreadyImported {
        return Ok(Installed::Unchanged);
    }
    let replacing = matches!(decision, Decision::Replace { .. });
    if replacing && !confirmed_replace {
        return Err(ImportError::NeedsConfirmation);
    }
    fs::create_dir_all(target)?;
    let database = target.join(DATABASE);
    let backup = if replacing {
        let dir = target
            .join("backups")
            .join(format!("before-import-{now_ms}"));
        fs::create_dir_all(&dir)?;
        for suffix in ["", "-wal", "-shm"] {
            let name = format!("{DATABASE}{suffix}");
            let from = target.join(&name);
            if from.is_file() {
                fs::copy(&from, dir.join(&name))?;
            }
        }
        // 기기 ID와 TWeak 설정(단축키·위치)도 함께 남긴다. 설정 가져오기가 단축키를 바꿀 수 있다.
        for name in ["device-state.json", "settings.json", "device-config.json"] {
            let file = target.join(name);
            if file.is_file() {
                fs::copy(&file, dir.join(name))?;
            }
        }
        Some(dir)
    } else {
        None
    };
    let staged = target.join(format!("{DATABASE}.import"));
    fs::copy(&snapshot.database, &staged)?;
    {
        let conn = Connection::open(&staged)?;
        let record = json!({
            "source": match source.kind { SourceKind::Installer => "installer", SourceKind::Store => "store" },
            "fingerprint": fingerprint,
            "importedAt": now_ms,
            "schemaVersion": snapshot.schema_version,
        });
        conn.execute(
            "INSERT OR REPLACE INTO app_meta(key,value) VALUES(?,?)",
            params![RECORD_KEY, record.to_string()],
        )?;
    }
    sync_file(&staged)?;
    for suffix in ["-wal", "-shm", "-journal"] {
        let stale = target.join(format!("{DATABASE}{suffix}"));
        if stale.exists() {
            fs::remove_file(stale)?;
        }
    }
    fs::rename(&staged, &database)?;
    if let Some(id) = device_id {
        let text = json!({"version": 1, "deviceId": id}).to_string();
        write_atomic(&target.join("device-state.json"), text.as_bytes())?;
    }
    Ok(Installed::Done { backup })
}
