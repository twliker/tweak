//! 마정석 계산기 창 UI 테스트 (가짜 설정·일지·어벤던로드 조작, 소리 없음).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Point, SharedString, TestAppContext, WindowBounds,
    WindowHandle, WindowOptions, px, size,
};
use serde_json::{Map, Value, json};
use tw_core::local_time::FixedOffset;
use tw_store::diary::{
    ActivityKind, DiaryData, DiaryEntry, LootHistoryRow, MonthlyStatistics, MonthlySummary,
    ProfileFilter,
};
use tw_store::hud::snapshot::abandoned_state_from;

use super::{MagicStoneView, SaveState};
use crate::abandoned_control::{AbandonedControl, AbandonedControlHandle};
use crate::diary_source::{DiarySource, DiarySourceHandle};
use crate::recording::{self, ProfileRow, RecordingModel};
use crate::settings_source::{ProfileSettings, SettingsSource, SettingsSourceHandle};

#[derive(Default)]
struct Settings {
    profile: RefCell<Option<ProfileSettings>>,
    saved: RefCell<Vec<(String, String, Option<Value>)>>,
}

impl SettingsSource for Settings {
    fn current(&self, _: &mut App) -> Result<Option<ProfileSettings>, String> {
        Ok(self.profile.borrow().clone())
    }
    fn save(&self, id: &str, key: &str, value: Option<Value>, _: &mut App) -> Result<(), String> {
        self.saved.borrow_mut().push((id.into(), key.into(), value));
        Ok(())
    }
}

#[derive(Default)]
struct Control {
    calls: RefCell<Vec<String>>,
}

impl AbandonedControl for Control {
    fn force_visible(&self, visible: bool, _: &mut App) -> Result<(), String> {
        self.calls.borrow_mut().push(format!("visible {visible}"));
        Ok(())
    }
    fn reset(&self, _: &mut App) -> Result<(), String> {
        self.calls.borrow_mut().push("reset".into());
        Ok(())
    }
}

type Added = (String, String, ActivityKind, String, i64, Option<String>);

#[derive(Default)]
struct Diary {
    profiles: bool,
    fail: RefCell<bool>,
    added: RefCell<Vec<Added>>,
}

const UNUSED: &str = "이 테스트에서 쓰지 않음";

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
    fn day(&self, _: &str, _: &ProfileFilter) -> Result<DiaryData, String> {
        Err(UNUSED.into())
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
        amount: i64,
        profile: Option<&str>,
    ) -> Result<i64, String> {
        if *self.fail.borrow() {
            return Err("일지 저장 실패: 테스트".into());
        }
        self.added.borrow_mut().push((
            date.into(),
            time.into(),
            kind,
            content.into(),
            amount,
            profile.map(String::from),
        ));
        Ok(self.added.borrow().len() as i64)
    }
    fn remove_activity(&self, _: i64) -> Result<bool, String> {
        Err(UNUSED.into())
    }
}

struct Fakes {
    settings: Rc<Settings>,
    control: Rc<Control>,
    diary: Rc<Diary>,
}

fn setup(cx: &mut TestAppContext, values: Option<Map<String, Value>>, profiles: bool) -> Fakes {
    let settings = Rc::new(Settings::default());
    *settings.profile.borrow_mut() = values.map(|values| ProfileSettings {
        id: "p1".into(),
        name: "본캐".into(),
        values,
    });
    let control = Rc::new(Control::default());
    let diary = Rc::new(Diary {
        profiles,
        ..Default::default()
    });
    let (s, c, d) = (settings.clone(), control.clone(), diary.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        cx.set_global(SettingsSourceHandle(s));
        cx.set_global(AbandonedControlHandle(c));
        cx.set_global(DiarySourceHandle(d));
    });
    Fakes {
        settings,
        control,
        diary,
    }
}

fn set_model(cx: &mut TestAppContext, f: impl FnOnce(&mut RecordingModel)) {
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            f(m);
            cx.notify();
        })
    });
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<MagicStoneView>, Entity<MagicStoneView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1300.), px(5000.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| MagicStoneView::with_local(window, cx, Rc::new(FixedOffset(540))))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<MagicStoneView>, ids: &[&str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            crate::widgets::testing::click(window, SharedString::from(id.to_string()), cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: WindowHandle<MagicStoneView>, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn type_count(
    cx: &mut TestAppContext,
    handle: WindowHandle<MagicStoneView>,
    view: &Entity<MagicStoneView>,
    index: usize,
    text: &str,
) {
    let state: Entity<InputState> = view.read_with(cx, |v, _| v.counts[index].clone());
    let text = text.to_string();
    cx.update_window(handle.into(), |_, window, cx| {
        state.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            cx.emit(InputEvent::Change);
        });
        window.render_frame(cx);
    })
    .unwrap();
}

