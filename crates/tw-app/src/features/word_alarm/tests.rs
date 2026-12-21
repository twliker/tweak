//! 지정 단어 알림 GPUI 테스트 (가짜 프로필 설정, 메모리 이력, 임시 기기 설정. 소리 출력은 설치하지 않는다).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ElementId, Entity, ScrollDelta, TestAppContext, point,
    px,
};
use serde_json::{Map, Value, json};
use tw_core::launcher::MenuAction;
use tw_core::word_alarm::{ENABLED_KEY, HISTORY_KEY, KEYWORDS_KEY, SOUND_KEY, VOLUME_KEY};

use super::{
    AlarmRow, ContextRow, ID, WordAlarmSource, WordAlarmSourceHandle, WordAlarmView, settings_from,
    sound_from, sound_list, sound_name,
};
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::recording::{self, RecordingModel};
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

#[derive(Default)]
struct Memory {
    rows: RefCell<Vec<AlarmRow>>,
    context: RefCell<Vec<(i64, ContextRow)>>,
}

impl WordAlarmSource for Memory {
    fn history(&self, _: i64, _: i64) -> Vec<AlarmRow> {
        self.rows.borrow().clone()
    }
    fn context(&self, id: i64) -> Vec<ContextRow> {
        self.context
            .borrow()
            .iter()
            .filter(|(a, _)| *a == id)
            .map(|(_, c)| c.clone())
            .collect()
    }
    fn delete(&self, id: i64) {
        self.rows.borrow_mut().retain(|r| r.id != id);
    }
    fn clear(&self) {
        self.rows.borrow_mut().clear();
    }
}

struct Setup {
    profiles: Rc<Profiles>,
    memory: Rc<Memory>,
    _dir: Dir,
}

fn row(id: i64, keyword: &str, sender: &str, message: &str) -> AlarmRow {
    AlarmRow {
        id,
        at: 1_796_774_405,
        keyword: keyword.into(),
        sender: sender.into(),
        message: message.into(),
    }
}

fn line(sender: &str, message: &str) -> ContextRow {
    ContextRow {
        at: 1_796_774_400,
        sender: sender.into(),
        message: message.into(),
        color: "#ffffff".into(),
    }
}

