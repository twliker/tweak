//! 환경 설정 창 UI 테스트 (임시 데이터 폴더, 가짜 프로필 설정, 메모리 단축키 저장소).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Point, TestAppContext, WindowBounds, WindowHandle,
    WindowOptions, px, size,
};
use serde_json::{Map, Value, json};
use tw_core::HotkeyAction;

use super::{SettingsView, pages};
use crate::app_settings::AppSettings;
use crate::app_settings::memory::MemorySettings;
use crate::chat_board::ChatBoard;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureRegistry;
use crate::recording;
use crate::settings_source::{self, ProfileSettings, SettingsSource, SettingsSourceHandle};
use crate::window_registry::WindowRegistry;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp(name: &str) -> Temp {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("tw-settings-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    Temp(dir)
}

#[derive(Default)]
pub(in crate::features) struct Fake {
    pub(in crate::features) profile: RefCell<Option<ProfileSettings>>,
    pub(in crate::features) saved: RefCell<Vec<(String, String, Option<Value>)>>,
}

impl SettingsSource for Fake {
    fn current(&self, _: &mut App) -> Result<Option<ProfileSettings>, String> {
        Ok(self.profile.borrow().clone())
    }
    fn save(&self, id: &str, key: &str, value: Option<Value>, _: &mut App) -> Result<(), String> {
        self.saved
            .borrow_mut()
            .push((id.into(), key.into(), value.clone()));
        if let Some(p) = self.profile.borrow_mut().as_mut() {
            match value {
                Some(v) => p.values.insert(key.into(), v),
                None => p.values.shift_remove(key),
            };
        }
        Ok(())
    }
}

pub(in crate::features) struct Setup {
    pub(in crate::features) fake: Rc<Fake>,
    hotkeys: MemorySettings,
    _dir: Temp,
}

pub(in crate::features) fn setup(cx: &mut TestAppContext, name: &str) -> Setup {
    let dir = temp(name);
    let fake = Rc::new(Fake::default());
    let hotkeys = MemorySettings::default();
    let (source, repo, data) = (fake.clone(), hotkeys.clone(), dir.0.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::widgets::number_keys::init(cx);
        AppSettings::init(Box::new(repo), cx);
        DeviceSettings::init(&data, cx);
        recording::init_without_engine(cx);
        cx.set_global(SettingsSourceHandle(source));
        let mut features = FeatureRegistry::default();
        crate::features::register_all(&mut features);
        cx.set_global(features);
        WindowRegistry::init(cx);
    });
    Setup {
        fake,
        hotkeys,
        _dir: dir,
    }
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<SettingsView>, Entity<SettingsView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(860.), px(1600.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| SettingsView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

/// 본문 밖에 있으면 보이도록 설정 본문을 굴린다.
fn reveal_with(
    scroll: &gpui_kit::ScrollHandle,
    window: &mut gpui_kit::Window,
    id: impl Into<gpui_kit::ElementId>,
    cx: &mut App,
) {
    let id = id.into();
    for _ in 0..8 {
        window.render_frame(cx);
        let handle = crate::widgets::testing::handle_of(window, &id);
        let Some(found) = window.try_find(handle) else {
            return;
        };
        if found.visible() {
            return;
        }
        let y = f32::from(found.bounds().origin.y);
        let offset = scroll.offset();
        scroll.set_offset(Point::new(offset.x, offset.y - px(y - 400.)));
    }
}

/// `id`가 있는 쪽을 찾아간다. 지금 쪽에 있으면 그대로 둔다.
fn go_to(
    view: &Entity<SettingsView>,
    id: &str,
    window: &mut gpui_kit::Window,
    cx: &mut App,
) -> bool {
    let shown = |window: &gpui_kit::Window| {
        let id = gpui_kit::ElementId::Name(id.to_string().into());
        crate::widgets::testing::exists(window, id)
    };
    window.render_frame(cx);
    if shown(window) {
        return true;
    }
    let here = view.read(cx).place;
    for place in pages::all() {
        view.update(cx, |v, cx| v.select_page(place, cx));
        window.render_frame(cx);
        if shown(window) {
            return true;
        }
    }
    view.update(cx, |v, cx| v.select_page(here, cx));
    window.render_frame(cx);
    false
}

/// "저장 및 적용"의 저장만 한다 (단추는 다 저장하면 창을 닫으므로).
fn save_only(cx: &mut TestAppContext, handle: WindowHandle<SettingsView>) -> bool {
    cx.update_window(handle.into(), |root, window, cx| {
        let view = root.downcast::<SettingsView>().unwrap();
        view.update(cx, |v, cx| v.save_all(window, cx))
    })
    .unwrap()
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<SettingsView>, ids: &[&str]) {
    cx.update_window(handle.into(), |root, window, cx| {
        let view = root.downcast::<SettingsView>().unwrap();
        for id in ids {
            assert!(go_to(&view, id, window, cx), "{id}");
            let v = view.read(cx).scroll.clone();
            reveal_with(&v, window, gpui_kit::SharedString::from(id.to_string()), cx);
            window.render_frame(cx);
            crate::widgets::testing::click(
                window,
                gpui_kit::SharedString::from(id.to_string()),
                cx,
            );
        }
        window.render_frame(cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: WindowHandle<SettingsView>, id: &'static str) -> bool {
    cx.update_window(handle.into(), |root, window, cx| {
        let view = root.downcast::<SettingsView>().unwrap();
        go_to(&view, id, window, cx)
    })
    .unwrap()
}

fn device(cx: &mut TestAppContext) -> Map<String, Value> {
    cx.update(|cx| DeviceSettings::values(cx))
}

fn message(cx: &mut TestAppContext, view: &Entity<SettingsView>) -> Option<(String, bool)> {
    view.read_with(cx, |v, _| {
        v.message.as_ref().map(|(t, e)| (t.to_string(), *e))
    })
}

#[gpui_kit::test]
fn device_settings_save_at_once_and_reach_consumers(cx: &mut TestAppContext) {
    let s = setup(cx, "device");
    let (handle, view) = open(cx);
    view.read_with(cx, |v, _| assert_eq!(v.place.0.id, "app"));
    click(
        cx,
        handle,
        &["choice-sidebarPosition-left", "toggle-masterMute"],
    );
    assert_eq!(
        Value::Object(device(cx)),
        json!({"sidebarPosition": "left", "masterMute": true})
    );
    // 파일에도 바로 저장한다.
    let saved: Value = serde_json::from_str(
        &std::fs::read_to_string(s._dir.0.join("device-config.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(saved["masterMute"], json!(true));

    // 채팅 표시 조건은 채팅 창 상태에 바로 반영한다 (기본은 경험치 줄 숨김).
    let shown = |cx: &mut TestAppContext| {
        cx.update(|cx| ChatBoard::global(cx).read(cx).filter.show_xp_gain)
    };
    assert!(!shown(cx));
    click(cx, handle, &["group-chat", "toggle-chatOverlayShowXpGain"]);
    assert!(shown(cx));
    // 기본값으로 돌리면 그 묶음 값만 지운다.
    click(cx, handle, &["reset-tab"]);
    assert!(!shown(cx));
    assert_eq!(
        Value::Object(device(cx)),
        json!({"sidebarPosition": "left", "masterMute": true})
    );
    assert_eq!(
        message(cx, &view),
        Some(("'필터' 설정을 기본값으로 되돌렸습니다.".into(), false))
    );
}

#[gpui_kit::test]
fn profile_settings_need_a_profile_and_save_to_it(cx: &mut TestAppContext) {
    let s = setup(cx, "profile");
    let (handle, view) = open(cx);
    click(
        cx,
        handle,
        &[
            "group-game",
            "toggle-digsiteHudEnabled",
            "inc-abandonedAutoHideMinutes",
        ],
    );
    assert!(visible(cx, handle, "profile-notice"));
    assert!(
        s.fake.saved.borrow().is_empty(),
        "프로필이 없으면 바꾸지 않는다"
    );

    *s.fake.profile.borrow_mut() = Some(ProfileSettings {
        id: "p1".into(),
        name: "사냥용".into(),
        values: Map::new(),
    });
    click(
        cx,
        handle,
        &[
            "group-app",
            "group-game",
            "toggle-digsiteHudEnabled",
            "inc-abandonedAutoHideMinutes",
            "inc-abandonedAutoHideMinutes",
        ],
    );
    assert_eq!(
        *s.fake.saved.borrow(),
        vec![
            ("p1".into(), "digsiteHudEnabled".into(), Some(json!(false))),
            (
                "p1".into(),
                "abandonedAutoHideMinutes".into(),
                Some(json!(11))
            ),
            (
                "p1".into(),
                "abandonedAutoHideMinutes".into(),
                Some(json!(12))
            ),
        ]
    );
    view.read_with(cx, |v, _| {
        let p = v.profile.as_ref().unwrap().as_ref().unwrap();
        assert_eq!(p.values["abandonedAutoHideMinutes"], json!(12));
    });
    // 프로필 설정은 기기 설정 파일에 쓰지 않는다.
    assert!(device(cx).is_empty());
    s.fake.saved.borrow_mut().clear();
    click(cx, handle, &["reset-tab"]);
    let saved = s.fake.saved.borrow();
    assert!(saved.iter().all(|(_, _, v)| v.is_none()));
    assert!(saved.iter().any(|(_, k, _)| k == "digsiteHudEnabled"));
}

#[gpui_kit::test]
fn chat_log_folder_is_checked_before_saving(cx: &mut TestAppContext) {
    let s = setup(cx, "logs");
    let (handle, view) = open(cx);
    click(cx, handle, &["group-logs"]);
    let set = |cx: &mut TestAppContext, text: String| {
        cx.update_window(handle.into(), |_, window, cx| {
            view.update(cx, |v, cx| {
                v.log_path.update(cx, |s, cx| s.set_value(text, window, cx))
            });
        })
        .unwrap();
    };
    let draft = |cx: &mut TestAppContext| {
        view.read_with(cx, |v, cx| {
            crate::exit_guard::DraftHolder::draft_state(v, cx)
        })
    };
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Clean);
    set(cx, s._dir.0.join("없는 폴더").display().to_string());
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Dirty);
    save_only(cx, handle);
    assert!(message(cx, &view).unwrap().1, "없는 폴더는 오류");
    assert!(device(cx).get("chatLogPath").is_none());

    let folder = s._dir.0.display().to_string();
    set(cx, format!("  {folder}  "));
    save_only(cx, handle);
    assert_eq!(device(cx)["chatLogPath"], json!(folder));
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Clean);
    assert!(!message(cx, &view).unwrap().1);
    click(cx, handle, &["log-path-default"]);
    assert!(device(cx).get("chatLogPath").is_none());
    view.read_with(cx, |v, cx| assert_eq!(v.log_path.read(cx).value(), ""));
}

#[gpui_kit::test]
fn data_tab_opens_import_and_profiles(cx: &mut TestAppContext) {
    let _s = setup(cx, "data");
    let (handle, _) = open(cx);
    click(cx, handle, &["group-data"]);
    // 알릴 것이 없을 때는 까닭 없는 안내 줄을 두지 않는다.
    assert!(!visible(cx, handle, "config-source"));
    click(cx, handle, &["open-import"]);
    let open =
        |cx: &mut TestAppContext, id| cx.update(|cx| cx.global::<WindowRegistry>().is_open(id));
    assert!(open(cx, crate::features::import_wizard::ID));
    click(cx, handle, &["open-profiles"]);
    assert!(open(cx, crate::features::profiles::ID));
    click(cx, handle, &["group-about"]);
    assert!(visible(cx, handle, "app-version"));
    click(cx, handle, &["open-guide"]);
    assert!(open(cx, crate::features::docs::GUIDE_ID));
    click(cx, handle, &["open-notice"]);
    assert!(open(cx, crate::features::docs::NOTICE_ID));
}

// ---- 단축키 (이전 설정 화면에서 옮긴 테스트) ----

fn saved_dock(store: &MemorySettings) -> Option<String> {
    store.0.borrow().as_ref().and_then(|s| {
        s.hotkeys
            .iter()
            .find(|(a, _)| *a == HotkeyAction::ToggleDock)
            .map(|(_, c)| c.to_string())
    })
}

#[gpui_kit::test]
fn changes_a_hotkey_through_the_ui(cx: &mut TestAppContext) {
    let s = setup(cx, "hotkey");
    let (handle, _) = open(cx);
    click(cx, handle, &["group-shortcuts"]);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("change-toggle_dock", cx);
        assert!(
            cx.global::<AppSettings>().capturing_hotkey,
            "입력 대기 중에는 전역 단축키를 해제"
        );
        window.press("ctrl-shift-k", cx);
        assert!(!cx.global::<AppSettings>().capturing_hotkey);
    })
    .unwrap();
    assert_eq!(saved_dock(&s.hotkeys).as_deref(), Some("Ctrl+Shift+K"));
}

#[gpui_kit::test]
fn rejects_duplicate_and_unsafe_chords(cx: &mut TestAppContext) {
    let s = setup(cx, "reject");
    let (handle, _) = open(cx);
    click(cx, handle, &["group-shortcuts"]);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("change-toggle_dock", cx);
        window.press("ctrl-shift-t", cx); // 클릭 투과와 겹침
        window.press("shift-k", cx); // Ctrl/Alt 없음
        // 받지 않았으므로 계속 입력 대기 중이다.
        assert!(cx.global::<AppSettings>().capturing_hotkey);
        window.press("escape", cx);
        assert!(!cx.global::<AppSettings>().capturing_hotkey);
    })
    .unwrap();
    assert_eq!(saved_dock(&s.hotkeys), None, "저장하지 않음");
    // 입력 대기 중에 다른 묶음으로 가면 단축키를 다시 등록한다.
    click(cx, handle, &["change-toggle_dock", "group-app"]);
    assert!(!cx.update(|cx| cx.global::<AppSettings>().capturing_hotkey));
}

/// 열린 기능 창의 화면 `V`에서 값을 읽는다.
fn read_view<V: 'static, T>(cx: &mut TestAppContext, f: impl Fn(&V) -> T) -> Option<T> {
    let windows = cx.update(|cx| cx.windows());
    windows.into_iter().find_map(|h| {
        let root = h.downcast::<gpui_kit::base::Root>()?;
        root.update(cx, |root, _, cx| {
            root.view()
                .clone()
                .downcast::<V>()
                .ok()
                .map(|v| f(v.read(cx)))
        })
        .ok()
        .flatten()
    })
}

