//! 사용 가이드 창 (기존 `welcome-guide.html`).
//!
//! 위쪽 탭 8개와 아래 이전·다음·시작하기. 첫 탭은 시작 마법사로, 플레이 서버와 채팅 로그 폴더를 확인하고
//! "지금 바로 시작하기"·"시작하기"로 저장한 뒤 닫는다 (기존 `finishWizardAndStart`).

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use std::path::PathBuf;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HotkeyAction;
use tw_core::docs::GuideNav;
use tw_core::hotkey::KeyChord;

use super::{GUIDE_TITLE, SetupInput, setup, state};
use crate::app_settings::AppSettings;
use crate::chat_log_status::{FolderCheck, check_folder};
use crate::commands::{self, Command};
use crate::features::settings;
use crate::theme::{alpha, tw};
use crate::widgets::icon;
use crate::window_frame::{CloseLook, WindowHeader, window_header};

type Cx<'a> = Context<'a, GuideView>;

/// 기존 `.guide-container` 바탕 (slate-900)
const BACKGROUND: u32 = 0x0f172a;
const REOPEN: &str = "※ 환경 설정 → 앱 정보 → 도움말에서 언제든 다시 볼 수 있습니다.";

/// 탭 (아이콘, 이름)
pub const TABS: [(&str, &str); 8] = [
    ("sparkles", "시작 마법사"),
    ("info", "앱 소개"),
    ("settings", "필수 설정"),
    ("layers", "게임 오버레이 HUD"),
    ("monitor", "전체화면 대응 팁"),
    ("volume-2", "알람음 설정"),
    ("history", "과거 로그 복원"),
    ("keyboard", "단축키 요약"),
];

pub fn open(cx: &mut App) -> Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(160.), px(70.)),
            size: size(px(870.), px(720.)),
        })),
        titlebar: crate::window_frame::titlebar(GUIDE_TITLE),
        is_resizable: false,
        ..Default::default()
    };
    let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| GuideView::new(window, cx))
    })?;
    Ok(handle)
}

/// 시작 마법사에서 고른 것 (기존 `selectedUserServer`·`currentChatLogPath`)
#[derive(Clone, Debug)]
pub struct Wizard {
    /// 연 때의 프로필 (없으면 저장하지 못한다)
    pub profile: Option<String>,
    initial_server: Option<i64>,
    pub server: i64,
    pub server_edited: bool,
    pub log_dir: PathBuf,
    pub path_edited: bool,
    pub check: FolderCheck,
    /// 저장하지 못한 이유 (아래쪽에 보인다)
    pub status: Option<String>,
}

pub struct GuideView {
    pub nav: GuideNav,
    /// 탭 줄 가로 스크롤 (고른 탭을 가운데로 옮긴다)
    tabs_scroll: ScrollHandle,
    pub wizard: Wizard,
    focus: FocusHandle,
    folder_task: Option<Task<()>>,
    _subscriptions: Vec<Subscription>,
}

impl GuideView {
    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // 어떻게 닫든 가이드를 봤다고 남긴다 (기존 창 `closed`).
        let release = cx.on_release(|_, cx| {
            if let Err(e) = state(cx).mark_guide_seen(cx) {
                eprintln!("[가이드] 본 기록을 남기지 못했습니다: {e}");
            }
        });
        // 단축키를 바꾸면 단축키 표를 다시 그린다.
        let settings = cx.observe_global::<AppSettings>(|_, cx| cx.notify());
        let mut subscriptions = vec![release, settings];
        // 연 뒤에 프로필을 고르면(게임을 켤 때의 선택 창) 그 프로필을 따른다.
        if let Some(model) = cx.try_global::<crate::recording::RecordingModelHandle>() {
            let model = model.0.clone();
            subscriptions.push(cx.observe(&model, |this, _, cx| this.follow_profile(cx)));
        }
        let store = setup(cx);
        let (profile, initial_server) = match store.profile(cx) {
            Some((id, server)) => (Some(id), server.filter(|s| matches!(s, 7 | 16))),
            None => (None, None),
        };
        let log_dir = store.log_dir(cx);
        Self {
            nav: GuideNav::new(TABS.len()),
            tabs_scroll: ScrollHandle::new(),
            wizard: Wizard {
                profile,
                initial_server,
                server: initial_server.unwrap_or(7),
                server_edited: false,
                check: check_folder(&log_dir),
                log_dir,
                path_edited: false,
                status: None,
            },
            focus,
            folder_task: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn go(&mut self, tab: usize, cx: &mut Cx) {
        self.nav.go(tab);
        self.center_tab();
        cx.notify();
    }

    pub fn prev(&mut self, cx: &mut Cx) {
        self.nav.prev();
        self.center_tab();
        cx.notify();
    }

    pub fn next(&mut self, cx: &mut Cx) {
        if !self.nav.is_last() {
            self.nav.next();
            self.center_tab();
            cx.notify();
        }
    }

    /// 고른 탭을 탭 줄 가운데로 옮긴다 (기존 `switchTab`의 `scrollIntoView`). 아직 그리지 않았으면 그대로 둔다.
    fn center_tab(&self) {
        let handle = &self.tabs_scroll;
        let Some(item) = handle.bounds_for_item(self.nav.page) else {
            return;
        };
        let view = handle.bounds();
        let offset = handle.offset();
        let left = f32::from(item.origin.x - view.origin.x - offset.x);
        let x = tw_core::docs::center_scroll(
            left,
            f32::from(item.size.width),
            f32::from(view.size.width),
            f32::from(handle.max_offset().x),
        );
        handle.set_offset(point(px(-x), offset.y));
    }

    pub fn select_server(&mut self, server: i64, cx: &mut Cx) {
        self.wizard.server = server;
        self.wizard.server_edited = true;
        cx.notify();
    }

    /// 고른 폴더로 바꾸고 확인한다.
    pub fn set_log_dir(&mut self, dir: PathBuf, cx: &mut Cx) {
        self.wizard.check = check_folder(&dir);
        self.wizard.log_dir = dir;
        self.wizard.path_edited = true;
        cx.notify();
    }

    fn browse(&mut self, cx: &mut Cx) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("채팅 로그 폴더 고르기".into()),
        });
        self.folder_task = Some(cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(dir) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.set_log_dir(dir, cx));
            }
        }));
    }

    /// 지금 프로필이 연 때와 다르면 따라간다. 사용자가 고른 서버는 그대로 둔다.
    pub fn follow_profile(&mut self, cx: &mut Cx) {
        let (profile, server) = match setup(cx).profile(cx) {
            Some((id, server)) => (Some(id), server.filter(|s| matches!(s, 7 | 16))),
            None => (None, None),
        };
        if profile == self.wizard.profile {
            return;
        }
        self.wizard.profile = profile;
        self.wizard.initial_server = server;
        if !self.wizard.server_edited {
            self.wizard.server = server.unwrap_or(7);
        }
        self.wizard.status = None;
        cx.notify();
    }

    /// 고른 서버·폴더를 저장하고 닫는다. 저장하지 못하면 이유를 보이고 닫지 않는다.
    pub fn finish(&mut self, window: &mut Window, cx: &mut Cx) {
        let w = &self.wizard;
        // 프로필을 아직 고르지 않았으면 서버는 프로필을 고를 때 정한다 (서버는 프로필마다 저장한다).
        let input = SetupInput {
            profile: w.profile.clone(),
            server: (w.profile.is_some() && (w.server_edited || w.initial_server.is_none()))
                .then_some(w.server),
            log_dir: w.path_edited.then(|| w.log_dir.clone()),
        };
        match setup(cx).save(input, cx) {
            Ok(()) => window.remove_window(),
            Err(e) => {
                self.wizard.status = Some(e);
                cx.notify();
            }
        }
    }
}

