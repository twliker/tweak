//! 사냥 도핑 & 예상 경험치 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::hunting_exp::{self, EDITABLE_PERCENT_ID, EVENT_PERCENT_ID};
use tw_core::xp_display::js_locale_digits;

use super::{Confirm, EditKind, HuntingView};
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::{
    FocusLook, FocusLookExt as _, Select, TipExt as _, button, card, colored_switch, heading, icon,
    input_height, note, tool_input,
};
use crate::window_frame::{framed, window_header};

type Cx<'a> = Context<'a, HuntingView>;

/// 기존 숫자 글꼴 `'JetBrains Mono', monospace` — 따로 설치하지 않은 PC에서는 Consolas로 그려진다.
const MONO: &str = "Consolas";

/// 기존 `.soft-btn` (`accent`면 `.soft-btn.accent`): 11px 800, 모서리 9.
/// 보통은 slate-700 .38 바탕 → hover slate-600 .58·흰 글자, accent는 teal-600 .16 → .28.
fn soft_btn(id: impl Into<ElementId>, accent: bool) -> Stateful<Div> {
    let id: ElementId = id.into();
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(7.))
        .rounded(px(9.))
        .border_1()
        .text_size(px(11.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .cursor_pointer()
        .map(|d| {
            if accent {
                d.border_color(alpha(0x14b8a6, 0.28))
                    .bg(alpha(0x0d9488, 0.16))
                    .text_color(rgb(0x5eead4))
                    .hover(|s| s.bg(alpha(0x0d9488, 0.28)))
            } else {
                d.border_color(alpha(tw::SLATE_400, 0.16))
                    .bg(alpha(tw::SLATE_700, 0.38))
                    .text_color(rgb(tw::SLATE_300))
                    .hover(|s| s.bg(alpha(tw::SLATE_600, 0.58)).text_color(rgb(tw::WHITE)))
            }
        })
}

/// 기존 `.icon-btn`: 38px, slate-700 .35 바탕·slate-400 그림 → hover slate-600 .55·흰 그림.
/// 꺼지면(`:disabled`) .25로 흐리고 올림 모양이 없다.
fn icon_btn(
    id: &'static str,
    name: &'static str,
    tip: &'static str,
    enabled: bool,
) -> Stateful<Div> {
    let group = SharedString::from(format!("{id}-g"));
    let glyph = icon(name, 16., tw::SLATE_400);
    div()
        .id(id)
        .group(group.clone())
        .size(px(38.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(9.))
        .border_1()
        .border_color(alpha(tw::SLATE_400, 0.16))
        .bg(alpha(tw::SLATE_700, 0.35))
        .when(!enabled, |d| d.opacity(0.25))
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(alpha(tw::SLATE_600, 0.55)))
        })
        .child(if enabled {
            glyph.group_hover(group, |s| s.text_color(rgb(tw::WHITE)))
        } else {
            glyph
        })
        .tip(tip)
}

/// 기존 `.field`: slate-500 .42 테두리, slate-900 .72 바탕, #f8fafc, 둥글기 10.
/// `:focus`면 청록 .7 테두리와 .1 띠 3px.
fn hunt_field(state: &Entity<InputState>, cx: &App) -> Input {
    tool_input(state)
        .font_weight(FontWeight::NORMAL)
        .rounded(px(10.))
        .bg(alpha(tw::SLATE_900, 0.72))
        .border_color(alpha(tw::SLATE_500, 0.42))
        .text_color(rgb(0xf8fafc))
        .focus_look(
            state,
            FocusLook::border(alpha(0x2dd4bf, 0.7)).ring(3., alpha(0x14b8a6, 0.1)),
            cx,
        )
}

/// 입력 칸 이름 (`.field-label`)
fn field_label(text: &'static str) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .letter_spacing(0.04)
        .child(text)
}

