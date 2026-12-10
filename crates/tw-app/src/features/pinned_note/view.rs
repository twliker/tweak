//! 고정 메모 편집 창 그리기.

use gpui_kit::component::color_picker::ColorPicker;
use gpui_kit::component::input::Textarea;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::pinned_note::{NOTICE, font_sizes, length_text};

use super::PinnedNoteView;
use super::hud::card;
use crate::theme::{alpha, tw};
use crate::widgets::{icon, note, switch};

type Cx<'a> = Context<'a, PinnedNoteView>;

fn section(title: &'static str, icon_name: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .child(
            div()
                .p(px(4.))
                .rounded(px(6.))
                .bg(alpha(tw::AMBER_400, 0.12))
                .child(icon(icon_name, 14., tw::AMBER_400)),
        )
        .child(title)
}

fn card_box() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(14.))
        .rounded(px(14.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
}

fn header(cx: &mut Cx) -> impl IntoElement + use<> {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(12.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .p(px(6.))
                .rounded(px(8.))
                .bg(alpha(tw::AMBER_400, 0.1))
                .border_1()
                .border_color(alpha(tw::AMBER_400, 0.2))
                .child(icon("sticky-note", 18., tw::AMBER_400)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BLACK)
                        .child("고정 메모"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child("게임 화면에 표시할 메모"),
                ),
        )
        .child(div().flex_1())
        .child(
            div()
                .id("close")
                .p(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                .on_click(cx.listener(|this, _, window, cx| this.request_close(window, cx)))
                .child(icon("x", 18., tw::SLATE_400))
                .test_support(),
        )
}

fn editor(view: &PinnedNoteView, cx: &mut Cx) -> impl IntoElement + use<> {
    let text = view.text.read(cx).value().to_string();
    let profile = match &view.profile {
        Some((_, name)) => format!(
            "메모 프로필 · {}",
            if name.trim().is_empty() {
                "기본 프로필"
            } else {
                name
            }
        ),
        None => "프로필을 고르면 메모를 저장할 수 있습니다".to_string(),
    };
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
                            switch("enabled".into(), view.style.enabled, true)
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_enabled(cx)))
                                .test_support(),
                        ),
                ),
        )
        .child(
            div()
                .id("profile")
                .text_size(px(12.))
                .text_color(rgb(tw::INDIGO_300))
                .child(profile)
                .test_support(),
        )
        .child(
            div()
                .id("note-input")
                .h(px(110.))
                .p(px(8.))
                .rounded(px(10.))
                .bg(alpha(tw::BLACK, 0.3))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.1))
                .text_size(px(13.))
                .child(Textarea::new(&view.text).appearance(false))
                .test_support(),
        )
        .child(
            div().flex().justify_end().child(
                div()
                    .id("length")
                    .text_size(px(11.))
                    .text_color(rgb(tw::SLATE_500))
                    .child(length_text(&text))
                    .test_support(),
            ),
        )
}

fn preview(view: &PinnedNoteView, cx: &mut Cx) -> impl IntoElement + use<> {
    let text = view.text.read(cx).value().to_string();
    let font = view.style.font;
    let menu = view.font_open.then(|| {
        let list = div()
            .id("font-options")
            .occlude()
            .absolute()
            .bottom(px(30.))
            .left_0()
            .w(px(90.))
            .max_h(px(220.))
            .overflow_y_scroll()
            .p(px(4.))
            .rounded(px(10.))
            .bg(rgb(0x111421))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.12))
            .shadow_lg()
            .children(font_sizes().map(|size| {
                let on = size == font;
                div()
                    .id(("font", usize::from(size)))
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(on, |d| d.bg(alpha(tw::AMBER_400, 0.25)))
                    .when(!on, |d| d.hover(|s| s.bg(alpha(tw::WHITE, 0.08))))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_font(size, cx)))
                    .child(format!("{size}px"))
                    .test_support()
            }))
            .test_support();
        deferred(list).with_priority(1)
    });
    card_box()
        .child(section("게임 화면 미리보기", "monitor"))
        .child(
            div()
                .id("preview")
                .p(px(14.))
                .rounded(px(12.))
                .bg(rgb(0x1e293b))
                .child(div().w(px(260.)).child(card(&text, &view.style, None)))
                .test_support(),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(16.))
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_300))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child("글자 크기")
                        .child(
                            div()
                                .relative()
                                .child(
                                    div()
                                        .id("font-size")
                                        .h(px(26.))
                                        .w(px(90.))
                                        .px(px(8.))
                                        .flex()
                                        .items_center()
                                        .justify_between()
                                        .rounded(px(6.))
                                        .bg(rgb(tw::SLATE_900))
                                        .border_1()
                                        .border_color(alpha(tw::WHITE, 0.1))
                                        .cursor_pointer()
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.toggle_font_menu(cx)),
                                        )
                                        .child(format!("{font}px"))
                                        .child(icon("chevron-down", 12., tw::SLATE_400))
                                        .test_support(),
                                )
                                .children(menu),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child("글자 색")
                        .child(
                            div()
                                .id("color")
                                .child(ColorPicker::new(&view.color_picker))
                                .test_support(),
                        )
                        .child(
                            div()
                                .text_color(rgb(tw::SLATE_500))
                                .child(view.style.color.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child("배경 표시")
                        .child(
                            switch("background".into(), view.style.background, true)
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_background(cx)))
                                .test_support(),
                        ),
                ),
        )
}

fn footer(view: &PinnedNoteView, cx: &mut Cx) -> impl IntoElement + use<> {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(12.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .id("hud-position")
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(12.))
                .py(px(7.))
                .rounded(px(10.))
                .bg(alpha(tw::WHITE, 0.06))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.12)))
                .text_size(px(12.))
                .on_click(cx.listener(|this, _, _, cx| this.move_hud(cx)))
                .child(icon("move", 14., tw::SLATE_300))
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
                .px(px(14.))
                .py(px(7.))
                .rounded(px(10.))
                .bg(rgb(tw::AMBER_500))
                .text_color(rgb(tw::SLATE_900))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .hover(|s| s.opacity(0.85))
                .text_size(px(12.))
                .on_click(cx.listener(|this, _, _, cx| this.save(cx)))
                .child(icon("save", 14., tw::SLATE_900))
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
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.confirm_close = false;
                                    cx.notify();
                                }))
                                .test_support(),
                        )
                        .child(
                            button("confirm-ok", "버리고 닫기", true)
                                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                                .test_support(),
                        ),
                ),
        )
        .test_support()
}

pub fn render(view: &mut PinnedNoteView, _: &mut Window, cx: &mut Cx) -> impl IntoElement + use<> {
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
        .child(
            div()
                .id("body")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(note(NOTICE))
                .child(editor(view, cx))
                .child(preview(view, cx)),
        )
        .child(footer(view, cx))
        .children(confirm)
        .test_support()
}
