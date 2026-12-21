//! 집중 대화방 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::component::input::{self, Input};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::chat_feed::{Channel, ChatItem, format_timestamp};
use tw_core::focused_chat::{NO_TARGET_HELP, channel_label, empty_state};

use super::{Field, FocusedChatView};
use crate::features::nickname_notes::Badges;
use crate::theme::{alpha, tw};
use crate::widgets::{TipExt as _, icon};
use tw_store::chat_look::ChatLook;

type Cx<'a> = Context<'a, FocusedChatView>;

/// 기존 `.icon-button`: 올리면 그림 흰색 + 빨강 바탕(닫기), `.panel-toggle`은 보라 바탕
fn icon_button(id: &'static str, name: &str) -> Stateful<Div> {
    let panel = id == "panel-toggle";
    div()
        .id(id)
        .group(id)
        .size(px(34.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .bg(alpha(tw::WHITE, 0.04))
        .cursor_pointer()
        .hover(move |s| {
            if panel {
                s.bg(alpha(0x7c3aed, 0.2))
                    .border_color(alpha(tw::PURPLE_500, 0.4))
            } else {
                s.bg(alpha(tw::RED_500, 0.18))
                    .border_color(alpha(tw::RED_500, 0.35))
            }
        })
        .child(icon(name, 18., tw::SLATE_300).group_hover(id, |s| s.text_color(rgb(tw::WHITE))))
}

fn header(view: &FocusedChatView, cx: &mut Cx) -> Stateful<Div> {
    div()
        .id("window-header")
        .window_control_area(WindowControlArea::Drag)
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(14.))
        .py(px(12.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(
            div()
                .size(px(38.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .bg(alpha(tw::EMERALD_400, 0.1))
                .border_1()
                .border_color(alpha(tw::EMERALD_400, 0.25))
                .child(icon("messages-square", 20., tw::EMERALD_400)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::WHITE))
                        .child("집중 대화방"),
                )
                .child(
                    div()
                        .id("room-status")
                        .mt(px(3.))
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .truncate()
                        .child(view.room.status())
                        .test_support(),
                ),
        )
        .child(
            icon_button(
                "panel-toggle",
                if view.collapsed {
                    "chevron-down"
                } else {
                    "chevron-up"
                },
            )
            .occlude()
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.toggle_panel(cx)))
            .tip(if view.collapsed {
                "닉네임 설정 펼치기"
            } else {
                "닉네임 설정 접기"
            })
            .test_support(),
        )
        .child(
            icon_button("close", "x")
                .occlude()
                .key_click()
                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                .tip("닫기")
                .test_support(),
        )
}

/// 자동 완성 목록
fn suggestions(
    view: &FocusedChatView,
    field: Field,
    cx: &mut Cx,
) -> Option<impl IntoElement + use<>> {
    let list = view.suggestions(field, cx);
    let picker = match field {
        Field::Me => view.me_picker,
        Field::Target => view.target_picker,
    };
    if !picker.visible(list.len()) {
        return None;
    }
    let active = picker.chosen(list.len());
    let name = match field {
        Field::Me => "me-suggestions",
        Field::Target => "target-suggestions",
    };
    let scroll = match field {
        Field::Me => &view.me_list,
        Field::Target => &view.target_list,
    };
    Some(
        div()
            .id(name)
            .track_scroll(scroll)
            .occlude()
            .absolute()
            .top(px(46.))
            .left_0()
            .right_0()
            .max_h(px(180.))
            .overflow_y_scroll()
            .scrollbar_for(scroll, Tone::FOCUSED_CHAT)
            .p(px(5.))
            .rounded(px(12.))
            .border_1()
            .border_color(alpha(tw::PURPLE_500, 0.35))
            .bg(rgb(0x111421))
            // 기존 `.autocomplete-menu` `0 12px 28px` 검정 .5
            .shadow(vec![crate::theme::css_shadow(12., 28., 0., 0, 0.5)])
            .children(list.into_iter().enumerate().map(move |(i, value)| {
                let on = active == Some(i);
                div()
                    .id((name, i))
                    .px(px(10.))
                    .py(px(9.))
                    .rounded(px(8.))
                    .text_size(px(13.))
                    .cursor_pointer()
                    .text_color(rgb(if on { tw::WHITE } else { tw::SLATE_300 }))
                    .when(on, |d| {
                        // 기존 `.autocomplete-option.active`: 안쪽 1px 흰 테 .16
                        d.bg(rgb(tw::VIOLET_600))
                            .shadow(vec![crate::theme::css_inset(
                                0.,
                                0.,
                                0.,
                                1.,
                                tw::WHITE,
                                0.16,
                            )])
                    })
                    .when(!on, |d| {
                        d.hover(|s| s.bg(alpha(tw::PURPLE_500, 0.18)).text_color(rgb(tw::WHITE)))
                    })
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(move |this, _, window, cx| {
                            cx.stop_propagation();
                            this.choose(field, i, window, cx);
                        }),
                    )
                    .child(value)
                    .test_support()
            }))
            .test_support(),
    )
}

