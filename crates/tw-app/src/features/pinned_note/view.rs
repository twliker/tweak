//! 고정 메모 편집 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::KeyScroll as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::component::color_picker::ColorPicker;
use gpui_kit::component::input::Textarea;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::pinned_note::{NOTICE, font_sizes, length_text};

use super::PinnedNoteView;
use crate::theme::{alpha, tw};
use crate::widgets::{Select, colored_switch, icon};
use crate::window_frame::{WindowHeader, window_header};

type Cx<'a> = Context<'a, PinnedNoteView>;

fn section(title: &'static str, icon_name: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::WHITE))
        .child(
            div()
                .size(px(28.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .bg(alpha(tw::AMBER_400, 0.1))
                .border_1()
                .border_color(alpha(tw::AMBER_400, 0.22))
                .child(icon(icon_name, 18., tw::AMBER_400)),
        )
        .child(title)
}

fn card_box() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(24.))
        .bg(rgba(0x1e233c66))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
}

fn header(cx: &mut Cx) -> WindowHeader {
    window_header("sticky-note", tw::AMBER_400, tw::AMBER_400, "고정 메모")
        .tool_sub("게임 화면에 표시할 메모")
        .on_close(cx.listener(|this, _, window, cx| this.request_close(window, cx)))
}

fn editor(view: &PinnedNoteView, cx: &mut Cx) -> impl IntoElement + use<> {
    let text = view.text.read(cx).value().to_string();
    let profile = view
        .profile
        .is_none()
        .then_some("프로필을 고르면 메모를 저장할 수 있습니다");
    card_box()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section("메모 내용", "pen-line"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_300))
                        .child("게임 화면에 고정")
                        .child(
                            // 기존 `.ui-card` 안 토글은 켜면 회색(`--ui-feature: --ui-muted`)
                            colored_switch(
                                "enabled".into(),
                                view.style.enabled,
                                true,
                                tw::SLATE_400,
                            )
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.toggle_enabled(cx)))
                            .test_support(),
                        ),
                ),
        )
        .children(profile.map(|t| {
            crate::widgets::profile_message(
                div()
                    .id("profile")
                    .text_size(px(12.))
                    .text_color(rgb(tw::AMBER_300)),
                t,
                cx,
            )
            .test_support()
        }))
        // `.memo-field`: 두 줄(최소 68px) 입력 칸
        .child(
            div()
                .id("note-input")
                .h(px(68.))
                // 입력 칸 안쪽 여백(12)이 기존 `.ui-input`의 `padding: 10px 12px`를 맡는다.
                .py(px(2.))
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.4))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.12))
                .text_size(px(14.))
                .child(Textarea::new(&view.text).no_menu().appearance(false))
                .test_support(),
        )
        .child(
            div().flex().justify_end().child(
                div()
                    .id("length")
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_500))
                    .child(length_text(&text))
                    .test_support(),
            ),
        )
}

