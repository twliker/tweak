//! 실시간 원본 등록과 감시 북마크 저장 (기존 `profileLogSource.ts`의 `prepareProfileLogSource`, `chatLogManager`의 `app_meta` 쓰기).
//!
//! - 원본 파일의 내용 지문은 절대 경로(소문자·`/`)·날짜·파일 생성 시각·앞부분(최대 4KB, 이전에 쓴 길이가 있으면 그 길이)으로 만든다.
//!   파일 이름의 날짜가 있으면 그 날짜를 쓴다. 빈 파일은 등록하지 않는다.
//! - 등록하면 원본 상태(`profile_log_sources`)와 원본 파일 행을 남기고, 그 파일의 처리 구간이 지금 내용과 맞는지 확인한다.
//! - 저장된 원본 상태를 읽지 못하면 오류다(지문을 새로 만들어 이전 귀속을 잃지 않게).

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::LazyLock;
use std::time::UNIX_EPOCH;

use regex::Regex;
use rusqlite::OptionalExtension;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{ProfileError, ProfileStore, Result};
use crate::js;

const MAX_FINGERPRINT_BYTES: u64 = 4 * 1024;

static NAMED_DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)TWChatLog_(\d{4})_(\d{2})_(\d{2})\.html$").unwrap());

/// 원본 상태의 키 (기존 `getChatLogSyncStateKey`).
pub fn sync_state_key(path: &Path) -> String {
    std::path::absolute(path)
        .unwrap_or_else(|_| path.to_path_buf())
        .to_string_lossy()
        .replace('\\', "/")
        .to_lowercase()
}

