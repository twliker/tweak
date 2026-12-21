//! 필드보스 알림 설정 창 (기존 `boss-settings.html`, 규칙은 [`tw_core::field_boss`], 울리기는 [`crate::recording`]).
//!
//! 기능 계약
//! - 공통: 필드보스 알림 켜기, 알림 시점(10·5·2·1분 전, 정각), 음량(기기 설정, 모든 프로필 공통, 놓을 때 저장).
//! - 보스 6종 카드: 출현 시각 칸(지난 시각을 누르면 오늘 모험 일지에 처치 기록, 직접 남긴 기록은 다시 눌러 취소),
//!   켜기, 소리 고르기·들어 보기, 혼란한 대지·파멸의 기원은 "입장 마감까지 HUD 표시" 켜기.
//! - 켜기·시점·보스 설정은 프로필 설정이라 프로필을 고른 뒤 바꿀 수 있다. 보스별 설정의 모르는 칸은 그대로 둔다.
//! - 처치 기록은 프로필 기능을 쓰면 고른 프로필(없으면 지금 프로필)에 남기고 그 프로필의 기록으로 칸을 칠한다.
//! - Esc는 열린 소리 목록을 닫고, 없으면 창을 닫는다.

mod view;

#[cfg(test)]
mod tests;

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit::*;
use serde_json::{Map, Value};
use tw_core::field_boss::{
    self, BOSSES_KEY, BossSetting, DEFAULT_VOLUME, ENABLED_KEY, ENTRY_KEY, FieldBossSettings,
    OFFSETS, OFFSETS_KEY, TimeTag, VOLUME_KEY,
};
use tw_core::local_time::{LocalOffset, to_local};
use tw_store::diary::{ActivityKind, ProfileFilter};

use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::features::word_alarm::{SoundItem, sound_list};
use crate::recording::RecordingModel;
use crate::settings_source::{self, SettingsSource};
use crate::widgets::NO_PROFILE;

pub const ID: FeatureId = FeatureId("boss-settings");
/// 처치 기록 소리 (기존 계산기 음량 기본값)
const RECORD_SOUND: &str = "max_affection.wav";

/// 프로필 설정의 필드보스 설정 (빠진 값은 기본값)
pub fn settings_from(values: &Map<String, Value>) -> FieldBossSettings {
    let mut s = FieldBossSettings::default();
    if let Some(on) = values.get(ENABLED_KEY).and_then(Value::as_bool) {
        s.enabled = on;
    }
    if let Some(a) = values.get(OFFSETS_KEY).and_then(Value::as_array) {
        s.offsets = a.iter().filter_map(Value::as_i64).collect();
    }
    if let Some(m) = values.get(BOSSES_KEY).and_then(Value::as_object) {
        for (name, v) in m {
            let d = BossSetting::default();
            s.bosses.insert(
                name.clone(),
                BossSetting {
                    enabled: v
                        .get("enabled")
                        .and_then(Value::as_bool)
                        .unwrap_or(d.enabled),
                    sound: v
                        .get("soundFile")
                        .and_then(Value::as_str)
                        .filter(|f| !f.is_empty())
                        .map(str::to_string)
                        .unwrap_or(d.sound),
                },
            );
        }
    }
    if let Some(a) = values.get(ENTRY_KEY).and_then(Value::as_array) {
        s.entry = a
            .iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect();
    }
    s
}

/// 기기 설정의 필드보스 음량 (0은 소리 없음)
pub fn volume_from(values: &Map<String, Value>) -> u8 {
    values
        .get(VOLUME_KEY)
        .and_then(Value::as_f64)
        .map(|v| v.clamp(0., 100.).round() as u8)
        .unwrap_or(DEFAULT_VOLUME)
}

pub struct BossSettingsFeature;

impl Feature for BossSettingsFeature {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "필드보스 알림 설정"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(240.), px(80.)),
                size: size(px(460.), px(780.)),
            })),
            titlebar: crate::window_frame::titlebar("필드보스 알림 설정"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| FieldBossView::new(window, cx))
        })?;
        Ok(handle)
    }
}

struct PcLocal;
impl LocalOffset for PcLocal {
    fn offset_minutes(&self, utc_ms: i64) -> i32 {
        crate::recording::local().offset_minutes(utc_ms)
    }
}

/// 오늘 남긴 처치 기록 (행 번호, 지울 수 있는지)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Killed {
    pub id: i64,
    pub removable: bool,
}

