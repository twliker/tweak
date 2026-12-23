//! 기능 목록. 새 기능은 파일을 하나 만들고 [`register_all`]에 한 줄 추가한다.
//! 등록 순서가 Dock 버튼 순서와 z-order(먼저 연 오버레이가 위) 기준이 된다.

pub mod abandoned_hud;
pub mod abbreviation;
pub mod alarm_history;
pub mod alert_card;
pub mod alert_toast;
pub mod boss_entry_hud;
pub mod browser_overlay;
pub mod buff_alert;
pub mod buff_book;
pub mod buff_hud;
pub mod buff_timer;
pub mod chat_overlay;
pub mod checklist;
pub mod coefficient;
pub mod custom_alert;
pub mod diary;
pub mod digsite_hud;
pub mod discord_alarm;
pub mod dock;
pub mod docs;
pub mod dungeon_records;
pub mod effect_overlay;
pub mod equipment_dic;
pub mod equipment_sim;
pub mod eta_calc;
pub mod eta_ranking;
pub mod evolution;
pub mod field_alert;
pub mod field_boss;
pub mod field_rows;
pub mod focused_chat;
pub mod gallery;
pub mod game_exit;
pub mod hud;
pub mod hud_edit;
pub mod hunting_exp;
pub mod hunting_path;
pub mod import_wizard;
pub mod lab;
pub mod launcher_flyout;
pub mod launcher_hint;
#[cfg(test)]
mod launcher_tests;
pub mod launcher_view;
pub mod lumina;
pub mod magic_stone;
pub mod mechanic_alert;
pub mod monitor_prefs;
pub mod nickname_notes;
pub mod notification_edit;
pub mod pictures;
pub mod pinned_note;
pub mod profile_badge;
pub mod profiles;
pub mod qte;
pub mod quest_hud;
pub mod redistribution;
pub mod relic;
pub mod scam_detector;
pub mod settings;
pub mod shout_history;
pub mod sidebar;
pub mod siena;
pub mod stopwatch;
pub mod thesis_core;
pub mod today_summary;
pub mod trade;
pub mod web_tool;
pub mod webview;
pub mod word_alarm;
pub mod xp_detail;
pub mod xp_view;
pub mod xp_widget;

use gpui_kit::App;

use crate::chat_board::{ChatBoard, ChatWindow};
use crate::feature::{FeatureId, FeatureRegistry};
use crate::launcher_board::LauncherBoard;
use crate::recording::{RecordingModel, now_ms};
use crate::window_registry::WindowRegistry;

