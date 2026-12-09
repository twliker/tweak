//! 마정석 계산기 창 그리기.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::field_hud_display::{Tone, broadcast_age};
use tw_core::tools::magic_stone as core;

use super::{AUTO_HIDE_CHOICES, MagicStoneView, SaveState};
use crate::assets::asset_file;
use crate::recording::{RecordingModel, now_ms};
use crate::theme::{alpha, tw};
use crate::widgets::{button, card, heading, icon, note, switch};

type Cx<'a> = Context<'a, MagicStoneView>;

const POUCH: &str = "assets/items/금화주머니.png";

fn sid(prefix: &str, id: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

fn image(rel: &str, size: f32) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .map(|d| match asset_file(rel) {
            Some(p) => d.child(img(p).size_full().object_fit(ObjectFit::Contain)),
            None => d.child(icon("gem", size * 0.6, tw::SLATE_500)),
        })
}

fn text(id: SharedString, value: String, color: u32, size: f32) -> impl IntoElement + use<> {
    div()
        .id(ElementId::Name(id))
        .text_size(px(size))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(value)
        .test_support()
}

fn tone_color(tone: Tone) -> u32 {
    match tone {
        Tone::Rose => tw::ROSE_300,
        Tone::Amber => tw::AMBER_400,
        Tone::Emerald => tw::EMERALD_400,
        Tone::Slate => tw::SLATE_300,
        Tone::Muted => tw::SLATE_500,
    }
}

fn header(view: &MagicStoneView, cx: &mut Cx) -> Div {
    let enabled = view.state(cx).is_enabled;
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(heading("마정석 계산기"))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .id("open-settings")
                        .cursor_pointer()
                        .child(icon("settings", 15., tw::SLATE_400))
                        .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx)))
                        .test_support(),
                )
                .child(note("어벤던로드 HUD"))
                .child(
                    switch("overlay-toggle".into(), enabled, true)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(cx)))
                        .test_support(),
                )
                .child(text(
                    "overlay-label".into(),
                    if enabled { "ON" } else { "OFF" }.into(),
                    if enabled {
                        tw::EMERALD_400
                    } else {
                        tw::SLATE_400
                    },
                    12.,
                )),
        )
}

fn signed(n: i64) -> (String, u32) {
    if n > 0 {
        (format!("+{n}"), tw::EMERALD_400)
    } else {
        (n.to_string(), tw::ROSE_300)
    }
}