/// 줄 안의 흐린 아이콘 단추 (`.row-action`). 줄에 마우스를 올리면 진해진다 (`.doping-row:hover .row-actions`).
fn row_action(id: SharedString, name: &str, row: SharedString, danger: bool) -> Stateful<Div> {
    let me = SharedString::from(format!("{id}-btn"));
    let (bg, color) = if danger {
        (alpha(0xf43f5e, 0.12), 0xfb7185)
    } else {
        (alpha(tw::SLATE_400, 0.12), 0xf8fafc)
    };
    div()
        .id(id)
        .group(me.clone())
        .size(px(27.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(7.))
        .cursor_pointer()
        .opacity(0.35)
        .group_hover(row, |s| s.opacity(1.))
        .hover(move |s| s.bg(bg))
        .child(icon(name, 14., tw::SLATE_400).group_hover(me, move |s| s.text_color(rgb(color))))
}

fn sid(prefix: &str, id: &str) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

fn dopings(view: &HuntingView, narrow: bool, cx: &mut Cx) -> Div {
    let query = view.query(cx);
    let shown: Vec<_> = view
        .state
        .dopings
        .iter()
        .filter(|d| hunting_exp::matches(d, &query))
        .cloned()
        .collect();
    let active = view.state.dopings.iter().filter(|d| d.enabled).count();
    let mut list = div()
        .id("doping-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::HUNTING)
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(10.));
    if shown.is_empty() {
        list = list.child(
            div()
                .py(px(40.))
                .text_center()
                .text_size(px(13.))
                .text_color(rgb(tw::SLATE_500))
                .child(if view.state.dopings.is_empty() {
                    "도핑을 추가해 주세요."
                } else {
                    "검색 결과가 없습니다."
                }),
        );
    }
    for d in shown {
        let id = d.id.clone();
        let image = hunting_exp::doping_image(&d.id).and_then(|f| asset_file(&format!("img/{f}")));
        let direct = match d.id.as_str() {
            EDITABLE_PERCENT_ID => Some((
                "siokan-percent",
                &view.siokan,
                "시오칸 코어 경험치 증가율 직접 입력",
            )),
            EVENT_PERCENT_ID => Some((
                "event-percent",
                &view.event,
                "이벤트 버프 경험치 증가율 직접 입력",
            )),
            _ => None,
        };
        let percent: AnyElement = if let Some((field_id, field, tip)) = direct {
            div()
                .id(field_id)
                .w(px(96.))
                .flex()
                .items_center()
                .gap(px(2.))
                // 기존 `.percent-input-wrap` (초점이면 `:focus-within` 청록 테두리·바탕)
                .px(px(6.))
                .py(px(2.))
                .rounded(px(8.))
                .border_1()
                .map(|d| {
                    if crate::widgets::has_focus(field, cx) {
                        FocusLook::border(alpha(tw::TEAL_400, 0.8))
                            .bg(alpha(0x0d9488, 0.15))
                            .ring(2., alpha(0x14b8a6, 0.2))
                            .apply(d)
                    } else {
                        d.border_color(alpha(tw::TEAL_400, 0.35))
                            .bg(alpha(tw::SLATE_900, 0.85))
                    }
                })
                .text_size(px(12.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(tw::TEAL_300))
                .child("+")
                .child(
                    div().flex_1().child(
                        Input::new(field)
                            .no_menu()
                            .appearance(false)
                            .px_0()
                            .text_color(rgb(tw::TEAL_300)),
                    ),
                )
                .child("%")
                .tip(tip)
                .test_support()
                .into_any_element()
        } else {
            div()
                .min_w(px(70.))
                .px(px(6.))
                .py(px(3.))
                .rounded(px(8.))
                .bg(alpha(tw::TEAL_500, 0.1))
                .border_1()
                .border_color(alpha(tw::TEAL_400, 0.16))
                .text_center()
                .text_size(px(12.))
                .font_family(MONO)
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(tw::TEAL_300))
                .child(format!("+{}%", js_locale_digits(d.percent, 3)))
                .into_any_element()
        };
        let toggle_id = id.clone();
        let edit_id = id.clone();
        let delete_id = id.clone();
        let row = sid("doping-row", &d.id);
        list = list.child(
            div()
                .id(sid("doping", &d.id))
                .flex_shrink_0()
                .group(row.clone())
                .flex()
                .items_center()
                .gap(px(9.))
                .min_h(px(57.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(11.))
                .border_1()
                .when(d.enabled, |r| {
                    r.bg(linear_gradient(
                        90.,
                        linear_color_stop(alpha(tw::TEAL_700, 0.18), 0.),
                        linear_color_stop(alpha(tw::SLATE_800, 0.38), 1.),
                    ))
                    .border_color(alpha(tw::TEAL_400, 0.22))
                })
                // 켜진 줄은 `.active`가 뒤에 와서 마우스를 올려도 그대로다.
                .when(!d.enabled, |r| {
                    r.bg(alpha(tw::SLATE_800, 0.34))
                        .border_color(alpha(tw::WHITE, 0.055))
                        .hover(|s| {
                            s.bg(alpha(tw::SLATE_800, 0.62))
                                .border_color(alpha(tw::SLATE_400, 0.2))
                        })
                })
                .child(
                    div()
                        .id(sid("check", &d.id))
                        .size(px(18.))
                        .flex_none()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(alpha(tw::TEAL_400, 0.6))
                        .cursor_pointer()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(d.enabled, |c| {
                            c.bg(rgb(tw::TEAL_500)).child(icon("check", 12., tw::WHITE))
                        })
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.toggle(&toggle_id, cx)))
                        .test_support(),
                )
                .child(
                    div()
                        .size(px(34.))
                        .flex_none()
                        .rounded(px(8.))
                        .border_1()
                        .border_color(alpha(tw::SLATE_400, 0.15))
                        .bg(alpha(tw::SLATE_900, 0.75))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(10.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .map(|b| match image {
                            Some(path) => b.child(
                                img(path)
                                    .size_full()
                                    .aspect_square()
                                    .object_fit(ObjectFit::Contain),
                            ),
                            None => b.child("EXP"),
                        }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .truncate()
                                .child(d.name.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(tw::SLATE_500))
                                .truncate()
                                .child(hunting_exp::meta(&d)),
                        ),
                )
                .child(percent)
                .child(
                    row_action(sid("edit", &d.id), "pencil", row.clone(), false)
                        .tip("수정")
                        .key_click()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_editor(EditKind::Doping, Some(edit_id.clone()), window, cx)
                        }))
                        .test_support(),
                )
                .child(
                    row_action(sid("delete", &d.id), "trash-2", row.clone(), true)
                        .tip("삭제")
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.ask(Confirm::DeleteDoping(delete_id.clone()), cx)
                        }))
                        .test_support(),
                )
                .test_support(),
        );
    }

    // 기존 `.left-pane`: 760px 이하면 한 줄로 쌓이며 높이 560px, 오른쪽 줄 대신 아래 줄
    div()
        .map(|d| {
            if narrow {
                d.w_full().h(px(560.)).border_b_1()
            } else {
                d.w(relative(0.617)).min_h_0().border_r_1()
            }
        })
        .flex_none()
        .flex()
        .flex_col()
        .border_color(alpha(tw::WHITE, 0.07))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(14.))
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.06))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .child(
                            div().child(heading("경험치 도핑 목록")).child(
                                div()
                                    .id("doping-count")
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::TEAL_400))
                                    .child(format!("{active}/{}개 적용", view.state.dopings.len()))
                                    .test_support(),
                            ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(4.))
                                .child(
                                    soft_btn("enable-all", false)
                                        .child("전체 적용")
                                        .key_click()
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.set_all(true, cx)),
                                        )
                                        .test_support(),
                                )
                                .child(
                                    soft_btn("disable-all", false)
                                        .child("전체 해제")
                                        .key_click()
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.set_all(false, cx)),
                                        )
                                        .test_support(),
                                )
                                .child(
                                    soft_btn("reset-dopings", false)
                                        .group("reset-dopings-g")
                                        .child(
                                            icon("rotate-ccw", 14., tw::SLATE_300)
                                                .group_hover("reset-dopings-g", |s| {
                                                    s.text_color(rgb(tw::WHITE))
                                                }),
                                        )
                                        .tip("기본 목록 복원")
                                        .key_click()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.ask(Confirm::ResetDopings, cx)
                                        }))
                                        .test_support(),
                                ),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(
                            div().flex_1().child(
                                input_height(hunt_field(&view.search, cx), 38.)
                                    .text_size(px(12.))
                                    .prefix(icon("search", 14., tw::SLATE_500)),
                            ),
                        )
                        .child(
                            soft_btn("add-doping", true)
                                .h(px(38.))
                                .child(icon("plus", 16., 0x5eead4))
                                .child("도핑 추가")
                                .key_click()
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.open_editor(EditKind::Doping, None, window, cx)
                                }))
                                .test_support(),
                        ),
                ),
        )
        .child(list)
}

