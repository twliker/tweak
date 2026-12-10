//! 사용자 지정 알림 그리기.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::slider::Slider;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::custom_alert::{CustomAlert, Kind, OFFSETS, offset_label};

use super::{CustomAlertView, SoundMenu};
use crate::features::word_alarm::{SoundItem, sound_name};
use crate::theme::{alpha, tw};
use crate::widgets::{icon, switch};

type Cx<'a> = Context<'a, CustomAlertView>;

fn pink_button(id: impl Into<ElementId>) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .rounded(px(12.))
        .bg(alpha(tw::PINK_500, 0.2))
        .border_1()
        .border_color(alpha(tw::PINK_500, 0.4))
        .cursor_pointer()
        .hover(|s| s.bg(alpha(tw::PINK_500, 0.3)))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::PINK_400))
}

fn header(view: &CustomAlertView, cx: &mut Cx) -> Div {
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
                .bg(alpha(tw::PINK_500, 0.1))
                .border_1()
                .border_color(alpha(tw::PINK_500, 0.2))
                .child(icon("megaphone", 18., tw::PINK_400)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BLACK)
                        .child("커스텀 알림"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child("Custom Alert"),
                ),
        )
        .child(div().flex_1())
        .when(view.form.is_none(), |d| {
            d.child(
                pink_button("add-btn")
                    .px(px(14.))
                    .py(px(8.))
                    .on_click(cx.listener(|this, _, window, cx| this.open_add(window, cx)))
                    .child(icon("plus", 16., tw::PINK_400))
                    .child("알림 추가")
                    .test_support(),
            )
        })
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

fn field_label(name: &str, text: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(4.))
        .text_size(px(10.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .child(icon(name, 14., tw::PINK_400))
        .child(text)
}

fn input_box(input: &Entity<InputState>) -> Div {
    div()
        .h(px(40.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .text_size(px(13.))
        .child(Input::new(input).appearance(false))
}

/// 소리 고르기 칸과 (열려 있으면) 목록. 목록은 아래 카드보다 위에 그리고 누르기를 막는다.
fn sound_picker(
    id: impl Into<ElementId>,
    menu: SoundMenu,
    current: &str,
    view: &CustomAlertView,
    cx: &mut Cx,
) -> Div {
    let open = view.sound_menu.as_ref() == Some(&menu);
    let sounds: Vec<SoundItem> = view.sounds.clone();
    let name = sound_name(&sounds, current);
    let current = current.to_string();
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .id(id)
                .h(px(40.))
                .px(px(12.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.4))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.1))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_300))
                .on_click(
                    cx.listener(move |this, _, _, cx| this.toggle_sound_menu(menu.clone(), cx)),
                )
                .child(div().truncate().child(name))
                .child(icon("chevron-down", 14., tw::SLATE_400))
                .test_support(),
        )
        .when(open, |d| {
            let options = div()
                .id("sound-options")
                .occlude()
                .absolute()
                .top(px(44.))
                .left_0()
                .w(px(240.))
                .max_h(px(240.))
                .overflow_y_scroll()
                .p(px(4.))
                .rounded(px(12.))
                .bg(rgb(0x111421))
                .border_1()
                .border_color(alpha(tw::PINK_500, 0.35))
                .shadow_lg()
                .children(sounds.into_iter().enumerate().map(|(i, s)| {
                    let on = s.file == current;
                    let file = s.file.clone();
                    div()
                        .id(("sound", i))
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .when(on, |d| d.bg(alpha(tw::PINK_500, 0.5)))
                        .when(!on, |d| d.hover(|s| s.bg(alpha(tw::PINK_500, 0.18))))
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_sound(&file, cx)))
                        .child(s.name)
                        .test_support()
                }))
                .test_support();
            d.child(deferred(options).with_priority(1))
        })
}

fn play_button(id: impl Into<ElementId>) -> Stateful<Div> {
    pink_button(id)
        .size(px(40.))
        .flex_none()
        .child(icon("play", 16., tw::PINK_400))
}

fn kind_tab(
    id: &'static str,
    kind: Kind,
    on: bool,
    name: &'static str,
    text: &'static str,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    div()
        .id(id)
        .flex_1()
        .py(px(10.))
        .flex()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .rounded(px(12.))
        .border_1()
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .when(on, |d| {
            d.bg(alpha(tw::PINK_500, 0.2))
                .border_color(alpha(tw::PINK_500, 0.5))
                .text_color(rgb(tw::PINK_400))
        })
        .when(!on, |d| {
            d.bg(alpha(tw::WHITE, 0.03))
                .border_color(alpha(tw::WHITE, 0.08))
                .text_color(rgb(tw::SLATE_500))
        })
        .on_click(cx.listener(move |this, _, _, cx| this.set_kind(kind, cx)))
        .child(icon(
            name,
            16.,
            if on { tw::PINK_400 } else { tw::SLATE_500 },
        ))
        .child(text)
        .test_support()
}

