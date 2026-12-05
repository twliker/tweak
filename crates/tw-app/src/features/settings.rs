//! 환경 설정: 단축키 변경, 오버레이 위치 초기화, 설정 파일 상태.
//!
//! 기능 계약 — 단축키 변경
//! - "변경"을 누르면 다음 키 입력을 새 단축키로 받는다. Esc는 취소다.
//! - 받는 동안에는 전역 단축키를 잠시 모두 해제한다. 등록된 단축키는 창보다 먼저 가로채여서
//!   지금 쓰는 조합을 다시 입력할 수 없기 때문이다. 끝나면(성공·취소·창 닫기) 다시 등록한다.
//! - Ctrl 또는 Alt가 없는 조합, 영문자·숫자가 아닌 키, 다른 동작과 겹치는 조합은 받지 않고
//!   이유를 보여 준 뒤 계속 입력을 기다린다(`tw_core::rebind`).
//! - 저장은 `AppSettings::update`가 바로 한다. 등록 결과(다른 프로그램이 사용 중 등)는 HUD와
//!   이 화면의 상태 문구로 보인다.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::{BindingError, HotkeyAction, KeyChord, default_bindings, rebind};

use crate::app_settings::AppSettings;
use crate::feature::{Feature, FeatureId};
use crate::game_model::GameModelHandle;
use crate::theme;

pub const ID: FeatureId = FeatureId("settings");

pub struct SettingsPanel;

impl Feature for SettingsPanel {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "환경 설정"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(160.), px(160.)),
                size: size(px(820.), px(620.)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("TWeak 환경 설정".into()),
                ..Default::default()
            }),
            window_min_size: Some(size(px(800.), px(600.))),
            ..Default::default()
        };
        let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
            // 입력을 받는 중에 창을 닫아도 단축키가 다시 등록되게 한다.
            window.on_window_should_close(cx, |_, cx| {
                AppSettings::set_capturing_hotkey(cx, false);
                true
            });
            cx.new(SettingsView::new)
        })?;
        Ok(handle)
    }
}

pub struct SettingsView {
    focus: FocusHandle,
    capturing: Option<HotkeyAction>,
    message: Option<(SharedString, bool)>,
    _settings: Subscription,
}

impl SettingsView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        Self {
            focus: cx.focus_handle(),
            capturing: None,
            message: None,
            _settings: cx.observe_global::<AppSettings>(|_, cx| cx.notify()),
        }
    }

    fn start_capture(&mut self, action: HotkeyAction, window: &mut Window, cx: &mut Context<Self>) {
        self.capturing = Some(action);
        self.message = Some((
            format!(
                "'{}'에 쓸 새 단축키를 누르세요. 취소는 Esc입니다.",
                action.label()
            )
            .into(),
            false,
        ));
        AppSettings::set_capturing_hotkey(cx, true);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn stop_capture(&mut self, cx: &mut Context<Self>) {
        self.capturing = None;
        AppSettings::set_capturing_hotkey(cx, false);
    }

    fn on_key(&mut self, event: &KeyDownEvent, cx: &mut Context<Self>) {
        let Some(action) = self.capturing else {
            return;
        };
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        if key == "escape" {
            self.stop_capture(cx);
            self.message = None;
            cx.notify();
            return;
        }
        // 보조키만 누른 상태는 아직 조합이 끝나지 않은 것이다.
        if matches!(
            key,
            "shift" | "control" | "alt" | "platform" | "function" | ""
        ) {
            return;
        }
        let mut chars = key.chars();
        let result = match (chars.next(), chars.next()) {
            (Some(c), None) => {
                let chord = KeyChord {
                    ctrl: keystroke.modifiers.control,
                    shift: keystroke.modifiers.shift,
                    alt: keystroke.modifiers.alt,
                    key: c.to_ascii_uppercase(),
                };
                rebind(&AppSettings::get(cx).hotkeys, action, chord).map(|next| (chord, next))
            }
            _ => Err(BindingError::UnsupportedKey),
        };
        match result {
            Ok((chord, next)) => {
                AppSettings::update(cx, |s| s.hotkeys = next);
                self.stop_capture(cx);
                self.message = Some((
                    format!("'{}' 단축키를 {chord}로 바꿨습니다.", action.label()).into(),
                    false,
                ));
            }
            Err(e) => self.message = Some((e.to_string().into(), true)),
        }
        cx.notify();
    }

    fn reset_hotkeys(&mut self, cx: &mut Context<Self>) {
        self.stop_capture(cx);
        AppSettings::update(cx, |s| s.hotkeys = default_bindings());
        self.message = Some(("단축키를 기본값으로 되돌렸습니다.".into(), false));
        cx.notify();
    }

    fn reset_positions(&mut self, cx: &mut Context<Self>) {
        AppSettings::update(cx, |s| s.positions.clear());
        self.message = Some(("오버레이 위치를 기본 위치로 되돌렸습니다.".into(), false));
        cx.notify();
    }
}