fn result_card(label: &'static str, id: &'static str, value: String, color: u32) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .p(px(11.))
        .rounded(px(11.))
        .bg(alpha(tw::SLATE_950, 0.32))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.065))
        .child(note(label))
        .child(
            // 기존 `.result-value`: 위 5px, 넘치면 "…"로 자른다.
            div()
                .id(id)
                .mt(px(5.))
                .truncate()
                .text_size(px(15.))
                .font_family(MONO)
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(color))
                .child(value)
                .test_support(),
        )
}

fn conditions(view: &HuntingView, cx: &mut Cx) -> Div {
    let s = &view.state;
    let selected = s.ground();
    // 원본 `.field:focus` 청록. 사냥터가 없으면 고를 수 없다 (기존 `select.disabled`).
    let mut grounds = Select::new("ground")
        .color(tw::TEAL_400)
        .disabled(s.grounds.is_empty());
    for g in &s.grounds {
        let id = g.id.clone();
        grounds = grounds.option(
            sid("ground", &g.id),
            g.name.clone(),
            s.selected_ground == g.id,
            cx.listener(move |this, _, _, cx| this.select_ground(&id, cx)),
        );
    }
    let selected_id = selected.map(|g| g.id.clone());
    let edit_id = selected_id.clone();
    let mut tools = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(grounds)
        .child(
            icon_btn("add-ground", "plus", "사냥터 추가", true)
                .key_click()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.open_editor(EditKind::Ground, None, window, cx)
                }))
                .test_support(),
        );
    // 기존: 고른 사냥터가 없으면 수정·삭제 단추를 끈다 (`.icon-btn:disabled { opacity: .25 }`).
    let (edit, delete) = (edit_id.clone(), edit_id);
    tools = tools
        .child(
            icon_btn("edit-ground", "pencil", "사냥터 수정", edit.is_some())
                .when_some(edit, |d, id| {
                    d.key_click()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_editor(EditKind::Ground, Some(id.clone()), window, cx)
                        }))
                })
                .test_support(),
        )
        .child(
            icon_btn("delete-ground", "trash-2", "사냥터 삭제", delete.is_some())
                .when_some(delete, |d, id| {
                    d.key_click().on_click(cx.listener(move |this, _, _, cx| {
                        this.ask(Confirm::DeleteGround(id.clone()), cx)
                    }))
                })
                .test_support(),
        );
    card()
        .gap(px(7.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .mb(px(6.))
                .child(icon("map-pin", 16., 0x38bdf8))
                .child(heading("사냥 조건").letter_spacing(0.08)),
        )
        .child(field_label("사냥터"))
        .child(tools)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .px(px(4.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_500))
                .child(
                    div()
                        .id("base-xp")
                        .flex()
                        .gap(px(5.))
                        .child("기본 경험치")
                        .child(
                            div()
                                .text_color(rgb(tw::SLATE_300))
                                .child(js_locale_digits(selected.map_or(0.0, |g| g.base_xp), 3)),
                        )
                        .test_support(),
                )
                .child(
                    div()
                        .id("reset-grounds")
                        .cursor_pointer()
                        .hover(|s| s.text_color(rgb(tw::SLATE_300)))
                        .child("기본 사냥터 복원")
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.ask(Confirm::ResetGrounds, cx)))
                        .test_support(),
                ),
        )
        .child(field_label("시간당 처치 수").mt(px(10.)))
        .child(
            input_height(hunt_field(&view.kills, cx), 42.)
                .text_size(px(14.))
                .font_family(MONO),
        )
        .child(boost_box(
            "party-popper",
            "해피아워 이벤트",
            if s.boost.happy_double {
                "최종 경험치 2배"
            } else {
                "최종 경험치 1.5배"
            },
            match (s.boost.happy_hour, s.boost.happy_double) {
                (false, _) => "× 1.0",
                (true, false) => "× 1.5",
                (true, true) => "× 2.0",
            },
            s.boost.happy_hour.then(|| {
                div()
                    .flex()
                    .gap(px(4.))
                    .child(
                        rate_button("happy-1-5", "1.5배", !s.boost.happy_double)
                            .key_click()
                            .on_click(
                                cx.listener(|this, _, _, cx| this.set_happy_double(false, cx)),
                            )
                            .test_support(),
                    )
                    .child(
                        rate_button("happy-2", "2배", s.boost.happy_double)
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.set_happy_double(true, cx)))
                            .test_support(),
                    )
            }),
            colored_switch("happy-hour".into(), s.boost.happy_hour, true, 0xd97706)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.toggle_happy(cx))),
        ))
        .child(boost_box(
            "paw-print",
            "펫 스킬 (경험의 성소)",
            "최종 경험치 1.01배",
            if s.boost.pet_sanctum {
                "× 1.01"
            } else {
                "× 1.0"
            },
            None,
            colored_switch("pet-sanctum".into(), s.boost.pet_sanctum, true, 0xd97706)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.toggle_sanctum(cx))),
        ))
}