// ---------- 공통 모양 ----------

fn chord(action: HotkeyAction, cx: &App) -> Option<KeyChord> {
    AppSettings::hotkeys(cx)
        .into_iter()
        .find(|(a, _)| *a == action)
        .map(|(_, c)| c)
}

/// `.key-badge`
fn key_badge(text: impl Into<SharedString>, size: f32) -> Div {
    div()
        .flex_none()
        .px(px(6.))
        .py(px(2.))
        .rounded(px(5.))
        .bg(alpha(tw::PURPLE_500, 0.15))
        .border_1()
        .border_color(alpha(tw::PURPLE_500, 0.35))
        .font_family("Consolas")
        .text_size(px(size))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0xe9d5ff))
        .child(text.into())
}

/// 단축키를 키 하나씩 배지로 (지금 설정된 단축키)
fn key_badges(action: HotkeyAction, cx: &App) -> Div {
    let row = div().flex().items_center().gap(px(4.));
    let Some(c) = chord(action, cx) else {
        return row.child(key_badge("없음", 12.));
    };
    let mut parts = Vec::new();
    if c.ctrl {
        parts.push("Ctrl".to_string());
    }
    if c.shift {
        parts.push("Shift".to_string());
    }
    if c.alt {
        parts.push("Alt".to_string());
    }
    parts.push(c.key.to_string());
    row.children(parts.into_iter().map(|p| key_badge(p, 12.)))
}

/// 한 덩어리 단축키 배지 (`Ctrl+Shift+X`)
fn key_inline(action: HotkeyAction, cx: &App) -> Div {
    key_badge(
        chord(action, cx).map_or_else(|| "없음".to_string(), |c| c.to_string()),
        11.,
    )
}

/// 탭 머리 (`.section-title` + `.section-desc`)
fn section_head(name: &str, color: u32, title: &str, desc: impl IntoElement) -> Div {
    div()
        .flex()
        .flex_col()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(18.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_100))
                .child(icon(name, 20., color))
                .child(title.to_string()),
        )
        .child(
            div()
                .mt(px(6.))
                .mb(px(2.))
                .text_size(px(13.5))
                .line_height(relative(1.6))
                .text_color(rgb(tw::SLATE_400))
                .child(desc),
        )
}

/// `.card`
fn card() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(10.))
        .px(px(20.))
        .py(px(16.))
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_800, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
}

/// 왼쪽 굵은 줄이 있는 알림 카드
fn accent_card(line: u32, tint: u32) -> Div {
    card()
        .gap(px(6.))
        .border_l_4()
        .border_color(rgb(line))
        .bg(alpha(tint, 0.06))
}

fn text(size: f32, color: u32, t: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(size))
        .line_height(relative(1.55))
        .text_color(rgb(color))
        .child(t.into())
}

fn bold(size: f32, color: u32, t: impl Into<SharedString>) -> Div {
    text(size, color, t).font_weight(FontWeight::BOLD)
}

/// 글자 조각을 이어 한 줄로 (굵은 조각 포함)
fn rich(size: f32, parts: Vec<Div>) -> Div {
    div()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_x(px(3.))
        .text_size(px(size))
        .line_height(relative(1.6))
        .text_color(rgb(tw::SLATE_300))
        .children(parts)
}

/// 기존 `<strong>`: 굵게만 하고 색은 둘레 글을 따른다.
fn strong(t: &str) -> Div {
    div().font_weight(FontWeight::BOLD).child(t.to_string())
}

/// `.primary-btn` (보라·남색 그라데이션)
fn primary_button(id: &'static str, label: &str, name: &str, size: f32) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(7.))
        .px(px(20.))
        .py(px(9.))
        .rounded(px(9.))
        .bg(linear_gradient(
            135.,
            linear_color_stop(rgb(tw::PURPLE_500), 0.),
            linear_color_stop(rgb(tw::INDIGO_500), 1.),
        ))
        .shadow(vec![BoxShadow {
            color: alpha(tw::PURPLE_500, 0.35).into(),
            offset: point(px(0.), px(4.)),
            blur_radius: px(12.),
            spread_radius: px(0.),
            inset: false,
        }])
        .text_size(px(size))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::WHITE))
        .cursor_pointer()
        // 기존 `:hover { box-shadow: 0 6px 16px rgba(168,85,247,.45) }` (떠오름은 뺀다)
        .hover(|s| {
            s.shadow(vec![BoxShadow {
                color: alpha(tw::PURPLE_500, 0.45).into(),
                offset: point(px(0.), px(6.)),
                blur_radius: px(16.),
                spread_radius: px(0.),
                inset: false,
            }])
        })
        .child(icon(name, 16., tw::WHITE))
        .child(label.to_string())
}

/// `.nav-btn`
fn nav_button(id: &'static str, label: &str, name: Option<&str>, size: f32) -> Stateful<Div> {
    div()
        .id(id)
        .group(id)
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(5.))
        .px(px(14.))
        .py(px(7.))
        .rounded(px(8.))
        .bg(alpha(tw::WHITE, 0.05))
        .border_1()
        .border_color(alpha(tw::PURPLE_500, 0.3))
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(0xe9d5ff))
        .cursor_pointer()
        .hover(|s| {
            s.bg(alpha(tw::PURPLE_500, 0.12))
                .border_color(alpha(tw::PURPLE_500, 0.5))
                .text_color(rgb(tw::WHITE))
        })
        .when_some(name, |d, n| {
            d.child(icon(n, 14., 0xe9d5ff).group_hover(id, |s| s.text_color(rgb(tw::WHITE))))
        })
        .child(label.to_string())
}

