//! 장비 기댓값 계산기 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::equipment_sim::{
    CUSTOM_LABEL, CUSTOM_PRESET, Currency, ENCHANT_PRESETS, EnchantPrice, EnchantStat,
    EnhancePrice, Field, IncryptPrice, IncryptType, NO_PENALTY_RATES, STAGE_HEADERS,
};

use super::{EquipmentSimView, Tab};
use crate::theme::{alpha, tw};
use crate::widgets::{
    FocusLook, FocusLookExt as _, Select, card, check_mark, icon, input_height, note, tool_input,
};
use crate::window_frame::window_header;
use gpui_kit::component::input::InputState;

type Cx<'a> = Context<'a, EquipmentSimView>;

fn sid(prefix: &str, id: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

fn section_title(icon_name: &str, text: &str, color: u32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(16.))
        .line_height(px(24.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(icon(icon_name, 16., color))
        .child(text.to_string())
}

/// 기존 수수료 묶음의 작은 소제목 (`mt-4 pt-3 border-t`, `text-xs text-slate-300`, 아이콘만 창 색).
/// 카드 간격 16이 위 `mt-4`가 되고, 아래 칸과는 기존 `mb-2`(8)만 띄운다.
fn sub_title(text: &str, icon_color: u32) -> Div {
    div()
        .mb(px(-8.))
        .pt(px(12.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_300))
        .child(icon("coins", 14., icon_color))
        .child(text.to_string())
}

/// 기존 `text-xs font-bold` 이름표 (글 12, 줄 16)
fn label_text(text: impl Into<SharedString>) -> Div {
    weighted_label(text, FontWeight::BOLD)
}

/// 이름표. 수수료·단가 묶음은 기존 `font-medium`: 원본 화면에서는 보통 굵기로 보인다
/// (우리 글꼴에는 500이 없어 MEDIUM을 주면 SemiBold로 그려진다).
fn weighted_label(text: impl Into<SharedString>, weight: FontWeight) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .font_weight(weight)
        .text_color(rgb(tw::SLATE_400))
        .child(text.into())
}

/// 고르기 칸에 들어갈 선택지 하나
type Pick = Box<dyn Fn(&ClickEvent, &mut Window, &mut App)>;
type Choice = (SharedString, SharedString, bool, Pick);

fn choice(
    id: SharedString,
    label: impl Into<SharedString>,
    on: bool,
    pick: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> Choice {
    (id, label.into(), on, Box::new(pick))
}

/// 이름과 고르기 칸
fn option_row(
    id: &'static str,
    label: impl Into<SharedString>,
    choices: Vec<Choice>,
    enabled: bool,
) -> Div {
    weighted_option_row(id, label, choices, enabled, FontWeight::BOLD)
}

fn weighted_option_row(
    id: &'static str,
    label: impl Into<SharedString>,
    choices: Vec<Choice>,
    enabled: bool,
    weight: FontWeight,
) -> Div {
    let select = choices.into_iter().fold(
        Select::new(id).color(tw::INDIGO_500).disabled(!enabled),
        |s, (id, label, on, pick)| s.option(id, label, on, pick),
    );
    div()
        .flex_1()
        .min_w(px(180.))
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(weighted_label(label, weight))
        .child(select)
}

/// 기존 요약 배지 (`text-xs font-bold bg-*-500/10 border-*-500/20`, 인챈트는 알약 모양)
fn badge(
    id: &'static str,
    text: String,
    (color, base): (u32, u32),
    pill: bool,
) -> impl IntoElement + use<> {
    div()
        .id(id)
        .px(px(if pill { 10. } else { 8. }))
        .py(px(2.))
        .map(|d| {
            if pill {
                d.rounded_full()
            } else {
                d.rounded(px(4.))
            }
        })
        .bg(alpha(base, 0.1))
        .border_1()
        .border_color(alpha(base, 0.2))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(text)
        .test_support()
}

/// 기존 `.field`: #090d18 바탕, 흰 .12 테두리, 둥글기 10, 흰 글
/// 기존 `.field` (+ `:focus`: #6366f1 테두리, 남색 .2 띠 2px)
fn sim_field(state: &Entity<InputState>, cx: &App) -> gpui_kit::component::input::Input {
    tool_input(state)
        .bg(rgb(0x090d18))
        .border_color(alpha(tw::WHITE, 0.12))
        .rounded(px(10.))
        .text_color(rgb(tw::WHITE))
        .focus_look(
            state,
            FocusLook::border(rgb(tw::INDIGO_500)).ring(2., alpha(tw::INDIGO_500, 0.2)),
            cx,
        )
}

/// 수수료·단가 칸 (기존 `font-medium` 이름표, 오른쪽 정렬)
fn number_field(view: &EquipmentSimView, f: Field, label: String, cx: &App) -> Div {
    weighted_field(view, f, label, true, FontWeight::NORMAL, cx)
}

/// 기존: 단가 칸만 오른쪽 정렬(`text-right`), 횟수·축복치 칸은 왼쪽 정렬
fn aligned_field(view: &EquipmentSimView, f: Field, label: String, right: bool, cx: &App) -> Div {
    weighted_field(view, f, label, right, FontWeight::BOLD, cx)
}

fn weighted_field(
    view: &EquipmentSimView,
    f: Field,
    label: String,
    right: bool,
    weight: FontWeight,
    cx: &App,
) -> Div {
    let enabled = view.forms.enabled(f);
    div()
        .flex_1()
        .min_w(px(120.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .when(!enabled, |d| d.opacity(0.5))
        .child(weighted_label(label, weight))
        .child(
            input_height(sim_field(view.input(f), cx), 34.)
                .when(right, |i| i.text_right())
                .disabled(!enabled),
        )
}

/// 같은 너비 두 칸으로 나누는 줄 (기존 4칸 격자의 반쪽)
fn half_row() -> Div {
    div().flex().gap(px(12.))
}

fn fee_label(f: Field, c: Currency) -> String {
    if f.label() == "1회 수수료" {
        c.fee_label()
    } else {
        f.label().to_string()
    }
}

/// 기존 `grid grid-cols-N gap-2.5`: 재화 고르기와 단가 칸이 같은 너비로 한 줄에 놓인다.
fn fee_row(
    currency: Div,
    view: &EquipmentSimView,
    fields: &[Field],
    cur: Currency,
    cx: &App,
) -> Div {
    div()
        .flex()
        .items_end()
        .gap(px(10.))
        .child(currency.min_w_0())
        .children(
            fields
                .iter()
                .map(|&f| number_field(view, f, fee_label(f, cur), cx).min_w_0()),
        )
}

fn currency_row(
    prefix: &'static str,
    current: Currency,
    cx: &mut Cx,
    set: fn(&mut tw_core::tools::equipment_sim::Forms, Currency),
) -> Div {
    let chips = [Currency::Seed, Currency::Elso]
        .into_iter()
        .map(|c| {
            choice(
                sid(prefix, c.key()),
                c.option_label(),
                current == c,
                cx.listener(move |this, _, window, cx| this.edit(window, cx, |f| set(f, c))),
            )
        })
        .collect();
    weighted_option_row(prefix, "수수료 지불 재화", chips, true, FontWeight::NORMAL)
}

/// 결과 칸 하나 (제목, 큰 값, 작은 값들)
fn metric(
    id: SharedString,
    title: &str,
    values: &[String],
    color: u32,
) -> impl IntoElement + use<> {
    let mut d = div()
        .id(id)
        .flex_1()
        .min_w(px(170.))
        .px(px(14.))
        .py(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.25))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .flex()
        .flex_col()
        .child(
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(rgb(tw::SLATE_400))
                .child(title.to_string()),
        );
    // 기존: 소모 기댓값 칸은 `text-xs font-bold text-slate-200` 두 줄(줄 16), 나머지는 큰 값(text-lg 줄 28, 총 비용은 text-base 줄 24)
    // + 11px 설명(최소 12px, 본문 줄 높이 1.5 → 18)
    let compact = color == tw::SLATE_200;
    let (main, main_line) = if color == tw::INDIGO_300 {
        (16., 24.)
    } else {
        (18., 28.)
    };
    for (i, v) in values.iter().enumerate() {
        d = d.child(if compact {
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(v.clone())
        } else if i == 0 {
            div()
                .text_size(px(main))
                .line_height(px(main_line))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(v.clone())
        } else {
            div()
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(rgb(tw::SLATE_400))
                .child(v.clone())
        });
    }
    d.test_support()
}

fn metrics(tab: &str, items: &[(String, Vec<String>)], colors: [u32; 4]) -> Div {
    // 기존 `grid grid-cols-4 gap-2.5`
    div().flex().flex_wrap().gap(px(10.)).children(
        items
            .iter()
            .enumerate()
            .map(|(i, (t, v))| metric(sid(&format!("metric-{tab}"), i), t, v, colors[i % 4])),
    )
}

fn tabs(view: &EquipmentSimView, cx: &mut Cx) -> Div {
    div().flex().gap(px(8.)).children(Tab::ALL.iter().map(|&t| {
        let active = view.tab == t;
        div()
            .id(sid("tab", t.key()))
            .flex()
            .items_center()
            .flex_1()
            .justify_center()
            .gap(px(8.))
            .px(px(16.))
            .py(px(10.))
            .rounded(px(12.))
            .border_1()
            .cursor_pointer()
            .text_size(px(14.))
            .font_weight(FontWeight::BOLD)
            // 기존 `.nav-tab.active`: 남보라 비스듬한 그라데이션 + 남색 테두리·그림자
            .when(active, |d| {
                d.bg(linear_gradient(
                    135.,
                    linear_color_stop(alpha(tw::INDIGO_500, 0.25), 0.),
                    linear_color_stop(alpha(tw::VIOLET_500, 0.25), 1.),
                ))
                .border_color(alpha(tw::INDIGO_500, 0.5))
                .shadow(vec![BoxShadow {
                    color: alpha(tw::INDIGO_500, 0.15).into(),
                    offset: point(px(0.), px(4.)),
                    blur_radius: px(12.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .text_color(rgb(tw::INDIGO_200))
            })
            .when(!active, |d| {
                d.bg(alpha(tw::WHITE, 0.03))
                    .border_color(alpha(tw::WHITE, 0.06))
                    .text_color(rgb(tw::SLATE_400))
                    // 기존 `.nav-tab:hover`: 흰 .06 바탕, #e2e8f0 글자
                    .hover(|s| s.bg(alpha(tw::WHITE, 0.06)).text_color(rgb(tw::SLATE_200)))
            })
            .child(icon(
                t.icon(),
                16.,
                match t {
                    Tab::Enhance => tw::AMBER_400,
                    Tab::Enchant => tw::CYAN_400,
                    Tab::Incrypt => tw::ROSE_400,
                },
            ))
            .child(t.label())
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.set_tab(t, cx)))
            .test_support()
    }))
}

// ---------------------------------------------------------------------------
// 강화
// ---------------------------------------------------------------------------

fn enhance(view: &EquipmentSimView, cx: &mut Cx) -> Vec<AnyElement> {
    let e = &view.forms.enhance;
    let res = e.view();
    let cur = (0..20)
        .map(|i| {
            choice(
                sid("cur", i),
                format!("{i}강"),
                e.current == i,
                cx.listener(move |this, _, window, cx| {
                    this.edit(window, cx, |f| f.enhance.set_current(i))
                }),
            )
        })
        .collect();
    let target = (1..=20)
        .map(|i| {
            choice(
                sid("target", i),
                format!("{i}강"),
                e.target == i,
                cx.listener(move |this, _, window, cx| {
                    this.edit(window, cx, |f| f.enhance.set_target(i))
                }),
            )
        })
        .collect();
    let mut options = div()
        .flex()
        .flex_wrap()
        .gap(px(10.))
        .child(option_row("current", "현재 단계", cur, true))
        .child(option_row("goal", "목표 단계", target, true));
    if e.no_penalty {
        let rates = NO_PENALTY_RATES
            .iter()
            .enumerate()
            .map(|(i, r)| {
                choice(
                    sid("rate", i),
                    r.2,
                    e.rate == i,
                    cx.listener(move |this, _, window, cx| {
                        this.edit(window, cx, |f| f.enhance.rate = i)
                    }),
                )
            })
            .collect();
        options = options.child(option_row("rate", "강화권 확률", rates, true));
    } else {
        let lucky = (0..=5)
            .map(|n| {
                let label = if n == 0 {
                    "미사용 (0개)".to_string()
                } else {
                    format!("{n}개 (+{n}%p)")
                };
                choice(
                    sid("lucky", n),
                    label,
                    e.lucky == n,
                    cx.listener(move |this, _, window, cx| {
                        this.edit(window, cx, |f| f.enhance.lucky = n)
                    }),
                )
            })
            .collect();
        let talisman = (0..=5)
            .map(|n| {
                let label = if n == 0 {
                    "미사용 (0개)".to_string()
                } else {
                    format!("{n}개 (페널티 -{}%p)", n * 10)
                };
                choice(
                    sid("talisman", n),
                    label,
                    e.talisman == n,
                    cx.listener(move |this, _, window, cx| {
                        this.edit(window, cx, |f| f.enhance.talisman = n)
                    }),
                )
            })
            .collect();
        options = options
            .child(option_row("lucky", "장비 강화 행운석", lucky, true))
            .child(option_row(
                "talisman",
                "장비 강화 부적 (7강~)",
                talisman,
                true,
            ));
    }
    let no_penalty = e.no_penalty;
    let settings = card()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                // 기존 제목 줄 `mb-3`: 카드 간격 16에서 4를 뺀다
                .mb(px(-4.))
                .child(section_title(
                    "settings",
                    "강화 옵션 및 단가 설정",
                    tw::AMBER_300,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        // 원본 `<label><input type="checkbox">노패널티 강화권 사용</label>`: 줄 전체를 누른다.
                        .id("toggle-nopenalty")
                        .cursor_pointer()
                        .child(check_mark(no_penalty, 16., tw::AMBER_500))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_400))
                                .child("노패널티 강화권 사용"),
                        )
                        .key_click()
                        .on_click(cx.listener(|this, _, window, cx| {
                            this.edit(window, cx, |f| f.enhance.no_penalty = !f.enhance.no_penalty)
                        }))
                        .test_support(),
                ),
        )
        .child(options)
        .child(sub_title(
            "강화 수수료 재화 및 재료 단가 설정",
            tw::AMBER_400,
        ))
        .child(fee_row(
            currency_row("enhance-cur", e.currency, cx, |f, c| f.enhance.currency = c),
            view,
            &[
                Field::Enhance(EnhancePrice::Fee),
                Field::Enhance(EnhancePrice::Stone),
                Field::Enhance(EnhancePrice::Talisman),
                Field::Enhance(EnhancePrice::Scroll),
            ],
            e.currency,
            cx,
        ));
    // 기존 결과 카드 `space-y-3`
    let mut result = card()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title(
                    "trending-up",
                    "마르코프 흡수 연쇄 기댓값 분석",
                    tw::INDIGO_300,
                ))
                .child(note("옵션 변경 시 실시간 자동 계산")),
        )
        .child(metrics(
            "enhance",
            &res.metrics,
            [tw::AMBER_300, tw::ROSE_400, tw::SLATE_200, tw::INDIGO_300],
        ));
    if !res.rows.is_empty() {
        let widths = [90., 110., 120., 100., 140., 100., 140.];
        let cell = |i: usize| {
            div()
                .w(px(widths[i]))
                .flex_none()
                .flex()
                .flex_col()
                .when(i > 0, |d| d.items_end())
        };
        let mut table = div()
            .id("stage-table")
            // 기존 표 감싸개 `pt-1`
            .mt(px(4.))
            .flex()
            .flex_col()
            .rounded(px(8.))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.1))
            .text_size(px(12.))
            // 기존 `table.text-xs`의 줄 높이 16, 칸 `p-2`
            .line_height(px(16.))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .px(px(6.))
                    .py(px(8.))
                    .bg(alpha(tw::WHITE, 0.05))
                    .text_color(rgb(tw::SLATE_400))
                    .children(
                        STAGE_HEADERS
                            .iter()
                            .enumerate()
                            .map(|(i, h)| cell(i).child(h.to_string())),
                    ),
            )
            .test_support();
        for r in &res.rows {
            let small = |t: &Option<String>| {
                t.clone().map(|t| {
                    // 기존 `text-[10px]` (style.css 최소 12px 규칙으로 12px)
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .child(t)
                })
            };
            table = table.child(
                div()
                    .id(sid("stage-row", r.stage))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .px(px(6.))
                    .py(px(8.))
                    .border_t_1()
                    .border_color(alpha(tw::WHITE, 0.05))
                    .child(
                        cell(0)
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_200))
                            .child(r.label.clone()),
                    )
                    .child(
                        cell(1)
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::EMERALD_400))
                                    .child(r.rate.clone()),
                            )
                            .children(r.penalty.clone().map(|p| {
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(tw::RED_400))
                                    .child(p)
                            })),
                    )
                    .child(
                        cell(2).child(
                            // 기존 `bg-slate-900 border-white/15 rounded text-xs text-amber-200 focus:border-amber-400`
                            input_height(tool_input(&view.stage_inputs[r.stage]), 26.)
                                .w(px(96.))
                                .text_size(px(12.))
                                .rounded(px(4.))
                                .bg(rgb(tw::SLATE_900))
                                .border_color(alpha(tw::WHITE, 0.15))
                                .text_color(rgb(tw::AMBER_200))
                                .focus_look(
                                    &view.stage_inputs[r.stage],
                                    FocusLook::border(rgb(tw::AMBER_400)),
                                    cx,
                                )
                                .text_right(),
                        ),
                    )
                    .child(
                        cell(3)
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::INDIGO_300))
                            .child(r.attempts.clone()),
                    )
                    .child(
                        cell(4)
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::INDIGO_300))
                                    .child(r.fee.clone()),
                            )
                            .children(small(&r.item)),
                    )
                    .child(
                        cell(5)
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::AMBER_300))
                            .child(r.cumulative_attempts.clone()),
                    )
                    .child(
                        cell(6)
                            .child(
                                div()
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::AMBER_200))
                                    .child(r.cumulative_fee.clone()),
                            )
                            .children(small(&r.cumulative_item)),
                    )
                    .test_support(),
            );
        }
        result = result.child(table);
    }
    vec![settings.into_any_element(), result.into_any_element()]
}

