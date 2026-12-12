//! 편집 창.

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::component::color_picker::{ColorPicker, ColorPickerEvent, ColorPickerState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::hunting_path::{
    Button, CLEAR_CONFIRM, PRESETS, Simulator, Target, hit_test, same_color,
};

use super::map::{MapBounds, canvas_frame, map_layer};
use super::{ID, TITLE, hex_color, overlay, parse_color, run_effects, stored, swap_window};
use crate::theme::{alpha, tw};
use crate::widgets::{button, icon, note};

type Cx<'a> = Context<'a, EditorView>;

const BACKGROUND: u32 = 0x0f121e;
/// 선 색 팝업 크기 (화면 밖으로 나가지 않게 맞출 때)
const POPUP_SIZE: (f32, f32) = (250., 48.);

/// 편집 창을 연다. `origin`이 있으면 그 자리(오버레이에서 돌아올 때)에 연다.
pub fn open(
    sim: Simulator,
    origin: Option<Point<Pixels>>,
    cx: &mut App,
) -> Result<AnyWindowHandle> {
    // 오버레이에서 돌아올 때는 그 자리에, 아니면 기억한 자리에 연다.
    let here = origin.is_some();
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: origin.unwrap_or(point(px(140.), px(60.))),
            size: size(px(860.), px(800.)),
        })),
        titlebar: Some(TitlebarOptions {
            title: Some(TITLE.into()),
            ..Default::default()
        }),
        is_resizable: false,
        ..Default::default()
    };
    let build =
        move |window: &mut Window, cx: &mut App| cx.new(|cx| EditorView::new(sim, window, cx));
    let (handle, _) = if here {
        crate::tool_window::open_here(ID, options, cx, build)
    } else {
        crate::tool_window::open(ID, options, cx, build)
    }?;
    Ok(handle)
}

fn hsla_of(text: &str) -> Hsla {
    parse_color(text)
        .map(Hsla::from)
        .unwrap_or_else(|| Hsla::from(rgb(tw::EMERALD_400)))
}

