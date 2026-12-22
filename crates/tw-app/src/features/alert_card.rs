//! 게임 화면 가운데 큰 알림 카드의 공통 모양 (기존 `game-overlay.html`의 `*-alert-overlay` 계열 CSS).
//!
//! - 카드: 160도 두 색 그라데이션, 테두리, 바깥 빛(glow)·아래 그림자. 크기 변화(`scale`)는 모든 치수에 곱한다
//!   (기존은 `transform: scale()`로 카드 전체를 키웠다 줄였다).
//! - 공통 글: 왕관 줄(`.alert-crown-label`), 아이콘 상자(`.alert-gem-wrap` 등), 고정폭 숫자 배지.
//! - 글자 그림자(`text-shadow`)는 GPUI에 없어 뺀다.

use crate::window_look::LetterSpacing as _;
use gpui_kit::*;

use super::abandoned_hud::rgba;

/// 숫자 배지 글꼴 (기존 'JetBrains Mono', monospace가 이 PC에서 바뀌어 보이는 글꼴)
pub const MONO: &str = "Consolas";

/// 카드 바탕 (기존 각 `*-alert-overlay` 규칙의 값).
#[derive(Clone, Copy)]
pub struct Shell {
    /// 그라데이션 시작·끝 색과 불투명도
    pub from: (u32, f32),
    pub to: (u32, f32),
    /// 테두리 색·불투명도·두께
    pub border: (u32, f32),
    pub border_width: f32,
    pub radius: f32,
    /// 위·좌우·아래 여백
    pub padding: (f32, f32, f32),
    /// 줄 사이
    pub gap: f32,
}

fn shadow(color: Rgba, y: f32, blur: f32, inset: bool) -> BoxShadow {
    BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(if inset { 1. } else { 0. }),
        inset,
    }
}

/// 빛 번짐 그림자 (`0 0 blur color`)
pub fn glow(color: u32, alpha: f32, blur: f32) -> BoxShadow {
    shadow(rgba(color, alpha), 0., blur, false)
}

/// 아래로 떨어지는 검은 그림자 (`0 y blur rgba(0,0,0,a)`)
pub fn drop(y: f32, blur: f32, alpha: f32) -> BoxShadow {
    shadow(rgba(0x000000, alpha), y, blur, false)
}

/// 안쪽 1px 테 (`0 0 0 1px color inset`)
pub fn inner_ring(color: u32, alpha: f32) -> BoxShadow {
    shadow(rgba(color, alpha), 0., 0., true)
}

/// 카드 바탕. `scale`은 나타날 때의 크기 변화다.
pub fn shell(id: &'static str, s: Shell, scale: f32, shadows: Vec<BoxShadow>) -> Stateful<Div> {
    let (top, x, bottom) = s.padding;
    div()
        .id(id)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(s.gap * scale))
        .pt(px(top * scale))
        .pb(px(bottom * scale))
        .px(px(x * scale))
        .rounded(px(s.radius * scale))
        .bg(linear_gradient(
            160.,
            linear_color_stop(rgba(s.from.0, s.from.1), 0.),
            linear_color_stop(rgba(s.to.0, s.to.1), 1.),
        ))
        .border(px(s.border_width))
        .border_color(rgba(s.border.0, s.border.1))
        .shadow(shadows)
        .whitespace_nowrap()
}

/// 글 한 줄 (줄 높이는 기존 Tailwind 기본 1.5)
pub fn line(size: f32, weight: FontWeight, color: Rgba, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(size))
        .line_height(relative(1.5))
        .font_weight(weight)
        .text_color(color)
        .child(text.into())
}

/// `✦ … ✦` 왕관 줄 (기존 `.alert-crown-label`: 10px·800, 호박색 65%)
pub fn crown(text: &'static str, scale: f32) -> Div {
    line(
        10. * scale,
        FontWeight::EXTRA_BOLD,
        rgba(0xfbbf24, 0.65),
        text,
    )
    .letter_spacing(0.4)
}

/// 아이콘을 담은 둥근 상자 (기존 `.alert-gem-wrap`·`.pitta-bird-wrap`·`.quest-icon-wrap`).
pub fn icon_box(
    name: &str,
    icon_size: f32,
    color: u32,
    radius: f32,
    margin_bottom: f32,
    scale: f32,
) -> Div {
    div()
        .size(px(60. * scale))
        .mb(px(margin_bottom * scale))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius * scale))
        .bg(rgba(color, 0.1))
        .border(px(1.5))
        .border_color(rgba(color, 0.35))
        .child(icon(name, icon_size * scale, color))
}

/// Lucide 아이콘
pub fn icon(name: &str, size: f32, color: u32) -> Svg {
    svg()
        .path(crate::icons::icon_path(name))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

/// 고정폭 숫자 배지 (기존 `.alert-count-badge`·`.pitta-badge`: 13px·900, 14% 바탕, 32% 테두리)
pub fn mono_badge(color: u32, text: impl Into<SharedString>, scale: f32) -> Div {
    div()
        .mt(px(4. * scale))
        .px(px(18. * scale))
        .py(px(3. * scale))
        .rounded(px(20. * scale))
        .bg(rgba(color, 0.14))
        .border_1()
        .border_color(rgba(color, 0.32))
        .font_family(MONO)
        .child(line(13. * scale, FontWeight::BLACK, rgb(color), text).letter_spacing(3. / 13.))
}