// ---------------------------------------------------------------------------
// 인챈트
// ---------------------------------------------------------------------------

fn enchant(view: &EquipmentSimView, cx: &mut Cx) -> Vec<AnyElement> {
    let c = &view.forms.enchant;
    let res = c.view();
    let custom = c.custom();
    let mut presets: Vec<Choice> = vec![choice(
        sid("preset", CUSTOM_PRESET),
        CUSTOM_LABEL,
        custom,
        cx.listener(|this, _, window, cx| {
            this.edit(window, cx, |f| f.enchant.set_preset(CUSTOM_PRESET))
        }),
    )];
    for p in ENCHANT_PRESETS.iter().filter(|p| p.id != CUSTOM_PRESET) {
        let id = p.id;
        presets.push(choice(
            sid("preset", id),
            p.name,
            c.preset == id,
            cx.listener(move |this, _, window, cx| {
                this.edit(window, cx, |f| f.enchant.set_preset(id))
            }),
        ));
    }
    let stats = EnchantStat::ALL
        .iter()
        .map(|&s| {
            choice(
                sid("stat", s.key()),
                s.label(),
                c.stat == s,
                cx.listener(move |this, _, window, cx| {
                    this.edit(window, cx, |f| f.enchant.stat = s)
                }),
            )
        })
        .collect();
    let scrolls = (0..=5)
        .map(|n| {
            let label = if n == 5 {
                "5개 사용 (최대 확률)".to_string()
            } else {
                format!("{n}개 사용")
            };
            choice(
                sid("scrolls", n),
                label,
                c.scrolls == n,
                cx.listener(move |this, _, window, cx| {
                    this.edit(window, cx, |f| f.enchant.set_scrolls(n))
                }),
            )
        })
        .collect();
    let settings = card()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                // 기존 제목 줄 `mb-3`: 카드 간격 16에서 4를 뺀다
                .mb(px(-4.))
                .child(section_title(
                    "settings",
                    "인챈트 옵션 및 단가 설정",
                    tw::CYAN_300,
                ))
                .child(badge(
                    "enchant-badge",
                    res.badge.clone(),
                    (tw::CYAN_300, tw::CYAN_500),
                    true,
                )),
        )
        // 기존 `grid grid-cols-4 gap-3`: 프리셋은 두 칸, 축복치·목표 횟수는 둘째 줄 앞 두 칸
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(12.))
                .child(
                    half_row()
                        .child(
                            div().flex_1().min_w_0().flex().child(
                                option_row("preset", "주문서 종류 (공식 프리셋)", presets, true)
                                    .min_w_0(),
                            ),
                        )
                        .child(
                            half_row()
                                .flex_1()
                                .min_w_0()
                                .child(option_row("stat", "대상 능력치", stats, true).min_w_0())
                                .child(
                                    option_row(
                                        "scrolls",
                                        "인챈트 강화 주문서 (보조제)",
                                        scrolls,
                                        custom,
                                    )
                                    .min_w_0(),
                                ),
                        ),
                )
                .child(
                    half_row()
                        .child(
                            half_row()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    aligned_field(
                                        view,
                                        Field::EnchantBlessing,
                                        Field::EnchantBlessing.label().into(),
                                        false,
                                        cx,
                                    )
                                    .min_w_0(),
                                )
                                .child(
                                    aligned_field(
                                        view,
                                        Field::EnchantTarget,
                                        Field::EnchantTarget.label().into(),
                                        false,
                                        cx,
                                    )
                                    .min_w_0(),
                                ),
                        )
                        .child(div().flex_1().min_w_0()),
                ),
        )
        .child(
            div()
                .id("enchant-guide")
                .text_size(px(12.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(tw::INDIGO_300))
                .child(res.guide.clone())
                .test_support(),
        )
        .child(sub_title(
            "인챈트 수수료 재화 및 주문서 단가 설정",
            tw::CYAN_400,
        ))
        .child(fee_row(
            currency_row("enchant-cur", c.currency, cx, |f, c| f.enchant.currency = c),
            view,
            &[
                Field::Enchant(EnchantPrice::Fee),
                Field::Enchant(EnchantPrice::Scroll),
                Field::Enchant(EnchantPrice::Enhance),
            ],
            c.currency,
            cx,
        ));
    // 기존 결과 카드 `space-y-3`
    let result = card()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title(
                    "sparkles",
                    "축복치 누적 기댓값 분석",
                    tw::CYAN_300,
                ))
                .child(note("실패 시 축복치 누적 기하분포 기댓값")),
        )
        .child(metrics(
            "enchant",
            &res.metrics,
            [tw::CYAN_300, tw::AMBER_300, tw::SLATE_200, tw::INDIGO_300],
        ));
    vec![settings.into_any_element(), result.into_any_element()]
}