pub struct EditorView {
    pub sim: Simulator,
    pub hover: Option<Target>,
    /// 선 색 팝업 자리 (창 안)
    pub popup_at: Option<Point<Pixels>>,
    pub confirm_clear: bool,
    pub message: Option<SharedString>,
    map_bounds: MapBounds,
    color_picker: Entity<ColorPickerState>,
    segment_picker: Entity<ColorPickerState>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EditorView {
    pub fn new(sim: Simulator, window: &mut Window, cx: &mut Cx) -> Self {
        let color_picker =
            cx.new(|cx| ColorPickerState::new(window, cx).default_value(hsla_of(&sim.color)));
        let segment_picker =
            cx.new(|cx| ColorPickerState::new(window, cx).default_value(hsla_of(&sim.color)));
        let subscriptions = vec![
            cx.subscribe_in(
                &color_picker,
                window,
                |this, _, e: &ColorPickerEvent, _, cx| {
                    if let ColorPickerEvent::Change(Some(c)) = e {
                        this.set_color(&hex_color(*c), cx);
                    }
                },
            ),
            cx.subscribe_in(
                &segment_picker,
                window,
                |this, _, e: &ColorPickerEvent, _, cx| {
                    if let ColorPickerEvent::Change(Some(c)) = e {
                        this.popup_color(&hex_color(*c), false, cx);
                    }
                },
            ),
        ];
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        Self {
            sim,
            hover: None,
            popup_at: None,
            confirm_clear: false,
            message: None,
            map_bounds: Rc::new(Cell::new(None)),
            color_picker,
            segment_picker,
            focus,
            _subscriptions: subscriptions,
        }
    }

    /// 맡긴 일을 하고 다시 그린다.
    fn commit(&mut self, cx: &mut Cx) {
        if let Err(e) = run_effects(&mut self.sim, cx) {
            self.message = Some(e.into());
        }
        if self.sim.popup.is_none() {
            self.popup_at = None;
        }
        cx.notify();
    }

    /// 창 안 위치 → 지도 기준 위치
    fn local(&self, position: Point<Pixels>) -> Option<(f64, f64)> {
        let b = self.map_bounds.get()?;
        Some((
            f64::from(f32::from(position.x - b.origin.x)),
            f64::from(f32::from(position.y - b.origin.y)),
        ))
    }

    fn target_at(&self, x: f64, y: f64) -> Target {
        hit_test(&self.sim.scene(), false, x, y)
    }

    /// 지도 위 누름
    pub fn map_down(
        &mut self,
        position: Point<Pixels>,
        button: Button,
        ctrl: bool,
        window: &mut Window,
        cx: &mut Cx,
    ) {
        let Some((x, y)) = self.local(position) else {
            return;
        };
        let target = self.target_at(x, y);
        self.sim.mouse_down(target, x, y, button, ctrl);
        if button == Button::Right {
            self.sim.context_menu(target);
            if self.sim.popup.is_some() {
                self.popup_at = Some(position);
                let value = hsla_of(&self.sim.picker);
                self.segment_picker
                    .update(cx, |s, cx| s.set_value(value, window, cx));
            }
        }
        self.hover = Some(target).filter(|t| matches!(t, Target::Node(_) | Target::Segment(_)));
        self.commit(cx);
    }

    /// 창 다른 곳 누름 (선 색 팝업을 닫는다)
    pub fn outside_down(&mut self, button: Button, cx: &mut Cx) {
        if self.sim.popup.is_some() {
            self.sim
                .mouse_down(Target::Outside, 0.0, 0.0, button, false);
            self.commit(cx);
        }
    }

    pub fn mouse_move(&mut self, position: Point<Pixels>, cx: &mut Cx) {
        let Some((x, y)) = self.local(position) else {
            return;
        };
        let dragging = self.sim.dragging.is_some();
        if dragging {
            self.sim.mouse_move(x, y);
        }
        let inside = x >= 0.0
            && y >= 0.0
            && x <= tw_core::tools::hunting_path::MAP_WIDTH * self.sim.scale
            && y <= tw_core::tools::hunting_path::MAP_HEIGHT * self.sim.scale;
        let hover = if inside {
            Some(self.target_at(x, y)).filter(|t| matches!(t, Target::Node(_) | Target::Segment(_)))
        } else {
            None
        };
        if dragging || hover != self.hover {
            self.hover = hover;
            cx.notify();
        }
    }

    pub fn mouse_up(&mut self, cx: &mut Cx) {
        if self.sim.dragging.is_some() {
            self.sim.mouse_up();
            self.commit(cx);
        }
    }

    pub fn popup_color(&mut self, color: &str, close: bool, cx: &mut Cx) {
        self.sim.popup_color(color, close);
        self.commit(cx);
    }

    pub fn set_color(&mut self, color: &str, cx: &mut Cx) {
        self.sim.set_color(color);
        self.commit(cx);
    }

    pub fn set_color_and_picker(&mut self, color: &str, window: &mut Window, cx: &mut Cx) {
        self.set_color(color, cx);
        let value = hsla_of(color);
        self.color_picker
            .update(cx, |s, cx| s.set_value(value, window, cx));
    }

    pub fn toggle_arrows(&mut self, cx: &mut Cx) {
        let on = !self.sim.arrows;
        self.sim.set_arrows(on);
        self.commit(cx);
    }

    pub fn toggle_loop(&mut self, cx: &mut Cx) {
        let on = !self.sim.looped;
        self.sim.set_loop(on);
        self.commit(cx);
    }

    pub fn switch_ground(&mut self, index: usize, cx: &mut Cx) {
        self.sim.switch_ground(index);
        self.hover = None;
        self.commit(cx);
    }

    pub fn ask_clear(&mut self, cx: &mut Cx) {
        if self.sim.current.is_some() {
            self.confirm_clear = true;
            cx.notify();
        }
    }

    pub fn answer_clear(&mut self, ok: bool, cx: &mut Cx) {
        self.confirm_clear = false;
        if ok {
            self.sim.clear();
        }
        self.commit(cx);
    }

    /// 오버레이 모드로 바꾼다: 이 자리에 오버레이 창을 열고 편집 창을 닫는다.
    pub fn enter_overlay(&mut self, window: &mut Window, cx: &mut Cx) {
        self.sim.mouse_up();
        self.sim.close_popup();
        self.sim.enable_overlay(&stored(cx));
        if let Err(e) = run_effects(&mut self.sim, cx) {
            self.message = Some(e.into());
        }
        let origin = window.bounds().origin;
        match overlay::open(self.sim.clone(), origin, cx) {
            Ok(handle) => swap_window(handle, window, cx),
            Err(e) => {
                self.sim.disable_overlay();
                let _ = run_effects(&mut self.sim, cx);
                self.message = Some(format!("오버레이 창을 열지 못했습니다. {e}").into());
                cx.notify();
            }
        }
    }
}

impl Render for EditorView {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let viewport = window.viewport_size();
        render(self, viewport, cx)
    }
}

