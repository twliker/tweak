//! 갤러리 모니터 GPUI 테스트 (가짜 웹 요청·프로필 설정·데스크톱 알림·링크 열기, 쉬는 시간 0. 실제로 요청하지 않는다).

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
use tw_core::gallery::{BAD_INPUT, KEYWORDS_KEY, LAST_SEEN_KEY, NOTIFY_KEY, WATCHED_KEY};
use tw_core::launcher::MenuAction;

use super::{GalleryView, ID};
use crate::board_fetch::MonitorPace;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::gallery_board::{self, GalleryBoard};
use crate::launcher_board::{LauncherBoard, Target, menu_target};
use crate::links::LinkOpenerHandle;
use crate::notify::{self, DesktopNotifier};
use crate::recording;
use crate::settings_source::{ProfileSettings, SettingsSource, SettingsSourceHandle};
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

fn setup(cx: &mut TestAppContext, notify_on: bool) -> Setup {
    let dir = std::env::temp_dir().join(format!(
        "tweak-gallery-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir); // 지난 실행이 남긴 폴더를 지운다 (같은 프로세스 번호 재사용 대비)
    std::fs::create_dir_all(&dir).unwrap();
    let profiles = Rc::new(Profiles::default());
    let mut values = Map::new();
    values.insert(NOTIFY_KEY.into(), json!(notify_on));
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
        gallery_board::init(false, cx);
    });
    Setup {
        profiles,
        web,
        shown,
        links,
        _dir: Dir(dir),
    }
}

fn row(no: i64, title: &str, reply: i64) -> String {
    format!(
        r#"<tr class="ub-content us-post" data-no="{no}"><td class="gall_tit ub-word"><a href="/v?no={no}">{title}</a><span class="reply_num">[{reply}]</span></td><td class="gall_writer" data-nick="작성자"></td></tr>"#
    )
}

fn page(nos: &[(i64, &str)]) -> String {
    let rows: Vec<String> = nos.iter().map(|(n, t)| row(*n, t, 0)).collect();
    format!(
        r#"<input type="hidden" name="e_s_n_o" value="esno1"><table>{}</table>"#,
        rows.join("")
    )
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<GalleryView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    cx.run_until_parked();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<GalleryView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("갤러리 창")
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
}

fn device(cx: &mut TestAppContext, key: &str) -> Option<Value> {
    cx.update(|cx| DeviceSettings::values(cx).get(key).cloned())
}

fn board<T>(cx: &mut TestAppContext, f: impl Fn(&GalleryBoard) -> T) -> T {
    cx.update(|cx| f(GalleryBoard::try_global(cx).unwrap().read(cx)))
}