fn field_group(
    view: &FocusedChatView,
    field: Field,
    label: &'static str,
    hint: &'static str,
    button: &'static str,
    cx: &mut Cx,
) -> Div {
    let (input, button_id) = match field {
        Field::Me => (&view.me, "save-self"),
        Field::Target => (&view.target, "add-target"),
    };
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .mb(px(7.))
                .ml(px(2.))
                .flex()
                .gap(px(4.))
                .text_size(px(12.))
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_300))
                        .child(label),
                )
                .child(div().text_color(rgb(tw::SLATE_400)).child(hint)),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    div()
                        .relative()
                        .flex_1()
                        .min_w_0()
                        .child(
                            // 기존 `.nickname-input:focus`: #a855f7 테두리, 보라 .12 띠 3px
                            crate::widgets::FocusLook::border(rgb(tw::PURPLE_500))
                                .ring(3., alpha(tw::PURPLE_500, 0.12))
                                .when_focused(
                                    div()
                                        .h(px(40.))
                                        .px(px(12.))
                                        .flex()
                                        .items_center()
                                        .rounded(px(12.))
                                        .border_1()
                                        .border_color(alpha(tw::WHITE, 0.1))
                                        .bg(alpha(tw::BLACK, 0.4))
                                        .text_size(px(14.))
                                        .child(
                                            Input::new(input).no_menu().appearance(false).px_0(),
                                        ),
                                    input,
                                    cx,
                                ),
                        )
                        // 아래 말풍선 목록보다 위에 그리고 누르게 한다.
                        .children(
                            suggestions(view, field, cx).map(|m| deferred(m).with_priority(1)),
                        ),
                )
                .child(
                    div()
                        .id(button_id)
                        .h(px(40.))
                        .px(px(16.))
                        .flex()
                        .items_center()
                        .rounded(px(12.))
                        .bg(rgb(tw::VIOLET_600))
                        // 기존 `.add-button:hover`: a855f7 + 보라 빛
                        .hover(|s| {
                            s.bg(rgb(tw::PURPLE_500)).shadow(vec![BoxShadow {
                                color: alpha(tw::PURPLE_500, 0.25).into(),
                                offset: point(px(0.), px(0.)),
                                blur_radius: px(16.),
                                spread_radius: px(0.),
                                inset: false,
                            }])
                        })
                        .cursor_pointer()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::WHITE))
                        .key_click()
                        .on_click(
                            cx.listener(move |this, _, window, cx| this.submit(field, window, cx)),
                        )
                        .child(button)
                        .test_support(),
                ),
        )
}

fn target_chips(view: &FocusedChatView, cx: &mut Cx) -> Div {
    let row = div()
        .mt(px(10.))
        .flex_shrink_0()
        .min_h(px(30.))
        .flex()
        .flex_wrap()
        .items_center()
        .gap(px(7.));
    if view.room.targets.is_empty() {
        return row.child(
            div()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child(NO_TARGET_HELP),
        );
    }
    row.children(view.room.targets.iter().enumerate().map(|(i, target)| {
        let name = target.clone();
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(11.))
            .pr(px(9.))
            .py(px(6.))
            .rounded_full()
            .border_1()
            .border_color(alpha(tw::EMERALD_400, 0.25))
            .bg(alpha(tw::EMERALD_400, 0.1))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            // 기존 `.target-chip`·`.remove-target`: #a7f3d0
            .text_color(rgb(0xa7f3d0))
            .child(div().truncate().child(target.clone()))
            .child(
                div()
                    .id(("remove-target", i))
                    .cursor_pointer()
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_target(&name, cx)))
                    .tip(format!("{target} 제거"))
                    .child(icon("x", 14., 0xa7f3d0))
                    .test_support(),
            )
    }))
}