fn counts(cx: &mut TestAppContext, view: &Entity<MagicStoneView>) -> Vec<String> {
    view.read_with(cx, |v, cx| {
        v.counts
            .iter()
            .map(|s| s.read(cx).value().to_string())
            .collect()
    })
}

fn session_state() -> Value {
    json!({
        "profit": -45_000_000, "isActive": true, "isEnabled": false,
        "stoneGains": {"하급": 7, "중급": 11, "상급": 9}, "stoneLosses": {"하급": 9, "최상급": 4},
        "totalFee": 5_000_000, "unassignedFee": 2_000_000, "nuEncounters": 2,
        "regionDetails": {"얼음 골짜기": {"count": 9, "totalFee": 120_000_000,
            "stoneGains": {"하급": 7, "중급": 11, "상급": 9}, "stoneLosses": {"최상급": 4}, "nuEncounters": 1}}
    })
}

#[gpui_kit::test]
fn shows_session_and_fills_inputs(cx: &mut TestAppContext) {
    setup(cx, None, false);
    let (handle, view) = open(cx);
    assert!(!visible(cx, handle, "session-totals"));
    assert!(visible(cx, handle, "session-regions"));

    set_model(cx, |m| {
        m.field.abandoned = abandoned_state_from(&session_state())
    });
    assert!(visible(cx, handle, "session-totals"));
    assert!(visible(cx, handle, "session-nu"));
    assert!(visible(cx, handle, "stone-최상급"));
    view.read_with(cx, |v, cx| {
        let s = tw_core::tools::magic_stone::session(&v.state(cx));
        assert_eq!(s.regions[0].summary, "9회 (누 1회) | -1억 2000만");
        assert_eq!(s.fee, "-500만 (미귀속 -200만)");
        assert_eq!(s.profit, "-4500만");
    });

    type_count(cx, handle, &view, 0, "2");
    click(cx, handle, &["fill-from-session"]);
    assert_eq!(counts(cx, &view), vec!["2", "", "11", "9", ""]);
    view.read_with(cx, |v, cx| {
        let t = v.totals(cx);
        assert_eq!(t.pouches_text(), "1,012");
        assert_eq!(t.seed_formatted(), "5억 600만 시드");
    });
}

#[gpui_kit::test]
fn overlay_switch_and_auto_hide_save_profile_settings(cx: &mut TestAppContext) {
    let mut values = Map::new();
    values.insert("abandonedAutoHideMinutes".into(), json!(15));
    let fakes = setup(cx, Some(values), false);
    let (handle, view) = open(cx);
    view.read_with(cx, |v, _| assert_eq!(v.auto_hide, 15));
    click(cx, handle, &["autohide-5", "overlay-toggle"]);
    view.read_with(cx, |v, _| assert_eq!(v.auto_hide, 5));
    assert_eq!(
        *fakes.settings.saved.borrow(),
        vec![
            (
                "p1".to_string(),
                "abandonedAutoHideMinutes".to_string(),
                Some(json!(5))
            ),
            (
                "p1".to_string(),
                "abandonedEnabled".to_string(),
                Some(json!(true))
            ),
        ]
    );
    assert!(!visible(cx, handle, "message"));

    // 프로필이 없으면 바꾸지 않고 알린다.
    *fakes.settings.profile.borrow_mut() = None;
    click(cx, handle, &["autohide-20"]);
    view.read_with(cx, |v, _| assert_eq!(v.auto_hide, 5));
    assert!(visible(cx, handle, "message"));
}

#[gpui_kit::test]
fn show_hide_and_confirmed_reset(cx: &mut TestAppContext) {
    let fakes = setup(cx, None, false);
    let (handle, _view) = open(cx);
    click(cx, handle, &["force-show", "hide-now", "reset-session"]);
    assert!(visible(cx, handle, "dialog"));
    click(cx, handle, &["dialog-cancel"]);
    assert!(!visible(cx, handle, "dialog"));
    assert_eq!(
        *fakes.control.calls.borrow(),
        vec!["visible true", "visible false"]
    );
    click(cx, handle, &["reset-session", "dialog-ok"]);
    assert!(!visible(cx, handle, "dialog"));
    assert_eq!(fakes.control.calls.borrow().last().unwrap(), "reset");
}

