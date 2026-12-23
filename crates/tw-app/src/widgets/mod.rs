//! 여러 창이 함께 쓰는 작은 화면 조각 (단추·카드·제목·설명·켜기 칸·아이콘).

pub mod date_time;
pub mod key_click;
pub mod key_scroll;
pub mod limit;
mod number;
pub mod number_keys;
mod reorder;
pub mod scroll_anchor;
pub mod scrollbar;
mod select;
pub mod selectable;
mod slider;
#[cfg(test)]
pub mod testing;
pub mod time_picker;
pub mod ui;
pub mod virtual_rows;

pub use key_click::KeyClick;
pub use key_scroll::KeyScroll;
pub use number::NumberBox;
pub use reorder::{DragRow, drag_handle_styled, drag_handle_with, drop_row};
pub use select::{Select, close_select};
pub use slider::RangeBar;
pub use time_picker::TimePicker;

use crate::window_look::LetterSpacing as _;
use gpui_kit::prelude::FluentBuilder as _;

/// 입력 칸에 오른쪽 클릭 메뉴를 띄우지 않는다. 기존 Electron 입력 칸은 오른쪽 클릭에 아무 메뉴도 없었고
/// (`context-menu` 처리 없음), 부품 기본 메뉴는 영어(Cut/Copy/Paste/Select All)라 같은 모양으로 비운다.
/// 빈 메뉴는 띄우지 않는다. 잘라내기·복사·붙여넣기는 단축키로 한다([`init_edit_keys`]).
pub trait NoMenu {
    fn no_menu(self) -> Self;
}

impl NoMenu for gpui_kit::component::input::Input {
    fn no_menu(self) -> Self {
        self.context_menu(|menu, _, _| menu)
    }
}

impl NoMenu for gpui_kit::component::input::Textarea {
    fn no_menu(self) -> Self {
        self.context_menu(|menu, _, _| menu)
    }
}

/// 입력 칸 편집 단축키 중 부품에 없는 Chromium(기존 입력 칸) 단축키를 더한다:
/// Ctrl+Shift+Z 다시 하기, Ctrl+Insert 복사, Shift+Insert 붙여넣기, Shift+Delete 잘라내기.
pub fn init_edit_keys(cx: &mut gpui_kit::App) {
    use gpui_kit::KeyBinding;
    use gpui_kit::base::input::{Copy, Cut, Paste, Redo};
    const CONTEXT: &str = "Input";
    cx.bind_keys([
        KeyBinding::new("ctrl-shift-z", Redo, Some(CONTEXT)),
        KeyBinding::new("ctrl-insert", Copy, Some(CONTEXT)),
        KeyBinding::new("shift-insert", Paste, Some(CONTEXT)),
        KeyBinding::new("shift-delete", Cut, Some(CONTEXT)),
    ]);
}
use gpui_kit::*;

use crate::icons::icon_path;
use crate::theme::{alpha, tw};

/// 마우스를 올리면 보이는 풍선 글 (기존 단추의 `title`)
pub fn tip(el: Stateful<Div>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text: SharedString = text.into();
    el.tooltip(move |window, cx| {
        gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
    })
}

/// 단추 사슬 끝에 풍선 글을 붙인다: `.id("x").tip("설명")`
pub trait TipExt {
    fn tip(self, text: impl Into<SharedString>) -> Self;
}

impl TipExt for Stateful<Div> {
    fn tip(self, text: impl Into<SharedString>) -> Self {
        tip(self, text)
    }
}

pub fn icon(name: &str, size: f32, color: u32) -> Svg {
    svg()
        .path(icon_path(name))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

/// 숨 쉬듯 흐려졌다 돌아온다 (기존 Tailwind `animate-pulse`: 2초, 가운데 불투명도 .5배).
/// `on`이 아니면 그대로 그린다. `base`는 원래 불투명도.
pub fn pulse<E: IntoElement + Styled + 'static>(
    el: E,
    id: impl Into<ElementId>,
    on: bool,
    base: f32,
) -> AnimationElement<E> {
    el.with_animation(
        id,
        Animation::new(std::time::Duration::from_secs(2)).repeat(),
        move |el, t| {
            if on {
                let wave = (1. - (t * std::f32::consts::TAU).cos()) / 2.;
                el.opacity(base * (1. - 0.5 * wave))
            } else {
                el.opacity(base)
            }
        },
    )
}