/// `narrow`: 창 너비 430px 이하 (기존 `@media (max-width: 430px) .memo-display-grid { grid-template-columns: 1fr }`)
fn preview(view: &PinnedNoteView, narrow: bool, cx: &mut Cx) -> impl IntoElement + use<> {
    let text = view.text.read(cx).value().to_string();
    let font = view.style.font;
    let mut sizes = Select::new("font-size").color(tw::AMBER_500).height(30.);
    for size in font_sizes() {
        sizes = sizes.option(
            ("font", usize::from(size)),
            format!("{size}px"),
            size == font,
            cx.listener(move |this, _, _, cx| this.set_font(size, cx)),
        );
    }
    let field = |label: &'static str, control: AnyElement| {
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .min_w_0()
            .text_size(px(12.))
            .text_color(rgb(tw::SLATE_300))
            .child(label)
            .child(control)
    };
    let appearance = div()
        .flex_none()
        .map(|d| if narrow { d.w_full() } else { d.w(px(170.)) })
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(field("글자 크기", sizes.into_any_element())),
                )
                .child(
                    div().flex_1().min_w_0().child(field(
                        "글자 색",
                        // 기존 `.ui-color-input`: 칸 너비를 채운 34px 틀 안에 둥근 색 띠.
                        // 고르기 창은 라이브러리 단추에 붙으므로 단추를 틀 아래에 숨기고 틀이 연다.
                        div()
                            .id("color")
                            .relative()
                            .w_full()
                            .child(
                                div()
                                    .absolute()
                                    .left_0()
                                    .top_0()
                                    .child(ColorPicker::new(&view.color_picker)),
                            )
                            .child({
                                let state = view.color_picker.clone();
                                div()
                                    .id("color-face")
                                    .relative()
                                    .w_full()
                                    .h(px(34.))
                                    .p(px(4.))
                                    .rounded(px(12.))
                                    .border_1()
                                    .border_color(alpha(tw::WHITE, 0.12))
                                    // 카드 위 검정 40%를 불투명하게 (아래 숨긴 단추가 비치지 않게)
                                    .bg(rgb(0x0d0f19))
                                    .cursor_pointer()
                                    .key_click()
                                    .on_click(move |_, _, cx| {
                                        state.update(cx, |s, cx| s.set_open(true, cx))
                                    })
                                    .child(
                                        div()
                                            .size_full()
                                            .rounded(px(8.))
                                            .bg(super::parse_color(&view.style.color)
                                                .unwrap_or(rgb(0xffffff))),
                                    )
                            })
                            .test_support()
                            .into_any_element(),
                    )),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_300))
                .child("배경 표시")
                .child(
                    colored_switch(
                        "background".into(),
                        view.style.background,
                        true,
                        tw::SLATE_400,
                    )
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_background(cx)))
                    .test_support(),
                ),
        );
    card_box()
        .child(section("게임 화면 미리보기", "monitor"))
        .child(
            div()
                .flex()
                .when(narrow, |d| d.flex_col())
                .gap(px(12.))
                // `.memo-preview-stage`: 호박색이 옅게 비치는 입력 칸 바탕
                .child(
                    div()
                        .id("preview")
                        .flex_1()
                        .min_w_0()
                        .p(px(8.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.08))
                        .bg(linear_gradient(
                            135.,
                            linear_color_stop(alpha(tw::AMBER_400, 0.07), 0.),
                            linear_color_stop(alpha(tw::BLACK, 0.4), 0.65),
                        ))
                        .child(preview_card(
                            &text,
                            &view.style,
                            &view.preview_focus,
                            &view.preview_scroll,
                        ))
                        .test_support(),
                )
                .child(appearance),
        )
}

/// 편집 창 미리보기 (기존 `#pinned-note-preview.ui-hud-card.ui-note-preview`): 제목 줄 없이 글만,
/// 배경을 끄면 바탕·테두리 없이 글자 그림자만 (`.note-text-only`).
fn preview_card(
    text: &str,
    style: &super::Style,
    focus: &FocusHandle,
    scroll: &ScrollHandle,
) -> impl IntoElement + use<> {
    let shown = if text.trim().is_empty() {
        tw_core::pinned_note::EMPTY_PREVIEW.to_string()
    } else {
        text.trim().to_string()
    };
    div()
        .id(if style.background {
            "preview-card"
        } else {
            "preview-plain"
        })
        .w_full()
        .max_h(px(160.))
        .key_scroll(focus, scroll)
        .overflow_y_scroll()
        .scrollbar_y(Tone::PANEL)
        .px(px(10.))
        .py(px(7.))
        .rounded(px(12.))
        .border_1()
        .when(style.background, |d| {
            d.bg(rgba(0x0f121ef5)).border_color(alpha(tw::WHITE, 0.12))
        })
        .when(!style.background, |d| d.border_color(alpha(tw::WHITE, 0.)))
        .text_size(px(f32::from(style.font)))
        .line_height(relative(1.5))
        .text_color(rgb(tw_core::pinned_note::color_value(&style.color)))
        .whitespace_normal()
        .child(shown)
        .test_support()
}

