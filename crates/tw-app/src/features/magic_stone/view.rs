//! 마정석 계산기 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{self, ScrollbarExt as _};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::field_hud_display::{Tone, broadcast_age};
use tw_core::tools::magic_stone as core;

use super::{AUTO_HIDE_CHOICES, MagicStoneView, SaveState};
use crate::assets::asset_file;
use crate::recording::{RecordingModel, now_ms};
use crate::theme::{alpha, tw};
use crate::widgets::TipExt as _;
use crate::widgets::{FocusAccent as _, FocusLookExt as _};
use crate::widgets::{Select, button, card, icon, input_height, note};
use crate::window_frame::{WindowHeader, framed, header_button, window_header};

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
            Some(p) => d.child(
                img(p)
                    .size_full()
                    .aspect_square()
                    .object_fit(ObjectFit::Contain),
            ),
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

fn header(view: &MagicStoneView, cx: &mut Cx) -> WindowHeader {
    let enabled = view.state(cx).is_enabled;
    let overlay = div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(
            crate::widgets::tip(
                header_button("open-settings", "layers", 16., tw::ORANGE_400),
                "게임 오버레이 위치 및 표시 설정으로 이동",
            )
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.open_settings(cx)))
            .test_support(),
        )
        .child(
            overlay_switch(enabled)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.toggle_overlay(cx)))
                .tip("어밴던로드 오버레이 표시/숨김")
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
        ));
    window_header("gem", tw::ORANGE_500, tw::ORANGE_500, "마정석 계산기")
        .sub("Magic Stone Calc")
        .action(overlay)
}

/// 머리의 오버레이 켜기·끄기 (기존 `#overlay-toggle-track`: 32×16, 켜면 emerald-500, 끄면 slate-600, 흰 12px 손잡이)
fn overlay_switch(on: bool) -> Stateful<Div> {
    div()
        .id("overlay-toggle")
        .flex_none()
        .cursor_pointer()
        .relative()
        .w(px(32.))
        .h(px(16.))
        .rounded(px(8.))
        .bg(rgb(if on { tw::EMERALD_500 } else { tw::SLATE_600 }))
        .child(
            div()
                .absolute()
                .top(px(2.))
                .left(px(if on { 18. } else { 2. }))
                .size(px(12.))
                .rounded(px(6.))
                .bg(rgb(tw::WHITE)),
        )
}

/// 그림이 붙은 작은 색 단추
fn action(id: &'static str, name: &str, label: &'static str, color: u32) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(4.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(8.))
        .bg(alpha(color, 0.15))
        .hover(|s| s.bg(alpha(color, 0.3)))
        .cursor(crate::window_look::HOVER_CURSOR)
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(icon(name, 14., color))
        .child(label)
}

/// 오버레이 위치 한 줄: `Left [  px] Bottom [  px] [적용]` (원본 그대로)
fn position_row(view: &MagicStoneView, cx: &mut Cx) -> Div {
    let field = |label: &'static str, state: &Entity<InputState>, cx: &App| {
        div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_400))
                    .child(label),
            )
            .child(
                div().w(px(76.)).child(input_height(
                    Input::new(state)
                        .no_menu()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .rounded(px(6.))
                        .bg(rgb(tw::SLATE_800))
                        .border_color(rgb(tw::SLATE_600))
                        .text_right()
                        .suffix(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_500))
                                .child("px"),
                        )
                        .focus_accent(state, alpha(tw::AMBER_500, 0.5), cx),
                    26.,
                )),
            )
    };
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .child(field("Left", &view.pos_left, cx))
        .child(field("Bottom", &view.pos_bottom, cx))
        .child(
            action("apply-pos", "check", "적용", tw::AMBER_300)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.apply_position(cx)))
                .test_support(),
        )
}

