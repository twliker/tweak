//! 채팅 창 모양 설정 (기존 `chatOverlay*` 모양 값과 `resolveChatFont`·`getEtaColor`·`applyReadingDisplay`).
//!
//! - 창마다(메인·보조 1·보조 2) 글꼴·글자 크기·불투명도·너비·높이. 보조 창의 빈 글꼴·0 크기는 메인을 따른다.
//! - 채널별 글씨색(일반·귓속말·팀·클럽·외치기), 닉네임 색(채널 색과 같게 / 따로), 간단 표시, 에타 배지 색.
//! - 모두 이 PC 설정(`device-config.json`)이다.

use serde_json::{Map, Value};

/// 고를 수 있는 기본 글꼴 (키, 이름, 글꼴 이름). `system`은 앱 기본 글꼴.
pub const CHAT_FONTS: [(&str, &str, Option<&str>); 5] = [
    ("system", "기본 글꼴", None),
    ("malgun", "맑은 고딕", Some("Malgun Gothic")),
    ("gulim", "굴림", Some("Gulim")),
    ("dotum", "돋움", Some("Dotum")),
    ("batang", "바탕", Some("Batang")),
];

/// 사용자 글꼴 키 (`custom:` + 내용 SHA-256)
pub fn is_custom_font_key(key: &str) -> bool {
    key.strip_prefix("custom:")
        .is_some_and(|h| h.len() == 64 && h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')))
}

/// 창마다 쓰는 설정 키.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WindowKeys {
    pub enabled: &'static str,
    pub font_family: &'static str,
    pub font_size: &'static str,
    pub opacity: &'static str,
    pub width: &'static str,
    pub height: &'static str,
}

pub const WINDOW_KEYS: [WindowKeys; 3] = [
    WindowKeys {
        enabled: "chatOverlayEnabled",
        font_family: "chatOverlayFontFamily",
        font_size: "chatOverlayFontSize",
        opacity: "chatOverlayOpacity",
        width: "chatOverlayWidth",
        height: "chatOverlayHeight",
    },
    WindowKeys {
        enabled: "chatOverlaySubEnabled",
        font_family: "chatOverlaySubFontFamily",
        font_size: "chatOverlaySubFontSize",
        opacity: "chatOverlaySubOpacity",
        width: "chatOverlaySubWidth",
        height: "chatOverlaySubHeight",
    },
    WindowKeys {
        enabled: "chatOverlaySub2Enabled",
        font_family: "chatOverlaySub2FontFamily",
        font_size: "chatOverlaySub2FontSize",
        opacity: "chatOverlaySub2Opacity",
        width: "chatOverlaySub2Width",
        height: "chatOverlaySub2Height",
    },
];

/// 마우스 통과 (Ctrl+Shift+T) 저장 키
pub const CLICK_THROUGH_KEY: &str = "chatOverlayClickThrough";
pub const COMPACT_KEY: &str = "chatCompactDisplay";
pub const NOTES_COMPACT_KEY: &str = "chatNicknameNotesCompact";
pub const ETA_ENABLED_KEY: &str = "chatEtaColorsEnabled";
pub const ETA_COLORS_KEY: &str = "chatEtaColors";
pub const NICKNAME_MODE_KEY: &str = "chatOverlayNicknameColorMode";

/// 글씨색을 고르는 채널 (채널 키, 이름, 글씨색 키, 닉네임 색 키, 기본 글씨색)
pub const COLOR_CHANNELS: [(&str, &str, &str, &str, &str); 5] = [
    (
        "general",
        "일반",
        "chatOverlayColorGeneral",
        "chatOverlayNicknameColorGeneral",
        "#ffffff",
    ),
    (
        "whisper",
        "귓속말",
        "chatOverlayColorWhisper",
        "chatOverlayNicknameColorWhisper",
        "#64ff64",
    ),
    (
        "team",
        "팀",
        "chatOverlayColorTeam",
        "chatOverlayNicknameColorTeam",
        "#f7b73c",
    ),
    (
        "club",
        "클럽",
        "chatOverlayColorClub",
        "chatOverlayNicknameColorClub",
        "#94ddfa",
    ),
    (
        "shout",
        "외치기",
        "chatOverlayColorShout",
        "chatOverlayNicknameColorShout",
        "#c896c8",
    ),
];
/// 닉네임 색 기본값
pub const NICKNAME_DEFAULT: &str = "#94a3b8";
/// 에타 배지 기본 색 (1~20, 21~40, 41~60, 61~80, 81 이상)
pub const ETA_DEFAULT_COLORS: [&str; 5] = ["#94a3b8", "#60a5fa", "#34d399", "#a78bfa", "#facc15"];
pub const ETA_RANGES: [&str; 5] = ["1~20", "21~40", "41~60", "61~80", "81 이상"];

