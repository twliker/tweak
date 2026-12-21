//! Discord 알림 창 (기존 `discord-alarm.html`, 규칙은 [`tw_core::discord`], 보내기는 [`crate::discord`], 감지는 [`crate::recording`]).
//!
//! 기능 계약
//! - 안내 띠, 켜기(이 PC 설정 `discordAlertEnabled`), 웹훅 주소(이 PC 설정 `discordWebhookUrl`, Enter·칸을 떠날 때 저장)와 테스트 보내기.
//! - 감지 조건: 대상(일반·클럽·외치기, 처음엔 모두 켬)·보낸 사람(선택)·단어를 넣고 Enter·추가. 같은 단어·대상 없음은 안내 문구로 막는다.
//!   더하면 바로 저장하고 입력 칸(단어·보낸 사람)을 비운다. 조건 카드의 휴지통으로 뺀다.
//! - 조건은 프로필 공통 설정(`discordRules`, 옛 `discordKeywords`도 함께)이라 프로필을 고른 뒤에 바꿀 수 있다.
//! - 테스트 보내기 결과는 창 안 문구로 알린다(기존 `alert`). Esc·닫기로 닫는다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde_json::Value;
use tw_core::discord::{self, ENABLED_KEY, LEGACY_KEYWORDS_KEY, RULES_KEY, Rule, URL_KEY};

use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::settings_source::{self, SettingsSource};
use crate::widgets::NO_PROFILE;

pub const ID: FeatureId = FeatureId("discord-alarm");

pub struct DiscordAlarm;

