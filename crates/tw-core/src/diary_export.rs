//! 모험 일지 기간 내보내기 (기존 `diaryExport.ts`·`renderer/diary/export.ts`, 읽기는 `tw_store::diary`).
//!
//! 기능 계약
//! - 시작·종료일(`YYYY-MM-DD`, 2000~9999년, 있는 날짜, 시작 ≤ 종료, 최대 366일)을 정하고 "기록 확인"으로
//!   건수·총수익을 본 뒤 "파일로 저장"한다. 기간이나 조회 범위가 바뀌면 다시 확인해야 저장할 수 있다.
//! - 파일은 브라우저로 읽는 HTML 한 장이다. 원문은 모두 이스케이프하고 외부 요청·스크립트를 막는다(CSP).
//! - 행: 날짜·시각·종류(수익/지출/확인 필요/득템/숙제)·내용·수량·금액(SEED·개·회). 총수익은 수익+지출.
//!   구버전 금화 주머니 '확인 필요'는 총수익과 따로 적는다. 채팅 원문과 개인 메모는 넣지 않는다.

use crate::diary_view::locale_number;
use crate::local_time::days_from_civil;

#[derive(Clone, Debug, PartialEq)]
pub struct ExportRow {
    pub date: String,
    pub time: String,
    /// 수익·지출·확인 필요·득템·숙제
    pub kind: String,
    pub content: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub struct ExportSnapshot {
    pub start: String,
    pub end: String,
    pub rows: Vec<ExportRow>,
    pub total_seed: i64,
    pub legacy_gold_review_seed: i64,
    /// 조회 범위 이름 (프로필 기능을 쓸 때)
    pub profile_label: Option<String>,
}

pub const RANGE_ERROR: &str = "시작일과 종료일을 확인해 주세요.";
pub const TOO_LONG: &str = "한 번에 최대 366일의 기록을 저장할 수 있습니다.";

fn day(text: &str) -> Option<i64> {
    let b = text.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let num = |s: &str| {
        s.bytes()
            .all(|c| c.is_ascii_digit())
            .then(|| s.parse::<i64>().ok())
            .flatten()
    };
    let (y, m, d) = (num(&text[..4])?, num(&text[5..7])?, num(&text[8..])?);
    if !(2000..=9999).contains(&y) || !(1..=12).contains(&m) {
        return None;
    }
    let (ny, nm) = if m == 12 { (y + 1, 1) } else { (y, m + 1) };
    let month_days = days_from_civil(ny, nm, 1) - days_from_civil(y, m, 1);
    (1..=month_days)
        .contains(&d)
        .then(|| days_from_civil(y, m, d))
}

/// 기간 확인 (기존 `validateDiaryRange`)
pub fn validate_range(start: &str, end: &str) -> Result<(), &'static str> {
    let (Some(a), Some(b)) = (day(start), day(end)) else {
        return Err(RANGE_ERROR);
    };
    if a > b {
        return Err(RANGE_ERROR);
    }
    if b - a > 365 {
        return Err(TOO_LONG);
    }
    Ok(())
}

/// 저장 파일 이름
pub fn file_name(start: &str, end: &str) -> String {
    format!("모험일지-{start}-{end}.html")
}

/// "기록 확인" 결과 안내
pub fn preview_text(s: &ExportSnapshot) -> String {
    let review = if s.legacy_gold_review_seed != 0 {
        format!(
            " · 확인 필요 금화 주머니 {} SEED (별도)",
            locale_number(s.legacy_gold_review_seed)
        )
    } else {
        String::new()
    };
    let label = s
        .profile_label
        .as_ref()
        .filter(|l| !l.is_empty())
        .map(|l| format!("{l} · "))
        .unwrap_or_default();
    format!(
        "{label}{}건 · 총수익 {} SEED{review}. 확인한 기록을 파일로 저장합니다.",
        locale_number(s.rows.len() as i64),
        locale_number(s.total_seed)
    )
}

/// 저장 뒤 안내
pub fn saved_text(s: &ExportSnapshot) -> String {
    // 기존은 이름이 있을 때만 `profileLabel`을 넣는다(빈 이름은 없음과 같다).
    match s.profile_label.as_ref().filter(|l| !l.is_empty()) {
        Some(l) => format!("{l} 기록을 저장했습니다. 파일을 열면 브라우저에서 읽을 수 있습니다."),
        None => "저장했습니다. 파일을 열면 브라우저에서 읽을 수 있습니다.".into(),
    }
}

fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c => out.push(c),
        }
    }
    out
}

fn unit(row: &ExportRow) -> &'static str {
    match row.kind.as_str() {
        // '확인 필요'는 구버전 금화 주머니(SEED)와 마정석 일합계(개)가 같이 쓴다.
        "확인 필요" if row.content.ends_with("마정석]") => "개",
        "수익" | "지출" | "확인 필요" => " SEED",
        "득템" => "개",
        _ => "회",
    }
}

