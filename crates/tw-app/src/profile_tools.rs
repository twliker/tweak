//! 프로필마다 두는 도구 값 (기존 `profile-tool-storage.ts`).
//!
//! 기능 계약
//! - 계산 프리셋·도핑 프리셋처럼 [`tw_store::profiles::keys::PROFILE_TOOL_KEYS`]에 든 키는 지금 플레이 프로필의 값을 읽고 쓴다.
//!   프로필을 고르기 전이거나 다른 키는 공통 도구 저장소([`crate::tool_store`])를 쓴다.
//! - 도구 창은 [`tools`]로 받은 [`ProfileTools`]만 쓴다. 앱은 기록 엔진의 프로필 저장소를, 화면 테스트는 가짜를 넣는다.
//!   넣지 않았으면 공통 도구 저장소만 쓴다.

use std::rc::Rc;

use gpui_kit::{App, Div, FontWeight, Global, ParentElement, Styled, div, px, rgb};
use tw_store::profiles::keys::is_profile_tool_key;

use crate::recording;
use crate::tool_store::{self, Changes};

pub trait ProfileTools {
    /// 도구 값을 따로 두는 지금 프로필 (없으면 공통 저장소만 쓴다).
    fn profile(&self, cx: &mut App) -> Option<String>;
    fn get(&self, key: &str, cx: &mut App) -> Option<String>;
    /// 여러 값을 바꾼다 (`None`이면 지운다).
    fn apply(&self, changes: &Changes, cx: &mut App) -> Result<(), String>;
}

pub struct ProfileToolsHandle(pub Rc<dyn ProfileTools>);
impl Global for ProfileToolsHandle {}

pub fn tools(cx: &App) -> Rc<dyn ProfileTools> {
    cx.try_global::<ProfileToolsHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(CommonTools))
}

/// 공통 도구 저장소만 쓴다.
pub struct CommonTools;

impl ProfileTools for CommonTools {
    fn profile(&self, _: &mut App) -> Option<String> {
        None
    }
    fn get(&self, key: &str, cx: &mut App) -> Option<String> {
        tool_store::store(cx).get(key)
    }
    fn apply(&self, changes: &Changes, cx: &mut App) -> Result<(), String> {
        tool_store::store(cx).apply(changes)
    }
}

const BUSY: &str = "기록 엔진이 다른 일을 하는 중입니다. 잠시 뒤 다시 시도해 주세요.";

/// 기록 엔진의 지금 프로필 값
pub struct EngineTools;

impl ProfileTools for EngineTools {
    fn profile(&self, cx: &mut App) -> Option<String> {
        recording::read_engine(cx, |e| e.active_profile()).flatten()
    }

    fn get(&self, key: &str, cx: &mut App) -> Option<String> {
        if is_profile_tool_key(key)
            && let Some(id) = self.profile(cx)
        {
            return recording::read_engine(cx, |e| {
                e.store
                    .tool_values(&id)
                    .ok()?
                    .into_iter()
                    .find(|(k, _)| k == key)
                    .map(|(_, v)| v)
            })
            .flatten();
        }
        tool_store::store(cx).get(key)
    }

    fn apply(&self, changes: &Changes, cx: &mut App) -> Result<(), String> {
        let profile = self.profile(cx);
        let (own, common): (Vec<_>, Vec<_>) = changes
            .iter()
            .cloned()
            .partition(|(k, _)| profile.is_some() && is_profile_tool_key(k));
        if let Some(id) = profile.filter(|_| !own.is_empty()) {
            recording::with_engine(cx, |e| {
                own.iter().try_for_each(|(k, v)| {
                    e.store
                        .save_tool_value(&id, k, v.as_deref())
                        .map_err(|e| format!("도구 값을 저장하지 못했습니다: {e}"))
                })
            })
            .unwrap_or_else(|| Err(BUSY.into()))?;
        }
        if common.is_empty() {
            Ok(())
        } else {
            tool_store::store(cx).apply(&common)
        }
    }
}

/// 기존 `.profile-tool-context`: 머리 바로 아래 "입력 프로필: 이름" 줄.
/// 기록 엔진이 있고 프로필을 고른 뒤에만 보인다 (이름이 비면 "기본 프로필").
pub fn context_line(cx: &App) -> Option<Div> {
    let model = cx
        .try_global::<recording::RecordingModelHandle>()?
        .0
        .clone();
    let model = model.read(cx);
    model.active.as_ref()?;
    let name = model
        .active_name()
        .map(str::trim)
        .filter(|n| !n.is_empty())
        .unwrap_or("기본 프로필");
    Some(
        div()
            .flex_none()
            .px(px(20.))
            .py(px(8.))
            .border_b_1()
            .border_color(crate::theme::alpha(crate::theme::tw::WHITE, 0.08))
            .text_size(px(14.))
            .font_weight(FontWeight::NORMAL)
            .text_color(rgb(crate::theme::tw::SLATE_300))
            .child(format!("입력 프로필: {name}")),
    )
}
