//! 기존 TW-Overlay 디자인 토큰(`.agents/DESIGN_TOKENS.md`)을 옮긴 색.
//!
//! 화면에서는 임의 색을 쓰지 않고 이 모듈의 값만 쓴다. 본 개발에서는 gpui-kit 테마 JSON으로 옮긴다.

use gpui_kit::component::theme::{Theme, ThemeMode};
use gpui_kit::*;

/// Panel Glass `rgba(15, 18, 30, 0.96)`
pub fn panel_glass() -> Rgba {
    rgba(0x0f121ef5)
}
/// HUD는 게임을 덜 가리도록 조금 더 투명하게 쓴다.
pub fn hud_glass() -> Rgba {
    rgba(0x0f121ed0)
}
/// Borders (Subtle) `rgba(255, 255, 255, 0.08)`
pub fn border_subtle() -> Rgba {
    rgba(0xffffff14)
}
pub fn text_primary() -> Rgba {
    rgb(0xffffff)
}
/// slate-300
pub fn text_secondary() -> Rgba {
    rgb(0xcbd5e1)
}
/// Brand purple-500
pub fn brand() -> Rgba {
    rgb(0xa855f7)
}
/// Success green-500
pub fn success() -> Rgba {
    rgb(0x22c55e)
}
/// Danger red-500
pub fn danger() -> Rgba {
    rgb(0xef4444)
}
/// 마정석 계산기 / 수익 orange
pub fn revenue() -> Rgba {
    rgb(0xf97316)
}

pub fn apply(cx: &mut App) {
    Theme::change(ThemeMode::Dark, None, cx);
}
