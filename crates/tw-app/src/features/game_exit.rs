//! 게임 종료 안내 창 (기존 `game-exit-reminder.html`).
//!
//! - 환경 설정 › 런처·소리 › 게임 종료 리마인더를 켜면(기본 끔) 게임 창이 사라질 때 이 창을 띄운다.
//!   이미 떠 있으면 내용만 새로 읽고 앞으로 가져온다. 끄면 다음 종료부터 띄우지 않는다.
//! - 내 문구(비우면 기본 문구)와 프로필별 남은 숙제를 탭으로 보인다. 탭은 이 창에서만 고르며 기록할 프로필은 바꾸지 않는다.
//! - 숙제는 기록 엔진에서 읽는다([`ExitSource`]). 엔진이 없거나 데이터 복구 중이면 "불러오지 못했습니다"로 알린다.
//! - 규칙: [`tw_core::game_exit`], 숙제 읽기: [`tw_store::profile_overview::incomplete_homework`].
//! - 기존 창은 항상 위에 떴다. TWeak은 띄울 때 앞으로 가져온다.
//! - 사용자가 전체 창을 숨겨 둔 동안은 띄우지 않는다(기존 `UserWindowVisibility`: 숨김 중 자동 표시 요청은 버리고,
//!   숨김을 풀어도 보이지 않는다).

use crate::widgets::KeyClick as _;
use crate::widgets::KeyScroll as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::GameEvent;
use tw_core::game_exit::{
    self, ENABLED_KEY, ExitContents, MESSAGE_KEY, NO_PROFILES, NO_TASKS, UNAVAILABLE,
};

use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::game_model::GameModel;
use crate::recording;
use crate::theme::{alpha, tw};
use crate::widgets::{TipExt as _, icon};
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("game-exit-reminder");

/// 남은 숙제를 읽는 곳.
pub trait ExitSource {
    fn contents(&self, cx: &mut App) -> ExitContents;
}

pub struct ExitSourceHandle(pub Rc<dyn ExitSource>);
impl Global for ExitSourceHandle {}

/// 기록 엔진의 프로필 숙제.
pub struct EngineExit;

impl ExitSource for EngineExit {
    fn contents(&self, cx: &mut App) -> ExitContents {
        let unavailable = ExitContents {
            unavailable: true,
            ..Default::default()
        };
        recording::with_engine(cx, |e| {
            if e.rec.service.is_storage_maintenance_active() {
                return unavailable.clone();
            }
            let Ok(status) = e.rec.service.status() else {
                return unavailable.clone();
            };
            match tw_store::profile_overview::incomplete_homework(
                e.store,
                &status.profiles,
                recording::now_ms() as f64,
            ) {
                Ok(profiles) => ExitContents {
                    profiles,
                    active: Some(status.active_profile_id).filter(|s| !s.is_empty()),
                    unavailable: false,
                },
                Err(err) => {
                    eprintln!("[EXIT] 종료 안내의 프로필 숙제 조회 오류: {err}");
                    unavailable.clone()
                }
            }
        })
        .unwrap_or(unavailable)
    }
}

fn contents(cx: &mut App) -> ExitContents {
    match cx.try_global::<ExitSourceHandle>().map(|h| h.0.clone()) {
        Some(source) => source.contents(cx),
        None => EngineExit.contents(cx),
    }
}

pub fn enabled(cx: &App) -> bool {
    DeviceSettings::get(cx, ENABLED_KEY).and_then(|v| v.as_bool()) == Some(true)
}

/// 게임 창이 사라지면 안내 창을 띄운다.
pub fn init(cx: &mut App) {
    let model = GameModel::global(cx);
    cx.subscribe(&model, |_, event: &GameEvent, cx| {
        if matches!(event, GameEvent::Lost) {
            cx.defer(show);
        }
    })
    .detach();
}

/// 켜져 있으면 안내 창을 띄우거나 내용을 새로 읽는다.
pub fn show(cx: &mut App) {
    if !enabled(cx) || crate::all_windows::hidden(cx) {
        return;
    }
    if let Err(e) = WindowRegistry::open_with::<ExitView>(ID, cx, |v, window, cx| {
        v.refresh(cx);
        window.activate_window();
    }) {
        eprintln!("[EXIT] 게임 종료 안내를 띄우지 못했습니다: {e:#}");
    }
}