#[gpui_kit::test]
fn shortcuts_open_and_highlight(cx: &mut TestAppContext) {
    let _s = setup(cx, "shortcuts");
    let (handle, view) = open(cx);
    click(cx, handle, &["group-alerts"]);
    for key in ["boss", "word", "custom", "buff", "xp", "gimmick", "discord"] {
        let id: &'static str = Box::leak(format!("shortcut-{key}").into_boxed_str());
        assert!(visible(cx, handle, id), "{id}");
    }
    // 다른 창: 열고 그 칸을 깜빡인다
    click(cx, handle, &["shortcut-boss"]);
    let is_open =
        |cx: &mut TestAppContext, id| cx.update(|cx| cx.global::<WindowRegistry>().is_open(id));
    assert!(is_open(cx, crate::features::field_boss::ID));
    assert_eq!(
        read_view::<crate::features::field_boss::FieldBossView, _>(cx, |v| v.flash.active()),
        Some(true)
    );
    click(cx, handle, &["shortcut-word"]);
    assert!(is_open(cx, crate::features::word_alarm::ID));
    assert_eq!(
        read_view::<crate::features::word_alarm::WordAlarmView, _>(cx, |v| v.flash.active()),
        Some(true)
    );
    click(cx, handle, &["shortcut-custom"]);
    assert!(is_open(cx, crate::features::custom_alert::ID));
    click(cx, handle, &["shortcut-discord"]);
    assert!(is_open(cx, crate::features::discord_alarm::ID));

    click(cx, handle, &["shortcut-buff"]);
    assert!(is_open(cx, crate::features::buff_timer::ID));
    click(cx, handle, &["shortcut-xp"]);
    assert!(is_open(cx, crate::features::xp_detail::ID));

    // 이 창의 묶음: 탭을 옮기고 그 묶음을 깜빡인다
    click(cx, handle, &["group-alerts", "shortcut-gimmick"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.place.0.id, "alerts");
        assert_eq!(v.flash_section, Some(super::game_alarms::GIMMICK_SECTION));
    });
}

#[derive(Clone, Default)]
struct Sounds(Rc<RefCell<Vec<(PathBuf, u8)>>>);
impl crate::alert_sound::SoundOutput for Sounds {
    fn play(&self, path: &std::path::Path, volume: u8) -> Result<(), String> {
        self.0.borrow_mut().push((path.to_path_buf(), volume));
        Ok(())
    }
    fn playing(&self) -> bool {
        false
    }
    fn play_effect(&self, path: &std::path::Path, volume: u8) -> Result<(), String> {
        self.play(path, volume)
    }
}

#[derive(Default)]
struct FakeAutoStart(std::sync::Mutex<Vec<bool>>);
impl crate::auto_start::AutoStart for FakeAutoStart {
    fn set(&self, enabled: bool) -> Result<Option<String>, String> {
        self.0.lock().unwrap().push(enabled);
        Ok(None)
    }
}

fn with_sound(cx: &mut TestAppContext, data: &std::path::Path) -> Sounds {
    let sounds = Sounds::default();
    let (s, d) = (sounds.clone(), data.to_path_buf());
    cx.update(|cx| {
        cx.set_global(crate::alert_sound::AlertSound::new(
            Box::new(s),
            std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
            &d,
        ));
        crate::launcher_board::LauncherBoard::init(cx);
    });
    sounds
}

fn click_id(
    cx: &mut TestAppContext,
    handle: WindowHandle<SettingsView>,
    id: impl Into<gpui_kit::ElementId>,
) {
    let id = id.into();
    cx.update_window(handle.into(), |root, window, cx| {
        let scroll = root
            .downcast::<SettingsView>()
            .unwrap()
            .read(cx)
            .scroll
            .clone();
        reveal_with(&scroll, window, id.clone(), cx);
        window.render_frame(cx);
        window.click(id, cx);
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn sound_volumes_notify_and_auto_launch(cx: &mut TestAppContext) {
    let s = setup(cx, "sound");
    with_sound(cx, &s._dir.0);
    let auto = std::sync::Arc::new(FakeAutoStart::default());
    let port = auto.clone();
    cx.update(|cx| {
        DeviceSettings::set(cx, "autoLaunch", Some(json!(false))).unwrap();
        crate::auto_start::init_with(port, cx);
    });
    assert_eq!(*auto.0.lock().unwrap(), [false], "정해진 값은 켤 때 맞춘다");
    let (handle, _) = open(cx);

    let closed = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            cx.global::<crate::alert_sound::AlertSound>()
                .settings
                .notify_when_game_closed
        })
    };
    assert!(!closed(cx));
    click(cx, handle, &["toggle-notifyWhenGameClosed"]);
    assert!(closed(cx));

    let vol = |cx: &mut TestAppContext, key: &str| {
        cx.update(|cx| crate::alert_sound::feedback_volume(key, cx))
    };
    assert_eq!(vol(cx, "volumeContentsChecker"), 30);
    click(
        cx,
        handle,
        &["inc-volumeContentsChecker", "dec-volumeCalculators"],
    );
    assert_eq!(vol(cx, "volumeContentsChecker"), 31);
    assert_eq!(vol(cx, "volumeCalculators"), 29);
    click(cx, handle, &["mute-volumeContentsChecker"]);
    assert_eq!(device(cx)["volumeContentsChecker"], json!(0));
    click(cx, handle, &["mute-volumeContentsChecker"]);
    assert_eq!(vol(cx, "volumeContentsChecker"), 31, "음소거 전 크기로");

    click(cx, handle, &["toggle-autoLaunch"]);
    click(cx, handle, &["toggle-autoLaunch"]);
    assert_eq!(*auto.0.lock().unwrap(), [false, true, false]);
}

#[gpui_kit::test]
fn custom_sounds_add_preview_rename_delete(cx: &mut TestAppContext) {
    let s = setup(cx, "custom");
    let sounds = with_sound(cx, &s._dir.0);
    let src = s._dir.0.join("source");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(src.join("내 소리!.mp3"), b"abc").unwrap();
    std::fs::write(src.join("bad.txt"), b"abc").unwrap();
    let (handle, view) = open(cx);
    assert!(visible(cx, handle, "custom-sound-add"));

    view.update(cx, |v, cx| v.add_custom_sound(&src.join("bad.txt"), cx));
    let msg = view.read_with(cx, |v, _| v.sound_message.clone()).unwrap();
    assert!(msg.1 && msg.0.contains("mp3"), "{msg:?}");
    view.update(cx, |v, cx| {
        v.add_custom_sound(&src.join("내 소리!.mp3"), cx)
    });
    let list = tw_core::sound_settings::custom_sounds(&device(cx));
    assert_eq!(list.len(), 1);
    assert_eq!(list[0].name, "내 소리!");
    assert!(list[0].file.starts_with("custom_") && list[0].file.ends_with("_내소리.mp3"));
    let copied = s._dir.0.join("custom_sounds").join(&list[0].file);
    assert_eq!(std::fs::read(&copied).unwrap(), b"abc");
    // 다른 알림의 소리 목록에 나온다.
    let names: Vec<String> = cx.update(|cx| {
        crate::features::word_alarm::sound_list(&DeviceSettings::values(cx))
            .into_iter()
            .map(|s| s.name)
            .collect()
    });
    assert!(names.contains(&"내 소리!".to_string()));

    click_id(cx, handle, ("custom-sound-play", 0usize));
    assert_eq!(sounds.0.borrow().last().unwrap(), &(copied.clone(), 50));

    // 이름 칸을 누르면 고칠 수 있다 (기존 이름 입력 칸).
    click_id(cx, handle, ("custom-sound-name", 0usize));
    let input = view
        .read_with(cx, |v, _| v.sound_rename.as_ref().map(|(_, i)| i.clone()))
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| {
        input.update(cx, |s, cx| s.set_value("보스 소리", window, cx));
    })
    .unwrap();
    // Enter·칸 벗어남과 같은 저장
    view.update(cx, |v, cx| v.finish_rename(cx));
    let list = tw_core::sound_settings::custom_sounds(&device(cx));
    assert_eq!(list[0].name, "보스 소리");

    click_id(cx, handle, ("custom-sound-delete", 0usize));
    assert!(copied.exists(), "첫 번째는 확인만 묻는다");
    click_id(cx, handle, ("custom-sound-delete", 0usize));
    assert!(tw_core::sound_settings::custom_sounds(&device(cx)).is_empty());
    assert!(!copied.exists());
}

#[gpui_kit::test]
fn gimmick_sounds_choose_preview_and_ethos_preview(cx: &mut TestAppContext) {
    let s = setup(cx, "gimmick");
    let sounds = with_sound(cx, &s._dir.0);
    let (handle, _) = open(cx);
    click(cx, handle, &["group-alerts"]);
    // 기본값은 기존 앱과 같다.
    assert!(visible(cx, handle, "sound-lokagosAlertSound"));
    assert!(!visible(cx, handle, "sound-lokagosAlertSound-popup"));

    // 소리 없음을 고르면 미리듣기도 울리지 않는다.
    click(cx, handle, &["sound-lokagosAlertSound-0"]);
    assert_eq!(device(cx)["lokagosAlertSound"], json!("none"));
    click(cx, handle, &["preview-lokagosAlertSound"]);
    assert!(sounds.0.borrow().is_empty());

    // 기본 목록 첫 소리(기본 알림)를 고르고 음량을 줄여 미리 듣는다.
    click(
        cx,
        handle,
        &[
            "sound-lokagosAlertSound-1",
            "dec-lokagosAlertVolume",
            "preview-lokagosAlertSound",
        ],
    );
    assert_eq!(device(cx)["lokagosAlertSound"], json!("orb.mp3"));
    let (path, volume) = sounds.0.borrow().last().cloned().unwrap();
    assert!(path.ends_with("orb.mp3"));
    assert_eq!(volume, 39);
    // 음량 음소거 단추
    click(cx, handle, &["mute-lokagosAlertVolume"]);
    assert_eq!(device(cx)["lokagosAlertVolume"], json!(0));

    // 제2사도 종료음 기본값으로 미리듣기
    click(cx, handle, &["preview-abyssApostleEndSound"]);
    let (path, volume) = sounds.0.borrow().last().cloned().unwrap();
    assert!(path.ends_with("제2사도_반사_패턴_종료.mp3"));
    assert_eq!(volume, 40);
    // 기존처럼 이름표가 있는 미리보기 카드도 뜬다.
    let labels = cx.update(|cx| {
        crate::alert_toast::ToastBoard::global(cx)
            .read(cx)
            .toasts
            .items
            .iter()
            .map(|t| t.request.label.clone())
            .collect::<Vec<_>>()
    });
    assert!(
        labels.contains(&"제2사도 반사 종료".to_string()),
        "{labels:?}"
    );
    assert!(
        labels.contains(&"로카고스 기믹 알림".to_string()),
        "{labels:?}"
    );

    // 에토스 화면 미리보기
    click(
        cx,
        handle,
        &["choice-ethosAlertColor-cyan", "preview-ethos"],
    );
    assert_eq!(device(cx)["ethosAlertColor"], json!("cyan"));
    let shown = cx.update(|cx| {
        crate::recording::RecordingModel::global(cx)
            .read(cx)
            .mechanic
            .get(tw_core::mechanic_alert::AlertKind::Ethos)
            .is_some()
    });
    assert!(shown);
}

