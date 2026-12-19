//! 원본의 `input type=range`처럼 끌어서 값을 정하는 막대.
//!
//! 끄는 동안의 값은 막대가 들고 있다가 손을 놓으면 한 번만 알린다. 저장이 끄는 내내 일어나지
//! 않는다.

use crate::widgets::KeyClick as _;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use crate::theme::{alpha, tw};

type Commit = Rc<dyn Fn(f64, &mut Window, &mut App)>;

/// 값을 범위 안의 칸에 맞춘다.
pub fn snap(value: f64, min: f64, max: f64, step: f64) -> f64 {
    let step = if step > 0. { step } else { 1. };
    let v = min + ((value - min) / step).round() * step;
    // 0.05 같은 간격에서 생기는 꼬리 자릿수를 없앤다.
    ((v * 1e6).round() / 1e6).clamp(min, max)
}

#[derive(IntoElement)]
pub struct RangeBar {
    id: ElementId,
    value: f64,
    min: f64,
    max: f64,
    step: f64,
    color: u32,
    width: f32,
    disabled: bool,
    text: Rc<dyn Fn(f64) -> String>,
    commit: Commit,
}

struct RangeState {
    draft: Option<f64>,
    bounds: Bounds<Pixels>,
    focus: FocusHandle,
}

impl RangeBar {
    pub fn new(
        id: impl Into<ElementId>,
        value: f64,
        (min, max, step): (f64, f64, f64),
        commit: impl Fn(f64, &mut Window, &mut App) + 'static,
    ) -> Self {
        Self {
            id: id.into(),
            value,
            min,
            max,
            step,
            color: tw::PURPLE_500,
            width: 160.,
            disabled: false,
            text: Rc::new(|v| format!("{v}")),
            commit: Rc::new(commit),
        }
    }

