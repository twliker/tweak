//! 기능 계약 — 외치기 히스토리 화면 (기존 `shout-history.html`)
//!
//! - 최근 24시간 외치기를 새것부터 보인다. 검색어는 저장소가 내용·발신자에서 찾는다(앞뒤 공백 무시).
//! - 무료·유료·공지 칸으로 종류를 거른다. 종류가 기록되지 않은 옛 외치기는 늘 보인다.
//! - 시각은 PC 지역 시각 `HH:MM:SS`(24시간)다.
//! - 결과가 없으면 검색어가 있을 때 "검색 결과가 없습니다." / "다른 키워드로 검색해보세요.",
//!   없을 때 "기록된 외치기가 없습니다." / "최근 24시간 동안 발생한 로그가 없습니다."를 보인다.
//! - 검색어와 같은 글자(대소문자 무시)를 발신자·내용에서 모두 강조한다(빈 검색어면 강조 없음).
//! - 회귀: 이 파일의 테스트.

use crate::local_time::{LocalOffset, to_local};

/// 보이는 기간 (시간)
pub const HOURS: i64 = 24;
/// 검색어를 쓰고 다시 읽기까지 (ms)
pub const SEARCH_DELAY_MS: u64 = 300;
/// 저절로 다시 읽는 간격 (ms)
pub const REFRESH_MS: u64 = 60_000;
/// 복사 알림을 보이는 시간 (ms)
pub const TOAST_MS: u64 = 2_000;
pub const COPIED: &str = "닉네임이 클립보드에 복사되었습니다!";
pub const NOTICE: &str = "게임 내 채팅창이 닫혀있으면 외치기가 수집되지 않습니다.";

/// 종류 거르기 칸 (저장 키, 보이는 글)
pub const KINDS: [(&str, &str); 3] = [("free", "무료"), ("paid", "유료"), ("notice", "공지")];

/// 외치기 한 줄 (초 단위 Unix 시각)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shout {
    pub timestamp: i64,
    pub sender: String,
    pub message: String,
    pub kind: Option<String>,
}

/// 켜진 종류만 남긴다 (종류 없는 기록은 남긴다).
pub fn filter_kinds(rows: Vec<Shout>, enabled: &[&str]) -> Vec<Shout> {
    rows.into_iter()
        .filter(|r| match r.kind.as_deref() {
            None | Some("") => true,
            Some(k) => enabled.contains(&k),
        })
        .collect()
}

/// 카드의 시각 글
pub fn time_text(offset: &dyn LocalOffset, timestamp: i64) -> String {
    to_local(offset, timestamp * 1000).time_text()
}

/// 결과가 없을 때 (제목, 설명)
pub fn empty_text(query: &str) -> (&'static str, &'static str) {
    if query.is_empty() {
        (
            "기록된 외치기가 없습니다.",
            "최근 24시간 동안 발생한 로그가 없습니다.",
        )
    } else {
        ("검색 결과가 없습니다.", "다른 키워드로 검색해보세요.")
    }
}

/// 검색어와 같은 곳 (바이트 범위). 소문자로 바꿔 길이가 달라지는 글은 강조하지 않는다.
pub fn highlights(text: &str, query: &str) -> Vec<std::ops::Range<usize>> {
    if query.trim().is_empty() {
        return Vec::new();
    }
    let (t, q) = (text.to_lowercase(), query.to_lowercase());
    if t.len() != text.len() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut start = 0;
    while let Some(i) = t[start..].find(&q) {
        let at = start + i;
        out.push(at..at + q.len());
        start = at + q.len();
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_time::FixedOffset;

    fn shout(kind: Option<&str>) -> Shout {
        Shout {
            timestamp: 0,
            sender: "a".into(),
            message: "m".into(),
            kind: kind.map(str::to_string),
        }
    }

    #[test]
    fn filters_kinds_but_keeps_unknown() {
        let rows = vec![
            shout(Some("free")),
            shout(Some("paid")),
            shout(Some("notice")),
            shout(None),
            shout(Some("")),
        ];
        let kept = filter_kinds(rows.clone(), &["paid"]);
        assert_eq!(kept.len(), 3);
        assert_eq!(kept[0].kind.as_deref(), Some("paid"));
        assert_eq!(filter_kinds(rows.clone(), &[]).len(), 2);
        assert_eq!(filter_kinds(rows, &["free", "paid", "notice"]).len(), 5);
    }

    #[test]
    fn local_time_and_empty_text() {
        // 2026-12-09 00:00:05 UTC → KST 09:00:05
        let ts = 1_796_774_405;
        assert_eq!(time_text(&FixedOffset::KST, ts), "09:00:05");
        assert_eq!(time_text(&FixedOffset(0), ts), "00:00:05");
        assert_eq!(empty_text("").0, "기록된 외치기가 없습니다.");
        assert_eq!(empty_text("x").1, "다른 키워드로 검색해보세요.");
    }

    #[test]
    fn highlights_every_match_ignoring_case() {
        assert_eq!(highlights("Abc abc ABC", "abc"), vec![0..3, 4..7, 8..11]);
        assert_eq!(highlights("엘소 팝니다 엘소", "엘소"), vec![0..6, 17..23]);
        assert!(highlights("abc", "  ").is_empty());
        assert!(highlights("abc", "z").is_empty());
        // 겹치지 않게 찾는다 (기존 indexOf 이어 찾기와 같다)
        assert_eq!(highlights("aaaa", "aa"), vec![0..2, 2..4]);
    }
}
