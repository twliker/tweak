//! 원본의 `<input type="time">`처럼 숫자로도 치고, 시계 단추를 눌러 시·분 목록에서도 고르는 칸.
//!
//! 숫자 입력과 위·아래 화살표는 gpui-kit의 `TimeField`가 맡고, 여기서는 목록을 펼치고 고른 값을 넣는다.
//! 시와 분을 이어서 고를 수 있게 하나를 골라도 닫지 않는다. 바깥·시계 단추·Enter·Esc가 닫는다.

use gpui_kit::component::time_field::{TimeFieldEvent, TimeFieldState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::Rc;

use super::KeyClick as _;
use super::TipExt as _;
use super::scrollbar::{ScrollbarExt as _, Tone};
use super::{date_time, icon, select};
use crate::theme::{alpha, tw};

const HEIGHT: f32 = 40.;
const ROW: f32 = 28.;
/// 한 번에 보이는 줄 수
const SHOWN: usize = 7;
const PAD: f32 = 4.;
const COLUMN: f32 = 64.;

#[derive(IntoElement)]
pub struct TimePicker {
    id: ElementId,
    time: Entity<TimeFieldState>,
    color: u32,
}

struct PickerState {
    open: bool,
    bounds: Bounds<Pixels>,
    hours: ScrollHandle,
    minutes: ScrollHandle,
    _typed: Subscription,
}

impl PickerState {
    /// 고른 시·분이 목록 가운데에 오게 한다.
    fn center(&self, hour: i8, minute: i8) {
        self.hours.set_offset(offset_for(hour as usize, 24));
        self.minutes.set_offset(offset_for(minute as usize, 60));
    }
}

fn offset_for(index: usize, count: usize) -> Point<Pixels> {
    let first = index.saturating_sub(SHOWN / 2).min(count - SHOWN);
    point(px(0.), px(-(ROW * first as f32)))
}

impl TimePicker {
    pub fn new(id: impl Into<ElementId>, time: &Entity<TimeFieldState>) -> Self {
        Self {
            id: id.into(),
            time: time.clone(),
            color: tw::PURPLE_500,
        }
    }

    /// 고른 값·강조 색
    pub fn color(mut self, color: u32) -> Self {
        self.color = color;
        self
    }
}

/// 시 또는 분 목록 한 줄기
fn column(
    id: SharedString,
    count: i8,
    chosen: i8,
    color: u32,
    scroll: &ScrollHandle,
    pick: impl Fn(i8, &mut Window, &mut App) + 'static,
) -> impl IntoElement {
    let pick = Rc::new(pick);
    div()
        .id(id.clone())
        .track_scroll(scroll)
        .scrollbar_for(scroll, Tone::PANEL)
        .w(px(COLUMN))
        .h(px(ROW * SHOWN as f32))
        .overflow_y_scroll()
        .children((0..count).map(move |value| {
            let pick = pick.clone();
            let on = value == chosen;
            div()
                .id((id.clone(), value as usize))
                .h(px(ROW))
                .flex_none()
                .mr(px(8.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .text_color(rgb(if on { tw::WHITE } else { tw::SLATE_300 }))
                .when(on, |d| d.bg(alpha(color, 0.35)))
                .hover(|s| s.bg(alpha(color, 0.28)).text_color(rgb(tw::WHITE)))
                .on_click(move |_, window, cx| pick(value, window, cx))
                .child(format!("{value:02}"))
                .test_support()
        }))
}

impl RenderOnce for TimePicker {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let part = |name: &str| SharedString::from(format!("{}-{name}", self.id));
        let time = self.time.clone();
        let state = window.use_keyed_state(part("state"), cx, |_, cx| PickerState {
            open: false,
            bounds: Bounds::default(),
            hours: ScrollHandle::new(),
            minutes: ScrollHandle::new(),
            // 숫자나 화살표로 바꾸면 펼친 목록도 그 자리로 옮긴다.
            _typed: cx.subscribe(&time, |this: &mut PickerState, _, e, cx| {
                let TimeFieldEvent::Change(t) = e;
                this.center(t.hour(), t.minute());
                cx.notify();
            }),
        });
        let now = self.time.read(cx).time();
        let color = self.color;
        let (open, hours, minutes) = {
            let s = state.read(cx);
            (s.open, s.hours.clone(), s.minutes.clone())
        };

        let popup = open.then(|| {
            let set = |change: fn(i8, i8, i8) -> (i8, i8)| {
                let time = self.time.clone();
                move |value: i8, window: &mut Window, cx: &mut App| {
                    let t = time.read(cx).time();
                    let (h, m) = change(value, t.hour(), t.minute());
                    date_time::set_time(&time, h, m, window, cx);
                    // 고른 뒤에도 숫자·화살표·Enter가 바로 듣게 한다.
                    time.update(cx, |s, cx| s.focus(window, cx));
                    window.refresh();
                }
            };
            let outside = state.clone();
            let list = div()
                .id(part("popup"))
                .occlude()
                .flex()
                .gap(px(4.))
                .p(px(PAD))
                .rounded(px(12.))
                .bg(rgb(crate::theme::PANEL))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.12))
                .shadow_lg()
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .on_mouse_down_out(move |e, _, cx| {
                    outside.update(cx, |s, cx| {
                        // 칸 안(숫자·시계 단추)을 누른 것은 칸이 다룬다.
                        if !s.bounds.contains(&e.position) {
                            s.open = false;
                            cx.notify();
                        }
                    });
                })
                .child(column(
                    part("hour"),
                    24,
                    now.hour(),
                    color,
                    &hours,
                    set(|v, _, m| (v, m)),
                ))
                .child(div().w(px(1.)).bg(alpha(tw::WHITE, 0.08)))
                .child(column(
                    part("minute"),
                    60,
                    now.minute(),
                    color,
                    &minutes,
                    set(|v, h, _| (h, v)),
                ))
                .test_support();
            div().absolute().left_0().top_full().child(
                deferred(
                    anchored()
                        .offset(point(px(0.), px(4.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(list),
                )
                .with_priority(2),
            )
        });

        let toggle = {
            let state = state.clone();
            let time = self.time.clone();
            move |_: &ClickEvent, window: &mut Window, cx: &mut App| {
                let t = time.read(cx).time();
                let weak = state.downgrade();
                select::set_open(window, cx, move |cx| {
                    weak.update(cx, |s: &mut PickerState, cx| {
                        cx.notify();
                        std::mem::take(&mut s.open)
                    })
                    .unwrap_or(false)
                });
                state.update(cx, |s, cx| {
                    s.open = !s.open;
                    s.center(t.hour(), t.minute());
                    cx.notify();
                });
                time.update(cx, |s, cx| s.focus(window, cx));
            }
        };
        let enter = state.clone();
        let measure = state;
        div()
            .id(self.id.clone())
            .relative()
            .h(px(HEIGHT))
            .pl(px(8.))
            .pr(px(6.))
            .flex()
            .items_center()
            .justify_between()
            .rounded(px(12.))
            .bg(alpha(tw::BLACK, 0.4))
            .border_1()
            .border_color(if open {
                alpha(color, 0.5)
            } else {
                alpha(tw::WHITE, 0.1)
            })
            .when(!open, |d| d.hover(|s| s.border_color(alpha(color, 0.3))))
            .on_key_down(move |e, _, cx| {
                if e.keystroke.key == "enter" && enter.read(cx).open {
                    enter.update(cx, |s, cx| {
                        s.open = false;
                        cx.notify();
                    });
                    cx.stop_propagation();
                }
            })
            .child(
                canvas(
                    move |bounds, _, cx| {
                        measure.update(cx, |s, _| s.bounds = bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .child(date_time::time_field(&self.time))
            .child(
                div()
                    .id(part("open"))
                    .size(px(28.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .cursor_pointer()
                    .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                    .tip("시간 고르기")
                    .key_click()
                    .on_click(toggle)
                    .child(icon("clock", 16., tw::SLATE_300))
                    .test_support(),
            )
            .children(popup)
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::component::time_field::TimeFieldState;
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AnyWindowHandle, App, AppContext, Context, Entity, IntoElement, ParentElement, Render,
        SharedString, Styled, TestAppContext, Window, WindowOptions, div, px,
    };

    use super::{TimePicker, offset_for};
    use crate::widgets::date_time::{set_time_text, time_state, time_text};

    struct Sample(Entity<TimeFieldState>);

    impl Render for Sample {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .p(px(20.))
                .child(div().w(px(200.)).child(TimePicker::new("time", &self.0)))
        }
    }

    fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<TimeFieldState>) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            let mut time = None;
            let (h, _) = gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
                cx.new(|cx| {
                    let t = time_state(window, cx);
                    set_time_text(&t, "09:30", window, cx);
                    time = Some(t.clone());
                    Sample(t)
                })
            })
            .unwrap();
            (h, time.unwrap())
        })
    }

    fn act(cx: &mut TestAppContext, h: AnyWindowHandle, f: impl FnOnce(&mut Window, &mut App)) {
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            f(window, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn row(name: &'static str, i: usize) -> (SharedString, usize) {
        (name.into(), i)
    }

    fn shown(cx: &mut TestAppContext, h: AnyWindowHandle) -> bool {
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            window.try_find("time-popup").is_some()
        })
        .unwrap()
    }

    #[gpui_kit::test]
    fn picks_hour_then_minute(cx: &mut TestAppContext) {
        let (h, time) = open(cx);
        assert!(!shown(cx, h));
        act(cx, h, |w, cx| w.click("time-open", cx));
        assert!(shown(cx, h));
        // 지금 값이 가운데에 있어 앞뒤 값을 바로 누를 수 있다. 하나를 골라도 닫히지 않는다.
        act(cx, h, |w, cx| w.click(row("time-hour", 11), cx));
        assert!(shown(cx, h));
        act(cx, h, |w, cx| w.click(row("time-minute", 28), cx));
        assert!(shown(cx, h));
        assert_eq!(cx.update(|cx| time_text(&time, cx)), "11:28");
        // 고른 뒤 Enter로 닫는다.
        act(cx, h, |w, cx| w.press("enter", cx));
        assert!(!shown(cx, h));
        assert_eq!(cx.update(|cx| time_text(&time, cx)), "11:28");
    }

    #[gpui_kit::test]
    fn icon_and_escape_close(cx: &mut TestAppContext) {
        let (h, time) = open(cx);
        act(cx, h, |w, cx| w.click("time-open", cx));
        act(cx, h, |w, cx| w.click("time-open", cx));
        assert!(!shown(cx, h));
        act(cx, h, |w, cx| w.click("time-open", cx));
        act(cx, h, |w, cx| {
            assert!(crate::widgets::close_select(w, cx));
            assert!(!crate::widgets::close_select(w, cx));
        });
        assert!(!shown(cx, h));
        // 펼친 채로도 화살표로 바꾼다 (처음에는 시 칸).
        act(cx, h, |w, cx| w.click("time-open", cx));
        act(cx, h, |w, cx| w.press("up", cx));
        assert!(shown(cx, h));
        assert_eq!(cx.update(|cx| time_text(&time, cx)), "10:30");
    }

    #[test]
    fn list_offset_stays_inside() {
        assert_eq!(offset_for(0, 24).y, px(0.));
        assert_eq!(offset_for(9, 24).y, px(-28. * 6.));
        assert_eq!(offset_for(23, 24).y, px(-28. * 17.));
        assert_eq!(offset_for(59, 60).y, px(-28. * 53.));
    }
}
