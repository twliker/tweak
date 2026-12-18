//! 기존 `style.css`의 공용 설계 규칙(`DESIGN_TOKENS.md`, `.ui-*`)을 옮긴 조각.
//!
//! TW-Overlay에 나중에 더해진 화면(프로필 동기화, 닉네임 메모, 공유 등)은 모두 이 규칙을 썼다.
//! TWeak에서 새로 만든 화면도 이 조각으로 그려 기존 창과 같은 모양을 낸다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::icon;
use crate::theme::{alpha, tw};

/// `--ui-secondary`
pub const SECONDARY: u32 = tw::SLATE_300;
/// `--ui-muted`
pub const MUTED: u32 = tw::SLATE_400;
/// `--ui-brand`
pub const BRAND: u32 = tw::PURPLE_500;
/// `--ui-primary`
pub const PRIMARY: u32 = tw::PURPLE_600;

/// `--ui-input` 바탕 (검정 .4)
pub fn input_bg() -> Rgba {
    alpha(tw::BLACK, 0.4)
}

/// `.ui-card`: 안쪽 24, 둥글기 24, 흰 .08 테두리, 흰 .03 바탕, 세로 16 간격(`.ui-stack`)
pub fn card() -> Div {
    div()
        .p(px(24.))
        .rounded(px(24.))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .bg(alpha(tw::WHITE, 0.03))
        .text_color(rgb(SECONDARY))
        .flex()
        .flex_col()
        .gap(px(16.))
}

/// `.ui-inset`: 안쪽 16, 둥글기 12, 흰 .08 테두리, 검정 .4 바탕
pub fn inset() -> Div {
    div()
        .p(px(16.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .bg(input_bg())
        .text_color(rgb(SECONDARY))
        .flex()
        .flex_col()
        .gap(px(8.))
}

/// `.ui-card-header`: 제목과 단추를 양 끝에
pub fn card_header(title: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .child(title)
}

/// `.ui-heading`: 그림 18px(기능 색) + 14px 700 흰 글
pub fn heading(name: &str, accent: u32, text: impl Into<SharedString>) -> Div {
    div()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(10.))
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::WHITE))
        .child(icon(name, 18., accent).flex_none())
        .child(text.into())
}

/// `.ui-description`: 12px, 줄 간격 1.65, `--ui-secondary`
pub fn description(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(relative(1.65))
        .text_color(rgb(SECONDARY))
        .child(text.into())
}

/// `.ui-status`: 설명과 같고 색만 `--ui-muted`
pub fn status(text: impl Into<SharedString>) -> Div {
    description(text).text_color(rgb(MUTED))
}

/// `.ui-actions`: 줄바꿈되는 단추 줄, 사이 12
pub fn actions() -> Div {
    div().flex().flex_wrap().items_center().gap(px(12.))
}

/// `.ui-chip` (`aria-current="step"`이면 보라 테두리·흰 굵은 글)
pub fn chip(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    current: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(8.))
        .py(px(4.))
        .rounded(px(12.))
        .border_1()
        .bg(alpha(tw::WHITE, 0.03))
        .text_size(px(12.))
        .whitespace_nowrap()
        .map(|d| {
            if current {
                d.border_color(rgb(BRAND))
                    .text_color(rgb(tw::WHITE))
                    .font_weight(FontWeight::BOLD)
            } else {
                d.border_color(alpha(tw::WHITE, 0.08))
                    .text_color(rgb(SECONDARY))
            }
        })
        .child(text.into())
}

/// 단계 표시 (`#profile-sync-steps`의 `.ui-chip` 줄). `current`는 1부터, 지난 단계는 초록 체크.
pub fn steps(id: &str, labels: &[&str], current: usize) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(8.))
        .pt(px(4.))
        .children(labels.iter().enumerate().map(|(i, label)| {
            let n = i + 1;
            chip(
                SharedString::from(format!("{id}-{n}")),
                format!("{n}. {label}"),
                n == current,
            )
            .when(n < current, |d| {
                d.child(icon("check", 12., tw::EMERALD_400))
            })
            .test_support()
        }))
}