fn settings_panel(view: &FocusedChatView, cx: &mut Cx) -> Div {
    div()
        .p(px(14.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .bg(alpha(0x141423, 0.75))
        .child(field_group(
            view,
            Field::Me,
            "내 닉네임",
            "· 오른쪽 노란 말풍선",
            "저장",
            cx,
        ))
        .child(
            div()
                .mt(px(12.))
                .pt(px(12.))
                .border_t_1()
                .border_color(alpha(tw::WHITE, 0.08))
                .child(field_group(
                    view,
                    Field::Target,
                    "대화 상대",
                    "· 여러 명 등록 가능",
                    "추가",
                    cx,
                ))
                .child(target_chips(view, cx)),
        )
}

/// 기존 `.channel`·`.channel-{종류}`: (글색, 테두리·바탕 색, 테두리 투명도, 바탕 투명도)
fn channel_paint(channel: Channel) -> (u32, u32, f32, f32) {
    match channel {
        Channel::Team => (0x93c5fd, 0x3b82f6, 0.25, 0.12),
        Channel::Club => (0x86efac, 0x22c55e, 0.25, 0.12),
        Channel::Whisper => (0xf0abfc, 0xd946ef, 0.25, 0.12),
        Channel::General => (0xd1d5db, 0x94a3b8, 0.2, 0.1),
        _ => (0xcbd5e1, 0x94a3b8, 0.2, 0.1),
    }
}

/// 에타 배지·메모 배지 (기존 `eta-badge`·`nicknameNotes.appendBadge`)
fn badges_of(
    index: usize,
    item: &ChatItem,
    badges: &Badges,
    look: &ChatLook,
) -> (Option<Div>, Option<AnyElement>) {
    if item.channel == Channel::System || item.sender.is_empty() {
        return (None, None);
    }
    let eta = badges
        .level(&item.sender)
        .filter(|_| !look.compact)
        .map(|l| {
            let c = look.eta_color(l as i64).and_then(|c| {
                c.strip_prefix('#')
                    .and_then(|h| u32::from_str_radix(h, 16).ok())
            });
            div()
                .h(px(18.))
                .px(px(6.))
                .flex()
                .items_center()
                .rounded(px(5.))
                .border_1()
                .text_size(px(10.))
                .font_weight(FontWeight::EXTRA_BOLD)
                // 기존 `.eta-badge`: 흰 글·보라→파랑 그라데이션. 에타 색을 켜면 그 색 글·#..18 바탕·그 색 테두리.
                .map(|d| match c {
                    Some(c) => d
                        .text_color(rgb(c))
                        .bg(alpha(c, 0x18 as f32 / 255.))
                        .border_color(rgb(c)),
                    None => d
                        .text_color(rgb(tw::WHITE))
                        .border_color(alpha(tw::WHITE, 0.13))
                        .bg(linear_gradient(
                            135.,
                            linear_color_stop(rgb(0xa855f7), 0.),
                            linear_color_stop(rgb(0x3b82f6), 1.),
                        )),
                })
                .child(format!(
                    "에타 {}",
                    tw_core::tools::eta_ranking::number_text(l)
                ))
        });
    let note = badges.note(&item.sender).map(|text| {
        let name = item.sender.clone();
        let tip = text.to_string();
        div()
            .id(("note-badge", index))
            .max_w(px(130.))
            .truncate()
            .px(px(6.))
            .rounded(px(5.))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.2))
            .bg(alpha(tw::WHITE, 0.06))
            .text_size(px(11.))
            .text_color(rgb(tw::SLATE_300))
            .cursor_pointer()
            .child(tw_core::nickname_notes::badge_text(
                text,
                look.notes_compact,
            ))
            .tooltip(move |window, cx| {
                gpui_kit::component::tooltip::Tooltip::new(tip.clone()).build(window, cx)
            })
            .key_click()
            .on_click({
                let name = name.clone();
                move |_, _, cx| crate::features::nickname_notes::open_note(&name, cx)
            })
            // 기존 `[data-note-nickname]` 우클릭도 정보·메모를 연다.
            .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                crate::features::nickname_notes::open_note(&name, cx)
            })
            .test_support()
            .into_any_element()
    });
    (eta, note)
}

