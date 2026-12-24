//! 원본의 `select`처럼 눌러서 목록을 펼치는 고르기 칸.
//!
//! 펼침 상태는 칸이 스스로 들고 있어 창은 선택지와 고른 뒤 할 일만 넘긴다.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::icon;
use crate::theme::{alpha, tw};

type Pick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

struct SelectItem {
    id: ElementId,
    label: SharedString,
    picture: Option<Picture>,
    on: bool,
    pick: Pick,
}

/// 선택지 앞의 그림: `assets/img` 안 경로, 너비, 높이
#[derive(Clone)]
struct Picture(SharedString, f32, f32);

impl Picture {
    fn draw(&self) -> Option<Img> {
        crate::features::pictures::picture(&self.0, self.1, self.2)
    }
}

#[derive(IntoElement)]
pub struct Select {
    id: ElementId,
    items: Vec<SelectItem>,
    color: u32,
    text: u32,
    width: Option<f32>,
    height: f32,
    disabled: bool,
    placeholder: SharedString,
    compact: bool,
    fill: Option<u32>,
    skin: Option<Skin>,
    focus: Option<FocusHandle>,
    tip: Option<SharedString>,
}

/// 창마다 다른 닫힌 칸 모양 (기본 모양 위에 덧칠한다). 두 번째 값은 펼쳤는지.
pub type Skin = fn(Stateful<Div>, bool) -> Stateful<Div>;

struct SelectState {
    open: bool,
    cursor: usize,
    bounds: Bounds<Pixels>,
    focus: FocusHandle,
    scroll: ScrollHandle,
}

impl Select {
    pub fn new(id: impl Into<ElementId>) -> Self {
        Self {
            id: id.into(),
            items: Vec::new(),
            color: tw::PURPLE_500,
            text: tw::SLATE_100,
            width: None,
            height: 34.,
            disabled: false,
            placeholder: "선택".into(),
            compact: false,
            fill: None,
            skin: None,
            focus: None,
            tip: None,
        }
    }

    /// 접혀 있을 때만 보이는 풍선 글 (펼친 목록을 가리지 않게).
    pub fn tip(mut self, text: impl Into<SharedString>) -> Self {
        self.tip = Some(text.into());
        self
    }

    /// 창이 초점을 직접 옮길 수 있게 바깥 초점 핸들을 쓴다 (Tab 자리가 되도록 `tab_stop(true)`로 만든다).
    pub fn track(mut self, focus: &FocusHandle) -> Self {
        self.focus = Some(focus.clone());
        self
    }

    /// 선택지 하나. `on`이 참인 첫 선택지가 닫힌 칸에 보인다.
    pub fn option(
        mut self,
        id: impl Into<ElementId>,
        label: impl Into<SharedString>,
        on: bool,
        pick: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.items.push(SelectItem {
            id: id.into(),
            label: label.into(),
            picture: None,
            on,
            pick: Rc::new(pick),
        });
        self
    }

    /// 방금 넣은 선택지 앞에 그림을 붙인다 (`assets/img` 안 경로)
    pub fn picture(mut self, rel: impl Into<SharedString>, width: f32, height: f32) -> Self {
        if let Some(item) = self.items.last_mut() {
            item.picture = Some(Picture(rel.into(), width, height));
        }
        self
    }

    /// 고른 값·강조 색
    pub fn color(mut self, color: u32) -> Self {
        self.color = color;
        self
    }

    /// 닫힌 칸의 글자 색
    pub fn text(mut self, color: u32) -> Self {
        self.text = color;
        self
    }

    /// 고정 너비. 정하지 않으면 놓인 칸을 채운다.
    pub fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    pub fn height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// 표 안의 작은 칸 (기존 `bg-slate-900 border-white/10 text-slate-300 rounded px-1 py-0.5 text-xs`)
    pub fn compact(mut self) -> Self {
        self.compact = true;
        self.text = tw::SLATE_300;
        self
    }

    /// 테두리 없이 채운 칸 (기존 `bg-slate-800 text-white rounded-xl px-3 py-1.5 text-xs` 같은 기본 select)
    pub fn fill(mut self, bg: u32) -> Self {
        self.fill = Some(bg);
        self.text = tw::WHITE;
        self
    }

