//! 닉네임 메모 창 그리기

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::component::input::{Input, Textarea};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::nickname_notes as rules;

use super::{Mode, NicknameNotesView, notes};
use crate::theme::{alpha, tw};
use crate::widgets::{ui, ui_button, ui_button_danger};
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
            .bg(crate::theme::window_bg())
            .text_color(rgb(tw::SLATE_300))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .scrollbar_y(Tone::PANEL)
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
                ui::list_item(("note-item", i), false)
                    .child(ui::item_title(n.nickname))
                    .child(div().text_size(px(12.)).child(n.note))
                    .key_click()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.edit(Some(name.clone()), true, window, cx)
                    }))
                    .test_support()
            })
            .collect();
        // 기존 `#nickname-notes-panel`(`.ui-stack`): 채팅 창 안 대화상자라 제목·닫기를 따로 두었다.
        // TWeak은 창 머리에 제목과 닫기가 있으므로 서버 줄부터 보인다.
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                ui::card_header(
                    ui::description(rules::server_name(server))
                        .id("notes-server")
                        .test_support(),
                )
                .child(ui::chip("notes-count", format!("{count}개"), false)),
            )
            .child(
                ui::button("note-add", Some("plus"), "메모 추가", false, true)
                    .w_full()
                    .key_click().on_click(cx.listener(|this, _, window, cx| this.edit(None, true, window, cx)))
                    .test_support(),
            )
            // 기존 목록이 비면 `.ui-empty`(점선 상자)
            .when(count == 0, |d| {
                d.child(
                    ui::empty(
                        "이 서버에 저장한 메모가 없습니다. 채팅 닉네임을 우클릭하거나 메모 추가를 눌러 보세요.",
                    )
                    .id("notes-empty")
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
                .no_menu()
                .text_size(px(14.))
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.4))
                .border_color(alpha(tw::WHITE, 0.12))
                .h(px(43.))
                .into_any_element(),
        };
        let danger = ui_button_danger("note-remove", "삭제");
        let primary = ui::primary_button("note-save", None, "저장", false, true);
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
                    .child(ui::chip("note-chip", "개인 메모", false)),
            )
            .child(help(format!(
                "{} · 내 개인 메모",
                rules::server_name(self.server)
            )))
            .child(labeled("닉네임", name_field))
            // 기존 `.ui-inset`
            .child(
                ui::inset()
                    .gap(px(0.))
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
                    .no_menu()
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
                            .key_click()
                            .on_click(cx.listener(|this, _, window, cx| this.remove(window, cx)))
                            .test_support(),
                    )
                    .child(
                        ui_button("note-cancel", "취소")
                            .key_click()
                            .on_click(cx.listener(|this, _, window, cx| this.cancel(window, cx)))
                            .test_support(),
                    )
                    .child(
                        primary
                            .key_click()
                            .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                            .test_support(),
                    ),
            )
    }
}
