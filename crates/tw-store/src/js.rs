//! 기존 앱(JS)이 쓴 JSON과 바이트 단위로 같게 읽고 쓰기 위한 도우미.
//!
//! - 객체 키 순서: JS는 배열 인덱스 모양 키(`"0"`, `"12"`)를 숫자 순으로 먼저 두고 나머지는 넣은 순서를 지킨다.
//!   `JSON.parse` 결과를 다시 `JSON.stringify`하면 그 순서로 나온다. [`parse`]가 같은 순서로 맞춘다.
//! - 숫자: JS 숫자는 하나의 실수다. `1.0`은 `1`, `1e2`는 `100`으로 쓴다. [`stringify`]가 JS 표기로 쓴다.
//! - 같음: `util.isDeepStrictEqual` 기준. 객체는 키 순서와 무관, 숫자는 값으로 비교한다. [`equal`].

use serde_json::{Map, Number, Value};

fn is_array_index(k: &str) -> bool {
    !k.is_empty()
        && k.bytes().all(|b| b.is_ascii_digit())
        && (k == "0" || !k.starts_with('0'))
        && k.parse::<u64>().is_ok_and(|n| n < 4_294_967_295)
}

/// 객체 키를 JS 순서로 다시 놓는다 (안쪽까지).
pub fn reorder(v: Value) -> Value {
    match v {
        Value::Object(m) => {
            let (mut index, rest): (Vec<_>, Vec<_>) =
                m.into_iter().partition(|(k, _)| is_array_index(k));
            index.sort_by_key(|(k, _)| k.parse::<u64>().unwrap());
            Value::Object(
                index
                    .into_iter()
                    .chain(rest)
                    .map(|(k, v)| (k, reorder(v)))
                    .collect(),
            )
        }
        Value::Array(a) => Value::Array(a.into_iter().map(reorder).collect()),
        other => other,
    }
}

/// `JSON.parse`
pub fn parse(text: &str) -> serde_json::Result<Value> {
    serde_json::from_str::<Value>(text).map(reorder)
}

/// JS `Number.prototype.toString`
pub fn number_text(f: f64) -> String {
    if f.is_nan() || f.is_infinite() {
        return "null".into(); // JSON.stringify
    }
    if f == 0.0 {
        return "0".into();
    }
    let abs = f.abs();
    if (1e-6..1e21).contains(&abs) {
        if f.fract() == 0.0 && abs < 9.007_199_254_740_992e15 {
            return format!("{}", f as i64);
        }
        return shortest_even(f);
    }
    // 지수 표기: 1e+21, 1.5e-7
    let s = format!("{f:e}");
    let (mantissa, exp) = s.split_once('e').unwrap();
    let exp: i32 = exp.parse().unwrap();
    format!(
        "{mantissa}e{}{}",
        if exp >= 0 { "+" } else { "-" },
        exp.abs()
    )
}

/// 가장 짧은 소수 표기. 같은 거리의 두 표기가 있으면 JS처럼 끝자리가 짝수인 쪽을 고른다
/// (Rust 표기는 그런 경우 다른 쪽을 고를 수 있다).
fn shortest_even(f: f64) -> String {
    let abs = f.abs();
    let sign = if f < 0.0 { "-" } else { "" };
    let s = format!("{abs}");
    let Some(last) = s.chars().last().and_then(|c| c.to_digit(10)) else {
        return format!("{sign}{s}");
    };
    if !s.contains('.') || last % 2 == 0 {
        return format!("{sign}{s}");
    }
    let head = &s[..s.len() - 1];
    // 정확한 십진 값 (끝 0 제거)
    let exact = format!("{abs:.1100}");
    let exact = exact.trim_end_matches('0');
    for alt in [last - 1, last + 1] {
        if alt > 9 {
            continue;
        }
        let candidate = format!("{head}{alt}");
        if candidate.parse::<f64>().map(f64::to_bits) != Ok(abs.to_bits()) {
            continue;
        }
        let lower = format!("{head}{}", last.min(alt));
        if exact == format!("{lower}5") {
            return format!("{sign}{candidate}");
        }
    }
    format!("{sign}{s}")
}

fn number_value(n: &Number) -> String {
    if let Some(i) = n.as_i64() {
        return i.to_string();
    }
    if let Some(u) = n.as_u64() {
        return u.to_string();
    }
    number_text(n.as_f64().unwrap_or(f64::NAN))
}

fn push_string(out: &mut String, s: &str) {
    out.push_str(&serde_json::to_string(s).unwrap());
}

