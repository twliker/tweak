//! 경험치 상세 창 (기존 `xp-hud.html`).
//!
//! 기능 계약
//! - 측정 현황: 총 경험치, 분당 평균·최근 5분 페이스, 시간당 경험의 정수 예상과 다음 정수까지 남은 시간·진행 막대·
//!   세션 교환 횟수, 잡은 몬스터·마리당 평균, 측정 시작·정지(자동 휴식이면 "자동 재개 끄기")와 경과·시작 시각,
//!   최근 30분 사냥 리듬 차트, 사냥 측정 도우미(상태·비교·기준 다시 측정)를 보인다.
//! - 측정·알림 설정: 자동 측정, 경험치 감소 알림, 경험의 정수 버프 알림, HUD 표시와 위치를 고친다. 고치는 즉시 저장한다.
//! - 측정 단추는 측정할 프로필을 고른 뒤에만 누를 수 있다.
//! - 위쪽 단추: 게임 오버레이 설정으로 가기, 게임 위 HUD 켜기·끄기.

mod measure;
mod options;

#[cfg(test)]
mod tests;

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::field_rows::{FeatureFields, FieldHost};
use super::xp_widget;
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::highlight::Flash;
use crate::recording::{self, RecordingModel, XpCommand};
use crate::theme::{alpha, tw};
use crate::widgets::icon;
use crate::window_frame::{framed, header_button, window_header};
use crate::window_look::HOVER_CURSOR;

pub const ID: FeatureId = FeatureId("xp-detail");
const ACCENT: u32 = tw::BLUE_400;

pub struct XpDetail;

impl Feature for XpDetail {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "경험치 HUD"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(260.), px(140.)),
                size: size(px(420.), px(940.)),
            })),
            titlebar: crate::window_frame::titlebar("경험치 HUD"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| XpDetailView::new(window, cx))
        })?;
        Ok(handle)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Measure,
    Options,
}

