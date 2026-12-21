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
    /// 과거 로그를 복원하는 중인지
    fn restoring(&self, _: &mut App) -> bool {
        false
    }
}

pub struct SettingsSourceHandle(pub Rc<dyn SettingsSource>);
impl Global for SettingsSourceHandle {}

pub fn source(cx: &App) -> Option<Rc<dyn SettingsSource>> {
    cx.try_global::<SettingsSourceHandle>().map(|h| h.0.clone())
}

/// 과거 로그를 복원하는 동안 설정 화면에서 저장하면 (기존 `profile-restore-busy`)
pub const RESTORE_BUSY: &str =
    "과거 로그 복원 중입니다. 완료 후 다시 저장해 주세요. 입력은 유지됩니다.";

/// 프로필 설정 화면(환경 설정·사냥 경험치·경험치 HUD·버프 타이머·필드보스·커스텀 알림·고정 메모)이 쓰는 곳.
/// 과거 로그 복원 중에는 저장을 막는다 (기존 `validateSettingsProfileWrite`). 다른 창은 [`source`]를 쓴다.
pub fn page_source(cx: &App) -> Option<Rc<dyn SettingsSource>> {
    source(cx).map(|s| Rc::new(SettingsPage(s)) as Rc<dyn SettingsSource>)
}

struct SettingsPage(Rc<dyn SettingsSource>);

impl SettingsSource for SettingsPage {
    fn current(&self, cx: &mut App) -> Result<Option<ProfileSettings>, String> {
        self.0.current(cx)
    }
    fn save(
        &self,
        profile_id: &str,
        key: &str,
        value: Option<Value>,
        cx: &mut App,
    ) -> Result<(), String> {
        if self.0.restoring(cx) {
            return Err(RESTORE_BUSY.into());
        }
        self.0.save(profile_id, key, value, cx)
    }
    fn restoring(&self, cx: &mut App) -> bool {
        self.0.restoring(cx)
    }
}

const BUSY: &str = "기록 엔진이 다른 일을 하는 중입니다. 잠시 뒤 다시 시도해 주세요.";

pub struct EngineSettings;

impl SettingsSource for EngineSettings {
    fn restoring(&self, cx: &mut App) -> bool {
        recording::read_engine(cx, |e| e.rec.service.is_historical_restore_active())
            .unwrap_or(false)
    }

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
