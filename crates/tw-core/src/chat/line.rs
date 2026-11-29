//! 채팅 로그 한 줄의 공통 해석: HTML 제거, 글자색, 시각, 날짜 헤더, 한국어 숫자.
//! 기존 TW-Overlay `chatParser.ts`의 같은 이름 함수와 동작이 같다.
//!
//! JS 정규식을 옮길 때의 차이: JS `\d`는 ASCII 숫자만이므로 여기서는 모두 `[0-9]`로 쓴다
//! (Rust `regex`의 `\d`는 유니코드 숫자 전체).

use std::sync::LazyLock;

use regex::Regex;

use super::channels::COLORS;

macro_rules! re {
    ($name:ident, $pat:expr) => {
        static $name: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).expect($pat));
    };
}

re!(HTML_TAGS, r"<[^>]*>");
re!(HTML_NBSP, r"(?i)&(?:nbsp|#160|#xa0);?");
re!(HTML_AMP, r"(?i)&amp;");
re!(HTML_LT, r"(?i)&lt;");
re!(HTML_GT, r"(?i)&gt;");
re!(HTML_QUOT, r"(?i)&quot;");
re!(
    FONT_COLOR,
    r#"(?i)<font\b[^>]*\bcolor\s*=\s*["']?([^"'\s>]+)"#
);
re!(
    TIMESTAMP_TAG,
    r"\[\s*[0-9]+\s*시\s*[0-9]+\s*분\s*[0-9]+\s*초\s*\]"
);
re!(TIMESTAMP, r"\[\s*([0-9]+시\s*[0-9]+분\s*[0-9]+초)\s*\]");
re!(FIRST_BRACKET, r"\[.*?\]");
re!(
    DATE_HEADER,
    r"^Date\s*:\s*(?:([0-9]{4})-([0-9]{2})-([0-9]{2})|([0-9]{4})년\s*([0-9]{1,2})월\s*([0-9]{1,2})일)$"
);
re!(KOREAN_UNIT, r"([0-9]+)(억|만)?");

/// HTML 태그와 엔티티를 지우고 앞뒤 공백을 자른다 (`stripHtml`).
pub fn strip_html(html: &str) -> String {
    let s = HTML_TAGS.replace_all(html, "");
    let s = HTML_NBSP.replace_all(&s, " ");
    let s = HTML_AMP.replace_all(&s, "&");
    let s = HTML_LT.replace_all(&s, "<");
    let s = HTML_GT.replace_all(&s, ">");
    let s = HTML_QUOT.replace_all(&s, "\"");
    s.replace('\u{a0}', " ").trim().to_string()
}

/// 메시지 본문 글자색. 시각용 첫 `<font>` 뒤의 마지막 color를 쓴다. `white`는 `#ffffff`로 바꾼다.
pub fn message_font_color(raw: &str) -> String {
    let color = FONT_COLOR
        .captures_iter(raw)
        .last()
        .map(|c| c[1].trim().to_lowercase())
        .unwrap_or_default();
    if color == "white" {
        "#ffffff".into()
    } else {
        color
    }
}

const PLAYER_CHAT_COLORS: [&str; 6] = [
    COLORS.general,
    COLORS.self_general,
    COLORS.whisper,
    COLORS.team,
    COLORS.club,
    COLORS.shout,
];

/// 플레이어 대화 채널 색상인지. 대화 속 "SEED 획득" 같은 말을 보상으로 세지 않기 위해 쓴다.
pub fn is_player_chat_line(raw: &str) -> bool {
    PLAYER_CHAT_COLORS.contains(&message_font_color(raw).as_str())
}

/// 기능 계약 — 날짜 헤더 줄만 `YYYY-MM-DD`로 바꾼다 (`parseChatLogDateHeader`).
/// 시각 태그가 있거나 날짜 외 글자가 섞인 줄은 헤더가 아니다. 다른 플레이어가 채팅으로
/// `Date : 2000-01-01`을 보내도 날짜가 바뀌지 않는다.
pub fn parse_date_header(raw: &str) -> Option<String> {
    if !raw.contains("Date") || TIMESTAMP_TAG.is_match(raw) {
        return None;
    }
    let text = HTML_TAGS.replace_all(raw, "");
    let text = HTML_NBSP.replace_all(&text, " ").replace('\u{a0}', " ");
    let c = DATE_HEADER.captures(text.trim())?;
    let (y, m, d) = match c.get(1) {
        Some(_) => (&c[1], &c[2], &c[3]),
        None => (&c[4], &c[5], &c[6]),
    };
    Some(format!("{y}-{m:0>2}-{d:0>2}"))
}

/// 본문 앞의 시각 `HH시 mm분 ss초`와, 그 태그가 끝나는 바이트 위치.
pub fn timestamp(raw: &str) -> Option<(String, usize)> {
    let c = TIMESTAMP.captures(raw)?;
    Some((c[1].to_string(), c.get(0)?.end()))
}

/// 시각 부분(첫 대괄호)을 뺀 본문.
pub fn clean_message(raw: &str) -> String {
    strip_html(&FIRST_BRACKET.replacen(raw, 1, ""))
}

/// "8억 5000만", "1,000,000", "[36]" 같은 숫자를 값으로 바꾼다 (`parseKoreanNumber`).
pub fn parse_korean_number(text: &str) -> i64 {
    let clean: String = text
        .chars()
        .filter(|c| !matches!(c, '[' | ']' | ',') && !c.is_whitespace())
        .collect();
    if clean.is_empty() {
        return 0;
    }
    if clean.chars().all(|c| c.is_ascii_digit()) {
        return clean.parse().unwrap_or(0);
    }
    KOREAN_UNIT
        .captures_iter(&clean)
        .map(|c| {
            let n: i64 = c[1].parse().unwrap_or(0);
            match c.get(2).map(|u| u.as_str()) {
                Some("억") => n * 100_000_000,
                Some("만") => n * 10_000,
                _ => n,
            }
        })
        .sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LINE: &str = r##"<font size="2" color="white"> [14시 22분 15초] </font> <font size="2" color="#ff64ff">경험치가 1,000,000 올랐습니다.</font></br>"##;

    #[test]
    fn extracts_parts() {
        assert_eq!(message_font_color(LINE), "#ff64ff");
        assert_eq!(timestamp(LINE).unwrap().0, "14시 22분 15초");
        assert_eq!(clean_message(LINE), "경험치가 1,000,000 올랐습니다.");
    }

    #[test]
    fn korean_numbers() {
        assert_eq!(parse_korean_number("8억 5000만"), 850_000_000);
        assert_eq!(parse_korean_number("[1,000,000]"), 1_000_000);
        assert_eq!(parse_korean_number("3500만"), 35_000_000);
        assert_eq!(parse_korean_number("없음"), 0);
    }

    #[test]
    fn date_header_only_without_timestamp() {
        let header = r##"<font color="white"> <b> Date : 2026년  4월 22일 </b></font></br>"##;
        assert_eq!(parse_date_header(header).as_deref(), Some("2026-04-22"));
        let chat = r##"<font color="white"> [ 1시 2분 3초] </font><font color="#ffffff">Date : 2000-01-01</font>"##;
        assert_eq!(parse_date_header(chat), None);
    }

    #[test]
    fn html_entities() {
        assert_eq!(strip_html("<b>a&nbsp;&amp;&lt;b&gt;&quot;</b>"), "a &<b>\"");
    }
}
