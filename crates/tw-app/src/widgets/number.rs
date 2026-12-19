//! 원본의 `input type=number`처럼 직접 적거나 위·아래 화살표로 바꾸는 숫자 칸.
//!
//! 적은 값은 Enter를 누르거나 칸을 벗어날 때 범위에 맞춰 한 번 알린다.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use std::rc::Rc;

use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::icon;
use super::slider::snap;
use crate::theme::{alpha, tw};

type Commit = Rc<dyn Fn(f64, &mut Window, &mut App)>;

#[derive(IntoElement)]
pub struct NumberBox {
    key: SharedString,
    value: f64,
    range: (f64, f64, f64),
    unit: SharedString,
    width: f32,
    disabled: bool,
    commit: Commit,
}

struct NumberState {
    input: Entity<InputState>,
    /// 칸에 마지막으로 적어 둔 바깥 값
    shown: f64,
    range: (f64, f64, f64),
    commit: Commit,
    _subscription: Subscription,
}

/// 적은 글을 범위 안 값으로. 숫자가 아니면 없음.
fn parse(text: &str, (min, max, _): (f64, f64, f64)) -> Option<f64> {
    let v: f64 = text.trim().parse().ok()?;
    v.is_finite().then(|| v.clamp(min, max))
}

impl NumberBox {
    /// `key`로 화살표 단추 이름(`inc-…`·`dec-…`)을 만든다.
    pub fn new(
        key: impl Into<SharedString>,
        value: f64,
        range: (f64, f64, f64),
        commit: impl Fn(f64, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            key: key.into(),
            value,
            range,
            unit: "".into(),
            width: 92.,
            disabled: false,
            commit: Rc::new(commit),
        }
    }

    pub fn unit(mut self, unit: impl Into<SharedString>) -> Self {
        self.unit = unit.into();
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

impl RenderOnce for NumberBox {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let (value, range, commit) = (self.value, self.range, self.commit.clone());
        let state = window.use_keyed_state(
            SharedString::from(format!("number-{}-state", self.key)),
            cx,
            |window, cx| {
                let input = cx.new(|cx| {
                    let mut s = InputState::new(window, cx);
                    s.set_value(value.to_string(), window, cx);
                    s
                });
                let sub = cx.subscribe_in(
                    &input,
                    window,
                    |this: &mut NumberState, input, e: &InputEvent, window, cx| {
                        if !matches!(e, InputEvent::PressEnter { .. } | InputEvent::Blur) {
                            return;
                        }
                        let typed = parse(&input.read(cx).value(), this.range);
                        let next = typed.unwrap_or(this.shown);
                        input.update(cx, |s, cx| s.set_value(next.to_string(), window, cx));
                        if next != this.shown {
                            this.shown = next;
                            let commit = this.commit.clone();
                            // 창이 자기 상태를 고칠 수 있도록 이 갱신이 끝난 뒤 알린다.
                            window.defer(cx, move |window, cx| commit(next, window, cx));
                        }
                    },
                );
                // 기존 `input type=number`처럼 ↑↓도 화살표 단추와 같이 바로 반영한다.
                let on_step = commit.clone();
                super::number_keys::register_with(
                    &input,
                    super::number_keys::Range::new(Some(range.0), Some(range.1), range.2),
                    move |v, window, cx| on_step(v, window, cx),
                    cx,
                );
                NumberState {
                    input,
                    shown: value,
                    range,
                    commit: commit.clone(),
                    _subscription: sub,
                }
            },
        );
        let input = state.update(cx, |s, _| {
            s.range = range;
            s.commit = commit;
            s.input.clone()
        });
        if state.read(cx).shown != value {
            state.update(cx, |s, _| s.shown = value);
            input.update(cx, |s, cx| s.set_value(value.to_string(), window, cx));
        }
        let (min, max, step) = range;
        let arrow = |prefix: &str, name: &'static str, by: f64| {
            let commit = self.commit.clone();
            div()
                .id(SharedString::from(format!("{prefix}-{}", self.key)))
                .flex_1()
                .w(px(18.))
                .flex()
                .items_center()
                .justify_center()
                .when(!self.disabled, |d| {
                    d.cursor_pointer()
                        .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                        .key_click()
                        .on_click(move |_, window, cx| {
                            let next = ((value + by) * 1e6).round() / 1e6;
                            commit(next.clamp(min, max), window, cx);
                        })
                })
                .child(icon(name, 10., tw::SLATE_400))
                .test_support()
        };
        // 칸에 맞지 않는 예전 값도 한 번에 간격에 맞추지 않고 그 값에서 더하고 뺀다.
        debug_assert!(snap(min, min, max, step) == min);
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(6.))
            .when(self.disabled, |d| d.opacity(0.4))
            .child(
                div()
                    .w(px(self.width))
                    .flex_none()
                    .child(Input::new(&input).no_menu().small().disabled(self.disabled)),
            )
            .child(
                div()
                    .h(px(26.))
                    .flex()
                    .flex_col()
                    .rounded(px(6.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.1))
                    .child(arrow("inc", "chevron-up", step))
                    .child(arrow("dec", "chevron-down", -step)),
            )
            .when(!self.unit.is_empty(), |d| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .child(self.unit),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use super::parse;

    #[test]
    fn parses_within_range() {
        assert_eq!(parse(" 850 ", (300., 1200., 10.)), Some(850.));
        assert_eq!(parse("9999", (300., 1200., 10.)), Some(1200.));
        assert_eq!(parse("가", (0., 1., 1.)), None);
        assert_eq!(parse("inf", (0., 1., 1.)), None);
    }
}
