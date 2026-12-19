//! 기능 계약 — 설정 파일 저장 (`settings.json`)
//!
//! - 쓰기는 원자적이다: 같은 폴더의 임시 파일에 쓰고 디스크에 내린(fsync) 뒤 원본 자리로 바꾼다.
//!   쓰는 도중 앱이 꺼지거나 PC가 꺼져도 원본은 이전 내용 그대로 남는다(기존 `atomicRename.ts`와 같은 목적).
//! - 바꾸기 직전 원본을 `settings.json.bak`으로 복사해 둔다(한 단계 이전 버전).
//! - 읽기는 실패하지 않는다. 원본이 깨졌으면 `.bak`에서 복구하고, 둘 다 깨졌으면 기본값으로 시작한다.
//!   어느 경우든 깨진 원본은 지우지 않고 `settings.json.corrupt-<시각>`으로 옮겨 보관한다.
//! - 모르는 항목(새 버전이 쓴 키, 모르는 단축키 동작)은 버리고 읽는다. 단축키 표에 빠진 동작은
//!   기본값으로 채운다. 위치·단축키 값이 잘못된 항목은 그 항목만 버린다.
//! - 회귀: 이 파일의 테스트.

pub mod abbreviations;
pub mod atomic_rename;
pub mod buff_book;
pub mod chat_fonts;
pub mod chat_look;
pub mod chat_settings;
pub mod chatlog;
pub mod checklist;
pub mod checklist_mutation;
pub mod coefficient_storage;
pub mod device_config;
pub mod diary;
pub mod equipment_dic;
pub mod eta_ranking;
pub mod evolution_storage;
mod js;
mod json_file;
pub mod launcher_settings;
pub mod qte_storage;

/// 기존 앱 `JSON.stringify`와 같은 표기 (테스트·진단용).
#[doc(hidden)]
pub fn js_stringify(v: &serde_json::Value) -> String {
    js::stringify(v)
}
pub mod history_sync;
pub mod hud;
pub mod hunting_exp_settings;
pub mod live_chat;
pub mod logfiles;
pub mod profile_overview;
pub mod profile_recording;
pub mod profiles;
pub mod recording;
pub mod stopwatch;
pub mod today_summary;
pub mod tool_storage;

use std::collections::BTreeMap;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use tw_core::{
    GameCorner, HotkeyAction, KeyChord, LoadSource, LoadedSettings, RelativePosition, SaveError,
    Settings, SettingsRepository, default_bindings,
};

const FORMAT_VERSION: u32 = 1;

/// JSON 파일 하나에 설정을 저장하는 [`SettingsRepository`] 구현.
pub struct JsonSettingsFile {
    path: PathBuf,
}

impl JsonSettingsFile {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    fn backup_path(&self) -> PathBuf {
        with_suffix(&self.path, ".bak")
    }

    fn temp_path(&self) -> PathBuf {
        with_suffix(&self.path, ".tmp")
    }

    /// 깨진 파일을 지우지 않고 옆으로 옮긴다. 옮긴 이름을 돌려준다.
    fn keep_corrupt(&self) -> Option<String> {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let kept = with_suffix(&self.path, &format!(".corrupt-{stamp}"));
        fs::rename(&self.path, &kept).ok()?;
        kept.file_name().map(|n| n.to_string_lossy().into_owned())
    }
}

fn with_suffix(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}

enum ReadResult {
    Missing,
    Corrupt,
    Ok(Settings),
}

fn read(path: &Path) -> ReadResult {
    match fs::read(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => ReadResult::Missing,
        Err(_) => ReadResult::Corrupt,
        // 최상위가 객체가 아니면 깨진 파일이다. 객체면 항목마다 따로 읽어 잘못된 항목만 버린다.
        Ok(bytes) => match serde_json::from_slice::<serde_json::Value>(&bytes) {
            Ok(serde_json::Value::Object(map)) => {
                ReadResult::Ok(SettingsFile::lenient(&map).into_settings())
            }
            _ => ReadResult::Corrupt,
        },
    }
}

