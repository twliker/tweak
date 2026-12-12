//! 진화 재료 비용 계산기 창 그리기.

use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::evolution::{
    self as evo, BaseType, Category, ELSO_MATERIAL, ELSO_UNIT_PRICE, PARTS, SealMethod,
};
use tw_core::xp_display::js_locale_digits;

use super::{Confirm, EclipseField, EvolutionView, input_number};
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::{button, card, heading, icon, note};
use crate::window_frame::{framed, window_header};

type Cx<'a> = Context<'a, EvolutionView>;

fn sid(prefix: &str, id: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

fn seed_text(seed: f64) -> String {
    format!("소계 {} 시드", evo::format_seed(seed))
}

/// 재료 그림 (없으면 상자 아이콘)
fn item_image(name: &str, size: f32) -> Div {
    let path = asset_file(&format!("assets/items/{}", evo::item_image_file(name)));
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(7.))
        .bg(alpha(tw::SLATE_900, 0.75))
        .border_1()
        .border_color(alpha(tw::SLATE_400, 0.15))
        .flex()
        .items_center()
        .justify_center()
        .map(|d| match path {
            Some(p) => d.child(img(p).size_full().object_fit(ObjectFit::Contain)),
            None => d.child(icon("package", size * 0.5, tw::SLATE_500)),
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
            d.bg(alpha(tw::INDIGO_500, 0.28))
                .border_color(alpha(tw::INDIGO_400, 0.6))
                .text_color(rgb(tw::INDIGO_300))
        })
        .when(!active, |d| {
            d.border_color(alpha(tw::WHITE, 0.1))
                .text_color(rgb(tw::SLATE_400))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
        })
        .child(label.into())
}

fn selector(view: &EvolutionView, cx: &mut Cx) -> Div {
    let selected = match view.category {
        Category::Weapon => "weapon".to_string(),
        Category::Equipment => view.part.clone(),
    };
    let mut options = div().flex().flex_wrap().gap(px(6.));
    for (id, label) in std::iter::once(("weapon", "무기")).chain(PARTS) {
        let option = id.to_string();
        options = options.child(
            chip(sid("option", id), label, selected == id)
                .on_click(
                    cx.listener(move |this, _, window, cx| this.select_option(&option, window, cx)),
                )
                .test_support(),
        );
    }
    let chain = view.chain().to_vec();
    let mut from_row = div().flex().flex_wrap().gap(px(5.));
    for (i, name) in chain.iter().enumerate().take(chain.len().saturating_sub(1)) {
        from_row = from_row.child(
            chip(sid("from", i), name.clone(), view.from == i)
                .on_click(cx.listener(move |this, _, window, cx| this.set_from(i, window, cx)))
                .test_support(),
        );
    }
    let mut to_row = div().flex().flex_wrap().gap(px(5.));
    for (i, name) in chain.iter().enumerate().skip(view.from + 1) {
        to_row = to_row.child(
            chip(sid("to", i), name.clone(), view.to == i)
                .on_click(cx.listener(move |this, _, window, cx| this.set_to(i, window, cx)))
                .test_support(),
        );
    }
    card().child(options).child(
        div()
            .flex()
            .gap(px(12.))
            .items_start()
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(note("진화 시작 단계"))
                    .child(from_row),
            )
            .child(icon("arrow-right", 16., tw::SLATE_500).mt(px(22.)))
            .child(
                div()
                    .flex_1()
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .child(note("진화 목표 단계"))
                    .child(to_row),
            ),
    )
}

