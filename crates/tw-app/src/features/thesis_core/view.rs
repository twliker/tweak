//! 테시스 코어 계산기 창 그리기.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::thesis_core::{self as core, Currency, Display, Region, STATE_COUNT, StatType};

use super::ThesisCoreView;
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::{Select, button, card, icon, note};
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
            Some(p) => d.child(img(p).size_full().object_fit(ObjectFit::Contain)),
            None => d.child(icon("package", size * 0.6, tw::SLATE_500)),
        })
}

fn chip(id: SharedString, label: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(10.))
        .py(px(5.))
        .rounded(px(7.))
        .border_1()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(active, |d| {
            d.bg(alpha(tw::CYAN_400, 0.18))
                .border_color(alpha(tw::CYAN_400, 0.55))
                .text_color(rgb(tw::CYAN_400))
        })
        .when(!active, |d| {
            d.border_color(alpha(tw::WHITE, 0.1))
                .text_color(rgb(tw::SLATE_400))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
        })
        .child(label.into())
}

fn labeled(label: &'static str, body: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .child(div().w(px(96.)).flex_none().child(note(label)))
        .child(body)
}

fn options(view: &ThesisCoreView, cx: &mut Cx) -> Div {
    let f = &view.form;
    let mut regions = div().flex().gap(px(6.));
    for (region, label) in [
        (Region::MercurialAbyss, "머큐리얼 / 어비스"),
        (Region::EclipseRubicona, "이클립스 / 루비코나"),
    ] {
        regions = regions.child(
            chip(sid("region", region.key()), label, f.region == region)
                .on_click(cx.listener(move |this, _, _, cx| this.select_region(region, cx)))
                .test_support(),
        );
    }
    let mut stats = div().flex().gap(px(6.));
    for (stat, label) in [(StatType::Main, "주스탯"), (StatType::Sub, "부스탯")] {
        stats = stats.child(
            chip(sid("stat", stat.key()), label, f.stat == stat)
                .on_click(cx.listener(move |this, _, _, cx| this.select_stat(stat, cx)))
                .test_support(),
        );
    }
    let mut currencies = div().flex().gap(px(6.));
    for (currency, label) in [(Currency::Seed, "시드"), (Currency::Elso, "엘소")] {
        currencies = currencies.child(
            chip(
                sid("currency", currency.key()),
                label,
                f.currency == currency,
            )
            .on_click(cx.listener(move |this, _, _, cx| this.select_currency(currency, cx)))
            .test_support(),
        );
    }
    let mut qty = div().flex().gap(px(6.));
    for (n, label) in [(1u8, "1조각"), (6u8, "6조각 전체")] {
        qty = qty.child(
            chip(sid("qty", n), label, f.qty == n)
                .on_click(cx.listener(move |this, _, _, cx| this.select_qty(n, cx)))
                .test_support(),
        );
    }
    let discount = div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(div().w(px(80.)).child(Input::new(&view.discount)))
        .child(note("%"))
        .child(
            button("discount-event", "이벤트 할인(20%)", true)
                .on_click(cx.listener(|this, _, window, cx| this.set_discount(20, window, cx)))
                .test_support(),
        )
        .child(
            button("discount-reset", "초기화", false)
                .on_click(cx.listener(|this, _, window, cx| this.set_discount(0, window, cx)))
                .test_support(),
        );
    card()
        .child(regions)
        .child(labeled("조각 타입", stats))
        .child(labeled("화폐 버전", currencies))
        .child(labeled("계산 수량", qty))
        .child(labeled("강화 비용 할인율", discount))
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
    card()
        .flex_row()
        .items_center()
        .gap(px(12.))
        .child(note("시작 단계").flex_none())
        .child(from)
        .child(icon("arrow-right", 14., tw::CYAN_400))
        .child(note("목표 단계").flex_none())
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
    let material = |img_rel: &str, label: &'static str, id: &'static str, text: String| {
        div()
            .flex_1()
            .flex()
            .items_center()
            .gap(px(10.))
            .p(px(10.))
            .rounded(px(10.))
            .bg(alpha(tw::SLATE_900, 0.6))
            .child(image(img_rel, 34.))
            .child(
                div().flex().flex_col().child(note(label)).child(
                    div()
                        .flex()
                        .items_baseline()
                        .gap(px(4.))
                        .child(value(id, text, tw::CYAN_400, 18.))
                        .child(note("개")),
                ),
            )
    };
    let currency = div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(10.))
        .rounded(px(10.))
        .bg(alpha(tw::SLATE_900, 0.6))
        .child(note(d.currency_label))
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(4.))
                .child(value("res-currency", d.currency.clone(), tw::CYAN_400, 18.))
                .child(note(d.currency_unit)),
        )
        .when_some(d.currency_korean.clone(), |el, k| {
            el.child(value("res-currency-korean", k, tw::SLATE_300, 11.))
        });
    card()
        .child(
            div()
                .flex()
                .gap(px(8.))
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
                .child(currency),
        )
        .when(d.warning, |el| {
            el.child(
                div()
                    .id("warning")
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .p(px(8.))
                    .rounded(px(8.))
                    .bg(alpha(tw::RED_500, 0.12))
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400))
                    .child(icon("triangle-alert", 14., tw::RED_400))
                    .child("시작 단계가 목표 단계보다 높거나 같습니다. 올바른 범위를 선택하십시오.")
                    .test_support(),
            )
        })
        .child(
            div()
                .flex()
                .gap(px(16.))
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(note("도달 시 스탯 효과:"))
                        .child(value(
                            "effect-stat",
                            d.stat_change.clone(),
                            tw::AMBER_300,
                            12.,
                        )),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(6.))
                        .child(note("6세트 효과:"))
                        .child(value(
                            "effect-set",
                            d.set_change.clone(),
                            tw::AMBER_300,
                            12.,
                        )),
                ),
        )
}