/// 해피아워 배율 단추
fn rate_button(id: &'static str, label: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(7.))
        .py(px(3.))
        .rounded(px(7.))
        .border_1()
        .border_color(alpha(tw::YELLOW_400, if on { 0.5 } else { 0.14 }))
        .when(on, |d| d.bg(alpha(tw::AMBER_500, 0.22)))
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(if on { tw::AMBER_300 } else { tw::SLATE_400 }))
        .cursor_pointer()
        .child(label)
}

/// 최종 경험치에 곱하는 것 한 줄 (이름·설명·배율·켜기)
fn boost_box(
    icon_name: &'static str,
    name: &'static str,
    description: &'static str,
    rate: &'static str,
    choices: Option<Div>,
    switch: Stateful<Div>,
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .mt(px(4.))
        .p(px(11.))
        .rounded(px(11.))
        .bg(alpha(tw::AMBER_500, 0.055))
        .border_1()
        .border_color(alpha(tw::YELLOW_400, 0.14))
        .child(
            div()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::AMBER_300))
                        .child(icon(icon_name, 16., tw::AMBER_300))
                        .child(name),
                )
                .child(note(description)),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .children(choices)
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::AMBER_400))
                        .child(rate),
                )
                .child(switch.test_support()),
        )
}

fn results(view: &HuntingView) -> Div {
    let s = &view.state;
    let r = s.result();
    card()
        .bg(alpha(tw::TEAL_700, 0.17))
        .border_color(alpha(tw::TEAL_400, 0.22))
        .gap(px(4.))
        .relative()
        .overflow_hidden()
        .child(
            div()
                .absolute()
                .top(px(-60.))
                .right(px(-40.))
                .size(px(140.))
                .rounded_full()
                .bg(alpha(tw::TEAL_400, 0.08)),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(alpha(tw::TEAL_300, 0.7))
                .letter_spacing(0.16)
                .child("시간당 예상 경험치"),
        )
        .child(
            div()
                .id("xp-per-hour-eok")
                .text_size(px(28.))
                .font_family(MONO)
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::TEAL_300))
                .child(hunting_exp::format_eok(r.per_hour))
                .test_support(),
        )
        .child(
            div()
                .id("xp-per-hour")
                .text_size(px(12.))
                .font_family(MONO)
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child(js_locale_digits(r.per_hour, 3))
                .test_support(),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .mt(px(10.))
                .mb(px(4.))
                .child(result_card(
                    "적용 도핑 합계",
                    "applied-percent",
                    format!("{}%", js_locale_digits(r.applied_percent, 3)),
                    tw::TEAL_300,
                ))
                .child(result_card(
                    "1마리 예상 경험치",
                    "xp-per-kill",
                    js_locale_digits(r.per_kill, 3),
                    tw::SLATE_100,
                )),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(11.))
                .mb(px(4.))
                .rounded(px(11.))
                .bg(alpha(tw::SLATE_950, 0.32))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.065))
                .when_some(asset_file("assets/img/경험의정수.png"), |d, path| {
                    d.child(
                        img(path)
                            .size(px(24.))
                            .aspect_square()
                            .object_fit(ObjectFit::Contain),
                    )
                })
                .child(div().flex_1().child(note("시간당 경험의 정수 환산")))
                .child(
                    div()
                        .id("essence-per-hour")
                        .text_size(px(15.))
                        .font_family(MONO)
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::AMBER_400))
                        .child(hunting_exp::format_essence(r.essence_per_hour))
                        .test_support(),
                ),
        )
        .child(
            div()
                .id("formula")
                .p(px(8.))
                .rounded(px(9.))
                .bg(alpha(tw::SLATE_950, 0.4))
                // 기존 `.formula { font: 650 10px }` (CSS라 최소 12px 규칙과 무관)
                .text_size(px(10.))
                .font_family(MONO)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(tw::SLATE_500))
                .child(hunting_exp::formula(
                    s.ground().map_or(0.0, |g| g.base_xp),
                    r.applied_percent,
                    s.boost,
                ))
                .test_support(),
        )
}