fn section(title: &'static str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_3()
        .p_4()
        .rounded_lg()
        .bg(theme::card())
        .border_1()
        .border_color(theme::border_subtle())
        .child(
            div()
                .text_base()
                .font_weight(FontWeight::BOLD)
                .text_color(theme::brand())
                .child(title),
        )
}

impl Render for SettingsView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let settings = AppSettings::get(cx);
        let unavailable = cx
            .try_global::<GameModelHandle>()
            .map(|h| h.0.read(cx).unavailable_hotkeys.clone())
            .unwrap_or_default();

        let rows: Vec<_> = HotkeyAction::ALL
            .into_iter()
            .map(|action| {
                let chord = settings
                    .hotkeys
                    .iter()
                    .find(|(a, _)| *a == action)
                    .map(|(_, c)| c.to_string());
                let capturing = self.capturing == Some(action);
                let status = if capturing {
                    Some(("입력 대기 중", theme::brand()))
                } else if unavailable.contains(&action) {
                    Some(("다른 프로그램이 사용 중", theme::danger()))
                } else {
                    None
                };
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().w(px(260.)).text_sm().child(action.label()))
                    .child(
                        div()
                            .id(SharedString::from(format!("chord-{}", action.key())))
                            .w(px(160.))
                            .text_sm()
                            .text_color(theme::text_secondary())
                            .child(chord.unwrap_or_else(|| "등록 안 됨".into())),
                    )
                    .child(
                        Button::new(SharedString::from(format!("change-{}", action.key())))
                            .label("변경")
                            .when(capturing, |b| b.primary())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_capture(action, window, cx)
                            })),
                    )
                    .when_some(status, |el, (text, color)| {
                        el.child(div().text_xs().text_color(color).child(text))
                    })
            })
            .collect();

        let load_notice = AppSettings::load_notice(cx).map(str::to_owned);
        let save_error = AppSettings::last_save_error(cx).map(str::to_owned);
        let message = self.message.clone();

        div()
            .id("settings")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_key(event, cx)))
            .size_full()
            // 단축키가 늘어 창보다 길어질 수 있다
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .bg(theme::panel_glass())
            .text_color(theme::text_primary())
            .child(
                section("단축키")
                    .children(rows)
                    .child(
                        div().flex().child(
                            Button::new("reset-hotkeys")
                                .label("기본값으로")
                                .on_click(cx.listener(|this, _, _, cx| this.reset_hotkeys(cx))),
                        ),
                    ),
            )
            .child(
                section("오버레이 위치")
                    .child(
                        div()
                            .text_sm()
                            .text_color(theme::text_secondary())
                            .child("클릭 투과를 끄면 HUD를 끌어서 옮길 수 있습니다. 옮긴 위치는 게임 창을 기준으로 기억합니다."),
                    )
                    .child(
                        div().flex().child(
                            Button::new("reset-positions")
                                .label("위치 초기화")
                                .on_click(cx.listener(|this, _, _, cx| this.reset_positions(cx))),
                        ),
                    ),
            )
            .when_some(message, |el, (text, error)| {
                el.child(
                    div()
                        .id("settings-message")
                        .text_sm()
                        .text_color(if error { theme::danger() } else { theme::success() })
                        .child(text),
                )
            })
            .when_some(load_notice, |el, text| {
                el.child(div().text_sm().text_color(theme::danger()).child(text))
            })
            .when_some(save_error, |el, text| {
                el.child(div().text_sm().text_color(theme::danger()).child(text))
            })
    }
}