pub struct FieldBossView {
    pub profile: Option<String>,
    pub settings: FieldBossSettings,
    /// 저장된 보스별 설정 그대로 (모르는 칸 보존)
    raw_bosses: Map<String, Value>,
    pub sounds: Vec<SoundItem>,
    pub volume: u8,
    pub volume_slider: Entity<SliderState>,
    /// 오늘 처치 기록 (내용 → 기록)
    pub killed: HashMap<String, Killed>,
    pub target_choice: Option<String>,
    pub saving: bool,
    /// 설정 저장 안내
    pub message: Option<SharedString>,
    /// 처치 기록 안내
    pub record_message: Option<SharedString>,
    pub clock: Rc<dyn Fn() -> i64>,
    pub local: Rc<dyn LocalOffset>,
    source: Option<Rc<dyn SettingsSource>>,
    /// 설정의 "기능별 상세 설정"에서 가리킨 공통 설정 칸 깜빡임
    pub flash: crate::highlight::Flash,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl FieldBossView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let volume = volume_from(&DeviceSettings::values(cx));
        let volume_slider = cx.new(|_| {
            SliderState::new()
                .min(0.)
                .max(100.)
                .step(5.)
                .default_value(volume as f32)
        });
        let mut subscriptions = vec![
            // 끄는 동안은 숫자만 바꾸고, 놓을 때 기기 설정에 저장한다.
            cx.subscribe(&volume_slider, |this, _, e: &SliderEvent, cx| match e {
                SliderEvent::Change(SliderValue::Single(v)) => {
                    this.volume = v.round().clamp(0., 100.) as u8;
                    cx.notify();
                }
                SliderEvent::Release(SliderValue::Single(v)) => {
                    this.set_volume(v.round().clamp(0., 100.) as u8, cx)
                }
                _ => {}
            }),
            cx.observe(&RecordingModel::global(cx), |this, _, cx| {
                this.reload_kills(cx)
            }),
            crate::profile_applied::watch(window, cx, |this, _, _, cx| this.load(cx)),
        ];
        // 연 채로 프로필을 바꾸면 그 프로필의 설정을 보인다 (이전 프로필에 저장하지 않는다).
        subscriptions.extend(crate::profile_applied::watch_switch(
            cx,
            |v: &Self| v.profile.clone(),
            Self::load,
        ));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            profile: None,
            settings: FieldBossSettings::default(),
            raw_bosses: Map::new(),
            sounds: sound_list(&DeviceSettings::values(cx)),
            volume,
            volume_slider,
            killed: HashMap::new(),
            target_choice: None,
            saving: false,
            message: None,
            record_message: None,
            clock: Rc::new(crate::recording::now_ms),
            local: Rc::new(PcLocal),
            source: settings_source::page_source(cx),
            flash: Default::default(),
            focus,
            _subscriptions: subscriptions,
        };
        view.load(cx);
        view
    }

    /// 지금 프로필의 설정을 읽는다.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        let current = self.source.clone().map(|s| s.current(cx));
        match current {
            Some(Ok(Some(p))) => {
                self.settings = settings_from(&p.values);
                self.raw_bosses = p
                    .values
                    .get(BOSSES_KEY)
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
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
        self.reload_kills(cx);
        cx.notify();
    }

    fn save(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        let result = match (self.source.clone(), self.profile.clone()) {
            (Some(source), Some(id)) => source.save(&id, key, Some(value), cx),
            _ => Err(NO_PROFILE.into()),
        };
        self.message = result.err().map(Into::into);
        self.load(cx);
    }

    pub fn toggle_enabled(&mut self, cx: &mut Context<Self>) {
        let on = !self.settings.enabled;
        self.save(ENABLED_KEY, on.into(), cx);
    }

    pub fn toggle_offset(&mut self, offset: i64, cx: &mut Context<Self>) {
        let mut chosen: Vec<i64> = OFFSETS
            .iter()
            .copied()
            .filter(|o| self.settings.offsets.contains(o) != (*o == offset))
            .collect();
        chosen.dedup();
        self.save(OFFSETS_KEY, chosen.into(), cx);
    }

    /// 보스별 설정 한 칸을 바꿔 저장한다 (`{ ...settings[name], name, ... }`).
    fn update_boss(&mut self, name: &str, key: &str, value: Value, cx: &mut Context<Self>) {
        let mut all = self.raw_bosses.clone();
        let entry = all
            .entry(name.to_string())
            .or_insert_with(|| Value::Object(Map::new()));
        if !entry.is_object() {
            *entry = Value::Object(Map::new());
        }
        if let Some(o) = entry.as_object_mut() {
            o.insert("name".into(), name.into());
            o.insert(key.into(), value);
        }
        self.save(BOSSES_KEY, Value::Object(all), cx);
    }

    pub fn toggle_boss(&mut self, name: &str, cx: &mut Context<Self>) {
        let on = !self.settings.boss(name).enabled;
        self.update_boss(name, "enabled", on.into(), cx);
    }

    pub fn toggle_entry(&mut self, name: &str, cx: &mut Context<Self>) {
        let mut entry = self.settings.entry.clone();
        if entry.iter().any(|n| n == name) {
            entry.retain(|n| n != name);
        } else {
            entry.push(name.to_string());
        }
        self.save(ENTRY_KEY, entry.into(), cx);
    }

    pub fn choose_sound(&mut self, name: &str, file: &str, cx: &mut Context<Self>) {
        self.update_boss(name, "soundFile", file.into(), cx);
        cx.notify();
    }

    pub fn set_volume(&mut self, volume: u8, cx: &mut Context<Self>) {
        self.volume = volume.min(100);
        if let Err(e) = DeviceSettings::set(cx, VOLUME_KEY, Some(self.volume.into())) {
            self.message = Some(e.into());
        }
        cx.notify();
    }

    /// 들어 보기 (알람 이력에 남기지 않는다). 보스 이름으로 토스트를 띄운다.
    pub fn preview(&mut self, name: &str, cx: &mut Context<Self>) {
        let sound = self.settings.boss(name).sound;
        crate::alert_sound::play_preview(&sound, self.volume, cx);
        crate::alert_toast::show(tw_core::alert_toast::Request::preview(name), cx);
    }

    /// 공통 설정 칸을 깜빡인다 (기존 `highlight-alarm-settings`).
    pub fn highlight(&mut self, cx: &mut Context<Self>) {
        self.flash.start();
        cx.notify();
    }

    /// 일지 기록 대상 (프로필 기능을 쓰지 않으면 `None`)
    pub fn target(&self, cx: &App) -> Option<String> {
        crate::diary_target::target(self.target_choice.as_deref(), cx)
    }

    pub fn choose_target(&mut self, id: String, cx: &mut Context<Self>) {
        self.target_choice = Some(id);
        self.reload_kills(cx);
    }

    fn now(&self) -> tw_core::local_time::LocalDateTime {
        to_local(self.local.as_ref(), (self.clock)())
    }

    /// 오늘 처치 기록을 다시 읽는다.
    pub fn reload_kills(&mut self, cx: &mut Context<Self>) {
        self.killed.clear();
        let Some(source) = crate::diary_source::source(cx) else {
            cx.notify();
            return;
        };
        let filter = if source.profiles_enabled() {
            match self.target(cx) {
                Some(id) => ProfileFilter::Profile(id),
                None => {
                    cx.notify();
                    return;
                }
            }
        } else {
            ProfileFilter::All
        };
        match source.day(&self.now().date_key(), &filter) {
            Ok(data) => {
                for log in data.activity_logs.iter().filter(|l| l.kind == "boss") {
                    self.killed.insert(
                        log.content.clone(),
                        Killed {
                            id: log.id,
                            removable: log.source == "manual" && log.id > 0,
                        },
                    );
                }
            }
            Err(_) => {
                self.record_message =
                    Some("처치 기록을 불러오지 못했습니다. 프로필을 다시 선택해 주세요.".into())
            }
        }
        cx.notify();
    }

    /// 출현 시각 칸의 상태
    pub fn tag(&self, name: &str, time: &str) -> TimeTag {
        let killed = self
            .killed
            .get(&field_boss::kill_content(name, time))
            .map(|k| k.removable);
        TimeTag::of(time, &self.now(), killed)
    }

    /// 지난 시각을 누르면 처치 기록, 직접 남긴 기록은 취소 (`recordBossKillByTime`)
    pub fn record_kill(&mut self, name: &str, time: &str, cx: &mut Context<Self>) {
        if self.saving {
            return;
        }
        let tag = self.tag(name, time);
        if matches!(tag, TimeTag::Future | TimeTag::Killed { removable: false }) {
            return;
        }
        let content = field_boss::kill_content(name, time);
        let date = self.now().date_key();
        self.saving = true;
        let result = (|| -> Result<bool, String> {
            let source =
                crate::diary_source::source(cx).ok_or("일지 저장소가 준비되지 않았습니다.")?;
            if let Some(k) = self.killed.get(&content) {
                if !source.remove_activity(k.id)? {
                    return Err("기록을 변경하지 못했습니다. 다시 시도해 주세요.".into());
                }
                return Ok(false);
            }
            let profile = if source.profiles_enabled() {
                Some(self.target(cx).ok_or("기록할 프로필을 선택하세요.")?)
            } else {
                None
            };
            let id = source.add_activity(
                &date,
                &format!("{time}:00"),
                ActivityKind::Boss,
                &content,
                0,
                profile.as_deref(),
            )?;
            if id <= 0 {
                return Err("기록을 변경하지 못했습니다. 다시 시도해 주세요.".into());
            }
            Ok(true)
        })();
        self.saving = false;
        match result {
            Ok(added) => {
                self.record_message = None;
                if added {
                    crate::alert_sound::play_feedback(
                        RECORD_SOUND,
                        crate::alert_sound::feedback_volume(
                            tw_core::sound_settings::VOLUME_CALCULATORS_KEY,
                            cx,
                        ),
                        cx,
                    );
                }
                RecordingModel::global(cx).update(cx, |m, cx| {
                    m.diary_revision += 1;
                    cx.notify();
                });
            }
            Err(e) => self.record_message = Some(e.into()),
        }
        self.reload_kills(cx);
    }
}

impl Render for FieldBossView {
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

impl FieldBossView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
