//! 에타 계산기 창 그리기.

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::InputState;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::eta_calc::{Days, MATERIALS, Need, Plan, SOURCES, max_damage};
use tw_core::tools::locale;

use super::EtaCalcView;
use crate::features::pictures;
use crate::theme::{alpha, tw};
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::widgets::{FocusAccent as _, KeyClick as _, check_mark, input_height, tool_input};
use crate::window_frame::{framed, window_header};

type Cx<'a> = Context<'a, EtaCalcView>;

/// 바로 고르는 목표 레벨
const TARGETS: [u64; 6] = [21, 41, 61, 81, 91, 100];
const NAME: f32 = 170.;
const NUMBER: f32 = 84.;
const OWNED: f32 = 92.;

fn number(n: u64) -> String {
    locale(n as f64)
}

/// `316만`
fn man(n: u64) -> String {
    format!("{}만", number(n / 10_000))
}

fn caption(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .child(text.into())
}

fn chip(id: SharedString, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(6.))
        .rounded(px(8.))
        .border_1()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .map(|d| {
            if on {
                d.bg(alpha(tw::VIOLET_400, 0.12))
                    .border_color(alpha(tw::VIOLET_400, 0.5))
                    .text_color(rgb(tw::VIOLET_300))
            } else {
                d.bg(alpha(tw::SLATE_900, 0.6))
                    .border_color(rgb(tw::SLATE_700))
                    .text_color(rgb(tw::SLATE_400))
                    .hover(|s| s.text_color(rgb(tw::SLATE_300)))
            }
        })
}

fn input(state: &Entity<InputState>, width: f32, cx: &App) -> Div {
    div().w(px(width)).flex_none().child(
        input_height(tool_input(state).small(), 28.)
            .bg(alpha(tw::BLACK, 0.4))
            .border_color(alpha(tw::SLATE_700, 0.8))
            .text_color(rgb(tw::VIOLET_300))
            .text_right()
            .focus_accent(state, rgb(tw::VIOLET_500), cx),
    )
}

fn inputs(view: &EtaCalcView, cx: &mut Cx) -> Div {
    let mut targets = div().flex().gap(px(4.));
    for to in TARGETS {
        targets = targets.child(
            chip(format!("target-{to}").into(), view.form.to == to)
                .child(to.to_string())
                .key_click()
                .on_click(cx.listener(move |this, _, window, cx| this.set_target(to, window, cx)))
                .test_support(),
        );
    }
    let mut sources = div().flex().flex_wrap().gap(px(6.));
    for (i, source) in SOURCES.iter().enumerate() {
        let on = view.form.sources[i];
        sources = sources.child(
            chip(format!("source-{}", source.key).into(), on)
                .child(check_mark(on, 14., tw::VIOLET_500))
                .child(source.name)
                .when(source.tp > 0, |d| {
                    d.child(
                        div()
                            .text_color(rgb(tw::SLATE_500))
                            .child(format!("하루 {} TP", number(source.tp))),
                    )
                })
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_source(i, cx)))
                .test_support(),
        );
    }
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(caption("현재 레벨"))
                .child(input(&view.from, 60., cx))
                .child(caption("목표 레벨").ml(px(8.)))
                .child(input(&view.to, 60., cx))
                .child(div().flex_1())
                .child(targets),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .child(caption("재료를 얻는 곳"))
                .child(sources),
        )
}

fn tile(
    id: &'static str,
    picture: Option<&'static str>,
    label: &'static str,
    value: String,
    sub: String,
    color: u32,
) -> impl IntoElement {
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .gap(px(4.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_900, 0.8))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.07))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(18.))
                .children(picture.and_then(|p| pictures::picture(p, 18., 18.)))
                .child(caption(label)),
        )
        .child(
            div()
                .id(id)
                .truncate()
                .text_size(px(18.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(value)
                .test_support(),
        )
        .child(
            div()
                .truncate()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_500))
                .child(sub),
        )
}

fn summary(view: &EtaCalcView, plan: &Plan) -> Div {
    let days = match plan.days {
        Some(0) => "바로 가능".to_string(),
        Some(n) => format!("{}일", number(n)),
        None => "알 수 없음".into(),
    };
    let tp = match (plan.days, plan.tp) {
        (None, _) => "얻는 곳을 골라 주세요".to_string(),
        (_, Some(tp)) if tp > 0 => format!("TP {} 사용", number(tp)),
        _ => "라피스와 젬마 기준".into(),
    };
    let damage = |level| man(max_damage(level).unwrap_or(0));
    div()
        .flex_none()
        .flex()
        .gap(px(10.))
        .child(tile("days", None, "걸리는 날", days, tp, tw::VIOLET_300))
        .child(tile(
            "seed",
            Some("eta/seed.png"),
            "시드",
            format!("{}억", number(plan.seed)),
            "레벨업 비용".into(),
            tw::AMBER_300,
        ))
        .child(tile(
            "exp",
            None,
            "경험치",
            format!("{}억", number(plan.exp)),
            format!("{} → {}레벨", view.form.from, view.form.to),
            tw::SLATE_100,
        ))
        .child(tile(
            "max-damage",
            None,
            "최대 대미지",
            damage(view.form.to),
            format!("지금 {}", damage(view.form.from)),
            tw::SLATE_100,
        ))
}

