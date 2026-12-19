//! 시간 측정 창 GPUI 테스트 (메모리 저장소).

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui_kit::component::input::InputEvent;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, ElementId, Entity, TestAppContext};
use tw_core::launcher::MenuAction;
use tw_core::local_time::{LocalOffset, to_local};
use tw_store::coefficient_storage::{LAST_KEY, PROFILES_KEY, buff_effects};
use tw_store::diary::{ProfileFilter, TimerRecord, TimerRecordInput};
use tw_store::stopwatch as calc;

use gpui_kit::component::input::InputState;

use super::{
    BUFFS_JSON, ID, MUTATE_FAILED, Mutation, NEED_PROFILE, NO_OWNER, NOT_FOUND, SAVE_FAILED,
    StopwatchModel, StopwatchSource, StopwatchSourceHandle, StopwatchView, check_deletable,
    is_running, mutate,
};
use crate::commands::{self, Command};
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::recording::RecordingModel;
use crate::recording::{self, ProfileRow};
use crate::tool_store::{MemoryToolStore, ToolStoreHandle};
use crate::window_registry::WindowRegistry;

#[derive(Default)]
struct Memory {
    rows: RefCell<Vec<TimerRecord>>,
    fail: Cell<bool>,
    queries: RefCell<Vec<ProfileFilter>>,
    sessions: RefCell<Vec<Option<String>>>,
    /// 도핑 프리셋을 읽을 수 있는 (살아 있는) 프로필
    owners: RefCell<Vec<String>>,
}

impl StopwatchSource for Memory {
    fn records(&self, filter: &ProfileFilter) -> Result<Vec<TimerRecord>, String> {
        self.queries.borrow_mut().push(filter.clone());
        let owners = self.owners.borrow();
        Ok(self
            .rows
            .borrow()
            .iter()
            .filter(|r| match filter {
                ProfileFilter::All => true,
                ProfileFilter::Unassigned => {
                    !r.profile_id.as_ref().is_some_and(|p| owners.contains(p))
                }
                ProfileFilter::Profile(id) => r.profile_id.as_ref() == Some(id),
            })
            .cloned()
            .collect())
    }
    fn add(
        &self,
        record: &TimerRecordInput,
        profile: &str,
        session: Option<&str>,
    ) -> Result<(), String> {
        if self.fail.get() {
            return Err("저장 실패".into());
        }
        let id = self.rows.borrow().len() as i64 + 1;
        self.rows
            .borrow_mut()
            .insert(0, row(id, record.clone(), Some(profile)));
        self.sessions.borrow_mut().push(session.map(String::from));
        Ok(())
    }
    fn record(&self, id: i64) -> Option<TimerRecord> {
        self.rows.borrow().iter().find(|r| r.id == id).cloned()
    }
    fn update_title(&self, id: i64, title: &str) -> bool {
        self.edit(id, |r| r.title = title.into())
    }
    fn update_series_core(&self, id: i64, record: &TimerRecordInput) -> bool {
        self.edit(id, |r| *r = record.clone())
    }
    fn delete(&self, id: i64) -> bool {
        let before = self.rows.borrow().len();
        self.rows.borrow_mut().retain(|r| r.id != id);
        before != self.rows.borrow().len()
    }
    fn owner_presets(&self, profile: &str) -> Result<Option<String>, String> {
        if self.owners.borrow().iter().any(|p| p == profile) {
            Ok(Some(r#"[{"id":"p9","buffIds":[]}]"#.into()))
        } else {
            Err("없음".into())
        }
    }
}

impl Memory {
    fn edit(&self, id: i64, f: impl FnOnce(&mut TimerRecordInput)) -> bool {
        if self.fail.get() {
            return false;
        }
        let mut rows = self.rows.borrow_mut();
        match rows.iter_mut().find(|r| r.id == id) {
            Some(r) => {
                f(&mut r.record);
                true
            }
            None => false,
        }
    }
}

fn row(id: i64, record: TimerRecordInput, profile: Option<&str>) -> TimerRecord {
    TimerRecord {
        id,
        record,
        title_is_null: false,
        profile_id: profile.map(String::from),
        record_uuid: None,
        record_device_id: None,
        record_session_id: None,
    }
}

struct Kst;
impl LocalOffset for Kst {
    fn offset_minutes(&self, _: i64) -> i32 {
        540
    }
}

const START: i64 = 1_796_774_400_000;

/// 계수 계산기 저장 값: 마지막으로 고른 `boss` 프리셋 (베기, 어비스)
fn tool_values() -> Vec<(&'static str, String)> {
    vec![
        (
            PROFILES_KEY,
            r#"{"default":{"name":"기본","data":{"currentType":"stab"}},"boss":{"name":"보스","data":{"currentType":"hack","mainCore":"abyss","stats":{"stab":"100","hack":"250","dex":"30"},"bonuses":{"coreAbyss":"12"}}}}"#.into(),
        ),
        (LAST_KEY, "boss".into()),
    ]
}

fn snapshot() -> TimerRecordInput {
    let values = tool_values();
    calc::capture(
        &|k| values.iter().find(|(x, _)| *x == k).map(|(_, v)| v.clone()),
        &buff_effects(BUFFS_JSON),
    )
}

struct Setup {
    memory: Rc<Memory>,
    clock: Rc<Cell<i64>>,
}

fn setup(cx: &mut TestAppContext) -> Setup {
    let memory = Rc::new(Memory::default());
    *memory.owners.borrow_mut() = vec!["p1".into(), "p2".into(), "p3".into()];
    let tools = Rc::new(MemoryToolStore::default());
    for (k, v) in tool_values() {
        tools.values.borrow_mut().insert(k.into(), v);
    }
    let clock = Rc::new(Cell::new(START));
    let (m, c) = (memory.clone(), clock.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(StopwatchSourceHandle(m));
        cx.set_global(ToolStoreHandle(tools));
        StopwatchModel::global(cx).update(cx, |s, _| {
            s.clock = Rc::new(move || c.get());
            s.local = Rc::new(Kst);
        });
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
                ProfileRow {
                    id: "p3".into(),
                    name: "".into(),
                    server: None,
                },
            ];
            m.active = None;
            m.selection_required = true;
            cx.notify();
        });
    });
    Setup { memory, clock }
}

