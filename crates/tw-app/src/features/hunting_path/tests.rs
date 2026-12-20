//! 사냥터 동선 시뮬레이션 GPUI 테스트 (메모리 경로 저장소, 가짜 오버레이 창 조작, 메모리 도구 저장소).

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Entity, InputEvent as _, Modifiers, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, Point, SharedString, TestAppContext,
    point, px,
};
use tw_core::tools::hunting_path::{
    Ground, KEY_ARROWS, KEY_COLOR, KEY_LOOP, KEY_OPACITY, KEY_SCALE, PRESETS, PathPoint, Target,
};

use super::editor::EditorView;
use super::overlay::{OverlayView, POLL, overlay_window_size};
use super::{
    OverlayPlatform, OverlayPlatformHandle, PathSource, PathSourceHandle, hex_color, parse_color,
};
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target as MenuTarget, menu_target};
use crate::tool_store::{MemoryToolStore, ToolStoreHandle};
use crate::window_registry::WindowRegistry;

// ---------- 가짜들 ----------

fn ground(id: &str, name: &str) -> Ground {
    // (0,0) → (400,100), (100,100) → (400,200), (100,0) → (500,150)
    Ground {
        id: id.into(),
        name: name.into(),
        image: "없는그림.png".into(),
        s: 1.0,
        ox: 400.0,
        oy: 100.0,
        fx: 1.0,
        fy: 1.0,
        swap: false,
    }
}

#[derive(Default)]
struct Paths {
    grounds: Vec<Ground>,
    paths: RefCell<HashMap<String, Vec<PathPoint>>>,
    saves: RefCell<Vec<(String, Vec<PathPoint>)>>,
}

impl PathSource for Paths {
    fn grounds(&self) -> Vec<Ground> {
        self.grounds.clone()
    }
    fn path(&self, ground: &str) -> Vec<PathPoint> {
        self.paths.borrow().get(ground).cloned().unwrap_or_default()
    }
    fn save(&self, ground: &str, points: &[PathPoint]) {
        self.paths
            .borrow_mut()
            .insert(ground.to_string(), points.to_vec());
        self.saves
            .borrow_mut()
            .push((ground.to_string(), points.to_vec()));
    }
}

#[derive(Default)]
struct FakePlatform {
    prepared: Cell<usize>,
    through: RefCell<Vec<bool>>,
    bounds: Cell<Option<(i32, i32, i32, i32)>>,
    cursor: Cell<Option<(i32, i32)>>,
    left: Cell<bool>,
    moves: RefCell<Vec<(i32, i32)>>,
}

impl OverlayPlatform for FakePlatform {
    fn prepare(&self, _: Option<isize>) {
        self.prepared.set(self.prepared.get() + 1);
    }
    fn set_click_through(&self, _: Option<isize>, on: bool) {
        self.through.borrow_mut().push(on);
    }
    fn bounds(&self, _: Option<isize>) -> Option<(i32, i32, i32, i32)> {
        self.bounds.get()
    }
    fn move_to(&self, _: Option<isize>, x: i32, y: i32) {
        self.moves.borrow_mut().push((x, y));
        if let Some((_, _, w, h)) = self.bounds.get() {
            self.bounds.set(Some((x, y, w, h)));
        }
    }
    fn cursor(&self) -> Option<(i32, i32)> {
        self.cursor.get()
    }
    fn left_down(&self) -> bool {
        self.left.get()
    }
}

struct Setup {
    paths: Rc<Paths>,
    platform: Rc<FakePlatform>,
    store: Rc<MemoryToolStore>,
}

fn setup_with(
    cx: &mut TestAppContext,
    grounds: Vec<Ground>,
    saved: &[(&str, Vec<PathPoint>)],
) -> Setup {
    let paths = Rc::new(Paths {
        grounds,
        ..Default::default()
    });
    for (id, points) in saved {
        paths
            .paths
            .borrow_mut()
            .insert(id.to_string(), points.clone());
    }
    let platform = Rc::new(FakePlatform::default());
    let store = Rc::new(MemoryToolStore::default());
    let (p, f, s) = (paths.clone(), platform.clone(), store.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(PathSourceHandle(p));
        cx.set_global(OverlayPlatformHandle(f));
        cx.set_global(ToolStoreHandle(s));
    });
    Setup {
        paths,
        platform,
        store,
    }
}