// ---------------------------------------------------------------------------
// 인크립트
// ---------------------------------------------------------------------------

fn incrypt(view: &EquipmentSimView, cx: &mut Cx) -> Vec<AnyElement> {
    let i = &view.forms.incrypt;
    let res = i.view();
    let kinds = IncryptType::ALL
        .iter()
        .map(|&k| {
            choice(
                sid("kind", k.key()),
                k.info().option,
                i.kind == k,
                cx.listener(move |this, _, window, cx| {
                    this.edit(window, cx, |f| f.incrypt.set_kind(k))
                }),
            )
        })
        .collect();
    let guide = div()
        .id("incrypt-guide")
        .flex()
        .flex_wrap()
        .justify_between()
        .gap_x(px(14.))
        .gap_y(px(4.))
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_400))
        .children(
            res.guide
                .iter()
                .enumerate()
                .map(|(n, (a, b, tail, danger))| {
                    let color = if *danger {
                        tw::ROSE_400
                    } else if n == 1 && i.kind != IncryptType::Vianu {
                        tw::INDIGO_300
                    } else {
                        tw::EMERALD_400
                    };
                    div()
                        .flex()
                        .gap(px(4.))
                        .child(a.clone())
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(color))
                                .child(b.clone()),
                        )
                        .when(!tail.is_empty(), |d| d.child(tail.clone()))
                }),
        )
        .test_support();
    let dim = i.protect_max == 0.0;
    let settings = card()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                // 기존 제목 줄 `mb-3`: 카드 간격 16에서 4를 뺀다
                .mb(px(-4.))
                .child(section_title(
                    "settings",
                    "인크립트 옵션 및 단가 설정",
                    tw::ROSE_300,
                ))
                .child(badge(
                    "incrypt-badge",
                    res.badge.clone(),
                    (tw::ROSE_300, tw::ROSE_500),
                    false,
                )),
        )
        // 기존 `grid grid-cols-5 gap-2.5`: 종류·현재·목표·장파보·교체 지속이 한 줄
        .child(
            div()
                .flex()
                .gap(px(10.))
                .child(option_row("kind", "인크립트 종류", kinds, true).min_w_0())
                .child(
                    aligned_field(
                        view,
                        Field::IncryptCurrent,
                        Field::IncryptCurrent.label().into(),
                        false,
                        cx,
                    )
                    .min_w_0(),
                )
                .child(
                    aligned_field(
                        view,
                        Field::IncryptTarget,
                        Field::IncryptTarget.label().into(),
                        false,
                        cx,
                    )
                    .min_w_0(),
                )
                .child(
                    div()
                        .id("protect-box")
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .when(dim, |d| d.opacity(0.5))
                        .child(label_text(Field::IncryptProtect.label()))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    div().flex_1().min_w_0().child(
                                        input_height(
                                            sim_field(view.input(Field::IncryptProtect), cx),
                                            34.,
                                        )
                                        .disabled(!view.forms.enabled(Field::IncryptProtect)),
                                    ),
                                )
                                .child(
                                    div()
                                        .id("protect-max")
                                        .flex_none()
                                        .text_size(px(12.))
                                        .text_color(rgb(tw::SLATE_500))
                                        .child(res.protect_max_label.clone())
                                        .test_support(),
                                ),
                        )
                        .test_support(),
                )
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .justify_between()
                        .gap(px(8.))
                        .child(label_text("장비 파괴 시 교체 지속"))
                        .child(
                            div()
                                .id("replace-equip")
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .pb(px(8.))
                                .cursor_pointer()
                                .child(check_mark(view.replace_equip, 16., tw::ROSE_500))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(rgb(tw::SLATE_300))
                                        .child("새 장비로 계속 시도"),
                                )
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.replace_equip = !this.replace_equip;
                                    cx.notify();
                                }))
                                .test_support(),
                        ),
                ),
        )
        .child(guide)
        .child(sub_title(
            "인크립트 수수료 재화 및 장비/주문서 단가 설정",
            tw::ROSE_400,
        ))
        .child(fee_row(
            currency_row("incrypt-cur", i.currency, cx, |f, c| {
                f.incrypt.set_currency(c)
            }),
            view,
            &[
                Field::Incrypt(IncryptPrice::Fee),
                Field::Incrypt(IncryptPrice::Scroll),
                Field::Incrypt(IncryptPrice::Protect),
                Field::Incrypt(IncryptPrice::Equip),
            ],
            i.currency,
            cx,
        ));
    // 기존 `grid grid-cols-3 gap-2`: 세 칸씩 같은 너비로 줄을 채운다.
    let cells: Vec<AnyElement> = res
        .steps
        .iter()
        .enumerate()
        .map(|(n, s)| {
            div()
                .id(sid("step", n))
                .flex_1()
                .min_w_0()
                .p(px(10.))
                .rounded(px(8.))
                .bg(alpha(tw::SLATE_900, 0.6))
                .border_1()
                .border_color(alpha(tw::SLATE_700, 0.6))
                .flex()
                .flex_col()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .mb(px(4.))
                        .font_weight(FontWeight::BOLD)
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(tw::ROSE_300))
                                .child(s.range.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .font_family("Consolas")
                                .text_color(rgb(tw::CYAN_300))
                                .child(s.rate.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .child("단계별 기댓값")
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(tw::SLATE_200))
                                .child(s.attempts.clone()),
                        ),
                )
                .test_support()
                .into_any_element()
        })
        .collect();
    let mut steps = div().flex().flex_col().gap(px(8.));
    let mut cells = cells.into_iter().peekable();
    while cells.peek().is_some() {
        let row: Vec<AnyElement> = cells.by_ref().take(3).collect();
        let pad = 3 - row.len();
        steps = steps.child(
            div()
                .flex()
                .gap(px(8.))
                .children(row)
                .children((0..pad).map(|_| div().flex_1().min_w_0())),
        );
    }
    // 기존 결과 카드 `space-y-3`
    let result = card()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title(
                    "shield-check",
                    "인크립트 기댓값 및 생존율 분석",
                    tw::ROSE_300,
                ))
                .child(note("성공률 및 파괴 보호율 적용 기댓값")),
        )
        .child(metrics(
            "incrypt",
            &res.metrics,
            [tw::ROSE_300, tw::EMERALD_400, tw::AMBER_300, tw::INDIGO_300],
        ))
        // 기존: 위 선으로 나눈 작은 제목(`text-xs`, 14px 아이콘) + 11px 요약 + 단계 칸들
        .when(!res.steps.is_empty(), |d| {
            d.child(
                div()
                    .pt(px(12.))
                    .border_t_1()
                    .border_color(alpha(tw::WHITE, 0.1))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .justify_between()
                            .text_size(px(12.))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::ROSE_300))
                                    .child(icon("layers", 14., tw::ROSE_300))
                                    .child("단계별 성공 확률 및 시도 기댓값 상세"),
                            )
                            .child(
                                div()
                                    .id("incrypt-summary")
                                    .text_size(px(12.))
                                    .text_color(rgb(tw::SLATE_400))
                                    .child(res.summary.clone())
                                    .test_support(),
                            ),
                    )
                    .child(steps),
            )
        });
    vec![settings.into_any_element(), result.into_any_element()]
}

