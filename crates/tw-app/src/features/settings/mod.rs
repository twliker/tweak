//! 환경 설정 창 (기존 TW-Overlay 설정 창의 묶음 구성).
//!
//! 기능 계약
//! - 왼쪽 묶음(런처·소리, HUD, 알림, 채팅, 채팅 로그, 단축키, 데이터, 최적화, 앱 정보)을 고르면 오른쪽에 그 설정을 보인다.
//! - 항목은 [`schema::FIELDS`] 표로 정한다. 켜기·끄기, 숫자(한 칸씩 올리고 내림, 범위 안), 고르기,
//!   알림음(기본 목록·커스텀 알림음·소리 없음 중 고르고 짝인 음량으로 미리듣기) 네 가지다.
//!   값을 바꾸면 바로 저장하고 바로 쓴다. 따로 "저장" 단추는 없다.
//! - 저장 위치: 이 PC 설정은 `device-config.json`([`crate::device_settings`]), 프로필 설정은 지금 프로필
//!   ([`crate::settings_source`]). 프로필 설정 묶음은 어느 프로필에 저장하는지 보이고, 프로필을 고르기 전이면 바꿀 수 없다.
//! - 묶음마다 "기본값으로"는 그 묶음의 표 항목만 기본값으로 돌린다.
//! - 채팅: 창 켜기·글꼴·크기·불투명도·색·간단 표시·에타 색([`chat_look`]), 상단 기본 탭·통합 탭 채널·사용자 정의 탭·제외 필터 편집 ([`chat_lists`]).
//! - 채팅 로그 폴더: 경로를 적고 "적용"하면 있는 폴더인지 확인해 저장한다. 다음에 TWeak을 켤 때부터 읽는다.
//!   "기본 위치로"는 기본 설치 위치(`C:\Nexon\TalesWeaver\ChatLog`)로 돌린다.
//! - 채팅 로그: 득템 키워드([`loot_keywords`], 지금 프로필)와 외치기 키워드([`shout_keywords`], 공통 설정) 편집.
//! - 단축키 변경: "변경"을 누르면 다음 키 입력을 새 단축키로 받는다. Esc는 취소다.
//!   받는 동안에는 전역 단축키를 잠시 모두 해제한다. 등록된 단축키는 창보다 먼저 가로채여서
//!   지금 쓰는 조합을 다시 입력할 수 없기 때문이다. 끝나면(성공·취소·창 닫기) 다시 등록한다.
//!   Ctrl 또는 Alt가 없는 조합, 영문자·숫자가 아닌 키, 다른 동작과 겹치는 조합은 받지 않고
//!   이유를 보여 준 뒤 계속 입력을 기다린다(`tw_core::rebind`). 저장은 `AppSettings::update`가 바로 한다.
//! - 데이터: 기존 TW-Overlay 데이터 가져오기·프로필 관리 창 열기, 오버레이 위치 초기화, 이 PC 설정을 어디서 시작했는지.
//!   배치·외관·알림을 파일로 주고받는 "선택한 설정 공유"([`share`]). Google 동기화 연결과 확인할 변경([`cloud`]).
//! - 알림: 필드·콘텐츠 알림과 보스 기믹(에토스·제2사도·로카고스)의 켜기·알림음·음량, 에토스 화살표 모양과
//!   "화면 미리보기". HUD: 경험의 정수·효율 하락·버프 알림음과 음량.
//! - 소리: 게임이 꺼져도 알림 받기, 숙제·계산기 효과음 볼륨(음소거 단추), 커스텀 알림음 관리([`sounds`]). 앱 동작: 윈도우 시작 시 실행.

pub mod chat_lists;
pub mod chat_look;
mod cloud;
mod fast_ping;
pub mod game_alarms;
mod history_sync;
mod hud_position;
mod launcher_menus;
pub mod loot_keywords;
mod nav;
mod notification_position;
pub mod pages;
mod profile_value;
mod quick_slots;
pub mod schema;
pub mod search;
pub mod share;
pub mod shout_keywords;
mod sounds;
mod today_summary;
mod view;

#[cfg(test)]
pub(in crate::features) mod tests;

use std::path::PathBuf;
use std::rc::Rc;

use gpui_kit::component::input::InputState;
use gpui_kit::*;
use serde_json::{Map, Value};
use tw_core::{BindingError, HotkeyAction, KeyChord, rebind};

use pages::{Block, Card, Place};
use schema::{Field, Scope};

use crate::app_settings::AppSettings;
use crate::commands::{self, Command};
use crate::device_settings::DeviceSettings;
use crate::exit_guard::DraftHolder;
use crate::feature::{Feature, FeatureId};
use crate::settings_source::{self, ProfileSettings, SettingsSource};
use tw_core::exit_guard::DraftState;

pub const ID: FeatureId = FeatureId("settings");
/// 설정 표 밖의 카드 중 바로 찾아갈 수 있는 것의 제목
/// 게임 오버레이 표시 묶음
pub const LOG_FOLDER_SECTION: &str = "채팅 로그 폴더";
pub const LOOT_SECTION: &str = "득템 알림 및 모험일지 기록 키워드";
pub const SHOUT_SECTION: &str = "인게임 외치기(Shout) 알림 키워드";
pub const NOTIFICATION_SECTION: &str = "알림 마우스 드래그 위치 설정";
pub const HUD_POSITION_SECTION: &str = "HUD 마우스 드래그 위치 설정";
pub const TODAY_SECTION: &str = "오늘의 요약 HUD 세부 설정";
pub const BROWSER_SECTION: &str = "브라우저 기본 설정";
pub const HUD_LIST_SECTION: &str = "오버레이 HUD 컴포넌트 목록";

/// 채팅 로그 폴더 상태 띠 (기존 `#settings-chatlog-status-badge`): 문구와 색(초록·주황·빨강).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogStatus {
    pub text: String,
    pub tone: LogTone,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogTone {
    Ok,
    Warn,
    Error,
}

