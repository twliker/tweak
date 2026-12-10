//! 지정 단어 알림 그리기.

use gpui_kit::component::input::Input;
use gpui_kit::component::slider::Slider;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::chat::channels::COLORS;
use tw_core::word_alarm::{
    DELETE_ALL, DELETE_ONE, GUIDE, NO_CONTEXT, NO_HISTORY, NO_KEYWORDS, context_time, row_time,
};

use super::{AlarmRow, Confirm, ContextRow, WordAlarmView, sound_name};
use crate::theme::{alpha, tw};
use crate::widgets::{icon, switch};

type Cx<'a> = Context<'a, WordAlarmView>;

fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(14.))
        .rounded(px(16.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
}

fn label(name: &str, text: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_300))
        .child(icon(name, 16., tw::INDIGO_400))
        .child(text)
}

fn header(cx: &mut Cx) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(12.))
        .child(
            div()
                .p(px(6.))
                .rounded(px(8.))
                .bg(alpha(tw::INDIGO_400, 0.1))
                .border_1()
                .border_color(alpha(tw::INDIGO_400, 0.2))
                .child(icon("bell-ring", 18., tw::INDIGO_400)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BLACK)
                        .child("지정 단어 알림"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child("Word Alarm Settings"),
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

fn guide() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(14.))
        .bg(alpha(tw::INDIGO_400, 0.06))
        .border_1()
        .border_color(alpha(tw::INDIGO_400, 0.15))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(icon("circle-question-mark", 16., tw::INDIGO_400))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_300))
                                .child("작동하지 않나요?"),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_500))
                                .child(GUIDE),
                        ),
                ),
        )
        .child(
            div()
                .id("guide-settings")
                .flex()
                .items_center()
                .justify_center()
                .gap(px(6.))
                .py(px(8.))
                .rounded(px(12.))
                .bg(alpha(tw::INDIGO_400, 0.1))
                .border_1()
                .border_color(alpha(tw::INDIGO_400, 0.2))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::INDIGO_400, 0.2)))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::INDIGO_300))
                .on_click(|_, _, cx| crate::chat_log_status::open_settings(cx))
                .child(icon("external-link", 14., tw::INDIGO_300))
                .child("환경설정 채팅로그 탭 바로가기")
                .test_support(),
        )
}

fn toggle_row(
    id: &'static str,
    title: &'static str,
    sub: &'static str,
    on: bool,
    enabled: bool,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(title),
                )
                .child(
                    div()
                        .mt(px(2.))
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(sub),
                ),
        )
        .child(switch(id.into(), on, enabled))
}

fn toggles(view: &WordAlarmView, cx: &mut Cx) -> Div {
    let enabled = view.profile.is_some();
    card()
        .child(
            toggle_row(
                "alarm-toggle",
                "지정 단어 알림 사용",
                "일반/클럽 채팅 중 지정한 단어 감지 시 알림",
                view.settings.enabled,
                enabled,
            )
            .id("alarm-row")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_enabled(cx)))
            .test_support(),
        )
        .child(div().h(px(1.)).bg(alpha(tw::WHITE, 0.05)))
        .child(
            toggle_row(
                "history-toggle",
                "대화 내용(5분 이력) 저장",
                "지정 단어 감지 전후 5분 동안의 대화 맥락 보관",
                view.settings.history,
                enabled,
            )
            .id("history-row")
            .on_click(cx.listener(|this, _, _, cx| this.toggle_history(cx)))
            .test_support(),
        )
}

fn keywords(view: &WordAlarmView, cx: &mut Cx) -> Div {
    let list = div()
        .id("keyword-list")
        .min_h(px(80.))
        .p(px(12.))
        .flex()
        .flex_wrap()
        .content_start()
        .gap(px(8.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.3))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .when(view.settings.keywords.is_empty(), |d| {
            d.child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(tw::SLATE_600))
                    .child(NO_KEYWORDS),
            )
        })
        .children(view.settings.keywords.iter().enumerate().map(|(i, k)| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .pl(px(10.))
                .pr(px(6.))
                .py(px(4.))
                .rounded(px(8.))
                .bg(alpha(tw::INDIGO_400, 0.15))
                .border_1()
                .border_color(alpha(tw::INDIGO_400, 0.3))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::INDIGO_300))
                .child(k.clone())
                .child(
                    div()
                        .id(("remove-keyword", i))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_keyword(i, cx)))
                        .child(icon("x", 14., tw::INDIGO_300))
                        .test_support(),
                )
        }))
        .test_support();
    card()
        .child(label("tag", "감지할 키워드 등록"))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .h(px(38.))
                        .px(px(12.))
                        .flex()
                        .items_center()
                        .rounded(px(12.))
                        .bg(alpha(tw::BLACK, 0.4))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.1))
                        .text_size(px(13.))
                        .child(Input::new(&view.keyword).appearance(false)),
                )
                .child(
                    div()
                        .id("add-keyword")
                        .px(px(16.))
                        .flex()
                        .items_center()
                        .rounded(px(12.))
                        .bg(rgb(tw::INDIGO_600))
                        .hover(|s| s.bg(rgb(tw::INDIGO_500)))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .on_click(cx.listener(|this, _, window, cx| this.add_keyword(window, cx)))
                        .child("추가")
                        .test_support(),
                ),
        )
        .child(list)
}

