//! 실행 창(Dock·사이드바)과 분류 메뉴 창 UI 테스트.

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, AppContext as _, Bounds, Point, TestAppContext, WindowBounds, WindowOptions,
    px, size,
};
use tw_core::launcher::LauncherMode;

use crate::feature::{FeatureId, FeatureRegistry};
use crate::features::{
    self, buff_timer, dock::DockView, launcher_flyout, launcher_hint, sidebar, xp_detail,
};
use crate::game_model::GameModel;
use crate::launcher_board::LauncherBoard;
use crate::notify::{self, DesktopNotifier};
use crate::recording;
use crate::window_registry::WindowRegistry;

fn setup(cx: &mut TestAppContext, mode: LauncherMode) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        GameModel::init(cx);
        WindowRegistry::init(cx);
        LauncherBoard::init(cx);
        LauncherBoard::global(cx).update(cx, |b, _| b.settings.mode = mode);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
    });
}

fn is_open(cx: &mut TestAppContext, id: FeatureId) -> bool {
    cx.update(|cx| cx.global::<WindowRegistry>().is_open(id))
}

fn sync(cx: &mut TestAppContext) {
    cx.update(features::sync_overlays);
    cx.run_until_parked();
}

fn window<V: gpui_kit::Render>(
    cx: &mut TestAppContext,
    w: f32,
    h: f32,
    build: impl FnOnce(&mut gpui_kit::Context<V>) -> V + 'static,
) -> AnyWindowHandle {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(w), px(h)),
            })),
            ..Default::default()
        };
        gpui_kit::open_window(options, cx, |_, cx| cx.new(build))
            .expect("open window")
            .0
    });
    cx.run_until_parked();
    handle
}