fn check(cx: &mut TestAppContext) {
    cx.update(gallery_board::check).detach();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn opening_checks_sets_baseline_then_notifies(cx: &mut TestAppContext) {
    assert_eq!(menu_target(MenuAction::OpenGallery), Target::Feature(ID));
    let s = setup(cx, true);
    s.web.reply("lists/", 200, &page(&[(100, "옛 글")]));
    let (h, _view) = open(cx);
    assert!(has(cx, h, ("post", 100usize)));
    assert!(has(cx, h, "conn-status"));
    assert_eq!(device(cx, LAST_SEEN_KEY), Some(json!(100)));
    assert!(s.shown.0.borrow().is_empty(), "처음은 기준점만");
    click(cx, h, ("post", 100usize));
    assert_eq!(
        s.links.borrow().as_slice(),
        ["https://gall.dcinside.com/mini/board/view/?id=talesweaver&no=100"]
    );

    // 창이 열려 있으면 새 글이 와도 메뉴 점을 띄우지 않는다
    s.web
        .reply("lists/", 200, &page(&[(101, "검 팝니다"), (100, "옛 글")]));
    check(cx);
    assert_eq!(
        s.shown.0.borrow().as_slice(),
        [("🆕 새 글".to_string(), "검 팝니다 - 작성자".to_string())]
    );
    assert!(!board(cx, |b| b.unseen));
    // 알림을 누르면 그 글을 한 번 연다
    cx.update(notify::clicked);
    cx.update(notify::clicked);
    assert_eq!(
        s.links.borrow().last().map(String::as_str),
        Some("https://gall.dcinside.com/mini/board/view/?id=talesweaver&no=101")
    );
    assert_eq!(s.links.borrow().len(), 2);

    // 창을 닫으면 점을 띄우고, 키워드에 맞지 않는 글은 알리지 않는다
    close(cx, h);
    s.profiles
        .profile
        .borrow_mut()
        .as_mut()
        .unwrap()
        .values
        .insert(KEYWORDS_KEY.into(), json!(["방패"]));
    s.web
        .reply("lists/", 200, &page(&[(102, "질문"), (101, "검 팝니다")]));
    check(cx);
    assert_eq!(s.shown.0.borrow().len(), 1);
    assert!(board(cx, |b| b.unseen));
    assert_eq!(device(cx, LAST_SEEN_KEY), Some(json!(102)));

    // 메뉴의 점, 창을 열면 지운다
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
fn watches_posts_and_counts_comments(cx: &mut TestAppContext) {
    let s = setup(cx, true);
    s.web.reply("lists/", 200, &page(&[(100, "옛 글")]));
    let (h, view) = open(cx);

    // 숫자가 없으면 안내
    let input = view.read_with(cx, |v, _| v.watch_input.clone());
    type_into(cx, h, input.clone(), "없음");
    click(cx, h, "add-watch");
    assert_eq!(
        view.read_with(cx, |v, _| v.message.clone().map(|m| m.to_string())),
        Some(BAD_INPUT.into())
    );
    // 0이나 10억을 넘는 번호는 기존처럼 "존재하지 않는 게시글…" (요청하지 않는다)
    for bad in ["0", "1000000001"] {
        cx.update_window(h, |_, window, cx| {
            input.update(cx, |s, cx| s.set_value("", window, cx))
        })
        .unwrap();
        type_into(cx, h, input.clone(), bad);
        click(cx, h, "add-watch");
        assert_eq!(
            view.read_with(cx, |v, _| v.message.clone().map(|m| m.to_string())),
            Some(tw_core::gallery::NOT_FOUND.into())
        );
        view.read_with(cx, |v, _| assert!(!v.adding));
    }
    cx.update_window(h, |_, window, cx| {
        input.update(cx, |s, cx| s.set_value("", window, cx))
    })
    .unwrap();

    s.web.reply(
        "view/?id=talesweaver&no=55",
        200,
        r#"<span class="title_subject">감시할 글</span><input id="e_s_n_o" value="esno2">"#,
    );
    s.web.reply("board/comment/", 200, r#"{"total_cnt":"3"}"#);
    type_into(
        cx,
        h,
        input.clone(),
        "https://gall.dcinside.com/mini/board/view/?id=talesweaver&no=55&page=1",
    );
    click(cx, h, "add-watch");
    assert!(has(cx, h, ("watched", 55usize)));
    // 다 넣으면 칸을 비우고 칸으로 돌아간다 (기존 `finally { input.focus() }`)
    cx.update_window(h, |_, window, cx| {
        use gpui_kit::Focusable as _;
        assert!(input.read(cx).value().is_empty());
        assert!(input.read(cx).focus_handle(cx).is_focused(window));
    })
    .unwrap();
    assert_eq!(
        device(cx, WATCHED_KEY).unwrap()["55"]["commentCount"],
        json!(3)
    );
    let posted = s.web.sent();
    let comment = posted.iter().find(|r| r.method == "POST").unwrap();
    assert!(comment.body.contains("no=55") && comment.body.contains("e_s_n_o=esno2"));

    // 댓글이 늘면 알린다
    s.web.reply("board/comment/", 200, r#"{"total_cnt":5}"#);
    check(cx);
    assert!(s.shown.0.borrow().contains(&(
        "💬 새 댓글".to_string(),
        "[감시할 글]에 2개의 새 댓글".to_string()
    )));
    // 사라진 알림은 눌러도 열지 않는다
    let opened = s.links.borrow().len();
    cx.update(|cx| {
        notify::closed(cx);
        notify::clicked(cx);
    });
    assert_eq!(s.links.borrow().len(), opened);
    assert_eq!(board(cx, |b| b.monitor.watched[&55].comment_count), 5);

    click(cx, h, ("unwatch", 55usize));
    assert!(!has(cx, h, ("watched", 55usize)));
    assert_eq!(device(cx, WATCHED_KEY), Some(json!({})));
    assert_eq!(s.links.borrow().len(), opened, "휴지통은 글을 열지 않는다");
}

#[gpui_kit::test]
fn failures_toggle_and_keywords(cx: &mut TestAppContext) {
    let s = setup(cx, false);
    s.web.fail("lists/", "연결 끊김");
    let (h, view) = open(cx);
    assert_eq!(board(cx, |b| (b.connected, b.errors)), (false, 1));
    // 꺼져 있으면 알림이 없고, 목록을 못 받으면 댓글을 묻지 않는다
    assert!(s.web.sent().iter().all(|r| r.method == "GET"));

    s.web.reply("lists/", 200, &page(&[(200, "글")]));
    click(cx, h, "refresh");
    assert_eq!(board(cx, |b| (b.connected, b.errors)), (true, 0));
    assert_eq!(device(cx, LAST_SEEN_KEY), Some(json!(200)));

    // 알림을 켜면 기준을 다시 잡는다
    click(cx, h, "notify-toggle");
    assert_eq!(
        s.profiles.profile.borrow().as_ref().unwrap().values[NOTIFY_KEY],
        json!(true)
    );
    assert_eq!(device(cx, LAST_SEEN_KEY), Some(json!(0)));
    assert!(view.read_with(cx, |v, _| v.notify));

    // 키워드
    click(cx, h, "guide-btn");
    assert!(has(cx, h, "prefs-dialog"));
    let input = view.read_with(cx, |v, _| v.keyword_input.clone());
    // 열면 키워드 칸에 초점 (기존 `input.focus()`)
    cx.update_window(h, |_, window, cx| {
        use gpui_kit::Focusable as _;
        assert!(input.read(cx).focus_handle(cx).is_focused(window));
    })
    .unwrap();
    type_into(cx, h, input.clone(), " 방패 ");
    click(cx, h, "add-keyword");
    assert!(has(cx, h, ("remove-keyword", 0usize)));
    // 저장 전에는 바꾸지 않는다
    assert!(
        s.profiles
            .profile
            .borrow()
            .as_ref()
            .unwrap()
            .values
            .get(KEYWORDS_KEY)
            .is_none_or(|v| v == &json!([]))
    );
    // 저장하면 남은 입력도 더한다
    type_into(cx, h, input, "투구");
    click(cx, h, "prefs-save");
    assert_eq!(
        s.profiles.profile.borrow().as_ref().unwrap().values[KEYWORDS_KEY],
        json!(["방패", "투구"])
    );
    assert!(!has(cx, h, "prefs-dialog"));
    // 빼고 닫으면 버린다, 저장하면 적용한다
    click(cx, h, "guide-btn");
    click(cx, h, ("remove-keyword", 0usize));
    click(cx, h, "prefs-close");
    assert_eq!(
        s.profiles.profile.borrow().as_ref().unwrap().values[KEYWORDS_KEY],
        json!(["방패", "투구"])
    );
    click(cx, h, "guide-btn");
    click(cx, h, ("remove-keyword", 0usize));
    click(cx, h, "prefs-save");
    assert_eq!(
        s.profiles.profile.borrow().as_ref().unwrap().values[KEYWORDS_KEY],
        json!(["투구"])
    );
    // Esc: 모니터 설정 창만 먼저 닫고, 한 번 더 누르면 창을 닫는다 (기존 dialog keydown → bindEscapeClose)
    click(cx, h, "guide-btn");
    let esc = |cx: &mut TestAppContext| {
        use gpui_kit::test::TestWindowExt as _;
        let _ = cx.update_window(h, |_, window, cx| window.press("escape", cx));
        cx.run_until_parked();
        cx.update_window(h, |_, _, _| ()).is_ok()
    };
    assert!(esc(cx));
    assert!(!has(cx, h, "prefs-dialog"));
    assert!(!esc(cx), "창이 닫힌다");
}

/// 창을 연 채 프로필을 바꾸면 그 프로필의 알림 설정을 보인다 (이전 프로필에 저장하지 않는다).
#[gpui_kit::test]
fn follows_the_active_profile(cx: &mut TestAppContext) {
    let s = setup(cx, true);
    let (_h, view) = open(cx);
    let mut p = s.profiles.profile.borrow().clone().unwrap();
    p.id = "p2".into();
    p.values.insert(KEYWORDS_KEY.into(), json!(["bb"]));
    *s.profiles.profile.borrow_mut() = Some(p);
    cx.update(|cx| {
        recording::RecordingModel::global(cx).update(cx, |m, cx| {
            m.active = Some("p2".into());
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |v, _| (v.profile.clone(), v.keywords.clone())),
        (Some("p2".into()), vec!["bb".to_string()])
    );
}
