//! 앱 설정 전역 상태. 설정을 바꾸는 곳은 [`AppSettings::update`] 하나뿐이고, 바꾸면 바로 저장한다.
//!
//! 저장 방식(파일·형식)은 모른다. `SettingsRepository` 포트만 쓴다.

use gpui_kit::*;
use tw_core::{LoadSource, Settings, SettingsRepository};

pub struct AppSettings {
    settings: Settings,
    repo: Box<dyn SettingsRepository>,
    /// 처음 읽을 때 백업 복구·기본값 사용 같은 알릴 일이 있었으면 그 문구
    load_notice: Option<String>,
    last_save_error: Option<String>,
    /// 설정 화면에서 단축키를 입력받는 중. 이 동안 전역 단축키를 잠시 해제한다
    /// (등록된 단축키는 창으로 키 입력이 오기 전에 가로채이기 때문).
    pub capturing_hotkey: bool,
}

impl Global for AppSettings {}

impl AppSettings {
    pub fn init(repo: Box<dyn SettingsRepository>, cx: &mut App) {
        let loaded = repo.load();
        let load_notice = match loaded.source {
            LoadSource::Primary | LoadSource::Defaults => None,
            LoadSource::Backup { kept_as } => Some(match kept_as {
                Some(name) => {
                    format!("설정 파일이 손상되어 백업에서 복구했습니다 (손상된 파일: {name})")
                }
                None => "설정 파일이 없어 백업에서 복구했습니다".into(),
            }),
            LoadSource::DefaultsAfterCorruption { kept_as } => Some(format!(
                "설정 파일과 백업이 모두 손상되어 기본값으로 시작했습니다{}",
                kept_as
                    .map(|n| format!(" (손상된 파일: {n})"))
                    .unwrap_or_default()
            )),
        };
        cx.set_global(AppSettings {
            settings: loaded.settings,
            repo,
            load_notice,
            last_save_error: None,
            capturing_hotkey: false,
        });
    }

    pub fn get(cx: &App) -> &Settings {
        &cx.global::<AppSettings>().settings
    }

    /// 지금 설정. 아직 열지 않았으면(화면 테스트) `None`.
    pub fn try_get(cx: &App) -> Option<&Settings> {
        cx.try_global::<AppSettings>().map(|s| &s.settings)
    }

    /// 지금 단축키. 설정을 아직 열지 않았으면(화면 테스트) 기본값.
    pub fn hotkeys(cx: &App) -> Vec<(tw_core::hotkey::HotkeyAction, tw_core::hotkey::KeyChord)> {
        cx.try_global::<AppSettings>()
            .map(|s| s.settings.hotkeys.clone())
            .unwrap_or_else(tw_core::hotkey::default_bindings)
    }

    /// 이 동작에 지금 정한 단축키 글 ("Ctrl+Shift+T"). 지웠으면 기본 단축키.
    pub fn chord_text(cx: &App, action: tw_core::hotkey::HotkeyAction) -> String {
        Self::hotkeys(cx)
            .into_iter()
            .chain(tw_core::hotkey::default_bindings())
            .find(|(a, _)| *a == action)
            .map_or_else(String::new, |(_, c)| c.to_string())
    }

    pub fn load_notice(cx: &App) -> Option<&str> {
        cx.global::<AppSettings>().load_notice.as_deref()
    }

    pub fn last_save_error(cx: &App) -> Option<&str> {
        cx.global::<AppSettings>().last_save_error.as_deref()
    }

    /// 설정을 바꾸고 저장한다. 저장에 실패해도 바뀐 값은 이번 실행 동안 유지한다.
    pub fn update(cx: &mut App, change: impl FnOnce(&mut Settings)) {
        cx.update_global::<AppSettings, _>(|state, _| {
            change(&mut state.settings);
            state.last_save_error = state
                .repo
                .save(&state.settings)
                .err()
                .map(|e| e.to_string());
            if let Some(e) = &state.last_save_error {
                eprintln!("[settings] {e}");
            }
        });
    }

    pub fn set_capturing_hotkey(cx: &mut App, capturing: bool) {
        cx.update_global::<AppSettings, _>(|state, _| state.capturing_hotkey = capturing);
    }
}

/// 테스트용 메모리 저장소. 저장한 마지막 값을 확인할 수 있다.
#[cfg(test)]
pub mod memory {
    use std::cell::{Cell, RefCell};
    use std::rc::Rc;

    use tw_core::{LoadSource, LoadedSettings, SaveError, Settings, SettingsRepository};

    #[derive(Clone, Default)]
    pub struct MemorySettings(
        pub Rc<RefCell<Option<Settings>>>,
        /// 저장에 실패하게 한다
        pub Rc<Cell<bool>>,
    );

    impl SettingsRepository for MemorySettings {
        fn load(&self) -> LoadedSettings {
            LoadedSettings {
                settings: self.0.borrow().clone().unwrap_or_default(),
                source: LoadSource::Defaults,
            }
        }
        fn save(&self, settings: &Settings) -> Result<(), SaveError> {
            if self.1.get() {
                return Err(SaveError("시험: 저장 실패".into()));
            }
            *self.0.borrow_mut() = Some(settings.clone());
            Ok(())
        }
    }
}
