//! 누를 수 있는 조각을 키보드로도 누르게 한다 (기존 화면의 `<button>`·체크 칸 브라우저 기본 동작).
//!
//! 기능 계약
//! - [`KeyClick::key_click`]을 붙인 조각은 Tab·Shift+Tab으로 옮겨 가는 자리가 된다(입력 칸과 같은 차례).
//! - 키보드로 옮겨 왔을 때만 둘레에 초점 테두리를 보인다(마우스로 누르면 보이지 않는다, 브라우저 `:focus-visible`).
//! - 그 자리에서 Space·Enter를 누르면 `on_click`을 부른다(GPUI가 초점 받은 조각의 Space·Enter를 누름으로 바꾼다).
//!   조각 안 입력 칸에 초점이 있으면 입력 칸이 키를 받는다.
//! - 마우스로 누르면 초점은 옮기지 않는다(입력 칸·창의 키 처리를 그대로 둔다).
//! - 키보드로 누른 조각이 사라지면(확인 단추로 물음이 닫히는 등) Tab으로 조각에 오기 전 초점(입력 칸이나 창)으로 돌아간다.
//!   창의 Esc·Enter 처리가 초점을 잃지 않게 한다.

use std::collections::HashMap;

use gpui_kit::*;

use crate::theme::{alpha, tw};

/// 초점 테두리 (브라우저 기본 초점 테두리처럼 밝은 하늘색).
/// 바깥 그림자는 반투명 배경 아래 전체가 칠해지므로 안쪽 그림자로 테두리만 그린다.
fn ring() -> Vec<BoxShadow> {
    ring_of(alpha(tw::SKY_400, 0.9))
}

/// 색을 정한 안쪽 초점 테두리 (기존 `focus-visible:ring-2 ring-<색>`)
pub fn ring_of(color: impl Into<gpui_kit::Hsla>) -> Vec<BoxShadow> {
    vec![BoxShadow {
        color: color.into(),
        offset: point(px(0.), px(0.)),
        blur_radius: px(0.),
        spread_radius: px(2.),
        inset: true,
    }]
}

/// 누를 수 있는 조각의 키 문맥
const CONTEXT: &str = "TweakKeyClick";

/// 창마다 Tab으로 조각에 오기 전 초점과 키보드로 누른 조각
#[derive(Default)]
struct Anchors {
    home: HashMap<WindowId, WeakFocusHandle>,
    /// 조각이 사라지면 그 초점 핸들도 없어지므로 강한 핸들로 쥔다(쓰면 바로 놓는다).
    pressed: HashMap<WindowId, FocusHandle>,
}

impl Global for Anchors {}

/// 초점이 누를 수 있는 조각 자신에 있는지 (조각 안 입력 칸이 아니라)
fn on_key_click(window: &Window) -> bool {
    window
        .context_stack()
        .last()
        .is_some_and(|c| c.contains(CONTEXT))
}

/// Tab으로 옮기기 전에 부른다. 지금 초점이 누를 수 있는 조각이 아니면 돌아올 자리로 남긴다.
pub fn remember_anchor(window: &Window, cx: &mut App) {
    let Some(focused) = window.focused(cx) else {
        return;
    };
    if on_key_click(window) {
        return;
    }
    let id = window.window_handle().window_id();
    cx.default_global::<Anchors>()
        .home
        .insert(id, focused.downgrade());
}

/// 다음 키를 처리하기 전에 [`restore_if_lost`]를 하도록 건다 ([`crate::focus_keys::init`]에서 부른다).
pub fn init(cx: &mut App) {
    cx.intercept_keystrokes(|event, window, cx| {
        if !restore_if_lost(window, cx) {
            return;
        }
        // 이 키는 사라진 조각 쪽으로 가는 길이 이미 정해졌다. 막고 돌아온 자리로 다시 보낸다.
        cx.stop_propagation();
        let keystroke = event.keystroke.clone();
        window.defer(cx, move |window, cx| {
            window.dispatch_event(
                PlatformInput::KeyDown(KeyDownEvent {
                    keystroke,
                    is_held: false,
                    prefer_character_input: false,
                }),
                cx,
            );
        });
    })
    .detach();
}

