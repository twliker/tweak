//! 거래 게시판 모니터 GPUI 테스트 (가짜 웹 요청·프로필 설정·데스크톱 알림·링크 열기, 쉬는 시간 0. 실제로 요청하지 않는다).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Bounds, ElementId, Entity, Point, TestAppContext,
    WindowBounds, WindowOptions, px, size,
};
use serde_json::{Map, Value, json};
use tw_core::launcher::MenuAction;
use tw_core::trade::{KEYWORDS_KEY, LAST_SEEN_KEY, NOTIFY_KEY, SERVER_KEY, STATE_KEY};

use super::{ID, TradeView};
use crate::board_fetch::MonitorPace;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{LauncherBoard, Target, menu_target};
use crate::links::LinkOpenerHandle;
use crate::notify::{self, DesktopNotifier};
use crate::recording;
use crate::settings_source::{ProfileSettings, SettingsSource, SettingsSourceHandle};
use crate::trade_board::{self, TradeBoard};
use crate::web::WebHandle;
use crate::web::fake::FakeWeb;
use crate::window_registry::WindowRegistry;

static NEXT: AtomicUsize = AtomicUsize::new(0);

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Profiles {
    profile: RefCell<Option<ProfileSettings>>,
}

impl SettingsSource for Profiles {
    fn current(&self, _: &mut App) -> Result<Option<ProfileSettings>, String> {
        Ok(self.profile.borrow().clone())
    }
    fn save(&self, _: &str, key: &str, value: Option<Value>, _: &mut App) -> Result<(), String> {
        if let Some(p) = self.profile.borrow_mut().as_mut() {
            p.values.insert(key.into(), value.unwrap_or(Value::Null));
        }
        Ok(())
    }
}

#[derive(Clone, Default)]
struct Shown(Rc<RefCell<Vec<(String, String)>>>);
impl DesktopNotifier for Shown {
    fn show(&self, title: &str, body: &str) -> Result<(), String> {
        self.0.borrow_mut().push((title.into(), body.into()));
        Ok(())
    }
}

struct Setup {
    profiles: Rc<Profiles>,
    web: Arc<FakeWeb>,
    shown: Shown,
    links: Rc<RefCell<Vec<String>>>,
    _dir: Dir,
}

fn setup(cx: &mut TestAppContext, notify_on: bool, keywords: Value) -> Setup {
    let dir = std::env::temp_dir().join(format!(
        "tweak-trade-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir); // 지난 실행이 남긴 폴더를 지운다 (같은 프로세스 번호 재사용 대비)
    std::fs::create_dir_all(&dir).unwrap();
    let profiles = Rc::new(Profiles::default());
    let mut values = Map::new();
    values.insert(NOTIFY_KEY.into(), json!(notify_on));
    values.insert(KEYWORDS_KEY.into(), keywords);
    *profiles.profile.borrow_mut() = Some(ProfileSettings {
        id: "p1".into(),
        name: "본캐".into(),
        values,
    });
    let web = Arc::new(FakeWeb::default());
    let shown = Shown::default();
    let links = Rc::new(RefCell::new(Vec::new()));
    let (p, w, s, l, data) = (
        profiles.clone(),
        web.clone(),
        shown.clone(),
        links.clone(),
        dir.clone(),
    );
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        crate::game_model::GameModel::init(cx);
        WindowRegistry::init(cx);
        DeviceSettings::init(&data, cx);
        LauncherBoard::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(SettingsSourceHandle(p));
        cx.set_global(WebHandle(w));
        cx.set_global(MonitorPace(0, 0));
        cx.set_global(LinkOpenerHandle(Rc::new(move |url: &str| {
            l.borrow_mut().push(url.into());
            Ok(())
        })));
        notify::install(Box::new(s), cx);
        trade_board::init(false, cx);
    });
    Setup {
        profiles,
        web,
        shown,
        links,
        _dir: Dir(dir),
    }
}

