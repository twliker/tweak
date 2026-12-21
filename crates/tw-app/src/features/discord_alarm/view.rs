//! Discord 알림 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::discord::{GUIDE, GUIDE_TITLE, NO_RULES};

use super::DiscordAlarmView;
use crate::theme::{alpha, tw};
use crate::widgets::{dark_input, icon, tinted_switch};
use crate::window_frame::{CloseLook, WindowHeader, window_header};

type Cx<'a> = Context<'a, DiscordAlarmView>;

const ACCENT: u32 = tw::CYAN_400;

/// 기존 `.setting-card`: 안쪽 16, 칸 사이 12, 흰 3% 바탕, 흰 5% 테두리
fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .rounded(px(16.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
}

fn label(name: &str, text: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_300))
        .child(icon(name, 16., ACCENT))
        .child(text)
}

fn step(text: &'static str) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_500))
        .child(text)
}

fn field(input: &Entity<gpui_kit::component::input::InputState>) -> Div {
    div().flex_1().min_w_0().child(dark_input(input, 36.))
}

fn action(id: &'static str, text: &'static str, icon_name: Option<&str>) -> Stateful<Div> {
    action_in(id, text, icon_name, tw::CYAN_600, tw::CYAN_500)
}

/// 바탕·올렸을 때 색을 고르는 단추. 어두운 단추(테스트)는 흰 10% 테두리를 둔다.
fn action_in(
    id: &'static str,
    text: &'static str,
    icon_name: Option<&str>,
    bg: u32,
    hover: u32,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(14.))
        .flex()
        .items_center()
        .gap(px(6.))
        .flex_none()
        .rounded(px(12.))
        .bg(rgb(bg))
        .hover(move |s| s.bg(rgb(hover)))
        .when(bg == tw::SLATE_800, |d| {
            d.border_1().border_color(alpha(tw::WHITE, 0.1))
        })
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::WHITE))
        .when_some(icon_name, |d, n| d.child(icon(n, 14., tw::WHITE)))
        .child(text)
}

fn header() -> WindowHeader {
    window_header("send", tw::CYAN_500, tw::CYAN_400, "디스코드 알림 설정")
        .sub("Discord Webhook Settings")
        .plain()
        .close_look(CloseLook::Plain {
            base: tw::SLATE_400,
            hover: tw::WHITE,
            bg: false,
            size: 20.,
        })
}

fn guide() -> Div {
    div()
        .flex()
        // 기존 `.guide-banner`: 안쪽 16, 둥근 16
        .gap(px(8.))
        .p(px(16.))
        .rounded(px(16.))
        .bg(alpha(ACCENT, 0.06))
        .border_1()
        .border_color(alpha(ACCENT, 0.15))
        .child(icon("circle-question-mark", 16., ACCENT))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_300))
                        .child(GUIDE_TITLE),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(GUIDE),
                ),
        )
}

fn toggle(view: &DiscordAlarmView, cx: &mut Cx) -> Div {
    card().child(
        div()
            .id("enabled-row")
            .flex()
            .items_center()
            .justify_between()
            .cursor_pointer()
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_enabled(cx)))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            // 기존 `h3.text-sm font-bold text-slate-200`
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_200))
                            .child("디스코드 알림 사용"),
                    )
                    .child(
                        div()
                            .mt(px(2.))
                            .text_size(px(12.))
                            .text_color(rgb(tw::SLATE_500))
                            .child("지정 단어 감지 시 디스코드 웹훅 메시지 발송"),
                    ),
            )
            .child(tinted_switch(
                "enabled-toggle".into(),
                view.enabled,
                true,
                ACCENT,
            ))
            .test_support(),
    )
}

fn webhook(view: &DiscordAlarmView, cx: &mut Cx) -> Div {
    let testing = view.testing;
    // 기존 `.section-label`은 대문자로 보인다
    card().child(label("link", "디스코드 WEBHOOK URL")).child(
        div().flex().gap(px(8.)).child(field(&view.url)).child(
            // 기존 테스트 단추는 어두운 단추 (`!bg-slate-800`)
            action_in(
                "test-webhook",
                if testing {
                    "보내는 중"
                } else {
                    "테스트"
                },
                Some("send"),
                tw::SLATE_800,
                tw::SLATE_700,
            )
            .when(testing, |d| d.opacity(0.5))
            .when(!testing, |d| {
                d.key_click()
                    .on_click(cx.listener(|this, _, window, cx| this.test(window, cx)))
            })
            .test_support(),
        ),
    )
}