fn materials(view: &EvolutionView, cx: &mut Cx) -> Div {
    let steps = view.steps();
    let summary = if steps.is_empty() {
        "MATERIALS".to_string()
    } else {
        steps
            .iter()
            .map(|s| evo::step_label(s))
            .collect::<Vec<_>>()
            .join(" + ")
    };
    let elso = view.elso_enabled();
    let mut list = div().flex().flex_col().gap(px(6.));
    if view.materials.is_empty() {
        list = list.child(note("올바른 진화 범위를 선택해 주세요."));
    }
    for (i, (m, (_, price_state))) in view.materials.iter().zip(&view.prices).enumerate() {
        let special = m.name == ELSO_MATERIAL;
        let by_elso = special && elso;
        let price = view.price(&m.name);
        let subtotal = if by_elso {
            format!("{} 엘소", js_locale_digits(m.quantity * ELSO_UNIT_PRICE, 0))
        } else {
            evo::format_seed(m.quantity * price * 10_000.0)
        };
        let mut tags = div().flex().flex_wrap().gap(px(4.));
        for step in &m.steps {
            tags = tags.child(
                div()
                    .px(px(5.))
                    .rounded(px(4.))
                    .bg(alpha(tw::INDIGO_500, 0.12))
                    .text_size(px(10.))
                    .text_color(rgb(tw::INDIGO_300))
                    .child(evo::step_label(step).to_string()),
            );
        }
        list = list.child(
            div()
                .id(sid("material", i))
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(8.))
                .py(px(6.))
                .rounded(px(9.))
                .bg(alpha(tw::WHITE, 0.025))
                .child(item_image(&m.name, 34.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .truncate()
                                .child(m.name.clone()),
                        )
                        .when(special, |d| {
                            d.child(
                                div()
                                    .id("elso-toggle")
                                    .flex()
                                    .items_center()
                                    .gap(px(5.))
                                    .cursor_pointer()
                                    .text_size(px(11.))
                                    .text_color(rgb(tw::AMBER_300))
                                    .child(icon(
                                        if elso { "square-check" } else { "square" },
                                        13.,
                                        tw::AMBER_300,
                                    ))
                                    .child("엘소 구입 (개당 23,000)")
                                    .on_click(cx.listener(move |this, _, window, cx| {
                                        this.set_elso(!elso, window, cx)
                                    }))
                                    .test_support(),
                            )
                        })
                        .child(tags),
                )
                .child(
                    div()
                        .w(px(70.))
                        .text_right()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_300))
                        .child(format!("×{}", js_locale_digits(m.quantity, 0))),
                )
                .child(
                    div()
                        .w(px(110.))
                        .child(Input::new(price_state).disabled(by_elso)),
                )
                .child(
                    div()
                        .id(sid("subtotal", i))
                        .w(px(130.))
                        .text_right()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(if by_elso || price > 0.0 {
                            tw::AMBER_300
                        } else {
                            tw::SLATE_600
                        }))
                        .child(subtotal)
                        .test_support(),
                ),
        );
    }
    card()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(heading("필수 진화 재료"))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            div()
                                .id("step-summary")
                                .text_size(px(11.))
                                .text_color(rgb(tw::SLATE_400))
                                .child(summary)
                                .test_support(),
                        )
                        .child(
                            button("reset-prices", "단가 초기화", false)
                                .on_click(
                                    cx.listener(|this, _, _, cx| {
                                        this.ask(Confirm::ResetPrices, cx)
                                    }),
                                )
                                .test_support(),
                        ),
                ),
        )
        .child(
            div()
                .flex()
                .gap(px(10.))
                .text_size(px(10.))
                .text_color(rgb(tw::SLATE_500))
                .child(div().flex_1().child("재료"))
                .child(div().w(px(70.)).text_right().child("수량"))
                .child(div().w(px(110.)).child("단가(만원)"))
                .child(div().w(px(130.)).text_right().child("소계")),
        )
        .child(list)
}

fn field(
    id: &'static str,
    label: &'static str,
    hint: &'static str,
    inputs: Vec<&Entity<InputState>>,
    seed: f64,
) -> Div {
    let mut row = div().flex().gap(px(6.));
    for state in inputs {
        row = row.child(div().flex_1().child(Input::new(state)));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_300))
                .child(label)
                .child(
                    div()
                        .text_size(px(10.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(hint),
                ),
        )
        .child(row)
        .child(
            div()
                .id(sid("sub", id))
                .text_size(px(11.))
                .text_color(rgb(if seed > 0.0 {
                    tw::AMBER_300
                } else {
                    tw::SLATE_600
                }))
                .child(seed_text(seed))
                .test_support(),
        )
}