impl Feature for DiscordAlarm {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "디스코드 알림"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(280.), px(80.)),
                size: size(px(450.), px(950.)),
            })),
            titlebar: crate::window_frame::titlebar("디스코드 알림 설정"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| DiscordAlarmView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct DiscordAlarmView {
    /// 설정을 저장할 프로필 (고르기 전이면 `None`)
    pub profile: Option<String>,
    pub rules: Vec<Rule>,
    pub enabled: bool,
    pub url: Entity<InputState>,
    pub sender: Entity<InputState>,
    pub keyword: Entity<InputState>,
    /// 새 조건의 대상 (일반, 클럽, 외치기)
    pub targets: [bool; 3],
    pub testing: bool,
    /// 안내 문구 (문구, 오류인가)
    pub message: Option<(SharedString, bool)>,
    source: Option<Rc<dyn SettingsSource>>,
    pub focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl DiscordAlarmView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`: 열린 목록·창 안 물음을 먼저 닫고, 없으면 창을 닫는다
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let device = DeviceSettings::values(cx);
        let saved_url = device
            .get(URL_KEY)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let url = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(discord::URL_PLACEHOLDER)
                .default_value(saved_url)
        });
        let sender = cx.new(|cx| {
            InputState::new(window, cx).placeholder("비워두면 모든 닉네임의 채팅을 감지")
        });
        let keyword =
            cx.new(|cx| InputState::new(window, cx).placeholder("예: 단어 입력 후 엔터..."));
        let mut subscriptions = vec![
            cx.subscribe_in(&url, window, |this, _, e: &InputEvent, _, cx| {
                if matches!(e, InputEvent::Blur | InputEvent::PressEnter { .. }) {
                    this.save_url(cx);
                }
            }),
            cx.subscribe_in(&keyword, window, |this, _, e: &InputEvent, window, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.add_rule(window, cx);
                }
            }),
            crate::profile_applied::watch(window, cx, |this, _, _, cx| {
                this.load(cx);
                cx.notify();
            }),
        ];
        subscriptions.extend(crate::profile_applied::watch_switch(
            cx,
            |v: &Self| v.profile.clone(),
            Self::load,
        ));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            profile: None,
            rules: Vec::new(),
            enabled: device.get(ENABLED_KEY).and_then(Value::as_bool) == Some(true),
            url,
            sender,
            keyword,
            targets: [true; 3],
            testing: false,
            message: None,
            source: settings_source::source(cx),
            focus,
            _subscriptions: subscriptions,
        };
        view.load(cx);
        view
    }

    /// 지금 프로필의 조건을 읽는다.
    pub fn load(&mut self, cx: &mut Context<Self>) {
        match self.source.clone().map(|s| s.current(cx)) {
            Some(Ok(Some(p))) => {
                self.rules = discord::rules_from(&p.values);
                self.profile = Some(p.id);
                // 고르기 전의 안내는 지운다. 저장 실패 같은 다른 알림은 둔다.
                self.message.take_if(|m| m.0 == NO_PROFILE);
            }
            Some(Err(e)) => self.message = Some((e.into(), true)),
            _ => {
                self.profile = None;
                self.message = Some((NO_PROFILE.into(), true));
            }
        }
    }

    fn save_rules(&mut self, rules: &[Rule], cx: &mut Context<Self>) -> bool {
        let (value, keywords) = discord::rules_value(rules);
        let result = match (self.source.clone(), self.profile.clone()) {
            (Some(source), Some(id)) => source
                .save(&id, RULES_KEY, Some(value), cx)
                .and_then(|_| source.save(&id, LEGACY_KEYWORDS_KEY, Some(keywords), cx)),
            _ => Err(NO_PROFILE.into()),
        };
        let ok = result.is_ok();
        self.message = result.err().map(|e| (e.into(), true));
        self.load(cx);
        cx.notify();
        ok
    }

    fn set_device(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        if let Err(e) = DeviceSettings::set(cx, key, Some(value)) {
            self.message = Some((e.into(), true));
        }
    }

    pub fn toggle_enabled(&mut self, cx: &mut Context<Self>) {
        self.enabled = !self.enabled;
        self.set_device(ENABLED_KEY, Value::Bool(self.enabled), cx);
        cx.notify();
    }

    fn url_text(&self, cx: &App) -> String {
        self.url.read(cx).value().trim().to_string()
    }

    /// 웹훅 주소를 저장한다 (바뀌었을 때만).
    pub fn save_url(&mut self, cx: &mut Context<Self>) {
        let url = self.url_text(cx);
        let saved = DeviceSettings::values(cx)
            .get(URL_KEY)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if url != saved {
            self.set_device(URL_KEY, Value::from(url), cx);
            cx.notify();
        }
    }

    pub fn toggle_target(&mut self, index: usize, cx: &mut Context<Self>) {
        if let Some(t) = self.targets.get_mut(index) {
            *t = !*t;
            cx.notify();
        }
    }

    pub fn add_rule(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rule = Rule {
            keyword: self.keyword.read(cx).value().to_string(),
            normal: self.targets[0],
            club: self.targets[1],
            shout: self.targets[2],
            sender: self.sender.read(cx).value().to_string(),
        };
        let mut rules = self.rules.clone();
        match discord::add_rule(&mut rules, rule) {
            Ok(false) => {}
            Ok(true) => {
                if self.save_rules(&rules, cx) {
                    self.keyword.update(cx, |s, cx| s.set_value("", window, cx));
                    self.sender.update(cx, |s, cx| s.set_value("", window, cx));
                    // 감지 대상도 처음처럼 모두 켠다 (기존 입력란 초기화).
                    self.targets = [true; 3];
                    cx.notify();
                }
            }
            Err(e) => {
                self.message = Some((e.into(), true));
                cx.notify();
            }
        }
    }

    pub fn remove_rule(&mut self, index: usize, cx: &mut Context<Self>) {
        let mut rules = self.rules.clone();
        if index < rules.len() {
            rules.remove(index);
            self.save_rules(&rules, cx);
        }
    }

    /// 테스트 보내기 (기존 `testWebhook`)
    pub fn test(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let url = self.url_text(cx);
        if url.is_empty() {
            self.message = Some((discord::NO_URL.into(), true));
            cx.notify();
            return;
        }
        self.save_url(cx);
        self.testing = true;
        self.message = None;
        cx.notify();
        let job = crate::discord::send_test(&url, cx);
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.testing = false;
                this.message = Some(match result {
                    Ok(()) => (discord::TEST_SENT.into(), false),
                    Err(_) => (discord::TEST_FAILED.into(), true),
                });
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for DiscordAlarmView {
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

impl DiscordAlarmView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