fn session(view: &MagicStoneView, cx: &mut Cx) -> Div {
    let state = view.state(cx);
    let s = core::session(&state);
    let mut regions = div().id("session-regions").flex().flex_col().gap(px(4.));
    if s.regions.is_empty() {
        regions = regions.child(note("세션 데이터 없음"));
    }
    for (i, r) in s.regions.iter().enumerate() {
        let mut stones = div().flex().flex_wrap().gap(px(8.)).ml(px(4.));
        for (grade, n) in &r.stones {
            let (label, color) = signed(*n);
            stones = stones.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(image(&core::grade_image(grade), 14.))
                    .child(div().text_size(px(11.)).text_color(rgb(color)).child(label)),
            );
        }
        regions = regions.child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(11.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::AMBER_300))
                                .child(r.region.clone()),
                        )
                        .child(text(
                            sid("region", i),
                            r.summary.clone(),
                            tw::SLATE_400,
                            11.,
                        )),
                )
                .when(!r.stones.is_empty(), |d| d.child(stones)),
        );
    }
    let totals = (!s.regions.is_empty()).then(|| {
        let mut stones = div().flex().flex_col().gap(px(3.));
        for st in &s.stones {
            stones = stones.child(
                div()
                    .id(sid("stone", st.grade))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::BOLD)
                    .child(image(&core::grade_image(st.grade), 16.))
                    .child(
                        div()
                            .w(px(40.))
                            .text_color(rgb(tw::SLATE_300))
                            .child(st.grade),
                    )
                    .child(
                        div()
                            .text_color(rgb(tw::EMERALD_400))
                            .child(format!("획득 {}", st.gain)),
                    )
                    .when(st.loss > 0, |d| {
                        d.child(
                            div()
                                .text_color(rgb(tw::ROSE_300))
                                .child(format!("뺏김 {}", st.loss)),
                        )
                    })
                    .test_support(),
            );
        }
        div()
            .id("session-totals")
            .flex()
            .flex_col()
            .gap(px(6.))
            .pt(px(6.))
            .border_t_1()
            .border_color(alpha(tw::WHITE, 0.08))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .child(note("총계"))
                    .when_some(s.nu.clone(), |d, nu| {
                        d.child(text("session-nu".into(), nu, tw::PURPLE_300, 11.))
                    }),
            )
            .child(stones)
            .test_support()
    });
    let age = broadcast_age(&state, now_ms());
    let mut auto_hide = div().flex().gap(px(4.));
    for m in AUTO_HIDE_CHOICES {
        auto_hide = auto_hide.child(
            button(sid("autohide", m), format!("{m}분"), view.auto_hide == m)
                .on_click(cx.listener(move |this, _, _, cx| this.set_auto_hide(m, cx)))
                .test_support(),
        );
    }
    card()
        .child(note("어벤던로드 세션"))
        .child(regions.test_support())
        .children(totals)
        .child(
            div()
                .flex()
                .justify_between()
                .child(note("입장료"))
                .child(text("session-fee".into(), s.fee.clone(), tw::ROSE_300, 12.)),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .child(note("최종수익"))
                .child(text(
                    "session-profit".into(),
                    s.profit.clone(),
                    if s.profit_positive {
                        tw::EMERALD_400
                    } else {
                        tw::ROSE_300
                    },
                    12.,
                )),
        )
        .child(
            button("fill-from-session", "입력란 자동 채우기", false)
                .on_click(cx.listener(|this, _, window, cx| this.fill_from_session(window, cx)))
                .test_support(),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(note("자동 숨김"))
                .child(auto_hide),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(note("누 전체 알림"))
                .child(text(
                    "nu-broadcast".into(),
                    age.text,
                    tone_color(age.tone),
                    11.,
                )),
        )
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(
                    button("force-show", "즉시 표시", false)
                        .on_click(cx.listener(|this, _, _, cx| this.force_visible(true, cx)))
                        .test_support(),
                )
                .child(
                    button("hide-now", "즉시 숨김", false)
                        .on_click(cx.listener(|this, _, _, cx| this.force_visible(false, cx)))
                        .test_support(),
                )
                .child(
                    button("reset-session", "현황 초기화", false)
                        .on_click(cx.listener(|this, _, _, cx| this.ask_reset(cx)))
                        .test_support(),
                ),
        )
}

fn calculator(view: &MagicStoneView, cx: &mut Cx) -> Div {
    let rows: [(&str, String, &str); 5] = [
        ("금화 주머니", POUCH.into(), "직접 입력"),
        ("하급 마정석", core::grade_image("하급"), "1 금화 주머니"),
        ("중급 마정석", core::grade_image("중급"), "10 금화 주머니"),
        ("상급 마정석", core::grade_image("상급"), "100 금화 주머니"),
        (
            "최상급 마정석",
            core::grade_image("최상급"),
            "1000 금화 주머니",
        ),
    ];
    let mut list = div().flex().flex_col().gap(px(6.));
    for (i, (name, img_rel, sub)) in rows.iter().enumerate() {
        list = list.child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(image(img_rel, 28.))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .child(*name),
                        )
                        .child(note(*sub)),
                )
                .child(div().w(px(120.)).child(Input::new(&view.counts[i]))),
        );
    }
    let totals = view.totals(cx);
    card()
        .child(note(
            "마정석을 금화 주머니로 교환했을 때의 가치를 계산합니다. (1금화 주머니 = 50만 시드)",
        ))
        .child(list)
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(note("총 금화 주머니"))
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(4.))
                        .child(text(
                            "total-pouches".into(),
                            totals.pouches_text(),
                            tw::AMBER_300,
                            16.,
                        ))
                        .child(note("개")),
                ),
        )
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(note("최종 시드 합산"))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .child(text(
                            "total-seed".into(),
                            totals.seed_text(),
                            tw::AMBER_300,
                            16.,
                        ))
                        .child(text(
                            "total-seed-formatted".into(),
                            totals.seed_formatted(),
                            tw::SLATE_300,
                            11.,
                        )),
                ),
        )
}