fn extras(view: &EvolutionView, cx: &App) -> Div {
    let input = |key: &str| &view.extras.iter().find(|(k, _)| *k == key).unwrap().1;
    let value = |key: &str| input_number(input(key).read(cx).value().as_ref());
    let man = |key: &str| (value(key) * 10_000.0).round();
    let scroll = (value("enchantScrollCount") * man("enchantScrollUnitPriceMan")).round();
    let mut grid = div().flex().flex_col().gap(px(10.)).child(field(
        "enchantScroll",
        "인챈트 주문서",
        "개수 × 단가",
        vec![
            input("enchantScrollCount"),
            input("enchantScrollUnitPriceMan"),
        ],
        scroll,
    ));
    for (key, label) in [
        ("enchantAttemptCostMan", "인챈트 시도 비용"),
        ("magicReformCostMan", "매직리폼 비용"),
        ("additionalOptionCostMan", "부가옵션 비용"),
        ("abilityMountCostMan", "어빌리티 장착 비용"),
        ("attributeGrantCostMan", "속성 부여 비용"),
        ("enhancementCostMan", "강화 비용"),
    ] {
        grid = grid.child(field(key, label, "총액", vec![input(key)], man(key)));
    }
    card().child(heading("장비 후처리 비용")).child(grid)
}

fn radio(id: SharedString, title: &'static str, sub: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .flex()
        .gap(px(6.))
        .items_start()
        .p(px(8.))
        .rounded(px(8.))
        .border_1()
        .cursor_pointer()
        .when(on, |d| {
            d.border_color(alpha(tw::INDIGO_400, 0.6))
                .bg(alpha(tw::INDIGO_500, 0.14))
        })
        .when(!on, |d| d.border_color(alpha(tw::WHITE, 0.08)))
        .child(icon(
            if on { "circle-dot" } else { "circle" },
            14.,
            if on { tw::INDIGO_300 } else { tw::SLATE_500 },
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
                .when(!sub.is_empty(), |d| {
                    d.child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(tw::SLATE_500))
                            .child(sub),
                    )
                }),
        )
}

fn eclipse(view: &EvolutionView, cx: &mut Cx) -> impl IntoElement + use<> {
    let input = |f: EclipseField| &view.eclipse_inputs[&f];
    let man =
        |f: EclipseField| (input_number(input(f).read(cx).value().as_ref()) * 10_000.0).round();
    let base = view.base_type;
    let direct = base == BaseType::DirectEvolution;
    let mut bases = div().flex().gap(px(6.));
    for (b, title, sub) in [
        (
            BaseType::DirectEvolution,
            "직접 진화",
            "선택한 구간의 재료비 사용",
        ),
        (
            BaseType::AbyssEquipment,
            "어비스 장비 구매",
            "완성된 어비스 장비 구매비 추가",
        ),
        (
            BaseType::FakeArmament,
            "가짜 무구 구매",
            "가짜 달여왕 군단의 무구 구매비 추가",
        ),
    ] {
        bases = bases.child(
            radio(sid("base", b.key()), title, sub, base == b)
                .on_click(cx.listener(move |this, _, _, cx| this.set_base_type(b, cx)))
                .test_support(),
        );
    }
    let help = if direct {
        "위에서 선택한 시작 단계부터 어비스까지의 진화 재료비를 사용하며, 별도 장비 구매비는 더하지 않습니다.".to_string()
    } else {
        format!("{} 비용을 최종 합계에 추가합니다.", base.label())
    };
    let proxy = view.seal_method == SealMethod::Proxy;
    let mut seals = div().flex().gap(px(6.));
    for (m, title) in [
        (SealMethod::SelfMade, "인장 6개 직접 제작"),
        (SealMethod::Proxy, "인장 6개 대리 제작"),
    ] {
        seals = seals.child(
            radio(sid("seal", m.key()), title, "", view.seal_method == m)
                .on_click(cx.listener(move |this, _, _, cx| this.set_seal_method(m, cx)))
                .test_support(),
        );
    }
    card()
        .id("eclipse-card")
        .child(heading("어비스 → 이클립스 전용 비용"))
        .child(note("베이스 장비 확보 방식 (택 1)"))
        .child(bases)
        .child(note(help))
        .when(!direct, |c| {
            c.child(field(
                "eclipseBase",
                if base == BaseType::AbyssEquipment {
                    "어비스 장비 구매 비용"
                } else {
                    "가짜 달여왕 군단의 무구 구매 비용"
                },
                "총액",
                vec![input(EclipseField::BaseCost)],
                man(EclipseField::BaseCost),
            ))
        })
        .child(seals)
        .when(!proxy, |c| {
            c.child(field(
                "moonMineral",
                "달의 광물 비용",
                "총액",
                vec![input(EclipseField::MoonMineral)],
                man(EclipseField::MoonMineral),
            ))
            .child(field(
                "runeStone",
                "룬의 원석 비용",
                "총액",
                vec![input(EclipseField::RuneStone)],
                man(EclipseField::RuneStone),
            ))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(item_image("달의 약초", 24.))
                    .child(div().flex_1().text_size(px(12.)).child("달의 약초 비용"))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::AMBER_300))
                            .child("6억 5,000만 시드 · 고정"),
                    ),
            )
        })
        .when(proxy, |c| {
            c.child(field(
                "sealProxy",
                "대리 제작 지불 비용",
                "총액",
                vec![input(EclipseField::ProxyFee)],
                man(EclipseField::ProxyFee),
            ))
        })
        .test_support()
}

