//! 업데이트 창 (기존 `splash.html`): 켤 때 업데이트를 확인하는 동안과, 업데이트로 앱을 잠근 동안 보인다.
//!
//! - 상태는 [`crate::updater::Updater::splash`]를 그린다(문구는 [`tw_core::update::splash_text`]).
//! - 항상 위에 뜨고 포커스를 가져가지 않는다. 저장하지 않은 입력을 묻는 동안은 숨는다(기존 `whileSplashYieldsToPrompt`).
//! - 필수 Store 업데이트를 설치하지 못하면 "다시 시도"·"Store 열기" 단추를 보인다.

use crate::widgets::KeyClick as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::update::{SplashStatus, splash_text};

use crate::theme::{alpha, tw};
use crate::updater::Updater;

#[derive(Default)]
struct SplashWindow(Option<AnyWindowHandle>);
impl Global for SplashWindow {}

/// 업데이트 창의 Win32 핸들 (없으면 `None`)
pub fn hwnd(cx: &mut App) -> Option<isize> {
    let handle = cx.try_global::<SplashWindow>()?.0?;
    handle
        .update(cx, |_, window, _| crate::platform::raw_hwnd(window))
        .ok()
        .flatten()
}

/// 업데이트 창이 떠 있는지
#[cfg(test)]
pub fn is_open(cx: &App) -> bool {
    cx.try_global::<SplashWindow>()
        .is_some_and(|w| w.0.is_some())
}

/// 상태에 맞춰 업데이트 창을 열거나 닫는다.
pub fn sync(cx: &mut App) {
    let Some(updater) = Updater::try_global(cx) else {
        return;
    };
    let wanted = {
        let u = updater.read(cx);
        u.splash.is_some()
            && (u.waiting_to_launch() || crate::all_windows::update_locked(cx))
            && !crate::all_windows::update_yielding(cx)
    };
    let open = cx.default_global::<SplashWindow>().0;
    match (wanted, open) {
        (true, None) => {
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                    None,
                    size(px(320.), px(380.)),
                    cx,
                ))),
                titlebar: None,
                focus: false,
                show: true,
                kind: WindowKind::PopUp,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Transparent,
                ..Default::default()
            };
            let opened = gpui_kit::open_window(options, cx, |window, cx| {
                if let Some(hwnd) = crate::platform::raw_hwnd(window) {
                    tw_win32::OverlayWindow::from_raw(hwnd).prepare();
                }
                cx.new(|cx| {
                    let updater = Updater::try_global(cx).expect("업데이트");
                    SplashView {
                        _observe: cx.observe(&updater, |_, _, cx| cx.notify()),
                    }
                })
            });
            match opened {
                Ok((handle, _)) => {
                    crate::overlay::clear_root_background(handle, cx);
                    cx.global_mut::<SplashWindow>().0 = Some(handle)
                }
                Err(e) => eprintln!("[UPDATER] 업데이트 창을 열지 못했습니다: {e:#}"),
            }
        }
        (false, Some(handle)) => {
            cx.global_mut::<SplashWindow>().0 = None;
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
        _ => {}
    }
}

struct SplashView {
    _observe: Subscription,
}

