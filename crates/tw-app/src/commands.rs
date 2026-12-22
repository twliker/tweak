//! 사용자 명령. 단축키·트레이·Dock 버튼은 모두 [`Command`]로 바뀌어 여기서 실행된다.

use gpui_kit::*;
use tw_core::HotkeyAction;

use crate::feature::FeatureId;
use crate::features;
use crate::game_model::GameModel;
use crate::window_registry::WindowRegistry;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Command {
    ToggleClickThrough,
    /// 단축키로 마우스 투과 전환: 켜면 게임 창에 초점을 돌려준다 (기존 단축키 `toggleClickThrough`)
    HotkeyClickThrough,
    ToggleFeature(FeatureId),
    OpenFeature(FeatureId),
    /// 경험치 측정 시작·정지 (위젯도 함께 보이기·숨기기)
    ToggleXpSession,
    ResetXpSession,
    /// 버프 타이머 HUD 숨기기·보이기
    ToggleBuffHud,
    ClearAllBuffs,
    /// 어벤던로드 HUD 보이기·숨기기
    ToggleAbandonedHud,
    /// 오늘 요약 접힘 → 펼침 → 숨김
    CycleTodaySummary,
    /// 채팅 메인 창 보이기·숨기기 (보조 창도 함께)
    ToggleChatOverlay,
    /// 시간 측정 시작·종료 (지금 프로필)
    ToggleStopwatch,
    /// 전체 음소거 켜기·끄기
    ToggleMasterMute,
    /// 브라우저 오버레이를 홈 주소로 연다
    BrowserHome,
    /// Dock 숨기기·보이기 (Dock 방식일 때만)
    ToggleDock,
    /// 전체 창 숨기기·복원
    ToggleAllWindows,
    /// 실행 메뉴 하나 (트레이)
    Menu(tw_core::launcher::MenuAction),
    /// 트레이 아이콘 두 번 클릭·두 번째 실행: 숨긴 창을 복원하고, 게임이 있으면 실행 창을 보인다
    /// (기존 `tray.on('double-click')`·`second-instance`)
    ShowApp,
    Quit,
}

impl From<HotkeyAction> for Command {
    fn from(action: HotkeyAction) -> Self {
        match action {
            HotkeyAction::ToggleClickThrough => Command::HotkeyClickThrough,
            HotkeyAction::ToggleDock => Command::ToggleDock,
            HotkeyAction::ToggleXpSession => Command::ToggleXpSession,
            HotkeyAction::ResetXpSession => Command::ResetXpSession,
            HotkeyAction::ToggleBuffHud => Command::ToggleBuffHud,
            HotkeyAction::ClearAllBuffs => Command::ClearAllBuffs,
            HotkeyAction::ToggleAbandonedHud => Command::ToggleAbandonedHud,
            HotkeyAction::ToggleTodaySummaryHud => Command::CycleTodaySummary,
            HotkeyAction::ToggleChatOverlay => Command::ToggleChatOverlay,
            HotkeyAction::ToggleStopwatch => Command::ToggleStopwatch,
            HotkeyAction::ToggleContentsChecker => Command::ToggleFeature(features::checklist::ID),
            HotkeyAction::ToggleAllWindows => Command::ToggleAllWindows,
        }
    }
}

/// 종료 요청 표시. 플랫폼 pump가 보고 z-order 해제·hook 해제 뒤 앱을 끝낸다.
pub struct QuitRequested;
impl Global for QuitRequested {}

/// 설치 프로그램이 꺼 달라고 했다. 트레이의 종료처럼 저장하지 않은 입력이 있으면 먼저 묻는다.
/// 받아 둔 업데이트는 끝낼 때 설치하지 않는다 (지금 켠 설치 프로그램과 겹친다).
pub fn quit_for_installer(cx: &mut App) {
    crate::exit_guard::request(
        tw_core::exit_guard::Purpose::Quit,
        |cx| {
            crate::updater::forget_pending_install(cx);
            cx.set_global(QuitRequested);
        },
        cx,
    );
}

/// 이름이 바뀐 창의 기존 사용 통계 이름 (기존 IPC `toggle-overlay`·`toggle-xp-hud`… 에서 온 이름)
fn legacy_event_key(id: &str) -> &str {
    match id {
        "browser-overlay" => "overlay",
        "xp-detail" => "xp_hud",
        "hunting-path" => "hunting_path_simulator",
        "uniformColor" => "uniform_color",
        "swordEnhance" => "sword_enhance",
        other => other,
    }
}

impl Command {
    /// 사용 통계 이벤트 이름 (기존 이름을 따른다)
    pub fn analytics_name(&self) -> Option<String> {
        Some(match self {
            Command::ToggleClickThrough | Command::HotkeyClickThrough => {
                "toggle_click_through".into()
            }
            Command::ToggleFeature(id) | Command::OpenFeature(id) => {
                format!("toggle_{}", legacy_event_key(id.0))
            }
            Command::ToggleXpSession => "toggle_xp_session".into(),
            Command::ResetXpSession => "reset_xp_session".into(),
            Command::ToggleBuffHud => "toggle_buff_hud".into(),
            Command::ClearAllBuffs => "clear_all_buffs".into(),
            Command::ToggleAbandonedHud => "toggle_abandoned_hud".into(),
            Command::CycleTodaySummary => "cycle_today_summary_hud".into(),
            Command::ToggleChatOverlay => "toggle_chat_overlay".into(),
            Command::ToggleStopwatch => "toggle_stopwatch".into(),
            Command::ToggleMasterMute => "toggle_master_mute".into(),
            Command::BrowserHome => "go_home".into(),
            Command::ToggleDock => "toggle_dock".into(),
            // 기존: 전체 창 숨기기(단축키·트레이)는 남기지 않고, 트레이 두 번 클릭은 사이드바를 보일 때만
            // `toggle_sidebar`를 남긴다(아래 `execute`). 두 번째 실행도 남기지 않는다.
            Command::ToggleAllWindows | Command::ShowApp => return None,
            Command::Menu(_) | Command::Quit => return None,
        })
    }
}

