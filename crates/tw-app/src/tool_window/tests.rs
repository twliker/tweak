use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::{AppContext as _, Context, Entity, IntoElement, ParentElement as _, Render};
use gpui_kit::{Bounds, TestAppContext, Window, WindowBounds, WindowOptions, point, px, size};
use serde_json::{Value, json};
use tw_core::app_behavior::{FIXED_POSITIONS_KEY, FOLLOW_GAME_KEY, SNAP_KEY};
use tw_core::{GameCorner, GameEvent, GameWindow, GameWindowId, Rect, RelativePosition};

use super::{Frame, TOOLS, WindowHost, WindowHostHandle, find, open};
use crate::app_settings::AppSettings;
use crate::app_settings::memory::MemorySettings;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureId;
use crate::features::{gallery, profiles, trade};
use crate::game_model::GameModel;

/// 테스트 창의 화면 배율. 아래 값은 모두 논리 픽셀이고, 창 조작과 저장은 물리 픽셀이다.
const SCALE: i32 = 2;

fn physical(r: Rect) -> Rect {
    Rect::new(r.x * SCALE, r.y * SCALE, r.width * SCALE, r.height * SCALE)
}

const SCREEN: Rect = Rect::new(0, 0, 2560, 1400);
const GAME: Rect = Rect::new(400, 100, 1600, 900);

struct FakeFrame(Cell<Rect>, Cell<bool>, Cell<Option<u64>>);

impl Frame for FakeFrame {
    fn bounds(&self) -> Option<Rect> {
        Some(self.0.get())
    }
    fn place(&self, rect: Rect) {
        self.0.set(rect);
    }
    fn shift(&self, x: i32, y: i32) {
        let r = self.0.get();
        self.0.set(Rect::new(x, y, r.width, r.height));
    }
    fn is_normal(&self) -> bool {
        self.1.get()
    }
    fn hand_focus_to(&self, game: u64) {
        self.2.set(Some(game));
    }
}

#[derive(Default)]
struct FakeHost {
    frames: RefCell<Vec<Rc<FakeFrame>>>,
    down: Cell<bool>,
}

impl WindowHost for FakeHost {
    fn frame(&self, window: &Window) -> Option<Rc<dyn Frame>> {
        assert_eq!(window.scale_factor(), SCALE as f32);
        let s = window.viewport_size();
        let frame = Rc::new(FakeFrame(
            Cell::new(Rect::new(
                0,
                0,
                f32::from(s.width) as i32 * SCALE,
                f32::from(s.height) as i32 * SCALE,
            )),
            Cell::new(true),
            Cell::new(None),
        ));
        self.frames.borrow_mut().push(frame.clone());
        Some(frame)
    }
    fn work_area(&self, _: Rect) -> Option<Rect> {
        Some(physical(SCREEN))
    }
    fn on_screen(&self, r: Rect) -> bool {
        let s = physical(SCREEN);
        r.x < s.right() && r.right() > 0 && r.y < s.bottom() && r.bottom() > 0
    }
    // 저장하는 거리는 논리 픽셀이라 물리 거리를 배율(2)로 나눈 값이다.
    fn scale(&self, _: Rect) -> f32 {
        SCALE as f32
    }
    fn left_down(&self) -> bool {
        self.down.get()
    }
}

struct Blank;

impl Render for Blank {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        gpui_kit::div().child("창")
    }
}

struct Bench {
    host: Rc<FakeHost>,
    model: Entity<GameModel>,
    dir: PathBuf,
}

