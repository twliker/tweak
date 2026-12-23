//! 기능 계약 — 기기 설정 (`device-config.json`)
//!
//! - 이 PC에만 두는 설정(런처 배치·전체 음소거·채팅 창 표시 조건·채팅 로그 폴더 등)을 기존 앱 `config.json`과 같은
//!   키·값 모양으로 둔다. 프로필 설정·공통 설정·숙제 값은 프로필 저장소에 있으므로 여기에 두지 않는다.
//! - 처음 열 때 파일이 없으면, 가져온 기존 설정(`imported/twOverlay/config.json`)에서 기기 설정만 골라 시작값으로 쓴다.
//!   이때 문을 닫는 TW DB 바로가기는 뺀다([`crate::launcher_settings::remove_tw_db`]).
//!   한 번 만든 뒤에는 가져온 설정을 다시 읽지 않는다. 새로 가져오기를 적용하면 이 파일을 지워 다시 고르게 한다.
//! - 쓰기는 원자적이다(임시 파일 → 디스크에 내림 → 바꾸기). 읽기는 실패하지 않는다.
//!   깨진 파일은 지우지 않고 `device-config.json.corrupt-<시각>`으로 옮긴 뒤 빈 값으로 시작한다.
//! - 회귀: 이 파일의 테스트.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::json_file::{keep_corrupt, read_object, write_atomic};
use crate::profiles::keys::{PROFILE_SETTING_KEYS, SHARED_SETTING_KEYS};

pub const FILE: &str = "device-config.json";
/// 가져온 기존 설정 (TWeak 데이터 폴더 기준)
pub const IMPORTED: &str = "imported/twOverlay/config.json";

/// 기기 설정으로 옮기지 않는 기존 키: 숙제 목록(프로필 저장소), 단축키(`settings.json`), 위치 기록(TWeak이 따로 둔다).
const NOT_DEVICE_KEYS: &[&str] = &[
    "contentsCheckerItems",
    "characterPresets",
    "selectedCharacterId",
    "pendingHomeworks",
    "lastContentsResetCheck",
    "contentsAutoAssignSingleCandidate",
    "activityPresets",
    "shortcuts",
    "positions",
    "windowedFullscreenPositions",
    "storedPositionKeys",
    "fixedWindowPositions",
];

/// 기기 설정에 두는 키인가.
pub fn is_device_key(k: &str) -> bool {
    !PROFILE_SETTING_KEYS.contains(&k)
        && !SHARED_SETTING_KEYS.contains(&k)
        && !NOT_DEVICE_KEYS.contains(&k)
}

/// 어디서 시작했는가 (설정 화면의 상태 문구).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConfigSource {
    /// 저장한 파일
    Saved,
    /// 가져온 기존 설정에서 처음 만들었다
    Imported,
    /// 새로 시작 (가져온 설정 없음)
    Empty,
    /// 파일이 깨져 옮겨 두고 새로 시작했다
    Recovered { kept_as: Option<String> },
}

pub struct DeviceConfig {
    path: PathBuf,
    values: Map<String, Value>,
    pub source: ConfigSource,
}

impl DeviceConfig {
    /// 데이터 폴더의 기기 설정을 연다. 없으면 가져온 기존 설정으로 만든다.
    pub fn open(data_dir: &Path) -> Self {
        let path = data_dir.join(FILE);
        match fs::read(&path) {
            Ok(bytes) => match serde_json::from_slice::<Value>(&bytes) {
                Ok(Value::Object(values)) => {
                    return Self {
                        path,
                        values,
                        source: ConfigSource::Saved,
                    };
                }
                _ => {
                    let kept_as = keep_corrupt(&path);
                    return Self {
                        path,
                        values: Map::new(),
                        source: ConfigSource::Recovered { kept_as },
                    };
                }
            },
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                return Self {
                    path,
                    values: Map::new(),
                    source: ConfigSource::Recovered { kept_as: None },
                };
            }
            Err(_) => {}
        }
        let imported = read_object(&data_dir.join(IMPORTED));
        let source = if imported.is_some() {
            ConfigSource::Imported
        } else {
            ConfigSource::Empty
        };
        let mut values: Map<String, Value> = imported
            .unwrap_or_default()
            .into_iter()
            .filter(|(k, _)| is_device_key(k))
            .collect();
        crate::launcher_settings::remove_tw_db(&mut values);
        let config = Self {
            path,
            values,
            source,
        };
        if config.source == ConfigSource::Imported
            && let Err(e) = config.write()
        {
            eprintln!("[설정] 기기 설정을 처음 저장하지 못했습니다: {e}");
        }
        config
    }

    pub fn values(&self) -> &Map<String, Value> {
        &self.values
    }

    pub fn get(&self, k: &str) -> Option<&Value> {
        self.values.get(k)
    }

    /// 값 하나를 바꾸고 저장한다 (`None`이면 지워 기본값으로 돌린다). 저장하지 못하면 바꾸지 않는다.
    pub fn set(&mut self, k: &str, value: Option<Value>) -> Result<(), String> {
        if !is_device_key(k) {
            return Err(format!("기기 설정이 아닌 값입니다: {k}"));
        }
        let previous = match value {
            Some(v) => self.values.insert(k.to_string(), v),
            None => self.values.shift_remove(k),
        };
        if let Err(e) = self.write() {
            match previous {
                Some(v) => {
                    self.values.insert(k.to_string(), v);
                }
                None => {
                    self.values.shift_remove(k);
                }
            }
            return Err(format!("설정을 저장하지 못했습니다: {e}"));
        }
        Ok(())
    }

    /// 값 여러 개를 바꾸고 한 번만 저장한다. 하나라도 안 되면 모두 그대로 둔다.
    pub fn set_all(&mut self, changes: Vec<(&str, Value)>) -> Result<(), String> {
        if let Some((k, _)) = changes.iter().find(|(k, _)| !is_device_key(k)) {
            return Err(format!("기기 설정이 아닌 값입니다: {k}"));
        }
        let before = self.values.clone();
        for (k, v) in changes {
            self.values.insert(k.to_string(), v);
        }
        self.write().map_err(|e| {
            self.values = before;
            format!("설정을 저장하지 못했습니다: {e}")
        })
    }

    fn write(&self) -> std::io::Result<()> {
        write_atomic(&self.path, &Value::Object(self.values.clone()))
    }
}

