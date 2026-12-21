//! 브라우저 오버레이 GPUI 테스트 (가짜 페이지, 임시 기기 설정 폴더).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::input::InputEvent;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, SharedString, TestAppContext};
use serde_json::{Value, json};
use tw_core::browser_overlay::{DEFAULT_URL, TOOLBAR_HIDE_MS, keys};
use tw_core::tools::web_tool::Rect;
use tw_store::launcher_settings::QuickSlot;

use super::{
    BrowserHost, BrowserHostHandle, BrowserPage, BrowserView, BrowserViewHandle, ID, SharedEvents,
};
use crate::commands::{self, Command, QuitRequested};
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::features::launcher_view::activate;
use crate::game_model::GameModel;
use crate::launcher_board::{LauncherBoard, Target, menu_target};
use crate::recording;
use crate::window_registry::WindowRegistry;
use tw_core::launcher::LauncherItem;
use tw_core::launcher::MenuAction;

/// 가짜 페이지가 받은 일
#[derive(Default)]
struct Log {
    attached: Vec<String>,
    loads: Vec<String>,
    bounds: Vec<Rect>,
    events: Option<SharedEvents>,
    /// 창이 키보드 포커스를 돌려받은 횟수
    focused: usize,
}

struct FakeHost(Rc<RefCell<Log>>);
struct FakePage(Rc<RefCell<Log>>);

impl BrowserHost for FakeHost {
    fn attach(
        &self,
        _: Option<isize>,
        url: &str,
        bounds: Rect,
        events: SharedEvents,
    ) -> Result<Box<dyn BrowserPage>, String> {
        let mut log = self.0.borrow_mut();
        log.attached.push(url.to_string());
        log.bounds.push(bounds);
        log.events = Some(events);
        Ok(Box::new(FakePage(self.0.clone())))
    }
}

impl BrowserPage for FakePage {
    fn set_bounds(&self, bounds: Rect) -> Result<(), String> {
        self.0.borrow_mut().bounds.push(bounds);
        Ok(())
    }
    fn load_url(&self, url: &str) -> Result<(), String> {
        self.0.borrow_mut().loads.push(url.to_string());
        Ok(())
    }
    fn focus_window(&self) -> Result<(), String> {
        self.0.borrow_mut().focused += 1;
        Ok(())
    }
}

struct Setup {
    log: Rc<RefCell<Log>>,
    dir: PathBuf,
}

impl Drop for Setup {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

fn setup(cx: &mut TestAppContext, saved: Value) -> Setup {
    // 함께 도는 테스트끼리 폴더가 겹치지 않게 번호를 붙인다.
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let dir = std::env::temp_dir().join(format!(
        "tw-browser-{}-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join(tw_store::device_config::FILE),
        serde_json::to_string(&saved).unwrap(),
    )
    .unwrap();
    let log = Rc::new(RefCell::new(Log::default()));
    let host = log.clone();
    let data = dir.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        GameModel::init(cx);
        WindowRegistry::init(cx);
        LauncherBoard::init(cx);
        DeviceSettings::init(&data, cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(BrowserHostHandle(Rc::new(FakeHost(host))));
    });
    Setup { log, dir }
}

fn stored(cx: &mut TestAppContext, key: &str) -> Option<Value> {
    cx.update(|cx| DeviceSettings::values(cx).get(key).cloned())
}

fn is_open(cx: &mut TestAppContext) -> bool {
    cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID))
}

fn view(cx: &mut TestAppContext) -> Entity<BrowserView> {
    cx.update(|cx| cx.global::<BrowserViewHandle>().0.upgrade())
        .expect("브라우저 화면")
}

fn window(cx: &mut TestAppContext) -> AnyWindowHandle {
    cx.update(|cx| cx.windows())
        .into_iter()
        .find(|h| {
            cx.update_window(*h, |_, window, cx| {
                window.render_frame(cx);
                window
                    .try_find(SharedString::from("browser-overlay"))
                    .is_some()
            })
            .unwrap_or(false)
        })
        .expect("브라우저 창")
}

