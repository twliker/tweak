//! 사용자 지정 알림 창 (기존 `custom-alert.html`, 규칙은 [`tw_core::custom_alert`], 울리기는 [`crate::recording`]).
//!
//! 기능 계약
//! - 머리의 "알림 추가"로 편집 칸을 열고(열려 있으면 단추를 숨긴다), 카드의 연필로 그 알림을 고친다.
//!   편집 칸: 매일 특정 시각·매시 특정 분 탭, 목표 시각(`HH:MM`) 또는 분, 메시지(30자), 알림 시점(여럿), 소리·들어 보기·음량, 취소·저장(수정).
//! - 카드: 종류 표시·시각·반복 배지, 메시지·시점, 연필·켜기·삭제(확인), 소리 고르기·음량·들어 보기.
//! - 알림 목록은 프로필 설정 `customAlerts`라 프로필을 고른 뒤 바꿀 수 있다. 저장할 때 모르는 칸은 그대로 둔다.
//! - Esc는 열린 목록·확인 창·편집 칸을 차례로 닫고, 없으면 창을 닫는다.

mod view;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit::*;
use serde_json::{Map, Value};
use tw_core::custom_alert::{CustomAlert, Draft, Fields, Kind, SETTING_KEY};

use crate::device_settings::DeviceSettings;
use crate::exit_guard::DraftHolder;
use crate::feature::{Feature, FeatureId};
use crate::features::word_alarm::{SoundItem, sound_list};
use crate::profile_switch::{self, ProfileDraft};
use crate::settings_source::{self, SettingsSource};
use crate::widgets::NO_PROFILE;
use tw_core::exit_guard::DraftState;

pub const ID: FeatureId = FeatureId("custom-alert");

/// 저장된 알림 하나 읽기 (구버전의 빠진 값은 기본값으로)
pub fn parse_alert(v: &Value) -> Option<CustomAlert> {
    let o = v.as_object()?;
    let id = match o.get("id")? {
        Value::String(s) => s.clone(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    Some(CustomAlert {
        id,
        enabled: o.get("enabled").and_then(Value::as_bool).unwrap_or(false),
        kind: if o.get("type").and_then(Value::as_str) == Some("hourly") {
            Kind::Hourly
        } else {
            Kind::Daily
        },
        time: o.get("time").and_then(Value::as_str).map(str::to_string),
        minute: o.get("minute").and_then(Value::as_i64),
        offsets: o
            .get("offsets")
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(Value::as_i64).collect()),
        message: o
            .get("message")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string(),
        sound_file: o
            .get("soundFile")
            .and_then(Value::as_str)
            .map(str::to_string),
        volume: o
            .get("volume")
            .and_then(Value::as_f64)
            .map(|v| v.clamp(0., 100.).round() as u8),
    })
}

/// 프로필 설정의 알림 목록
pub fn alerts_from(values: &Map<String, Value>) -> Vec<CustomAlert> {
    values
        .get(SETTING_KEY)
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(parse_alert).collect())
        .unwrap_or_default()
}

/// 편집 값을 저장된 알림에 덮어쓴다 (`{ ...a, ...alertData }`). 종류에 맞지 않는 칸은 그대로 둔다(기존과 같다).
fn apply_fields(target: &mut Map<String, Value>, f: &Fields) {
    let kind = match f.kind {
        Kind::Daily => "daily",
        Kind::Hourly => "hourly",
    };
    target.insert("type".into(), kind.into());
    if let Some(t) = &f.time {
        target.insert("time".into(), t.clone().into());
    }
    if let Some(m) = f.minute {
        target.insert("minute".into(), m.into());
    }
    target.insert("offsets".into(), f.offsets.clone().into());
    target.insert("message".into(), f.message.clone().into());
    target.insert("soundFile".into(), f.sound.clone().into());
    target.insert("volume".into(), f.volume.into());
}