// ---------- 그리기 ----------

fn header(view: &EditorView, cx: &mut Cx) -> Div {
    let tabs = view.sim.grounds.iter().enumerate().map(|(i, g)| {
        let active = view.sim.current == Some(i);
        div()
            .id(SharedString::from(format!("tab-{i}")))
            .px(px(16.))
            .flex()
            .items_center()
            .rounded(px(8.))
            .border_1()
            .text_size(px(12.))
            .font_weight(FontWeight::BLACK)
            .cursor_pointer()
            .when(active, |d| {
                d.bg(alpha(tw::EMERALD_400, 0.2))
                    .border_color(alpha(tw::EMERALD_400, 0.3))
                    .text_color(rgb(0xf8fafc))
            })
            .when(!active, |d| {
                d.border_color(alpha(tw::WHITE, 0.0))
                    .text_color(rgb(tw::SLATE_500))
                    .hover(|s| s.bg(alpha(tw::WHITE, 0.05)).text_color(rgb(tw::SLATE_400)))
            })
            .on_click(cx.listener(move |this, _, _, cx| this.switch_ground(i, cx)))
            .child(g.name.clone())
            .test_support()
    });
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(10.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(
            div()
                .size(px(34.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(alpha(tw::EMERALD_400, 0.1))
                .border_1()
                .border_color(alpha(tw::EMERALD_400, 0.2))
                .child(icon("map", 18., tw::EMERALD_400)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::EMERALD_100))
                        .child(TITLE),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(alpha(tw::EMERALD_400, 0.6))
                        .child("Hunting Path Simulator"),
                ),
        )
        .child(
            div()
                .flex()
                .h(px(40.))
                .ml(px(16.))
                .p(px(4.))
                .gap(px(2.))
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.4))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .children(tabs),
        )
        .child(div().flex_1())
        .child(
            div()
                .id("close")
                .p(px(4.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                .child(icon("x", 17., tw::SLATE_400))
                .test_support(),
        )
}

fn map_area(view: &EditorView, cx: &mut Cx) -> AnyElement {
    if view.sim.ground().is_none() {
        return div()
            .w(px(828.))
            .h(px(496.))
            .flex()
            .items_center()
            .justify_center()
            .child(note("사냥터 정보를 불러오지 못했습니다."))
            .into_any_element();
    }
    let cursor = match (view.sim.dragging, view.hover) {
        (Some(_), _) => CursorStyle::ClosedHand,
        (None, Some(Target::Node(_))) => CursorStyle::OpenHand,
        (None, Some(Target::Segment(_))) => CursorStyle::DragCopy,
        _ => CursorStyle::Crosshair,
    };
    let down = |button: Button| {
        cx.listener(
            move |this: &mut EditorView, e: &MouseDownEvent, window, cx| {
                cx.stop_propagation();
                this.map_down(e.position, button, e.modifiers.control, window, cx);
            },
        )
    };
    canvas_frame(
        div()
            .id("map-area")
            .rounded(px(12.))
            .overflow_hidden()
            .cursor(cursor)
            .on_mouse_down(MouseButton::Left, down(Button::Left))
            .on_mouse_down(MouseButton::Right, down(Button::Right))
            .child(map_layer(
                &view.sim,
                view.hover,
                true,
                view.map_bounds.clone(),
            )),
        false,
    )
    .into_any_element()
}

fn swatch(id: SharedString, color: &str, size: f32, ring: bool) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(size))
        .flex_none()
        .rounded_full()
        .bg(parse_color(color).unwrap_or(rgb(tw::EMERALD_400)))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .cursor_pointer()
        .when(ring, |d| d.border_2().border_color(rgb(tw::WHITE)))
}

