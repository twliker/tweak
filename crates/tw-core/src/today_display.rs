//! 오늘 요약 HUD 표시 규칙 (기존 `renderer/game-overlay/today-summary.ts`).

use crate::loot_record::group_thousands;

/// HUD 표시·접힘(둘 다 기본 켬)·불투명도(0.2~1) 설정 키
pub const SHOW_KEY: &str = "showTodaySummaryHud";
pub const COLLAPSED_KEY: &str = "todaySummaryCollapsed";
pub const OPACITY_KEY: &str = "todaySummaryOpacity";
pub const OPACITY_RANGE: (i32, i32) = (20, 100);
/// 설정에서 적을 수 있는 자리의 범위 (±)
pub const POSITION_LIMIT: i32 = 2_000;

/// 저장한 불투명도 (백분율). 없거나 이상하면 100.
pub fn opacity_percent(value: Option<&serde_json::Value>) -> i32 {
    value
        .and_then(serde_json::Value::as_f64)
        .filter(|v| v.is_finite())
        .map_or(OPACITY_RANGE.1, |v| (v * 100.).round() as i32)
        .clamp(OPACITY_RANGE.0, OPACITY_RANGE.1)
}

/// 목록에 보이는 득템 수·남은 숙제 수
pub const MAX_VISIBLE_LOOT_ITEMS: usize = 3;
pub const MAX_VISIBLE_HOMEWORK_ITEMS: usize = 3;

/// 목록 한 줄: 이름과 값, 또는 안내 한 줄.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    Pair(String, String),
    Note(String),
}

/// JS 숫자 문자열 (정수는 소수점 없이).
pub fn number_text(n: f64) -> String {
    if n.fract() == 0. && n.abs() < 9e15 {
        format!("{}", n as i64)
    } else {
        format!("{n}")
    }
}

/// SEED 순수익: 만 미만은 쉼표, 그 위는 조·억·만 (만 아래는 버림). 소수는 버린다.
pub fn format_seed(value: f64) -> String {
    if !value.is_finite() {
        return "0".into();
    }
    let seed = value.trunc().abs() as i64;
    let sign = if value < 0. && seed != 0 { "-" } else { "" };
    if seed < 10_000 {
        return format!("{sign}{}", group_thousands(seed));
    }
    let mut parts = Vec::new();
    let mut rest = seed;
    for (label, unit) in [
        ("조", 1_000_000_000_000i64),
        ("억", 100_000_000),
        ("만", 10_000),
    ] {
        if rest >= unit {
            parts.push(format!("{}{label}", rest / unit));
            rest %= unit;
        }
    }
    format!("{sign}{}", parts.join(" "))
}

/// `2026-12-05` → `12.05`
pub fn date_label(date: &str) -> String {
    date.get(5..).unwrap_or("").replacen('-', ".", 1)
}

pub fn elso_text(elso: i64) -> String {
    format!("{} P", group_thousands(elso))
}

/// 접힌 상태 세 줄.
pub fn compact_text(seed: i64, elso: i64, essence: i64, remaining_homework: usize) -> String {
    format!(
        "SEED 순수익 {}\nELSO {} P\n경험의 정수 {}개 · 남은 숙제 {remaining_homework}개",
        format_seed(seed as f64),
        group_thousands(elso),
        group_thousands(essence)
    )
}

/// 오늘 획득 아이템 목록 (많은 순으로 받은 목록에서 3개, 나머지는 "외 n종").
pub fn loot_rows(items: &[(String, i64)]) -> Vec<Row> {
    if items.is_empty() {
        return vec![Row::Note("기록된 아이템이 없습니다.".into())];
    }
    let mut rows: Vec<Row> = items
        .iter()
        .take(MAX_VISIBLE_LOOT_ITEMS)
        .map(|(name, count)| Row::Pair(name.clone(), format!("{}개", group_thousands(*count))))
        .collect();
    let hidden = items.len().saturating_sub(MAX_VISIBLE_LOOT_ITEMS);
    if hidden > 0 {
        rows.push(Row::Note(format!("외 {hidden}종")));
    }
    rows
}

pub fn homework_title(character: &str) -> String {
    format!("{character} 숙제")
}

pub fn homework_progress(completed: usize, total: usize, remaining: usize) -> String {
    format!("{completed}/{total} · {remaining}개 남음")
}

/// 남은 숙제 목록 (`(이름, 현재, 최대)`에서 3개, 나머지는 "외 n개 미완료").
pub fn homework_rows(total: usize, remaining: usize, items: &[(String, f64, f64)]) -> Vec<Row> {
    if items.is_empty() {
        return vec![Row::Note(
            if total > 0 {
                "모든 숙제를 완료했습니다."
            } else {
                "표시할 숙제가 없습니다."
            }
            .into(),
        )];
    }
    let shown = items.len().min(MAX_VISIBLE_HOMEWORK_ITEMS);
    let mut rows: Vec<Row> = items[..shown]
        .iter()
        .map(|(name, current, max)| {
            let progress = if *max > 1. {
                format!("{}/{}", number_text(*current), number_text(*max))
            } else {
                "미완료".into()
            };
            Row::Pair(name.clone(), progress)
        })
        .collect();
    let hidden = remaining as i64 - shown as i64;
    if hidden > 0 {
        rows.push(Row::Note(format!("외 {hidden}개 미완료")));
    }
    rows
}

pub fn detected_count(current: f64, max: f64) -> String {
    format!("{}/{}", number_text(current), number_text(max))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opacity_stays_in_range() {
        let at = |v: serde_json::Value| opacity_percent(Some(&v));
        assert_eq!(opacity_percent(None), 100);
        assert_eq!(at(serde_json::json!(0.55)), 55);
        assert_eq!(at(serde_json::json!(0.01)), 20);
        assert_eq!(at(serde_json::json!(3)), 100);
        assert_eq!(at(serde_json::json!("0.5")), 100);
    }

    #[test]
    fn texts() {
        assert_eq!(format_seed(123_456_789_012.), "1234억 5678만");
        assert_eq!(format_seed(-9_999.), "-9,999");
        assert_eq!(format_seed(-0.4), "0");
        assert_eq!(date_label("2026-12-05"), "12.05");
        assert_eq!(
            loot_rows(&[]),
            vec![Row::Note("기록된 아이템이 없습니다.".into())]
        );
        assert_eq!(
            homework_rows(2, 1, &[("보스".into(), 1., 3.)]),
            vec![Row::Pair("보스".into(), "1/3".into())]
        );
    }
}