/// 원본의 입력 줄 (`.stone-item`)
fn stone_row(direct: bool) -> Div {
    let (bg, border) = if direct {
        (alpha(tw::ORANGE_500, 0.05), alpha(tw::ORANGE_500, 0.2))
    } else {
        (alpha(tw::SLATE_800, 0.3), alpha(tw::SLATE_700, 0.5))
    };
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .p(px(12.))
        .mb(px(8.))
        .rounded(px(12.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .when(direct, |d| d.mb(px(16.)))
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
                    .child(div().text_size(px(12.)).text_color(rgb(color)).child(label)),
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
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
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
                    .text_size(px(12.))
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
                    .child(note("총계").tracking_wider())
                    .when_some(s.nu.clone(), |d, nu| {
                        d.child(text("session-nu".into(), nu, tw::PURPLE_300, 11.))
                    }),
            )
            .child(stones)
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
                action(
                    "fill-from-session",
                    "download",
                    "입력란 자동 채우기",
                    tw::AMBER_300,
                )
                .key_click()
                .on_click(cx.listener(|this, _, window, cx| this.fill_from_session(window, cx)))
                .test_support(),
            )
            .test_support()
    });
    let age = broadcast_age(&state, now_ms());
    // 기존 `text-[11px] rounded px-2 py-0.5` 작은 칸
    let mut auto_hide = Select::new("autohide")
        .compact()
        .width(64.)
        .height(24.)
        .color(tw::AMBER_500); // 원본 입력 칸 focus 호박색
    for m in AUTO_HIDE_CHOICES {
        auto_hide = auto_hide.option(
            sid("autohide", m),
            format!("{m}분"),
            view.auto_hide == m,
            cx.listener(move |this, _, _, cx| this.set_auto_hide(m, cx)),
        );
    }
    // 기존 `#session-section.p-3.rounded-xl.text-xs.leading-relaxed`: 칸마다 원본의 mt·mb를 그대로 둔다.
    let small =
        |t: &'static str, color: u32| div().text_size(px(11.)).text_color(rgb(color)).child(t);
    if s.regions.is_empty() {
        regions = div()
            .id("session-regions")
            .child(small("세션 데이터 없음", tw::SLATE_500));
    }
    div()
        .p(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::AMBER_500, 0.05))
        .border_1()
        .border_color(alpha(tw::AMBER_500, 0.15))
        .flex()
        .flex_col()
        .text_size(px(12.))
        .line_height(relative(1.625))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .mb(px(8.))
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::AMBER_400))
                .child(icon("swords", 16., tw::AMBER_400))
                .child("어밴던로드 세션"),
        )
        .child(regions.mb(px(4.)).test_support())
        .children(totals)
        .child(
            div()
                .mt(px(12.))
                .mb(px(8.))
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_300))
                .child(icon("move", 14., tw::AMBER_400).text_color(alpha(tw::AMBER_400, 0.7)))
                .child("오버레이 위치"),
        )
        .child(position_row(view, cx))
        .child(
            div()
                .mt(px(8.))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(small("자동 숨김", tw::SLATE_400))
                .child(auto_hide),
        )
        .child(
            // 기존 `mt-2 pt-2 border-t border-slate-700/50`
            div()
                .mt(px(8.))
                .flex()
                .items_center()
                .justify_between()
                .pt(px(8.))
                .border_t_1()
                .border_color(alpha(tw::SLATE_700, 0.5))
                .child(small("누 전체 알림", tw::SLATE_400).font_weight(FontWeight::BOLD))
                .child(
                    // 기존 title: "마지막 공지: … (N분 전)" / "수신된 누 전체 공지 없음"
                    div()
                        .id("nu-broadcast-tip")
                        .child(text(
                            "nu-broadcast".into(),
                            age.text,
                            tone_color(age.tone),
                            11.,
                        ))
                        .tip(age.title),
                ),
        )
        .child(
            div()
                .mt(px(8.))
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .child(
                    action("force-show", "eye", "즉시 표시", tw::EMERALD_300)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.force_visible(true, cx)))
                        .test_support(),
                )
                .child(
                    action("hide-now", "eye-off", "즉시 숨김", tw::SLATE_300)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.force_visible(false, cx)))
                        .test_support(),
                )
                .child(
                    action("reset-session", "rotate-ccw", "현황 초기화", tw::RED_300)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.ask_reset(cx)))
                        .test_support(),
                ),
        )
}