fn dialog(view: &HuntingView, cx: &mut Cx) -> Option<impl IntoElement> {
    let body = if view.confirm.is_some() {
        card()
            .w(px(420.))
            .bg(rgb(tw::DIARY_HEADER))
            .child(div().text_size(px(14.)).child(view.confirm_text()))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        button("dialog-cancel", "취소", false)
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.confirm_cancel(cx)))
                            .test_support(),
                    )
                    .child(
                        button("dialog-ok", "확인", true)
                            .key_click()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.confirm_ok(window, cx)),
                            )
                            .test_support(),
                    ),
            )
    } else if let Some(editing) = &view.editing {
        let doping = editing.kind == EditKind::Doping;
        // 기존 `.modal-card`: p18, slate-400 .2 테두리, `0 24px 80px` 검정 .55
        card()
            .w(px(430.))
            .p(px(18.))
            .bg(rgb(tw::DIARY_HEADER))
            .border_color(alpha(0x94a3b8, 0.2))
            .shadow(vec![crate::theme::css_shadow(24., 80., 0., 0, 0.55)])
            .child(heading(format!(
                "{} · {}",
                if editing.id.is_some() {
                    "수정"
                } else {
                    "추가"
                },
                if doping { "도핑" } else { "사냥터" }
            )))
            .child(note("이름"))
            .child(input_height(hunt_field(&view.inputs.name, cx), 40.))
            .child(note(if doping {
                "경험치 증가율 (%)"
            } else {
                "몬스터 기본 경험치"
            }))
            .child(input_height(hunt_field(&view.inputs.value, cx), 40.))
            .when(doping, |c| {
                c.child(note("지속시간"))
                    .child(input_height(hunt_field(&view.inputs.duration, cx), 40.))
                    .child(note("메모"))
                    .child(input_height(hunt_field(&view.inputs.note, cx), 40.))
            })
            .when_some(view.message.clone(), |c, (text, _)| {
                c.child(note(text).text_color(rgb(tw::RED_400)))
            })
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(6.))
                    .child(
                        soft_btn("editor-cancel", false)
                            .child("취소")
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.close_editor(cx)))
                            .test_support(),
                    )
                    .child(
                        soft_btn("editor-save", true)
                            .px(px(20.))
                            .child("저장")
                            .key_click()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.save_editor(window, cx)),
                            )
                            .test_support(),
                    ),
            )
    } else {
        return None;
    };
    Some(
        div()
            .id("dialog")
            .absolute()
            .inset_0()
            // 아래 화면으로 누르기가 새지 않게 막는다.
            .occlude()
            .flex()
            .items_center()
            .justify_center()
            .bg(alpha(tw::SLATE_950, 0.78))
            .child(body)
            .test_support(),
    )
}

