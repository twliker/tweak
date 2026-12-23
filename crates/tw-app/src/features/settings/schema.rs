//! 설정 창에 보이는 항목 표. 새 설정을 더할 때는 이 표에 한 줄을 더한다 (화면·저장 코드는 그대로).
//!
//! 값의 이름·기본값·범위는 기존 TW-Overlay(`config.ts`의 `DEFAULT_CONFIG`·범위 표, `profile-defaults.json`)와 같다.

use serde_json::{Map, Value, json};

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
    /// 설명이 붙은 동그란 고르기 (값, 이름, 설명)
    Radio {
        default: &'static str,
        options: &'static [(&'static str, &'static str, &'static str)],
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
    /// 묶음 안의 소제목
    pub section: &'static str,
    pub label: &'static str,
    pub help: &'static str,
    pub scope: Scope,
    pub kind: Kind,
}

const fn toggle(
    section: &'static str,
    key: &'static str,
    scope: Scope,
    default: bool,
    label: &'static str,
    help: &'static str,
) -> Field {
    Field {
        key,
        section,
        label,
        help,
        scope,
        kind: Kind::Toggle { default },
    }
}

#[allow(clippy::too_many_arguments)]
const fn number(
    section: &'static str,
    key: &'static str,
    (default, min, max, step): (f64, f64, f64, f64),
    unit: &'static str,
    label: &'static str,
    help: &'static str,
) -> Field {
    Field {
        key,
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
    section: &'static str,
    key: &'static str,
    default: &'static str,
    volume: &'static str,
    label: &'static str,
) -> Field {
    Field {
        key,
        section,
        label,
        help: "",
        scope: Scope::Device,
        kind: Kind::Sound { default, volume },
    }
}

/// 미리듣기 카드 이름표와 "소리 없음"이어도 카드를 띄우는지 (기존 `previewAlertSound`의 `label`·`allowNone`)
pub fn preview_label(key: &str) -> (&'static str, bool) {
    match key {
        "waveMonsterWarningSound" => ("몬스터 웨이브 종료 대기 알림", true),
        "questCompleteAlertSound" => ("도전과제 완료 알림", false),
        "abyssTreasureAlertSound" => ("심연의 보물창고 완료 알림", false),
        "specialMonsterAlertSound" => ("공허 특별 몬스터 출현 알림", false),
        "abandonedAlertSound" => ("어밴던로드 10회 완료 알림", false),
        "golgothaAlertSound" => ("골고다 강력한 적 출현 알림", false),
        "ethosAlertSound" => ("에토스 기믹 알림", false),
        "abyssApostleStartSound" => ("제2사도 반사 시작", false),
        "abyssApostleEndSound" => ("제2사도 반사 종료", false),
        "lokagosAlertSound" => ("로카고스 기믹 알림", false),
        "architectLaserAlertSound" => ("설계자 레이저 패턴", false),
        "architectMoveAlertSound" => ("설계자 자리 이동 패턴", false),
        "goetiaAlertSound" => ("고이티아 화염 패턴", false),
        // 경험치 HUD·버프 타이머 창의 미리듣기와 같은 이름표
        "essenceAlertSound" => ("경험의 정수 버프 확인", false),
        "xpEfficiencyAlertSound" => ("경험치 감소 확인", false),
        "buffTimerSound" => ("버프 타이머 테스트", false),
        _ => (tw_core::alert_toast::PREVIEW_LABEL, false),
    }
}

/// 이 PC 알림음 크기 (0~100%, 기본 40)
const fn volume(section: &'static str, key: &'static str, label: &'static str) -> Field {
    Field {
        key,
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
    ("magenta", "핫 핑크 / 마젠타 (황토색 맵 최고 대비)"),
    ("yellow", "네온 옐로우 / 형광 (이펙트 관통)"),
    ("cyan", "네온 시안 (클래식 블루)"),
    ("red", "퓨어 레드 (강렬한 경보)"),
];

use Scope::{Device, Profile};

/// 일지 보관 기간 (기존 `diary-keep-days-input`)
pub const DIARY_KEEP_CHOICES: &[(i64, &str)] = &[
    (30, "30일 보관"),
    (90, "90일 보관"),
    (180, "180일 보관 (기본)"),
    (365, "1년 보관"),
    (0, "영구 보관"),
];

/// 실행 창 배치 (값, 이름, 설명)
pub const LAUNCHER_MODES: &[(&str, &str, &str)] = &[
    ("left", "왼쪽 배치", "게임 창 왼쪽에 붙음"),
    ("right", "오른쪽 배치", "게임 창 오른쪽에 붙음 (기본)"),
    ("dock", "하단 독(Dock) 배치", "게임창 하단 중앙에 독바 노출"),
    (
        "dock-top",
        "상단 독(Dock) 배치",
        "게임창 상단 중앙에 독바 노출",
    ),
];

pub const FIELDS: &[Field] = &[
    Field {
        key: "sidebarPosition",
        section: "사이드바 배치 설정",
        label: "실행 창 배치",
        help: "게임 창 옆에 붙는 사이드바 또는 게임 창 위·아래의 Dock 중에서 고릅니다.",
        scope: Device,
        kind: Kind::Radio {
            default: "right",
            options: LAUNCHER_MODES,
        },
    },
    toggle(
        "사이드바 배치 설정",
        "showSidebarToastOnOverlay",
        Device,
        false,
        "사이드 모드일 때 게임 화면에 알림 표시",
        "사이드(왼쪽/오른쪽) 모드 사용 시, 알림 토스트를 사이드바 대신 게임 화면 위에 표시합니다. (소리는 사이드바에서만 1회 재생)",
    ),
    toggle(
        "공통 알림 정책 및 소리",
        "masterMute",
        Device,
        false,
        "모든 소리 음소거 (Master Mute)",
        "보스, 버프, 숙제, 계산기 등 프로그램의 모든 알림음과 효과음을 일괄 차단합니다. (시각 알림은 유지)",
    ),
    toggle(
        "공통 알림 정책 및 소리",
        "notifyWhenGameClosed",
        Device,
        false,
        "테일즈위버 게임이 꺼져도 알림 받기",
        "게임이 실행 중이지 않을 때에도 필드보스 및 커스텀 알림(소리 및 윈도우 알림)을 정상 수신합니다.",
    ),
    toggle(
        "공통 알림 정책 및 소리",
        crate::messenger_watch::ENABLED_KEY,
        Device,
        true,
        "1:1 대화 상대 닮은 아이디 경고",
        "1:1 메신저 상대 아이디가 에타 랭킹의 다른 아이디와 헷갈리게 닮았으면 알려 줍니다.",
    ),
    toggle(
        "게임 종료 리마인더",
        "gameExitReminderEnabled",
        Device,
        false,
        "게임 종료 시 리마인더 표시",
        "게임 종료 시 프로필별 남은 숙제와 안내 메시지를 보여줍니다.",
    ),
    toggle(
        "창 동작",
        "followGameWindow",
        Device,
        true,
        "게임창 따라가기",
        "켜면 게임창 기준 위치를 유지하고, 끄면 현재 화면 위치에 고정합니다.",
    ),
    toggle(
        "창 동작",
        "windowSnapEnabled",
        Device,
        false,
        "창끼리 모서리 맞춤",
        "창을 끌어 놓으면 가까운 다른 도구·채팅창의 모서리에 맞춥니다.",
    ),
    Field {
        key: "volumeContentsChecker",
        section: "기능별 음량",
        label: "숙제 체크리스트 효과음 볼륨",
        help: "* 개별 숙제 완료 시 재생되는 소리의 크기입니다.",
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
        section: "기능별 음량",
        label: "계산기 및 일지 기록 효과음 볼륨",
        help: "* 마정석/보스 일지 기록 시 재생되는 소리의 크기입니다.",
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
        "앱 동작",
        "autoLaunch",
        Device,
        false,
        "윈도우 시작 시 실행",
        "컴퓨터를 켜면 TWeak을 자동으로 실행합니다.",
    ),
    toggle(
        "앱 동작",
        "autoOpenContentsChecker",
        Device,
        false,
        "숙제창 상태 유지 및 자동 복원",
        "숙제창을 열어둔 상태에서 게임을 종료하면 다음 실행 때 다시 엽니다.",
    ),
    Field {
        key: "width",
        section: super::BROWSER_SECTION,
        label: "오버레이 너비",
        help: "",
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
        section: super::BROWSER_SECTION,
        label: "오버레이 높이",
        help: "",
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
        "HUD 표시",
        "showHudShortcuts",
        Device,
        true,
        "HUD 컴포넌트 단축키 뱃지 표시",
        "스톱워치, 경험치, 어밴던로드, 오늘의 요약, 버프 타이머 등 각 HUD 위젯에 제어 단축키(C+S+S 등) 미니 뱃지를 표시합니다.",
    ),
    // HUD — 경험치
    toggle(
        "경험치 HUD",
        "xpAutoStart",
        Profile,
        false,
        "경험치 세션 자동 시작",
        "",
    ),
    toggle(
        "경험치 HUD",
        "xpAutoPauseEnabled",
        Profile,
        true,
        "휴식 자동 감지",
        "",
    ),
    number(
        "경험치 HUD",
        "xpAutoPauseSeconds",
        (60., 30., 300., 10.),
        "초",
        "경험치 미획득 시간",
        "",
    ),
    toggle(
        "경험치 HUD",
        "xpEfficiencyAlertEnabled",
        Profile,
        true,
        "경험치 감소 감지",
        "최근 효율이 평균보다 크게 떨어지면 알립니다.",
    ),
    number(
        "경험치 HUD",
        "xpEfficiencyDropPercent",
        (20., 10., 50., 5.),
        "%",
        "평균보다 낮아지면",
        "",
    ),
    number(
        "경험치 HUD",
        "xpEfficiencyMinAmount",
        (2_000_000., 0., 100_000_000., 500_000.),
        "",
        "알림 최소 기준",
        "",
    ),
    toggle(
        "경험치 HUD",
        "essenceAlertEnabled",
        Profile,
        true,
        "경험의 정수 버프 미감지 알림",
        "경험치 100억마다 경험의 정수 교환이 보이지 않으면 게임 화면 가운데에 카드와 효과음을 냅니다.",
    ),
    sound(
        "경험치 HUD",
        "essenceAlertSound",
        "orb.mp3",
        "essenceAlertVolume",
        "경험의 정수 알림음",
    ),
    volume("경험치 HUD", "essenceAlertVolume", "경험의 정수 알림 음량"),
    sound(
        "경험치 HUD",
        "xpEfficiencyAlertSound",
        "orb.mp3",
        "xpEfficiencyAlertVolume",
        "경험치 감소 알림음",
    ),
    volume(
        "경험치 HUD",
        "xpEfficiencyAlertVolume",
        "경험치 감소 알림 음량",
    ),
    // HUD — 버프
    toggle(
        "버프 타이머",
        "buffTimerEnabled",
        Profile,
        true,
        "버프 타이머 사용",
        "버프별 사용 여부와 알림 시점은 버프 타이머 창에서 고릅니다.",
    ),
    toggle(
        "버프 타이머",
        "buffTimerVisualAlert",
        Profile,
        true,
        "끝나기 전 깜빡임",
        "",
    ),
    toggle(
        "버프 타이머",
        "buffTimerAudioAlert",
        Profile,
        true,
        "끝나기 전 알림음",
        "",
    ),
    toggle(
        "버프 타이머",
        "buffTimerCenterAlert",
        Profile,
        true,
        "화면 가운데 큰 알림",
        "",
    ),
    sound(
        "버프 타이머",
        "buffTimerSound",
        "orb.mp3",
        "buffTimerVolume",
        "버프 알림음",
    ),
    volume("버프 타이머", "buffTimerVolume", "버프 알림 음량"),
    // HUD — 필드
    toggle(
        "필드 HUD",
        "abandonedEnabled",
        Profile,
        true,
        "어밴던로드 HUD",
        "",
    ),
    number(
        "필드 HUD",
        "abandonedAutoHideMinutes",
        (10., 0., 1_440., 1.),
        "분",
        "어밴던로드 HUD 자동 숨김 (0이면 숨기지 않음)",
        "",
    ),
    toggle(
        super::HUD_LIST_SECTION,
        "digsiteHudEnabled",
        Profile,
        true,
        "발굴지 현황 HUD",
        "입장 후 5분 동안 보상과 포탈 방문 현황 표시",
    ),
    toggle(
        super::game_alarms::SUPPLY_SECTION,
        "supplyHelperEnabled",
        Profile,
        true,
        "암호 감지 시 밟을 색상과 순서 표시",
        "",
    ),
    // 알림
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "abandonedAlertEnabled",
        Profile,
        true,
        "어밴던로드 10회 완료 알림",
        "어밴던로드 지역 도전이 10회에 도달하면 카드와 효과음을 출력합니다. 효과음만 끄려면 알림음을 '사용 안 함'으로 고르세요.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "abandonedAlertSound",
        "orb.mp3",
        "abandonedAlertVolume",
        "어밴던로드 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "abandonedAlertVolume",
        "어밴던로드 알림 음량",
    ),
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "specialMonsterAlertEnabled",
        Profile,
        true,
        "공허 특별 몬스터 출현 알림",
        "공허의 영역 필드에 특별 몬스터 출현 감지 시 카드와 효과음을 출력합니다.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "specialMonsterAlertSound",
        "orb.mp3",
        "specialMonsterAlertVolume",
        "특별 몬스터 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "specialMonsterAlertVolume",
        "특별 몬스터 알림 음량",
    ),
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "golgothaAlertEnabled",
        Profile,
        true,
        "골고다 강력한 적(선봉대 부대장) 출현 알림",
        "골고다의 협곡에서 강력한 적 출현 감지 시 카드와 효과음을 출력합니다.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "golgothaAlertSound",
        "orb.mp3",
        "golgothaAlertVolume",
        "골고다 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "golgothaAlertVolume",
        "골고다 알림 음량",
    ),
    // 알림 — 콘텐츠
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "waveMonsterWarningEnabled",
        Profile,
        true,
        "몬스터 웨이브 종료 대기 알림",
        "잔존 몬스터 안내 문구 감지 시 화면 경고와 효과음을 표시합니다.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "waveMonsterWarningSound",
        "orb.mp3",
        "waveMonsterWarningVolume",
        "웨이브 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "waveMonsterWarningVolume",
        "웨이브 알림 음량",
    ),
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "questCompleteAlertEnabled",
        Profile,
        true,
        "도전과제 완료 알림",
        "대장간·골고다·공허 목표 완료 시 카드와 효과음을 표시합니다.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "questCompleteAlertSound",
        "orb.mp3",
        "questCompleteAlertVolume",
        "도전과제 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "questCompleteAlertVolume",
        "도전과제 알림 음량",
    ),
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "abyssTreasureAlertEnabled",
        Profile,
        true,
        "심연의 보물창고 완료 알림",
        "완료 카드와 3분 후 퇴장 안내에 사용할 효과음을 설정합니다.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "abyssTreasureAlertSound",
        "orb.mp3",
        "abyssTreasureAlertVolume",
        "보물창고 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "abyssTreasureAlertVolume",
        "보물창고 알림 음량",
    ),
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "pittaHillAlertEnabled",
        Profile,
        true,
        "팔색조 언덕 5회 완료",
        "SS 등급 5회차에 들어가면 게임 화면 가운데에 카드를 보입니다.",
    ),
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "numberGuessHelperEnabled",
        Device,
        true,
        "고대 렐릭의 성소 숫자 맞추기 도우미",
        "UP&DOWN 미션이 시작되면 남은 범위와 다음에 넣을 숫자를 게임 화면 위쪽에 보입니다.",
    ),
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        crate::dungeon_timer::ENABLED_KEY,
        Device,
        true,
        "던전 클리어 시간 알림",
        "아페티리아·어비스 심층·신조의 둥지·최후의 결전·환희·슬픔·이클립스 보스의 시작부터 클리어까지 시간을 재어 지난 판·최고 기록·최근 7일 평균과 함께 알려 줍니다.",
    ),
    // 알림 — 보스 기믹
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "ethosAlertEnabled",
        Profile,
        true,
        "이클립스 에토스 기믹 알림",
        "에토스의 대사를 인식하여 피해야 할 방향(8방향 화살표)을 오버레이 중앙에 표시합니다.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "ethosAlertSound",
        "에코스_기믹_알림.mp3",
        "ethosAlertVolume",
        "에토스 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "ethosAlertVolume",
        "에토스 알림 음량",
    ),
    Field {
        key: "ethosAlertColor",
        section: super::game_alarms::GIMMICK_SECTION,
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
        section: super::game_alarms::GIMMICK_SECTION,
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
        section: super::game_alarms::GIMMICK_SECTION,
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
        super::game_alarms::GIMMICK_SECTION,
        "ethosAlertShowText",
        Device,
        true,
        "12시/3시 등 시계 방향 및 암호 텍스트 함께 표시",
        "",
    ),
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "abyssApostleAlertEnabled",
        Profile,
        true,
        "심연의 제2사도 반사 기믹 알림",
        "제2사도의 반사 대사를 인식하여 공격 반사 패턴 경고를 화면 중앙에 알립니다.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "abyssApostleStartSound",
        "제2사도_반사_패턴_시작.mp3",
        "abyssApostleVolume",
        "제2사도 반사 시작 알림음",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "abyssApostleEndSound",
        "제2사도_반사_패턴_종료.mp3",
        "abyssApostleVolume",
        "제2사도 반사 종료 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "abyssApostleVolume",
        "제2사도 알림 음량",
    ),
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "lokagosAlertEnabled",
        Profile,
        true,
        "이클립스 로카고스 기믹 알림",
        "로카고스의 대사를 인식하여 안전/회피 구역 색상을 화면 중앙 및 테두리에 표시합니다.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "lokagosAlertSound",
        "로카고스_기믹_알림.mp3",
        "lokagosAlertVolume",
        "로카고스 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "lokagosAlertVolume",
        "로카고스 알림 음량",
    ),
    // 보스 패턴 (TWeak 추가)
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "architectLaserAlertEnabled",
        Device,
        true,
        "설계자 레이저 패턴 알림",
        "설계자가 레이저 대사를 외치면 화면 경고와 음성으로 알립니다.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "architectLaserAlertSound",
        tw_core::mechanic_alert::ARCHITECT_LASER_SOUND,
        "architectLaserAlertVolume",
        "설계자 레이저 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "architectLaserAlertVolume",
        "설계자 레이저 알림 음량",
    ),
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "architectMoveAlertEnabled",
        Device,
        true,
        "설계자 자리 이동 패턴 알림",
        "설계자가 자리 이동 대사를 외치면 화면 경고와 음성으로 알립니다.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "architectMoveAlertSound",
        tw_core::mechanic_alert::ARCHITECT_MOVE_SOUND,
        "architectMoveAlertVolume",
        "설계자 자리 이동 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "architectMoveAlertVolume",
        "설계자 자리 이동 알림 음량",
    ),
    toggle(
        super::game_alarms::GIMMICK_SECTION,
        "goetiaAlertEnabled",
        Device,
        true,
        "아페티리아 고이티아 화염 패턴 알림",
        "고이티아가 화염 공격 대사를 외치면 화면 경고와 음성으로 알립니다.",
    ),
    sound(
        super::game_alarms::GIMMICK_SECTION,
        "goetiaAlertSound",
        tw_core::mechanic_alert::GOETIA_SOUND,
        "goetiaAlertVolume",
        "고이티아 알림음",
    ),
    volume(
        super::game_alarms::GIMMICK_SECTION,
        "goetiaAlertVolume",
        "고이티아 알림 음량",
    ),
    // 채팅
    toggle(
        "외치기 종류별 표시",
        "chatOverlayShowFreeShout",
        Device,
        true,
        "무료 외치기",
        "통합·외치기·사용자 탭과 검색에 적용됩니다. 기록은 계속 수집됩니다.",
    ),
    toggle(
        "외치기 종류별 표시",
        "chatOverlayShowPaidShout",
        Device,
        true,
        "유료 외치기",
        "",
    ),
    toggle(
        "외치기 종류별 표시",
        "chatOverlayShowNoticeShout",
        Device,
        true,
        "공지 외치기",
        "",
    ),
    toggle(
        "NPC / 몬스터 대사 필터 설정",
        "chatOverlayShowNpcChat",
        Device,
        true,
        "채팅 오버레이에 NPC 및 몬스터 대사 표시",
        "* 필터 대상: 데스포이나, 신조, 키시니크, 에레오스, 로카고스, 마티아, 티로로스, 라이코스, 체리아, 실반, 샐리온, 실라이론, 샐레아나, 루미너스, 크라모르 및 공백이 포함된 보스/기믹 몬스터 대사",
    ),
    toggle(
        "경험치 / 엘소(Elso) 습득 필터 설정",
        "chatOverlayShowXpGain",
        Device,
        false,
        "채팅 오버레이에 경험치 습득 표시",
        "채팅 오버레이의 전체 및 시스템 탭에 경험치 획득 정보 로그를 실시간으로 출력합니다.",
    ),
    toggle(
        "경험치 / 엘소(Elso) 습득 필터 설정",
        "chatOverlayShowElsoGain",
        Device,
        false,
        "채팅 오버레이에 엘소(Elso) 습득 표시",
        "채팅 오버레이의 전체 및 시스템 탭에 엘소(귀속 재화) 획득 정보 로그를 실시간으로 출력합니다.",
    ),
    toggle(
        "사칭 의심 닉네임 강조 설정",
        "chatOverlayHighlightScamNicknames",
        Device,
        true,
        "사칭 의심 닉네임 강조 표시",
        "* 강조 대상: 닉네임에 특수 문자 콜론('：')이 포함되어 일반 유저 사칭 위험이 있는 경우, 닉네임 색상 변경, 빨간 점선 테두리 및 ⚠️ 경고 배지를 표시합니다.",
    ),
    Field {
        key: "chatLogAutoDeleteDays",
        section: "원본 보관",
        label: "오래된 채팅 로그 자동 삭제",
        help: "* 0으로 설정하면 자동 삭제 기능이 비활성화됩니다. (기본값: 0)\n자동 삭제가 실행되는 시점\n앱 실행 시 — TWeak을 시작할 때 설정된 기간이 지난 로그를 즉시 정리합니다.\n매일 자정 — 날짜가 바뀔 때마다 백그라운드에서 자동으로 정리합니다.\n* 저장 후 즉시 적용하려면 앱을 재시작하세요.",
        scope: Device,
        kind: Kind::Number {
            default: 0.,
            min: 0.,
            max: 3650.,
            step: 1.,
            unit: "일 지난 로그 삭제",
        },
    },
    Field {
        key: "diaryKeepDays",
        section: "모험 일지 데이터 보관 설정",
        label: "자동 삭제 보관 기간",
        help: "설정된 보관 기간이 지난 오래된 모험 일지 데이터를 자동으로 삭제합니다. 바꾸면 바로, 그리고 하루마다 정리합니다.",
        scope: Device,
        kind: Kind::NumberChoice {
            default: 180,
            options: DIARY_KEEP_CHOICES,
        },
    },
    toggle(
        "버전·업데이트",
        tw_core::update::AUTO_UPDATE_KEY,
        Device,
        true,
        "자동 업데이트",
        "새 버전 발견 시 백그라운드에서 자동 다운로드",
    ),
    toggle(
        "개인정보",
        tw_core::analytics::ENABLED_KEY,
        Device,
        true,
        "사용 통계 전송",
        "개인정보·채팅 없이 기능 사용 패턴을 Google Analytics로 전송합니다.",
    ),
];