/// 도는 아이콘 (기존 Tailwind `animate-spin`: 1초에 한 바퀴).
pub fn spin_icon(id: impl Into<ElementId>, name: &str, size: f32, color: u32) -> AnyElement {
    icon(name, size, color)
        .with_animation(
            id,
            Animation::new(std::time::Duration::from_secs(1)).repeat(),
            |el, t| el.with_transformation(Transformation::rotate(percentage(t))),
        )
        .into_any_element()
}

pub fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .min_h(px(34.))
        .px(px(10.))
        .py(px(7.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .border_1()
        .flex_none()
        .text_size(px(12.))
        .line_height(relative(1.4))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .when(primary, |d| {
            d.bg(rgb(tw::PURPLE_600))
                .border_color(alpha(tw::WHITE, 0.))
                .text_color(rgb(tw::WHITE))
                .hover(|s| s.bg(rgb(tw::PURPLE_500)))
        })
        .when(!primary, |d| {
            d.bg(alpha(tw::WHITE, 0.03))
                .border_color(alpha(tw::WHITE, 0.12))
                .text_color(rgb(tw::SLATE_300))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.08)).text_color(rgb(tw::WHITE)))
        })
        .child(label.into())
}

/// 게임 위 HUD의 단축키 안내 배지 (기존 `.hud-shortcut-badge`: 10px 굵은 글씨, 어두운 바탕, 옅은 테두리, 모서리 4).
/// 이 동작에 지금 정한 단축키 배지 (기존 `updateHudShortcutsDisplay`: 설정을 바꾸면 글도 바뀐다).
/// 그리는 창은 [`watch_hotkeys`]로 단축키 변경을 지켜봐야 한다.
pub fn hud_shortcut_for(action: tw_core::hotkey::HotkeyAction, cx: &App) -> Div {
    hud_shortcut(tw_core::hotkey::badge_label(
        &crate::app_settings::AppSettings::hotkeys(cx),
        action,
    ))
}

/// 단축키를 바꾸면 다시 그린다.
pub fn watch_hotkeys<V: 'static>(cx: &mut Context<V>) -> Subscription {
    cx.observe_global::<crate::app_settings::AppSettings>(|_, cx| cx.notify())
}

