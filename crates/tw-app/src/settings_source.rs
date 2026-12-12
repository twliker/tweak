//! 설정 창이 프로필 설정을 읽고 쓰는 곳. 실제 앱은 기록 엔진의 프로필 저장소, 화면 테스트는 가짜를 쓴다.

use std::rc::Rc;

use gpui_kit::{App, Global};
use serde_json::{Map, Value};

use crate::recording;

/// 지금 프로필과 그 설정 값 (기본값을 채운 값).
#[derive(Clone, Debug, PartialEq)]
pub struct ProfileSettings {
    pub id: String,
    pub name: String,
    pub values: Map<String, Value>,
}

pub trait SettingsSource {
    /// 지금 프로필. 프로필을 고르기 전이면 `Ok(None)`.
    fn current(&self, cx: &mut App) -> Result<Option<ProfileSettings>, String>;
    /// 프로필 설정 한 값을 저장하고 바로 쓴다 (`None`이면 기본값으로).
    fn save(
        &self,
        profile_id: &str,
        key: &str,
        value: Option<Value>,
        cx: &mut App,
    ) -> Result<(), String>;
}

pub struct SettingsSourceHandle(pub Rc<dyn SettingsSource>);
impl Global for SettingsSourceHandle {}

pub fn source(cx: &App) -> Option<Rc<dyn SettingsSource>> {
    cx.try_global::<SettingsSourceHandle>().map(|h| h.0.clone())
}

const BUSY: &str = "기록 엔진이 다른 일을 하는 중입니다. 잠시 뒤 다시 시도해 주세요.";

pub struct EngineSettings;

impl SettingsSource for EngineSettings {
    fn current(&self, cx: &mut App) -> Result<Option<ProfileSettings>, String> {
        // 읽기만 하므로 알림을 보내지 않는다. 알림을 받고 다시 읽는 창이 있어 끝없이 돌 수 있다.
        recording::read_engine(cx, |e| {
            let Some(id) = e.active_profile() else {
                return Ok(None);
            };
            let name = e
                .store
                .list(false)
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|p| p.id == id)
                .map(|p| p.name)
                .unwrap_or_default();
            let values = e.store.projection(&id).map_err(|e| e.to_string())?.values;
            Ok(Some(ProfileSettings { id, name, values }))
        })
        .unwrap_or_else(|| Err(BUSY.into()))
    }

    fn save(
        &self,
        profile_id: &str,
        key: &str,
        value: Option<Value>,
        cx: &mut App,
    ) -> Result<(), String> {
        recording::with_engine(cx, |e| {
            e.store
                .save_setting(profile_id, key, value.as_ref())
                .map_err(|e| e.to_string())?;
            let active = e.active_profile();
            if active.as_deref() == Some(profile_id) {
                e.apply_profile_settings(active);
            }
            Ok(())
        })
        .unwrap_or_else(|| Err(BUSY.into()))
    }
}