fn open(cx: &mut TestAppContext, command: Command) -> (AnyWindowHandle, Entity<BrowserView>) {
    cx.update(|cx| commands::run(command, cx));
    cx.run_until_parked();
    let v = view(cx);
    let h = window(cx);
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

fn text(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) -> Option<String> {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).map(|_| String::new())
    })
    .unwrap()
}

fn type_address(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    v: &Entity<BrowserView>,
    t: &str,
) {
    let state = cx.update(|cx| v.read(cx).address.clone());
    let t = t.to_string();
    cx.update_window(handle, |_, window, cx| {
        state.update(cx, |s, cx| s.set_value(t, window, cx));
    })
    .unwrap();
}

fn address(cx: &mut TestAppContext, v: &Entity<BrowserView>) -> String {
    cx.update(|cx| v.read(cx).address.read(cx).value().to_string())
}

#[gpui_kit::test]
fn menus_toggle_overlay_and_go_home(cx: &mut TestAppContext) {
    assert_eq!(menu_target(MenuAction::ToggleOverlay), Target::Feature(ID));
    assert_eq!(
        menu_target(MenuAction::GoHome),
        Target::Command(Command::BrowserHome)
    );
    let s = setup(cx, json!({ "homeUrl": "home.example" }));
    // 처음 열면 마지막 주소가 없으니 홈 주소
    let (_, v) = open(cx, Command::ToggleFeature(ID));
    assert!(is_open(cx));
    assert_eq!(s.log.borrow().attached, vec!["https://home.example"]);
    assert_eq!(stored(cx, keys::VISIBLE), Some(json!(true)));
    assert_eq!(address(cx, &v), "https://home.example");

    // 열린 채로 홈 → 같은 페이지에서 홈 주소로
    cx.update(|cx| commands::run(Command::BrowserHome, cx));
    assert_eq!(s.log.borrow().loads, vec!["https://home.example"]);

    // 다시 누르면 닫고, 사용자가 닫았으니 다음 실행 때 열지 않는다.
    drop(v);
    cx.update(|cx| commands::run(Command::ToggleFeature(ID), cx));
    cx.run_until_parked();
    assert!(!is_open(cx));
    assert_eq!(stored(cx, keys::VISIBLE), Some(json!(false)));

    // 닫힌 채로 홈 → 홈 주소로 연다
    open(cx, Command::BrowserHome);
    assert!(is_open(cx));
    assert_eq!(s.log.borrow().attached.len(), 2);
    assert_eq!(s.log.borrow().attached[1], "https://home.example");
}

/// 도구 막대를 누르면 페이지가 쥔 키보드 포커스를 가져온다 (안 그러면 주소 칸에 친 글자가 페이지로 간다).
#[gpui_kit::test]
fn pressing_the_toolbar_takes_keyboard_from_the_page(cx: &mut TestAppContext) {
    let s = setup(cx, json!({ "homeUrl": "home.example" }));
    let (h, _v) = open(cx, Command::BrowserHome);
    assert_eq!(s.log.borrow().focused, 0);
    // 주소 줄은 누름을 바깥으로 넘기지 않지만 그래도 받아야 한다
    click(cx, h, "browser-go");
    assert_eq!(s.log.borrow().focused, 1);
    click(cx, h, "browser-title");
    assert_eq!(s.log.borrow().focused, 2);
}

#[gpui_kit::test]
fn opens_last_url_and_saves_page_changes(cx: &mut TestAppContext) {
    let s = setup(
        cx,
        json!({ "url": "https://last.example/a", "width": 900, "height": 500 }),
    );
    let (h, v) = open(cx, Command::ToggleFeature(ID));
    assert_eq!(s.log.borrow().attached, vec!["https://last.example/a"]);
    // 도구 막대 아래 영역에 붙인다
    assert_eq!(
        s.log.borrow().bounds[0],
        Rect {
            x: 0.,
            y: 70.,
            width: 900.,
            height: 430.
        }
    );
    assert_eq!(cx.update(|cx| v.read(cx).config.width), 900.);

    // 페이지가 다른 곳으로 가면 주소 칸과 저장값이 따라간다.
    let events = s.log.borrow().events.clone().unwrap();
    {
        let mut e = events.borrow_mut();
        e.url = Some("https://next.example/b".into());
        e.loading = Some(false);
    }
    cx.update(|cx| v.update(cx, |v, cx| v.drain_events(cx)));
    render(cx, h);
    assert_eq!(address(cx, &v), "https://next.example/b");
    assert_eq!(stored(cx, keys::URL), Some(json!("https://next.example/b")));
    assert!(!cx.update(|cx| v.read(cx).loading));

    // 새 창 요청은 같은 페이지에서 연다.
    events
        .borrow_mut()
        .open
        .push("https://popup.example".into());
    cx.update(|cx| v.update(cx, |v, cx| v.drain_events(cx)));
    assert_eq!(s.log.borrow().loads, vec!["https://popup.example"]);
}