#[gpui_kit::test]
fn chat_tabs_channels_custom_tabs_and_filters(cx: &mut TestAppContext) {
    use tw_store::chat_settings::{
        BLACKLIST_KEY, CUSTOM_TABS_KEY, SELECTED_CHANNELS_KEY, VISIBLE_TABS_KEY,
    };
    let _s = setup(cx, "chat-lists");
    let (handle, view) = open(cx);
    click(
        cx,
        handle,
        &["group-chat", "visible-tab-Team", "basic-channel-shout"],
    );
    assert_eq!(
        device(cx)[VISIBLE_TABS_KEY],
        json!(["Basic", "General", "Whisper", "Club", "Shout", "System"])
    );
    assert_eq!(
        device(cx)[SELECTED_CHANNELS_KEY],
        json!(["general", "whisper", "team", "club", "system"])
    );
    // 채팅 창에 바로 반영한다.
    let tabs = cx.update(|cx| ChatBoard::global(cx).read(cx).filter.built_in_tabs());
    assert!(!tabs.contains(&"Team"));

    let editor = view.read_with(cx, |v, _| v.chat_lists.clone());
    let type_in = |cx: &mut TestAppContext,
                   pick: fn(
        &super::chat_lists::ChatListsEditor,
    ) -> Entity<gpui_kit::component::input::InputState>,
                   text: &str| {
        let input = editor.read_with(cx, |e, _| pick(e));
        cx.update_window(handle.into(), |_, window, cx| {
            input.update(cx, |s, cx| s.set_value(text.to_string(), window, cx));
        })
        .unwrap();
    };
    let message = |cx: &mut TestAppContext| {
        editor.read_with(cx, |e, _| {
            e.message.clone().map(|(t, err)| (t.to_string(), err))
        })
    };

    // 제외 필터: 짧은 문구 거절, 추가, 지우기
    type_in(cx, |e| e.filter_input.clone(), "사기꾼");
    assert_eq!(
        view.read_with(cx, crate::exit_guard::DraftHolder::draft_state),
        tw_core::exit_guard::DraftState::Dirty
    );
    click(cx, handle, &["filter-add"]);
    assert!(message(cx).unwrap().1);
    assert!(device(cx).get(BLACKLIST_KEY).is_none());
    // 거절되면 입력 칸에 초점이 돌아온다 (기존 `input.focus()`)
    let filter = editor.read_with(cx, |e, _| e.filter_input.clone());
    cx.update_window(handle.into(), |_, window, cx| {
        use gpui_kit::Focusable as _;
        assert!(filter.read(cx).focus_handle(cx).is_focused(window));
    })
    .unwrap();
    type_in(cx, |e| e.filter_input.clone(), "/남은 공격 횟수/");
    click(cx, handle, &["filter-add"]);
    assert_eq!(device(cx)[BLACKLIST_KEY], json!(["/남은 공격 횟수/"]));
    let blacklist = cx.update(|cx| ChatBoard::global(cx).read(cx).filter.blacklist.clone());
    assert_eq!(blacklist, ["/남은 공격 횟수/"]);
    click_id(cx, handle, ("filter-remove", 0usize));
    assert_eq!(device(cx)[BLACKLIST_KEY], json!([]));

    // 사용자 탭: 채널 없이 거절, 시스템 색 하나 빼고 추가, 두 번 눌러 삭제
    type_in(cx, |e| e.tab_name.clone(), "사냥용");
    // 기존: 작성 중인 탭이 있으면 "즉시 적용"을 막고 알린다.
    click(cx, handle, &["chat-apply"]);
    let applied = view.read_with(cx, |v, _| {
        v.message.as_ref().map(|(t, e)| (t.to_string(), *e))
    });
    assert!(
        applied.is_some_and(|(t, e)| e && t.starts_with("작성 중인 사용자 정의 탭이 있습니다."))
    );
    click(cx, handle, &["custom-tab-add"]);
    assert!(message(cx).unwrap().0.contains("채널"));
    assert!(!visible(cx, handle, "new-tab-color-red"));
    click(
        cx,
        handle,
        &[
            "new-tab-channel-general",
            "new-tab-channel-system",
            "new-tab-color-red",
            "custom-tab-add",
        ],
    );
    let tabs = device(cx)[CUSTOM_TABS_KEY].clone();
    assert_eq!(tabs[0]["name"], json!("사냥용"));
    assert_eq!(tabs[0]["channels"], json!(["general", "system"]));
    assert_eq!(
        tabs[0]["systemColorFilters"],
        json!(["purple", "green", "blue", "gray", "yellow"])
    );
    assert_eq!(
        message(cx),
        Some(("'사냥용' 탭을 추가했습니다.".into(), false))
    );
    let custom = cx.update(|cx| ChatBoard::global(cx).read(cx).filter.custom_tabs.len());
    assert_eq!(custom, 1);
    editor.read_with(cx, |e, _| assert!(e.draft_channels.is_empty()));
    click_id(cx, handle, ("custom-tab-delete", 0usize));
    assert_eq!(device(cx)[CUSTOM_TABS_KEY].as_array().unwrap().len(), 1);
    click_id(cx, handle, ("custom-tab-delete", 0usize));
    assert_eq!(device(cx)[CUSTOM_TABS_KEY], json!([]));
}

#[gpui_kit::test]
fn chat_window_switches_fonts_sizes_and_colors(cx: &mut TestAppContext) {
    use super::chat_look::ColorSlot;
    use tw_store::chat_look::{WINDOW_KEYS, chat_look};
    let _s = setup(cx, "chat-look");
    let fonts = temp("chat-look-fonts");
    let font_dir = fonts.0.clone();
    cx.update(|cx| crate::chat_fonts::ChatFontBook::init(&font_dir, cx));
    let (handle, view) = open(cx);
    click(cx, handle, &["group-chat"]);

    // 창 켜기: 보조 1은 메인을 켤 때 함께 열린다. 켬·끔은 저장된다.
    click(cx, handle, &["chat-window-1"]);
    let open_now = cx.update(|cx| ChatBoard::global(cx).read(cx).open);
    assert_eq!(open_now, [false; 3]);
    assert_eq!(device(cx)[WINDOW_KEYS[1].enabled], json!(true));
    click(cx, handle, &["chat-window-0"]);
    let open_now = cx.update(|cx| ChatBoard::global(cx).read(cx).open);
    assert_eq!(open_now, [true, true, false]);
    assert_eq!(device(cx)[WINDOW_KEYS[0].enabled], json!(true));

    // 글꼴: 메인 맑은 고딕, 보조 2 바탕 → 모두 메인 글꼴로
    click(cx, handle, &["font-0-1", "font-2-5"]);
    assert_eq!(device(cx)[WINDOW_KEYS[0].font_family], json!("malgun"));
    assert_eq!(device(cx)[WINDOW_KEYS[2].font_family], json!("batang"));
    click(cx, handle, &["chat-font-use-main"]);
    assert_eq!(device(cx)[WINDOW_KEYS[2].font_family], json!(""));
    let look = cx.update(|cx| ChatBoard::global(cx).read(cx).look.clone());
    assert_eq!(look.windows[2].font_key, "malgun");

    // 크기: 메인 글자 +1, 보조 1 글자 0 → 12 → 0, 불투명도 −5%, 너비 +10
    click(cx, handle, &["inc-font-size-0", "font-size-1-12"]);
    assert_eq!(device(cx)[WINDOW_KEYS[0].font_size], json!(15));
    assert_eq!(device(cx)[WINDOW_KEYS[1].font_size], json!(12));
    click(
        cx,
        handle,
        &[
            "font-size-1-0",
            "dec-opacity-0",
            "inc-width-2",
            "dec-height-1",
        ],
    );
    assert_eq!(device(cx)[WINDOW_KEYS[1].font_size], json!(0));
    assert_eq!(device(cx)[WINDOW_KEYS[0].opacity], json!(0.75));
    assert_eq!(device(cx)[WINDOW_KEYS[2].width], json!(460));
    assert_eq!(device(cx)[WINDOW_KEYS[1].height], json!(390));
    let look = cx.update(|cx| ChatBoard::global(cx).read(cx).look.clone());
    assert_eq!(
        (look.windows[1].font_size, look.windows[0].opacity),
        (15., 0.75)
    );

    // 색: 팀 글씨색, 닉네임 따로, 에타 색
    let editor = view.read_with(cx, |v, _| v.chat_look.clone());
    editor.update(cx, |e, cx| e.set_color(ColorSlot::Text(2), "#123456", cx));
    click(cx, handle, &["nickname-custom"]);
    editor.update(cx, |e, cx| {
        e.set_color(ColorSlot::Nickname(2), "#abcdef", cx);
        e.set_color(ColorSlot::Eta(4), "#010203", cx);
        e.set_color(ColorSlot::Eta(0), "nope", cx);
    });
    click(cx, handle, &["chat-compact", "chat-eta-colors"]);
    let look = cx.update(|cx| chat_look(&DeviceSettings::values(cx)));
    assert_eq!(look.text_color("team"), Some("#123456"));
    assert_eq!(look.nickname_color("team"), Some("#abcdef"));
    assert!(look.compact);
    assert_eq!(look.eta_color(100), Some("#010203"));
    assert_eq!(look.eta_color(1), Some("#94a3b8"));
    let board_look = cx.update(|cx| ChatBoard::global(cx).read(cx).look.clone());
    assert_eq!(board_look, look);

    // 글꼴 파일: 글꼴이 아니면 거절
    let fake = fonts.0.join("가짜.ttf");
    std::fs::write(&fake, b"not a font file").unwrap();
    editor.update(cx, |e, cx| e.add_font(&fake, cx));
    let msg = editor.read_with(cx, |e, _| e.message.clone()).unwrap();
    assert!(msg.1 && msg.0.contains("글꼴 파일이 아닙니다"));
    // 글꼴이면 더하고 메인 창 글꼴로 바로 고른다 (기존 `chat-font-add`)
    let real = fonts.0.join("시험.ttf");
    std::fs::copy(
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../assets/fonts/TWeakInter-Regular.ttf"
        ),
        &real,
    )
    .unwrap();
    editor.update(cx, |e, cx| e.add_font(&real, cx));
    let msg = editor.read_with(cx, |e, _| e.message.clone()).unwrap();
    assert!(!msg.1, "{msg:?}");
    let main = cx.update(|cx| {
        DeviceSettings::get(cx, WINDOW_KEYS[0].font_family)
            .and_then(|v| v.as_str().map(str::to_string))
    });
    let custom = cx.update(|cx| crate::chat_fonts::ChatFontBook::custom(cx));
    assert_eq!(main.as_deref(), custom.last().map(|(id, _)| id.as_str()));
}

