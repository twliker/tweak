//! 트레이 메뉴 창 (기존 앱의 Electron 메뉴처럼 앱이 직접 그린다. Windows 기본 메뉴는 옛 모양이라 쓰지 않는다).
//!
//! 기능 계약
//! - 트레이 아이콘을 오른쪽 클릭하면 그 자리에서 열린다. 화면 아래·오른쪽 끝이면 위·왼쪽으로 펼치고 작업 표시줄을 가리지 않는다.
//! - 분류에 마우스를 올리면 옆에 그 분류의 메뉴를 펼친다. 다른 줄을 스쳐 지나가는 동안에는 [`HOVER_DELAY`]만큼 기다려 바꾼다.
//! - 메뉴를 고르거나, 다른 곳을 누르거나, Esc를 누르면 닫힌다. 고른 일은 창을 닫은 뒤에 한다.
//! - 방향키로 옮기고 Enter로 고른다. 오른쪽·왼쪽으로 분류를 펴고 접는다.
//! - 아직 옮기지 않은 메뉴는 흐리게 보이고 고를 수 없다.
//! - 메뉴 내용은 열 때마다 새로 만들어 넘겨받는다(숨긴 메뉴·"숨긴 창 복원" 문구).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::Rect;
use tw_win32::OverlayWindow;

use crate::commands::Command;
use crate::features::launcher_view::glyph;
use crate::theme::{alpha, tw};

const MENU_WIDTH: f32 = 216.;
const SUB_WIDTH: f32 = 248.;
const GAP: f32 = 4.;
const ROW: f32 = 32.;
const SEPARATOR: f32 = 9.;
/// 테두리(1) + 안쪽 여백(5)
const EDGE: f32 = 6.;
/// 작업 표시줄과 띄우는 간격
const MARGIN: f32 = 4.;
const HOVER_DELAY: Duration = Duration::from_millis(150);
const OUTSIDE_POLL: Duration = Duration::from_millis(60);

#[derive(Clone)]
pub struct MenuIcon {
    pub name: SharedString,
    pub image: Option<&'static str>,
    pub color: u32,
}

#[derive(Clone)]
pub enum Row {
    Item {
        label: SharedString,
        icon: Option<MenuIcon>,
        command: Command,
        enabled: bool,
    },
    Submenu {
        label: SharedString,
        icon: Option<MenuIcon>,
        rows: Vec<Row>,
    },
    Separator,
}

impl Row {
    fn height(&self) -> f32 {
        match self {
            Row::Separator => SEPARATOR,
            _ => ROW,
        }
    }
    fn selectable(&self) -> bool {
        !matches!(self, Row::Separator | Row::Item { enabled: false, .. })
    }
}

fn list_height(rows: &[Row]) -> f32 {
    EDGE * 2. + rows.iter().map(Row::height).sum::<f32>()
}

/// 창 자리(물리 픽셀)와 펼치는 방향. 창은 메뉴와 하위 메뉴가 함께 들어가는 크기다.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Placement {
    window: Rect,
    /// 창의 논리 높이
    height: f32,
    /// 하위 메뉴를 왼쪽에 펼친다
    sub_left: bool,
    /// 메뉴를 창 아래쪽에 붙인다
    up: bool,
}

fn place(cursor: (i32, i32), work: Rect, scale: f32, menu: f32, tallest: f32) -> Placement {
    let physical = |v: f32| (v * scale).round() as i32;
    let height = menu
        .max(tallest)
        .min(work.height as f32 / scale - MARGIN * 2.);
    let (w, h) = (physical(MENU_WIDTH + GAP + SUB_WIDTH), physical(height));
    let margin = physical(MARGIN);
    let sub_left = cursor.0 + w + margin > work.right();
    let up = cursor.1 + physical(menu) + margin > work.bottom();
    let x = if sub_left { cursor.0 - w } else { cursor.0 };
    let y = if up { cursor.1 - h } else { cursor.1 };
    let fit = |v: i32, low: i32, high: i32| v.min(high).max(low);
    Placement {
        window: Rect::new(
            fit(x, work.x + margin, work.right() - w - margin),
            fit(y, work.y + margin, work.bottom() - h - margin),
            w,
            h,
        ),
        height,
        sub_left,
        up,
    }
}

