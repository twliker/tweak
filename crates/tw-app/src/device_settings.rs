//! 이 PC의 기기 설정 (규칙은 [`tw_store::device_config`]).
//!
//! 런처·채팅 창·알림 소리처럼 기기 설정을 읽는 곳은 [`DeviceSettings::values`]로 시작값을 읽고,
//! 설정 창에서 바뀌면 `cx.observe_global::<DeviceSettings>`로 다시 읽는다.

use std::path::Path;

use gpui_kit::{App, BorrowAppContext as _, Global};
use serde_json::{Map, Value};
use tw_store::device_config::{ConfigSource, DeviceConfig};

pub struct DeviceSettings {
    config: DeviceConfig,
}
impl Global for DeviceSettings {}

impl DeviceSettings {
    /// 앱 시작 때 (기기 설정을 읽는 기능보다 먼저).
    pub fn init(data_dir: &Path, cx: &mut App) {
        cx.set_global(Self {
            config: DeviceConfig::open(data_dir),
        });
    }

    /// 지금 값 전체. 아직 열지 않았으면(화면 테스트) 빈 값.
    pub fn values(cx: &App) -> Map<String, Value> {
        cx.try_global::<Self>()
            .map(|s| s.config.values().clone())
            .unwrap_or_default()
    }

    pub fn source(cx: &App) -> Option<ConfigSource> {
        cx.try_global::<Self>().map(|s| s.config.source.clone())
    }

    /// 값 하나 (없으면 `None`)
    pub fn get(cx: &App, key: &str) -> Option<Value> {
        cx.try_global::<Self>()
            .and_then(|s| s.config.values().get(key).cloned())
    }

    /// 값 하나를 바꿔 저장하고 읽는 곳에 알린다 (`None`이면 기본값으로).
    pub fn set(cx: &mut App, key: &str, value: Option<Value>) -> Result<(), String> {
        if !cx.has_global::<Self>() {
            return Err("기기 설정을 열지 못했습니다.".into());
        }
        cx.update_global::<Self, _>(|s, _| s.config.set(key, value))
    }

    /// 값 여러 개를 한 번에 저장하고 한 번만 알린다 (창의 너비와 높이처럼 함께 바뀌는 값).
    pub fn set_all(cx: &mut App, changes: Vec<(&str, Value)>) -> Result<(), String> {
        if !cx.has_global::<Self>() {
            return Err("기기 설정을 열지 못했습니다.".into());
        }
        cx.update_global::<Self, _>(|s, _| s.config.set_all(changes))
    }
}