#[gpui_kit::test]
fn records_revenue_to_chosen_profile(cx: &mut TestAppContext) {
    let fakes = setup(cx, None, true);
    set_model(cx, |m| {
        m.profiles = vec![
            ProfileRow {
                id: "p1".into(),
                name: "본캐".into(),
                server: Some(7),
            },
            ProfileRow {
                id: "p2".into(),
                name: "부캐".into(),
                server: None,
            },
            ProfileRow {
                id: "p3".into(),
                name: "창고".into(),
                server: Some(16),
            },
        ];
        m.active = Some("p1".into());
        m.selection_required = false;
    });
    let (handle, view) = open(cx);
    let revision = cx.update(|cx| RecordingModel::global(cx).read(cx).diary_revision);

    // 0이면 기록하지 않는다.
    click(cx, handle, &["save-diary"]);
    assert!(fakes.diary.added.borrow().is_empty());

    type_count(cx, handle, &view, 3, "3");
    // 서버가 없는 프로필은 고를 수 없다.
    click(cx, handle, &["target-1"]);
    view.read_with(cx, |v, cx| assert_eq!(v.target(cx).as_deref(), Some("p1")));
    click(cx, handle, &["target-2", "save-diary"]);
    {
        let added = fakes.diary.added.borrow();
        assert_eq!(added.len(), 1);
        let (date, time, kind, content, amount, profile) = &added[0];
        assert_eq!(date.len(), 10);
        assert_eq!(time.len(), 8);
        assert_eq!(*kind, ActivityKind::Calc);
        assert_eq!(content, "💰 마정석 교환: 300개 (1억 5000만 시드)");
        assert_eq!(*amount, 150_000_000);
        assert_eq!(profile.as_deref(), Some("p3"));
    }
    view.read_with(cx, |v, _| assert_eq!(v.save_state, SaveState::Done));
    assert_eq!(
        cx.update(|cx| RecordingModel::global(cx).read(cx).diary_revision),
        revision + 1
    );
    // 완료 표시 중 다시 눌러도 한 건이다.
    click(cx, handle, &["save-diary"]);
    assert_eq!(fakes.diary.added.borrow().len(), 1);
    cx.executor().advance_clock(Duration::from_secs(2));
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert_eq!(v.save_state, SaveState::Idle));
    assert_eq!(counts(cx, &view)[3], "3", "기록 뒤에도 입력은 그대로");

    *fakes.diary.fail.borrow_mut() = true;
    click(cx, handle, &["save-diary"]);
    view.read_with(cx, |v, _| assert_eq!(v.save_state, SaveState::Failed));
    assert!(visible(cx, handle, "message"));
    *fakes.diary.fail.borrow_mut() = false;
    click(cx, handle, &["save-diary"]);
    assert_eq!(
        fakes.diary.added.borrow().len(),
        2,
        "실패 뒤 다시 시도할 수 있다"
    );
}

#[test]
fn position_reads_like_parse_int() {
    use super::leading_int;
    assert_eq!(leading_int("200"), 200);
    assert_eq!(leading_int(" -15px"), -15);
    assert_eq!(leading_int("abc"), 0);
    assert_eq!(leading_int(""), 0);
}

/// 기존 숫자 칸 ↑↓ 범위 (개수 `min=0`, HUD 위치 `min=-3000 max=3000`)
#[gpui_kit::test]
fn number_fields_step_like_the_original(cx: &mut TestAppContext) {
    let _f = setup(cx, None, false);
    let (_, view) = open(cx);
    view.read_with(cx, |v, cx| {
        for s in &v.counts {
            assert_eq!(
                crate::widgets::number_keys::range_of(s, cx),
                Some(crate::widgets::number_keys::Range::new(Some(0.), None, 1.0))
            );
        }
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.pos_left, cx),
            Some(crate::widgets::number_keys::Range::new(
                Some(-3000.),
                Some(3000.),
                1.0
            ))
        );
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.pos_bottom, cx),
            Some(crate::widgets::number_keys::Range::new(
                Some(-3000.),
                Some(3000.),
                1.0
            ))
        );
    });
}