fn search(nos: &[i64]) -> String {
    nos.iter()
        .map(|n| format!(r#"<a href="/s?datanum={n}">item-{n}</a>"#))
        .collect()
}

fn list(nos: &[(i64, &str, &str)]) -> String {
    let pushes: String = nos
        .iter()
        .map(|(n, t, w)| {
            format!("articles.push({{ dataid: '{n}', title: '{t}', author: '{w}', created: '12.10' }});\n")
        })
        .collect();
    format!("<script>var articles = [];\n{pushes}var next = 1;</script>")
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<TradeView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    cx.run_until_parked();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<TradeView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("거래 창")
}

fn close(cx: &mut TestAppContext, h: AnyWindowHandle) {
    let _ = cx.update_window(h, |_, window, _| window.remove_window());
    cx.run_until_parked();
}

fn has(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) -> bool {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn type_into(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    input: Entity<gpui_kit::component::input::InputState>,
    text: &str,
) {
    cx.update_window(h, |_, window, cx| {
        input.update(cx, |s, cx| s.set_value(text.to_string(), window, cx));
    })
    .unwrap();
    cx.run_until_parked();
}

fn device(cx: &mut TestAppContext, key: &str) -> Option<Value> {
    cx.update(|cx| DeviceSettings::values(cx).get(key).cloned())
}

fn board<T>(cx: &mut TestAppContext, f: impl Fn(&TradeBoard) -> T) -> T {
    cx.update(|cx| f(TradeBoard::try_global(cx).unwrap().read(cx)))
}

fn force(cx: &mut TestAppContext) {
    cx.update(trade_board::force_check).detach();
    cx.run_until_parked();
}

fn searches(web: &FakeWeb) -> usize {
    web.sent()
        .iter()
        .filter(|r| r.url.contains("cafesearch"))
        .count()
}

fn value(s: &Setup, key: &str) -> Value {
    s.profiles.profile.borrow().as_ref().unwrap().values[key].clone()
}

#[gpui_kit::test]
fn searches_keywords_notifies_and_marks_menu(cx: &mut TestAppContext) {
    assert_eq!(menu_target(MenuAction::ToggleTrade), Target::Feature(ID));
    let s = setup(cx, true, json!(["aa", "bb"]));
    s.web.reply("query=aa", 200, &search(&[100]));
    s.web.reply("query=bb", 200, &search(&[]));
    s.web.reply(
        "bbs_list",
        200,
        &list(&[(
            100,
            "%EB%B6%88%EA%BD%83 %ED%8C%90%EB%A7%A4",
            "%EC%B2%A0%EC%88%98",
        )]),
    );
    let (h, _view) = open(cx);
    // 처음 검색은 기준점만, 목록은 받는다
    assert_eq!(searches(&s.web), 2);
    assert!(has(cx, h, ("post", 100usize)));
    assert!(s.shown.0.borrow().is_empty());
    assert_eq!(device(cx, LAST_SEEN_KEY), Some(json!(100)));
    assert_eq!(
        device(cx, STATE_KEY).unwrap()["cursors"][0]["initialized"],
        json!(true)
    );
    click(cx, h, ("post", 100usize));
    assert_eq!(
        s.links.borrow().as_slice(),
        ["https://cafe.daum.net/MagicWeaver/RyXp/100"]
    );

    // 새로고침으로 새 글: 알리되, 창이 열려 있으니 메뉴 점은 없다
    s.web.reply("query=aa", 200, &search(&[101, 100]));
    click(cx, h, "refresh");
    assert_eq!(
        s.shown.0.borrow().as_slice(),
        [(
            "🛒 하이아칸 거래 (작성자)".to_string(),
            "item-101".to_string()
        )]
    );
    assert!(!board(cx, |b| b.unseen));
    // 알림을 누르면 그 글을 연다
    let opened = s.links.borrow().len();
    cx.update(notify::clicked);
    assert_eq!(s.links.borrow().len(), opened + 1);
    assert!(s.links.borrow().last().unwrap().contains("101"));

    // 같은 글은 다시 알리지 않고, 닫힌 동안의 새 글은 메뉴 점
    close(cx, h);
    s.web.reply("query=bb", 200, &search(&[102, 101]));
    force(cx);
    assert_eq!(s.shown.0.borrow().len(), 2);
    assert_eq!(s.shown.0.borrow()[1].1, "item-102");
    assert!(board(cx, |b| b.unseen));
    assert_eq!(device(cx, LAST_SEEN_KEY), Some(json!(102)));

    let flyout = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(600.), px(300.)),
            })),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| {
            cx.new(|cx| features::launcher_flyout::FlyoutView::new(1, cx))
        })
        .unwrap()
        .0
    });
    assert!(has(cx, flyout, "noti-badge"));
    let (h, _) = open(cx);
    assert!(!board(cx, |b| b.unseen));
    assert!(!has(cx, flyout, "noti-badge"));
    close(cx, h);
}

