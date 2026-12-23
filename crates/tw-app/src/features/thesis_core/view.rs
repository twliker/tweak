//! 테시스 코어 계산기 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::thesis_core::{self as core, Currency, Display, Region, STATE_COUNT, StatType};

use super::ThesisCoreView;
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::FocusAccent as _;
use crate::widgets::{Select, icon, input_height, note, tool_input};
use crate::window_frame::{framed, window_header};

type Cx<'a> = Context<'a, ThesisCoreView>;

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
            None => d.child(icon("package", size * 0.6, tw::SLATE_500)),
        })
}

/// 선택 단추 (`.opt-btn`)
fn chip(id: SharedString, label: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(12.))
        .py(px(6.))
        .rounded(px(8.))
        .border_1()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(active, |d| {
            d.bg(alpha(tw::CYAN_400, 0.08))
                .border_color(alpha(tw::CYAN_400, 0.5))
                // 기존 `.opt-btn.active` `0 0 10px` 시안 .1
                .shadow(vec![crate::theme::css_shadow(
                    0.,
                    10.,
                    0.,
                    tw::CYAN_400,
                    0.1,
                )])
                .text_color(rgb(tw::CYAN_400))
        })
        .when(!active, |d| {
            d.bg(alpha(tw::SLATE_900, 0.6))
                .border_color(rgb(tw::SLATE_700))
                .text_color(rgb(tw::SLATE_400))
                .hover(|s| {
                    s.text_color(rgb(tw::SLATE_300))
                        .border_color(alpha(tw::SLATE_500, 0.5))
                })
        })
        .child(label.into())
}

/// 할인 칸 옆 작은 단추 (기존 `px-2 py-1 bg-slate-900/60 border-slate-700/60 text-[10px]`)
fn discount_button(
    id: &'static str,
    label: &'static str,
    color: u32,
    hover_color: u32,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(8.))
        .py(px(4.))
        .rounded(px(8.))
        .bg(alpha(tw::SLATE_900, 0.6))
        .border_1()
        .border_color(alpha(tw::SLATE_700, 0.6))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .cursor_pointer()
        .hover(move |s| s.bg(alpha(tw::SLATE_800, 0.6)).text_color(rgb(hover_color)))
        .child(label)
}

/// 유리 카드 (`.control-card`)
fn control_card() -> Div {
    div()
        .p(px(12.))
        .rounded(px(12.))
        .bg(alpha(0x1e233c, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .flex_none()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .child(text.into())
}

/// 이름은 왼쪽, 고르는 것은 오른쪽
fn labeled(label: &'static str, body: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .child(caption(label))
        .child(body)
}

fn number(state: &Entity<InputState>, w: f32, cx: &App) -> Div {
    div().w(px(w)).child(
        input_height(tool_input(state).small(), 24.)
            .text_size(px(12.))
            .rounded(px(4.))
            .bg(alpha(0x000000, 0.4))
            .border_color(alpha(tw::SLATE_700, 0.8))
            .text_color(rgb(tw::CYAN_400))
            .text_right()
            .focus_accent(state, rgb(tw::CYAN_500), cx),
    )
}

fn regions(view: &ThesisCoreView, cx: &mut Cx) -> Div {
    let mut regions = div()
        .flex()
        .flex_none()
        .px(px(16.))
        .bg(rgb(tw::SLATE_900))
        .border_b_1()
        .border_color(rgb(tw::SLATE_800));
    for (region, label) in [
        (Region::MercurialAbyss, "머큐리얼 / 어비스"),
        (Region::EclipseRubicona, "이클립스 / 루비코나"),
    ] {
        let on = view.form.region == region;
        regions = regions.child(
            div()
                .id(sid("region", region.key()))
                .px(px(16.))
                .py(px(10.))
                .border_b_2()
                .border_color(alpha(tw::CYAN_400, if on { 1. } else { 0. }))
                .when(on, |d| d.bg(alpha(tw::CYAN_400, 0.05)))
                .when(!on, |d| {
                    d.hover(|s| s.bg(alpha(tw::WHITE, 0.03)).text_color(rgb(tw::SLATE_400)))
                })
                .text_size(px(13.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(if on { tw::CYAN_400 } else { tw::SLATE_500 }))
                .cursor_pointer()
                .child(label)
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.select_region(region, cx)))
                .test_support(),
        );
    }
    regions
}

fn options(view: &ThesisCoreView, cx: &mut Cx) -> Div {
    let f = &view.form;
    let mut stats = div().flex().gap(px(4.));
    for (stat, label) in [(StatType::Main, "주스탯"), (StatType::Sub, "부스탯")] {
        stats = stats.child(
            chip(sid("stat", stat.key()), label, f.stat == stat)
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.select_stat(stat, cx)))
                .test_support(),
        );
    }
    let mut currencies = div().flex().gap(px(4.));
    for (currency, label) in [(Currency::Seed, "시드"), (Currency::Elso, "엘소")] {
        currencies = currencies.child(
            chip(
                sid("currency", currency.key()),
                label,
                f.currency == currency,
            )
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.select_currency(currency, cx)))
            .test_support(),
        );
    }
    let mut qty = div().flex().gap(px(4.));
    for (n, label) in [(1u8, "1조각"), (6u8, "6조각 전체")] {
        qty = qty.child(
            chip(sid("qty", n), label, f.qty == n)
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.select_qty(n, cx)))
                .test_support(),
        );
    }
    let discount = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(
            discount_button(
                "discount-event",
                "이벤트 할인(20%)",
                tw::SLATE_300,
                tw::CYAN_400,
            )
            .key_click()
            .on_click(cx.listener(|this, _, window, cx| this.set_discount(20, window, cx)))
            .test_support(),
        )
        .child(
            discount_button("discount-reset", "초기화", tw::SLATE_400, tw::RED_400)
                .key_click()
                .on_click(cx.listener(|this, _, window, cx| this.set_discount(0, window, cx)))
                .test_support(),
        )
        .child(number(&view.discount, 56., cx))
        .child(caption("%"));
    let column = || {
        control_card()
            .flex_1()
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(8.))
    };
    div()
        .flex()
        .gap(px(12.))
        .child(
            column()
                .child(labeled("조각 타입", stats))
                .child(labeled("화폐 버전", currencies)),
        )
        .child(
            column()
                .child(labeled("계산 수량", qty))
                .child(labeled("강화 비용 할인율", discount)),
        )
}

