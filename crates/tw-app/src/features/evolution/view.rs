//! 진화 재료 비용 계산기 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::evolution::{
    self as evo, BaseType, Category, ELSO_MATERIAL, ELSO_UNIT_PRICE, PARTS, SealMethod,
};
use tw_core::xp_display::js_locale_digits;

use super::{Confirm, EclipseField, EvolutionView, input_number};
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::{
    FocusLook, FocusLookExt as _, Select, button, card, check_mark, icon, input_height, note,
    tool_input,
};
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
            Some(p) => d.child(
                img(p)
                    .size_full()
                    .aspect_square()
                    .object_fit(ObjectFit::Contain),
            ),
            None => d.child(icon("package", size * 0.5, tw::SLATE_500)),
        })
}

fn chip(
    id: SharedString,
    label: impl Into<SharedString>,
    active: bool,
    narrow: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .flex()
        .justify_center()
        // 기존 `.part-btn`: 좁으면(820px 이하) 좌우 4px·11px
        .px(px(if narrow { 4. } else { 6. }))
        .py(px(9.))
        .rounded(px(8.))
        .border_1()
        .text_size(px(if narrow { 11. } else { 12. }))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(active, |d| {
            d.bg(alpha(tw::LIME_600, 0.14))
                .border_color(alpha(tw::LIME_400, 0.45))
                .text_color(rgb(tw::LIME_200))
        })
        .when(!active, |d| {
            d.bg(rgb(tw::SLATE_900))
                .border_color(rgb(tw::SLATE_700))
                .text_color(rgb(tw::SLATE_500))
                .hover(|s| s.border_color(rgb(tw::SLATE_600)))
        })
        .child(label.into())
}

fn selector(view: &EvolutionView, narrow: bool, cx: &mut Cx) -> Div {
    let selected = match view.category {
        Category::Weapon => "weapon".to_string(),
        Category::Equipment => view.part.clone(),
    };
    let mut options = div().flex().gap(px(if narrow { 4. } else { 6. }));
    for (id, label) in std::iter::once(("weapon", "무기")).chain(PARTS) {
        let option = id.to_string();
        options = options.child(
            chip(sid("option", id), label, selected == id, narrow)
                .key_click()
                .on_click(
                    cx.listener(move |this, _, window, cx| this.select_option(&option, window, cx)),
                )
                .test_support(),
        );
    }
    let chain = view.chain().to_vec();
    let mut from = Select::new("from")
        .color(tw::LIME_500)
        .text(0xd9f99d)
        .skin(tier_select);
    for (i, name) in chain.iter().enumerate().take(chain.len().saturating_sub(1)) {
        from = from.option(
            sid("from", i),
            name.clone(),
            view.from == i,
            cx.listener(move |this, _, window, cx| this.set_from(i, window, cx)),
        );
    }
    let mut to = Select::new("to")
        .color(tw::LIME_500)
        .text(0xd9f99d)
        .skin(tier_select);
    for (i, name) in chain.iter().enumerate().skip(view.from + 1) {
        to = to.option(
            sid("to", i),
            name.clone(),
            view.to == i,
            cx.listener(move |this, _, window, cx| this.set_to(i, window, cx)),
        );
    }
    let tier = |label: &'static str, select: Select| {
        div()
            .flex_1()
            .min_w_0()
            .px(px(12.))
            .py(px(10.))
            .rounded(px(12.))
            .border_1()
            .border_color(rgb(tw::SLATE_700))
            .bg(linear_gradient(
                135.,
                linear_color_stop(alpha(tw::SLATE_800, 0.92), 0.),
                linear_color_stop(alpha(tw::SLATE_900, 0.72), 1.),
            ))
            .text_size(px(11.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_500))
            .child(div().letter_spacing(0.08).child(label))
            .child(div().mt(px(6.)).child(select.height(36.)))
    };
    let row = || {
        div()
            .flex_none()
            .px(px(14.))
            .border_b_1()
            .border_color(rgb(tw::SLATE_800))
    };
    div()
        .flex_none()
        .child(
            row()
                .py(px(13.))
                .bg(alpha(tw::SLATE_900, 0.78))
                .child(options),
        )
        .child(
            row()
                .py(px(14.))
                .flex()
                .items_center()
                .gap(px(16.))
                .child(tier("EVOLUTION START", from))
                .child(icon("arrow-right", 20., tw::LIME_400))
                .child(tier("EVOLUTION TARGET", to)),
        )
}