fn costs(view: &ThesisCoreView, d: &Display) -> Div {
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
                    .child(image(img_rel, 18.))
                    .child(note(label)),
            )
            .child(value(id, text, tw::SLATE_200, 13.))
    };
    card()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(image("assets/img/tesis-core/core_box.png", 20.))
                .child(note("상자 구매 & 최종 비용 계산 (가루)")),
        )
        .child(
            div()
                .flex()
                .gap(px(16.))
                .child(labeled(
                    "상자 구매 수량",
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(div().w(px(90.)).child(Input::new(&view.box_qty)))
                        .child(note("개")),
                ))
                .child(labeled(
                    "상자 개당 가격",
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(div().w(px(90.)).child(Input::new(&view.box_price)))
                        .child(note("만 시드")),
                )),
        )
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
                .items_center()
                .justify_between()
                .pt(px(6.))
                .border_t_1()
                .border_color(alpha(tw::WHITE, 0.08))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(image("assets/items/금화주머니.png", 18.))
                        .child(note("최종 합산 비용:")),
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
                                .child(note(d.final_unit.clone())),
                        )
                        .when(!d.final_korean.is_empty(), |el| {
                            el.child(value(
                                "final-korean",
                                d.final_korean.clone(),
                                tw::SLATE_300,
                                11.,
                            ))
                        }),
                ),
        )
}

fn details(d: &Display) -> Div {
    let header = div()
        .flex()
        .gap(px(6.))
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_500))
        .child(div().w(px(170.)).child("진화/강화 단계"))
        .child(div().w(px(70.)).text_right().child("성공 확률"))
        .child(div().w(px(120.)).text_right().child("시도당 재료"))
        .child(div().w(px(90.)).text_right().child("시도당 비용"))
        .child(div().flex_1().text_right().child("단계 기댓값"));
    let mut list = div().flex().flex_col().gap(px(3.));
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
                .gap(px(6.))
                .py(px(3.))
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_400))
                .child(
                    div()
                        .w(px(170.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(r.label.clone()),
                )
                .child(
                    div()
                        .w(px(70.))
                        .text_right()
                        .text_color(rgb(tw::CYAN_400))
                        .child(r.rate.clone()),
                )
                .child(
                    div()
                        .w(px(120.))
                        .text_right()
                        .child(r.material_unit.clone()),
                )
                .child(div().w(px(90.)).text_right().child(r.cost_unit.clone()))
                .child(
                    div()
                        .flex_1()
                        .text_right()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::CYAN_400))
                        .child(r.expect.clone()),
                )
                .test_support(),
        );
    }
    card().child(header).child(list)
}

pub fn render(view: &mut ThesisCoreView, _window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let d = view.display();
    let body = div()
        .id("thesis-core")
        .size_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .bg(crate::theme::panel_glass())
        .text_color(crate::theme::text_primary())
        .child(options(view, cx))
        .child(steps(view, cx))
        .child(results(&d))
        .child(costs(view, &d))
        .child(details(&d))
        .when_some(view.message.clone(), |el, text| {
            el.child(
                div()
                    .id("message")
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400))
                    .child(text)
                    .test_support(),
            )
        });
    framed(
        window_header("cpu", tw::CYAN_500, tw::CYAN_400, "테시스 코어 계산기")
            .sub("Tesis Core Expectation Calc"),
        body,
    )
}
