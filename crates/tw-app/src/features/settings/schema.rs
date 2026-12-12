//! 설정 창에 보이는 항목 표. 새 설정을 더할 때는 이 표에 한 줄을 더한다 (화면·저장 코드는 그대로).
//!
//! 값의 이름·기본값·범위는 기존 TW-Overlay(`config.ts`의 `DEFAULT_CONFIG`·범위 표, `profile-defaults.json`)와 같다.

use serde_json::{Map, Value, json};

/// 창 왼쪽의 묶음.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    General,
    Hud,
    Alerts,
    Chat,
    ChatLog,
    Hotkeys,
    Data,
    Optimize,
    About,
}

impl Tab {
    pub const ALL: [Tab; 9] = [
        Tab::General,
        Tab::Hud,
        Tab::Alerts,
        Tab::Chat,
        Tab::ChatLog,
        Tab::Hotkeys,
        Tab::Data,
        Tab::Optimize,
        Tab::About,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Tab::General => "general",
            Tab::Hud => "hud",
            Tab::Alerts => "alerts",
            Tab::Chat => "chat",
            Tab::ChatLog => "logs",
            Tab::Hotkeys => "hotkeys",
            Tab::Data => "data",
            Tab::Optimize => "optimize",
            Tab::About => "about",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Tab::General => "런처·소리",
            Tab::Hud => "HUD",
            Tab::Alerts => "알림",
            Tab::Chat => "채팅",
            Tab::ChatLog => "채팅 로그",
            Tab::Hotkeys => "단축키",
            Tab::Data => "데이터",
            Tab::Optimize => "최적화",
            Tab::About => "앱 정보",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Tab::General => "panel-left",
            Tab::Hud => "monitor-dot",
            Tab::Alerts => "bell-ring",
            Tab::Chat => "messages-square",
            Tab::ChatLog => "file-text",
            Tab::Hotkeys => "keyboard",
            Tab::Data => "database",
            Tab::Optimize => "zap",
            Tab::About => "info",
        }
    }
}

/// 어디에 저장하는가.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// 이 PC (`device-config.json`)
    Device,
    /// 지금 프로필 (프로필 저장소)
    Profile,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Toggle {
        default: bool,
    },
    Number {
        default: f64,
        min: f64,
        max: f64,
        step: f64,
        unit: &'static str,
    },
    Choice {
        default: &'static str,
        options: &'static [(&'static str, &'static str)],
    },
    /// 숫자 값 중 하나 고르기 (값은 숫자로 저장한다)
    NumberChoice {
        default: i64,
        options: &'static [(i64, &'static str)],
    },
    /// 알림음 고르기 (기본 목록·커스텀 알림음·`none` 소리 없음). 미리듣기는 `volume` 키의 크기로 울린다.
    Sound {
        default: &'static str,
        volume: &'static str,
    },
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    pub key: &'static str,
    pub tab: Tab,
    /// 묶음 안의 소제목
    pub section: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub scope: Scope,
    pub kind: Kind,
}

const fn toggle(
    tab: Tab,
    section: &'static str,
    key: &'static str,
    scope: Scope,
    default: bool,
    label: &'static str,
    help: &'static str,
) -> Field {
    Field {
        key,
        tab,
        section,
        label,
        help,
        scope,
        kind: Kind::Toggle { default },
    }
}

#[allow(clippy::too_many_arguments)]
const fn number(
    tab: Tab,
    section: &'static str,
    key: &'static str,
    (default, min, max, step): (f64, f64, f64, f64),
    unit: &'static str,
    label: &'static str,
    help: &'static str,
) -> Field {
    Field {
        key,
        tab,
        section,
        label,
        help,
        scope: Scope::Profile,
        kind: Kind::Number {
            default,
            min,
            max,
            step,
            unit,
        },
    }
}

