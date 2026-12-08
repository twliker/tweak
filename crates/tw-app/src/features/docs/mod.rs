//! 문서 화면: 사용 가이드와 업데이트 안내 (기존 `welcome-guide.html`·`update-notice.html`, 규칙은 [`tw_core::docs`]).
//!
//! 기능 계약
//! - 사용 가이드(870×720): 왼쪽 쪽 목록, 오른쪽 Markdown 본문(`assets/docs/guide.md`를 `# 제목`마다 나눈 쪽),
//!   아래 이전·쪽 번호·다음(마지막 쪽은 "시작하기", 누르면 닫힘). 단축키 쪽은 지금 설정된 단축키 표를 보인다.
//!   본문의 `tweak://open/<기능 id>` 링크는 그 기능 창을 열고, http(s) 링크는 브라우저로 연다.
//!   창을 닫으면(어떻게 닫든) 가이드를 봤다고 기기 설정 `tweakGuideSeen`에 남긴다.
//! - 업데이트 안내(640×680): `assets/docs/notice.md`의 머리말(버전·제목·날짜·요약)과 본문. 확인하고 닫기·닫기·Esc 모두
//!   읽음으로 남긴다(기기 설정 `tweakNoticeVersion`). 공지를 읽지 못하면 이유를 보이고 읽음으로 남기지 않는다.
//! - 앱을 켤 때: 가이드를 본 적이 없으면 가이드, 봤으면 확인하지 않은 공지를 연다. 데이터 가져오기 마법사가 열리면 열지 않는다.
//! - 메뉴 "welcome-guide-btn"이 가이드를 열고 닫는다. 환경 설정 → 앱 정보에서 둘 다 다시 연다.
//! - 본 적 있는지 기록은 [`DocState`], 문서 글은 [`DocTextsHandle`]로 바꿀 수 있다(테스트).

mod guide;
mod notice;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::*;
use serde_json::Value;
use tw_core::docs::{
    GUIDE_SEEN_KEY, Link, NOTICE_VERSION_KEY, StartupDoc, classify_link, parse_notice, startup_doc,
};

use crate::commands::{self, Command};
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId, FeatureRegistry};
use crate::links::open_link;
use crate::window_registry::WindowRegistry;

pub const GUIDE_ID: FeatureId = FeatureId("welcome-guide");
pub const NOTICE_ID: FeatureId = FeatureId("update-notice");
pub const GUIDE_TITLE: &str = "TWeak 사용 가이드";
pub const NOTICE_TITLE: &str = "업데이트 안내";

pub const GUIDE_MD: &str = include_str!("../../../../../assets/docs/guide.md");
pub const NOTICE_MD: &str = include_str!("../../../../../assets/docs/notice.md");

pub struct Guide;

impl Feature for Guide {
    fn id(&self) -> FeatureId {
        GUIDE_ID
    }
    fn title(&self) -> &'static str {
        GUIDE_TITLE
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        guide::open(cx)
    }
}

pub struct UpdateNotice;

impl Feature for UpdateNotice {
    fn id(&self) -> FeatureId {
        NOTICE_ID
    }
    fn title(&self) -> &'static str {
        NOTICE_TITLE
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        notice::open(cx)
    }
}

/// 가이드·공지를 본 적 있는지 기록
pub trait DocState {
    fn guide_seen(&self, cx: &App) -> bool;
    fn mark_guide_seen(&self, cx: &mut App) -> Result<(), String>;
    fn notice_version(&self, cx: &App) -> Option<String>;
    fn mark_notice(&self, version: &str, cx: &mut App) -> Result<(), String>;
}

pub struct DocStateHandle(pub Rc<dyn DocState>);

impl Global for DocStateHandle {}

/// 기기 설정(`device-config.json`)에 남긴다.
pub struct DeviceDocState;

impl DocState for DeviceDocState {
    fn guide_seen(&self, cx: &App) -> bool {
        DeviceSettings::values(cx)
            .get(GUIDE_SEEN_KEY)
            .and_then(Value::as_bool)
            .unwrap_or(false)
    }
    fn mark_guide_seen(&self, cx: &mut App) -> Result<(), String> {
        if self.guide_seen(cx) {
            return Ok(());
        }
        DeviceSettings::set(cx, GUIDE_SEEN_KEY, Some(Value::Bool(true)))
    }
    fn notice_version(&self, cx: &App) -> Option<String> {
        DeviceSettings::values(cx)
            .get(NOTICE_VERSION_KEY)
            .and_then(Value::as_str)
            .map(str::to_string)
    }
    fn mark_notice(&self, version: &str, cx: &mut App) -> Result<(), String> {
        if self.notice_version(cx).as_deref() == Some(version) {
            return Ok(());
        }
        DeviceSettings::set(cx, NOTICE_VERSION_KEY, Some(Value::String(version.into())))
    }
}

fn state(cx: &App) -> Rc<dyn DocState> {
    cx.try_global::<DocStateHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(DeviceDocState))
}

/// 문서 글 (없으면 앱에 넣은 문서)
pub struct DocTextsHandle {
    pub guide: Rc<str>,
    pub notice: Rc<str>,
}

impl Global for DocTextsHandle {}

fn guide_text(cx: &App) -> Rc<str> {
    cx.try_global::<DocTextsHandle>()
        .map(|h| h.guide.clone())
        .unwrap_or_else(|| GUIDE_MD.into())
}

fn notice_text(cx: &App) -> Rc<str> {
    cx.try_global::<DocTextsHandle>()
        .map(|h| h.notice.clone())
        .unwrap_or_else(|| NOTICE_MD.into())
}

/// 문서 링크를 따라간다: 앱 기능 창을 열거나 브라우저로 연다.
pub fn follow_link(url: &str, cx: &mut App) -> Result<(), String> {
    match classify_link(url) {
        Link::Open(id) => {
            let feature = cx
                .try_global::<FeatureRegistry>()
                .and_then(|r| r.find(&id))
                .ok_or_else(|| format!("없는 기능입니다: {id}"))?;
            WindowRegistry::open(feature, cx).map_err(|e| e.to_string())
        }
        Link::Web(url) => open_link(&url, cx),
        Link::Unknown => Err(format!("열 수 없는 링크입니다: {url}")),
    }
}

/// 앱을 켤 때 이어서 열 문서 창 (`wizard_opening`: 데이터 가져오기 마법사를 여는 중)
pub fn startup_target(wizard_opening: bool, cx: &App) -> Option<FeatureId> {
    let state = state(cx);
    let notice = parse_notice(&notice_text(cx)).ok();
    startup_doc(
        state.guide_seen(cx),
        notice.as_ref(),
        state.notice_version(cx).as_deref(),
        wizard_opening,
    )
    .map(|d| match d {
        StartupDoc::Guide => GUIDE_ID,
        StartupDoc::Notice => NOTICE_ID,
    })
}

pub fn open_on_startup(wizard_opening: bool, cx: &mut App) {
    if let Some(id) = startup_target(wizard_opening, cx) {
        commands::run(Command::OpenFeature(id), cx);
    }
}
