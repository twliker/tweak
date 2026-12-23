//! 알림 토스트 창 (기존 `index.html`의 `#toast-container`, `game-overlay.html`의 `#dock-toast-container`).
//!
//! 기능 계약
//! - 사이드 모드(오른쪽·왼쪽 사이드바)이면 사이드바 바로 바깥 옆([`SIDE_ID`])에 띄운다. 닫기 단추와
//!   보스 토스트의 "일지 기록" 단추를 누를 수 있다.
//! - Dock 모드이거나 "사이드 모드일 때 게임 화면에 알림 표시"(기기 설정 `showSidebarToastOnOverlay`)가 켜져 있으면
//!   게임 화면 오른쪽 아래나 사용자가 정한 "독 알림" 자리([`OVERLAY_ID`])에 띄운다. 이쪽은 읽기 전용이라 마우스가 늘 통과한다.
//! - 떠 있는 토스트가 있을 때만 창이 있다([`crate::features::sync_overlays`]).

mod view;

#[cfg(test)]
mod tests;

use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::alert_toast::ON_OVERLAY_KEY;
use tw_core::launcher::LauncherMode;
use tw_core::notification_layout::Group;

pub use view::ToastView;

use super::launcher_view::SIDEBAR_WIDTH;
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};

pub const SIDE_ID: FeatureId = FeatureId("alert-toast");
pub const OVERLAY_ID: FeatureId = FeatureId("alert-toast-overlay");
pub const WIDTH: f32 = 340.;
const SIDE_HEIGHT: f32 = 520.;
/// 사이드바 옆 창의 위쪽 여백 (기존은 사이드바 세로 가운데)
const SIDE_TOP: i32 = 120;
const OVERLAY_HEIGHT: f32 = 440.;
/// 게임 화면 오른쪽 여백 (기존 `right: 31px`, 카드 폭 320을 창 폭 340에 오른쪽 맞춤)
const OVERLAY_RIGHT: i32 = 31;
/// 토스트 묶음의 세로 가운데 (기존 `top: 66.6%; transform: translateY(-50%)`)
const OVERLAY_CENTER_PERMILLE: i32 = 666;

/// 토스트를 띄울 곳
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spot {
    /// 사이드바 바깥 옆 (`left`면 왼쪽 사이드바)
    Side { left: bool },
    /// 게임 화면 위
    Overlay,
}

pub fn launcher_mode(cx: &App) -> LauncherMode {
    cx.try_global::<crate::launcher_board::LauncherBoardHandle>()
        .map(|h| h.0.read(cx).mode())
        .unwrap_or(LauncherMode::SidebarRight)
}

pub fn spot(cx: &App) -> Spot {
    let mode = launcher_mode(cx);
    let on_overlay =
        DeviceSettings::get(cx, ON_OVERLAY_KEY).and_then(|v| v.as_bool()) == Some(true);
    if mode.is_dock() || on_overlay {
        Spot::Overlay
    } else {
        Spot::Side {
            left: mode == LauncherMode::SidebarLeft,
        }
    }
}

/// (사이드바 옆 창, 게임 화면 창)을 열어 둘지
pub fn wanted(cx: &App) -> (bool, bool) {
    if !crate::alert_toast::any(cx) {
        return (false, false);
    }
    match spot(cx) {
        Spot::Side { .. } => (true, false),
        Spot::Overlay => (false, true),
    }
}

pub struct SideToasts;

impl Feature for SideToasts {
    fn id(&self) -> FeatureId {
        SIDE_ID
    }
    fn title(&self) -> &'static str {
        "알림 토스트"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let left = matches!(spot(cx), Spot::Side { left: true });
        let spec = OverlaySpec {
            feature: SIDE_ID,
            width: WIDTH,
            height: SIDE_HEIGHT,
            placement: OverlayPlacement::Pinned(HudAnchor::Beside {
                left,
                gap_x: SIDEBAR_WIDTH as i32,
                top: SIDE_TOP,
            }),
            click: ClickMode::Never,
        };
        overlay::open_smooth(spec, cx, |_, cx| {
            cx.new(|cx| ToastView::new(true, left, cx))
        })
    }
}

pub struct OverlayToasts;

impl Feature for OverlayToasts {
    fn id(&self) -> FeatureId {
        OVERLAY_ID
    }
    fn title(&self) -> &'static str {
        "게임 화면 알림 토스트"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: OVERLAY_ID,
            width: WIDTH,
            height: OVERLAY_HEIGHT,
            placement: OverlayPlacement::Notification(
                Group::Toast,
                HudAnchor::RightCenterRatio {
                    margin_x: OVERLAY_RIGHT,
                    permille: OVERLAY_CENTER_PERMILLE,
                },
            ),
            click: ClickMode::Always,
        };
        overlay::open_smooth(spec, cx, |_, cx| {
            cx.new(|cx| ToastView::new(false, false, cx))
        })
    }
}
