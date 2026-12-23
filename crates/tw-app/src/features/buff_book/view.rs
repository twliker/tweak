//! 버프 백과 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::buff_book::{self as core, Buff, CATEGORIES};
use tw_store::buff_book::{CardKind, CreationMode, PresetCard};

use super::{BuffBookView, Modal};
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::FocusAccent as _;
use crate::widgets::{button, card, icon, note};
use crate::window_frame::{WindowHeader, window_header};

type Cx<'a> = Context<'a, BuffBookView>;

fn sid(prefix: &str, id: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

/// 합산 줄 색 (기존 `text-X-300`)
fn total_color(name: &str) -> u32 {
    match name {
        "orange" => tw::ORANGE_300,
        "blue" => tw::BLUE_400,
        "cyan" => tw::CYAN_400,
        "green" => tw::GREEN_500,
        "emerald" => tw::EMERALD_400,
        "purple" => tw::PURPLE_300,
        _ => tw::SLATE_100,
    }
}

/// 누를 수 없으면 흐리게 하고 누름을 붙이지 않는다.
fn action(
    id: SharedString,
    icon_name: Option<&str>,
    label: impl Into<SharedString>,
    color: u32,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(alpha(color, 0.4))
        .bg(alpha(color, 0.12))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .when(enabled, |d| {
            d.cursor_pointer().hover(|s| s.bg(alpha(color, 0.22)))
        })
        .when(!enabled, |d| d.opacity(0.4))
        .children(icon_name.map(|n| icon(n, 13., color)))
        .child(label.into())
}

/// 기존 `.preset-new-button` (호박색 작은 단추, 못 쓰면 회색)
fn new_button(
    id: &'static str,
    icon_name: &'static str,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    let color = if enabled {
        tw::AMBER_400
    } else {
        tw::SLATE_500
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .px(px(8.))
        .py(px(6.))
        .rounded(px(8.))
        .border_1()
        .text_size(px(10.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(color))
        .map(|d| {
            if enabled {
                d.border_color(alpha(tw::AMBER_500, 0.3))
                    .bg(alpha(tw::AMBER_500, 0.08))
                    .cursor_pointer()
                    .hover(|s| {
                        s.border_color(alpha(tw::AMBER_400, 0.58))
                            .bg(alpha(tw::AMBER_500, 0.15))
                    })
            } else {
                d.border_color(alpha(tw::SLATE_400, 0.14))
                    .bg(alpha(tw::SLATE_400, 0.04))
                    .opacity(0.62)
            }
        })
        .child(icon(icon_name, 14., color))
        .child(label.into())
}

/// 기존 `.preset-card-action` (수정·삭제): 회색 글자, 올리면 호박색·빨강
fn card_action(
    id: SharedString,
    label: &'static str,
    danger: bool,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(8.))
        .py(px(7.))
        .rounded(px(7.))
        .bg(alpha(tw::WHITE, 0.035))
        .text_size(px(10.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::SLATE_400))
        .when(enabled, |d| {
            d.cursor_pointer().hover(move |s| {
                if danger {
                    s.text_color(rgb(tw::RED_400)).bg(alpha(tw::RED_500, 0.11))
                } else {
                    s.text_color(rgb(tw::AMBER_400))
                        .bg(alpha(tw::AMBER_500, 0.12))
                }
            })
        })
        .when(!enabled, |d| d.opacity(0.56))
        .child(label)
}

/// 기존 `.preset-save-actions button` (저장 호박색, 취소 회색)
fn save_button(
    id: &'static str,
    label: impl Into<SharedString>,
    primary: bool,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .px(px(12.))
        .flex_shrink_0()
        .min_h(px(34.))
        .rounded(px(10.))
        .text_size(px(11.))
        .font_weight(FontWeight::BLACK)
        .map(|d| {
            if primary {
                d.bg(rgb(tw::AMBER_500))
                    .text_color(rgb(0x271604))
                    .when(enabled, |d| d.hover(|s| s.bg(rgb(tw::AMBER_400))))
            } else {
                d.bg(rgb(tw::SLATE_700))
                    .text_color(rgb(tw::SLATE_300))
                    .hover(|s| s.bg(rgb(tw::SLATE_600)))
            }
        })
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.opacity(0.42))
        .child(label.into() as SharedString)
}