/// 시작 단계와 목표 단계 고르기
fn steps(view: &ThesisCoreView, cx: &mut Cx) -> Div {
    let mut from = Select::new("from").color(tw::CYAN_400);
    for i in 0..STATE_COUNT - 1 {
        from = from.option(
            sid("from", i),
            core::state_label(i),
            view.form.from == i,
            cx.listener(move |this, _, _, cx| this.set_from(i, cx)),
        );
    }
    let mut to = Select::new("to").color(tw::CYAN_400);
    for i in 1..STATE_COUNT {
        to = to.option(
            sid("to", i),
            core::state_label(i),
            view.form.to == i,
            cx.listener(move |this, _, _, cx| this.set_to(i, cx)),
        );
    }
    control_card()
        .flex()
        .items_center()
        .gap(px(16.))
        .child(caption("시작 단계"))
        .child(from)
        .child(icon("arrow-right", 16., tw::CYAN_400))
        .child(caption("목표 단계"))
        .child(to)
}

fn value(id: &'static str, text: String, color: u32, size: f32) -> impl IntoElement + use<> {
    div()
        .id(id)
        .text_size(px(size))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(text)
        .test_support()
}

fn results(d: &Display) -> Div {
    let tile = |bg: Rgba, border: Rgba| {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .justify_between()
            .gap(px(4.))
            .p(px(12.))
            .rounded(px(12.))
            .bg(bg)
            .border_1()
            .border_color(border)
    };
    let material = |img_rel: &str, label: &'static str, id: &'static str, text: String| {
        tile(alpha(tw::SLATE_900, 0.8), alpha(tw::SLATE_800, 0.8))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(image(img_rel, 16.))
                    .child(
                        caption(label)
                            .tracking_wider()
                            .text_color(rgb(tw::SLATE_500)),
                    ),
            )
            .child(
                div()
                    .flex()
                    .items_baseline()
                    .gap(px(4.))
                    .child(value(id, text, tw::SLATE_100, 20.))
                    .child(caption("개").text_color(rgb(tw::SLATE_500))),
            )
    };
    let currency = tile(alpha(tw::CYAN_500, 0.06), alpha(tw::CYAN_500, 0.15))
        .child(
            caption(d.currency_label)
                .tracking_wider()
                .text_color(alpha(tw::CYAN_400, 0.8)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(4.))
                        .child(value("res-currency", d.currency.clone(), tw::CYAN_400, 20.))
                        .child(caption(d.currency_unit).text_color(rgb(tw::CYAN_500))),
                )
                .when_some(d.currency_korean.clone(), |el, k| {
                    el.child(value("res-currency-korean", k, tw::SLATE_500, 12.))
                }),
        );
    div()
        .flex()
        .flex_none()
        .gap(px(12.))
        .px(px(16.))
        .py(px(12.))
        .bg(alpha(tw::SLATE_900, 0.3))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 0.6))
        .child(material(
            "assets/img/tesis-core/powder.png",
            "가루 소모 기댓값",
            "res-powder",
            d.powder.clone(),
        ))
        .child(material(
            "assets/img/tesis-core/crystal.png",
            "결정 소모 기댓값",
            "res-crystal",
            d.crystal.clone(),
        ))
        .child(currency)
}

