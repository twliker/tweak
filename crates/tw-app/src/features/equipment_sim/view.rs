//! 장비 기댓값 계산기 창 그리기.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::equipment_sim::{
    CUSTOM_LABEL, CUSTOM_PRESET, Currency, ENCHANT_PRESETS, EnchantPrice, EnchantStat,
    EnhancePrice, Field, IncryptPrice, IncryptType, NO_PENALTY_RATES, STAGE_HEADERS,
};

use super::{EquipmentSimView, Tab};
use crate::theme::{alpha, tw};
use crate::widgets::{Select, card, check_mark, icon, input_height, note, tool_input};
use crate::window_frame::window_header;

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
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(icon(icon_name, 16., color))
        .child(text.to_string())
}

/// 기존 수수료 묶음의 작은 소제목 (`mt-4 pt-3 border-t`, `text-xs text-slate-300`, 아이콘만 창 색)
fn sub_title(text: &str, icon_color: u32) -> Div {
    div()
        .mt(px(6.))
        .pt(px(12.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_300))
        .child(icon("coins", 14., icon_color))
        .child(text.to_string())
}

fn label_text(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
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
        .child(label_text(label))
        .child(select)
}

fn badge(id: &'static str, text: String, color: u32) -> impl IntoElement + use<> {
    div()
        .id(id)
        .px(px(8.))
        .py(px(3.))
        .rounded(px(6.))
        .bg(alpha(color, 0.12))
        .border_1()
        .border_color(alpha(color, 0.35))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(text)
        .test_support()
}

fn number_field(view: &EquipmentSimView, f: Field, label: String) -> Div {
    let enabled = view.forms.enabled(f);
    div()
        .flex_1()
        .min_w(px(120.))
        .flex()
        .flex_col()
        .gap(px(4.))
        .when(!enabled, |d| d.opacity(0.5))
        .child(label_text(label))
        .child(
            input_height(tool_input(view.input(f)), 34.)
                .text_right()
                .disabled(!enabled),
        )
}

fn fee_label(f: Field, c: Currency) -> String {
    if f.label() == "1회 수수료" {
        c.fee_label()
    } else {
        f.label().to_string()
    }
}