/// 새 가져오기를 적용할 때: 다음에 열면 가져온 설정에서 다시 고르게 한다.
pub fn forget(data_dir: &Path) {
    let _ = fs::remove_file(data_dir.join(FILE));
}

#[cfg(test)]
mod tests {
    use std::time::{SystemTime, UNIX_EPOCH};

    use serde_json::json;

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
            "tw-device-config-{name}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        Temp(dir)
    }

    #[test]
    fn seeds_device_keys_from_imported_config_once() {
        let t = temp("seed");
        fs::create_dir_all(t.0.join("imported/twOverlay")).unwrap();
        fs::write(
            t.0.join(IMPORTED),
            json!({"masterMute": true, "sidebarPosition": "left", "userServer": 7,
                "tradeKeywords": ["불꽃"], "contentsCheckerItems": [], "shortcuts": {}})
            .to_string(),
        )
        .unwrap();
        let mut c = DeviceConfig::open(&t.0);
        assert_eq!(c.source, ConfigSource::Imported);
        assert_eq!(
            Value::Object(c.values().clone()),
            json!({"masterMute": true, "sidebarPosition": "left"})
        );
        assert!(t.0.join(FILE).is_file());
        c.set("masterMute", Some(json!(false))).unwrap();
        c.set("sidebarPosition", None).unwrap();
        // 다시 열면 가져온 설정이 아니라 저장한 값을 읽는다.
        let c = DeviceConfig::open(&t.0);
        assert_eq!(c.source, ConfigSource::Saved);
        assert_eq!(
            Value::Object(c.values().clone()),
            json!({"masterMute": false})
        );
        // 새 가져오기를 적용하면 다시 고른다.
        forget(&t.0);
        let c = DeviceConfig::open(&t.0);
        assert_eq!(c.get("sidebarPosition"), Some(&json!("left")));
    }

    /// TW-Overlay 설정을 가져올 때 문을 닫는 TW DB 바로가기는 옮기지 않는다. 가져온 원본은 그대로 둔다.
    #[test]
    fn import_leaves_out_closed_tw_db() {
        let t = temp("twdb");
        fs::create_dir_all(t.0.join("imported/twOverlay")).unwrap();
        let mine = json!({"label": "내 사이트", "icon": "link", "url": "https://a.example", "external": true});
        let original = json!({"quickSlots": [
            {"label": "TW DB", "icon": "database", "url": "https://twhome-git.github.io/TWPage/", "external": true},
            mine,
        ]})
        .to_string();
        fs::write(t.0.join(IMPORTED), &original).unwrap();
        let c = DeviceConfig::open(&t.0);
        assert_eq!(c.get("quickSlots"), Some(&json!([mine])));
        let saved = read_object(&t.0.join(FILE)).unwrap();
        assert_eq!(saved["quickSlots"], json!([mine]));
        assert_eq!(fs::read_to_string(t.0.join(IMPORTED)).unwrap(), original);
    }

    #[test]
    fn set_all_saves_together_or_not_at_all() {
        let t = temp("set-all");
        let mut c = DeviceConfig::open(&t.0);
        c.set_all(vec![
            ("chatOverlayWidth", json!(500)),
            ("chatOverlayHeight", json!(320)),
        ])
        .unwrap();
        let mixed = vec![("chatOverlayWidth", json!(1)), ("xpAutoStart", json!(true))];
        assert!(c.set_all(mixed).is_err());
        let saved = DeviceConfig::open(&t.0);
        assert_eq!(saved.get("chatOverlayWidth"), Some(&json!(500)));
        assert_eq!(saved.get("chatOverlayHeight"), Some(&json!(320)));
        assert_eq!(c.values(), saved.values());
        // 저장하지 못하면 메모리의 값도 그대로 둔다.
        fs::remove_file(t.0.join(FILE)).unwrap();
        fs::create_dir_all(t.0.join(FILE).join("막음")).unwrap();
        assert!(c.set_all(vec![("chatOverlayWidth", json!(9))]).is_err());
        assert_eq!(c.get("chatOverlayWidth"), Some(&json!(500)));
    }

    #[test]
    fn rejects_profile_keys_and_recovers_from_corruption() {
        let t = temp("corrupt");
        let mut c = DeviceConfig::open(&t.0);
        assert_eq!(c.source, ConfigSource::Empty);
        assert!(
            !t.0.join(FILE).exists(),
            "가져온 설정이 없으면 바꿀 때 만든다"
        );
        assert!(c.set("xpAutoStart", Some(json!(true))).is_err());
        assert!(c.set("tradeKeywords", Some(json!([]))).is_err());
        c.set("chatLogPath", Some(json!("D:/log"))).unwrap();
        fs::write(t.0.join(FILE), b"{broken").unwrap();
        let c = DeviceConfig::open(&t.0);
        let ConfigSource::Recovered {
            kept_as: Some(kept),
        } = &c.source
        else {
            panic!("깨진 파일을 옮겨야 합니다: {:?}", c.source);
        };
        assert!(t.0.join(kept).is_file());
        assert!(c.values().is_empty());
    }
}