/// 폴더 상태를 기존 문구로 (`validateSettingsChatLogPath`). `saved`는 저장된 폴더와 같은지.
pub fn log_status(dir: &str, saved: bool) -> LogStatus {
    use crate::chat_log_status::{FolderCheck, check_folder};
    if dir.trim().is_empty() {
        return LogStatus {
            text: "로그 폴더가 설정되지 않았습니다. [폴더 선택]을 눌러주세요.".into(),
            tone: LogTone::Error,
        };
    }
    let path = std::path::Path::new(dir.trim());
    match check_folder(path) {
        FolderCheck::Found(n) => {
            let latest = std::fs::read_dir(path)
                .ok()
                .and_then(|entries| {
                    entries
                        .flatten()
                        .map(|e| e.file_name().to_string_lossy().into_owned())
                        .filter(|n| n.starts_with("TWChatLog_") && n.ends_with(".html"))
                        .max()
                })
                .unwrap_or_else(|| "확인됨".into());
            LogStatus {
                text: format!(
                    "{} — 테일즈위버 로그 파일 {n}개 발견 (최신: {latest})",
                    if saved {
                        "정상 연동 완료"
                    } else {
                        "로그 파일 확인 완료"
                    }
                ),
                tone: LogTone::Ok,
            }
        }
        FolderCheck::Problem(text) => LogStatus {
            text,
            tone: LogTone::Warn,
        },
    }
}
pub const SHARE_SECTION: &str = "선택한 설정 공유";
/// 소리 묶음 (설정 표의 묶음 이름)
pub const SOUND_SECTION: &str = "기능별 음량";
pub const CLOUD_SECTION: &str = "Google 동기화";
/// 기본 채팅 로그 위치 (기존 앱과 같다)
pub const DEFAULT_LOG_DIR: &str = r"C:\Nexon\TalesWeaver\ChatLog";

pub struct SettingsPanel;