pub fn hud_shortcut(text: impl Into<SharedString>) -> Div {
    let text: SharedString = text.into();
    div()
        .flex_none()
        .px(px(4.5))
        .py(px(1.))
        .rounded(px(4.))
        .border_1()
        .border_color(crate::theme::alpha(0xffffff, 0.16))
        .bg(crate::theme::alpha(0x0f172a, 0.65))
        .shadow(vec![BoxShadow {
            color: crate::theme::alpha(0x000000, 0.35).into(),
            offset: point(px(0.), px(1.)),
            blur_radius: px(2.),
            spread_radius: px(0.),
            inset: false,
        }])
        .text_size(px(10.))
        .line_height(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(crate::theme::alpha(0xe2e8f0, 0.85))
        .letter_spacing(0.02)
        .child(text)
}

pub fn card() -> Div {
    div()
        .p(px(16.))
        .rounded(px(16.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .flex()
        .flex_col()
        .gap(px(16.))
}

pub fn heading(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::WHITE))
        .child(text.into())
}

pub fn note(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .line_height(relative(1.65))
        .text_color(rgb(tw::SLATE_400))
        .child(text.into())
}

/// 네모 체크 칸의 그림 (누르는 일은 감싼 줄이 맡는다)
pub fn check_mark(on: bool, size: f32, color: u32) -> Div {
    div()
        .size(px(size))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .when(on, |d| {
            d.bg(rgb(color))
                .border_color(rgb(color))
                .child(icon("check", size * 0.8, tw::WHITE))
        })
        .when(!on, |d| {
            d.bg(alpha(tw::BLACK, 0.4))
                .border_color(alpha(tw::WHITE, 0.2))
        })
}

/// 계산기 창의 작은 입력 칸 (13px 굵은 글자, 8px 모서리). 공용 입력 칸(`.ui-input`)은 `Input`을 그대로 쓴다.
pub fn tool_input(
    state: &Entity<gpui_kit::component::input::InputState>,
) -> gpui_kit::component::input::Input {
    gpui_kit::component::input::Input::new(state)
        .no_menu()
        .text_size(px(13.))
        .font_weight(FontWeight::BOLD)
        .rounded(px(8.))
}

/// 한 줄 입력 칸의 높이를 정한다. `Input::h`는 여러 줄 칸에만 듣는다.
pub fn input_height(
    input: gpui_kit::component::input::Input,
    height: f32,
) -> gpui_kit::component::input::Input {
    Styled::h(input, px(height))
}

/// 알림·게시판 창의 어두운 입력 칸 (12px 글자, 검은 바탕)
pub fn dark_input(
    state: &Entity<gpui_kit::component::input::InputState>,
    height: f32,
) -> gpui_kit::component::input::Input {
    let input = gpui_kit::component::input::Input::new(state)
        .no_menu()
        .text_size(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_color(alpha(tw::WHITE, 0.1));
    input_height(input, height)
}

/// 켜면 옅은 바탕에 손잡이가 그 색이 되는 큰 켜기·끄기 칸 (지정 단어·디스코드 알림의 `.switch`)
pub fn tinted_switch(id: SharedString, on: bool, enabled: bool, color: u32) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .w(px(44.))
        .h(px(24.))
        .rounded(px(12.))
        .border_1()
        .px(px(3.))
        .flex()
        .items_center()
        .when(on, |d| {
            d.justify_end()
                .bg(alpha(color, 0.2))
                .border_color(alpha(color, 0.4))
        })
        .when(!on, |d| {
            d.bg(alpha(tw::WHITE, 0.1))
                .border_color(alpha(tw::WHITE, 0.05))
        })
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.opacity(0.4))
        .child(
            div()
                .size(px(16.))
                .rounded_full()
                .bg(rgb(if on { color } else { tw::SLATE_400 })),
        )
}

/// 물음표에 마우스를 올리면 설명을 보인다 (`data-tooltip`)
/// 물음표 풍선 (기존 `help-circle text-slate-500 hover:text-slate-300`)
pub fn help_tip(id: impl Into<ElementId>, text: &'static str) -> Stateful<Div> {
    let id: ElementId = id.into();
    let group = SharedString::from(format!("help-{id}"));
    div()
        .id(id)
        .group(group.clone())
        .flex_none()
        // 기존 `.cursor-help`: 물음표 커서
        .cursor(crate::window_look::HELP_CURSOR)
        .child(
            icon("circle-question-mark", 12., tw::SLATE_500)
                .group_hover(group, |s| s.text_color(rgb(tw::SLATE_300))),
        )
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(text).build(window, cx)
        })
}

/// 켜기·끄기 칸 (`.ui-switch`)
pub fn switch(id: SharedString, on: bool, enabled: bool) -> Stateful<Div> {
    colored_switch(id, on, enabled, tw::PURPLE_500)
}

/// 켰을 때 색을 고르는 켜기·끄기 칸
pub fn colored_switch(id: SharedString, on: bool, enabled: bool, color: u32) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .w(px(36.))
        .h(px(20.))
        .rounded(px(10.))
        .p(px(3.))
        .flex()
        .when(on, |d| d.justify_end().bg(rgb(color)))
        .when(!on, |d| d.bg(alpha(tw::WHITE, 0.1)))
        .when(enabled, |d| d.cursor_pointer())
        .when(!enabled, |d| d.opacity(0.4))
        .child(div().size(px(14.)).rounded(px(7.)).bg(rgb(if on {
            tw::WHITE
        } else {
            tw::SLATE_300
        })))
}