/// 가운데 놓은 "바로 가기" 단추
fn shortcut_button(
    id: &'static str,
    label: &str,
    go: impl Fn(&mut App) + 'static,
) -> impl IntoElement {
    div().flex().justify_center().child(
        primary_button(id, label, "external-link", 14.5)
            .py(px(8.))
            .key_click()
            .on_click(move |_, _, cx| go(cx))
            .test_support(),
    )
}

/// `.guide-screenshot-frame`
/// `.guide-screenshot-frame`: 그림이 없으면 기존 `onerror`처럼 그림 아이콘과 설명을 보인다.
fn screenshot(file: &str, height: f32, caption: &'static str) -> Div {
    let frame = div()
        .flex()
        .items_center()
        .justify_center()
        .p(px(4.))
        .rounded(px(8.))
        .bg(alpha(tw::SLATE_900, 0.6))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08));
    match crate::assets::asset_file(&format!("img/{file}")) {
        // GPUI 그림은 제 비율로 높이를 다시 잡으므로 높이는 상한으로 두고 틀 높이를 못 박는다.
        // 틀 높이 = 그림 상한 + 안쪽 여백 8 + 테두리 2 (기존 `max-height`가 테두리까지 잰다).
        Some(path) => frame.h(px(height + 10.)).child(
            img(path)
                .w_full()
                .max_h(px(height))
                .object_fit(ObjectFit::Contain),
        ),
        None => frame.h(px(height)).child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(8.))
                .text_color(rgb(tw::SLATE_400))
                .child(icon("image", 24., tw::SLATE_400).opacity(0.6))
                .child(div().text_size(px(13.)).child(caption)),
        ),
    }
}

/// `#sidebar-overlay-controls-guide-image`: 틀 없이 너비 min(100%, 504px), 높이는 그림 비율.
fn overlay_controls_image() -> AnyElement {
    match crate::assets::asset_file("img/guide_overlay.png") {
        Some(path) => img(path)
            .w_full()
            .max_w(px(504.))
            .aspect_ratio(504. / 158.)
            .rounded(px(4.))
            .into_any_element(),
        None => div().into_any_element(),
    }
}

