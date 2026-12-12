//! 알람 이력 창 GPUI 테스트 (메모리 저장소).

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, ElementId, Entity, TestAppContext};
use tw_core::launcher::MenuAction;

use super::{AlarmHistorySource, AlarmHistorySourceHandle, AlarmHistoryView, AlarmItem, ID};
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::recording::{self, RecordingModel};
use crate::window_registry::WindowRegistry;

#[derive(Default)]
struct Memory {
    items: RefCell<Vec<AlarmItem>>,
    fail: RefCell<bool>,
    queries: RefCell<Vec<(i64, Option<String>)>>,
}

const KNOWN: [&str; 5] = ["boss", "custom", "word", "wave", "buff"];

impl AlarmHistorySource for Memory {
    fn logs(&self, limit: i64, kind: Option<&str>) -> Result<Vec<AlarmItem>, String> {
        self.queries
            .borrow_mut()
            .push((limit, kind.map(String::from)));
        if *self.fail.borrow() {
            return Err("읽기 실패".into());
        }
        Ok(self
            .items
            .borrow()
            .iter()
            .filter(|i| match kind {
                None => true,
                Some("etc") => !KNOWN.contains(&i.kind.as_str()),
                Some(k) => i.kind == k,
            })
            .take(limit as usize)
            .cloned()
            .collect())
    }
    fn clear(&self) -> bool {
        self.items.borrow_mut().clear();
        true
    }
}

fn item(id: i64, kind: &str, message: &str, missed: bool) -> AlarmItem {
    AlarmItem {
        id,
        kind: kind.into(),
        message: message.into(),
        recorded_at: 1_796_774_400_000,
        scheduled_at: 1_796_774_400_000 - 3_600_000,
        missed,
    }
}

fn setup(cx: &mut TestAppContext, items: Vec<AlarmItem>) -> Rc<Memory> {
    let memory = Rc::new(Memory::default());
    *memory.items.borrow_mut() = items;
    let m = memory.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(AlarmHistorySourceHandle(m));
    });
    memory
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<AlarmHistoryView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<AlarmHistoryView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("알림 기록 창")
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

fn ids(cx: &mut TestAppContext, view: &Entity<AlarmHistoryView>) -> Vec<i64> {
    view.read_with(cx, |v, _| v.items.iter().map(|i| i.id).collect())
}

#[gpui_kit::test]
fn empty_history(cx: &mut TestAppContext) {
    setup(cx, Vec::new());
    assert_eq!(
        menu_target(MenuAction::ToggleAlarmHistory),
        Target::Feature(ID)
    );
    let (h, view) = open(cx);
    assert!(has(cx, h, "empty"));
    assert!(!has(cx, h, "show-all"));
    // 기록이 없으면 전체 삭제는 확인 창을 띄우지 않는다
    click(cx, h, "clear");
    assert!(!has(cx, h, "confirm"));
    assert!(view.read_with(cx, |v, _| !v.has_any));
}

#[gpui_kit::test]
fn filters_and_missed_line(cx: &mut TestAppContext) {
    let memory = setup(
        cx,
        vec![
            item(3, "boss", "[21:00] [골모답] 5분 전", false),
            item(2, "custom", "[2026-12-09 08:00] 일퀘", true),
            item(1, "loot", "옛 기록", false),
        ],
    );
    let (h, view) = open(cx);
    assert_eq!(ids(cx, &view), [3, 2, 1]);
    assert_eq!(memory.queries.borrow()[0], (200, None));
    assert!(has(cx, h, ("missed", 1usize)));
    assert!(!has(cx, h, ("missed", 0usize)));

    click(cx, h, "filter");
    assert!(has(cx, h, "filter-popup"));
    click(cx, h, "filter-etc");
    assert!(!has(cx, h, "filter-popup"));
    assert_eq!(ids(cx, &view), [1]);
    assert_eq!(
        memory.queries.borrow().last().cloned(),
        Some((1, None)),
        "종류를 고르면 기록이 있는지도 따로 본다"
    );

    click(cx, h, "filter");
    click(cx, h, "filter-wave");
    assert!(ids(cx, &view).is_empty());
    assert!(has(cx, h, "show-all"));
    click(cx, h, "show-all");
    assert_eq!(view.read_with(cx, |v, _| v.filter), "all");
    assert_eq!(ids(cx, &view).len(), 3);

    // 엔진이 알람을 남기면 다시 읽는다
    memory
        .items
        .borrow_mut()
        .insert(0, item(4, "word", "[지정 단어] 지원", false));
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.alarm_revision += 1;
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(ids(cx, &view), [4, 3, 2, 1]);

    // 읽기 실패 안내, 다시 읽으면 사라진다
    *memory.fail.borrow_mut() = true;
    view.update(cx, |v, cx| v.refresh(cx));
    assert!(has(cx, h, "status"));
    *memory.fail.borrow_mut() = false;
    view.update(cx, |v, cx| v.refresh(cx));
    assert!(!has(cx, h, "status"));
}

#[gpui_kit::test]
fn clear_with_confirm_and_escape(cx: &mut TestAppContext) {
    let memory = setup(cx, vec![item(1, "buff", "버프", false)]);
    let (h, view) = open(cx);
    click(cx, h, "clear");
    assert!(has(cx, h, "confirm"));
    press(cx, h, "escape");
    assert!(!has(cx, h, "confirm"));
    assert_eq!(memory.items.borrow().len(), 1);
    click(cx, h, "clear");
    click(cx, h, "confirm-cancel");
    assert_eq!(memory.items.borrow().len(), 1);
    click(cx, h, "clear");
    click(cx, h, "confirm-ok");
    assert!(memory.items.borrow().is_empty());
    assert_eq!(
        view.read_with(cx, |v, _| v.status.as_ref().map(|s| s.to_string())),
        Some("기록을 삭제했습니다.".into())
    );
    assert!(has(cx, h, "empty"));
    // 목록 → 창 차례로 닫기
    click(cx, h, "filter");
    press(cx, h, "escape");
    assert!(!has(cx, h, "filter-popup"));
    press(cx, h, "escape");
    assert!(cx.update(|cx| !cx.global::<WindowRegistry>().is_open(ID)));
}