fn check(id: &'static str, on: bool, icon_name: &str, label: &str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .cursor_pointer()
        .text_color(rgb(tw::SLATE_400))
        .hover(|s| s.text_color(rgb(tw::SLATE_200)))
        .child(
            div()
                .size(px(14.))
                .flex_none()
                .rounded(px(3.))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.2))
                .bg(if on {
                    rgb(tw::EMERALD_500)
                } else {
                    alpha(tw::BLACK, 0.3)
                })
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| d.child(icon("check", 11., tw::WHITE))),
        )
        .child(icon(icon_name, 14., tw::SLATE_400))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .child(label.to_string()),
        )
}

fn divider() -> Div {
    div().h(px(16.)).w(px(1.)).bg(alpha(tw::WHITE, 0.1))
}

fn controls(view: &EditorView, cx: &mut Cx) -> Div {
    let swatches = PRESETS.iter().enumerate().map(|(i, &(c, _))| {
        swatch(
            SharedString::from(format!("color-{i}")),
            c,
            24.,
            same_color(c, &view.sim.color),
        )
        .on_click(cx.listener(move |this, _, window, cx| this.set_color_and_picker(c, window, cx)))
        .test_support()
    });
    div()
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .w(px(828.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_900, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(24.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_400))
                                .child(icon("palette", 14., tw::SLATE_400))
                                .child("선 색상"),
                        )
                        .child(div().flex().items_center().gap(px(8.)).children(swatches))
                        .child(ColorPicker::new(&view.color_picker)),
                )
                .child(divider())
                .child(
                    check("arrows", view.sim.arrows, "move-right", "진행 방향 표시")
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_arrows(cx)))
                        .test_support(),
                )
                .child(divider())
                .child(
                    check("loop", view.sim.looped, "infinity", "시작-끝 연결")
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_loop(cx)))
                        .test_support(),
                ),
        )
        .child(
            div()
                .id("overlay-btn")
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(10.))
                .py(px(6.))
                .rounded(px(8.))
                .bg(alpha(tw::EMERALD_400, 0.1))
                .border_1()
                .border_color(alpha(tw::EMERALD_400, 0.2))
                .text_size(px(11.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::EMERALD_400))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::EMERALD_400, 0.2)))
                .when(view.sim.ground().is_some(), |d| {
                    d.on_click(cx.listener(|this, _, window, cx| this.enter_overlay(window, cx)))
                })
                .child(icon("app-window", 14., tw::EMERALD_400))
                .child("오버레이 모드")
                .test_support(),
        )
}

fn guide(cx: &mut Cx) -> Div {
    let line = |a: &str, b: &str, c: &str| {
        div()
            .flex()
            .gap(px(4.))
            .child(a.to_string())
            .child(
                div()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_300))
                    .child(b.to_string()),
            )
            .child(c.to_string())
    };
    div()
        .flex()
        .flex_none()
        .items_start()
        .gap(px(12.))
        .w(px(844.))
        .px(px(18.))
        .py(px(14.))
        .rounded(px(16.))
        .bg(alpha(tw::SLATE_800, 0.3))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .size(px(32.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .bg(alpha(tw::EMERALD_400, 0.1))
                .border_1()
                .border_color(alpha(tw::EMERALD_400, 0.2))
                .child(icon("info", 16., tw::EMERALD_400)),
        )
        .child(
            div()
                .flex_1()
                .flex()
                .flex_col()
                .gap(px(2.))
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_500))
                .child(
                    div()
                        .mb(px(2.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_300))
                        .child("[단축키 안내]"),
                )
                .child(line("노드 중간 삽입: 맵 위", "경로 선", "을 Ctrl + 클릭"))
                .child(line("노드 끝에 추가: 맵의", "빈 공간", "을 Ctrl + 클릭"))
                .child(line("노드 삭제: 맵 위 노드", "마우스 우클릭", ""))
                .child(line("선 색상 변경: 맵 위", "경로 선", "을 마우스 우클릭")),
        )
        .child(
            div()
                .id("clear-btn")
                .flex()
                .flex_none()
                .items_center()
                .gap(px(6.))
                .px(px(12.))
                .py(px(8.))
                .ml(px(16.))
                .rounded(px(12.))
                .bg(alpha(tw::RED_500, 0.1))
                .border_1()
                .border_color(alpha(tw::RED_500, 0.2))
                .text_size(px(11.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::RED_400))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::RED_500, 0.2)))
                .on_click(cx.listener(|this, _, _, cx| this.ask_clear(cx)))
                .child(icon("trash", 14., tw::RED_400))
                .child("동선 초기화")
                .test_support(),
        )
}