fn id_of(v: &Value) -> Option<String> {
    match v.get("id")? {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

pub struct CustomAlertFeature;

impl Feature for CustomAlertFeature {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "사용자 지정 알림"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(240.), px(80.)),
                size: size(px(580.), px(640.)),
            })),
            titlebar: crate::window_frame::titlebar("사용자 지정 알림"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| CustomAlertView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 소리를 고르는 대상
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SoundTarget {
    Form,
    Card(String),
}

pub struct CustomAlertView {
    pub profile: Option<String>,
    /// 저장된 그대로 (모르는 칸 보존)
    raw: Vec<Value>,
    pub alerts: Vec<CustomAlert>,
    pub sounds: Vec<SoundItem>,
    /// 편집 중이면 (고치는 알림 아이디, 값)
    pub form: Option<(Option<String>, Draft)>,
    pub time: Entity<gpui_kit::component::time_field::TimeFieldState>,
    pub minute: Entity<InputState>,
    pub message_input: Entity<InputState>,
    pub form_volume: Entity<SliderState>,
    pub confirm_remove: Option<String>,
    /// 카드마다의 음량 막대 (놓을 때 저장)
    pub card_volumes: HashMap<String, (Entity<SliderState>, Subscription)>,
    /// 저장 실패·확인 안내
    pub message: Option<SharedString>,
    source: Option<Rc<dyn SettingsSource>>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl CustomAlertView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::exit_guard::watch(ID, "사용자 지정 알림", cx);
        profile_switch::watch(ID, "사용자 지정 알림", window, cx);
        let time = crate::widgets::date_time::time_state(window, cx);
        // 기존 `#form-minute min=0 max=59`
        let minute = crate::widgets::number_keys::numeric(
            cx.new(|cx| InputState::new(window, cx).placeholder("0")),
            crate::widgets::number_keys::Range::between(0., 59.),
            cx,
        );
        let message_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("예: 일일퀘스트 시작!"));
        let form_volume = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(1.)
                .default_value(tw_core::custom_alert::DEFAULT_VOLUME as f32)
        });
        let mut subscriptions = vec![
            // 기존 `#form-message maxlength="30"`
            crate::widgets::limit::max_length(&message_input, 30, window, cx),
            cx.subscribe(&form_volume, |this, _, e: &SliderEvent, cx| {
                if let SliderEvent::Change(SliderValue::Single(v)) = e
                    && let Some((_, d)) = this.form.as_mut()
                {
                    d.volume = v.round().clamp(0., 100.) as u8;
                    cx.notify();
                }
            }),
            cx.subscribe_in(
                &message_input,
                window,
                |this, _, e: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = e {
                        this.save(window, cx);
                    }
                },
            ),
        ];
        // 다른 프로필을 쓰기 시작하면 그 프로필의 알림을 보인다. 선택을 기다리는 동안은 그대로 둔다.
        if let Some(h) = cx.try_global::<crate::recording::RecordingModelHandle>() {
            let model = h.0.clone();
            subscriptions.push(cx.observe(&model, |this, model, cx| {
                let active = model.read(cx).active.clone();
                if active.is_some() && active != this.profile {
                    this.form = None;
                    this.confirm_remove = None;
                    this.message = None;
                    this.load(cx);
                    cx.notify();
                }
            }));
        }
        subscriptions.push(crate::profile_applied::watch(
            window,
            cx,
            |this, _, _, cx| this.load(cx),
        ));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            profile: None,
            raw: Vec::new(),
            alerts: Vec::new(),
            sounds: sound_list(&DeviceSettings::values(cx)),
            form: None,
            time,
            minute,
            message_input,
            form_volume,
            confirm_remove: None,
            card_volumes: HashMap::new(),
            message: None,
            source: settings_source::page_source(cx),
            focus,
            _subscriptions: subscriptions,
        };
        view.load(cx);
        // 개발용 화면 확인: `TWEAK_DIALOG=add`면 추가 칸을 연 채로 시작한다.
        if cfg!(debug_assertions) && std::env::var("TWEAK_DIALOG").as_deref() == Ok("add") {
            view.open_add(window, cx);
        }
        view
    }

    /// 지금 프로필의 알림 목록을 읽는다.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let current = self.source.clone().map(|s| s.current(cx));
        match current {
            Some(Ok(Some(p))) => {
                self.raw = p
                    .values
                    .get(SETTING_KEY)
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                self.alerts = alerts_from(&p.values);
                self.profile = Some(p.id);
                // 고르기 전의 안내는 지운다. 저장 실패 같은 다른 알림은 둔다.
                self.message.take_if(|m| *m == NO_PROFILE);
                self.sync_card_volumes(cx);
            }
            Some(Err(e)) => self.message = Some(e.into()),
            _ => {
                self.profile = None;
                self.message = Some(NO_PROFILE.into());
            }
        }
        cx.notify();
    }

    /// 새 카드에 음량 막대를 만들고 지운 카드의 것은 버린다.
    fn sync_card_volumes(&mut self, cx: &mut Context<Self>) {
        self.card_volumes
            .retain(|id, _| self.alerts.iter().any(|a| &a.id == id));
        for alert in &self.alerts {
            if self.card_volumes.contains_key(&alert.id) {
                continue;
            }
            let volume = alert.volume() as f32;
            let slider = cx.new(|_| {
                SliderState::new()
                    .min(0.)
                    .max(100.)
                    .step(1.)
                    .default_value(volume)
            });
            let id = alert.id.clone();
            let sub = cx.subscribe(&slider, move |this, _, e: &SliderEvent, cx| match e {
                SliderEvent::Release(SliderValue::Single(v)) => {
                    this.set_card_volume(&id, v.round().clamp(0., 100.) as u8, cx)
                }
                _ => cx.notify(),
            });
            self.card_volumes.insert(alert.id.clone(), (slider, sub));
        }
    }

    /// 카드 음량 막대의 지금 값
    pub fn card_volume(&self, id: &str, cx: &App) -> Option<u8> {
        let (s, _) = self.card_volumes.get(id)?;
        match s.read(cx).value() {
            SliderValue::Single(v) => Some(v.round().clamp(0., 100.) as u8),
            _ => None,
        }
    }

    /// 목록 전체를 저장한다. 성공하면 `true`.
    fn write(&mut self, raw: Vec<Value>, cx: &mut Context<Self>) -> bool {
        let result = match (self.source.clone(), self.profile.clone()) {
            (Some(source), Some(id)) => source.save(&id, SETTING_KEY, Some(Value::Array(raw)), cx),
            _ => Err(NO_PROFILE.into()),
        };
        let ok = result.is_ok();
        self.message = result.err().map(Into::into);
        self.load(cx);
        ok
    }

    /// 한 알림의 값을 바꿔 저장한다.
    fn update_alert(
        &mut self,
        id: &str,
        f: impl FnOnce(&mut Map<String, Value>),
        cx: &mut Context<Self>,
    ) {
        let mut raw = self.raw.clone();
        if let Some(o) = raw
            .iter_mut()
            .find(|v| id_of(v).as_deref() == Some(id))
            .and_then(Value::as_object_mut)
        {
            f(o);
            self.write(raw, cx);
        }
    }

    fn fill_inputs(&mut self, draft: &Draft, window: &mut Window, cx: &mut Context<Self>) {
        let (time, minute, message) = (
            draft.time.clone(),
            draft.minute.clone(),
            draft.message.clone(),
        );
        crate::widgets::date_time::set_time_text(&self.time, &time, window, cx);
        self.minute
            .update(cx, |s, cx| s.set_value(minute, window, cx));
        self.message_input
            .update(cx, |s, cx| s.set_value(message, window, cx));
        let volume = draft.volume as f32;
        self.form_volume
            .update(cx, |s, cx| s.set_value(volume, window, cx));
    }

    pub fn open_add(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let draft = Draft::default();
        self.fill_inputs(&draft, window, cx);
        self.form = Some((None, draft));
        self.message = None;
        cx.notify();
    }

    pub fn open_edit(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(alert) = self.alerts.iter().find(|a| a.id == id) else {
            return;
        };
        let draft = Draft::from_alert(alert);
        self.fill_inputs(&draft, window, cx);
        self.form = Some((Some(id.to_string()), draft));
        self.message = None;
        cx.notify();
    }

    pub fn cancel_form(&mut self, cx: &mut Context<Self>) {
        self.form = None;
        self.message = None;
        cx.notify();
    }

    pub fn set_kind(&mut self, kind: Kind, cx: &mut Context<Self>) {
        if let Some((_, d)) = self.form.as_mut() {
            d.kind = kind;
            cx.notify();
        }
    }

    pub fn toggle_offset(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some((_, d)) = self.form.as_mut()
            && index < d.offsets.len()
        {
            d.offsets[index] = !d.offsets[index];
            cx.notify();
        }
    }

    /// 편집 칸 저장 (`saveNewAlert`)
    pub fn save(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let Some((edit, mut draft)) = self.form.clone() else {
            return;
        };
        draft.time = crate::widgets::date_time::time_text(&self.time, cx);
        draft.minute = self.minute.read(cx).value().to_string();
        draft.message = self.message_input.read(cx).value().to_string();
        let fields = match draft.validate() {
            Ok(f) => f,
            Err(e) => {
                self.message = Some(e.into());
                cx.notify();
                return;
            }
        };
        let mut raw = self.raw.clone();
        let existing = edit
            .as_deref()
            .and_then(|id| raw.iter_mut().find(|v| id_of(v).as_deref() == Some(id)))
            .and_then(Value::as_object_mut);
        match existing {
            Some(o) => apply_fields(o, &fields),
            None => {
                let mut o = Map::new();
                o.insert("id".into(), crate::recording::now_ms().to_string().into());
                o.insert("enabled".into(), true.into());
                apply_fields(&mut o, &fields);
                raw.push(Value::Object(o));
            }
        }
        if self.write(raw, cx) {
            self.form = None;
        }
        cx.notify();
    }

    pub fn toggle_enabled(&mut self, id: &str, cx: &mut Context<Self>) {
        let on = self.alerts.iter().any(|a| a.id == id && a.enabled);
        self.update_alert(
            id,
            |o| {
                o.insert("enabled".into(), (!on).into());
            },
            cx,
        );
    }

    pub fn ask_remove(&mut self, id: &str, cx: &mut Context<Self>) {
        self.confirm_remove = Some(id.to_string());
        cx.notify();
    }

    pub fn confirm_remove(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.confirm_remove.take() else {
            return;
        };
        let raw: Vec<Value> = self
            .raw
            .iter()
            .filter(|v| id_of(v).as_deref() != Some(id.as_str()))
            .cloned()
            .collect();
        self.write(raw, cx);
    }

    pub fn cancel_remove(&mut self, cx: &mut Context<Self>) {
        self.confirm_remove = None;
        cx.notify();
    }

    pub fn choose_sound(&mut self, target: &SoundTarget, file: &str, cx: &mut Context<Self>) {
        match target {
            SoundTarget::Form => {
                if let Some((_, d)) = self.form.as_mut() {
                    d.sound = file.to_string();
                }
            }
            SoundTarget::Card(id) => {
                let file = file.to_string();
                self.update_alert(
                    id,
                    |o| {
                        o.insert("soundFile".into(), file.into());
                    },
                    cx,
                );
            }
        }
        cx.notify();
    }

    pub fn set_card_volume(&mut self, id: &str, volume: u8, cx: &mut Context<Self>) {
        self.update_alert(
            id,
            |o| {
                o.insert("volume".into(), volume.min(100).into());
            },
            cx,
        );
    }

    /// 들어 보기 (알람 이력에 남기지 않는다). 알림 문구(비면 "미리보기")로 토스트를 띄운다.
    pub fn preview(&mut self, sound: &str, volume: u8, label: &str, cx: &mut Context<Self>) {
        crate::alert_toast::preview(sound, volume, label, cx);
    }
}

impl DraftHolder for CustomAlertView {
    fn draft_state(&self, _: &App) -> DraftState {
        if self.form.is_some() {
            DraftState::Dirty
        } else {
            DraftState::Clean
        }
    }
}

impl ProfileDraft for CustomAlertView {
    fn draft_profile(&self) -> Option<String> {
        self.profile.clone()
    }
    fn save_draft(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.save(window, cx);
    }
    fn discard_draft(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.cancel_form(cx);
    }
}

impl Render for CustomAlertView {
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

impl CustomAlertView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