fn activate(cx: &mut TestAppContext, id: Option<&str>) {
    let id = id.map(String::from);
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.selection_required = id.is_none();
            m.active = id;
            cx.notify();
        })
    });
    cx.run_until_parked();
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<StopwatchView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<StopwatchView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("시간 측정 창")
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

fn running(cx: &mut TestAppContext, id: &str) -> bool {
    cx.update(|cx| is_running(id, cx))
}

fn error(cx: &mut TestAppContext, view: &Entity<StopwatchView>) -> Option<String> {
    view.read_with(cx, |v, _| v.error.as_ref().map(|e| e.to_string()))
}

fn is_open(cx: &mut TestAppContext) -> bool {
    cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID))
}

fn editor(cx: &mut TestAppContext, view: &Entity<StopwatchView>) -> Entity<InputState> {
    view.read_with(cx, |v, _| v.editing.as_ref().unwrap().1.clone())
}

#[gpui_kit::test]
fn measures_per_profile(cx: &mut TestAppContext) {
    let s = setup(cx);
    assert_eq!(
        menu_target(MenuAction::ToggleStopwatch),
        Target::Feature(ID)
    );
    let (h, view) = open(cx);
    // 프로필을 고르기 전에는 측정하지 않는다
    click(cx, h, "timer-btn");
    assert_eq!(error(cx, &view).as_deref(), Some(NEED_PROFILE));
    // 이름·서버가 없는 프로필도 측정하지 않는다
    activate(cx, Some("p3"));
    click(cx, h, "timer-btn");
    assert!(!running(cx, "p3"));

    activate(cx, Some("p1"));
    click(cx, h, "timer-btn");
    assert!(running(cx, "p1"));
    assert_eq!(error(cx, &view), None);
    // 다른 프로필로 바꿔도 원래 측정은 이어진다. 그 프로필은 따로 측정한다(단축키).
    activate(cx, Some("p2"));
    assert!(running(cx, "p1"));
    assert!(!running(cx, "p2"));
    s.clock.set(START + 5_000);
    cx.update(|cx| commands::run(Command::ToggleStopwatch, cx));
    assert!(running(cx, "p2"));
    // 측정 중인 프로필은 지울 수 없다
    assert!(cx.update(|cx| check_deletable("p2", cx)).is_err());
    assert!(cx.update(|cx| check_deletable("p3", cx)).is_ok());

    // 원래 프로필로 돌아와 끝내면 그 프로필에 한 번 저장한다
    activate(cx, Some("p1"));
    s.clock.set(START + 754_329);
    click(cx, h, "timer-btn");
    assert!(!running(cx, "p1"));
    let saved = s.memory.rows.borrow()[0].clone();
    assert_eq!(saved.profile_id.as_deref(), Some("p1"));
    assert_eq!(saved.record.duration, 754_329);
    assert_eq!(
        saved.record.date,
        to_local(&Kst, START + 754_329).date_key()
    );
    assert_eq!(saved.record.title, "");
    assert_eq!(
        (
            saved.record.series.as_str(),
            saved.record.core_master.as_str()
        ),
        ("hack", "abyss")
    );
    assert!(
        saved
            .record
            .raw_profile_data
            .contains(r#""stopwatchPlayProfileId":"p1","stopwatchPlayProfileName":"본캐""#)
    );
    // 계수 계산기 저장 값으로 셈한 계수
    assert_eq!(saved.record.coefficient, snapshot().coefficient);
    assert!(saved.record.coefficient > 0.);
    // 창은 현재 프로필 기록을 다시 읽었다
    assert_eq!(view.read_with(cx, |v, _| v.records.len()), 1);
    assert!(has(cx, h, ("row", 0usize)));

    // 저장에 실패하면 측정은 이어진다. 다시 끝내면 저장한다.
    activate(cx, Some("p2"));
    s.memory.fail.set(true);
    s.clock.set(START + 65_000);
    click(cx, h, "timer-btn");
    assert!(running(cx, "p2"));
    assert_eq!(error(cx, &view).as_deref(), Some(SAVE_FAILED));
    s.memory.fail.set(false);
    click(cx, h, "timer-btn");
    assert!(!running(cx, "p2"));
    assert_eq!(s.memory.rows.borrow()[0].record.duration, 60_000);
    assert_eq!(s.memory.rows.borrow()[0].profile_id.as_deref(), Some("p2"));
    assert_eq!(s.memory.sessions.borrow().len(), 2);
    // 창을 닫아도 측정은 이어진다
    click(cx, h, "timer-btn");
    press(cx, h, "escape");
    assert!(!is_open(cx));
    assert!(running(cx, "p2"));
}

#[gpui_kit::test]
fn edits_records(cx: &mut TestAppContext) {
    let s = setup(cx);
    let effects = buff_effects(BUFFS_JSON);
    let mut base = snapshot();
    base.date = "2026-12-08".into();
    base.duration = 61_230;
    let mut old = base.clone();
    // 당시 도핑 효과가 없는 예전 기록 (직접 만든 프리셋)
    old.raw_profile_data = r#"{"currentType":"stab","buffPreset":"p9"}"#.into();
    *s.memory.rows.borrow_mut() = vec![
        row(1, base.clone(), Some("p1")),
        row(2, old.clone(), Some("gone")),
        row(3, base.clone(), None),
    ];
    activate(cx, Some("p1"));
    let (h, view) = open(cx);
    assert_eq!(view.read_with(cx, |v, _| v.records.len()), 1);
    assert!(!has(cx, h, "empty"));

    // 제목: 연필로 열고 Enter로 저장(앞뒤 공백 제거)
    click(cx, h, ("edit", 0usize));
    let input = editor(cx, &view);
    cx.update_window(h, |_, window, cx| {
        input.update(cx, |st, cx| {
            st.set_value("  보스 클리어  ", window, cx);
            cx.emit(InputEvent::PressEnter {
                secondary: false,
                shift: false,
            });
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(s.memory.rows.borrow()[0].record.title, "보스 클리어");
    assert!(view.read_with(cx, |v, _| v.editing.is_none()));
    // Esc는 고치기만 취소한다
    click(cx, h, ("edit", 0usize));
    let input = editor(cx, &view);
    cx.update_window(h, |_, window, cx| {
        input.update(cx, |st, cx| st.set_value("버림", window, cx));
    })
    .unwrap();
    press(cx, h, "escape");
    assert!(view.read_with(cx, |v, _| v.editing.is_none()));
    assert_eq!(s.memory.rows.borrow()[0].record.title, "보스 클리어");
    assert!(is_open(cx));

    // 계열을 바꾸면 남은 값으로 다시 셈한다
    click(cx, h, ("series", 0usize));
    assert!(has(cx, h, "series-0-popup"));
    click(cx, h, "series-0-3");
    let r = s.memory.rows.borrow()[0].record.clone();
    let expect = calc::recalculated(&base, Some("magatk"), None, None, &effects).unwrap();
    assert_eq!(
        (r.series.as_str(), r.coefficient),
        ("magatk", expect.coefficient)
    );
    assert!(!has(cx, h, "series-0-popup"));
    click(cx, h, ("core", 0usize));
    click(cx, h, "core-0-4");
    assert_eq!(s.memory.rows.borrow()[0].record.core_master, "none");

    // 상세 스탯
    click(cx, h, ("detail-btn", 0usize));
    assert!(has(cx, h, ("detail", 0usize)));
    click(cx, h, ("detail-btn", 0usize));
    assert!(!has(cx, h, ("detail", 0usize)));

    // 기록 보기: 미배정 기록 (지워진 주인 + 주인 없음)
    click(cx, h, "filter");
    click(cx, h, ("filter-opt", 2usize));
    assert_eq!(
        s.memory.queries.borrow().last(),
        Some(&ProfileFilter::Unassigned)
    );
    assert_eq!(view.read_with(cx, |v, _| v.records.len()), 2);
    // 주인이 지워진 예전 기록은 도핑을 몰라 다시 셈하지 않는다
    click(cx, h, ("core", 0usize));
    click(cx, h, "core-0-0");
    assert_eq!(error(cx, &view).as_deref(), Some(NO_OWNER));
    assert_eq!(
        s.memory.rows.borrow()[1].record.core_master,
        old.core_master
    );
    // 주인 없는 기록은 다시 셈한다
    click(cx, h, ("series", 1usize));
    click(cx, h, "series-1-5");
    assert_eq!(s.memory.rows.borrow()[2].record.series, "magdef");
    assert_eq!(error(cx, &view), None);

    // 삭제는 확인을 거친다
    click(cx, h, ("delete", 1usize));
    assert!(has(cx, h, "confirm"));
    click(cx, h, "confirm-cancel");
    assert_eq!(s.memory.rows.borrow().len(), 3);
    click(cx, h, ("delete", 1usize));
    click(cx, h, "confirm-ok");
    assert_eq!(s.memory.rows.borrow().len(), 2);
    assert!(s.memory.rows.borrow().iter().all(|r| r.id != 3));
    assert_eq!(view.read_with(cx, |v, _| v.records.len()), 1);

    // 모든 프로필
    click(cx, h, "filter");
    click(cx, h, ("filter-opt", 1usize));
    assert_eq!(view.read_with(cx, |v, _| v.records.len()), 2);
    // 안내·창 닫기
    click(cx, h, "guide-toggle");
    assert!(has(cx, h, "guide"));
    press(cx, h, "escape");
    assert!(!is_open(cx));
}

#[gpui_kit::test]
fn title_saves_on_blur_and_limits(cx: &mut TestAppContext) {
    let s = setup(cx);
    let mut r = snapshot();
    r.title = "원래".into();
    *s.memory.rows.borrow_mut() = vec![row(7, r, Some("p1"))];
    activate(cx, Some("p1"));
    let (h, view) = open(cx);
    click(cx, h, ("edit", 0usize));
    let input = editor(cx, &view);
    let long = "가".repeat(310);
    cx.update_window(h, |_, window, cx| {
        input.update(cx, |st, cx| {
            st.set_value(long, window, cx);
            cx.emit(InputEvent::Blur);
        });
    })
    .unwrap();
    cx.run_until_parked();
    assert_eq!(
        s.memory.rows.borrow()[0].record.title.chars().count(),
        tw_core::stopwatch::TITLE_MAX
    );
    // 화면에서 제목 저장에 실패하면 입력을 남기고 안내한다 (기존 `saveTitle`의 catch)
    s.memory.fail.set(true);
    click(cx, h, ("edit", 0usize));
    let input = editor(cx, &view);
    cx.update_window(h, |_, window, cx| {
        input.update(cx, |st, cx| {
            st.set_value("새 제목", window, cx);
            cx.emit(InputEvent::PressEnter {
                secondary: false,
                shift: false,
            });
        });
    })
    .unwrap();
    cx.run_until_parked();
    let (still, error) = cx.update(|cx| {
        let v = view.read(cx);
        (
            v.editing
                .as_ref()
                .map(|(_, i)| i.read(cx).value().to_string()),
            v.error.clone(),
        )
    });
    assert_eq!(still.as_deref(), Some("새 제목"));
    assert_eq!(error.as_deref(), Some(super::TITLE_FAILED));
    // 남은 입력이 있으면 다시 고치기를 눌러도 새로 시작하지 않고 그 칸으로 돌아간다
    // (기존 `activeTitleEdit.input.focus()`)
    let first = view
        .read_with(cx, |v, _| v.editing.as_ref().map(|(id, _)| *id))
        .unwrap();
    cx.update_window(h, |_, window, cx| {
        view.update(cx, |v, cx| v.begin_edit(first, window, cx));
    })
    .unwrap();
    let text = cx.update(|cx| {
        let (_, i) = view.read(cx).editing.clone().unwrap();
        i.read(cx).value().to_string()
    });
    assert_eq!(text, "새 제목");
    // 저장 실패·없는 기록은 안내한다
    let result = cx.update(|cx| mutate(7, Mutation::Title("x".into()), cx));
    assert_eq!(result, Err(MUTATE_FAILED.to_string()));
    assert_eq!(
        cx.update(|cx| mutate(99, Mutation::Delete, cx)),
        Err(NOT_FOUND.to_string())
    );
}

#[gpui_kit::test]
fn game_hud_follows_measurement(cx: &mut TestAppContext) {
    use super::hud::{HUD_ID, state};
    use tw_core::stopwatch::HudState;
    let s = setup(cx);
    cx.update(crate::game_model::GameModel::init);
    let hud_open = |cx: &mut TestAppContext| {
        cx.update(features::sync_overlays);
        cx.run_until_parked();
        cx.update(|cx| cx.global::<WindowRegistry>().is_open(HUD_ID))
    };
    activate(cx, Some("p1"));
    assert!(!hud_open(cx));
    cx.update(super::toggle).unwrap();
    assert!(hud_open(cx));
    s.clock.set(START + 65_230);
    assert_eq!(
        cx.update(|cx| state(cx)),
        Some((HudState::Running { elapsed: 65_230 }, "본캐".into()))
    );
    // 다른 프로필로 바꾸면 그 프로필 상태(측정 없음)를 따른다
    activate(cx, Some("p2"));
    assert!(!hud_open(cx));
    activate(cx, None);
    assert!(!hud_open(cx));
    activate(cx, Some("p1"));
    assert!(hud_open(cx));
    // 끝내면 10초 동안 멈춘 시간과 HOLDING을 보인다
    cx.update(super::toggle).unwrap();
    s.clock.set(START + 65_230 + 9_001);
    let (hold, _) = cx.update(|cx| state(cx)).unwrap();
    assert_eq!(hold.time_text(), "01:05.23");
    assert_eq!(hold.holding_text().as_deref(), Some("HOLDING (1s)"));
    assert!(hud_open(cx));
    // 0.4초 동안 사라진 뒤 창을 닫는다
    s.clock.set(START + 65_230 + 10_399);
    assert!(hud_open(cx));
    s.clock.set(START + 65_230 + 10_400);
    assert!(!hud_open(cx));
}

/// 기존 `profileFilter.disabled = !!activeTitleEdit`: 제목을 고치는 동안 목록 고르기 칸이 열리지 않는다.
#[gpui_kit::test]
fn filter_is_locked_while_editing_a_title(cx: &mut TestAppContext) {
    let s = setup(cx);
    *s.memory.rows.borrow_mut() = vec![row(7, snapshot(), Some("p1"))];
    activate(cx, Some("p1"));
    let (h, view) = open(cx);
    // 고치지 않을 때는 열린다
    click(cx, h, "filter");
    let shown = |cx: &mut TestAppContext| {
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            window.try_find("filter-popup").is_some()
        })
        .unwrap()
    };
    assert!(shown(cx));
    click(cx, h, "filter");
    assert!(!shown(cx));
    click(cx, h, ("edit", 0usize));
    assert!(view.read_with(cx, |v, _| v.editing.is_some()));
    click(cx, h, "filter");
    assert!(!shown(cx));
}