pub struct GameExitReminder;

impl Feature for GameExitReminder {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "게임 종료 안내"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(500.), px(560.)),
                cx,
            ))),
            titlebar: crate::window_frame::titlebar("TWeak 게임 종료 안내"),
            is_resizable: false,
            ..Default::default()
        };
        let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
            let view = cx.new(ExitView::new);
            let focus = view.read(cx).focus.clone();
            focus.focus(window, cx);
            view
        })?;
        Ok(handle)
    }
}

pub struct ExitView {
    pub contents: ExitContents,
    pub message: String,
    /// 보고 있는 프로필
    pub selected: Option<String>,
    scroll: ScrollHandle,
    /// 숙제 목록 (기존 `#profile-tasks` `tabindex="0"`: Tab으로 와서 키로 넘긴다)
    tasks_focus: FocusHandle,
    /// 탭 줄 (프로필이 많으면 옆으로 넘긴다, 기존 `.profile-tabs` overflow-x)
    tabs_scroll: ScrollHandle,
    /// 프로필별로 보던 숙제 목록 위치 (기존 `positions`)
    positions: std::collections::HashMap<String, Point<Pixels>>,
    focus: FocusHandle,
}

impl ExitView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            contents: ExitContents::default(),
            message: String::new(),
            selected: None,
            scroll: ScrollHandle::new(),
            tasks_focus: cx.focus_handle().tab_stop(true),
            tabs_scroll: ScrollHandle::new(),
            positions: Default::default(),
            focus: cx.focus_handle(),
        };
        view.refresh(cx);
        view
    }

    /// 문구와 숙제를 새로 읽는다. 보던 프로필이 남아 있으면 그대로 본다.
    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        let saved = DeviceSettings::get(cx, MESSAGE_KEY);
        self.message = game_exit::message(saved.as_ref().and_then(|v| v.as_str()));
        self.contents = contents(cx);
        let pick = game_exit::pick(&self.contents, self.selected.as_deref());
        self.selected = pick.map(|i| self.contents.profiles[i].id.clone());
        // 고른 탭이 탭 줄 안에 보이게 한다 (기존 `selectProfile` → `scrollIntoView({inline:'nearest'})`:
        // 마지막에 쓴 탭이 뒤쪽이어도 처음부터 보인다).
        if let Some(i) = pick {
            self.tabs_scroll.scroll_to_item(i);
        }
        cx.notify();
    }

    /// 탭을 고른다. 떠나는 프로필의 목록 위치를 기억하고, 고른 프로필은 보던 자리로 돌린다.
    pub fn select(&mut self, id: String, cx: &mut Context<Self>) {
        if let Some(prev) = self.selected.take() {
            self.positions.insert(prev, self.scroll.offset());
        }
        let at = self.positions.get(&id).copied().unwrap_or_default();
        self.scroll.set_offset(at);
        if let Some(i) = self.contents.profiles.iter().position(|p| p.id == id) {
            self.tabs_scroll.scroll_to_item(i);
        }
        self.selected = Some(id);
        cx.notify();
    }

    /// ←·→·Home·End로 탭을 옮긴다 (기존 탭 줄 keydown, 끝에서 처음으로 돈다).
    fn step(&mut self, key: &str, cx: &mut Context<Self>) -> bool {
        let n = self.contents.profiles.len();
        if n == 0 || self.contents.unavailable {
            return false;
        }
        let i = self
            .contents
            .profiles
            .iter()
            .position(|p| Some(&p.id) == self.selected.as_ref())
            .unwrap_or(0);
        let next = match key {
            "home" => 0,
            "end" => n - 1,
            "right" => (i + 1) % n,
            "left" => (i + n - 1) % n,
            _ => return false,
        };
        let id = self.contents.profiles[next].id.clone();
        self.select(id, cx);
        true
    }
}