/// 기존 `.official-link`·`.clear-selection-button`: 틀 없는 글자 단추
fn text_button(
    id: &'static str,
    label: &'static str,
    trailing_icon: Option<&'static str>,
    size: f32,
    hover: u32,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .when(trailing_icon.is_some(), |d| {
            d.px(px(9.)).py(px(7.)).rounded(px(9.))
        })
        .text_size(px(size))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .when(enabled, |d| {
            d.cursor_pointer().hover(move |s| {
                let s = s.text_color(rgb(hover));
                if trailing_icon.is_some() {
                    s.bg(alpha(tw::AMBER_500, 0.08))
                } else {
                    s
                }
            })
        })
        .when(!enabled, |d| d.opacity(0.4))
        .child(label)
        .children(trailing_icon.map(|n| icon(n, 14., tw::SLATE_400)))
}

fn header() -> WindowHeader {
    window_header("zap", tw::AMBER_500, tw::AMBER_400, "버프 백과 & 계산기")
        .sub("Buff Encyclopedia")
}

// ---------- 왼쪽: 버프 백과 ----------

fn picture(buff: &Buff, narrow: bool) -> AnyElement {
    let inner = match asset_file(&buff.image) {
        Some(path) => img(path)
            .size(px(36.))
            .aspect_square()
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => icon("sparkles", 16., tw::AMBER_300).into_any_element(),
    };
    // 기존 `.buff-image-shell`: 44px(좁으면 `.buff-card-main` 첫 칸 40px), 안쪽 3px, 둥근 12px
    div()
        .size(px(if narrow { 40. } else { 44. }))
        .p(px(3.))
        .flex_none()
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_900, 0.78))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(inner)
        .into_any_element()
}

