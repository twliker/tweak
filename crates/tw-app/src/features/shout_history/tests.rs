//! 외치기 히스토리 GPUI 테스트 (메모리 외치기 기록, 가짜 시계).

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::InputEvent;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, SharedString, TestAppContext};
use tw_core::launcher::MenuAction;
use tw_core::shout_history::{REFRESH_MS, SEARCH_DELAY_MS, Shout, TOAST_MS};

use super::{ID, ShoutHistoryView, ShoutSource, ShoutSourceHandle};
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::recording::{self, RecordingModel};
use crate::window_registry::WindowRegistry;

/// 메모리 기록: 받은 검색어를 남기고 내용·발신자에 들어 있는 것만 준다.
#[derive(Default)]
struct Memory {
    rows: RefCell<Vec<Shout>>,
    queries: RefCell<Vec<String>>,
}

impl ShoutSource for Memory {
    fn rows(&self, _: i64, query: &str, _: i64) -> Vec<Shout> {
        self.queries.borrow_mut().push(query.to_string());
        let q = query.trim();
        self.rows
            .borrow()
            .iter()
            .filter(|r| q.is_empty() || r.message.contains(q) || r.sender.contains(q))
            .cloned()
            .collect()
    }
}

fn shout(sender: &str, message: &str, kind: Option<&str>) -> Shout {
    Shout {
        timestamp: 1_796_774_405,
        sender: sender.into(),
        message: message.into(),
        kind: kind.map(str::to_string),
    }
}

fn setup(cx: &mut TestAppContext, rows: Vec<Shout>) -> Rc<Memory> {
    let memory = Rc::new(Memory::default());
    *memory.rows.borrow_mut() = rows;
    let source = memory.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(ShoutSourceHandle(source));
    });
    memory
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<ShoutHistoryView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<ShoutHistoryView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("외치기 히스토리 창")
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>) {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.render_frame(cx);
    })
    .unwrap();
}

