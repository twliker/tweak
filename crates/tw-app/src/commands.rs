//! 사용자 명령. 단축키·트레이·Dock 버튼은 모두 [`Command`]로 바뀌어 여기서 실행된다.

use gpui_kit::*;
use tw_core::HotkeyAction;

use crate::feature::FeatureId;
use crate::features;
use crate::game_model::GameModel;
use crate::window_registry::WindowRegistry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    ToggleClickThrough,
    ToggleFeature(FeatureId),
    OpenFeature(FeatureId),
    Quit,
}

impl From<HotkeyAction> for Command {
    fn from(action: HotkeyAction) -> Self {
        match action {
            HotkeyAction::ToggleClickThrough => Command::ToggleClickThrough,
            HotkeyAction::ToggleDock => Command::ToggleFeature(features::dock::ID),
        }
    }
}

/// 종료 요청 표시. 플랫폼 pump가 보고 z-order 해제·hook 해제 뒤 앱을 끝낸다.
pub struct QuitRequested;
impl Global for QuitRequested {}

pub fn run(command: Command, cx: &mut App) {
    let result = match command {
        Command::ToggleClickThrough => {
            toggle_click_through(cx);
            Ok(())
        }
        Command::ToggleFeature(id) => WindowRegistry::toggle(id, cx),
        Command::OpenFeature(id) => WindowRegistry::open(id, cx),
        Command::Quit => {
            cx.set_global(QuitRequested);
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("[command] {command:?} 실패: {e:#}");
    }
}

fn toggle_click_through(cx: &mut App) {
    let model = GameModel::global(cx);
    let enabled = !model.read(cx).click_through;
    for entry in cx.global::<WindowRegistry>().overlays() {
        if entry.follows_click_through {
            entry.window.set_click_through(enabled);
        }
    }
    model.update(cx, |m, cx| {
        m.click_through = enabled;
        cx.notify();
    });
}