/// 키보드로 누른 조각이 사라졌으면(초점이 없거나 화면에 없는 조각에 남았으면) 돌아올 자리로 초점을 옮긴다.
/// 옮겼으면 `true`.
fn restore_if_lost(window: &mut Window, cx: &mut App) -> bool {
    let id = window.window_handle().window_id();
    let Some(anchors) = cx.try_global::<Anchors>() else {
        return false;
    };
    let Some(pressed) = anchors.pressed.get(&id).cloned() else {
        return false;
    };
    let lost = match window.focused(cx) {
        None => true,
        Some(f) => f == pressed && !window.context_stack().iter().any(|c| c.contains(CONTEXT)),
    };
    if !lost {
        if !pressed.is_focused(window) {
            cx.default_global::<Anchors>().pressed.remove(&id);
        }
        return false;
    }
    let anchor = anchors.home.get(&id).and_then(WeakFocusHandle::upgrade);
    cx.default_global::<Anchors>().pressed.remove(&id);
    match anchor {
        Some(anchor) => {
            window.focus(&anchor, cx);
            true
        }
        None => false,
    }
}

pub trait KeyClick: Sized {
    /// Tab으로 옮겨 오고 Space·Enter로 누를 수 있게 한다.
    fn key_click(self) -> Self;
    /// 초점을 스스로 다루는 조각(고르기 칸)에 초점 테두리만 준다.
    /// Tab 자리는 그 초점 핸들에 `tab_stop(true)`로 정한다 (조각에 `tab_index`를 붙이면 Tab 묶음이 되어 건너뛴다).
    fn focus_ring(self) -> Self;
}

impl KeyClick for Stateful<Div> {
    fn focus_ring(self) -> Self {
        self.focus_visible(|s| s.shadow(ring()))
    }

    fn key_click(self) -> Self {
        self.focusable()
            .tab_index(0)
            .key_context(CONTEXT)
            .focus_visible(|s| s.shadow(ring()))
            // GPUI는 마우스로 누른 조각에 초점을 준다. 조각 자신에 갔으면 누르기 전 초점으로 되돌린다.
            .capture_any_mouse_down(|_, window, cx| {
                let before = window.focused(cx);
                window.defer(cx, move |window, cx| {
                    if window.focused(cx) == before {
                        return;
                    }
                    // 조각 자신에 갔거나, 누른 뒤 조각이 사라져 초점이 어디에도 없을 때만 되돌린다.
                    // 누르는 일이 입력 칸 등으로 초점을 옮겼으면 그대로 둔다.
                    let stack = window.context_stack();
                    if !(on_key_click(window) || stack.is_empty()) {
                        return;
                    }
                    match &before {
                        Some(before) => window.focus(before, cx),
                        None => window.blur(cx),
                    }
                });
            })
            // 키보드로 누르면 그 조각을 기억한다 (사라지면 돌아올 자리로 가려고).
            .on_key_down(|e: &KeyDownEvent, window, cx| {
                let k = &e.keystroke;
                if k.modifiers.modified()
                    || !matches!(k.key.as_str(), "space" | "enter")
                    || !on_key_click(window)
                {
                    return;
                }
                if let Some(pressed) = window.focused(cx) {
                    let id = window.window_handle().window_id();
                    cx.default_global::<Anchors>().pressed.insert(id, pressed);
                }
            })
    }
}

#[cfg(test)]
mod tests {
    use crate::widgets::NoMenu as _;
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::component::input::{Input, InputState};
    use gpui_kit::{
        AppContext as _, Context, Entity, InteractiveElement as _, IntoElement, ParentElement as _,
        Render, StatefulInteractiveElement as _, Styled as _, TestAppContext, Window, div, px,
    };

    use super::KeyClick as _;

    /// 키를 눌렀다 뗀다 (시험 창은 누름만 보내지만 실제 창은 뗌도 보낸다. GPUI 단추 누름은 뗄 때다).
    pub fn tap(cx: &mut gpui_kit::VisualTestContext, keys: &'static str) {
        for key in keys.split(' ') {
            cx.simulate_keystrokes(key);
            let keystroke = gpui_kit::Keystroke::parse(key).unwrap();
            cx.update(|window, cx| {
                window.dispatch_event(
                    gpui_kit::PlatformInput::KeyUp(gpui_kit::KeyUpEvent { keystroke }),
                    cx,
                );
            });
            cx.run_until_parked();
        }
    }