fn buff_card(
    view: &BuffBookView,
    i: usize,
    groups: &[&str],
    narrow: bool,
    cx: &mut Cx,
) -> AnyElement {
    let buff = &view.book.buffs[i];
    let state = core::card_state(buff, &view.book.selected, groups);
    let inspected = view.book.inspected.as_deref() == Some(buff.id.as_str());
    // 기존 `.buff-card` / `.selected` / `.conflicting`(호박색 점선 — 점선은 GPUI가 그리지 못해 실선)
    let border = if state.selected {
        rgb(tw::AMBER_500)
    } else if state.conflicting {
        alpha(tw::AMBER_500, 0.25)
    } else {
        alpha(tw::WHITE, 0.05)
    };
    let id = buff.id.clone();
    let inspect_id = buff.id.clone();
    let main = div()
        .id(sid("buff", i))
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        // 기존 `@media (max-width: 980px)`: 사이 8px
        .gap(px(if narrow { 8. } else { 11. }))
        .px(px(4.))
        .py(px(2.))
        .cursor_pointer()
        .key_click()
        .on_click(
            cx.listener(move |this, _, window, cx| this.inspect(inspect_id.clone(), window, cx)),
        )
        .child(picture(buff, narrow))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(if state.selected {
                            tw::AMBER_400
                        } else {
                            tw::SLATE_100
                        }))
                        .truncate()
                        .child(buff.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_300))
                        .truncate()
                        .child(buff.effect.clone()),
                ),
        )
        .child(
            // 기존 `.buff-duration`: 호박색 알약
            div()
                .flex_none()
                .px(px(8.))
                .py(px(5.))
                .rounded(px(9.))
                .border_1()
                .border_color(alpha(tw::AMBER_500, 0.16))
                .bg(alpha(tw::AMBER_500, 0.1))
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::AMBER_300))
                .child(buff.duration.clone()),
        )
        .child(icon(
            if inspected {
                "chevron-up"
            } else {
                "chevron-down"
            },
            16.,
            if inspected {
                tw::AMBER_400
            } else {
                tw::SLATE_500
            },
        ))
        .test_support();
    // 기존 `.buff-select-action`: 선택됨은 꽉 찬 호박색, 교체는 갈색, 추가는 흐린 회색 (올리면 호박색)
    let (pick_icon, icon_size, text, bg, line) = if state.selected {
        (
            "check",
            16.,
            0x271604,
            rgb(tw::AMBER_500),
            rgb(tw::AMBER_500),
        )
    } else if state.conflicting {
        (
            "refresh-cw",
            14.,
            0xfde68a,
            alpha(0x92400e, 0.22),
            alpha(tw::AMBER_400, 0.34),
        )
    } else {
        (
            "plus",
            16.,
            tw::SLATE_300,
            alpha(tw::WHITE, 0.035),
            alpha(tw::WHITE, 0.1),
        )
    };
    let plain = !state.selected && !state.conflicting;
    let pick = div()
        .id(sid("pick", i))
        .flex()
        .flex_none()
        .min_w(px(if narrow { 56. } else { 62. }))
        .items_center()
        .justify_center()
        .gap(px(5.))
        .px(px(9.))
        .rounded(px(10.))
        .border_1()
        .border_color(line)
        .bg(bg)
        .cursor_pointer()
        .text_size(px(11.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(text))
        .when(plain, |d| {
            d.hover(|s| {
                s.text_color(rgb(tw::AMBER_400))
                    .border_color(alpha(tw::AMBER_400, 0.38))
                    .bg(alpha(tw::AMBER_500, 0.1))
            })
        })
        .child(icon(pick_icon, icon_size, text))
        .child(state.action_label())
        .key_click()
        .on_click(cx.listener(move |this, _, window, cx| this.toggle(id.clone(), window, cx)))
        .test_support();
    div()
        .id(sid("card", i))
        // 스크롤 목록 안에서 줄어들면 펼친 설명이 다음 카드를 덮는다.
        .flex_shrink_0()
        .p(px(8.))
        .min_h(px(70.))
        .rounded(px(14.))
        .border_1()
        .border_color(border)
        .map(|d| {
            if state.selected {
                d.bg(linear_gradient(
                    145.,
                    linear_color_stop(alpha(tw::AMBER_500, 0.15), 0.),
                    linear_color_stop(alpha(tw::AMBER_500, 0.06), 1.),
                ))
                // 기존 `.buff-card.selected`: 안쪽 호박빛 + `0 8px 24px` 검정 .2
                .shadow(vec![
                    crate::theme::css_inset(0., 0., 30., 0., tw::AMBER_500, 0.05),
                    crate::theme::css_shadow(8., 24., 0., 0, 0.2),
                ])
            } else {
                d.bg(alpha(0x1e233c, 0.4)).hover(|s| {
                    s.bg(alpha(tw::AMBER_500, 0.05))
                        .border_color(alpha(tw::AMBER_500, 0.3))
                        // 기존 `.buff-card:hover` `0 6px 18px` 검정 .18
                        .shadow(vec![crate::theme::css_shadow(6., 18., 0., 0, 0.18)])
                })
            }
        })
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_stretch()
                .gap(px(8.))
                .child(main)
                .child(pick),
        )
        .when(inspected, |d| {
            d.child(
                div()
                    .id(sid("detail", i))
                    .pt(px(8.))
                    .border_t_1()
                    .border_color(alpha(tw::WHITE, 0.06))
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(tw::SLATE_300))
                            .child(buff.description_text().to_string()),
                    )
                    .child(div().flex().flex_wrap().gap(px(5.)).children(
                        buff.detail_tags(state.conflicting).into_iter().map(|t| {
                            div()
                                .px(px(7.))
                                .py(px(2.))
                                .rounded(px(6.))
                                .bg(alpha(tw::WHITE, 0.06))
                                .text_size(px(11.))
                                .text_color(rgb(tw::SLATE_400))
                                .child(t)
                        }),
                    ))
                    .test_support(),
            )
        })
        .into_any_element()
}

/// 기존 `@media (max-width: 980px)`의 창 너비
const NARROW: f32 = 980.;

