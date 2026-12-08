//! 문서 화면 테스트 (메모리 본 기록, 가짜 링크 열기, 바꿔 넣는 문서 글).

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, SharedString, TestAppContext};
use tw_core::docs::{HOTKEYS_PLACEHOLDER, open_links, parse_notice, split_pages};

use super::guide::GuideView;
use super::notice::NoticeView;
use super::{
    DocState, DocStateHandle, DocTextsHandle, GUIDE_ID, GUIDE_MD, NOTICE_ID, NOTICE_MD,
    follow_link, startup_target,
};
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::links::LinkOpenerHandle;
use crate::window_registry::WindowRegistry;

#[derive(Default)]
struct Memory {
    seen: RefCell<bool>,
    version: RefCell<Option<String>>,
    marks: RefCell<usize>,
}

impl DocState for Memory {
    fn guide_seen(&self, _: &gpui_kit::App) -> bool {
        *self.seen.borrow()
    }
    fn mark_guide_seen(&self, _: &mut gpui_kit::App) -> Result<(), String> {
        *self.seen.borrow_mut() = true;
        *self.marks.borrow_mut() += 1;
        Ok(())
    }
    fn notice_version(&self, _: &gpui_kit::App) -> Option<String> {
        self.version.borrow().clone()
    }
    fn mark_notice(&self, version: &str, _: &mut gpui_kit::App) -> Result<(), String> {
        *self.version.borrow_mut() = Some(version.to_string());
        *self.marks.borrow_mut() += 1;
        Ok(())
    }
}

struct Setup {
    state: Rc<Memory>,
    links: Rc<RefCell<Vec<String>>>,
}

fn setup(cx: &mut TestAppContext) -> Setup {
    let state = Rc::new(Memory::default());
    let links = Rc::new(RefCell::new(Vec::new()));
    let (st, seen) = (state.clone(), links.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(DocStateHandle(st));
        cx.set_global(LinkOpenerHandle(Rc::new(move |url: &str| {
            seen.borrow_mut().push(url.to_string());
            Ok(())
        })));
    });
    Setup { state, links }
}

fn texts(cx: &mut TestAppContext, guide: &str, notice: &str) {
    let (guide, notice): (Rc<str>, Rc<str>) = (guide.into(), notice.into());
    cx.update(|cx| cx.set_global(DocTextsHandle { guide, notice }));
}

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

fn open<V: 'static>(
    cx: &mut TestAppContext,
    id: crate::feature::FeatureId,
) -> (AnyWindowHandle, Entity<V>) {
    cx.update(|cx| WindowRegistry::open(id, cx)).unwrap();
    cx.run_until_parked();
    let (h, v) = find::<V>(cx).expect("문서 창");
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

fn escape(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| window.press("escape", cx))
        .unwrap();
    cx.run_until_parked();
}

fn is_open(cx: &mut TestAppContext, id: crate::feature::FeatureId) -> bool {
    cx.update(|cx| cx.global::<WindowRegistry>().is_open(id))
}

// ---------- 넣은 문서 ----------

#[test]
fn bundled_docs_are_valid() {
    let pages = split_pages(GUIDE_MD);
    let titles: Vec<&str> = pages.iter().map(|p| p.title.as_str()).collect();
    assert_eq!(
        titles,
        [
            "시작하기",
            "주요 기능",
            "게임 위 HUD",
            "전체화면 팁",
            "마우스 투과",
            "단축키"
        ]
    );
    assert!(pages.iter().all(|p| !p.body.is_empty()));
    assert!(pages[5].body.contains(HOTKEYS_PLACEHOLDER));
    let n = parse_notice(NOTICE_MD).unwrap();
    assert_eq!(n.version, "1.0.0");
    assert!(!n.summary.is_empty());
}

#[gpui_kit::test]
fn guide_links_point_to_registered_features(cx: &mut TestAppContext) {
    setup(cx);
    let ids = open_links(GUIDE_MD);
    assert!(ids.len() >= 5);
    cx.update(|cx| {
        let r = cx.global::<FeatureRegistry>();
        for id in ids.iter().chain(open_links(NOTICE_MD).iter()) {
            assert!(r.find(id).is_some(), "{id}");
        }
    });
}

// ---------- 가이드 ----------

