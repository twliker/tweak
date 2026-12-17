//! 기능 계약 — 게시판 감시 공통 (기존 `webMonitorUtils.ts`)
//!
//! - 정상 확인 간격은 5분이다. 요청 사이에는 1.5~3초를 무작위로 쉰다(외부 사이트 차단 방지).
//! - 연속 실패하면 1분부터 두 배씩(최대 5분) 늦춘다. 늦춤은 정상 간격에 더한다(실패가 요청을 늘리지 않는다).
//! - 게시판 HTML 글은 태그를 지우고 흔한 문자 참조(`&amp;` 등)를 풀어 보인다.
//! - 회귀: 이 파일의 테스트.

pub const CHECK_INTERVAL_MS: u64 = 300_000;
pub const MIN_DELAY_MS: u64 = 1_500;
pub const MAX_DELAY_MS: u64 = 3_000;
pub const BACKOFF_BASE_MS: u64 = 60_000;
pub const MAX_BACKOFF_MS: u64 = 300_000;

/// 연속 실패 횟수에 따른 늦춤 (기존 `calculateBackoffMs`)
pub fn backoff_ms(errors: u32) -> u64 {
    if errors == 0 {
        return 0;
    }
    BACKOFF_BASE_MS
        .saturating_mul(1u64 << (errors - 1).min(20))
        .min(MAX_BACKOFF_MS)
}

/// `seed`로 고른 쉬는 시간 (`min..=max`)
pub fn delay_ms(min: u64, max: u64, seed: u64) -> u64 {
    if max <= min {
        return min;
    }
    // splitmix64: 시각 같은 비슷한 seed도 고르게 흩는다.
    let mut z = seed.wrapping_add(0x9e37_79b9_7f4a_7c15);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    min + z % (max - min + 1)
}

/// 태그를 지우고 문자 참조를 풀고 앞뒤 공백을 지운다.
pub fn html_text(html: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut in_tag = false;
    for c in html.chars() {
        match c {
            '<' => in_tag = true,
            '>' if in_tag => in_tag = false,
            _ if !in_tag => out.push(c),
            _ => {}
        }
    }
    decode_entities(&out).trim().to_string()
}

fn decode_entities(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(i) = rest.find('&') {
        out.push_str(&rest[..i]);
        rest = &rest[i..];
        // 바이트로 찾아야 한글 같은 여러 바이트 글자 가운데를 자르지 않는다.
        let Some(end) = rest.as_bytes()[..rest.len().min(12)]
            .iter()
            .position(|&b| b == b';')
        else {
            out.push('&');
            rest = &rest[1..];
            continue;
        };
        let name = &rest[1..end];
        let decoded = match name {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" => Some('\''),
            "nbsp" => Some(' '),
            _ => name
                .strip_prefix("#x")
                .or_else(|| name.strip_prefix("#X"))
                .and_then(|h| u32::from_str_radix(h, 16).ok())
                .or_else(|| name.strip_prefix('#').and_then(|d| d.parse().ok()))
                .and_then(char::from_u32),
        };
        match decoded {
            Some(c) => {
                out.push(c);
                rest = &rest[end + 1..];
            }
            None => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_doubles_up_to_five_minutes() {
        assert_eq!(backoff_ms(0), 0);
        assert_eq!(backoff_ms(1), 60_000);
        assert_eq!(backoff_ms(2), 120_000);
        assert_eq!(backoff_ms(3), 240_000);
        assert_eq!(backoff_ms(4), 300_000);
        assert_eq!(backoff_ms(99), 300_000);
    }

    #[test]
    fn delays_stay_in_range() {
        for seed in 0..500 {
            let d = delay_ms(MIN_DELAY_MS, MAX_DELAY_MS, seed);
            assert!((MIN_DELAY_MS..=MAX_DELAY_MS).contains(&d));
        }
        assert_eq!(delay_ms(0, 0, 7), 0);
    }

    #[test]
    fn strips_tags_and_entities() {
        assert_eq!(
            html_text(" <b>검 &amp; 방패</b> &lt;팝&gt; &#39;x&#x27; &unknown; a&b "),
            "검 & 방패 <팝> 'x' &unknown; a&b"
        );
    }

    #[test]
    fn ampersand_before_korean_does_not_panic() {
        assert_eq!(html_text("A&B 미르의 장비 & 미"), "A&B 미르의 장비 & 미");
        assert_eq!(html_text("&미미미미;"), "&미미미미;");
    }
}