impl Render for ExitView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = &self.contents;
        let current = c
            .profiles
            .iter()
            .find(|p| Some(&p.id) == self.selected.as_ref());
        let empty = if c.unavailable {
            Some(UNAVAILABLE)
        } else if c.profiles.is_empty() {
            Some(NO_PROFILES)
        } else if current.is_some_and(|p| p.tasks.is_empty()) {
            Some(NO_TASKS)
        } else {
            None
        };
        let show_tabs = !c.unavailable && !c.profiles.is_empty();
        // 기존 `.profile-tab`: 12px, 선택하면 숙제 보라 테두리·15% 바탕·흰 글
        let mut tabs = div()
            .id("exit-tabs")
            .track_scroll(&self.tabs_scroll)
            .overflow_x_scroll()
            .flex()
            .gap(px(6.))
            .flex_none()
            .pt(px(2.))
            .px(px(2.))
            .pb(px(6.));
        if show_tabs {
            for (i, p) in c.profiles.iter().enumerate() {
                let selected = Some(&p.id) == self.selected.as_ref();
                let id = p.id.clone();
                tabs = tabs.child(
                    div()
                        .id(("exit-tab", i))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(8.))
                        .min_w(px(72.))
                        .max_w(px(210.))
                        .px(px(10.))
                        .py(px(8.))
                        .rounded(px(12.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .border_1()
                        .when(selected, |d| {
                            d.bg(alpha(HOMEWORK, 0.15))
                                .border_color(rgb(HOMEWORK))
                                .text_color(rgb(tw::WHITE))
                        })
                        .when(!selected, |d| {
                            d.bg(alpha(tw::WHITE, 0.03))
                                .border_color(alpha(tw::WHITE, 0.12))
                                .text_color(rgb(tw::SLATE_300))
                                .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                        })
                        .child(
                            div()
                                .min_w_0()
                                .truncate()
                                .font_weight(FontWeight::BOLD)
                                .child(p.name.clone()),
                        )
                        .when(game_exit::needs_server(c, i), |d| {
                            d.child(
                                div()
                                    .flex_none()
                                    .text_color(rgb(tw::SLATE_300))
                                    .child(game_exit::server_name(p.server)),
                            )
                        })
                        .child(
                            div()
                                .flex_none()
                                .px(px(5.))
                                .rounded(px(6.))
                                .bg(alpha(tw::WHITE, 0.1))
                                .child(p.tasks.len().to_string()),
                        )
                        .tip(format!("{} · {}", p.name, game_exit::summary(p)))
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.select(id.clone(), cx)))
                        .test_support(),
                );
            }
        }
        let tasks = current
            .filter(|_| show_tabs)
            .map(|p| p.tasks.clone())
            .unwrap_or_default();
        // 기존 `.tag-container`: 두 칸 격자
        let rows: Vec<Vec<(usize, _)>> = tasks
            .into_iter()
            .enumerate()
            .collect::<Vec<_>>()
            .chunks(2)
            .map(|c| c.to_vec())
            .collect();
        div()
            .id("game-exit")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(alpha(0x0f121e, 0.96))
            // Esc로 닫고, ←·→·Home·End로 프로필 탭을 옮긴다 (기존 `bindEscapeClose`, 탭 줄 keydown).
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                let key = e.keystroke.key.as_str();
                if key == "escape" {
                    window.remove_window();
                } else if this.step(key, cx) {
                    cx.stop_propagation();
                }
            }))
            .text_color(rgb(tw::WHITE))
            // 기존 `.header-bg`: 위에서 아래로 옅어지는 보라, 가운데 아이콘 상자와 제목
            .child(
                div()
                    .id("window-header")
                    .window_control_area(WindowControlArea::Drag)
                    .flex_none()
                    .pt(px(24.))
                    .px(px(20.))
                    .pb(px(16.))
                    .flex()
                    .flex_col()
                    .items_center()
                    .bg(linear_gradient(
                        180.,
                        linear_color_stop(alpha(0xa855f7, 0.15), 0.),
                        linear_color_stop(alpha(0xa855f7, 0.), 1.),
                    ))
                    .child(
                        div()
                            .size(px(48.))
                            .mb(px(12.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(16.))
                            .bg(alpha(0xa855f7, 0.2))
                            .border_1()
                            .border_color(alpha(0xa855f7, 0.3))
                            .child(icon("log-out", 26., PRIMARY)),
                    )
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BLACK)
                            .child("게임 종료 안내"),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .px(px(24.))
                    .pb(px(24.))
                    .flex()
                    .flex_col()
                    .overflow_hidden()
                    // 기존 `.message-box`·`.message-text`: 가운데 정렬 14px·700
                    .child(
                        div()
                            .id("exit-message")
                            .flex_none()
                            .mb(px(16.))
                            .max_h(px(110.))
                            .overflow_y_scroll()
                            .p(px(14.))
                            .rounded(px(16.))
                            .bg(alpha(tw::WHITE, 0.03))
                            .border_1()
                            .border_color(alpha(tw::WHITE, 0.08))
                            .flex()
                            .justify_center()
                            .text_center()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .line_height(relative(1.6))
                            .text_color(rgb(tw::SLATE_300))
                            .whitespace_normal()
                            .child(self.message.clone())
                            .test_support()
                            .scrollbar_y(Tone::PANEL),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .flex_col()
                            .overflow_hidden()
                            .child(
                                div()
                                    .flex_none()
                                    .mb(px(10.))
                                    .flex()
                                    .items_center()
                                    .gap(px(6.))
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(HOMEWORK))
                                    .child(icon("list-checks", 16., HOMEWORK))
                                    .child("프로필별 남은 숙제"),
                            )
                            .when(show_tabs, |d| d.child(tabs))
                            .when_some(current.filter(|_| show_tabs), |d, p| {
                                d.child(
                                    div()
                                        .id("exit-summary")
                                        .flex_none()
                                        .mt(px(4.))
                                        .mb(px(8.))
                                        .text_size(px(12.))
                                        .text_color(rgb(tw::SLATE_300))
                                        .child(game_exit::summary(p))
                                        .test_support(),
                                )
                            })
                            .child(
                                div()
                                    .id("exit-tasks")
                                    .key_scroll(&self.tasks_focus, &self.scroll)
                                    .scrollbar_for(&self.scroll, Tone::PANEL)
                                    .flex_1()
                                    .min_h_0()
                                    .overflow_y_scroll()
                                    .pr(px(6.))
                                    .flex()
                                    .flex_col()
                                    .gap(px(8.))
                                    .when_some(empty, |d, text| {
                                        d.child(
                                            div()
                                                .id("exit-empty")
                                                .my(px(4.))
                                                .p(px(16.))
                                                .rounded(px(12.))
                                                .border_1()
                                                .border_dashed()
                                                .border_color(alpha(tw::WHITE, 0.12))
                                                .text_size(px(14.))
                                                .line_height(relative(1.6))
                                                .text_color(rgb(tw::SLATE_300))
                                                .child(text)
                                                .test_support(),
                                        )
                                    })
                                    .children(rows.into_iter().map(|pair| {
                                        let filler = pair.len() < 2;
                                        div()
                                            .flex()
                                            .gap(px(8.))
                                            .children(
                                                pair.into_iter().map(|(i, t)| task_card(i, t)),
                                            )
                                            .when(filler, |d| d.child(div().flex_1()))
                                    })),
                            ),
                    )
                    // 기존 `.btn-confirm`: 꽉 찬 보라 단추
                    .child(
                        div()
                            .id("exit-confirm")
                            .flex_none()
                            .mt(px(16.))
                            .w_full()
                            .py(px(13.))
                            .flex()
                            .justify_center()
                            .rounded(px(12.))
                            .bg(rgb(PRIMARY))
                            .hover(|s| s.bg(rgb(0xa855f7)))
                            .cursor_pointer()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .child("확인했습니다")
                            .key_click()
                            .on_click(|_, window, _| window.remove_window())
                            .test_support(),
                    ),
            )
    }
}