impl Feature for SettingsPanel {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "환경 설정"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(160.), px(120.)),
                size: size(px(1100.), px(720.)),
            })),
            titlebar: crate::window_frame::titlebar("TWeak 환경 설정"),
            window_min_size: Some(size(px(800.), px(600.))),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            // 입력을 받는 중에 창을 닫아도 단축키가 다시 등록되게 한다.
            window.on_window_should_close(cx, |_, cx| {
                AppSettings::set_capturing_hotkey(cx, false);
                true
            });
            cx.new(|cx| SettingsView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 보급품 발판 안내 켜기 항목
const SUPPLY_KEY: &str = "supplyHelperEnabled";

pub struct SettingsView {
    focus: FocusHandle,
    /// 보고 있는 묶음과 쪽
    pub place: Place,
    /// 왼쪽 메뉴의 스크롤
    pub nav_scroll: ScrollHandle,
    pub capturing: Option<HotkeyAction>,
    /// 상태 문구 (문구, 오류인가)
    pub message: Option<(SharedString, bool)>,
    /// "발판 안내 저장" 옆 상태 (`Some(true)` 저장함, `Some(false)` 실패). 값을 바꾸면 지운다.
    pub supply_saved: Option<bool>,
    source: Option<Rc<dyn SettingsSource>>,
    /// 지금 프로필 (읽지 못했으면 오류 문구)
    pub profile: Result<Option<ProfileSettings>, String>,
    pub log_path: Entity<InputState>,
    /// "실행 중인 게임에서 찾기" 결과 문구
    pub log_find: Option<SharedString>,
    /// 마지막으로 확인한 폴더와 그 상태 (그릴 때마다 폴더를 읽지 않게)
    pub log_status: std::cell::RefCell<Option<(String, LogStatus)>>,
    /// 브라우저 오버레이 홈 주소
    pub home_url: Entity<InputState>,
    /// 게임 종료 안내 문구
    pub exit_message: Entity<InputState>,
    /// 복구할 백업 (확인 대기)
    /// 복구 확인을 묻는 중 (기존 `handleRestore`: 먼저 묻고 파일을 고른다)
    pub restore_asking: bool,
    /// 파일 고르기 창을 기다리는 일
    file_task: Option<Task<()>>,
    data_dir: Option<PathBuf>,
    /// 정보 탭 로고를 이어 누른 횟수 (7번이면 젤리삐 비)
    pub logo_clicks: tw_core::effects::LogoClicks,
    /// 본문 스크롤 (기능별 상세 설정에서 묶음으로 옮길 때)
    pub scroll: ScrollHandle,
    /// 깜빡일 설정 묶음과 다음 그리기 때 옮겨 갈 묶음
    pub flash: crate::highlight::Flash,
    pub flash_section: Option<&'static str>,
    pub pending_scroll: Option<&'static str>,
    /// 음소거 전 크기
    pub muted: std::collections::HashMap<&'static str, u8>,
    /// 커스텀 알림음: 이름 바꾸는 중 (파일, 입력), 삭제 확인을 기다리는 파일, 결과 문구
    pub sound_rename: Option<(String, Entity<InputState>)>,
    pub sound_delete: Option<String>,
    pub sound_message: Option<(SharedString, bool)>,
    /// 채팅 › 탭·채널·제외 필터 편집
    pub chat_lists: Entity<chat_lists::ChatListsEditor>,
    /// 채팅 › 창 모양 편집
    pub chat_look: Entity<chat_look::ChatLookEditor>,
    /// 채팅 로그 › 득템·외치기 키워드, 데이터 › 설정 공유
    pub loot: Entity<loot_keywords::LootKeywordsEditor>,
    pub shout: Entity<shout_keywords::ShoutKeywordsEditor>,
    pub share: Entity<share::ShareEditor>,
    pub fast_ping: Entity<fast_ping::FastPingCard>,
    /// 채팅 로그 › 과거 로그 동기화
    pub history_sync: Entity<history_sync::HistorySyncCard>,
    pub cloud: Entity<cloud::CloudSyncCard>,
    pub today: Entity<today_summary::TodaySummaryEditor>,
    /// 도전과제 완료 알림 자리
    pub quest_position: Entity<game_alarms::QuestPositionEditor>,
    /// 접어 둔 기믹 묶음
    pub collapsed: std::collections::HashSet<&'static str>,
    slots: Entity<quick_slots::QuickSlotsEditor>,
    /// 빠른 검색 칸
    pub search: Entity<InputState>,
    /// ↑·↓로 고른 검색 결과 (기존 `_selectedSearchIndex`)
    pub search_cursor: Option<usize>,
    pub search_scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

/// 환경 설정을 열고 Google 동기화를 보인다 (실행 창·숙제 창의 동기화 표시, 다시 로그인 알림).
pub fn open_cloud_sync(cx: &mut App) {
    open_section(CLOUD_SECTION, "data:google-sync", cx);
}

/// 환경 설정의 과거 로그 복원 쪽을 연다 (TWeak이 꺼져 있던 날의 로그 안내).
pub fn open_log_restore(cx: &mut App) {
    open_page("log-restore", "log-restore", cx);
}

/// 환경 설정을 열고 소리 묶음을 보인다 (숙제 창의 소리 설정 단추).
pub fn open_sounds(cx: &mut App) {
    open_section(SOUND_SECTION, "sound", cx);
}

/// 다른 창에서 환경 설정의 한 탭을 열었다 (기존 `toggle-settings`에 `tabId`를 준 경우: `toggle_settings_<tabId>`).
/// `tab`은 기존 앱의 탭 이름이다.
fn track_tab(tab: &'static str, cx: &mut App) {
    let mut params = serde_json::Map::new();
    params.insert("tabId".into(), tab.into());
    crate::analytics::track(&format!("toggle_settings_{tab}"), params, cx);
}

/// 환경 설정을 열고 그 쪽(`pages`의 ID)을 보인다. `tab`은 사용 통계에 남길 기존 탭 이름.
pub fn open_page(page: &'static str, tab: &'static str, cx: &mut App) {
    let Some(place) = pages::find(page) else {
        return;
    };
    track_tab(tab, cx);
    cx.defer(move |cx| {
        let result = crate::window_registry::WindowRegistry::open_with::<SettingsView>(
            ID,
            cx,
            move |v, _, cx| v.select_page(place, cx),
        );
        if let Err(e) = result {
            eprintln!("[설정] 환경 설정을 열지 못했습니다: {e:#}");
        }
    });
}

/// 환경 설정의 HUD 위치 쪽을 연다. 기존 `toggleSettings('display:game-overlay')`·`('hud-position')`는
/// 모두 이 쪽(`SETTINGS_ROUTE_ALIASES`의 `'display:game-overlay': 'hud-position'`)으로 갔다.
pub fn open_hud_position(tab: &'static str, cx: &mut App) {
    open_page("hud-position", tab, cx);
}

/// 환경 설정을 열고 그 조각이 있는 쪽을 보인다. `tab`은 사용 통계에 남길 기존 탭 이름.
pub fn open_section(section: &'static str, tab: &'static str, cx: &mut App) {
    track_tab(tab, cx);
    // 부른 화면을 그리는 중일 수 있어 지금 일이 끝난 다음에 연다.
    cx.defer(move |cx| {
        let result = crate::window_registry::WindowRegistry::open_with::<SettingsView>(
            ID,
            cx,
            move |v, _, cx| v.jump(Jump::Section(section), cx),
        );
        if let Err(e) = result {
            eprintln!("[설정] 환경 설정을 열지 못했습니다: {e:#}");
        }
    });
}

/// "기능별 상세 설정" 바로가기가 하는 일
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Jump {
    /// 필드보스 알림 창을 열고 공통 설정 칸을 깜빡인다
    BossSettings,
    /// 지정 단어 알림 창을 열고 알림음 칸을 깜빡인다
    WordAlarm,
    /// 사용자 지정 알림 창을 연다
    CustomAlert,
    /// Discord 알림 창을 연다
    DiscordAlarm,
    /// 사기꾼 탐지 창을 연다
    ScamDetector,
    /// 이 창의 쪽으로 옮겨 그 설정 묶음을 깜빡인다
    Section(&'static str),
    BuffTimer,
    XpHud,
}

pub struct Shortcut {
    pub key: &'static str,
    pub icon: &'static str,
    pub color: u32,
    pub title: &'static str,
    pub detail: &'static str,
    pub jump: Jump,
}

/// 기존 설정 "기능별 상세 설정"
pub const SHORTCUTS: [Shortcut; 8] = [
    Shortcut {
        key: "boss",
        icon: "alarm-clock",
        color: crate::theme::tw::RED_400,
        title: "필드보스 알림 설정",
        detail: "각 필드 보스 출현 알림음 변경",
        jump: Jump::BossSettings,
    },
    Shortcut {
        key: "word",
        icon: "bell-ring",
        color: crate::theme::tw::INDIGO_400,
        title: "지정 단어 알림 설정",
        detail: "채팅 키워드 감지 알림음 변경",
        jump: Jump::WordAlarm,
    },
    Shortcut {
        key: "custom",
        icon: "megaphone",
        color: crate::theme::tw::PINK_400,
        title: "커스텀 알림",
        detail: "시간별/매일 반복 알림음 변경",
        jump: Jump::CustomAlert,
    },
    Shortcut {
        key: "buff",
        icon: "timer",
        color: crate::theme::tw::ORANGE_400,
        title: "버프 타이머 알림",
        detail: "버프 경고 시간 및 알림음 변경",
        jump: Jump::BuffTimer,
    },
    Shortcut {
        key: "xp",
        icon: "trending-up",
        color: crate::theme::tw::BLUE_400,
        title: "경험치 HUD 설정",
        detail: "HUD와 경험의 정수 알림 설정",
        jump: Jump::XpHud,
    },
    Shortcut {
        key: "gimmick",
        icon: "shield-alert",
        color: crate::theme::tw::ROSE_400,
        title: "게임 진행 알림",
        detail: "보스 기믹·어벤던로드·도전과제 등 알림음 변경",
        jump: Jump::Section(game_alarms::GIMMICK_SECTION),
    },
    Shortcut {
        key: "discord",
        icon: "send",
        color: crate::theme::tw::CYAN_400,
        title: "Discord 알림",
        detail: "웹훅과 채팅 감지 규칙 설정",
        jump: Jump::DiscordAlarm,
    },
    Shortcut {
        key: "scam",
        icon: "shield-alert",
        color: crate::theme::tw::RED_400,
        title: "사기 의심 알림",
        detail: "탐지 엔진과 경고음 설정",
        jump: Jump::ScamDetector,
    },
];

impl SettingsView {
    /// 앱 정보의 문서 창 (사용 가이드·업데이트 안내)
    pub fn open_doc(&mut self, id: crate::feature::FeatureId, cx: &mut Context<Self>) {
        if let Err(e) = crate::window_registry::WindowRegistry::open(id, cx) {
            self.message = Some((format!("창을 열지 못했습니다. {e}").into(), true));
            cx.notify();
        }
    }

    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        crate::exit_guard::watch(ID, "환경 설정", cx);
        let current = DeviceSettings::values(cx)
            .get("chatLogPath")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        let log_path = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("채팅 로그 폴더를 찾아주세요");
            s.set_value(current, window, cx);
            s
        });
        let saved_exit = DeviceSettings::get(cx, tw_core::game_exit::MESSAGE_KEY)
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        let exit_message = cx.new(|cx| {
            let mut s = InputState::new(window, cx)
                .placeholder("예: 일일퀘스트 했나요? 거래게시판 확인했나요?");
            s.set_value(saved_exit, window, cx);
            s
        });
        let home = crate::features::browser_overlay::config(cx).home_url;
        let home_url = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("https://...");
            s.set_value(home, window, cx);
            s
        });
        let chat_lists = cx.new(|cx| chat_lists::ChatListsEditor::new(window, cx));
        let chat_look = cx.new(|cx| chat_look::ChatLookEditor::new(window, cx));
        let loot = cx.new(|cx| loot_keywords::LootKeywordsEditor::new(window, cx));
        let shout = cx.new(|cx| shout_keywords::ShoutKeywordsEditor::new(window, cx));
        let share = cx.new(|_| share::ShareEditor::new());
        let fast_ping = cx.new(|_| fast_ping::FastPingCard::default());
        let history_sync = cx.new(history_sync::HistorySyncCard::new);
        let cloud = cx.new(cloud::CloudSyncCard::new);
        let today = cx.new(|cx| today_summary::TodaySummaryEditor::new(window, cx));
        let quest_position = cx.new(|cx| game_alarms::QuestPositionEditor::new(window, cx));
        let notifications = crate::notification_edit::EditBoard::global(cx);
        let huds = crate::hud_edit::HudBoard::global(cx);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("설정 검색"));
        let mut subscriptions = vec![
            cx.subscribe_in(
                &search,
                window,
                |this, _, e: &gpui_kit::component::input::InputEvent, window, cx| match e {
                    gpui_kit::component::input::InputEvent::PressEnter { .. } => {
                        let query = this.search.read(cx).value().to_string();
                        let results = search::search(&query);
                        let at = this
                            .search_cursor
                            .filter(|i| *i < results.len())
                            .unwrap_or(0);
                        if let Some(pick) = results.into_iter().nth(at) {
                            this.go_search(pick.target, window, cx);
                        }
                    }
                    gpui_kit::component::input::InputEvent::Change => {
                        this.search_cursor = None;
                        cx.notify();
                    }
                    _ => {}
                },
            ),
            cx.observe(&notifications, |_, _, cx| cx.notify()),
            cx.observe(&huds, |_, _, cx| cx.notify()),
            // 창을 닫으면 위치 편집도 취소한다 (기존 `beforeunload`의 `stopHudEditMode(false)`).
            cx.on_release(|_, cx| {
                crate::notification_edit::cancel(cx);
                crate::hud_edit::cancel(cx);
            }),
            cx.observe_global::<AppSettings>(|_, cx| cx.notify()),
            cx.observe_global::<DeviceSettings>(|_, cx| cx.notify()),
        ];
        {
            // 검색 칸의 ↑·↓·Esc는 입력 칸이 먼저 쓰기 전에 가로챈다.
            let view = cx.weak_entity();
            let here = window.window_handle().window_id();
            subscriptions.push(App::intercept_keystrokes(cx, move |e, window, cx| {
                let key = &e.keystroke;
                if window.window_handle().window_id() != here
                    || key.modifiers.modified()
                    || !matches!(key.key.as_str(), "up" | "down" | "escape")
                {
                    return;
                }
                let _ = view.update(cx, |this, cx| {
                    let focused = this.search.read(cx).focus_handle(cx).is_focused(window);
                    if focused && this.search_key(&key.key, window, cx) {
                        cx.stop_propagation();
                    }
                });
            }));
        }
        if let Some(updater) = crate::updater::Updater::try_global(cx) {
            subscriptions.push(cx.observe(&updater, |_, _, cx| cx.notify()));
        }
        subscriptions.push(crate::profile_applied::watch(
            window,
            cx,
            |this, _, _, cx| this.reload_profile(cx),
        ));
        // 프로필을 바꾸면 그 프로필의 설정을 다시 읽는다.
        if let Some(h) = cx.try_global::<crate::recording::RecordingModelHandle>() {
            let model = h.0.clone();
            subscriptions.push(cx.observe(&model, |this, model, cx| {
                let active = model.read(cx).active.clone();
                let shown = this.current_profile().map(|p| p.id.clone());
                if active != shown {
                    this.reload_profile(cx);
                }
            }));
        }
        let scroll = ScrollHandle::new();
        let mut view = Self {
            focus: cx.focus_handle(),
            place: pages::first(),
            nav_scroll: ScrollHandle::new(),
            capturing: None,
            message: None,
            supply_saved: None,
            source: settings_source::page_source(cx),
            profile: Ok(None),
            log_path,
            log_find: None,
            log_status: Default::default(),
            home_url,
            exit_message,
            restore_asking: false,
            file_task: None,
            data_dir: crate::import_host::host(cx).map(|h| h.data_dir()),
            logo_clicks: Default::default(),
            scroll: scroll.clone(),
            flash: Default::default(),
            flash_section: None,
            pending_scroll: None,
            muted: Default::default(),
            sound_rename: None,
            sound_delete: None,
            sound_message: None,
            chat_lists,
            chat_look,
            loot,
            shout,
            share,
            fast_ping,
            history_sync,
            cloud,
            today,
            quest_position,
            collapsed: Default::default(),
            slots: cx.new(|cx| quick_slots::QuickSlotsEditor::new(scroll, window, cx)),
            search,
            search_cursor: None,
            search_scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        view.reload_profile(cx);
        view
    }

    pub fn current_profile(&self) -> Option<&ProfileSettings> {
        self.profile.as_ref().ok().and_then(Option::as_ref)
    }

    pub fn reload_profile(&mut self, cx: &mut Context<Self>) {
        self.profile = match &self.source {
            Some(s) => s.current(cx),
            None => Ok(None),
        };
        self.loot.update(cx, |e, cx| e.reload(cx));
        self.shout.update(cx, |e, cx| e.reload(cx));
        let id = self.current_profile().map(|p| p.id.clone());
        self.share.update(cx, |e, cx| e.profile_changed(id, cx));
        cx.notify();
    }

    /// "기능별 상세 설정" 바로가기 (기존 `openAndHighlight`·`jumpToGimmickSettings`)
    pub fn jump(&mut self, jump: Jump, cx: &mut Context<Self>) {
        use crate::window_registry::WindowRegistry;
        let result = match jump {
            Jump::BossSettings => WindowRegistry::open_with::<super::field_boss::FieldBossView>(
                super::field_boss::ID,
                cx,
                |v, _, cx| v.highlight(cx),
            ),
            Jump::WordAlarm => WindowRegistry::open_with::<super::word_alarm::WordAlarmView>(
                super::word_alarm::ID,
                cx,
                |v, _, cx| v.highlight(cx),
            ),
            Jump::BuffTimer => WindowRegistry::open_with::<super::buff_timer::BuffTimerView>(
                super::buff_timer::ID,
                cx,
                |v, _, cx| v.highlight(cx),
            ),
            Jump::XpHud => WindowRegistry::open_with::<super::xp_detail::XpDetailView>(
                super::xp_detail::ID,
                cx,
                |v, _, cx| v.highlight(cx),
            ),
            Jump::CustomAlert => WindowRegistry::open(super::custom_alert::ID, cx),
            Jump::DiscordAlarm => WindowRegistry::open(super::discord_alarm::ID, cx),
            Jump::ScamDetector => WindowRegistry::open(super::scam_detector::ID, cx),
            Jump::Section(section) => {
                if let Some(place) = pages::with_section(section) {
                    self.select_page(place, cx);
                }
                self.flash_section = Some(section);
                self.pending_scroll = Some(section);
                self.flash.start();
                cx.notify();
                Ok(())
            }
        };
        if let Err(e) = result {
            self.message = Some((format!("창을 열지 못했습니다. {e}").into(), true));
            cx.notify();
        }
    }

    /// 검색 결과로 간다. 검색 칸은 비운다.
    pub fn go_search(
        &mut self,
        target: search::Target,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            search::Target::Jump(j) => self.jump(j, cx),
            search::Target::Page(id) => {
                if let Some(place) = pages::find(id) {
                    self.select_page(place, cx);
                }
            }
            search::Target::Feature(id) => {
                if let Err(e) = crate::window_registry::WindowRegistry::open(id, cx) {
                    self.message = Some((format!("창을 열지 못했습니다. {e}").into(), true));
                }
            }
        }
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
        self.search_cursor = None;
        cx.notify();
    }

    /// 검색 칸에 초점이 있을 때 ↑·↓는 결과를 고르고(끝에서 반대 끝으로), Esc는 검색을 지우고 초점을 뺀다.
    /// 창은 닫지 않는다 (기존 `settings-quick-search` keydown).
    fn search_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if key == "escape" {
            self.search.update(cx, |s, cx| s.set_value("", window, cx));
            self.search_cursor = None;
            // 입력 칸 초점만 빼고 창은 계속 키를 받는다 (다음 Esc는 창을 닫는다)
            window.focus(&self.focus, cx);
            cx.notify();
            return true;
        }
        let query = self.search.read(cx).value().to_string();
        let count = search::search(&query).len();
        if count > 0 {
            let at = match (self.search_cursor, key == "down") {
                (None, true) => 0,
                (Some(i), true) => (i + 1) % count,
                (None | Some(0), false) => count - 1,
                (Some(i), false) => (i - 1).min(count - 1),
            };
            self.search_cursor = Some(at);
            self.search_scroll.scroll_to_item(at);
            cx.notify();
        }
        true
    }

    pub fn select_page(&mut self, place: Place, cx: &mut Context<Self>) {
        if self.capturing.is_some() {
            self.stop_capture(cx);
        }
        self.place = place;
        self.message = None;
        // 다른 창이나 검색에서 바로 온 쪽도 왼쪽 메뉴에서 어디인지 보이게 한다.
        if let Some(at) = pages::GROUPS.iter().position(|g| g.id == place.0.id) {
            self.nav_scroll.scroll_to_item(at);
        }
        self.scroll.set_offset(point(px(0.), px(0.)));
        for block in place.1.blocks {
            match block {
                Block::Card(Card::FastPing) => self.fast_ping.update(cx, |c, cx| c.refresh(cx)),
                Block::Card(Card::ChatLook(part)) => {
                    self.chat_look.update(cx, |e, cx| e.show(*part, cx))
                }
                Block::Card(Card::ChatLists(part)) => {
                    self.chat_lists.update(cx, |e, cx| e.show(*part, cx))
                }
                _ => {}
            }
        }
        let group = place.0.id;
        let mut params = serde_json::Map::new();
        params.insert("tabId".into(), serde_json::json!(group));
        crate::analytics::track(&format!("toggle_settings_{group}"), params, cx);
        self.reload_profile(cx);
    }

    /// 항목의 지금 값을 읽을 곳 (프로필 항목인데 프로필이 없으면 `None`).
    pub fn values_for(&self, scope: Scope, cx: &App) -> Option<Map<String, Value>> {
        match scope {
            Scope::Device => Some(DeviceSettings::values(cx)),
            Scope::Profile => self.current_profile().map(|p| p.values.clone()),
        }
    }

    fn store(&mut self, field: &Field, value: Option<Value>, cx: &mut Context<Self>) {
        let result = match field.scope {
            Scope::Device => DeviceSettings::set(cx, field.key, value),
            Scope::Profile => {
                match (
                    self.source.clone(),
                    self.current_profile().map(|p| p.id.clone()),
                ) {
                    (Some(source), Some(id)) => source.save(&id, field.key, value, cx),
                    _ => Err(crate::widgets::NO_PROFILE.into()),
                }
            }
        };
        if field.scope == Scope::Profile {
            self.reload_profile(cx);
        }
        self.message = result.err().map(|e| (e.into(), true));
        cx.notify();
    }

    pub fn toggle(&mut self, key: &str, cx: &mut Context<Self>) {
        let Some(field) = schema::field(key) else {
            return;
        };
        let Some(values) = self.values_for(field.scope, cx) else {
            return;
        };
        let next = !field.is_on(&values);
        if key == SUPPLY_KEY {
            self.supply_saved = None;
        }
        self.store(field, Some(Value::Bool(next)), cx);
    }

    /// "발판 안내 저장" (기존 `data-save-companion="supplyHelperEnabled"`): 지금 값을 다시 저장하고
    /// 단추 옆에 결과를 적는다 (켜기는 이미 바로 저장된다).
    pub fn save_supply(&mut self, cx: &mut Context<Self>) {
        let Some(field) = schema::field(SUPPLY_KEY) else {
            return;
        };
        let on = self
            .values_for(field.scope, cx)
            .is_some_and(|v| field.is_on(&v));
        self.store(field, Some(Value::Bool(on)), cx);
        self.supply_saved = Some(self.message.as_ref().is_none_or(|(_, err)| !err));
        cx.notify();
    }

    /// 막대·숫자 칸에서 정한 값을 범위에 맞춰 저장한다.
    pub fn set_number(&mut self, key: &str, value: f64, cx: &mut Context<Self>) {
        if let Some(field) = schema::field(key)
            && let Some(next) = field.number(value)
        {
            self.store(field, Some(next), cx);
        }
    }

    /// 음소거 단추: 0으로 두고 전 값을 기억한다. 0이면 전 값(없으면 50)으로 돌린다.
    pub fn toggle_mute(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let Some(field) = schema::field(key) else {
            return;
        };
        let current = field
            .current(&DeviceSettings::values(cx))
            .as_f64()
            .map_or(0, |v| v.clamp(0., 100.).round() as u8);
        let (next, previous) =
            tw_core::sound_settings::toggle_mute(current, self.muted.get(key).copied());
        match previous {
            Some(p) => self.muted.insert(key, p),
            None => self.muted.remove(key),
        };
        self.store(field, Some(Value::from(next)), cx);
    }

    pub fn choose_sound(&mut self, key: &'static str, file: &str, cx: &mut Context<Self>) {
        self.choose(key, file, cx);
    }

    /// 고른 알림음을 짝인 음량으로 미리 듣는다 (기존 `previewAlertSound`): 소리와 함께 이름표 카드를 띄운다.
    /// 소리 없음이면 아무것도 하지 않는다(웨이브 알림만 기존처럼 카드는 띄운다).
    pub fn preview_sound(&mut self, key: &'static str, cx: &mut Context<Self>) {
        let Some(field) = schema::field(key) else {
            return;
        };
        let schema::Kind::Sound { volume, .. } = field.kind else {
            return;
        };
        let values = DeviceSettings::values(cx);
        let file = field.current(&values);
        let volume = schema::field(volume)
            .and_then(|v| v.current(&values).as_f64())
            .unwrap_or(40.);
        let Some(file) = file.as_str() else {
            return;
        };
        let (label, allow_none) = schema::preview_label(key);
        if file == tw_core::mechanic_alert::NO_SOUND && !allow_none {
            return;
        }
        crate::alert_toast::preview(file, volume.clamp(0., 100.).round() as u8, label, cx);
    }

    pub fn choose_number(&mut self, key: &str, value: i64, cx: &mut Context<Self>) {
        if let Some(field) = schema::field(key) {
            self.store(field, Some(Value::from(value)), cx);
        }
    }

    pub fn choose(&mut self, key: &str, value: &str, cx: &mut Context<Self>) {
        if let Some(field) = schema::field(key) {
            self.store(field, Some(Value::String(value.into())), cx);
        }
    }

    /// 지금 쪽의 표 항목
    pub fn page_fields(&self) -> impl Iterator<Item = &'static Field> + use<> {
        self.place.1.blocks.iter().flat_map(|b| match b {
            Block::Fields(section) => schema::fields(section).collect::<Vec<_>>(),
            // 표 항목을 카드 안에 그리는 묶음
            Block::Card(c @ (Card::SupplyPads | Card::GameGimmicks | Card::HudComponents)) => c
                .section()
                .map(|s| schema::fields(s).collect())
                .unwrap_or_default(),
            Block::Card(_) => Vec::new(),
        })
    }

    /// 지금 쪽의 표 항목을 기본값으로 돌린다.
    pub fn reset_page(&mut self, cx: &mut Context<Self>) {
        let mut error = None;
        for field in self.page_fields() {
            if field.scope == Scope::Profile && self.values_for(Scope::Profile, cx).is_none() {
                continue;
            }
            self.store(field, None, cx);
            if let Some(e) = self.message.take() {
                error.get_or_insert(e);
            }
        }
        self.message = Some(error.unwrap_or_else(|| {
            (
                format!("'{}' 설정을 기본값으로 되돌렸습니다.", self.place.1.label).into(),
                false,
            )
        }));
        cx.notify();
    }

    /// 적은 채팅 로그 폴더를 저장한다. 비우면 기본 위치를 쓴다.
    pub fn save_log_path(&mut self, cx: &mut Context<Self>) {
        let text = self.log_path.read(cx).value().trim().to_string();
        let result = if text.is_empty() {
            DeviceSettings::set(cx, "chatLogPath", None)
        } else if !std::path::Path::new(&text).is_dir() {
            Err(format!("폴더를 찾을 수 없습니다: {text}"))
        } else {
            DeviceSettings::set(cx, "chatLogPath", Some(Value::String(text)))
        };
        let ok = result.is_ok();
        self.message = Some(match result {
            Ok(()) => ("채팅 로그 폴더를 저장했습니다.".into(), false),
            Err(e) => (e.into(), true),
        });
        if ok {
            // 기존처럼 저장하면 바로 새 폴더를 읽는다.
            crate::recording::apply_chat_log_dir(cx);
        }
        cx.notify();
    }

    /// "인식 시작" (기존 `applyAndStartChatLog`): 적은 폴더를 저장하고 바로 읽기 시작한다.
    pub fn start_log_watch(&mut self, cx: &mut Context<Self>) {
        if self.log_path.read(cx).value().trim().is_empty() {
            self.message = Some(("챗로그 폴더를 먼저 선택해주세요.".into(), true));
            cx.notify();
            return;
        }
        self.save_log_path(cx);
        if self.message.as_ref().is_some_and(|(_, error)| !error) {
            self.message = Some(("챗로그 인식을 시작했습니다.".into(), false));
        }
        cx.notify();
    }

    /// "폴더 선택" (기존 `selectLogFolder`): 고른 폴더를 칸에 넣는다. 저장은 "인식 시작"·"저장 및 적용"으로.
    pub fn pick_log_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("채팅 로그 폴더 선택".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = rx.await else {
                return;
            };
            let Some(dir) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                this.log_path.update(cx, |s, cx| {
                    s.set_value(dir.display().to_string(), window, cx)
                });
                this.log_find = None;
                cx.notify();
            });
        })
        .detach();
    }

    /// "실행 중인 게임에서 찾기" (기존 `findRunningGameLogFolder`): 게임 프로세스 경로에서 ChatLog를 찾아 칸에 넣는다.
    pub fn find_running_game_log(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let exe = cx
            .try_global::<crate::game_model::GameModelHandle>()
            .and_then(|h| h.0.read(cx).game.map(|g| g.pid))
            .and_then(tw_win32::process_path);
        let found = tw_core::running_game_path::locate(exe.as_deref(), |p| p.is_dir());
        let mut text = String::new();
        if let Some(install) = &found.install_path {
            text.push_str(&format!("설치 경로: {}\n", install.display()));
        }
        text.push_str(found.message);
        if let Some(dir) = found.chat_log_path {
            self.log_path.update(cx, |s, cx| {
                s.set_value(dir.display().to_string(), window, cx)
            });
        }
        self.log_find = Some(text.into());
        cx.notify();
    }

    /// 브라우저 오버레이 홈 주소 저장 (`https://`가 없으면 붙인다, 기존 설정 창과 같다)
    pub fn save_home_url(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.home_url.read(cx).value().to_string();
        let result = match tw_core::browser_overlay::fix_url(&text) {
            Some(url) => {
                self.home_url
                    .update(cx, |s, cx| s.set_value(url.clone(), window, cx));
                DeviceSettings::set(
                    cx,
                    tw_core::browser_overlay::keys::HOME_URL,
                    Some(Value::String(url)),
                )
                .map(|()| "홈 주소를 저장했습니다.".to_string())
            }
            None => Err(format!("열 수 없는 주소입니다: {}", text.trim())),
        };
        self.message = Some(match result {
            Ok(m) => (m.into(), false),
            Err(e) => (e.into(), true),
        });
        cx.notify();
    }

    pub fn default_log_path(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.log_path
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.save_log_path(cx);
    }

    pub fn open_feature(&mut self, id: FeatureId, cx: &mut Context<Self>) {
        commands::run(Command::OpenFeature(id), cx);
    }

    // ---- 단축키 ----

    fn start_capture(&mut self, action: HotkeyAction, window: &mut Window, cx: &mut Context<Self>) {
        // 입력 중인 칸을 다시 누르면 그만 받는다 (기존 `recordShortcut`).
        if self.capturing == Some(action) {
            self.stop_capture(cx);
            self.message = None;
            cx.notify();
            return;
        }
        self.capturing = Some(action);
        self.message = Some((
            format!(
                "'{}'에 쓸 새 단축키를 누르세요. 취소는 Esc입니다.",
                action.label()
            )
            .into(),
            false,
        ));
        AppSettings::set_capturing_hotkey(cx, true);
        window.focus(&self.focus, cx);
        cx.notify();
    }

    fn stop_capture(&mut self, cx: &mut Context<Self>) {
        self.capturing = None;
        AppSettings::set_capturing_hotkey(cx, false);
    }

    fn on_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let keystroke = &event.keystroke;
        let key = keystroke.key.as_str();
        let Some(action) = self.capturing else {
            // 단축키를 받는 중이 아니면 Ctrl+F는 설정 검색이다. Esc 창 닫기는 [`crate::esc_close`]가 한다.
            if key == "f" && keystroke.modifiers.control {
                // 기존 `input.focus(); input.select()`: 앞서 쓴 검색어를 골라 바로 덮어 쓰게 한다.
                self.search.update(cx, |s, cx| s.focus(window, cx));
                window.dispatch_action(Box::new(gpui_kit::component::input::SelectAll), cx);
            }
            return;
        };
        if key == "escape" {
            // 받기만 멈추고 창은 닫지 않는다
            cx.stop_propagation();
            self.stop_capture(cx);
            self.message = None;
            cx.notify();
            return;
        }
        // 보조키만 누른 상태는 아직 조합이 끝나지 않은 것이다.
        if matches!(
            key,
            "shift" | "control" | "alt" | "platform" | "function" | ""
        ) {
            return;
        }
        let mut chars = key.chars();
        let result = match (chars.next(), chars.next()) {
            (Some(c), None) => {
                let chord = KeyChord {
                    ctrl: keystroke.modifiers.control,
                    shift: keystroke.modifiers.shift,
                    alt: keystroke.modifiers.alt,
                    key: c.to_ascii_uppercase(),
                };
                rebind(&AppSettings::get(cx).hotkeys, action, chord).map(|next| (chord, next))
            }
            _ => Err(BindingError::UnsupportedKey),
        };
        match result {
            Ok((chord, next)) => {
                AppSettings::update(cx, |s| s.hotkeys = next);
                self.stop_capture(cx);
                self.message = Some((
                    format!("'{}' 단축키를 {chord}로 바꿨습니다.", action.label()).into(),
                    false,
                ));
            }
            Err(e) => self.message = Some((e.to_string().into(), true)),
        }
        cx.notify();
    }

    /// 단축키를 해제한다 (빈 값으로 저장, 기존 설정 창의 지우기).
    /// 이 동작의 단축키를 기본값으로 (기존 줄 오른쪽 위 되돌리기 단추)
    pub fn reset_hotkey(&mut self, action: HotkeyAction, cx: &mut Context<Self>) {
        self.stop_capture(cx);
        AppSettings::update(cx, |s| s.hotkeys = tw_core::reset_one(&s.hotkeys, action));
        cx.notify();
    }

    /// 백업 ZIP을 저장할 곳을 고른다.
    pub fn pick_backup_target(&mut self, cx: &mut Context<Self>) {
        let dir = std::env::var_os("USERPROFILE")
            .map(|p| std::path::PathBuf::from(p).join("Downloads"))
            .filter(|p| p.is_dir())
            .unwrap_or_else(std::env::temp_dir);
        let name = crate::data_backup::default_name(crate::recording::now_ms());
        let rx = cx.prompt_for_new_path(&dir, Some(&name));
        self.file_task = Some(cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(path))) = rx.await {
                let _ = this.update(cx, |this, cx| this.create_backup(&path, cx));
            }
        }));
    }

    /// 백업 ZIP을 만든다.
    pub fn create_backup(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        let path = if path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("zip"))
        {
            path.to_path_buf()
        } else {
            path.with_extension("zip")
        };
        self.message = Some(match crate::data_backup::create(&path, cx) {
            Ok(r) if r.unreadable.is_empty() => (
                format!(
                    "백업을 저장했습니다 (파일 {}개): {}",
                    r.files,
                    path.display()
                )
                .into(),
                false,
            ),
            Ok(r) => (
                format!(
                    "백업을 저장했지만 읽지 못한 파일 {}개를 뺐습니다: {}",
                    r.unreadable.len(),
                    r.unreadable
                        .iter()
                        .map(|(n, _)| n.as_str())
                        .collect::<Vec<_>>()
                        .join(", ")
                )
                .into(),
                true,
            ),
            Err(e) => (format!("백업하지 못했습니다: {e}").into(), true),
        });
        cx.notify();
    }

    /// "불러오기": 기존처럼 먼저 "데이터를 불러오시겠습니까?"를 묻는다.
    pub fn ask_restore(&mut self, cx: &mut Context<Self>) {
        self.restore_asking = true;
        cx.notify();
    }

    /// 확인하면 복구할 백업 ZIP을 고르고, 고르면 바로 복구한다.
    pub fn confirm_restore(&mut self, cx: &mut Context<Self>) {
        if !std::mem::take(&mut self.restore_asking) {
            return;
        }
        cx.notify();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("복구할 백업 파일 고르기".into()),
        });
        self.file_task = Some(cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| this.restore_from(&path, cx));
            }
        }));
    }

    /// 고른 백업으로 복구를 준비하고 다시 시작한다.
    pub fn restore_from(&mut self, path: &std::path::Path, cx: &mut Context<Self>) {
        self.message = Some(match crate::data_backup::restore(path, cx) {
            Ok(staged) => (
                format!(
                    "파일 {}개를 복구하려고 TWeak을 다시 시작합니다.",
                    staged.files.len()
                )
                .into(),
                false,
            ),
            Err(e) => (format!("복구하지 못했습니다: {e}").into(), true),
        });
        cx.notify();
    }

    /// 게임 종료 안내 문구 저장 (비우면 기본 문구).
    pub fn save_exit_message(&mut self, cx: &mut Context<Self>) {
        let text = self.exit_message.read(cx).value().trim().to_string();
        let value = (!text.is_empty()).then_some(Value::String(text));
        self.message = Some(
            match DeviceSettings::set(cx, tw_core::game_exit::MESSAGE_KEY, value) {
                Ok(()) => ("종료 안내 문구를 저장했습니다.".into(), false),
                Err(e) => (e.into(), true),
            },
        );
        cx.notify();
    }

    /// "저장 및 적용" 단추 (기존 `saveSettings`): 다 저장하면 창을 닫는다.
    pub fn save_and_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.save_all(window, cx) {
            window.remove_window();
        }
    }

    /// 위치 편집 중이면 저장을 잠근다 (기존 "위치 편집 중 · 저장 잠김").
    pub fn save_locked(cx: &App) -> bool {
        crate::hud_edit::editing(cx) || crate::notification_edit::wanted(cx)
    }

    /// 적어 둔 칸(로그 폴더·홈 주소·종료 안내 문구·퀵슬롯)을 저장한다. 나머지는 바꿀 때 이미 저장했다.
    /// 위치 편집 중이거나 아직 더하지 않은 키워드·탭이 있으면 저장하지 않는다. 다 저장했으면 `true`.
    pub fn save_all(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if Self::save_locked(cx) {
            self.message = Some((
                "위치 편집을 마친 뒤 위치 저장 및 종료를 눌러 주세요. 편집 중에는 저장 및 적용을 사용할 수 없습니다."
                    .into(),
                true,
            ));
            cx.notify();
            return false;
        }
        let pending = !self.shout.read(cx).input.read(cx).value().trim().is_empty()
            || self.chat_lists.read(cx).has_input(cx);
        if pending {
            self.message = Some((
                "작성 중인 키워드나 탭을 먼저 추가하거나 입력을 지운 뒤 저장해 주세요. 작성 내용은 유지됩니다."
                    .into(),
                true,
            ));
            cx.notify();
            return false;
        }
        let mut notes: Vec<(SharedString, bool)> = Vec::new();
        if self.log_path_changed(cx) {
            self.save_log_path(cx);
            notes.extend(self.message.take());
        }
        if self.home_url_changed(cx) {
            self.save_home_url(window, cx);
            notes.extend(self.message.take());
        }
        if self.exit_message_changed(cx) {
            self.save_exit_message(cx);
            notes.extend(self.message.take());
        }
        if self.slots.read(cx).is_dirty(cx) {
            notes.push(match self.slots.update(cx, |e, cx| e.save(window, cx)) {
                Ok(()) => ("퀵슬롯을 저장했습니다.".into(), false),
                Err(e) => (e.into(), true),
            });
        }
        // 실패한 것을 먼저 알린다.
        let failed = notes.iter().position(|(_, error)| *error);
        let ok = failed.is_none();
        self.message = Some(
            notes
                .into_iter()
                .nth(failed.unwrap_or(0))
                .unwrap_or(("설정을 모두 저장했습니다.".into(), false)),
        );
        cx.notify();
        ok
    }

    fn log_path_changed(&self, cx: &App) -> bool {
        self.log_path.read(cx).value().trim() != saved_text("chatLogPath", cx).trim()
    }

    fn exit_message_changed(&self, cx: &App) -> bool {
        self.exit_message.read(cx).value().trim()
            != saved_text(tw_core::game_exit::MESSAGE_KEY, cx).trim()
    }

    fn home_url_changed(&self, cx: &App) -> bool {
        self.home_url.read(cx).value().trim()
            != crate::features::browser_overlay::config(cx).home_url.trim()
    }
}