#[gpui_kit::test]
fn app_behavior_options_and_quick_search(cx: &mut TestAppContext) {
    let _s = setup(cx, "behavior");
    let (handle, view) = open(cx);
    // 창 동작 (이 PC 설정)
    click(
        cx,
        handle,
        &[
            "toggle-followGameWindow",
            "toggle-windowSnapEnabled",
            "toggle-autoOpenContentsChecker",
            "group-game",
            "toggle-showHudShortcuts",
            "group-data",
            "choice-diaryKeepDays-0",
        ],
    );
    assert_eq!(
        Value::Object(device(cx)),
        json!({
            "followGameWindow": false,
            "windowSnapEnabled": true,
            "autoOpenContentsChecker": true,
            "showHudShortcuts": false,
            "diaryKeepDays": 0,
        })
    );
    cx.update(|cx| {
        assert!(!crate::overlay::follows_game(cx));
        assert!(crate::overlay::snap_enabled(cx));
        assert!(!crate::app_behavior::hud_shortcuts_visible(cx));
    });

    // 빠른 검색: 결과를 누르면 그 묶음으로 옮겨 깜빡이고 검색 칸을 비운다.
    let search = |cx: &mut TestAppContext, text: &str| {
        let text = text.to_string();
        cx.update_window(handle.into(), |_, window, cx| {
            view.update(cx, |v, cx| {
                v.search.update(cx, |s, cx| s.set_value(text, window, cx));
                cx.notify();
            });
            window.render_frame(cx);
        })
        .unwrap();
    };
    search(cx, "모서리");
    cx.update_window(handle.into(), |_, window, cx| {
        assert!(window.try_find(("search-result", 0usize)).is_some());
        window.click(("search-result", 0usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, cx| {
        assert_eq!(v.place.0.id, "windows");
        assert_eq!(v.flash_section, Some("창 동작"));
        assert_eq!(v.search.read(cx).value().to_string(), "");
    });
    // 없는 검색어
    search(cx, "없는설정이름xyz");
    assert!(visible(cx, handle, "search-empty"));
    // 기능 창 결과는 그 창을 연다.
    search(cx, "버프 타이머 상세");
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("search-result", 0usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    assert!(cx.update(|cx| {
        cx.global::<WindowRegistry>()
            .is_open(crate::features::buff_timer::ID)
    }));
}

/// 검색 칸의 ↑·↓는 결과를 돌아가며 고르고 Enter는 고른 결과로, Esc는 검색만 지운다 (창은 그대로).
#[gpui_kit::test]
fn quick_search_keys(cx: &mut TestAppContext) {
    use gpui_kit::test::TestWindowExt as _;
    let _s = setup(cx, "search-keys");
    let (handle, view) = open(cx);
    let query = "알림";
    let count = super::search::search(query).len();
    assert!(count >= 3, "결과가 여럿이어야 한다");
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.search.update(cx, |s, cx| {
                s.set_value(query, window, cx);
                s.focus(window, cx);
            });
        });
        window.render_frame(cx);
    })
    .unwrap();
    let press = |cx: &mut TestAppContext, key: &str| {
        cx.update_window(handle.into(), |_, window, cx| window.press(key, cx))
            .unwrap();
        cx.run_until_parked();
    };
    let cursor = |cx: &mut TestAppContext| view.read_with(cx, |v, _| v.search_cursor);
    press(cx, "down");
    assert_eq!(cursor(cx), Some(0));
    press(cx, "down");
    assert_eq!(cursor(cx), Some(1));
    press(cx, "up");
    press(cx, "up");
    assert_eq!(cursor(cx), Some(count - 1), "처음에서 위로 가면 끝");
    press(cx, "down");
    assert_eq!(cursor(cx), Some(0), "끝에서 아래로 가면 처음");
    press(cx, "down");
    press(cx, "enter");
    view.read_with(cx, |v, cx| {
        assert_eq!(v.search.read(cx).value().to_string(), "");
        assert_eq!(v.search_cursor, None);
    });
    // Esc는 검색을 지우고 창은 닫지 않는다
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.search.update(cx, |s, cx| {
                s.set_value(query, window, cx);
                s.focus(window, cx);
            });
        });
    })
    .unwrap();
    press(cx, "escape");
    assert!(
        cx.update_window(handle.into(), |_, _, _| ()).is_ok(),
        "창은 그대로"
    );
    view.read_with(cx, |v, cx| {
        assert_eq!(v.search.read(cx).value().to_string(), "")
    });
    // Ctrl+F는 검색 칸으로 가서 쓴 글을 고른다 (기존 `input.focus(); input.select()`)
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.search.update(cx, |s, cx| s.set_value(query, window, cx));
        });
        window.render_frame(cx);
    })
    .unwrap();
    press(cx, "ctrl-f");
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.input("버프", cx);
    })
    .unwrap();
    cx.run_until_parked();
    view.read_with(cx, |v, cx| {
        assert_eq!(v.search.read(cx).value().to_string(), "버프")
    });
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.search.update(cx, |s, cx| s.set_value("", window, cx));
        });
    })
    .unwrap();
    // 검색 칸 밖의 Esc는 창을 닫는다 (초점이 없어도)
    cx.update_window(handle.into(), |_, window, cx| window.blur(cx))
        .unwrap();
    press(cx, "escape");
    assert!(cx.update_window(handle.into(), |_, _, _| ()).is_err());
}

#[gpui_kit::test]
fn unbinds_hotkeys_and_sets_exit_reminder(cx: &mut TestAppContext) {
    let s = setup(cx, "unbind");
    let (handle, view) = open(cx);
    click(cx, handle, &["group-shortcuts"]);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("change-toggle_dock", cx);
        window.press("ctrl-shift-k", cx);
    })
    .unwrap();
    assert_eq!(saved_dock(&s.hotkeys).as_deref(), Some("Ctrl+Shift+K"));
    // 줄의 되돌리기 단추(마우스를 올리면 보임)는 기본값으로 돌린다.
    view.update(cx, |v, cx| v.reset_hotkey(HotkeyAction::ToggleDock, cx));
    assert_eq!(saved_dock(&s.hotkeys).as_deref(), Some("Ctrl+Shift+D"));
    let hotkeys = cx.update(|cx| AppSettings::get(cx).hotkeys.clone());
    assert!(
        hotkeys
            .iter()
            .any(|(a, _)| *a == HotkeyAction::ToggleContentsChecker)
    );
    assert!(
        !hotkeys
            .iter()
            .any(|(a, _)| *a == HotkeyAction::ToggleAllWindows)
    );

    // 게임 종료 리마인더: 켜기와 문구
    click(cx, handle, &["group-app", "toggle-gameExitReminderEnabled"]);
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.exit_message
                .update(cx, |s, cx| s.set_value("  거래게시판 확인!  ", window, cx))
        });
    })
    .unwrap();
    save_only(cx, handle);
    let d = device(cx);
    assert_eq!(d["gameExitReminderEnabled"], json!(true));
    assert_eq!(d["gameExitReminderMessage"], json!("거래게시판 확인!"));
    // 비우면 지운다 (기본 문구)
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            v.exit_message
                .update(cx, |s, cx| s.set_value("", window, cx))
        });
    })
    .unwrap();
    save_only(cx, handle);
    assert!(!device(cx).contains_key("gameExitReminderMessage"));
}

struct FakeBackupHost {
    restarted: std::cell::Cell<bool>,
}

impl crate::data_backup::BackupHost for FakeBackupHost {
    fn snapshot_db(&self, target: &std::path::Path, _: &mut App) -> Result<bool, String> {
        std::fs::write(target, "db-copy").map_err(|e| e.to_string())?;
        Ok(true)
    }
    fn restart(&self, _: &mut App) {
        self.restarted.set(true);
    }
}

