//! 필드보스 알림 설정 GPUI 테스트 (가짜 프로필 설정·일지, 임시 기기 설정, 고정 시계. 소리 출력은 설치하지 않는다).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, App, AppContext as _, ElementId, Entity, TestAppContext};
use serde_json::{Map, Value, json};
use tw_core::field_boss::{BOSSES_KEY, ENABLED_KEY, ENTRY_KEY, OFFSETS_KEY, TimeTag, VOLUME_KEY};
use tw_core::launcher::MenuAction;
use tw_core::local_time::FixedOffset;
use tw_store::diary::{
    ActivityKind, ActivityLog, DiaryData, DiaryEntry, LootHistoryRow, MonthlyStatistics,
    MonthlySummary, ProfileFilter,
};

use super::{FieldBossView, ID, settings_from, volume_from};
use crate::device_settings::DeviceSettings;
use crate::diary_source::{DiarySource, DiarySourceHandle};
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::recording::{self, ProfileRow, RecordingModel};
use crate::settings_source::{ProfileSettings, SettingsSource, SettingsSourceHandle};
use crate::window_registry::WindowRegistry;

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// 2026-12-09 14:35 (UTC 기준 시계)
const NOW: i64 = 1_796_774_400_000 / 86_400_000 * 86_400_000 + (14 * 60 + 35) * 60_000;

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

const UNUSED: &str = "이 테스트에서 쓰지 않음";

/// (날짜, 시각, 종류, 내용, 프로필)
type Added = (String, String, ActivityKind, String, Option<String>);

#[derive(Default)]
struct Diary {
    profiles: bool,
    logs: RefCell<Vec<ActivityLog>>,
    /// 마지막으로 읽은 (날짜, 범위)
    read: RefCell<Option<(String, ProfileFilter)>>,
    added: RefCell<Vec<Added>>,
    removed: RefCell<Vec<i64>>,
}

fn log(id: i64, content: &str, source: &str) -> ActivityLog {
    ActivityLog {
        id,
        date: "2026-12-09".into(),
        kind: "boss".into(),
        content: content.into(),
        time: "12:00:00".into(),
        amount: 0,
        source: source.into(),
        profile_id: None,
        record_uuid: None,
        record_device_id: None,
        record_session_id: None,
        source_file_id: None,
        source_offset: None,
        legacy_review: false,
        legacy_gold_review: false,
    }
}

impl DiarySource for Diary {
    fn profiles_enabled(&self) -> bool {
        self.profiles
    }
    fn month(
        &self,
        _: &str,
        _: &ProfileFilter,
    ) -> Result<(Vec<DiaryEntry>, MonthlySummary), String> {
        Err(UNUSED.into())
    }
    fn day(&self, date: &str, filter: &ProfileFilter) -> Result<DiaryData, String> {
        *self.read.borrow_mut() = Some((date.into(), filter.clone()));
        Ok(DiaryData {
            diary: DiaryEntry::default(),
            homework_logs: Vec::new(),
            activity_logs: self.logs.borrow().clone(),
        })
    }
    fn statistics(&self, _: &str, _: &ProfileFilter) -> Result<MonthlyStatistics, String> {
        Err(UNUSED.into())
    }
    fn revenue(&self, _: &str, _: &ProfileFilter) -> Result<Vec<(String, i64)>, String> {
        Err(UNUSED.into())
    }
    fn loot_history(
        &self,
        _: &str,
        _: &str,
        _: &ProfileFilter,
    ) -> Result<Vec<LootHistoryRow>, String> {
        Err(UNUSED.into())
    }
    fn add_activity(
        &self,
        date: &str,
        time: &str,
        kind: ActivityKind,
        content: &str,
        _: i64,
        profile: Option<&str>,
    ) -> Result<i64, String> {
        self.added.borrow_mut().push((
            date.into(),
            time.into(),
            kind,
            content.into(),
            profile.map(String::from),
        ));
        let id = 100 + self.added.borrow().len() as i64;
        self.logs.borrow_mut().push(log(id, content, "manual"));
        Ok(id)
    }
    fn remove_activity(&self, id: i64) -> Result<bool, String> {
        self.removed.borrow_mut().push(id);
        self.logs.borrow_mut().retain(|l| l.id != id);
        Ok(true)
    }
}