/// 이 PC 알림음 고르기
const fn sound(
    tab: Tab,
    section: &'static str,
    key: &'static str,
    default: &'static str,
    volume: &'static str,
    label: &'static str,
) -> Field {
    Field {
        key,
        tab,
        section,
        label,
        help: "",
        scope: Scope::Device,
        kind: Kind::Sound { default, volume },
    }
}

/// 이 PC 알림음 크기 (0~100%, 기본 40)
const fn volume(tab: Tab, section: &'static str, key: &'static str, label: &'static str) -> Field {
    Field {
        key,
        tab,
        section,
        label,
        help: "",
        scope: Scope::Device,
        kind: Kind::Number {
            default: 40.,
            min: 0.,
            max: 100.,
            step: 5.,
            unit: "%",
        },
    }
}

/// 에토스 화살표 색 (기존 `ethosAlertColor`)
pub const ETHOS_COLOR_CHOICES: &[(&str, &str)] = &[
    ("magenta", "핫 핑크 / 마젠타"),
    ("yellow", "네온 옐로우"),
    ("cyan", "네온 시안"),
    ("red", "퓨어 레드"),
];

use Scope::{Device, Profile};
use Tab::{Alerts, Chat, Data, General, Hud};

/// 오래된 채팅 로그 자동 삭제 (기존 `chat-log-auto-delete-input`, 기존은 일수를 직접 적었다)
pub const CHAT_LOG_DELETE_CHOICES: &[(i64, &str)] = &[
    (0, "지우지 않음 (기본)"),
    (7, "7일"),
    (14, "14일"),
    (30, "30일"),
    (60, "60일"),
    (90, "90일"),
    (180, "180일"),
    (365, "1년"),
];

/// 일지 보관 기간 (기존 `diary-keep-days-input`)
pub const DIARY_KEEP_CHOICES: &[(i64, &str)] = &[
    (30, "30일 보관"),
    (90, "90일 보관"),
    (180, "180일 보관 (기본)"),
    (365, "1년 보관"),
    (0, "영구 보관"),
];

pub const LAUNCHER_MODES: &[(&str, &str)] = &[
    ("right", "오른쪽 사이드바 (기본)"),
    ("left", "왼쪽 사이드바"),
    ("dock", "아래쪽 Dock"),
    ("dock-top", "위쪽 Dock"),
];