fn setup(cx: &mut TestAppContext) -> Setup {
    setup_with(
        cx,
        vec![ground("a", "가 사냥터"), ground("b", "나 사냥터")],
        &[(
            "a",
            vec![
                PathPoint::new(0.0, 0.0, None),
                PathPoint::new(100.0, 100.0, None),
            ],
        )],
    )
}

fn stored(s: &Setup, key: &str) -> Option<String> {
    s.store.values.borrow().get(key).cloned()
}

fn saves(s: &Setup) -> usize {
    s.paths.saves.borrow().len()
}

// ---------- 창 다루기 ----------

fn find<V: 'static>(cx: &mut TestAppContext) -> Option<(AnyWindowHandle, Entity<V>)> {
    let windows = cx.update(|cx| cx.windows());
    windows.into_iter().find_map(|h| {
        let root = h.downcast::<gpui_kit::base::Root>()?;
        root.update(cx, |root, _, _| root.view().clone().downcast::<V>().ok())
            .ok()
            .flatten()
            .map(|v| (h, v))
    })
}

fn open_editor(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<EditorView>) {
    cx.update(|cx| WindowRegistry::toggle(super::ID, cx))
        .unwrap();
    cx.run_until_parked();
    let (h, v) = find::<EditorView>(cx).expect("편집 창");
    render(cx, h);
    (h, v)
}

fn render(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn click(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.render_frame(cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

/// 요소의 창 안 위치 (왼쪽 위 + 떨어진 거리)
fn at(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str, x: f32, y: f32) -> Point<Pixels> {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.find(id).bounds().origin + point(px(x), px(y))
    })
    .unwrap()
}

fn dispatch(cx: &mut TestAppContext, handle: AnyWindowHandle, event: gpui_kit::PlatformInput) {
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.dispatch_event(event, cx);
        window.render_frame(cx);
    })
    .unwrap();
}

fn down(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    position: Point<Pixels>,
    button: MouseButton,
    ctrl: bool,
) {
    let modifiers = Modifiers {
        control: ctrl,
        ..Default::default()
    };
    dispatch(
        cx,
        handle,
        MouseDownEvent {
            button,
            position,
            modifiers,
            click_count: 1,
            first_mouse: false,
        }
        .to_platform_input(),
    );
}

fn up(cx: &mut TestAppContext, handle: AnyWindowHandle, position: Point<Pixels>) {
    dispatch(
        cx,
        handle,
        MouseUpEvent {
            button: MouseButton::Left,
            position,
            modifiers: Modifiers::default(),
            click_count: 1,
        }
        .to_platform_input(),
    );
}

fn move_to(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    position: Point<Pixels>,
    pressed: bool,
) {
    dispatch(
        cx,
        handle,
        MouseMoveEvent {
            position,
            pressed_button: pressed.then_some(MouseButton::Left),
            modifiers: Modifiers::default(),
        }
        .to_platform_input(),
    );
}

/// 지도 픽셀 위치 누름
fn map_down(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    x: f32,
    y: f32,
    button: MouseButton,
    ctrl: bool,
) {
    let p = at(cx, h, "map", x, y);
    down(cx, h, p, button, ctrl);
}

fn points(cx: &mut TestAppContext, view: &Entity<EditorView>) -> Vec<(f64, f64, Option<String>)> {
    view.read_with(cx, |v, _| {
        v.sim
            .points()
            .iter()
            .map(|p| (p.x, p.y, p.color.clone()))
            .collect()
    })
}

fn is_open(cx: &mut TestAppContext) -> bool {
    cx.update(|cx| cx.global::<WindowRegistry>().is_open(super::ID))
}

// ---------- 색 글 ----------

#[test]
fn color_text_round_trip() {
    assert_eq!(parse_color("#f00"), parse_color("#ff0000"));
    assert!(parse_color("red").is_none());
    assert!(parse_color("#12345").is_none());
    let c = parse_color("#34d399").unwrap();
    assert_eq!(hex_color(c.into()), "#34d399");
}

// ---------- 편집 창 ----------

