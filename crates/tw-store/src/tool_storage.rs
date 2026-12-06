//! 기능 계약 — 도구 저장소 (`tool-storage.json`)
//!
//! - 기존 앱 도구 화면이 `localStorage`에 두던 값(진화 계산기 단가·이력·입력값, 계수·논문 코어 계산기 입력값 등)을
//!   같은 키·문자열 값으로 둔다. 파일 모양은 기존 `renderer-storage.json`과 같다(`schemaVersion` 1, `values`).
//! - 처음 열 때 파일이 없으면, 가져온 기존 값(`imported/twOverlay/renderer-storage.json`)을 시작값으로 쓴다.
//!   한 번 만든 뒤에는 가져온 값을 다시 읽지 않는다. 새로 가져오기를 적용하면 이 파일을 지워 다시 고르게 한다.
//! - 여러 값을 한 번에 바꿀 수 있다(진화 이력 수정 취소처럼 묶어서 되돌리는 경우). 저장하지 못하면 아무것도 바꾸지 않는다.
//! - 쓰기는 원자적이다. 읽기는 실패하지 않는다. 깨진 파일은 `tool-storage.json.corrupt-<시각>`으로 옮기고 빈 값으로 시작한다.
//!   문자열이 아닌 값은 읽을 때 버린다.
//! - 회귀: 이 파일의 테스트.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::json_file::{keep_corrupt, read_object, write_atomic};

pub const FILE: &str = "tool-storage.json";
/// 가져온 기존 도구 화면 값 (TWeak 데이터 폴더 기준)
pub const IMPORTED: &str = "imported/twOverlay/renderer-storage.json";

/// 어디서 시작했는가.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StorageSource {
    Saved,
    Imported,
    Empty,
    Recovered { kept_as: Option<String> },
}

pub struct ToolStorage {
    path: PathBuf,
    values: Map<String, Value>,
    pub source: StorageSource,
}

fn strings(values: Option<&Value>) -> Map<String, Value> {
    values
        .and_then(Value::as_object)
        .map(|m| {
            m.iter()
                .filter(|(_, v)| v.is_string())
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        })
        .unwrap_or_default()
}

impl ToolStorage {
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        match fs::read(&path) {
            Ok(bytes) => {
                let parsed = serde_json::from_slice::<Value>(&bytes).ok();
                let values = parsed
                    .as_ref()
                    .filter(|v| v.get("values").is_some_and(Value::is_object))
                    .map(|v| strings(v.get("values")));
                return match values {
                    Some(values) => Self {
                        path,
                        values,
                        source: StorageSource::Saved,
                    },
                    None => {
                        let kept_as = keep_corrupt(&path);
                        Self {
                            path,
                            values: Map::new(),
                            source: StorageSource::Recovered { kept_as },
                        }
                    }
                };
            }
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Self {
                    path,
                    values: Map::new(),
                    source: StorageSource::Recovered { kept_as: None },
                };
            }
            Err(_) => {}
        }
        let imported = read_object(&data_dir.join(IMPORTED));
        let storage = Self {
            path,
            values: strings(imported.as_ref().and_then(|m| m.get("values"))),
            source: if imported.is_some() {
                StorageSource::Imported
            } else {
                StorageSource::Empty
            },
        };
        if storage.source == StorageSource::Imported
            && let Err(e) = storage.write()
        {
            eprintln!("[도구] 도구 저장소를 처음 저장하지 못했습니다: {e}");
        }
        storage
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.values.get(key).and_then(Value::as_str)
    }

    pub fn keys(&self) -> Vec<String> {
        self.values.keys().cloned().collect()
    }

    /// 여러 값을 한 번에 바꾸고 저장한다 (`None`이면 지운다). 저장하지 못하면 바꾸지 않는다.
    pub fn apply(&mut self, changes: &[(String, Option<String>)]) -> Result<(), String> {
        let previous = self.values.clone();
        for (key, value) in changes {
            match value {
                Some(v) => {
                    self.values.insert(key.clone(), Value::String(v.clone()));
                }
                None => {
                    self.values.shift_remove(key);
                }
            }
        }
        if previous == self.values {
            return Ok(());
        }
        if let Err(e) = self.write() {
            self.values = previous;
            return Err(format!("도구 값을 저장하지 못했습니다: {e}"));
        }
        Ok(())
    }

    fn write(&self) -> std::io::Result<()> {
        write_atomic(
            &self.path,
            &json!({"schemaVersion": 1, "values": Value::Object(self.values.clone())}),
        )
    }
}

/// 새 가져오기를 적용할 때: 다음에 열면 가져온 값에서 다시 시작한다.
pub fn forget(data_dir: &Path) {
    let _ = fs::remove_file(data_dir.join(FILE));
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use super::*;

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
    fn temp(name: &str) -> Temp {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "tw-tool-storage-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }
    fn set(k: &str, v: Option<&str>) -> (String, Option<String>) {
        (k.into(), v.map(String::from))
    }

    #[test]
    fn seeds_from_imported_values_once() {
        let t = temp("seed");
        fs::create_dir_all(t.0.join("imported/twOverlay")).unwrap();
        fs::write(
            t.0.join(IMPORTED),
            json!({"schemaVersion": 1, "values": {"evo_price_돌": "12", "tc_qty": "3", "bad": 5}})
                .to_string(),
        )
        .unwrap();
        let mut s = ToolStorage::open(&t.0);
        assert_eq!(s.source, StorageSource::Imported);
        assert_eq!(s.get("evo_price_돌"), Some("12"));
        assert_eq!(s.get("bad"), None);
        assert!(t.0.join(FILE).is_file());
        s.apply(&[
            set("evo_price_돌", None),
            set("evo_elso_enabled", Some("true")),
        ])
        .unwrap();
        let s = ToolStorage::open(&t.0);
        assert_eq!(s.source, StorageSource::Saved);
        assert_eq!(s.keys(), vec!["tc_qty", "evo_elso_enabled"]);
        forget(&t.0);
        let s = ToolStorage::open(&t.0);
        assert_eq!(s.get("evo_price_돌"), Some("12"));
    }

    #[test]
    fn starts_empty_and_recovers_from_corruption() {
        let t = temp("corrupt");
        let mut s = ToolStorage::open(&t.0);
        assert_eq!(s.source, StorageSource::Empty);
        assert!(
            !t.0.join(FILE).exists(),
            "바꾸기 전에는 파일을 만들지 않는다"
        );
        s.apply(&[set("a", Some("1"))]).unwrap();
        fs::write(t.0.join(FILE), b"{ broken").unwrap();
        let s = ToolStorage::open(&t.0);
        let StorageSource::Recovered {
            kept_as: Some(kept),
        } = &s.source
        else {
            panic!("{:?}", s.source);
        };
        assert!(kept.starts_with("tool-storage.json.corrupt-"));
        assert!(s.keys().is_empty());
    }
}