impl SettingsRepository for JsonSettingsFile {
    fn load(&self) -> LoadedSettings {
        let loaded = |settings, source| LoadedSettings { settings, source };
        match read(&self.path) {
            ReadResult::Ok(s) => loaded(s, LoadSource::Primary),
            ReadResult::Missing => match read(&self.backup_path()) {
                // 원본만 없어진 경우(바꾸기 도중 꺼짐 등)는 백업으로 이어서 쓴다.
                ReadResult::Ok(s) => loaded(s, LoadSource::Backup { kept_as: None }),
                _ => loaded(Settings::default(), LoadSource::Defaults),
            },
            ReadResult::Corrupt => {
                let kept_as = self.keep_corrupt();
                match read(&self.backup_path()) {
                    ReadResult::Ok(s) => loaded(s, LoadSource::Backup { kept_as }),
                    _ => loaded(
                        Settings::default(),
                        LoadSource::DefaultsAfterCorruption { kept_as },
                    ),
                }
            }
        }
    }

    fn save(&self, settings: &Settings) -> Result<(), SaveError> {
        let err = |what: &str, e: std::io::Error| SaveError(format!("{what}: {e}"));
        if let Some(dir) = self.path.parent() {
            fs::create_dir_all(dir).map_err(|e| err("폴더를 만들지 못함", e))?;
        }
        let json = serde_json::to_vec_pretty(&SettingsFile::from_settings(settings))
            .map_err(|e| SaveError(e.to_string()))?;

        let temp = self.temp_path();
        {
            let mut file =
                fs::File::create(&temp).map_err(|e| err("임시 파일을 만들지 못함", e))?;
            file.write_all(&json)
                .map_err(|e| err("임시 파일에 쓰지 못함", e))?;
            file.sync_all()
                .map_err(|e| err("디스크에 내리지 못함", e))?;
        }
        // 정상으로 읽히는 원본만 백업으로 남긴다. 깨진 원본으로 좋은 백업을 덮지 않기 위해서다.
        if matches!(read(&self.path), ReadResult::Ok(_)) {
            let _ = fs::copy(&self.path, self.backup_path());
        }
        // Windows에서 std::fs::rename은 MOVEFILE_REPLACE_EXISTING으로 원본을 바꾼다.
        atomic_rename::rename_with_retry(&temp, &self.path)
            .map_err(|e| err("원본을 바꾸지 못함", e))?;
        Ok(())
    }
}

// ---- 파일 형식 (v1). 필드 이름은 한 번 정하면 바꾸지 않는다. ----

#[derive(Serialize, Deserialize, Default)]
struct SettingsFile {
    #[serde(default)]
    version: u32,
    #[serde(default)]
    positions: BTreeMap<String, PositionDto>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    fullscreen_positions: BTreeMap<String, PositionDto>,
    #[serde(default)]
    hotkeys: BTreeMap<String, String>,
}

#[derive(Serialize, Deserialize)]
struct PositionDto {
    corner: String,
    x: i32,
    y: i32,
}

