//! 환경 설정 › HUD › 오늘의 요약 HUD 세부 설정 (기존 `#today-summary-hud-settings-card`).
//!
//! - HUD 표시·접힌 상태(Ctrl+Shift+Y와 같은 값), 불투명도 20~100%(5%씩), 게임 창 왼쪽 위 기준 자리를 바꾸는 즉시 저장한다.
//! - 자리는 -2000~2000이고 HUD를 끌어 옮기면 칸도 따라 바뀐다. "기본 위치"는 (0, 200)이다.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::json;
use tw_core::RelativePosition;
use tw_core::today_display::{
    COLLAPSED_KEY, OPACITY_KEY, OPACITY_RANGE, POSITION_LIMIT, SHOW_KEY, opacity_percent,
};

use crate::app_settings::AppSettings;
use crate::device_settings::DeviceSettings;
use crate::features::today_summary::{DEFAULT_POSITION, ID};
use crate::theme::tw;
use crate::widgets::{RangeBar, button, heading, note, switch};

pub struct TodaySummaryEditor {
    /// 가로·세로 자리
    pub inputs: [Entity<InputState>; 2],
    pub error: Option<SharedString>,
    _subscriptions: Vec<Subscription>,
}

type Cx<'a> = Context<'a, TodaySummaryEditor>;

/// 지금 자리 (가로, 세로)
fn position(cx: &App) -> [i32; 2] {
    let p = AppSettings::try_get(cx)
        .and_then(|s| s.positions.get(ID.0).copied())
        .unwrap_or(DEFAULT_POSITION);
    [p.offset_x, p.offset_y]
}

impl TodaySummaryEditor {
    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        let now = position(cx);
        // 기존 `#today-summary-pos-left·top min=-2000 max=2000 step=5`
        let inputs = now.map(|v| {
            let state = cx.new(|cx| {
                let mut s = InputState::new(window, cx);
                s.set_value(v.to_string(), window, cx);
                s
            });
            crate::widgets::number_keys::numeric(
                state,
                crate::widgets::number_keys::Range::new(Some(-2000.), Some(2000.), 5.),
                cx,
            )
        });
        let mut subscriptions = vec![cx.observe_global::<DeviceSettings>(|_, cx| cx.notify())];
        if cx.has_global::<AppSettings>() {
            subscriptions.push(cx.observe_global_in::<AppSettings>(window, Self::show_position));
        }
        for input in &inputs {
            subscriptions.push(
                cx.subscribe_in(input, window, |this, _, e, window, cx| match e {
                    InputEvent::Change => this.typed(cx),
                    // 숫자가 아닌 글은 저장한 값으로 되돌린다.
                    InputEvent::Blur => this.show_position(window, cx),
                    _ => {}
                }),
            );
        }
        Self {
            inputs,
            error: None,
            _subscriptions: subscriptions,
        }
    }

    /// 칸에 저장한 자리를 보인다. 입력 중인 칸은 두었다가 벗어날 때 맞춘다.
    fn show_position(&mut self, window: &mut Window, cx: &mut Cx) {
        for (input, v) in self.inputs.iter().zip(position(cx)) {
            let focused = input.focus_handle(cx).is_focused(window);
            if !focused && input.read(cx).value() != v.to_string().as_str() {
                input.update(cx, |s, cx| s.set_value(v.to_string(), window, cx));
            }
        }
    }

    fn typed(&mut self, cx: &mut Cx) {
        let mut next = position(cx);
        for (input, v) in self.inputs.iter().zip(&mut next) {
            if let Ok(n) = input.read(cx).value().trim().parse::<i32>() {
                *v = n.clamp(-POSITION_LIMIT, POSITION_LIMIT);
            }
        }
        if next != position(cx) {
            self.move_to(Some(next), cx);
        }
    }

    /// HUD를 옮긴다 (`None`이면 기본 위치).
    pub fn move_to(&mut self, at: Option<[i32; 2]>, cx: &mut Cx) {
        if !cx.has_global::<AppSettings>() {
            return;
        }
        // 따라가기를 끈 동안 쓰는 화면 위치는 새 자리로 다시 정하게 한다.
        crate::overlay::forget_fixed_position(cx, ID.0);
        AppSettings::update(cx, |s| match at {
            Some([x, y]) => {
                s.positions.insert(
                    ID.0.to_string(),
                    RelativePosition::new(DEFAULT_POSITION.corner, x, y),
                );
            }
            None => {
                s.positions.remove(ID.0);
            }
        });
        cx.notify();
    }

    fn set(&mut self, key: &str, value: serde_json::Value, cx: &mut Cx) {
        self.error = DeviceSettings::set(cx, key, Some(value))
            .err()
            .map(Into::into);
        cx.notify();
    }

    fn toggle(&mut self, key: &'static str, cx: &mut Cx) {
        let on = is_on(key, cx);
        self.set(key, json!(!on), cx);
    }

    pub fn set_opacity(&mut self, percent: f64, cx: &mut Cx) {
        let percent = (percent.round() as i32).clamp(OPACITY_RANGE.0, OPACITY_RANGE.1);
        self.set(OPACITY_KEY, json!(f64::from(percent) / 100.), cx);
    }
}

