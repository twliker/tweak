//! 숫자 칸의 ↑↓ 키 (기존 `input type=number` 브라우저 기본 동작).
//!
//! 기존 숫자 칸은 초점이 있을 때 ↑↓를 누르면 `step`만큼(기본 1) 바뀌고 `min`·`max` 안에 머물렀다.
//! 값이 `step` 격자(기준은 `min`, 없으면 0)에 맞지 않으면 다음 격자 값으로 간다. 빈 칸은 0으로 본다.
//! 칸을 만들 때 [`register`]로 범위를 적어 두면, 앱 전체 키 관찰이 초점 있는 칸을 찾아 바꾼다.
//! 바꾼 값은 입력과 같은 변경 알림(`InputEvent::Change`)을 보낸다.

use gpui_kit::component::input::InputState;
use std::rc::Rc;

use gpui_kit::{App, Entity, Focusable as _, Global, WeakEntity, Window};

/// 기존 `min`·`max`·`step` (없으면 `None`, step은 기본 1).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Range {
    pub min: Option<f64>,
    pub max: Option<f64>,
    pub step: f64,
}

impl Range {
    pub const fn new(min: Option<f64>, max: Option<f64>, step: f64) -> Self {
        Self { min, max, step }
    }
    /// `min`·`max`만 있고 step은 1
    pub const fn between(min: f64, max: f64) -> Self {
        Self::new(Some(min), Some(max), 1.)
    }
    /// `min`만 있고 step은 1
    pub const fn at_least(min: f64) -> Self {
        Self::new(Some(min), None, 1.)
    }
    /// 아무 제한 없이 step 1
    pub const ANY: Self = Self::new(None, None, 1.);
}

type OnStep = Rc<dyn Fn(f64, &mut Window, &mut App)>;

#[derive(Default)]
struct Registry(Vec<(WeakEntity<InputState>, Range, Option<OnStep>)>);

impl Global for Registry {}

/// 숫자 칸으로 적어 둔다. 칸이 사라지면 저절로 빠진다.
pub fn register(state: &Entity<InputState>, range: Range, cx: &mut App) {
    push(state, range, None, cx);
}

/// 바꾼 값을 곧바로 받을 곳이 있는 칸 (Enter·칸 밖에서만 반영하는 `NumberBox`).
pub fn register_with(
    state: &Entity<InputState>,
    range: Range,
    on_step: impl Fn(f64, &mut Window, &mut App) + 'static,
    cx: &mut App,
) {
    push(state, range, Some(Rc::new(on_step)), cx);
}

fn push(state: &Entity<InputState>, range: Range, on_step: Option<OnStep>, cx: &mut App) {
    let registry = cx.default_global::<Registry>();
    registry.0.retain(|(weak, ..)| weak.upgrade().is_some());
    // 이미 적어 둔 칸이면 범위만 바꾼다 (단계에 따라 max가 바뀌는 칸).
    if let Some(entry) = registry
        .0
        .iter_mut()
        .find(|(weak, ..)| weak == &state.downgrade())
    {
        entry.1 = range;
        return;
    }
    registry.0.push((state.downgrade(), range, on_step));
}

/// [`register`]하고 그 칸을 그대로 돌려준다 (만드는 자리에서 감싸 쓴다).
pub fn numeric(state: Entity<InputState>, range: Range, cx: &mut App) -> Entity<InputState> {
    register(&state, range, cx);
    state
}

pub fn init(cx: &mut App) {
    cx.observe_keystrokes(|event, window, cx| {
        // 한 줄 칸은 ↑↓를 처리하지 않고 넘기므로 묶인 동작 대신 키를 본다.
        let k = &event.keystroke;
        if k.modifiers.modified() {
            return;
        }
        let up = match k.key.as_str() {
            "up" => true,
            "down" => false,
            _ => return,
        };
        let Some(registry) = cx.try_global::<Registry>() else {
            return;
        };
        let focused = registry.0.iter().find_map(|(weak, range, on_step)| {
            let state = weak.upgrade()?;
            state
                .read(cx)
                .focus_handle(cx)
                .is_focused(window)
                .then(|| (state, *range, on_step.clone()))
        });
        let Some((state, range, on_step)) = focused else {
            return;
        };
        let current = state.read(cx).value().to_string();
        let value = step(&current, range, up);
        let next = format_number(value);
        if next != current {
            state.update(cx, |s, cx| s.replace_all(next, window, cx));
            if let Some(on_step) = on_step {
                on_step(value, window, cx);
            }
        }
    })
    .detach();
}

/// 적어 둔 범위 (테스트에서 칸마다 원본 `min`·`max`·`step`과 맞는지 본다).
#[cfg(test)]
pub fn range_of(state: &Entity<InputState>, cx: &App) -> Option<Range> {
    cx.try_global::<Registry>()?
        .0
        .iter()
        .find(|(weak, ..)| weak == &state.downgrade())
        .map(|(_, range, _)| *range)
}