fn calculator(view: &MagicStoneView, cx: &mut Cx) -> Div {
    let stones: [(&str, String, &str); 5] = [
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
    let mut list = div().flex().flex_col().gap(px(4.));
    for (i, (name, img_rel, sub)) in stones.iter().enumerate() {
        list = list.child(
            stone_row(i == 0)
                .child(image(img_rel, 40.))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(if i == 0 {
                                    tw::ORANGE_400
                                } else {
                                    tw::SLATE_100
                                }))
                                .child(*name),
                        )
                        .child(note(*sub)),
                )
                .child(
                    // 원본 `.input-field`: 100px, 오른쪽 정렬, 14px 굵게
                    div().w(px(100.)).child(input_height(
                        Input::new(&view.counts[i])
                            .no_menu()
                            .text_size(px(14.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_right()
                            .rounded(px(8.))
                            .bg(alpha(tw::SLATE_800, 0.5))
                            .border_color(if i == 0 {
                                alpha(tw::ORANGE_500, 0.3)
                            } else {
                                rgb(tw::SLATE_700)
                            })
                            // 기존 `.input-field:focus`: #f97316 테두리, slate-800 .8 바탕, 주황 .2 띠 2px
                            .focus_look(
                                &view.counts[i],
                                crate::widgets::FocusLook::border(rgb(tw::ORANGE_500))
                                    .bg(alpha(tw::SLATE_800, 0.8))
                                    .ring(2., alpha(tw::ORANGE_500, 0.2)),
                                cx,
                            ),
                        38.,
                    )),
                ),
        );
    }
    let totals = view.totals(cx);
    let info = div()
        .flex()
        .gap(px(8.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::BLUE_500, 0.05))
        .border_1()
        .border_color(alpha(tw::BLUE_500, 0.1))
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_400))
        .child(icon("info", 14., tw::BLUE_400))
        .child(
            div()
                .child("마정석을 금화 주머니로 교환했을 때의 가치를 계산합니다.")
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(alpha(tw::BLUE_400, 0.8))
                        .child("(1금화 주머니 = 50만 시드)"),
                ),
        );
    let result = card()
        .p(px(20.))
        .gap(px(16.))
        .rounded(px(16.))
        .border_color(rgb(tw::SLATE_700))
        .shadow(crate::theme::shadow(crate::theme::Shadow::Xl))
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(tw::SLATE_800), 0.),
            linear_color_stop(rgb(tw::SLATE_900), 1.),
        ))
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
                        .child(note("개").tracking_widest()),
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
        );
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(info)
        .child(list)
        .child(result)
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
                d.key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.choose_target(id.clone(), cx)))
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
    // 기존 `#save-diary-btn`: 테두리 없이 주황 .2 바탕·주황 글, 13px 900, 둥글기 12, `shadow-md`.
    // 기록 중·실패 때는 글만 바뀌고(그림 없음) 색은 그대로, 완료 2초 동안은 초록.
    let label = match view.save_state {
        SaveState::Idle => "일지에 수익 기록",
        SaveState::Pending => "기록 중...",
        SaveState::Done => "기록 완료!",
        SaveState::Failed => "기록 실패 · 다시 시도",
    };
    let done = view.save_state == SaveState::Done;
    let (text, fill) = if done {
        (tw::EMERALD_400, tw::EMERALD_500)
    } else {
        (tw::ORANGE_400, tw::ORANGE_500)
    };
    let icon_name = match view.save_state {
        SaveState::Idle => Some("book-open-check"),
        SaveState::Done => Some("circle-check"),
        _ => None,
    };
    card().children(picker).child(
        div()
            .id("save-diary")
            .py(px(10.))
            .rounded(px(12.))
            .bg(alpha(fill, 0.2))
            .text_color(rgb(text))
            .text_size(px(13.))
            .font_weight(FontWeight::BLACK)
            .shadow(crate::theme::shadow(crate::theme::Shadow::Md))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .cursor_pointer()
            .group("save-diary")
            .when(view.save_state != SaveState::Pending, |d| {
                d.hover(move |s| s.bg(rgb(fill)).text_color(rgb(tw::WHITE)))
            })
            .when_some(icon_name, |d, name| {
                d.child(
                    icon(name, 16., text)
                        .group_hover("save-diary", |s| s.text_color(rgb(tw::WHITE))),
                )
            })
            .child(label)
            .key_click()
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
                            .child("어밴던로드 입장 횟수 및 수익 현황을 초기화하시겠습니까?"),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_end()
                            .gap(px(6.))
                            .child(
                                button("dialog-cancel", "취소", false)
                                    .key_click()
                                    .on_click(cx.listener(|this, _, _, cx| this.cancel_reset(cx)))
                                    .test_support(),
                            )
                            .child(
                                button("dialog-ok", "확인", true)
                                    .key_click()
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
        .scrollbar_y(scrollbar::Tone::PANEL)
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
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
    let body = div()
        .id("magic-stone")
        .relative()
        .size_full()
        .bg(crate::theme::panel_glass())
        .text_color(crate::theme::text_primary())
        .child(main)
        .children(dialog);
    let head = div()
        .flex_none()
        .when(!crate::chat_log_status::is_ok(cx), |d| {
            d.child(crate::chat_log_status::banner())
        })
        .child(header(view, cx));
    framed(head, body)
}