fn diary(view: &MagicStoneView, cx: &mut Cx) -> Div {
    let profiles_enabled = crate::diary_source::source(cx).is_some_and(|s| s.profiles_enabled());
    let picker = profiles_enabled.then(|| {
        let target = view.target(cx);
        let profiles = RecordingModel::global(cx).read(cx).profiles.clone();
        let mut chips = div().flex().flex_wrap().gap(px(4.));
        for (i, p) in profiles.iter().enumerate() {
            let ok = crate::diary_target::can_record(p);
            let id = p.id.clone();
            let chip = button(
                sid("target", i),
                crate::diary_target::profile_label(&p.id, cx),
                target.as_deref() == Some(p.id.as_str()),
            )
            .when(!ok, |d| d.opacity(0.4).cursor_default())
            .when(ok, |d| {
                d.on_click(cx.listener(move |this, _, _, cx| this.choose_target(id.clone(), cx)))
            })
            .test_support();
            chips = chips.child(chip);
        }
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(note(if target.is_none() {
                "기록할 프로필을 선택하세요."
            } else {
                "수익을 기록할 프로필"
            }))
            .child(chips)
    });
    let (label, color) = match view.save_state {
        SaveState::Idle => ("일지에 수익 기록", tw::ORANGE_400),
        SaveState::Pending => ("기록 중...", tw::SLATE_400),
        SaveState::Done => ("기록 완료!", tw::EMERALD_400),
        SaveState::Failed => ("기록 실패 · 다시 시도", tw::RED_400),
    };
    card().children(picker).child(
        div()
            .id("save-diary")
            .py(px(8.))
            .rounded(px(8.))
            .border_1()
            .border_color(alpha(color, 0.5))
            .bg(alpha(color, 0.15))
            .text_color(rgb(color))
            .text_size(px(13.))
            .font_weight(FontWeight::BLACK)
            .flex()
            .justify_center()
            .gap(px(6.))
            .cursor_pointer()
            .child(icon(
                if view.save_state == SaveState::Done {
                    "circle-check"
                } else {
                    "book-open"
                },
                15.,
                color,
            ))
            .child(label)
            .on_click(cx.listener(|this, _, _, cx| this.save_to_diary(cx)))
            .test_support(),
    )
}

fn dialog(view: &MagicStoneView, cx: &mut Cx) -> Option<impl IntoElement + use<>> {
    if !view.confirm_reset {
        return None;
    }
    Some(
        div()
            .id("dialog")
            .absolute()
            .inset_0()
            // 아래 화면으로 누르기가 새지 않게 막는다.
            .occlude()
            .bg(alpha(tw::SLATE_950, 0.6))
            .flex()
            .items_center()
            .justify_center()
            .child(
                card()
                    .w(px(380.))
                    .bg(rgb(tw::DIARY_HEADER))
                    .child(
                        div()
                            .text_size(px(13.))
                            .child("어벤던로드 입장 횟수 및 수익 현황을 초기화하시겠습니까?"),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(6.))
                            .child(
                                button("dialog-cancel", "취소", false)
                                    .on_click(cx.listener(|this, _, _, cx| this.cancel_reset(cx)))
                                    .test_support(),
                            )
                            .child(
                                button("dialog-ok", "확인", true)
                                    .on_click(cx.listener(|this, _, _, cx| this.reset(cx)))
                                    .test_support(),
                            ),
                    ),
            )
            .test_support(),
    )
}

pub fn render(view: &mut MagicStoneView, _window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let main = div()
        .id("magic-stone-main")
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .child(header(view, cx))
        .child(session(view, cx))
        .child(calculator(view, cx))
        .child(diary(view, cx))
        .when_some(view.message.clone(), |d, text| {
            d.child(
                div()
                    .id("message")
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400))
                    .child(text)
                    .test_support(),
            )
        });
    let dialog = dialog(view, cx);
    div()
        .id("magic-stone")
        .relative()
        .size_full()
        .bg(crate::theme::panel_glass())
        .text_color(crate::theme::text_primary())
        .child(main)
        .children(dialog)
}
