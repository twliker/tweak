//! 기능 창(경험치 HUD·버프 타이머) 안에서 설정을 고치는 줄.
//!
//! 기능 계약
//! - 저장할 곳(프로필·이 PC)과 기본값·범위는 환경 설정 표([`schema`])를 따른다. 어느 창에서 고쳐도 같은 값이다.
//! - 프로필 설정은 프로필을 고르기 전이면 바꿀 수 없고, 그 까닭을 창의 안내 줄에 알린다.
//! - HUD 위치는 게임 창 왼쪽·아래에서 떨어진 거리(기존 `*HudPos`)로 보이고 고친다.

use crate::widgets::KeyClick as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;

use super::settings::schema::{self, Scope};
use super::word_alarm::{SoundItem, sound_list, sound_select};
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureId;
use crate::settings_source::{self, ProfileSettings};
use crate::theme::{alpha, tw};
use crate::widgets::{NO_PROFILE, NumberBox, RangeBar, colored_switch, icon};

pub struct FeatureFields {
    profile: Result<Option<ProfileSettings>, String>,
    pub sounds: Vec<SoundItem>,
    pub message: Option<SharedString>,
}

impl FeatureFields {
    pub fn new(cx: &mut App) -> Self {
        let mut fields = Self {
            profile: Ok(None),
            sounds: Vec::new(),
            message: None,
        };
        fields.reload(cx);
        fields
    }

    pub fn reload(&mut self, cx: &mut App) {
        self.profile = match settings_source::page_source(cx) {
            Some(s) => s.current(cx),
            None => Ok(None),
        };
        self.sounds = sound_list(&DeviceSettings::values(cx));
    }

    /// 프로필을 고르기 전이라 스위치를 바꿀 수 없을 때의 안내와 고르는 단추
    pub fn profile_notice(&self, cx: &App) -> Option<Stateful<Div>> {
        (self.source_ready(cx) && matches!(self.profile, Ok(None))).then(|| {
            crate::widgets::profile_message(
                div()
                    .id("profile-notice")
                    .flex_none()
                    .px(px(16.))
                    .py(px(8.))
                    .bg(alpha(tw::AMBER_400, 0.1))
                    .text_size(px(12.))
                    .text_color(rgb(tw::AMBER_300)),
                NO_PROFILE,
                cx,
            )
        })
    }

    fn source_ready(&self, cx: &App) -> bool {
        settings_source::page_source(cx).is_some()
    }

    fn profile(&self) -> Option<&ProfileSettings> {
        self.profile.as_ref().ok()?.as_ref()
    }

    pub fn profile_id(&self) -> Option<&str> {
        self.profile().map(|p| p.id.as_str())
    }

    /// 환경 설정 표에 없는 프로필 값
    pub fn raw(&self, key: &str) -> Option<&Value> {
        self.profile()?.values.get(key)
    }

    /// 지금 값 (없거나 잘못되었으면 기본값)
    pub fn value(&self, key: &str, cx: &App) -> Value {
        let Some(field) = schema::field(key) else {
            return self.raw(key).cloned().unwrap_or(Value::Null);
        };
        match field.scope {
            Scope::Device => field.current(&DeviceSettings::values(cx)),
            Scope::Profile => self
                .profile()
                .map(|p| field.current(&p.values))
                .unwrap_or_else(|| field.current(&Default::default())),
        }
    }

    pub fn is_on(&self, key: &str, cx: &App) -> bool {
        self.value(key, cx).as_bool().unwrap_or(false)
    }

    pub fn number(&self, key: &str, cx: &App) -> f64 {
        self.value(key, cx).as_f64().unwrap_or(0.)
    }

    /// 지금 고칠 수 있는가 (이 PC 설정은 언제나)
    pub fn editable(&self, key: &str) -> bool {
        schema::field(key).is_some_and(|f| f.scope == Scope::Device) || self.profile().is_some()
    }

    /// 저장하고 다시 읽는다. 실패하면 안내 줄에 적고 `false`.
    pub fn set(&mut self, key: &str, value: Value, cx: &mut App) -> bool {
        let device = schema::field(key).is_some_and(|f| f.scope == Scope::Device);
        let result = if device {
            DeviceSettings::set(cx, key, Some(value))
        } else {
            match (settings_source::page_source(cx), self.profile_id()) {
                (Some(source), Some(id)) => source.save(id, key, Some(value), cx),
                _ => Err(NO_PROFILE.into()),
            }
        };
        self.message = result.err().map(Into::into);
        self.reload(cx);
        self.message.is_none()
    }
}

/// 설정 줄을 그리는 창
pub trait FieldHost: Sized + 'static {
    fn fields(&mut self) -> &mut FeatureFields;
}

fn set_from<V: FieldHost>(
    key: &'static str,
) -> impl Fn(&mut V, Value, &mut Context<V>) + Clone + 'static {
    move |v, value, cx| {
        v.fields().set(key, value, cx);
        cx.notify();
    }
}

/// 켜고 끄는 칸
pub fn toggle<V: FieldHost>(
    fields: &FeatureFields,
    key: &'static str,
    color: u32,
    cx: &Context<V>,
) -> impl IntoElement + use<V> {
    let (on, enabled) = (fields.is_on(key, cx), fields.editable(key));
    let set = set_from::<V>(key);
    colored_switch(
        SharedString::from(format!("toggle-{key}")),
        on,
        enabled,
        color,
    )
    .key_click()
    .on_click(cx.listener(move |v, _, _, cx| set(v, Value::Bool(!on), cx)))
    .test_support()
}