/// 기존 `.buff-summary-footer`: 합산 효과 (6칸, 좁으면 3칸)
fn summary(view: &BuffBookView, narrow: bool) -> AnyElement {
    let n = view.book.selected.len();
    let selected = view.book.selected_buffs();
    let rows = core::totals(&selected);
    let parts = core::damage_parts(&selected);
    // 기존 `.summary-empty`: 점선 테두리 상자
    let empty = |text: String| {
        div()
            .p(px(12.))
            .border_1()
            .border_dashed()
            .border_color(alpha(tw::WHITE, 0.1))
            .rounded(px(10.))
            .text_center()
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_500))
            .child(text)
            .into_any_element()
    };
    let body: AnyElement = if n == 0 {
        empty("버프를 선택하면 합산 수치가 여기에 표시됩니다.".into())
    } else if rows.is_empty() {
        empty(format!("{n}개 선택 · 합산 가능한 수치 없음"))
    } else {
        div()
            .grid()
            .grid_cols(if narrow { 3 } else { 6 })
            .gap(px(6.))
            .children(rows.into_iter().map(|(label, value, color)| {
                // 기존 `.stat-card`: 안쪽 7·9, 둥근 10, 흰 .08 테두리, 흰 .035 바탕
                div()
                    .min_w_0()
                    .px(px(9.))
                    .py(px(7.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.08))
                    .bg(alpha(tw::WHITE, 0.035))
                    .flex()
                    .flex_col()
                    .gap(px(1.))
                    .child(
                        div()
                            .text_size(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_400))
                            .child(label),
                    )
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(total_color(color)))
                            .truncate()
                            .child(value),
                    )
            }))
            .into_any_element()
    };
    div()
        .id("summary")
        .flex_none()
        .pt(px(11.))
        .px(px(16.))
        .pb(px(12.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .bg(alpha(tw::SLATE_900, 0.97))
        .shadow(vec![crate::theme::css_shadow(
            -10., 24., 0., 0x020617, 0.22,
        )])
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(
                    div()
                        .child(
                            div()
                                .text_size(px(10.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::AMBER_500))
                                .letter_spacing(0.08)
                                .child("TOTAL BUFF EFFECT"),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .text_size(px(10.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_500))
                                .child("선택한 버프의 합산 효과를 실시간으로 계산합니다."),
                        ),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::AMBER_300))
                        .child(format!("{n}개 선택")),
                ),
        )
        .child(body)
        .children((!parts.is_empty()).then(|| {
            // 대미지는 종류마다 한도가 있다. 넘은 종류만 주황색
            div()
                .id("damage-parts")
                .flex()
                .flex_wrap()
                .gap(px(8.))
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child("대미지")
                .children(parts.iter().map(|p| {
                    div()
                        .when(p.over() > 0.0, |d| d.text_color(rgb(tw::ORANGE_300)))
                        .child(p.text())
                }))
                .test_support()
        }))
        .test_support()
        .into_any_element()
}