/// `--ui-primary`
const PRIMARY: u32 = 0x9333ea;
/// `--ui-homework`
const HOMEWORK: u32 = 0xa78bfa;
/// `--ui-xp`
const XP: u32 = 0x60a5fa;

/// 숙제 카드 (기존 `.task-card`: 일일은 파랑, 주간은 보라. 왼쪽 3×22 막대, 분류 12px·이름 14px·700).
fn task_card(i: usize, t: tw_core::game_exit::ExitTask) -> impl IntoElement + use<> {
    let color = if t.period == "weekly" { HOMEWORK } else { XP };
    div()
        .id(("exit-task", i))
        .tip(t.name.clone())
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(10.))
        .py(px(9.))
        .rounded(px(12.))
        .bg(alpha(color, 0.08))
        .border_1()
        .border_color(alpha(color, 0.2))
        .child(
            div()
                .flex_none()
                .w(px(3.))
                .h(px(22.))
                .rounded(px(12.))
                .bg(rgb(color)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(12.))
                        .line_height(relative(1.5))
                        .text_color(rgb(color))
                        .child(t.meta()),
                )
                .child(
                    div()
                        .text_size(px(14.))
                        .line_height(relative(1.5))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::WHITE))
                        .whitespace_normal()
                        .child(t.name.clone()),
                ),
        )
        .test_support()
}