/// 원본 내용 지문 (기존 `inspectChatLogFile`): 원본 키·날짜·파일 생성 시각(ms)·앞부분.
pub fn log_fingerprint(key: &str, date: &str, created_ms: i64, prefix: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(key.as_bytes());
    h.update(b"\0");
    h.update(date.as_bytes());
    h.update(b"\0");
    h.update(created_ms.to_string().as_bytes());
    h.update(b"\0");
    h.update(prefix);
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn is_state(v: &Value) -> bool {
    [
        "filePath",
        "fileName",
        "dateStr",
        "fingerprint",
        "policyFingerprint",
    ]
    .iter()
    .all(|k| v.get(*k).is_some_and(Value::is_string))
}

fn fingerprint_bytes(v: &Value) -> Option<u64> {
    v.get("fingerprintBytes")?
        .as_f64()
        .filter(|f| f.is_finite() && *f > 0.0)
        .map(|f| f as u64)
}

impl ProfileStore<'_> {
    /// 원본 파일을 등록하고 내용 지문을 돌려준다. 빈 파일이면 `None`.
    /// `key`는 원본 키([`sync_state_key`]), `created_ms`는 파일 생성 시각(ms, 소수점 아래 버림)이다. 없으면 파일 정보에서 읽는다.
    pub fn prepare_log_source(
        &self,
        file_path: &Path,
        key: &str,
        today: &str,
        now_ms: i64,
        created_ms: Option<i64>,
    ) -> Result<Option<String>> {
        let name = file_path.to_string_lossy();
        let date = NAMED_DATE.captures(&name).map_or_else(
            || today.to_string(),
            |c| format!("{}-{}-{}", &c[1], &c[2], &c[3]),
        );
        let row: Option<String> = self
            .conn()
            .prepare_cached("SELECT state_json FROM profile_log_sources WHERE file_key=?")?
            .query_row([key], |r| r.get(0))
            .optional()?;
        let previous = match &row {
            Some(text) => {
                let v = js::parse(text).ok().filter(is_state).ok_or_else(|| {
                    ProfileError::Message("저장된 원본 로그 정보를 확인하지 못했습니다.".into())
                })?;
                Some(v)
            }
            None => self
                .conn()
                .prepare_cached(
                    "SELECT value FROM app_meta WHERE key='legacy_chat_log_sync_state'",
                )?
                .query_row([], |r| r.get::<_, String>(0))
                .optional()?
                .and_then(|t| js::parse(&t).ok())
                .and_then(|v| v.get("files")?.get(key).cloned()),
        };
        let io = |e: std::io::Error| ProfileError::Message(e.to_string());
        let mut file = File::open(file_path).map_err(io)?;
        let meta = file.metadata().map_err(io)?;
        let size = meta.len();
        if size == 0 {
            return Ok(None);
        }
        let probe = previous
            .as_ref()
            .and_then(fingerprint_bytes)
            .filter(|n| *n <= size)
            .unwrap_or(size.min(MAX_FINGERPRINT_BYTES));
        let mut prefix = vec![0; probe as usize];
        file.read_exact(&mut prefix).map_err(io)?;
        let born = created_ms.unwrap_or_else(|| {
            meta.created()
                .ok()
                .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                .map_or(0, |d| d.as_millis() as i64)
        });
        let fingerprint = log_fingerprint(key, &date, born, &prefix);
        let path_text = name.to_string();
        let mut state = Map::new();
        for k in [
            "totalLines",
            "lootsDetected",
            "essencesDetected",
            "shoutsDetected",
            "seedsDetected",
            "elsoPointsDetected",
        ] {
            state.insert(k.into(), json!(0));
        }
        for k in [
            "homework",
            "homeworkByCycle",
            "magicStones",
            "elsoByDate",
            "goldPouchSeedByDate",
        ] {
            state.insert(k.into(), json!({}));
        }
        state.insert("filePath".into(), json!(path_text));
        state.insert("fileName".into(), json!(path_text));
        state.insert("dateStr".into(), json!(date));
        state.insert("fingerprint".into(), json!(fingerprint));
        state.insert("policyFingerprint".into(), json!("live"));
        state.insert("fingerprintBytes".into(), json!(probe));
        state.insert("confirmedOffset".into(), json!(0));
        state.insert("snapshotSize".into(), json!(size));
        state.insert("updatedAt".into(), json!(now_ms));
        self.conn()
            .prepare_cached("INSERT INTO profile_log_sources VALUES(?,?) ON CONFLICT(file_key) DO UPDATE SET state_json=excluded.state_json")?
            .execute([key, &js::stringify(&Value::Object(state))])?;
        // 처리 구간이 참조하는 원본 파일 행. 내용 키를 아직 만들 수 없으면 첫 기록 때 등록한다.
        self.register_log_file(&fingerprint, Some(&path_text), &date, false)?;
        self.validate_log_ranges(&fingerprint, &path_text)?;
        Ok(Some(fingerprint))
    }

    /// `app_meta` 값.
    pub fn app_meta(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .conn()
            .prepare_cached("SELECT value FROM app_meta WHERE key=?")?
            .query_row([key], |r| r.get(0))
            .optional()?)
    }

    /// 키가 이 머리로 시작하는 `app_meta` (키 순서).
    pub fn meta_with_prefix(&self, prefix: &str) -> Result<Vec<(String, String)>> {
        let glob = format!("{}*", prefix.replace(['*', '?', '['], ""));
        let mut stmt = self
            .conn()
            .prepare_cached("SELECT key,value FROM app_meta WHERE key GLOB ? ORDER BY key")?;
        let rows = stmt
            .query_map([glob], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(String, String)>>>()?;
        Ok(rows
            .into_iter()
            .filter(|(k, _)| k.starts_with(prefix))
            .collect())
    }

    pub fn set_app_meta(&self, key: &str, value: &str) -> Result<()> {
        self.conn()
            .prepare_cached("INSERT OR REPLACE INTO app_meta(key,value) VALUES(?,?)")?
            .execute([key, value])?;
        Ok(())
    }

    pub fn delete_app_meta(&self, key: &str) -> Result<()> {
        self.conn()
            .prepare_cached("DELETE FROM app_meta WHERE key=?")?
            .execute([key])?;
        Ok(())
    }

    /// 없는 키만 한 묶음으로 넣는다.
    pub fn insert_app_meta(&self, entries: &[(String, String)]) -> Result<()> {
        self.transaction(|| -> Result<()> {
            for (k, v) in entries {
                self.conn()
                    .prepare_cached("INSERT OR IGNORE INTO app_meta(key,value) VALUES(?,?)")?
                    .execute([k, v])?;
            }
            Ok(())
        })
    }

    /// `from`의 값을 `to`로 옮긴다 (`to`가 있으면 두고 `from`만 지운다).
    pub fn move_app_meta(&self, from: &str, to: &str) -> Result<()> {
        self.transaction(|| -> Result<()> {
            let Some(value) = self.app_meta(from)? else {
                return Ok(());
            };
            self.conn()
                .prepare_cached("INSERT OR IGNORE INTO app_meta(key,value) VALUES(?,?)")?
                .execute([to, &value])?;
            self.delete_app_meta(from)
        })
    }
}