/// 프로필별 설정 창 머리 아래의 "설정 프로필" 띠 (기존 `profile-settings-page.ts`의 `.profile-settings-context`).
/// 프로필을 쓰는 중일 때만 보인다. `tool`은 도구 창 색(`.tool-shell`이면 옅은 바탕과 굵은 색 글),
/// `common`은 모든 프로필에 공통인 설정 안내, `status`는 저장 중·실패 같은 알림(`true`면 실패).
/// 지금 프로필의 이름(없으면 "기본 프로필")과 서버 이름
pub fn active_profile_label(cx: &App) -> Option<(String, &'static str)> {
    let model = cx
        .try_global::<crate::recording::RecordingModelHandle>()?
        .0
        .read(cx);
    let id = model.active.as_deref()?;
    let row = model.profiles.iter().find(|p| p.id == id)?;
    let name = if row.name.is_empty() {
        "기본 프로필".to_string()
    } else {
        row.name.clone()
    };
    Some((name, crate::recording::server_name(row.server)))
}

/// 프로필을 골라야 바꿀 수 있다는 안내 (프로필 설정을 다루는 창 공통)
pub const NO_PROFILE: &str = "프로필을 고른 뒤 바꿀 수 있습니다.";

/// 프로필 창을 여는 "프로필 선택" 단추 (기존 시간 측정 창의 단추와 같다)
pub fn choose_profile_button() -> impl IntoElement {
    ui_button("choose-profile", "프로필 선택")
        .flex_none()
        .min_h(px(28.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(8.))
        .text_size(px(12.))
        .key_click()
        .on_click(|_, _, cx| {
            let _ = crate::window_registry::WindowRegistry::open(crate::features::profiles::ID, cx);
        })
        .test_support()
}

/// 안내 상자에 글을 넣는다. 고른 프로필이 없으면 바로 고를 수 있게 단추를 함께 둔다.
pub fn profile_message(
    notice: Stateful<Div>,
    text: impl Into<SharedString>,
    cx: &App,
) -> Stateful<Div> {
    let text = text.into();
    if active_profile_label(cx).is_some() {
        return notice.child(text);
    }
    notice
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(div().flex_1().min_w_0().child(text))
        .child(choose_profile_button())
}

pub fn profile_context(
    cx: &App,
    tool: Option<u32>,
    common: Option<&'static str>,
    status: Option<(&str, bool)>,
) -> Option<AnyElement> {
    profile_context_with(cx, tool, common, status, None)
}

/// [`profile_context`]에 제목 오른쪽 단추(기존 `.profile-settings-context-row > button`,
/// 저장하지 않은 변경이 있을 때의 "변경 내용 저장")를 더한 것
pub fn profile_context_with(
    cx: &App,
    tool: Option<u32>,
    common: Option<&'static str>,
    status: Option<(&str, bool)>,
    action: Option<AnyElement>,
) -> Option<AnyElement> {
    let (name, server) = active_profile_label(cx)?;
    let title = format!("설정 프로필: {name} · {server}");
    // 기존 `p.ui-description`: 12px, `--ui-secondary`(slate-300), 줄 1.65
    let description = |text: String, error: bool| {
        div()
            .mt(px(4.))
            .text_size(px(12.))
            .line_height(relative(1.65))
            .text_color(rgb(if error { tw::ROSE_300 } else { tw::SLATE_300 }))
            .child(text)
    };
    Some(
        div()
            .id("profile-context")
            .flex_none()
            .px(px(16.))
            .py(px(8.))
            .border_b_1()
            .border_color(alpha(tw::WHITE, 0.08))
            .text_size(px(14.))
            .text_color(rgb(tw::SLATE_300))
            .when_some(tool, |d, c| d.bg(alpha(c, 0.04)))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(12.))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .when_some(tool, |d, c| {
                                d.text_color(rgb(c)).font_weight(FontWeight::BOLD)
                            })
                            .child(title),
                    )
                    .children(action),
            )
            .when_some(status.filter(|s| !s.0.is_empty()), |d, (text, error)| {
                d.child(description(text.to_string(), error))
            })
            .when_some(common, |d, text| {
                d.child(description(text.to_string(), false))
            })
            .test_support()
            .into_any_element(),
    )
}