    /// 닫힌 칸에 창만의 모양을 덧칠한다 (예: 진화 계산기 `.tier-select`).
    pub fn skin(mut self, skin: Skin) -> Self {
        self.skin = Some(skin);
        self
    }

    pub fn placeholder(mut self, text: impl Into<SharedString>) -> Self {
        self.placeholder = text.into();
        self
    }
}

/// 지금 펼쳐진 고르기 칸과 그 창. 창이 Esc를 먼저 받으므로 [`close_select`]로 알려 준다.
struct OpenSelect(WindowId, Rc<dyn Fn(&mut App) -> bool>);
impl Global for OpenSelect {}

/// 펼친 목록을 적어 둔다. `close`는 접고, 펼쳐져 있었으면 `true`를 돌려준다.
pub(super) fn set_open(window: &Window, cx: &mut App, close: impl Fn(&mut App) -> bool + 'static) {
    let id = window.window_handle().window_id();
    cx.set_global(OpenSelect(id, Rc::new(close)));
}

fn remember(state: &Entity<SelectState>, window: &Window, cx: &mut App) {
    let state = state.downgrade();
    set_open(window, cx, move |cx| {
        state
            .update(cx, |s, cx| {
                cx.notify();
                std::mem::take(&mut s.open)
            })
            .unwrap_or(false)
    });
}

/// 이 창에 펼쳐진 고르기 칸이 있으면 접는다. 접었으면 `true`.
pub fn close_select(window: &Window, cx: &mut App) -> bool {
    let here = window.window_handle().window_id();
    let close = cx
        .try_global::<OpenSelect>()
        .filter(|o| o.0 == here)
        .map(|o| o.1.clone());
    close.is_some_and(|close| close(cx))
}

fn popup_id(id: &ElementId) -> SharedString {
    SharedString::from(format!("{id}-popup"))
}

impl RenderOnce for Select {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let state = window.use_keyed_state(
            SharedString::from(format!("{}-state", self.id)),
            cx,
            |_, cx| SelectState {
                open: false,
                cursor: 0,
                bounds: Bounds::default(),
                // Tab으로 옮겨 오는 자리 (따라가는 초점 핸들은 핸들 자신이 Tab 자리를 정한다)
                focus: cx.focus_handle().tab_stop(true),
                scroll: ScrollHandle::new(),
            },
        );
        if let Some(outer) = self.focus.clone() {
            state.update(cx, |s, _| {
                if s.focus != outer {
                    s.focus = outer;
                }
            });
        }
        #[cfg(test)]
        for (i, item) in self.items.iter().enumerate() {
            super::testing::register(&self.id, i, &item.id);
        }
        let chosen = self.items.iter().position(|i| i.on);
        let label = chosen
            .map(|i| self.items[i].label.clone())
            .unwrap_or(self.placeholder);
        let mark = chosen
            .and_then(|i| self.items[i].picture.as_ref())
            .and_then(Picture::draw);
        let (open, cursor, bounds) = {
            let s = state.read(cx);
            (s.open && !self.disabled, s.cursor, s.bounds)
        };
        let focus = state.read(cx).focus.clone();
        let scroll = state.read(cx).scroll.clone();
        let color = self.color;