fn left_pane(view: &BuffBookView, narrow: bool, cx: &mut Cx) -> Div {
    let visible = view.book.visible();
    let groups = core::active_groups(&view.book.buffs, &view.book.selected);
    let cards: Vec<AnyElement> = visible
        .iter()
        .map(|&i| buff_card(view, i, &groups, narrow, cx))
        .collect();
    let empty = visible.is_empty().then(|| {
        div()
            .id("buff-empty")
            .py(px(60.))
            .flex()
            .justify_center()
            .text_size(px(13.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_300))
            .child(core::empty_text(
                view.book.selected_only,
                view.book.selected.len(),
            ))
            .test_support()
    });
    // 기존 `#category-container`: 한 줄, 간격 8
    let chips = div()
        .flex()
        .flex_wrap()
        .gap(px(8.))
        .children(CATEGORIES.iter().enumerate().map(|(n, &(key, label))| {
            let active = view.book.category == key;
            div()
                .id(sid("category", n))
                // 기존 `.cat-chip`: 7×12, 둥글기 12, 12px 800, 흰 .03 바탕·.08 테두리·slate-300 글.
                // 고르면 #d97706 바탕·amber-500 테두리·흰 글·그림자.
                .px(px(12.))
                .py(px(7.))
                .rounded(px(12.))
                .border_1()
                .text_size(px(12.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(rgb(0xd97706))
                        .border_color(rgb(tw::AMBER_500))
                        .text_color(rgb(tw::WHITE))
                        .shadow(vec![BoxShadow {
                            color: alpha(0xd97706, 0.3).into(),
                            offset: point(px(0.), px(4.)),
                            blur_radius: px(12.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                })
                .when(!active, |d| {
                    d.bg(alpha(tw::WHITE, 0.03))
                        .border_color(alpha(tw::WHITE, 0.08))
                        .text_color(rgb(tw::SLATE_300))
                        .hover(|s| {
                            s.bg(alpha(tw::AMBER_500, 0.1))
                                .text_color(rgb(tw::AMBER_400))
                        })
                })
                .key_click()
                .on_click(
                    cx.listener(move |this, _, window, cx| this.set_category(key, window, cx)),
                )
                .child(label)
                .test_support()
                .into_any_element()
        }));
    let only_color = if view.book.selected_only {
        tw::AMBER_400
    } else {
        tw::SLATE_400
    };
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .border_r_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(
            // 기존 `.catalog-head`: 안쪽 16·18·13, 줄 사이 `mt-3`
            div()
                .pt(px(16.))
                .px(px(18.))
                .pb(px(13.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .font_weight(FontWeight::BOLD)
                                        .child("버프 백과"),
                                )
                                .child(note(
                                    "카드를 눌러 설명을 보고, 오른쪽 선택 버튼으로 조합에 추가하세요.",
                                )),
                        )
                        .child(
                            text_button("official", "공식 안내", Some("external-link"), 11., tw::AMBER_400, true)
                                .key_click().on_click(cx.listener(|this, _, _, cx| this.open_official(cx)))
                                .test_support(),
                        ),
                )
                // 기존 검색 칸: 높이 46(`py-3 text-sm`), 둥근 12, 검정 40%, 안쪽 왼쪽 돋보기 20
                .child(
                    crate::widgets::dark_input(&view.search, 46.)
                        .text_size(px(14.))
                        .prefix(icon("search", 20., tw::SLATE_500))
                        .focus_accent(&view.search, alpha(tw::AMBER_500, 0.5), cx),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(div().flex_1().child(chips))
                        .child(
                            action(
                                "selected-only".into(),
                                Some("list-checks"),
                                "선택만",
                                only_color,
                                true,
                            )
                            .key_click().on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_selected_only(window, cx)
                            }))
                            .test_support(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(
                            div()
                                .id("result-count")
                                .child(core::count_text(visible.len(), view.book.buffs.len()))
                                .test_support(),
                        )
                        .child("같은 종류는 새 선택으로 자동 교체"),
                ),
        )
        .child(
            div()
                .id("buff-list")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .scrollbar_y(Tone::WHITE_6)
                // 기존 `p-4 gap-2`
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .children(cards)
                .children(empty),
        )
        .child(summary(view, narrow))
}

// ---------- 오른쪽: 계산 조합과 프리셋 ----------

fn preset_card(n: usize, c: &PresetCard, cx: &mut Cx) -> AnyElement {
    // 기존 `.preset-card` (사용 중·수정 중·생성 중 모두 호박색)
    let strong = c.editing || c.creating;
    let border = if strong {
        rgb(tw::AMBER_500)
    } else if c.active || c.modified {
        alpha(tw::AMBER_500, 0.72)
    } else {
        alpha(tw::WHITE, 0.09)
    };
    let kind = c.kind.clone();
    let main = div()
        .id(sid("preset", n))
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(2.))
        .cursor_pointer()
        .key_click()
        .on_click(cx.listener(move |this, _, window, cx| this.apply_card(kind.clone(), window, cx)))
        // 기존 `.preset-card-title-row`: 이름 왼쪽, 배지 오른쪽 끝
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(if c.active || strong {
                            tw::AMBER_300
                        } else {
                            tw::SLATE_200
                        }))
                        .child(c.name.clone()),
                )
                .when(!c.badge.is_empty(), |d| {
                    d.child(
                        div()
                            .flex_none()
                            .px(px(5.))
                            .py(px(2.))
                            .rounded(px(6.))
                            .border_1()
                            .when(strong, |d| {
                                d.border_color(rgb(tw::AMBER_400))
                                    .bg(rgb(tw::AMBER_400))
                                    .text_color(rgb(0x271604))
                            })
                            .when(!strong, |d| {
                                d.border_color(alpha(tw::AMBER_500, 0.32))
                                    .bg(alpha(0x78350f, 0.22))
                                    .text_color(rgb(tw::AMBER_300))
                            })
                            .text_size(px(9.))
                            .font_weight(FontWeight::BLACK)
                            .child(c.badge.clone()),
                    )
                }),
        )
        // 기존 `.preset-card-meta`: 10px 굵은 slate-500
        .child(
            div()
                .mt(px(1.))
                .text_size(px(10.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(tw::SLATE_500))
                .child(c.meta.clone()),
        )
        .test_support();
    let actions = match &c.kind {
        CardKind::User(id) => {
            let (edit_id, delete_id) = (id.clone(), id.clone());
            let editable = !c.editing;
            Some(
                // 기존 `.preset-card-actions`: 왼쪽 선, 패딩 6, 사이 3
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(3.))
                    .p(px(6.))
                    .border_l_1()
                    .border_color(alpha(tw::WHITE, 0.07))
                    .child(
                        card_action(sid("edit", n), "수정", false, editable)
                            .when(editable, |d| {
                                d.key_click()
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.begin_editing(edit_id.clone(), window, cx)
                                    }))
                            })
                            .test_support(),
                    )
                    .child(
                        card_action(sid("delete", n), "삭제", true, true)
                            .key_click()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.ask_delete(delete_id.clone(), cx)
                            }))
                            .test_support(),
                    ),
            )
        }
        _ => None,
    };
    let idle = !(c.active || strong);
    div()
        .rounded(px(11.))
        .border_1()
        .border_color(border)
        .when(idle, |d| {
            d.hover(|s| {
                s.border_color(alpha(tw::AMBER_400, 0.34))
                    .bg(alpha(0x78350f, 0.08))
            })
        })
        .bg(if strong {
            alpha(0x92400e, 0.24)
        } else if c.active {
            alpha(0x78350f, 0.16)
        } else {
            alpha(0x020617, 0.48)
        })
        // 기존: 수정·생성 중 `inset 3px 0 0 #fbbf24, 0 0 18px` 호박 .1,
        // 사용 중 `inset 3px 0 0 #f59e0b, 0 0 0 1px` 호박 .08.
        // 왼쪽 띠는 안쪽 그림자로 그린다: 따로 둔 막대는 둥근 모서리를 따라 잘리지 않아 모서리 밖으로 각지게 튀어나왔다.
        .map(|d| {
            if strong {
                d.shadow(vec![
                    crate::theme::css_inset(3., 0., 0., 0., tw::AMBER_400, 1.),
                    crate::theme::css_shadow(0., 18., 0., tw::AMBER_500, 0.1),
                ])
            } else if c.active {
                d.shadow(vec![
                    crate::theme::css_inset(3., 0., 0., 0., tw::AMBER_500, 1.),
                    crate::theme::css_shadow(0., 0., 1., tw::AMBER_500, 0.08),
                ])
            } else {
                d
            }
        })
        .flex()
        .child(main.pl(px(12.)).pr(px(10.)).py(px(9.)))
        .children(actions)
        .into_any_element()
}