/// 표시·접힘은 둘 다 기본이 켬이다.
fn is_on(key: &str, cx: &App) -> bool {
    DeviceSettings::get(cx, key).and_then(|v| v.as_bool()) != Some(false)
}

fn row(label: &'static str, help: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(div().text_size(px(12.)).child(label))
                .when(!help.is_empty(), |d| d.child(note(help))),
        )
        .child(control)
}

impl Render for TodaySummaryEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let percent = opacity_percent(DeviceSettings::get(cx, OPACITY_KEY).as_ref());
        let field = |label: &'static str, input: &Entity<InputState>| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .child(label)
                .child(div().w(px(90.)).child(Input::new(input).no_menu()))
                .child(div().text_color(rgb(tw::SLATE_500)).child("px"))
        };
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(super::TODAY_SECTION))
            .child(note(
                "게임 화면에 노출되는 오늘의 모험/숙제 요약 HUD의 표시 상태와 고정 좌표를 설정합니다.",
            ))
            .child(row(
                "HUD 표시",
                "게임 화면에 오늘의 요약을 켭니다.",
                switch("today-show".into(), is_on(SHOW_KEY, cx), true)
                    .key_click().on_click(cx.listener(|this, _, _, cx| this.toggle(SHOW_KEY, cx)))
                    .test_support(),
            ))
            .child(row(
                "접힌 상태로 표시",
                "제목/날짜만 남기고 접습니다.",
                switch("today-collapsed".into(), is_on(COLLAPSED_KEY, cx), true)
                    .key_click().on_click(cx.listener(|this, _, _, cx| this.toggle(COLLAPSED_KEY, cx)))
                    .test_support(),
            ))
            .child(row(
                "HUD 기본 불투명도",
                "",
                RangeBar::new(
                    "range-today-opacity",
                    f64::from(percent),
                    (f64::from(OPACITY_RANGE.0), f64::from(OPACITY_RANGE.1), 5.),
                    {
                        let view = cx.entity();
                        move |v, _, cx| view.update(cx, |this, cx| this.set_opacity(v, cx))
                    },
                )
                .text(|v| format!("{v}%")),
            ))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_200))
                    .child("HUD 표시 위치 (오버레이 기준)"),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.))
                    .child(field("가로 좌표 (Left)", &self.inputs[0]))
                    .child(field("세로 좌표 (Top)", &self.inputs[1])),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    // 적는 대로 이미 옮기지만, 기존처럼 눌러서 확인하는 단추를 둔다.
                    .child(
                        button("today-position-apply", "설정 즉시 적용", true)
                            .key_click().on_click(cx.listener(|this, _, _, cx| this.typed(cx)))
                            .test_support(),
                    )
                    .child(
                        button("today-position-reset", "기본 위치", false)
                            .key_click().on_click(cx.listener(|this, _, _, cx| this.move_to(None, cx)))
                            .test_support(),
                    ),
            )
            .child(note(
                "* 기본 위치는 (0, 200)입니다. 표시/숨김 단축키는 단축키 설정에서 변경할 수 있습니다.",
            ))
            .children(self.error.clone().map(|e| {
                div()
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400))
                    .child(e)
            }))
    }
}
