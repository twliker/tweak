//! 기능 계약 — 1:1 대화 상대와 닮은 아이디 찾기 (TWeak 추가)
//!
//! - 1:1 메신저 기록(`MsgerLog\*.html`)에서 상대 아이디를 꺼낸다: 흰 글씨(`#ffffff`) 글꼴 태그 바로 뒤 "아이디 :".
//! - 에타 랭킹 아이디와 견준다. 같은 아이디는 닮은 것이 아니다.
//!   - 모양이 헷갈리는 글자만 다름([`Likeness::Confusable`]): 대소문자, l·I·1·|, O·0, 그리스·키릴 글자 중 라틴과 같아 보이는 것,
//!     한글 된소리 첫소리(ㄲ·ㄸ·ㅃ·ㅆ·ㅉ ↔ ㄱ·ㄷ·ㅂ·ㅅ·ㅈ)를 같은 글자로 보고 같아지면.
//!   - 글자 하나만 더하거나 빼거나 바꾼 것([`Likeness::OneEdit`]).
//! - 헷갈리는 글자 차이가 먼저, 그다음 등수 순. 많아야 [`MAX_LOOKALIKES`]개.
//! - 회귀: 아래 단위 테스트.

use std::sync::LazyLock;

use regex::Regex;

/// 한 번에 알려 줄 닮은 아이디 수
pub const MAX_LOOKALIKES: usize = 3;

/// 얼마나 닮았는지.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Likeness {
    /// 헷갈리는 글자만 다르다 (사칭 가능성이 높다)
    Confusable,
    /// 글자 하나 차이
    OneEdit,
}

impl Likeness {
    pub fn label(self) -> &'static str {
        match self {
            Likeness::Confusable => "헷갈리는 글자",
            Likeness::OneEdit => "한 글자 차이",
        }
    }
}

/// 헷갈리는 글자를 하나로 모은다.
fn fold_char(c: char) -> char {
    let c = match c {
        // 그리스·키릴 → 라틴
        'А' | 'а' | 'Α' | 'α' => 'a',
        'В' | 'в' | 'Β' | 'β' => 'b',
        'С' | 'с' | 'ς' => 'c',
        'Е' | 'е' | 'Ε' | 'ε' => 'e',
        'Н' | 'н' | 'Η' => 'h',
        'І' | 'і' | 'Ι' | 'ι' | 'Ӏ' => 'l',
        'К' | 'к' | 'Κ' | 'κ' => 'k',
        'М' | 'м' | 'Μ' => 'm',
        'Ν' | 'ν' => 'n',
        'О' | 'о' | 'Ο' | 'ο' => 'o',
        'Р' | 'р' | 'Ρ' | 'ρ' => 'p',
        'Т' | 'т' | 'Τ' | 'τ' => 't',
        'Х' | 'х' | 'Χ' | 'χ' => 'x',
        'У' | 'у' | 'Υ' | 'γ' => 'y',
        'Ζ' => 'z',
        c => c,
    };
    match c.to_lowercase().next().unwrap_or(c) {
        'i' | '1' | '|' | 'ı' => 'l',
        '0' => 'o',
        c => fold_hangul(c),
    }
}

/// 한글 음절의 된소리 첫소리를 예사소리로 바꾼다 (뜨 → 드).
fn fold_hangul(c: char) -> char {
    const BASE: u32 = 0xAC00;
    let code = c as u32;
    if !(BASE..=0xD7A3).contains(&code) {
        return c;
    }
    let index = code - BASE;
    let (initial, rest) = (index / 588, index % 588);
    // 첫소리 순서: ㄱ0 ㄲ1 ㄴ2 ㄷ3 ㄸ4 ㄹ5 ㅁ6 ㅂ7 ㅃ8 ㅅ9 ㅆ10 ㅇ11 ㅈ12 ㅉ13 …
    let plain = match initial {
        1 => 0,
        4 => 3,
        8 => 7,
        10 => 9,
        13 => 12,
        i => i,
    };
    char::from_u32(BASE + plain * 588 + rest).unwrap_or(c)
}