impl SettingsFile {
    /// 항목마다 따로 읽는다. 형식이 틀린 위치·단축키·버전은 그 항목만 버리고 나머지는 살린다
    /// (기존 `mergeAndValidateConfig`가 잘못된 항목만 떼어 내고 나머지 설정을 불러오는 것과 같다).
    fn lenient(map: &serde_json::Map<String, serde_json::Value>) -> Self {
        let positions = |key: &str| -> BTreeMap<String, PositionDto> {
            map.get(key)
                .and_then(serde_json::Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(id, v)| {
                            serde_json::from_value::<PositionDto>(v.clone())
                                .ok()
                                .map(|p| (id.clone(), p))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        Self {
            version: map
                .get("version")
                .and_then(serde_json::Value::as_u64)
                .and_then(|v| u32::try_from(v).ok())
                .unwrap_or_default(),
            positions: positions("positions"),
            fullscreen_positions: positions("fullscreen_positions"),
            hotkeys: map
                .get("hotkeys")
                .and_then(serde_json::Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| v.as_str().map(|t| (k.clone(), t.to_string())))
                        .collect()
                })
                .unwrap_or_default(),
        }
    }

    fn from_settings(s: &Settings) -> Self {
        Self {
            version: FORMAT_VERSION,
            positions: to_dtos(&s.positions),
            fullscreen_positions: to_dtos(&s.fullscreen_positions),
            // 단축키가 없는 동작은 빈 값으로 남겨 해제한 것을 기억한다.
            hotkeys: HotkeyAction::ALL
                .iter()
                .map(|a| {
                    let chord = s.hotkeys.iter().find(|(x, _)| x == a);
                    (
                        a.key().to_string(),
                        chord.map(|(_, c)| c.to_string()).unwrap_or_default(),
                    )
                })
                .collect(),
        }
    }

    fn into_settings(self) -> Settings {
        let positions = from_dtos(self.positions);
        let fullscreen_positions = from_dtos(self.fullscreen_positions);

        // 저장된 조합 중 유효하고 서로 겹치지 않는 것만 쓰고, 빠진 동작은 기본값으로 채운다.
        // 빈 값은 사용자가 해제한 것이므로 그대로 둔다.
        let mut hotkeys: Vec<(HotkeyAction, KeyChord)> = Vec::new();
        for action in HotkeyAction::ALL {
            let unused = |c: &KeyChord| hotkeys.iter().all(|(_, used)| used != c);
            let text = self.hotkeys.get(action.key());
            if text.is_some_and(|t| t.trim().is_empty()) {
                continue;
            }
            let saved = text.and_then(|text| KeyChord::parse(text)).filter(unused);
            let chord = saved.or_else(|| {
                default_bindings()
                    .into_iter()
                    .find(|(a, _)| *a == action)
                    .map(|(_, c)| c)
                    .filter(unused)
            });
            if let Some(chord) = chord {
                hotkeys.push((action, chord));
            }
        }
        Settings {
            positions,
            fullscreen_positions,
            hotkeys,
        }
    }
}

fn to_dtos(positions: &BTreeMap<String, RelativePosition>) -> BTreeMap<String, PositionDto> {
    positions
        .iter()
        .map(|(id, p)| {
            let corner = match p.corner {
                GameCorner::TopLeft => "top_left",
                GameCorner::TopRight => "top_right",
                GameCorner::BottomLeft => "bottom_left",
                GameCorner::BottomRight => "bottom_right",
            };
            let dto = PositionDto {
                corner: corner.into(),
                x: p.offset_x,
                y: p.offset_y,
            };
            (id.clone(), dto)
        })
        .collect()
}

fn from_dtos(positions: BTreeMap<String, PositionDto>) -> BTreeMap<String, RelativePosition> {
    positions
        .into_iter()
        .filter_map(|(id, p)| {
            let corner = match p.corner.as_str() {
                "top_left" => GameCorner::TopLeft,
                "top_right" => GameCorner::TopRight,
                "bottom_left" => GameCorner::BottomLeft,
                "bottom_right" => GameCorner::BottomRight,
                _ => return None,
            };
            Some((id, RelativePosition::new(corner, p.x, p.y)))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 테스트마다 비어 있는 임시 폴더.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let dir = std::env::temp_dir().join(format!(
                "tw-store-test-{name}-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }
        fn file(&self) -> PathBuf {
            self.0.join("settings.json")
        }
        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = fs::read_dir(&self.0)
                .unwrap()
                .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
                .collect();
            names.sort();
            names
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample() -> Settings {
        let mut s = Settings::default();
        s.positions.insert(
            "status-hud".into(),
            RelativePosition::new(GameCorner::TopRight, -324, 48),
        );
        let alt_d = KeyChord::parse("Alt+D").unwrap();
        s.hotkeys = tw_core::rebind(&s.hotkeys, HotkeyAction::ToggleDock, alt_d).unwrap();
        s
    }

    #[test]
    fn unbound_hotkeys_stay_unbound() {
        let dir = TempDir::new("unbound");
        let store = JsonSettingsFile::new(dir.file());
        let mut s = Settings::default();
        s.hotkeys = tw_core::unbind(&s.hotkeys, HotkeyAction::ToggleDock);
        store.save(&s).unwrap();
        let text = fs::read_to_string(dir.file()).unwrap();
        assert!(text.contains("\"toggle_dock\": \"\""), "{text}");
        assert!(text.contains("\"toggle_all_windows\": \"\""), "{text}");
        assert_eq!(store.load().settings, s);
        // 예전 파일(새 동작이 없음)은 기본값으로 채운다.
        fs::write(
            dir.file(),
            br#"{ "hotkeys": { "toggle_dock": "Ctrl+Shift+D" } }"#,
        )
        .unwrap();
        assert_eq!(store.load().settings.hotkeys, tw_core::default_bindings());
    }

    #[test]
    fn first_run_uses_defaults() {
        let dir = TempDir::new("first");
        let loaded = JsonSettingsFile::new(dir.file()).load();
        assert_eq!(loaded.source, LoadSource::Defaults);
        assert_eq!(loaded.settings, Settings::default());
    }

    #[test]
    fn save_then_load_round_trip_and_keeps_backup() {
        let dir = TempDir::new("roundtrip");
        let store = JsonSettingsFile::new(dir.file());
        store.save(&Settings::default()).unwrap();
        store.save(&sample()).unwrap();
        let loaded = store.load();
        assert_eq!(loaded.source, LoadSource::Primary);
        assert_eq!(loaded.settings, sample());
        // 이전 버전이 백업으로 남고, 임시 파일은 남지 않는다.
        assert_eq!(dir.names(), vec!["settings.json", "settings.json.bak"]);
        let backup = JsonSettingsFile::new(dir.0.join("settings.json.bak")).load();
        assert_eq!(backup.settings, Settings::default());
    }

    #[test]
    fn missing_primary_continues_from_backup() {
        let dir = TempDir::new("missing");
        let store = JsonSettingsFile::new(dir.file());
        store.save(&sample()).unwrap();
        store.save(&sample()).unwrap();
        fs::remove_file(dir.file()).unwrap();
        let loaded = store.load();
        assert_eq!(loaded.settings, sample());
        assert_eq!(loaded.source, LoadSource::Backup { kept_as: None });
    }

    /// 한 항목만 형식이 틀리면 그 항목만 버리고 나머지 위치·단축키는 그대로 읽는다 (백업·기본값으로 가지 않는다).
    #[test]
    fn one_bad_field_keeps_the_rest() {
        let dir = TempDir::new("bad-field");
        fs::write(
            dir.file(),
            r#"{"version":"x","positions":{"a":{"corner":"top_left","x":1,"y":2},"b":{"corner":"top_left","x":"?","y":2},"c":[1]},
               "fullscreen_positions":7,"hotkeys":{"toggle_click_through":5}}"#,
        )
        .unwrap();
        let loaded = JsonSettingsFile::new(dir.file()).load();
        assert!(matches!(loaded.source, LoadSource::Primary));
        assert_eq!(loaded.settings.positions.len(), 1);
        assert_eq!(
            loaded.settings.positions.get("a"),
            Some(&RelativePosition::new(GameCorner::TopLeft, 1, 2))
        );
        assert!(loaded.settings.fullscreen_positions.is_empty());
        // 잘못된 단축키 값은 기본값으로 채운다.
        assert_eq!(loaded.settings.hotkeys, Settings::default().hotkeys);
        // 최상위가 객체가 아니면 깨진 파일로 본다.
        fs::write(dir.file(), "[1,2]").unwrap();
        assert!(matches!(
            JsonSettingsFile::new(dir.file()).load().source,
            LoadSource::DefaultsAfterCorruption { .. }
        ));
    }

    #[test]
    fn corrupt_primary_recovers_from_backup_and_keeps_corrupt_copy() {
        let dir = TempDir::new("corrupt");
        let store = JsonSettingsFile::new(dir.file());
        store.save(&sample()).unwrap();
        store.save(&sample()).unwrap(); // 백업 생성
        fs::write(dir.file(), b"{ not json").unwrap();

        let loaded = store.load();
        assert_eq!(loaded.settings, sample());
        let LoadSource::Backup {
            kept_as: Some(kept),
        } = loaded.source
        else {
            panic!("백업에서 복구해야 함: {:?}", loaded.source);
        };
        assert!(kept.starts_with("settings.json.corrupt-"));
        assert_eq!(fs::read(dir.0.join(kept)).unwrap(), b"{ not json");
    }

    #[test]
    fn both_corrupt_starts_with_defaults() {
        let dir = TempDir::new("bothcorrupt");
        fs::write(dir.file(), b"garbage").unwrap();
        fs::write(dir.0.join("settings.json.bak"), b"garbage").unwrap();
        let loaded = JsonSettingsFile::new(dir.file()).load();
        assert_eq!(loaded.settings, Settings::default());
        assert!(matches!(
            loaded.source,
            LoadSource::DefaultsAfterCorruption { kept_as: Some(_) }
        ));
    }

    #[test]
    fn saving_over_corrupt_primary_does_not_overwrite_good_backup() {
        let dir = TempDir::new("nobadbackup");
        let store = JsonSettingsFile::new(dir.file());
        store.save(&sample()).unwrap();
        store.save(&sample()).unwrap();
        fs::write(dir.file(), b"garbage").unwrap();
        store.save(&Settings::default()).unwrap();
        let backup = JsonSettingsFile::new(dir.0.join("settings.json.bak")).load();
        assert_eq!(backup.settings, sample());
    }

    #[test]
    fn unknown_and_invalid_entries_are_dropped() {
        let dir = TempDir::new("unknown");
        fs::write(
            dir.file(),
            br#"{
                "version": 9,
                "future_field": true,
                "positions": {
                    "status-hud": { "corner": "top_right", "x": -300, "y": 40 },
                    "bad": { "corner": "middle", "x": 0, "y": 0 }
                },
                "hotkeys": {
                    "toggle_click_through": "Shift+T",
                    "toggle_dock": "Ctrl+Shift+D",
                    "future_action": "Ctrl+Shift+F"
                }
            }"#,
        )
        .unwrap();
        let s = JsonSettingsFile::new(dir.file()).load().settings;
        assert_eq!(s.positions.len(), 1);
        // 잘못된 조합(Shift+T)은 기본값으로 채운다.
        assert_eq!(s.hotkeys, default_bindings());
    }

    #[test]
    fn duplicate_saved_chords_keep_the_first() {
        let dir = TempDir::new("dup");
        fs::write(
            dir.file(),
            br#"{ "hotkeys": { "toggle_click_through": "Ctrl+Shift+D", "toggle_dock": "Ctrl+Shift+D" } }"#,
        )
        .unwrap();
        let s = JsonSettingsFile::new(dir.file()).load().settings;
        let chords: Vec<_> = s.hotkeys.iter().map(|(_, c)| c.to_string()).collect();
        // 두 번째 동작은 저장값과 기본값이 모두 겹치므로 등록하지 않는다. 저장하지 않은 동작은 기본값이다.
        assert_eq!(
            chords,
            vec![
                "Ctrl+Shift+D",
                "Ctrl+Shift+Z",
                "Ctrl+Shift+X",
                "Ctrl+Shift+B",
                "Ctrl+Shift+E",
                "Ctrl+Shift+A",
                "Ctrl+Shift+Y",
                "Ctrl+Shift+H",
                "Ctrl+Shift+S",
                "Ctrl+Shift+C"
            ]
        );
    }
}