#[gpui_kit::test]
fn backup_restore_and_chat_log_retention(cx: &mut TestAppContext) {
    let s = setup(cx, "backup");
    let data = s._dir.0.clone();
    std::fs::write(data.join("app-data.db"), "live").unwrap();
    std::fs::write(data.join("settings.json"), "settings-v1").unwrap();
    let host = Rc::new(FakeBackupHost {
        restarted: std::cell::Cell::new(false),
    });
    let h = host.clone();
    let d = data.clone();
    cx.update(|cx| {
        cx.set_global(crate::data_backup::DataBackup {
            data_dir: d,
            host: h,
            notice: Some(("백업에서 파일 3개를 복구했습니다.".into(), false)),
        })
    });
    let (handle, view) = open(cx);
    click(cx, handle, &["group-data"]);
    assert!(visible(cx, handle, "restore-notice"));
    // 백업 만들기 (저장 창 대신 바로 경로를 준다)
    let out = s._dir.0.join("out").join("b");
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    view.update(cx, |v, cx| v.create_backup(&out, cx));
    let zip = out.with_extension("zip");
    assert!(zip.is_file());
    assert!(
        message(cx, &view)
            .unwrap()
            .0
            .starts_with("백업을 저장했습니다")
    );
    assert_eq!(
        tw_import::zip_read::read_entry(&zip, "app-data.db")
            .unwrap()
            .unwrap(),
        b"db-copy"
    );
    // 복구: 기존처럼 먼저 묻고(취소하면 아무것도 안 함), 확인하면 파일을 고른 뒤 준비하고 다시 시작한다.
    click(cx, handle, &["backup-restore"]);
    view.read_with(cx, |v, _| assert!(v.restore_asking));
    click(cx, handle, &["restore-cancel"]);
    view.read_with(cx, |v, _| assert!(!v.restore_asking));
    assert!(!host.restarted.get());
    view.update(cx, |v, cx| v.restore_from(&zip, cx));
    assert!(host.restarted.get());
    assert!(tw_import::data_backup::has_pending(&data));
    // 엉뚱한 파일은 바꾸지 않는다.
    tw_import::data_backup::cancel_pending(&data);
    let bogus = s._dir.0.join("bogus.zip");
    std::fs::write(&bogus, "not a zip").unwrap();
    host.restarted.set(false);
    view.update(cx, |v, cx| v.restore_from(&bogus, cx));
    assert!(!host.restarted.get());
    assert!(message(cx, &view).unwrap().1);

    // 채팅 로그 자동 삭제 일수 (기존처럼 일수를 직접 적는 칸, 0이면 지우지 않음)
    cx.update(|cx| DeviceSettings::set(cx, "chatLogAutoDeleteDays", Some(json!(45))).unwrap());
    click(cx, handle, &["group-logs", "inc-chatLogAutoDeleteDays"]);
    assert_eq!(device(cx)["chatLogAutoDeleteDays"], json!(46));
    // 기존 `input type=number`처럼 칸에서 ↑↓도 곧바로 바꾼다.
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        let arrow = window.find("inc-chatLogAutoDeleteDays").bounds();
        let at = gpui_kit::point(arrow.origin.x - px(30.), arrow.center().y);
        for event in [
            gpui_kit::PlatformInput::MouseDown(gpui_kit::MouseDownEvent {
                button: gpui_kit::MouseButton::Left,
                position: at,
                modifiers: gpui_kit::Modifiers::default(),
                click_count: 1,
                first_mouse: false,
            }),
            gpui_kit::PlatformInput::MouseUp(gpui_kit::MouseUpEvent {
                button: gpui_kit::MouseButton::Left,
                position: at,
                modifiers: gpui_kit::Modifiers::default(),
                click_count: 1,
            }),
        ] {
            window.dispatch_event(event, cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
    cx.simulate_keystrokes(handle.into(), "up up down");
    cx.run_until_parked();
    assert_eq!(device(cx)["chatLogAutoDeleteDays"], json!(47));
}

#[gpui_kit::test]
fn update_card_checks_and_installs(cx: &mut TestAppContext) {
    use crate::updater::tests as u;
    let _s = setup(cx, "update");
    let (_t, web, host) = u::setup(cx, "settings", false, Ok(u::FEED.into()), false);
    web.reply(u::FEED, 200, &u::releases("새 기능", None));
    let (handle, _view) = open(cx);
    click(cx, handle, &["group-about"]);
    assert!(visible(cx, handle, "update-check"));
    assert!(!visible(cx, handle, "update-badge"));
    click(cx, handle, &["update-check"]);
    cx.run_until_parked();
    assert!(visible(cx, handle, "update-badge"));
    assert!(visible(cx, handle, "update-notes"));
    click(cx, handle, &["update-download"]);
    cx.run_until_parked();
    // 받은 뒤 1.5초 있다가 설치한다 (기존과 같다).
    cx.executor()
        .advance_clock(std::time::Duration::from_millis(
            tw_core::update::INSTALL_DELAY_MS,
        ));
    cx.run_until_parked();
    assert_eq!(host.launched.borrow().len(), 1);
    // 자동 업데이트 설정 (기본 켬)
    assert!(visible(cx, handle, "toggle-autoUpdateEnabled"));
}

#[gpui_kit::test]
fn analytics_toggle_in_about(cx: &mut TestAppContext) {
    let _s = setup(cx, "analytics");
    let (handle, _view) = open(cx);
    click(cx, handle, &["group-about", "toggle-analyticsEnabled"]);
    assert_eq!(device(cx)["analyticsEnabled"], json!(false));
}

#[gpui_kit::test]
fn logo_seven_clicks_rain_jelly(cx: &mut TestAppContext) {
    let _s = setup(cx, "logo");
    let (handle, _view) = open(cx);
    click(cx, handle, &["group-about"]);
    click(cx, handle, &["app-logo"; 6]);
    assert!(!cx.update(|cx| crate::effect_stage::wanted(cx)));
    click(cx, handle, &["app-logo"]);
    let kind = cx.update(|cx| {
        crate::effect_stage::stage(cx)
            .read(cx)
            .scene
            .as_ref()
            .map(|(s, _)| s.kind)
    });
    assert_eq!(kind, Some(tw_core::effects::EffectKind::JellyRain));
}

fn with_profile(s: &Setup, values: Value) {
    *s.fake.profile.borrow_mut() = Some(ProfileSettings {
        id: "p1".into(),
        name: "주캐".into(),
        values: values.as_object().unwrap().clone(),
    });
}

/// 키워드 칸은 별도 화면이라 누르는 자리만 `click`과 같다.
#[gpui_kit::test]
fn loot_keywords_move_between_lists(cx: &mut TestAppContext) {
    let s = setup(cx, "loot");
    let (handle, view) = open(cx);
    click(cx, handle, &["group-alerts", "page-loot"]);
    // 프로필을 고르기 전에는 바꿀 수 없다.
    assert!(!visible(cx, handle, "loot-restore"));

    with_profile(&s, json!({"lootKeywords": ["직접 적은 것", "하급 마정석"]}));
    view.update(cx, |v, cx| v.reload_profile(cx));
    let editor = view.read_with(cx, |v, _| v.loot.clone());
    let registered = |cx: &mut TestAppContext| editor.read_with(cx, |e, _| e.registered());
    let press = |cx: &mut TestAppContext, id: (&'static str, usize)| {
        cx.update_window(handle.into(), |_, window, cx| {
            let scroll = view.read(cx).scroll.clone();
            reveal_with(&scroll, window, id, cx);
            window.click(id, cx);
        })
        .unwrap();
    };
    press(cx, ("loot-remove", 0)); // 아이템 표의 첫 등록 아이템
    assert_eq!(registered(cx), ["직접 적은 것"]);
    press(cx, ("loot-add", 1)); // 중급 마정석
    assert_eq!(registered(cx), ["직접 적은 것", "중급 마정석"]);
    assert_eq!(
        s.fake.saved.borrow().last().unwrap(),
        &(
            "p1".to_string(),
            "lootKeywords".to_string(),
            Some(json!(["직접 적은 것", "중급 마정석"]))
        )
    );

    // 검색은 미등록 목록만 거른다.
    cx.update_window(handle.into(), |_, window, cx| {
        editor.update(cx, |e, cx| {
            e.search
                .update(cx, |s, cx| s.set_value("최상급 마정석", window, cx))
        });
        window.render_frame(cx);
        assert!(window.try_find(("loot-add", 0usize)).is_some());
        assert!(window.try_find(("loot-add", 1usize)).is_none());
        assert!(window.try_find(("loot-remove", 1usize)).is_some());
    })
    .unwrap();

    // 통째로 바꾸는 단추는 먼저 묻는다.
    click(cx, handle, &["loot-clear", "loot-confirm-no"]);
    assert_eq!(registered(cx).len(), 2);
    click(cx, handle, &["loot-clear", "loot-confirm-yes"]);
    assert!(registered(cx).is_empty());
    click(cx, handle, &["loot-restore", "loot-confirm-yes"]);
    assert_eq!(registered(cx), crate::loot_items::default_names());
    click(cx, handle, &["loot-add-all", "loot-confirm-yes"]);
    assert_eq!(registered(cx).len(), crate::loot_items::all().len());
}

#[gpui_kit::test]
fn shout_keywords_add_remove_and_guard_exit(cx: &mut TestAppContext) {
    use crate::exit_guard::DraftHolder;
    use tw_core::exit_guard::DraftState;
    let s = setup(cx, "shout");
    with_profile(&s, json!({"shoutKeywords": ["급처"]}));
    let (handle, view) = open(cx);
    click(cx, handle, &["group-logs"]);
    let editor = view.read_with(cx, |v, _| v.shout.clone());
    let type_in = |cx: &mut TestAppContext, text: &'static str| {
        cx.update_window(handle.into(), |_, window, cx| {
            editor.update(cx, |e, cx| {
                e.input.update(cx, |s, cx| s.set_value(text, window, cx))
            })
        })
        .unwrap();
    };
    let list = |cx: &mut TestAppContext| editor.read_with(cx, |e, _| e.keywords());
    type_in(cx, " 훈장 ");
    cx.update(|cx| {
        assert_eq!(view.read(cx).draft_state(cx), DraftState::Dirty);
    });
    click(cx, handle, &["shout-keyword-add"]);
    assert_eq!(list(cx), ["급처", "훈장"]);
    cx.update(|cx| {
        assert_eq!(view.read(cx).draft_state(cx), DraftState::Clean);
    });
    // 이미 있는 것은 다시 넣지 않는다.
    type_in(cx, "급처");
    let saves = s.fake.saved.borrow().len();
    click(cx, handle, &["shout-keyword-add"]);
    assert_eq!(s.fake.saved.borrow().len(), saves);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(("shout-keyword-remove", 0usize), cx);
    })
    .unwrap();
    assert_eq!(list(cx), ["훈장"]);
}

/// 득템 설정으로 바로 가면 채팅 로그 탭의 그 카드가 보인다 (일지의 "득템 설정"도 같은 길이다).
#[gpui_kit::test]
fn jumps_to_cards_outside_the_table(cx: &mut TestAppContext) {
    use super::{Jump, LOOT_SECTION, SHARE_SECTION};
    let s = setup(cx, "jump-cards");
    with_profile(&s, json!({}));
    let (handle, view) = open(cx);
    for (page, section, id) in [
        ("loot", LOOT_SECTION, "loot-restore"),
        ("share", SHARE_SECTION, "share-export"),
    ] {
        view.update(cx, |v, cx| v.jump(Jump::Section(section), cx));
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            assert!(window.try_find(id).is_some_and(|e| e.visible()), "{id}");
        })
        .unwrap();
        view.read_with(cx, |v, _| {
            assert_eq!((v.place.1.id, v.flash_section), (page, Some(section)));
        });
    }
    for (query, title) in [("득템", LOOT_SECTION), ("공유", SHARE_SECTION)] {
        assert_eq!(super::search::search(query)[0].title, title);
    }
}

#[gpui_kit::test]
fn shares_settings_by_file(cx: &mut TestAppContext) {
    use crate::features::{chat_overlay, xp_widget};
    use tw_core::{GameCorner, RelativePosition};
    let s = setup(cx, "share");
    with_profile(
        &s,
        json!({"essenceAlertEnabled": true, "wordAlarmEnabled": true, "pinnedNoteText": "비밀 메모"}),
    );
    cx.update(|cx| {
        DeviceSettings::set(cx, "chatOverlayFontSize", Some(json!(18))).unwrap();
        AppSettings::update(cx, |s| {
            s.positions.insert(
                chat_overlay::MAIN_ID.0.into(),
                RelativePosition::new(GameCorner::TopRight, -500, 60),
            );
        });
    });
    let (handle, view) = open(cx);
    click(cx, handle, &["group-data", "share-export"]);
    let file = s._dir.0.join("보낼 설정");
    cx.simulate_new_path_selection(|_| Some(file.clone()));
    cx.run_until_parked();
    let saved = s._dir.0.join("보낼 설정.json");
    let text = std::fs::read_to_string(&saved).unwrap();
    assert!(!text.contains("비밀 메모"));
    let sent: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(sent["format"], "tw-overlay-settings");
    assert_eq!(sent["settings"]["chatOverlayFontSize"], 18);
    assert_eq!(
        sent["settings"]["xpWidgetPos"],
        json!({"left": 200, "bottom": 0})
    );
    assert_eq!(
        sent["settings"]["positions"]["chatOverlay"],
        json!({"offsetX": -500, "offsetY": 60})
    );

    let editor = view.read_with(cx, |v, _| v.share.clone());
    let status = |cx: &mut TestAppContext| {
        editor.read_with(cx, |e, _| e.status.clone().unwrap().0.to_string())
    };
    // 같은 값이면 바꿀 것이 없다.
    editor.update(cx, |e, cx| {
        e.open_file(&saved, cx);
        e.compare(cx);
    });
    assert_eq!(status(cx), "선택한 설정이 현재와 같습니다.");

    // 기존 앱이 만든 파일
    let old = s._dir.0.join("old.json");
    std::fs::write(
        &old,
        json!({
            "format": "tw-overlay-settings", "version": 1, "groups": ["layout", "alerts"],
            "settings": {
                "positions": {"chatOverlay": {"offsetX": -300, "offsetY": 10}},
                "windowedFullscreenPositions": {
                    "chatOverlay": {"offsetX": 0, "offsetY": 0},
                    "diary": {"offsetX": -700, "offsetY": 30},
                },
                "fixedWindowPositions": {"chatOverlay": {"x": 11, "y": 22}},
                "xpWidgetPos": {"left": 40, "bottom": 25},
                "forgeQuestHudPos": {"left": 1, "bottom": 1},
                "essenceAlertEnabled": false,
                "essenceAlertVolume": 15,
            },
        })
        .to_string(),
    )
    .unwrap();
    editor.update(cx, |e, cx| {
        e.open_file(&old, cx);
        assert!(!e.apply(cx)); // 비교하기 전에는 적용하지 않는다
        e.compare(cx);
        let keys: Vec<_> = e.reviewed().unwrap().iter().map(|c| c.key).collect();
        assert_eq!(
            keys,
            [
                "positions",
                "windowedFullscreenPositions",
                "fixedWindowPositions",
                "xpWidgetPos",
                "forgeQuestHudPos",
                "essenceAlertEnabled",
                "essenceAlertVolume"
            ]
        );
    });
    // 비교한 뒤 값이 바뀌면 다시 비교해야 한다.
    cx.update(|cx| DeviceSettings::set(cx, "essenceAlertVolume", Some(json!(77))).unwrap());
    editor.update(cx, |e, cx| assert!(!e.apply(cx)));
    assert!(status(cx).starts_with("비교 이후 설정이 바뀌었습니다"));
    // 알림 묶음을 빼고 배치만 적용한다.
    click(
        cx,
        handle,
        &["share-import-alerts", "share-compare", "share-apply"],
    );
    assert!(status(cx).starts_with("설정을 적용했습니다"));
    assert!(s.fake.saved.borrow().is_empty());
    cx.update(|cx| {
        let p = &AppSettings::get(cx).positions;
        assert_eq!(
            p[chat_overlay::MAIN_ID.0],
            RelativePosition::new(GameCorner::TopRight, -300, 10)
        );
        // 전체화면 위치는 전체화면 목록에 따로 둔다 (기존 `windowedFullscreenPositions`).
        assert!(!p.contains_key("diary"));
        assert_eq!(
            AppSettings::get(cx).fullscreen_positions["diary"],
            RelativePosition::new(GameCorner::TopRight, -700, 30)
        );
        let xp = p[xp_widget::ID.0];
        assert_eq!(xp.offset_x, 40);
        assert_eq!(xp.offset_y, xp_widget::DEFAULT_POSITION.offset_y - 25);
        assert_eq!(
            crate::overlay::fixed_position(cx, chat_overlay::MAIN_ID.0),
            Some((11, 22))
        );
    });

    // 프로필 설정은 지금 프로필에 저장하고, 프로필이 바뀌면 비교를 버린다.
    editor.update(cx, |e, cx| {
        e.open_file(&old, cx);
        e.compare(cx);
    });
    s.fake.profile.borrow_mut().as_mut().unwrap().id = "p2".into();
    view.update(cx, |v, cx| v.reload_profile(cx));
    assert!(status(cx).starts_with("프로필이 바뀌었습니다"));
    editor.update(cx, |e, cx| {
        assert!(!e.apply(cx));
        e.compare(cx);
        assert!(e.apply(cx));
    });
    assert_eq!(
        s.fake.saved.borrow().last().unwrap(),
        &(
            "p2".to_string(),
            "essenceAlertEnabled".to_string(),
            Some(json!(false))
        )
    );

    // 잘못된 파일은 거절하고 취소는 아무것도 바꾸지 않는다.
    std::fs::write(&old, "{}").unwrap();
    editor.update(cx, |e, cx| {
        e.open_file(&old, cx);
    });
    assert_eq!(status(cx), "지원하는 설정 공유 파일이 아닙니다.");
}