#[cfg(test)]
mod tests {
    use std::rc::Rc;

    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{App, AppContext as _, TestAppContext};
    use serde_json::json;
    use tw_core::game_exit::{ExitContents, ExitProfile, ExitTask};

    use super::{ExitSource, ExitSourceHandle, ExitView, ID};
    use crate::device_settings::DeviceSettings;
    use crate::window_registry::WindowRegistry;

    struct Fake;
    impl ExitSource for Fake {
        fn contents(&self, _: &mut App) -> ExitContents {
            let task = |name: &str, period: &str| ExitTask {
                name: name.into(),
                category: "던전".into(),
                period: period.into(),
            };
            ExitContents {
                profiles: vec![
                    ExitProfile {
                        id: "a".into(),
                        name: "철수".into(),
                        server: Some(7),
                        tasks: vec![task("골고다", "daily"), task("주간 토벌", "weekly")],
                    },
                    ExitProfile {
                        id: "b".into(),
                        name: "영희".into(),
                        server: Some(16),
                        tasks: Vec::new(),
                    },
                ],
                active: Some("b".into()),
                unavailable: false,
            }
        }
    }

    /// 프로필이 많아도 마지막에 쓴 탭이 처음부터 보인다 (기존 `check-game-exit-reminder`
    /// "마지막 사용 탭이 처음부터 보임": `scrollIntoView`).
    struct Many;
    impl ExitSource for Many {
        fn contents(&self, _: &mut App) -> ExitContents {
            ExitContents {
                profiles: (0..20)
                    .map(|i| ExitProfile {
                        id: format!("p{i}"),
                        name: format!("{}{i}", "이름이 아주 긴 프로필 ".repeat(3)),
                        server: Some(7),
                        tasks: Vec::new(),
                    })
                    .collect(),
                active: Some("p19".into()),
                unavailable: false,
            }
        }
    }