fn cell(width: f32) -> Div {
    div().w(px(width)).flex_none().text_right()
}

fn material_row(view: &EtaCalcView, need: &Need, cx: &App) -> impl IntoElement + use<> {
    let key = need.material.key;
    let at = MATERIALS.iter().position(|m| m.key == key).unwrap_or(0);
    let (days, color) = match need.days {
        Days::Done => ("모두 있음".to_string(), tw::EMERALD_400),
        Days::Take(n) => (format!("{}일", number(n)), tw::VIOLET_300),
        Days::NoSource => ("얻는 곳 없음".into(), tw::AMBER_400),
        Days::Unknown => ("셈 안 함".into(), tw::SLATE_500),
    };
    let levels = need.levels.map(|(first, last)| {
        if first == last {
            format!("{first}레벨")
        } else {
            format!("{first}~{last}레벨")
        }
    });
    div()
        .id(SharedString::from(format!("need-{key}")))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .h(px(48.))
        .px(px(12.))
        .rounded(px(8.))
        .bg(alpha(tw::SLATE_900, 0.5))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .child(div().size(px(32.)).flex_none().children(pictures::picture(
            &format!("eta/{key}.png"),
            32.,
            32.,
        )))
        .child(
            div()
                .w(px(NAME))
                .flex_none()
                .flex()
                .flex_col()
                .text_color(rgb(tw::SLATE_100))
                .child(need.material.name)
                .children(levels.map(|t| {
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::NORMAL)
                        .text_color(rgb(tw::SLATE_500))
                        .child(t)
                })),
        )
        .child(
            cell(NUMBER)
                .text_color(rgb(tw::SLATE_300))
                .child(number(need.total)),
        )
        .child(input(&view.owned[at], OWNED, cx))
        .child(
            cell(NUMBER)
                .text_color(rgb(tw::SLATE_100))
                .child(number(need.left)),
        )
        .child(
            div()
                .id(SharedString::from(format!("days-{key}")))
                .flex_1()
                .min_w_0()
                .truncate()
                .text_right()
                .text_color(rgb(color))
                .child(days)
                .test_support(),
        )
        .test_support()
}

fn materials(view: &EtaCalcView, plan: &Plan, cx: &App) -> Div {
    let head = div()
        .flex_none()
        .flex()
        .gap(px(10.))
        .px(px(13.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_500))
        .child(div().w(px(42. + NAME)).flex_none().child("재료"))
        .child(cell(NUMBER).child("필요"))
        .child(cell(OWNED).child("가진 것"))
        .child(cell(NUMBER).child("남은 것"))
        .child(div().flex_1().text_right().child("모으는 날"));
    let mut list = div().flex().flex_col().gap(px(6.));
    for need in &plan.needs {
        list = list.child(material_row(view, need, cx));
    }
    div().flex().flex_col().gap(px(8.)).child(head).child(list)
}

pub fn render(view: &EtaCalcView, cx: &mut Cx) -> impl IntoElement {
    let controls = inputs(view, cx);
    let mut content = div()
        .id("eta-content")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::FAINT_4)
        .flex()
        .flex_col()
        .gap(px(14.))
        .p(px(16.));
    content = match view.plan(cx) {
        Ok(plan) => content
            .child(summary(view, &plan))
            .child(materials(view, &plan, cx))
            .child(
                div()
                    .flex_none()
                    .text_size(px(12.))
                    .line_height(relative(1.6))
                    .text_color(rgb(tw::SLATE_500))
                    .child(
                        "경험의 정수, 에오니스 라피스, 시든 꽃, 설계자의 반지는 하루에 얻는 양이 \
                         정해져 있지 않아 걸리는 날에 넣지 않았습니다. 수치는 참고용입니다.",
                    ),
            ),
        Err(text) => content.child(
            div()
                .id("warning")
                .flex_none()
                .p(px(12.))
                .rounded(px(8.))
                .bg(alpha(tw::AMBER_400, 0.1))
                .border_1()
                .border_color(alpha(tw::AMBER_400, 0.25))
                .text_size(px(13.))
                .text_color(rgb(tw::AMBER_300))
                .child(text)
                .test_support(),
        ),
    };
    let body = div()
        .id("eta-calculator")
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::window_bg())
        .text_color(crate::theme::text_primary())
        .children(crate::profile_tools::context_line(cx))
        .child(controls)
        .children(view.message.clone().map(|text| {
            div()
                .id("message")
                .flex_none()
                .px(px(16.))
                .pt(px(8.))
                .text_size(px(12.))
                .text_color(rgb(tw::RED_400))
                .child(text)
                .test_support()
        }))
        .child(content);
    framed(
        window_header("gem", tw::VIOLET_500, tw::VIOLET_400, "에타 계산기")
            .sub("목표 레벨까지 필요한 재료와 날"),
        body,
    )
}