/// 기존 "발판 안내 저장"(`data-save-companion`): 눌러 저장하면 옆에 결과, 값을 바꾸면 지운다.
#[gpui_kit::test]
fn supply_pad_save_button(cx: &mut TestAppContext) {
    let s = setup(cx, "supply");
    *s.fake.profile.borrow_mut() = Some(ProfileSettings {
        id: "p1".into(),
        name: "사냥용".into(),
        values: Map::new(),
    });
    let (handle, view) = open(cx);
    view.update(cx, |v, cx| {
        v.select_page(pages::find("game-alarms").unwrap(), cx)
    });
    assert!(!visible(cx, handle, "supply-status"));
    click(cx, handle, &["supply-save"]);
    assert!(visible(cx, handle, "supply-status"));
    view.read_with(cx, |v, _| {
        assert_eq!(v.supply_saved, Some(true), "{:?}", v.message)
    });
    assert_eq!(
        s.fake.saved.borrow().last(),
        Some(&(
            "p1".into(),
            "supplyHelperEnabled".into(),
            Some(Value::Bool(true))
        ))
    );
    view.update(cx, |v, cx| v.toggle("supplyHelperEnabled", cx));
    assert!(!visible(cx, handle, "supply-status"));
}

mod hud_cards {
    use std::time::Duration;

    use gpui_kit::{AnyWindowHandle, ElementId, point};
    use tw_core::notification_layout::{Align, Group, Positions, Spot};
    use tw_core::{GameCorner, GameEvent, GameWindow, GameWindowId, Rect, RelativePosition};

    use super::*;
    use crate::features::{notification_edit, sync_overlays, today_summary};
    use crate::game_model::GameModel;
    use crate::notification_edit::{self as edit, EditBoard, NOT_RUNNING, Status};
    use crate::recording::RecordingModel;
    use crate::today_board::TodayMode;

    /// 게임 창을 켜거나 끈다.
    fn game(cx: &mut TestAppContext, on: bool) {
        cx.update(|cx| {
            GameModel::global(cx).update(cx, |m, cx| {
                let window = GameWindow {
                    id: GameWindowId(1),
                    pid: 1,
                    bounds: Rect::new(0, 0, 1280, 720),
                    minimized: false,
                };
                m.game = on.then_some(window);
                cx.emit(if on {
                    GameEvent::Found(window)
                } else {
                    GameEvent::Lost
                });
            })
        });
        cx.run_until_parked();
    }

    fn sync(cx: &mut TestAppContext) {
        cx.update(sync_overlays);
        cx.run_until_parked();
    }

    fn editing(cx: &mut TestAppContext) -> bool {
        sync(cx);
        let wanted = cx.update(|cx| edit::wanted(cx));
        let open = cx.update(|cx| cx.global::<WindowRegistry>().is_open(notification_edit::ID));
        assert_eq!(wanted, open);
        open
    }

    fn editor(cx: &mut TestAppContext) -> AnyWindowHandle {
        assert!(editing(cx));
        let windows = cx.update(|cx| cx.windows());
        windows
            .into_iter()
            .find(|h| {
                cx.update_window(*h, |_, window, cx| {
                    window.render_frame(cx);
                    window.try_find("notif-edit-toolbar").is_some()
                })
                .unwrap_or(false)
            })
            .expect("편집 창")
    }

    fn press(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) {
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn saved(cx: &mut TestAppContext) -> Positions {
        cx.update(|cx| edit::positions(cx))
    }

    fn status(cx: &mut TestAppContext) -> Status {
        cx.update(|cx| EditBoard::global(cx).read(cx).status)
    }

    /// 카드 `index`를 (dx, dy)만큼 끈다.
    fn drag(cx: &mut TestAppContext, h: AnyWindowHandle, index: usize, dx: f32, dy: f32) {
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            let card = window.find(("notif-edit-card", index)).bounds();
            let from = card.origin + point(px(20.), px(50.));
            window.drag(from, from + point(px(dx), px(dy)), cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    #[gpui_kit::test]
    fn notification_positions_are_dragged_and_saved(cx: &mut TestAppContext) {
        let _s = setup(cx, "notif");
        cx.update(GameModel::init);
        let (handle, view) = open(cx);
        view.update(cx, |v, cx| {
            v.select_page(
                crate::features::settings::pages::find("hud-position").unwrap(),
                cx,
            )
        });
        // 게임이 없으면 까닭을 보이고 시작하지 않는다.
        click(cx, handle, &["notif-start"]);
        assert!(!editing(cx));
        assert!(visible(cx, handle, "notif-error"));
        cx.update(|cx| {
            let b = EditBoard::global(cx);
            assert_eq!(b.read(cx).error.as_deref(), Some(NOT_RUNNING));
        });

        game(cx, true);
        click(cx, handle, &["notif-start"]);
        assert!(!visible(cx, handle, "notif-start"));
        let h = editor(cx);
        press(cx, h, "notif-edit-snap");
        // 버프 카드를 끌면 자리가 바뀌지만 저장하기 전에는 실제 알림은 그대로다.
        let default =
            tw_core::notification_layout::edit_card(Group::Buff, Spot::Default, (960., 720.));
        drag(cx, h, 1, -60., 100.);
        let moved = Spot::Point {
            left: f64::from(default.0 - 60),
            top: f64::from(default.1 + 100),
        };
        cx.update(|cx| {
            let b = EditBoard::global(cx);
            let e = b.read(cx).edit.as_ref().unwrap();
            assert_eq!(e.positions.get(Group::Buff), moved);
            assert_eq!(
                e.selection.as_ref(),
                "🔔 버프 만료 알림 위치를 이동했습니다"
            );
            assert!(e.dragging.is_none());
        });
        assert_eq!(saved(cx), Positions::default());
        // 기존: 위치를 옮기는 중에는 다른 프로필로 전환하지 않는다.
        cx.update(|cx| {
            crate::recording::RecordingModel::global(cx).update(cx, |m, _| {
                m.active = Some("p1".into());
            });
            use tw_core::profile_switch::Change;
            assert!(crate::profile_switch::needs_asking(
                &Change::To("p2".into()),
                cx
            ));
            assert!(!crate::profile_switch::needs_asking(
                &Change::To("p1".into()),
                cx
            ));
        });
        // 취소하면 버린다.
        press(cx, h, "notif-edit-cancel");
        assert!(!editing(cx));
        cx.update(|cx| {
            use tw_core::profile_switch::Change;
            assert!(!crate::profile_switch::needs_asking(
                &Change::To("p2".into()),
                cx
            ));
        });
        assert_eq!(saved(cx), Positions::default());

        // 다시 시작해 옮기고 설정 창에서 저장한다.
        click(cx, handle, &["notif-start"]);
        let h = editor(cx);
        press(cx, h, "notif-edit-snap");
        drag(cx, h, 1, -60., 100.);
        drag(cx, h, 3, -5_000., -5_000.);
        click(cx, handle, &["notif-save"]);
        assert!(!editing(cx));
        assert_eq!(status(cx), Status::Saved);
        cx.executor().advance_clock(Duration::from_secs(4));
        cx.run_until_parked();
        assert_eq!(status(cx), Status::Idle);
        let p = saved(cx);
        assert_eq!(p.get(Group::Buff), moved);
        assert_eq!(
            p.get(Group::Toast),
            Spot::Point {
                left: 12.,
                top: 12.
            }
        );
        assert_eq!(p.get(Group::Center), Spot::Default);
        cx.update(|cx| {
            assert_eq!(
                edit::aligned(Group::Toast, cx),
                Some((Align::Start, Align::Center))
            );
            assert_eq!(edit::aligned(Group::Center, cx), None);
        });

        // 카드 하나만, 또는 모두 기본 위치로
        click(cx, handle, &["notif-start"]);
        let h = editor(cx);
        press(cx, h, ("notif-edit-card-reset", 1usize));
        press(cx, h, "notif-edit-save");
        let p = saved(cx);
        assert_eq!(p.get(Group::Buff), Spot::Default);
        assert_ne!(p.get(Group::Toast), Spot::Default);
        click(cx, handle, &["notif-reset"]);
        assert_eq!(saved(cx), Positions::default());
        assert_eq!(status(cx), Status::Reset);
    }

    #[gpui_kit::test]
    fn edit_ends_with_escape_game_and_settings_window(cx: &mut TestAppContext) {
        let _s = setup(cx, "notif-end");
        cx.update(GameModel::init);
        let (handle, view) = open(cx);
        game(cx, true);
        let start = |cx: &mut TestAppContext| {
            cx.update(|cx| EditBoard::global(cx).update(cx, |b, cx| b.start(cx)));
            assert!(editing(cx));
        };
        start(cx);
        let h = editor(cx);
        cx.update_window(h, |_, window, cx| window.press("escape", cx))
            .unwrap();
        assert!(!editing(cx));
        start(cx);
        game(cx, false);
        assert!(!editing(cx));
        game(cx, true);
        start(cx);
        drop(view);
        handle
            .update(cx, |_, window, _| window.remove_window())
            .unwrap();
        cx.run_until_parked();
        assert!(!editing(cx));
    }

    #[gpui_kit::test]
    fn today_summary_card(cx: &mut TestAppContext) {
        let _s = setup(cx, "today");
        cx.update(|cx| {
            GameModel::init(cx);
            recording::watch_today_mode(cx);
        });
        let mode = |cx: &mut TestAppContext| {
            cx.update(|cx| RecordingModel::global(cx).read(cx).today.mode)
        };
        let at = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                AppSettings::get(cx)
                    .positions
                    .get(today_summary::ID.0)
                    .copied()
            })
        };
        let (handle, view) = open(cx);
        view.update(cx, |v, cx| {
            v.select_page(
                crate::features::settings::pages::find("hud-position").unwrap(),
                cx,
            )
        });
        assert_eq!(mode(cx), TodayMode::Collapsed);
        click(cx, handle, &["today-collapsed"]);
        assert_eq!(mode(cx), TodayMode::Expanded);
        click(cx, handle, &["today-show"]);
        assert_eq!(mode(cx), TodayMode::Hidden);
        // 단축키도 같은 설정을 바꾼다: 숨김 → 접힘 → 펼침
        cx.update(recording::cycle_today_summary);
        assert_eq!(mode(cx), TodayMode::Collapsed);
        cx.update(recording::cycle_today_summary);
        let d = device(cx);
        assert_eq!(d["showTodaySummaryHud"], json!(true));
        assert_eq!(d["todaySummaryCollapsed"], json!(false));

        click(
            cx,
            handle,
            &[
                "inc-today-opacity",
                "dec-today-opacity",
                "dec-today-opacity",
            ],
        );
        assert_eq!(device(cx)["todaySummaryOpacity"], json!(0.9));

        let today = view.read_with(cx, |v, _| v.today.clone());
        let left = today.read_with(cx, |t, _| t.inputs[0].clone());
        let type_in = |cx: &mut TestAppContext, text: &str| {
            let text = text.to_string();
            handle
                .update(cx, |_, window, cx| {
                    left.update(cx, |i, cx| {
                        i.set_value(text, window, cx);
                        cx.emit(gpui_kit::component::input::InputEvent::Change);
                    })
                })
                .unwrap();
            cx.run_until_parked();
        };
        type_in(cx, "150");
        let place = |x| Some(RelativePosition::new(GameCorner::TopLeft, x, 200));
        assert_eq!(at(cx), place(150));
        type_in(cx, "9999");
        assert_eq!(at(cx), place(2_000));
        type_in(cx, "글자");
        assert_eq!(at(cx), place(2_000));
        // HUD를 끌어 옮기면 칸도 바뀐다.
        cx.update(|cx| {
            AppSettings::update(cx, |s| {
                s.positions
                    .insert(today_summary::ID.0.into(), place(77).unwrap());
            })
        });
        cx.run_until_parked();
        left.read_with(cx, |i, _| assert_eq!(i.value().as_ref(), "77"));
        click(cx, handle, &["today-position-reset"]);
        assert_eq!(at(cx), None);
    }