#[gpui_kit::test]
fn guide_pages_and_navigation(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (h, view) = open::<GuideView>(cx, GUIDE_ID);
    for i in 0..6 {
        assert!(visible(cx, h, &format!("page-{i}")), "page-{i}");
    }
    assert!(visible(cx, h, "page-title"));
    assert!(!visible(cx, h, "prev-btn"));
    assert!(visible(cx, h, "next-btn"));
    assert!(!visible(cx, h, "start-btn"));
    click(cx, h, "next-btn");
    view.read_with(cx, |v, _| assert_eq!(v.nav.page, 1));
    assert!(visible(cx, h, "prev-btn"));
    click(cx, h, "prev-btn");
    view.read_with(cx, |v, _| assert_eq!(v.nav.page, 0));
    click(cx, h, "page-5");
    view.read_with(cx, |v, _| {
        assert_eq!(v.nav.page, 5);
        assert_eq!(v.nav.text(), "6 / 6");
    });
    assert!(visible(cx, h, "start-btn"));
    assert!(!visible(cx, h, "next-btn"));
    // 아직 본 기록 없음
    assert!(!*s.state.seen.borrow());
    // 창이 닫히면 화면이 풀리며 기록한다 (테스트가 쥔 핸들도 놓는다)
    drop(view);
    click(cx, h, "start-btn");
    cx.run_until_parked();
    assert!(!is_open(cx, GUIDE_ID));
    assert!(*s.state.seen.borrow());
}

#[gpui_kit::test]
fn hotkey_page_fills_current_bindings(cx: &mut TestAppContext) {
    setup(cx);
    let (h, view) = open::<GuideView>(cx, GUIDE_ID);
    click(cx, h, "page-5");
    let body = cx.update(|cx| view.read(cx).body(cx));
    assert!(!body.contains(HOTKEYS_PLACEHOLDER));
    assert!(body.contains("| 클릭 투과 모드 전환 | `Ctrl+Shift+T` |"));
    assert!(body.contains("| 채팅 오버레이 보이기·숨기기 | `Ctrl+Shift+H` |"));
}

#[gpui_kit::test]
fn closing_guide_any_way_marks_seen(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (h, _) = open::<GuideView>(cx, GUIDE_ID);
    escape(cx, h);
    assert!(!is_open(cx, GUIDE_ID));
    assert!(*s.state.seen.borrow());

    *s.state.seen.borrow_mut() = false;
    let (h, _) = open::<GuideView>(cx, GUIDE_ID);
    click(cx, h, "close");
    cx.run_until_parked();
    assert!(!is_open(cx, GUIDE_ID));
    assert!(*s.state.seen.borrow());
}

#[gpui_kit::test]
fn guide_without_pages_says_so(cx: &mut TestAppContext) {
    setup(cx);
    texts(cx, "제목 없는 글", NOTICE_MD);
    let (h, view) = open::<GuideView>(cx, GUIDE_ID);
    view.read_with(cx, |v, _| assert!(v.pages.is_empty()));
    assert!(visible(cx, h, "guide-empty"));
    assert!(visible(cx, h, "start-btn"));
}

#[gpui_kit::test]
fn menu_toggles_guide(cx: &mut TestAppContext) {
    setup(cx);
    assert_eq!(
        menu_target(tw_core::launcher::MenuAction::ToggleWelcomeGuide),
        Target::Feature(GUIDE_ID)
    );
    cx.update(|cx| WindowRegistry::toggle(GUIDE_ID, cx))
        .unwrap();
    cx.run_until_parked();
    assert!(is_open(cx, GUIDE_ID));
    cx.update(|cx| WindowRegistry::toggle(GUIDE_ID, cx))
        .unwrap();
    cx.run_until_parked();
    assert!(!is_open(cx, GUIDE_ID));
}

// ---------- 공지 ----------

const NOTICE: &str = "---\nversion: 2.0.0\ntitle: 두 번째\ndate: 2027-01-01\nsummary: 요약 글\n---\n본문 [사이트](https://example.com)\n";

#[gpui_kit::test]
fn notice_shows_and_marks_read_on_confirm(cx: &mut TestAppContext) {
    let s = setup(cx);
    texts(cx, GUIDE_MD, NOTICE);
    let (h, view) = open::<NoticeView>(cx, NOTICE_ID);
    view.read_with(cx, |v, _| {
        let n = v.notice.as_ref().unwrap();
        assert_eq!(n.version, "2.0.0");
        assert_eq!(n.title, "두 번째");
    });
    for id in [
        "notice-version",
        "notice-title",
        "notice-summary",
        "confirm-btn",
    ] {
        assert!(visible(cx, h, id), "{id}");
    }
    assert!(!visible(cx, h, "notice-error"));
    assert_eq!(s.state.version.borrow().as_deref(), None);
    drop(view);
    click(cx, h, "confirm-btn");
    cx.run_until_parked();
    assert!(!is_open(cx, NOTICE_ID));
    assert_eq!(s.state.version.borrow().as_deref(), Some("2.0.0"));
}

