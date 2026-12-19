//! 측정·알림 설정 탭.

use crate::widgets::KeyClick as _;
use gpui_kit::*;
use serde_json::Value;

use super::{ACCENT, XpDetailView};
use crate::features::field_rows::{self as rows, FieldHost as _};
use crate::features::{settings, xp_widget};
use crate::theme::{alpha, tw};
use crate::widgets::{Select, colored_switch, icon};
use crate::window_look::HOVER_CURSOR;

type Cx<'a> = Context<'a, XpDetailView>;

/// 경험의 정수 알림 묶음의 순서
pub const ESSENCE_INDEX: usize = 2;

const IDLE: [(i64, &str); 6] = [
    (30, "30초"),
    (60, "60초"),
    (90, "90초"),
    (120, "2분"),
    (180, "3분"),
    (300, "5분"),
];
const DROP: [(i64, &str); 5] = [
    (10, "10% 감소"),
    (20, "20% 감소"),
    (30, "30% 감소"),
    (40, "40% 감소"),
    (50, "50% 감소"),
];
const MINIMUM: [(i64, &str); 7] = [
    (0, "제한 없음"),
    (500_000, "50만 이상"),
    (1_000_000, "100만 이상"),
    (2_000_000, "200만 이상 (권장)"),
    (3_000_000, "300만 이상"),
    (5_000_000, "500만 이상"),
    (10_000_000, "1,000만 이상"),
];

pub fn open_overlay_settings(cx: &mut App) {
    settings::open_hud_position("display:game-overlay", cx);
}

/// 원본 묶음 (`.settings-section`)
fn section(name: &str, title: &'static str) -> Div {
    super::card()
        .gap(px(12.))
        .child(rows::section_label(name, title, ACCENT))
}

fn line() -> Div {
    div()
        .pb(px(12.))
        .border_b_1()
        .border_color(crate::theme::border_subtle())
}

/// 이 칸을 쓸 수 있게 하는 켜기 칸
fn parent_toggle(key: &str) -> Option<&'static str> {
    match key {
        "xpAutoPauseSeconds" => Some("xpAutoPauseEnabled"),
        "xpEfficiencyDropPercent" | "xpEfficiencyMinAmount" => Some("xpEfficiencyAlertEnabled"),
        _ => None,
    }
}

/// 정해진 값 중 하나. 목록에 없는 값이 저장돼 있으면 그 값을 그대로 보인다.
fn choice(
    view: &XpDetailView,
    key: &'static str,
    width: f32,
    unit: &str,
    options: &'static [(i64, &'static str)],
    cx: &mut Cx,
) -> Select {
    let current = view.fields.number(key, cx) as i64;
    // 기존: 휴식 자동 감지·경험치 감소 감지를 끄면 딸린 칸도 쓸 수 없다
    // (`xp-idle-seconds`, `xp-efficiency-percent`·`xp-efficiency-min-amount`의 `disabled`).
    let parent_off = parent_toggle(key)
        .is_some_and(|parent| view.fields.value(parent, cx) == Value::Bool(false));
    let mut select = Select::new(SharedString::from(format!("select-{key}")))
        .width(width)
        .color(ACCENT)
        .disabled(!view.fields.editable(key) || parent_off)
        .placeholder(format!(
            "{}{unit}",
            tw_core::xp_display::js_locale_number(current as f64)
        ));
    for &(value, label) in options {
        select = select.option(
            SharedString::from(format!("{key}-{value}")),
            label,
            value == current,
            cx.listener(move |v, _, _, cx| {
                v.fields().set(key, Value::from(value), cx);
                cx.notify();
            }),
        );
    }
    select
}

fn audio(
    view: &XpDetailView,
    sound: &'static str,
    volume: &'static str,
    label: &'static str,
    cx: &mut Cx,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(rows::sound(
            &view.fields,
            sound,
            volume,
            (ACCENT, ACCENT),
            label,
            cx,
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child(icon("volume-2", 14., tw::SLATE_400))
                .child("음량")
                .child(rows::volume(&view.fields, volume, 220., cx)),
        )
}

fn link(id: &'static str, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .w_full()
        .flex()
        .justify_center()
        .p(px(8.))
        .rounded(px(12.))
        .border_1()
        .border_color(crate::theme::border_subtle())
        .bg(alpha(ACCENT, 0.12))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(ACCENT))
        .cursor(HOVER_CURSOR)
        .hover(|s| s.bg(alpha(ACCENT, 0.2)))
        .child(label)
}