fn offsets_row(offsets: [bool; 5], cx: &mut Cx) -> Div {
    div()
        .flex()
        .justify_between()
        .px(px(16.))
        .py(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .children(OFFSETS.iter().enumerate().map(|(i, &o)| {
            let on = offsets[i];
            div()
                .id(("offset", i))
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .text_color(rgb(if on { tw::SLATE_200 } else { tw::SLATE_400 }))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_offset(i, cx)))
                .child(
                    div()
                        .size(px(16.))
                        .rounded(px(4.))
                        .border_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| {
                            d.bg(rgb(tw::PINK_500))
                                .border_color(rgb(tw::PINK_500))
                                .child(icon("check", 12., tw::WHITE))
                        })
                        .when(!on, |d| d.border_color(alpha(tw::WHITE, 0.3))),
                )
                .child(offset_label(o))
                .test_support()
        }))
}

fn column(label: Div, body: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .flex_1()
        .child(label)
        .child(body)
}

fn form(view: &CustomAlertView, cx: &mut Cx) -> Option<Div> {
    let (edit, draft) = view.form.clone()?;
    let when_input = match draft.kind {
        Kind::Daily => column(
            field_label("clock", "목표 시각 (HH:MM)"),
            input_box(&view.time),
        ),
        Kind::Hourly => column(field_label("clock", "매시 몇 분"), input_box(&view.minute)),
    };
    let volume = draft.volume;
    let preview_sound = draft.sound.clone();
    let preview_label = view.message_input.read(cx).value().trim().to_string();
    let sound_row = div()
        .flex()
        .gap(px(6.))
        .child(sound_picker(
            "form-sound",
            SoundMenu::Form,
            &draft.sound,
            view,
            cx,
        ))
        .child(
            play_button("form-preview")
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.preview(&preview_sound, volume, &preview_label, cx)
                }))
                .test_support(),
        );
    let volume_box = div()
        .h(px(40.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .child(div().flex_1().child(Slider::new(&view.form_volume)));
    let volume_label = div()
        .flex()
        .justify_between()
        .child(field_label("volume-2", "알림 볼륨"))
        .child(
            div()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::PINK_400))
                .child(format!("{volume}%")),
        );
    let buttons = div()
        .flex()
        .gap(px(8.))
        .h(px(40.))
        .child(
            div()
                .id("form-cancel")
                .px(px(16.))
                .flex()
                .items_center()
                .rounded(px(12.))
                .bg(alpha(tw::WHITE, 0.05))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.1))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .on_click(cx.listener(|this, _, _, cx| this.cancel_form(cx)))
                .child("취소")
                .test_support(),
        )
        .child(
            pink_button("form-save")
                .px(px(16.))
                .on_click(cx.listener(|this, _, window, cx| this.save(window, cx)))
                .child(if edit.is_some() { "수정" } else { "저장" })
                .test_support(),
        );
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(14.))
            .p(px(20.))
            .border_b_1()
            .border_color(alpha(tw::PINK_500, 0.1))
            .bg(alpha(tw::WHITE, 0.02))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::PINK_400))
                    .child(icon("bell", 16., tw::PINK_400))
                    .child(if edit.is_some() {
                        "알림 수정하기"
                    } else {
                        "새 알림 설정"
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(kind_tab(
                        "tab-daily",
                        Kind::Daily,
                        draft.kind == Kind::Daily,
                        "calendar-clock",
                        "매일 특정 시각",
                        cx,
                    ))
                    .child(kind_tab(
                        "tab-hourly",
                        Kind::Hourly,
                        draft.kind == Kind::Hourly,
                        "repeat",
                        "매시 특정 분",
                        cx,
                    )),
            )
            .child(div().flex().gap(px(16.)).child(when_input).child(column(
                field_label("message-square", "알림 메시지"),
                input_box(&view.message_input),
            )))
            .child(column(
                field_label("bell-ring", "알림 시점 (중복 선택 가능)"),
                offsets_row(draft.offsets, cx),
            ))
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap(px(12.))
                    .child(
                        column(field_label("music", "알림 사운드"), sound_row)
                            .flex_none()
                            .w(px(190.)),
                    )
                    .child(column(volume_label, volume_box))
                    .child(buttons),
            ),
    )
}

fn icon_button(id: impl Into<ElementId>, name: &str, hover: u32) -> Stateful<Div> {
    div()
        .id(id)
        .p(px(8.))
        .rounded(px(10.))
        .cursor_pointer()
        .hover(move |s| s.bg(alpha(hover, 0.1)))
        .child(icon(name, 16., tw::SLATE_400))
}

fn card_title(alert: &CustomAlert) -> Div {
    let (kind_icon, kind_color, badge) = if alert.kind == Kind::Hourly {
        ("repeat", tw::PURPLE_400, "매시 반복")
    } else {
        ("calendar-clock", tw::BLUE_400, "매일 반복")
    };
    let message = if alert.message.is_empty() {
        div()
            .italic()
            .text_color(rgb(tw::SLATE_600))
            .child("메시지 없음")
    } else {
        div()
            .text_color(rgb(tw::SLATE_200))
            .child(alert.message.clone())
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(icon(kind_icon, 16., kind_color))
                .child(
                    div()
                        .text_size(px(16.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::PINK_400))
                        .child(alert.time_text()),
                )
                .child(
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(8.))
                        .bg(alpha(kind_color, 0.1))
                        .border_1()
                        .border_color(alpha(kind_color, 0.2))
                        .text_size(px(9.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(kind_color))
                        .child(badge),
                ),
        )
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(10.))
                .pl(px(26.))
                .child(message.text_size(px(14.)).font_weight(FontWeight::BOLD))
                .child(
                    div()
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(8.))
                        .bg(alpha(tw::PINK_500, 0.1))
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::PINK_400))
                        .child(alert.offsets_text()),
                ),
        )
}

