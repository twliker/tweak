//! 기능 계약 — 고정 메모 (기존 `pinned-note.html`, `companion-controls.ts`, `companion-hud.ts`)
//!
//! - 메모 본문(`pinnedNoteText`, 1,000자)은 지금 프로필에 둔다. 표시 여부·글자 크기(12~28px, 기본 14)·글자 색(`#rrggbb`, 기본 흰색)·
//!   배경 표시(기본 켬)는 이 PC의 공통 설정이다.
//! - 게임 화면 메모는 "게임 화면에 고정"이 켜져 있고 본문이 공백이 아닐 때만 보인다. 본문은 앞뒤 공백을 뗀 채로,
//!   줄바꿈을 지켜 보인다. 배경을 끄면 제목 줄 없이 글자만 보인다.
//! - 회귀: 이 파일의 테스트.

pub const ENABLED_KEY: &str = "pinnedNoteEnabled";
pub const TEXT_KEY: &str = "pinnedNoteText";
pub const FONT_KEY: &str = "pinnedNoteFontSize";
pub const COLOR_KEY: &str = "pinnedNoteColor";
pub const BACKGROUND_KEY: &str = "pinnedNoteBackground";

/// 본문 최대 길이 (UTF-16 단위, 기존 `maxlength`)
pub const MAX_LENGTH: usize = 1000;
pub const MIN_FONT: u8 = 12;
pub const MAX_FONT: u8 = 28;
pub const DEFAULT_FONT: u8 = 14;
pub const DEFAULT_COLOR: &str = "#ffffff";
pub const PLACEHOLDER: &str = "오늘 목표, 도핑 체크, 거래할 물품 등을 적어 보세요.";
/// 미리보기에서 본문이 비었을 때
pub const EMPTY_PREVIEW: &str = "고정 메모를 적어 보세요.";
pub const NOTICE: &str =
    "메모 본문은 현재 프로필에 저장합니다. 표시와 글자 모양은 공통 설정입니다.";

/// 글자 크기 선택지
pub fn font_sizes() -> impl Iterator<Item = u8> {
    MIN_FONT..=MAX_FONT
}

/// 저장 값 → 글자 크기 (`Math.max(12, Math.min(28, v || 14))`)
pub fn font_size(v: Option<f64>) -> u8 {
    match v {
        Some(n) if n.is_finite() && n != 0.0 => {
            n.clamp(f64::from(MIN_FONT), f64::from(MAX_FONT)) as u8
        }
        _ => DEFAULT_FONT,
    }
}

/// 저장할 수 있는 글자 크기인가 (12~28 정수)
pub fn valid_font(n: f64) -> bool {
    n.fract() == 0.0 && (f64::from(MIN_FONT)..=f64::from(MAX_FONT)).contains(&n)
}

/// `#rrggbb`인가 (대소문자 무시)
pub fn valid_color(text: &str) -> bool {
    text.len() == 7 && text.starts_with('#') && text[1..].chars().all(|c| c.is_ascii_hexdigit())
}

/// 저장 값 → 글자 색. 잘못된 값이면 흰색.
pub fn color(text: Option<&str>) -> String {
    match text {
        Some(t) if valid_color(t) => t.to_ascii_lowercase(),
        _ => DEFAULT_COLOR.into(),
    }
}

/// `#rrggbb` → 0xRRGGBB
pub fn color_value(text: &str) -> u32 {
    u32::from_str_radix(&color(Some(text))[1..], 16).unwrap_or(0xffffff)
}

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// 본문을 1,000자(UTF-16)로 자른다 (잘린 대리 쌍은 뺀다).
pub fn clamp_text(text: &str) -> String {
    let mut used = 0;
    text.chars()
        .take_while(|c| {
            used += c.len_utf16();
            used <= MAX_LENGTH
        })
        .collect()
}

