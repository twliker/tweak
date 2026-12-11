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
    About,
}

impl Tab {
    pub const ALL: [Tab; 8] = [
        Tab::General,
        Tab::Hud,
        Tab::Alerts,
        Tab::Chat,
        Tab::ChatLog,
        Tab::Hotkeys,
        Tab::Data,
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

use Scope::{Device, Profile};
use Tab::{Alerts, Chat, General, Hud};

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
        "",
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