fn saved_text(key: &str, cx: &App) -> String {
    DeviceSettings::get(cx, key)
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_default()
}

impl DraftHolder for SettingsView {
    /// 저장 단추로 저장하는 칸(로그 폴더·홈 주소·종료 안내 문구·퀵슬롯·소리 이름·채팅 탭과 차단어·외치기 키워드)만 본다. 나머지는 바로 저장한다.
    fn draft_state(&self, cx: &App) -> DraftState {
        let dirty = self.log_path_changed(cx)
            || self.exit_message_changed(cx)
            || self.home_url_changed(cx)
            || self.slots.read(cx).is_dirty(cx)
            || self.sound_rename.is_some()
            || self.chat_lists.read(cx).has_input(cx)
            || self.shout.read(cx).has_input(cx);
        if dirty {
            DraftState::Dirty
        } else {
            DraftState::Clean
        }
    }
}

impl Render for SettingsView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 기존 `installManagedWindowResizeHandle`: 모든 도구 창의 오른쪽 아래 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

impl SettingsView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        view::render(self, window, cx)
    }
}

/// 기존 `settings.html`에서 `.section-label`로 그린 소제목과 그 아이콘·색.
/// 같은 이름의 설정 조각 제목은 이 모양으로 그린다 ([`section_title`]).
const SECTION_LABELS: [(&str, &str, u32); 21] = {
    use crate::theme::tw::{CYAN_400, INDIGO_400, ORANGE_400, PURPLE_400};
    [
        ("앱 안내 및 가이드", "circle-help", PURPLE_400),
        ("사이드바 배치 설정", "layout", PURPLE_400),
        ("게임 종료 리마인더", "message-square-warning", PURPLE_400),
        ("사이드바 메뉴 관리", "list-checks", PURPLE_400),
        ("숙제 체크리스트 효과음 볼륨", "square-check", CYAN_400),
        ("계산기 및 일지 기록 효과음 볼륨", "calculator", ORANGE_400),
        ("기능별 상세 설정", "link", PURPLE_400),
        ("커스텀 알림음 관리", "music", PURPLE_400),
        ("오버레이 HUD 컴포넌트 목록", "layout-grid", PURPLE_400),
        ("기본 웹사이트 (Home URL)", "house", PURPLE_400),
        ("오버레이 너비", "maximize", PURPLE_400),
        ("오버레이 높이", "minimize", PURPLE_400),
        ("채팅 로그 폴더 경로", "folder-search", INDIGO_400),
        ("과거 채팅 로그 데이터 동기화", "refresh-cw", PURPLE_400),
        ("오래된 채팅 로그 자동 삭제", "trash-2", INDIGO_400),
        (
            "인게임 채팅 오버레이 및 에타 연동",
            "message-square",
            INDIGO_400,
        ),
        ("득템 알림 및 모험일지 기록 키워드", "gem", INDIGO_400),
        (
            "인게임 외치기(Shout) 알림 키워드",
            "message-square-more",
            PURPLE_400,
        ),
        ("인게임 기믹 및 시스템 알림", "shield-alert", INDIGO_400),
        ("도전과제 완료 알림 설정", "badge-check", INDIGO_400),
        ("모험 일지 데이터 보관 설정", "book-heart", PURPLE_400),
    ]
};

/// 설정 조각 제목: 기존이 `.section-label`이면 그 모양, 아니면 보통 제목.
pub fn section_title(text: &'static str) -> gpui_kit::Div {
    match SECTION_LABELS.iter().find(|(t, _, _)| *t == text) {
        Some((_, icon, color)) => section_label(icon, *color, text),
        None => crate::widgets::heading(text),
    }
}

/// 기존 설정 카드의 `.section-label` (11px 굵은 slate-400 대문자, 앞에 색 아이콘)
pub fn section_label(icon: &'static str, color: u32, text: &'static str) -> gpui_kit::Div {
    use gpui_kit::*;
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .text_size(px(11.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(rgb(crate::theme::tw::SLATE_400))
        .child(crate::widgets::icon(icon, 16., color))
        .child(text)
}