fn thousands(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

/// 글자 수 안내 (`0 / 1,000자`)
pub fn length_text(text: &str) -> String {
    format!(
        "{} / {}자",
        thousands(utf16_len(text)),
        thousands(MAX_LENGTH)
    )
}

/// 게임 화면에 보일지
pub fn visible(enabled: bool, text: &str) -> bool {
    enabled && !text.trim().is_empty()
}

/// 보일 본문 (앞뒤 공백 제거, 비면 안내)
pub fn display_text(text: &str) -> String {
    let t = text.trim();
    if t.is_empty() {
        EMPTY_PREVIEW.into()
    } else {
        t.into()
    }
}

/// 게임 화면 메모 창 크기 (기존 너비 260, 최대 높이는 화면의 45%라 TWeak은 고정 높이를 쓴다)
pub const HUD_WIDTH: f32 = 260.;
pub const HUD_HEIGHT: f32 = 360.;
/// 넘치는 본문 안내 (기존 `refreshNoteLayout`)
pub const OVERFLOW_HINT: &str = "내용이 더 있습니다\nHUD 위치 설정에서 스크롤";
/// HUD 위치 편집 중 넘치는 본문 안내. 편집 중에는 본문을 스크롤할 수 있다.
pub const OVERFLOW_HINT_EDITING: &str = "본문을 스크롤해 전체 보기\n제목을 끌어 위치 이동";

/// 넘치는 본문 안내 글 (편집 중이면 스크롤 안내)
pub fn overflow_hint(editing: bool) -> &'static str {
    if editing {
        OVERFLOW_HINT_EDITING
    } else {
        OVERFLOW_HINT
    }
}

/// 본문이 메모 창에 다 들어가지 않을지 어림한다 (한글·넓은 글자는 글자 크기, 좁은 글자는 0.55배, 줄 높이 1.5배).
pub fn overflows(text: &str, font: u8, background: bool) -> bool {
    let font = f32::from(font);
    let width = HUD_WIDTH - 24.;
    let lines: f32 = display_text(text)
        .split('\n')
        .map(|line| {
            let w: f32 = line
                .chars()
                .map(|c| if c.is_ascii() { font * 0.55 } else { font })
                .sum();
            (w / width).ceil().max(1.)
        })
        .sum();
    let room = HUD_HEIGHT - 24. - if background { 30. } else { 0. } - 40.;
    lines * font * 1.5 > room
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 기존 `refreshNoteLayout`: 평소엔 위치 설정에서 스크롤하라는 안내, 편집 중엔 스크롤·끌기 안내.
    #[test]
    fn overflow_hint_follows_edit_mode() {
        assert_eq!(
            overflow_hint(false),
            "내용이 더 있습니다\nHUD 위치 설정에서 스크롤"
        );
        assert_eq!(
            overflow_hint(true),
            "본문을 스크롤해 전체 보기\n제목을 끌어 위치 이동"
        );
    }

    #[test]
    fn styles() {
        assert_eq!(font_size(None), 14);
        assert_eq!(font_size(Some(0.0)), 14);
        assert_eq!(font_size(Some(40.0)), 28);
        assert_eq!(font_size(Some(3.0)), 12);
        assert_eq!(font_size(Some(f64::NAN)), 14);
        assert_eq!(font_size(Some(17.0)), 17);
        assert!(valid_font(12.0) && valid_font(28.0));
        assert!(!valid_font(11.0) && !valid_font(14.5) && !valid_font(29.0));
        assert_eq!(font_sizes().count(), 17);
        assert_eq!(color(Some("#FFAA00")), "#ffaa00");
        assert_eq!(color(Some("red")), "#ffffff");
        assert_eq!(color(Some("#fff")), "#ffffff");
        assert_eq!(color(None), "#ffffff");
        assert_eq!(color_value("#12ab3C"), 0x12ab3c);
        assert_eq!(color_value("x"), 0xffffff);
    }

    #[test]
    fn text_rules() {
        assert_eq!(length_text(""), "0 / 1,000자");
        assert_eq!(length_text("가나다"), "3 / 1,000자");
        // 이모지는 두 칸(UTF-16)
        assert_eq!(length_text("😀"), "2 / 1,000자");
        let long = "가".repeat(1200);
        assert_eq!(clamp_text(&long).chars().count(), 1000);
        let emoji = format!("{}😀", "a".repeat(999));
        assert_eq!(clamp_text(&emoji), "a".repeat(999));
        assert!(!visible(true, "  \n "));
        assert!(!visible(false, "메모"));
        assert!(visible(true, " 메모 "));
        assert_eq!(display_text("  첫 줄\n둘째 줄 \n"), "첫 줄\n둘째 줄");
        assert_eq!(display_text(" "), EMPTY_PREVIEW);
        assert_eq!(thousands(1234567), "1,234,567");
        assert!(!overflows("짧은 메모", 14, true));
        assert!(overflows(&"가".repeat(400), 14, true));
        assert!(overflows(&"줄\n".repeat(30), 14, false));
        assert!(!overflows(&"줄\n".repeat(10), 14, false));
    }
}