fn ignore_negative(view: &XpDetailView, cx: &mut Cx) -> impl IntoElement + use<> {
    const KEY: &str = "ignoreNegativeXp";
    let on = view.fields.raw(KEY) != Some(&Value::Bool(false));
    colored_switch(
        "toggle-ignoreNegativeXp".into(),
        on,
        view.fields.editable(KEY),
        ACCENT,
    )
    .key_click()
    .on_click(cx.listener(move |v, _, _, cx| {
        v.fields().set(KEY, Value::Bool(!on), cx);
        cx.notify();
    }))
    .test_support()
}

pub fn sections(view: &XpDetailView, lit: bool, cx: &mut Cx) -> Vec<AnyElement> {
    let f = &view.fields;
    let shown = xp_widget::wanted(cx);
    let measure = section("timer", "자동 측정")
        .child(line().child(rows::row(
            "경험치 세션 자동 시작",
            "앱 실행 시 경험치 측정을 자동으로 시작합니다.",
            rows::toggle(f, "xpAutoStart", ACCENT, cx),
        )))
        .child(line().child(rows::row(
            "휴식 자동 감지",
            "쉬는 시간을 제외하고, 획득이 이어지면 자동 재개",
            rows::toggle(f, "xpAutoPauseEnabled", ACCENT, cx),
        )))
        .child(line().child(rows::row(
            "경험치 미획득 시간",
            "",
            choice(view, "xpAutoPauseSeconds", 108., "초", &IDLE, cx),
        )))
        .child(rows::row(
            "경험치 감소 무시",
            "경험치 판매 시 합계에서 제외",
            ignore_negative(view, cx),
        ));
    let efficiency = section("bell-ring", "경험치 감소 알림")
        .child(line().child(rows::row(
            "경험치 감소 감지",
            "최근 5분의 1회당 평균과 비교",
            rows::toggle(f, "xpEfficiencyAlertEnabled", ACCENT, cx),
        )))
        .child(line().child(rows::row(
            "평균보다 낮아지면",
            "",
            choice(view, "xpEfficiencyDropPercent", 108., "%", &DROP, cx),
        )))
        .child(line().child(rows::row(
            "알림 최소 기준",
            "",
            choice(view, "xpEfficiencyMinAmount", 150., "", &MINIMUM, cx),
        )))
        .child(audio(
            view,
            "xpEfficiencyAlertSound",
            "xpEfficiencyAlertVolume",
            "경험치 감소 확인",
            cx,
        ))
        .child(
            div()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child("3회 연속 감소 시 알리고, 60초간 반복 알림을 쉽니다. 단일 획득이나 사냥터 평균이 최소 기준 미만인 경우 감지에서 제외합니다."),
        );
    let essence = section("bell-ring", "경험의 정수 버프 알림")
        .child(line().child(rows::row(
            "경험의 정수 버프 미감지 알림 활성화",
            "자동 교환이 감지되지 않으면 버프를 확인하도록 알립니다.",
            rows::toggle(f, "essenceAlertEnabled", ACCENT, cx),
        )))
        .child(audio(
            view,
            "essenceAlertSound",
            "essenceAlertVolume",
            "경험의 정수 버프 확인",
            cx,
        ));
    let display = section("monitor", "표시 설정")
        .child(
            line().child(rows::row(
                "경험치 HUD 표시",
                "게임 화면 오버레이 여부",
                colored_switch("toggle-show".into(), shown, true, ACCENT)
                    .key_click()
                    .on_click(cx.listener(|v, _, _, cx| v.toggle_widget(cx)))
                    .test_support(),
            )),
        )
        .child(rows::section_label("move", "HUD 위치", ACCENT))
        .child(rows::position(xp_widget::ID, cx))
        .child(
            link("apply-pos", "위치 즉시 적용")
                .key_click()
                .on_click(|_, _, cx| rows::reapply_position(xp_widget::ID, cx))
                .test_support(),
        )
        .child(
            link("open-overlay", "게임 오버레이 위치 및 표시 설정으로 이동")
                .key_click()
                .on_click(|_, _, cx| open_overlay_settings(cx))
                .test_support(),
        );
    vec![
        measure.into_any_element(),
        efficiency.into_any_element(),
        crate::highlight::paint(essence, lit, tw::BLUE_500).into_any_element(),
        display.into_any_element(),
    ]
}