pub struct XpDetailView {
    model: Entity<RecordingModel>,
    fields: FeatureFields,
    tab: Tab,
    scroll: ScrollHandle,
    flash: Flash,
    /// 탭 줄 초점 (기존 탭의 `tabIndex`: 누른 탭에서 ←/→/Home/End로 옮긴다)
    tabs_focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl FieldHost for XpDetailView {
    fn fields(&mut self) -> &mut FeatureFields {
        &mut self.fields
    }
}

impl XpDetailView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose` (초점이 없어도 닫는다)
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let model = RecordingModel::global(cx);
        let subscriptions = vec![
            cx.observe(&model, |this: &mut Self, model, cx| {
                if model.read(cx).active.as_deref() != this.fields.profile_id() {
                    this.fields.reload(cx);
                }
                cx.notify();
            }),
            cx.observe_global::<DeviceSettings>(|_, cx| cx.notify()),
            crate::profile_applied::watch(window, cx, |this: &mut Self, _, _, cx| {
                this.fields.reload(cx);
                cx.notify();
            }),
        ];
        Self {
            model,
            fields: FeatureFields::new(cx),
            tab: Tab::Measure,
            scroll: ScrollHandle::new(),
            flash: Flash::default(),
            // 기존 선택된 탭의 `tabIndex = 0`: Tab으로 탭 줄에 오고 ←/→로 옮긴다
            tabs_focus: cx.focus_handle().tab_stop(true),
            _subscriptions: subscriptions,
        }
    }

    fn run(&mut self, command: XpCommand, cx: &mut Context<Self>) {
        self.fields.message = recording::xp_command(command, cx).err().map(Into::into);
        cx.notify();
    }

    fn select(&mut self, tab: Tab, cx: &mut Context<Self>) {
        self.tab = tab;
        self.fields.message = None;
        self.scroll.set_offset(point(px(0.), px(0.)));
        cx.notify();
    }

    fn toggle_widget(&mut self, cx: &mut Context<Self>) {
        let shown = !xp_widget::wanted(cx);
        self.fields.message = xp_widget::set_shown(shown, cx).err().map(Into::into);
        cx.notify();
    }

    /// 경험의 정수 알림 칸으로 옮겨 깜빡인다 (기존 `highlight-alarm-settings`).
    pub fn highlight(&mut self, cx: &mut Context<Self>) {
        self.select(Tab::Options, cx);
        self.scroll.scroll_to_item(options::ESSENCE_INDEX);
        self.flash.start();
        cx.notify();
    }

    fn tab_button(&self, tab: Tab, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let (id, name, label) = match tab {
            Tab::Measure => ("tab-measure", "chart-no-axes-combined", "측정 현황"),
            Tab::Options => ("tab-settings", "settings-2", "측정·알림 설정"),
        };
        let on = self.tab == tab;
        let color = if on { ACCENT } else { tw::SLATE_100 };
        div()
            .id(id)
            .flex_1()
            .flex()
            .items_center()
            .justify_center()
            .gap(px(6.))
            .px(px(12.))
            .py(px(9.))
            .rounded(px(12.))
            .border_1()
            .border_color(if on {
                alpha(ACCENT, 0.4)
            } else {
                alpha(tw::WHITE, 0.08)
            })
            .when(on, |d| d.bg(alpha(ACCENT, 0.12)))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(color))
            .cursor(HOVER_CURSOR)
            .hover(|s| s.border_color(rgb(ACCENT)))
            .on_click(cx.listener(move |v, _, window, cx| {
                window.focus(&v.tabs_focus, cx);
                v.select(tab, cx);
            }))
            .child(icon(name, 14., color))
            .child(label)
            .test_support()
    }
}

/// 탭에서 누른 키로 옮길 탭 (기존: ←/→는 다른 탭, Home은 측정, End는 설정)
fn tab_key(now: Tab, key: &str) -> Option<Tab> {
    match key {
        "home" => Some(Tab::Measure),
        "end" => Some(Tab::Options),
        "left" | "right" => Some(match now {
            Tab::Measure => Tab::Options,
            Tab::Options => Tab::Measure,
        }),
        _ => None,
    }
}

thread_local! {
    /// 이번에 그리는 창이 좁은지 (기존 `@media (max-width:380px)`). 그리기 시작할 때 정한다.
    static NARROW: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// 창 너비 380px 이하인지 (그리는 동안)
fn narrow() -> bool {
    NARROW.with(|n| n.get())
}

/// 원본 카드 (`.stat-card`): 안쪽 16px, 좁으면 10px
fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(4.))
        .p(px(if narrow() { 10. } else { 16. }))
        .rounded(px(24.))
        .bg(crate::theme::card())
        .border_1()
        .border_color(crate::theme::border_subtle())
        // 기존 `.stat-card:hover`: 파란 .3 테두리 + 옅은 빛
        .hover(|s| {
            s.border_color(alpha(0x60a5fa, 0.3)).shadow(vec![BoxShadow {
                color: alpha(0x60a5fa, 0.08).into(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(12.),
                spread_radius: px(0.),
                inset: false,
            }])
        })
}

impl Render for XpDetailView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 기존 `installManagedWindowResizeHandle`: 모든 도구 창의 오른쪽 아래 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

impl XpDetailView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let lit = self.flash.lit(window);
        let narrow = f32::from(window.viewport_size().width) <= 380.;
        NARROW.with(|n| n.set(narrow));
        let shown = xp_widget::wanted(cx);
        let (sections, gap) = match self.tab {
            Tab::Measure => (measure::sections(self, cx), 8.),
            Tab::Options => (options::sections(self, lit, cx), 16.),
        };
        let message = super::field_rows::message(self.fields.message.clone());
        // 측정 탭은 자기 자리에서 알린다.
        let notice = (self.tab == Tab::Options)
            .then(|| self.fields.profile_notice(cx))
            .flatten();
        let body = div()
            .size_full()
            .flex()
            .flex_col()
            .bg(crate::theme::panel_glass())
            .text_color(rgb(tw::SLATE_100))
            .child(
                div()
                    .id("xp-tabs")
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .px(px(16.))
                    .pt(px(12.))
                    .track_focus(&self.tabs_focus)
                    .focus_ring()
                    .on_key_down(cx.listener(|v, e: &KeyDownEvent, _, cx| {
                        let k = &e.keystroke;
                        if k.modifiers.modified() {
                            return;
                        }
                        if let Some(tab) = tab_key(v.tab, &k.key) {
                            cx.stop_propagation();
                            v.select(tab, cx);
                        }
                    }))
                    .child(self.tab_button(Tab::Measure, cx))
                    .child(self.tab_button(Tab::Options, cx)),
            )
            .children(notice.map(|n| div().flex_none().pt(px(12.)).child(n)))
            .child(
                div()
                    .id("xp-scroll")
                    .track_scroll(&self.scroll)
                    .scrollbar_for(&self.scroll, Tone::WHITE_4)
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap(px(gap))
                    // 기존 `.scroll-area`: 16·16·24, 좁으면 10px
                    .map(|d| {
                        if narrow {
                            d.p(px(10.))
                        } else {
                            d.p(px(16.)).pb(px(24.))
                        }
                    })
                    .children(sections),
            )
            .children(message.map(|m| div().flex_none().px(px(16.)).py(px(8.)).child(m)));
        let eye = if shown {
            ("eye", tw::BLUE_400)
        } else {
            ("eye-off", tw::SLATE_500)
        };
        let header = window_header("activity", tw::BLUE_500, tw::BLUE_400, "경험치 HUD")
            .action(
                crate::widgets::tip(
                    header_button("overlay-settings", "layers", 16., tw::BLUE_400),
                    "게임 오버레이 위치 및 표시 설정으로 이동",
                )
                .key_click()
                .on_click(|_, _, cx| options::open_overlay_settings(cx)),
            )
            .action(
                crate::widgets::tip(
                    header_button("hud-show", eye.0, 16., eye.1),
                    // 기존: 설정을 읽은 뒤 상태에 맞춰 바뀐다
                    if shown {
                        "게임 화면에서 HUD 숨기기"
                    } else {
                        "게임 화면에 HUD 표시"
                    },
                )
                .key_click()
                .on_click(cx.listener(|v, _, _, cx| v.toggle_widget(cx)))
                .test_support(),
            );
        let head = div()
            .flex_none()
            .when(!crate::chat_log_status::is_ok(cx), |d| {
                d.child(crate::chat_log_status::banner())
            })
            .child(header)
            .children(crate::widgets::profile_context(
                cx,
                None,
                Some("알림음·음량·HUD 표시와 위치는 모든 프로필에 공통입니다."),
                None,
            ));
        framed(head, body)
    }
}