pub fn register_all(registry: &mut FeatureRegistry) {
    registry.register(hud::StatusHud);
    registry.register(xp_detail::XpDetail);
    registry.register(xp_widget::XpWidget);
    registry.register(buff_timer::BuffTimer);
    registry.register(buff_hud::BuffHud);
    registry.register(buff_alert::BuffAlert);
    registry.register(abandoned_hud::AbandonedHud);
    registry.register(digsite_hud::DigsiteHud);
    registry.register(field_alert::FieldAlert);
    registry.register(mechanic_alert::MechanicAlert);
    registry.register(effect_overlay::EffectOverlay);
    registry.register(alert_toast::SideToasts);
    registry.register(alert_toast::OverlayToasts);
    registry.register(boss_entry_hud::BossEntryHud);
    registry.register(stopwatch::hud::StopwatchHud);
    registry.register(today_summary::TodaySummaryHud);
    registry.register(notification_edit::NotificationEdit);
    for window in ChatWindow::ALL {
        registry.register(chat_overlay::ChatOverlay(window));
    }
    registry.register(checklist::ContentsChecker);
    registry.register(profiles::Profiles);
    registry.register(import_wizard::ImportWizard);
    registry.register(diary::Diary);
    // 개발 확인용 창(스파이크)은 개발 빌드에만 둔다.
    if cfg!(debug_assertions) {
        registry.register(lab::Lab);
        registry.register(webview::GpuiKitPage);
    }
    registry.register(settings::SettingsPanel);
    registry.register(relic::RelicCalculator);
    registry.register(hunting_exp::HuntingExpCalculator);
    registry.register(evolution::EvolutionCalculator);
    registry.register(thesis_core::ThesisCoreCalculator);
    registry.register(coefficient::CoefficientCalculator);
    registry.register(lumina::LuminaCorridor);
    registry.register(siena::SienaAura);
    registry.register(equipment_dic::EquipmentDictionary);
    registry.register(buff_book::BuffBook);
    for tool in tw_core::tools::web_tool::TOOLS {
        registry.register(web_tool::WebToolFeature(tool));
    }
    registry.register(equipment_sim::EquipmentSimulator);
    registry.register(qte::QteChallenge);
    registry.register(eta_ranking::EtaRanking);
    registry.register(hunting_path::HuntingPath);
    registry.register(docs::Guide);
    registry.register(docs::UpdateNotice);
    registry.register(magic_stone::MagicStoneCalculator);
    registry.register(browser_overlay::BrowserOverlay);
    registry.register(abbreviation::Abbreviation);
    registry.register(shout_history::ShoutHistory);
    registry.register(focused_chat::FocusedChatRoom);
    registry.register(word_alarm::WordAlarm);
    registry.register(discord_alarm::DiscordAlarm);
    registry.register(dungeon_records::DungeonRecords);
    registry.register(eta_calc::EtaCalculator);
    registry.register(redistribution::Redistribution);
    registry.register(gallery::Gallery);
    registry.register(trade::Trade);
    registry.register(scam_detector::ScamDetector);
    registry.register(custom_alert::CustomAlertFeature);
    registry.register(field_boss::BossSettingsFeature);
    registry.register(alarm_history::AlarmHistoryFeature);
    registry.register(stopwatch::StopwatchFeature);
    registry.register(nickname_notes::NicknameNotesFeature);
    registry.register(pinned_note::PinnedNoteFeature);
    registry.register(pinned_note::PinnedNoteHud);
    registry.register(hud_edit::HudEditBar);
    registry.register(quest_hud::QuestHud);
    registry.register(hud_edit::HudEditShade);
    registry.register(dock::Dock);
    registry.register(sidebar::Sidebar);
    for index in 0..launcher_flyout::IDS.len() {
        registry.register(launcher_flyout::LauncherFlyout(index));
    }
    registry.register(launcher_hint::LauncherHint);
    registry.register(game_exit::GameExitReminder);
    registry.register(crate::exit_guard::ExitGuard);
    registry.register(crate::profile_switch::ProfileSwitch);
}

