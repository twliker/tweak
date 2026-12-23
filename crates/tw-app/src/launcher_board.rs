//! 실행 메뉴(사이드바·Dock) 화면 상태와 메뉴 실행 (기존 `index.html`·`dock.html`·`trayMenuActions.ts`).
//!
//! 기능 계약
//! - 실행 방식·숨긴 메뉴·사용자 사이트·전체 음소거는 가져온 기존 설정에서 시작한다(설정 화면은 8묶음).
//! - 분류 아이콘에 마우스를 올리면 그 분류의 메뉴 창이 열리고, 아이콘과 메뉴 창을 모두 벗어나거나 메뉴를 고르면 닫힌다.
//!   메뉴 창이 따로라서 건너가는 동안 닫히지 않도록 잠깐([`FLYOUT_GRACE`]) 기다린다.
//!   기존 CSS `:hover`처럼 커서가 **그 분류 칸이나 메뉴 창** 위에 있을 때만 열어 둔다. 실행 창의 다른 칸 위로
//!   옮기면 닫힌다(위쪽 Dock은 메뉴 창이 Dock 아래 칸을 덮어서, 실행 창 안이라고 열어 두면 가렸다).
//! - 아직 옮기지 않은 메뉴는 흐리게 보이고 "준비 중"으로 안내하며, 눌러도 아무것도 하지 않는다.
//! - 사이드바 접기는 사이드바를 맨 위 단추 하나로 줄인다(크기가 바뀌므로 창을 다시 만든다).

use std::time::{Duration, Instant};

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

/// 실제 커서 자리 ([`LauncherBoard::watch_pointer`])
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Pointer {
    /// 실행 창(사이드바·Dock) 위
    pub over_launcher: bool,
    /// 분류 메뉴 창 위
    pub over_flyout: bool,
}

/// 아이콘을 벗어난 뒤 메뉴 창을 닫기까지 기다리는 시간
pub const FLYOUT_GRACE: Duration = Duration::from_millis(250);

#[derive(Clone, Debug, Default)]
pub struct LauncherBoard {
    pub settings: LauncherSettings,
    pub sidebar_collapsed: bool,
    /// 열린 분류 메뉴 (분류 ID)
    pub flyout: Option<&'static str>,
    /// 마우스가 아이콘·메뉴 창을 벗어난 때
    left_at: Option<Instant>,
    /// 실제 커서가 열린 분류 칸·메뉴 창 밖으로 나간 때 ([`LauncherBoard::watch_pointer`])
    outside_since: Option<Instant>,
    /// 실제 커서가 실행 창 밖으로 나간 때 (이름 안내)
    hint_outside_since: Option<Instant>,
    /// 지금 마우스가 올라간 분류 칸 (실행 창의 마우스 올림)
    hovered_category: Option<&'static str>,
    /// 사이드바에서 마우스를 올린 줄과 안내 문구
    pub hint: Option<(usize, String)>,
    /// 사이드바 크기가 바뀌어 창을 다시 만들어야 함
    pub reopen: bool,
    /// 동기화 상태 표시 (연결했을 때만)
    pub cloud: Option<Presentation>,
    /// 사이드바 가운데 메뉴를 내린 만큼(px). 메뉴 창·이름 안내를 그 칸 옆에 맞추려고 둔다.
    pub sidebar_scroll: f32,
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

    /// 분류 아이콘에 마우스를 올렸다.
    pub fn open_flyout(&mut self, category: &'static str) {
        self.flyout = Some(category);
        self.left_at = None;
        self.hint = None;
    }

    /// 열린 메뉴 창 안으로 들어왔다.
    pub fn hold_flyout(&mut self) {
        self.left_at = None;
    }

    /// 아이콘이나 메뉴 창을 벗어났다.
    pub fn leave_flyout(&mut self, now: Instant) {
        if self.flyout.is_some() {
            self.left_at = Some(now);
        }
    }

    /// 벗어난 지 오래됐는지 (매 프레임 확인)
    pub fn flyout_expired(&self, now: Instant) -> bool {
        self.left_at
            .is_some_and(|t| now.duration_since(t) >= FLYOUT_GRACE)
    }

    /// 실제 커서 위치로 한 번 더 확인한다. 마우스를 빠르게 움직여 창을 벗어나면 "나갔다" 신호가
    /// 빠질 수 있어, 메뉴 창이나 이름 안내가 떠 있는데 커서가 실행 창·메뉴 창 밖에
    /// [`FLYOUT_GRACE`] 넘게 있으면 둘 다 닫는다. 닫았으면 true.
    ///
    /// 메뉴 창은 커서가 메뉴 창이나 그 분류 칸 위에 있어야 열어 둔다. 이름 안내는 실행 창·메뉴 창 위면 둔다.
    pub fn watch_pointer(&mut self, pointer: Pointer, now: Instant) -> bool {
        let flyout_inside = pointer.over_flyout
            || (pointer.over_launcher
                && self.hovered_category.is_some()
                && self.hovered_category == self.flyout);
        let expired = |since: &mut Option<Instant>, inside: bool| {
            if inside {
                *since = None;
                return false;
            }
            now.duration_since(*since.get_or_insert(now)) >= FLYOUT_GRACE
        };
        let mut changed = false;
        if self.flyout.is_none() {
            self.outside_since = None;
        } else if expired(&mut self.outside_since, flyout_inside) {
            self.close_flyout();
            changed = true;
        }
        if self.hint.is_none() {
            self.hint_outside_since = None;
        } else if expired(
            &mut self.hint_outside_since,
            pointer.over_launcher || pointer.over_flyout,
        ) {
            self.hint = None;
            changed = true;
        }
        changed
    }

