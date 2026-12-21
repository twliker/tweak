//! 고정 메모 편집 창과 게임 화면 메모 (기존 `pinned-note.html`, `companion-hud.ts`, 규칙은 [`tw_core::pinned_note`]).
//!
//! 기능 계약
//! - 메모 본문은 지금 프로필 설정(`pinnedNoteText`)에, 표시·글자 크기·글자 색·배경은 기기 설정에 저장한다.
//!   "메모 저장"을 눌러야 저장한다. 프로필을 고르기 전에는 저장하지 않는다.
//! - 본문은 1,000자(UTF-16)까지 받는다. 넘는 입력은 잘라 낸다. 글자 수와 미리보기는 입력할 때마다 바뀐다.
//! - 저장하지 않은 변경이 있으면 닫기·Esc는 창 안에서 버릴지 묻는다. 프로필이 바뀌면 새 프로필의 메모를 다시 읽는다.
//! - "HUD 위치 설정"은 클릭 투과를 꺼서 게임 화면 메모를 끌어 옮길 수 있게 한다(기존 HUD 위치 편집 대신).
//! - 게임 화면 메모([`hud`])는 표시가 켜져 있고 본문이 있을 때만 [`crate::features::sync_overlays`]가 연다.

mod hud;
mod view;

#[cfg(test)]
mod tests;

use gpui_kit::component::color_picker::{ColorPickerEvent, ColorPickerState};
use gpui_kit::component::input::{InputEvent, TextareaState};
use gpui_kit::*;
use serde_json::{Map, Value, json};
use tw_core::pinned_note::{
    BACKGROUND_KEY, COLOR_KEY, ENABLED_KEY, FONT_KEY, MAX_LENGTH, PLACEHOLDER, TEXT_KEY,
    clamp_text, color, font_size,
};

pub use hud::{DEFAULT_POSITION as HUD_DEFAULT_POSITION, HUD_ID, PinnedNoteHud};

use crate::device_settings::DeviceSettings;
use crate::exit_guard::{CloseGuard, DraftHolder};
use crate::feature::{Feature, FeatureId};
use crate::features::hunting_path::{hex_color, parse_color};
use crate::game_model::GameModel;
use crate::profile_switch::{self, ProfileDraft};
use crate::recording::RecordingModel;
use crate::settings_source;
use tw_core::exit_guard::DraftState;

pub const ID: FeatureId = FeatureId("pinned-note");

pub const NEED_PROFILE: &str = "메모를 저장할 프로필을 먼저 선택해 주세요.";
pub const SAVED: &str = "저장했습니다.";
pub const SAVE_FAILED: &str = "저장하지 못했습니다.";
pub const RELOADED: &str = "프로필이 바뀌어 메모를 다시 불러왔습니다.";

/// 게임 화면 메모의 모양 (기기 설정)
#[derive(Clone, Debug, PartialEq)]
pub struct Style {
    pub enabled: bool,
    pub font: u8,
    /// `#rrggbb`
    pub color: String,
    pub background: bool,
}

impl Style {
    pub fn from_values(v: &Map<String, Value>) -> Self {
        Self {
            enabled: v.get(ENABLED_KEY).and_then(Value::as_bool) == Some(true),
            font: font_size(v.get(FONT_KEY).and_then(Value::as_f64)),
            color: color(v.get(COLOR_KEY).and_then(Value::as_str)),
            background: v.get(BACKGROUND_KEY).and_then(Value::as_bool) != Some(false),
        }
    }

    pub fn read(cx: &App) -> Self {
        let keys = [ENABLED_KEY, FONT_KEY, COLOR_KEY, BACKGROUND_KEY];
        let values: Map<String, Value> = keys
            .iter()
            .filter_map(|k| DeviceSettings::get(cx, k).map(|v| (k.to_string(), v)))
            .collect();
        Self::from_values(&values)
    }
}

/// 게임 화면 메모를 열어 둘지
pub fn hud_wanted(cx: &App) -> bool {
    let text = &RecordingModel::global(cx).read(cx).pinned_note;
    tw_core::pinned_note::visible(
        DeviceSettings::get(cx, ENABLED_KEY).and_then(|v| v.as_bool()) == Some(true),
        text,
    )
}

/// 편집 중인 값
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub text: String,
    pub style: Style,
}

pub struct PinnedNoteFeature;

