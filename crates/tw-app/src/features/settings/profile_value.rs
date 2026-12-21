//! 프로필 저장소에 두는 설정 한 값을 편집하는 칸의 공통 부분 (득템 키워드·외치기 키워드).

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::{App, Div, ParentElement as _, Styled as _, div, px};
use serde_json::Value;

use crate::settings_source::{self, ProfileSettings};

pub struct ProfileValue {
    key: &'static str,
    profile: Result<Option<ProfileSettings>, String>,
}

impl ProfileValue {
    pub fn new(key: &'static str) -> Self {
        Self {
            key,
            profile: Ok(None),
        }
    }

    fn profile_id(&self) -> Option<&str> {
        self.profile.as_ref().ok()?.as_ref().map(|p| p.id.as_str())
    }

    /// 다시 읽는다. 다른 프로필로 바뀌었으면 `true`.
    pub fn reload(&mut self, cx: &mut App) -> bool {
        let before = self.profile_id().map(str::to_string);
        self.profile = match settings_source::page_source(cx) {
            Some(s) => s.current(cx),
            None => Ok(None),
        };
        before.as_deref() != self.profile_id()
    }

    pub fn get(&self) -> Option<&Value> {
        self.profile.as_ref().ok()?.as_ref()?.values.get(self.key)
    }

    /// 편집할 수 없으면 그 까닭.
    pub fn unavailable(&self) -> Option<String> {
        match &self.profile {
            Ok(Some(_)) => None,
            Ok(None) => Some(crate::widgets::NO_PROFILE.into()),
            Err(e) => Some(format!("프로필 설정을 읽지 못했습니다: {e}")),
        }
    }

    /// [`Self::unavailable`]의 까닭을 보이고, 프로필만 고르면 되는 때는 고르는 단추를 둔다.
    pub fn notice(&self, reason: String) -> Div {
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(12.))
            .child(crate::widgets::note(reason))
            .when(matches!(self.profile, Ok(None)), |d| {
                d.child(crate::widgets::choose_profile_button())
            })
    }

    pub fn save(&mut self, value: Value, cx: &mut App) -> Result<(), String> {
        let (Some(source), Some(id)) = (settings_source::page_source(cx), self.profile_id()) else {
            return Err(crate::widgets::NO_PROFILE.into());
        };
        let id = id.to_string();
        source.save(&id, self.key, Some(value), cx)?;
        self.reload(cx);
        Ok(())
    }
}