fn footer(view: &PinnedNoteView, cx: &mut Cx) -> impl IntoElement + use<> {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(18.))
        .py(px(12.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .bg(alpha(tw::WHITE, 0.03))
        .child(
            div()
                .id("hud-position")
                .flex()
                .items_center()
                .gap(px(6.))
                .flex_shrink_0()
                .min_h(px(38.))
                .px(px(14.))
                .rounded(px(12.))
                .bg(alpha(tw::WHITE, 0.03))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.12))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(tw::SLATE_300))
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.move_hud(cx)))
                .child(icon("move", 16., tw::SLATE_300))
                .child("HUD 위치 설정")
                .test_support(),
        )
        .child(
            div()
                .id("status")
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .text_color(rgb(tw::AMBER_300))
                .children(view.status.clone())
                .test_support(),
        )
        .child(
            div()
                .id("save")
                .flex()
                .items_center()
                .gap(px(6.))
                .flex_shrink_0()
                .min_h(px(38.))
                .px(px(14.))
                .rounded(px(12.))
                .bg(rgb(tw::PURPLE_600))
                .text_color(rgb(tw::WHITE))
                .font_weight(FontWeight::SEMIBOLD)
                .shadow(vec![BoxShadow {
                    color: alpha(0x581c87, 0.2).into(),
                    offset: point(px(0.), px(4.)),
                    blur_radius: px(12.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .cursor_pointer()
                .hover(|s| s.bg(rgb(tw::PURPLE_500)))
                .text_size(px(14.))
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.save(cx)))
                .child(icon("save", 16., tw::WHITE))
                .child("메모 저장")
                .test_support(),
        )
}

fn confirm(cx: &mut Cx) -> impl IntoElement + use<> {
    let button = |id: &'static str, text: &'static str, main: bool| {
        div()
            .id(id)
            .flex_1()
            .py(px(8.))
            .rounded(px(10.))
            .text_center()
            .cursor_pointer()
            .text_size(px(13.))
            .font_weight(FontWeight::BOLD)
            .when(main, |d| d.bg(rgb(tw::RED_500)))
            .when(!main, |d| d.bg(alpha(tw::WHITE, 0.08)))
            .child(text)
    };
    div()
        .id("confirm")
        .absolute()
        .inset_0()
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(alpha(tw::BLACK, 0.7))
        .child(
            div()
                .w(px(320.))
                .p(px(22.))
                .flex()
                .flex_col()
                .gap(px(18.))
                .rounded(px(16.))
                .bg(rgb(tw::SLATE_900))
                .border_1()
                .border_color(alpha(tw::AMBER_400, 0.3))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .child("저장하지 않은 메모 변경을 버리고 닫을까요?"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            button("confirm-cancel", "취소", false)
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.confirm_close = false;
                                    cx.notify();
                                }))
                                .test_support(),
                        )
                        .child(
                            button("confirm-ok", "버리고 닫기", true)
                                .key_click()
                                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                                .test_support(),
                        ),
                ),
        )
        .test_support()
}

pub fn render(
    view: &mut PinnedNoteView,
    window: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let narrow = window.viewport_size().width <= px(430.);
    let confirm = view.confirm_close.then(|| confirm(cx));
    div()
        .id("pinned-note")
        .track_focus(&view.focus)
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key == "escape" {
                this.escape(window, cx);
                cx.stop_propagation();
            }
        }))
        .child(header(cx))
        .children(crate::widgets::profile_context(
            cx,
            Some(tw::AMBER_400),
            Some(NOTICE),
            None,
        ))
        .child(
            div()
                .id("body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .scrollbar_y(Tone::PANEL)
                .px(px(18.))
                .py(px(16.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(editor(view, cx))
                .child(preview(view, narrow, cx)),
        )
        .child(footer(view, cx))
        .children(confirm)
        .test_support()
}