    /// HUD 위치 편집: 평소 HUD는 늘 통과하고, 설정에서 시작해야 옮긴다. 취소하면 되돌리고 저장하면 남긴다.
    #[gpui_kit::test]
    fn hud_positions_are_edited_from_settings(cx: &mut TestAppContext) {
        use crate::features::{buff_hud, hud_edit as bar, xp_widget};
        use crate::hud_edit::{self as hud, HudBoard};
        use crate::overlay;
        use tw_core::game_mode::WindowMode;

        let s = setup(cx, "hud-edit");
        cx.update(GameModel::init);
        let (handle, view) = open(cx);
        view.update(cx, |v, cx| {
            v.select_page(
                crate::features::settings::pages::find("hud-position").unwrap(),
                cx,
            )
        });
        let at = |x| RelativePosition::new(GameCorner::BottomLeft, x, 0);
        let xp = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                crate::app_settings::AppSettings::try_get(cx)
                    .unwrap()
                    .positions
                    .get(xp_widget::ID.0)
                    .copied()
            })
        };
        let set_xp = |cx: &mut TestAppContext, p: RelativePosition| {
            cx.update(|cx| {
                crate::app_settings::AppSettings::update(cx, |st| {
                    st.positions.insert(xp_widget::ID.0.into(), p);
                    st.positions.insert("status-hud".into(), p);
                })
            })
        };
        let open_now = |cx: &mut TestAppContext, id| {
            sync(cx);
            cx.update(|cx| cx.global::<WindowRegistry>().is_open(id))
        };
        set_xp(cx, at(5));
        // 게임이 없으면 까닭을 보이고 시작하지 않는다.
        click(cx, handle, &["hud-start"]);
        assert!(!cx.update(|cx| hud::editing(cx)));
        assert!(visible(cx, handle, "hud-error"));
        cx.update(|cx| {
            let b = HudBoard::global(cx);
            assert_eq!(b.read(cx).error.as_deref(), Some(hud::NOT_RUNNING));
        });
        // 알림 위치 편집 중에는 HUD 시작 단추가 꺼져 있다 (기존 `updatePositionEditControls`).
        game(cx, true);
        click(cx, handle, &["notif-start"]);
        assert!(editing(cx));
        click(cx, handle, &["hud-start"]);
        assert!(!cx.update(|cx| hud::editing(cx)));
        click(cx, handle, &["notif-cancel"]);
        assert!(!editing(cx));
        // 시작하면 HUD를 모두 열고 도구 줄과 어둡게 덮기를 띄운다.
        click(cx, handle, &["hud-start"]);
        assert!(cx.update(|cx| hud::editing(cx)));
        assert!(!editing(cx));
        assert!(open_now(cx, buff_hud::ID));
        assert!(open_now(cx, bar::BAR_ID));
        assert!(open_now(cx, bar::SHADE_ID));
        assert!(visible(cx, handle, "hud-save"));
        // 끄는 동안 맞춘 기준선을 보이고, 놓으면 지운다 (기존 `.hud-snap-guide`).
        let guides = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                HudBoard::global(cx)
                    .read(cx)
                    .edit
                    .as_ref()
                    .and_then(|e| e.guides)
            })
        };
        cx.update(|cx| {
            HudBoard::global(cx).update(cx, |b, cx| {
                b.grab(xp_widget::ID, cx);
                b.set_guides(Some((Some(0), None)), cx);
            })
        });
        assert_eq!(guides(cx), Some((Some(0), None)));
        cx.update(|cx| HudBoard::global(cx).update(cx, |b, cx| b.release(cx)));
        assert_eq!(guides(cx), None);
        // 끈 자리는 저장할 때까지 초안이다. 취소하면 저장된 자리로 돌아간다.
        let drag = |cx: &mut TestAppContext, p| {
            cx.update(|cx| {
                assert!(hud::set_draft_position(
                    cx,
                    xp_widget::ID.0,
                    WindowMode::Windowed,
                    p
                ))
            });
        };
        let shown =
            |cx: &mut TestAppContext| cx.update(|cx| overlay::saved_position(cx, xp_widget::ID.0));
        drag(cx, at(40));
        assert_eq!((xp(cx), shown(cx)), (Some(at(5)), Some(at(40))));
        click(cx, handle, &["hud-cancel"]);
        assert!(!cx.update(|cx| hud::editing(cx)));
        assert_eq!((xp(cx), shown(cx)), (Some(at(5)), Some(at(5))));
        assert!(!open_now(cx, bar::BAR_ID));
        assert!(!open_now(cx, buff_hud::ID), "버프가 없으면 다시 닫는다");
        // 편집 중 다른 곳에서 저장한 자리가 바뀌어도 초안은 그대로이고, 취소하면 바뀐 자리를 쓴다.
        click(cx, handle, &["hud-start"]);
        drag(cx, at(40));
        set_xp(cx, at(22));
        assert_eq!(shown(cx), Some(at(40)));
        click(cx, handle, &["hud-cancel"]);
        assert_eq!((xp(cx), shown(cx)), (Some(at(22)), Some(at(22))));
        // 저장하지 못하면 초안과 편집을 유지하고, 그 뒤 취소하면 저장된 자리로 돌아간다.
        click(cx, handle, &["hud-start"]);
        drag(cx, at(40));
        s.hotkeys.1.set(true);
        click(cx, handle, &["hud-save"]);
        assert!(cx.update(|cx| hud::editing(cx)));
        assert!(visible(cx, handle, "hud-error"));
        assert_eq!((xp(cx), shown(cx)), (Some(at(22)), Some(at(40))));
        s.hotkeys.1.set(false);
        click(cx, handle, &["hud-cancel"]);
        assert_eq!(xp(cx), Some(at(22)));
        // 저장하면 초안을 남긴다 (편집 중 바뀐 자리보다 우선).
        click(cx, handle, &["hud-start"]);
        drag(cx, at(60));
        set_xp(cx, at(30));
        click(cx, handle, &["hud-save"]);
        assert_eq!(xp(cx), Some(at(60)));
        cx.update(|cx| assert_eq!(HudBoard::global(cx).read(cx).status, hud::Status::Saved));
        // 기본 위치로 초기화는 HUD 자리만 지운다.
        click(cx, handle, &["hud-reset"]);
        assert_eq!(xp(cx), None);
        // 기존 배지 "기본 위치로 초기화됨" (3초 뒤 대기 중)
        cx.update(|cx| assert_eq!(HudBoard::global(cx).read(cx).status, hud::Status::Reset));
        assert!(
            s.hotkeys
                .0
                .borrow()
                .as_ref()
                .unwrap()
                .positions
                .contains_key("status-hud")
        );
        // 게임 창을 잃으면 편집을 취소한다.
        click(cx, handle, &["hud-start"]);
        game(cx, false);
        assert!(!cx.update(|cx| hud::editing(cx)));
    }
}

#[gpui_kit::test]
fn fast_ping_is_changed_only_by_the_button(cx: &mut TestAppContext) {
    use std::sync::{Arc, Mutex};

    use crate::fast_ping::{FastPingHandle, Status, fake::FakePing};

    let _s = setup(cx, "fast-ping");
    let ping = Arc::new(FakePing {
        status: Mutex::new(Status {
            enabled: false,
            admin: false,
        }),
        fail: Mutex::default(),
        sets: Mutex::default(),
    });
    cx.update(|cx| cx.set_global(FastPingHandle(ping.clone())));
    let (handle, view) = open(cx);
    let click = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
    };
    let shown = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
        .unwrap()
    };
    click(cx, "group-optimize");
    let card = view.read_with(cx, |v, _| v.fast_ping.clone());
    assert!(ping.sets.lock().unwrap().is_empty());
    card.read_with(cx, |c, _| {
        assert!(matches!(&c.status, Some(Ok(s)) if !s.enabled))
    });
    assert!(shown(cx, "fast-ping-admin"));
    // 권한을 거절하면 그대로 두고 까닭을 보인다
    *ping.fail.lock().unwrap() = Some(tw_core::fast_ping::NEED_ADMIN.into());
    click(cx, "fast-ping-action");
    card.read_with(cx, |c, _| {
        assert_eq!(
            c.message,
            Some((tw_core::fast_ping::NEED_ADMIN.into(), true))
        );
        assert!(!c.working);
    });
    *ping.fail.lock().unwrap() = None;
    click(cx, "fast-ping-action");
    click(cx, "fast-ping-action");
    assert_eq!(*ping.sets.lock().unwrap(), [true, true, false]);
    card.read_with(cx, |c, _| {
        assert_eq!(
            c.message,
            Some((tw_core::fast_ping::done_message(false).into(), false))
        )
    });
    // 관리자 권한이면 권한 안내를 보이지 않는다
    ping.status.lock().unwrap().admin = true;
    click(cx, "group-about");
    click(cx, "group-optimize");
    assert!(!shown(cx, "fast-ping-admin"));
}

/// 사이드바 메뉴를 숨기고 되살린다.
#[gpui_kit::test]
fn menus_hide_from_the_launcher(cx: &mut TestAppContext) {
    let _s = setup(cx, "menus");
    let (handle, _) = open(cx);
    click(cx, handle, &["group-launcher", "page-launcher-menus"]);
    click(cx, handle, &["menu-visible-trade-btn"]);
    assert_eq!(device(cx)["hiddenMenuIds"], json!(["trade-btn"]));
    click(cx, handle, &["menu-visible-trade-btn"]);
    assert_eq!(device(cx)["hiddenMenuIds"], json!([]));
}

/// 슬롯을 더하면 새 칸이 보이게 맨 아래로 내린다 (기존 `addNewSlot`).
#[gpui_kit::test]
fn adding_a_slot_scrolls_to_it(cx: &mut TestAppContext) {
    let _s = setup(cx, "slot-scroll");
    let (handle, view) = open(cx);
    click(cx, handle, &["group-windows", "page-slots"]);
    for _ in 0..12 {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click("slot-add", cx);
            window.render_frame(cx);
        })
        .unwrap();
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            // 다음 누르기를 위해 위로 돌려 둔다 (단추는 맨 위에 있다)
            let area = view.read(cx).scroll.bounds();
            let n = view.read(cx).slots.read(cx).len();
            let last = window.find(("slot-card", n - 1)).bounds();
            assert!(
                last.top() >= area.top() && last.bottom() <= area.bottom() + px(1.),
                "{area:?} {last:?}"
            );
            view.read(cx)
                .scroll
                .set_offset(gpui_kit::point(px(0.), px(0.)));
            window.render_frame(cx);
        })
        .unwrap();
    }
}

