//! 화면이 구독하는 게임·오버레이 상태.
//!
//! 플랫폼 이벤트를 직접 보는 곳은 `pump` 하나뿐이고, 화면은 이 Entity만 구독한다.
//! 상태가 바뀔 때 [`GameEvent`]를 그대로 내보낸다.

use gpui_kit::*;
use tw_core::game_mode::WindowMode;
use tw_core::{GameEvent, GameWindow, HotkeyAction, ZOrderState};

#[derive(Default)]
pub struct GameModel {
    pub game: Option<GameWindow>,
    pub click_through: bool,
    pub zorder: Option<ZOrderState>,
    /// 다른 앱이 이미 쓰고 있어 등록하지 못한 단축키
    pub unavailable_hotkeys: Vec<HotkeyAction>,
    /// hook으로 받은 게임 창 변경 횟수 (진단용)
    pub moves: u64,
    /// 확정된 게임 화면 모드 (창모드·창모드 전체화면)
    pub mode: WindowMode,
    /// 화면 모드가 바뀌는 중 (보조 창을 옮기거나 자리를 저장하지 않는다)
    pub mode_transitioning: bool,
}

impl EventEmitter<GameEvent> for GameModel {}

/// 앱 전체에서 같은 `GameModel`을 찾기 위한 전역 핸들.
pub struct GameModelHandle(pub Entity<GameModel>);

impl Global for GameModelHandle {}

impl GameModel {
    pub fn init(cx: &mut App) -> Entity<GameModel> {
        let model = cx.new(|_| GameModel {
            click_through: true,
            ..Default::default()
        });
        cx.set_global(GameModelHandle(model.clone()));
        model
    }

    pub fn global(cx: &App) -> Entity<GameModel> {
        cx.global::<GameModelHandle>().0.clone()
    }
}