pub const DEFAULT_OPACITY: f32 = 0.8;
pub const OPACITY_RANGE: (f32, f32) = (0.2, 1.0);
pub const DEFAULT_FONT_SIZE: u32 = 14;
/// 메인 글자 크기 (설정 화면 범위)
pub const MAIN_FONT_RANGE: (u32, u32) = (10, 28);
/// 보조 창 글자 크기 (0은 메인 따르기)
pub const SUB_FONT_RANGE: (u32, u32) = (12, 28);
pub const DEFAULT_WIDTH: u32 = 450;
pub const DEFAULT_HEIGHT: u32 = 400;
pub const WIDTH_RANGE: (u32, u32) = (300, 1200);
pub const HEIGHT_RANGE: (u32, u32) = (80, 1000);

/// `#rrggbb`인지
pub fn is_hex_color(s: &str) -> bool {
    s.len() == 7 && s.starts_with('#') && s[1..].bytes().all(|b| b.is_ascii_hexdigit())
}

fn num(v: &Map<String, Value>, key: &str) -> Option<f64> {
    v.get(key).and_then(Value::as_f64)
}

fn text<'a>(v: &'a Map<String, Value>, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// 창 하나의 모양.
#[derive(Clone, Debug, PartialEq)]
pub struct WindowLook {
    /// 글꼴 키 (`system`·`malgun`·… 또는 `custom:…`)
    pub font_key: String,
    pub font_size: f32,
    pub opacity: f32,
    pub width: f32,
    pub height: f32,
}

/// 창 `index`(0 메인, 1·2 보조)의 모양 (기존 `resolveChatFont`와 창 크기·불투명도).
pub fn window_look(v: &Map<String, Value>, index: usize) -> WindowLook {
    let keys = WINDOW_KEYS[index];
    let main = WINDOW_KEYS[0];
    let own_size = if index == 0 {
        None
    } else {
        num(v, keys.font_size).filter(|s| *s > 0.)
    };
    let size = own_size
        .or_else(|| num(v, main.font_size).filter(|s| *s > 0.))
        .unwrap_or(DEFAULT_FONT_SIZE as f64)
        .clamp(8., 72.);
    let own_font = if index == 0 {
        None
    } else {
        text(v, keys.font_family)
    };
    let font = own_font
        .or_else(|| text(v, main.font_family))
        .unwrap_or("system");
    let opacity = num(v, keys.opacity)
        .map(|o| o as f32)
        .unwrap_or(DEFAULT_OPACITY)
        .clamp(0., 1.);
    let width = num(v, keys.width)
        .unwrap_or(DEFAULT_WIDTH as f64)
        .clamp(WIDTH_RANGE.0 as f64, WIDTH_RANGE.1 as f64);
    let height = num(v, keys.height)
        .unwrap_or(DEFAULT_HEIGHT as f64)
        .clamp(HEIGHT_RANGE.0 as f64, HEIGHT_RANGE.1 as f64);
    WindowLook {
        font_key: font.to_string(),
        font_size: size as f32,
        opacity,
        width: width as f32,
        height: height as f32,
    }
}

/// 마우스를 올렸을 때 배경 불투명도 (+0.25, 최대 1)
pub fn hover_opacity(opacity: f32) -> f32 {
    (opacity + 0.25).min(1.)
}

