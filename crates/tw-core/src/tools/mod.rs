//! 계산기·시뮬레이터 도구의 순수 계산 (기존 `shared/*Calculator.ts`와 도구 화면 스크립트).

pub mod evolution;
pub mod hunting_exp;
pub mod magic_stone;
pub mod relic;
pub mod thesis_core;

/// JS `parseInt(text, 10)` (앞 공백·부호 다음 숫자까지, 숫자가 없으면 `None`).
pub fn js_parse_int(text: &str) -> Option<f64> {
    let t = text.trim_start();
    let (sign, rest) = match t.as_bytes().first() {
        Some(b'-') => (-1.0, &t[1..]),
        Some(b'+') => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<f64>().ok().map(|n| sign * n)
}

/// JS `Math.round` (딱 중간이면 큰 쪽).
pub fn js_round(v: f64) -> f64 {
    let f = v.floor();
    if v - f >= 0.5 { f + 1.0 } else { f }
}

/// JS 숫자 → 글 (`String(n)`, 작은 범위의 값).
pub fn js_number_string(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 1e16 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// `toLocaleString('ko-KR')` (소수 셋째 자리까지)
pub fn locale(n: f64) -> String {
    crate::xp_display::js_locale_digits(n, 3)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_helpers() {
        assert_eq!(js_parse_int(" 12abc"), Some(12.0));
        assert_eq!(js_parse_int("-3.9"), Some(-3.0));
        assert_eq!(js_parse_int("abc"), None);
        assert_eq!(js_parse_int(""), None);
        assert_eq!(js_round(2.5), 3.0);
        assert_eq!(js_round(-2.5), -2.0);
        assert_eq!(js_number_string(12.5), "12.5");
        assert_eq!(locale(1234567.0), "1,234,567");
    }
}