impl Drop for Bench {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn bench(cx: &mut TestAppContext, name: &str) -> Bench {
    let dir = std::env::temp_dir().join(format!("tweak-tool-window-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let host = Rc::new(FakeHost::default());
    let model = cx.update(|cx| {
        gpui_kit::init(cx);
        AppSettings::init(Box::new(MemorySettings::default()), cx);
        DeviceSettings::init(&dir, cx);
        cx.set_global(WindowHostHandle(host.clone()));
        crate::app_behavior::watch_follow(cx);
        GameModel::init(cx)
    });
    Bench { host, model, dir }
}

impl Bench {
    /// 게임 창을 놓거나 옮긴다.
    fn game(&self, cx: &mut TestAppContext, bounds: Rect) {
        self.model.update(cx, |m, cx| {
            let game = GameWindow {
                id: GameWindowId(1),
                pid: 1,
                bounds: physical(bounds),
                minimized: false,
            };
            m.game = Some(game);
            cx.emit(GameEvent::Moved(game));
        });
        cx.run_until_parked();
    }

    fn open(&self, cx: &mut TestAppContext, id: FeatureId, w: f32, h: f32) -> Opened {
        let handle = cx.update(|cx| {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: point(px(10.), px(10.)),
                    size: size(px(w), px(h)),
                })),
                ..Default::default()
            };
            open(id, options, cx, |_, cx| cx.new(|_| Blank)).unwrap().0
        });
        cx.run_until_parked();
        Opened {
            handle,
            frame: self.host.frames.borrow().last().unwrap().clone(),
        }
    }
}

struct Opened {
    handle: gpui_kit::AnyWindowHandle,
    frame: Rc<FakeFrame>,
}

impl Opened {
    fn at(&self) -> (i32, i32) {
        let r = self.frame.0.get();
        (r.x / SCALE, r.y / SCALE)
    }

    fn size(&self) -> (i32, i32) {
        let r = self.frame.0.get();
        (r.width / SCALE, r.height / SCALE)
    }

    /// 사용자가 창을 옮기고 크기를 바꾼다.
    fn drag(&self, cx: &mut TestAppContext, rect: Rect) {
        self.frame.0.set(physical(rect));
        cx.simulate_window_resize(
            self.handle,
            size(px(rect.width as f32), px(rect.height as f32)),
        );
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
    }