/// 채팅 줄 색 설정 전체.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatLook {
    pub windows: [WindowLook; 3],
    /// 채널별 글씨색 (`COLOR_CHANNELS` 순서). 설정이 없으면 기존 기본색
    pub text_colors: [String; 5],
    /// 닉네임을 따로 칠하는지 (`custom`)
    pub nickname_custom: bool,
    pub nickname_colors: [String; 5],
    pub compact: bool,
    /// 닉네임 메모를 "메모"로만 보이기 (기존 `chatNicknameNotesCompact`)
    pub notes_compact: bool,
    pub eta_enabled: bool,
    pub eta_colors: [String; 5],
}

impl Default for ChatLook {
    fn default() -> Self {
        chat_look(&Map::new())
    }
}

fn color_at(v: &Map<String, Value>, key: &str) -> Option<String> {
    text(v, key).filter(|c| is_hex_color(c)).map(String::from)
}

pub fn chat_look(v: &Map<String, Value>) -> ChatLook {
    let eta: Vec<String> = v
        .get(ETA_COLORS_KEY)
        .and_then(Value::as_array)
        .map(|l| {
            l.iter()
                .map(|c| c.as_str().unwrap_or_default().to_string())
                .collect()
        })
        .unwrap_or_default();
    ChatLook {
        windows: std::array::from_fn(|i| window_look(v, i)),
        text_colors: COLOR_CHANNELS
            .map(|(_, _, key, _, default)| color_at(v, key).unwrap_or_else(|| default.into())),
        nickname_custom: text(v, NICKNAME_MODE_KEY) == Some("custom"),
        nickname_colors: COLOR_CHANNELS
            .map(|(_, _, _, key, _)| color_at(v, key).unwrap_or_else(|| NICKNAME_DEFAULT.into())),
        compact: v.get(COMPACT_KEY).and_then(Value::as_bool) == Some(true),
        notes_compact: v.get(NOTES_COMPACT_KEY).and_then(Value::as_bool) == Some(true),
        eta_enabled: v.get(ETA_ENABLED_KEY).and_then(Value::as_bool) == Some(true),
        eta_colors: std::array::from_fn(|i| {
            eta.get(i)
                .filter(|c| is_hex_color(c))
                .cloned()
                .unwrap_or_else(|| ETA_DEFAULT_COLORS[i].to_string())
        }),
    }
}

fn channel_index(channel: &str) -> Option<usize> {
    COLOR_CHANNELS.iter().position(|(k, ..)| *k == channel)
}

impl ChatLook {
    /// 본문 색 (기존 `chatOverlayColor*`). 시스템은 `None` → 로그 색.
    pub fn text_color(&self, channel: &str) -> Option<&str> {
        channel_index(channel).map(|i| self.text_colors[i].as_str())
    }

    /// 닉네임 색 (기존 `chatOverlayNicknameColorMode`): 따로 지정이면 닉네임 색, 아니면 본문 색.
    pub fn nickname_color(&self, channel: &str) -> Option<&str> {
        let i = channel_index(channel)?;
        Some(if self.nickname_custom {
            &self.nickname_colors[i]
        } else {
            &self.text_colors[i]
        })
    }

    /// 에타 레벨 배지 색 (기존 `getEtaColor`). 꺼져 있거나 레벨이 1보다 작으면 `None`.
    pub fn eta_color(&self, level: i64) -> Option<&str> {
        if !self.eta_enabled || level < 1 {
            return None;
        }
        Some(&self.eta_colors[((level - 1) / 20).min(4) as usize])
    }
}