fn price_grid(view: &EquipmentSimView, fields: &[Field], currency: Currency) -> Div {
    div().flex().flex_wrap().gap(px(10.)).children(
        fields
            .iter()
            .map(|&f| number_field(view, f, fee_label(f, currency))),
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
    option_row(prefix, "수수료 지불 재화", chips, true)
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
        .p(px(10.))
        .rounded(px(10.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child(title.to_string()),
        );
    for (i, v) in values.iter().enumerate() {
        d = d.child(if i == 0 {
            div()
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(v.clone())
        } else {
            div()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child(v.clone())
        });
    }
    d.test_support()
}

fn metrics(tab: &str, items: &[(String, Vec<String>)], colors: [u32; 4]) -> Div {
    div().flex().flex_wrap().gap(px(8.)).children(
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
            .px(px(12.))
            .py(px(10.))
            .rounded(px(12.))
            .border_1()
            .cursor_pointer()
            .text_size(px(14.))
            .font_weight(FontWeight::BOLD)
            .when(active, |d| {
                d.bg(alpha(tw::INDIGO_500, 0.3))
                    .border_color(alpha(tw::INDIGO_500, 0.7))
                    .text_color(rgb(tw::SLATE_100))
            })
            .when(!active, |d| {
                d.border_color(alpha(tw::WHITE, 0.1))
                    .text_color(rgb(tw::SLATE_400))
                    .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
            })
            .child(icon(
                t.icon(),
                16.,
                match t {
                    Tab::Enhance => tw::AMBER_300,
                    Tab::Enchant => tw::CYAN_400,
                    Tab::Incrypt => tw::ROSE_400,
                },
            ))
            .child(t.label())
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
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(10.))
                .child(
                    currency_row("enhance-cur", e.currency, cx, |f, c| f.enhance.currency = c)
                        .flex_none()
                        .w(px(170.)),
                )
                .child(
                    price_grid(
                        view,
                        &[
                            Field::Enhance(EnhancePrice::Fee),
                            Field::Enhance(EnhancePrice::Stone),
                            Field::Enhance(EnhancePrice::Talisman),
                            Field::Enhance(EnhancePrice::Scroll),
                        ],
                        e.currency,
                    )
                    .flex_1(),
                ),
        );
    let mut result = card()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title(
                    "trending-up",
                    "마르코프 흡수 연쇄 기댓값 분석",
                    tw::AMBER_300,
                ))
                .child(note("옵션 변경 시 실시간 자동 계산")),
        )
        .child(metrics(
            "enhance",
            &res.metrics,
            [tw::AMBER_300, tw::RED_400, tw::SLATE_200, tw::INDIGO_300],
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
            .flex()
            .flex_col()
            .rounded(px(8.))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.1))
            .text_size(px(12.))
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .p(px(6.))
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
                    .py(px(4.))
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
                            input_height(tool_input(&view.stage_inputs[r.stage]), 26.)
                                .w(px(96.))
                                .text_size(px(12.))
                                .rounded(px(4.))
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
                .child(section_title(
                    "settings",
                    "인챈트 옵션 및 단가 설정",
                    tw::BLUE_400,
                ))
                .child(badge("enchant-badge", res.badge.clone(), tw::BLUE_400)),
        )
        .child(option_row(
            "preset",
            "주문서 종류 (공식 프리셋)",
            presets,
            true,
        ))
        .child(option_row("stat", "대상 능력치", stats, true))
        .child(div().flex().child(option_row(
            "scrolls",
            "인챈트 강화 주문서 (보조제)",
            scrolls,
            custom,
        )))
        .child(
            div()
                .flex()
                .gap(px(10.))
                .child(number_field(
                    view,
                    Field::EnchantBlessing,
                    Field::EnchantBlessing.label().into(),
                ))
                .child(number_field(
                    view,
                    Field::EnchantTarget,
                    Field::EnchantTarget.label().into(),
                )),
        )
        .child(
            div()
                .id("enchant-guide")
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_300))
                .child(res.guide.clone())
                .test_support(),
        )
        .child(sub_title(
            "인챈트 수수료 재화 및 주문서 단가 설정",
            tw::CYAN_400,
        ))
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(10.))
                .child(
                    currency_row("enchant-cur", c.currency, cx, |f, c| f.enchant.currency = c)
                        .flex_none()
                        .w(px(170.)),
                )
                .child(
                    price_grid(
                        view,
                        &[
                            Field::Enchant(EnchantPrice::Fee),
                            Field::Enchant(EnchantPrice::Scroll),
                            Field::Enchant(EnchantPrice::Enhance),
                        ],
                        c.currency,
                    )
                    .flex_1(),
                ),
        );
    let result = card()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title(
                    "sparkles",
                    "축복치 누적 기댓값 분석",
                    tw::BLUE_400,
                ))
                .child(note("실패 시 축복치 누적 기하분포 기댓값")),
        )
        .child(metrics(
            "enchant",
            &res.metrics,
            [tw::BLUE_400, tw::AMBER_300, tw::SLATE_200, tw::INDIGO_300],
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
        .gap_x(px(14.))
        .gap_y(px(4.))
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_300))
        .children(
            res.guide
                .iter()
                .enumerate()
                .map(|(n, (a, b, tail, danger))| {
                    let color = if *danger {
                        tw::RED_400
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
                .child(section_title(
                    "settings",
                    "인크립트 옵션 및 단가 설정",
                    tw::RED_300,
                ))
                .child(badge("incrypt-badge", res.badge.clone(), tw::RED_300)),
        )
        .child(option_row("kind", "인크립트 종류", kinds, true))
        .child(
            div()
                .flex()
                .gap(px(10.))
                .child(number_field(
                    view,
                    Field::IncryptCurrent,
                    Field::IncryptCurrent.label().into(),
                ))
                .child(number_field(
                    view,
                    Field::IncryptTarget,
                    Field::IncryptTarget.label().into(),
                ))
                .child(
                    div()
                        .id("protect-box")
                        .flex_1()
                        .flex()
                        .items_end()
                        .gap(px(6.))
                        .when(dim, |d| d.opacity(0.5))
                        .child(number_field(
                            view,
                            Field::IncryptProtect,
                            Field::IncryptProtect.label().into(),
                        ))
                        .child(
                            div()
                                .id("protect-max")
                                .pb(px(6.))
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_400))
                                .child(res.protect_max_label.clone())
                                .test_support(),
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
        .child(
            div()
                .flex()
                .items_end()
                .gap(px(10.))
                .child(
                    currency_row("incrypt-cur", i.currency, cx, |f, c| {
                        f.incrypt.set_currency(c)
                    })
                    .flex_none()
                    .w(px(170.)),
                )
                .child(
                    price_grid(
                        view,
                        &[
                            Field::Incrypt(IncryptPrice::Fee),
                            Field::Incrypt(IncryptPrice::Scroll),
                            Field::Incrypt(IncryptPrice::Protect),
                            Field::Incrypt(IncryptPrice::Equip),
                        ],
                        i.currency,
                    )
                    .flex_1(),
                ),
        );
    let steps = div()
        .flex()
        .flex_wrap()
        .gap(px(6.))
        .children(res.steps.iter().enumerate().map(|(n, s)| {
            div()
                .id(sid("step", n))
                .w(px(150.))
                .p(px(8.))
                .rounded(px(8.))
                .bg(alpha(tw::SLATE_900, 0.6))
                .border_1()
                .border_color(alpha(tw::SLATE_700, 0.6))
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .font_weight(FontWeight::BOLD)
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(tw::RED_300))
                                .child(s.range.clone()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(tw::CYAN_400))
                                .child(s.rate.clone()),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .child("단계별 기댓값")
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_200))
                                .child(s.attempts.clone()),
                        ),
                )
                .test_support()
        }));
    let result = card()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_title(
                    "shield-check",
                    "인크립트 기댓값 및 생존율 분석",
                    tw::RED_300,
                ))
                .child(note("성공률 및 파괴 보호율 적용 기댓값")),
        )
        .child(metrics(
            "incrypt",
            &res.metrics,
            [tw::RED_300, tw::EMERALD_400, tw::AMBER_300, tw::INDIGO_300],
        ))
        .when(!res.steps.is_empty(), |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(section_title(
                        "layers",
                        "단계별 성공 확률 및 시도 기댓값 상세",
                        tw::SLATE_300,
                    ))
                    .child(
                        div()
                            .id("incrypt-summary")
                            .text_size(px(12.))
                            .text_color(rgb(tw::SLATE_400))
                            .child(res.summary.clone())
                            .test_support(),
                    ),
            )
            .child(steps)
        });
    vec![settings.into_any_element(), result.into_any_element()]
}

pub fn render(
    view: &mut EquipmentSimView,
    _window: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let body = match view.tab {
        Tab::Enhance => enhance(view, cx),
        Tab::Enchant => enchant(view, cx),
        Tab::Incrypt => incrypt(view, cx),
    };
    div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(tw::SLATE_950))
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
                .px(px(16.))
                .pt(px(14.))
                .pb(px(10.))
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.08))
                .child(tabs(view, cx)),
        )
        .child(
            div()
                .id("body")
                .flex_1()
                .overflow_y_scroll()
                .p(px(16.))
                .flex()
                .flex_col()
                .gap(px(12.))
                .children(body)
                .child(note(
                    "확률 출처: 테일즈위버 공식 확률형 아이템 정보 (장비강화 Game/1 · 인챈트 Game/2 · 인크립트 Game/3)",
                )),
        )
}