fn write(out: &mut String, v: &Value) {
    match v {
        Value::Null => out.push_str("null"),
        Value::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
        Value::Number(n) => out.push_str(&number_value(n)),
        Value::String(s) => push_string(out, s),
        Value::Array(a) => {
            out.push('[');
            for (i, x) in a.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                write(out, x);
            }
            out.push(']');
        }
        Value::Object(m) => {
            out.push('{');
            for (i, (k, x)) in m.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                push_string(out, k);
                out.push(':');
                write(out, x);
            }
            out.push('}');
        }
    }
}

/// `JSON.stringify`
pub fn stringify(v: &Value) -> String {
    let mut out = String::new();
    write(&mut out, v);
    out
}

/// JS 숫자 값 (정수면 정수로 둔다).
pub fn num(f: f64) -> Value {
    if f.fract() == 0.0 && f.abs() < 9.007_199_254_740_992e15 {
        Value::from(f as i64)
    } else {
        Number::from_f64(f)
            .map(Value::Number)
            .unwrap_or(Value::Null)
    }
}

/// `util.isDeepStrictEqual` (JSON 값)
pub fn equal(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(p, q)| equal(p, q))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| equal(v, w)))
        }
        _ => a == b,
    }
}

/// 같은 키를 다시 넣으면 자리를 지키는 객체 넣기 (JS 객체 대입).
pub fn set(m: &mut Map<String, Value>, k: impl Into<String>, v: Value) {
    let k = k.into();
    if let Some(slot) = m.get_mut(&k) {
        *slot = v;
    } else {
        m.insert(k, v);
    }
}

/// JS 참 거짓 판정
pub fn truthy(v: &Value) -> bool {
    match v {
        Value::Null => false,
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64().is_some_and(|f| f != 0.0 && !f.is_nan()),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

/// JS `String.prototype.trim` 공백 판정
pub fn is_js_space(c: char) -> bool {
    c.is_whitespace() || c == '\u{FEFF}'
}

pub fn trim(s: &str) -> &str {
    s.trim_matches(is_js_space)
}

/// JS 문자열 길이 (UTF-16 단위)
pub fn length(s: &str) -> usize {
    s.encode_utf16().count()
}

/// JS `Number(value)` (문자열은 JS 숫자 문법, 빈 배열·`null`은 0, 원소 하나인 배열은 그 원소, 객체는 NaN).
pub fn number(v: Option<&Value>) -> f64 {
    match v {
        None => f64::NAN,
        Some(Value::Null) => 0.0,
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => tw_core::diary_view::js_number(s),
        Some(Value::Array(a)) => match a.as_slice() {
            [] => 0.0,
            [one] if !one.is_array() && !one.is_object() => number(Some(one)),
            _ => f64::NAN,
        },
        Some(Value::Object(_)) => f64::NAN,
    }
}

/// JS `s.slice(0, n)` (UTF-16 단위, 잘린 대리 쌍은 뺀다)
pub fn slice(s: &str, n: usize) -> String {
    let mut used = 0;
    s.chars()
        .take_while(|c| {
            used += c.len_utf16();
            used <= n
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ties_pick_even_last_digit_like_js() {
        // 1160690308026898.25 (.2와 .3 사이 한가운데)
        let tie = f64::from_bits(4832501561773279305);
        assert_eq!(number_text(tie), "1160690308026898.2");
        assert_eq!(number_text(-tie), "-1160690308026898.2");
        assert_eq!(number_text(0.1 + 0.2), "0.30000000000000004");
        assert_eq!(number_text(2.5), "2.5");
    }

    #[test]
    fn js_order_numbers_and_equality() {
        let v = parse(r#"{"b":1.0,"10":2,"2":[1e2,0.5]}"#).unwrap();
        assert_eq!(stringify(&v), r#"{"2":[100,0.5],"10":2,"b":1}"#);
        assert!(equal(
            &parse(r#"{"a":1,"b":2}"#).unwrap(),
            &parse(r#"{"b":2.0,"a":1}"#).unwrap()
        ));
        assert_eq!(number_text(1e21), "1e+21");
        assert_eq!(number_text(1.5e-7), "1.5e-7");
        assert_eq!(number_text(0.1), "0.1");
        assert_eq!(stringify(&Value::from("a\u{1f}\"")), r#""a\u001f\"""#);
    }

    /// 실제 숙제 진행 값에서 발견: 정확하지 않은 실수 해석은 마지막 자리를 바꾼다 (serde_json `float_roundtrip` 필요).
    #[test]
    fn floats_round_trip_exactly() {
        for text in [
            "0.30000000000000004",
            "1795964400.34375004",
            "12.4374996",
            "5.515625001",
        ] {
            assert_eq!(
                stringify(&parse(text).unwrap()),
                number_text(text.parse::<f64>().unwrap())
            );
        }
        assert_eq!(
            stringify(&parse("0.30000000000000004").unwrap()),
            "0.30000000000000004"
        );
    }
}