/// 사용자가 내린 명령을 실행한다 (사용 통계에 남긴다).
pub fn run(command: Command, cx: &mut App) {
    if let Some(name) = command.analytics_name() {
        crate::analytics::event(&name, cx);
    }
    execute(command, cx);
}

/// 앱이 스스로 하는 명령 (켤 때 창 열기 등, 통계에 남기지 않는다)
pub fn execute(command: Command, cx: &mut App) {
    let result = match command {
        Command::ToggleClickThrough => {
            toggle_click_through(cx);
            Ok(())
        }
        Command::HotkeyClickThrough => {
            toggle_click_through(cx);
            // 투과를 켜면 바로 게임을 조작할 수 있게 게임 창에 초점을 준다 (기존 `FOCUS_DELAY_MS` 50ms 뒤).
            if GameModel::global(cx).read(cx).click_through {
                crate::tool_window::schedule_game_focus(std::time::Duration::from_millis(50), cx);
            }
            Ok(())
        }
        Command::ToggleFeature(id) => WindowRegistry::toggle(id, cx),
        Command::OpenFeature(id) => WindowRegistry::open(id, cx),
        Command::ToggleXpSession => toggle_xp(cx),
        Command::ResetXpSession => {
            crate::recording::xp_command(crate::recording::XpCommand::Reset, cx)
                .map(|_| ())
                .map_err(|e| anyhow::anyhow!(e))
        }
        Command::ToggleBuffHud => {
            crate::recording::toggle_buff_hud(cx);
            Ok(())
        }
        Command::ClearAllBuffs => {
            crate::recording::buff_command(crate::recording::BuffCommand::ClearAll, cx)
                .map_err(|e| anyhow::anyhow!(e))
        }
        Command::ToggleAbandonedHud => {
            crate::recording::toggle_abandoned_hud(cx).map_err(|e| anyhow::anyhow!(e))
        }
        Command::CycleTodaySummary => {
            crate::recording::cycle_today_summary(cx);
            Ok(())
        }
        Command::ToggleStopwatch => features::stopwatch::toggle(cx).map_err(|e| anyhow::anyhow!(e)),
        Command::ToggleChatOverlay => {
            crate::recording::toggle_chat_overlay(cx);
            Ok(())
        }
        Command::ToggleMasterMute => {
            crate::launcher_board::toggle_master_mute(cx);
            Ok(())
        }
        Command::BrowserHome => {
            features::browser_overlay::go_home(cx);
            Ok(())
        }
        Command::ToggleDock => {
            crate::launcher_board::toggle_dock(cx);
            Ok(())
        }
        Command::ToggleAllWindows => {
            crate::all_windows::toggle(cx);
            Ok(())
        }
        Command::ShowApp => {
            if crate::all_windows::hidden(cx) {
                crate::all_windows::reveal(cx);
            } else if crate::game_model::GameModel::global(cx)
                .read(cx)
                .game
                .is_some()
            {
                crate::analytics::event("toggle_sidebar", cx);
                crate::features::sync_overlays(cx);
            }
            Ok(())
        }
        Command::Menu(action) => {
            crate::launcher_board::run_menu(action, cx);
            Ok(())
        }
        Command::Quit => {
            crate::exit_guard::request(
                tw_core::exit_guard::Purpose::Quit,
                |cx| cx.set_global(QuitRequested),
                cx,
            );
            Ok(())
        }
    };
    if let Err(e) = result {
        eprintln!("[command] {command:?} 실패: {e:#}");
    }
}

/// 기존 단축키(Ctrl+Shift+Z) 계약: 측정을 시작하면 위젯을 보이고, 멈추면 숨긴다.
fn toggle_xp(cx: &mut App) -> Result<()> {
    let active = crate::recording::xp_command(crate::recording::XpCommand::Toggle, cx)
        .map_err(|e| anyhow::anyhow!(e))?;
    features::xp_widget::set_shown(active, cx).map_err(|e| anyhow::anyhow!(e))
}

fn toggle_click_through(cx: &mut App) {
    // 창 스타일이 바뀌면 순서를 바로 다시 맞춘다 (기존 클릭 투과 전환 뒤 재정렬).
    crate::zorder_windows::request();
    let model = GameModel::global(cx);
    let enabled = !model.read(cx).click_through;
    for entry in cx.global::<WindowRegistry>().overlays() {
        if entry.follows_click_through {
            entry.window.set_click_through(enabled);
        }
    }
    model.update(cx, |m, cx| {
        m.click_through = enabled;
        cx.notify();
    });
    // 다음에 켤 때도 그대로 (기존 `chatOverlayClickThrough`).
    let _ = crate::device_settings::DeviceSettings::set(
        cx,
        tw_store::chat_look::CLICK_THROUGH_KEY,
        Some(serde_json::Value::Bool(enabled)),
    );
}

/// 앱 시작 때 저장한 마우스 통과를 되살린다 (없으면 통과).
pub fn restore_click_through(cx: &mut App) {
    let on =
        crate::device_settings::DeviceSettings::get(cx, tw_store::chat_look::CLICK_THROUGH_KEY)
            .and_then(|v| v.as_bool())
            .unwrap_or(true);
    GameModel::global(cx).update(cx, |m, _| m.click_through = on);
}
