//! 기능 목록. 새 기능은 파일을 하나 만들고 [`register_all`]에 한 줄 추가한다.
//! 등록 순서가 Dock 버튼 순서와 z-order(먼저 연 오버레이가 위) 기준이 된다.

pub mod buff_alert;
pub mod buff_hud;
pub mod buff_timer;
pub mod dock;
pub mod hud;
pub mod lab;
pub mod profile_select;
pub mod settings;
pub mod webview;
pub mod xp_detail;
pub mod xp_view;
pub mod xp_widget;

use crate::feature::FeatureRegistry;

pub fn register_all(registry: &mut FeatureRegistry) {
    registry.register(hud::StatusHud);
    registry.register(profile_select::ProfileSelect);
    registry.register(xp_detail::XpDetail);
    registry.register(xp_widget::XpWidget);
    registry.register(buff_timer::BuffTimer);
    registry.register(buff_hud::BuffHud);
    registry.register(buff_alert::BuffAlert);
    registry.register(lab::Lab);
    registry.register(webview::GpuiKitPage);
    registry.register(settings::SettingsPanel);
    registry.register(dock::Dock);
}
