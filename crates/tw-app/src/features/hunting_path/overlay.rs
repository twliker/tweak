//! 오버레이 창 (투명한 맨 위 창에 지도와 경로 선만, 오른쪽 위 제어 패널만 누를 수 있다).

use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::*;
use tw_core::tools::hunting_path::{Simulator, percent_text, window_size};

use super::map::{MapBounds, map_layer};
use super::{OverlayPlatform, editor, platform, run_effects, swap_window};
use crate::platform::raw_hwnd;
use crate::theme::{alpha, tw};
use crate::widgets::icon;

type Cx<'a> = Context<'a, OverlayView>;

/// 커서 확인 간격 (패널 위면 마우스를 받고, 아니면 게임으로 보낸다)
pub const POLL: Duration = Duration::from_millis(40);
const PANEL_WIDTH: f32 = 180.;
const PANEL_MARGIN: f32 = 12.;

/// 오버레이 창을 `origin`(편집 창이 있던 자리)에 연다.
pub fn open(sim: Simulator, origin: Point<Pixels>, cx: &mut App) -> Result<AnyWindowHandle> {
    let (w, h) = window_size(true, sim.scale);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin,
            size: size(px(w as f32), px(h as f32)),
        })),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let (handle, _) = gpui_kit::open_window(options, cx, move |window, cx| {
        let hwnd = raw_hwnd(window);
        let platform = platform(cx);
        platform.prepare(hwnd);
        cx.new(|cx| OverlayView::new(sim, hwnd, platform, window, cx))
    })?;
    crate::overlay::clear_root_background(handle, cx);
    Ok(handle)
}

/// 패널 머리를 끄는 중 (화면 물리 픽셀: 누른 커서, 그때 창 위치)
#[derive(Clone, Copy, Debug, PartialEq)]
struct Drag {
    cursor: (i32, i32),
    window: (i32, i32),
}

/// 소수 자리 맞추기 (슬라이더 값의 부동소수 찌꺼기를 없앤다)
fn round_to(v: f32, digits: i32) -> f64 {
    let m = 10f64.powi(digits);
    (f64::from(v) * m).round() / m
}

pub struct OverlayView {
    pub sim: Simulator,
    /// 지금 마우스 통과 상태
    pub click_through: bool,
    pub message: Option<SharedString>,
    hwnd: Option<isize>,
    platform: Rc<dyn OverlayPlatform>,
    scale_slider: Entity<SliderState>,
    opacity_slider: Entity<SliderState>,
    map_bounds: MapBounds,
    panel_bounds: MapBounds,
    drag: Option<Drag>,
    _poll: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl OverlayView {
    fn new(
        sim: Simulator,
        hwnd: Option<isize>,
        platform: Rc<dyn OverlayPlatform>,
        window: &mut Window,
        cx: &mut Cx,
    ) -> Self {
        let scale_slider = cx.new(|_| {
            SliderState::new()
                .min(0.2)
                .max(1.0)
                .step(0.01)
                .default_value(sim.scale as f32)
        });
        let opacity_slider = cx.new(|_| {
            SliderState::new()
                .min(0.0)
                .max(1.0)
                .step(0.1)
                .default_value(sim.opacity as f32)
        });
        let subscriptions = vec![
            cx.subscribe_in(
                &scale_slider,
                window,
                |this, _, e: &SliderEvent, window, cx| {
                    if let SliderEvent::Change(SliderValue::Single(v)) = e {
                        this.set_scale(round_to(*v, 2), window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &opacity_slider,
                window,
                |this, _, e: &SliderEvent, _, cx| {
                    if let SliderEvent::Change(SliderValue::Single(v)) = e {
                        this.set_opacity(round_to(*v, 1), cx);
                    }
                },
            ),
        ];
        let poll = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                if this.update_in(cx, |v, window, _| v.tick(window)).is_err() {
                    break;
                }
            }
        });
        Self {
            sim,
            click_through: true,
            message: None,
            hwnd,
            platform,
            scale_slider,
            opacity_slider,
            map_bounds: Rc::new(Cell::new(None)),
            panel_bounds: Rc::new(Cell::new(None)),
            drag: None,
            _poll: poll,
            _subscriptions: subscriptions,
        }
    }

    pub fn set_scale(&mut self, scale: f64, window: &mut Window, cx: &mut Cx) {
        if scale == self.sim.scale {
            return;
        }
        self.sim.set_scale(scale);
        match run_effects(&mut self.sim, cx) {
            Ok(Some(_)) => {
                let (w, h) = window_size(true, self.sim.scale);
                window.resize(size(px(w as f32), px(h as f32)));
            }
            Ok(None) => {}
            Err(e) => self.message = Some(e.into()),
        }
        cx.notify();
    }

    pub fn set_opacity(&mut self, opacity: f64, cx: &mut Cx) {
        if opacity == self.sim.opacity {
            return;
        }
        self.sim.set_opacity(opacity);
        if let Err(e) = run_effects(&mut self.sim, cx) {
            self.message = Some(e.into());
        }
        cx.notify();
    }

    /// 슬라이더 값까지 함께 바꾼다 (테스트용)
    #[cfg(test)]
    pub fn set_scale_slider(&mut self, scale: f64, window: &mut Window, cx: &mut Cx) {
        self.scale_slider
            .update(cx, |s, cx| s.set_value(scale as f32, window, cx));
        self.set_scale(scale, window, cx);
    }

    #[cfg(test)]
    pub fn set_opacity_slider(&mut self, opacity: f64, window: &mut Window, cx: &mut Cx) {
        self.opacity_slider
            .update(cx, |s, cx| s.set_value(opacity as f32, window, cx));
        self.set_opacity(opacity, cx);
    }

    /// 패널 머리 누름: 끌기 시작
    pub fn start_drag(&mut self) {
        let (Some(cursor), Some((x, y, _, _))) =
            (self.platform.cursor(), self.platform.bounds(self.hwnd))
        else {
            return;
        };
        self.drag = Some(Drag {
            cursor,
            window: (x, y),
        });
    }

    #[cfg(test)]
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// 주기 확인: 끌기 중이면 창을 옮기고, 커서가 패널 위인지에 따라 마우스 통과를 바꾼다.
    pub fn tick(&mut self, window: &mut Window) {
        let cursor = self.platform.cursor();
        if let Some(drag) = self.drag {
            match cursor {
                Some((x, y)) if self.platform.left_down() => {
                    self.platform.move_to(
                        self.hwnd,
                        drag.window.0 + x - drag.cursor.0,
                        drag.window.1 + y - drag.cursor.1,
                    );
                    crate::zorder_windows::note_user_drag();
                }
                _ => self.drag = None,
            }
        }
        let over_panel = match (
            cursor,
            self.platform.bounds(self.hwnd),
            self.panel_bounds.get(),
        ) {
            (Some((x, y)), Some((wx, wy, _, _)), Some(panel)) => {
                let s = window.scale_factor();
                let left = wx as f32 + f32::from(panel.origin.x) * s;
                let top = wy as f32 + f32::from(panel.origin.y) * s;
                let right = left + f32::from(panel.size.width) * s;
                let bottom = top + f32::from(panel.size.height) * s;
                (x as f32) >= left && (x as f32) < right && (y as f32) >= top && (y as f32) < bottom
            }
            _ => false,
        };
        let through = !(over_panel || self.drag.is_some());
        if through != self.click_through {
            self.click_through = through;
            self.platform.set_click_through(self.hwnd, through);
        }
    }

    /// 편집 복귀: 이 자리에 편집 창을 다시 열고 오버레이 창을 닫는다.
    pub fn back_to_editor(&mut self, window: &mut Window, cx: &mut Cx) {
        self.drag = None;
        self.sim.disable_overlay();
        if let Err(e) = run_effects(&mut self.sim, cx) {
            self.message = Some(e.into());
        }
        let origin = window.bounds().origin;
        match editor::open(self.sim.clone(), Some(origin), cx) {
            Ok(handle) => swap_window(handle, window, cx),
            Err(e) => {
                self.sim.enable_overlay(&super::stored(cx));
                let _ = run_effects(&mut self.sim, cx);
                self.message = Some(format!("편집 창을 열지 못했습니다. {e}").into());
                cx.notify();
            }
        }
    }
}

fn slider_row(
    label: &str,
    icon_name: &str,
    text_id: &'static str,
    value: f64,
    slider: &Entity<SliderState>,
) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(4.))
                        .child(icon(icon_name, 12., tw::SLATE_400))
                        .child(label.to_string()),
                )
                .child(
                    div()
                        .id(text_id)
                        .text_color(rgb(tw::EMERALD_400))
                        .child(percent_text(value))
                        .test_support(),
                ),
        )
        .child(Slider::new(slider))
}

