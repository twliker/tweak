//! 알람 이력 그리기.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::alarm_history::{
    FILTERS, count_text, empty_state, filter_label, kind_of, ko_datetime, missed_line,
};
use tw_core::local_time::to_local;

use super::{AlarmHistoryView, AlarmItem};
use crate::theme::{alpha, tw};
use crate::widgets::icon;

type Cx<'a> = Context<'a, AlarmHistoryView>;

fn header(cx: &mut Cx) -> Div {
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
                .child(icon("clock", 18., tw::AMBER_400)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BLACK)
                        .child("알림 기록"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child("최근 200건까지 표시"),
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
                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                .child(icon("x", 18., tw::SLATE_400))
                .test_support(),
        )
}

fn toolbar(view: &AlarmHistoryView, cx: &mut Cx) -> Div {
    let current = view.filter;
    let menu = view.filter_open.then(|| {
        let options = div()
            .id("filter-options")
            .occlude()
            .absolute()
            .top(px(36.))
            .left_0()
            .w(px(180.))
            .p(px(4.))
            .rounded(px(10.))
            .bg(rgb(0x111421))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.12))
            .shadow_lg()
            .children(FILTERS.iter().map(|&(value, label)| {
                let on = value == current;
                div()
                    .id(SharedString::from(format!("filter-{value}")))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(6.))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .when(on, |d| d.bg(alpha(tw::AMBER_400, 0.25)))
                    .when(!on, |d| d.hover(|s| s.bg(alpha(tw::WHITE, 0.08))))
                    .on_click(cx.listener(move |this, _, _, cx| this.set_filter(value, cx)))
                    .child(label)
                    .test_support()
            }))
            .test_support();
        deferred(options).with_priority(1)
    });
    let can_clear = view.has_any && !view.clearing;
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(16.))
        .py(px(10.))
        .child(
            div()
                .relative()
                .child(
                    div()
                        .id("filter")
                        .h(px(32.))
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .rounded(px(8.))
                        .bg(alpha(tw::BLACK, 0.35))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.1))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_filter_menu(cx)))
                        .child(icon("list-filter", 14., tw::SLATE_400))
                        .child(filter_label(current))
                        .child(icon("chevron-down", 14., tw::SLATE_400))
                        .test_support(),
                )
                .children(menu),
        )
        .child(div().flex_1())
        .child(
            div()
                .id("count")
                .px(px(8.))
                .py(px(3.))
                .rounded(px(8.))
                .bg(alpha(tw::WHITE, 0.06))
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_300))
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
                .rounded(px(8.))
                .border_1()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .border_color(alpha(tw::RED_500, 0.4))
                .bg(alpha(tw::RED_500, 0.12))
                .text_color(rgb(tw::RED_400))
                .when(!can_clear, |d| d.opacity(0.4))
                .when(can_clear, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(alpha(tw::RED_500, 0.25)))
                        .on_click(cx.listener(|this, _, _, cx| this.ask_clear(cx)))
                })
                .child(icon("trash", 13., tw::RED_400))
                .child("전체 삭제")
                .test_support(),
        )
}

fn entry(index: usize, item: &AlarmItem) -> impl IntoElement + use<> {
    let (_, label, icon_name) = kind_of(&item.kind);
    let local = crate::recording::local();
    div()
        .id(("entry", index))
        .flex()
        .gap(px(10.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_800, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .flex_none()
                .size(px(30.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(alpha(tw::AMBER_400, 0.1))
                .child(icon(icon_name, 15., tw::AMBER_400)),
        )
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
                                .child(label),
                        )
                        .child(
                            div()
                                .text_size(px(10.))
                                .text_color(rgb(tw::SLATE_500))
                                .child(ko_datetime(&to_local(local, item.recorded_at))),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_300))
                        .child(item.message.clone()),
                )
                .when(item.missed, |d| {
                    d.child(
                        div()
                            .id(("missed", index))
                            .text_size(px(10.))
                            .text_color(rgb(tw::SLATE_500))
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
        .gap(px(10.))
        .py(px(60.))
        .child(icon("bell-off", 32., tw::SLATE_600))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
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
                    .text_size(px(11.))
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
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_clear(cx)))
                                .test_support(),
                        )
                        .child(
                            button("confirm-ok", "삭제", true)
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
        .px(px(16.))
        .pb(px(16.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .when(items.is_empty(), |d| d.child(empty(view, cx)))
        .children(items.iter().enumerate().map(|(i, it)| entry(i, it)))
        .test_support();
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
            if this.filter_open {
                this.filter_open = false;
                cx.notify();
            } else if this.confirm {
                this.cancel_clear(cx);
            } else {
                window.remove_window();
                return;
            }
            cx.stop_propagation();
        }))
        .child(header(cx))
        .child(toolbar(view, cx))
        .when_some(status, |d, s| {
            d.child(
                div()
                    .id("status")
                    .px(px(16.))
                    .pb(px(6.))
                    .text_size(px(11.))
                    .text_color(rgb(tw::AMBER_300))
                    .child(s)
                    .test_support(),
            )
        })
        .child(body)
        .children(confirm)
        .test_support()
}