fn bubble(
    index: usize,
    item: &ChatItem,
    mine: bool,
    badges: &Badges,
    look: &ChatLook,
) -> impl IntoElement + use<> {
    let paint = channel_paint(item.channel);
    let (eta, note) = badges_of(index, item, badges, look);
    let name = item.sender.clone();
    let meta = div()
        .flex()
        .items_center()
        .gap(px(5.))
        .mb(px(3.))
        .child(
            div()
                // 기존 `.sender` 12px 800 #e2e8f0, 내 글 `.self .sender` #fde047
                .text_size(px(12.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .truncate()
                .text_color(rgb(if mine { 0xfde047 } else { tw::SLATE_200 }))
                .id(("sender", index))
                .on_mouse_down(MouseButton::Right, move |_, _, cx| {
                    crate::features::nickname_notes::open_note(&name, cx)
                })
                .tip("우클릭: 정보·메모")
                .child(item.sender.clone()),
        )
        .child(
            div()
                .h(px(18.))
                .px(px(6.))
                .flex()
                .items_center()
                .rounded(px(5.))
                .border_1()
                .border_color(alpha(paint.1, paint.2))
                .bg(alpha(paint.1, paint.3))
                .text_size(px(10.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(paint.0))
                .child(channel_label(item.channel)),
        )
        .children(eta)
        .children(note);
    let body = div()
        .min_w_0()
        .px(px(10.))
        .py(px(8.))
        .border_1()
        .text_size(px(14.))
        .line_height(rems(1.4))
        .when(mine, |d| {
            d.bg(rgb(tw::YELLOW_400))
                .border_color(alpha(tw::YELLOW_400, 0.65))
                .text_color(rgb(0x1f2937))
                .rounded_tl(px(13.))
                .rounded_tr(px(4.))
                .rounded_b(px(13.))
        })
        .when(!mine, |d| {
            d.bg(alpha(0x1e233c, 0.78))
                .border_color(alpha(tw::WHITE, 0.08))
                .text_color(rgb(0xf8fafc))
                .rounded_tl(px(4.))
                .rounded_tr(px(13.))
                .rounded_b(px(13.))
        })
        // 기존 `.bubble { user-select: text }`: 말풍선 글만 끌어 고르고 Ctrl+C로 복사한다.
        .child(crate::widgets::selectable::text(
            ("bubble-text", index),
            item.message.clone(),
        ));
    let time = div()
        .flex_none()
        .pb(px(1.))
        .text_size(px(11.))
        .text_color(rgb(tw::SLATE_500))
        .child(format_timestamp(&item.timestamp));
    let line = div()
        .flex()
        .items_end()
        .gap(px(6.))
        .min_w_0()
        .when(mine, |d| d.flex_row_reverse())
        .child(body)
        .when(!look.compact, |d| d.child(time));
    div()
        .id(("message", index))
        .flex()
        .py(px(6.))
        .px(px(2.))
        .when(mine, |d| d.justify_end())
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .max_w(relative(0.82))
                .when(mine, |d| d.items_end())
                .when(!mine, |d| d.items_start())
                .child(meta)
                .child(line),
        )
        .test_support()
}

fn empty(has_targets: bool) -> impl IntoElement + use<> {
    let (name, title, text) = empty_state(has_targets);
    div()
        .id("empty")
        .size_full()
        .min_h(px(260.))
        .flex()
        .items_center()
        .justify_center()
        .p(px(30.))
        .child(
            div()
                .max_w(px(300.))
                .p(px(24.))
                .flex()
                .flex_col()
                .items_center()
                .rounded(px(24.))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.08))
                .bg(alpha(tw::WHITE, 0.03))
                .child(
                    div()
                        .size(px(48.))
                        .mb(px(14.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(16.))
                        .bg(alpha(tw::EMERALD_400, 0.1))
                        .child(icon(name, 22., tw::EMERALD_400)),
                )
                .child(
                    div()
                        .mb(px(8.))
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::WHITE))
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_center()
                        .line_height(rems(1.6))
                        .text_color(rgb(tw::SLATE_300))
                        .child(text),
                ),
        )
        .test_support()
}