/// `.ui-empty`: 점선 테두리 안내
pub fn empty(text: impl Into<SharedString>) -> Div {
    div()
        .p(px(16.))
        .rounded(px(12.))
        .border_1()
        .border_dashed()
        .border_color(alpha(tw::WHITE, 0.12))
        .text_size(px(12.))
        .line_height(relative(1.65))
        .text_color(rgb(MUTED))
        .child(text.into())
}

/// 골라 쓰는 목록 칸 (`.nickname-note-list-item`): 12·16, 둥글기 12, 올리면 밝아짐.
/// 고른 칸은 보라 테두리와 옅은 보라 바탕.
pub fn list_item(id: impl Into<ElementId>, selected: bool) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .flex()
        .flex_col()
        .gap(px(4.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(12.))
        .border_1()
        .text_size(px(14.))
        .text_color(rgb(SECONDARY))
        .cursor_pointer()
        .map(|d| {
            if selected {
                d.border_color(alpha(BRAND, 0.6)).bg(alpha(BRAND, 0.08))
            } else {
                d.border_color(alpha(tw::WHITE, 0.08))
                    .bg(alpha(tw::WHITE, 0.03))
                    .hover(|s| {
                        s.bg(alpha(tw::WHITE, 0.08))
                            .border_color(alpha(tw::WHITE, 0.12))
                    })
            }
        })
}

/// `.nickname-note-list-item strong`: 흰 600
pub fn item_title(text: impl Into<SharedString>) -> Div {
    div()
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(tw::WHITE))
        .child(text.into())
}

/// `.nickname-note-list-item span`: 12px
pub fn item_detail(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(relative(1.5))
        .text_color(rgb(MUTED))
        .child(text.into())
}

fn button_base(id: impl Into<ElementId>, small: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .min_h(px(if small { 34. } else { 38. }))
        .px(px(if small { 10. } else { 14. }))
        .py(px(if small { 7. } else { 8. }))
        .rounded(px(12.))
        .border_1()
        .text_size(px(if small { 12. } else { 14. }))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
}

/// `.ui-button`(`small`이면 `.ui-button-small`). `enabled`가 아니면 .4로 흐리고 누를 수 없다.
pub fn button(
    id: impl Into<ElementId>,
    icon_name: Option<&str>,
    label: impl Into<SharedString>,
    small: bool,
    enabled: bool,
) -> Stateful<Div> {
    let size = 16.;
    button_base(id, small)
        .border_color(alpha(tw::WHITE, 0.12))
        .bg(alpha(tw::WHITE, 0.03))
        .text_color(rgb(SECONDARY))
        .children(icon_name.map(|n| icon(n, size, SECONDARY)))
        .child(label.into())
        .map(|d| {
            if enabled {
                d.hover(|s| s.bg(alpha(tw::WHITE, 0.08)).text_color(rgb(tw::WHITE)))
            } else {
                d.opacity(0.4).cursor_default()
            }
        })
}

/// `.ui-button.ui-button-primary`: 보라(#9333ea) 바탕·흰 글·보라 그림자, 올리면 #a855f7과 빛
pub fn primary_button(
    id: impl Into<ElementId>,
    icon_name: Option<&str>,
    label: impl Into<SharedString>,
    small: bool,
    enabled: bool,
) -> Stateful<Div> {
    button_base(id, small)
        .border_color(alpha(tw::WHITE, 0.))
        .bg(rgb(PRIMARY))
        .text_color(rgb(tw::WHITE))
        .shadow(vec![crate::theme::css_shadow(4., 12., 0., 0x581c87, 0.2)])
        .children(icon_name.map(|n| icon(n, 16., tw::WHITE)))
        .child(label.into())
        .map(|d| {
            if enabled {
                d.hover(|s| {
                    s.bg(rgb(BRAND))
                        .shadow(vec![crate::theme::css_shadow(0., 16., 0., BRAND, 0.2)])
                })
            } else {
                d.opacity(0.4).cursor_default()
            }
        })
}

/// 알림 상자: 성공(초록)·오류(빨강)·주의(호박) 색의 옅은 바탕과 테두리
pub fn notice(
    id: impl Into<ElementId>,
    text: impl Into<SharedString>,
    color: u32,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(14.))
        .py(px(10.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(color, 0.3))
        .bg(alpha(color, 0.08))
        .text_size(px(12.))
        .line_height(relative(1.65))
        .text_color(rgb(color))
        .child(text.into())
}
