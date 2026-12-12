//! 사냥 도핑 & 예상 경험치 창 그리기.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::hunting_exp::{self, EDITABLE_PERCENT_ID};
use tw_core::xp_display::js_locale_digits;

use super::{Confirm, EditKind, HuntingView};
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::{button, card, heading, icon, note, switch};
use crate::window_frame::{framed, window_header};

type Cx<'a> = Context<'a, HuntingView>;

fn sid(prefix: &str, id: &str) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

fn dopings(view: &HuntingView, cx: &mut Cx) -> Div {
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
        let image = hunting_exp::doping_image(&d.id)
            .and_then(|f| asset_file(&format!("assets/img/buffs/{f}")));
        let percent: AnyElement = if d.id == EDITABLE_PERCENT_ID {
            div()
                .id("siokan-percent")
                .w(px(96.))
                .flex()
                .items_center()
                .gap(px(2.))
                .text_size(px(12.))
                .text_color(rgb(tw::TEAL_300))
                .child("+")
                .child(Input::new(&view.siokan))
                .child("%")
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
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::TEAL_300))
                .child(format!("+{}%", js_locale_digits(d.percent, 3)))
                .into_any_element()
        };
        let toggle_id = id.clone();
        let edit_id = id.clone();
        let delete_id = id.clone();
        list = list.child(
            div()
                .id(sid("doping", &d.id))
                .flex()
                .items_center()
                .gap(px(9.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(10.))
                .border_1()
                .when(d.enabled, |r| {
                    r.bg(alpha(tw::TEAL_700, 0.13))
                        .border_color(alpha(tw::TEAL_400, 0.22))
                })
                .when(!d.enabled, |r| r.border_color(alpha(tw::WHITE, 0.055)))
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
                            Some(path) => {
                                b.child(img(path).size_full().object_fit(ObjectFit::Contain))
                            }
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
                    button(sid("edit", &d.id), "수정", false)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.open_editor(EditKind::Doping, Some(edit_id.clone()), window, cx)
                        }))
                        .test_support(),
                )
                .child(
                    button(sid("delete", &d.id), "삭제", false)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.ask(Confirm::DeleteDoping(delete_id.clone()), cx)
                        }))
                        .test_support(),
                )
                .test_support(),
        );
    }

    div()
        .w(px(540.))
        .flex_none()
        .min_h_0()
        .flex()
        .flex_col()
        .border_r_1()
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
                                    .child(note(format!(
                                        "{active}/{}개 적용",
                                        view.state.dopings.len()
                                    )))
                                    .test_support(),
                            ),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(4.))
                                .child(
                                    button("enable-all", "전체 적용", false)
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.set_all(true, cx)),
                                        )
                                        .test_support(),
                                )
                                .child(
                                    button("disable-all", "전체 해제", false)
                                        .on_click(
                                            cx.listener(|this, _, _, cx| this.set_all(false, cx)),
                                        )
                                        .test_support(),
                                )
                                .child(
                                    button("reset-dopings", "기본 목록 복원", false)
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
                        .child(div().flex_1().child(Input::new(&view.search)))
                        .child(
                            button("add-doping", "도핑 추가", true)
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
            div()
                .id(id)
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(value)
                .test_support(),
        )
}

fn conditions(view: &HuntingView, cx: &mut Cx) -> Div {
    let s = &view.state;
    let selected = s.ground();
    let mut grounds = div().flex().flex_wrap().gap(px(6.));
    for g in &s.grounds {
        let id = g.id.clone();
        grounds = grounds.child(
            button(
                sid("ground", &g.id),
                g.name.clone(),
                s.selected_ground == g.id,
            )
            .on_click(cx.listener(move |this, _, _, cx| this.select_ground(&id, cx)))
            .test_support(),
        );
    }
    let selected_id = selected.map(|g| g.id.clone());
    let edit_id = selected_id.clone();
    card()
        .child(heading("사냥 조건"))
        .child(note("사냥터"))
        .child(grounds)
        .child(
            div()
                .flex()
                .gap(px(4.))
                .child(
                    button("add-ground", "사냥터 추가", false)
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.open_editor(EditKind::Ground, None, window, cx)
                        }))
                        .test_support(),
                )
                .when_some(edit_id, |d, id| {
                    let delete = id.clone();
                    d.child(
                        button("edit-ground", "수정", false)
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open_editor(EditKind::Ground, Some(id.clone()), window, cx)
                            }))
                            .test_support(),
                    )
                    .child(
                        button("delete-ground", "삭제", false)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.ask(Confirm::DeleteGround(delete.clone()), cx)
                            }))
                            .test_support(),
                    )
                })
                .child(
                    button("reset-grounds", "기본 사냥터 복원", false)
                        .on_click(cx.listener(|this, _, _, cx| this.ask(Confirm::ResetGrounds, cx)))
                        .test_support(),
                ),
        )
        .child(
            div()
                .id("base-xp")
                .child(note(format!(
                    "기본 경험치 {}",
                    js_locale_digits(selected.map_or(0.0, |g| g.base_xp), 3)
                )))
                .test_support(),
        )
        .child(note("시간당 처치 수"))
        .child(Input::new(&view.kills))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .p(px(11.))
                .rounded(px(11.))
                .bg(alpha(tw::AMBER_500, 0.055))
                .border_1()
                .border_color(alpha(tw::YELLOW_400, 0.14))
                .child(
                    div()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .child("해피아워 이벤트"),
                        )
                        .child(note("최종 경험치 1.5배")),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(tw::AMBER_300))
                                .child(if s.happy_hour { "× 1.5" } else { "× 1.0" }),
                        )
                        .child(
                            switch("happy-hour".into(), s.happy_hour, true)
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_happy(cx)))
                                .test_support(),
                        ),
                ),
        )
}