#[gpui_kit::test]
fn opens_with_saved_path_and_tabs(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (h, view) = open_editor(cx);
    assert!(is_open(cx));
    assert_eq!(
        points(cx, &view),
        vec![(0.0, 0.0, None), (100.0, 100.0, None)]
    );
    for id in [
        "tab-0",
        "tab-1",
        "node-0",
        "node-1",
        "map",
        "overlay-btn",
        "clear-btn",
    ] {
        assert!(visible(cx, h, id), "{id}");
    }
    assert!(!visible(cx, h, "node-2"));
    assert!(!visible(cx, h, "segment-popup"));
    view.read_with(cx, |v, _| {
        assert_eq!(v.sim.scale, 1.0);
        assert_eq!(v.sim.opacity, 0.8);
        assert!(!v.sim.overlay);
    });
    // 여는 것만으로는 저장하지 않는다
    assert_eq!(saves(&s), 0);
}

#[gpui_kit::test]
fn ctrl_click_adds_and_inserts_points(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (h, view) = open_editor(cx);
    // 빈 곳 Ctrl+클릭 → 끝에 추가 (600,400) → 게임 (400,200)
    map_down(cx, h, 600., 400., MouseButton::Left, true);
    assert_eq!(points(cx, &view).len(), 3);
    assert_eq!(points(cx, &view)[2], (400.0, 200.0, None));
    assert_eq!(saves(&s), 1);
    assert!(visible(cx, h, "node-2"));
    // Ctrl 없이 빈 곳 클릭은 아무것도 하지 않는다
    map_down(cx, h, 600., 50., MouseButton::Left, false);
    assert_eq!(points(cx, &view).len(), 3);
    // 첫 선(400,100)-(400,200) 가운데 Ctrl+클릭 → 사이에 넣기
    map_down(cx, h, 400., 150., MouseButton::Left, true);
    let p = points(cx, &view);
    assert_eq!(p.len(), 4);
    assert_eq!((p[1].0, p[1].1), (50.0, 50.0));
    assert_eq!(saves(&s), 2);
    assert_eq!(s.paths.path("a").len(), 4);
}

#[gpui_kit::test]
fn drag_moves_node_and_saves_on_release(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (h, view) = open_editor(cx);
    let start = at(cx, h, "map", 400., 100.);
    down(cx, h, start, MouseButton::Left, false);
    view.read_with(cx, |v, _| assert_eq!(v.sim.dragging, Some(0)));
    let to = at(cx, h, "map", 500., 150.);
    move_to(cx, h, to, true);
    let p = points(cx, &view);
    assert_eq!((p[0].0, p[0].1), (100.0, 0.0));
    assert_eq!(saves(&s), 0);
    up(cx, h, to);
    view.read_with(cx, |v, _| assert_eq!(v.sim.dragging, None));
    assert_eq!(saves(&s), 1);
    assert_eq!(s.paths.path("a")[0].x, 100.0);
}

#[gpui_kit::test]
fn hover_marks_node_and_segment(cx: &mut TestAppContext) {
    setup(cx);
    let (h, view) = open_editor(cx);
    let p = at(cx, h, "map", 400., 200.);
    move_to(cx, h, p, false);
    view.read_with(cx, |v, _| assert_eq!(v.hover, Some(Target::Node(1))));
    let p = at(cx, h, "map", 401., 150.);
    move_to(cx, h, p, false);
    view.read_with(cx, |v, _| assert_eq!(v.hover, Some(Target::Segment(0))));
    let p = at(cx, h, "map", 700., 450.);
    move_to(cx, h, p, false);
    view.read_with(cx, |v, _| assert_eq!(v.hover, None));
}

#[gpui_kit::test]
fn right_click_deletes_node(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (h, view) = open_editor(cx);
    map_down(cx, h, 400., 200., MouseButton::Right, false);
    assert_eq!(points(cx, &view), vec![(0.0, 0.0, None)]);
    assert_eq!(saves(&s), 1);
    assert!(!visible(cx, h, "node-1"));
}

