//! 오버레이 창 (투명한 맨 위 창에 지도와 경로 선만, 맵 오른쪽 밖의 제어 패널만 누를 수 있다).
//!
//! - 기존은 창 = 맵 크기, 패널은 창 오른쪽 위에 맵과 겹쳐 떴다. TWeak은 사용자 요청으로 패널을 맵 오른쪽 밖에 둔다.
//! - 맵 크기를 바꾸면 창 오른쪽 끝(패널 자리)을 그대로 두고 맵이 왼쪽으로 늘고 준다. 슬라이더가 커서 밑에서
//!   밀리지 않는다.
//! - 패널 머리를 끄는 동안은 창 전체의 마우스 이동·놓기를 받아 창을 옮긴다(커서가 패널을 벗어나도).

use crate::widgets::KeyClick as _;
use std::cell::Cell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::slider::{Slider, SliderEvent, SliderState, SliderValue};
use gpui_kit::*;
use tw_core::tools::hunting_path::{MAP_HEIGHT, MAP_WIDTH, Simulator, percent_text};

use super::map::{MapBounds, map_layer};
use super::{OverlayPlatform, editor, platform, run_effects, swap_window};
use crate::platform::raw_hwnd;
use crate::theme::{alpha, tw};
use crate::widgets::icon;

type Cx<'a> = Context<'a, OverlayView>;

/// 커서 확인 간격 (패널 위면 마우스를 받고, 아니면 게임으로 보낸다)
pub const POLL: Duration = Duration::from_millis(40);
const PANEL_WIDTH: f32 = 180.;
/// 맵과 패널 사이
const PANEL_GAP: f32 = 8.;
/// 창 높이를 잡을 때 쓰는 패널 높이 (오류 글이 없을 때 실제 175.5보다 조금 크게)
pub const PANEL_HEIGHT: f32 = 184.;

/// 오버레이 창 크기 (논리 픽셀): 맵 + 사이 + 패널, 높이는 맵과 패널 중 큰 쪽.
pub fn overlay_window_size(scale: f64) -> (f32, f32) {
    let map_w = (MAP_WIDTH * scale).round().max(1.) as f32;
    let map_h = (MAP_HEIGHT * scale).round().max(1.) as f32;
    (map_w + PANEL_GAP + PANEL_WIDTH, map_h.max(PANEL_HEIGHT))
}

/// 오버레이 창을 `origin`(편집 창이 있던 자리)에 연다.
pub fn open(sim: Simulator, origin: Point<Pixels>, cx: &mut App) -> Result<AnyWindowHandle> {
    let (w, h) = overlay_window_size(sim.scale);
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin,
            size: size(px(w), px(h)),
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
    /// 끄는 동안 왼쪽 단추 눌림을 한 번이라도 읽었는지. 게임이 앞에 있으면 다른 프로그램의 단추 상태를
    /// 못 읽기도 해서(늘 "안 눌림"), 읽힌 적이 있을 때만 단추 상태로 끌기를 끝낸다. 보통은 놓기 이벤트로 끝낸다.
    seen_down: bool,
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
    /// 패널 안에서 누른 채 (슬라이더를 끄는 중 등). 놓을 때까지 마우스 통과를 켜지 않는다.
    pressing: bool,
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
            pressing: false,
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
                let (w, h) = overlay_window_size(self.sim.scale);
                // 오른쪽 끝(패널 자리)을 그대로 두고 크기를 바꾼다
                match self.platform.bounds(self.hwnd) {
                    Some((x, y, old_w, _)) => {
                        let s = window.scale_factor();
                        let (pw, ph) = ((w * s).round() as i32, (h * s).round() as i32);
                        self.platform.place(self.hwnd, x + old_w - pw, y, pw, ph);
                    }
                    None => window.resize(size(px(w), px(h))),
                }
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
            seen_down: false,
        });
        self.pressing = true;
    }

    /// 끄는 중 커서를 따라 창을 옮긴다 (마우스 이동 이벤트와 주기 확인에서).
    fn follow_cursor(&mut self) {
        let (Some(drag), Some((x, y))) = (self.drag, self.platform.cursor()) else {
            return;
        };
        self.platform.move_to(
            self.hwnd,
            drag.window.0 + x - drag.cursor.0,
            drag.window.1 + y - drag.cursor.1,
        );
        crate::zorder_windows::note_user_drag();
    }

    /// 왼쪽 단추를 놓음: 끌기·누름을 끝낸다 (기존 `mouseup`으로 `stopPanelDrag`).
    pub fn release(&mut self) {
        self.drag = None;
        self.pressing = false;
    }

    #[cfg(test)]
    pub fn dragging(&self) -> bool {
        self.drag.is_some()
    }

    /// 주기 확인: 끌기 중이면 창을 옮기고, 커서가 패널 위인지에 따라 마우스 통과를 바꾼다.
    pub fn tick(&mut self, window: &mut Window) {
        let cursor = self.platform.cursor();
        let down = self.platform.left_down();
        match &mut self.drag {
            Some(drag) if down => drag.seen_down = true,
            // 놓기 이벤트를 놓쳐도 끝낸다 (단추 상태를 읽을 수 있을 때만)
            Some(drag) if drag.seen_down => self.release(),
            _ => {}
        }
        if self.drag.is_some() {
            self.follow_cursor();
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
        let through = !(over_panel || self.drag.is_some() || self.pressing);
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

/// 기존 `#overlayControlPanel`의 맵 크기·지도 불투명도 줄 (10px 이름, 고정폭 굵은 값).
fn slider_row(label: &str, text_id: &'static str, value: f64, slider: &Entity<SliderState>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child(label.to_string())
                .child(
                    div()
                        .id(text_id)
                        .font_family(crate::features::alert_card::MONO)
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::EMERALD_400))
                        .child(percent_text(value))
                        .test_support(),
                ),
        )
        // 기존 `accent-emerald-500`
        .child(
            Slider::new(slider)
                .bg(rgb(tw::EMERALD_500))
                .text_color(rgb(tw::EMERALD_500)),
        )
}

