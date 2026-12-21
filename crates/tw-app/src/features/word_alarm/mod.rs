//! 지정 단어 알림 창 (기존 `word-alarm.html`, 규칙은 [`tw_core::word_alarm`], 감지는 [`crate::recording`]).
//!
//! 기능 계약
//! - 안내 띠("작동하지 않나요?" + 환경 설정 채팅 로그 탭 바로가기), 채팅 로그 폴더 경고 띠.
//! - 켜기·대화 내용(5분 이력) 저장 칸, 단어 추가(Enter·추가)·빼기, 알림음 고르기·들어 보기·음량, 최근 24시간 감지 이력.
//! - 켜기·단어·대화 저장은 프로필 공통 설정이라 프로필을 고른 뒤에 바꿀 수 있다. 알림음·음량은 기기 설정이다.
//! - 이력 줄을 누르면 저장된 전후 대화를 펼친다(한 번에 하나, 감지한 줄을 칠한다). 줄 삭제·모두 비우기는 확인을 받는다.
//! - 새 감지·덧붙인 대화가 생기면 바로 다시 읽는다(기존 `diary-updated`). Esc·닫기로 닫는다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit::*;
use serde_json::{Map, Value};
use tw_core::word_alarm::{
    self, ENABLED_KEY, HISTORY_HOURS, HISTORY_KEY, KEYWORDS_KEY, SOUND_KEY, VOLUME_KEY,
    WordAlarmSettings,
};
use tw_store::diary::DiaryDb;

use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::recording::RecordingModel;
use crate::settings_source::{self, SettingsSource};
use crate::widgets::NO_PROFILE;

pub const ID: FeatureId = FeatureId("word-alarm");
const SOUNDS_JSON: &str = include_str!("../../../../../assets/data/sounds.json");

/// 프로필 설정 값으로 (기존 `config.wordAlarm*`)
pub fn settings_from(values: &Map<String, Value>) -> WordAlarmSettings {
    let keywords = values
        .get(KEYWORDS_KEY)
        .and_then(Value::as_array)
        .map(|a| word_alarm::keywords(a.iter().filter_map(Value::as_str)))
        .unwrap_or_default();
    WordAlarmSettings::new(
        values.get(ENABLED_KEY).and_then(Value::as_bool),
        keywords,
        values.get(HISTORY_KEY).and_then(Value::as_bool),
    )
}

/// 기기 설정의 알림음·음량
pub fn sound_from(values: &Map<String, Value>) -> (String, u8) {
    word_alarm::sound(
        values.get(SOUND_KEY).and_then(Value::as_str),
        values.get(VOLUME_KEY).and_then(Value::as_f64),
    )
}

/// 고를 수 있는 알림음 (기존 `loadSoundList`: 기본 목록 + 기기 설정 `customSounds`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SoundItem {
    pub name: String,
    pub file: String,
}

fn sound_items(value: &Value) -> Vec<SoundItem> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|v| {
            Some(SoundItem {
                name: v.get("name")?.as_str()?.to_string(),
                file: v.get("file")?.as_str()?.to_string(),
            })
        })
        .collect()
}

pub fn sound_list(device: &Map<String, Value>) -> Vec<SoundItem> {
    let mut list = serde_json::from_str(SOUNDS_JSON)
        .map(|v: Value| sound_items(&v))
        .unwrap_or_default();
    if let Some(custom) = device.get("customSounds") {
        list.extend(sound_items(custom));
    }
    list
}

/// 고른 알림음의 이름 (목록에 없으면 파일 이름)
/// 소리 고르는 칸. 선택지 ID는 `{칸 ID}-{순서}`다.
pub fn sound_select(
    id: impl Into<gpui_kit::ElementId>,
    sounds: &[SoundItem],
    current: &str,
    color: u32,
    pick: impl Fn(&str, &mut Window, &mut App) + Clone + 'static,
) -> crate::widgets::Select {
    let id = id.into();
    let mut select = crate::widgets::Select::new(id.clone())
        .color(color)
        .placeholder(sound_name(sounds, current));
    for (i, s) in sounds.iter().enumerate() {
        let (file, pick) = (s.file.clone(), pick.clone());
        select = select.option(
            gpui_kit::SharedString::from(format!("{id}-{i}")),
            s.name.clone(),
            s.file == current,
            move |_, window, cx| pick(&file, window, cx),
        );
    }
    select
}