fn materials(view: &EvolutionView, narrow: bool, cx: &mut Cx) -> Div {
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
                    .bg(rgb(tw::SLATE_800))
                    .text_size(px(10.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_400))
                    .child(evo::step_label(step).to_string()),
            );
        }
        list = list.child(
            div()
                .id(sid("material", i))
                .flex_shrink_0()
                .flex()
                .items_center()
                .gap(px(9.))
                .min_h(px(64.))
                .px(px(10.))
                .py(px(9.))
                .rounded(px(11.))
                .border_1()
                .border_color(alpha(tw::SLATE_700, 0.62))
                .bg(alpha(tw::SLATE_950, 0.45))
                .child(item_image(&m.name, 42.))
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
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::PURPLE_400))
                                    .child(check_mark(elso, 13., tw::PURPLE_500))
                                    .child("엘소 구입 (개당 23,000)")
                                    .key_click()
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
                        .w(px(if narrow { 42. } else { 50. }))
                        .text_right()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_300))
                        .child(format!("×{}", js_locale_digits(m.quantity, 0))),
                )
                .child(
                    div()
                        .w(px(if narrow { 92. } else { 105. }))
                        .child(input_height(evo_input(price_state, cx), 38.).disabled(by_elso)),
                )
                .child(
                    div()
                        .id(sid("subtotal", i))
                        // 기존 `@media (max-width: 820px)`: 소계 칸을 숨긴다.
                        .when(narrow, |d| d.hidden())
                        .w(px(110.))
                        .text_right()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(if by_elso || price > 0.0 {
                            tw::LIME_400
                        } else {
                            tw::SLATE_600
                        }))
                        .child(subtotal)
                        .test_support(),
                ),
        );
    }
    evo_card()
        .child(section_title(
            "필수 진화 재료",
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
                    // 기존 단추는 테두리·바탕 없는 11px 900 회색 글자
                    div()
                        .id("reset-prices")
                        .cursor_pointer()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_400))
                        .hover(|s| s.text_color(rgb(tw::WHITE)))
                        .child("단가 초기화")
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.ask(Confirm::ResetPrices, cx)))
                        .test_support(),
                ),
        ))
        // 기존 `.material-header`: 패딩 0 10 7, 칸 사이 8
        .child(
            div()
                .flex()
                .gap(px(8.))
                .px(px(10.))
                .pb(px(7.))
                .text_size(px(11.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_500))
                .child(div().flex_1().child("재료"))
                .child(
                    div()
                        .w(px(if narrow { 42. } else { 50. }))
                        .text_right()
                        .child("수량"),
                )
                .child(
                    div()
                        .w(px(if narrow { 92. } else { 105. }))
                        .text_center()
                        .child("단가(만원)"),
                )
                .when(!narrow, |d| {
                    d.child(div().w(px(110.)).text_right().child("소계"))
                }),
        )
        .child(list)
}

/// 기존 `.number-input`·`.text-input`: #334155 테두리, #0f172a 바탕, #d9f99d 13px 800, 둥글기 8.
/// `:focus`면 라임 .55 테두리와 .08 띠 2px.
fn evo_input(state: &Entity<InputState>, cx: &App) -> gpui_kit::component::input::Input {
    tool_input(state)
        .font_weight(FontWeight::EXTRA_BOLD)
        .bg(rgb(tw::SLATE_900))
        .border_color(rgb(tw::SLATE_700))
        .text_color(rgb(0xd9f99d))
        .focus_look(
            state,
            FocusLook::border(alpha(0xa3e635, 0.55)).ring(2., alpha(0x84cc16, 0.08)),
            cx,
        )
}

fn field(
    id: &'static str,
    label: &'static str,
    hint: &'static str,
    inputs: Vec<&Entity<InputState>>,
    seed: f64,
    cx: &App,
) -> Div {
    field_with_image(id, label, None, hint, inputs, seed, cx)
}