fn warning() -> impl IntoElement {
    div()
        .id("warning")
        .flex_none()
        .flex()
        .items_center()
        .gap(px(8.))
        .mx(px(16.))
        .mt(px(8.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(8.))
        .bg(alpha(tw::RED_500, 0.12))
        .border_1()
        .border_color(alpha(tw::RED_500, 0.2))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::RED_400))
        .child(icon("circle-alert", 16., tw::RED_400))
        .child("시작 단계가 목표 단계보다 높거나 같습니다. 올바른 범위를 선택하십시오.")
        .test_support()
}

/// 목표에 닿았을 때의 스탯·세트 효과 한 줄
fn effects(d: &Display) -> Div {
    let part = |icon_name: &'static str, label: &'static str, id: &'static str, text: String| {
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .child(icon(icon_name, 16., tw::CYAN_400))
            .child(caption(label))
            .child(value(id, text, tw::SLATE_100, 12.))
    };
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(16.))
        .mx(px(16.))
        .my(px(8.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_900, 0.5))
        .border_1()
        .border_color(alpha(tw::SLATE_800, 0.5))
        .child(part(
            "sparkles",
            "도달 시 스탯 효과:",
            "effect-stat",
            d.stat_change.clone(),
        ))
        .child(div().w(px(1.)).h(px(16.)).bg(rgb(tw::SLATE_800)))
        // 기존 `#effect-set-change`만 넘치면 "…"로 자른다.
        .child(
            div()
                .flex()
                .flex_1()
                .min_w_0()
                .items_center()
                .gap(px(8.))
                .child(icon("layers", 16., tw::CYAN_400))
                .child(div().flex_none().child(caption("6세트 효과:")))
                .child(div().min_w_0().truncate().child(value(
                    "effect-set",
                    d.set_change.clone(),
                    tw::SLATE_100,
                    12.,
                ))),
        )
}

fn costs(view: &ThesisCoreView, d: &Display, cx: &App) -> Div {
    let line = |img_rel: &str, label: &'static str, id: &'static str, text: String| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(image(img_rel, 16.))
                    .child(caption(label).font_weight(FontWeight::MEDIUM)),
            )
            .child(value(id, text, tw::SLATE_200, 12.))
    };
    let entry = |label: &'static str, state, unit: &'static str| {
        labeled(
            label,
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .child(number(state, 80., cx))
                .child(caption(unit).text_color(rgb(tw::SLATE_500))),
        )
        .flex_1()
        .px(px(12.))
        .py(px(5.))
        .rounded(px(8.))
        .bg(alpha(0x000000, 0.2))
        .border_1()
        .border_color(rgb(tw::SLATE_800))
    };
    let totals = div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .p(px(12.))
        .rounded(px(8.))
        .bg(alpha(tw::CYAN_500, 0.03))
        .border_1()
        .border_color(alpha(tw::CYAN_500, 0.1))
        .child(line(
            "assets/img/tesis-core/core_box.png",
            "상자 총 구매 비용:",
            "total-box-cost",
            d.total_box_cost.clone(),
        ))
        .child(line(
            "assets/items/금화주머니.png",
            "강화 소모 비용 기댓값:",
            "total-reinforce-cost",
            d.total_reinforce_cost.clone(),
        ))
        .child(
            div()
                .flex()
                .justify_between()
                .mt(px(4.))
                .pt(px(8.))
                .border_t_1()
                .border_color(rgb(tw::SLATE_800))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(image("assets/items/금화주머니.png", 16.))
                        .child(caption("최종 합산 비용:").text_color(rgb(tw::CYAN_400))),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .child(
                            div()
                                .flex()
                                .items_baseline()
                                .gap(px(4.))
                                .child(value(
                                    "final-total",
                                    d.final_total.clone(),
                                    tw::CYAN_400,
                                    16.,
                                ))
                                .child(caption(d.final_unit.clone()).text_color(rgb(tw::CYAN_500))),
                        )
                        .when(!d.final_korean.is_empty(), |el| {
                            el.child(value(
                                "final-korean",
                                d.final_korean.clone(),
                                tw::SLATE_500,
                                12.,
                            ))
                        }),
                ),
        );
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(8.))
        .mx(px(16.))
        .mb(px(8.))
        .p(px(10.))
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_900, 0.4))
        .border_1()
        .border_color(alpha(tw::SLATE_800, 0.8))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(image("assets/img/tesis-core/core_box.png", 16.))
                .child(caption("상자 구매 & 최종 비용 계산 (가루)").text_color(rgb(tw::SLATE_300))),
        )
        .child(
            div()
                .flex()
                .gap(px(12.))
                .child(entry("상자 구매 수량", &view.box_qty, "개"))
                .child(entry("상자 개당 가격", &view.box_price, "만 시드")),
        )
        .child(totals)
}