fn step_badge(n: &str, bg: u32, color: u32) -> Div {
    div()
        .size(px(28.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .bg(rgb(bg))
        .text_size(px(15.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(color))
        .child(n.to_string())
}

// ---------- 탭 ----------

fn server_card(
    view: &GuideView,
    code: i64,
    name: &str,
    tag: &str,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let on = view.wizard.server == code;
    div()
        .id(SharedString::from(format!("server-card-{code}")))
        .flex_1()
        .flex()
        .items_center()
        .justify_between()
        .px(px(14.))
        .py(px(10.))
        .rounded(px(10.))
        .border_2()
        .cursor_pointer()
        .when(on, |d| {
            d.border_color(rgb(tw::PURPLE_500))
                .bg(alpha(tw::PURPLE_500, 0.15))
                .shadow(vec![BoxShadow {
                    color: alpha(tw::PURPLE_500, 0.25).into(),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(14.),
                    spread_radius: px(0.),
                    inset: false,
                }])
        })
        .when(!on, |d| {
            d.border_color(alpha(tw::WHITE, 0.08))
                .bg(alpha(tw::SLATE_900, 0.6))
                .hover(|s| {
                    s.border_color(alpha(tw::PURPLE_500, 0.5))
                        .bg(alpha(tw::PURPLE_500, 0.06))
                })
        })
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| this.select_server(code, cx)))
        .child(
            div()
                .flex()
                .flex_col()
                .child(bold(15., tw::SLATE_100, name.to_string()))
                .child(text(12., tw::SLATE_400, tag.to_string())),
        )
        .when(on, |d| d.child(icon("check", 18., tw::PURPLE_500)))
        .test_support()
}

fn wizard_tab(view: &GuideView, cx: &mut Cx) -> Div {
    let w = &view.wizard;
    let (status_color, status_icon, status) = match &w.check {
        // 경로가 비면 빨간 안내 (기존 `updatePathDisplay`의 빈 경로)
        _ if w.log_dir.as_os_str().is_empty() => (
            0xf87171,
            "circle-alert",
            "로그 폴더를 찾을 수 없습니다. [경로 변경]을 눌러주세요.".to_string(),
        ),
        FolderCheck::Found(n) => (
            0x34d399,
            "circle-check",
            format!("정상 연동 완료! (로그 파일 {n}개 발견)"),
        ),
        FolderCheck::Problem(m) => (tw::AMBER_400, "triangle-alert", m.clone()),
    };
    let log_dir = w.log_dir.display().to_string();
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(section_head(
            "rocket",
            tw::PURPLE_500,
            "딱 2가지만 확인하면 바로 사용할 수 있습니다!",
            "게임 내 옵션 확인과 서버 선택만으로 모든 기능이 자동 활성화됩니다.",
        ))
        // 1단계: 인게임 채팅 로그 켜기
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(14.))
                .px(px(20.))
                .py(px(16.))
                .rounded(px(12.))
                .bg(alpha(tw::AMBER_500, 0.08))
                .border_1()
                .border_color(alpha(tw::AMBER_500, 0.35))
                .child(step_badge("1", tw::AMBER_500, tw::SLATE_900))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(
                                    text(15., tw::AMBER_400, "게임 내 [채팅 로그] 저장 활성화 (필수)")
                                        .font_weight(FontWeight::EXTRA_BOLD),
                                )
                                .child(
                                    div()
                                        .px(px(6.))
                                        .py(px(2.))
                                        .rounded(px(5.))
                                        .bg(alpha(tw::AMBER_500, 0.2))
                                        .border_1()
                                        .border_color(rgb(tw::AMBER_500))
                                        .text_size(px(11.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::AMBER_400))
                                        .child("필수"),
                                ),
                        )
                        .child(rich(
                            13.,
                            vec![
                                div().child("테일즈위버 인게임에서"),
                                div()
                                    .px(px(5.))
                                    .rounded(px(4.))
                                    .bg(alpha(tw::WHITE, 0.1))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::WHITE))
                                    .child("단축키 O"),
                                div().child("(환경설정) ➡️"),
                                strong("[게임]"),
                                div().child("탭 ➡️"),
                                strong("'채팅 로그'"),
                                div().child("를"),
                                strong("ON"),
                                div().child("으로 켜주세요."),
                            ],
                        ))
                        .child(text(
                            12.,
                            tw::SLATE_400,
                            "※ 채팅 로그가 켜져 있어야 경험치 미터기, 보스 알림, 득템 자동 기록이 작동합니다.",
                        )),
                ),
        )
        // 2단계: 서버와 폴더
        .child(
            card()
                .px(px(16.))
                .py(px(14.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(step_badge("2", tw::PURPLE_500, tw::WHITE))
                        .child(bold(14.5, tw::SLATE_100, "플레이 서버 선택 & 경로 확인")),
                )
                .child(
                    div()
                        .flex()
                        .gap(px(10.))
                        .when(view.wizard.profile.is_some(), |d| {
                            d.child(server_card(view, 7, "하이아칸", "하이아칸 서버 (기본값)", cx))
                                .child(server_card(view, 16, "네냐플", "네냐플 서버", cx))
                        })
                        // 서버는 프로필마다 저장한다. 고른 프로필이 없으면 고를 때 정하게 한다.
                        .when(view.wizard.profile.is_none(), |d| {
                            d.child(
                                div()
                                    .id("wizard-no-profile")
                                    .child(text(
                                        12.5,
                                        tw::SLATE_400,
                                        "플레이 서버는 프로필을 만들거나 고를 때 정합니다.",
                                    ))
                                    .test_support(),
                            )
                        }),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .px(px(12.))
                        .py(px(8.))
                        .rounded(px(8.))
                        .bg(alpha(tw::SLATE_900, 0.6))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.06))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .child(bold(12.5, tw::SLATE_300, "📁 채팅 로그 폴더"))
                                .child(
                                    nav_button("browse-log", "경로 변경", Some("folder-search"), 11.5)
                                        .px(px(8.))
                                        .py(px(3.))
                                        .key_click().on_click(cx.listener(|this, _, _, cx| this.browse(cx)))
                                        .test_support(),
                                ),
                        )
                        .child(
                            div()
                                .id("wizard-log-path")
                                .px(px(8.))
                                .py(px(6.))
                                .rounded(px(6.))
                                .bg(alpha(tw::BLACK, 0.3))
                                .border_1()
                                .border_color(alpha(tw::WHITE, 0.08))
                                .text_size(px(12.))
                                // 기존 칸 `placeholder="자동 감지 중..."`: 경로가 비면 흐린 안내
                                .text_color(rgb(if log_dir.is_empty() {
                                    tw::SLATE_500
                                } else {
                                    tw::SLATE_200
                                }))
                                .child(if log_dir.is_empty() {
                                    "자동 감지 중...".to_string()
                                } else {
                                    log_dir
                                })
                                .test_support(),
                        )
                        .child(
                            div()
                                .id("wizard-path-status")
                                .flex()
                                .items_center()
                                .gap(px(4.))
                                .text_size(px(11.5))
                                .text_color(rgb(status_color))
                                .child(icon(status_icon, 13., status_color))
                                .child(status)
                                .test_support(),
                        ),
                ),
        )
        // 준비 완료
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .px(px(18.))
                .py(px(12.))
                .rounded(px(12.))
                .bg(linear_gradient(
                    135.,
                    linear_color_stop(alpha(tw::PURPLE_500, 0.15), 0.),
                    linear_color_stop(alpha(tw::INDIGO_500, 0.15), 1.),
                ))
                .border_1()
                .border_color(alpha(tw::PURPLE_500, 0.3))
                .child(
                    div()
                        .flex_1()
                        .flex()
                        .flex_col()
                        .gap(px(1.))
                        .child(bold(14., 0xe9d5ff, "준비 완료! ✨"))
                        .child(text(
                            12.,
                            tw::SLATE_300,
                            "첫 설정에서 득템 목록이 비어 있으면 추천 세트를 적용합니다. 과거 로그 복원은 설정에서 실행할 수 있습니다.",
                        )),
                )
                .child(
                    primary_button("wizard-start", "지금 바로 시작하기", "rocket", 14.)
                        .px(px(18.))
                        .py(px(8.))
                        .key_click().on_click(cx.listener(|this, _, window, cx| this.finish(window, cx)))
                        .test_support(),
                ),
        )
}

fn intro_tab() -> Div {
    const FEATURES: [(&str, u32, &str, &str); 6] = [
        (
            "trending-up",
            0x4ade80,
            "실시간 경험치(XP) 미터기",
            "획득 경험치, 분당 효율(EPM), 잡은 몬스터 수를 실시간 계산하여 화면에 표시합니다.",
        ),
        (
            "calendar",
            0x38bdf8,
            "모험일지 자동 기록",
            "획득한 득템 로그를 실시간 감지하여 달력 및 시간별 타임라인에 자동 박제합니다.",
        ),
        (
            "bell",
            0xf59e0b,
            "필드 보스 출현 경고",
            "보스 타임라인 기반 스폰 카드가 게임 화면 우측 및 알람 팝업으로 노출됩니다.",
        ),
        (
            "flask-conical",
            0xc084fc,
            "지능형 버프 타이머",
            "도핑 버프 만료 전(1분, 10초, 5초) 화면 중앙 경고 카드로 시각 및 오디오 알림을 울립니다.",
        ),
        (
            "message-square",
            0x818cf8,
            "자석형 채팅 오버레이",
            "게임 창에 자석처럼 연동되어 화면 가림 없이 투명하게 채팅과 외치기를 감시합니다. 스크롤하거나 위치를 옮길 때는 마우스 투과를 먼저 꺼주세요.",
        ),
        (
            "check-square",
            0xec4899,
            "일일/주간 숙제 체크",
            "놓치기 쉬운 주요 콘텐츠 클리어 횟수를 한눈에 체크하고 완료 현황을 확인합니다.",
        ),
    ];
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(section_head(
            "compass",
            tw::PURPLE_500,
            "TWeak 핵심 기능 요약",
            "사냥과 레이드 등 플레이에 필요한 편의 기능을 실시간 모니터링합니다.",
        ))
        .child(
            div()
                .grid()
                .grid_cols(2)
                .gap(px(10.))
                .children(
                    FEATURES
                        .iter()
                        .enumerate()
                        .map(|(i, (name, color, title, desc))| {
                            div()
                                .id(("feature-card", i))
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .px(px(16.))
                                .py(px(13.))
                                .rounded(px(10.))
                                .bg(alpha(tw::SLATE_800, 0.35))
                                .border_1()
                                .border_color(alpha(tw::WHITE, 0.06))
                                .hover(|s| s.border_color(alpha(tw::PURPLE_500, 0.3)))
                                .child(
                                    div()
                                        .flex()
                                        .items_center()
                                        .gap(px(7.))
                                        .child(icon(name, 16., *color))
                                        .child(bold(14.5, tw::SLATE_100, *title)),
                                )
                                .child(text(13., tw::SLATE_400, *desc))
                        }),
                ),
        )
}