pub fn sound_name(list: &[SoundItem], file: &str) -> String {
    list.iter()
        .find(|s| s.file == file)
        .map(|s| s.name.clone())
        .unwrap_or_else(|| file.to_string())
}

/// 감지 이력 한 줄
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AlarmRow {
    pub id: i64,
    /// 초
    pub at: i64,
    pub keyword: String,
    pub sender: String,
    pub message: String,
}

/// 저장된 전후 대화 한 줄
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ContextRow {
    /// 초
    pub at: i64,
    pub sender: String,
    pub message: String,
    pub color: String,
}

/// 감지 이력 저장소. 실제는 일지 DB, 테스트는 메모리.
pub trait WordAlarmSource {
    fn history(&self, hours: i64, now_ms: i64) -> Vec<AlarmRow>;
    fn context(&self, alarm_id: i64) -> Vec<ContextRow>;
    fn delete(&self, alarm_id: i64);
    fn clear(&self);
}

pub struct WordAlarmSourceHandle(pub Rc<dyn WordAlarmSource>);
impl Global for WordAlarmSourceHandle {}

pub struct StoreWordAlarms {
    pub db: &'static DiaryDb,
}

impl WordAlarmSource for StoreWordAlarms {
    fn history(&self, hours: i64, now_ms: i64) -> Vec<AlarmRow> {
        self.db
            .word_alarm_history(hours, now_ms)
            .into_iter()
            .map(|r| AlarmRow {
                id: r.id,
                at: r.alarm_timestamp,
                keyword: r.keyword,
                sender: r.sender,
                message: r.message,
            })
            .collect()
    }
    fn context(&self, alarm_id: i64) -> Vec<ContextRow> {
        self.db
            .word_alarm_context(alarm_id)
            .into_iter()
            .map(|r| ContextRow {
                at: r.timestamp,
                sender: r.sender,
                message: r.message,
                color: r.color,
            })
            .collect()
    }
    fn delete(&self, alarm_id: i64) {
        self.db.delete_word_alarm_history_item(alarm_id);
    }
    fn clear(&self) {
        self.db.clear_word_alarm_history();
    }
}

pub struct WordAlarm;

impl Feature for WordAlarm {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "지정 단어 알림"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(260.), px(80.)),
                size: size(px(450.), px(950.)),
            })),
            titlebar: crate::window_frame::titlebar("지정 단어 알림"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| WordAlarmView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 확인을 받는 삭제
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    One(i64),
    All,
}