fn footer(view: &EvolutionView, cx: &mut Cx) -> Div {
    let r = view.result(cx);
    let eclipse_total = r.eclipse_base_seed + r.eclipse_seal_seed;
    let breakdown = [
        format!("필수 재료 {}", evo::format_seed(r.material_seed)),
        format!(
            "후처리 {}",
            evo::format_seed(r.enchant_scroll_seed + r.other_enhancement_seed)
        ),
        if eclipse_total > 0.0 {
            format!("이클립스 {}", evo::format_seed(eclipse_total))
        } else {
            String::new()
        },
    ]
    .into_iter()
    .filter(|s| !s.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    let editing_title = view
        .editing
        .as_ref()
        .and_then(|id| view.records.iter().find(|r| &r.id == id))
        .map(|r| r.title.clone());
    card()
        .child(
            div()
                .flex()
                .justify_between()
                .items_end()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(note("TOTAL ESTIMATED COST"))
                        .child(
                            div()
                                .id("cost-breakdown")
                                .text_size(px(11.))
                                .text_color(rgb(tw::SLATE_400))
                                .child(breakdown)
                                .test_support(),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .items_end()
                        .child(
                            div()
                                .id("total-cost")
                                .text_size(px(22.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::AMBER_300))
                                .child(format!("{} 시드", evo::format_seed(r.total_seed)))
                                .test_support(),
                        )
                        .when(r.total_elso > 0.0, |d| {
                            d.child(
                                div()
                                    .id("total-elso")
                                    .text_size(px(12.))
                                    .text_color(rgb(tw::TEAL_300))
                                    .child(format!("+ {} 엘소", js_locale_digits(r.total_elso, 0)))
                                    .test_support(),
                            )
                        }),
                ),
        )
        .when_some(editing_title, |c, title| {
            c.child(
                div()
                    .id("editing-status")
                    .text_size(px(12.))
                    .text_color(rgb(tw::INDIGO_300))
                    .child(format!("'{title}' 이력을 수정 중입니다."))
                    .test_support(),
            )
        })
        .child(
            div()
                .flex()
                .gap(px(6.))
                .items_center()
                .child(div().flex_1().child(Input::new(&view.title)))
                .when(view.editing.is_some(), |d| {
                    d.child(
                        button("cancel-edit", "수정 취소", false)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.cancel_editing(window, cx)),
                            )
                            .test_support(),
                    )
                })
                .child(
                    button(
                        "save-history",
                        if view.editing.is_some() {
                            "계산 이력 변경 저장"
                        } else {
                            "계산 이력 저장"
                        },
                        true,
                    )
                    .on_click(cx.listener(|this, _, window, cx| this.save_history(window, cx)))
                    .test_support(),
                ),
        )
}