fn card(
    index: usize,
    alert: &CustomAlert,
    view: &CustomAlertView,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let id = alert.id.clone();
    let (edit_id, toggle_id, remove_id) = (id.clone(), id.clone(), id.clone());
    let volume = view.card_volume(&id, cx).unwrap_or(alert.volume());
    let sound = alert.sound().to_string();
    let preview_sound = sound.clone();
    let preview_label = alert.message.clone();
    let slider = view.card_volumes.get(&id).map(|(s, _)| s.clone());
    let actions = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            icon_button(("edit", index), "pencil", tw::PINK_500)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.open_edit(&edit_id, window, cx)),
                )
                .test_support(),
        )
        .child(
            switch(
                format!("toggle-{index}").into(),
                alert.enabled,
                view.profile.is_some(),
            )
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_enabled(&toggle_id, cx)))
            .test_support(),
        )
        .child(
            icon_button(("remove", index), "trash", tw::RED_500)
                .on_click(cx.listener(move |this, _, _, cx| this.ask_remove(&remove_id, cx)))
                .test_support(),
        );
    let volume_box = div()
        .w(px(176.))
        .h(px(40.))
        .px(px(12.))
        .flex()
        .items_center()
        .gap(px(8.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(icon("volume-2", 16., tw::PINK_400))
        .children(slider.map(|s| div().flex_1().child(Slider::new(&s))))
        .child(
            div()
                .w(px(34.))
                .text_right()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::PINK_400))
                .child(format!("{volume}%")),
        );
    div()
        .id(("alert", index))
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(16.))
        .rounded(px(16.))
        .bg(alpha(tw::SLATE_800, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .when(!alert.enabled, |d| d.opacity(0.5))
        .child(
            div()
                .flex()
                .justify_between()
                .items_start()
                .child(card_title(alert))
                .child(actions),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(14.))
                .pt(px(12.))
                .border_t_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(sound_picker(
                    ("card-sound", index),
                    SoundMenu::Card(id),
                    &sound,
                    view,
                    cx,
                ))
                .child(volume_box)
                .child(
                    play_button(("card-preview", index))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.preview(&preview_sound, volume, &preview_label, cx)
                        }))
                        .test_support(),
                ),
        )
        .test_support()
}

fn empty() -> impl IntoElement + use<> {
    div()
        .id("empty")
        .flex()
        .flex_col()
        .items_center()
        .gap(px(12.))
        .py(px(80.))
        .child(icon("clock", 48., tw::SLATE_700))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child("등록된 커스텀 알림이 없습니다"),
        )
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_600))
                .child("[알림 추가] 버튼으로 새 알림을 만드세요"),
        )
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
                        .child("해당 알림을 삭제하시겠습니까?"),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(8.))
                        .child(
                            button("confirm-cancel", "취소", false)
                                .on_click(cx.listener(|this, _, _, cx| this.cancel_remove(cx)))
                                .test_support(),
                        )
                        .child(
                            button("confirm-ok", "삭제", true)
                                .on_click(cx.listener(|this, _, _, cx| this.confirm_remove(cx)))
                                .test_support(),
                        ),
                ),
        )
        .test_support()
}

pub fn render(view: &mut CustomAlertView, _: &mut Window, cx: &mut Cx) -> impl IntoElement + use<> {
    let alerts = view.alerts.clone();
    let list = div()
        .id("alert-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .p(px(24.))
        .flex()
        .flex_col()
        .gap(px(16.))
        .when(alerts.is_empty(), |d| d.child(empty()))
        .children(alerts.iter().enumerate().map(|(i, a)| card(i, a, view, cx)))
        .test_support();
    let message = view.message.clone();
    let form = form(view, cx);
    let confirm = view.confirm_remove.is_some().then(|| confirm(cx));
    div()
        .id("custom-alert")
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
            // 열린 목록 → 확인 창 → 편집 칸 → 창 차례로 닫는다.
            if this.sound_menu.is_some() {
                this.sound_menu = None;
                cx.notify();
            } else if this.confirm_remove.is_some() {
                this.cancel_remove(cx);
            } else if this.form.is_some() {
                this.cancel_form(cx);
            } else {
                window.remove_window();
                return;
            }
            cx.stop_propagation();
        }))
        .child(header(view, cx))
        .when_some(message, |d, m| {
            d.child(
                div()
                    .id("alert-message")
                    .mx(px(16.))
                    .mt(px(10.))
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
        .children(form)
        .child(list)
        .children(confirm)
        .test_support()
}