pub fn render(view: &mut HuntingView, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    // 기존 `@media (max-width: 760px)`: 두 칸을 위아래로 쌓고 창 전체를 굴린다.
    let narrow = f32::from(window.viewport_size().width) <= 760.;
    let notice = view
        .profile
        .is_none()
        .then_some("프로필을 고르기 전이라 계산만 하고 저장하지 않습니다.");
    let left = dopings(view, narrow, cx);
    let right = div()
        .id("right-pane")
        .map(|d| {
            if narrow {
                d.flex_none().w_full()
            } else {
                d.flex_1().min_w_0().overflow_y_scroll()
            }
        })
        .scrollbar_y(Tone::HUNTING)
        .flex()
        .flex_col()
        .gap(px(12.))
        // 기존 `.right-pane { padding: 18px }`
        .p(px(18.))
        .children(notice.map(|t| div().id("profile-notice").child(note(t)).test_support()))
        // 스크롤 칸 안에서 줄어들면 계산식 줄이 잘린다
        .child(conditions(view, cx).flex_none())
        .child(results(view).flex_none())
        .when_some(
            view.message.clone().filter(|_| view.editing.is_none()),
            |d, (text, error)| {
                d.child(
                    div()
                        .id("message")
                        .text_size(px(12.))
                        .text_color(rgb(if error { tw::RED_400 } else { tw::EMERALD_400 }))
                        .child(text)
                        .test_support(),
                )
            },
        )
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .px(px(8.))
                .child(icon("info", 14., tw::SLATE_400))
                .child(note(
            "지속시간은 참고 정보이며 계산에는 포함되지 않습니다. 도핑 증가율은 합산하고, 해피아워는 최종 경험치에 1.5배로 적용합니다. 경험의 정수는 1개당 100억 경험치로 환산합니다.",
        ).flex_1().min_w_0()));
    let dialog = dialog(view, cx);
    // 좁아서 굴려도 확인 창은 창 가운데에 머문다.
    let body = div()
        .relative()
        .size_full()
        .bg(crate::theme::window_bg())
        .text_color(crate::theme::text_primary())
        .child(
            div()
                .id("hunting-exp")
                .size_full()
                .flex()
                .when(narrow, |d| d.flex_col().overflow_y_scroll())
                .scrollbar_y(Tone::HUNTING)
                .child(left)
                .child(right),
        )
        .children(dialog);
    let context = crate::widgets::profile_context(cx, None, None, None);
    framed(
        div()
            .flex_none()
            .child(
                window_header(
                    "sparkles",
                    tw::TEAL_500,
                    tw::TEAL_400,
                    "사냥 도핑 & 예상 경험치",
                )
                .sub("Hunting EXP Calculator"),
            )
            .children(context),
        body,
    )
}
