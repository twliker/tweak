//! 브라우저 오버레이 그리기: 위쪽 도구 막대(제목 30px + 주소 줄 40px)와 불러오기 막대. 아래 영역은 페이지가 덮는다.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use gpui_kit::component::input::Input;
use gpui_kit::component::slider::Slider;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::browser_overlay::status_label;

use super::BrowserView;
use crate::theme::{alpha, tw};
use crate::widgets::{TipExt as _, icon};

type Cx<'a> = Context<'a, BrowserView>;

/// 누름이 바깥 틀(끌어 옮기기)로 가지 않게 막는다.
fn stop(_: &MouseDownEvent, _: &mut Window, cx: &mut App) {
    cx.stop_propagation();
}

/// 기존 1층 제목 줄 (`h-[30px] px-3 border-b border-white/5`)
fn title_bar(cx: &mut Cx) -> impl IntoElement {
    div()
        .id("browser-title")
        .h(px(30.))
        .flex()
        .items_center()
        .justify_between()
        .px(px(12.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_400))
                .child(icon("globe", 14., tw::PURPLE_400))
                .child("BROWSER OVERLAY"),
        )
        // 기존 `w-5 h-5 text-slate-500 hover:text-red-400 hover:bg-red-500/10 rounded`
        .child(
            div()
                .id("browser-close")
                .group("browser-close")
                .size(px(20.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(4.))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::RED_500, 0.1)))
                .on_mouse_down(MouseButton::Left, stop)
                .key_click()
                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                .tip("오버레이 닫기")
                .child(
                    icon("x", 14., tw::SLATE_500)
                        .group_hover("browser-close", |s| s.text_color(rgb(tw::RED_400))),
                )
                .test_support(),
        )
        .test_support()
}

/// 기존 2층 주소 줄 (`h-[40px] px-3 gap-3`)
fn address_row(view: &BrowserView, cx: &mut Cx) -> Div {
    let pass = view.click_through;
    div()
        .h(px(40.))
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(12.))
        .on_mouse_down(MouseButton::Left, stop)
        // `.url-container`: 검은 .35 바탕, 흰 .08 테두리, 오른쪽에 이동 단추
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h(px(28.))
                .flex()
                .items_center()
                .rounded(px(8.))
                .overflow_hidden()
                .bg(alpha(tw::BLACK, 0.35))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.08))
                // 기존 `.url-container:focus-within`: 검정 .5, 보라 .4 테두리, 0 0 15px 보라 .15
                .map(|d| {
                    crate::widgets::FocusLook::border(alpha(tw::PURPLE_500, 0.4))
                        .bg(alpha(tw::BLACK, 0.5))
                        .glow(15., alpha(tw::PURPLE_500, 0.15))
                        .when_focused(d, &view.address, cx)
                })
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .px(px(12.))
                        .text_size(px(11.))
                        .child(Input::new(&view.address).no_menu().appearance(false).px_0()),
                )
                .child(
                    div()
                        .id("browser-go")
                        .group("browser-go")
                        .h_full()
                        .px(px(10.))
                        .flex()
                        .items_center()
                        .border_l_1()
                        .border_color(alpha(tw::WHITE, 0.05))
                        .cursor_pointer()
                        .hover(|s| s.bg(alpha(tw::WHITE, 0.05)))
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.go(cx)))
                        .child(
                            icon("arrow-right", 14., tw::SLATE_500)
                                .group_hover("browser-go", |s| s.text_color(rgb(tw::PURPLE_400))),
                        )
                        .test_support(),
                ),
        )
        .child(
            div()
                .flex()
                .flex_none()
                .items_center()
                .gap(px(12.))
                // 투명도: 해 아이콘 + 막대 (`bg-white/5 rounded-lg border-white/5 group`)
                .child(
                    div()
                        .id("browser-opacity")
                        .group("browser-opacity")
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(8.))
                        .bg(alpha(tw::WHITE, 0.05))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.05))
                        .child(
                            icon("sun", 14., tw::SLATE_500).group_hover("browser-opacity", |s| {
                                s.text_color(rgb(tw::PURPLE_400))
                            }),
                        )
                        .child(
                            div().w(px(56.)).child(
                                Slider::new(&view.opacity)
                                    .bg(rgb(tw::PURPLE_500))
                                    .text_color(rgb(tw::PURPLE_500)),
                            ),
                        ),
                )
                .child(
                    div()
                        .id("browser-status")
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(4.))
                        .border_1()
                        .text_size(px(9.))
                        .font_weight(FontWeight::BLACK)
                        .when(pass, |d| {
                            d.bg(alpha(0x9333ea, 0.2))
                                .border_color(alpha(tw::PURPLE_500, 0.4))
                                .text_color(rgb(tw::PURPLE_400))
                                .shadow(vec![BoxShadow {
                                    color: alpha(tw::PURPLE_500, 0.2).into(),
                                    offset: point(px(0.), px(0.)),
                                    blur_radius: px(10.),
                                    spread_radius: px(0.),
                                    inset: false,
                                }])
                        })
                        .when(!pass, |d| {
                            d.bg(alpha(tw::SLATE_800, 0.5))
                                .border_color(alpha(tw::WHITE, 0.1))
                                .text_color(rgb(tw::SLATE_500))
                        })
                        .child(status_label(pass))
                        .test_support(),
                ),
        )
}

pub fn render(view: &BrowserView, cx: &mut Cx) -> impl IntoElement {
    // 기존 `#loading-bar`: 도구 막대 아래 끝 1.5px 보라 줄
    let loading = div()
        .id("browser-loading")
        .absolute()
        .bottom_0()
        .left_0()
        .h(px(1.5))
        .bg(rgb(tw::PURPLE_500))
        .shadow(vec![BoxShadow {
            color: alpha(tw::PURPLE_500, 0.8).into(),
            offset: point(px(0.), px(0.)),
            blur_radius: px(12.),
            spread_radius: px(0.),
            inset: false,
        }])
        .w(if view.loading {
            relative(1.)
        } else {
            relative(0.)
        })
        .test_support();
    let mut root = div()
        .id("browser-overlay")
        .capture_any_mouse_down(cx.listener(|this, _, _, _| this.take_keyboard()))
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::window_bg())
        .text_color(rgb(tw::SLATE_200));
    if view.toolbar.shown {
        // 기존 `.toolbar-glass` (흐림 효과는 뺀다)
        root = root.child(
            div()
                .relative()
                .flex_none()
                .flex()
                .flex_col()
                .bg(alpha(0x0f121e, 0.85))
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.08))
                .child(title_bar(cx))
                .child(address_row(view, cx))
                .child(loading),
        );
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