#[gpui_kit::test]
fn segment_popup_sets_line_color(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (h, view) = open_editor(cx);
    map_down(cx, h, 400., 150., MouseButton::Right, false);
    assert!(visible(cx, h, "segment-popup"));
    view.read_with(cx, |v, _| {
        assert_eq!(v.sim.popup, Some(0));
        assert!(v.popup_at.is_some());
    });
    click(cx, h, "seg-color-1");
    assert_eq!(points(cx, &view)[0].2.as_deref(), Some(PRESETS[1].0));
    assert_eq!(saves(&s), 1);
    assert!(!visible(cx, h, "segment-popup"));

    // 팝업 밖을 누르면 닫힌다
    map_down(cx, h, 400., 150., MouseButton::Right, false);
    assert!(visible(cx, h, "segment-popup"));
    down(cx, h, point(px(4.), px(400.)), MouseButton::Left, false);
    assert!(!visible(cx, h, "segment-popup"));
    view.read_with(cx, |v, _| assert_eq!(v.sim.popup, None));
    assert_eq!(saves(&s), 1);
}

#[gpui_kit::test]
fn controls_store_color_arrows_loop(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (h, view) = open_editor(cx);
    click(cx, h, "color-2");
    view.read_with(cx, |v, _| assert_eq!(v.sim.color, PRESETS[2].0));
    assert_eq!(stored(&s, KEY_COLOR).as_deref(), Some(PRESETS[2].0));
    click(cx, h, "arrows");
    assert_eq!(stored(&s, KEY_ARROWS).as_deref(), Some("true"));
    click(cx, h, "arrows");
    assert_eq!(stored(&s, KEY_ARROWS).as_deref(), Some("false"));
    click(cx, h, "loop");
    assert_eq!(stored(&s, KEY_LOOP).as_deref(), Some("true"));
    view.read_with(cx, |v, _| {
        assert!(!v.sim.arrows && v.sim.looped);
        // 연결하면 선이 하나 더 생긴다
        assert_eq!(v.sim.scene().lines.len(), 2);
    });
}

#[gpui_kit::test]
fn reopens_with_stored_settings(cx: &mut TestAppContext) {
    let s = setup(cx);
    s.store
        .values
        .borrow_mut()
        .insert(KEY_COLOR.into(), "#60a5fa".into());
    s.store
        .values
        .borrow_mut()
        .insert(KEY_ARROWS.into(), "true".into());
    let (_, view) = open_editor(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.sim.color, "#60a5fa");
        assert!(v.sim.arrows && !v.sim.looped);
    });
}

#[gpui_kit::test]
fn tabs_switch_ground(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (h, view) = open_editor(cx);
    click(cx, h, "tab-1");
    view.read_with(cx, |v, _| assert_eq!(v.sim.current, Some(1)));
    assert!(points(cx, &view).is_empty());
    assert!(!visible(cx, h, "node-0"));
    map_down(cx, h, 400., 100., MouseButton::Left, true);
    assert_eq!(s.paths.path("b"), vec![PathPoint::new(0.0, 0.0, None)]);
    click(cx, h, "tab-0");
    assert_eq!(points(cx, &view).len(), 2);
}

#[gpui_kit::test]
fn clear_asks_first(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (h, view) = open_editor(cx);
    click(cx, h, "clear-btn");
    assert!(visible(cx, h, "clear-confirm"));
    click(cx, h, "clear-cancel");
    assert!(!visible(cx, h, "clear-confirm"));
    assert_eq!(points(cx, &view).len(), 2);
    assert_eq!(saves(&s), 0);
    click(cx, h, "clear-btn");
    click(cx, h, "clear-ok");
    assert!(points(cx, &view).is_empty());
    assert!(s.paths.path("a").is_empty());
    assert_eq!(saves(&s), 1);
}

#[gpui_kit::test]
fn no_grounds_shows_message(cx: &mut TestAppContext) {
    setup_with(cx, vec![], &[]);
    let (h, view) = open_editor(cx);
    view.read_with(cx, |v, _| assert!(v.sim.ground().is_none()));
    assert!(!visible(cx, h, "map"));
    click(cx, h, "overlay-btn");
    cx.run_until_parked();
    assert!(find::<OverlayView>(cx).is_none());
}