    fn close(&self, cx: &mut TestAppContext) {
        cx.update_window(self.handle, |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();
    }
}

fn device(cx: &mut TestAppContext, key: &str) -> Option<Value> {
    cx.update(|cx| DeviceSettings::get(cx, key))
}

fn set(cx: &mut TestAppContext, key: &str, value: Value) {
    cx.update(|cx| DeviceSettings::set(cx, key, Some(value)).unwrap());
    cx.run_until_parked();
}

fn position(cx: &mut TestAppContext, id: FeatureId) -> Option<RelativePosition> {
    cx.update(|cx| {
        let p = AppSettings::get(cx).positions.get(id.0).copied()?;
        Some(RelativePosition::new(
            p.corner,
            p.offset_x / SCALE,
            p.offset_y / SCALE,
        ))
    })
}

#[test]
fn every_tool_is_listed_once() {
    for (i, t) in TOOLS.iter().enumerate() {
        assert!(TOOLS[..i].iter().all(|o| o.feature != t.feature));
        assert!(std::ptr::eq(find(t.feature).unwrap(), t));
    }
    assert!(find(FeatureId("없음")).is_none());
}

#[gpui_kit::test]
fn opens_beside_the_game_and_follows_it(cx: &mut TestAppContext) {
    let b = bench(cx, "follow");
    b.game(cx, GAME);
    // 처음 자리: 게임 오른쪽 위에서 (-450, 40)
    let w = b.open(cx, gallery::ID, 420., 720.);
    assert_eq!(w.at(), (1550, 140));
    assert_eq!(position(cx, gallery::ID), None);
    b.game(cx, Rect::new(500, 200, 1600, 900));
    assert_eq!(w.at(), (1650, 240));

    // 끄는 동안에는 저장하지 않고, 놓으면 저장한다.
    b.host.down.set(true);
    w.drag(cx, Rect::new(700, 300, 420, 720));
    assert_eq!(position(cx, gallery::ID), None);
    // 끄는 중에 게임 창이 움직여도 빼앗지 않는다.
    b.game(cx, Rect::new(510, 200, 1600, 900));
    assert_eq!(w.at(), (700, 300));
    b.game(cx, Rect::new(500, 200, 1600, 900));
    b.host.down.set(false);
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(
        position(cx, gallery::ID),
        Some(RelativePosition::new(GameCorner::TopRight, -700, 50))
    );
    // 다시 열면 그 자리, 게임이 움직이면 함께
    w.close(cx);
    b.game(cx, GAME);
    let w = b.open(cx, gallery::ID, 420., 720.);
    assert_eq!(w.at(), (600, 200));
    // 위치 초기화는 바로 반영한다.
    cx.update(|cx| AppSettings::update(cx, |s| s.positions.clear()));
    cx.run_until_parked();
    assert_eq!(w.at(), (1550, 140));
}

/// 게임 창을 끄는 동안(마우스를 누른 채) 앞서 옮긴 소식이 다음 옮기기보다 늦게 와도, 사용자가 이 창을 끈 것으로
/// 보지 않고 계속 따라간다.
#[gpui_kit::test]
fn keeps_following_while_the_game_is_dragged(cx: &mut TestAppContext) {
    let b = bench(cx, "game-drag");
    b.game(cx, GAME);
    let w = b.open(cx, gallery::ID, 420., 720.);
    b.host.down.set(true);
    for step in 1..=5 {
        let x = 400 + step * 20;
        b.game(cx, Rect::new(x, 100, 1600, 900));
        // 다음 자리를 정했지만 아직 옮기기 전에, 앞 자리로 옮겨졌다는 소식이 온다
        b.model.update(cx, |m, cx| {
            let mut game = m.game.unwrap();
            game.bounds = physical(Rect::new(x + 10, 100, 1600, 900));
            m.game = Some(game);
            cx.emit(GameEvent::Moved(game));
        });
        cx.simulate_window_resize(w.handle, size(px(420.), px(720.)));
        cx.run_until_parked();
        assert_eq!(w.at(), (1550 + step * 20 + 10, 140));
    }
    // 손을 떼도 옮긴 것으로 저장하지 않는다
    b.host.down.set(false);
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(position(cx, gallery::ID), None);
    // 이어서 사용자가 직접 끌면 저장한다
    w.drag(cx, Rect::new(700, 300, 420, 720));
    assert!(position(cx, gallery::ID).is_some());
}

#[gpui_kit::test]
fn size_is_kept_and_shared_settings_apply(cx: &mut TestAppContext) {
    let b = bench(cx, "size");
    b.game(cx, GAME);
    let w = b.open(cx, gallery::ID, 420., 720.);
    w.drag(cx, Rect::new(1550, 140, 600, 800));
    assert_eq!(
        device(cx, "managedWindowSizes"),
        Some(json!({"gallery": {"width": 600, "height": 800}}))
    );
    // 크기만 바꾸면 자리는 저장하지 않는다.
    assert_eq!(position(cx, gallery::ID), None);
    w.close(cx);
    let w = b.open(cx, gallery::ID, 420., 720.);
    assert_eq!(w.size(), (600, 800));
    // 설정 공유로 들어온 크기는 열린 창에 바로, 화면보다 크면 줄여서
    set(
        cx,
        "managedWindowSizes",
        json!({"gallery": {"width": 500, "height": 9000}}),
    );
    assert_eq!(w.size(), (500, 1360));
}

#[gpui_kit::test]
fn stays_put_while_not_following(cx: &mut TestAppContext) {
    let b = bench(cx, "fixed");
    b.game(cx, GAME);
    let w = b.open(cx, trade::ID, 440., 720.);
    assert_eq!(w.at(), (1550, 140));
    set(cx, FOLLOW_GAME_KEY, json!(false));
    b.game(cx, Rect::new(0, 0, 1600, 900));
    assert_eq!(w.at(), (1550, 140));
    assert_eq!(
        device(cx, FIXED_POSITIONS_KEY),
        Some(json!({"trade": [3100, 280]}))
    );
    assert_eq!(
        position(cx, trade::ID),
        Some(RelativePosition::new(GameCorner::TopRight, -25, 70))
    );
    // 켜면 그 자리에서부터 따라가고, 지난 화면 위치는 남기지 않는다.
    set(cx, FOLLOW_GAME_KEY, json!(true));
    assert_eq!(w.at(), (1550, 140));
    assert_eq!(device(cx, FIXED_POSITIONS_KEY), None);
    b.game(cx, Rect::new(100, 0, 1600, 900));
    assert_eq!(w.at(), (1650, 140));
    set(cx, FOLLOW_GAME_KEY, json!(false));
    assert_eq!(w.at(), (1650, 140));
}

#[gpui_kit::test]
fn minimized_window_catches_up_when_restored(cx: &mut TestAppContext) {
    let b = bench(cx, "minimized");
    b.game(cx, GAME);
    let w = b.open(cx, gallery::ID, 420., 720.);
    w.frame.1.set(false);
    // 최소화하면 창이 화면 밖으로 간다. 그 자리와 크기는 저장하지 않는다.
    w.drag(cx, Rect::new(-16_000, -16_000, 80, 20));
    b.game(cx, Rect::new(500, 200, 1600, 900));
    assert_eq!(position(cx, gallery::ID), None);
    assert_eq!(device(cx, "managedWindowSizes"), None);
    w.frame.1.set(true);
    w.drag(cx, Rect::new(1550, 140, 420, 720));
    assert_eq!(w.at(), (1650, 240));
    assert_eq!(position(cx, gallery::ID), None);
}

#[gpui_kit::test]
fn follows_a_game_found_while_settling(cx: &mut TestAppContext) {
    let b = bench(cx, "settling");
    let w = b.open(cx, gallery::ID, 420., 720.);
    // 크기가 바뀐 뒤 0.15초를 기다리는 사이에 게임 창이 나타난다.
    b.host.down.set(true);
    let at = w.frame.0.get();
    w.drag(cx, Rect::new(at.x / SCALE, at.y / SCALE, 500, 720));
    b.game(cx, GAME);
    assert_ne!(w.at(), (1550, 140));
    b.host.down.set(false);
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    assert_eq!(w.at(), (1550, 140));
}

#[gpui_kit::test]
fn centers_without_a_game_and_recovers_off_screen(cx: &mut TestAppContext) {
    let b = bench(cx, "center");
    let w = b.open(cx, gallery::ID, 400., 700.);
    assert_eq!(w.at(), (1080, 350));
    // 게임이 없으면 옮겨도 저장하지 않는다.
    w.drag(cx, Rect::new(5, 5, 400, 700));
    assert_eq!(position(cx, gallery::ID), None);
    w.close(cx);

    cx.update(|cx| {
        AppSettings::update(cx, |s| {
            s.positions.insert(
                gallery::ID.0.into(),
                RelativePosition::new(GameCorner::TopRight, 5000, 0),
            );
        })
    });
    b.game(cx, GAME);
    let w = b.open(cx, gallery::ID, 400., 700.);
    assert_eq!(w.at(), (1080, 350));
    assert_eq!(
        position(cx, gallery::ID),
        Some(RelativePosition::new(GameCorner::TopRight, -460, 125))
    );
}

#[gpui_kit::test]
fn profiles_open_over_the_game_and_windows_snap(cx: &mut TestAppContext) {
    let b = bench(cx, "snap");
    b.game(cx, GAME);
    let p = b.open(cx, profiles::ID, 800., 600.);
    assert_eq!(p.at(), (800, 250));
    b.game(cx, Rect::new(410, 100, 1600, 900));
    assert_eq!(p.at(), (810, 250));
    set(cx, SNAP_KEY, json!(true));
    // 화면 왼쪽 끝 가까이 놓으면 붙는다.
    p.drag(cx, Rect::new(3, 300, 800, 600));
    assert_eq!(p.at(), (0, 300));
    // 다른 도구 창 옆에도 작은 틈을 두고 붙는다.
    let g = b.open(cx, gallery::ID, 420., 720.);
    g.drag(cx, Rect::new(803, 500, 420, 720));
    assert_eq!(g.at(), (804, 500));
    // 닫았다 열면 다시 게임 가운데
    p.close(cx);
    let p = b.open(cx, profiles::ID, 800., 600.);
    assert_eq!(p.at(), (810, 250));
}

struct GripView;

impl Render for GripView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        use gpui_kit::Styled as _;
        gpui_kit::div()
            .size_full()
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

/// 도구 창 오른쪽 아래 손잡이로 크기를 바꾸고, 최소 크기 밑으로는 줄지 않는다 (기존 `installManagedWindowResizeHandle`).
#[gpui_kit::test]
fn grip_resizes_tool_windows(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let b = bench(cx, "grip");
    b.game(cx, GAME);
    let pointer = Rc::new(crate::resize_grip::fake::FakePointer::default());
    cx.update(|cx| cx.set_global(crate::resize_grip::PointerHandle(pointer.clone())));
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(10.), px(10.)),
                size: size(px(420.), px(720.)),
            })),
            ..Default::default()
        };
        open(gallery::ID, options, cx, |_, cx| cx.new(|_| GripView))
            .unwrap()
            .0
    });
    cx.run_until_parked();
    let drag = |cx: &mut TestAppContext, by: (i32, i32)| {
        pointer.cursor.set((1000, 1000));
        pointer.down.set(true);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            crate::widgets::testing::click(window, "tool-resize-grip", cx);
            let s = window.scale_factor();
            pointer.cursor.set((
                1000 + (by.0 as f32 * s) as i32,
                1000 + (by.1 as f32 * s) as i32,
            ));
            pointer.down.set(false);
            window.render_frame(cx);
            window.render_frame(cx);
            // 시험 창은 크기 바뀜을 알리지 않아 창 크기를 직접 읽는다
            let v = window.bounds().size;
            (f32::from(v.width), f32::from(v.height))
        })
        .unwrap()
    };
    assert_eq!(drag(cx, (100, 50)), (520., 770.));
    assert_eq!(drag(cx, (-900, -900)), (400., 300.), "최소 크기");
}