impl Feature for PinnedNoteFeature {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "고정 메모"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(260.), px(100.)),
                size: size(px(520.), px(560.)),
            })),
            titlebar: crate::window_frame::titlebar("고정 메모"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| PinnedNoteView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct PinnedNoteView {
    /// 메모를 읽은 프로필 (ID, 이름)
    pub profile: Option<(String, String)>,
    pub text: Entity<TextareaState>,
    pub style: Style,
    /// 마지막으로 읽거나 저장한 값
    pub saved: Draft,
    pub status: Option<SharedString>,
    pub confirm_close: bool,
    pub color_picker: Entity<ColorPickerState>,
    focus: FocusHandle,
    /// 미리보기 (기존 `#pinned-note-preview` `tabindex="0"`: Tab으로 와서 키로 넘긴다)
    pub preview_focus: FocusHandle,
    pub preview_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl PinnedNoteView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let text = cx.new(|cx| {
            TextareaState::new(window, cx)
                .placeholder(PLACEHOLDER)
                .rows(4)
        });
        let style = Style::read(cx);
        let color_picker = cx.new(|cx| {
            ColorPickerState::new(window, cx).default_value(Hsla::from(
                parse_color(&style.color).unwrap_or(rgb(0xffffff)),
            ))
        });
        let recording = RecordingModel::global(cx);
        let mut seen = {
            let m = recording.read(cx);
            (m.active.clone(), m.selection_required)
        };
        let subscriptions = vec![
            cx.subscribe_in(&text, window, |this, state, e: &InputEvent, window, cx| {
                if matches!(e, InputEvent::Change) {
                    let value = state.read(cx).value().to_string();
                    if value.encode_utf16().count() > MAX_LENGTH {
                        let clamped = clamp_text(&value);
                        state.update(cx, |s, cx| s.set_value(clamped, window, cx));
                    }
                    this.status = None;
                    cx.notify();
                }
            }),
            cx.subscribe_in(
                &color_picker,
                window,
                |this, _, e: &ColorPickerEvent, _, cx| {
                    if let ColorPickerEvent::Change(Some(c)) = e {
                        this.set_color(&hex_color(*c), cx);
                    }
                },
            ),
            cx.observe_in(&recording, window, move |this, m, window, cx| {
                let now = {
                    let m = m.read(cx);
                    (m.active.clone(), m.selection_required)
                };
                if now != seen {
                    let same = this.profile.as_ref().map(|p| &p.0) == now.0.as_ref();
                    let waiting = now.0.is_none() || now.1;
                    seen = now;
                    let dirty = this.dirty(cx);
                    // 프로필 선택을 기다리는 동안과 같은 프로필을 다시 고른 뒤에는 적던 것을 지킨다.
                    if dirty && this.profile.is_some() && (waiting || same) {
                        return;
                    }
                    this.load(window, cx);
                    if dirty {
                        this.status = Some(RELOADED.into());
                    }
                }
            }),
            cx.observe(&GameModel::global(cx), |_, _, cx| cx.notify()),
            // 적던 것이 있으면 그대로 두고, 저장하면 그 내용이 남는다.
            crate::profile_applied::watch(window, cx, |this, _, window, cx| {
                if !this.dirty(cx) {
                    this.load(window, cx);
                }
            }),
        ];
        crate::exit_guard::guard_close(ID, "고정 메모", window, cx);
        profile_switch::watch(ID, "고정 메모", window, cx);
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            profile: None,
            text,
            saved: Draft {
                text: String::new(),
                style: style.clone(),
            },
            style,
            status: None,
            confirm_close: false,
            color_picker,
            focus,
            preview_focus: cx.focus_handle().tab_stop(true),
            preview_scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        view.load(window, cx);
        view
    }

    /// 지금 프로필의 메모와 기기 설정을 다시 읽는다.
    pub fn load(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let current = settings_source::page_source(cx).and_then(|s| s.current(cx).ok().flatten());
        let text = current
            .as_ref()
            .and_then(|p| p.values.get(TEXT_KEY))
            .and_then(Value::as_str)
            .map(clamp_text)
            .unwrap_or_default();
        self.profile = current.map(|p| (p.id, p.name));
        self.style = Style::read(cx);
        self.text
            .update(cx, |s, cx| s.set_value(text.clone(), window, cx));
        let color = Hsla::from(parse_color(&self.style.color).unwrap_or(rgb(0xffffff)));
        self.color_picker
            .update(cx, |s, cx| s.set_value(color, window, cx));
        self.saved = Draft {
            text,
            style: self.style.clone(),
        };
        self.status = None;
        cx.notify();
    }

    pub fn draft(&self, cx: &App) -> Draft {
        Draft {
            text: self.text.read(cx).value().to_string(),
            style: self.style.clone(),
        }
    }

    pub fn dirty(&self, cx: &App) -> bool {
        self.draft(cx) != self.saved
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        self.status = None;
        cx.notify();
    }

    pub fn toggle_enabled(&mut self, cx: &mut Context<Self>) {
        self.style.enabled = !self.style.enabled;
        self.changed(cx);
    }

    pub fn toggle_background(&mut self, cx: &mut Context<Self>) {
        self.style.background = !self.style.background;
        self.changed(cx);
    }

    pub fn set_font(&mut self, font: u8, cx: &mut Context<Self>) {
        self.style.font = font_size(Some(f64::from(font)));
        self.changed(cx);
    }

    pub fn set_color(&mut self, text: &str, cx: &mut Context<Self>) {
        let next = color(Some(text));
        if next != self.style.color {
            self.style.color = next;
            self.changed(cx);
        }
    }

    /// 메모 저장: 기기 설정(모양) → 프로필 설정(본문)
    pub fn save(&mut self, cx: &mut Context<Self>) {
        let draft = self.draft(cx);
        let Some(source) = settings_source::page_source(cx) else {
            self.status = Some(NEED_PROFILE.into());
            cx.notify();
            return;
        };
        let profile = match source.current(cx) {
            Ok(Some(p)) => p.id,
            Ok(None) => match &self.profile {
                // 프로필 선택을 기다리는 동안에는 적던 프로필에 저장한다.
                Some((id, _)) => id.clone(),
                None => {
                    self.status = Some(NEED_PROFILE.into());
                    cx.notify();
                    return;
                }
            },
            Err(_) => {
                self.status = Some(SAVE_FAILED.into());
                cx.notify();
                return;
            }
        };
        let s = &draft.style;
        let device = [
            (ENABLED_KEY, json!(s.enabled)),
            (FONT_KEY, json!(s.font)),
            (COLOR_KEY, json!(s.color)),
            (BACKGROUND_KEY, json!(s.background)),
        ];
        let result = device
            .into_iter()
            .try_for_each(|(k, v)| DeviceSettings::set(cx, k, Some(v)))
            .and_then(|_| source.save(&profile, TEXT_KEY, Some(json!(draft.text)), cx));
        self.status = Some(match result {
            Ok(()) => {
                self.saved = draft;
                SAVED.into()
            }
            Err(_) => SAVE_FAILED.into(),
        });
        cx.notify();
    }

    /// HUD 위치 설정: 환경 설정의 HUD 위치 쪽을 연다 (기존 `toggleSettings('hud-position')`).
    /// 거기서 위치 설정을 시작하면 게임 화면의 메모를 끌어 옮기고 넘친 본문을 스크롤할 수 있다.
    pub fn move_hud(&mut self, cx: &mut Context<Self>) {
        crate::features::settings::open_hud_position("hud-position", cx);
    }

    /// 닫기 단추·Esc: 저장하지 않은 변경이 있으면 묻는다.
    pub fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.dirty(cx) {
            self.confirm_close = true;
            cx.notify();
        } else {
            window.remove_window();
        }
    }

    pub fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if crate::widgets::close_select(window, cx) {
        } else if self.confirm_close {
            self.confirm_close = false;
            cx.notify();
        } else {
            self.request_close(window, cx);
        }
    }
}

impl DraftHolder for PinnedNoteView {
    fn draft_state(&self, cx: &App) -> DraftState {
        if self.dirty(cx) {
            DraftState::Dirty
        } else {
            DraftState::Clean
        }
    }
}

impl CloseGuard for PinnedNoteView {
    fn ask_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.request_close(window, cx);
    }
}

impl ProfileDraft for PinnedNoteView {
    fn draft_profile(&self) -> Option<String> {
        self.profile.as_ref().map(|(id, _)| id.clone())
    }
    fn save_draft(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.save(cx);
    }
    fn discard_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load(window, cx);
    }
}

impl Render for PinnedNoteView {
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

impl PinnedNoteView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