#[gpui_kit::test]
fn dock_runs_menus(cx: &mut TestAppContext) {
    setup(cx, LauncherMode::DockBottom);
    cx.update(|cx| WindowRegistry::open(features::dock::ID, cx))
        .unwrap();
    let dock = window(cx, 600., 220., DockView::new);
    cx.update_window(dock, |_, window, cx| {
        window.render_frame(cx);
        // 첫 줄: Dock 숨기기·분류·숙제, 셋째 줄: 시스템 메뉴·설정·종료
        for id in [
            "dock-hide-btn",
            "cat-records",
            "cat-minigame",
            "contents-checker-btn",
        ] {
            assert!(window.try_find(id).is_some(), "{id}");
        }
        assert!(window.try_find("cat-homework").is_none());
        for id in [
            "slot-0",
            "slot-1",
            "master-mute-btn",
            "settings-btn",
            "close-btn",
        ] {
            assert!(window.try_find(id).is_some(), "{id}");
        }
        // 분류를 누르면 메뉴 창이 열린다.
        window.click("cat-records", cx);
        assert_eq!(LauncherBoard::global(cx).read(cx).flyout, Some("records"));
    })
    .unwrap();
    sync(cx);
    assert!(is_open(cx, launcher_flyout::IDS[0]));
    cx.update_window(dock, |_, window, cx| {
        // 전체 음소거·마우스 투과. 다른 메뉴를 고르면 분류 메뉴 창은 닫힌다.
        window.click("master-mute-btn", cx);
        assert!(LauncherBoard::global(cx).read(cx).settings.master_mute);
        assert_eq!(LauncherBoard::global(cx).read(cx).flyout, None);
        let before = GameModel::global(cx).read(cx).click_through;
        window.click("click-through-btn", cx);
        assert_eq!(GameModel::global(cx).read(cx).click_through, !before);
        window.click("cat-records", cx);
    })
    .unwrap();
    sync(cx);

    // 분류 메뉴: 옮긴 메뉴는 실행하고 창을 닫는다. 준비 중인 메뉴는 아무것도 하지 않는다.
    let flyout = window(cx, 600., 200., |cx| launcher_flyout::FlyoutView::new(0, cx));
    cx.update_window(flyout, |_, window, cx| {
        window.render_frame(cx);
        window.click("xp-hud-btn", cx);
        assert_eq!(LauncherBoard::global(cx).read(cx).flyout, None);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(is_open(cx, xp_detail::ID));
    sync(cx);
    assert!(!is_open(cx, launcher_flyout::IDS[0]));

    // 알림 설정 분류의 버프 타이머
    cx.update(|cx| LauncherBoard::global(cx).update(cx, |b, _| b.open_flyout("alarms")));
    sync(cx);
    assert!(is_open(cx, launcher_flyout::IDS[2]));
    let alarms = window(cx, 600., 200., |cx| launcher_flyout::FlyoutView::new(2, cx));
    cx.update_window(alarms, |_, window, cx| {
        window.render_frame(cx);
        window.click("buff-timer-btn", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(is_open(cx, buff_timer::ID));

    // Ctrl+Shift+D: Dock을 숨기면 분류 메뉴 창도 닫힌다.
    cx.update(|cx| LauncherBoard::global(cx).update(cx, |b, _| b.open_flyout("calculators")));
    sync(cx);
    assert!(is_open(cx, launcher_flyout::IDS[3]));
    cx.update(|cx| crate::commands::run(crate::commands::Command::ToggleDock, cx));
    sync(cx);
    assert!(!is_open(cx, features::dock::ID));
    assert!(!is_open(cx, launcher_flyout::IDS[3]));
}

#[gpui_kit::test]
fn sidebar_flyouts_hints_and_collapse(cx: &mut TestAppContext) {
    setup(cx, LauncherMode::SidebarRight);
    cx.update(|cx| WindowRegistry::open(sidebar::ID, cx))
        .unwrap();
    cx.run_until_parked();
    // 사이드바 방식에서는 Ctrl+Shift+D가 아무것도 하지 않는다.
    cx.update(|cx| crate::commands::run(crate::commands::Command::ToggleDock, cx));
    sync(cx);
    assert!(is_open(cx, sidebar::ID) && !is_open(cx, features::dock::ID));

    // 다른 분류를 누르면 앞 메뉴 창은 닫히고 새 창이 열린다.
    cx.update(|cx| LauncherBoard::global(cx).update(cx, |b, _| b.open_flyout("alarms")));
    sync(cx);
    assert!(is_open(cx, launcher_flyout::IDS[2]));
    cx.update(|cx| LauncherBoard::global(cx).update(cx, |b, _| b.open_flyout("minigame")));
    sync(cx);
    sync(cx);
    assert!(!is_open(cx, launcher_flyout::IDS[2]) && is_open(cx, launcher_flyout::IDS[7]));

    // 안내: 마우스를 올린 줄이 바뀌면 그 줄 옆에 다시 연다.
    cx.update(|cx| {
        LauncherBoard::global(cx).update(cx, |b, _| b.set_hint(Some((2, "알림 설정".into()))))
    });
    sync(cx);
    assert!(is_open(cx, launcher_hint::ID));
    cx.update(|cx| {
        LauncherBoard::global(cx).update(cx, |b, _| b.set_hint(Some((5, "정보 & 도감".into()))))
    });
    sync(cx);
    sync(cx);
    assert!(is_open(cx, launcher_hint::ID));
    assert_eq!(cx.update(|cx| cx.global::<launcher_hint::HintRow>().0), 5);

    // 접으면 창을 다시 만들고(크기가 바뀜) 메뉴 창·안내를 닫는다.
    cx.update(|cx| LauncherBoard::global(cx).update(cx, |b, _| b.toggle_sidebar()));
    sync(cx);
    sync(cx);
    sync(cx);
    assert!(is_open(cx, sidebar::ID));
    assert!(!cx.update(|cx| LauncherBoard::global(cx).read(cx).reopen));
    assert!(!is_open(cx, launcher_flyout::IDS[7]) && !is_open(cx, launcher_hint::ID));

    let side = window(cx, 50., 900., sidebar::SidebarView::new);
    cx.update_window(side, |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("cat-records").is_none());
        window.click("sidebar-toggle", cx);
        window.render_frame(cx);
        assert!(window.try_find("cat-records").is_some());
        window.click("cat-records", cx);
        assert_eq!(LauncherBoard::global(cx).read(cx).flyout, Some("records"));
    })
    .unwrap();
}

struct Recorder(Rc<RefCell<Vec<(String, String)>>>);
impl DesktopNotifier for Recorder {
    fn show(&self, title: &str, body: &str) -> Result<(), String> {
        self.0.borrow_mut().push((title.into(), body.into()));
        Ok(())
    }
}

#[gpui_kit::test]
fn desktop_notification(cx: &mut TestAppContext) {
    let log = Rc::new(RefCell::new(Vec::new()));
    cx.update(|cx| {
        // 알림 방법이 없으면 아무것도 하지 않는다.
        notify::show("제목", "본문", cx);
        notify::install(Box::new(Recorder(log.clone())), cx);
        let (title, body) = notify::abandoned_ten("카디프");
        notify::show(title, &body, cx);
    });
    assert_eq!(
        log.borrow().as_slice(),
        &[(
            "어벤던로드 알림".to_string(),
            "카디프 지역 10회 도달! 최고 효율 구간입니다.".to_string()
        )]
    );
}

#[gpui_kit::test]
fn follows_device_settings_from_the_settings_window(cx: &mut TestAppContext) {
    let dir = std::env::temp_dir().join(format!(
        "tw-launcher-device-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    cx.update(|cx| crate::device_settings::DeviceSettings::init(&dir, cx));
    setup(cx, LauncherMode::SidebarRight);
    cx.update(|cx| WindowRegistry::open(sidebar::ID, cx))
        .unwrap();
    sync(cx);
    assert!(is_open(cx, sidebar::ID));
    // Dock으로 바꾸면 사이드바를 닫고 Dock을 연다.
    cx.update(|cx| {
        crate::device_settings::DeviceSettings::set(cx, "sidebarPosition", Some("dock".into()))
    })
    .unwrap();
    sync(cx);
    sync(cx);
    assert_eq!(
        cx.update(|cx| LauncherBoard::global(cx).read(cx).mode()),
        LauncherMode::DockBottom
    );
    assert!(!is_open(cx, sidebar::ID));
    assert!(is_open(cx, features::dock::ID));
    let _ = std::fs::remove_dir_all(&dir);
}

/// Dock 프로필 단추도 사이드바처럼 프로필을 골라야 하면 노란 점을 보인다 (TWeak 추가).
#[gpui_kit::test]
fn dock_marks_the_profile_button_while_waiting(cx: &mut TestAppContext) {
    setup(cx, LauncherMode::DockBottom);
    let dock = window(cx, 600., 220., DockView::new);
    let dot = |cx: &mut TestAppContext| {
        cx.update_window(dock, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("profiles-btn").is_some());
            window.try_find("dock-profile-waiting").is_some()
        })
        .unwrap()
    };
    let set = |cx: &mut TestAppContext, waiting: bool| {
        cx.update(|cx| {
            recording::RecordingModel::global(cx).update(cx, |m, cx| {
                m.selection_required = waiting;
                cx.notify();
            })
        });
        cx.run_until_parked();
    };
    set(cx, false);
    assert!(!dot(cx));
    set(cx, true);
    assert!(dot(cx));
}