#[gpui_kit::test]
fn notice_escape_and_close_also_mark_read(cx: &mut TestAppContext) {
    let s = setup(cx);
    let (h, _) = open::<NoticeView>(cx, NOTICE_ID);
    escape(cx, h);
    assert_eq!(s.state.version.borrow().as_deref(), Some("1.0.0"));
    *s.state.version.borrow_mut() = None;
    let (h, _) = open::<NoticeView>(cx, NOTICE_ID);
    click(cx, h, "close");
    cx.run_until_parked();
    assert_eq!(s.state.version.borrow().as_deref(), Some("1.0.0"));
}

#[gpui_kit::test]
fn broken_notice_shows_error_and_stays_unread(cx: &mut TestAppContext) {
    let s = setup(cx);
    texts(cx, GUIDE_MD, "머리말 없는 글");
    let (h, view) = open::<NoticeView>(cx, NOTICE_ID);
    view.read_with(cx, |v, _| assert!(v.notice.is_err()));
    assert!(visible(cx, h, "notice-error"));
    assert!(!visible(cx, h, "notice-title"));
    drop(view);
    click(cx, h, "confirm-btn");
    cx.run_until_parked();
    assert!(!is_open(cx, NOTICE_ID));
    assert_eq!(s.state.version.borrow().as_deref(), None);
    assert_eq!(*s.state.marks.borrow(), 0);
}

// ---------- 링크·시작 ----------

#[gpui_kit::test]
fn links_open_features_or_browser(cx: &mut TestAppContext) {
    let s = setup(cx);
    cx.update(|cx| follow_link("tweak://open/update-notice", cx))
        .unwrap();
    cx.run_until_parked();
    assert!(is_open(cx, NOTICE_ID));
    cx.update(|cx| follow_link("https://example.com/x", cx))
        .unwrap();
    assert_eq!(*s.links.borrow(), vec!["https://example.com/x"]);
    let err = cx
        .update(|cx| follow_link("tweak://open/no-such", cx))
        .unwrap_err();
    assert!(err.contains("없는 기능"));
    let err = cx.update(|cx| follow_link("file:///c:/x", cx)).unwrap_err();
    assert!(err.contains("열 수 없는 링크"));
    assert_eq!(s.links.borrow().len(), 1);
}

#[gpui_kit::test]
fn startup_picks_guide_then_unread_notice(cx: &mut TestAppContext) {
    let s = setup(cx);
    let target = |cx: &mut TestAppContext, wizard| cx.update(|cx| startup_target(wizard, cx));
    assert_eq!(target(cx, false), Some(GUIDE_ID));
    assert_eq!(target(cx, true), None);
    *s.state.seen.borrow_mut() = true;
    assert_eq!(target(cx, false), Some(NOTICE_ID));
    *s.state.version.borrow_mut() = Some("1.0.0".into());
    assert_eq!(target(cx, false), None);
    // 공지 버전이 바뀌면 다시 한 번
    texts(cx, GUIDE_MD, NOTICE);
    assert_eq!(target(cx, false), Some(NOTICE_ID));
    // 공지를 읽지 못하면 열지 않는다
    texts(cx, GUIDE_MD, "깨진 공지");
    assert_eq!(target(cx, false), None);

    cx.update(|cx| super::open_on_startup(false, cx));
    cx.run_until_parked();
    assert!(!is_open(cx, NOTICE_ID));
    texts(cx, GUIDE_MD, NOTICE);
    cx.update(|cx| super::open_on_startup(false, cx));
    cx.run_until_parked();
    assert!(is_open(cx, NOTICE_ID));
}

#[gpui_kit::test]
fn device_state_uses_device_settings(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!("tweak-docs-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let d = dir.clone();
    cx.update(|cx| {
        crate::device_settings::DeviceSettings::init(&d, cx);
        let s = super::DeviceDocState;
        assert!(!s.guide_seen(cx));
        assert_eq!(s.notice_version(cx), None);
        s.mark_guide_seen(cx).unwrap();
        s.mark_notice("1.0.0", cx).unwrap();
        assert!(s.guide_seen(cx));
        assert_eq!(s.notice_version(cx).as_deref(), Some("1.0.0"));
    });
    let saved = std::fs::read_to_string(dir.join("device-config.json")).unwrap();
    assert!(
        saved.contains("\"tweakGuideSeen\": true") || saved.contains("\"tweakGuideSeen\":true")
    );
    assert!(saved.contains("tweakNoticeVersion"));
    std::fs::remove_dir_all(&dir).unwrap();
}