struct Setup {
    profiles: Rc<Profiles>,
    diary: Rc<Diary>,
    _dir: Dir,
}

fn setup(cx: &mut TestAppContext, values: Option<Map<String, Value>>, profiles: bool) -> Setup {
    let dir = std::env::temp_dir().join(format!(
        "tweak-field-boss-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir); // 지난 실행이 남긴 폴더를 지운다 (같은 프로세스 번호 재사용 대비)
    std::fs::create_dir_all(&dir).unwrap();
    let settings = Rc::new(Profiles::default());
    *settings.profile.borrow_mut() = values.map(|values| ProfileSettings {
        id: "p1".into(),
        name: "본캐".into(),
        values,
    });
    let diary = Rc::new(Diary {
        profiles,
        ..Default::default()
    });
    let (p, d, data) = (settings.clone(), diary.clone(), dir.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        WindowRegistry::init(cx);
        DeviceSettings::init(&data, cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(SettingsSourceHandle(p));
        cx.set_global(DiarySourceHandle(d));
    });
    Setup {
        profiles: settings,
        diary,
        _dir: Dir(dir),
    }
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<FieldBossView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    let windows = cx.update(|cx| cx.windows());
    let (h, view) = windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<FieldBossView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("필드보스 알림 설정 창");
    view.update(cx, |v, cx| {
        v.clock = Rc::new(|| NOW);
        v.local = Rc::new(FixedOffset(0));
        v.reload_kills(cx);
    });
    (h, view)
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

fn last_saved(s: &Setup) -> (String, Value) {
    s.profiles.saved.borrow().last().cloned().expect("저장됨")
}

fn values(v: Value) -> Map<String, Value> {
    v.as_object().cloned().unwrap()
}

#[test]
fn reads_settings_and_volume() {
    let s = settings_from(&Map::new());
    assert!(s.enabled);
    assert_eq!(s.offsets, [5]);
    assert_eq!(s.entry, ["혼란한 대지", "파멸의 기원"]);
    assert_eq!(s.boss("골론").sound, "orb.mp3");
    let s = settings_from(&values(json!({
        ENABLED_KEY: false,
        OFFSETS_KEY: [10, "x", 0],
        BOSSES_KEY: {"아칸": {"name": "아칸", "enabled": false, "soundFile": "m3.mp3"}, "골론": {"soundFile": ""}},
        ENTRY_KEY: ["파멸의 기원"],
    })));
    assert!(!s.enabled);
    assert_eq!(s.offsets, [10, 0]);
    assert!(!s.boss("아칸").enabled);
    assert_eq!(s.boss("아칸").sound, "m3.mp3");
    assert!(s.boss("골론").enabled);
    assert_eq!(s.boss("골론").sound, "orb.mp3");
    assert_eq!(s.entry, ["파멸의 기원"]);
    assert_eq!(volume_from(&Map::new()), 30);
    assert_eq!(volume_from(&values(json!({VOLUME_KEY: 0}))), 0);
    assert_eq!(volume_from(&values(json!({VOLUME_KEY: 140}))), 100);
}

#[gpui_kit::test]
fn needs_profile_to_change_settings(cx: &mut TestAppContext) {
    let s = setup(cx, None, false);
    assert_eq!(
        menu_target(MenuAction::ToggleBossSettings),
        Target::Feature(ID)
    );
    let (h, view) = open(cx);
    assert!(has(cx, h, "boss-message"));
    click(cx, h, "boss-enabled");
    click(cx, h, ("offset", 10usize));
    assert!(s.profiles.saved.borrow().is_empty());
    assert!(view.read_with(cx, |v, _| v.settings.enabled));
}

#[gpui_kit::test]
fn global_and_boss_settings_save(cx: &mut TestAppContext) {
    let s = setup(
        cx,
        Some(values(json!({
            BOSSES_KEY: {"골론": {"name": "골론", "enabled": true, "soundFile": "orb.mp3", "memo": "남김"}}
        }))),
        false,
    );
    let (h, view) = open(cx);
    assert!(!has(cx, h, "boss-message"));
    for i in 0..6usize {
        assert!(has(cx, h, ("boss", i)));
    }
    // 입장 마감 안내는 파멸의 기원(1)·혼란한 대지(5)만
    assert!(has(cx, h, "entry-1"));
    assert!(!has(cx, h, "entry-0"));

    click(cx, h, "boss-enabled");
    assert_eq!(last_saved(&s), (ENABLED_KEY.into(), json!(false)));
    click(cx, h, ("offset", 10usize));
    assert_eq!(last_saved(&s), (OFFSETS_KEY.into(), json!([10, 5])));
    click(cx, h, ("offset", 5usize));
    assert_eq!(last_saved(&s), (OFFSETS_KEY.into(), json!([10])));

    click(cx, h, "boss-toggle-0");
    let (key, v) = last_saved(&s);
    assert_eq!(key, BOSSES_KEY);
    assert_eq!(
        v["골론"],
        json!({"name": "골론", "enabled": false, "soundFile": "orb.mp3", "memo": "남김"})
    );
    assert!(view.read_with(cx, |v, _| !v.settings.boss("골론").enabled));

    // 보스별 소리
    click(cx, h, ("sound-select", 0usize));
    assert!(has(cx, h, "sound-select-0-popup"));
    click(cx, h, "sound-select-0-1");
    let second = view.read_with(cx, |v, _| v.sounds[1].file.clone());
    assert_eq!(last_saved(&s).1["골론"]["soundFile"], json!(second));
    assert_eq!(last_saved(&s).1["골론"]["memo"], "남김");
    click(cx, h, ("preview", 0usize));

    // 입장 마감 안내
    view.update(cx, |v, cx| v.toggle_entry("파멸의 기원", cx));
    assert_eq!(last_saved(&s), (ENTRY_KEY.into(), json!(["혼란한 대지"])));
    view.update(cx, |v, cx| v.toggle_entry("파멸의 기원", cx));
    assert_eq!(
        last_saved(&s),
        (ENTRY_KEY.into(), json!(["혼란한 대지", "파멸의 기원"]))
    );

    // 음량은 기기 설정
    view.update(cx, |v, cx| v.set_volume(55, cx));
    assert_eq!(
        cx.update(|cx| DeviceSettings::values(cx).get(VOLUME_KEY).cloned()),
        Some(json!(55))
    );

    // Esc: 소리 목록 → 창
    click(cx, h, ("sound-select", 0usize));
    press(cx, h, "escape");
    assert!(!has(cx, h, "sound-select-0-popup"));
    press(cx, h, "escape");
    assert!(cx.update(|cx| !cx.global::<WindowRegistry>().is_open(ID)));
}

#[gpui_kit::test]
fn records_and_cancels_kills(cx: &mut TestAppContext) {
    let s = setup(cx, Some(Map::new()), false);
    s.diary
        .logs
        .borrow_mut()
        .push(log(7, "[골론] 06:00 스폰 처치 완료", "chat"));
    let (h, view) = open(cx);
    assert_eq!(
        s.diary.read.borrow().clone(),
        Some(("2026-12-09".into(), ProfileFilter::All))
    );
    let tag = |cx: &mut TestAppContext, name: &str, time: &str| {
        let (name, time) = (name.to_string(), time.to_string());
        view.read_with(cx, move |v, _| v.tag(&name, &time))
    };
    assert_eq!(tag(cx, "골론", "00:00"), TimeTag::Past);
    assert_eq!(
        tag(cx, "골론", "06:00"),
        TimeTag::Killed { removable: false }
    );
    assert_eq!(tag(cx, "골론", "18:00"), TimeTag::Future);

    // 지난 시각 → 기록 (골론 00:00은 첫 칸)
    click(cx, h, ("time", 0usize));
    assert_eq!(
        s.diary.added.borrow()[0],
        (
            "2026-12-09".into(),
            "00:00:00".into(),
            ActivityKind::Boss,
            "[골론] 00:00 스폰 처치 완료".into(),
            None
        )
    );
    assert_eq!(
        tag(cx, "골론", "00:00"),
        TimeTag::Killed { removable: true }
    );
    // 자동 기록·아직 오지 않은 시각은 아무 일도 없다
    click(cx, h, ("time", 1usize));
    click(cx, h, ("time", 3usize));
    assert_eq!(s.diary.added.borrow().len(), 1);
    assert!(s.diary.removed.borrow().is_empty());
    // 직접 남긴 기록은 다시 눌러 취소
    click(cx, h, ("time", 0usize));
    assert_eq!(*s.diary.removed.borrow(), [101]);
    assert_eq!(tag(cx, "골론", "00:00"), TimeTag::Past);
}

#[gpui_kit::test]
fn kills_go_to_chosen_profile(cx: &mut TestAppContext) {
    let s = setup(cx, Some(Map::new()), true);
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.profiles = vec![
                ProfileRow {
                    id: "p1".into(),
                    name: "본캐".into(),
                    server: Some(7),
                },
                ProfileRow {
                    id: "p2".into(),
                    name: "부캐".into(),
                    server: Some(16),
                },
            ];
            m.active = None;
            cx.notify();
        })
    });
    let (h, view) = open(cx);
    // 고른 프로필이 없으면 기록하지 않고 안내
    view.update(cx, |v, cx| v.record_kill("아칸", "14:30", cx));
    assert!(s.diary.added.borrow().is_empty());
    assert_eq!(
        view.read_with(cx, |v, _| v.record_message.as_ref().map(|m| m.to_string())),
        Some("기록할 프로필을 선택하세요.".into())
    );
    click(cx, h, "target-select");
    click(cx, h, ("target", 1usize));
    assert_eq!(
        s.diary.read.borrow().clone().map(|(_, f)| f),
        Some(ProfileFilter::Profile("p2".into()))
    );
    view.update(cx, |v, cx| v.record_kill("아칸", "14:30", cx));
    assert_eq!(s.diary.added.borrow()[0].4.as_deref(), Some("p2"));
    assert!(view.read_with(cx, |v, _| v.record_message.is_none()));
    assert!(cx.update(|cx| RecordingModel::global(cx).read(cx).diary_revision > 0));
}

