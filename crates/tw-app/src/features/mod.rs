//! 기능 목록. 새 기능은 파일을 하나 만들고 [`register_all`]에 한 줄 추가한다.
//! 등록 순서가 Dock 버튼 순서와 z-order(먼저 연 오버레이가 위) 기준이 된다.

pub mod abandoned_hud;
pub mod buff_alert;
pub mod buff_hud;
pub mod buff_timer;
pub mod chat_overlay;
pub mod digsite_hud;
pub mod dock;
pub mod field_alert;
pub mod hud;
pub mod lab;
pub mod profile_select;
pub mod settings;
pub mod today_summary;
pub mod webview;
pub mod xp_detail;
pub mod xp_view;
pub mod xp_widget;

use gpui_kit::App;

use crate::chat_board::{ChatBoard, ChatWindow};
use crate::feature::{FeatureId, FeatureRegistry};
use crate::recording::{RecordingModel, now_ms};
use crate::window_registry::WindowRegistry;

pub fn register_all(registry: &mut FeatureRegistry) {
    registry.register(hud::StatusHud);
    registry.register(profile_select::ProfileSelect);
    registry.register(xp_detail::XpDetail);
    registry.register(xp_widget::XpWidget);
    registry.register(buff_timer::BuffTimer);
    registry.register(buff_hud::BuffHud);
    registry.register(buff_alert::BuffAlert);
    registry.register(abandoned_hud::AbandonedHud);
    registry.register(digsite_hud::DigsiteHud);
    registry.register(field_alert::FieldAlert);
    registry.register(today_summary::TodaySummaryHud);
    for window in ChatWindow::ALL {
        registry.register(chat_overlay::ChatOverlay(window));
    }
    registry.register(lab::Lab);
    registry.register(webview::GpuiKitPage);
    registry.register(settings::SettingsPanel);
    registry.register(dock::Dock);
}

/// 매 프레임: 게임 위 상태 창(버프·어벤던로드·발굴지·가운데 알림·오늘 요약·채팅)을 모델 상태에 맞춰 열고 닫는다.
pub fn sync_overlays(cx: &mut App) {
    let chat = ChatBoard::global(cx).read(cx).open;
    let wanted: [(FeatureId, bool); 9] = {
        let m = RecordingModel::global(cx).read(cx);
        let now = now_ms();
        [
            (buff_hud::ID, m.buffs.wants_hud()),
            (buff_alert::ID, m.buffs.wants_alerts()),
            (abandoned_hud::ID, m.field.wants_abandoned()),
            (digsite_hud::ID, m.field.wants_digsite(now)),
            (field_alert::ID, m.field.wants_center(now)),
            (today_summary::ID, m.today.wants_hud()),
            (chat_overlay::MAIN_ID, chat[0]),
            (chat_overlay::SUB1_ID, chat[1]),
            (chat_overlay::SUB2_ID, chat[2]),
        ]
    };
    for (id, want) in wanted {
        if want != cx.global::<WindowRegistry>().is_open(id) {
            // 닫는 중인 창은 다음 프레임에 목록에서 빠진다. 그 사이 다시 닫으려는 실패는 무시한다.
            let _ = WindowRegistry::toggle(id, cx);
        }
    }
}
