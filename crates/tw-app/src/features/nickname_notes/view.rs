//! 닉네임 메모 창 그리기

use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::nickname_notes as rules;

use super::{Mode, NicknameNotesView, notes};
use crate::theme::{alpha, tw};
use crate::widgets::{ui_button, ui_button_danger};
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
            // 기존 `.nickname-note-dialog`: p-6, 짙은 남색 바탕, slate-300 글
            .size_full()
            .p(px(24.))
            .bg(rgb(0x0f121e))
            .text_color(rgb(tw::SLATE_300))
            .flex()
            .flex_col()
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

/// 기존 `.ui-input` (검은 40% 바탕, 흰 12% 테두리, 둥근 12)
fn ui_field() -> Div {
    div()
        .w_full()
        .px(px(12.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.12))
        .text_size(px(14.))
}

/// 기존 `label` (14px 이름 아래 8px 띄워 칸)
fn labeled(label: &'static str, child: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .text_size(px(14.))
        .child(label)
        .child(child)
}

fn help(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(20.))
        .child(text.into())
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
                // 기존 `.nickname-note-list-item`
                div()
                    .id(("note-item", i))
                    .px(px(16.))
                    .py(px(12.))
                    .rounded(px(12.))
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
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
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
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .id("notes-server")
                            .text_size(px(12.))
                            .child(format!("{} · {count}개", rules::server_name(server)))
                            .test_support(),
                    )
                    .child(
                        ui_button("notes-close", "닫기")
                            .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                            .test_support(),
                    ),
            )
            .child(
                ui_button("note-add", "메모 추가")
                    .w_full()
                    .on_click(cx.listener(|this, _, window, cx| this.edit(None, true, window, cx)))
                    .test_support(),
            )
            .when(count == 0, |d| {
                d.child(
                    div()
                        .id("notes-empty")
                        .child(help(
                            "이 서버에 저장한 메모가 없습니다. 채팅 닉네임을 우클릭하거나 메모 추가를 눌러 보세요.",
                        ))
                        .test_support(),
                )
            })
            .child(div().flex().flex_col().gap(px(8.)).children(items))
    }

    fn editor(&self, fixed: Option<String>, cx: &mut Context<Self>) -> Div {
        let nickname = self.current_nickname(cx);
        let (rank, date, fresh) = crate::eta_levels::info(self.server, nickname.trim(), cx);
        let (info, date) = rules::info_lines(&nickname, rank, date.as_deref(), fresh);
        // 기존: 채팅에서 연 닉네임은 읽기 전용 입력칸으로 보인다
        let name_field = match fixed {
            Some(name) => ui_field()
                .id("note-nickname-fixed")
                .child(name)
                .test_support()
                .into_any_element(),
            None => Input::new(&self.nickname)
                .text_size(px(14.))
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.4))
                .border_color(alpha(tw::WHITE, 0.12))
                .h(px(43.))
                .into_any_element(),
        };
        let danger = ui_button_danger("note-remove", "삭제");
        let primary = div()
            .id("note-save")
            .flex()
            .items_center()
            .justify_center()
            .min_h(px(38.))
            .px(px(14.))
            .py(px(8.))
            .rounded(px(12.))
            .bg(rgb(tw::PURPLE_600))
            .hover(|s| s.bg(rgb(tw::PURPLE_500)))
            .text_size(px(14.))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(rgb(tw::WHITE))
            .cursor_pointer()
            .child("저장");
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(16.))
                    .child(
                        div()
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::WHITE))
                            .child("닉네임 정보·메모"),
                    )
                    .child(
                        div()
                            .px(px(8.))
                            .py(px(4.))
                            .rounded(px(12.))
                            .bg(alpha(tw::WHITE, 0.03))
                            .border_1()
                            .border_color(alpha(tw::WHITE, 0.08))
                            .text_size(px(12.))
                            .child("개인 메모"),
                    ),
            )
            .child(help(format!(
                "{} · 내 개인 메모",
                rules::server_name(self.server)
            )))
            .child(labeled("닉네임", name_field))
            // 기존 `.ui-inset`
            .child(
                div()
                    .p(px(16.))
                    .rounded(px(12.))
                    .bg(alpha(tw::BLACK, 0.4))
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.08))
                    .child(
                        div()
                            .id("note-info")
                            .text_size(px(14.))
                            .child(info)
                            .test_support(),
                    )
                    .child(div().id("note-date").child(help(date)).test_support()),
            )
            .child(labeled(
                "메모",
                Textarea::new(&self.note)
                    .text_size(px(14.))
                    .text_color(rgb(tw::WHITE))
                    .rounded(px(12.))
                    .bg(alpha(tw::BLACK, 0.4))
                    .border_color(alpha(tw::WHITE, 0.12))
                    .h(px(85.)),
            ))
            .child(help(
                "닉네임 옆에는 짧게 표시하고, 마우스를 올리면 전체 내용을 보여 줍니다.",
            ))
            .when_some(self.error.clone(), |d, e| {
                d.child(
                    div()
                        .id("note-error")
                        .text_size(px(12.))
                        .text_color(rgb(tw::RED_400))
                        .child(e)
                        .test_support(),
                )
            })
            // 기존 `.note-actions`: 위 줄, 오른쪽 정렬
            .child(
                div()
                    .pt(px(16.))
                    .border_t_1()
                    .border_color(alpha(tw::WHITE, 0.08))
                    .flex()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        danger
                            .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx)))
                            .test_support(),
                    )
                    .child(
                        ui_button("note-cancel", "취소")
                            .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx)))
                            .test_support(),
                    )
                    .child(
                        primary
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                            .test_support(),
                    ),
            )
    }
}