/// 지금 키가 들어가는 칸
fn focused_field(view: &FocusedChatView, window: &Window, cx: &App) -> Option<Field> {
    if view.me.read(cx).focus_handle(cx).is_focused(window) {
        Some(Field::Me)
    } else if view.target.read(cx).focus_handle(cx).is_focused(window) {
        Some(Field::Target)
    } else {
        None
    }
}

fn picker_action(this: &mut FocusedChatView, key: &str, window: &mut Window, cx: &mut Cx) {
    if let Some(field) = focused_field(this, window, cx)
        && this.picker_key(field, key, window, cx)
    {
        cx.stop_propagation();
    }
}

pub fn render(
    view: &mut FocusedChatView,
    window: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    crate::widgets::note_focus(window, cx);
    if view.grip.active() {
        window.request_animation_frame();
        use super::{HEIGHT_KEY, MAX_SIZE, MIN_SIZE, WIDTH_KEY};
        use crate::resize_grip::Step;
        match view
            .grip
            .step(window.scale_factor(), MIN_SIZE, MAX_SIZE, cx)
        {
            Step::Moved((w, h)) => window.resize(size(px(w), px(h))),
            Step::Released((w, h)) => {
                window.resize(size(px(w), px(h)));
                cx.defer(move |cx| {
                    let ds = crate::device_settings::DeviceSettings::set;
                    let _ = ds(cx, WIDTH_KEY, Some(serde_json::json!(w)));
                    let _ = ds(cx, HEIGHT_KEY, Some(serde_json::json!(h)));
                });
            }
            Step::Idle => {}
        }
    }
    let bounds = window.viewport_size();
    let grip_size = (f32::from(bounds.width), f32::from(bounds.height));
    view.anchor.begin(&view.scroll, window);
    let items = view.visible().to_vec();
    view.anchor
        .drawn(items.iter().map(|i| i.seq).collect(), window);
    let badges = Badges::gather(cx);
    let look = crate::chat_board::ChatBoard::global(cx)
        .read(cx)
        .look
        .clone();
    let has_targets = !view.room.targets.is_empty();
    let messages = div()
        .id("message-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&view.scroll)
        .scrollbar_for(&view.scroll, Tone::FOCUSED_CHAT)
        .px(px(12.))
        .pt(px(6.))
        .pb(px(20.))
        .flex()
        .flex_col()
        .when(items.is_empty(), |d| d.child(empty(has_targets)))
        .children(items.iter().enumerate().map(|(i, item)| {
            bubble(
                i,
                item,
                view.room.is_self(&item.sender, &item.color),
                &badges,
                &look,
            )
        }))
        .test_support();
    crate::widgets::selectable::root(div())
        .id("focused-chat")
        .track_focus(&view.focus)
        .size_full()
        .flex()
        .flex_col()
        .bg(alpha(0x0f121e, 0.96))
        .text_color(rgb(tw::SLATE_200))
        // 입력칸의 Enter·↑↓·Esc 동작은 키보다 먼저 돈다. 자동 완성이 쓰면 칸으로 넘기지 않는다.
        .capture_action(cx.listener(|this, a: &input::Enter, window, cx| {
            if !a.secondary {
                picker_action(this, "enter", window, cx);
            }
        }))
        .capture_action(
            cx.listener(|this, _: &input::MoveUp, window, cx| {
                picker_action(this, "up", window, cx)
            }),
        )
        .capture_action(cx.listener(|this, _: &input::MoveDown, window, cx| {
            picker_action(this, "down", window, cx)
        }))
        .capture_action(cx.listener(|this, _: &input::Escape, window, cx| {
            picker_action(this, "escape", window, cx)
        }))
        .child(header(view, cx))
        .when(!view.chat_log_ok, |d| {
            d.child(crate::chat_log_status::banner())
        })
        .when(!view.collapsed, |d| d.child(settings_panel(view, cx)))
        .child(messages)
        .child(
            crate::resize_grip::grip_element("resize-grip", 0.4)
                .tip("창 크기 조절")
                .opacity(0.75)
                .hover(|s| s.opacity(1.))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.grip.begin(grip_size, cx);
                        cx.notify();
                    }),
                )
                .test_support(),
        )
        .test_support()
}