/// 소리 고르기와 들어 보기. 음량 막대는 [`volume`]. `label`은 미리보기 카드 이름표.
/// 소리 고르기 + 들어 보기 단추. 들어 보기는 올리면 `hover` 색으로 채우고 그림은 흰색
/// (기존 `bg-…-600/20 border-…-500/40 hover:bg-…-600 hover:text-white`).
pub fn sound<V: FieldHost>(
    fields: &FeatureFields,
    key: &'static str,
    volume_key: &'static str,
    (color, hover): (u32, u32),
    label: &'static str,
    cx: &Context<V>,
) -> Div {
    let group = SharedString::from(format!("preview-{key}"));
    let current = fields.value(key, cx).as_str().unwrap_or("").to_string();
    let (this, set) = (cx.weak_entity(), set_from::<V>(key));
    div()
        .flex()
        .gap(px(8.))
        .child(
            div().flex_1().min_w_0().child(
                sound_select(
                    SharedString::from(format!("sound-{key}")),
                    &fields.sounds,
                    &current,
                    color,
                    move |file, _, cx| {
                        let _ = this.update(cx, |v, cx| set(v, Value::from(file), cx));
                    },
                )
                .height(40.),
            ),
        )
        .child(
            div()
                .id(group.clone())
                .group(group.clone())
                .size(px(40.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .bg(alpha(color, 0.18))
                .border_1()
                .border_color(alpha(color, 0.4))
                .shadow(crate::theme::shadow(crate::theme::Shadow::Lg))
                .cursor(crate::window_look::HOVER_CURSOR)
                .hover(move |s| s.bg(rgb(hover)))
                .key_click()
                .on_click(cx.listener(move |v, _, _, cx| {
                    let file = v.fields().value(key, cx);
                    let volume = v.fields().number(volume_key, cx).clamp(0., 100.) as u8;
                    // 기존 `playPreview(소리, 음량, 이름표)`: 소리와 함께 미리보기 카드
                    if let Some(file) = file.as_str() {
                        crate::alert_toast::preview(file, volume, label, cx);
                    }
                }))
                .child(
                    icon("play", 16., color).group_hover(group, |s| s.text_color(rgb(tw::WHITE))),
                )
                .test_support(),
        )
}

pub fn volume<V: FieldHost>(
    fields: &FeatureFields,
    key: &'static str,
    width: f32,
    cx: &Context<V>,
) -> RangeBar {
    let (this, set) = (cx.weak_entity(), set_from::<V>(key));
    RangeBar::new(
        SharedString::from(format!("range-{key}")),
        fields.number(key, cx),
        (0., 100., 1.),
        move |v, _, cx| {
            let _ = this.update(cx, |view, cx| set(view, Value::from(v as i64), cx));
        },
    )
    .width(width)
    .text(|v| format!("{v:.0}%"))
}

/// HUD 위치 두 칸 (화면 왼쪽·아래에서 떨어진 거리)
pub fn position(feature: FeatureId, cx: &App) -> Div {
    let (left, bottom) = crate::settings_share::hud_position(feature, cx);
    let column = |label: &'static str, name: &str, value: i32, is_left: bool| {
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(4.))
            .text_size(px(12.))
            .text_color(rgb(tw::SLATE_400))
            .child(label)
            .child(
                NumberBox::new(
                    format!("{}-{name}", feature.0),
                    f64::from(value),
                    (-3000., 3000., 1.),
                    move |v, _, cx| {
                        let (l, b) = crate::settings_share::hud_position(feature, cx);
                        let next = if is_left {
                            (v as i32, b)
                        } else {
                            (l, v as i32)
                        };
                        crate::settings_share::set_hud_position(feature, next, cx);
                    },
                )
                .unit("px"),
            )
    };
    div()
        .flex()
        .gap(px(8.))
        .child(column("좌측 여백 (Left)", "left", left, true))
        .child(column("하단 여백 (Bottom)", "bottom", bottom, false))
}

/// 기존 "위치 즉시 적용": 칸은 적는 대로 저장되지만, 누르는 동작으로 지금 값을 한 번 더 HUD에 반영한다.
pub fn reapply_position(feature: FeatureId, cx: &mut App) {
    let now = crate::settings_share::hud_position(feature, cx);
    crate::settings_share::set_hud_position(feature, now, cx);
}

/// 저장하지 못한 까닭
pub fn message(text: Option<SharedString>) -> Option<impl IntoElement> {
    text.map(|text| {
        div()
            .id("field-message")
            .text_size(px(12.))
            .text_color(rgb(tw::RED_400))
            .child(text)
            .test_support()
    })
}

/// 이름과 설명이 왼쪽, 고치는 칸이 오른쪽인 줄
pub fn row(label: &'static str, help: &'static str, control: impl IntoElement) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(12.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(tw::SLATE_100))
                        .child(label),
                )
                .when(!help.is_empty(), |d| {
                    d.child(
                        div()
                            .mt(px(2.))
                            .text_size(px(12.))
                            .text_color(rgb(tw::SLATE_400))
                            .child(help),
                    )
                }),
        )
        .child(control)
}

/// 작은 제목 (`.section-label`)
pub fn section_label(name: &str, text: &'static str, color: u32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(5.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(icon(name, 12., color))
        .child(text)
}