#[gpui_kit::test]
fn escape_and_close_button_close_editor(cx: &mut TestAppContext) {
    setup(cx);
    let (h, _) = open_editor(cx);
    cx.update_window(h, |_, window, cx| window.press("escape", cx))
        .unwrap();
    cx.run_until_parked();
    assert!(!is_open(cx));
    assert!(cx.update(|cx| cx.windows().is_empty()));

    let (h, _) = open_editor(cx);
    click(cx, h, "close");
    cx.run_until_parked();
    assert!(!is_open(cx));
}

// ---------- 오버레이 ----------

fn enter_overlay(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<OverlayView>) {
    let (h, _) = open_editor(cx);
    click(cx, h, "overlay-btn");
    cx.run_until_parked();
    let (oh, ov) = find::<OverlayView>(cx).expect("오버레이 창");
    render(cx, oh);
    (oh, ov)
}

fn viewport(cx: &mut TestAppContext, h: AnyWindowHandle) -> (f32, f32) {
    cx.update_window(h, |_, window, _| {
        // 테스트 창의 resize는 창 경계만 바꾼다
        let s = window.bounds().size;
        (f32::from(s.width), f32::from(s.height))
    })
    .unwrap()
}

#[gpui_kit::test]
fn overlay_replaces_editor_window(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (oh, ov) = enter_overlay(cx);
    assert!(find::<EditorView>(cx).is_none());
    assert!(is_open(cx));
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
    assert_eq!(s.platform.prepared.get(), 1);
    ov.read_with(cx, |v, _| {
        assert!(v.sim.overlay);
        assert_eq!(v.sim.scale, 0.7);
        assert_eq!(v.sim.opacity, 0.2);
        assert!(v.click_through);
        assert_eq!(v.sim.points().len(), 2);
    });
    assert_eq!(stored(&s, KEY_SCALE).as_deref(), Some("0.7"));
    assert_eq!(stored(&s, KEY_OPACITY).as_deref(), Some("0.2"));
    // 맵 100% 828×496 + 사이 8 + 패널 180 (배율과 상관없이 고정)
    assert_eq!(overlay_window_size(), (1016., 496.));
    assert_eq!(viewport(cx, oh), overlay_window_size());
    // 패널은 맵 오른쪽 밖, 위끝을 맞춘다 (사용자 요청: 기존은 맵 위에 겹쳤다)
    cx.update_window(oh, |_, window, cx| {
        window.render_frame(cx);
        let map = window.find("map").bounds();
        let panel = window.find("overlay-panel").bounds();
        assert!(panel.left() >= map.right(), "{panel:?} / {map:?}");
        assert_eq!(panel.top(), map.top());
        assert!(
            f32::from(panel.size.height) <= super::overlay::PANEL_HEIGHT,
            "패널 높이 {}",
            f32::from(panel.size.height)
        );
    })
    .unwrap();
    // 점은 숨기고 패널만 보인다
    assert!(!visible(cx, oh, "node-0"));
    for id in [
        "map",
        "overlay-panel",
        "panel-grip",
        "edit-btn",
        "scale-text",
        "opacity-text",
    ] {
        assert!(visible(cx, oh, id), "{id}");
    }
}

#[gpui_kit::test]
fn overlay_uses_stored_scale_and_opacity(cx: &mut TestAppContext) {
    let s = setup(cx);
    s.store
        .values
        .borrow_mut()
        .insert(KEY_SCALE.into(), "0.5".into());
    s.store
        .values
        .borrow_mut()
        .insert(KEY_OPACITY.into(), "0".into());
    let (oh, ov) = enter_overlay(cx);
    ov.read_with(cx, |v, _| {
        assert_eq!(v.sim.scale, 0.5);
        assert_eq!(v.sim.opacity, 0.0);
    });
    // 창은 고정
    assert_eq!(viewport(cx, oh), (1016., 496.));
}

#[gpui_kit::test]
fn overlay_sliders_resize_and_store(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (oh, ov) = enter_overlay(cx);
    cx.update_window(oh, |_, window, cx| {
        ov.update(cx, |v, cx| {
            v.set_scale_slider(1.0, window, cx);
            v.set_opacity_slider(0.6, window, cx);
        })
    })
    .unwrap();
    render(cx, oh);
    assert_eq!(stored(&s, KEY_SCALE).as_deref(), Some("1"));
    assert_eq!(stored(&s, KEY_OPACITY).as_deref(), Some("0.6"));
    assert_eq!(viewport(cx, oh), (1016., 496.));
    ov.read_with(cx, |v, _| {
        assert_eq!(v.sim.scale, 1.0);
        assert_eq!(v.sim.opacity, 0.6);
    });
}