fn setup(cx: &mut TestAppContext, with_profile: bool) -> Setup {
    let dir = std::env::temp_dir().join(format!(
        "tweak-word-alarm-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir); // 지난 실행이 남긴 폴더를 지운다 (같은 프로세스 번호 재사용 대비)
    std::fs::create_dir_all(&dir).unwrap();
    let profiles = Rc::new(Profiles::default());
    if with_profile {
        let mut values = Map::new();
        values.insert(ENABLED_KEY.into(), json!(true));
        values.insert(KEYWORDS_KEY.into(), json!(["지원"]));
        *profiles.profile.borrow_mut() = Some(ProfileSettings {
            id: "p1".into(),
            name: "본캐".into(),
            values,
        });
    }
    let memory = Rc::new(Memory::default());
    let (p, m, data) = (profiles.clone(), memory.clone(), dir.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        WindowRegistry::init(cx);
        DeviceSettings::init(&data, cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(SettingsSourceHandle(p));
        cx.set_global(WordAlarmSourceHandle(m));
    });
    Setup {
        profiles,
        memory,
        _dir: Dir(dir),
    }
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<WordAlarmView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<WordAlarmView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("지정 단어 알림 창")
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

/// 본문을 맨 아래로 내린다 (이력이 창 아래에 있다).
fn scroll_down(cx: &mut TestAppContext, h: AnyWindowHandle) {
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.scroll(
            "main-scroll",
            ScrollDelta::Pixels(point(px(0.), px(-5000.))),
            cx,
        );
        window.render_frame(cx);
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

fn type_keyword(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    view: &Entity<WordAlarmView>,
    text: &str,
) {
    cx.update_window(h, |_, window, cx| {
        let input = view.read(cx).keyword.clone();
        input.update(cx, |s, cx| s.focus(window, cx));
        window.render_frame(cx);
        window.input(text, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn keywords(cx: &mut TestAppContext, view: &Entity<WordAlarmView>) -> Vec<String> {
    view.read_with(cx, |v, _| v.settings.keywords.clone())
}

fn device(cx: &mut TestAppContext, key: &str) -> Option<Value> {
    cx.update(|cx| DeviceSettings::values(cx).get(key).cloned())
}

#[test]
fn values_and_sound_list() {
    let mut v = Map::new();
    v.insert(KEYWORDS_KEY.into(), json!([" 지원 ", 3, "지원"]));
    v.insert(HISTORY_KEY.into(), json!(false));
    let s = settings_from(&v);
    assert_eq!((s.enabled, s.history), (false, false));
    assert_eq!(s.keywords, ["지원"]);
    let mut d = Map::new();
    d.insert(SOUND_KEY.into(), json!("m3.mp3"));
    d.insert(VOLUME_KEY.into(), json!(65));
    assert_eq!(sound_from(&d), ("m3.mp3".into(), 65));
    d.insert(
        "customSounds".into(),
        json!([{"name": "내 소리", "file": "custom_a.mp3"}, {"name": 1}]),
    );
    let list = sound_list(&d);
    assert_eq!(list[0].file, "orb.mp3");
    assert_eq!(list.last().unwrap().file, "custom_a.mp3");
    assert_eq!(sound_name(&list, "orb.mp3"), "기본 알림");
    assert_eq!(sound_name(&list, "없는.mp3"), "없는.mp3");
}

#[gpui_kit::test]
fn needs_profile_to_change_settings(cx: &mut TestAppContext) {
    let s = setup(cx, false);
    assert_eq!(
        menu_target(MenuAction::ToggleWordAlarm),
        Target::Feature(ID)
    );
    let (h, view) = open(cx);
    assert!(has(cx, h, "word-message"));
    assert!(has(cx, h, "history-empty"));
    click(cx, h, "alarm-row");
    type_keyword(cx, h, &view, "헬프");
    click(cx, h, "add-keyword");
    assert!(s.profiles.saved.borrow().is_empty());
    assert!(keywords(cx, &view).is_empty());
}

#[gpui_kit::test]
fn toggles_and_keywords_save_shared_settings(cx: &mut TestAppContext) {
    let s = setup(cx, true);
    let (h, view) = open(cx);
    assert!(!has(cx, h, "word-message"));
    assert_eq!(keywords(cx, &view), ["지원"]);
    assert!(view.read_with(cx, |v, _| v.settings.enabled && v.settings.history));

    click(cx, h, "alarm-row");
    click(cx, h, "history-row");
    assert!(view.read_with(cx, |v, _| !v.settings.enabled && !v.settings.history));
    assert_eq!(
        s.profiles.saved.borrow()[..2],
        [
            (ENABLED_KEY.to_string(), json!(false)),
            (HISTORY_KEY.to_string(), json!(false))
        ]
    );

    // Enter로 추가, 칸은 비운다. 같은 단어는 다시 넣지 않는다.
    type_keyword(cx, h, &view, " 헬프 ");
    press(cx, h, "enter");
    assert_eq!(keywords(cx, &view), ["지원", "헬프"]);
    assert_eq!(
        view.read_with(cx, |v, cx| v.keyword.read(cx).value().to_string()),
        ""
    );
    type_keyword(cx, h, &view, "지원");
    click(cx, h, "add-keyword");
    assert_eq!(keywords(cx, &view), ["지원", "헬프"]);
    assert_eq!(
        s.profiles.saved.borrow().last().unwrap(),
        &(KEYWORDS_KEY.to_string(), json!(["지원", "헬프"]))
    );
    click(cx, h, ("remove-keyword", 0usize));
    assert_eq!(keywords(cx, &view), ["헬프"]);
}

#[gpui_kit::test]
fn sound_and_volume_go_to_device_settings(cx: &mut TestAppContext) {
    let _s = setup(cx, true);
    let (h, view) = open(cx);
    assert_eq!(
        view.read_with(cx, |v, _| (v.sound.clone(), v.volume)),
        ("orb.mp3".into(), 40)
    );
    assert!(!has(cx, h, "sound-select-popup"));
    scroll_down(cx, h);
    click(cx, h, "sound-select");
    assert!(has(cx, h, "sound-select-1"));
    click(cx, h, "sound-select-1");
    assert!(!has(cx, h, "sound-select-popup"));
    let second = view.read_with(cx, |v, _| v.sounds[1].file.clone());
    assert_eq!(device(cx, SOUND_KEY), Some(json!(second)));
    view.update(cx, |v, cx| v.set_volume(75, cx));
    assert_eq!(device(cx, VOLUME_KEY), Some(json!(75)));
    // 소리 출력이 없어도 들어 보기는 문제없다
    click(cx, h, "test-sound");
    // 목록이 열려 있으면 Esc는 목록만 닫는다
    click(cx, h, "sound-select");
    press(cx, h, "escape");
    assert!(!has(cx, h, "sound-select-popup"));
    assert!(cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID)));
}

#[gpui_kit::test]
fn history_context_delete_and_live_reload(cx: &mut TestAppContext) {
    let s = setup(cx, true);
    s.memory
        .rows
        .borrow_mut()
        .push(row(1, "지원", "가나", "지원 부탁"));
    s.memory
        .context
        .borrow_mut()
        .extend([(1, line("다라", "앞 대화")), (1, line("가나", "지원 부탁"))]);
    let (h, view) = open(cx);
    scroll_down(cx, h);
    assert!(has(cx, h, ("alarm", 1usize)));
    // 펼치기·접기
    click(cx, h, ("alarm", 1usize));
    assert!(has(cx, h, ("context", 1usize)));
    assert_eq!(
        view.read_with(cx, |v, _| v.opened.as_ref().map(|o| o.1.len())),
        Some(2)
    );
    click(cx, h, ("alarm", 1usize));
    assert!(!has(cx, h, ("context", 1usize)));

    // 새 감지가 기록되면 바로 다시 읽는다
    s.memory
        .rows
        .borrow_mut()
        .insert(0, row(2, "헬프", "마바", "헬프"));
    let model = cx.update(|cx| RecordingModel::global(cx));
    cx.update(|cx| {
        model.update(cx, |m, cx| {
            m.word_alarm_revision += 1;
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(has(cx, h, ("alarm", 2usize)));
    // 대화가 없는 이력
    click(cx, h, ("alarm", 2usize));
    assert!(has(cx, h, ("context", 2usize)));
    assert!(view.read_with(cx, |v, _| v.opened.as_ref().unwrap().1.is_empty()));

    // 하나 지우기: 취소하면 그대로, 확인하면 지운다
    scroll_down(cx, h);
    click(cx, h, ("delete-alarm", 1usize));
    assert!(has(cx, h, "confirm"));
    click(cx, h, "confirm-cancel");
    assert_eq!(s.memory.rows.borrow().len(), 2);
    scroll_down(cx, h);
    click(cx, h, ("delete-alarm", 1usize));
    click(cx, h, "confirm-ok");
    assert!(!has(cx, h, ("alarm", 1usize)));
    assert!(has(cx, h, ("alarm", 2usize)));
    // 모두 비우기 (Esc는 확인 창만 닫는다)
    click(cx, h, "clear-history");
    press(cx, h, "escape");
    assert!(!has(cx, h, "confirm"));
    click(cx, h, "clear-history");
    click(cx, h, "confirm-ok");
    assert!(has(cx, h, "history-empty"));
    assert!(view.read_with(cx, |v, _| v.opened.is_none()));
    // 확인 창을 누른 것이 아래 칸으로 새지 않는다
    assert!(!has(cx, h, "sound-select-popup"));
    press(cx, h, "escape");
    assert!(!cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID)));
}

#[gpui_kit::test]
fn chat_log_warning_and_guide(cx: &mut TestAppContext) {
    let s = setup(cx, true);
    let logs = s._dir.0.join("logs");
    std::fs::create_dir_all(&logs).unwrap();
    let model = cx.update(|cx| RecordingModel::global(cx));
    let d = logs.clone();
    cx.update(|cx| model.update(cx, |m, _| m.chat_log_dir = Some(d)));
    let (h, _) = open(cx);
    assert!(has(cx, h, "chatlog-warning"));
    assert!(has(cx, h, "guide-settings"));
    // 로그가 생기고 이력이 바뀌면 띠가 사라진다
    std::fs::write(logs.join("TWChatLog_2026_12_09.html"), "").unwrap();
    cx.update(|cx| {
        model.update(cx, |m, cx| {
            m.word_alarm_revision += 1;
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert!(!has(cx, h, "chatlog-warning"));
    let _ = &s.memory;
}

/// 창을 연 채 프로필을 바꾸면 그 프로필의 설정을 보인다 (이전 프로필에 저장하지 않는다).
#[gpui_kit::test]
fn follows_the_active_profile(cx: &mut TestAppContext) {
    let s = setup(cx, true);
    let (_h, view) = open(cx);
    s.profiles.profile.borrow_mut().as_mut().unwrap().id = "p2".into();
    cx.update(|cx| {
        recording::RecordingModel::global(cx).update(cx, |m, cx| {
            m.active = Some("p2".into());
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |v, _| v.profile.clone()),
        Some("p2".into())
    );
}
