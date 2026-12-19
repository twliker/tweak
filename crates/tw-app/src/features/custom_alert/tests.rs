//! 사용자 지정 알림 GPUI 테스트 (가짜 프로필 설정, 임시 기기 설정. 소리 출력은 설치하지 않는다).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, App, AppContext as _, ElementId, Entity, TestAppContext};
use serde_json::{Map, Value, json};
use tw_core::custom_alert::{Kind, SETTING_KEY};
use tw_core::launcher::MenuAction;

use super::{CustomAlertView, ID, alerts_from, parse_alert};
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::recording;
use crate::settings_source::{ProfileSettings, SettingsSource, SettingsSourceHandle};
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
    saved: RefCell<Vec<(String, Value)>>,
}

impl SettingsSource for Profiles {
    fn current(&self, _: &mut App) -> Result<Option<ProfileSettings>, String> {
        Ok(self.profile.borrow().clone())
    }
    fn save(&self, _: &str, key: &str, value: Option<Value>, _: &mut App) -> Result<(), String> {
        let v = value.unwrap_or(Value::Null);
        self.saved.borrow_mut().push((key.into(), v.clone()));
        if let Some(p) = self.profile.borrow_mut().as_mut() {
            p.values.insert(key.into(), v);
        }
        Ok(())
    }
}

struct Setup {
    profiles: Rc<Profiles>,
    _dir: Dir,
}