/// 브라우저에서 읽는 파일 (기존 `renderDiaryExport`)
pub fn render_html(s: &ExportSnapshot) -> String {
    let profile = s
        .profile_label
        .as_ref()
        .filter(|l| !l.is_empty())
        .map(|l| format!("<p>조회 범위: {}</p>", escape(l)))
        .unwrap_or_default();
    let rows = s
        .rows
        .iter()
        .map(|r| {
            format!(
                "<tr><td>{}</td><td>{}</td><td>{}</td><td>{}</td><td>{}{}</td></tr>",
                escape(&r.date),
                escape(&r.time),
                escape(&r.kind),
                escape(&r.content),
                locale_number(r.amount),
                unit(r)
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    let review = if s.legacy_gold_review_seed != 0 {
        format!(
            "<p>확인 필요 금화 주머니 {} SEED. 같은 날짜의 복원 기록과 겹칠 수 있어 총수익과 별도로 표시합니다.</p>",
            locale_number(s.legacy_gold_review_seed)
        )
    } else {
        String::new()
    };
    let empty = if rows.is_empty() {
        "<p>이 기간에 저장된 기록이 없습니다.</p>"
    } else {
        ""
    };
    format!(
        "<!doctype html><html lang=\"ko\"><head><meta charset=\"utf-8\"><meta name=\"viewport\" content=\"width=device-width, initial-scale=1\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\"><title>모험 일지 · {start} ~ {end}</title><style>body{{font:14px/1.65 \"Malgun Gothic\",sans-serif;background:#0f121e;color:#cbd5e1;margin:0;padding:32px}}main{{max-width:1100px;margin:auto}}h1{{color:#fff;font-size:24px}}strong{{color:#14b8a6}}.table{{overflow:auto}}table{{width:100%;border-collapse:collapse;background:#1e2338}}th,td{{text-align:left;padding:12px;border-bottom:1px solid #334155}}td:nth-child(4){{min-width:220px;overflow-wrap:anywhere}}td:not(:nth-child(4)){{white-space:nowrap}}th{{color:#fff}}@media print{{body,table{{background:#fff;color:#111}}h1,th,strong{{color:#111}}body{{padding:0}}}}</style></head><body><main><h1>모험 일지</h1>{profile}<p>{start} ~ {end} · {count}건</p><p>총수익 <strong>{total} SEED</strong></p>{review}<p>현재 일지의 숙제·득템·수익 기록입니다. 채팅 원문과 개인 메모는 포함하지 않습니다.</p><div class=\"table\"><table><thead><tr><th>날짜</th><th>시각</th><th>종류</th><th>내용</th><th>수량·금액</th></tr></thead><tbody>{rows}</tbody></table></div>{empty}</main></body></html>",
        start = escape(&s.start),
        end = escape(&s.end),
        count = locale_number(s.rows.len() as i64),
        total = locale_number(s.total_seed),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(date: &str, time: &str, kind: &str, content: &str, amount: i64) -> ExportRow {
        ExportRow {
            date: date.into(),
            time: time.into(),
            kind: kind.into(),
            content: content.into(),
            amount,
        }
    }

    #[test]
    fn range_rules() {
        assert_eq!(validate_range("2026-12-01", "2026-12-12"), Ok(()));
        assert_eq!(validate_range("2026-12-12", "2026-12-12"), Ok(()));
        assert_eq!(validate_range("2026-12-13", "2026-12-12"), Err(RANGE_ERROR));
        assert_eq!(validate_range("2026-02-30", "2026-03-01"), Err(RANGE_ERROR));
        assert_eq!(validate_range("2024-02-29", "2024-03-01"), Ok(()));
        assert_eq!(validate_range("1999-12-31", "2000-01-01"), Err(RANGE_ERROR));
        assert_eq!(validate_range("2026-1-01", "2026-12-01"), Err(RANGE_ERROR));
        assert_eq!(validate_range("2025-12-12", "2026-12-12"), Ok(())); // 366일
        assert_eq!(validate_range("2025-12-11", "2026-12-12"), Err(TOO_LONG));
    }

    #[test]
    fn texts_and_html() {
        let s = ExportSnapshot {
            start: "2026-12-01".into(),
            end: "2026-12-12".into(),
            rows: vec![
                row("2026-12-01", "09:00:00", "수익", "판매", 1_000_000),
                row("2026-12-01", "09:30:00", "지출", "구매", -250_000),
                row("2026-12-01", "11:00:00", "확인 필요", "[일합계 마정석]", 7),
                row("2026-12-02", "10:00:00", "득템", "<b>검</b>", 2),
                row("2026-12-03", "08:00:00", "숙제", "주간 보스", 1),
            ],
            total_seed: 750_000,
            legacy_gold_review_seed: 5_000,
            profile_label: Some("본캐".into()),
        };
        assert_eq!(
            preview_text(&s),
            "본캐 · 5건 · 총수익 750,000 SEED · 확인 필요 금화 주머니 5,000 SEED (별도). 확인한 기록을 파일로 저장합니다."
        );
        assert!(saved_text(&s).starts_with("본캐 기록을 저장했습니다."));
        let html = render_html(&s);
        assert!(html.contains("&lt;b&gt;검&lt;/b&gt;"));
        assert!(!html.contains("<b>검"));
        assert!(html.contains("<td>2개</td>"));
        assert!(html.contains("<td>7개</td>"));
        assert!(html.contains("<td>-250,000 SEED</td>"));
        assert!(html.contains("<td>1회</td>"));
        assert!(html.contains("<p>조회 범위: 본캐</p>"));
        assert!(html.contains("default-src 'none'"));
        assert!(!html.contains("이 기간에 저장된 기록이 없습니다."));
        let empty = render_html(&ExportSnapshot {
            start: "2026-12-01".into(),
            end: "2026-12-01".into(),
            ..Default::default()
        });
        assert!(empty.contains("이 기간에 저장된 기록이 없습니다."));
        assert!(!empty.contains("확인 필요 금화"));
        assert!(!empty.contains("조회 범위"));
        assert_eq!(
            file_name("2026-12-01", "2026-12-12"),
            "모험일지-2026-12-01-2026-12-12.html"
        );
    }
}
