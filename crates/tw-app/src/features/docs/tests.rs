//! 문서 화면 테스트 (메모리 본 기록, 가짜 링크 열기, 바꿔 넣는 문서 글).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, SharedString, TestAppContext};
use tw_core::docs::{notice_sections, parse_notice};

use super::guide::{GuideView, TABS};
use super::notice::NoticeView;
use super::{
    DocState, DocStateHandle, DocTextsHandle, GUIDE_ID, NOTICE_ID, NOTICE_MD, SetupInput,
    SetupStore, SetupStoreHandle, startup_target,
};
use crate::chat_log_status::FolderCheck;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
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
}

fn setup(cx: &mut TestAppContext) -> Setup {
    let state = Rc::new(Memory::default());
    let st = state.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(DocStateHandle(st));
    });
    Setup { state }
}

fn texts(cx: &mut TestAppContext, notice: &str) {
    let notice: Rc<str> = notice.into();
    cx.update(|cx| cx.set_global(DocTextsHandle { notice }));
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
fn bundled_notice_is_valid() {
    let n = parse_notice(NOTICE_MD).unwrap();
    // 공지를 앱 버전과 함께 올린다
    assert_eq!(n.version, env!("CARGO_PKG_VERSION"));
    assert!(!n.summary.is_empty());
    let cards = notice_sections(&n.body);
    assert!(!cards.is_empty());
    assert!(
        cards
            .iter()
            .all(|c| c.badge.is_some() && !c.title.is_empty())
    );
}

// ---------- 가이드 ----------

/// 시작 마법사가 읽고 저장하는 곳 (메모리)
struct FakeSetup {
    profile: RefCell<Option<(String, Option<i64>)>>,
    dir: PathBuf,
    saved: RefCell<Vec<SetupInput>>,
    fail: Option<String>,
}

impl SetupStore for FakeSetup {
    fn profile(&self, _: &gpui_kit::App) -> Option<(String, Option<i64>)> {
        self.profile.borrow().clone()
    }
    fn log_dir(&self, _: &gpui_kit::App) -> PathBuf {
        self.dir.clone()
    }
    fn save(&self, input: SetupInput, _: &mut gpui_kit::App) -> Result<(), String> {
        if let Some(e) = &self.fail {
            return Err(e.clone());
        }
        self.saved.borrow_mut().push(input);
        Ok(())
    }
}

fn fake_setup(
    cx: &mut TestAppContext,
    profile: Option<(&str, Option<i64>)>,
    fail: Option<&str>,
) -> Rc<FakeSetup> {
    let fake = Rc::new(FakeSetup {
        profile: RefCell::new(profile.map(|(id, s)| (id.to_string(), s))),
        dir: PathBuf::from(r"C:\없는\ChatLog"),
        saved: RefCell::new(Vec::new()),
        fail: fail.map(str::to_string),
    });
    let store: Rc<dyn SetupStore> = fake.clone();
    cx.update(|cx| cx.set_global(SetupStoreHandle(store)));
    fake
}

#[gpui_kit::test]
fn guide_tabs_and_navigation(cx: &mut TestAppContext) {
    let s = setup(cx);
    fake_setup(cx, Some(("p1", Some(7))), None);
    let (h, view) = open::<GuideView>(cx, GUIDE_ID);
    for i in 0..TABS.len() {
        assert!(visible(cx, h, &format!("tab-{i}")), "tab-{i}");
    }
    assert!(visible(cx, h, "panel-0"));
    assert!(!visible(cx, h, "prev-btn"));
    assert!(visible(cx, h, "next-btn"));
    assert!(visible(cx, h, "start-btn"));
    assert!(visible(cx, h, "wizard-start"));
    click(cx, h, "next-btn");
    view.read_with(cx, |v, _| assert_eq!(v.nav.page, 1));
    assert!(visible(cx, h, "panel-1"));
    assert!(visible(cx, h, "prev-btn"));
    click(cx, h, "prev-btn");
    view.read_with(cx, |v, _| assert_eq!(v.nav.page, 0));
    for i in 1..TABS.len() {
        click(cx, h, &format!("tab-{i}"));
        assert!(visible(cx, h, &format!("panel-{i}")), "panel-{i}");
    }
    // 마지막 탭에는 다음이 없고 시작하기만 있다.
    assert!(!visible(cx, h, "next-btn"));
    assert!(visible(cx, h, "start-btn"));
    assert!(!*s.state.seen.borrow());
}

#[gpui_kit::test]
fn hud_and_shortcut_tabs_show_current_bindings(cx: &mut TestAppContext) {
    setup(cx);
    fake_setup(cx, Some(("p1", Some(7))), None);
    let (h, _) = open::<GuideView>(cx, GUIDE_ID);
    click(cx, h, "tab-3");
    for id in [
        "go-hud-edit",
        "go-today-settings",
        "go-xp",
        "go-magic-stone",
        "go-buff-timer",
    ] {
        assert!(visible(cx, h, id), "{id}");
    }
    click(cx, h, "tab-7");
    assert!(visible(cx, h, "shortcut-table"));
    assert!(visible(cx, h, "go-shortcuts"));
}

#[gpui_kit::test]
fn wizard_saves_only_what_changed_and_closes(cx: &mut TestAppContext) {
    let s = setup(cx);
    let fake = fake_setup(cx, Some(("p1", Some(7))), None);
    let (h, view) = open::<GuideView>(cx, GUIDE_ID);
    view.read_with(cx, |v, _| {
        assert_eq!(v.wizard.server, 7);
        assert_eq!(
            v.wizard.check,
            FolderCheck::Problem("지정된 폴더를 찾을 수 없습니다.".into())
        );
    });
    assert!(visible(cx, h, "wizard-path-status"));
    // 아무것도 바꾸지 않고 시작하면 프로필만 확인한다.
    drop(view);
    click(cx, h, "wizard-start");
    cx.run_until_parked();
    assert!(!is_open(cx, GUIDE_ID));
    assert!(*s.state.seen.borrow());
    assert_eq!(
        fake.saved.borrow().as_slice(),
        [SetupInput {
            profile: Some("p1".into()),
            server: None,
            log_dir: None,
        }]
    );

    // 서버와 폴더를 바꾸면 둘 다 저장한다.
    let (h, view) = open::<GuideView>(cx, GUIDE_ID);
    let dir = std::env::temp_dir();
    let d = dir.clone();
    cx.update(|cx| view.update(cx, |v, cx| v.set_log_dir(d, cx)));
    click(cx, h, "server-card-16");
    view.read_with(cx, |v, _| assert_eq!(v.wizard.server, 16));
    drop(view);
    click(cx, h, "start-btn");
    cx.run_until_parked();
    assert!(!is_open(cx, GUIDE_ID));
    assert_eq!(
        fake.saved.borrow().last(),
        Some(&SetupInput {
            profile: Some("p1".into()),
            server: Some(16),
            log_dir: Some(dir),
        })
    );
}

#[gpui_kit::test]
fn wizard_saves_server_when_profile_has_none(cx: &mut TestAppContext) {
    setup(cx);
    let fake = fake_setup(cx, Some(("p1", None)), None);
    let (h, view) = open::<GuideView>(cx, GUIDE_ID);
    drop(view);
    click(cx, h, "start-btn");
    cx.run_until_parked();
    assert_eq!(fake.saved.borrow()[0].server, Some(7));
}

#[gpui_kit::test]
fn wizard_keeps_window_when_it_cannot_save(cx: &mut TestAppContext) {
    setup(cx);

    fake_setup(
        cx,
        Some(("p1", Some(7))),
        Some("프로필이 바뀌었습니다. 시작 안내를 다시 열어 주세요."),
    );
    let (h, view) = open::<GuideView>(cx, GUIDE_ID);
    click(cx, h, "wizard-start");
    cx.run_until_parked();
    assert!(is_open(cx, GUIDE_ID));
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.wizard.status.as_deref(),
            Some("프로필이 바뀌었습니다. 시작 안내를 다시 열어 주세요.")
        )
    });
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
    // 전체 창을 숨긴 동안 누르면 닫지 않고 숨김을 푼다 (기존 `reopenUserHiddenWindow`)
    cx.update(|cx| WindowRegistry::toggle(GUIDE_ID, cx))
        .unwrap();
    cx.run_until_parked();
    assert!(cx.update(crate::all_windows::toggle));
    cx.update(|cx| WindowRegistry::toggle(GUIDE_ID, cx))
        .unwrap();
    cx.run_until_parked();
    assert!(is_open(cx, GUIDE_ID));
    assert!(!cx.update(|cx| crate::all_windows::hidden(cx)));
}