fn popup(view: &EditorView, at: Point<Pixels>, viewport: Size<Pixels>, cx: &mut Cx) -> AnyElement {
    let max_x = f32::from(viewport.width) - POPUP_SIZE.0 - 12.;
    let max_y = f32::from(viewport.height) - POPUP_SIZE.1 - 12.;
    let mut x = f32::from(at.x);
    let mut y = f32::from(at.y);
    if x + POPUP_SIZE.0 > f32::from(viewport.width) {
        x = max_x;
    }
    if y + POPUP_SIZE.1 > f32::from(viewport.height) {
        y = max_y;
    }
    let (x, y) = (x.max(12.), y.max(12.));
    let stop = |button| {
        cx.listener(move |_: &mut EditorView, _: &MouseDownEvent, _, cx| {
            let _ = button;
            cx.stop_propagation();
        })
    };
    let swatches = PRESETS.iter().enumerate().map(|(i, &(c, _))| {
        swatch(SharedString::from(format!("seg-color-{i}")), c, 28., false)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, _: &MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.popup_color(c, true, cx);
                }),
            )
            .test_support()
    });
    div()
        .id("segment-popup")
        .absolute()
        .left(px(x))
        .top(px(y))
        .flex()
        .items_center()
        .gap(px(8.))
        .p(px(10.))
        .rounded(px(16.))
        .bg(alpha(tw::SLATE_950, 0.95))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .occlude()
        .on_mouse_down(MouseButton::Left, stop(0))
        .on_mouse_down(MouseButton::Right, stop(1))
        .children(swatches)
        .child(div().h(px(16.)).w(px(1.)).bg(alpha(tw::WHITE, 0.1)))
        .child(ColorPicker::new(&view.segment_picker))
        .test_support()
        .into_any_element()
}

fn confirm(cx: &mut Cx) -> AnyElement {
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .flex()
        .items_center()
        .justify_center()
        .bg(alpha(tw::BLACK, 0.55))
        .occlude()
        .child(
            div()
                .id("clear-confirm")
                .flex()
                .flex_col()
                .gap(px(14.))
                .p(px(18.))
                .w(px(340.))
                .rounded(px(12.))
                .bg(rgb(tw::SLATE_900))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.1))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .child(CLEAR_CONFIRM),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            button("clear-cancel", "취소", false)
                                .on_click(
                                    cx.listener(|this, _, _, cx| this.answer_clear(false, cx)),
                                )
                                .test_support(),
                        )
                        .child(
                            button("clear-ok", "확인", true)
                                .on_click(cx.listener(|this, _, _, cx| this.answer_clear(true, cx)))
                                .test_support(),
                        ),
                )
                .test_support(),
        )
        .into_any_element()
}

fn render(view: &EditorView, viewport: Size<Pixels>, cx: &mut Cx) -> impl IntoElement + use<> {
    let outside = |button: Button| {
        cx.listener(move |this: &mut EditorView, _: &MouseDownEvent, _, cx| {
            this.outside_down(button, cx)
        })
    };
    div()
        .id("editor")
        .track_focus(&view.focus)
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(BACKGROUND))
        .text_color(rgb(tw::SLATE_200))
        .capture_key_down(cx.listener(|_, e: &KeyDownEvent, window, _| {
            if e.keystroke.key == "escape" {
                window.remove_window();
            }
        }))
        .on_mouse_down(MouseButton::Left, outside(Button::Left))
        .on_mouse_down(MouseButton::Right, outside(Button::Right))
        .on_mouse_move(
            cx.listener(|this, e: &MouseMoveEvent, _, cx| this.mouse_move(e.position, cx)),
        )
        .on_mouse_up(
            MouseButton::Left,
            cx.listener(|this, _: &MouseUpEvent, _, cx| this.mouse_up(cx)),
        )
        .child(header(view, cx))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(16.))
                .p(px(4.))
                .pt(px(12.))
                .child(map_area(view, cx))
                .child(controls(view, cx))
                .child(guide(cx))
                .children(view.message.clone().map(|m| {
                    div()
                        .id("message")
                        .text_size(px(11.))
                        .text_color(rgb(tw::RED_300))
                        .child(m)
                        .test_support()
                })),
        )
        .children(view.popup_at.map(|at| popup(view, at, viewport, cx)))
        .when(view.confirm_clear, |d| d.child(confirm(cx)))
}