/// 기존 `.ui-button` (보통 크기): 흰 12% 테두리, 옅은 바탕, 14px 600, 올리면 밝아진다.
pub fn ui_button(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    ui_button_base(id, label)
        .text_color(rgb(tw::SLATE_300))
        .hover(|s| s.bg(alpha(tw::WHITE, 0.08)).text_color(rgb(tw::WHITE)))
}

/// 기존 `.ui-button.ui-button-danger` (붉은 글, 올리면 붉은 바탕·테두리)
pub fn ui_button_danger(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    ui_button_base(id, label)
        .text_color(rgb(tw::RED_400))
        .hover(|s| {
            s.bg(alpha(tw::RED_500, 0.1))
                .border_color(alpha(tw::RED_500, 0.3))
        })
}

fn ui_button_base(id: impl Into<ElementId>, label: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .min_h(px(38.))
        .px(px(14.))
        .py(px(8.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.12))
        .bg(alpha(tw::WHITE, 0.03))
        .text_size(px(14.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor_pointer()
        .child(label)
}

thread_local! {
    /// 지금 그리는 창에서 초점을 가진 칸 ([`note_focus`]가 그 창을 그리기 시작할 때 적는다)
    static FOCUSED: std::cell::RefCell<Option<gpui_kit::FocusHandle>> = const { std::cell::RefCell::new(None) };
}

/// 창을 그리기 시작할 때 부른다. 이어서 만드는 [`FocusAccent`] 칸이 초점을 가졌는지 안다.
pub fn note_focus(window: &gpui_kit::Window, cx: &gpui_kit::App) {
    let focused = window.focused(cx);
    FOCUSED.with(|f| *f.borrow_mut() = focused);
}

/// 이 입력 칸이 지금 그리는 창에서 초점을 가졌는가 ([`note_focus`] 뒤에 부른다, 기존 `:focus-within`)
pub fn has_focus(
    state: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
    cx: &gpui_kit::App,
) -> bool {
    let handle = state.read(cx).focus_handle(cx);
    FOCUSED.with(|f| f.borrow().as_ref() == Some(&handle))
}

/// 기존 창마다 다른 입력 칸 초점 테두리 색 (`focus:border-…`). 공통 보라 테두리 대신 이 색을 쓴다.
pub trait FocusAccent {
    fn focus_accent(
        self,
        state: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
        color: impl Into<gpui_kit::Hsla>,
        cx: &gpui_kit::App,
    ) -> Self;
}

/// 초점을 가진 입력 칸 모양 (기존 창 CSS `:focus` 규칙): 테두리 색, 바깥 빛(`box-shadow: 0 0 0 N색`), 바탕.
#[derive(Clone, Copy)]
pub struct FocusLook {
    pub border: gpui_kit::Hsla,
    /// 바깥으로 번지는 띠 (두께 px, 색)
    pub ring: Option<(f32, gpui_kit::Hsla)>,
    /// 0 0 N 퍼지는 빛 (흐림 px, 색) — 기존 `0 0 15px …`
    pub glow: Option<(f32, gpui_kit::Hsla)>,
    pub bg: Option<gpui_kit::Hsla>,
}

impl FocusLook {
    pub fn border(color: impl Into<gpui_kit::Hsla>) -> Self {
        Self {
            border: color.into(),
            ring: None,
            glow: None,
            bg: None,
        }
    }

    pub fn ring(mut self, width: f32, color: impl Into<gpui_kit::Hsla>) -> Self {
        self.ring = Some((width, color.into()));
        self
    }

    pub fn glow(mut self, blur: f32, color: impl Into<gpui_kit::Hsla>) -> Self {
        self.glow = Some((blur, color.into()));
        self
    }

    pub fn bg(mut self, color: impl Into<gpui_kit::Hsla>) -> Self {
        self.bg = Some(color.into());
        self
    }

    /// 칸을 감싼 틀(`appearance(false)` 입력 칸의 바깥)에, 칸이 초점을 가졌을 때만 입힌다.
    pub fn when_focused<E: Styled>(
        self,
        el: E,
        state: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
        cx: &gpui_kit::App,
    ) -> E {
        if has_focus(state, cx) {
            self.apply(el)
        } else {
            el
        }
    }

    /// 칸(또는 칸을 감싼 틀)에 이 모양을 입힌다.
    pub fn apply<E: Styled>(self, el: E) -> E {
        let mut shadows = Vec::new();
        if let Some((w, c)) = self.ring {
            shadows.push(BoxShadow {
                color: c,
                offset: point(px(0.), px(0.)),
                blur_radius: px(0.),
                spread_radius: px(w),
                inset: false,
            });
        }
        if let Some((b, c)) = self.glow {
            shadows.push(BoxShadow {
                color: c,
                offset: point(px(0.), px(0.)),
                blur_radius: px(b),
                spread_radius: px(0.),
                inset: false,
            });
        }
        let el = el.border_color(self.border);
        let el = match self.bg {
            Some(bg) => el.bg(bg),
            None => el,
        };
        if shadows.is_empty() {
            el
        } else {
            el.shadow(shadows)
        }
    }
}

/// 입력 칸에 초점 모양 [`FocusLook`]을 붙인다 ([`note_focus`] 뒤에 부른다).
pub trait FocusLookExt {
    fn focus_look(
        self,
        state: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
        look: FocusLook,
        cx: &gpui_kit::App,
    ) -> Self;
}

impl FocusLookExt for gpui_kit::component::input::Input {
    fn focus_look(
        self,
        state: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
        look: FocusLook,
        cx: &gpui_kit::App,
    ) -> Self {
        let focused = has_focus(state, cx);
        let input = self.focus_bordered(false);
        if focused { look.apply(input) } else { input }
    }
}

impl FocusAccent for gpui_kit::component::input::Input {
    fn focus_accent(
        self,
        state: &gpui_kit::Entity<gpui_kit::component::input::InputState>,
        color: impl Into<gpui_kit::Hsla>,
        cx: &gpui_kit::App,
    ) -> Self {
        let focused = has_focus(state, cx);
        let input = self.focus_bordered(false);
        if focused {
            input.border_color(color.into())
        } else {
            input
        }
    }
}

#[cfg(test)]
mod hud_shortcut_tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AppContext as _, Context, IntoElement, ParentElement as _, Render, Subscription,
        TestAppContext, Window, WindowOptions, div,
    };
    use tw_core::hotkey::{HotkeyAction, KeyChord};

    use crate::app_settings::AppSettings;

    /// 단축키 배지를 그리고, 그린 글을 남긴다.
    struct Probe {
        shown: String,
        _hotkeys: Subscription,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            self.shown = tw_core::hotkey::badge_label(
                &AppSettings::hotkeys(cx),
                HotkeyAction::ToggleXpSession,
            );
            div().child(super::hud_shortcut_for(HotkeyAction::ToggleXpSession, cx))
        }
    }

    /// 기존 `updateHudShortcutsDisplay`: 단축키를 바꾸면 HUD 배지 글도 바뀐다.
    #[gpui_kit::test]
    fn badge_follows_changed_hotkey(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            AppSettings::init(
                Box::new(crate::app_settings::memory::MemorySettings::default()),
                cx,
            );
        });
        let (h, probe) = cx.update(|cx| {
            let mut made = None;
            let h = gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                let v = cx.new(|cx| Probe {
                    shown: String::new(),
                    _hotkeys: super::watch_hotkeys(cx),
                });
                made = Some(v.clone());
                v
            })
            .unwrap()
            .0;
            (h, made.unwrap())
        });
        cx.run_until_parked();
        assert_eq!(probe.read_with(cx, |p, _| p.shown.clone()), "C+S+Z");
        cx.update(|cx| {
            AppSettings::update(cx, |s| {
                s.hotkeys
                    .retain(|(a, _)| *a != HotkeyAction::ToggleXpSession);
                s.hotkeys.push((
                    HotkeyAction::ToggleXpSession,
                    KeyChord {
                        ctrl: true,
                        shift: false,
                        alt: true,
                        key: 'q',
                    },
                ));
            })
        });
        cx.update_window(h, |_, window, cx| window.render_frame(cx))
            .unwrap();
        assert_eq!(probe.read_with(cx, |p, _| p.shown.clone()), "C+A+Q");
    }
}