fn setup_tab() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(section_head(
            "folder-key",
            tw::PURPLE_500,
            "테일즈위버 로그(ChatLog) 폴더 연동",
            "경험치 계산, 보스 알림, 득템 기록을 위해 본인의 테일즈위버 로그 폴더 경로를 확인해주세요.",
        ))
        .child(
            accent_card(0x34d399, 0x10b981)
                .px(px(16.))
                .py(px(10.))
                .gap(px(4.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(icon("circle-check", 15., 0x6ee7b7))
                        .child(bold(13.5, 0x6ee7b7, "시작 마법사에서 설정하셨다면 무시하셔도 돼요! ✨")),
                )
                .child(text(
                    12.,
                    tw::SLATE_400,
                    "첫 번째 탭(시작 마법사)에서 로그 경로와 서버를 이미 확인하셨다면 자동으로 연동 완료된 상태입니다.",
                )),
        )
        .child(shortcut_button("go-chatlog", "채팅 로그 설정 바로 가기", |cx| {
            settings::open_section(settings::LOG_FOLDER_SECTION, "chatlog", cx)
        }))
}

/// HUD 탭의 한 줄 (`.feature-bullet`)
fn hud_entry(i: usize, name: &str, color: u32, title: &str, side: Div, desc: Div) -> Stateful<Div> {
    div()
        .id(("hud-entry", i))
        .flex()
        .flex_col()
        .gap(px(7.))
        .px(px(18.))
        .py(px(13.))
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_800, 0.35))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(icon(name, 16., color))
                        .child(bold(15., tw::SLATE_100, title.to_string())),
                )
                .child(side),
        )
        .child(desc)
}

/// HUD 줄의 작은 바로 가기 단추 (id, 이름, 하는 일)
type HudLink = (&'static str, &'static str, fn(&mut App));

/// HUD 줄 오른쪽: 작은 바로 가기 단추와 단축키
fn hud_side(button: Option<HudLink>, action: HotkeyAction, cx: &App) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .when_some(button, |d, (id, label, go)| {
            d.child(
                nav_button(id, label, None, 11.)
                    .px(px(6.))
                    .py(px(2.))
                    .key_click()
                    .on_click(move |_, _, cx| go(cx))
                    .test_support(),
            )
        })
        .child(key_badges(action, cx))
}

fn hud_tab(cx: &mut Cx) -> Div {
    let desc = |t: &str| text(13.5, tw::SLATE_300, t.to_string());
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .child(section_head(
                    "layers",
                    tw::PURPLE_500,
                    "게임 오버레이 HUD 안내 & 단축키",
                    rich(
                        13.5,
                        vec![
                            div().child("환경설정의"),
                            strong("[HUD → HUD 위치]"),
                            div().child("에서 마우스 드래그로 원하는 위치에 자유롭게 배치할 수 있습니다."),
                        ],
                    )
                    .text_color(rgb(tw::SLATE_400)),
                ))
                .child(
                    nav_button("go-hud-edit", "위치 편집", Some("crosshair"), 12.5)
                        .px(px(12.))
                        .py(px(6.))
                        .key_click().on_click(|_, _, cx| {
                            settings::open_section(settings::HUD_POSITION_SECTION, "display:game-overlay", cx)
                        })
                        .test_support(),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(hud_entry(
                    0,
                    "timer",
                    0x818cf8,
                    "1. 스톱워치 (타이머 HUD)",
                    hud_side(None, HotkeyAction::ToggleStopwatch, cx),
                    desc("보스 레이드 및 인던 클리어 타임을 실시간 측정하는 초단위 타이머입니다."),
                ))
                .child(hud_entry(
                    1,
                    "notebook-tabs",
                    0x2dd4bf,
                    "2. 오늘의 요약 HUD",
                    hud_side(
                        Some(("go-today-settings", "설정", |cx| {
                            settings::open_page("today-summary", "chatlog:sub-tab-today-summary", cx)
                        })),
                        HotkeyAction::ToggleTodaySummaryHud,
                        cx,
                    ),
                    desc("오늘 획득 시드, ELSO 포인트, 득템 목록, 숙제 현황을 실시간 요약 모니터링합니다."),
                ))
                .child(hud_entry(
                    2,
                    "trending-up",
                    0x4ade80,
                    "3. 실시간 경험치(XP) 미터기",
                    hud_side(
                        Some(("go-xp", "상세창", |cx| {
                            commands::run(Command::ToggleXpSession, cx)
                        })),
                        HotkeyAction::ToggleXpSession,
                        cx,
                    ),
                    rich(
                        13.5,
                        vec![
                            div().child("사냥 중 획득 총 경험치, 분당 효율(EPM), 잡은 몬스터 수를 실시간 계산합니다. (초기화:"),
                            key_inline(HotkeyAction::ResetXpSession, cx),
                            div().child(")"),
                        ],
                    ),
                ))
                .child(hud_entry(
                    3,
                    "gem",
                    0xfbbf24,
                    "4. 어밴던로드 위젯",
                    hud_side(
                        Some(("go-magic-stone", "계산기", |cx| {
                            commands::run(
                                Command::ToggleFeature(crate::features::magic_stone::ID),
                                cx,
                            )
                        })),
                        HotkeyAction::ToggleAbandonedHud,
                        cx,
                    ),
                    desc("어밴던로드 지역별 입장 횟수와 마정석 실시간 수익을 집계합니다. (10회 달성 시 축하 카드)"),
                ))
                .child(hud_entry(
                    4,
                    "flask-conical",
                    0xc084fc,
                    "5. 지능형 버프 타이머 HUD",
                    hud_side(
                        Some(("go-buff-timer", "상세창", |cx| {
                            commands::run(
                                Command::ToggleFeature(crate::features::buff_timer::ID),
                                cx,
                            )
                        })),
                        HotkeyAction::ToggleBuffHud,
                        cx,
                    ),
                    desc("도핑 버프 남은 시간을 뱃지로 표시하고, 만료 1분/10초/5초 전 중앙 경고 알람을 울립니다."),
                ))
                .child(hud_entry(
                    5,
                    "pickaxe",
                    0x67e8f9,
                    "6. 발굴지 현황판",
                    bold(11., tw::SLATE_500, "입장 시 자동 표시"),
                    desc("일반·포탈·이공간 보상과 포탈 1~4 방문 여부를 한 판 동안 추적하고, 입장 5분 뒤 자동으로 닫힙니다."),
                )),
        )
}