#[gpui_kit::test]
fn no_keywords_or_notify_off_skips_search(cx: &mut TestAppContext) {
    let s = setup(cx, false, json!(["aa"]));
    s.web.reply(
        "bbs_list",
        200,
        &list(&[(7, "Fire Sword", "x"), (8, "%EB%B0%A9%ED%8C%A8", "FIRE")]),
    );
    let (h, view) = open(cx);
    // 알림이 꺼져 있으면 검색 없이 목록만
    assert_eq!(searches(&s.web), 0);
    assert!(has(cx, h, ("post", 7usize)) && has(cx, h, ("post", 8usize)));

    // 제목·작성자 거르기
    let query = view.read_with(cx, |v, _| v.query_input.clone());
    type_into(cx, h, query.clone(), " fire ");
    assert!(has(cx, h, ("post", 7usize)) && has(cx, h, ("post", 8usize)));
    type_into(cx, h, query.clone(), "방패");
    assert!(!has(cx, h, ("post", 7usize)) && has(cx, h, ("post", 8usize)));
    type_into(cx, h, query, "없는 글");
    assert!(!has(cx, h, ("post", 8usize)));

    // 알림 켜기 → 새로고침이 검색한다
    click(cx, h, "notify-toggle");
    assert_eq!(value(&s, NOTIFY_KEY), json!(true));
    s.web.reply("query=aa", 200, &search(&[8]));
    click(cx, h, "refresh");
    assert_eq!(searches(&s.web), 1);

    // 키워드를 모두 지우면 검색하지 않는다
    click(cx, h, "guide-btn");
    assert!(has(cx, h, "prefs-dialog"));
    click(cx, h, ("remove-keyword", 0usize));
    click(cx, h, "prefs-save");
    assert_eq!(value(&s, KEYWORDS_KEY), json!([]));
    click(cx, h, "refresh");
    assert_eq!(searches(&s.web), 1);

    // 더하기 (Enter·추가)
    click(cx, h, "guide-btn");
    let input = view.read_with(cx, |v, _| v.keyword_input.clone());
    type_into(cx, h, input, " 불꽃 ");
    click(cx, h, "add-keyword");
    assert!(has(cx, h, ("remove-keyword", 0usize)));
    assert_eq!(
        value(&s, KEYWORDS_KEY),
        json!([]),
        "저장 전에는 바꾸지 않는다"
    );
    click(cx, h, "prefs-save");
    assert_eq!(value(&s, KEYWORDS_KEY), json!(["불꽃"]));

    // 외치기 히스토리
    click(cx, h, "open-shouts");
    assert!(cx.update(|cx| {
        cx.global::<WindowRegistry>()
            .is_open(features::shout_history::ID)
    }));
}

