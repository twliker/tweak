//! 화면 테스트에서 접혀 있는 선택지와 끄는 막대를 다루는 도구.
//!
//! 선택지 이름을 누르면 그것을 품은 고르기 칸을 먼저 펴고, `inc-…`·`dec-…`는 단추가 없으면 막대
//! `range-…`를 방향키로 한 칸 옮긴다.

use std::cell::RefCell;
use std::collections::HashMap;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{App, ElementId, SharedString, Window};

thread_local! {
    /// 선택지 → 그것을 품은 고르기 칸과 순서
    static OWNERS: RefCell<HashMap<ElementId, (ElementId, usize)>> = RefCell::default();
}

pub fn register(select: &ElementId, index: usize, option: &ElementId) {
    OWNERS.with_borrow_mut(|m| m.insert(option.clone(), (select.clone(), index)));
}

fn name(text: String) -> ElementId {
    ElementId::Name(SharedString::from(text))
}

fn owner(id: &ElementId) -> Option<(ElementId, usize)> {
    OWNERS.with_borrow(|m| m.get(id).cloned())
}

/// 막대 손잡이와 누를 방향키
fn knob(id: &ElementId) -> Option<(ElementId, &'static str)> {
    let ElementId::Name(text) = id else {
        return None;
    };
    let (rest, key) = match text.strip_prefix("inc-") {
        Some(rest) => (rest, "right"),
        None => (text.strip_prefix("dec-")?, "left"),
    };
    Some((name(format!("range-{rest}-knob")), key))
}

/// `id`를 다루려면 화면에 보여야 하는 조각 (없으면 자기 자신)
pub fn handle_of(window: &Window, id: &ElementId) -> ElementId {
    if window.try_find(id.clone()).is_some() {
        return id.clone();
    }
    owner(id)
        .map(|(select, _)| select)
        .or_else(|| knob(id).map(|(k, _)| k))
        .filter(|o| window.try_find(o.clone()).is_some())
        .unwrap_or_else(|| id.clone())
}

pub fn click(window: &mut Window, id: impl Into<ElementId>, cx: &mut App) {
    let id = id.into();
    let handle = handle_of(window, &id);
    window.click(handle.clone(), cx);
    if handle == id {
        return;
    }
    window.render_frame(cx);
    if let Some((_, key)) = knob(&id).filter(|(k, _)| *k == handle) {
        window.press(key, cx);
    } else if let Some((_, index)) = owner(&id) {
        // 긴 목록은 아래 선택지가 가려져 있어 방향키로 고른다.
        window.press("home", cx);
        for _ in 0..index {
            window.press("down", cx);
        }
        window.press("enter", cx);
    }
    window.render_frame(cx);
}

/// 화면에 있거나 고르기 칸 안에 있는가.
pub fn exists(window: &Window, id: impl Into<ElementId>) -> bool {
    let id = id.into();
    window.try_find(handle_of(window, &id)).is_some()
}