pub const FIELDS: &[Field] = &[
    Field {
        key: "sidebarPosition",
        tab: General,
        section: "실행 창",
        label: "실행 창 배치",
        help: "게임 창 옆에 붙는 사이드바 또는 게임 창 위·아래의 Dock 중에서 고릅니다.",
        scope: Device,
        kind: Kind::Choice {
            default: "right",
            options: LAUNCHER_MODES,
        },
    },
    toggle(
        General,
        "실행 창",
        "showSidebarToastOnOverlay",
        Device,
        false,
        "사이드 모드일 때 게임 화면에 알림 표시",
        "오른쪽·왼쪽 사이드바를 쓸 때 알림 토스트를 사이드바 옆 대신 게임 화면 위에 띄웁니다. 게임 화면 쪽 토스트는 읽기 전용이라 일지 기록 단추가 없습니다.",
    ),
    toggle(
        General,
        "소리",
        "masterMute",
        Device,
        false,
        "모든 소리 음소거",
        "버프·어벤던로드·숙제 효과음 등 모든 알림음을 끕니다. 화면 알림은 그대로 보입니다.",
    ),
    toggle(
        General,
        "소리",
        "notifyWhenGameClosed",
        Device,
        false,
        "테일즈위버 게임이 꺼져도 알림 받기",
        "게임이 실행 중이지 않을 때에도 필드보스·커스텀 알림 등의 알림음을 울립니다.",
    ),
    toggle(
        General,
        "게임 종료 리마인더",
        "gameExitReminderEnabled",
        Device,
        false,
        "게임 종료 시 리마인더 표시",
        "게임 종료 시 프로필별 남은 숙제와 안내 메시지를 보여줍니다. 문구는 아래 \"게임 종료 안내 문구\"에서 정합니다.",
    ),
    toggle(
        General,
        "창 동작",
        "followGameWindow",
        Device,
        true,
        "게임창 따라가기 (Follow)",
        "켜면 게임창 기준 위치를 유지하고, 끄면 옮길 수 있는 HUD·채팅 창을 현재 화면 위치에 고정합니다.",
    ),
    toggle(
        General,
        "창 동작",
        "windowSnapEnabled",
        Device,
        false,
        "창끼리 모서리 맞춤",
        "창을 끌어 놓으면 가까운 다른 HUD·채팅 창이나 화면 가장자리의 모서리에 맞춥니다.",
    ),
    toggle(
        General,
        "창 동작",
        "autoOpenContentsChecker",
        Device,
        false,
        "숙제창 상태 유지 및 자동 복원",
        "숙제창을 열어둔 상태에서 TWeak을 끝내면 다음 실행 때 다시 엽니다.",
    ),
    toggle(
        General,
        "창 동작",
        "contentsAutoCollapse",
        Device,
        false,
        "숙제창 자동 접기",
        "마지막 조작 후 15초가 지나고 마우스가 창 밖에 있으면 숙제창을 제목줄로 접습니다. 마우스를 올리면 펼칩니다.",
    ),
    Field {
        key: "volumeContentsChecker",
        tab: General,
        section: "소리",
        label: "숙제 체크리스트 효과음 볼륨",
        help: "숙제를 체크할 때 나는 효과음 크기입니다.",
        scope: Device,
        kind: Kind::Number {
            default: 30.,
            min: 0.,
            max: 100.,
            step: 5.,
            unit: "%",
        },
    },
    Field {
        key: "volumeCalculators",
        tab: General,
        section: "소리",
        label: "계산기 및 일지 기록 효과음 볼륨",
        help: "마정석 계산기 저장, 보스 알림에서 일지에 기록할 때 나는 효과음 크기입니다.",
        scope: Device,
        kind: Kind::Number {
            default: 30.,
            min: 0.,
            max: 100.,
            step: 5.,
            unit: "%",
        },
    },
    toggle(
        General,
        "앱 동작",
        "autoLaunch",
        Device,
        false,
        "윈도우 시작 시 실행",
        "컴퓨터를 켜면 TWeak를 자동으로 실행합니다.",
    ),
    Field {
        key: "width",
        tab: General,
        section: "브라우저 오버레이",
        label: "창 너비",
        help: "브라우저 오버레이 창의 너비입니다. 다음에 열 때부터 적용됩니다.",
        scope: Device,
        kind: Kind::Number {
            default: 800.,
            min: 400.,
            max: 16_384.,
            step: 10.,
            unit: "px",
        },
    },
    Field {
        key: "height",
        tab: General,
        section: "브라우저 오버레이",
        label: "창 높이",
        help: "브라우저 오버레이 창의 높이입니다. 다음에 열 때부터 적용됩니다.",
        scope: Device,
        kind: Kind::Number {
            default: 600.,
            min: 300.,
            max: 16_384.,
            step: 10.,
            unit: "px",
        },
    },
    toggle(
        Hud,
        "HUD 표시",
        "showHudShortcuts",
        Device,
        true,
        "HUD 컴포넌트 단축키 뱃지 표시",
        "스톱워치, 어벤던로드, 오늘의 요약, 버프 타이머 등 각 HUD 위젯에 제어 단축키(C+S+S 등) 미니 뱃지를 표시합니다.",
    ),
    // HUD — 경험치
    toggle(
        Hud,
        "경험치 HUD",
        "xpAutoStart",
        Profile,
        false,
        "경험치를 얻으면 측정 자동 시작",
        "",
    ),
    toggle(
        Hud,
        "경험치 HUD",
        "xpAutoPauseEnabled",
        Profile,
        true,
        "경험치가 오르지 않으면 측정 자동 일시정지",
        "",
    ),
    number(
        Hud,
        "경험치 HUD",
        "xpAutoPauseSeconds",
        (60., 30., 300., 10.),
        "초",
        "자동 일시정지까지 기다리는 시간",
        "",
    ),
    toggle(
        Hud,
        "경험치 HUD",
        "xpEfficiencyAlertEnabled",
        Profile,
        true,
        "사냥 효율 하락 알림",
        "최근 효율이 평균보다 크게 떨어지면 알립니다.",
    ),
    number(
        Hud,
        "경험치 HUD",
        "xpEfficiencyDropPercent",
        (20., 10., 50., 5.),
        "%",
        "하락으로 볼 기준",
        "",
    ),
    number(
        Hud,
        "경험치 HUD",
        "xpEfficiencyMinAmount",
        (2_000_000., 0., 100_000_000., 500_000.),
        "",
        "알림을 시작할 최소 획득량",
        "",
    ),
    toggle(
        Hud,
        "경험치 HUD",
        "essenceAlertEnabled",
        Profile,
        true,
        "경험의 정수 버프 확인 알림",
        "경험치 100억마다 경험의 정수 교환이 보이지 않으면 게임 화면 가운데에 카드와 효과음을 냅니다.",
    ),
    sound(
        Hud,
        "경험치 HUD",
        "essenceAlertSound",
        "orb.mp3",
        "essenceAlertVolume",
        "경험의 정수 알림음",
    ),
    volume(
        Hud,
        "경험치 HUD",
        "essenceAlertVolume",
        "경험의 정수 알림 음량",
    ),
    sound(
        Hud,
        "경험치 HUD",
        "xpEfficiencyAlertSound",
        "orb.mp3",
        "xpEfficiencyAlertVolume",
        "사냥 효율 하락 알림음",
    ),
    volume(
        Hud,
        "경험치 HUD",
        "xpEfficiencyAlertVolume",
        "사냥 효율 하락 알림 음량",
    ),
    // HUD — 버프
    toggle(
        Hud,
        "버프 타이머",
        "buffTimerEnabled",
        Profile,
        true,
        "버프 타이머 사용",
        "버프별 사용 여부와 알림 시점은 버프 타이머 창에서 고릅니다.",
    ),
    toggle(
        Hud,
        "버프 타이머",
        "buffTimerVisualAlert",
        Profile,
        true,
        "끝나기 전 깜빡임",
        "",
    ),
    toggle(
        Hud,
        "버프 타이머",
        "buffTimerAudioAlert",
        Profile,
        true,
        "끝나기 전 알림음",
        "",
    ),
    toggle(
        Hud,
        "버프 타이머",
        "buffTimerCenterAlert",
        Profile,
        true,
        "화면 가운데 큰 알림",
        "",
    ),
    sound(
        Hud,
        "버프 타이머",
        "buffTimerSound",
        "orb.mp3",
        "buffTimerVolume",
        "버프 알림음",
    ),
    volume(Hud, "버프 타이머", "buffTimerVolume", "버프 알림 음량"),
    // HUD — 필드
    toggle(
        Hud,
        "필드 HUD",
        "abandonedEnabled",
        Profile,
        true,
        "어벤던로드 HUD",
        "",
    ),
    number(
        Hud,
        "필드 HUD",
        "abandonedAutoHideMinutes",
        (10., 0., 1_440., 1.),
        "분",
        "어벤던로드 HUD 자동 숨김 (0이면 숨기지 않음)",
        "",
    ),
    toggle(
        Hud,
        "필드 HUD",
        "digsiteHudEnabled",
        Profile,
        true,
        "발굴지 현황 HUD",
        "입장 후 5분 동안 보상과 포탈 방문 현황을 보입니다.",
    ),
    toggle(
        Hud,
        "필드 HUD",
        "supplyHelperEnabled",
        Profile,
        true,
        "보급품 발판 안내",
        "암호를 감지하면 밟을 색상과 순서를 보입니다.",
    ),
    // 알림
    toggle(
        Alerts,
        "필드 알림",
        "abandonedAlertEnabled",
        Profile,
        true,
        "어벤던로드 10회 완료 알림",
        "지역 도전이 10회에 도달하면 카드와 효과음을 냅니다.",
    ),
    sound(
        Alerts,
        "필드 알림",
        "abandonedAlertSound",
        "orb.mp3",
        "abandonedAlertVolume",
        "어벤던로드 알림음",
    ),
    volume(
        Alerts,
        "필드 알림",
        "abandonedAlertVolume",
        "어벤던로드 알림 음량",
    ),
    toggle(
        Alerts,
        "필드 알림",
        "specialMonsterAlertEnabled",
        Profile,
        true,
        "공허 특별 몬스터 출현 알림",
        "공허의 영역 필드에 특별 몬스터 출현 감지 시 카드와 효과음을 출력합니다.",
    ),
    sound(
        Alerts,
        "필드 알림",
        "specialMonsterAlertSound",
        "orb.mp3",
        "specialMonsterAlertVolume",
        "특별 몬스터 알림음",
    ),
    volume(
        Alerts,
        "필드 알림",
        "specialMonsterAlertVolume",
        "특별 몬스터 알림 음량",
    ),
    toggle(
        Alerts,
        "필드 알림",
        "golgothaAlertEnabled",
        Profile,
        true,
        "골고다 강력한 적(선봉대 부대장) 출현 알림",
        "골고다의 협곡에서 강력한 적 출현 감지 시 카드와 효과음을 출력합니다.",
    ),
    sound(
        Alerts,
        "필드 알림",
        "golgothaAlertSound",
        "orb.mp3",
        "golgothaAlertVolume",
        "골고다 알림음",
    ),
    volume(
        Alerts,
        "필드 알림",
        "golgothaAlertVolume",
        "골고다 알림 음량",
    ),
    // 알림 — 콘텐츠
    toggle(
        Alerts,
        "콘텐츠 알림",
        "waveMonsterWarningEnabled",
        Profile,
        true,
        "몬스터 웨이브 종료 대기 알림",
        "잔존 몬스터 안내 문구 감지 시 화면 경고와 효과음을 표시합니다.",
    ),
    sound(
        Alerts,
        "콘텐츠 알림",
        "waveMonsterWarningSound",
        "orb.mp3",
        "waveMonsterWarningVolume",
        "웨이브 알림음",
    ),
    volume(
        Alerts,
        "콘텐츠 알림",
        "waveMonsterWarningVolume",
        "웨이브 알림 음량",
    ),
    toggle(
        Alerts,
        "콘텐츠 알림",
        "questCompleteAlertEnabled",
        Profile,
        true,
        "도전과제 완료 알림",
        "대장간·골고다·공허 목표 완료 시 카드와 효과음을 표시합니다.",
    ),
    sound(
        Alerts,
        "콘텐츠 알림",
        "questCompleteAlertSound",
        "orb.mp3",
        "questCompleteAlertVolume",
        "도전과제 알림음",
    ),
    volume(
        Alerts,
        "콘텐츠 알림",
        "questCompleteAlertVolume",
        "도전과제 알림 음량",
    ),
    toggle(
        Alerts,
        "콘텐츠 알림",
        "abyssTreasureAlertEnabled",
        Profile,
        true,
        "심연의 보물창고 완료 알림",
        "완료 카드와 3분 후 퇴장 안내에 사용할 효과음을 설정합니다.",
    ),
    sound(
        Alerts,
        "콘텐츠 알림",
        "abyssTreasureAlertSound",
        "orb.mp3",
        "abyssTreasureAlertVolume",
        "보물창고 알림음",
    ),
    volume(
        Alerts,
        "콘텐츠 알림",
        "abyssTreasureAlertVolume",
        "보물창고 알림 음량",
    ),
    toggle(
        Alerts,
        "콘텐츠 알림",
        "pittaHillAlertEnabled",
        Profile,
        true,
        "팔색조 언덕 5회 완료 알림",
        "SS 등급 5회차에 들어가면 게임 화면 가운데에 카드를 보입니다.",
    ),
    // 알림 — 보스 기믹
    toggle(
        Alerts,
        "보스 기믹",
        "ethosAlertEnabled",
        Profile,
        true,
        "이클립스 에토스 기믹 알림",
        "에토스의 대사를 인식하여 피해야 할 방향(8방향 화살표)을 게임 화면 가운데에 표시합니다.",
    ),
    sound(
        Alerts,
        "보스 기믹",
        "ethosAlertSound",
        "에코스_기믹_알림.mp3",
        "ethosAlertVolume",
        "에토스 알림음",
    ),
    volume(Alerts, "보스 기믹", "ethosAlertVolume", "에토스 알림 음량"),
    Field {
        key: "ethosAlertColor",
        tab: Alerts,
        section: "보스 기믹",
        label: "에토스 화살표 색상 테마",
        help: "마젠타는 황토색 맵에서, 옐로우는 이펙트 위에서 잘 보입니다.",
        scope: Device,
        kind: Kind::Choice {
            default: "magenta",
            options: ETHOS_COLOR_CHOICES,
        },
    },
    Field {
        key: "ethosAlertSize",
        tab: Alerts,
        section: "보스 기믹",
        label: "에토스 화살표 크기",
        help: "",
        scope: Device,
        kind: Kind::Number {
            default: 110.,
            min: 60.,
            max: 180.,
            step: 5.,
            unit: "px",
        },
    },
    Field {
        key: "ethosAlertRadius",
        tab: Alerts,
        section: "보스 기믹",
        label: "에토스 화살표 표시 거리",
        help: "게임 화면 가운데에서 화살표까지의 거리입니다.",
        scope: Device,
        kind: Kind::Number {
            default: 130.,
            min: 60.,
            max: 240.,
            step: 5.,
            unit: "px",
        },
    },
    toggle(
        Alerts,
        "보스 기믹",
        "ethosAlertShowText",
        Device,
        true,
        "12시/3시 등 시계 방향 및 암호 텍스트 함께 표시",
        "",
    ),
    toggle(
        Alerts,
        "보스 기믹",
        "abyssApostleAlertEnabled",
        Profile,
        true,
        "심연의 제2사도 반사 기믹 알림",
        "제2사도의 반사 대사를 인식하여 공격 반사 패턴 경고를 게임 화면 가운데에 알립니다.",
    ),
    sound(
        Alerts,
        "보스 기믹",
        "abyssApostleStartSound",
        "제2사도_반사_패턴_시작.mp3",
        "abyssApostleVolume",
        "제2사도 반사 시작 알림음",
    ),
    sound(
        Alerts,
        "보스 기믹",
        "abyssApostleEndSound",
        "제2사도_반사_패턴_종료.mp3",
        "abyssApostleVolume",
        "제2사도 반사 종료 알림음",
    ),
    volume(
        Alerts,
        "보스 기믹",
        "abyssApostleVolume",
        "제2사도 알림 음량",
    ),
    toggle(
        Alerts,
        "보스 기믹",
        "lokagosAlertEnabled",
        Profile,
        true,
        "이클립스 로카고스 기믹 알림",
        "로카고스의 대사를 인식하여 안전/회피 구역 색상을 게임 화면 가운데와 테두리에 표시합니다.",
    ),
    sound(
        Alerts,
        "보스 기믹",
        "lokagosAlertSound",
        "로카고스_기믹_알림.mp3",
        "lokagosAlertVolume",
        "로카고스 알림음",
    ),
    volume(
        Alerts,
        "보스 기믹",
        "lokagosAlertVolume",
        "로카고스 알림 음량",
    ),
    // 채팅
    toggle(
        Chat,
        "외치기 종류별 표시",
        "chatOverlayShowFreeShout",
        Device,
        true,
        "무료 외치기",
        "통합·외치기·사용자 탭과 검색에 적용합니다. 기록은 계속 모읍니다.",
    ),
    toggle(
        Chat,
        "외치기 종류별 표시",
        "chatOverlayShowPaidShout",
        Device,
        true,
        "유료 외치기",
        "",
    ),
    toggle(
        Chat,
        "외치기 종류별 표시",
        "chatOverlayShowNoticeShout",
        Device,
        true,
        "공지 외치기",
        "",
    ),
    toggle(
        Chat,
        "표시 필터",
        "chatOverlayShowNpcChat",
        Device,
        true,
        "NPC·몬스터 대사 표시",
        "",
    ),
    toggle(
        Chat,
        "표시 필터",
        "chatOverlayShowXpGain",
        Device,
        false,
        "경험치 획득 표시",
        "전체·시스템 탭에 경험치 획득 줄을 보입니다.",
    ),
    toggle(
        Chat,
        "표시 필터",
        "chatOverlayShowElsoGain",
        Device,
        false,
        "엘소 획득 표시",
        "전체·시스템 탭에 엘소 획득 줄을 보입니다.",
    ),
    toggle(
        Chat,
        "표시 필터",
        "chatOverlayHighlightScamNicknames",
        Device,
        true,
        "사칭 의심 닉네임 강조",
        "닉네임에 '：'가 들어가 일반 유저를 사칭할 위험이 있으면 색과 경고 표시로 강조합니다.",
    ),
    Field {
        key: "chatLogAutoDeleteDays",
        tab: Tab::ChatLog,
        section: "원본 보관",
        label: "오래된 채팅 로그 자동 삭제",
        help: "고른 일수가 지난 채팅 로그 파일(TWChatLog_날짜.html)을 지웁니다. 채팅 로그 폴더를 직접 정했을 때만 지우며, 오늘 파일과 아직 읽지 못한 구간이 남은 파일은 지우지 않습니다. TWeak을 켤 때와 날짜가 바뀔 때 정리합니다.",
        scope: Device,
        kind: Kind::NumberChoice {
            default: 0,
            options: CHAT_LOG_DELETE_CHOICES,
        },
    },
    Field {
        key: "diaryKeepDays",
        tab: Data,
        section: "모험 일지 데이터 보관",
        label: "자동 삭제 보관 기간",
        help: "설정된 보관 기간이 지난 오래된 모험 일지 데이터를 자동으로 삭제합니다. 바꾸면 바로, 그리고 하루마다 정리합니다.",
        scope: Device,
        kind: Kind::NumberChoice {
            default: 180,
            options: DIARY_KEEP_CHOICES,
        },
    },
    toggle(
        Tab::About,
        "버전·업데이트",
        tw_core::update::AUTO_UPDATE_KEY,
        Device,
        true,
        "자동 업데이트",
        "새 버전이 나오면 바로 받아 설치하고 TWeak을 다시 켭니다. 끄면 새 버전 소식만 알리며, 필수 업데이트는 꺼도 받습니다.",
    ),
    toggle(
        Tab::About,
        "개인정보",
        tw_core::analytics::ENABLED_KEY,
        Device,
        true,
        "익명 사용 통계 보내기",
        "어떤 기능을 얼마나 쓰는지(창 열기·단축키·앱 시작 등)를 익명 ID로 Google Analytics에 보냅니다. 채팅 내용·캐릭터 이름·파일 경로는 보내지 않습니다. 끄면 바로 멈춥니다.",
    ),
];