/// 값 하나를 범위 안에서 `step`만큼 올리거나 내린 값. 보조 창 글자 크기는 최소값 아래로 내리면 0(메인 따르기),
/// 0에서 올리면 최소값이다.
pub fn step_number(current: f64, step: f64, range: (f64, f64), zero_follows: bool) -> f64 {
    if zero_follows && current <= 0. {
        return if step > 0. { range.0 } else { 0. };
    }
    let next = current + step;
    if zero_follows && next < range.0 {
        return 0.;
    }
    // 0.05 단위 불투명도의 부동소수 오차를 없앤다.
    ((next.clamp(range.0, range.1)) * 100.).round() / 100.
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn map(v: Value) -> Map<String, Value> {
        v.as_object().unwrap().clone()
    }

    #[test]
    fn windows_inherit_main_font_and_clamp_sizes() {
        let d = chat_look(&Map::new());
        assert_eq!(d.windows[0].font_key, "system");
        assert_eq!(d.windows[2].font_size, 14.);
        assert_eq!(
            (
                d.windows[1].width,
                d.windows[1].height,
                d.windows[1].opacity
            ),
            (450., 400., 0.8)
        );
        let v = map(json!({
            "chatOverlayFontFamily": "malgun", "chatOverlayFontSize": 18,
            "chatOverlaySubFontFamily": "", "chatOverlaySubFontSize": 0,
            "chatOverlaySub2FontFamily": "batang", "chatOverlaySub2FontSize": 24,
            "chatOverlaySubOpacity": 0.5, "chatOverlayWidth": 2000, "chatOverlaySub2Height": 10,
        }));
        let l = chat_look(&v);
        assert_eq!(
            (l.windows[1].font_key.as_str(), l.windows[1].font_size),
            ("malgun", 18.)
        );
        assert_eq!(
            (l.windows[2].font_key.as_str(), l.windows[2].font_size),
            ("batang", 24.)
        );
        assert_eq!(l.windows[1].opacity, 0.5);
        assert_eq!(l.windows[0].width, 1200.);
        assert_eq!(l.windows[2].height, 80.);
        assert_eq!(hover_opacity(0.8), 1.);
        assert!((hover_opacity(0.5) - 0.75).abs() < 1e-6);
        assert!(is_custom_font_key(&format!("custom:{}", "a".repeat(64))));
        assert!(!is_custom_font_key("custom:xyz"));
    }

    #[test]
    fn colors_nickname_mode_compact_and_eta() {
        let l = chat_look(&Map::new());
        assert_eq!(l.text_color("general"), Some("#ffffff"));
        assert_eq!(l.text_color("system"), None);
        assert_eq!(l.eta_color(50), None);
        assert!(!l.compact);
        let v = map(json!({
            "chatOverlayColorTeam": "#123456", "chatOverlayColorClub": "bad",
            "chatOverlayNicknameColorTeam": "#abcdef",
            "chatCompactDisplay": true, "chatEtaColorsEnabled": true,
            "chatEtaColors": ["#000000", "x"],
        }));
        let l = chat_look(&v);
        assert_eq!(l.text_color("team"), Some("#123456"));
        assert_eq!(l.text_color("club"), Some("#94ddfa"));
        assert_eq!(l.text_color("system"), None);
        // 같게: 닉네임도 본문 색
        assert_eq!(l.nickname_color("team"), Some("#123456"));
        assert!(l.compact);
        assert_eq!(l.eta_color(1), Some("#000000"));
        assert_eq!(l.eta_color(21), Some("#60a5fa"));
        assert_eq!(l.eta_color(200), Some("#facc15"));
        assert_eq!(l.eta_color(0), None);
        let mut v = v;
        v.insert(NICKNAME_MODE_KEY.into(), json!("custom"));
        let l = chat_look(&v);
        assert_eq!(l.nickname_color("team"), Some("#abcdef"));
        assert_eq!(l.nickname_color("general"), Some(NICKNAME_DEFAULT));
    }

    #[test]
    fn stepping_values() {
        assert_eq!(step_number(0.8, 0.05, (0.2, 1.0), false), 0.85);
        assert_eq!(step_number(1.0, 0.05, (0.2, 1.0), false), 1.0);
        assert_eq!(step_number(0.0, 1., (12., 28.), true), 12.);
        assert_eq!(step_number(12.0, -1., (12., 28.), true), 0.);
        assert_eq!(step_number(0.0, -1., (12., 28.), true), 0.);
        assert_eq!(step_number(450., 10., (300., 1200.), false), 460.);
    }
}