// ---------- 공지 ----------

const NOTICE: &str = "---\nversion: 2.0.0\ntitle: 두 번째\ndate: 2027-01-01\nsummary: 요약 글\n---\n본문 [사이트](https://example.com)\n";

#[gpui_kit::test]
fn notice_shows_and_marks_read_on_confirm(cx: &mut TestAppContext) {
    let s = setup(cx);
    texts(cx, NOTICE);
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
    assert_eq!(
        s.state.version.borrow().as_deref(),
        Some(env!("CARGO_PKG_VERSION"))
    );
    *s.state.version.borrow_mut() = None;
    let (h, _) = open::<NoticeView>(cx, NOTICE_ID);
    click(cx, h, "close");
    cx.run_until_parked();
    assert_eq!(
        s.state.version.borrow().as_deref(),
        Some(env!("CARGO_PKG_VERSION"))
    );
}

#[gpui_kit::test]
fn notice_gallery_opens_and_navigates_lightbox(cx: &mut TestAppContext) {
    setup(cx);
    texts(
        cx,
        "---\nversion: 3\ntitle: t\ndate: d\nsummary: s\nimages: ../img/chat-log.png, 없음.png, assets/img/supply-pads/blue.png\n---\n## 본문\n",
    );
    let (h, view) = open::<NoticeView>(cx, NOTICE_ID);
    // 없는 파일은 빼고 둘
    view.read_with(cx, |v, _| assert_eq!(v.images.len(), 2));
    assert!(visible(cx, h, "notice-gallery"));
    assert!(!visible(cx, h, "lightbox"));
    let thumb = |cx: &mut TestAppContext, i: usize| {
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            window.click(("notice-thumb", i), cx);
            window.render_frame(cx);
        })
        .unwrap();
    };
    thumb(cx, 1);
    let counter = |cx: &mut TestAppContext| {
        view.read_with(cx, |v, _| v.lightbox.map(|l| l.counter(v.images.len())))
    };
    assert_eq!(counter(cx).as_deref(), Some("이미지 2 / 2"));
    assert!(visible(cx, h, "lightbox-prev"));
    click(cx, h, "lightbox-next");
    assert_eq!(counter(cx).as_deref(), Some("이미지 1 / 2"));
    cx.update_window(h, |_, window, cx| window.press("left", cx))
        .unwrap();
    assert_eq!(counter(cx).as_deref(), Some("이미지 2 / 2"));
    // Esc는 크게 보기만 닫고 공지는 남는다
    escape(cx, h);
    assert!(counter(cx).is_none());
    assert!(is_open(cx, NOTICE_ID));
    thumb(cx, 0);
    click(cx, h, "lightbox-close");
    assert!(counter(cx).is_none());
    assert!(is_open(cx, NOTICE_ID));
}

