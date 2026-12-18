//! 환경 설정 왼쪽 메뉴와 쪽 구성 (기존 `settings.html`의 `SETTINGS_NAV_GROUPS`·`data-settings-pages`).
//!
//! 묶음(앱·런처·창…)마다 쪽이 하나 이상 있고, 쪽은 위에서 아래로 놓을 조각([`Block`])의 목록이다.
//! 쪽을 더하거나 조각을 옮길 때는 이 표만 고친다. 조각을 그리는 일은 [`super::view`]가 한다.

use super::chat_lists::ListsPart;
use super::chat_look::LookPart;
use super::{
    CLOUD_SECTION, HUD_POSITION_SECTION, LOG_FOLDER_SECTION, LOOT_SECTION, NOTIFICATION_SECTION,
    SHARE_SECTION, SHOUT_SECTION, SOUND_SECTION, TODAY_SECTION,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Block {
    /// 설정 표([`super::schema`])의 묶음
    Fields(&'static str),
    Card(Card),
}

/// 설정 표로 나타낼 수 없는 화면 조각
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Card {
    LauncherMenus,
    BrowserHome,
    QuickSlots,
    NotificationPosition,
    HudPosition,
    TodaySummary,
    ChatLook(LookPart),
    ChatLists(ListsPart),
    LogFolder,
    SupplyPads,
    HudComponents,
    GameGimmicks,
    QuestPosition,
    Shortcuts,
    Loot,
    Shout,
    ExitMessage,
    CustomSounds,
    Hotkeys(HotkeyPage),
    Cloud,
    HistorySync,
    ImportOld,
    Backup,
    Profiles,
    Share,
    FastPing,
    Version,
    About,
    Help,
}

/// 단축키 쪽 (기존 `shortcutPages`)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HotkeyPage {
    App,
    Tools,
    Hud,
}

impl HotkeyPage {
    /// 이 쪽에 보이는 동작 (기존 목록 순서)
    pub fn actions(self) -> &'static [tw_core::HotkeyAction] {
        use tw_core::HotkeyAction::*;
        match self {
            Self::App => &[
                ToggleAllWindows,
                ToggleClickThrough,
                ToggleDock,
                ToggleChatOverlay,
            ],
            Self::Tools => &[
                ToggleContentsChecker,
                ResetXpSession,
                ToggleXpSession,
                ClearAllBuffs,
                ToggleStopwatch,
            ],
            Self::Hud => &[ToggleBuffHud, ToggleTodaySummaryHud, ToggleAbandonedHud],
        }
    }

    #[cfg(test)]
    pub fn of(action: tw_core::HotkeyAction) -> Self {
        use tw_core::HotkeyAction::*;
        match action {
            ToggleAllWindows | ToggleClickThrough | ToggleDock | ToggleChatOverlay => Self::App,
            ToggleContentsChecker
            | ToggleStopwatch
            | ResetXpSession
            | ToggleXpSession
            | ClearAllBuffs => Self::Tools,
            ToggleBuffHud | ToggleTodaySummaryHud | ToggleAbandonedHud => Self::Hud,
        }
    }
}

impl Card {
    /// 바로 찾아갈 때 쓰는 제목
    pub fn section(self) -> Option<&'static str> {
        Some(match self {
            Card::NotificationPosition => NOTIFICATION_SECTION,
            Card::HudPosition => HUD_POSITION_SECTION,
            Card::TodaySummary => TODAY_SECTION,
            Card::SupplyPads => super::game_alarms::SUPPLY_SECTION,
            Card::HudComponents => super::HUD_LIST_SECTION,
            Card::GameGimmicks => super::game_alarms::GIMMICK_SECTION,
            Card::QuestPosition => super::game_alarms::QUEST_SECTION,
            Card::BrowserHome => super::BROWSER_SECTION,
            Card::LogFolder => LOG_FOLDER_SECTION,
            Card::Loot => LOOT_SECTION,
            Card::Shout => SHOUT_SECTION,
            Card::Cloud => CLOUD_SECTION,
            Card::Share => SHARE_SECTION,
            _ => return None,
        })
    }
}