fn footer(view: &BuffBookView, cx: &mut Cx) -> AnyElement {
    let f = &view.book.footer;
    let can_save = view.book.creation.2 > 0;
    div()
        .id("preset-footer")
        .p(px(12.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .bg(alpha(tw::BLACK, 0.25))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .child(f.title.clone()),
        )
        .child(note(f.description.clone()))
        .children(f.status.clone().map(|(name, mode)| {
            div()
                .id("editing-status")
                .flex()
                .gap(px(4.))
                .items_center()
                .gap(px(7.))
                .px(px(9.))
                .py(px(7.))
                .rounded(px(8.))
                .border_1()
                .border_color(alpha(tw::AMBER_500, 0.36))
                .text_size(px(12.))
                .text_color(rgb(tw::AMBER_300))
                .child(div().size(px(7.)).rounded_full().bg(rgb(tw::AMBER_500)))
                .child(
                    div()
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(0xf8fafc))
                        .child(name),
                )
                .child(mode)
                .test_support()
        }))
        .when(f.fields, |d| {
            d.child(Input::new(&view.name).no_menu().focus_accent(
                &view.name,
                alpha(tw::AMBER_500, 0.6),
                cx,
            ))
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap(px(7.))
                    .child(
                        save_button("cancel-edit", f.cancel_label.clone(), false, true)
                            .key_click()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.cancel_editing(window, cx)),
                            )
                            .test_support(),
                    )
                    .child(
                        save_button("save-preset", f.save_label.clone(), true, can_save)
                            .when(can_save, |d| {
                                d.key_click().on_click(
                                    cx.listener(|this, _, window, cx| this.save(window, cx)),
                                )
                            })
                            .test_support(),
                    ),
            )
        })
        .test_support()
        .into_any_element()
}

