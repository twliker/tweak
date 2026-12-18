//! 환경 설정 › HUD › 알림 마우스 드래그 위치 설정 (기존 `#notification-position-settings-card`).
//! 편집 상태와 저장은 [`crate::notification_edit`]가 맡고, 여기서는 시작·저장·취소·초기화 단추와 상태만 보인다.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::SettingsView;
use super::view::{EditLook, edit_button};
use crate::notification_edit::{EditBoard, Status};
use crate::theme::{alpha, tw};
use crate::widgets::{heading, note};

fn badge(board: &EditBoard) -> (&'static str, u32) {
    if board.edit.is_some() {
        return (
            "편집 중 · 알림 도구에서도 저장·취소할 수 있습니다",
            tw::AMBER_400,
        );
    }
    match board.status {
        Status::Idle => ("대기 중", tw::SLATE_400),
        Status::Saved => ("✓ 위치 저장 완료", tw::EMERALD_400),
        Status::Reset => ("기본 위치로 초기화됨", tw::EMERALD_400),
    }
}

pub fn contents(el: Div, cx: &mut Context<SettingsView>) -> Div {
    let board = EditBoard::global(cx);
    let (text, color) = badge(board.read(cx));
    let editing = board.read(cx).edit.is_some();
    let error = board.read(cx).error.clone();
    // 기존 `updatePositionEditControls`: 다른 쪽 위치 편집 중이면 시작·초기화 단추를 끈다
    // (`button:disabled { opacity: .5 }`).
    let other = crate::hud_edit::editing(cx);
    let act = |id: &'static str,
               (name, label): (&'static str, &'static str),
               look: EditLook,
               work: fn(&mut EditBoard, &mut Context<EditBoard>)| {
        let board = board.clone();
        let locked = other && (id.ends_with("-start") || id.ends_with("-reset"));
        edit_button(id, name, label, look)
            .when(locked, |d| d.opacity(0.5))
            .when(!locked, |d| {
                d.on_click(move |_, _, cx| board.update(cx, work))
            })
            .test_support()
    };
    el.child(
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(heading(super::NOTIFICATION_SECTION))
            .child(
                div()
                    .id("notif-status")
                    .px(px(8.))
                    .py(px(2.))
                    .rounded_full()
                    .bg(alpha(tw::WHITE, 0.06))
                    .text_size(px(12.))
                    .text_color(rgb(color))
                    .child(text)
                    .test_support(),
            ),
    )
    .child(note(
        "위치 설정을 시작하면 게임 화면의 알림 영역(게임 진행, 버프 만료, 입장·사냥 안내, 독 알림)이 활성화되어 마우스로 원하는 위치로 자유롭게 드래그할 수 있습니다.",
    ))
    .child(
        div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .when(!editing, |d| {
                d.child(act("notif-start", ("crosshair", "위치 설정 시작"), EditLook::Start, EditBoard::start))
            })
            .when(editing, |d| {
                d.child(act("notif-save", ("check", "위치 저장 및 종료"), EditLook::Save, EditBoard::save))
                    .child(act("notif-cancel", ("x", "취소"), EditLook::Plain, EditBoard::cancel))
            })
            .child(act(
                "notif-reset",
                ("rotate-ccw", "기본 위치로 초기화"),
                EditLook::Plain,
                EditBoard::reset_saved,
            )
            .ml_auto()),
    )
    // 기존 편집 중 안내 (저장 및 적용이 잠긴 까닭)
    .when(editing, |d| {
        d.child(
            div()
                .id("notif-edit-guidance")
                .p(px(10.))
                .rounded(px(10.))
                .bg(alpha(tw::AMBER_500, 0.1))
                .border_1()
                .border_color(alpha(tw::AMBER_500, 0.3))
                .text_size(px(12.))
                .text_color(rgb(tw::AMBER_300))
                .child("알림 위치 편집을 마친 뒤 위치 저장 및 종료를 눌러 주세요. 편집 중에는 왼쪽의 저장 및 적용을 사용할 수 없습니다."),
        )
    })
    .children(error.map(|e| {
        div()
            .id("notif-error")
            .text_size(px(12.))
            .text_color(rgb(tw::AMBER_400))
            .child(e)
            .test_support()
    }))
}