pub fn render(
    view: &mut EquipmentSimView,
    _window: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    crate::widgets::note_focus(_window, cx);
    let body = match view.tab {
        Tab::Enhance => enhance(view, cx),
        Tab::Enchant => enchant(view, cx),
        Tab::Incrypt => incrypt(view, cx),
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        // 기존 `body { background:#0b1020 }`
        .bg(crate::theme::window_bg())
        .text_color(rgb(tw::SLATE_200))
        .child(
            window_header("calculator", tw::INDIGO_500, tw::INDIGO_400, "장비 기댓값 계산기")
        .close_tip("닫기 (ESC)")
                .sub("강화 · 인챈트 · 인크립트 수학적 정밀 비용 분석"),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(10.))
                // 기존 탭 줄 `px-5 pt-3 pb-2 border-white/5 bg-[#090d19]/80`
                .px(px(20.))
                .pt(px(12.))
                .pb(px(8.))
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .bg(alpha(0x090d19, 0.8))
                .child(tabs(view, cx)),
        )
        .child(
            div()
                .id("body")
                .flex_1()
                .overflow_y_scroll()
                .scrollbar_y(Tone::EQUIP_SIM)
                // 기존 `.body { padding:16px 20px 24px }`
                .pt(px(16.))
                .px(px(20.))
                .pb(px(24.))
                .flex()
                .flex_col()
                // 기존 패널 `space-y-4`
                .gap(px(16.))
                .children(body)
                // 기존 `mt-4 text-[11px] text-slate-500 text-center` (간격 16이 `mt-4`)
                .child(
                    div()
                        .text_center()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(
                            "확률 출처: 테일즈위버 공식 확률형 아이템 정보 (장비강화 Game/1 · 인챈트 Game/2 · 인크립트 Game/3)",
                        ),
                ),
        )
}