impl Render for SplashView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status = Updater::try_global(cx)
            .and_then(|u| u.read(cx).splash.clone())
            .unwrap_or(SplashStatus::Checking { store: false });
        let (text, label, action) = splash_text(&status);
        let percent = match status {
            SplashStatus::Downloading { percent, .. } => Some(percent),
            SplashStatus::Ready => Some(100),
            _ => None,
        };
        let ready = status == SplashStatus::Ready;
        let store_actions = status == SplashStatus::StoreActionRequired;
        div()
            .id("update-splash")
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(24.))
            .p(px(36.))
            .rounded(px(40.))
            .border_1()
            .border_color(alpha(tw::PURPLE_500, 0.3))
            .bg(rgba(0x0f121ed9))
            // 기존 `.floating`(3초 위아래 10px)과 오른쪽 아래 도는 `#spinnerBadge`
            .child(
                div()
                    .relative()
                    .child(
                        div()
                            .size(px(96.))
                            .rounded(px(30.))
                            .border_1()
                            .border_color(alpha(tw::WHITE, 0.1))
                            .bg(alpha(tw::WHITE, 0.05))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(
                                img(std::sync::Arc::new(Image::from_bytes(
                                    ImageFormat::Png,
                                    crate::tray::ICON_PNG.to_vec(),
                                )))
                                .size(px(68.))
                                .aspect_square()
                                .object_fit(ObjectFit::Contain),
                            ),
                    )
                    .when(percent.is_none() && !store_actions, |d| {
                        d.child(
                            div()
                                .absolute()
                                .bottom(px(-4.))
                                .right(px(-4.))
                                .p(px(8.))
                                .rounded(px(12.))
                                .bg(alpha(0x131728, 0.9))
                                .border_1()
                                .border_color(alpha(tw::PURPLE_500, 0.4))
                                .child(crate::widgets::spin_icon(
                                    "splash-spin",
                                    "loader-circle",
                                    16.,
                                    tw::PURPLE_400,
                                )),
                        )
                    })
                    .with_animation(
                        "splash-float",
                        Animation::new(std::time::Duration::from_secs(3)).repeat(),
                        |el, t| {
                            let wave = (1. - (t * std::f32::consts::TAU).cos()) / 2.;
                            el.top(px(-10. * wave))
                        },
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(8.))
                    .child(
                        div()
                            .text_size(px(28.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::WHITE))
                            .child("TWeak"),
                    )
                    .child(
                        div()
                            .id("update-splash-status")
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_300))
                            .child(text)
                            .test_support(),
                    ),
            )
            .child(
                div()
                    .w_full()
                    .flex()
                    .flex_col()
                    .gap(px(10.))
                    .child(
                        div()
                            .w_full()
                            .h(px(8.))
                            .rounded_full()
                            .bg(alpha(tw::BLACK, 0.4))
                            .border_1()
                            .border_color(alpha(tw::WHITE, 0.05))
                            .overflow_hidden()
                            .relative()
                            .child(match percent {
                                Some(p) => div()
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgb(tw::PURPLE_500))
                                    .w(relative(p as f32 / 100.))
                                    .into_any_element(),
                                // 확인 중: 기존 `loading-move` 1.8초 (너비 0→45%→0, 왼쪽 -10%→30%→110%)
                                None => div()
                                    .absolute()
                                    .top_0()
                                    .h_full()
                                    .rounded_full()
                                    .bg(rgb(tw::PURPLE_500))
                                    .with_animation(
                                        "splash-loading",
                                        Animation::new(std::time::Duration::from_millis(1800))
                                            .repeat(),
                                        |el, t| {
                                            let e = |x: f32| x * x * (3. - 2. * x);
                                            let (w, l) = if t < 0.5 {
                                                let k = e(t / 0.5);
                                                (0.45 * k, -0.1 + 0.4 * k)
                                            } else {
                                                let k = e((t - 0.5) / 0.5);
                                                (0.45 * (1. - k), 0.3 + 0.8 * k)
                                            };
                                            el.w(relative(w)).left(relative(l))
                                        },
                                    )
                                    .into_any_element(),
                            }),
                    )
                    .child(
                        div()
                            .flex()
                            .justify_between()
                            .px(px(4.))
                            .text_size(px(9.))
                            .font_weight(FontWeight::BOLD)
                            .child(
                                div()
                                    .text_color(rgb(tw::SLATE_400))
                                    .child(label.to_uppercase()),
                            )
                            .child(
                                div()
                                    .text_color(if ready {
                                        alpha(tw::GREEN_500, 0.8)
                                    } else {
                                        rgb(tw::PURPLE_400)
                                    })
                                    .child(action.to_uppercase()),
                            ),
                    )
                    .when(store_actions, |c| {
                        c.child(
                            div()
                                .flex()
                                .gap(px(8.))
                                .pt(px(4.))
                                .child(
                                    store_button("update-splash-retry", "다시 시도", true)
                                        .key_click()
                                        .on_click(|_, _, cx| {
                                            crate::updater::start_store_install(cx)
                                        })
                                        .test_support(),
                                )
                                .child(
                                    store_button("update-splash-store", "Store 열기", false)
                                        .key_click()
                                        .on_click(|_, _, cx| crate::updater::open_store(cx))
                                        .test_support(),
                                ),
                        )
                    }),
            )
    }
}

/// 기존 `#storeUpdateActions` 단추: 다시 시도 `bg-purple-600/90 hover:bg-purple-500`,
/// Store 열기 `border-white/10 bg-white/5 hover:bg-white/10 text-slate-200`
fn store_button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    let base = div()
        .id(id)
        .flex_1()
        .flex()
        .justify_center()
        .px(px(12.))
        .py(px(8.))
        .rounded(px(12.))
        .text_size(px(10.))
        .font_weight(FontWeight::BLACK)
        .cursor_pointer()
        .child(label);
    if primary {
        base.bg(alpha(0x9333ea, 0.9))
            .text_color(rgb(0xffffff))
            .hover(|s| s.bg(rgb(0xa855f7)))
    } else {
        base.border_1()
            .border_color(alpha(0xffffff, 0.1))
            .bg(alpha(0xffffff, 0.05))
            .text_color(rgb(0xe2e8f0))
            .hover(|s| s.bg(alpha(0xffffff, 0.1)))
    }
}
