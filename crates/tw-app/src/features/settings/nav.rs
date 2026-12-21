//! 환경 설정 왼쪽 메뉴: 제목, 빠른 검색, 묶음과 세부 쪽, "저장 및 적용"·"닫기".

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::SettingsView;
use super::pages::{GROUPS, Group};
use crate::theme::{alpha, tw};
use crate::widgets::{TipExt as _, icon};

type Cx<'a> = Context<'a, SettingsView>;

/// 창이 이 폭보다 좁으면 메뉴도 좁힌다 (기존 `@media (max-width: 880px)`).
pub const NARROW: f32 = 880.;

fn title() -> impl IntoElement {
    div()
        .id("window-header")
        .window_control_area(WindowControlArea::Drag)
        .flex_none()
        .h(px(80.))
        .px(px(24.))
        .flex()
        .items_center()
        .gap(px(12.))
        .child(super::view::icon_box("sliders-horizontal"))
        .child(
            div()
                .flex()
                .flex_col()
                .line_height(relative(1.2))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::WHITE))
                        .child("환경 설정"),
                )
                .child(crate::window_frame::sub_text("Settings")),
        )
}

/// 빠른 검색 칸과 결과 (기존 `settings-quick-search`).
fn search_box(view: &SettingsView, cx: &mut Cx) -> impl IntoElement + use<> {
    let query = view.search.read(cx).value().to_string();
    let results = super::search::search(&query);
    let open = !query.trim().is_empty();
    let empty = results.is_empty();
    let cursor = view.search_cursor;
    let list = div()
        .id("search-results")
        .track_scroll(&view.search_scroll)
        .occlude()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(6.))
        .max_h(px(320.))
        .overflow_y_scroll()
        .scrollbar_for(&view.search_scroll, Tone::PANEL)
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(tw::PURPLE_500, 0.4))
        .bg(alpha(0x141424, 0.98))
        .shadow_lg()
        .when(empty, |d| {
            d.child(
                div()
                    .id("search-empty")
                    .p(px(6.))
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_500))
                    .child("일치하는 설정 항목이 없습니다.")
                    .test_support(),
            )
        })
        .children(results.into_iter().enumerate().map(|(i, e)| {
            let target = e.target;
            div()
                .id(("search-result", i))
                .flex()
                .flex_col()
                .px(px(12.))
                .py(px(8.))
                .rounded(px(8.))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .bg(alpha(tw::WHITE, 0.02))
                // 기존 `.search-result-item.selected`
                .when(cursor == Some(i), |d| {
                    d.bg(alpha(tw::PURPLE_500, 0.15))
                        .border_color(alpha(tw::PURPLE_500, 0.4))
                })
                .cursor_pointer()
                .hover(|s| {
                    s.bg(alpha(tw::PURPLE_500, 0.15))
                        .border_color(alpha(tw::PURPLE_500, 0.4))
                })
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(e.title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::PURPLE_400))
                        .child(e.category),
                )
                .key_click()
                .on_click(
                    cx.listener(move |this, _, window, cx| this.go_search(target, window, cx)),
                )
                .test_support()
        }));
    div()
        // TWeak 추가: 검색 칸 둘레 빈 곳도 창을 끈다 (칸 자체는 `occlude`로 끌기에서 뺀다).
        .id("search-drag")
        .window_control_area(WindowControlArea::Drag)
        .flex_none()
        .relative()
        .px(px(16.))
        .pb(px(12.))
        .child(
            div()
                .id("settings-quick-search")
                .occlude()
                .tip("설정 검색 (Ctrl+F)")
                .flex()
                .items_center()
                .gap(px(8.))
                .pl(px(12.))
                .rounded(px(12.))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.1))
                .bg(alpha(tw::BLACK, 0.4))
                // 기존 `focus:border-purple-500/60`
                .map(|d| {
                    crate::widgets::FocusLook::border(alpha(tw::PURPLE_500, 0.6)).when_focused(
                        d,
                        &view.search,
                        cx,
                    )
                })
                .child(icon("search", 14., tw::SLATE_400))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .child(Input::new(&view.search).no_menu().appearance(false).px_0()),
                ),
        )
        .when(open, |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(16.))
                    .top_full()
                    .child(deferred(div().w(px(260.)).child(list)).with_priority(2)),
            )
        })
}

fn group_row(view: &SettingsView, group: &'static Group, cx: &mut Cx) -> impl IntoElement + use<> {
    let on = std::ptr::eq(view.place.0, group);
    let color = if on { tw::PURPLE_500 } else { tw::SLATE_400 };
    div()
        .id(SharedString::from(format!("group-{}", group.id)))
        .relative()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(20.))
        .py(px(9.))
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .cursor_pointer()
        .when(on, |d| {
            d.bg(alpha(tw::PURPLE_500, 0.1)).child(
                div()
                    .absolute()
                    .right_0()
                    .top_0()
                    .h_full()
                    .w(px(3.))
                    .bg(rgb(tw::PURPLE_500)),
            )
        })
        .when(!on, |d| {
            d.hover(|s| s.bg(alpha(tw::WHITE, 0.05)).text_color(rgb(tw::WHITE)))
        })
        .child(icon(group.icon, 24., color))
        .child(group.label)
        .when(group.id == "about" && crate::updater::badge(cx), |d| {
            d.child(
                div()
                    .id("update-badge")
                    .ml_auto()
                    .size(px(8.))
                    .rounded_full()
                    .bg(rgb(tw::RED_500))
                    .test_support(),
            )
        })
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| {
            this.select_page((group, &group.pages[0]), cx);
        }))
        .test_support()
}