    struct Panel {
        clicks: Rc<Cell<usize>>,
        other: Rc<Cell<usize>>,
        field: Entity<InputState>,
    }

    impl Render for Panel {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let (a, b) = (self.clicks.clone(), self.other.clone());
            div()
                .size_full()
                .flex()
                .gap(px(8.))
                .child(Input::new(&self.field).no_menu().w(px(120.)))
                .child(
                    div()
                        .id("first")
                        .w(px(60.))
                        .h(px(30.))
                        .key_click()
                        .on_click(move |_, _, _| a.set(a.get() + 1)),
                )
                .child(
                    div()
                        .id("second")
                        .w(px(60.))
                        .h(px(30.))
                        .key_click()
                        .on_click(move |_, _, _| b.set(b.get() + 1)),
                )
        }
    }

    /// 아무것도 초점을 받지 않은 창(입력 칸 없이 열린 창)에서도 Tab이 첫 자리로 간다.
    #[gpui_kit::test]
    fn tab_starts_from_an_unfocused_window(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::focus_keys::init(cx);
        });
        let (clicks, other) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let (c2, o2) = (clicks.clone(), other.clone());
        let (_view, cx) = cx.add_window_view(|window, cx| Panel {
            clicks: c2,
            other: o2,
            field: cx.new(|cx| InputState::new(window, cx)),
        });
        cx.run_until_parked();
        assert!(cx.update(|window, cx| window.focused(cx).is_none()));
        tap(cx, "tab tab space");
        assert_eq!((clicks.get(), other.get()), (1, 0));
    }

    /// Tab으로 칸 → 단추 → 단추로 옮겨 가고 Space·Enter로 누른다. 입력 칸의 Space는 글자다.
    #[gpui_kit::test]
    fn tab_reaches_buttons_and_keys_press_them(cx: &mut TestAppContext) {
        run(cx);
    }

    fn run(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::focus_keys::init(cx);
        });
        let (clicks, other) = (Rc::new(Cell::new(0)), Rc::new(Cell::new(0)));
        let (c2, o2) = (clicks.clone(), other.clone());
        let (view, cx) = cx.add_window_view(|window, cx| Panel {
            clicks: c2,
            other: o2,
            field: cx.new(|cx| InputState::new(window, cx)),
        });
        let field = view.read_with(cx, |v, _| v.field.clone());
        cx.update(|window, cx| field.update(cx, |s, cx| s.focus(window, cx)));
        cx.run_until_parked();
        cx.simulate_input("a b");
        cx.run_until_parked();
        assert_eq!(field.read_with(cx, |s, _| s.value().to_string()), "a b");
        assert_eq!(clicks.get(), 0);

        tap(cx, "tab space");
        assert_eq!((clicks.get(), other.get()), (1, 0));
        tap(cx, "enter");
        assert_eq!((clicks.get(), other.get()), (2, 0));
        tap(cx, "tab enter");
        assert_eq!((clicks.get(), other.get()), (2, 1));
        tap(cx, "shift-tab space");
        assert_eq!((clicks.get(), other.get()), (3, 1));
        // 꾸밈 키를 함께 누르면 단추를 누르지 않는다.
        tap(cx, "ctrl-enter");
        assert_eq!((clicks.get(), other.get()), (3, 1));
    }

    struct Dialog {
        focus: gpui_kit::FocusHandle,
        open: bool,
        escapes: usize,
    }

    impl Render for Dialog {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            use gpui_kit::TestSupportExt as _;
            use gpui_kit::prelude::FluentBuilder as _;
            div()
                .id("root")
                .track_focus(&self.focus)
                .size_full()
                .on_key_down(cx.listener(|this, e: &gpui_kit::KeyDownEvent, _, _| {
                    if e.keystroke.key == "escape" {
                        this.escapes += 1;
                    }
                }))
                .when(self.open, |d| {
                    d.child(
                        div()
                            .id("ok")
                            .w(px(60.))
                            .h(px(30.))
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open = false;
                                cx.notify();
                            }))
                            .test_support(),
                    )
                })
        }
    }

    /// 마우스로 누르면 초점을 옮기지 않고, 키보드로 누른 단추가 사라지면 창으로 초점이 돌아와 Esc를 받는다.
    #[gpui_kit::test]
    fn focus_returns_when_the_pressed_button_disappears(cx: &mut TestAppContext) {
        run_dialog(cx);
    }

    fn run_dialog(cx: &mut TestAppContext) {
        use gpui_kit::test::TestWindowExt as _;
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::focus_keys::init(cx);
        });
        let (view, cx) = cx.add_window_view(|_, cx| Dialog {
            focus: cx.focus_handle(),
            open: true,
            escapes: 0,
        });
        let root = view.read_with(cx, |v, _| v.focus.clone());
        cx.update(|window, cx| window.focus(&root, cx));
        cx.run_until_parked();
        // 마우스로 누르면 초점은 창에 그대로
        cx.update(|window, cx| {
            window.render_frame(cx);
            window.click("ok", cx);
        });
        cx.run_until_parked();
        assert!(!view.read_with(cx, |v, _| v.open));
        assert!(cx.update(|window, _| root.is_focused(window)));
        view.update(cx, |v, cx| {
            v.open = true;
            cx.notify();
        });
        cx.run_until_parked();

        tap(cx, "tab");
        assert!(cx.update(|window, _| !root.is_focused(window)));
        tap(cx, "enter");
        assert!(!view.read_with(cx, |v, _| v.open));
        // 다음 키를 받기 전에 창으로 돌아가 창의 Esc 처리가 받는다.
        tap(cx, "escape");
        assert!(cx.update(|window, _| root.is_focused(window)));
        assert_eq!(view.read_with(cx, |v, _| v.escapes), 1);
    }

    /// 누름 처리를 단 곳은 모두 키보드로도 누를 수 있어야 한다 (소스를 훑는다).
    /// 예외: 고르기 칸(스스로 키를 다룬다), gpui-kit 단추(자체 초점), 개발 확인 화면.
    #[test]
    fn every_click_target_is_keyboard_reachable() {
        // 경험치 HUD 탭 단추는 기존처럼 탭 줄 하나가 Tab 자리이고 ←/→로 옮긴다.
        // 트레이 메뉴는 메뉴처럼 방향키로 옮기고 Enter로 고른다(`tray_menu`가 스스로 다룬다).
        // 시각 칸 목록은 칸에서 숫자와 ↑/↓로 바꾼다(줄마다 Tab 자리를 두면 84개가 된다).
        const ALLOWED: &[(&str, usize)] = &[
            ("widgets/time_picker.rs", 1),
            ("widgets/select.rs", 2),
            ("features/lab.rs", 1),
            ("features/xp_detail/mod.rs", 1),
            ("tray_menu.rs", 1),
        ];
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut stack = vec![root.clone()];
        let mut missing = Vec::new();
        let mut seen = 0;
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    stack.push(path);
                    continue;
                }
                let rel = path
                    .strip_prefix(&root)
                    .unwrap()
                    .to_string_lossy()
                    .replace('\\', "/");
                if !rel.ends_with(".rs")
                    || rel.ends_with("tests.rs")
                    || rel.contains("/tests/")
                    || rel == "widgets/testing.rs"
                    || rel == "widgets/key_click.rs"
                {
                    continue;
                }
                let text = std::fs::read_to_string(&path)
                    .unwrap()
                    .replace("\r\n", "\n");
                let code = text.split("#[cfg(test)]\nmod tests {").next().unwrap_or("");
                let mut bare = 0;
                for (at, _) in code.match_indices(".on_click(") {
                    seen += 1;
                    if !code[..at].trim_end().ends_with(".key_click()") {
                        bare += 1;
                    }
                }
                let allowed = ALLOWED
                    .iter()
                    .find(|(f, _)| *f == rel)
                    .map_or(0, |(_, n)| *n);
                if bare != allowed {
                    missing.push(format!(
                        "{rel}: 키보드로 누를 수 없는 곳 {bare}개 (허용 {allowed})"
                    ));
                }
            }
        }
        assert!(seen > 400, "훑은 누름 처리 {seen}개");
        assert!(missing.is_empty(), "{}", missing.join("\n"));
    }
}