#[gpui_kit::test]
fn address_bar_fixes_url_and_ignores_bad_input(cx: &mut TestAppContext) {
    let s = setup(cx, json!({}));
    let (h, v) = open(cx, Command::ToggleFeature(ID));
    assert_eq!(s.log.borrow().attached, vec![DEFAULT_URL]);

    type_address(cx, h, &v, "  naver.com ");
    click(cx, h, "browser-go");
    assert_eq!(s.log.borrow().loads, vec!["https://naver.com"]);
    render(cx, h);
    assert_eq!(address(cx, &v), "https://naver.com");

    // Enter도 같다
    type_address(cx, h, &v, "http://a.example");
    let state = cx.update(|cx| v.read(cx).address.clone());
    cx.update_window(h, |_, _, cx| {
        state.update(cx, |_, cx| {
            cx.emit(InputEvent::PressEnter {
                secondary: false,
                shift: false,
            })
        })
    })
    .unwrap();
    assert_eq!(s.log.borrow().loads.last().unwrap(), "http://a.example");

    // 빈 주소·공백 든 주소는 열지 않는다
    type_address(cx, h, &v, "   ");
    click(cx, h, "browser-go");
    type_address(cx, h, &v, "a b.com");
    click(cx, h, "browser-go");
    assert_eq!(s.log.borrow().loads.len(), 2);
}

#[gpui_kit::test]
fn toolbar_hides_after_leaving_and_shows_status(cx: &mut TestAppContext) {
    let s = setup(cx, json!({}));
    let (h, v) = open(cx, Command::ToggleFeature(ID));
    assert!(cx.update(|cx| v.read(cx).click_through));
    assert!(text(cx, h, "browser-title").is_some());

    // 클릭 투과를 끄고 마우스가 안에 있으면 NORMAL, 도구 막대가 보인다
    cx.update(|cx| v.update(cx, |v, cx| v.pointer(true, false, 1_000, cx)));
    assert!(!cx.update(|cx| v.read(cx).click_through));

    // 나가고 300ms가 지나면 숨고, 페이지가 창 전체를 쓴다
    cx.update(|cx| v.update(cx, |v, cx| v.pointer(false, false, 2_000, cx)));
    assert!(text(cx, h, "browser-title").is_some());
    cx.update(|cx| {
        v.update(cx, |v, cx| {
            v.pointer(false, false, 2_000 + TOOLBAR_HIDE_MS, cx)
        })
    });
    assert!(text(cx, h, "browser-title").is_none());
    assert_eq!(
        *s.log.borrow().bounds.last().unwrap(),
        Rect {
            x: 0.,
            y: 0.,
            width: 800.,
            height: 600.
        }
    );

    // 클릭 투과 중에는 안에 있어도 다시 보이지 않는다
    cx.update(|cx| v.update(cx, |v, cx| v.pointer(true, true, 3_000, cx)));
    assert!(text(cx, h, "browser-title").is_none());
    cx.update(|cx| v.update(cx, |v, cx| v.pointer(true, false, 3_100, cx)));
    assert!(text(cx, h, "browser-title").is_some());
    assert_eq!(s.log.borrow().bounds.last().unwrap().y, 70.);
}

