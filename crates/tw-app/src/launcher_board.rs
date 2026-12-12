//! 실행 메뉴(사이드바·Dock) 화면 상태와 메뉴 실행 (기존 `index.html`·`dock.html`·`trayMenuActions.ts`).
//!
//! 기능 계약
//! - 실행 방식·숨긴 메뉴·사용자 사이트·전체 음소거는 가져온 기존 설정에서 시작한다(설정 화면은 8묶음).
//! - 분류 아이콘을 누르면 그 분류의 메뉴 창이 열리고, 같은 분류를 다시 누르거나 메뉴를 고르면 닫힌다.
//!   기존 앱은 마우스를 올리면 열었지만, 창이 따로인 TWeak에서는 누르는 방식으로 바꿨다.
//! - 아직 옮기지 않은 메뉴는 흐리게 보이고 "준비 중"으로 안내하며, 눌러도 아무것도 하지 않는다.
//! - 사이드바 접기는 사이드바를 맨 위 단추 하나로 줄인다(크기가 바뀌므로 창을 다시 만든다).

use gpui_kit::{App, AppContext as _, BorrowAppContext as _, Entity, Global};
use tw_core::launcher::{LauncherMode, MenuAction};
use tw_store::launcher_settings::{LauncherSettings, launcher_settings};

use crate::alert_sound::AlertSound;
use crate::cloud_sync::presentation::Presentation;
use crate::commands::Command;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureId;
use crate::features;
use crate::game_model::GameModel;
use crate::window_registry::WindowRegistry;

#[derive(Clone, Debug, Default)]
pub struct LauncherBoard {
    pub settings: LauncherSettings,
    pub sidebar_collapsed: bool,
    /// 열린 분류 메뉴 (분류 ID)
    pub flyout: Option<&'static str>,
    /// 사이드바에서 마우스를 올린 줄과 안내 문구
    pub hint: Option<(usize, String)>,
    /// 사이드바 크기가 바뀌어 창을 다시 만들어야 함
    pub reopen: bool,
    /// 동기화 상태 표시 (연결했을 때만)
    pub cloud: Option<Presentation>,
}

impl LauncherBoard {
    #[cfg(test)]
    pub fn new(settings: LauncherSettings) -> Self {
        Self {
            settings,
            ..Default::default()
        }
    }

    pub fn mode(&self) -> LauncherMode {
        self.settings.mode
    }

    /// 지금 실행 방식의 창
    pub fn launcher_id(&self) -> FeatureId {
        if self.mode().is_dock() {
            features::dock::ID
        } else {
            features::sidebar::ID
        }
    }

    pub fn toggle_flyout(&mut self, category: &'static str) {
        self.flyout = if self.flyout == Some(category) {
            None
        } else {
            Some(category)
        };
        self.hint = None;
    }

    pub fn close_flyout(&mut self) {
        self.flyout = None;
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        self.flyout = None;
        self.hint = None;
        self.reopen = true;
    }

    /// 바뀌었으면 true.
    pub fn set_hint(&mut self, hint: Option<(usize, String)>) -> bool {
        if self.hint == hint {
            return false;
        }
        self.hint = hint;
        true
    }
}

pub struct LauncherBoardHandle(pub Entity<LauncherBoard>);
impl Global for LauncherBoardHandle {}

impl LauncherBoard {
    /// 앱 시작 때: 기기 설정으로 만든다. 전체 음소거·게임이 꺼져도 알림 받기를 알림 소리에도 반영한다.
    /// 설정 창에서 기기 설정이 바뀌면 다시 읽는다.
    pub fn init(cx: &mut App) {
        let entity = cx.new(|_| LauncherBoard::default());
        cx.set_global(LauncherBoardHandle(entity));
        Self::apply_device_settings(cx);
        cx.observe_global::<DeviceSettings>(Self::apply_device_settings)
            .detach();
    }

    fn apply_device_settings(cx: &mut App) {
        let values = DeviceSettings::values(cx);
        let settings = launcher_settings(&values);
        let mute = settings.master_mute;
        let closed = tw_core::sound_settings::notify_when_game_closed(&values);
        let board = Self::global(cx);
        let before = board.read(cx).launcher_id();
        board.update(cx, |board, cx| {
            if board.settings != settings {
                // 배치가 바뀌면 실행 창을 다시 만든다.
                board.reopen |= board.settings.mode != settings.mode;
                board.settings = settings;
                cx.notify();
            }
        });
        // 사이드바와 Dock 사이를 바꾸면 이전 창을 닫는다.
        if before != board.read(cx).launcher_id()
            && cx.has_global::<WindowRegistry>()
            && cx.global::<WindowRegistry>().is_open(before)
        {
            let _ = WindowRegistry::toggle(before, cx);
        }
        if cx.has_global::<AlertSound>() {
            cx.update_global::<AlertSound, _>(|s, _| {
                s.settings.master_mute = mute;
                s.settings.notify_when_game_closed = closed;
            });
        }
    }

    pub fn global(cx: &App) -> Entity<LauncherBoard> {
        cx.global::<LauncherBoardHandle>().0.clone()
    }
}

