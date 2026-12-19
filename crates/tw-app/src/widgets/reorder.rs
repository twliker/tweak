//! 손잡이를 끌어 목록 순서를 바꾸는 조각. 어디에 놓을지는 줄의 위·아래 절반으로 정한다 (원본과 같다).

use crate::widgets::KeyClick as _;
use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::*;

use super::icon;
use crate::theme::{alpha, tw};
use crate::window_look::GRAB_CURSOR;

/// 끌고 있는 줄. `group`이 같은 줄끼리만 자리를 바꾼다.
#[derive(Clone, Debug, PartialEq)]
pub struct DragRow {
    pub group: SharedString,
    pub id: SharedString,
    pub label: SharedString,
}

/// 마우스를 따라다니는 이름표
struct Ghost(SharedString);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(10.))
            .py(px(5.))
            .rounded(px(8.))
            .bg(rgb(crate::theme::PANEL))
            .border_1()
            .border_color(alpha(tw::VIOLET_400, 0.6))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::VIOLET_300))
            .child(self.0.clone())
    }
}

/// 그림 크기와 올렸을 때 색을 정하는 손잡이 (숙제 체크리스트: 16px, 올리면 `#c4b5fd`)
pub fn drag_handle_styled(
    id: impl Into<ElementId>,
    row: DragRow,
    size: f32,
    hover: Option<u32>,
) -> AnyElement {
    let id: ElementId = id.into();
    let group = SharedString::from(format!("grip-{id}"));
    let grip = icon("grip-vertical", size, tw::SLATE_500);
    let grip = match hover {
        Some(color) => grip.group_hover(group.clone(), move |s| s.text_color(rgb(color))),
        None => grip,
    };
    drag_handle_with(div().id(id).group(group).p(px(4.)).child(grip), row)
}

/// 창마다 모양을 정한 손잡이 (예: 프로필 창의 `⠿` 단추). 끌기·잡기 커서만 붙인다.
pub fn drag_handle_with(handle: Stateful<Div>, row: DragRow) -> AnyElement {
    handle
        .flex_none()
        .cursor(GRAB_CURSOR)
        .key_click()
        .on_click(|_, _, cx| cx.stop_propagation())
        .on_drag(row, |row, _, _, cx| {
            let label = row.label.clone();
            cx.new(|_| Ghost(label))
        })
        .test_support()
        .into_any_element()
}

/// 줄을 놓을 자리로 만든다. `on_drop(끌어온 줄, 뒤에 놓는가)`.
pub fn drop_row(
    row: Stateful<Div>,
    group: impl Into<SharedString>,
    id: impl Into<SharedString>,
    on_drop: impl Fn(&DragRow, bool, &mut Window, &mut App) + 'static,
) -> Stateful<Div> {
    let (group, id) = (group.into(), id.into());
    let bounds = Rc::new(Cell::new(Bounds::<Pixels>::default()));
    let (measured, hovered) = (bounds.clone(), bounds.clone());
    let after = |window: &Window, b: Bounds<Pixels>| window.mouse_position().y > b.center().y;
    row.relative()
        .child(
            canvas(move |b, _, _| measured.set(b), |_, _, _, _| {})
                .absolute()
                .inset_0(),
        )
        .can_drop(move |dragged, _, _| {
            dragged
                .downcast_ref::<DragRow>()
                .is_some_and(|d| d.group == group && d.id != id)
        })
        .drag_over::<DragRow>(move |style, _, window, _| {
            let style = style.border_color(rgb(tw::VIOLET_400));
            if after(window, hovered.get()) {
                style.border_b_2()
            } else {
                style.border_t_2()
            }
        })
        .on_drop(move |dragged: &DragRow, window, cx| {
            on_drop(dragged, after(window, bounds.get()), window, cx);
        })
}