/// 헷갈리는 글자를 모은 아이디
pub fn fold(name: &str) -> String {
    name.trim().chars().map(fold_char).collect()
}

/// 글자 하나만 다른지 (더하기·빼기·바꾸기 한 번). 같으면 false.
pub fn one_edit(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (a.chars().collect(), b.chars().collect());
    let (short, long) = if a.len() <= b.len() {
        (&a, &b)
    } else {
        (&b, &a)
    };
    if long.len() - short.len() > 1 || a == b {
        return false;
    }
    let same_front = short
        .iter()
        .zip(long.iter())
        .take_while(|(x, y)| x == y)
        .count();
    if short.len() == long.len() {
        // 바꾸기: 앞이 같고 남은 뒤도 하나 건너 같다.
        short[same_front + 1..] == long[same_front + 1..]
    } else {
        // 더하기·빼기: 긴 쪽에서 한 글자를 빼면 같다.
        short[same_front..] == long[same_front + 1..]
    }
}

/// `partner`와 `other`가 얼마나 닮았는지. 같은 아이디거나 닮지 않았으면 `None`.
pub fn likeness(partner: &str, other: &str) -> Option<Likeness> {
    let (partner, other) = (partner.trim(), other.trim());
    if partner.is_empty() || partner == other {
        return None;
    }
    if fold(partner) == fold(other) {
        Some(Likeness::Confusable)
    } else if one_edit(partner, other) {
        Some(Likeness::OneEdit)
    } else {
        None
    }
}

static PARTNER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)<font[^>]*color\s*=\s*["']?#ffffff["']?[^>]*>\s*([^:<]+?)\s*:"#).unwrap()
});

/// 1:1 메신저 기록에서 상대 아이디 (나온 차례, 중복 없음)
pub fn messenger_partners(html: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in PARTNER.captures_iter(html) {
        let name = c[1].trim();
        if !name.is_empty() && !out.iter().any(|n| n == name) {
            out.push(name.to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn confusable_letters_fold_together() {
        assert_eq!(likeness("YuILin", "YulLin"), Some(Likeness::Confusable));
        assert_eq!(likeness("B0ss", "Boss"), Some(Likeness::Confusable));
        assert_eq!(likeness("뜨뜨해", "드드해"), Some(Likeness::Confusable));
        // 키릴 а(U+0430)와 라틴 a
        assert_eq!(likeness("K\u{0430}ra", "Kara"), Some(Likeness::Confusable));
        assert_eq!(
            likeness("Kara", "Kara"),
            None,
            "같은 아이디는 닮은 것이 아니다"
        );
    }

    #[test]
    fn one_edit_catches_added_dropped_or_changed_letter() {
        assert_eq!(likeness("드드해1", "드드해"), Some(Likeness::OneEdit));
        assert_eq!(likeness("드드해", "드드혜"), Some(Likeness::OneEdit));
        assert_eq!(likeness("abc", "xbc"), Some(Likeness::OneEdit));
        assert_eq!(likeness("abcd", "abd"), Some(Likeness::OneEdit));
        assert_eq!(likeness("abcd", "abef"), None);
        assert!(!one_edit("ab", "abcd"));
        assert!(!one_edit("same", "same"));
    }

    #[test]
    fn partners_come_from_white_name_tags() {
        let html = concat!(
            "<font color=\"#ffffff\">상대아이디 : 안녕하세요</font><br>",
            "<font color='#00ffff'>내아이디 : 네</font><br>",
            "<FONT size=2 COLOR=\"#FFFFFF\"> 상대아이디 : 거래 가능?</FONT>",
            "<font color=\"#ffffff\">다른상대 : 저도요</font>",
        );
        assert_eq!(messenger_partners(html), ["상대아이디", "다른상대"]);
        assert!(messenger_partners("<p>내용 없음</p>").is_empty());
    }
}