#[derive(Default)]
struct OpenMenu(Option<AnyWindowHandle>);
impl Global for OpenMenu {}

/// 열려 있으면 닫는다.
pub fn close(cx: &mut App) {
    if let Some(handle) = cx.default_global::<OpenMenu>().0.take() {
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

/// `cursor`(화면 물리 픽셀)에서 연다. 고르면 창을 닫은 뒤 `run`을 부른다.
pub fn open(
    cursor: (i32, i32),
    rows: Vec<Row>,
    run: impl Fn(Command, &mut App) + 'static,
    cx: &mut App,
) -> Result<AnyWindowHandle> {
    close(cx);
    let at = Rect::new(cursor.0, cursor.1, 1, 1);
    let work = tw_win32::work_area(at).unwrap_or(Rect::new(0, 0, 1920, 1040));
    let scale = tw_win32::monitor_scale(at);
    let placement = place(cursor, work, scale, list_height(&rows), tallest(&rows));
    let r = placement.window;
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(r.x as f32 / scale), px(r.y as f32 / scale)),
            size: size(px(r.width as f32 / scale), px(r.height as f32 / scale)),
        })),
        titlebar: None,
        focus: true,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
        let native = crate::platform::raw_hwnd(window).map(OverlayWindow::from_raw);
        if let Some(native) = &native {
            native.prepare();
            native.set_activatable(true);
        }
        cx.new(|cx| TrayMenu::new(rows, placement, Rc::new(run), window, cx))
    })?;
    crate::overlay::clear_root_background(handle, cx);
    cx.default_global::<OpenMenu>().0 = Some(handle);
    // 화면 배율이 다른 모니터에서도 맞게 물리 픽셀로 다시 맞춘다.
    cx.defer(move |cx| {
        let _ = handle.update(cx, |_, window, cx| {
            if let Some(native) = crate::platform::raw_hwnd(window).map(OverlayWindow::from_raw) {
                native.set_bounds(r);
                native.take_focus();
                window.bounds_changed(cx);
            }
        });
    });
    Ok(handle)
}

fn tallest(rows: &[Row]) -> f32 {
    rows.iter()
        .map(|r| match r {
            Row::Submenu { rows, .. } => list_height(rows),
            _ => 0.,
        })
        .fold(0., f32::max)
}

type Run = Rc<dyn Fn(Command, &mut App)>;

struct TrayMenu {
    rows: Vec<Row>,
    placement: Placement,
    run: Run,
    focus: FocusHandle,
    selected: Option<usize>,
    /// 펼친 분류
    expanded: Option<usize>,
    sub_selected: Option<usize>,
    hover: Option<Task<()>>,
    /// 한 번이라도 앞에 온 적이 있는지 (열리는 중의 비활성 알림으로 닫지 않게)
    activated: bool,
    _activation: Subscription,
    _outside: Task<()>,
}