impl Render for OverlayView {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let panel_cell = self.panel_bounds.clone();
        let panel = div()
            .id("overlay-panel")
            .absolute()
            .top(px(PANEL_MARGIN))
            .right(px(PANEL_MARGIN))
            .w(px(PANEL_WIDTH))
            .flex()
            .flex_col()
            .rounded(px(12.))
            .bg(alpha(tw::SLATE_950, 0.85))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.1))
            .occlude()
            .child(
                canvas(move |b, _, _| panel_cell.set(Some(b)), |_, _, _, _| {})
                    .absolute()
                    .top_0()
                    .left_0()
                    .size_full(),
            )
            .child(
                div()
                    .id("panel-grip")
                    .flex()
                    .items_center()
                    .justify_between()
                    .px(px(10.))
                    .py(px(8.))
                    .border_b_1()
                    .border_color(alpha(tw::WHITE, 0.08))
                    .cursor(crate::window_look::GRAB_CURSOR)
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|this, _: &MouseDownEvent, _, _| this.start_drag()),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::EMERALD_300))
                            .child(icon("grip-vertical", 12., tw::SLATE_500))
                            .child("오버레이 제어"),
                    )
                    .child(
                        div()
                            .id("edit-btn")
                            .flex()
                            .items_center()
                            .gap(px(3.))
                            .px(px(6.))
                            .py(px(3.))
                            .rounded(px(6.))
                            .bg(alpha(tw::EMERALD_400, 0.15))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::EMERALD_400))
                            .cursor_pointer()
                            .hover(|s| s.bg(alpha(tw::EMERALD_400, 0.3)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .on_click(
                                cx.listener(|this, _, window, cx| this.back_to_editor(window, cx)),
                            )
                            .child(icon("pencil", 11., tw::EMERALD_400))
                            .child("편집 복귀")
                            .test_support(),
                    )
                    .test_support(),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(12.))
                    .p(px(12.))
                    .child(slider_row(
                        "맵 크기",
                        "maximize-2",
                        "scale-text",
                        self.sim.scale,
                        &self.scale_slider,
                    ))
                    .child(slider_row(
                        "지도 불투명도",
                        "eye",
                        "opacity-text",
                        self.sim.opacity,
                        &self.opacity_slider,
                    ))
                    .children(self.message.clone().map(|m| {
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(tw::RED_300))
                            .child(m)
                    })),
            )
            .test_support();
        div()
            .id("overlay")
            .relative()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .child(map_layer(&self.sim, None, false, self.map_bounds.clone()))
            .child(panel)
    }
}