/// 매 프레임: 게임 위 상태 창(버프·어벤던로드·발굴지·가운데 알림·오늘 요약·채팅)을 모델 상태에 맞춰 열고 닫는다.
pub fn sync_overlays(cx: &mut App) {
    let chat = ChatBoard::global(cx).read(cx).open;
    let note = pinned_note::hud_wanted(cx);
    let (side_toast, overlay_toast) = alert_toast::wanted(cx);
    let entry = boss_entry_hud::wanted(cx);
    let timer = stopwatch::hud::wanted(cx);
    let effect = crate::effect_stage::wanted(cx);
    let edit = crate::notification_edit::wanted(cx);
    let xp = xp_widget::wanted(cx);
    // HUD 위치 편집 중이면 HUD를 모두 연다 (기존 편집 모드의 숨김 해제).
    let hud_edit = crate::hud_edit::editing(cx);
    let quest = quest_hud::wanted(cx);
    let wanted: [(FeatureId, bool); 21] = {
        let m = RecordingModel::global(cx).read(cx);
        let now = now_ms();
        [
            (xp_widget::ID, xp || hud_edit),
            (buff_hud::ID, m.buffs.wants_hud() || hud_edit),
            (buff_alert::ID, m.buffs.wants_alerts()),
            (abandoned_hud::ID, m.field.wants_abandoned() || hud_edit),
            (digsite_hud::ID, m.field.wants_digsite(now) || hud_edit),
            (field_alert::ID, m.field.wants_center(now)),
            (mechanic_alert::ID, m.mechanic.wants(now)),
            (today_summary::ID, m.today.wants_hud() || hud_edit),
            (chat_overlay::MAIN_ID, chat[0]),
            (chat_overlay::SUB1_ID, chat[1]),
            (chat_overlay::SUB2_ID, chat[2]),
            (pinned_note::HUD_ID, note || hud_edit),
            (alert_toast::SIDE_ID, side_toast),
            (alert_toast::OVERLAY_ID, overlay_toast),
            (boss_entry_hud::ID, entry),
            (stopwatch::hud::HUD_ID, timer),
            (effect_overlay::ID, effect),
            (notification_edit::ID, edit),
            (hud_edit::SHADE_ID, hud_edit),
            (hud_edit::BAR_ID, hud_edit),
            (quest_hud::ID, quest),
        ]
    };
    for (id, want) in wanted {
        if want != cx.global::<WindowRegistry>().is_open(id) {
            // 닫는 중인 창은 다음 프레임에 목록에서 빠진다. 그 사이 다시 닫으려는 실패는 무시한다.
            let _t = crate::perf::span(id.0);
            let _ = WindowRegistry::toggle(id, cx);
        }
    }
    let _t = crate::perf::span("sync_launcher");
    sync_launcher(cx);
}

/// 실행 창(사이드바·Dock)의 분류 메뉴 창과 사이드바 안내를 상태에 맞춘다. 사이드바 크기가 바뀌었으면 다시 만든다.
fn sync_launcher(cx: &mut App) {
    let Some(board) = cx
        .try_global::<crate::launcher_board::LauncherBoardHandle>()
        .map(|h| h.0.clone())
    else {
        return;
    };
    if board.read(cx).flyout_expired(std::time::Instant::now()) {
        board.update(cx, |b, cx| {
            b.close_flyout();
            cx.notify();
        });
    }
    let (launcher, flyout, hint, reopen) = {
        let b = board.read(cx);
        (
            b.launcher_id(),
            b.flyout,
            b.hint.as_ref().map(|(row, _)| *row),
            b.reopen,
        )
    };
    let is_open = |id: FeatureId, cx: &App| cx.global::<WindowRegistry>().is_open(id);
    if reopen {
        // 닫은 다음 프레임에 다시 연다.
        if is_open(launcher, cx) {
            let _t = crate::perf::span("launcher.reopen.close");
            let _ = WindowRegistry::toggle(launcher, cx);
        } else {
            let _t = crate::perf::span("launcher.reopen.open");
            if let Err(e) = WindowRegistry::open(launcher, cx) {
                eprintln!("[실행 창] {e:#}");
            }
            board.update(cx, |b, _| b.reopen = false);
        }
    }
    let shown = is_open(launcher, cx);
    for (index, id) in launcher_flyout::IDS.into_iter().enumerate() {
        let want = shown && flyout == Some(tw_core::launcher::CATEGORIES[index].id);
        let _t = (want != is_open(id, cx))
            .then(|| crate::perf::span(id.0))
            .flatten();
        if want != is_open(id, cx) && WindowRegistry::toggle(id, cx).is_err() && want {
            // 열 수 없는 분류(숨겨진 분류 등)는 접는다.
            board.update(cx, |b: &mut LauncherBoard, cx| {
                b.close_flyout();
                cx.notify();
            });
        }
    }
    let want = shown && hint.is_some();
    let open = is_open(launcher_hint::ID, cx);
    let moved = open
        && hint.is_some_and(|row| {
            cx.try_global::<launcher_hint::HintRow>()
                .is_some_and(|placed| placed.0 != row)
        });
    if want != open || moved {
        let _t = crate::perf::span(if moved { "hint.moved" } else { "hint.toggle" });
        let _ = WindowRegistry::toggle(launcher_hint::ID, cx);
    }
}