#[gpui_kit::test]
fn overlay_click_through_follows_panel(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (oh, ov) = enter_overlay(cx);
    s.platform.bounds.set(Some((100, 200, 580, 347)));
    let scale = cx
        .update_window(oh, |_, window, _| window.scale_factor())
        .unwrap();
    let panel = at(cx, oh, "overlay-panel", 5., 5.);
    let inside = (
        100 + (f32::from(panel.x) * scale) as i32,
        200 + (f32::from(panel.y) * scale) as i32,
    );
    // 패널 밖: 계속 통과 (바꿀 일이 없다)
    s.platform.cursor.set(Some((110, 500)));
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    assert!(s.platform.through.borrow().is_empty());
    // 패널 위: 마우스를 받는다
    s.platform.cursor.set(Some(inside));
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    assert_eq!(*s.platform.through.borrow(), vec![false]);
    ov.read_with(cx, |v, _| assert!(!v.click_through));
    // 다시 밖
    s.platform.cursor.set(Some((110, 500)));
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    assert_eq!(*s.platform.through.borrow(), vec![false, true]);
}

#[gpui_kit::test]
fn overlay_panel_header_drags_window(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (oh, ov) = enter_overlay(cx);
    s.platform.bounds.set(Some((100, 200, 580, 347)));
    s.platform.cursor.set(Some((600, 220)));
    s.platform.left.set(true);
    let grip = at(cx, oh, "panel-grip", 4., 4.);
    down(cx, oh, grip, MouseButton::Left, false);
    ov.read_with(cx, |v, _| assert!(v.dragging()));
    s.platform.cursor.set(Some((640, 250)));
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    assert_eq!(s.platform.moves.borrow().last(), Some(&(140, 230)));
    // 끄는 중에는 통과하지 않는다
    ov.read_with(cx, |v, _| assert!(!v.click_through));
    s.platform.left.set(false);
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    ov.read_with(cx, |v, _| assert!(!v.dragging()));
    let moves = s.platform.moves.borrow().len();
    s.platform.cursor.set(Some((700, 300)));
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    assert_eq!(s.platform.moves.borrow().len(), moves);
}

#[gpui_kit::test]
fn edit_button_returns_to_editor(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (oh, _) = enter_overlay(cx);
    click(cx, oh, "edit-btn");
    cx.run_until_parked();
    assert!(find::<OverlayView>(cx).is_none());
    let (h, view) = find::<EditorView>(cx).expect("편집 창");
    assert!(is_open(cx));
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
    view.read_with(cx, |v, _| {
        assert!(!v.sim.overlay);
        assert_eq!(v.sim.scale, 1.0);
        assert_eq!(v.sim.opacity, 0.8);
        assert_eq!(v.sim.points().len(), 2);
    });
    // 오버레이 값은 그대로 남는다
    assert_eq!(stored(&s, KEY_SCALE).as_deref(), Some("0.7"));
    render(cx, h);
    assert!(visible(cx, h, "node-1"));
}

#[gpui_kit::test]
fn menu_toggles_current_window(cx: &mut TestAppContext) {
    setup(cx);
    assert_eq!(
        menu_target(tw_core::launcher::MenuAction::ToggleHuntingPathSimulator),
        MenuTarget::Feature(super::ID)
    );
    enter_overlay(cx);
    // 오버레이가 열려 있을 때 메뉴를 다시 누르면 오버레이 창을 닫는다
    cx.update(|cx| WindowRegistry::toggle(super::ID, cx))
        .unwrap();
    cx.run_until_parked();
    assert!(!is_open(cx));
    assert!(cx.update(|cx| cx.windows().is_empty()));
}

