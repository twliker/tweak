//! 트레이 메뉴 테스트 (자리 계산과 조작).

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AppContext as _, ElementId, Entity, TestAppContext, WindowHandle};
use tw_core::Rect;

use super::{
    GAP, HOVER_DELAY, MENU_WIDTH, Row, SUB_WIDTH, TrayMenu, list_height, place, step, tallest,
};
use crate::commands::Command;

const WORK: Rect = Rect {
    x: 0,
    y: 0,
    width: 1920,
    height: 1032,
};

fn item(label: &'static str, command: Command, enabled: bool) -> Row {
    Row::Item {
        label: label.into(),
        icon: None,
        command,
        enabled,
    }
}

fn rows() -> Vec<Row> {
    vec![
        Row::Submenu {
            label: "기록".into(),
            icon: None,
            rows: vec![
                item("준비 중", Command::ToggleDock, false),
                item("시간 측정", Command::ToggleStopwatch, true),
            ],
        },
        Row::Submenu {
            label: "알림".into(),
            icon: None,
            rows: vec![item("음소거", Command::ToggleMasterMute, true)],
        },
        Row::Separator,
        item("앱 종료", Command::Quit, true),
    ]
}

#[test]
fn opens_inside_the_work_area() {
    let width = (MENU_WIDTH + GAP + SUB_WIDTH) as i32;
    // 오른쪽 아래 트레이: 작업 표시줄 위에서 위·왼쪽으로 펼친다.
    let p = place((1800, 1060), WORK, 1., 400., 500.);
    assert!(p.up && p.sub_left);
    assert_eq!(p.window.bottom(), WORK.bottom() - 4);
    assert_eq!(p.window.right(), 1800);
    assert_eq!((p.window.width, p.window.height), (width, 500));
    // 작업 표시줄이 위·왼쪽에 있으면 아래·오른쪽으로 펼친다.
    let p = place((30, 10), Rect::new(60, 40, 1860, 1040), 1., 400., 100.);
    assert!(!p.up && !p.sub_left);
    assert_eq!((p.window.x, p.window.y), (64, 44));
    // 배율이 크고 화면이 낮으면 화면 높이까지만 쓴다.
    let p = place((1900, 1000), WORK, 2., 900., 100.);
    assert_eq!(p.window.y, 8);
    assert_eq!(p.window.bottom(), WORK.bottom() - 8);
}

#[test]
fn arrows_skip_lines_that_cannot_be_chosen() {
    let rows = rows();
    assert_eq!(step(&rows, None, true), Some(0));
    assert_eq!(step(&rows, Some(1), true), Some(3), "구분선은 건너뛴다");
    assert_eq!(step(&rows, Some(3), true), Some(0));
    assert_eq!(step(&rows, None, false), Some(3));
    assert_eq!(step(&[Row::Separator], None, true), None);
    assert_eq!(step(&[], None, true), None);
}

type Ran = Rc<RefCell<Vec<Command>>>;

fn open(cx: &mut TestAppContext) -> (WindowHandle<gpui_kit::base::Root>, Entity<TrayMenu>, Ran) {
    cx.update(gpui_kit::init);
    let ran: Ran = Rc::default();
    let sink = ran.clone();
    let view = Rc::new(RefCell::new(None));
    let slot = view.clone();
    let handle = cx.update(|cx| {
        let rows = rows();
        let placement = place((1800, 1060), WORK, 1., list_height(&rows), tallest(&rows));
        let (handle, _) = gpui_kit::open_window(Default::default(), cx, |window, cx| {
            let v = cx.new(|cx| {
                let run = Rc::new(move |c, _: &mut gpui_kit::App| sink.borrow_mut().push(c));
                TrayMenu::new(rows, placement, run, window, cx)
            });
            *slot.borrow_mut() = Some(v.clone());
            v
        })
        .unwrap();
        handle.downcast().unwrap()
    });
    let view = view.borrow_mut().take().unwrap();
    (handle, view, ran)
}

fn click(
    cx: &mut TestAppContext,
    handle: WindowHandle<gpui_kit::base::Root>,
    id: impl Into<ElementId>,
) {
    let id = id.into();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

#[gpui_kit::test]
fn choosing_closes_the_menu_and_runs_once(cx: &mut TestAppContext) {
    let (handle, _, ran) = open(cx);
    click(cx, handle, ("tray-row", 0usize));
    click(cx, handle, ("tray-sub", 0usize));
    assert!(ran.borrow().is_empty(), "준비 중인 메뉴는 고를 수 없다");
    click(cx, handle, ("tray-sub", 1usize));
    assert_eq!(*ran.borrow(), [Command::ToggleStopwatch]);
    assert!(cx.update(|cx| cx.windows().is_empty()));
}

#[gpui_kit::test]
fn passing_over_other_lines_keeps_the_submenu(cx: &mut TestAppContext) {
    let (_, view, _) = open(cx);
    view.update(cx, |v, cx| {
        v.hovered(0, cx);
        assert_eq!(v.expanded, Some(0));
        // 하위 메뉴로 가며 다른 줄을 스친다.
        v.hovered(1, cx);
        v.sub_hovered(1, cx);
    });
    cx.executor().advance_clock(HOVER_DELAY * 2);
    cx.run_until_parked();
    view.update(cx, |v, cx| {
        assert_eq!((v.expanded, v.sub_selected), (Some(0), Some(1)));
        v.hovered(1, cx);
    });
    cx.executor().advance_clock(HOVER_DELAY * 2);
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert_eq!(v.expanded, Some(1)));
}

#[gpui_kit::test]
fn keyboard_opens_submenus_and_escape_closes(cx: &mut TestAppContext) {
    let (handle, view, ran) = open(cx);
    cx.simulate_keystrokes(handle.into(), "down down right");
    view.read_with(cx, |v, _| {
        assert_eq!((v.expanded, v.sub_selected), (Some(1), Some(0)))
    });
    cx.simulate_keystrokes(handle.into(), "left up enter");
    view.read_with(cx, |v, _| {
        assert_eq!((v.expanded, v.sub_selected), (Some(0), Some(1)))
    });
    cx.simulate_keystrokes(handle.into(), "escape");
    assert!(cx.update(|cx| cx.windows().is_empty()));
    assert!(ran.borrow().is_empty());
}