impl Block {
    pub fn section(self) -> Option<&'static str> {
        match self {
            Block::Fields(s) => Some(s),
            Block::Card(c) => c.section(),
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub struct Page {
    pub id: &'static str,
    pub label: &'static str,
    pub blocks: &'static [Block],
}

#[derive(Debug, PartialEq, Eq)]
pub struct Group {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: &'static str,
    pub pages: &'static [Page],
}

const fn page(id: &'static str, label: &'static str, blocks: &'static [Block]) -> Page {
    Page { id, label, blocks }
}

const fn group(
    id: &'static str,
    label: &'static str,
    icon: &'static str,
    pages: &'static [Page],
) -> Group {
    Group {
        id,
        label,
        icon,
        pages,
    }
}

use Block::{Card as C, Fields as F};

pub static GROUPS: &[Group] = &[
    group(
        "app",
        "앱",
        "power",
        &[
            page("startup", "시작 동작", &[F("앱 동작")]),
            page("statistics", "사용 통계", &[F("개인정보")]),
        ],
    ),
    group(
        "launcher",
        "런처",
        "panel-left",
        &[
            page("launcher-layout", "배치", &[F("사이드바 배치 설정")]),
            page("launcher-menus", "메뉴 표시", &[C(Card::LauncherMenus)]),
        ],
    ),
    group(
        "windows",
        "창",
        "app-window",
        &[
            page("window-behavior", "배치 동작", &[F("창 동작")]),
            page("browser", "웹 브라우저", &[C(Card::BrowserHome)]),
            page("slots", "퀵슬롯", &[C(Card::QuickSlots)]),
        ],
    ),
    group(
        "game",
        "HUD",
        "monitor-dot",
        &[
            page(
                "hud-widgets",
                "위젯 표시",
                &[F("HUD 표시"), C(Card::HudComponents), F("필드 HUD")],
            ),
            page(
                "hud-position",
                "HUD 위치",
                &[C(Card::HudPosition), C(Card::NotificationPosition)],
            ),
            page("today-summary", "오늘 요약", &[C(Card::TodaySummary)]),
        ],
    ),
    group(
        "chat",
        "채팅",
        "messages-square",
        &[
            page(
                "chat-windows",
                "창 구성",
                &[C(Card::ChatLook(LookPart::Windows))],
            ),
            page(
                "chat-fonts",
                "글꼴·색상",
                &[C(Card::ChatLook(LookPart::Fonts))],
            ),
            page(
                "chat-reading",
                "읽기 표시",
                &[
                    C(Card::ChatLook(LookPart::Reading)),
                    F("사칭 의심 닉네임 강조 설정"),
                ],
            ),
            page(
                "chat-tabs",
                "탭·채널",
                &[F("외치기 종류별 표시"), C(Card::ChatLists(ListsPart::Tabs))],
            ),
            page(
                "chat-filters",
                "필터",
                &[
                    F("NPC / 몬스터 대사 필터 설정"),
                    F("경험치 / 엘소(Elso) 습득 필터 설정"),
                    C(Card::ChatLists(ListsPart::Filters)),
                ],
            ),
        ],
    ),
    group(
        "logs",
        "채팅 로그",
        "file-text",
        &[
            page("log-connection", "연결", &[C(Card::LogFolder)]),
            page(
                "log-restore",
                "과거 로그 복원",
                &[C(Card::HistorySync), C(Card::ImportOld)],
            ),
            page("log-retention", "원본 보관", &[F("원본 보관")]),
        ],
    ),
    group(
        "alerts",
        "알림",
        "bell-ring",
        &[
            page(
                "alarm-policy",
                "공통 정책",
                &[F("공통 알림 정책 및 소리"), C(Card::Shortcuts)],
            ),
            page(
                "game-alarms",
                "게임 진행",
                &[
                    C(Card::SupplyPads),
                    C(Card::GameGimmicks),
                    C(Card::QuestPosition),
                ],
            ),
            page("loot", "득템", &[C(Card::Loot)]),
            page("shout", "외치기", &[C(Card::Shout)]),
            page(
                "exit-reminder",
                "종료 리마인더",
                &[F("게임 종료 리마인더"), C(Card::ExitMessage)],
            ),
        ],
    ),
    group(
        "sound",
        "소리",
        "volume-2",
        &[
            page("volumes", "기능별 음량", &[F(SOUND_SECTION)]),
            page("sound-files", "알림음 관리", &[C(Card::CustomSounds)]),
        ],
    ),
    group(
        "shortcuts",
        "단축키",
        "keyboard",
        &[
            page(
                "shortcut-app",
                "앱 조작",
                &[C(Card::Hotkeys(HotkeyPage::App))],
            ),
            page(
                "shortcut-tools",
                "게임 도구",
                &[C(Card::Hotkeys(HotkeyPage::Tools))],
            ),
            page(
                "shortcut-hud",
                "HUD 편집",
                &[C(Card::Hotkeys(HotkeyPage::Hud))],
            ),
        ],
    ),
    group(
        "data",
        "데이터",
        "database",
        &[
            page("google-sync", "Google 동기화", &[C(Card::Cloud)]),
            page(
                "backup",
                "ZIP 백업·복구",
                &[C(Card::Backup), C(Card::Profiles)],
            ),
            page("share", "설정 공유", &[C(Card::Share)]),
            page(
                "diary-retention",
                "일지 보관",
                &[F("모험 일지 데이터 보관 설정")],
            ),
        ],
    ),
    group(
        "optimize",
        "최적화",
        "zap",
        &[page("optimize", "최적화", &[C(Card::FastPing)])],
    ),
    group(
        "about",
        "앱 정보",
        "info",
        &[
            page(
                "updates",
                "버전·업데이트",
                // 기존: 자동 업데이트 줄을 맨 위로 옮기고 그 아래 버전·업데이트 카드
                &[F("버전·업데이트"), C(Card::Version)],
            ),
            page("help", "도움말", &[C(Card::Help), C(Card::About)]),
        ],
    ),
];

/// 묶음과 그 안의 쪽
pub type Place = (&'static Group, &'static Page);

pub fn all() -> impl Iterator<Item = Place> {
    GROUPS
        .iter()
        .flat_map(|g| g.pages.iter().map(move |p| (g, p)))
}

pub fn first() -> Place {
    (&GROUPS[0], &GROUPS[0].pages[0])
}

pub fn find(page: &str) -> Option<Place> {
    all().find(|(_, p)| p.id == page)
}

/// 그 제목의 조각이 있는 쪽
pub fn with_section(section: &str) -> Option<Place> {
    all().find(|(_, p)| p.blocks.iter().any(|b| b.section() == Some(section)))
}

/// 그 묶음을 고치는 곳. 기능 창 안에서 고치는 묶음은 그 창을 연다.
pub fn jump_to(section: &'static str) -> super::Jump {
    match section {
        XP_SECTION => super::Jump::XpHud,
        BUFF_SECTION => super::Jump::BuffTimer,
        _ => super::Jump::Section(section),
    }
}

/// 경험치 HUD 창에서 고치는 묶음
pub const XP_SECTION: &str = "경험치 HUD";
/// 버프 타이머 창에서 고치는 묶음
pub const BUFF_SECTION: &str = "버프 타이머";

/// 화면에 보이는 자리 이름 (`채팅 → 글꼴·색상`)
pub fn path_label((group, page): Place) -> String {
    format!("{} → {}", group.label, page.label)
}

#[cfg(test)]
mod pages_tests {
    use super::*;
    use crate::features::settings::schema;

    #[test]
    fn every_setting_and_section_has_one_page() {
        let mut ids: Vec<_> = all().map(|(_, p)| p.id).collect();
        ids.sort_unstable();
        let count = ids.len();
        ids.dedup();
        assert_eq!(ids.len(), count);
        let mut shown: Vec<_> = all()
            .flat_map(|(_, p)| p.blocks.iter().filter_map(|b| b.section()))
            .collect();
        shown.sort_unstable();
        let count = shown.len();
        shown.dedup();
        assert_eq!(shown.len(), count, "같은 묶음이 두 쪽에 있다");
        for f in schema::FIELDS {
            let own_window = [XP_SECTION, BUFF_SECTION].contains(&f.section);
            assert_eq!(
                with_section(f.section).is_none(),
                own_window,
                "{}",
                f.section
            );
        }
        for (_, p) in all() {
            for b in p.blocks {
                if let Block::Fields(s) = b {
                    assert!(schema::fields(s).next().is_some(), "{s}");
                }
            }
        }
        for a in tw_core::HotkeyAction::ALL {
            let page = HotkeyPage::of(a);
            assert!(all().any(|(_, p)| p.blocks.contains(&Block::Card(Card::Hotkeys(page)))));
        }
    }
}