/// 퀵슬롯을 더하고 옮기고 지운 것은 "저장 및 적용"을 눌러야 저장한다.
#[gpui_kit::test]
fn quick_slots_are_edited_and_saved_together(cx: &mut TestAppContext) {
    use crate::exit_guard::DraftHolder;
    let _s = setup(cx, "slots");
    let (handle, view) = open(cx);
    let save = |cx: &mut TestAppContext| save_only(cx, handle);
    let slots = view.read_with(cx, |v, _| v.slots.clone());
    let press = |cx: &mut TestAppContext, id: (&'static str, usize)| {
        cx.update_window(handle.into(), |_, window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
            window.render_frame(cx);
        })
        .unwrap();
    };
    click(cx, handle, &["group-windows", "page-slots", "slot-add"]);
    cx.update_window(handle.into(), |_, window, cx| {
        let url = slots.read(cx).url_input(1);
        url.update(cx, |s, cx| s.set_value("example.com", window, cx));
        // 둘째 칸을 첫째 자리에 놓는다.
        window.render_frame(cx);
        let grab = |window: &gpui_kit::Window, i: usize| {
            let b = window.find(("slot-card", i)).bounds();
            gpui_kit::point(b.left() + px(6.), b.top() + px(6.))
        };
        let (from, to) = (grab(window, 1), grab(window, 0));
        window.drag(from, to, cx);
        window.render_frame(cx);
    })
    .unwrap();
    press(cx, ("slot-mode-text", 0));
    press(cx, ("slot-external", 0));
    // 아이콘 고르기: 검색해서 하나 누른다.
    press(cx, ("slot-icon", 1));
    cx.update_window(handle.into(), |_, window, cx| {
        let query = slots.read(cx).icon_query.clone();
        query.update(cx, |s, cx| s.set_value("AlarmClock", window, cx));
        window.render_frame(cx);
        window.click("icon-alarm-clock", cx);
        window.render_frame(cx);
        assert!(window.try_find("icon-picker").is_none());
    })
    .unwrap();
    assert!(device(cx).get("quickSlots").is_none());
    view.read_with(cx, |v, cx| {
        assert_eq!(v.draft_state(cx), tw_core::exit_guard::DraftState::Dirty)
    });
    save(cx);
    let saved = device(cx)["quickSlots"].clone();
    assert_eq!(
        saved[0],
        json!({"label": "새 링크", "icon": "link", "url": "https://example.com",
            "external": true, "iconType": "text", "textChar": "새"})
    );
    assert_eq!(saved[1]["icon"], json!("alarm-clock"));
    view.read_with(cx, |v, cx| {
        assert_eq!(v.draft_state(cx), tw_core::exit_guard::DraftState::Clean);
        assert_eq!(v.message, Some(("퀵슬롯을 저장했습니다.".into(), false)));
    });
    // 지우기 단추는 카드에 마우스를 올려야 보인다.
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.hover(("slot-card", 0usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    press(cx, ("slot-remove", 0));
    save(cx);
    assert_eq!(device(cx)["quickSlots"].as_array().unwrap().len(), 1);
    save(cx);
    assert_eq!(
        message(cx, &view),
        Some(("설정을 모두 저장했습니다.".into(), false))
    );
}

/// 실제 기록 엔진에서 프로필을 바꾼 직후 설정 창을 열어도 알림이 끝없이 돌지 않는다.
/// (예전에는 프로필을 읽는 일이 다시 알림을 보내 창이 멈췄다.)
#[gpui_kit::test]
fn opening_right_after_a_profile_switch_settles(cx: &mut TestAppContext) {
    let dir = temp("engine");
    let data = dir.0.clone();
    std::fs::create_dir_all(data.join("chat")).unwrap();
    let notified = Rc::new(std::cell::Cell::new(0));
    let count = notified.clone();
    let id = cx.update(|cx| {
        gpui_kit::init(cx);
        AppSettings::init(Box::new(MemorySettings::default()), cx);
        DeviceSettings::init(&data, cx);
        let chat = json!(data.join("chat").to_string_lossy());
        DeviceSettings::set(cx, "chatLogPath", Some(chat)).unwrap();
        crate::game_model::GameModel::init(cx);
        recording::init(&data, cx);
        cx.set_global(FeatureRegistry::default());
        WindowRegistry::init(cx);
        let model = recording::RecordingModel::global(cx);
        cx.observe(&model, move |_, _| {
            count.set(count.get() + 1);
            assert!(count.get() < 50, "알림이 끝없이 돈다");
        })
        .detach();
        let id = model.read(cx).profiles[0].id.clone();
        let done = recording::with_engine(cx, |e| {
            e.rec.service.update(&id, Some("본캐"), Some(7)).unwrap();
            e.rec.select(&id)
        })
        .expect("기록 엔진")
        .unwrap();
        assert!(done.success, "{:?}", done.error);
        id
    });
    let (_, view) = open(cx);
    cx.update(|cx| recording::with_engine(cx, |_| ()));
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.current_profile().map(|p| p.id.clone()), Some(id.clone()))
    });
    // 과거 로그 복원 중에는 설정 화면의 프로필 설정 저장을 막고, 다른 창은 그대로 저장한다.
    let lease = cx.update(|cx| {
        recording::with_engine(cx, |e| {
            e.rec.service.begin_historical_restore(Some(&id)).unwrap()
        })
        .expect("기록 엔진")
    });
    let save = |cx: &mut TestAppContext, page: bool| {
        cx.update(|cx| {
            let source = if page {
                settings_source::page_source(cx)
            } else {
                settings_source::source(cx)
            };
            source
                .unwrap()
                .save(&id, "galleryNotify", Some(json!(true)), cx)
        })
    };
    assert_eq!(
        save(cx, true),
        Err(settings_source::RESTORE_BUSY.to_string())
    );
    assert_eq!(save(cx, false), Ok(()));
    drop(lease);
    assert!(notified.get() > 0);
}

/// "저장 및 적용" 단추는 다 저장하면 창을 닫고, 작성 중인 키워드가 있으면 막고 창을 둔다 (기존 `saveSettings`).
#[gpui_kit::test]
fn save_button_closes_and_guards_pending_entries(cx: &mut TestAppContext) {
    let _s = setup(cx, "save-close");
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            let input = v.shout.read(cx).input.clone();
            input.update(cx, |s, cx| s.set_value("보스", window, cx));
        });
    })
    .unwrap();
    click(cx, handle, &["settings-save"]);
    let (text, error) = message(cx, &view).unwrap();
    assert!(error);
    assert!(text.starts_with("작성 중인 키워드나 탭을"));
    assert!(cx.update(|cx| {
        cx.windows()
            .iter()
            .any(|w| w.window_id() == handle.window_id())
    }));
    // 입력을 지우면 저장하고 창을 닫는다.
    cx.update_window(handle.into(), |_, window, cx| {
        view.update(cx, |v, cx| {
            let input = v.shout.read(cx).input.clone();
            input.update(cx, |s, cx| s.set_value("", window, cx));
        });
    })
    .unwrap();
    click(cx, handle, &["settings-save"]);
    assert!(!cx.update(|cx| {
        cx.windows()
            .iter()
            .any(|w| w.window_id() == handle.window_id())
    }));
}

/// 채팅 로그 › 연결: "인식 시작"은 빈 칸이면 막고, 폴더를 적으면 저장한다. 상태 띠는 로그 파일 수와 최신 파일을 보인다.
#[gpui_kit::test]
fn chat_log_start_and_status(cx: &mut TestAppContext) {
    let s = setup(cx, "log-start");
    let (handle, view) = open(cx);
    click(cx, handle, &["group-logs"]);
    let set = |cx: &mut TestAppContext, text: String| {
        cx.update_window(handle.into(), |_, window, cx| {
            view.update(cx, |v, cx| {
                v.log_path.update(cx, |s, cx| s.set_value(text, window, cx))
            });
        })
        .unwrap();
    };
    set(cx, String::new());
    click(cx, handle, &["log-start"]);
    assert_eq!(
        message(cx, &view),
        Some(("챗로그 폴더를 먼저 선택해주세요.".into(), true))
    );

    let dir = s._dir.0.join("ChatLog");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("TWChatLog_2026_12_16.html"), "").unwrap();
    std::fs::write(dir.join("TWChatLog_2026_12_17.html"), "").unwrap();
    let text = dir.display().to_string();
    let status = super::log_status(&text, false);
    assert_eq!(status.tone, super::LogTone::Ok);
    assert_eq!(
        status.text,
        "로그 파일 확인 완료 — 테일즈위버 로그 파일 2개 발견 (최신: TWChatLog_2026_12_17.html)"
    );
    set(cx, text.clone());
    click(cx, handle, &["log-start"]);
    assert_eq!(
        message(cx, &view),
        Some(("챗로그 인식을 시작했습니다.".into(), false))
    );
    assert_eq!(device(cx)["chatLogPath"], json!(text));
    assert!(
        super::log_status(&text, true)
            .text
            .starts_with("정상 연동 완료")
    );
    assert_eq!(super::log_status("", true).tone, super::LogTone::Error);
    assert_eq!(
        super::log_status(&s._dir.0.join("없음").display().to_string(), true).tone,
        super::LogTone::Warn
    );
}

/// Store 시작 작업: Windows 상태가 고른 값과 다르면 그 줄 아래에 알리고, 켤 때 맞춘 것은 알리지 않는다 (기존 `setupAutoStart`).
struct StoreStateFake(&'static str);
impl crate::auto_start::AutoStart for StoreStateFake {
    fn set(&self, _: bool) -> Result<Option<String>, String> {
        Ok(Some(self.0.into()))
    }
}

#[gpui_kit::test]
fn store_auto_start_mismatch_is_shown(cx: &mut TestAppContext) {
    let s = setup(cx, "store-autostart");
    with_sound(cx, &s._dir.0);
    cx.update(|cx| {
        DeviceSettings::set(cx, "autoLaunch", Some(json!(true))).unwrap();
        crate::auto_start::init_with(std::sync::Arc::new(StoreStateFake("DisabledByUser")), cx);
    });
    let (handle, _) = open(cx);
    assert!(
        !visible(cx, handle, "auto-start-notice"),
        "켤 때는 알리지 않는다"
    );
    click(cx, handle, &["toggle-autoLaunch"]);
    // 끄기를 골랐고 Windows도 꺼져 있다: 알림 없음
    assert!(!visible(cx, handle, "auto-start-notice"));
    click(cx, handle, &["toggle-autoLaunch"]);
    assert!(visible(cx, handle, "auto-start-notice"));
    assert!(visible(cx, handle, "auto-start-settings"));
    click(cx, handle, &["auto-start-dismiss"]);
    assert!(!visible(cx, handle, "auto-start-notice"));
    assert_eq!(
        crate::auto_start::store_notice("EnabledByPolicy", false).map(|n| n.message),
        Some("Windows 정책에 의해 TWeak 자동 실행이 켜져 있습니다.")
    );
    assert_eq!(crate::auto_start::store_notice("Enabled", true), None);
}

/// 한 번도 정하지 않은 자동 실행: Store는 켤 때 끔으로 맞추고, 일반 설치본은 건드리지 않는다
/// (기존 `process.windowsStore || autoLaunch !== undefined`).
struct UnsetFake {
    store: bool,
    calls: std::sync::Mutex<Vec<bool>>,
}
impl crate::auto_start::AutoStart for UnsetFake {
    fn set(&self, enabled: bool) -> Result<Option<String>, String> {
        self.calls.lock().unwrap().push(enabled);
        Ok(None)
    }
    fn applies_unset(&self) -> bool {
        self.store
    }
}

#[gpui_kit::test]
fn unset_auto_start_is_turned_off_only_for_store(cx: &mut TestAppContext) {
    for store in [true, false] {
        let s = setup(
            cx,
            if store {
                "unset-autostart-store"
            } else {
                "unset-autostart-run"
            },
        );
        with_sound(cx, &s._dir.0);
        let port = std::sync::Arc::new(UnsetFake {
            store,
            calls: Default::default(),
        });
        cx.update(|cx| crate::auto_start::init_with(port.clone(), cx));
        let expected: Vec<bool> = if store { vec![false] } else { vec![] };
        assert_eq!(*port.calls.lock().unwrap(), expected);
        // 그 뒤 사용자가 켜면 켠다.
        cx.update(|cx| DeviceSettings::set(cx, "autoLaunch", Some(json!(true))).unwrap());
        cx.run_until_parked();
        assert_eq!(port.calls.lock().unwrap().last(), Some(&true));
    }
}

/// 도움말의 "오픈소스 라이선스"는 함께 배포한 고지 파일을 연다.
#[gpui_kit::test]
fn licenses_open_the_bundled_file(cx: &mut TestAppContext) {
    let _s = setup(cx, "licenses");
    let opened = std::rc::Rc::new(std::cell::RefCell::new(Vec::<String>::new()));
    let log = opened.clone();
    cx.update(|cx| {
        cx.set_global(crate::links::LinkOpenerHandle(std::rc::Rc::new(
            move |target: &str| {
                log.borrow_mut().push(target.into());
                Ok(())
            },
        )))
    });
    let (handle, _) = open(cx);
    click(cx, handle, &["about-licenses"]);
    let path = opened.borrow().first().cloned().expect("파일을 연다");
    let text = std::fs::read_to_string(path).unwrap();
    assert!(text.starts_with("TWeak 오픈소스 라이선스"));
    assert!(text.contains("gpui-kit") && text.contains("Permission is hereby granted"));
}