#[gpui_kit::test]
fn profile_notice_goes_away_after_choosing(cx: &mut TestAppContext) {
    let setup = setup(cx, None, false);
    let (handle, view) = open(cx);
    let find = |cx: &mut TestAppContext, id: &'static str| {
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
        .unwrap()
    };
    assert!(find(cx, "boss-message"));
    assert!(find(cx, "choose-profile"), "안내에서 바로 고를 수 있다");
    *setup.profiles.profile.borrow_mut() = Some(ProfileSettings {
        id: "p1".into(),
        name: "본캐".into(),
        values: Map::new(),
    });
    view.update(cx, |v, cx| v.load(cx));
    assert!(!find(cx, "boss-message"), "고른 뒤에는 안내가 남지 않는다");
    // 다른 알림은 다시 읽어도 지우지 않는다.
    view.update(cx, |v, cx| {
        v.message = Some("저장하지 못했습니다.".into());
        v.load(cx);
    });
    assert!(find(cx, "boss-message"));
}

/// 창을 연 채 프로필을 바꾸면 그 프로필의 설정을 보인다 (이전 프로필에 저장하지 않는다).
#[gpui_kit::test]
fn follows_the_active_profile(cx: &mut TestAppContext) {
    let s = setup(cx, Some(Map::new()), true);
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