/// 게임이 앞에 있어 단추 상태를 못 읽어도(늘 "안 눌림") 머리를 끌면 창이 따라오고, 놓으면 멈춘다.
#[gpui_kit::test]
fn overlay_drag_works_when_button_state_is_unreadable(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (oh, ov) = enter_overlay(cx);
    s.platform.bounds.set(Some((100, 200, 580, 347)));
    s.platform.cursor.set(Some((600, 220)));
    s.platform.left.set(false);
    let grip = at(cx, oh, "panel-grip", 4., 4.);
    down(cx, oh, grip, MouseButton::Left, false);
    // 커서가 패널을 벗어난 자리(맵 위)의 이동도 바로 따라간다 (주기 확인을 기다리지 않음)
    s.platform.cursor.set(Some((620, 240)));
    move_to(cx, oh, point(px(5.), px(5.)), true);
    assert_eq!(s.platform.moves.borrow().last(), Some(&(120, 220)));
    s.platform.cursor.set(Some((640, 250)));
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    ov.read_with(cx, |v, _| assert!(v.dragging()));
    assert_eq!(s.platform.moves.borrow().last(), Some(&(140, 230)));
    // 놓기 이벤트로 끝난다
    up(cx, oh, grip);
    ov.read_with(cx, |v, _| assert!(!v.dragging()));
    let moves = s.platform.moves.borrow().len();
    s.platform.cursor.set(Some((700, 300)));
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    assert_eq!(s.platform.moves.borrow().len(), moves);
}

/// 패널 안에서 누른 채(슬라이더 끌기) 커서가 패널 밖으로 나가도 놓을 때까지 마우스 통과를 켜지 않는다
/// (맵 크기를 바꾸면 창이 줄어 패널이 커서 밑에서 빠져 통과가 계속 켜졌다 꺼지며 깜박였다).
#[gpui_kit::test]
fn overlay_keeps_input_while_pressing_in_panel(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (oh, ov) = enter_overlay(cx);
    s.platform.bounds.set(Some((100, 200, 580, 347)));
    let scale = cx
        .update_window(oh, |_, window, _| window.scale_factor())
        .unwrap();
    let p = at(cx, oh, "scale-text", 2., 2.);
    s.platform.cursor.set(Some((
        100 + (f32::from(p.x) * scale) as i32,
        200 + (f32::from(p.y) * scale) as i32,
    )));
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    ov.read_with(cx, |v, _| assert!(!v.click_through));
    down(cx, oh, p, MouseButton::Left, false);
    // 패널 밖으로
    s.platform.cursor.set(Some((110, 500)));
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    ov.read_with(cx, |v, _| assert!(!v.click_through));
    up(cx, oh, point(px(10.), px(300.)));
    cx.executor().advance_clock(POLL * 2);
    cx.run_until_parked();
    ov.read_with(cx, |v, _| assert!(v.click_through));
}

/// 맵 크기를 바꾸면 창은 그대로 두고 맵만 패널 왼쪽에 위끝을 맞춰 줄어든다 (오른쪽 위 고정, 깜박임 없음).
#[gpui_kit::test]
fn overlay_scale_keeps_window_and_panel_in_place(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (oh, ov) = enter_overlay(cx);
    let rects = |cx: &mut TestAppContext| {
        cx.update_window(oh, |_, window, cx| {
            window.render_frame(cx);
            (
                window.find("map").bounds(),
                window.find("overlay-panel").bounds(),
            )
        })
        .unwrap()
    };
    let (map, panel) = rects(cx);
    // 0.7: 580×347, 패널 바로 왼쪽 (사이 8), 위끝 0
    assert!((f32::from(map.size.width) - 579.6).abs() < 1.);
    assert_eq!(map.right() + px(8.), panel.left());
    assert_eq!(f32::from(map.top()), 0.);
    cx.update_window(oh, |_, window, cx| {
        ov.update(cx, |v, cx| v.set_scale_slider(0.3, window, cx))
    })
    .unwrap();
    let (map2, panel2) = rects(cx);
    assert_eq!(panel2, panel);
    assert_eq!(map2.right(), map.right());
    assert_eq!(map2.top(), map.top());
    assert!(map2.size.width < map.size.width);
    assert_eq!(viewport(cx, oh), (1016., 496.));
    // 창을 옮기지 않았다
    assert!(s.platform.moves.borrow().is_empty());
}