fn fullscreen_tab(cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(section_head(
            "monitor",
            tw::RED_500,
            "전체화면 실행 시 오버레이 가려짐 대처법",
            "게임 화면 위에 오버레이가 보이지 않을 때 아래 2가지 방법을 확인하세요.",
        ))
        .child(shortcut_button(
            "go-launcher-layout",
            "사이드바/독 배치 설정 바로 가기",
            |cx| settings::open_page("launcher-layout", "display:sidebar", cx),
        ))
        .child(
            accent_card(tw::RED_500, tw::RED_500)
                .child(bold(
                    14.5,
                    tw::RED_400,
                    "Q. 왜 오버레이 창이 게임 화면 뒤로 숨나요?",
                ))
                .child(
                    rich(
                        13.,
                        vec![
                            div().child("테일즈위버가"),
                            strong("독점적 전체화면 모드"),
                            div().child(
                                "일 때는 윈도우 OS 특성상 오버레이 창이 게임 뒤로 가려집니다.",
                            ),
                        ],
                    )
                    // 기존 `line-height: 1.55`
                    .line_height(relative(1.55)),
                ),
        )
        .child(
            accent_card(0x34d399, 0x10b981)
                .child(bold(14.5, 0x6ee7b7, "💡 추천 해결 방법 2가지"))
                .child(rich(
                    13.,
                    vec![
                        div().child("1."),
                        strong("[강력 권장]"),
                        div().child("테일즈위버 인게임 옵션에서 화면을"),
                        strong("'전체 창 모드(Borderless)'"),
                        div().child("또는"),
                        strong("'창 모드'"),
                        div().child("로 변경해 주세요."),
                    ],
                ))
                .child(rich(
                    13.,
                    vec![
                        div().child("2. 환경설정에서 배치를"),
                        strong("독(Dock) 모드"),
                        div().child("로 설정하여 단축키("),
                        key_inline(HotkeyAction::ToggleDock, cx),
                        div().child(")로 끄고 켤 수 있습니다."),
                    ],
                )),
        )
        .child(screenshot(
            "guide_dock_ingame.png",
            160.,
            "인게임 독(Dock) 모드 배치 스크린샷 영역",
        ))
}

fn sound_tab() -> Div {
    let tip = |head: &str, rest: &str| {
        rich(
            13.,
            vec![
                div().child("•"),
                strong(head),
                div().child(rest.to_string()),
            ],
        )
    };
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(section_head(
            "volume-2",
            tw::PURPLE_500,
            "알림 효과음 및 볼륨 변경",
            "필드보스 출현, 지정 단어 감지 등 상황별 알람음을 원하는 사운드로 변경할 수 있습니다.",
        ))
        .child(shortcut_button("go-sound", "소리 및 알림음 설정 바로 가기", |cx| {
            settings::open_sounds(cx)
        }))
        .child(
            card()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(icon("info", 16., tw::PURPLE_500))
                        .child(bold(14., tw::SLATE_100, "알림음 설정 팁")),
                )
                .child(tip(
                    "상황별 알림음 변경",
                    ": 보스 알림, 단어 알림 설정 창 하단 드롭다운에서 원하는 사운드(예: orb.mp3 등)를 선택하고 테스트 재생할 수 있습니다.",
                ))
                .child(tip(
                    "기능별 음량 조절",
                    ": 환경설정 ➡️ [소리 → 기능별 음량]에서 조절하고, 모든 소리는 [알림 → 공통 정책]에서 한 번에 끌 수 있습니다.",
                )),
        )
}

fn history_case(tint: u32, title_color: u32, title: &str, desc: &str) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .p(px(12.))
        .rounded(px(10.))
        .bg(alpha(tint, 0.08))
        .border_1()
        .border_color(alpha(tint, 0.18))
        .child(text(12.5, title_color, title.to_string()).font_weight(FontWeight::EXTRA_BOLD))
        .child(text(12., tw::SLATE_400, desc.to_string()).line_height(relative(1.5)))
}

fn history_tab() -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(section_head(
            "history",
            tw::PURPLE_500,
            "과거 채팅 로그에서 누락 기록 복원",
            "앱을 꺼둔 동안 쌓인 채팅 로그도 설정 화면에서 다시 분석할 수 있습니다.",
        ))
        .child(
            card()
                .gap(px(12.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .child(icon("file-search", 17., tw::PURPLE_400))
                        .child(
                            text(14., tw::SLATE_100, "이럴 때 사용하세요")
                                .font_weight(FontWeight::EXTRA_BOLD),
                        ),
                )
                .child(
                    div()
                        .grid()
                        .grid_cols(3)
                        .gap(px(10.))
                        .child(history_case(
                            tw::PURPLE_500,
                            0xe9d5ff,
                            "앱을 늦게 실행했을 때",
                            "이미 저장된 로그에서 빠진 자동 기록을 찾아 복원합니다.",
                        ))
                        .child(history_case(
                            tw::BLUE_500,
                            0xbfdbfe,
                            "기록이 누락된 것 같을 때",
                            "설정 화면에 표시된 기간의 로그를 안전하게 다시 확인합니다.",
                        ))
                        .child(history_case(
                            0x10b981,
                            0xa7f3d0,
                            "진행 상태를 확인할 때",
                            "동기화 진행 여부와 처리 결과를 같은 화면에서 확인합니다.",
                        )),
                ),
        )
        .child(
            card()
                .gap(px(9.))
                .bg(alpha(tw::AMBER_400, 0.04))
                .border_color(alpha(tw::AMBER_400, 0.22))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(icon("info", 16., 0xfde68a))
                        .child(text(13.5, 0xfde68a, "알아두세요").font_weight(FontWeight::EXTRA_BOLD)),
                )
                .children(
                    [
                        "• 테일즈위버의 원본 채팅 로그 파일이 PC에 남아 있어야 합니다.",
                        "• 로그 파일이 많으면 분석 중 프로그램이 일시적으로 느려질 수 있습니다. 진행이 끝날 때까지 잠시 기다려 주세요.",
                        "• 이 기능은 PC의 채팅 로그를 모험일지 등에 반영하는 기능이며, Google Drive 기기 간 동기화와는 별개입니다.",
                    ]
                    .map(|t| text(12.5, tw::SLATE_300, t).line_height(relative(1.65))),
                )
                .child(rich(
                    12.5,
                    vec![
                        div().child("•"),
                        div()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::WHITE))
                            .child("설정 → 채팅 로그 → 과거 로그 복원"),
                        div().child("에서 언제든 다시 실행할 수 있습니다."),
                    ],
                )),
        )
        .child(shortcut_button("go-history-sync", "과거 채팅 로그 동기화 열기", |cx| {
            settings::open_page("log-restore", "chatlog:history-sync", cx)
        }))
}