fn sound(view: &WordAlarmView, cx: &mut Cx) -> Div {
    let name = sound_name(&view.sounds, &view.sound);
    let picker = div()
        .relative()
        .flex_1()
        .child(
            div()
                .id("sound-select")
                .h(px(40.))
                .px(px(12.))
                .flex()
                .items_center()
                .justify_between()
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.4))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.1))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.sound_open = !this.sound_open;
                    cx.notify();
                }))
                .child(name)
                .child(icon("chevron-down", 14., tw::SLATE_400))
                .test_support(),
        )
        .when(view.sound_open, |d| {
            // 아래 카드보다 위에 그리고 누르게 한다.
            d.child(
                deferred(
                    div()
                        .id("sound-options")
                        .occlude()
                        .absolute()
                        .top(px(44.))
                        .left_0()
                        .right_0()
                        .max_h(px(220.))
                        .overflow_y_scroll()
                        .p(px(4.))
                        .rounded(px(12.))
                        .bg(rgb(0x111421))
                        .border_1()
                        .border_color(alpha(tw::INDIGO_400, 0.35))
                        .shadow_lg()
                        .children(view.sounds.iter().enumerate().map(|(i, s)| {
                            let file = s.file.clone();
                            let on = s.file == view.sound;
                            div()
                                .id(("sound", i))
                                .px(px(10.))
                                .py(px(7.))
                                .rounded(px(8.))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .when(on, |d| d.bg(rgb(tw::INDIGO_600)))
                                .when(!on, |d| d.hover(|s| s.bg(alpha(tw::INDIGO_400, 0.18))))
                                .on_click(
                                    cx.listener(move |this, _, _, cx| this.choose_sound(&file, cx)),
                                )
                                .child(s.name.clone())
                                .test_support()
                        }))
                        .test_support(),
                )
                .with_priority(1),
            )
        });
    card()
        .child(label("volume-2", "알림음 및 사운드 설정"))
        .child(
            div().flex().gap(px(8.)).items_center().child(picker).child(
                div()
                    .id("test-sound")
                    .size(px(40.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .bg(alpha(tw::INDIGO_600, 0.2))
                    .border_1()
                    .border_color(alpha(tw::INDIGO_500, 0.4))
                    .cursor_pointer()
                    .hover(|s| s.bg(rgb(tw::INDIGO_600)))
                    .on_click(cx.listener(|this, _, _, cx| this.test_sound(cx)))
                    .child(icon("play", 16., tw::INDIGO_400))
                    .test_support(),
            ),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_500))
                .child("알림음 볼륨")
                .child(
                    div()
                        .text_color(rgb(tw::INDIGO_400))
                        .child(format!("{}%", view.volume)),
                ),
        )
        .child(Slider::new(&view.volume_slider))
}

fn context_list(row: &AlarmRow, lines: &[ContextRow]) -> impl IntoElement + use<> {
    let list = div()
        .id(("context", row.id as usize))
        .max_h(px(240.))
        .overflow_y_scroll()
        .py(px(8.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.05));
    let offset = crate::recording::local();
    let list = if lines.is_empty() {
        list.child(
            div()
                .py(px(16.))
                .text_center()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_500))
                .child(NO_CONTEXT),
        )
    } else {
        list.children(lines.iter().map(|l| {
            let color = if l.color == COLORS.club {
                tw::CYAN_400
            } else {
                tw::SLATE_200
            };
            // 감지한 줄을 칠한다 (보낸이와 내용이 같으면)
            let trigger = l.sender == row.sender && l.message == row.message;
            div()
                .flex()
                .gap(px(6.))
                .px(px(12.))
                .py(px(3.))
                .text_size(px(12.))
                .when(trigger, |d| {
                    d.bg(alpha(tw::INDIGO_400, 0.2))
                        .border_y_1()
                        .border_color(alpha(tw::INDIGO_400, 0.3))
                })
                .child(
                    div()
                        .flex_none()
                        .text_color(rgb(tw::SLATE_600))
                        .child(context_time(offset, l.at)),
                )
                .child(
                    div()
                        .flex_none()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(color))
                        .child(format!("{} :", l.sender)),
                )
                .child(
                    div()
                        .min_w_0()
                        .text_color(rgb(color))
                        .child(l.message.clone()),
                )
        }))
    };
    list.test_support()
}