impl TrayMenu {
    fn new(
        rows: Vec<Row>,
        placement: Placement,
        run: Run,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let activation = cx.observe_window_activation(window, |this, window, _| {
            if window.is_window_active() {
                this.activated = true;
            } else if this.activated {
                window.remove_window();
            }
        });
        // Windows가 앞으로 오는 것을 막으면 비활성 알림이 오지 않는다. 다른 창을 누르는 것을 직접 본다.
        let outside = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(OUTSIDE_POLL).await;
                let alive = this.update_in(cx, |_, window, _| {
                    if tw_win32::left_button_down() && !tw_win32::cursor_over_own_window() {
                        window.remove_window();
                        return false;
                    }
                    true
                });
                if !alive.unwrap_or(false) {
                    return;
                }
            }
        });
        Self {
            rows,
            placement,
            run,
            focus,
            selected: None,
            expanded: None,
            sub_selected: None,
            hover: None,
            activated: false,
            _activation: activation,
            _outside: outside,
        }
    }

    fn sub_rows(&self) -> &[Row] {
        match self.expanded.and_then(|i| self.rows.get(i)) {
            Some(Row::Submenu { rows, .. }) => rows,
            _ => &[],
        }
    }

    fn is_submenu(&self, i: usize) -> bool {
        matches!(self.rows.get(i), Some(Row::Submenu { .. }))
    }

    fn expand(&mut self, i: usize, cx: &mut Context<Self>) {
        self.hover = None;
        self.selected = Some(i);
        self.sub_selected = None;
        self.expanded = self.is_submenu(i).then_some(i);
        cx.notify();
    }

    fn hovered(&mut self, i: usize, cx: &mut Context<Self>) {
        self.selected = Some(i);
        self.sub_selected = None;
        cx.notify();
        if self.expanded == Some(i) {
            self.hover = None;
        } else if self.expanded.is_none() {
            self.expand(i, cx);
        } else {
            self.hover = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(HOVER_DELAY).await;
                let _ = this.update(cx, |this, cx| {
                    if this.selected == Some(i) {
                        this.expand(i, cx);
                    }
                });
            }));
        }
    }

    fn sub_hovered(&mut self, i: usize, cx: &mut Context<Self>) {
        self.hover = None;
        self.selected = self.expanded;
        self.sub_selected = Some(i);
        cx.notify();
    }

    fn pick(&mut self, command: Command, window: &mut Window, cx: &mut Context<Self>) {
        let run = self.run.clone();
        window.remove_window();
        cx.defer(move |cx| run(command, cx));
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let in_sub = self.sub_selected.is_some();
        match event.keystroke.key.as_str() {
            "escape" => window.remove_window(),
            "down" | "up" => {
                let down = event.keystroke.key == "down";
                if in_sub {
                    self.sub_selected = step(self.sub_rows(), self.sub_selected, down);
                } else {
                    self.hover = None;
                    self.expanded = None;
                    self.selected = step(&self.rows, self.selected, down);
                }
            }
            "right" if !in_sub => self.enter_submenu(cx),
            "left" if in_sub => self.sub_selected = None,
            "left" => self.expanded = None,
            "enter" | "space" => {
                let row = match self.sub_selected {
                    Some(i) => self.sub_rows().get(i),
                    None => self.selected.and_then(|i| self.rows.get(i)),
                };
                match row {
                    Some(Row::Item {
                        command,
                        enabled: true,
                        ..
                    }) => {
                        let command = *command;
                        self.pick(command, window, cx);
                    }
                    Some(Row::Submenu { .. }) => self.enter_submenu(cx),
                    _ => {}
                }
            }
            _ => return,
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn enter_submenu(&mut self, cx: &mut Context<Self>) {
        if let Some(i) = self.selected.filter(|&i| self.is_submenu(i)) {
            self.expand(i, cx);
            self.sub_selected = step(self.sub_rows(), None, true);
        }
    }

    fn row(&self, i: usize, row: &Row, sub: bool, cx: &mut Context<Self>) -> AnyElement {
        let (label, icon, enabled, submenu) = match row {
            Row::Separator => {
                return div()
                    .h(px(SEPARATOR))
                    .flex_none()
                    .flex()
                    .items_center()
                    .px(px(8.))
                    .child(div().h(px(1.)).w_full().bg(alpha(tw::WHITE, 0.08)))
                    .into_any_element();
            }
            Row::Item {
                label,
                icon,
                enabled,
                ..
            } => (label, icon, *enabled, false),
            Row::Submenu { label, icon, .. } => (label, icon, true, true),
        };
        let selected = if sub {
            self.sub_selected == Some(i)
        } else {
            self.selected == Some(i) || self.expanded == Some(i)
        };
        let command = match row {
            Row::Item {
                command,
                enabled: true,
                ..
            } => Some(*command),
            _ => None,
        };
        let id = if sub { "tray-sub" } else { "tray-row" };
        div()
            .id((id, i))
            .h(px(ROW))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(10.))
            .px(px(10.))
            .rounded(px(7.))
            .text_size(px(13.))
            .text_color(rgb(if selected && enabled {
                tw::WHITE
            } else {
                tw::SLATE_200
            }))
            .when(selected && enabled, |d| d.bg(alpha(tw::VIOLET_500, 0.28)))
            .when(!enabled, |d| d.opacity(0.4))
            .on_hover(
                cx.listener(move |this, hovered: &bool, _, cx| match (*hovered, sub) {
                    (true, true) => this.sub_hovered(i, cx),
                    (true, false) => this.hovered(i, cx),
                    _ => {}
                }),
            )
            .on_click(cx.listener(move |this, _, window, cx| match command {
                Some(command) => this.pick(command, window, cx),
                None if submenu => this.expand(i, cx),
                None => {}
            }))
            .child(
                div()
                    .size(px(16.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .children(icon.as_ref().map(|m| glyph(&m.name, m.image, m.color, 16.))),
            )
            .child(div().flex_1().min_w_0().truncate().child(label.clone()))
            .when(submenu, |d| {
                d.child(glyph("chevron-right", None, tw::SLATE_400, 14.))
            })
            .test_support()
            .into_any_element()
    }

    fn panel(
        &self,
        id: &'static str,
        rows: &[Row],
        sub: bool,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let items: Vec<AnyElement> = rows
            .iter()
            .enumerate()
            .map(|(i, r)| self.row(i, r, sub, cx))
            .collect();
        div()
            .id(id)
            .occlude()
            .absolute()
            .w(px(if sub { SUB_WIDTH } else { MENU_WIDTH }))
            .h(px(list_height(rows).min(self.placement.height)))
            .p(px(EDGE - 1.))
            .rounded(px(12.))
            .border_1()
            .border_color(alpha(tw::VIOLET_400, 0.25))
            .bg(alpha(0x12121c, 0.98))
            .flex()
            .flex_col()
            .overflow_y_scroll()
            .children(items)
    }

    /// 펼친 분류 줄에 하위 메뉴의 첫 줄을 맞춘다. 창을 벗어나면 안으로 들인다.
    fn sub_top(&self, i: usize) -> f32 {
        let height = self.placement.height;
        let menu_top = if self.placement.up {
            (height - list_height(&self.rows)).max(0.)
        } else {
            0.
        };
        let row_top = menu_top + self.rows[..i].iter().map(Row::height).sum::<f32>();
        row_top.min(height - list_height(self.sub_rows())).max(0.)
    }
}

/// 고를 수 있는 다음 줄 (끝에서 처음으로 돈다)
fn step(rows: &[Row], from: Option<usize>, down: bool) -> Option<usize> {
    let n = rows.len();
    let start = from.unwrap_or(if down { n.wrapping_sub(1) } else { 0 });
    (1..=n)
        .map(|k| {
            if down {
                start.wrapping_add(k) % n
            } else {
                (start + n - k) % n
            }
        })
        .find(|&i| rows[i].selectable())
}

impl Render for TrayMenu {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let Placement { sub_left, up, .. } = self.placement;
        let menu = self
            .panel("tray-menu", &self.rows, false, cx)
            .map(|d| if sub_left { d.right_0() } else { d.left_0() })
            .map(|d| if up { d.bottom_0() } else { d.top_0() });
        let sub = self.expanded.map(|i| {
            self.panel("tray-submenu", self.sub_rows(), true, cx)
                .map(|d| if sub_left { d.left_0() } else { d.right_0() })
                .top(px(self.sub_top(i)))
        });
        div()
            .id("tray-backdrop")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            // 메뉴와 하위 메뉴 사이의 빈 곳을 누르면 닫는다.
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|_, _, window, _| window.remove_window()),
            )
            .size_full()
            .relative()
            .child(menu)
            .children(sub)
    }
}

#[cfg(test)]
mod tests;