fn has(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<gpui_kit::ElementId>) -> bool {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn senders(cx: &mut TestAppContext, v: &Entity<ShoutHistoryView>) -> Vec<String> {
    cx.update(|cx| v.read(cx).rows.iter().map(|r| r.sender.clone()).collect())
}

fn type_search(cx: &mut TestAppContext, h: AnyWindowHandle, v: &Entity<ShoutHistoryView>, t: &str) {
    let state = cx.update(|cx| v.read(cx).search.clone());
    let t = t.to_string();
    cx.update_window(h, |_, window, cx| {
        state.update(cx, |s, cx| {
            s.set_value(t, window, cx);
            cx.emit(InputEvent::Change);
        })
    })
    .unwrap();
}

#[gpui_kit::test]
fn menu_opens_with_recent_shouts_and_chat_log_warning(cx: &mut TestAppContext) {
    assert_eq!(
        menu_target(MenuAction::ToggleShoutHistory),
        Target::Feature(ID)
    );
    setup(
        cx,
        vec![
            shout("가나", "엘소 팝니다", Some("free")),
            shout("다라", "삽니다", None),
        ],
    );
    // 채팅 로그 파일이 없는 폴더를 읽고 있으면 경고 띠를 보인다
    let dir = std::env::temp_dir().join(format!("tw-shout-chatlog-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let model = cx.update(|cx| RecordingModel::global(cx));
    let d = dir.clone();
    cx.update(|cx| model.update(cx, |m, _| m.chat_log_dir = Some(d)));
    let (h, v) = open(cx);
    assert_eq!(senders(cx, &v), ["가나", "다라"]);
    assert!(has(cx, h, ("shout", 0usize)));
    assert!(has(cx, h, ("shout", 1usize)));
    assert!(!has(cx, h, SharedString::from("empty")));
    assert!(has(cx, h, SharedString::from("chatlog-warning")));
    // 로그 파일이 생기면 다시 읽을 때 사라진다
    std::fs::write(dir.join("TWChatLog_2026_12_09.html"), "").unwrap();
    click(cx, h, SharedString::from("refresh"));
    assert!(!has(cx, h, SharedString::from("chatlog-warning")));
    std::fs::remove_dir_all(&dir).unwrap();
}

#[gpui_kit::test]
fn search_waits_then_reads_with_query(cx: &mut TestAppContext) {
    let memory = setup(
        cx,
        vec![
            shout("가나", "엘소 팝니다", Some("free")),
            shout("다라", "삽니다", Some("paid")),
        ],
    );
    let (h, v) = open(cx);
    type_search(cx, h, &v, "엘");
    type_search(cx, h, &v, "엘소");
    // 300ms 전에는 다시 읽지 않는다
    cx.executor()
        .advance_clock(Duration::from_millis(SEARCH_DELAY_MS - 50));
    assert_eq!(senders(cx, &v).len(), 2);
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
    assert_eq!(senders(cx, &v), ["가나"]);
    // 마지막 검색어로 한 번만 읽었다
    assert_eq!(memory.queries.borrow().last().unwrap(), "엘소");
    assert!(!memory.queries.borrow().iter().any(|q| q == "엘"));

    type_search(cx, h, &v, "없는말");
    cx.executor()
        .advance_clock(Duration::from_millis(SEARCH_DELAY_MS + 10));
    cx.run_until_parked();
    assert!(has(cx, h, SharedString::from("empty")));
}

#[gpui_kit::test]
fn kind_filters_hide_unchecked_kinds(cx: &mut TestAppContext) {
    setup(
        cx,
        vec![
            shout("무료", "a", Some("free")),
            shout("유료", "b", Some("paid")),
            shout("공지", "c", Some("notice")),
            shout("옛것", "d", None),
        ],
    );
    let (h, v) = open(cx);
    click(cx, h, ("kind", 0usize));
    click(cx, h, ("kind", 2usize));
    assert_eq!(senders(cx, &v), ["유료", "옛것"]);
    click(cx, h, ("kind", 0usize));
    assert_eq!(senders(cx, &v), ["무료", "유료", "옛것"]);
}

#[gpui_kit::test]
fn new_shouts_and_timer_reload(cx: &mut TestAppContext) {
    let memory = setup(cx, vec![shout("가나", "a", None)]);
    let (h, v) = open(cx);
    memory.rows.borrow_mut().insert(0, shout("새것", "b", None));
    // 새 외치기를 기록하면 바로 다시 읽는다
    let model = cx.update(|cx| RecordingModel::global(cx));
    cx.update(|cx| {
        model.update(cx, |m, cx| {
            m.shout_revision += 1;
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(senders(cx, &v), ["새것", "가나"]);
    // 1분마다 다시 읽고, 새로고침 단추도 다시 읽는다
    memory.rows.borrow_mut().clear();
    cx.executor()
        .advance_clock(Duration::from_millis(REFRESH_MS + 10));
    cx.run_until_parked();
    assert!(senders(cx, &v).is_empty());
    memory.rows.borrow_mut().push(shout("다시", "c", None));
    click(cx, h, SharedString::from("refresh"));
    assert_eq!(senders(cx, &v), ["다시"]);
}

#[gpui_kit::test]
fn clicking_card_copies_sender_with_toast(cx: &mut TestAppContext) {
    setup(cx, vec![shout("가나다", "엘소 팝니다", None)]);
    let (h, _) = open(cx);
    click(cx, h, ("shout", 0usize));
    assert_eq!(
        cx.read_from_clipboard().and_then(|c| c.text()).as_deref(),
        Some("가나다")
    );
    assert!(has(cx, h, SharedString::from("copy-toast")));
    cx.executor()
        .advance_clock(Duration::from_millis(TOAST_MS + 10));
    cx.run_until_parked();
    assert!(!has(cx, h, SharedString::from("copy-toast")));
}

#[gpui_kit::test]
fn escape_and_close_button_close_window(cx: &mut TestAppContext) {
    setup(cx, Vec::new());
    let (h, _) = open(cx);
    assert!(has(cx, h, SharedString::from("empty")));
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(!cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID)));
    let (h, _) = open(cx);
    click(cx, h, SharedString::from("close"));
    cx.run_until_parked();
    assert!(!cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID)));
}