#[cfg(test)]
mod tests {
    // `use super::*`를 쓰면 gpui_kit의 `test` 모듈이 기본 `#[test]`를 가려 매크로가 무한 재귀한다.
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AnyWindowHandle, AppContext as _, Bounds, Point, TestAppContext, WindowBounds,
        WindowOptions, px, size,
    };
    use tw_core::HotkeyAction;

    use super::SettingsView;
    use crate::app_settings::AppSettings;
    use crate::app_settings::memory::MemorySettings;

    fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, MemorySettings) {
        let store = MemorySettings::default();
        let repo = store.clone();
        let handle = cx.update(|cx| {
            gpui_kit::init(cx);
            AppSettings::init(Box::new(repo), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds {
                    origin: Point::default(),
                    // 스크롤 없이 모든 단추가 보이는 높이
                    size: size(px(820.), px(900.)),
                })),
                ..Default::default()
            };
            gpui_kit::open_window(options, cx, |_, cx| cx.new(SettingsView::new))
                .expect("open window")
                .0
        });
        (handle, store)
    }

    fn saved_dock(store: &MemorySettings) -> Option<String> {
        store.0.borrow().as_ref().and_then(|s| {
            s.hotkeys
                .iter()
                .find(|(a, _)| *a == HotkeyAction::ToggleDock)
                .map(|(_, c)| c.to_string())
        })
    }

    #[gpui_kit::test]
    fn changes_a_hotkey_through_the_ui(cx: &mut TestAppContext) {
        let (handle, store) = open(cx);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("change-toggle_dock", cx);
            assert!(
                cx.global::<AppSettings>().capturing_hotkey,
                "입력 대기 중에는 전역 단축키를 해제"
            );
            window.press("ctrl-shift-k", cx);
            assert!(!cx.global::<AppSettings>().capturing_hotkey);
        })
        .unwrap();
        assert_eq!(saved_dock(&store).as_deref(), Some("Ctrl+Shift+K"));
    }

    #[gpui_kit::test]
    fn rejects_duplicate_and_unsafe_chords(cx: &mut TestAppContext) {
        let (handle, store) = open(cx);
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("change-toggle_dock", cx);
            window.press("ctrl-shift-t", cx); // 클릭 투과와 겹침
            window.press("shift-k", cx); // Ctrl/Alt 없음
            // 받지 않았으므로 계속 입력 대기 중이다.
            assert!(cx.global::<AppSettings>().capturing_hotkey);
            window.press("escape", cx);
            assert!(!cx.global::<AppSettings>().capturing_hotkey);
        })
        .unwrap();
        assert_eq!(saved_dock(&store), None, "저장하지 않음");
    }

    #[gpui_kit::test]
    fn resets_overlay_positions(cx: &mut TestAppContext) {
        let (handle, store) = open(cx);
        cx.update(|cx| {
            AppSettings::update(cx, |s| {
                s.positions.insert(
                    "status-hud".into(),
                    tw_core::RelativePosition::new(tw_core::GameCorner::TopRight, -10, 10),
                );
            })
        });
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("reset-positions", cx);
        })
        .unwrap();
        assert!(store.0.borrow().as_ref().unwrap().positions.is_empty());
    }
}
