//! 이 PC의 프로필 선택 저장 (기존 `config.json`의 `activePlayProfileId`·`profileSelectionRequired`·`profileSessionId`).
//!
//! 기능 계약
//! - 기기 전용 값이라 프로필 DB가 아니라 데이터 폴더의 `device-selection.json`에 둔다. 동기화하지 않는다.
//! - 저장은 바로 디스크에 확정한다(임시 파일에 쓰고 디스크에 내린 뒤 이름 바꾸기). 실패하면 `false`이고 메모리 값도 그대로다.
//! - 파일이 없거나 읽지 못하면 선택 대기 상태로 시작한다(새 게임 세션처럼 다시 고르게 한다).

use std::fs::{self, File};
use std::io::Write;
use std::path::PathBuf;

use serde_json::{Map, Value, json};

use super::service::{ProfileConfiguration, ProfileSelection, SelectionPatch};

pub const DEVICE_SELECTION_FILE: &str = "device-selection.json";

/// 이 PC의 기기 ID (`device-state.json`, 기존 앱과 같은 형식). 없으면 새로 만들어 저장한다(기존 `getPlayProfileDeviceId`).
/// 형식이 맞지 않으면 오류다(기기 순번이 섞이지 않게 새로 만들지 않는다).
pub fn device_id(dir: &std::path::Path) -> std::io::Result<String> {
    let path = dir.join("device-state.json");
    let valid = |id: &str| {
        (1..=200).contains(&id.len())
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))
    };
    if path.exists() {
        let value: Value = serde_json::from_str(&fs::read_to_string(&path)?)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
        return match (
            value.get("version").and_then(Value::as_i64),
            value.get("deviceId").and_then(Value::as_str),
        ) {
            (Some(1), Some(id)) if valid(id) => Ok(id.to_string()),
            _ => Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "기기 식별 정보를 읽지 못했습니다.",
            )),
        };
    }
    let id = uuid::Uuid::new_v4().to_string();
    fs::create_dir_all(dir)?;
    let tmp = path.with_extension("json.tmp");
    {
        let mut f = File::create(&tmp)?;
        f.write_all(json!({"version": 1, "deviceId": id}).to_string().as_bytes())?;
        f.sync_all()?;
    }
    crate::atomic_rename::rename_with_retry(&tmp, &path)?;
    Ok(id)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Stored {
    selection: ProfileSelection,
    session_id: Option<String>,
}

fn read(path: &PathBuf) -> Stored {
    let value: Option<Map<String, Value>> = fs::read_to_string(path)
        .ok()
        .and_then(|t| serde_json::from_str(&t).ok());
    let Some(m) = value.filter(|m| m.get("version").and_then(Value::as_i64) == Some(1)) else {
        return Stored {
            selection: ProfileSelection {
                active_profile_id: None,
                selection_required: Some(true),
            },
            session_id: None,
        };
    };
    let text = |k: &str| m.get(k).and_then(Value::as_str).map(String::from);
    Stored {
        selection: ProfileSelection {
            active_profile_id: text("activePlayProfileId"),
            selection_required: m.get("profileSelectionRequired").and_then(Value::as_bool),
        },
        session_id: text("profileSessionId"),
    }
}

/// `device-selection.json` 저장 ([`ProfileConfiguration`]).
pub struct DeviceSelectionFile {
    path: PathBuf,
    stored: Stored,
    /// 선택이 바뀐 뒤 부른다 (체크리스트 캐시 다시 읽기 등)
    on_change: Box<dyn Fn()>,
}

impl DeviceSelectionFile {
    pub fn open(path: PathBuf, on_change: Box<dyn Fn()>) -> Self {
        let stored = read(&path);
        DeviceSelectionFile {
            path,
            stored,
            on_change,
        }
    }

    /// 마지막으로 저장한 플레이 세션 ID.
    pub fn session_id(&self) -> Option<&str> {
        self.stored.session_id.as_deref()
    }

    fn write(&self, stored: &Stored) -> std::io::Result<()> {
        let value = json!({
            "version": 1,
            "activePlayProfileId": stored.selection.active_profile_id,
            "profileSelectionRequired": stored.selection.selection_required,
            "profileSessionId": stored.session_id,
        });
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = self.path.with_extension("json.tmp");
        {
            let mut f = File::create(&tmp)?;
            f.write_all(value.to_string().as_bytes())?;
            f.sync_all()?;
        }
        fs::rename(&tmp, &self.path)
    }
}

impl ProfileConfiguration for DeviceSelectionFile {
    fn selection(&self) -> ProfileSelection {
        self.stored.selection.clone()
    }
    fn save_selection(&mut self, patch: &SelectionPatch) -> bool {
        let mut next = self.stored.clone();
        if let Some(s) = &patch.session_id {
            next.session_id = Some(s.clone());
        }
        if let Some(a) = &patch.active_profile_id {
            next.selection.active_profile_id = a.clone();
        }
        if let Some(r) = patch.selection_required {
            next.selection.selection_required = r;
        }
        if self.write(&next).is_err() {
            return false;
        }
        self.stored = next;
        (self.on_change)();
        true
    }
    fn flush_pending(&mut self) -> bool {
        true
    }
    fn refresh_from_persistence(&mut self) {
        self.stored = read(&self.path);
        (self.on_change)();
    }
    fn accept_persistent_commit(&mut self, selection: &ProfileSelection) {
        self.stored.selection = selection.clone();
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "tw-device-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn selection_survives_restart_and_starts_pending_without_file() {
        let dir = temp("sel");
        let path = dir.join(DEVICE_SELECTION_FILE);
        let changes = Rc::new(Cell::new(0));
        let c = changes.clone();
        let mut file =
            DeviceSelectionFile::open(path.clone(), Box::new(move || c.set(c.get() + 1)));
        assert_eq!(file.selection().selection_required, Some(true));
        assert!(file.save_selection(&SelectionPatch {
            session_id: Some("s1".into()),
            active_profile_id: Some(Some("p1".into())),
            selection_required: Some(Some(false)),
        }));
        assert_eq!(changes.get(), 1);
        let again = DeviceSelectionFile::open(path.clone(), Box::new(|| {}));
        assert_eq!(again.selection().active_profile_id.as_deref(), Some("p1"));
        assert_eq!(again.selection().selection_required, Some(false));
        assert_eq!(again.session_id(), Some("s1"));
        fs::write(&path, "깨짐").unwrap();
        let broken = DeviceSelectionFile::open(path, Box::new(|| {}));
        assert_eq!(broken.selection().selection_required, Some(true));
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn device_id_is_created_once_and_validated() {
        let dir = temp("dev");
        let id = device_id(&dir).unwrap();
        assert_eq!(device_id(&dir).unwrap(), id);
        fs::write(
            dir.join("device-state.json"),
            r#"{"version":1,"deviceId":"bad id!"}"#,
        )
        .unwrap();
        assert!(device_id(&dir).is_err());
        let _ = fs::remove_dir_all(dir);
    }
}