/// 단축키 표의 줄 (이름, 덧붙임, 동작) — 기존 표와 같은 순서
const SHORTCUT_ROWS: [(&str, Option<&str>, HotkeyAction); 10] = [
    ("사이드바(주제어 창) 토글", None, HotkeyAction::ToggleDock),
    (
        "웹·채팅 오버레이 마우스 투과 토글",
        Some("메인·보조 1·보조 2 채팅창 포함 · 초록색이면 클릭/휠/드래그가 게임으로 전달"),
        HotkeyAction::ToggleClickThrough,
    ),
    (
        "일일 보스 / 숙제 체크리스트 토글",
        None,
        HotkeyAction::ToggleContentsChecker,
    ),
    (
        "스톱워치 타이머 HUD 토글",
        None,
        HotkeyAction::ToggleStopwatch,
    ),
    (
        "오늘의 요약 HUD 토글",
        None,
        HotkeyAction::ToggleTodaySummaryHud,
    ),
    ("버프 타이머 HUD 토글", None, HotkeyAction::ToggleBuffHud),
    (
        "어밴던로드 HUD 토글",
        None,
        HotkeyAction::ToggleAbandonedHud,
    ),
    (
        "실시간 경험치(XP) HUD 토글",
        None,
        HotkeyAction::ToggleXpSession,
    ),
    (
        "실시간 경험치(XP) 세션 측정치 초기화",
        None,
        HotkeyAction::ResetXpSession,
    ),
    (
        "실시간 채팅 오버레이 토글",
        None,
        HotkeyAction::ToggleChatOverlay,
    ),
];

fn table_cell(width: f32) -> Div {
    div().w(relative(width)).px(px(14.)).py(px(8.))
}

fn green(t: &str) -> Div {
    div()
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(0x4ade80))
        .child(t.to_string())
}

fn pass_box(title_color: u32, title: &str, lines: [&str; 2]) -> Div {
    div()
        .flex()
        .flex_col()
        .px(px(11.))
        .py(px(9.))
        .rounded(px(8.))
        .bg(alpha(tw::SLATE_900, 0.45))
        .text_size(px(12.5))
        .line_height(relative(1.55))
        .text_color(rgb(tw::SLATE_300))
        .child(bold(12.5, title_color, title.to_string()))
        .children(lines.map(|l| div().child(l.to_string())))
}

fn shortcut_table(cx: &App) -> impl IntoElement + use<> {
    div()
        .id("shortcut-table")
        .flex()
        .flex_col()
        .rounded(px(10.))
        .overflow_hidden()
        .bg(alpha(tw::SLATE_800, 0.3))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .flex()
                .bg(alpha(tw::SLATE_800, 0.5))
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.04))
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child(table_cell(0.58).child("기능 안내"))
                .child(table_cell(0.42).child("단축키")),
        )
        .children(
            SHORTCUT_ROWS
                .iter()
                .enumerate()
                .map(|(i, (label, sub, action))| {
                    div()
                        .id(("shortcut-row", i))
                        .flex()
                        .items_center()
                        .border_b_1()
                        .border_color(alpha(tw::WHITE, 0.04))
                        .text_size(px(13.))
                        .text_color(rgb(tw::SLATE_300))
                        .child(
                            table_cell(0.58)
                                .flex()
                                .flex_col()
                                .child(label.to_string())
                                .when_some(*sub, |d, s| d.child(text(11., tw::SLATE_400, s))),
                        )
                        .child(table_cell(0.42).child(key_badges(*action, cx)))
                        .test_support()
                }),
        )
        .test_support()
}

fn pass_through_guide(cx: &App) -> Div {
    accent_card(0x4ade80, tw::GREEN_500)
        .px(px(18.))
        .py(px(14.))
        .gap(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(7.))
                .child(icon("mouse-pointer-2", 17., 0x86efac))
                .child(text(15., 0x86efac, "마우스 투과 사용법").font_weight(FontWeight::EXTRA_BOLD)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(7.))
                .p(px(10.))
                .rounded(px(9.))
                .bg(alpha(tw::SLATE_900, 0.55))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.07))
                .child(overlay_controls_image())
                .child(text(
                    11.5,
                    tw::SLATE_400,
                    "사이드바의 채팅 오버레이 버튼으로 창을 표시하고, 바로 아래 마우스 버튼으로 투과 상태를 전환합니다.",
                )),
        )
        .child(
            div()
                .grid()
                .grid_cols(2)
                .gap(px(10.))
                .child(pass_box(
                    0xa7f3d0,
                    "투과 적용 창",
                    ["웹 브라우저 오버레이", "채팅 오버레이 메인·보조 1·보조 2"],
                ))
                .child(pass_box(
                    0xc4b5fd,
                    "투과되지 않는 창",
                    ["사이드바·독, 설정 창", "체크리스트·계산기 등 일반 기능 창"],
                )),
        )
        .child(rich(
            12.5,
            vec![
                green("1."),
                div().child("사이드바·독의 마우스 아이콘이"),
                green("초록색이면 투과가 켜진 상태"),
                div().child("입니다. 클릭·휠 스크롤·드래그가 게임으로 전달됩니다."),
            ],
        ))
        .child(rich(
            12.5,
            vec![
                green("2."),
                div().child("스크롤바가 움직이지 않거나 채팅창을 옮길 수 없다면 아이콘 또는"),
                key_inline(HotkeyAction::ToggleClickThrough, cx),
                div().child("로 투과를 끄세요."),
            ],
        ))
        .child(rich(
            12.5,
            vec![
                green("3."),
                div().child(
                    "투과를 끈 뒤 채팅창을 스크롤하고, 상단 이동 영역을 드래그해 위치를 옮길 수 있습니다.",
                ),
            ],
        ))
        .child(
            div()
                .pt(px(9.))
                .border_t_1()
                .border_color(alpha(tw::WHITE, 0.06))
                .child({
                    // 기존: `<strong>보이기/숨기기</strong>`와 `<strong>마우스 투과</strong>`만 굵게
                    let line = "※ 채팅 오버레이 보이기/숨기기와 마우스 투과는 서로 다른 기능이며, 창을 다시 표시해도 저장된 투과 상태가 유지됩니다.";
                    let bold = |word: &str| {
                        let at = line.find(word).expect("굵은 말");
                        (
                            at..at + word.len(),
                            HighlightStyle {
                                font_weight: Some(FontWeight::BOLD),
                                ..Default::default()
                            },
                        )
                    };
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::AMBER_300))
                        .child(
                            StyledText::new(line)
                                .with_highlights([bold("보이기/숨기기"), bold("마우스 투과")]),
                        )
                }),
        )
}