#[gpui_kit::test]
fn server_change_resets_and_failures_disconnect(cx: &mut TestAppContext) {
    let s = setup(cx, true, json!(["aa"]));
    s.web.fail("query=aa", "연결 끊김");
    s.web
        .reply("bbs_list", 200, &list(&[(5, "하이아칸 글", "a")]));
    let (h, _view) = open(cx);
    assert_eq!(board(cx, |b| (b.connected, b.errors)), (false, 1));
    assert!(
        has(cx, h, ("post", 5usize)),
        "검색이 실패해도 목록은 받는다"
    );
    assert_eq!(
        device(cx, STATE_KEY).unwrap()["cursors"][0]["initialized"],
        json!(false),
        "실패한 검색은 위치를 옮기지 않는다"
    );

    s.web.reply("query=aa", 200, &search(&[5]));
    click(cx, h, "refresh");
    assert_eq!(board(cx, |b| (b.connected, b.errors)), (true, 0));
    assert_eq!(device(cx, LAST_SEEN_KEY), Some(json!(5)));

    // 서버 바꾸기: 목록·기준을 비우고 새 서버 목록
    s.web
        .reply("fldid=Siwv", 200, &list(&[(9, "네냐플 글", "b")]));
    click(cx, h, "server-badge");
    click(cx, h, "prefs-server");
    click(cx, h, "server-Siwv");
    assert!(
        s.profiles
            .profile
            .borrow()
            .as_ref()
            .unwrap()
            .values
            .get(SERVER_KEY)
            .is_none_or(|v| v == &json!("RyXp")),
        "저장 전에는 바꾸지 않는다"
    );
    click(cx, h, "prefs-save");
    assert_eq!(value(&s, SERVER_KEY), json!("Siwv"));
    assert_eq!(device(cx, LAST_SEEN_KEY), Some(json!(0)));
    assert_eq!(device(cx, STATE_KEY).unwrap()["server"], json!("Siwv"));
    assert!(!has(cx, h, ("post", 5usize)));
    assert!(has(cx, h, ("post", 9usize)));
    assert!(
        s.web
            .sent()
            .iter()
            .any(|r| r.url.contains("bbs_list?grpid=R4uk&fldid=Siwv"))
    );
}

/// 거래 창을 연 채 다른 서버를 쓰는 프로필로 바꾸면 그 프로필 설정을 보이고, 이전 게시판의 기준 번호를 쓰지 않는다
/// (기존 `check-audit-regressions`의 서버 변경 규칙).
#[gpui_kit::test]
fn profile_switch_follows_settings_and_resets_server_cursor(cx: &mut TestAppContext) {
    let s = setup(cx, true, json!(["aa"]));
    s.web.reply("query=aa", 200, &search(&[500]));
    s.web.reply(
        "bbs_list?grpid=R4uk&fldid=RyXp",
        200,
        &list(&[(500, "하이아칸 글", "a")]),
    );
    s.web.reply(
        "bbs_list?grpid=R4uk&fldid=Siwv",
        200,
        &list(&[(9, "네냐플 글", "b")]),
    );
    let (h, view) = open(cx);
    assert_eq!(device(cx, LAST_SEEN_KEY), Some(json!(500)));

    let mut values = Map::new();
    values.insert(NOTIFY_KEY.into(), json!(false));
    values.insert(KEYWORDS_KEY.into(), json!(["bb"]));
    values.insert(SERVER_KEY.into(), json!("Siwv"));
    *s.profiles.profile.borrow_mut() = Some(ProfileSettings {
        id: "p2".into(),
        name: "부캐".into(),
        values,
    });
    cx.update(|cx| {
        recording::RecordingModel::global(cx).update(cx, |m, cx| {
            m.active = Some("p2".into());
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |v, _| (v.profile.clone(), v.settings.notify)),
        (Some("p2".into()), false)
    );
    assert_eq!(board(cx, |b| b.last_seen), 0);
    assert_eq!(device(cx, LAST_SEEN_KEY), Some(json!(0)));
    assert_eq!(device(cx, STATE_KEY).unwrap()["server"], json!("Siwv"));
    assert!(!has(cx, h, ("post", 500usize)) && has(cx, h, ("post", 9usize)));
}