#[gpui_kit::test]
fn opacity_slider_saves_and_close_button_closes(cx: &mut TestAppContext) {
    // 임시 폴더가 테스트 끝까지 살아 있어야 한다 (바로 버리면 지운 뒤 다시 써서 남는다).
    let _s = setup(cx, json!({ "opacity": 0.6 }));
    let (h, v) = open(cx, Command::ToggleFeature(ID));
    assert_eq!(cx.update(|cx| v.read(cx).config.opacity), 0.6);
    cx.update(|cx| v.update(cx, |v, cx| v.set_opacity(0.05, cx)));
    assert_eq!(stored(cx, keys::OPACITY), Some(json!(0.2)));
    drop(v);
    click(cx, h, "browser-close");
    cx.run_until_parked();
    assert!(!is_open(cx));
    assert_eq!(stored(cx, keys::VISIBLE), Some(json!(false)));
}

#[gpui_kit::test]
fn quitting_keeps_overlay_for_next_start(cx: &mut TestAppContext) {
    // 임시 폴더가 테스트 끝까지 살아 있어야 한다 (바로 버리면 지운 뒤 다시 써서 남는다).
    let _s = setup(cx, json!({ "overlayVisible": true }));
    cx.update(features::browser_overlay::restore);
    cx.run_until_parked();
    assert!(is_open(cx));
    let h = window(cx);
    cx.update(|cx| cx.set_global(QuitRequested));
    cx.update_window(h, |_, window, _| window.remove_window())
        .unwrap();
    cx.run_until_parked();
    assert!(!is_open(cx));
    assert_eq!(stored(cx, keys::VISIBLE), Some(json!(true)));
}

#[gpui_kit::test]
fn restore_does_nothing_when_closed_last_time(cx: &mut TestAppContext) {
    // 임시 폴더가 테스트 끝까지 살아 있어야 한다 (바로 버리면 지운 뒤 다시 써서 남는다).
    let _s = setup(cx, json!({ "overlayVisible": false }));
    cx.update(features::browser_overlay::restore);
    cx.run_until_parked();
    assert!(!is_open(cx));
}

#[gpui_kit::test]
fn quick_slots_open_in_overlay_unless_external(cx: &mut TestAppContext) {
    // 런처는 기기 설정이 바뀔 때마다 사이트 목록을 다시 읽으므로 설정 파일에도 둔다.
    let s = setup(
        cx,
        json!({ "quickSlots": [
            { "label": "내부", "url": "inside.example", "external": false },
            { "label": "외부", "url": "https://outside.example", "external": true }
        ] }),
    );
    let board = cx.update(|cx| LauncherBoard::global(cx));
    cx.update(|cx| {
        board.update(cx, |b, _| {
            b.settings.quick_slots = vec![
                QuickSlot {
                    label: "내부".into(),
                    icon: String::new(),
                    url: "inside.example".into(),
                    external: false,
                    text: None,
                },
                QuickSlot {
                    label: "외부".into(),
                    icon: String::new(),
                    url: "https://outside.example".into(),
                    external: true,
                    text: None,
                },
            ]
        })
    });
    // 기본 브라우저로 여는 길은 테스트에서 실제로 열지 않도록 가로챈다.
    let opened = Rc::new(RefCell::new(Vec::<String>::new()));
    let seen = opened.clone();
    cx.update(|cx| {
        cx.set_global(crate::links::LinkOpenerHandle(Rc::new(move |u: &str| {
            seen.borrow_mut().push(u.to_string());
            Ok(())
        })))
    });
    cx.update(|cx| activate(&LauncherItem::QuickSlot(0), board.clone(), cx));
    cx.run_until_parked();
    assert!(is_open(cx));
    assert_eq!(s.log.borrow().attached, vec!["https://inside.example"]);

    // 열린 채로 다른 내부 사이트 → 같은 창에서
    cx.update(|cx| activate(&LauncherItem::QuickSlot(0), board.clone(), cx));
    assert_eq!(s.log.borrow().loads, vec!["https://inside.example"]);

    cx.update(|cx| activate(&LauncherItem::QuickSlot(1), board.clone(), cx));
    assert_eq!(*opened.borrow(), vec!["https://outside.example"]);
    assert_eq!(s.log.borrow().attached.len(), 1);
}