    /// 실행 창의 분류 칸에 마우스가 올라가고 벗어남.
    pub fn hover_category(&mut self, id: &'static str, hovered: bool) {
        if hovered {
            self.hovered_category = Some(id);
        } else if self.hovered_category == Some(id) {
            self.hovered_category = None;
        }
    }

    pub fn close_flyout(&mut self) {
        self.flyout = None;
        self.left_at = None;
        self.outside_since = None;
    }

    pub fn toggle_sidebar(&mut self) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        self.close_flyout();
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

    pub fn try_global(cx: &App) -> Option<Entity<LauncherBoard>> {
        cx.try_global::<LauncherBoardHandle>().map(|h| h.0.clone())
    }
}

/// 실제 커서 위치로 메뉴 창·이름 안내를 정리한다 (매 프레임, [`LauncherBoard::watch_pointer`]).
pub fn watch_pointer(pointer: Pointer, cx: &mut App) {
    let Some(board) = LauncherBoard::try_global(cx) else {
        return;
    };
    board.update(cx, |b, cx| {
        if b.watch_pointer(pointer, Instant::now()) {
            cx.notify();
        }
    });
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
        MenuAction::ToggleDungeonRecords => Target::Feature(features::dungeon_records::ID),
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
        MenuAction::ToggleEtaCalculator => Target::Feature(features::eta_calc::ID),
        MenuAction::ToggleRedistribution => Target::Feature(features::redistribution::ID),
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
    // 전체 창을 숨긴 동안은 숨김만 푼다 (기존 `toggleDockWindow`: `restoreUserHiddenWindows(); return`).
    if crate::all_windows::hidden(cx) {
        crate::all_windows::reveal(cx);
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

    /// 메뉴를 누를 때 남기는 사용 통계 이름이 기존 앱의 이름(IPC `toggle-*`·트레이 동작에서 온 이름)과 같다.
    #[test]
    fn menu_analytics_names_match_old_app() {
        // 기존 `ipcHandlers.ts`의 toggleHandlers 이름(`-` → `_`)과 직접 보내는 이름
        const OLD: &[&str] = &[
            "toggle_abbreviation",
            "toggle_alarm_history",
            "toggle_boss_settings",
            "toggle_buff_timer",
            "toggle_buffs",
            "toggle_chat_overlay",
            "toggle_click_through",
            "toggle_coefficient_calculator",
            "toggle_contents_checker",
            "toggle_custom_alert",
            "toggle_diary",
            "toggle_discord_alarm",
            "toggle_dock",
            "toggle_equipment_dic",
            "toggle_equipment_simulator",
            "toggle_eta_ranking",
            "toggle_evolution_calculator",
            "toggle_focused_chat",
            "toggle_gallery",
            "toggle_hunting_exp_calculator",
            "toggle_hunting_path_simulator",
            "toggle_lumina_corridor",
            "toggle_magic_stone_calculator",
            "toggle_master_mute",
            "toggle_overlay",
            "toggle_pinned_note",
            "toggle_profiles",
            "toggle_qte_challenge",
            "toggle_relic_calculator",
            "toggle_scam_detector",
            "toggle_shout_history",
            "toggle_sidebar",
            "toggle_siena_aura",
            "toggle_stopwatch",
            "toggle_sword_enhance",
            "toggle_thesis_core_calculator",
            "toggle_trade",
            "toggle_uniform_color",
            "toggle_update_notice",
            "toggle_welcome_guide",
            "toggle_word_alarm",
            "toggle_xp_hud",
            "go_home",
        ];
        for menu in MENUS {
            let command = match menu_target(menu.action) {
                Target::Feature(id) => Command::ToggleFeature(id),
                Target::Command(c) => c,
                Target::Pending => continue,
            };
            let name = command.analytics_name().expect("메뉴는 이름을 남긴다");
            let name = tw_core::analytics::normalize_event_name(&name);
            // TWeak 추가 메뉴는 기존 이름이 없다.
            if tw_core::launcher::TWEAK_ONLY_MENUS.contains(&menu.id) {
                continue;
            }
            assert!(OLD.contains(&name.as_str()), "{} → {name}", menu.id);
        }
    }

    #[test]
    fn flyout_and_sidebar_state() {
        let mut b = LauncherBoard::default();
        let now = Instant::now();
        b.open_flyout("records");
        assert_eq!(b.flyout, Some("records"));
        // 벗어나도 잠깐은 열려 있고, 메뉴 창으로 들어오면 닫지 않는다.
        b.leave_flyout(now);
        assert!(!b.flyout_expired(now) && b.flyout_expired(now + FLYOUT_GRACE));
        b.hold_flyout();
        assert!(!b.flyout_expired(now + FLYOUT_GRACE));
        b.open_flyout("alarms");
        assert_eq!(b.flyout, Some("alarms"));
        b.close_flyout();
        b.leave_flyout(now);
        assert!(!b.flyout_expired(now + FLYOUT_GRACE));
        assert!(b.set_hint(Some((2, "모험 일지".into()))));
        assert!(!b.set_hint(Some((2, "모험 일지".into()))));
        b.open_flyout("records");
        b.toggle_sidebar();
        assert!(b.sidebar_collapsed && b.reopen && b.flyout.is_none() && b.hint.is_none());
        assert_eq!(b.launcher_id(), features::sidebar::ID);
        b.settings.mode = LauncherMode::DockTop;
        assert_eq!(b.launcher_id(), features::dock::ID);
    }

    const OUT: Pointer = Pointer {
        over_launcher: false,
        over_flyout: false,
    };
    const ON_LAUNCHER: Pointer = Pointer {
        over_launcher: true,
        over_flyout: false,
    };
    const ON_FLYOUT: Pointer = Pointer {
        over_launcher: false,
        over_flyout: true,
    };

    /// "나갔다" 신호가 빠져도 커서가 밖에 있으면 메뉴 창·이름 안내가 닫힌다.
    #[test]
    fn pointer_outside_closes_stuck_popups() {
        let mut b = LauncherBoard::default();
        let now = Instant::now();
        b.open_flyout("records");
        b.hover_category("records", true);
        b.hint = Some((2, "모험 일지".into()));
        // 커서가 그 분류 칸이나 메뉴 창 위면 그대로 둔다.
        assert!(!b.watch_pointer(ON_LAUNCHER, now + FLYOUT_GRACE * 4));
        assert!(!b.watch_pointer(ON_FLYOUT, now + FLYOUT_GRACE * 8));
        assert_eq!(b.flyout, Some("records"));
        // 밖으로 나가도 잠깐은 그대로, 잠시 뒤 둘 다 닫는다.
        b.hover_category("records", false);
        assert!(!b.watch_pointer(OUT, now));
        assert!(!b.watch_pointer(OUT, now + FLYOUT_GRACE / 2));
        assert!(b.flyout.is_some() && b.hint.is_some());
        assert!(b.watch_pointer(OUT, now + FLYOUT_GRACE));
        assert!(b.flyout.is_none() && b.hint.is_none());
        // 다시 들어왔다 나가면 기다림을 처음부터 잰다.
        b.open_flyout("alarms");
        assert!(!b.watch_pointer(OUT, now));
        assert!(!b.watch_pointer(ON_FLYOUT, now + FLYOUT_GRACE / 2));
        assert!(!b.watch_pointer(OUT, now + FLYOUT_GRACE));
        assert!(b.flyout.is_some());
        // 이름 안내만 떠 있어도 닫는다.
        b.close_flyout();
        b.hint = Some((5, "설정".into()));
        assert!(!b.watch_pointer(OUT, now));
        assert!(b.watch_pointer(OUT, now + FLYOUT_GRACE));
        assert!(b.hint.is_none());
        // 아무것도 없으면 할 일이 없다.
        assert!(!b.watch_pointer(OUT, now + FLYOUT_GRACE * 9));
    }

    /// 위쪽 Dock: 메뉴 창에서 Dock의 다른 칸으로 옮기면(메뉴 창 "나갔다" 신호가 빠져도) 메뉴 창이 닫힌다.
    /// 기존 CSS `:hover`처럼 그 분류 칸·메뉴 창 위일 때만 열어 두고, 실행 창 안이라고 열어 두지 않는다.
    #[test]
    fn flyout_closes_when_pointer_moves_to_other_launcher_cells() {
        let mut b = LauncherBoard::default();
        let now = Instant::now();
        b.open_flyout("records");
        b.hover_category("records", true);
        b.hover_category("records", false);
        // 메뉴 창으로 들어갔다가 Dock의 다른 칸 위로 (이름 안내가 뜸)
        assert!(!b.watch_pointer(ON_FLYOUT, now));
        assert!(b.set_hint(Some((4, "설정".into()))));
        assert!(!b.watch_pointer(ON_LAUNCHER, now));
        assert!(b.flyout.is_some());
        assert!(b.watch_pointer(ON_LAUNCHER, now + FLYOUT_GRACE));
        assert!(b.flyout.is_none());
        // 이름 안내는 실행 창 위라 그대로
        assert!(b.hint.is_some());
        // 다른 분류 칸으로 옮기면 그 분류는 열어 둔다
        b.open_flyout("alarms");
        b.hover_category("alarms", true);
        assert!(!b.watch_pointer(ON_LAUNCHER, now + FLYOUT_GRACE * 2));
        assert!(!b.watch_pointer(ON_LAUNCHER, now + FLYOUT_GRACE * 4));
        assert_eq!(b.flyout, Some("alarms"));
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
                "eta-calculator-btn",
                "redistribution-btn",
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
                "dungeon-records-btn",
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
