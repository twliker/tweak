//! HTML 글의 문자 참조 풀기 (기존이 쓰는 `entities` 패키지의 `decodeHTML`, 기본 Legacy 방식).
//!
//! - 이름 참조는 표(`html_entities.tsv`, 기존 패키지에서 뽑은 2,125개)에서 가장 긴 것을 고른다.
//!   세미콜론으로 끝난 이름, 또는 세미콜론을 생략해도 되는 이름(106개)만 맞는다. 뒤에 글자가 더 붙어도 푼다(`&notit;` → `¬it;`).
//! - 숫자 참조(`&#10진수`, `&#x16진수`)는 세미콜론이 없어도 풀고, 잘못된 값은 U+FFFD, 128~159는 Windows-1252 글자로 바꾼다.
//! - 맞지 않으면 `&`를 그대로 둔다.

use std::collections::HashMap;
use std::sync::OnceLock;

struct Table {
    /// 이름 → (값, 세미콜론 생략 가능)
    names: HashMap<&'static str, (String, bool)>,
    longest: usize,
}

fn table() -> &'static Table {
    static TABLE: OnceLock<Table> = OnceLock::new();
    TABLE.get_or_init(|| {
        let mut names = HashMap::new();
        let mut longest = 0;
        for line in include_str!("html_entities.tsv").lines() {
            let mut parts = line.split('\t');
            let (Some(name), Some(cps)) = (parts.next(), parts.next()) else {
                continue;
            };
            let legacy = parts.next() == Some("L");
            let value = cps
                .split(' ')
                .filter_map(|h| u32::from_str_radix(h, 16).ok())
                .filter_map(char::from_u32)
                .collect();
            longest = longest.max(name.len());
            names.insert(name, (value, legacy));
        }
        Table { names, longest }
    })
}

/// 기존 C1 제어 문자 바꾸기 (128~159)
const C1: [u32; 32] = [
    8364, 0, 8218, 402, 8222, 8230, 8224, 8225, 710, 8240, 352, 8249, 338, 0, 381, 0, 0, 8216,
    8217, 8220, 8221, 8226, 8211, 8212, 732, 8482, 353, 8250, 339, 0, 382, 376,
];

fn code_point(cp: u64) -> char {
    if cp == 0 || (0xd800..=0xdfff).contains(&cp) || cp > 0x10ffff {
        return '\u{fffd}';
    }
    let cp = cp as u32;
    let cp = if (128..=159).contains(&cp) {
        match C1[(cp - 128) as usize] {
            0 => cp,
            v => v,
        }
    } else {
        cp
    };
    char::from_u32(cp).unwrap_or('\u{fffd}')
}

/// `&#…` 풀기: (먹은 바이트 수(`#`부터), 글자). 숫자가 없으면 `None`.
fn numeric(rest: &str) -> Option<(usize, char)> {
    let b = rest.as_bytes();
    let mut i = 1; // '#'
    let hex = b.get(i).is_some_and(|c| c | 0x20 == b'x');
    if hex {
        i += 1;
    }
    let start = i;
    let mut cp: u64 = 0;
    while let Some(&c) = b.get(i) {
        let d = if hex {
            (c as char).to_digit(16)
        } else {
            (c as char).to_digit(10)
        };
        let Some(d) = d else { break };
        cp = cp
            .saturating_mul(if hex { 16 } else { 10 })
            .saturating_add(u64::from(d));
        i += 1;
    }
    if i == start {
        return None;
    }
    if b.get(i) == Some(&b';') {
        i += 1;
    }
    Some((i, code_point(cp)))
}

/// `&이름…` 풀기: (먹은 바이트 수, 값)
fn named(rest: &str) -> Option<(usize, &'static str)> {
    let t = table();
    let b = rest.as_bytes();
    if !b.first().is_some_and(u8::is_ascii_alphabetic) {
        return None;
    }
    let run = b
        .iter()
        .take(t.longest)
        .take_while(|c| c.is_ascii_alphanumeric())
        .count();
    for len in (1..=run).rev() {
        let name = &rest[..len];
        if let Some((value, legacy)) = t.names.get(name) {
            if b.get(len) == Some(&b';') {
                return Some((len + 1, value.as_str()));
            }
            if *legacy {
                return Some((len, value.as_str()));
            }
        }
    }
    None
}

/// HTML 문자 참조를 푼다 (`decodeHTML`).
pub fn decode_html(input: &str) -> String {
    if !input.contains('&') {
        return input.to_string();
    }
    let mut out = String::with_capacity(input.len());
    let mut rest = input;
    while let Some(at) = rest.find('&') {
        out.push_str(&rest[..at]);
        let after = &rest[at + 1..];
        let hit = if after.starts_with('#') {
            numeric(after).map(|(n, c)| (n, c.to_string()))
        } else {
            named(after).map(|(n, v)| (n, v.to_string()))
        };
        match hit {
            Some((n, v)) => {
                out.push_str(&v);
                rest = &after[n..];
            }
            None => {
                out.push('&');
                rest = after;
            }
        }
    }
    out.push_str(rest);
    out
}

#[cfg(test)]
mod tests {
    use super::decode_html;

    #[test]
    fn decodes_like_entities_package() {
        assert_eq!(decode_html("리사&#208;"), "리사Ð");
        assert_eq!(decode_html("&amp;#208;"), "&#208;");
        assert_eq!(decode_html("&notin; &notit; &ampx AT&T"), "∉ ¬it; &x AT&T");
        assert_eq!(
            decode_html("&#128;&#x0;&#xD800;&#;&"),
            "€\u{fffd}\u{fffd}&#;&"
        );
    }
}