fn page_rows(view: &SettingsView, group: &'static Group, cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .mt(px(6.))
        .mb(px(10.))
        .ml(px(25.))
        .mr(px(12.))
        .pl(px(8.))
        .border_l_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .children(group.pages.iter().map(|page| {
            let on = std::ptr::eq(view.place.1, page);
            div()
                .id(SharedString::from(format!("page-{}", page.id)))
                .flex_shrink_0()
                .min_h(px(32.))
                .flex()
                .items_center()
                .px(px(13.))
                .py(px(8.))
                .rounded(px(8.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .when(on, |d| {
                    d.bg(alpha(tw::PURPLE_500, 0.18)).text_color(rgb(tw::WHITE))
                })
                .when(!on, |d| {
                    d.text_color(rgb(tw::SLATE_400))
                        .hover(|s| s.bg(alpha(tw::WHITE, 0.05)).text_color(rgb(tw::WHITE)))
                })
                .child(page.label)
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.select_page((group, page), cx)))
                .test_support()
        }))
}

fn footer(cx: &mut Cx) -> impl IntoElement + use<> {
    div()
        // TWeak 추가: 단추 둘레 빈 곳도 창을 끈다 (단추는 `occlude`로 끌기에서 뺀다).
        .id("footer-drag")
        .window_control_area(WindowControlArea::Drag)
        .flex_none()
        .p(px(16.))
        .mb(px(8.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child({
            // 기존: 위치 편집 중이면 `disabled`(`opacity-50 cursor-not-allowed`)와 안내 풍선
            let locked = SettingsView::save_locked(cx);
            let lock_tip = if crate::hud_edit::editing(cx) {
                "HUD 위치 저장 또는 취소 후 사용할 수 있습니다."
            } else {
                "위치 저장 또는 취소 후 사용할 수 있습니다."
            };
            div()
                .id("settings-save")
                .occlude()
                .py(px(12.))
                .text_center()
                .rounded(px(8.))
                .bg(rgb(tw::VIOLET_600))
                // 기존 `shadow-lg shadow-purple-900/20`
                .shadow(crate::theme::tinted_shadow(
                    crate::theme::Shadow::Lg,
                    tw::PURPLE_900,
                    0.2,
                ))
                .when(!locked, |d| {
                    d.hover(|s| s.bg(rgb(tw::VIOLET_500))).cursor_pointer()
                })
                .when(locked, |d| d.opacity(0.5).tip(lock_tip))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::WHITE))
                .child(if locked {
                    "위치 편집 중 · 저장 잠김"
                } else {
                    "저장 및 적용"
                })
                .key_click()
                .on_click(cx.listener(|this, _, window, cx| this.save_and_close(window, cx)))
                .test_support()
        })
        .child(
            div()
                .id("close")
                .occlude()
                .py(px(8.))
                .text_center()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_500))
                .hover(|s| s.text_color(rgb(tw::WHITE)))
                .cursor_pointer()
                .child("닫기 (ESC)")
                .key_click()
                .on_click(|_, window, _| window.remove_window())
                .test_support(),
        )
}

pub fn sidebar(view: &SettingsView, window: &Window, cx: &mut Cx) -> impl IntoElement + use<> {
    // 묶음마다 자식 하나로 둔다: [`SettingsView::select_page`]가 묶음 순번으로 스크롤한다.
    let items: Vec<_> = GROUPS
        .iter()
        .map(|group| {
            let open = std::ptr::eq(view.place.0, group) && group.pages.len() > 1;
            div()
                .flex_none()
                .flex()
                .flex_col()
                .child(group_row(view, group, cx))
                .when(open, |d| d.child(page_rows(view, group, cx)))
        })
        .collect();
    let list = div()
        .id("settings-nav")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&view.nav_scroll)
        .scrollbar_for(&view.nav_scroll, Tone::PANEL)
        .py(px(10.))
        .flex()
        .flex_col()
        .children(items)
        // TWeak 추가: 메뉴 아래 빈 곳도 창을 끈다 (메뉴 줄과 겹치지 않는 남은 높이).
        .child(
            div()
                .id("nav-drag")
                .window_control_area(WindowControlArea::Drag)
                .flex_1()
                .min_h(px(12.))
                .flex_shrink_0(),
        );
    let width = if f32::from(window.viewport_size().width) <= NARROW {
        184.
    } else {
        216.
    };
    div()
        .w(px(width))
        .h_full()
        .flex_none()
        .flex()
        .flex_col()
        .bg(alpha(0x141423, 0.95))
        .border_r_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(title())
        .child(search_box(view, cx))
        .child(list)
        .child(footer(cx))
}