/// 제목 앞에 재료 그림이 붙는 입력 칸 (기존 `.eclipse-field-title`)
fn field_with_image(
    id: &'static str,
    label: &'static str,
    image: Option<&str>,
    hint: &'static str,
    inputs: Vec<&Entity<InputState>>,
    seed: f64,
    cx: &App,
) -> Div {
    let mut row = div().flex().gap(px(6.));
    for state in inputs {
        row = row.child(div().flex_1().child(evo_input(state, cx)));
    }
    div()
        .flex()
        .flex_col()
        .gap(px(7.))
        .p(px(10.))
        .rounded(px(10.))
        .border_1()
        .border_color(alpha(tw::SLATE_700, 0.55))
        .bg(alpha(tw::SLATE_950, 0.38))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .text_size(px(12.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .children(image.map(|name| eclipse_image(name, 32.)))
                        .child(label),
                )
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
                .text_right()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(if seed > 0.0 {
                    tw::LIME_400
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
    let mut grid = div().grid().grid_cols(2).gap(px(9.)).child(field(
        "enchantScroll",
        "인챈트 주문서",
        "개수 × 단가",
        vec![
            input("enchantScrollCount"),
            input("enchantScrollUnitPriceMan"),
        ],
        scroll,
        cx,
    ));
    for (key, label) in [
        ("enchantAttemptCostMan", "인챈트 시도 비용"),
        ("magicReformCostMan", "매직리폼 비용"),
        ("additionalOptionCostMan", "부가옵션 비용"),
        ("abilityMountCostMan", "어빌리티 장착 비용"),
        ("attributeGrantCostMan", "속성 부여 비용"),
        ("enhancementCostMan", "강화 비용"),
    ] {
        grid = grid.child(field(key, label, "총액", vec![input(key)], man(key), cx));
    }
    evo_card()
        .child(section_title(
            "장비 후처리 비용",
            section_tag("OPTIONAL COSTS"),
        ))
        .child(grid)
}

/// 계산기 카드 (기존 `.card`: 패딩 12, 둥글기 14, 바탕 slate-900 .82, 테두리 slate-700 .78)
fn evo_card() -> Div {
    div()
        .flex()
        .flex_col()
        .p(px(12.))
        .rounded(px(14.))
        .bg(alpha(tw::SLATE_900, 0.82))
        .border_1()
        .border_color(alpha(tw::SLATE_700, 0.78))
        // 기존 `.card` 위쪽 1px 흰 안쪽 줄 .02
        .shadow(vec![crate::theme::css_inset(
            0.,
            1.,
            0.,
            0.,
            tw::WHITE,
            0.02,
        )])
}

/// 카드 제목 줄 (기존 `.section-title`: h2 14px 900 + 오른쪽 11px 800 #475569)
fn section_title(title: &'static str, right: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .mb(px(10.))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_200))
                .child(title),
        )
        .child(right)
}

fn section_tag(text: &'static str) -> Div {
    div()
        .text_size(px(11.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(rgb(tw::SLATE_600))
        .letter_spacing(0.08)
        .child(text)
}

/// 이클립스 재료 그림 칸 (기존 `.eclipse-item-image`: 패딩 3, 테두리 #334155, 바탕 #020617)
fn eclipse_image(name: &str, size: f32) -> Div {
    let path = asset_file(&format!("assets/items/{}", evo::item_image_file(name)));
    div()
        .size(px(size))
        .flex_none()
        .p(px(3.))
        .rounded(px(8.))
        .bg(rgb(0x020617))
        .border_1()
        .border_color(rgb(tw::SLATE_700))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .map(|d| match path {
            Some(p) => d.child(
                img(p)
                    .size_full()
                    .aspect_square()
                    .object_fit(ObjectFit::Contain),
            ),
            None => d.child(icon("package", 15., tw::SLATE_600)),
        })
}

/// 고르기 단추 (기존 `.choice-btn` + 동그란 라디오)
fn radio(
    id: SharedString,
    title: &'static str,
    sub: &'static str,
    on: bool,
    image: Option<&str>,
) -> Stateful<Div> {
    // `input[type=radio]`: 16px, 테두리 2. 고르면 라임 테두리 안에 어두운 고리와 라임 점.
    let dot = div()
        .mt(px(if sub.is_empty() { 0. } else { 1. }))
        .size(px(16.))
        .flex_none()
        .rounded_full()
        .border_2()
        .flex()
        .items_center()
        .justify_center()
        .map(|d| {
            if on {
                d.border_color(rgb(0xa3e635))
                    .bg(rgb(tw::SLATE_900))
                    .shadow(vec![BoxShadow {
                        color: alpha(0xa3e635, 0.34).into(),
                        offset: point(px(0.), px(0.)),
                        blur_radius: px(8.),
                        spread_radius: px(0.),
                        inset: false,
                    }])
                    .child(div().size(px(4.)).rounded_full().bg(rgb(0xa3e635)))
            } else {
                d.border_color(rgb(tw::SLATE_500)).bg(rgb(0x020617))
            }
        });
    let copy = if sub.is_empty() {
        div().child(title)
    } else {
        div()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_200))
                    .child(title),
            )
            .child(
                div()
                    .text_size(px(10.))
                    .line_height(relative(1.35))
                    .text_color(rgb(tw::SLATE_500))
                    .child(sub),
            )
    };
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .flex()
        .gap(px(8.))
        .when(sub.is_empty(), |d| d.items_center())
        .when(!sub.is_empty(), |d| d.items_start())
        .p(px(9.))
        .rounded(px(9.))
        .border_1()
        .text_size(px(12.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .cursor_pointer()
        .when(on, |d| {
            d.text_color(rgb(tw::LIME_200))
                .border_color(alpha(0xa3e635, 0.44))
                .bg(alpha(0x65a30d, 0.16))
        })
        .when(!on, |d| {
            d.text_color(rgb(tw::SLATE_500))
                .border_color(rgb(tw::SLATE_700))
                .bg(rgb(tw::SLATE_900))
                .hover(|s| s.border_color(rgb(tw::SLATE_600)).bg(rgb(0x131d31)))
        })
        .child(dot)
        .child(copy)
        .children(image.map(|name| div().ml_auto().child(eclipse_image(name, 34.))))
}

fn eclipse(view: &EvolutionView, cx: &mut Cx) -> impl IntoElement + use<> {
    let input = |f: EclipseField| &view.eclipse_inputs[&f];
    let man =
        |f: EclipseField| (input_number(input(f).read(cx).value().as_ref()) * 10_000.0).round();
    let base = view.base_type;
    let direct = base == BaseType::DirectEvolution;
    let mut bases = div().grid().grid_cols(3).gap(px(6.));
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
            radio(
                sid("base", b.key()),
                title,
                sub,
                base == b,
                (b == BaseType::FakeArmament).then_some("가짜 달여왕 군단의 무구"),
            )
            .key_click()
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
    let mut seals = div().grid().grid_cols(2).gap(px(6.)).my(px(9.));
    for (m, title) in [
        (SealMethod::SelfMade, "인장 6개 직접 제작"),
        (SealMethod::Proxy, "인장 6개 대리 제작"),
    ] {
        seals = seals.child(
            radio(
                sid("seal", m.key()),
                title,
                "",
                view.seal_method == m,
                Some("가짜 달여왕 군단의 인장"),
            )
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.set_seal_method(m, cx)))
            .test_support(),
        );
    }
    evo_card()
        .flex_none()
        .bg(linear_gradient(
            145.,
            linear_color_stop(alpha(0x713f12, 0.12), 0.),
            linear_color_stop(alpha(tw::SLATE_900, 0.86), 1.),
        ))
        .border_color(alpha(tw::YELLOW_400, 0.22))
        .id("eclipse-card")
        .child(section_title(
            "어비스 → 이클립스 전용 비용",
            section_tag("ECLIPSE"),
        ))
        // 기존 `.field-grid` 안 한 줄 전체 `.field`: 고르기 단추와 도움말
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(9.))
                .child(
                    div()
                        .p(px(10.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(alpha(tw::SLATE_700, 0.55))
                        .bg(alpha(tw::SLATE_950, 0.38))
                        .child(
                            div()
                                .mb(px(7.))
                                .flex()
                                .items_center()
                                .justify_between()
                                .text_size(px(12.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(rgb(tw::SLATE_400))
                                .child("베이스 장비 확보 방식")
                                .child(
                                    div()
                                        .text_size(px(10.))
                                        .text_color(rgb(tw::SLATE_500))
                                        .child("택 1"),
                                ),
                        )
                        .child(bases)
                        .child(
                            div()
                                .id("eclipse-base-help")
                                .mt(px(8.))
                                .text_size(px(10.))
                                .line_height(relative(1.45))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_500))
                                .child(help),
                        ),
                )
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
                        cx,
                    ))
                }),
        )
        .child(seals)
        // 기존 `#seal-self-fields.field-grid`: 두 칸씩, 고정 비용은 한 줄 전체
        .when(!proxy, |c| {
            c.child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap(px(9.))
                    .child(field_with_image(
                        "moonMineral",
                        "달의 광물 비용",
                        Some("가공된 달의 광물"),
                        "총액",
                        vec![input(EclipseField::MoonMineral)],
                        man(EclipseField::MoonMineral),
                        cx,
                    ))
                    .child(field_with_image(
                        "runeStone",
                        "룬의 원석 비용",
                        Some("룬의 원석"),
                        "총액",
                        vec![input(EclipseField::RuneStone)],
                        man(EclipseField::RuneStone),
                        cx,
                    ))
                    // 기존 `.fixed-cost`
                    .child(
                        div()
                            .col_span_full()
                            .flex()
                            .items_center()
                            .justify_between()
                            .p(px(10.))
                            .rounded(px(9.))
                            .border_1()
                            .border_dashed()
                            .border_color(alpha(tw::YELLOW_400, 0.25))
                            .bg(alpha(0x713f12, 0.1))
                            .text_size(px(12.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(rgb(tw::SLATE_400))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(eclipse_image("달의 약초", 32.))
                                    .child("달의 약초 비용"),
                            )
                            .child(
                                div()
                                    .font_weight(FontWeight::BLACK)
                                    .child("6억 5,000만 시드 · 고정"),
                            ),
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
                cx,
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
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(9.))
        .px(px(14.))
        .py(px(12.))
        .border_t_1()
        .border_color(rgb(tw::SLATE_800))
        .bg(alpha(tw::SLATE_900, 0.96))
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(note("TOTAL ESTIMATED COST").letter_spacing(0.08))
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
                                .text_size(px(26.))
                                .line_height(relative(1.2))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::LIME_400))
                                .child(format!("{} 시드", evo::format_seed(r.total_seed)))
                                .test_support(),
                        )
                        .when(r.total_elso > 0.0, |d| {
                            d.child(
                                div()
                                    .id("total-elso")
                                    .text_size(px(12.))
                                    .text_color(rgb(tw::PURPLE_400))
                                    .child(format!("+ {} 엘소", js_locale_digits(r.total_elso, 0)))
                                    .test_support(),
                            )
                        }),
                ),
        )
        .when_some(editing_title, |c, title| {
            c.child(
                // 기존 `.editing-status`: 라임 칸, 빛나는 점, 제목은 굵은 흰 글
                div()
                    .id("editing-status")
                    .flex()
                    .items_center()
                    .gap(px(7.))
                    .px(px(10.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(alpha(0xa3e635, 0.32))
                    .bg(alpha(0x65a30d, 0.12))
                    .text_size(px(11.))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(rgb(0xd9f99d))
                    .child(
                        div()
                            .flex_none()
                            .size(px(7.))
                            .rounded_full()
                            .bg(rgb(0xa3e635))
                            .shadow(vec![BoxShadow {
                                color: alpha(0xa3e635, 0.7).into(),
                                offset: point(px(0.), px(0.)),
                                blur_radius: px(8.),
                                spread_radius: px(0.),
                                inset: false,
                            }]),
                    )
                    .child(
                        div().min_w_0().child(
                            div()
                                .flex()
                                .flex_wrap()
                                .child(
                                    div()
                                        .font_weight(FontWeight::BLACK)
                                        .text_color(rgb(0xf8fafc))
                                        .child(format!("'{title}'")),
                                )
                                .child("\u{a0}이력을 수정 중입니다."),
                        ),
                    )
                    .test_support(),
            )
        })
        .child(
            div()
                .flex()
                .gap(px(6.))
                .items_center()
                .child(
                    div()
                        .flex_1()
                        .child(input_height(evo_input(&view.title, cx), 38.)),
                )
                .when(view.editing.is_some(), |d| {
                    d.child(
                        button("cancel-edit", "수정 취소", false)
                            .key_click()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.cancel_editing(window, cx)),
                            )
                            .test_support(),
                    )
                })
                .child(
                    div()
                        .id("save-history")
                        .px(px(13.))
                        .py(px(10.))
                        .rounded(px(8.))
                        .bg(rgb(tw::LIME_400))
                        .hover(|s| s.bg(rgb(0xbef264)))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(0x172103))
                        .child(if view.editing.is_some() {
                            "계산 이력 변경 저장"
                        } else {
                            "계산 이력 저장"
                        })
                        .key_click()
                        .on_click(cx.listener(|this, _, window, cx| this.save_history(window, cx)))
                        .test_support(),
                ),
        )
}