impl Render for OverlayView {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let panel_cell = self.panel_bounds.clone();
        let panel = div()
            .id("overlay-panel")
            .flex_none()
            .w(px(PANEL_WIDTH))
            .flex()
            .flex_col()
            .gap(px(10.))
            .p(px(12.))
            .rounded(px(12.))
            .bg(alpha(tw::SLATE_900, 0.9))
            .border_1()
            .border_color(alpha(tw::EMERALD_500, 0.25))
            .shadow_2xl()
            .occlude()
            .capture_any_mouse_down(cx.listener(|this, e: &MouseDownEvent, _, _| {
                if e.button == MouseButton::Left {
                    this.pressing = true;
                }
            }))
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
                    .pb(px(6.))
                    .mb(px(2.))
                    .border_b_1()
                    .border_color(alpha(tw::WHITE, 0.1))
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
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::EMERALD_300))
                            .child(icon("grip-horizontal", 14., tw::EMERALD_400))
                            .child("오버레이 제어"),
                    )
                    .child(
                        div()
                            .id("edit-btn")
                            .px(px(6.))
                            .py(px(2.))
                            .rounded(px(4.))
                            .bg(alpha(tw::RED_500, 0.1))
                            .border_1()
                            .border_color(alpha(tw::RED_500, 0.2))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::RED_400))
                            .cursor_pointer()
                            .hover(|s| s.bg(alpha(tw::RED_500, 0.2)))
                            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                            .key_click()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.back_to_editor(window, cx)),
                            )
                            .child("편집 복귀")
                            .test_support(),
                    )
                    .test_support(),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(slider_row(
                        "맵 크기",
                        "scale-text",
                        self.sim.scale,
                        &self.scale_slider,
                    ))
                    .child(slider_row(
                        "지도 불투명도",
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
        // 끄는 중·누른 중에는 커서가 어디 있든 (창이 마우스를 잡고 있다) 창 전체의 이동·놓기를 받는다.
        // 요소의 `on_mouse_move`는 그 요소 위에서만 와서, 커서가 패널을 벗어나면 끌기가 끊겼다.
        let this = cx.entity().downgrade();
        let events = canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let moved = this.clone();
                window.on_mouse_event(move |_: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        let _ = moved.update(cx, |v, _| v.follow_cursor());
                    }
                });
                let released = this.clone();
                window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                        let _ = released.update(cx, |v, _| v.release());
                    }
                });
            },
        )
        .absolute()
        .size_full();
        div()
            .id("overlay")
            .relative()
            .size_full()
            .flex()
            .flex_row()
            .items_start()
            .gap(px(PANEL_GAP))
            .child(events)
            .child(div().flex_none().child(map_layer(
                &self.sim,
                None,
                false,
                self.map_bounds.clone(),
            )))
            .child(panel)
    }
}
