//! 브라우저 오버레이 그리기: 위쪽 도구 막대(제목 30px + 주소 줄 40px)와 불러오기 막대. 아래 영역은 페이지가 덮는다.

use gpui_kit::component::input::Input;
use gpui_kit::component::slider::Slider;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::browser_overlay::status_label;

use super::BrowserView;
use crate::theme::{alpha, tw};
use crate::widgets::icon;

type Cx<'a> = Context<'a, BrowserView>;

/// 누름이 바깥 틀(끌어 옮기기)로 가지 않게 막는다.
fn stop(_: &MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

fn title_bar(cx: &mut Cx) -> impl IntoElement {
    div()
        .id("browser-title")
        .h(px(30.))
        .flex()
        .items_center()
        .justify_between()
        .px(px(10.))
        .bg(alpha(tw::SLATE_950, 0.95))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(10.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_400))
                .child(icon("globe", 12., tw::INDIGO_400))
                .child("Browser Overlay"),
        )
        .child(
            div()
                .id("browser-close")
                .p(px(3.))
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::RED_500, 0.3)))
                .on_mouse_down(MouseButton::Left, stop)
                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                .child(icon("x", 12., tw::SLATE_400))
                .test_support(),
        )
        .test_support()
}

fn address_row(view: &BrowserView, cx: &mut Cx) -> Div {
    let pass = view.click_through;
    div()
        .h(px(40.))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .bg(alpha(tw::SLATE_900, 0.95))
        .on_mouse_down(MouseButton::Left, stop)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(12.))
                .child(Input::new(&view.address)),
        )
        .child(
            div()
                .id("browser-go")
                .px(px(8.))
                .py(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .bg(alpha(tw::INDIGO_500, 0.3))
                .hover(|s| s.bg(alpha(tw::INDIGO_500, 0.45)))
                .on_click(cx.listener(|this, _, _, cx| this.go(cx)))
                .child(icon("arrow-right", 12., tw::INDIGO_300))
                .test_support(),
        )
        .child(
            div()
                .w(px(96.))
                .flex()
                .items_center()
                .gap(px(4.))
                .child(icon("eye", 12., tw::SLATE_500))
                .child(div().flex_1().child(Slider::new(&view.opacity))),
        )
        .child(
            div()
                .id("browser-status")
                .px(px(6.))
                .py(px(2.))
                .rounded(px(4.))
                .border_1()
                .text_size(px(9.))
                .font_weight(FontWeight::BLACK)
                .when(pass, |d| {
                    d.bg(alpha(tw::PURPLE_500, 0.2))
                        .border_color(alpha(tw::PURPLE_500, 0.4))
                        .text_color(rgb(tw::PURPLE_400))
                })
                .when(!pass, |d| {
                    d.bg(alpha(tw::SLATE_800, 0.5))
                        .border_color(alpha(tw::WHITE, 0.1))
                        .text_color(rgb(tw::SLATE_500))
                })
                .child(status_label(pass))
                .test_support(),
        )
}

pub fn render(view: &BrowserView, cx: &mut Cx) -> impl IntoElement {
    let loading = div()
        .id("browser-loading")
        .h(px(2.))
        .bg(rgb(tw::INDIGO_500))
        .w(if view.loading {
            relative(1.)
        } else {
            relative(0.)
        })
        .test_support();
    let mut root = div()
        .id("browser-overlay")
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(tw::SLATE_950))
        .text_color(rgb(tw::SLATE_200));
    if view.toolbar.shown {
        root = root
            .child(title_bar(cx))
            .child(address_row(view, cx))
            .child(loading);
    }
    let body = div()
        .flex_1()
        .flex()
        .items_center()
        .justify_center()
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_500))
        .when_some(view.status.clone(), |d, s| {
            d.child(div().id("browser-message").child(s).test_support())
        });
    root.child(body).test_support()
}