/// 브라우저 `stepUp`·`stepDown` 한 번.
pub fn step(text: &str, range: Range, up: bool) -> f64 {
    let step = if range.step.is_finite() && range.step > 0. {
        range.step
    } else {
        1.
    };
    let value = text
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|v| v.is_finite())
        .unwrap_or(0.);
    let base = range.min.unwrap_or(0.);
    let n = (value - base) / step;
    const EPS: f64 = 1e-9;
    let k = if up {
        (n + EPS).floor() + 1.
    } else {
        (n - EPS).ceil() - 1.
    };
    let mut next = base + k * step;
    if let Some(min) = range.min {
        next = next.max(min);
    }
    if let Some(max) = range.max {
        next = next.min(max);
    }
    next
}

/// 칸에 적을 글 (정수는 소수점 없이, 소수는 불필요한 0 없이)
pub fn format_number(v: f64) -> String {
    if v.fract() == 0. && v.abs() < 9.007_199_254_740_992e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{v:.6}");
        s.trim_end_matches('0').trim_end_matches('.').to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widgets::NoMenu as _;
    use gpui_kit::component::input::{Input, InputEvent};
    use gpui_kit::{
        AppContext as _, Context, IntoElement, ParentElement as _, Render, Subscription,
        TestAppContext, VisualTestContext, Window, WindowOptions, div,
    };

    #[test]
    fn steps_like_the_browser() {
        let r = Range::between(0., 59.);
        assert_eq!(step("5", r, true), 6.);
        assert_eq!(step("5", r, false), 4.);
        assert_eq!(step("0", r, false), 0.);
        assert_eq!(step("59", r, true), 59.);
        assert_eq!(step("", r, true), 1.);
        // 격자는 min에서 시작한다.
        let r = Range::new(Some(1.), None, 10.);
        assert_eq!(step("5", r, true), 11.);
        assert_eq!(step("5", r, false), 1.);
        assert_eq!(step("", r, true), 1.);
        // 격자에 맞지 않으면 다음 격자로
        let r = Range::new(Some(-2000.), Some(2000.), 5.);
        assert_eq!(step("7", r, true), 10.);
        assert_eq!(step("7", r, false), 5.);
        assert_eq!(step("abc", Range::ANY, false), -1.);
        assert_eq!(step("1.5", Range::ANY, true), 2.);
        assert_eq!(format_number(12.0), "12");
        assert_eq!(format_number(0.25), "0.25");
        assert_eq!(format_number(-3.0), "-3");
    }

    struct Form {
        minute: Entity<InputState>,
        text: Entity<InputState>,
        changes: usize,
        _subs: Vec<Subscription>,
    }

    impl Render for Form {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .child(Input::new(&self.minute).no_menu())
                .child(Input::new(&self.text).no_menu())
        }
    }

    /// 적어 둔 칸만 ↑↓로 바뀌고, 바뀌면 입력처럼 변경을 알린다.
    #[gpui_kit::test]
    fn arrows_change_registered_fields(cx: &mut TestAppContext) {
        let (h, form) = cx.update(|cx| {
            gpui_kit::init(cx);
            super::init(cx);
            let mut made = None;
            let h = gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                let v = cx.new(|cx| {
                    let minute = cx.new(|cx| InputState::new(window, cx).default_value("58"));
                    let text = cx.new(|cx| InputState::new(window, cx).default_value("12"));
                    register(&minute, Range::between(0., 59.), cx);
                    let subs = vec![cx.subscribe(&minute, |this: &mut Form, _, e, _| {
                        if matches!(e, InputEvent::Change) {
                            this.changes += 1;
                        }
                    })];
                    Form {
                        minute,
                        text,
                        changes: 0,
                        _subs: subs,
                    }
                });
                made = Some(v.clone());
                v
            })
            .unwrap()
            .0;
            (h, made.unwrap())
        });
        let mut vcx = VisualTestContext::from_window(h, cx);
        let focus = |vcx: &mut VisualTestContext, minute: bool| {
            vcx.update(|window, cx| {
                let f = form.read(cx);
                let s = if minute {
                    f.minute.clone()
                } else {
                    f.text.clone()
                };
                s.update(cx, |s, cx| s.focus(window, cx));
            });
            vcx.run_until_parked();
        };
        let values = |vcx: &mut VisualTestContext| {
            vcx.update(|_, cx| {
                let f = form.read(cx);
                (
                    f.minute.read(cx).value().to_string(),
                    f.text.read(cx).value().to_string(),
                    f.changes,
                )
            })
        };
        focus(&mut vcx, true);
        vcx.simulate_keystrokes("up");
        assert_eq!(values(&mut vcx), ("59".into(), "12".into(), 1));
        vcx.simulate_keystrokes("up");
        assert_eq!(values(&mut vcx).0, "59", "max에서 멈춘다");
        vcx.simulate_keystrokes("down down");
        assert_eq!(values(&mut vcx).0, "57");
        // 적어 두지 않은 칸은 그대로
        focus(&mut vcx, false);
        vcx.simulate_keystrokes("up");
        assert_eq!(values(&mut vcx).1, "12");
    }
}
