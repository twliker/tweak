//! 알람 이력 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::alarm_history::{FILTERS, count_text, empty_state, kind_of, ko_datetime, missed_line};
use tw_core::local_time::to_local;

use super::{AlarmHistoryView, AlarmItem};
use crate::theme::{alpha, tw};
use crate::widgets::{Select, icon};
use crate::window_frame::{WindowHeader, window_header};

type Cx<'a> = Context<'a, AlarmHistoryView>;

/// 기존 `.history-tool` 강조색 (분홍)
const ACCENT: u32 = tw::PINK_400;

/// 기존 `.history-entry[data-kind]` 색
fn kind_color(kind: &str) -> u32 {
    match kind {
        "boss" => tw::RED_400,
        "custom" => ACCENT,
        "word" => 0x38bdf8,
        "wave" => 0xa78bfa,
        "buff" => tw::ORANGE_500,
        _ => tw::SLATE_400,
    }
}

/// 기존 `.tool-symbol` (색 10% 바탕, 22% 테두리)
fn symbol(glyph: &str, color: u32) -> Div {
    div()
        .flex_none()
        .size(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .border_1()
        .border_color(alpha(color, 0.22))
        .bg(alpha(color, 0.1))
        .child(icon(glyph, 18., color))
}

fn header() -> WindowHeader {
    window_header("history", ACCENT, ACCENT, "알림 기록").tool_sub("최근 200건까지 표시")
}

fn toolbar(view: &AlarmHistoryView, cx: &mut Cx) -> Div {
    let mut filter = Select::new("filter").color(ACCENT).width(150.).height(32.);
    for (value, label) in FILTERS {
        filter = filter.option(
            SharedString::from(format!("filter-{value}")),
            label,
            value == view.filter,
            cx.listener(move |this, _, _, cx| this.set_filter(value, cx)),
        );
    }
    let can_clear = view.has_any && !view.clearing;
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(18.))
        .py(px(12.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(icon("list-filter", 16., ACCENT))
        .child(filter)
        .child(div().flex_1())
        .child(
            div()
                .id("count")
                .px(px(8.))
                .py(px(3.))
                .rounded(px(8.))
                .bg(alpha(ACCENT, 0.09))
                .text_size(px(12.))
                .text_color(rgb(ACCENT))
                .child(count_text(view.items.len()))
                .test_support(),
        )
        .child(
            div()
                .id("clear")
                .h(px(28.))
                .px(px(10.))
                .flex()
                .items_center()
                .gap(px(4.))
                // 기존 `.ui-button-danger.ui-button-small`: 흰 테두리·바탕, 빨간 글자, 올리면 빨간 기운
                .h(px(34.))
                .rounded(px(12.))
                .border_1()
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .border_color(alpha(tw::WHITE, 0.12))
                .bg(alpha(tw::WHITE, 0.03))
                .text_color(rgb(tw::RED_400))
                .when(!can_clear, |d| d.opacity(0.4))
                .when(can_clear, |d| {
                    d.cursor_pointer()
                        .hover(|s| {
                            s.bg(alpha(tw::RED_400, 0.1))
                                .border_color(alpha(tw::RED_400, 0.3))
                        })
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.ask_clear(cx)))
                })
                .child(icon("trash", 13., tw::RED_400))
                .child("전체 삭제")
                .test_support(),
        )
}

fn entry(index: usize, item: &AlarmItem) -> impl IntoElement + use<> {
    let (key, label, icon_name) = kind_of(&item.kind);
    let color = kind_color(key);
    let local = crate::recording::local();
    div()
        .id(("entry", index))
        .flex()
        .gap(px(12.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .border_l_2()
        // 왼쪽 띠만 종류 색 (기존 border-left 55%)
        .child(
            div()
                .absolute()
                .left(px(-2.))
                .top_0()
                .bottom_0()
                .w(px(2.))
                .bg(alpha(color, 0.55)),
        )
        .relative()
        .child(symbol(icon_name, color))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(color))
                                .child(label),
                        )
                        .child(
                            div()
                                // 기존 `time.ui-description` (slate-300)
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_300))
                                .child(ko_datetime(&to_local(local, item.recorded_at))),
                        ),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .text_size(px(14.))
                        .text_color(rgb(tw::WHITE))
                        .whitespace_normal()
                        .child(item.message.clone()),
                )
                .when(item.missed, |d| {
                    d.child(
                        div()
                            .id(("missed", index))
                            .mt(px(4.))
                            .text_size(px(12.))
                            .text_color(rgb(tw::SLATE_300))
                            .child(missed_line(&to_local(local, item.scheduled_at)))
                            .test_support(),
                    )
                }),
        )
        .test_support()
}

fn empty(view: &AlarmHistoryView, cx: &mut Cx) -> impl IntoElement + use<> {
    let (text, show_all) = empty_state(view.has_any, view.filter);
    div()
        .id("empty")
        .flex()
        .flex_col()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .py(px(20.))
        .rounded(px(12.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(symbol("bell-off", ACCENT))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::WHITE))
                .child(text),
        )
        .when(show_all, |d| {
            d.child(
                div()
                    .id("show-all")
                    .px(px(10.))
                    .py(px(5.))
                    .rounded(px(8.))
                    .bg(alpha(tw::WHITE, 0.08))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.set_filter("all", cx)))
                    .child("전체 알림 보기")
                    .test_support(),
            )
        })
        .test_support()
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
        // 아래 화면으로 누르기가 새지 않게 막는다.
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(alpha(tw::BLACK, 0.7))
        .child(
            div()
                .w(px(300.))
                .p(px(22.))
                .flex()
                .flex_col()
                .gap(px(18.))
                .rounded(px(16.))
                .bg(rgb(tw::SLATE_900))
                .border_1()
                .border_color(alpha(tw::RED_500, 0.3))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .child("모든 알림 기록을 삭제하시겠습니까?"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            button("confirm-cancel", "취소", false)
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_clear(cx)))
                                .test_support(),
                        )
                        .child(
                            button("confirm-ok", "삭제", true)
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_clear(cx)))
                                .test_support(),
                        ),
                ),
        )
        .test_support()
}

pub fn render(
    view: &mut AlarmHistoryView,
    _: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let items = view.items.clone();
    let body = div()
        .id("alarm-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .px(px(18.))
        .py(px(16.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .when(items.is_empty(), |d| d.child(empty(view, cx)))
        .children(items.iter().enumerate().map(|(i, it)| entry(i, it)))
        .test_support()
        .scrollbar_y(Tone::PANEL);
    let status = view.status.clone();
    let confirm = view.confirm.then(|| confirm(cx));
    div()
        .id("alarm-history")
        .track_focus(&view.focus)
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key != "escape" {
                return;
            }
            if crate::widgets::close_select(window, cx) {
            } else if this.confirm {
                this.cancel_clear(cx);
            } else {
                window.remove_window();
                return;
            }
            cx.stop_propagation();
        }))
        .child(header())
        .child(toolbar(view, cx))
        .when_some(status, |d, s| {
            d.child(
                div()
                    .id("status")
                    .px(px(16.))
                    .pb(px(6.))
                    .text_size(px(12.))
                    .text_color(rgb(tw::AMBER_300))
                    .child(s)
                    .test_support(),
            )
        })
        .child(body)
        .children(confirm)
        .test_support()
}