fn history(view: &WordAlarmView, cx: &mut Cx) -> Div {
    let offset = crate::recording::local();
    let list = div().flex().flex_col().gap(px(10.));
    let list = if view.rows.is_empty() {
        list.child(
            div()
                .id("history-empty")
                .p(px(32.))
                .rounded(px(16.))
                .bg(alpha(tw::WHITE, 0.05))
                .text_center()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_600))
                .child(NO_HISTORY)
                .test_support(),
        )
    } else {
        list.children(view.rows.iter().map(|row| {
            let id = row.id;
            let opened = view
                .opened
                .as_ref()
                .filter(|(o, _)| *o == id)
                .map(|(_, lines)| lines.as_slice());
            div()
                .flex()
                .flex_col()
                .rounded(px(14.))
                .bg(alpha(tw::SLATE_800, 0.4))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    div()
                        .id(("alarm", id as usize))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .p(px(12.))
                        .cursor_pointer()
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle_context(id, cx)))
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
                                        .font_weight(FontWeight::BLACK)
                                        .text_color(rgb(tw::SLATE_300))
                                        .child(
                                            StyledText::new(format!(
                                                "[{}] {} : {}",
                                                row.keyword, row.sender, row.message
                                            ))
                                            .with_highlights([(
                                                0..row.keyword.len() + 2,
                                                HighlightStyle {
                                                    color: Some(rgb(tw::INDIGO_400).into()),
                                                    ..Default::default()
                                                },
                                            )]),
                                        ),
                                )
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_500))
                                        .child(row_time(offset, row.at)),
                                ),
                        )
                        .child(
                            div()
                                .id(("delete-alarm", id as usize))
                                .p(px(4.))
                                .rounded(px(4.))
                                .cursor_pointer()
                                .hover(|s| s.bg(alpha(tw::RED_500, 0.1)))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.ask(Confirm::One(id), cx)
                                }))
                                .child(icon("trash", 14., tw::SLATE_500))
                                .test_support(),
                        )
                        .child(icon(
                            if opened.is_some() {
                                "chevron-up"
                            } else {
                                "chevron-down"
                            },
                            16.,
                            tw::SLATE_500,
                        ))
                        .test_support(),
                )
                .when_some(opened, |d, lines| d.child(context_list(row, lines)))
        }))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(label("clock", "감지 히스토리 (최근 24시간)"))
                .child(
                    div()
                        .id("clear-history")
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .px(px(10.))
                        .py(px(6.))
                        .rounded(px(12.))
                        .bg(alpha(tw::RED_500, 0.1))
                        .border_1()
                        .border_color(alpha(tw::RED_500, 0.1))
                        .cursor_pointer()
                        .hover(|s| s.bg(alpha(tw::RED_500, 0.2)))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::RED_400))
                        .on_click(cx.listener(|this, _, _, cx| this.ask(Confirm::All, cx)))
                        .child(icon("trash", 14., tw::RED_400))
                        .child("모두 비우기")
                        .test_support(),
                ),
        )
        .child(list)
}

fn confirm(c: Confirm, cx: &mut Cx) -> impl IntoElement + use<> {
    let text = match c {
        Confirm::One(_) => DELETE_ONE,
        Confirm::All => DELETE_ALL,
    };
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
        .flex()
        .items_center()
        .justify_center()
        .bg(alpha(tw::BLACK, 0.7))
        // 아래 칸으로 누르기가 새지 않게 막는다.
        .occlude()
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
                .border_color(alpha(tw::RED_500, 0.3))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .child(text),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            button("confirm-cancel", "취소", false)
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_cancel(cx)))
                                .test_support(),
                        )
                        .child(
                            button("confirm-ok", "삭제", true)
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_ok(cx)))
                                .test_support(),
                        ),
                ),
        )
        .test_support()
}

pub fn render(
    view: &mut WordAlarmView,
    window: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let lit = view.flash.lit(window);
    let body = div()
        .id("main-scroll")
        .track_scroll(&view.scroll)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(14.))
        .px(px(16.))
        .pb(px(20.))
        .child(guide())
        .when_some(view.message.clone(), |d, m| {
            d.child(
                div()
                    .id("word-message")
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(10.))
                    .bg(alpha(tw::AMBER_400, 0.1))
                    .text_size(px(12.))
                    .text_color(rgb(tw::AMBER_300))
                    .child(m)
                    .test_support(),
            )
        })
        .child(toggles(view, cx))
        .child(keywords(view, cx))
        .child(crate::highlight::paint(
            sound(view, cx),
            lit,
            tw::INDIGO_500,
        ))
        .child(history(view, cx))
        .test_support();
    let confirm = view.confirm.map(|c| confirm(c, cx));
    div()
        .id("word-alarm")
        .track_focus(&view.focus)
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key == "escape" {
                if this.confirm.is_some() {
                    this.confirm_cancel(cx);
                    cx.stop_propagation();
                } else if this.sound_open {
                    this.sound_open = false;
                    cx.notify();
                    cx.stop_propagation();
                } else {
                    window.remove_window();
                }
            }
        }))
        .child(header(cx))
        .when(!view.chat_log_ok, |d| {
            d.child(crate::chat_log_status::banner())
        })
        .child(body)
        .children(confirm)
        .test_support()
}