fn details(d: &Display) -> Div {
    let header = div()
        .flex()
        .flex_none()
        .gap(px(8.))
        .px(px(12.))
        .pb(px(8.))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 0.4))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_500))
        .tracking_widest()
        .child(div().w(px(160.)).child("진화/강화 단계"))
        .child(div().w(px(64.)).text_right().child("성공 확률"))
        .child(div().w(px(112.)).text_right().child("시도당 재료"))
        .child(div().w(px(96.)).text_right().child("시도당 비용"))
        .child(div().flex_1().text_right().child("단계 기댓값"));
    let mut list = div()
        .id("detail-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::FAINT_4)
        .flex()
        .flex_col()
        .gap(px(6.))
        .pt(px(8.))
        .pr(px(4.));
    if d.warning {
        list = list.child(div().py(px(16.)).text_center().child(note(
            "올바른 진화 범위를 선택해 주세요. (시작 단계 < 목표 단계)",
        )));
    }
    for (i, r) in d.rows.iter().enumerate() {
        list = list.child(
            div()
                .id(sid("detail", i))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(8.))
                .px(px(12.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(alpha(tw::SLATE_900, 0.4))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.04))
                .hover(|s| {
                    s.border_color(alpha(tw::CYAN_400, 0.3))
                        .bg(alpha(tw::SLATE_900, 0.6))
                })
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                // 기존 `.detail-row`: 고정 칸은 줄지 않고(shrink-0), 넘치는 글은 "…"로 자른다(truncate).
                .child(
                    div()
                        .w(px(160.))
                        .flex_none()
                        .truncate()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(r.label.clone()),
                )
                .child(
                    div()
                        .w(px(64.))
                        .flex_none()
                        .text_right()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::CYAN_400))
                        .child(r.rate.clone()),
                )
                .child(
                    div()
                        .w(px(112.))
                        .flex_none()
                        .truncate()
                        .text_right()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(r.material_unit.clone()),
                )
                .child(
                    div()
                        .w(px(96.))
                        .flex_none()
                        .truncate()
                        .text_right()
                        .text_size(px(11.))
                        .font_weight(FontWeight::MEDIUM)
                        .child(r.cost_unit.clone()),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_right()
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::CYAN_300))
                        .child(r.expect.clone()),
                )
                .test_support(),
        );
    }
    div()
        .flex_1()
        .min_h(px(90.))
        .flex()
        .flex_col()
        .px(px(16.))
        .pb(px(16.))
        .child(header)
        .child(list)
}

pub fn render(view: &mut ThesisCoreView, _window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let d = view.display();
    let body = div()
        .id("thesis-core")
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::window_bg())
        .text_color(crate::theme::text_primary())
        .child(regions(view, cx))
        .child(
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(12.))
                .p(px(16.))
                .border_b_1()
                .border_color(alpha(tw::SLATE_800, 0.8))
                .child(options(view, cx))
                .child(steps(view, cx)),
        )
        .child(results(&d))
        .when(d.warning, |el| el.child(warning()))
        .when_some(view.message.clone(), |el, text| {
            el.child(
                div()
                    .id("message")
                    .flex_none()
                    .mx(px(16.))
                    .mt(px(8.))
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400))
                    .child(text)
                    .test_support(),
            )
        })
        .child(effects(&d))
        .child(costs(view, &d, cx))
        .child(details(&d));
    framed(
        window_header("cpu", tw::CYAN_500, tw::CYAN_400, "테시스 코어 계산기")
            .sub("Tesis Core Expectation Calc"),
        body,
    )
}