/// 동기화 상태 표시를 바꾼다. 칸이 생기거나 없어지면 크기가 달라지므로 열려 있는 실행 창을 다시 만든다.
pub fn set_cloud(next: Option<Presentation>, cx: &mut App) {
    let Some(board) = cx.try_global::<LauncherBoardHandle>().map(|h| h.0.clone()) else {
        return;
    };
    let (changed, resized, launcher) = {
        let b = board.read(cx);
        (
            b.cloud != next,
            b.cloud.is_some() != next.is_some(),
            b.launcher_id(),
        )
    };
    if !changed {
        return;
    }
    let open = cx
        .try_global::<WindowRegistry>()
        .is_some_and(|w| w.is_open(launcher));
    board.update(cx, |b, cx| {
        b.cloud = next;
        b.reopen |= resized && open;
        if resized {
            b.hint = None;
        }
        cx.notify();
    });
}

/// 메뉴를 눌렀을 때 할 일.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    /// 창 열기·닫기
    Feature(FeatureId),
    Command(Command),
    /// 아직 옮기지 않은 메뉴
    Pending,
}

/// 메뉴 동작 → TWeak에서 할 일. 옮긴 화면만 연결하고 나머지는 [`Target::Pending`].
pub fn menu_target(action: MenuAction) -> Target {
    match action {
        MenuAction::OpenGallery => Target::Feature(features::gallery::ID),
        MenuAction::ToggleTrade => Target::Feature(features::trade::ID),
        MenuAction::ToggleScamDetector => Target::Feature(features::scam_detector::ID),
        MenuAction::ToggleShoutHistory => Target::Feature(features::shout_history::ID),
        MenuAction::ToggleFocusedChat => Target::Feature(features::focused_chat::ID),
        MenuAction::ToggleWordAlarm => Target::Feature(features::word_alarm::ID),
        MenuAction::ToggleDiscordAlarm => Target::Feature(features::discord_alarm::ID),
        MenuAction::ToggleCustomAlert => Target::Feature(features::custom_alert::ID),
        MenuAction::ToggleBossSettings => Target::Feature(features::field_boss::ID),
        MenuAction::ToggleAlarmHistory => Target::Feature(features::alarm_history::ID),
        MenuAction::ToggleStopwatch => Target::Feature(features::stopwatch::ID),
        MenuAction::TogglePinnedNote => Target::Feature(features::pinned_note::ID),
        MenuAction::ToggleAbbreviation => Target::Feature(features::abbreviation::ID),
        MenuAction::GoHome => Target::Command(Command::BrowserHome),
        MenuAction::ToggleOverlay => Target::Feature(features::browser_overlay::ID),
        MenuAction::ToggleXpHud => Target::Feature(features::xp_detail::ID),
        MenuAction::ToggleBuffTimer => Target::Feature(features::buff_timer::ID),
        MenuAction::ToggleProfiles => Target::Feature(features::profiles::ID),
        MenuAction::ToggleRelicCalculator => Target::Feature(features::relic::ID),
        MenuAction::ToggleHuntingExpCalculator => Target::Feature(features::hunting_exp::ID),
        MenuAction::ToggleLuminaCorridor => Target::Feature(features::lumina::ID),
        MenuAction::ToggleSienaAura => Target::Feature(features::siena::ID),
        MenuAction::ToggleEquipmentDic => Target::Feature(features::equipment_dic::ID),
        MenuAction::ToggleBuffs => Target::Feature(features::buff_book::ID),
        MenuAction::ToggleEquipmentSimulator => Target::Feature(features::equipment_sim::ID),
        MenuAction::ToggleUniformColor => {
            Target::Feature(FeatureId(tw_core::tools::web_tool::UNIFORM_COLOR.id))
        }
        MenuAction::ToggleSwordEnhance => {
            Target::Feature(FeatureId(tw_core::tools::web_tool::SWORD_ENHANCE.id))
        }
        MenuAction::ToggleQteChallenge => Target::Feature(features::qte::ID),
        MenuAction::ToggleEtaRanking => Target::Feature(features::eta_ranking::ID),
        MenuAction::ToggleHuntingPathSimulator => Target::Feature(features::hunting_path::ID),
        MenuAction::ToggleWelcomeGuide => Target::Feature(features::docs::GUIDE_ID),
        MenuAction::ToggleCoefficientCalculator => Target::Feature(features::coefficient::ID),
        MenuAction::ToggleEvolutionCalculator => Target::Feature(features::evolution::ID),
        MenuAction::ToggleThesisCoreCalculator => Target::Feature(features::thesis_core::ID),
        MenuAction::ToggleMagicStoneCalculator => Target::Feature(features::magic_stone::ID),
        MenuAction::ToggleContentsChecker => Target::Feature(features::checklist::ID),
        MenuAction::ToggleDiary => Target::Feature(features::diary::ID),
        MenuAction::ToggleChatOverlay => Target::Command(Command::ToggleChatOverlay),
        MenuAction::ToggleClickThrough => Target::Command(Command::ToggleClickThrough),
        MenuAction::ToggleMasterMute => Target::Command(Command::ToggleMasterMute),
    }
}