fn history(view: &EvolutionView, cx: &mut Cx) -> Div {
    let records = view.ordered_records();
    let mut list = div()
        .id("history-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(8.));
    if records.is_empty() {
        list = list.child(note(
            "저장된 계산 이력이 없습니다.\n제목과 함께 현재 계산값을 저장해 보세요.",
        ));
    }
    for r in records {
        let editing = view.editing.as_deref() == Some(r.id.as_str());
        let part = match r.selection.category {
            Category::Weapon => "무기",
            Category::Equipment => evo::part_label(&r.selection.part).unwrap_or("장비"),
        };
        let time = crate::features::profiles::model::pending_time(
            r.updated_at,
            false,
            &tw_win32::SystemLocalOffset,
        );
        let (edit_id, delete_id) = (r.id.clone(), r.id.clone());
        list = list.child(
            div()
                .id(sid("history", &r.id))
                .p(px(10.))
                .rounded(px(10.))
                .border_1()
                .when(editing, |d| {
                    d.border_color(alpha(tw::INDIGO_400, 0.6))
                        .bg(alpha(tw::INDIGO_500, 0.1))
                })
                .when(!editing, |d| {
                    d.border_color(alpha(tw::WHITE, 0.08))
                        .bg(alpha(tw::WHITE, 0.025))
                })
                .flex()
                .flex_col()
                .gap(px(3.))
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .child(
                            div()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BOLD)
                                .truncate()
                                .child(r.title.clone()),
                        )
                        .when(editing, |d| {
                            d.child(
                                div()
                                    .text_size(px(10.))
                                    .text_color(rgb(tw::INDIGO_300))
                                    .child("수정 중"),
                            )
                        }),
                )
                .child(note(format!(
                    "{part} · {} → {}",
                    r.selection.from_label, r.selection.to_label
                )))
                .when(r.eclipse.enabled, |d| {
                    d.child(note(format!("베이스: {}", r.eclipse.base_type.label())))
                })
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::AMBER_300))
                        .child(format!("{} 시드", evo::format_seed(r.result.total_seed))),
                )
                .when(r.result.total_elso > 0.0, |d| {
                    d.child(
                        div()
                            .text_size(px(11.))
                            .text_color(rgb(tw::TEAL_300))
                            .child(format!(
                                "+ {} 엘소",
                                js_locale_digits(r.result.total_elso, 0)
                            )),
                    )
                })
                .child(
                    div()
                        .flex()
                        .justify_between()
                        .items_center()
                        .child(note(time))
                        .child(
                            div()
                                .flex()
                                .gap(px(4.))
                                .child(
                                    button(sid("edit", &r.id), "수정", false)
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.edit_history(&edit_id, window, cx)
                                        }))
                                        .test_support(),
                                )
                                .child(
                                    button(sid("delete", &r.id), "삭제", false)
                                        .on_click(cx.listener(move |this, _, _, cx| {
                                            this.ask(Confirm::DeleteHistory(delete_id.clone()), cx)
                                        }))
                                        .test_support(),
                                ),
                        ),
                )
                .test_support(),
        );
    }
    div()
        .w(px(300.))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .gap(px(8.))
        .p(px(14.))
        .border_l_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(heading("계산 이력"))
        .child(note("계산 당시 모든 단가와 선택값을 함께 저장합니다."))
        .child(list)
}

fn dialog(view: &EvolutionView, cx: &mut Cx) -> Option<impl IntoElement + use<>> {
    view.confirm.as_ref()?;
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
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.confirm_ok(window, cx)
                                    }))
                                    .test_support(),
                            ),
                    ),
            )
            .test_support(),
    )
}

pub fn render(view: &mut EvolutionView, _window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let main = div()
        .id("evolution-main")
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .child(selector(view, cx))
        .child(materials(view, cx))
        .child(extras(view, cx))
        .when(view.eclipse_included(), |d| d.child(eclipse(view, cx)))
        .child(footer(view, cx))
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
    let aside = history(view, cx);
    let dialog = dialog(view, cx);
    let body = div()
        .id("evolution")
        .relative()
        .size_full()
        .flex()
        .bg(crate::theme::panel_glass())
        .text_color(crate::theme::text_primary())
        .child(main)
        .child(aside)
        .children(dialog);
    framed(
        window_header(
            "trending-up",
            tw::LIME_500,
            tw::LIME_400,
            "진화 재료 비용 계산기",
        )
        .sub("TOTAL EVOLUTION BUDGET"),
        body,
    )
}
