//! 재분배 시뮬레이터 창 GPUI 테스트 (메모리 저장소).

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AppContext as _, Entity, SharedString, TestAppContext, WindowHandle};
use tw_core::launcher::MenuAction;

use super::{ID, KEY, RedistributionView, Search};
use crate::launcher_board::{Target, menu_target};
use crate::tool_store::{MemoryToolStore, ToolStoreHandle};

type Handle = WindowHandle<RedistributionView>;

fn setup(cx: &mut TestAppContext) -> Rc<MemoryToolStore> {
    let store = Rc::new(MemoryToolStore::default());
    let global = store.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        crate::recording::init_without_engine(cx);
        cx.set_global(ToolStoreHandle(global));
    });
    store
}

fn open(cx: &mut TestAppContext) -> (Handle, Entity<RedistributionView>) {
    let handle = cx.update(|cx| {
        cx.open_window(Default::default(), |window, cx| {
            cx.new(|cx| RedistributionView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: Handle, ids: &[&str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            crate::widgets::testing::click(window, SharedString::from(id.to_string()), cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
}

fn set(cx: &mut TestAppContext, handle: Handle, state: Entity<InputState>, text: &str) {
    let text = text.to_string();
    cx.update_window(handle.into(), |_, window, cx| {
        state.update(cx, |s, cx| s.set_value(text, window, cx));
    })
    .unwrap();
}

#[gpui_kit::test]
fn levels_buys_undoes_and_restores(cx: &mut TestAppContext) {
    let store = setup(cx);
    let (handle, view) = open(cx);
    assert!(
        store.values.borrow().is_empty(),
        "열기만 하면 저장하지 않는다"
    );
    click(
        cx,
        handle,
        &["series-검계열", "level-10", "buy-HACK-10", "buy-HACK-10"],
    );
    view.read_with(cx, |v, _| {
        assert_eq!((v.state.level, v.state.points), (11, 5));
        assert_eq!((v.state.stats[0], v.state.stats[1]), (14, 23));
        assert_eq!(v.lines.len(), 3);
    });
    click(cx, handle, &["undo"]);
    view.read_with(cx, |v, _| assert_eq!(v.state.stats[1], 13));

    // 창을 다시 열면 이어 하고, 저장된 일도 되돌린다
    let (handle, view) = open(cx);
    view.read_with(cx, |v, _| {
        assert_eq!((v.state.level, v.state.stats[1]), (11, 13));
        assert_eq!(v.run.character().series[v.series].name, "검계열");
    });
    click(cx, handle, &["undo", "undo"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.state.level, 1);
        assert!(!v.can_undo());
    });
}

#[gpui_kit::test]
fn restart_and_character_change_can_be_undone(cx: &mut TestAppContext) {
    let store = setup(cx);
    let (handle, view) = open(cx);
    let level = view.read_with(cx, |v, _| v.level.clone());
    set(cx, handle, level.clone(), "100");
    click(cx, handle, &["level-to"]);
    view.read_with(cx, |v, _| assert_eq!(v.state.level, 100));
    // 지금보다 낮은 레벨은 알리고 그대로 둔다
    set(cx, handle, level, "50");
    click(cx, handle, &["level-to"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.state.level, 100);
        assert!(v.message.is_some());
    });
    click(cx, handle, &["restart"]);
    view.read_with(cx, |v, _| assert_eq!(v.state.level, 1));
    click(cx, handle, &["undo"]);
    view.read_with(cx, |v, _| assert_eq!(v.state.level, 100));

    click(cx, handle, &["character-티치엘"]);
    view.read_with(cx, |v, _| {
        assert_eq!(
            (v.run.character().name.as_str(), v.state.level),
            ("티치엘", 1)
        );
    });
    assert!(store.values.borrow()[KEY].contains("티치엘"));
    click(cx, handle, &["undo"]);
    view.read_with(cx, |v, _| {
        assert_eq!(
            (v.run.character().name.as_str(), v.state.level),
            ("루시안", 100)
        );
    });
}

#[gpui_kit::test]
fn random_rolls_survive_reopening_and_log_is_copied(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    click(
        cx,
        handle,
        &["percent-60", "way-random", "level-10", "level-10", "copy"],
    );
    let state = view.read_with(cx, |v, _| v.state.clone());
    let text = cx.read_from_clipboard().and_then(|c| c.text()).unwrap();
    assert!(
        text.starts_with("루시안 물리복합\n1→11레벨 공통계열 (변동 60%)"),
        "{text}"
    );
    let (_, view) = open(cx);
    view.read_with(cx, |v, _| {
        assert_eq!(v.state, state);
        assert!(v.random && v.percent == 60);
    });
}

fn type_goal(
    cx: &mut TestAppContext,
    handle: Handle,
    view: &Entity<RedistributionView>,
    stat: usize,
    text: &str,
) {
    let state = view.read_with(cx, |v, _| v.goals[stat].clone());
    set(cx, handle, state.clone(), text);
    state.update(cx, |_, cx| cx.emit(InputEvent::Change));
}

#[gpui_kit::test]
fn finds_a_goal_and_applies_it(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    click(cx, handle, &["goal-find"]);
    view.read_with(cx, |v, _| {
        assert!(v.message.is_some(), "목표가 없으면 알린다")
    });
    click(cx, handle, &["level-10"]);
    type_goal(cx, handle, &view, 0, "310");
    type_goal(cx, handle, &view, 1, "200");
    click(cx, handle, &["goal-find"]);
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let Search::Done(found) = &v.search else {
            panic!("찾지 못했다");
        };
        assert_eq!(found.short, 0);
        assert_eq!(v.state.level, 11, "보기만 하고 바꾸지 않는다");
    });
    click(cx, handle, &["goal-apply"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.state.level, 310);
        assert!(v.state.stats[0] >= 310 && v.state.stats[1] >= 200);
    });
    click(cx, handle, &["undo"]);
    view.read_with(cx, |v, _| assert_eq!(v.state.level, 11));
    // 조건을 바꾸면 결과를 버린다
    click(cx, handle, &["percent-60"]);
    view.read_with(cx, |v, _| assert!(matches!(v.search, Search::Idle)));

    let (_, view) = open(cx);
    view.read_with(cx, |v, cx| {
        assert_eq!(v.goals(cx)[..3], [Some(310), Some(200), None]);
    });
}

#[gpui_kit::test]
fn a_search_can_be_cancelled(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    type_goal(cx, handle, &view, 0, "310");
    view.update(cx, |v, cx| v.find(cx));
    let flag = view.read_with(cx, |v, _| match &v.search {
        Search::Running(r) => r.stop.clone(),
        _ => panic!("찾는 중이어야 한다"),
    });
    view.update(cx, |v, cx| v.cancel(cx));
    assert!(flag.load(std::sync::atomic::Ordering::Relaxed));
    cx.run_until_parked();
    click(cx, handle, &["level-1"]);
    view.read_with(cx, |v, _| assert!(matches!(v.search, Search::Idle)));
}

#[test]
fn menu_and_pictures() {
    assert_eq!(
        menu_target(MenuAction::ToggleRedistribution),
        Target::Feature(ID)
    );
    for c in tw_core::tools::redistribution::characters() {
        let icons = c
            .types
            .iter()
            .map(|t| &t.icon)
            .chain(c.series.iter().map(|s| &s.icon));
        for icon in icons {
            let rel = format!("img/{}", super::view::icon_file(icon));
            assert!(crate::assets::asset_file(&rel).is_some(), "{rel}");
        }
        let face = crate::features::pictures::character(&c.name);
        assert!(
            crate::features::pictures::picture(&face, 1., 1.).is_some(),
            "{face}"
        );
    }
}