/// 접었던 창을 화면 아래에서 펼치면 화면 안으로 옮기되, 그 자리는 저장하지 않는다.
#[gpui_kit::test]
fn expanding_stays_inside_the_screen_without_saving(cx: &mut TestAppContext) {
    let b = bench(cx, "expand");
    b.game(cx, GAME);
    let id = crate::features::checklist::ID;
    let w = b.open(cx, id, 400., 1200.);
    w.drag(cx, Rect::new(300, 1300, 400, 56));
    let saved = position(cx, id);
    assert!(saved.is_some());
    let window = w.handle.window_id();
    assert!(cx.update(|cx| super::expand(window, (400., 1000.), cx)));
    cx.run_until_parked();
    assert_eq!((w.at(), w.size()), ((300, 400), (400, 1000)));
    cx.simulate_window_resize(w.handle, size(px(400.), px(1000.)));
    cx.executor().advance_clock(Duration::from_millis(300));
    cx.run_until_parked();
    assert_eq!(position(cx, id), saved);
}

#[gpui_kit::test]
fn closing_a_window_hands_focus_to_the_game_at_once(cx: &mut TestAppContext) {
    let b = bench(cx, "focus-hand");
    // 게임이 없으면 넘길 곳이 없다.
    let alone = b.open(cx, gallery::ID, 420., 720.);
    alone.close(cx);
    assert_eq!(alone.frame.2.get(), None);
    b.game(cx, GAME);
    let w = b.open(cx, gallery::ID, 420., 720.);
    assert_eq!(w.frame.2.get(), None);
    w.close(cx);
    assert_eq!(w.frame.2.get(), Some(1));
}

#[gpui_kit::test]
fn opening_a_window_cancels_the_pending_game_focus(cx: &mut TestAppContext) {
    let b = bench(cx, "focus-ticket");
    b.game(cx, Rect::new(0, 0, 1280, 960));
    let first = b.open(cx, gallery::ID, 420., 720.);
    // 창을 닫으면 0.1초 뒤 게임에 포커스를 돌려줄 차례가 된다.
    let ticket = cx.update(|cx| super::focus_ticket(cx));
    first.close(cx);
    assert!(cx.update(|cx| super::focus_restore_due(ticket, cx)));
    // 그 사이 다른 도구 창을 열면 취소된다 (새 창의 포커스를 게임이 가져가지 않는다).
    let _second = b.open(cx, crate::features::stopwatch::ID, 300., 200.);
    assert!(!cx.update(|cx| super::focus_restore_due(ticket, cx)));
    let fresh = cx.update(|cx| super::focus_ticket(cx));
    assert!(cx.update(|cx| super::focus_restore_due(fresh, cx)));
}