/// 메뉴가 켜져 있는지 (창이 열려 있음, 채팅 창 켜짐, 마우스 투과 켜짐, 음소거 켜짐).
pub fn is_active(action: MenuAction, cx: &App) -> bool {
    match menu_target(action) {
        Target::Feature(id) => cx.global::<WindowRegistry>().is_open(id),
        Target::Command(Command::ToggleChatOverlay) => cx
            .try_global::<crate::chat_board::ChatBoardHandle>()
            .is_some_and(|h| h.0.read(cx).open[0]),
        Target::Command(Command::ToggleClickThrough) => {
            GameModel::global(cx).read(cx).click_through
        }
        Target::Command(Command::ToggleMasterMute) => {
            LauncherBoard::global(cx).read(cx).settings.master_mute
        }
        _ => false,
    }
}

/// 메뉴 실행. 분류 메뉴 창은 닫는다.
pub fn run_menu(action: MenuAction, cx: &mut App) {
    let target = menu_target(action);
    if target == Target::Pending {
        return;
    }
    if cx.has_global::<LauncherBoardHandle>() {
        LauncherBoard::global(cx).update(cx, |b, cx| {
            b.close_flyout();
            cx.notify();
        });
    }
    match target {
        Target::Feature(id) => crate::commands::run(Command::ToggleFeature(id), cx),
        Target::Command(command) => crate::commands::run(command, cx),
        Target::Pending => {}
    }
}

/// 전체 음소거 켜기·끄기 (기존 `toggleMasterMute`). 알림 소리에 바로 반영한다.
pub fn toggle_master_mute(cx: &mut App) {
    let mute = LauncherBoard::global(cx).update(cx, |b, cx| {
        b.settings.master_mute = !b.settings.master_mute;
        cx.notify();
        b.settings.master_mute
    });
    if cx.has_global::<AlertSound>() {
        cx.update_global::<AlertSound, _>(|s, _| s.settings.master_mute = mute);
    }
}

/// Dock 숨기기·보이기 (Ctrl+Shift+D, Dock 첫 칸). Dock 방식일 때만 한다(기존과 같음).
pub fn toggle_dock(cx: &mut App) {
    let board = LauncherBoard::global(cx);
    if !board.read(cx).mode().is_dock() {
        return;
    }
    board.update(cx, |b, cx| {
        b.close_flyout();
        cx.notify();
    });
    if let Err(e) = WindowRegistry::toggle(features::dock::ID, cx) {
        eprintln!("[Dock] {e:#}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tw_core::launcher::MENUS;

    #[test]
    fn flyout_and_sidebar_state() {
        let mut b = LauncherBoard::default();
        b.toggle_flyout("records");
        assert_eq!(b.flyout, Some("records"));
        b.toggle_flyout("alarms");
        assert_eq!(b.flyout, Some("alarms"));
        b.toggle_flyout("alarms");
        assert_eq!(b.flyout, None);
        assert!(b.set_hint(Some((2, "모험 일지".into()))));
        assert!(!b.set_hint(Some((2, "모험 일지".into()))));
        b.toggle_flyout("records");
        b.toggle_sidebar();
        assert!(b.sidebar_collapsed && b.reopen && b.flyout.is_none() && b.hint.is_none());
        assert_eq!(b.launcher_id(), features::sidebar::ID);
        b.settings.mode = LauncherMode::DockTop;
        assert_eq!(b.launcher_id(), features::dock::ID);
    }

    #[test]
    fn only_ported_menus_run() {
        let ready: Vec<&str> = MENUS
            .iter()
            .filter(|m| menu_target(m.action) != Target::Pending)
            .map(|m| m.id)
            .collect();
        assert_eq!(
            ready,
            vec![
                "gallery-btn",
                "trade-btn",
                "shout-history-btn",
                "focused-chat-btn",
                "word-alarm-btn",
                "discord-alarm-btn",
                "custom-alert-btn",
                "abbreviation-btn",
                "equipment-dic-btn",
                "buffs-btn",
                "coefficient-calculator-btn",
                "evolution-calculator-btn",
                "thesis-core-calculator-btn",
                "magic-stone-calculator-btn",
                "hunting-exp-calculator-btn",
                "relic-calculator-btn",
                "equipment-simulator-btn",
                "siena-aura-btn",
                "uniform-color-btn",
                "sword-enhance-btn",
                "qte-challenge-btn",
                "scam-detector-btn",
                "eta-ranking-btn",
                "hunting-path-simulator-btn",
                "lumina-corridor-btn",
                "xp-hud-btn",
                "contents-checker-btn",
                "diary-btn",
                "stopwatch-btn",
                "pinned-note-btn",
                "boss-btn",
                "buff-timer-btn",
                "alarm-history-btn",
                "profiles-btn",
                "home-btn",
                "overlay-toggle-btn",
                "chat-overlay-toggle-btn",
                "click-through-btn",
                "master-mute-btn",
                "welcome-guide-btn"
            ]
        );
    }
}