#[gpui_kit::test]
fn broken_notice_shows_error_and_stays_unread(cx: &mut TestAppContext) {
    let s = setup(cx);
    texts(cx, "머리말 없는 글");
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
fn startup_picks_guide_then_unread_notice(cx: &mut TestAppContext) {
    let s = setup(cx);
    let target = |cx: &mut TestAppContext, wizard| cx.update(|cx| startup_target(wizard, cx));
    assert_eq!(target(cx, false), Some(GUIDE_ID));
    assert_eq!(target(cx, true), None);
    *s.state.seen.borrow_mut() = true;
    assert_eq!(target(cx, false), Some(NOTICE_ID));
    *s.state.version.borrow_mut() = Some(env!("CARGO_PKG_VERSION").into());
    assert_eq!(target(cx, false), None);
    // 공지 버전이 바뀌면 다시 한 번
    texts(cx, NOTICE);
    assert_eq!(target(cx, false), Some(NOTICE_ID));
    // 공지를 읽지 못하면 열지 않는다
    texts(cx, "깨진 공지");
    assert_eq!(target(cx, false), None);

    cx.update(|cx| super::open_on_startup(false, cx));
    cx.run_until_parked();
    assert!(!is_open(cx, NOTICE_ID));
    texts(cx, NOTICE);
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

/// 프로필을 아직 고르지 않았어도 시작하기로 폴더를 저장하고 닫는다 (기존도 프로필 없이 저장했다).
/// 서버는 프로필마다 저장하므로 고르지 않고 프로필을 고를 때 정한다고 알린다.
#[gpui_kit::test]
fn wizard_finishes_without_a_profile(cx: &mut TestAppContext) {
    let s = setup(cx);
    let fake = fake_setup(cx, None, None);
    let (h, view) = open::<GuideView>(cx, GUIDE_ID);
    assert!(visible(cx, h, "wizard-no-profile"));
    assert!(!visible(cx, h, "server-card-7"));
    let dir = std::env::temp_dir();
    let d = dir.clone();
    cx.update(|cx| view.update(cx, |v, cx| v.set_log_dir(d, cx)));
    drop(view);
    click(cx, h, "start-btn");
    cx.run_until_parked();
    assert!(!is_open(cx, GUIDE_ID));
    assert!(*s.state.seen.borrow());
    assert_eq!(
        fake.saved.borrow().as_slice(),
        [SetupInput {
            profile: None,
            server: None,
            log_dir: Some(dir),
        }]
    );
}

/// 게임을 다시 켜서 프로필을 다시 골라야 하는 중에도 시작 안내는 마지막으로 쓴 프로필에 저장한다
/// (기존 `cfg.activePlayProfileId`). 화면의 지금 프로필은 이때 비어 있다.
#[gpui_kit::test]
fn setup_store_uses_the_last_profile_while_choosing_again(cx: &mut TestAppContext) {
    use super::{AppSetupStore, SetupStore as _};
    use crate::app_settings::{AppSettings, memory::MemorySettings};
    use crate::device_settings::DeviceSettings;
    let data = std::env::temp_dir().join(format!("tweak-guide-last-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&data);
    std::fs::create_dir_all(&data).unwrap();
    let found = cx.update(|cx| {
        gpui_kit::init(cx);
        AppSettings::init(Box::new(MemorySettings::default()), cx);
        DeviceSettings::init(&data, cx);
        crate::game_model::GameModel::init(cx);
        crate::recording::init(&data, cx);
        let model = crate::recording::RecordingModel::global(cx);
        let id = model.read(cx).profiles[0].id.clone();
        let done = crate::recording::with_engine(cx, |e| {
            e.rec.service.update(&id, Some("본캐"), Some(16)).unwrap();
            e.rec.select(&id)
        })
        .expect("기록 엔진")
        .unwrap();
        assert!(done.success, "{:?}", done.error);
        // 다시 골라야 하는 동안 화면 모델은 지금 프로필을 비운다.
        model.update(cx, |m, _| {
            m.active = None;
            m.selection_required = true;
        });
        (AppSetupStore.profile(cx), id)
    });
    assert_eq!(found.0, Some((found.1, Some(16))));
    let _ = std::fs::remove_dir_all(&data);
}

/// 시작 안내를 연 뒤 프로필 선택 창에서 고르면 그 프로필에 저장한다 (연 때는 고른 프로필이 없었다).
#[gpui_kit::test]
fn wizard_follows_a_profile_chosen_after_opening(cx: &mut TestAppContext) {
    setup(cx);
    cx.update(crate::recording::init_without_engine);
    let fake = fake_setup(cx, None, None);
    let (h, view) = open::<GuideView>(cx, GUIDE_ID);
    assert!(visible(cx, h, "wizard-no-profile"));
    *fake.profile.borrow_mut() = Some(("p1".into(), Some(16)));
    cx.update(|cx| {
        crate::recording::RecordingModel::global(cx).update(cx, |m, cx| {
            m.active = Some("p1".into());
            cx.notify();
        })
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert_eq!(v.wizard.server, 16));
    drop(view);
    assert!(visible(cx, h, "server-card-16"));
    click(cx, h, "start-btn");
    cx.run_until_parked();
    assert!(!is_open(cx, GUIDE_ID));
    assert_eq!(
        fake.saved.borrow().as_slice(),
        [SetupInput {
            profile: Some("p1".into()),
            server: None,
            log_dir: None,
        }]
    );
}