pub fn fields(tab: Tab) -> impl Iterator<Item = &'static Field> {
    FIELDS.iter().filter(move |f| f.tab == tab)
}

pub fn field(key: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.key == key)
}

impl Field {
    pub fn default_value(&self) -> Value {
        match self.kind {
            Kind::Toggle { default } => json!(default),
            Kind::Number { default, .. } => json!(default),
            Kind::Choice { default, .. } => json!(default),
            Kind::NumberChoice { default, .. } => json!(default),
            Kind::Sound { default, .. } => json!(default),
        }
    }

    /// 저장된 값 (모양이 맞지 않거나 없으면 기본값).
    pub fn current(&self, values: &Map<String, Value>) -> Value {
        let v = values.get(self.key);
        let ok = match (self.kind, v) {
            (Kind::Toggle { .. }, Some(Value::Bool(_))) => true,
            (Kind::Number { min, max, .. }, Some(Value::Number(n))) => {
                n.as_f64().is_some_and(|n| (min..=max).contains(&n))
            }
            (Kind::Choice { options, .. }, Some(Value::String(s))) => {
                options.iter().any(|(k, _)| k == s)
            }
            // 고르기 목록에 없는 값(기존 앱에서 직접 적은 일수)도 그대로 쓴다.
            (Kind::NumberChoice { .. }, Some(Value::Number(n))) => {
                n.as_i64().is_some_and(|v| v >= 0)
            }
            (Kind::Sound { .. }, Some(Value::String(s))) => !s.is_empty(),
            _ => false,
        };
        if ok {
            v.cloned().unwrap_or(Value::Null)
        } else {
            self.default_value()
        }
    }