fn shortcuts_tab(cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(14.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(section_head(
                    "keyboard",
                    tw::PURPLE_500,
                    "단축키 요약",
                    "게임 중 단축키로 주요 창을 빠르게 끄고 켤 수 있습니다.",
                ))
                .child(
                    nav_button("go-shortcuts", "단축키 변경", Some("settings"), 12.5)
                        .px(px(12.))
                        .py(px(6.))
                        .key_click()
                        .on_click(|_, _, cx| settings::open_page("shortcut-app", "shortcuts", cx))
                        .test_support(),
                ),
        )
        .child(shortcut_table(cx))
        .child(pass_through_guide(cx))
}

// ---------- 창 ----------

fn header() -> WindowHeader {
    window_header("sparkles", tw::VIOLET_500, tw::VIOLET_400, GUIDE_TITLE)
        .close_tip("닫기 (ESC)")
        .bare(22.)
        .close_look(CloseLook::Soft {
            base: 0x64748b,
            size: 20.,
        })
        .title_size(18.)
        .title_color(tw::SLATE_300)
}

/// `.guide-tabs`
fn tab_bar(view: &GuideView, cx: &mut Cx) -> Stateful<Div> {
    div()
        .id("guide-tabs")
        .overflow_x_scroll()
        .track_scroll(&view.tabs_scroll)
        .flex()
        .flex_none()
        .gap(px(4.))
        .px(px(16.))
        .pt(px(6.))
        .bg(alpha(tw::SLATE_900, 0.5))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .children(TABS.iter().enumerate().map(|(i, (name, label))| {
            let active = view.nav.page == i;
            let color = if active {
                tw::PURPLE_400
            } else {
                tw::SLATE_400
            };
            div()
                .id(SharedString::from(format!("tab-{i}")))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(5.))
                .px(px(11.))
                .py(px(9.))
                .rounded_t(px(8.))
                .border_b_3()
                .text_size(px(13.))
                .whitespace_nowrap()
                .cursor_pointer()
                .text_color(rgb(color))
                .when(active, |d| {
                    d.border_color(rgb(tw::PURPLE_500))
                        .bg(alpha(tw::PURPLE_500, 0.1))
                        .font_weight(FontWeight::BOLD)
                })
                .when(!active, |d| {
                    d.border_color(alpha(tw::WHITE, 0.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .hover(|s| s.text_color(rgb(tw::SLATE_100)).bg(alpha(tw::WHITE, 0.04)))
                })
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.go(i, cx)))
                .child(icon(name, 16., color))
                .child(label.to_string())
                .test_support()
        }))
}

fn content(view: &GuideView, cx: &mut Cx) -> impl IntoElement + use<> {
    let panel = match view.nav.page {
        0 => wizard_tab(view, cx),
        1 => intro_tab(),
        2 => setup_tab(),
        3 => hud_tab(cx),
        4 => fullscreen_tab(cx),
        5 => sound_tab(),
        6 => history_tab(),
        _ => shortcuts_tab(cx),
    };
    div()
        .id(SharedString::from(format!("panel-{}", view.nav.page)))
        .flex_1()
        .min_h_0()
        .px(px(24.))
        .py(px(18.))
        .overflow_y_scroll()
        .scrollbar_y(Tone::GUIDE)
        // 탭을 바꾸면 0.2초 동안 3px 아래에서 서서히 나타난다 (기존 `.content-panel` fadeIn).
        .child(panel.relative().with_animation(
            ("guide-panel-fade", view.nav.page),
            Animation::new(std::time::Duration::from_millis(200)).with_easing(ease_in_out),
            |d, t| d.opacity(t).top(px(3. * (1. - t))),
        ))
        .test_support()
}

/// `.guide-footer`
fn footer(view: &GuideView, cx: &mut Cx) -> Div {
    let first = !view.nav.has_prev();
    let last = view.nav.is_last();
    let note = match &view.wizard.status {
        Some(s) => div()
            .id("wizard-status")
            .text_size(px(14.))
            .text_color(rgb(0xfca5a5))
            .child(s.clone())
            .test_support()
            .into_any_element(),
        None => div()
            .text_size(px(12.5))
            .text_color(rgb(tw::SLATE_500))
            .child(REOPEN)
            .into_any_element(),
    };
    div()
        .h(px(62.))
        .flex()
        .flex_none()
        .items_center()
        .justify_between()
        .px(px(22.))
        .bg(alpha(tw::SLATE_900, 0.98))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                // 첫 탭에서는 자리만 차지한다 (기존 `visibility: hidden`).
                .child(div().w(px(72.)).when(!first, |d| {
                    d.child(
                        nav_button("prev-btn", "이전", Some("chevron-left"), 13.)
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.prev(cx)))
                            .test_support(),
                    )
                }))
                .child(note),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .when(!last, |d| {
                    d.child(
                        nav_button("next-btn", "다음", None, 13.)
                            .child(icon("chevron-right", 16., 0xe9d5ff))
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.next(cx)))
                            .test_support(),
                    )
                })
                .child(
                    primary_button("start-btn", "시작하기", "rocket", 14.5)
                        .key_click()
                        .on_click(cx.listener(|this, _, window, cx| this.finish(window, cx)))
                        .test_support(),
                ),
        )
}

impl Render for GuideView {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        div()
            .id("guide")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BACKGROUND))
            .text_color(rgb(tw::SLATE_100))
            .capture_key_down(cx.listener(|_, e: &KeyDownEvent, window, _| {
                if e.keystroke.key == "escape" {
                    window.remove_window();
                }
            }))
            .child(header())
            .child(tab_bar(self, cx))
            .child(content(self, cx))
            .child(footer(self, cx))
    }
}
