//! 기능 계약 — 설정 공유 파일 (기존 `modules/settingsShare.ts`·`companionFiles.ts`)
//!
//! - 배치·외관·알림의 정해진 항목([`FIELDS`])만 주고받는다. 개인 기록·키워드·연동·경로·창 열림 상태·단축키와
//!   글꼴·소리 파일은 담지 않는다. 파일 모양은 기존 앱과 같아(`tw-overlay-settings`, version 1) 기존 앱이 만든 파일도 읽는다.
//! - 모르는 칸, 다른 버전, 고른 묶음 밖의 항목, 올바르지 않은 값이 하나라도 있으면 파일 전체를 거절한다.
//! - 지금 값과 비교([`changes`])한 뒤에만 적용한다. 비교한 뒤 관련 값이 바뀌었는지는 [`baseline`]으로 안다.
//!   창마다 따로 있는 값(위치·크기·알림 자리)은 파일에 없는 창의 지금 값을 지킨다([`patch`]).
//! - 값은 모두 기존 앱 모양이다. TWeak의 위치 저장 모양으로 바꾸는 일은 앱이 한다.
//! - 기존과 다른 점: 기존 검사는 에토스 색(`magenta` 같은 이름)과 10만이 넘는 사냥 효율 최소 기준을 걸러 공유되지
//!   않았다. 여기서는 주고받는다.

use serde_json::{Map, Value, json};

use Kind::*;
use ShareGroup::*;

pub const FORMAT: &str = "tw-overlay-settings";
pub const MAX_BYTES: usize = 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ShareGroup {
    Layout,
    Appearance,
    Alerts,
}

impl ShareGroup {
    pub const ALL: [ShareGroup; 3] = [Self::Layout, Self::Appearance, Self::Alerts];

    pub fn key(self) -> &'static str {
        match self {
            Self::Layout => "layout",
            Self::Appearance => "appearance",
            Self::Alerts => "alerts",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Layout => "배치",
            Self::Appearance => "외관",
            Self::Alerts => "알림",
        }
    }

    fn from_key(key: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|g| g.key() == key)
    }
}

/// 창마다 두는 값의 두 축
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    Relative,
    Screen,
    Size,
}

