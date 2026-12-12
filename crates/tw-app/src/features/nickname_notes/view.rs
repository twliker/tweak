//! 닉네임 메모 창 그리기

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::nickname_notes as rules;

use super::{Mode, NicknameNotesView, notes};
use crate::theme::{alpha, tw};
use crate::widgets::{button, card, heading, note};
use crate::window_frame::{framed, window_header};

impl NicknameNotesView {
    fn content(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let body = match self.mode.clone() {
            Mode::List => self.list(cx).into_any_element(),
            Mode::Edit { fixed, .. } => self.editor(fixed, cx).into_any_element(),
        };
        div()
            .id("nickname-notes")
            .track_focus(&self.focus)
            .key_context("NicknameNotes")
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                if e.keystroke.key == "escape" {
                    this.cancel(window, cx);
                    cx.stop_propagation();
                }
            }))
            .size_full()
            .p(px(14.))
            .bg(rgb(0x0f0e1a))
            .text_color(rgb(tw::SLATE_200))
            .flex()
            .flex_col()
            .gap(px(10.))
            .overflow_y_scroll()
            .child(body)
            .into_any_element()
    }
}

impl Render for NicknameNotesView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.content(window, cx);
        framed(
            window_header("sticky-note", tw::VIOLET_500, tw::VIOLET_400, "닉네임 메모"),
            body,
        )
    }
}

impl NicknameNotesView {
    fn list(&self, cx: &mut Context<Self>) -> Div {
        let (server, all) = notes(cx);
        let list = rules::for_server(&all, server);
        let count = list.len();
        let items: Vec<_> = list
            .into_iter()
            .enumerate()
            .map(|(i, n)| {
                let name = n.nickname.clone();
                div()
                    .id(("note-item", i))
                    .p(px(10.))
                    .rounded(px(6.))
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.08))
                    .bg(alpha(tw::WHITE, 0.03))
                    .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .gap(px(4.))
                    .child(
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::WHITE))
                            .child(n.nickname),
                    )
                    .child(div().text_size(px(12.)).child(n.note))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.edit(Some(name.clone()), true, window, cx)
                    }))
                    .test_support()
            })
            .collect();
        card()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("notes-server")
                            .text_size(px(12.))
                            .child(format!("{} · {count}개", rules::server_name(server)))
                            .test_support(),
                    )
                    .child(
                        button("notes-close", "닫기", false)
                            .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                            .test_support(),
                    ),
            )
            .child(
                button("note-add", "메모 추가", true)
                    .on_click(cx.listener(|this, _, window, cx| this.edit(None, true, window, cx)))
                    .test_support(),
            )
            .when(count == 0, |d| {
                d.child(
                    div().id("notes-empty").child(note(
                        "이 서버에 저장한 메모가 없습니다. 채팅 닉네임을 우클릭하거나 메모 추가를 눌러 보세요.",
                    ))
                    .test_support(),
                )
            })
            .children(items)
    }

    fn editor(&self, fixed: Option<String>, cx: &mut Context<Self>) -> Div {
        let nickname = self.current_nickname(cx);
        let (rank, date, fresh) = crate::eta_levels::info(self.server, nickname.trim(), cx);
        let (info, date) = rules::info_lines(&nickname, rank, date.as_deref(), fresh);
        let field = |label: &'static str, child: AnyElement| {
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .child(label),
                )
                .child(child)
        };
        let name_field = match fixed {
            Some(name) => div()
                .id("note-nickname-fixed")
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::WHITE))
                .child(name)
                .test_support()
                .into_any_element(),
            None => Input::new(&self.nickname).into_any_element(),
        };
        card()
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(heading("닉네임 정보·메모"))
                    .child(note("개인 메모")),
            )
            .child(note(format!(
                "{} · 내 개인 메모",
                rules::server_name(self.server)
            )))
            .child(field("닉네임", name_field))
            .child(
                div()
                    .p(px(8.))
                    .rounded(px(6.))
                    .bg(alpha(tw::WHITE, 0.04))
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .id("note-info")
                            .text_size(px(12.))
                            .child(info)
                            .test_support(),
                    )
                    .child(
                        div()
                            .id("note-date")
                            .text_size(px(11.))
                            .text_color(rgb(tw::SLATE_400))
                            .child(date)
                            .test_support(),
                    ),
            )
            .child(field("메모", Input::new(&self.note).into_any_element()))
            .child(note(
                "닉네임 옆에는 짧게 표시하고, 마우스를 올리면 전체 내용을 보여 줍니다.",
            ))
            .when_some(self.error.clone(), |d, e| {
                d.child(
                    div()
                        .id("note-error")
                        .text_size(px(12.))
                        .text_color(rgb(0xf87171))
                        .child(e)
                        .test_support(),
                )
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        button("note-remove", "삭제", false)
                            .text_color(rgb(0xf87171))
                            .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx)))
                            .test_support(),
                    )
                    .child(
                        button("note-cancel", "취소", false)
                            .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx)))
                            .test_support(),
                    )
                    .child(
                        button("note-save", "저장", true)
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                            .test_support(),
                    ),
            )
    }
}