pub struct WordAlarmView {
    /// 설정의 "기능별 상세 설정"에서 가리킨 알림음 칸 깜빡임
    pub flash: crate::highlight::Flash,
    pub scroll: ScrollHandle,
    /// 설정을 저장할 프로필 (고르기 전이면 `None`)
    pub profile: Option<String>,
    pub settings: WordAlarmSettings,
    pub sound: String,
    pub volume: u8,
    pub sounds: Vec<SoundItem>,
    pub keyword: Entity<InputState>,
    pub volume_slider: Entity<SliderState>,
    pub rows: Vec<AlarmRow>,
    /// 펼친 이력과 그 대화
    pub opened: Option<(i64, Vec<ContextRow>)>,
    /// 펼친 대화 맥락 칸의 스크롤
    pub context_scroll: ScrollHandle,
    /// 다음 그리기 뒤 대화 맥락 칸을 옮길 곳 (기존 `loadContextData`의 스크롤)
    pub context_target: Option<tw_core::word_alarm::ContextScroll>,
    pub confirm: Option<Confirm>,
    /// 저장 실패·프로필 안내
    pub message: Option<SharedString>,
    pub chat_log_ok: bool,
    source: Option<Rc<dyn SettingsSource>>,
    /// 마지막으로 본 이력 번호 (`RecordingModel::word_alarm_revision`)
    revision: u64,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl WordAlarmView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let device = DeviceSettings::values(cx);
        let (sound, volume) = sound_from(&device);
        let keyword =
            cx.new(|cx| InputState::new(window, cx).placeholder("예: 지원, 헬프, 대기..."));
        let volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(volume as f32)
        });
        let model = RecordingModel::global(cx);
        let mut subscriptions = vec![
            cx.subscribe_in(&keyword, window, |this, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.add_keyword(window, cx);
                }
            }),
            // 끄는 동안은 숫자만 바꾸고, 놓을 때 기기 설정에 저장한다.
            cx.subscribe(&volume_slider, |this, _, e: &SliderEvent, cx| match e {
                SliderEvent::Change(SliderValue::Single(v)) => {
                    this.volume = v.round().clamp(0., 100.) as u8;
                    cx.notify();
                }
                SliderEvent::Release(SliderValue::Single(v)) => {
                    this.set_volume(v.round().clamp(0., 100.) as u8, cx);
                }
                _ => {}
            }),
            cx.observe(&model, |this, model, cx| {
                let revision = model.read(cx).word_alarm_revision;
                if revision != this.revision {
                    this.revision = revision;
                    this.reload(cx);
                }
            }),
            crate::profile_applied::watch(window, cx, |this, _, _, cx| {
                this.load_settings(cx);
                cx.notify();
            }),
        ];
        // 연 채로 프로필을 바꾸면 그 프로필의 설정을 보인다 (이전 프로필에 저장하지 않는다).
        subscriptions.extend(crate::profile_applied::watch_switch(
            cx,
            |v: &Self| v.profile.clone(),
            Self::load_settings,
        ));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            flash: Default::default(),
            scroll: ScrollHandle::new(),
            profile: None,
            settings: WordAlarmSettings::default(),
            sound,
            volume,
            sounds: sound_list(&device),
            keyword,
            volume_slider,
            rows: Vec::new(),
            opened: None,
            context_scroll: ScrollHandle::new(),
            context_target: None,
            confirm: None,
            message: None,
            chat_log_ok: crate::chat_log_status::is_ok(cx),
            source: settings_source::source(cx),
            focus,
            revision: model.read(cx).word_alarm_revision,
            _subscriptions: subscriptions,
        };
        view.load_settings(cx);
        view.reload(cx);
        view
    }

    fn alarms(cx: &App) -> Option<Rc<dyn WordAlarmSource>> {
        cx.try_global::<WordAlarmSourceHandle>()
            .map(|h| h.0.clone())
    }

    /// 지금 프로필의 공통 설정을 읽는다.
    pub fn load_settings(&mut self, cx: &mut Context<Self>) {
        let current = self.source.clone().map(|s| s.current(cx));
        match current {
            Some(Ok(Some(p))) => {
                self.settings = settings_from(&p.values);
                self.profile = Some(p.id);
                // 고르기 전의 안내는 지운다. 저장 실패 같은 다른 알림은 둔다.
                self.message.take_if(|m| *m == NO_PROFILE);
            }
            Some(Err(e)) => self.message = Some(e.into()),
            _ => {
                self.profile = None;
                self.message = Some(NO_PROFILE.into());
            }
        }
    }

    /// 이력을 다시 읽는다 (펼친 대화도).
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        let Some(source) = Self::alarms(cx) else {
            return;
        };
        self.rows = source.history(HISTORY_HOURS, crate::recording::now_ms());
        if let Some((id, _)) = &self.opened {
            let id = *id;
            self.opened = self
                .rows
                .iter()
                .any(|r| r.id == id)
                .then(|| (id, source.context(id)));
            // 기존처럼 다시 읽을 때도 감지한 줄로 옮긴다
            self.aim_context();
        }
        if !self.chat_log_ok {
            self.chat_log_ok = crate::chat_log_status::is_ok(cx);
        }
        cx.notify();
    }

    /// 프로필 공통 설정 한 값을 저장한다.
    fn save(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        let result = match (self.source.clone(), self.profile.clone()) {
            (Some(source), Some(id)) => source.save(&id, key, Some(value), cx),
            _ => Err(NO_PROFILE.into()),
        };
        self.message = result.err().map(Into::into);
        self.load_settings(cx);
        cx.notify();
    }

    pub fn toggle_enabled(&mut self, cx: &mut Context<Self>) {
        let next = !self.settings.enabled;
        self.save(ENABLED_KEY, Value::Bool(next), cx);
    }

    pub fn toggle_history(&mut self, cx: &mut Context<Self>) {
        let next = !self.settings.history;
        self.save(HISTORY_KEY, Value::Bool(next), cx);
    }

    pub fn add_keyword(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.keyword.read(cx).value().to_string();
        let mut list = self.settings.keywords.clone();
        if !word_alarm::add_keyword(&mut list, &text) {
            return;
        }
        self.save(KEYWORDS_KEY, Value::from(list), cx);
        if self.message.is_none() {
            self.keyword.update(cx, |s, cx| s.set_value("", window, cx));
        }
    }

    pub fn remove_keyword(&mut self, index: usize, cx: &mut Context<Self>) {
        let mut list = self.settings.keywords.clone();
        if index < list.len() {
            list.remove(index);
            self.save(KEYWORDS_KEY, Value::from(list), cx);
        }
    }

    fn set_device(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        if let Err(e) = DeviceSettings::set(cx, key, Some(value)) {
            self.message = Some(e.into());
        }
    }

    pub fn choose_sound(&mut self, file: &str, cx: &mut Context<Self>) {
        self.sound = file.to_string();
        self.set_device(SOUND_KEY, Value::from(file), cx);
        cx.notify();
    }

    pub fn set_volume(&mut self, volume: u8, cx: &mut Context<Self>) {
        self.volume = volume;
        self.set_device(VOLUME_KEY, Value::from(volume), cx);
        cx.notify();
    }

    /// 알림음 칸으로 옮겨 깜빡인다 (기존 `highlight-alarm-settings`).
    pub fn highlight(&mut self, cx: &mut Context<Self>) {
        // 본문 순서: 안내, (안내 문구), 켜기, 단어, 알림음
        let index = 3 + usize::from(self.message.is_some());
        self.scroll.scroll_to_item(index);
        self.flash.start();
        cx.notify();
    }

    /// 들어 보기 (기존 `playSound` 미리 듣기: 알람 이력에 남기지 않는다)
    pub fn test_sound(&mut self, cx: &mut Context<Self>) {
        if self.sound != word_alarm::NO_SOUND {
            crate::alert_sound::play_preview(&self.sound, self.volume, cx);
        }
        crate::alert_toast::show(
            tw_core::alert_toast::Request::preview(tw_core::alert_toast::PREVIEW_LABEL),
            cx,
        );
    }

    pub fn toggle_context(&mut self, id: i64, cx: &mut Context<Self>) {
        if self.opened.as_ref().is_some_and(|(o, _)| *o == id) {
            self.opened = None;
        } else if let Some(source) = Self::alarms(cx) {
            self.opened = Some((id, source.context(id)));
            self.aim_context();
        }
        cx.notify();
    }

    /// 펼친 대화 맥락을 감지한 줄(없으면 맨 아래)로 옮기도록 잡아 둔다.
    fn aim_context(&mut self) {
        self.context_target = self.opened.as_ref().map(|(id, lines)| {
            let row = self.rows.iter().find(|r| r.id == *id);
            tw_core::word_alarm::context_scroll(
                lines
                    .iter()
                    .map(|l| row.is_some_and(|r| l.sender == r.sender && l.message == r.message)),
            )
        });
    }

    /// 그려진 뒤 대화 맥락 칸을 옮긴다. 감지한 줄은 위에서 40px 아래에 둔다.
    pub fn scroll_context(&mut self, window: &mut Window) {
        let Some(target) = self.context_target.take() else {
            return;
        };
        let handle = self.context_scroll.clone();
        window.on_next_frame(move |window, _| {
            let max = handle.max_offset().y;
            let y = match target {
                tw_core::word_alarm::ContextScroll::Line(ix) => {
                    let (Some(item), list) = (handle.bounds_for_item(ix), handle.bounds()) else {
                        return;
                    };
                    let inside = item.top() - list.top() - handle.offset().y;
                    -(inside - px(40.)).clamp(px(0.), max)
                }
                tw_core::word_alarm::ContextScroll::Bottom => -max,
            };
            handle.set_offset(point(px(0.), y));
            window.refresh();
        });
    }

    pub fn ask(&mut self, confirm: Confirm, cx: &mut Context<Self>) {
        self.confirm = Some(confirm);
        cx.notify();
    }

    pub fn confirm_ok(&mut self, cx: &mut Context<Self>) {
        let Some(confirm) = self.confirm.take() else {
            return;
        };
        if let Some(source) = Self::alarms(cx) {
            match confirm {
                Confirm::One(id) => source.delete(id),
                Confirm::All => source.clear(),
            }
        }
        self.reload(cx);
    }

    pub fn confirm_cancel(&mut self, cx: &mut Context<Self>) {
        self.confirm = None;
        cx.notify();
    }
}

impl Render for WordAlarmView {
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

impl WordAlarmView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