pub fn fields(section: &str) -> impl Iterator<Item = &'static Field> {
    FIELDS.iter().filter(move |f| f.section == section)
}

/// 이름 앞에 붙는 아이콘 (기존 화면에서 아이콘이 있던 항목만)
pub fn icon(key: &str) -> Option<&'static str> {
    Some(match key {
        "autoLaunch" => "power",
        "autoOpenContentsChecker" => "list-checks",
        "followGameWindow" => "move",
        tw_core::analytics::ENABLED_KEY => "chart-column",
        _ => return None,
    })
}

pub fn field(key: &str) -> Option<&'static Field> {
    FIELDS.iter().find(|f| f.key == key)
}

impl Field {
    pub fn default_value(&self) -> Value {
        match self.kind {
            Kind::Toggle { default } => json!(default),
            Kind::Number { default, .. } => json!(default),
            Kind::Choice { default, .. } | Kind::Radio { default, .. } => json!(default),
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
            (Kind::Radio { options, .. }, Some(Value::String(s))) => {
                options.iter().any(|(k, ..)| k == s)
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

    /// 숫자 항목에 적을 값 (범위 안으로)
    pub fn number(&self, value: f64) -> Option<Value> {
        let Kind::Number { min, max, .. } = self.kind else {
            return None;
        };
        Some(number_value(value.clamp(min, max)))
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
        assert_eq!(f.number(900.), Some(json!(300)));
        assert_eq!(f.number(290.), Some(json!(290)));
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