    pub fn is_on(&self, values: &Map<String, Value>) -> bool {
        self.current(values).as_bool() == Some(true)
    }

    /// 한 칸 올리거나 내린 값 (범위 안으로 맞춘다). 숫자 항목이 아니면 `None`.
    pub fn stepped(&self, values: &Map<String, Value>, up: bool) -> Option<Value> {
        let Kind::Number { min, max, step, .. } = self.kind else {
            return None;
        };
        let now = self.current(values).as_f64()?;
        let next = if up { now + step } else { now - step };
        let next = (next / step).round() * step;
        Some(number_value(next.clamp(min, max)))
    }
}

/// 정수면 정수로 저장한다 (기존 앱 JSON과 같은 모양).
fn number_value(n: f64) -> Value {
    if n.fract() == 0.0 && n.abs() < 9e15 {
        json!(n as i64)
    } else {
        json!(n)
    }
}

/// 숫자 표시 (천 단위 쉼표).
pub fn format_number(v: &Value, unit: &str) -> String {
    let n = v.as_f64().unwrap_or(0.0);
    let whole = n.round() as i64;
    let digits = whole.abs().to_string();
    let mut grouped = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(c);
    }
    let sign = if whole < 0 { "-" } else { "" };
    format!("{sign}{grouped}{unit}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_scoped_like_the_store() {
        use tw_store::device_config::is_device_key;
        use tw_store::profiles::keys::is_profile_setting;
        for (i, f) in FIELDS.iter().enumerate() {
            assert!(
                FIELDS[i + 1..].iter().all(|g| g.key != f.key),
                "{} 중복",
                f.key
            );
            match f.scope {
                Scope::Device => assert!(is_device_key(f.key), "{}", f.key),
                Scope::Profile => assert!(is_profile_setting(f.key), "{}", f.key),
            }
        }
    }

    #[test]
    fn reads_defaults_and_steps_within_range() {
        let f = field("xpAutoPauseSeconds").unwrap();
        let mut v = Map::new();
        assert_eq!(f.current(&v), json!(60.0));
        v.insert("xpAutoPauseSeconds".into(), json!(300));
        assert_eq!(f.stepped(&v, true), Some(json!(300)));
        assert_eq!(f.stepped(&v, false), Some(json!(290)));
        // 범위 밖이거나 모양이 틀린 값은 기본값으로 본다.
        v.insert("xpAutoPauseSeconds".into(), json!(5));
        assert_eq!(f.current(&v), json!(60.0));
        let mode = field("sidebarPosition").unwrap();
        v.insert("sidebarPosition".into(), json!("위"));
        assert_eq!(mode.current(&v), json!("right"));
        assert_eq!(format_number(&json!(2_000_000), ""), "2,000,000");
        assert_eq!(format_number(&json!(60), "초"), "60초");
    }
}