fn target(index: usize, text: &'static str, on: bool, cx: &mut Cx) -> impl IntoElement + use<> {
    div()
        .id(("target", index))
        .flex()
        .items_center()
        .gap(px(6.))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_300))
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_target(index, cx)))
        .child(icon(
            if on { "square-check" } else { "square" },
            16.,
            if on { ACCENT } else { tw::SLATE_500 },
        ))
        .child(text)
        .test_support()
}

fn form(view: &DiscordAlarmView, cx: &mut Cx) -> Div {
    let [normal, club, shout] = view.targets;
    card()
        .child(label("tag", "디스코드 발송용 지정 단어 등록"))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(16.))
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.3))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(step("1) 감지 대상 선택 (다중 선택 가능)"))
                .child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(14.))
                        .child(target(0, "일반 대화 (나 포함)", normal, cx))
                        .child(target(1, "클럽 대화", club, cx))
                        .child(target(2, "외치기 대화", shout, cx)),
                )
                .child(step("2) 특정 보낸 사람 필터 (선택)"))
                .child(div().flex().child(field(&view.sender)))
                .child(step("3) 감지 단어 입력 및 등록"))
                .child(
                    div().flex().gap(px(8.)).child(field(&view.keyword)).child(
                        action("add-rule", "추가", None)
                            .key_click()
                            .on_click(cx.listener(|this, _, window, cx| this.add_rule(window, cx)))
                            .test_support(),
                    ),
                ),
        )
        .child(rules(view, cx))
}

fn rules(view: &DiscordAlarmView, cx: &mut Cx) -> impl IntoElement + use<> {
    let list = div().id("rule-list").flex().flex_col().gap(px(8.));
    let list = if view.rules.is_empty() {
        list.child(
            div()
                .py(px(24.))
                .flex()
                .justify_center()
                .rounded(px(12.))
                .bg(alpha(tw::WHITE, 0.05))
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_600))
                .child(NO_RULES),
        )
    } else {
        list.children(view.rules.iter().enumerate().map(|(i, r)| {
            // 기존 `.rule-card` + `renderRules()` 안쪽 모양
            let detail = |label: &'static str, value: String| {
                div().flex().child(label).child(
                    div()
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_300))
                        .child(value),
                )
            };
            div()
                .id(("rule", i))
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.25))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .hover(|s| {
                    s.border_color(alpha(tw::CYAN_400, 0.2))
                        .bg(alpha(tw::WHITE, 0.02))
                })
                .child(
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::CYAN_400))
                                .child(r.keyword.clone()),
                        )
                        .child(
                            div()
                                .id(("remove-rule", i))
                                .group("remove-rule")
                                .cursor_pointer()
                                .key_click()
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.remove_rule(i, cx)),
                                )
                                .child(
                                    icon("trash-2", 14., tw::SLATE_500)
                                        .group_hover("remove-rule", |s| {
                                            s.text_color(rgb(0xfb7185))
                                        }),
                                )
                                .test_support(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(16.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .child(detail("🎯 대상: ", r.targets_text()))
                        .child(detail("👤 발신인: ", r.sender_text())),
                )
                .test_support()
        }))
    };
    list.test_support()
}

pub fn render(
    view: &mut DiscordAlarmView,
    _: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let body = div()
        .id("main-scroll")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::PANEL)
        .flex()
        .flex_col()
        .gap(px(20.))
        .p(px(20.))
        .child(guide())
        .when_some(view.message.clone(), |d, (m, error)| {
            let color = if error {
                tw::AMBER_400
            } else {
                tw::EMERALD_400
            };
            d.child(
                crate::widgets::profile_message(
                    div()
                        .id("discord-message")
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(10.))
                        .bg(alpha(color, 0.1))
                        .text_size(px(12.))
                        .text_color(rgb(color)),
                    m,
                    cx,
                )
                .test_support(),
            )
        })
        .child(toggle(view, cx))
        .child(webhook(view, cx))
        .child(form(view, cx));
    div()
        .id("discord-alarm")
        .track_focus(&view.focus)
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .when(!crate::chat_log_status::is_ok(cx), |d| {
            d.child(crate::chat_log_status::banner())
        })
        .child(header())
        .child(body)
        .test_support()
}