fn setup(cx: &mut TestAppContext, alerts: Option<Value>) -> Setup {
    let dir = std::env::temp_dir().join(format!(
        "tweak-custom-alert-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir); // 지난 실행이 남긴 폴더를 지운다 (같은 프로세스 번호 재사용 대비)
    std::fs::create_dir_all(&dir).unwrap();
    let profiles = Rc::new(Profiles::default());
    if let Some(alerts) = alerts {
        let mut values = Map::new();
        values.insert(SETTING_KEY.into(), alerts);
        *profiles.profile.borrow_mut() = Some(ProfileSettings {
            id: "p1".into(),
            name: "본캐".into(),
            values,
        });
    }
    let (p, data) = (profiles.clone(), dir.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        WindowRegistry::init(cx);
        DeviceSettings::init(&data, cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(SettingsSourceHandle(p));
    });
    Setup {
        profiles,
        _dir: Dir(dir),
    }
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<CustomAlertView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<CustomAlertView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("사용자 지정 알림 창")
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
        crate::widgets::testing::click(window, id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn press(cx: &mut TestAppContext, h: AnyWindowHandle, key: &str) {
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.press(key, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// 편집 칸 값을 바꾼다 (`time`·`minute`·`message`).
fn fill(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    view: &Entity<CustomAlertView>,
    which: &str,
    text: &str,
) {
    let text = text.to_string();
    cx.update_window(h, |_, window, cx| {
        if which == "time" {
            let state = view.read(cx).time.clone();
            crate::widgets::date_time::set_time_text(&state, &text, window, cx);
            window.render_frame(cx);
            return;
        }
        let input = match which {
            "minute" => view.read(cx).minute.clone(),
            _ => view.read(cx).message_input.clone(),
        };
        input.update(cx, |s, cx| s.set_value(text, window, cx));
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn saved(s: &Setup) -> Value {
    let saved = s.profiles.saved.borrow();
    let (key, v) = saved.last().expect("저장됨");
    assert_eq!(key, SETTING_KEY);
    v.clone()
}

fn message(cx: &mut TestAppContext, view: &Entity<CustomAlertView>) -> Option<String> {
    view.read_with(cx, |v, _| v.message.as_ref().map(|m| m.to_string()))
}

fn is_open(cx: &mut TestAppContext) -> bool {
    cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID))
}

#[test]
fn parses_saved_alerts_with_old_values() {
    let mut v = Map::new();
    v.insert(
        SETTING_KEY.into(),
        json!([
            {"id": 17, "enabled": true, "type": "hourly", "minute": 30, "message": "보스"},
            {"id": "a", "type": "daily", "time": "09:00", "offsets": [10, 0], "message": "일퀘",
             "soundFile": "m3.mp3", "volume": 140.4},
            {"enabled": true},
            "이상한 값"
        ]),
    );
    let alerts = alerts_from(&v);
    assert_eq!(alerts.len(), 2);
    assert_eq!(alerts[0].id, "17");
    assert_eq!(alerts[0].kind, Kind::Hourly);
    assert_eq!(alerts[0].offsets(), [0]);
    assert_eq!((alerts[0].sound(), alerts[0].volume()), ("orb.mp3", 80));
    assert!(!alerts[1].enabled);
    assert_eq!((alerts[1].sound(), alerts[1].volume()), ("m3.mp3", 100));
    assert!(parse_alert(&json!({"id": null})).is_none());
    assert!(alerts_from(&Map::new()).is_empty());
}

#[gpui_kit::test]
fn needs_profile(cx: &mut TestAppContext) {
    let s = setup(cx, None);
    assert_eq!(
        menu_target(MenuAction::ToggleCustomAlert),
        Target::Feature(ID)
    );
    let (h, view) = open(cx);
    assert!(has(cx, h, "alert-message"));
    assert!(has(cx, h, "empty"));
    click(cx, h, "add-btn");
    fill(cx, h, &view, "message", "일퀘");
    click(cx, h, "form-save");
    assert!(s.profiles.saved.borrow().is_empty());
    assert_eq!(
        message(cx, &view).as_deref(),
        Some("프로필을 고른 뒤 바꿀 수 있습니다.")
    );
}

#[gpui_kit::test]
fn adds_alert_with_validation(cx: &mut TestAppContext) {
    let s = setup(cx, Some(json!([])));
    let (h, view) = open(cx);
    assert!(!has(cx, h, "alert-message"));
    assert!(has(cx, h, "empty"));

    let draft = |cx: &mut TestAppContext| {
        view.read_with(cx, |v, cx| {
            crate::exit_guard::DraftHolder::draft_state(v, cx)
        })
    };
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Clean);
    click(cx, h, "add-btn");
    assert_eq!(draft(cx), tw_core::exit_guard::DraftState::Dirty);
    assert!(!has(cx, h, "add-btn"));
    assert!(has(cx, h, "form-save"));
    click(cx, h, "form-save");
    assert_eq!(
        message(cx, &view).as_deref(),
        Some("알림 메시지를 입력해주세요.")
    );
    assert!(s.profiles.saved.borrow().is_empty());

    // 매일 21:30, 10분 전 + 정각
    fill(cx, h, &view, "time", "21:30");
    fill(cx, h, &view, "message", "  필드보스  ");
    click(cx, h, ("offset", 0usize));
    click(cx, h, "form-save");
    let v = saved(&s);
    let a = &v[0];
    assert_eq!(a["type"], "daily");
    assert_eq!(a["time"], "21:30");
    assert_eq!(a["offsets"], json!([10, 0]));
    assert_eq!(a["message"], "필드보스");
    assert_eq!(
        (a["soundFile"].clone(), a["volume"].clone()),
        (json!("orb.mp3"), json!(80))
    );
    assert_eq!(a["enabled"], true);
    assert!(view.read_with(cx, |v, _| v.form.is_none()));
    assert!(has(cx, h, "add-btn"));
    assert!(has(cx, h, ("alert", 0usize)));
    assert!(!has(cx, h, "empty"));

    // 매시 분 검사
    click(cx, h, "add-btn");
    click(cx, h, "tab-hourly");
    fill(cx, h, &view, "minute", "75");
    fill(cx, h, &view, "message", "매시");
    click(cx, h, "form-save");
    assert_eq!(
        message(cx, &view).as_deref(),
        Some("0~59 사이의 분을 입력해주세요.")
    );
    fill(cx, h, &view, "minute", "5");
    click(cx, h, ("offset", 4usize));
    click(cx, h, "form-save");
    assert_eq!(
        message(cx, &view).as_deref(),
        Some("알림 시점을 하나 이상 선택해주세요.")
    );
    // Esc는 편집 칸만 닫는다
    press(cx, h, "escape");
    assert!(view.read_with(cx, |v, _| v.form.is_none()));
    assert!(is_open(cx));
    assert_eq!(view.read_with(cx, |v, _| v.alerts.len()), 1);
}

#[gpui_kit::test]
fn edits_keeping_unknown_fields(cx: &mut TestAppContext) {
    let s = setup(
        cx,
        Some(json!([
            {"id": "a", "enabled": true, "type": "daily", "time": "09:00", "offsets": [0],
             "message": "일퀘", "memo": "남겨 둘 값"}
        ])),
    );
    let (h, view) = open(cx);
    click(cx, h, ("edit", 0usize));
    assert_eq!(
        view.read_with(cx, |v, cx| (
            v.form.as_ref().and_then(|(id, _)| id.clone()),
            v.message_input.read(cx).value().to_string(),
            crate::widgets::date_time::time_text(&v.time, cx)
        )),
        (Some("a".into()), "일퀘".into(), "09:00".into())
    );
    click(cx, h, "tab-hourly");
    fill(cx, h, &view, "minute", "15");
    click(cx, h, ("offset", 1usize));
    click(cx, h, "form-save");
    let v = saved(&s);
    assert_eq!(v.as_array().unwrap().len(), 1);
    let a = &v[0];
    assert_eq!(
        (a["type"].clone(), a["minute"].clone()),
        (json!("hourly"), json!(15))
    );
    assert_eq!(a["offsets"], json!([5, 0]));
    assert_eq!(a["memo"], "남겨 둘 값");
    assert_eq!(a["id"], "a");
    assert_eq!(
        view.read_with(cx, |v, _| v.alerts[0].time_text()),
        "매시 15분"
    );
}

#[gpui_kit::test]
fn card_toggle_sound_volume_and_remove(cx: &mut TestAppContext) {
    let s = setup(
        cx,
        Some(json!([
            {"id": "a", "enabled": true, "type": "daily", "time": "09:00", "offsets": [0], "message": "일퀘"},
            {"id": "b", "enabled": true, "type": "hourly", "minute": 0, "offsets": [0], "message": "매시"}
        ])),
    );
    let (h, view) = open(cx);
    click(cx, h, "toggle-1");
    assert_eq!(saved(&s)[1]["enabled"], false);
    assert!(view.read_with(cx, |v, _| !v.alerts[1].enabled));

    // 카드 소리 고르기
    click(cx, h, ("card-sound", 0usize));
    assert!(has(cx, h, "card-sound-0-popup"));
    press(cx, h, "escape");
    assert!(!has(cx, h, "card-sound-0-popup"));
    click(cx, h, "card-sound-0-1");
    let second = view.read_with(cx, |v, _| v.sounds[1].file.clone());
    assert_eq!(saved(&s)[0]["soundFile"], json!(second));
    assert!(!has(cx, h, "card-sound-0-popup"));
    // 들어 보기는 소리 출력이 없어도 문제없다
    click(cx, h, ("card-preview", 0usize));

    view.update(cx, |v, cx| v.set_card_volume("a", 35, cx));
    assert_eq!(saved(&s)[0]["volume"], 35);

    // 삭제는 확인을 거친다.
    click(cx, h, ("remove", 0usize));
    assert!(has(cx, h, "confirm"));
    let before = s.profiles.saved.borrow().len();
    click(cx, h, "confirm-cancel");
    assert!(!has(cx, h, "confirm"));
    assert_eq!(s.profiles.saved.borrow().len(), before);
    click(cx, h, ("remove", 0usize));
    click(cx, h, "confirm-ok");
    let v = saved(&s);
    assert_eq!(v.as_array().unwrap().len(), 1);
    assert_eq!(v[0]["id"], "b");
    assert_eq!(view.read_with(cx, |v, _| v.card_volumes.len()), 1);

    // Esc: 확인 창 → 창 닫기
    click(cx, h, ("remove", 0usize));
    press(cx, h, "escape");
    assert!(view.read_with(cx, |v, _| v.confirm_remove.is_none()));
    press(cx, h, "escape");
    assert!(!is_open(cx));
}

/// 프로필이 바뀌면 그 프로필의 알림을 보이고 적던 칸을 닫는다. 선택을 기다리는 동안은 그대로 둔다.
#[gpui_kit::test]
fn follows_the_active_profile(cx: &mut TestAppContext) {
    let s = setup(
        cx,
        Some(
            json!([{"id": "a", "enabled": true, "type": "daily", "time": "09:00", "message": "본캐"}]),
        ),
    );
    let activate = |cx: &mut TestAppContext, id: Option<&str>| {
        let id = id.map(String::from);
        cx.update(|cx| {
            crate::recording::RecordingModel::global(cx).update(cx, |m, cx| {
                m.active = id;
                cx.notify();
            })
        });
        cx.run_until_parked();
    };
    activate(cx, Some("p1"));
    let (h, view) = open(cx);
    cx.update_window(h, |_, window, cx| {
        view.update(cx, |v, cx| v.open_edit("a", window, cx))
    })
    .unwrap();
    activate(cx, None);
    assert!(view.read_with(cx, |v, _| v.form.is_some()));
    *s.profiles.profile.borrow_mut() = Some(ProfileSettings {
        id: "p2".into(),
        name: "부캐".into(),
        values: Map::new(),
    });
    activate(cx, Some("p2"));
    view.read_with(cx, |v, _| {
        assert!(v.form.is_none());
        assert!(v.alerts.is_empty());
        assert_eq!(v.profile.as_deref(), Some("p2"));
    });
}

/// 기존 숫자 칸 ↑↓ 범위 (`#form-minute min=0 max=59`)
#[gpui_kit::test]
fn number_fields_step_like_the_original(cx: &mut TestAppContext) {
    let _s = setup(cx, None);
    let (_, view) = open(cx);
    view.read_with(cx, |v, cx| {
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.minute, cx),
            Some(crate::widgets::number_keys::Range::new(
                Some(0.),
                Some(59.),
                1.0
            ))
        );
    });
}
