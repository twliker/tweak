//! 에타 계산기 창 GPUI 테스트 (메모리 저장소).

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, SharedString, TestAppContext, WindowHandle};
use tw_core::launcher::MenuAction;

use super::{EtaCalcView, ID, KEY};
use crate::launcher_board::{Target, menu_target};
use crate::tool_store::{MemoryToolStore, ToolStoreHandle};

type Handle = WindowHandle<EtaCalcView>;

fn open(
    cx: &mut TestAppContext,
    saved: Option<&str>,
) -> (Rc<MemoryToolStore>, Handle, Entity<EtaCalcView>) {
    let store = Rc::new(MemoryToolStore::default());
    if let Some(raw) = saved {
        store.values.borrow_mut().insert(KEY.into(), raw.into());
    }
    let global = store.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::recording::init_without_engine(cx);
        cx.set_global(ToolStoreHandle(global));
    });
    let handle = cx.update(|cx| {
        cx.open_window(Default::default(), |window, cx| {
            cx.new(|cx| EtaCalcView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (store, handle, view)
}

fn type_into(
    cx: &mut TestAppContext,
    handle: Handle,
    view: &Entity<EtaCalcView>,
    pick: impl Fn(&EtaCalcView) -> Entity<InputState>,
    text: &str,
) {
    let state = view.read_with(cx, |v, _| pick(v));
    let text = text.to_string();
    cx.update_window(handle.into(), |_, window, cx| {
        state.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            cx.emit(InputEvent::Change);
        });
    })
    .unwrap();
}

fn click(cx: &mut TestAppContext, handle: Handle, id: &'static str) {
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.render_frame(cx);
    })
    .unwrap();
}

fn shown(cx: &mut TestAppContext, handle: Handle, id: &'static str) -> bool {
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.try_find(SharedString::from(id)).is_some()
    })
    .unwrap()
}

fn days(cx: &mut TestAppContext, view: &Entity<EtaCalcView>) -> Option<u64> {
    view.read_with(cx, |v, cx| v.plan(cx).unwrap().days)
}

#[gpui_kit::test]
fn inputs_recalculate_and_save(cx: &mut TestAppContext) {
    let (store, handle, view) = open(cx, None);
    assert_eq!(days(cx, &view), Some(663));
    assert!(shown(cx, handle, "need-lapis"));
    assert!(
        store.values.borrow().is_empty(),
        "열기만 하면 저장하지 않는다"
    );

    type_into(cx, handle, &view, |v| v.from.clone(), "21");
    click(cx, handle, "target-41");
    // 젬마 500개를 하루 4개씩
    assert_eq!(days(cx, &view), Some(125));
    assert!(!shown(cx, handle, "need-lapis"), "이 구간에 안 드는 재료");
    type_into(cx, handle, &view, |v| v.owned[2].clone(), "100");
    assert_eq!(days(cx, &view), Some(100));
    click(cx, handle, "source-golgotha");
    assert_eq!(days(cx, &view), Some(67));

    let raw = store.values.borrow().get(KEY).cloned().unwrap();
    let saved = tw_core::tools::eta_calc::Form::parse(&raw);
    assert_eq!((saved.from, saved.to, saved.owned[2]), (21, 41, 100));
    assert!(saved.sources[2]);
}

#[gpui_kit::test]
fn restores_saved_values(cx: &mut TestAppContext) {
    let raw = r#"{"from":41,"to":61,"sources":["will"],"owned":{"genero":60}}"#;
    let (_, _, view) = open(cx, Some(raw));
    view.read_with(cx, |v, cx| {
        assert_eq!(v.from.read(cx).value().to_string(), "41");
        assert_eq!(v.to.read(cx).value().to_string(), "61");
        assert_eq!(v.owned[3].read(cx).value().to_string(), "60");
        assert_eq!(v.owned[2].read(cx).value().to_string(), "");
    });
    // 600 - 60을 하루 2개씩
    assert_eq!(days(cx, &view), Some(270));
}

#[gpui_kit::test]
fn wrong_levels_warn_and_are_not_saved(cx: &mut TestAppContext) {
    let (store, handle, view) = open(cx, None);
    type_into(cx, handle, &view, |v| v.from.clone(), "");
    assert!(shown(cx, handle, "warning"));
    type_into(cx, handle, &view, |v| v.from.clone(), "101");
    assert!(shown(cx, handle, "warning"));
    assert!(store.values.borrow().is_empty());
    type_into(cx, handle, &view, |v| v.from.clone(), "100");
    view.read_with(cx, |v, cx| {
        assert!(v.plan(cx).unwrap_err().contains("목표 레벨"));
    });
    type_into(cx, handle, &view, |v| v.from.clone(), "99");
    assert!(!shown(cx, handle, "warning"));
}

#[test]
fn menu_opens_this_window() {
    assert_eq!(
        menu_target(MenuAction::ToggleEtaCalculator),
        Target::Feature(ID)
    );
}
