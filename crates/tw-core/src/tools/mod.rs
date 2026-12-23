//! 계산기·시뮬레이터 도구의 순수 계산 (기존 `shared/*Calculator.ts`와 도구 화면 스크립트).

pub mod abbreviation;
pub mod buff_book;
pub mod calc_fields;
pub mod coefficient;
pub mod damage;
pub mod equipment_dic;
pub mod equipment_sim;
pub mod eta_calc;
pub mod eta_ranking;
pub mod evolution;
pub mod hit_grounds;
pub mod hunting_exp;
pub mod hunting_path;
pub mod lumina;
pub mod lumina_vision;
pub mod magic_stone;
pub mod qte;
pub mod redistribution;
pub mod redistribution_goal;
pub mod relic;
pub mod siena;
pub mod thesis_core;
pub mod web_tool;
pub mod weekly_seed;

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

/// `toLocaleString(undefined, {minimumFractionDigits: 2, maximumFractionDigits: 2})`
pub fn locale_fixed2(n: f64) -> String {
    let text = crate::xp_display::js_locale_digits(n, 2);
    match text.split_once('.') {
        Some((int, frac)) => format!("{int}.{frac:0<2}"),
        None => format!("{text}.00"),
    }
}

/// JS `Number(text)` (문자열). 숫자가 아니면 NaN.
pub fn js_number_text(text: &str) -> f64 {
    let t = text.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    if t.is_empty() {
        return 0.0;
    }
    let (sign, body) = match t.as_bytes()[0] {
        b'-' => (-1.0, &t[1..]),
        b'+' => (1.0, &t[1..]),
        _ => (1.0, t),
    };
    if body == "Infinity" {
        return sign * f64::INFINITY;
    }
    if body.len() == t.len() {
        for (prefix, radix) in [
            ("0x", 16),
            ("0X", 16),
            ("0o", 8),
            ("0O", 8),
            ("0b", 2),
            ("0B", 2),
        ] {
            if let Some(digits) = body.strip_prefix(prefix) {
                return if !digits.is_empty() && digits.chars().all(|c| c.is_digit(radix)) {
                    digits.chars().fold(0.0, |acc, c| {
                        acc * f64::from(radix) + f64::from(c.to_digit(radix).unwrap_or(0))
                    })
                } else {
                    f64::NAN
                };
            }
        }
    }
    if decimal_literal(body, true) {
        body.parse::<f64>().map(|v| sign * v).unwrap_or(f64::NAN)
    } else {
        f64::NAN
    }
}

/// 십진 숫자 글인지 (`1`, `1.5`, `.5`, 지수). `loose`면 "1."도 받는다.
fn decimal_literal(s: &str, loose: bool) -> bool {
    let (mantissa, exponent) = match s.find(['e', 'E']) {
        Some(i) => (&s[..i], Some(&s[i + 1..])),
        None => (s, None),
    };
    let (int, frac) = match mantissa.split_once('.') {
        Some((i, f)) => (i, Some(f)),
        None => (mantissa, None),
    };
    let digits = |x: &str| x.bytes().all(|b| b.is_ascii_digit());
    let mantissa_ok = digits(int)
        && match frac {
            None => !int.is_empty(),
            Some(f) => digits(f) && (!f.is_empty() || (loose && !int.is_empty())),
        };
    let exponent_ok = match exponent {
        None => true,
        Some(e) => {
            let e = e.strip_prefix(['+', '-']).unwrap_or(e);
            !e.is_empty() && digits(e)
        }
    };
    mantissa_ok && exponent_ok
}

/// 숫자 입력 칸이 받는 값 (HTML 숫자 칸의 값 정리: 올바른 소수가 아니면 빈 글).
pub fn sanitize_number(text: &str) -> String {
    let body = text.strip_prefix('-').unwrap_or(text);
    if decimal_literal(body, false) && js_number_text(text).is_finite() {
        text.to_string()
    } else {
        String::new()
    }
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
        assert_eq!(locale_fixed2(12345.675), "12,345.68");
        assert_eq!(locale_fixed2(3.0), "3.00");
        assert_eq!(locale_fixed2(0.5), "0.50");
        assert_eq!(js_number_text(""), 0.0);
        assert_eq!(js_number_text(" 1e3 "), 1000.0);
        assert_eq!(js_number_text("0x10"), 16.0);
        assert_eq!(js_number_text("1."), 1.0);
        assert!(js_number_text("12a").is_nan());
        assert!(js_number_text("-0x10").is_nan());
        assert_eq!(sanitize_number("-12.5"), "-12.5");
        assert_eq!(sanitize_number(".5"), ".5");
        assert_eq!(sanitize_number("1."), "");
        assert_eq!(sanitize_number("+1"), "");
        assert_eq!(sanitize_number(" 1"), "");
        assert_eq!(sanitize_number("abc"), "");
    }
}