/// 기존 `.tier-select`: 둥글기 8, slate-700 테두리, #111c2e→#0b1322 바탕, #d9f99d 14px 900.
/// 올리면 #4d6334 테두리·#132033 바탕, 펼치면 라임 테두리.
fn tier_select(d: Stateful<Div>, open: bool) -> Stateful<Div> {
    d.rounded(px(8.))
        .border_color(if open {
            alpha(0xa3e635, 0.65)
        } else {
            rgb(tw::SLATE_700)
        })
        .bg(linear_gradient(
            180.,
            linear_color_stop(rgb(0x111c2e), 0.),
            linear_color_stop(rgb(0x0b1322), 1.),
        ))
        .text_size(px(14.))
        .font_weight(FontWeight::BLACK)
        .hover(|s| s.border_color(rgb(0x4d6334)).bg(rgb(0x132033)))
}

fn history(view: &EvolutionView, narrow: bool, cx: &mut Cx) -> Div {
    let records = view.ordered_records();
    let mut list = div()
        .id("history-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::EVOLUTION)
        .flex()
        .flex_col()
        .gap(px(7.));
    if records.is_empty() {
        list = list.child(
            // 기존 `.empty-state`: 가운데, 최소 높이 150, 12px 800, slate-500
            div()
                .flex_shrink_0()
                .min_h(px(150.))
                .p(px(24.))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .text_center()
                .text_size(px(12.))
                .line_height(relative(1.5))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(tw::SLATE_500))
                .child("저장된 계산 이력이 없습니다.")
                .child("제목과 함께 현재 계산값을 저장해 보세요."),
        );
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
        // 기존 `.history-card` (`.editing`이면 라임 테두리·빛)
        let small_button = |id: SharedString, label: &'static str| {
            div()
                .id(id)
                .px(px(8.))
                .py(px(5.))
                .rounded(px(6.))
                .bg(rgb(tw::SLATE_800))
                .text_size(px(10.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_400))
                .cursor_pointer()
                .child(label)
        };
        list = list.child(
            div()
                .id(sid("history", &r.id))
                .p(px(11.))
                .rounded(px(11.))
                .border_1()
                .when(editing, |d| {
                    d.border_color(alpha(0xa3e635, 0.72))
                        .bg(alpha(0x65a30d, 0.1))
                        .shadow(vec![
                            BoxShadow {
                                color: alpha(0xa3e635, 0.12).into(),
                                offset: point(px(0.), px(0.)),
                                blur_radius: px(0.),
                                spread_radius: px(1.),
                                inset: false,
                            },
                            BoxShadow {
                                color: alpha(0x65a30d, 0.08).into(),
                                offset: point(px(0.), px(0.)),
                                blur_radius: px(18.),
                                spread_radius: px(0.),
                                inset: false,
                            },
                        ])
                })
                .when(!editing, |d| {
                    d.border_color(rgb(tw::SLATE_800))
                        .bg(alpha(tw::SLATE_900, 0.72))
                })
                .flex()
                .flex_col()
                .child(
                    div()
                        .flex()
                        .items_start()
                        .justify_between()
                        .gap(px(8.))
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(13.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(tw::SLATE_200))
                                .child(r.title.clone()),
                        )
                        .when(editing, |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .px(px(6.))
                                    .py(px(3.))
                                    .rounded(px(5.))
                                    .bg(rgb(0xa3e635))
                                    .text_size(px(9.))
                                    .font_weight(FontWeight::BLACK)
                                    .text_color(rgb(0x172103))
                                    .child("수정 중"),
                            )
                        }),
                )
                .child(
                    div()
                        .mt(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .min_w_0()
                        .child(
                            div()
                                .flex_none()
                                .px(px(7.))
                                .py(px(3.))
                                .rounded(px(6.))
                                .border_1()
                                .border_color(alpha(0xa3e635, 0.3))
                                .bg(alpha(0x65a30d, 0.14))
                                .text_size(px(10.))
                                .font_weight(FontWeight::BLACK)
                                .text_color(rgb(0xd9f99d))
                                .child(part),
                        )
                        .child(
                            div()
                                .min_w_0()
                                .text_size(px(12.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(rgb(0x84cc16))
                                .child(format!(
                                    "{} → {}",
                                    r.selection.from_label, r.selection.to_label
                                )),
                        ),
                )
                .when(r.eclipse.enabled, |d| {
                    d.child(
                        div()
                            .mt(px(5.))
                            .text_size(px(10.))
                            .font_weight(FontWeight::EXTRA_BOLD)
                            .text_color(rgb(0xd6a94e))
                            .child(format!("베이스: {}", r.eclipse.base_type.label())),
                    )
                })
                .child(
                    div()
                        .mt(px(8.))
                        .text_size(px(19.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(0xf8fafc))
                        .child(format!("{} 시드", evo::format_seed(r.result.total_seed))),
                )
                .when(r.result.total_elso > 0.0, |d| {
                    d.child(
                        div()
                            .mt(px(3.))
                            .text_size(px(11.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(0xc084fc))
                            .child(format!(
                                "+ {} 엘소",
                                js_locale_digits(r.result.total_elso, 0)
                            )),
                    )
                })
                .child(
                    div()
                        .mt(px(9.))
                        .flex()
                        .justify_between()
                        .items_center()
                        .text_size(px(10.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(time)
                        .child(
                            div()
                                .flex()
                                .gap(px(5.))
                                .child(
                                    small_button(sid("edit", &r.id), "수정")
                                        .key_click()
                                        .on_click(cx.listener(move |this, _, window, cx| {
                                            this.edit_history(&edit_id, window, cx)
                                        }))
                                        .test_support(),
                                )
                                .child(
                                    small_button(sid("delete", &r.id), "삭제")
                                        .key_click()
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
    // 기존 `.app-shell`: 오른쪽 330px, 820px 이하면 285px
    div()
        .w(px(if narrow { 285. } else { 330. }))
        .flex_none()
        .h_full()
        .flex()
        .flex_col()
        .border_l_1()
        .border_color(rgb(tw::SLATE_800))
        .bg(alpha(tw::SLATE_950, 0.72))
        .child(
            div()
                .flex_none()
                .p(px(15.))
                .border_b_1()
                .border_color(rgb(tw::SLATE_800))
                .text_size(px(16.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(0xf8fafc))
                .child("계산 이력")
                .child(
                    div()
                        .mt(px(5.))
                        .text_size(px(11.))
                        .line_height(relative(1.4))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .child("계산 당시 모든 단가와 선택값을 함께 저장합니다."),
                ),
        )
        .child(list.p(px(10.)))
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
                                    .key_click()
                                    .on_click(cx.listener(|this, _, _, cx| this.confirm_cancel(cx)))
                                    .test_support(),
                            )
                            .child(
                                button("dialog-ok", "확인", true)
                                    .key_click()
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

pub fn render(view: &mut EvolutionView, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    crate::widgets::note_focus(window, cx);
    let narrow = f32::from(window.viewport_size().width) <= 820.;
    let scroll = div()
        .id("evolution-main")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&view.main_scroll)
        .scrollbar_for(&view.main_scroll, Tone::EVOLUTION)
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(14.))
        .child(materials(view, narrow, cx).flex_none())
        .child(extras(view, cx).flex_none())
        .when(view.eclipse_included(), |d| d.child(eclipse(view, cx)));
    let main = div()
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .flex_col()
        .child(selector(view, narrow, cx))
        .child(scroll)
        .when_some(view.message.clone(), |d, text| {
            d.child(
                div()
                    .id("message")
                    .flex_none()
                    .px(px(14.))
                    .py(px(6.))
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400))
                    .child(text)
                    .test_support(),
            )
        })
        .child(footer(view, cx));
    let aside = history(view, narrow, cx);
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
