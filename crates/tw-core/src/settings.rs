//! 앱 설정 모델과 저장소 포트.
//!
//! 파일 형식(JSON)·원자적 쓰기·백업은 `tw-store`가 맡는다. 여기서는 무엇을 저장하는지만 정한다.

use std::collections::BTreeMap;
use std::fmt;

use crate::hotkey::{HotkeyAction, KeyChord, default_bindings};
use crate::position::RelativePosition;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Settings {
    /// 기능 id → 사용자가 옮겨 둔 오버레이 위치 (창모드)
    pub positions: BTreeMap<String, RelativePosition>,
    /// 창모드 전체화면에서의 위치 (기존 `windowedFullscreenPositions`)
    pub fullscreen_positions: BTreeMap<String, RelativePosition>,
    /// 동작별 단축키 (순서 = 등록 순서)
    pub hotkeys: Vec<(HotkeyAction, KeyChord)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            positions: BTreeMap::new(),
            fullscreen_positions: BTreeMap::new(),
            hotkeys: default_bindings(),
        }
    }
}

impl Settings {
    /// 게임 화면 모드의 위치 목록
    pub fn positions_for(
        &self,
        mode: crate::game_mode::WindowMode,
    ) -> &BTreeMap<String, RelativePosition> {
        match mode {
            crate::game_mode::WindowMode::Windowed => &self.positions,
            crate::game_mode::WindowMode::Fullscreen => &self.fullscreen_positions,
        }
    }

    pub fn positions_for_mut(
        &mut self,
        mode: crate::game_mode::WindowMode,
    ) -> &mut BTreeMap<String, RelativePosition> {
        match mode {
            crate::game_mode::WindowMode::Windowed => &mut self.positions,
            crate::game_mode::WindowMode::Fullscreen => &mut self.fullscreen_positions,
        }
    }
}

/// 설정을 읽고 쓰는 포트.
pub trait SettingsRepository {
    /// 읽기는 실패하지 않는다. 파일이 없거나 깨졌으면 백업이나 기본값을 돌려주고, 그 사실을 알린다.
    fn load(&self) -> LoadedSettings;
    fn save(&self, settings: &Settings) -> Result<(), SaveError>;
}

/// 읽은 설정과 어디서 읽었는지.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LoadedSettings {
    pub settings: Settings,
    pub source: LoadSource,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoadSource {
    /// 정상 파일
    Primary,
    /// 처음 실행 (파일 없음)
    Defaults,
    /// 원본이 깨져서 백업에서 복구함. 깨진 원본은 `kept_as`로 보관함
    Backup { kept_as: Option<String> },
    /// 원본과 백업이 모두 깨져서 기본값으로 시작함
    DefaultsAfterCorruption { kept_as: Option<String> },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveError(pub String);

impl fmt::Display for SaveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "설정을 저장하지 못했습니다: {}", self.0)
    }
}

impl std::error::Error for SaveError {}
