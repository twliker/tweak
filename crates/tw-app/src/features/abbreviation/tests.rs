//! 약어 사전 GPUI 테스트 (가짜 링크 열기).

use std::cell::RefCell;
use std::rc::Rc;

use gpui_kit::component::input::InputEvent;
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, SharedString, TestAppContext};
use tw_core::launcher::MenuAction;
use tw_core::tools::abbreviation::ALL;

use super::{AbbreviationView, ID, SOURCES};
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::links::LinkOpenerHandle;
use crate::window_registry::WindowRegistry;

fn setup(cx: &mut TestAppContext) -> Rc<RefCell<Vec<String>>> {
    let links = Rc::new(RefCell::new(Vec::new()));
    let seen = links.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        WindowRegistry::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(LinkOpenerHandle(Rc::new(move |url: &str| {
            seen.borrow_mut().push(url.to_string());
            Ok(())
        })));
    });
    links
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<AbbreviationView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<AbbreviationView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("약어 사전 창")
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

fn search(cx: &mut TestAppContext, h: AnyWindowHandle, v: &Entity<AbbreviationView>, text: &str) {
    let state = cx.update(|cx| v.read(cx).search.clone());
    let text = text.to_string();
    cx.update_window(h, |_, window, cx| {
        state.update(cx, |s, cx| {
            s.set_value(text, window, cx);
            cx.emit(InputEvent::Change);
        });
        window.render_frame(cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, v: &Entity<AbbreviationView>) -> Vec<usize> {
    cx.update(|cx| v.read(cx).visible())
}

#[gpui_kit::test]
fn menu_opens_dictionary_with_all_terms(cx: &mut TestAppContext) {
    assert_eq!(
        menu_target(MenuAction::ToggleAbbreviation),
        Target::Feature(ID)
    );
    setup(cx);
    let (h, v) = open(cx);
    assert_eq!(visible(cx, &v).len(), 235);
    assert!(has(cx, h, ("term", 0usize)));
    assert!(has(cx, h, ("term", 234usize)));
    assert!(!has(cx, h, SharedString::from("no-results")));
}

#[gpui_kit::test]
fn chips_and_search_filter_terms(cx: &mut TestAppContext) {
    setup(cx);
    let (h, v) = open(cx);
    // "보스" 단추는 필드 보스 분류
    click(cx, h, ("chip", 4usize));
    assert_eq!(cx.update(|cx| v.read(cx).category), "필드 보스");
    let bosses = visible(cx, &v);
    assert_eq!(bosses.len(), 5);
    assert!(cx.update(|cx| {
        let view = v.read(cx);
        bosses
            .iter()
            .all(|&i| view.terms[i].category == "필드 보스")
    }));
    // 분류 안에서 검색, 없는 글이면 빈 안내
    search(cx, h, &v, "없는용어zzz");
    assert!(visible(cx, &v).is_empty());
    assert!(has(cx, h, SharedString::from("no-results")));
    // 전체로 돌아가 검색: 설명까지 찾는다
    click(cx, h, ("chip", 0usize));
    assert_eq!(cx.update(|cx| v.read(cx).category), ALL);
    let term = cx.update(|cx| v.read(cx).terms[0].abbrs[0].desc.clone());
    let word: String = term.chars().take(4).collect();
    search(cx, h, &v, &format!("  {word} "));
    assert!(visible(cx, &v).contains(&0));
    search(cx, h, &v, "");
    assert_eq!(visible(cx, &v).len(), 235);
}

#[gpui_kit::test]
fn source_links_open_in_browser(cx: &mut TestAppContext) {
    let links = setup(cx);
    let (h, _) = open(cx);
    click(cx, h, ("source", 0usize));
    click(cx, h, ("source", 1usize));
    assert_eq!(*links.borrow(), vec![SOURCES[0].1, SOURCES[1].1]);
}

#[gpui_kit::test]
fn escape_and_close_button_close_window(cx: &mut TestAppContext) {
    setup(cx);
    let (h, _) = open(cx);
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