    #[gpui_kit::test]
    fn last_used_tab_is_scrolled_into_view(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("tw-game-exit-many-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::recording::init_without_engine(cx);
            DeviceSettings::init(&dir, cx);
            WindowRegistry::init(cx);
            let mut registry = crate::feature::FeatureRegistry::default();
            registry.register(super::GameExitReminder);
            cx.set_global(registry);
            cx.set_global(ExitSourceHandle(Rc::new(Many)));
            DeviceSettings::set(cx, super::ENABLED_KEY, Some(json!(true))).unwrap();
            super::show(cx);
        });
        let handle = cx.update(|cx| cx.windows().into_iter().last()).unwrap();
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
            let width = window.viewport_size().width;
            let first = window.find(("exit-tab", 0usize)).bounds();
            let tab = window.find(("exit-tab", 19usize)).bounds();
            assert!(
                first.left() < gpui_kit::px(0.),
                "앞 탭이 밀려나야 한다: {first:?}"
            );
            assert!(
                tab.left() >= gpui_kit::px(0.) && tab.right() <= width,
                "{width:?} {tab:?}"
            );
        })
        .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// 기존 `UserWindowVisibility`: 전체 창을 숨긴 동안은 자동으로 띄우지 않고 숨김도 풀지 않는다.
    #[gpui_kit::test]
    fn stays_closed_while_all_windows_are_hidden(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("tw-game-exit-hidden-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::recording::init_without_engine(cx);
            DeviceSettings::init(&dir, cx);
            WindowRegistry::init(cx);
            let mut registry = crate::feature::FeatureRegistry::default();
            registry.register(super::GameExitReminder);
            cx.set_global(registry);
            cx.set_global(ExitSourceHandle(Rc::new(Fake)));
            DeviceSettings::set(cx, super::ENABLED_KEY, Some(json!(true))).unwrap();
            assert!(crate::all_windows::toggle(cx));
            super::show(cx);
            assert!(!cx.global::<WindowRegistry>().is_open(ID));
            assert!(crate::all_windows::hidden(cx));
            // 숨김을 풀면 다음 종료부터 띄운다.
            assert!(!crate::all_windows::toggle(cx));
            super::show(cx);
            assert!(cx.global::<WindowRegistry>().is_open(ID));
        });
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[gpui_kit::test]
    fn shows_on_game_exit_only_when_enabled(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!("tw-game-exit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::recording::init_without_engine(cx);
            DeviceSettings::init(&dir, cx);
            WindowRegistry::init(cx);
            let mut registry = crate::feature::FeatureRegistry::default();
            registry.register(super::GameExitReminder);
            cx.set_global(registry);
            cx.set_global(ExitSourceHandle(Rc::new(Fake)));
            // 꺼져 있으면 띄우지 않는다.
            super::show(cx);
            assert!(!cx.global::<WindowRegistry>().is_open(ID));
            DeviceSettings::set(cx, super::ENABLED_KEY, Some(json!(true))).unwrap();
            DeviceSettings::set(cx, super::MESSAGE_KEY, Some(json!("거래게시판 확인!"))).unwrap();
            super::show(cx);
            assert!(cx.global::<WindowRegistry>().is_open(ID));
        });
        let handle = cx.update(|cx| cx.windows().into_iter().last()).unwrap();
        let read = |cx: &mut TestAppContext| {
            cx.update(|cx| {
                let mut out = None;
                WindowRegistry::open_with::<ExitView>(ID, cx, |v, _, _| {
                    out = Some((v.message.clone(), v.selected.clone()))
                })
                .unwrap();
                out.unwrap()
            })
        };
        // 마지막에 쓴 프로필(영희)을 먼저 보고, 남은 숙제가 없다고 알린다.
        assert_eq!(read(cx), ("거래게시판 확인!".into(), Some("b".into())));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            assert!(window.try_find("exit-empty").is_some());
            assert!(window.try_find(("exit-tab", 1usize)).is_some());
            window.click(("exit-tab", 0usize), cx);
            window.render_frame(cx);
            assert!(window.try_find("exit-empty").is_none());
            assert!(window.try_find(("exit-task", 1usize)).is_some());
        })
        .unwrap();
        // 다시 종료되면 보던 프로필을 지키고 문구를 새로 읽는다.
        cx.update(|cx| {
            DeviceSettings::set(cx, super::MESSAGE_KEY, Some(json!(""))).unwrap();
            super::show(cx);
        });
        assert_eq!(
            read(cx),
            (tw_core::game_exit::DEFAULT_MESSAGE.into(), Some("a".into()))
        );
        // ←·→·Home·End로 탭을 옮기고 끝에서 처음으로 돈다.
        let step = |cx: &mut TestAppContext, key: &'static str| {
            cx.update(|cx| {
                let mut out = None;
                WindowRegistry::open_with::<ExitView>(ID, cx, |v, _, cx| {
                    assert!(v.step(key, cx));
                    out = v.selected.clone();
                })
                .unwrap();
                out
            })
        };
        assert_eq!(step(cx, "right"), Some("b".into()));
        assert_eq!(step(cx, "right"), Some("a".into()));
        assert_eq!(step(cx, "left"), Some("b".into()));
        assert_eq!(step(cx, "home"), Some("a".into()));
        assert_eq!(step(cx, "end"), Some("b".into()));
        cx.update_window(handle, |_, window, cx| {
            window.render_frame(cx);
            window.click("exit-confirm", cx);
        })
        .unwrap();
        cx.run_until_parked();
        assert!(cx.update(|cx| !cx.global::<WindowRegistry>().is_open(ID)));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