fn results(view: &HuntingView) -> Div {
    let s = &view.state;
    let r = s.result();
    card()
        .bg(alpha(tw::TEAL_700, 0.17))
        .border_color(alpha(tw::TEAL_400, 0.22))
        .child(heading("시간당 예상 경험치"))
        .child(
            div()
                .id("xp-per-hour-eok")
                .text_size(px(28.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::TEAL_300))
                .child(hunting_exp::format_eok(r.per_hour))
                .test_support(),
        )
        .child(
            div()
                .id("xp-per-hour")
                .text_size(px(13.))
                .text_color(rgb(tw::SLATE_400))
                .child(js_locale_digits(r.per_hour, 3))
                .test_support(),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(result_card(
                    "적용 도핑 합계",
                    "applied-percent",
                    format!("{}%", js_locale_digits(r.applied_percent, 3)),
                    tw::SLATE_100,
                ))
                .child(result_card(
                    "1마리 예상 경험치",
                    "xp-per-kill",
                    js_locale_digits(r.per_kill, 3),
                    tw::SLATE_100,
                )),
        )
        .child(result_card(
            "시간당 경험의 정수 환산",
            "essence-per-hour",
            hunting_exp::format_essence(r.essence_per_hour),
            tw::AMBER_400,
        ))
        .child(
            div()
                .id("formula")
                .p(px(8.))
                .rounded(px(9.))
                .bg(alpha(tw::SLATE_950, 0.4))
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_500))
                .child(hunting_exp::formula(
                    s.ground().map_or(0.0, |g| g.base_xp),
                    r.applied_percent,
                    s.happy_hour,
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
                            .on_click(cx.listener(|this, _, _, cx| this.confirm_cancel(cx)))
                            .test_support(),
                    )
                    .child(
                        button("dialog-ok", "확인", true)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.confirm_ok(window, cx)),
                            )
                            .test_support(),
                    ),
            )
    } else if let Some(editing) = &view.editing {
        let doping = editing.kind == EditKind::Doping;
        card()
            .w(px(430.))
            .bg(rgb(tw::DIARY_HEADER))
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
            .child(Input::new(&view.inputs.name))
            .child(note(if doping {
                "경험치 증가율 (%)"
            } else {
                "몬스터 기본 경험치"
            }))
            .child(Input::new(&view.inputs.value))
            .when(doping, |c| {
                c.child(note("지속시간"))
                    .child(Input::new(&view.inputs.duration))
                    .child(note("메모"))
                    .child(Input::new(&view.inputs.note))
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
                        button("editor-cancel", "취소", false)
                            .on_click(cx.listener(|this, _, _, cx| this.close_editor(cx)))
                            .test_support(),
                    )
                    .child(
                        button("editor-save", "저장", true)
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

pub fn render(view: &mut HuntingView, _window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let notice = match &view.profile {
        Some(p) => format!(
            "'{}' 프로필 설정에 저장합니다.",
            if p.name.is_empty() {
                "이름 없음"
            } else {
                &p.name
            }
        ),
        None => "프로필을 고르기 전이라 계산만 하고 저장하지 않습니다.".into(),
    };
    let left = dopings(view, cx);
    let right = div()
        .id("right-pane")
        .flex_1()
        .min_w_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .child(div().id("profile-notice").child(note(notice)).test_support())
        .child(conditions(view, cx))
        .child(results(view))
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
        .child(note(
            "지속시간은 참고 정보이며 계산에는 포함되지 않습니다. 도핑 증가율은 합산하고, 해피아워는 최종 경험치에 1.5배로 적용합니다. 경험의 정수는 1개당 100억 경험치로 환산합니다.",
        ));
    let dialog = dialog(view, cx);
    let body = div()
        .id("hunting-exp")
        .relative()
        .size_full()
        .flex()
        .bg(crate::theme::panel_glass())
        .text_color(crate::theme::text_primary())
        .child(left)
        .child(right)
        .children(dialog);
    framed(
        window_header(
            "sparkles",
            tw::TEAL_500,
            tw::TEAL_400,
            "사냥 도핑 & 예상 경험치",
        )
        .sub("Hunting EXP Calculator"),
        body,
    )
}