fn right_pane(view: &BuffBookView, narrow: bool, cx: &mut Cx) -> Div {
    let n = view.book.selected.len();
    let (empty_ok, selected_ok) = view.book.creation_enabled();
    let source = view.book.creation.2;
    let cards: Vec<AnyElement> = view
        .book
        .cards
        .iter()
        .enumerate()
        .map(|(i, c)| preset_card(i, c, cx))
        .collect();
    // 기존 `.buff-workspace`: 오른쪽 340px, 창 너비 980px 이하면 310px
    div()
        .w(px(if narrow { 310. } else { 340. }))
        .flex_none()
        .flex()
        .flex_col()
        .child(
            div()
                .p(px(14.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.08))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .child("계산 조합"),
                        )
                        .child(
                            div()
                                .id("selection-count")
                                .px(px(10.))
                                .py(px(4.))
                                .rounded(px(8.))
                                .border_1()
                                .border_color(alpha(tw::AMBER_500, 0.2))
                                .bg(alpha(tw::AMBER_500, 0.1))
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::AMBER_300))
                                .child(format!("{n}개"))
                                .test_support(),
                        )
                        .child(
                            text_button("clear-selection", "전체 해제", None, 10., tw::RED_400, n > 0)
                                .when(n > 0, |d| {
                                    d.key_click().on_click(cx.listener(|this, _, _, cx| this.ask_clear(cx)))
                                })
                                .test_support(),
                        ),
                )
                .child(
                    div()
                        .id("preset-label")
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .child(view.book.label.clone())
                        .test_support(),
                ),
        )
        .child(
            div()
                .id("preset-section")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .scrollbar_y(Tone::WHITE_6)
                .p(px(14.))
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .child("프리셋 선택 및 관리"),
                        )
                        .child(note(format!("사용자 프리셋 {}개", view.book.user_count))),
                )
                .child(note(
                    "프리셋 없이 계산하거나, 저장된 조합을 적용·수정·삭제할 수 있습니다. 선택한 버프는 왼쪽의 ‘선택만’에서 확인하세요.",
                ))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(
                            new_button("begin-empty", "file-plus-2", "빈 프리셋 만들기", empty_ok)
                                .when(empty_ok, |d| {
                                    d.key_click().on_click(cx.listener(|this, _, window, cx| {
                                        this.begin_creation(CreationMode::Empty, window, cx)
                                    }))
                                })
                                .test_support(),
                        )
                        .child(
                            new_button(
                                "begin-selected",
                                "copy-plus",
                                format!("선택된 버프로 프리셋 만들기 ({source})"),
                                selected_ok,
                            )
                            .when(selected_ok, |d| {
                                d.key_click().on_click(cx.listener(|this, _, window, cx| {
                                    this.begin_creation(CreationMode::Selected, window, cx)
                                }))
                            })
                            .test_support(),
                        ),
                )
                .children(cards)
                .when(view.book.user_count == 0 && !view.book.creating, |d| {
                    d.child(
                        div()
                            .id("preset-list-empty")
                            .py(px(7.))
                            .text_center()
                            .text_size(px(10.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_500))
                            .child("저장한 사용자 프리셋이 없습니다.")
                            .test_support(),
                    )
                }),
        )
        .child(footer(view, cx))
}

fn dialog(view: &BuffBookView, cx: &mut Cx) -> Option<impl IntoElement + use<>> {
    let modal = view.modal.clone()?;
    let confirm = !matches!(modal, Modal::Alert(_));
    let mut buttons = div().flex().justify_end().gap(px(6.));
    if confirm {
        buttons = buttons.child(
            button("dialog-cancel", "취소", false)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.cancel_modal(cx)))
                .test_support(),
        );
    }
    buttons = buttons.child(
        button("dialog-ok", "확인", true)
            .key_click()
            .on_click(cx.listener(|this, _, window, cx| this.confirm_modal(window, cx)))
            .test_support(),
    );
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
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child(if confirm { "확인" } else { "알림" }),
                    )
                    .child(div().text_size(px(12.)).child(modal.text()))
                    .child(buttons),
            )
            .test_support(),
    )
}

pub fn render(
    view: &mut BuffBookView,
    window: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let narrow = f32::from(window.viewport_size().width) <= NARROW;
    let left = left_pane(view, narrow, cx);
    let right = right_pane(view, narrow, cx);
    div()
        .track_focus(&view.focus)
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::window_bg())
        .text_color(rgb(tw::SLATE_200))
        .when(!crate::chat_log_status::is_ok(cx), |d| {
            d.child(crate::chat_log_status::banner())
        })
        .child(header())
        .children(crate::profile_tools::context_line(cx))
        .child(div().flex_1().min_h_0().flex().child(left).child(right))
        .children(dialog(view, cx))
}