        let popup = open.then(|| {
            let outside = state.clone();
            let list = div()
                .id(popup_id(&self.id))
                .occlude()
                .track_scroll(&scroll)
                .scrollbar_for(&scroll, Tone::PANEL)
                .min_w(bounds.size.width.max(px(80.)))
                .max_w(px(420.))
                .max_h(px(240.))
                .overflow_y_scroll()
                .p(px(4.))
                .rounded(px(12.))
                .bg(rgb(crate::theme::PANEL))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.12))
                .shadow_lg()
                .text_size(px(12.))
                .on_mouse_down_out(move |e, _, cx| {
                    outside.update(cx, |s, cx| {
                        // 칸 자신을 다시 누른 것은 칸의 누름이 닫는다.
                        if !s.bounds.contains(&e.position) {
                            s.open = false;
                            cx.notify();
                        }
                    });
                })
                .children(self.items.iter().enumerate().map(|(i, item)| {
                    let state = state.clone();
                    let pick = item.pick.clone();
                    div()
                        .id(item.id.clone())
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .whitespace_nowrap()
                        .text_color(rgb(if item.on { tw::WHITE } else { tw::SLATE_300 }))
                        .when(item.on, |d| d.bg(alpha(color, 0.18)))
                        .when(i == cursor, |d| d.bg(alpha(color, 0.28)))
                        .hover(|s| s.bg(alpha(color, 0.28)).text_color(rgb(tw::WHITE)))
                        .on_click(move |e, window, cx| {
                            state.update(cx, |s, cx| {
                                s.open = false;
                                cx.notify();
                            });
                            pick(e, window, cx);
                        })
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .children(item.picture.as_ref().and_then(Picture::draw))
                        .child(item.label.clone())
                        .test_support()
                }))
                .test_support();
            // 칸 바로 아래에 놓되 창 밖으로 나가면 안쪽으로 민다.
            div().absolute().left_0().top_full().child(
                deferred(
                    anchored()
                        .offset(point(px(0.), px(4.)))
                        .snap_to_window_with_margin(px(8.))
                        .child(list),
                )
                .with_priority(2),
            )
        });

        let picks: Vec<Pick> = self.items.iter().map(|i| i.pick.clone()).collect();
        let start = chosen.unwrap_or(0);
        let on_key = {
            let state = state.clone();
            move |e: &KeyDownEvent, window: &mut Window, cx: &mut App| {
                let key = e.keystroke.key.as_str();
                let opened = state.read(cx).open;
                let mut picked = None;
                let handled = state.update(cx, |s, cx| {
                    let handled = match (key, opened) {
                        ("enter" | "space", true) => {
                            s.open = false;
                            picked = picks.get(s.cursor).cloned();
                            true
                        }
                        ("enter" | "space" | "down" | "up", false) => {
                            s.open = true;
                            s.cursor = start;
                            s.scroll.scroll_to_item(start);
                            true
                        }
                        ("down", true) => {
                            s.cursor = (s.cursor + 1).min(picks.len().saturating_sub(1));
                            s.scroll.scroll_to_item(s.cursor);
                            true
                        }
                        ("up", true) => {
                            s.cursor = s.cursor.saturating_sub(1);
                            s.scroll.scroll_to_item(s.cursor);
                            true
                        }
                        ("home" | "end", true) => {
                            s.cursor = if key == "home" {
                                0
                            } else {
                                picks.len().saturating_sub(1)
                            };
                            s.scroll.scroll_to_item(s.cursor);
                            true
                        }
                        ("escape", true) => {
                            s.open = false;
                            true
                        }
                        _ => false,
                    };
                    if handled {
                        cx.notify();
                    }
                    handled
                });
                if handled {
                    remember(&state, window, cx);
                    cx.stop_propagation();
                }
                if let Some(pick) = picked {
                    pick(&ClickEvent::default(), window, cx);
                }
            }
        };
        let toggle = state.clone();
        let measure = state.clone();
        div()
            .id(self.id)
            .relative()
            .h(px(self.height))
            .px(px(if self.compact {
                4.
            } else if self.fill.is_some() {
                12.
            } else {
                10.
            }))
            .flex()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .map(|d| match self.width {
                Some(w) => d.w(px(w)).flex_none(),
                None => d.w_full().min_w_0(),
            })
            .rounded(px(if self.compact { 4. } else { 12. }))
            .map(|d| match (self.compact, self.fill) {
                (true, _) => d.bg(rgb(tw::SLATE_900)),
                (false, Some(bg)) => d.bg(rgb(bg)),
                (false, None) => d.bg(alpha(tw::BLACK, 0.4)),
            })
            .border_1()
            .border_color(if open {
                rgb(color)
            } else if self.fill.is_some() {
                alpha(tw::BLACK, 0.)
            } else if self.compact {
                alpha(tw::WHITE, 0.1)
            } else {
                alpha(tw::WHITE, 0.12)
            })
            .text_size(px(12.))
            .font_weight(if self.compact || self.fill.is_some() {
                FontWeight::NORMAL
            } else {
                FontWeight::BOLD
            })
            .text_color(rgb(self.text))
            .when_some(self.skin, |d, skin| skin(d, open))
            .when_some(self.tip.filter(|_| !open), super::tip)
            .when(self.disabled, |d| d.opacity(0.4))
            .when(!self.disabled, |d| {
                d.cursor_pointer()
                    .track_focus(&focus)
                    .on_key_down(on_key)
                    // 고르기 칸은 초점과 키를 스스로 다룬다. 초점 테두리만 단추와 같게 한다.
                    .focus_ring()
                    .on_click(move |e, window, cx| {
                        // 키보드는 위에서 처리한다.
                        if matches!(e, ClickEvent::Keyboard(_)) {
                            return;
                        }
                        remember(&toggle, window, cx);
                        toggle.update(cx, |s, cx| {
                            s.open = !s.open;
                            s.cursor = start;
                            s.scroll.scroll_to_item(start);
                            cx.notify();
                        });
                    })
            })
            .child(
                canvas(
                    move |bounds, _, cx| {
                        measure.update(cx, |s, _| s.bounds = bounds);
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .inset_0(),
            )
            .children(mark)
            .child(div().flex_1().min_w_0().truncate().child(label))
            .child(icon("chevron-down", 12., tw::SLATE_400))
            .children(popup)
            .test_support()
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AnyWindowHandle, AppContext, Context, Entity, IntoElement, ParentElement, Render, Styled,
        TestAppContext, Window, WindowOptions, div, px,
    };

    use super::Select;

    struct Sample(usize);

    impl Render for Sample {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let mut s = Select::new("pick");
            for (i, name) in ["하나", "둘", "셋"].into_iter().enumerate() {
                s = s.option(
                    ("opt", i),
                    name,
                    self.0 == i,
                    cx.listener(move |this, _, _, cx| {
                        this.0 = i;
                        cx.notify();
                    }),
                );
            }
            div().p(px(20.)).child(s.width(120.))
        }
    }

    fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<Sample>) {
        cx.update(gpui_kit::init);
        cx.update(|cx| {
            let mut view = None;
            let (h, _) = gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                let v = cx.new(|_| Sample(0));
                view = Some(v.clone());
                v
            })
            .unwrap();
            (h, view.unwrap())
        })
    }

    fn act(
        cx: &mut TestAppContext,
        h: AnyWindowHandle,
        f: impl FnOnce(&mut Window, &mut gpui_kit::App),
    ) {
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            f(window, cx);
        })
        .unwrap();
        cx.run_until_parked();
    }

    fn shown(cx: &mut TestAppContext, h: AnyWindowHandle) -> bool {
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            window.try_find(("opt", 2usize)).is_some()
        })
        .unwrap()
    }

    #[gpui_kit::test]
    fn click_opens_picks_and_closes(cx: &mut TestAppContext) {
        let (h, view) = open(cx);
        assert!(!shown(cx, h));
        act(cx, h, |w, cx| w.click("pick", cx));
        assert!(shown(cx, h));
        act(cx, h, |w, cx| w.click(("opt", 2usize), cx));
        assert!(!shown(cx, h));
        view.read_with(cx, |v, _| assert_eq!(v.0, 2));
        // 칸을 다시 누르면 닫힌다
        act(cx, h, |w, cx| w.click("pick", cx));
        assert!(shown(cx, h));
        act(cx, h, |w, cx| w.click("pick", cx));
        assert!(!shown(cx, h));
    }

    #[gpui_kit::test]
    fn arrow_keys_pick(cx: &mut TestAppContext) {
        let (h, view) = open(cx);
        act(cx, h, |w, cx| w.click("pick", cx));
        act(cx, h, |w, cx| w.press("down", cx));
        act(cx, h, |w, cx| w.press("enter", cx));
        assert!(!shown(cx, h));
        view.read_with(cx, |v, _| assert_eq!(v.0, 1));
        act(cx, h, |w, cx| w.press("enter", cx));
        assert!(shown(cx, h));
        act(cx, h, |w, cx| w.press("escape", cx));
        assert!(!shown(cx, h));
        view.read_with(cx, |v, _| assert_eq!(v.0, 1));
    }
}