    pub fn width(mut self, width: f32) -> Self {
        self.width = width;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// 막대 옆에 보일 값
    pub fn text(mut self, text: impl Fn(f64) -> String + 'static) -> Self {
        self.text = Rc::new(text);
        self
    }
}

impl RenderOnce for RangeBar {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(
            SharedString::from(format!("{}-state", self.id)),
            cx,
            |_, cx| RangeState {
                draft: None,
                bounds: Bounds::default(),
                // 기존 `<input type=range>`처럼 Tab으로 옮겨 와 방향키로 움직인다
                focus: cx.focus_handle().tab_stop(true),
            },
        );
        let (min, max, step) = (self.min, self.max, self.step);
        let shown = state.read(cx).draft.unwrap_or(self.value).clamp(min, max);
        let ratio = if max > min {
            ((shown - min) / (max - min)) as f32
        } else {
            0.
        };
        let at = move |x: Pixels, b: Bounds<Pixels>| {
            // 손잡이 반지름만큼 안쪽이 실제 범위다.
            let span = (b.size.width - px(14.)).max(px(1.));
            let r = f64::from((x - b.left() - px(7.)) / span).clamp(0., 1.);
            snap(min + (max - min) * r, min, max, step)
        };
        let focus = state.read(cx).focus.clone();
        let down = state.clone();
        let paint = state.clone();
        let commit = self.commit.clone();
        let key_commit = self.commit.clone();
        let value = self.value;
        let knob = SharedString::from(format!("{}-knob", self.id));
        let track = self.width - 14.;
        let bar = div()
            .id(self.id)
            .relative()
            .w(px(self.width))
            .h(px(20.))
            .flex_none()
            .when(!self.disabled, |d| {
                d.cursor_pointer()
                    .track_focus(&focus)
                    .focus_ring()
                    .on_mouse_down(MouseButton::Left, move |e, _, cx| {
                        down.update(cx, |s, cx| {
                            s.draft = Some(at(e.position.x, s.bounds));
                            cx.notify();
                        });
                    })
                    .on_key_down(move |e, window, cx| {
                        let next = match e.keystroke.key.as_str() {
                            "left" | "down" => value - step,
                            "right" | "up" => value + step,
                            "home" => min,
                            "end" => max,
                            _ => return,
                        };
                        cx.stop_propagation();
                        key_commit(snap(next, min, max, step), window, cx);
                    })
            })
            .child(
                canvas(|_, _, _| (), {
                    move |bounds, _, window, cx| {
                        paint.update(cx, |s, _| s.bounds = bounds);
                        if paint.read(cx).draft.is_none() {
                            return;
                        }
                        let moving = paint.clone();
                        window.on_mouse_event(move |e: &MouseMoveEvent, phase, _, cx| {
                            if phase.bubble() {
                                moving.update(cx, |s, cx| {
                                    s.draft = Some(at(e.position.x, s.bounds));
                                    cx.notify();
                                });
                            }
                        });
                        let done = paint.clone();
                        window.on_mouse_event(move |_: &MouseUpEvent, phase, window, cx| {
                            if phase.bubble()
                                && let Some(v) = done.update(cx, |s, cx| {
                                    cx.notify();
                                    s.draft.take()
                                })
                                && v != value
                            {
                                commit(v, window, cx);
                            }
                        });
                    }
                })
                .absolute()
                .inset_0(),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(8.))
                    .w_full()
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(alpha(tw::WHITE, 0.1)),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(8.))
                    .w(px(7. + track * ratio))
                    .h(px(4.))
                    .rounded(px(2.))
                    .bg(rgb(self.color)),
            )
            .child(
                div()
                    .id(knob)
                    .absolute()
                    .left(px(track * ratio))
                    .top(px(3.))
                    .size(px(14.))
                    .rounded(px(7.))
                    .bg(rgb(tw::WHITE))
                    .border_2()
                    .border_color(rgb(self.color))
                    .test_support(),
            )
            .test_support();
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(10.))
            .when(self.disabled, |d| d.opacity(0.4))
            .child(bar)
            .child(
                div()
                    .min_w(px(42.))
                    .text_right()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_300))
                    .child((self.text)(shown)),
            )
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AppContext, Context, IntoElement, ParentElement, Render, Styled, TestAppContext, Window,
        WindowOptions, div, point, px,
    };

    use super::{RangeBar, snap};

    struct Sample(f64, usize);

    impl Render for Sample {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let view = cx.entity();
            div().p(px(20.)).child(RangeBar::new(
                "bar",
                self.0,
                (0., 100., 5.),
                move |v, _, cx| {
                    view.update(cx, |s, cx| {
                        s.0 = v;
                        s.1 += 1;
                        cx.notify();
                    })
                },
            ))
        }
    }

    #[test]
    fn snaps_to_steps() {
        assert_eq!(snap(0.63, 0.2, 1.0, 0.05), 0.65);
        assert_eq!(snap(-5., 0., 100., 1.), 0.);
        assert_eq!(snap(140., 0., 100., 1.), 100.);
    }

    #[gpui_kit::test]
    fn drag_commits_once(cx: &mut TestAppContext) {
        cx.update(gpui_kit::init);
        let (h, view) = cx.update(|cx| {
            let mut view = None;
            let (h, _) = gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                let v = cx.new(|_| Sample(20., 0));
                view = Some(v.clone());
                v
            })
            .unwrap();
            (h, view.unwrap())
        });
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            let b = window.find("bar").bounds();
            let y = b.center().y;
            window.drag(
                point(b.left() + px(40.), y),
                point(b.right() + px(60.), y),
                cx,
            );
        })
        .unwrap();
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert_eq!((v.0, v.1), (100., 1)));
    }

    /// 기존 `<input type=range>`처럼 Tab으로 옮겨 와 방향키로 한 칸씩 움직인다.
    #[gpui_kit::test]
    fn tab_reaches_the_bar_and_arrows_move_it(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::focus_keys::init(cx);
        });
        let (h, view) = cx.update(|cx| {
            let mut view = None;
            let (h, _) = gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                let v = cx.new(|_| Sample(20., 0));
                view = Some(v.clone());
                v
            })
            .unwrap();
            (h, view.unwrap())
        });
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            for key in ["tab", "right", "right"] {
                window.dispatch_keystroke(gpui_kit::Keystroke::parse(key).unwrap(), cx);
                window.render_frame(cx);
            }
        })
        .unwrap();
        cx.run_until_parked();
        view.read_with(cx, |v, _| assert_eq!(v.0, 30.));
    }
}