impl Place {
    fn axes(self) -> [&'static str; 2] {
        match self {
            Place::Relative => ["offsetX", "offsetY"],
            Place::Screen => ["x", "y"],
            Place::Size => ["width", "height"],
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Toggle,
    Number {
        min: f64,
        max: f64,
    },
    /// 창 너비·높이
    Size,
    /// 정수 초·분 목록
    Seconds,
    Font,
    Color,
    Colors,
    EthosColor,
    /// `left`와 이 축으로 적는 HUD 자리
    Hud(&'static str),
    Windows(Place),
    /// 알림 자리
    Anchors,
}

pub struct ShareField {
    pub group: ShareGroup,
    pub key: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    /// 기존 앱 기본값 (JSON, 없으면 빈 글)
    default: &'static str,
}

impl ShareField {
    pub fn default_value(&self) -> Option<Value> {
        serde_json::from_str(self.default).ok()
    }
}

const fn f(
    group: ShareGroup,
    key: &'static str,
    label: &'static str,
    kind: Kind,
    default: &'static str,
) -> ShareField {
    ShareField {
        group,
        key,
        label,
        kind,
        default,
    }
}

pub const FIELDS: &[ShareField] = &[
    f(
        Layout,
        "positions",
        "창모드 창 위치",
        Windows(Place::Relative),
        "",
    ),
    f(
        Layout,
        "windowedFullscreenPositions",
        "전체화면 창 위치",
        Windows(Place::Relative),
        "",
    ),
    f(
        Layout,
        "fixedWindowPositions",
        "고정 창 위치",
        Windows(Place::Screen),
        "",
    ),
    f(
        Layout,
        "managedWindowSizes",
        "도구 창 크기",
        Windows(Place::Size),
        "",
    ),
    f(Layout, "chatOverlayWidth", "메인 채팅 너비", Size, "450"),
    f(Layout, "chatOverlayHeight", "메인 채팅 높이", Size, "400"),
    f(Layout, "chatOverlaySubWidth", "보조 1 너비", Size, "450"),
    f(Layout, "chatOverlaySubHeight", "보조 1 높이", Size, "400"),
    f(Layout, "chatOverlaySub2Width", "보조 2 너비", Size, "450"),
    f(Layout, "chatOverlaySub2Height", "보조 2 높이", Size, "400"),
    f(Layout, "focusedChatWidth", "집중 채팅 너비", Size, "460"),
    f(Layout, "focusedChatHeight", "집중 채팅 높이", Size, "720"),
    f(Layout, "contentsCheckerWidth", "숙제창 너비", Size, ""),
    f(Layout, "contentsCheckerHeight", "숙제창 높이", Size, ""),
    f(Layout, "xpWidgetPos", "경험치 HUD 위치", Hud("bottom"), ""),
    f(
        Layout,
        "buffTimerHudPos",
        "버프 HUD 위치",
        Hud("bottom"),
        "",
    ),
    f(
        Layout,
        "todaySummaryHudPos",
        "오늘 요약 위치",
        Hud("top"),
        "",
    ),
    f(
        Layout,
        "abandonedWidgetPos",
        "어벤던 HUD 위치",
        Hud("bottom"),
        "",
    ),
    f(
        Layout,
        "digsiteWidgetPos",
        "발굴지 HUD 위치",
        Hud("bottom"),
        "",
    ),
    f(
        Layout,
        "forgeQuestHudPos",
        "퀘스트 HUD 위치",
        Hud("bottom"),
        "",
    ),
    f(Layout, "pinnedNotePos", "메모 위치", Hud("top"), ""),
    f(
        Appearance,
        "chatOverlayFontFamily",
        "메인 채팅 글꼴",
        Font,
        r#""system""#,
    ),
    f(
        Appearance,
        "chatOverlaySubFontFamily",
        "보조 1 글꼴",
        Font,
        r#""""#,
    ),
    f(
        Appearance,
        "chatOverlaySub2FontFamily",
        "보조 2 글꼴",
        Font,
        r#""""#,
    ),
    f(
        Appearance,
        "chatOverlayFontSize",
        "메인 채팅 글자 크기",
        Number { min: 8., max: 72. },
        "14",
    ),
    f(
        Appearance,
        "chatOverlaySubFontSize",
        "보조 1 글자 크기",
        Number { min: 0., max: 72. },
        "0",
    ),
    f(
        Appearance,
        "chatOverlaySub2FontSize",
        "보조 2 글자 크기",
        Number { min: 0., max: 72. },
        "0",
    ),
    f(
        Appearance,
        "chatOverlayOpacity",
        "메인 채팅 불투명도",
        Number { min: 0.2, max: 1. },
        "0.8",
    ),
    f(
        Appearance,
        "chatOverlaySubOpacity",
        "보조 1 불투명도",
        Number { min: 0.2, max: 1. },
        "0.8",
    ),
    f(
        Appearance,
        "chatOverlaySub2Opacity",
        "보조 2 불투명도",
        Number { min: 0.2, max: 1. },
        "0.8",
    ),
    f(
        Appearance,
        "todaySummaryOpacity",
        "오늘의 요약 불투명도",
        Number { min: 0.2, max: 1. },
        "1",
    ),
    f(
        Appearance,
        "chatOverlayColorGeneral",
        "일반 채팅 색",
        Color,
        r##""#ffffff""##,
    ),
    f(
        Appearance,
        "chatOverlayColorWhisper",
        "귓속말 색",
        Color,
        r##""#64ff64""##,
    ),
    f(
        Appearance,
        "chatOverlayColorTeam",
        "팀 채팅 색",
        Color,
        r##""#f7b73c""##,
    ),
    f(
        Appearance,
        "chatOverlayColorClub",
        "클럽 채팅 색",
        Color,
        r##""#94ddfa""##,
    ),
    f(
        Appearance,
        "chatOverlayColorShout",
        "외치기 색",
        Color,
        r##""#c896c8""##,
    ),
    f(
        Appearance,
        "chatCompactDisplay",
        "채팅 간단 표시",
        Toggle,
        "false",
    ),
    f(
        Appearance,
        "chatNicknameNotesCompact",
        "메모 간단 표시",
        Toggle,
        "false",
    ),
    f(
        Appearance,
        "chatEtaColorsEnabled",
        "에타 구간 색상",
        Toggle,
        "false",
    ),
    f(
        Appearance,
        "chatEtaColors",
        "에타 색상",
        Colors,
        r##"["#94a3b8", "#60a5fa", "#34d399", "#a78bfa", "#facc15"]"##,
    ),
    f(
        Appearance,
        "pinnedNoteFontSize",
        "고정 메모 글자 크기",
        Number { min: 12., max: 28. },
        "14",
    ),
    f(
        Appearance,
        "pinnedNoteColor",
        "고정 메모 글자 색",
        Color,
        r##""#ffffff""##,
    ),
    f(
        Appearance,
        "pinnedNoteBackground",
        "고정 메모 배경",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "notificationPositions",
        "알림 위치",
        Anchors,
        r#"{"center":"default","buff":"default","hunting":"default","toast":"default"}"#,
    ),
    f(
        Alerts,
        "fieldBossNotifyEnabled",
        "필드보스 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "fieldBossNotifyOffsets",
        "필드보스 사전 알림",
        Seconds,
        "[5]",
    ),
    f(
        Alerts,
        "fieldBossNotifyVolume",
        "필드보스 음량",
        Number { min: 0., max: 100. },
        "30",
    ),
    f(Alerts, "wordAlarmEnabled", "지정 단어 알림", Toggle, "true"),
    f(
        Alerts,
        "wordAlarmVolume",
        "지정 단어 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(
        Alerts,
        "buffTimerAudioAlert",
        "버프 소리 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "buffTimerVisualAlert",
        "버프 화면 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "buffTimerWarnSeconds",
        "버프 사전 알림",
        Seconds,
        "[60, 10]",
    ),
    f(
        Alerts,
        "buffTimerVolume",
        "버프 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(
        Alerts,
        "xpEfficiencyAlertEnabled",
        "사냥 효율 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "xpEfficiencyDropPercent",
        "사냥 효율 감소 기준",
        Number { min: 10., max: 50. },
        "20",
    ),
    f(
        Alerts,
        "xpEfficiencyMinAmount",
        "사냥 효율 최소 기준",
        Number {
            min: 0.,
            max: 100000000.,
        },
        "2000000",
    ),
    f(
        Alerts,
        "xpEfficiencyAlertVolume",
        "사냥 효율 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(Alerts, "essenceAlertEnabled", "정수 알림", Toggle, "true"),
    f(
        Alerts,
        "essenceAlertVolume",
        "정수 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(
        Alerts,
        "specialMonsterAlertEnabled",
        "특수 몬스터 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "specialMonsterAlertVolume",
        "특수 몬스터 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(
        Alerts,
        "golgothaAlertEnabled",
        "골고다 적 출현 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "golgothaAlertVolume",
        "골고다 적 출현 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(
        Alerts,
        "abandonedAlertEnabled",
        "어벤던 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "abandonedAlertVolume",
        "어벤던 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(
        Alerts,
        "pittaHillAlertEnabled",
        "피타 힐 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "questCompleteAlertEnabled",
        "퀘스트 완료 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "questCompleteAlertVolume",
        "퀘스트 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(
        Alerts,
        "abyssTreasureAlertEnabled",
        "심연 보물 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "abyssTreasureAlertVolume",
        "심연 보물 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(
        Alerts,
        "waveMonsterWarningEnabled",
        "웨이브 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "waveMonsterWarningVolume",
        "웨이브 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(Alerts, "ethosAlertEnabled", "에토스 알림", Toggle, "true"),
    f(
        Alerts,
        "ethosAlertVolume",
        "에토스 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(
        Alerts,
        "ethosAlertColor",
        "에토스 알림 색상",
        EthosColor,
        r#""magenta""#,
    ),
    f(
        Alerts,
        "ethosAlertSize",
        "에토스 화살표 크기",
        Number {
            min: 60.,
            max: 180.,
        },
        "110",
    ),
    f(
        Alerts,
        "ethosAlertRadius",
        "에토스 화살표 거리",
        Number {
            min: 60.,
            max: 240.,
        },
        "130",
    ),
    f(
        Alerts,
        "ethosAlertShowText",
        "에토스 텍스트 안내",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "abyssApostleAlertEnabled",
        "심연의 사도 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "abyssApostleVolume",
        "심연의 사도 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(
        Alerts,
        "lokagosAlertEnabled",
        "로카고스 알림",
        Toggle,
        "true",
    ),
    f(
        Alerts,
        "lokagosAlertVolume",
        "로카고스 음량",
        Number { min: 0., max: 100. },
        "40",
    ),
    f(
        Alerts,
        "showSidebarToastOnOverlay",
        "게임 화면 토스트",
        Toggle,
        "false",
    ),
];

/// 위치·크기를 주고받는 창 (기존 `ACTIVITY_WINDOWS`)과 이름
const WINDOWS: [(&str, &str); 10] = [
    ("xpHud", "경험치 창"),
    ("buffTimer", "버프 창"),
    ("trade", "거래 창"),
    ("diary", "모험 일지"),
    ("focusedChat", "집중 채팅"),
    ("shoutHistory", "외치기 기록"),
    ("contentsChecker", "숙제창"),
    ("chatOverlay", "메인 채팅"),
    ("chatOverlaySub", "보조 1"),
    ("chatOverlaySub2", "보조 2"),
];
const FONTS: [&str; 6] = ["", "system", "malgun", "gulim", "dotum", "batang"];
const ETHOS_COLORS: [&str; 4] = ["magenta", "yellow", "cyan", "red"];
const ANCHOR_SLOTS: [(&str, &str); 4] = [
    ("center", "게임 진행"),
    ("buff", "버프"),
    ("hunting", "사냥"),
    ("toast", "토스트"),
];
/// 화면에 보일 값 이름
const WORDS: [(&str, &str); 20] = [
    ("", "메인과 같게"),
    ("system", "기본 글꼴"),
    ("malgun", "맑은 고딕"),
    ("gulim", "굴림"),
    ("dotum", "돋움"),
    ("batang", "바탕"),
    ("default", "기존 위치"),
    ("top-left", "왼쪽 위"),
    ("top-center", "가운데 위"),
    ("top-right", "오른쪽 위"),
    ("middle-left", "왼쪽 가운데"),
    ("middle-center", "화면 가운데"),
    ("middle-right", "오른쪽 가운데"),
    ("bottom-left", "왼쪽 아래"),
    ("bottom-center", "가운데 아래"),
    ("bottom-right", "오른쪽 아래"),
    ("magenta", "마젠타"),
    ("yellow", "옐로우"),
    ("cyan", "시안"),
    ("red", "레드"),
];
const AXES: [(&str, &str); 9] = [
    ("offsetX", "가로"),
    ("offsetY", "세로"),
    ("x", "가로"),
    ("y", "세로"),
    ("left", "가로"),
    ("top", "위"),
    ("bottom", "아래"),
    ("width", "너비"),
    ("height", "높이"),
];

fn lookup(table: &'static [(&str, &'static str)], key: &str) -> Option<&'static str> {
    table.iter().find(|(k, _)| *k == key).map(|(_, v)| *v)
}

fn coordinate(v: Option<&Value>) -> bool {
    v.and_then(Value::as_f64)
        .is_some_and(|n| n.abs() <= 100_000.)
}

fn pair(v: &Value, axes: [&str; 2]) -> bool {
    v.as_object()
        .is_some_and(|o| o.len() == 2 && axes.iter().all(|a| coordinate(o.get(*a))))
}

fn integer_in(v: &Value, min: f64, max: f64) -> bool {
    v.as_f64()
        .is_some_and(|n| n.fract() == 0. && (min..=max).contains(&n))
}

fn hex_color(v: &Value) -> bool {
    v.as_str()
        .and_then(|s| s.strip_prefix('#'))
        .is_some_and(|h| (6..=8).contains(&h.len()) && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// 주고받을 수 있는 값인지.
pub fn valid(kind: Kind, v: &Value) -> bool {
    match kind {
        Toggle => v.is_boolean(),
        Number { min, max } => v.as_f64().is_some_and(|n| (min..=max).contains(&n)),
        Size => integer_in(v, 100., 16_384.),
        Seconds => v
            .as_array()
            .is_some_and(|a| a.len() <= 100 && a.iter().all(|n| integer_in(n, 0., 86_400.))),
        Font => v.as_str().is_some_and(|s| FONTS.contains(&s)),
        Color => hex_color(v),
        Colors => v
            .as_array()
            .is_some_and(|a| a.len() == 5 && a.iter().all(hex_color)),
        EthosColor => v.as_str().is_some_and(|s| ETHOS_COLORS.contains(&s)),
        Hud(axis) => pair(v, ["left", axis]),
        Windows(place) => v.as_object().is_some_and(|o| {
            o.iter().all(|(name, entry)| {
                lookup(&WINDOWS, name).is_some()
                    && pair(entry, place.axes())
                    && (place != Place::Size
                        || place.axes().iter().all(|a| {
                            entry[a]
                                .as_f64()
                                .is_some_and(|n| (100. ..=16_384.).contains(&n))
                        }))
            })
        }),
        Anchors => v.as_object().is_some_and(|o| {
            o.len() == 4
                && o.iter().all(|(slot, at)| {
                    lookup(&ANCHOR_SLOTS, slot).is_some()
                        && (pair(at, ["left", "top"])
                            || at.as_str().is_some_and(|s| {
                                s == "default" || s.contains('-') && lookup(&WORDS, s).is_some()
                            }))
                })
        }),
    }
}

/// 기존 앱이 주고받는 값의 모양 (기존 `validPortableValue`). 기존 앱은 이 모양이 아닌 값을 내보내지 않고,
/// 이런 값이 든 파일은 통째로 거절한다. 그래서 TWeak도 이 모양이 아닌 값은 내보내지 않는다
/// (예: `xpEfficiencyMinAmount` 2,000,000은 100,000을 넘고, 에토스 색 `magenta`는 `#` 색이 아니다).
pub fn portable(key: &str, v: &Value) -> bool {
    let small = |n: Option<&Value>| {
        n.and_then(Value::as_f64)
            .is_some_and(|n| n.is_finite() && n.abs() <= 100_000.)
    };
    if key.ends_with("FontFamily") {
        return v.as_str().is_some_and(|s| FONTS.contains(&s));
    }
    if key.contains("Color") && key != "chatEtaColorsEnabled" {
        return match v.as_array() {
            Some(a) => a.iter().all(hex_color),
            None => hex_color(v),
        };
    }
    let place = match key {
        "positions" | "windowedFullscreenPositions" => Some(["offsetX", "offsetY"]),
        "fixedWindowPositions" => Some(["x", "y"]),
        "managedWindowSizes" => Some(["width", "height"]),
        _ => None,
    };
    if let Some(axes) = place {
        return v.as_object().is_some_and(|o| {
            o.iter().all(|(name, entry)| {
                lookup(&WINDOWS, name).is_some()
                    && entry.as_object().is_some_and(|e| {
                        e.len() == 2
                            && axes.iter().all(|a| {
                                small(e.get(*a))
                                    && (key != "managedWindowSizes"
                                        || e[*a]
                                            .as_f64()
                                            .is_some_and(|n| (100. ..=16_384.).contains(&n)))
                            })
                    })
            })
        });
    }
    if key.ends_with("Width") || key.ends_with("Height") {
        return integer_in(v, 100., 16_384.);
    }
    if key.ends_with("Pos") {
        let axis = if key == "todaySummaryHudPos" || key == "pinnedNotePos" {
            "top"
        } else {
            "bottom"
        };
        return v.as_object().is_some_and(|o| {
            o.len() == 2
                && o.get("left").is_some_and(Value::is_number)
                && o.get(axis).is_some_and(Value::is_number)
                && o.values().all(|n| small(Some(n)))
        });
    }
    if key == "notificationPositions" {
        return v
            .as_object()
            .is_some_and(|o| o.keys().all(|k| lookup(&ANCHOR_SLOTS, k).is_some()));
    }
    if let Some(a) = v.as_array() {
        return a.len() <= 100 && a.iter().all(|n| integer_in(n, 0., 86_400.));
    }
    v.is_boolean() || small(Some(v))
}

fn selected(groups: &[ShareGroup]) -> impl Iterator<Item = &'static ShareField> + '_ {
    FIELDS.iter().filter(|f| groups.contains(&f.group))
}

fn require(groups: &[ShareGroup]) -> Result<(), String> {
    if groups.is_empty() {
        return Err("공유할 항목을 선택해 주세요.".into());
    }
    Ok(())
}

/// 고른 묶음의 파일 글. `current`는 기존 앱 모양의 지금 값이다(사용자 글꼴처럼 주고받을 수 없는 값은 뺀다).
pub fn export(current: &Map<String, Value>, groups: &[ShareGroup]) -> Result<String, String> {
    require(groups)?;
    let mut settings = Map::new();
    for f in selected(groups) {
        if let Some(v) = current
            .get(f.key)
            .filter(|v| valid(f.kind, v) && portable(f.key, v))
        {
            settings.insert(f.key.into(), v.clone());
        }
    }
    let keys: Vec<&str> = groups.iter().map(|g| g.key()).collect();
    let file = json!({"format": FORMAT, "version": 1, "groups": keys, "settings": settings});
    serde_json::to_string_pretty(&file).map_err(|e| e.to_string())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Share {
    pub groups: Vec<ShareGroup>,
    pub settings: Map<String, Value>,
}

/// 공유 파일을 읽는다. 하나라도 맞지 않으면 거절한다.
pub fn parse(bytes: &[u8]) -> Result<Share, String> {
    if bytes.len() > MAX_BYTES {
        return Err("설정 공유 파일이 너무 큽니다.".into());
    }
    let unsupported = || "지원하는 설정 공유 파일이 아닙니다.".to_string();
    let text = String::from_utf8_lossy(bytes);
    let data: Value = serde_json::from_str(text.trim_start_matches('\u{feff}'))
        .map_err(|_| "파일을 처리하지 못했습니다. 파일과 저장 위치를 확인해 주세요.".to_string())?;
    let data = data.as_object().ok_or_else(unsupported)?;
    let known = ["format", "version", "groups", "settings"];
    let settings = data.get("settings").and_then(Value::as_object);
    let (Some(settings), true) = (
        settings,
        data.get("format").and_then(Value::as_str) == Some(FORMAT)
            && data.get("version").and_then(Value::as_f64) == Some(1.)
            && data.keys().all(|k| known.contains(&k.as_str())),
    ) else {
        return Err(unsupported());
    };
    let mut groups = Vec::new();
    for g in data
        .get("groups")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        match g.as_str().and_then(ShareGroup::from_key) {
            Some(g) if !groups.contains(&g) => groups.push(g),
            _ => return Err("공유할 항목을 선택해 주세요.".into()),
        }
    }
    require(&groups)?;
    // 기존 순서: 범위·모양을 먼저 보고(`validPortableValue`), 그다음 값마다 허용 범위를 본다(`sanitizeExternalConfigPatch`).
    let field = |k: &str| selected(&groups).find(|f| f.key == k);
    if settings.is_empty()
        || !settings
            .iter()
            .all(|(k, v)| field(k).is_some() && portable(k, v))
    {
        return Err("공유 범위를 벗어나거나 올바르지 않은 설정이 있습니다.".into());
    }
    if !settings
        .iter()
        .all(|(k, v)| field(k).is_some_and(|f| valid(f.kind, v)))
    {
        return Err("설정 값을 확인할 수 없습니다.".into());
    }
    Ok(Share {
        settings: settings.clone(),
        groups,
    })
}

/// 저장할 값: 고른 묶음의 항목. 창마다 두는 값은 파일에 없는 창의 지금 값을 함께 남긴다.
pub fn patch(
    current: &Map<String, Value>,
    settings: &Map<String, Value>,
    groups: &[ShareGroup],
) -> Map<String, Value> {
    let mut out = Map::new();
    for f in selected(groups) {
        let Some(v) = settings.get(f.key) else {
            continue;
        };
        let mut next = v.clone();
        if let (Value::Object(new), Some(Value::Object(now))) = (v, current.get(f.key)) {
            let mut merged = now.clone();
            merged.extend(new.clone());
            next = Value::Object(merged);
        }
        out.insert(f.key.into(), next);
    }
    out
}

/// 값이 같은지 (정수와 소수 표기, 칸 순서는 따지지 않는다).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        (Value::Array(a), Value::Array(b)) => {
            a.len() == b.len() && a.iter().zip(b).all(|(a, b)| same(a, b))
        }
        (Value::Object(a), Value::Object(b)) => {
            a.len() == b.len() && a.iter().all(|(k, v)| b.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub group: ShareGroup,
    pub key: &'static str,
    pub label: &'static str,
    pub before: String,
    pub after: String,
}

/// 바뀌는 항목 (표 순서).
pub fn changes(current: &Map<String, Value>, patch: &Map<String, Value>) -> Vec<Change> {
    FIELDS
        .iter()
        .filter_map(|f| {
            let next = patch.get(f.key)?;
            let now = current.get(f.key);
            if now.is_some_and(|now| same(now, next)) {
                return None;
            }
            Some(Change {
                group: f.group,
                key: f.key,
                label: f.label,
                before: describe(now),
                after: describe(Some(next)),
            })
        })
        .collect()
}

/// 비교한 때의 관련 값. 적용하기 전에 [`unchanged`]로 다시 견준다.
pub fn baseline(
    current: &Map<String, Value>,
    patch: &Map<String, Value>,
) -> Vec<(String, Option<Value>)> {
    patch
        .keys()
        .map(|k| (k.clone(), current.get(k).cloned()))
        .collect()
}

pub fn unchanged(baseline: &[(String, Option<Value>)], current: &Map<String, Value>) -> bool {
    baseline.iter().all(|(k, was)| match (was, current.get(k)) {
        (Some(a), Some(b)) => same(a, b),
        (None, None) => true,
        _ => false,
    })
}

fn name_of(key: &str) -> &str {
    lookup(&WINDOWS, key)
        .or_else(|| lookup(&ANCHOR_SLOTS, key))
        .or_else(|| lookup(&AXES, key))
        .unwrap_or(key)
}

fn describe(v: Option<&Value>) -> String {
    let join = |parts: Vec<String>, sep: &str| {
        if parts.is_empty() {
            "없음".to_string()
        } else {
            parts.join(sep)
        }
    };
    match v {
        None | Some(Value::Null) => "기본값".into(),
        Some(Value::Bool(on)) => if *on { "켜짐" } else { "꺼짐" }.into(),
        Some(Value::Number(n)) => n.as_f64().unwrap_or_default().to_string(),
        Some(Value::String(s)) if s.starts_with("custom:") => "사용자 글꼴".into(),
        Some(Value::String(s)) => lookup(&WORDS, s).unwrap_or(s).to_string(),
        Some(Value::Array(a)) => join(a.iter().map(|v| describe(Some(v))).collect(), ", "),
        Some(Value::Object(o)) => join(
            o.iter()
                .map(|(k, v)| format!("{}: {}", name_of(k), describe(Some(v))))
                .collect(),
            " / ",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 기존 앱이 받지 않는 값은 내보내지 않는다 (기존 `captureSharedSettings`).
    /// 기존 앱은 이런 값이 하나라도 든 파일을 통째로 거절한다.
    #[test]
    fn export_leaves_out_values_the_old_app_rejects() {
        let current = map(json!({
            "xpEfficiencyMinAmount": 2_000_000, "xpEfficiencyDropPercent": 20,
            "ethosAlertColor": "magenta", "ethosAlertEnabled": true,
        }));
        let file: Value =
            serde_json::from_str(&export(&current, &[ShareGroup::Alerts]).unwrap()).unwrap();
        let settings = file["settings"].as_object().unwrap();
        assert!(!settings.contains_key("xpEfficiencyMinAmount"));
        assert!(!settings.contains_key("ethosAlertColor"));
        assert_eq!(settings["xpEfficiencyDropPercent"], json!(20));
        assert!(parse(serde_json::to_string(&file).unwrap().as_bytes()).is_ok());
    }

    /// 모양은 맞지만 허용 범위를 벗어나면 기존 문구 (`sanitizeExternalConfigPatch` 실패)
    #[test]
    fn out_of_range_value_uses_old_message() {
        let file = json!({"format": FORMAT, "version": 1, "groups": ["appearance"],
            "settings": {"chatOverlayOpacity": 99999}});
        assert_eq!(
            parse(file.to_string().as_bytes()).unwrap_err(),
            "설정 값을 확인할 수 없습니다."
        );
        let file = json!({"format": FORMAT, "version": 1, "groups": ["appearance"],
            "settings": {"chatOverlayOpacity": 100_001}});
        assert_eq!(
            parse(file.to_string().as_bytes()).unwrap_err(),
            "공유 범위를 벗어나거나 올바르지 않은 설정이 있습니다."
        );
    }

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    fn file(groups: Value, settings: Value) -> Vec<u8> {
        json!({"format": FORMAT, "version": 1, "groups": groups, "settings": settings})
            .to_string()
            .into_bytes()
    }

    #[test]
    fn every_default_is_portable() {
        for f in FIELDS {
            if let Some(d) = f.default_value() {
                assert!(valid(f.kind, &d), "{}", f.key);
            } else {
                assert!(f.default.is_empty(), "{}", f.key);
            }
        }
        assert_eq!(FIELDS.iter().filter(|f| f.group == Layout).count(), 21);
    }

    #[test]
    fn exports_only_chosen_portable_values_and_reads_back() {
        let now = map(json!({
            "chatOverlayFontFamily": "custom:내글꼴.ttf", "chatOverlayFontSize": 16,
            "chatEtaColors": ["#94a3b8", "#60a5fa", "#34d399", "#a78bfa", "#facc15"],
            "wordAlarmVolume": 30, "wordAlarmKeywords": ["비밀"], "userServer": 7,
            "positions": {"chatOverlay": {"offsetX": -10, "offsetY": 20}},
        }));
        assert!(export(&now, &[]).is_err());
        let text = export(&now, &[Layout, Appearance]).unwrap();
        for hidden in ["비밀", "내글꼴", "wordAlarm", "userServer"] {
            assert!(!text.contains(hidden), "{hidden}");
        }
        let bom = format!("\u{feff}{text}");
        let read = parse(bom.as_bytes()).unwrap();
        assert_eq!(read.groups, [Layout, Appearance]);
        assert_eq!(read.settings["chatOverlayFontSize"], json!(16));
        assert_eq!(read.settings.len(), 3);
    }

    #[test]
    fn rejects_anything_outside_the_contract() {
        let ok = json!({"chatOverlayFontSize": 16});
        assert!(parse(&file(json!(["appearance"]), ok.clone())).is_ok());
        for (groups, settings) in [
            (json!([]), ok.clone()),
            (json!(["appearance", "appearance"]), ok.clone()),
            (json!(["secrets"]), ok.clone()),
            (json!(["alerts"]), ok.clone()),
            (json!(["appearance"]), json!({})),
            (json!(["appearance"]), json!({"chatOverlayFontSize": 200})),
            (
                json!(["appearance"]),
                json!({"chatOverlayColorTeam": "red"}),
            ),
            (
                json!(["appearance"]),
                json!({"chatOverlayFontFamily": "custom:x.ttf"}),
            ),
            (
                json!(["layout"]),
                json!({"positions": {"settings": {"offsetX": 1, "offsetY": 1}}}),
            ),
            (
                json!(["layout"]),
                json!({"positions": {"diary": {"offsetX": 1, "offsetY": 1e9}}}),
            ),
            (
                json!(["layout"]),
                json!({"managedWindowSizes": {"diary": {"width": 10, "height": 500}}}),
            ),
            (
                json!(["layout"]),
                json!({"xpWidgetPos": {"left": 1, "top": 1}}),
            ),
            (
                json!(["alerts"]),
                json!({"notificationPositions": {"center": "default"}}),
            ),
            (json!(["alerts"]), json!({"fieldBossNotifyOffsets": [1.5]})),
            (json!(["alerts"]), json!({"lokagosAlertEnabled": 1})),
        ] {
            assert!(
                parse(&file(groups.clone(), settings.clone())).is_err(),
                "{groups} {settings}"
            );
        }
        assert!(parse(b"not json").is_err());
        assert!(parse(br#"{"format":"tw-overlay-settings","version":2,"groups":["alerts"],"settings":{"wordAlarmVolume":1}}"#).is_err());
        assert!(parse(br#"{"format":"tw-overlay-settings","version":1,"extra":1,"groups":["alerts"],"settings":{"wordAlarmVolume":1}}"#).is_err());
        assert!(
            parse(&vec![b' '; MAX_BYTES + 1])
                .unwrap_err()
                .contains("너무 큽니다")
        );
    }

    #[test]
    fn keeps_other_windows_and_compares_in_words() {
        let now = map(json!({
            "positions": {"diary": {"offsetX": -850, "offsetY": 40}, "trade": {"offsetX": -450, "offsetY": 40}},
            "chatOverlayFontSize": 14, "pinnedNoteBackground": true,
        }));
        let incoming = map(json!({
            "positions": {"diary": {"offsetX": -900, "offsetY": 40}},
            "chatOverlayFontSize": 14.0, "pinnedNoteBackground": false,
            "chatOverlaySubFontFamily": "gulim", "wordAlarmVolume": 10,
        }));
        let p = patch(&now, &incoming, &[Layout, Appearance]);
        assert_eq!(p["positions"]["trade"]["offsetX"], json!(-450));
        assert!(!p.contains_key("wordAlarmVolume"));
        let c = changes(&now, &p);
        assert_eq!(
            c.iter().map(|c| c.key).collect::<Vec<_>>(),
            [
                "positions",
                "chatOverlaySubFontFamily",
                "pinnedNoteBackground"
            ]
        );
        assert!(c[0].after.contains("모험 일지: 가로: -900 / 세로: 40"));
        assert_eq!(
            (c[1].before.as_str(), c[1].after.as_str()),
            ("기본값", "굴림")
        );
        assert_eq!(
            (c[2].before.as_str(), c[2].after.as_str()),
            ("켜짐", "꺼짐")
        );

        let base = baseline(&now, &p);
        assert!(unchanged(&base, &now));
        let mut later = now.clone();
        later.insert("userServer".into(), json!(16));
        assert!(unchanged(&base, &later));
        later.insert("pinnedNoteBackground".into(), json!(false));
        assert!(!unchanged(&base, &later));
    }
}
