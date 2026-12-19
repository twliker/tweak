//! 에타 랭킹 자료 읽기와 저장 (기존 `etaCacheManager.ts`의 JSON 읽기·`eta_ranking_cache.json`).
//!
//! - 자료는 `{ "CollectDate": "...", "Rankings": [{ ServerCode, CharacterCode, UserId, Level, Essence }] }`이다.
//!   `Rankings`가 배열이 아니면 잘못된 자료다. 닉네임(`UserId`)이 비었거나 서버 번호가 없는 줄은 건너뛴다(기존 `buildIndexMap`).
//! - 받은 글을 그대로 데이터 폴더의 `eta_ranking_cache.json`에 원자적으로 쓴다(임시 파일 → 바꾸기).

use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::Value;
use tw_core::tools::eta_ranking::{Record, Snapshot};

/// 저장 파일 이름 (기존과 같다)
pub const CACHE_FILE: &str = "eta_ranking_cache.json";

/// 자료 글을 읽는다.
pub fn parse(text: &str) -> Result<Snapshot, String> {
    let value: Value =
        serde_json::from_str(text).map_err(|e| format!("랭킹 자료를 읽지 못했습니다: {e}"))?;
    let Some(rows) = value.get("Rankings").and_then(Value::as_array) else {
        return Err("유효하지 않은 rankings 데이터 형식입니다.".into());
    };
    let records = rows
        .iter()
        .filter_map(|row| {
            let nickname = row.get("UserId")?.as_str()?;
            if nickname.is_empty() {
                return None;
            }
            let server = row.get("ServerCode")?.as_u64()?;
            Some(Record {
                server: u32::try_from(server).ok()?,
                character_code: row.get("CharacterCode").and_then(Value::as_i64),
                nickname: nickname.to_string(),
                level: row.get("Level").and_then(Value::as_f64).unwrap_or(f64::NAN),
                essence: row
                    .get("Essence")
                    .and_then(Value::as_f64)
                    .unwrap_or(f64::NAN),
            })
        })
        .collect();
    Ok(Snapshot {
        collect_date: value
            .get("CollectDate")
            .and_then(Value::as_str)
            .map(str::to_string),
        records,
    })
}

/// 데이터 폴더의 저장 파일
#[derive(Clone, Debug)]
pub struct CacheFile {
    path: PathBuf,
}

impl CacheFile {
    pub fn new(data_dir: &Path) -> Self {
        Self {
            path: data_dir.join(CACHE_FILE),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 저장해 둔 자료 (없거나 깨졌으면 `None`)
    pub fn load(&self) -> Option<Snapshot> {
        let text = fs::read_to_string(&self.path).ok()?;
        parse(&text).ok()
    }

    /// 받은 글을 저장한다.
    pub fn save(&self, text: &str) -> Result<(), String> {
        let write = || -> std::io::Result<()> {
            if let Some(dir) = self.path.parent() {
                fs::create_dir_all(dir)?;
            }
            let temp = self.path.with_extension("json.tmp");
            {
                let mut file = fs::File::create(&temp)?;
                file.write_all(text.as_bytes())?;
                file.sync_all()?;
            }
            crate::atomic_rename::rename_with_retry(&temp, &self.path)
        };
        write().map_err(|e| format!("랭킹 자료를 저장하지 못했습니다: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"CollectDate":"2026-12-07 08:18:34","Rankings":[
        {"ServerCode":16,"CharacterCode":4,"UserId":"할리퀸","Level":100,"Essence":2218},
        {"ServerCode":7,"CharacterCode":18,"UserId":"9범","Level":100,"Essence":46058},
        {"ServerCode":7,"UserId":"","Level":1,"Essence":0},
        {"CharacterCode":1,"UserId":"서버없음","Level":1,"Essence":0},
        {"ServerCode":7,"UserId":"코드없음","Level":5}
    ]}"#;

    #[test]
    fn parses_rows_and_skips_invalid() {
        let s = parse(SAMPLE).unwrap();
        assert_eq!(s.collect_date.as_deref(), Some("2026-12-07 08:18:34"));
        assert_eq!(s.records.len(), 3);
        assert_eq!(
            s.records[1],
            Record {
                server: 7,
                character_code: Some(18),
                nickname: "9범".into(),
                level: 100.0,
                essence: 46058.0,
            }
        );
        assert_eq!(s.records[2].character_code, None);
        assert!(s.records[2].essence.is_nan());
        assert!(parse(r#"{"CollectDate":"x"}"#).is_err());
        assert!(parse("<html>").is_err());
        assert_eq!(
            parse(r#"{"Rankings":[]}"#).unwrap(),
            Snapshot {
                collect_date: None,
                records: vec![]
            }
        );
    }

    #[test]
    fn saves_and_loads() {
        let dir = std::env::temp_dir().join(format!("tweak-eta-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let cache = CacheFile::new(&dir.join("sub"));
        assert!(cache.load().is_none());
        cache.save(SAMPLE).unwrap();
        assert_eq!(cache.load().unwrap().records.len(), 3);
        assert!(!cache.path().with_extension("json.tmp").exists());
        cache.save("깨짐").unwrap();
        assert!(cache.load().is_none());
        fs::remove_dir_all(&dir).unwrap();
    }
}
