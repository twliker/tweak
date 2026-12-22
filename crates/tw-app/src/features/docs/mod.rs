//! 문서 화면: 사용 가이드와 업데이트 안내 (기존 `welcome-guide.html`·`update-notice.html`, 규칙은 [`tw_core::docs`]).
//!
//! 기능 계약
//! - 사용 가이드(870×720): 기존 창과 같은 위쪽 탭 8개(시작 마법사·앱 소개·필수 설정·게임 오버레이 HUD·
//!   전체화면 대응 팁·알람음 설정·과거 로그 복원·단축키 요약)와 아래 이전·다음·시작하기. 단축키는 지금 설정된 것을 보인다.
//!   시작 마법사는 플레이 서버(지금 프로필)와 채팅 로그 폴더를 확인하고, "지금 바로 시작하기"·"시작하기"로 바꾼 것만
//!   저장한 뒤 닫는다([`SetupStore`]). 저장하지 못하면 이유를 아래쪽에 보이고 닫지 않는다.
//!   창을 닫으면(어떻게 닫든) 가이드를 봤다고 기기 설정 `tweakGuideSeen`에 남긴다.
//! - 업데이트 공지(640×680): `assets/docs/notice.md`의 머리말(버전·제목·날짜·요약)을 맨 위 띠로, 본문의
//!   `## [배지|색] 제목` 묶음을 카드로 보인다(기존 notice.json `sections`). 확인하고 닫기·닫기·Esc 모두
//!   읽음으로 남긴다(기기 설정 `tweakNoticeVersion`). 공지를 읽지 못하면 이유를 보이고 읽음으로 남기지 않는다.
//! - 앱을 켤 때: 가이드를 본 적이 없으면 가이드, 봤으면 확인하지 않은 공지를 연다. 데이터 가져오기 마법사가 열리면 열지 않는다.
//! - 메뉴 "welcome-guide-btn"이 가이드를 열고 닫는다. 환경 설정 → 앱 정보에서 둘 다 다시 연다.
//! - 본 적 있는지 기록은 [`DocState`], 시작 마법사 저장은 [`SetupStore`], 공지 글은 [`DocTextsHandle`]로 바꿀 수 있다(테스트).

mod guide;
mod notice;

#[cfg(test)]
mod tests;

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::*;
use serde_json::Value;
use tw_core::docs::{GUIDE_SEEN_KEY, NOTICE_VERSION_KEY, StartupDoc, parse_notice, startup_doc};

use crate::commands::{self, Command};
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::recording::RecordingModelHandle;

pub const GUIDE_ID: FeatureId = FeatureId("welcome-guide");
pub const NOTICE_ID: FeatureId = FeatureId("update-notice");
pub const GUIDE_TITLE: &str = "TWeak 사용 가이드";

/// 화면 대조용: 가이드를 열고 `tab`번째 탭으로 간다 (개발 빌드만).
#[cfg(debug_assertions)]
pub fn open_guide_tab(tab: usize, cx: &mut App) {
    let _ = crate::window_registry::WindowRegistry::open_with::<guide::GuideView>(
        GUIDE_ID,
        cx,
        |v, _, cx| v.go(tab, cx),
    );
}
pub const NOTICE_TITLE: &str = "업데이트 공지";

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

/// 공지 글 (없으면 앱에 넣은 공지)
pub struct DocTextsHandle {
    pub notice: Rc<str>,
}

impl Global for DocTextsHandle {}

/// 시작 마법사가 저장할 것 (바꾼 것만 `Some`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SetupInput {
    /// 마법사를 연 때의 프로필 (없으면 서버는 저장하지 않고 폴더만 저장한다. 기존도 프로필 없이 저장했다)
    pub profile: Option<String>,
    pub server: Option<i64>,
    pub log_dir: Option<PathBuf>,
}

/// 시작 마법사가 읽고 저장하는 곳 (기존 `getConfig`·`completeSetupWizard`)
pub trait SetupStore {
    /// 지금 프로필 id와 그 서버
    fn profile(&self, cx: &App) -> Option<(String, Option<i64>)>;
    /// 마법사에 보일 채팅 로그 폴더 (정한 폴더, 없으면 기본 위치)
    fn log_dir(&self, cx: &App) -> PathBuf;
    fn save(&self, input: SetupInput, cx: &mut App) -> Result<(), String>;
}

pub struct SetupStoreHandle(pub Rc<dyn SetupStore>);

impl Global for SetupStoreHandle {}

/// 기록 엔진의 프로필과 기기 설정에 저장한다.
pub struct AppSetupStore;

impl SetupStore for AppSetupStore {
    fn profile(&self, cx: &App) -> Option<(String, Option<i64>)> {
        let model = cx.try_global::<RecordingModelHandle>()?.0.read(cx);
        // 기존 `cfg.activePlayProfileId`: 게임을 켜서 다시 골라야 하는 중에도 마지막으로 쓴 프로필이다.
        let id = crate::recording::last_profile(cx).or_else(|| model.active.clone())?;
        let server = model
            .profiles
            .iter()
            .find(|p| p.id == id)
            .and_then(|p| p.server);
        Some((id, server))
    }

    fn log_dir(&self, cx: &App) -> PathBuf {
        DeviceSettings::values(cx)
            .get("chatLogPath")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from(crate::features::settings::DEFAULT_LOG_DIR))
    }

    fn save(&self, input: SetupInput, cx: &mut App) -> Result<(), String> {
        if self.profile(cx).map(|(id, _)| id) != input.profile {
            return Err("프로필이 바뀌었습니다. 시작 안내를 다시 열어 주세요.".into());
        }
        if let (Some(profile), Some(server)) = (&input.profile, input.server) {
            match crate::recording::with_engine(cx, |e| {
                e.rec.service.update(profile, None, Some(server))
            }) {
                Some(Ok(r)) if r.success => {}
                Some(Ok(r)) => {
                    return Err(r.error.unwrap_or_else(|| {
                        "설정을 저장하지 못했습니다. 다시 시도해 주세요.".into()
                    }));
                }
                Some(Err(e)) => return Err(e.to_string()),
                None => return Err("프로필 작업을 마친 뒤 다시 시도해 주세요.".into()),
            }
        }
        if let Some(dir) = input.log_dir {
            DeviceSettings::set(
                cx,
                "chatLogPath",
                Some(Value::String(dir.display().to_string())),
            )?;
        }
        Ok(())
    }
}

fn setup(cx: &App) -> Rc<dyn SetupStore> {
    cx.try_global::<SetupStoreHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(AppSetupStore))
}

fn notice_text(cx: &App) -> Rc<str> {
    cx.try_global::<DocTextsHandle>()
        .map(|h| h.notice.clone())
        .unwrap_or_else(|| NOTICE_MD.into())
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
