//! 기능 계약 — 알람 이력 창 (기존 `alarm-history.html`)
//!
//! - 최근 200건까지 최신순으로 보인다. 종류 고르기: 전체·필드 보스·커스텀·지정 단어·몬스터 웨이브·버프 타이머·기타.
//!   "기타"는 알려진 다섯 종류가 아닌 기록이다.
//! - 건수는 `N건`, 200건을 꽉 채우면 `최근 200건`.
//! - 카드: 종류 아이콘·이름, 기록 시각(`2026. 12. 9. 오후 2:05:09`), 문구, 절전 중 놓친 기록이면 `절전 중 놓침 · 예정 시각`.
//! - 비었을 때: 기록이 하나도 없으면 "기록된 알림이 없습니다.", 고른 종류만 없으면 "이 종류의 알림 기록이 없습니다."와 "전체 알림 보기".
//! - "전체 삭제"는 확인 뒤 모두 지운다. 기록이 없으면 누를 수 없다.
//! - 회귀: 이 파일의 테스트.

use crate::local_time::LocalDateTime;

pub const LIMIT: i64 = 200;
pub const MISSED_STATUS: &str = "missed-sleep";

/// 고를 수 있는 종류 (값, 목록 이름)
pub const FILTERS: [(&str, &str); 7] = [
    ("all", "전체 알림"),
    ("boss", "필드 보스"),
    ("custom", "커스텀 알림"),
    ("word", "지정 단어"),
    ("wave", "몬스터 웨이브"),
    ("buff", "버프 타이머"),
    ("etc", "기타"),
];

/// 카드의 종류 (값, 이름, 아이콘)
const KINDS: [(&str, &str, &str); 6] = [
    ("boss", "필드 보스", "alarm-clock"),
    ("custom", "커스텀", "bell-ring"),
    ("word", "지정 단어", "message-square"),
    ("wave", "웨이브", "waves-horizontal"),
    ("buff", "버프 타이머", "timer-reset"),
    ("etc", "기타", "bell"),
];

/// 카드에 보일 (종류 값, 이름, 아이콘). 모르는 종류는 기타.
pub fn kind_of(kind: &str) -> (&'static str, &'static str, &'static str) {
    KINDS
        .iter()
        .copied()
        .find(|(k, _, _)| *k == kind)
        .unwrap_or(KINDS[5])
}

/// 목록 이름
pub fn filter_label(value: &str) -> &'static str {
    FILTERS
        .iter()
        .find(|(v, _)| *v == value)
        .map(|(_, l)| *l)
        .unwrap_or(FILTERS[0].1)
}

/// DB 조회에 넘길 종류 (전체면 `None`)
pub fn query_kind(value: &str) -> Option<&str> {
    (value != "all").then_some(value)
}

pub fn count_text(n: usize) -> String {
    if n as i64 == LIMIT {
        format!("최근 {n}건")
    } else {
        format!("{n}건")
    }
}

/// 빈 목록 문구와 "전체 알림 보기"를 보일지
pub fn empty_state(has_any: bool, filter: &str) -> (&'static str, bool) {
    if has_any {
        ("이 종류의 알림 기록이 없습니다.", filter != "all")
    } else {
        ("기록된 알림이 없습니다.", false)
    }
}

/// `toLocaleString('ko-KR')` 모양: `2026. 12. 9. 오후 2:05:09`
pub fn ko_datetime(t: &LocalDateTime) -> String {
    let ampm = if t.hour < 12 { "오전" } else { "오후" };
    let hour = match t.hour % 12 {
        0 => 12,
        h => h,
    };
    format!(
        "{}. {}. {}. {ampm} {hour}:{:02}:{:02}",
        t.year, t.month, t.day, t.minute, t.second
    )
}

/// 절전 중 놓친 기록의 덧붙임 줄
pub fn missed_line(scheduled: &LocalDateTime) -> String {
    format!("절전 중 놓침 · 예정 {}", ko_datetime(scheduled))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::local_time::{FixedOffset, to_local};

    #[test]
    fn kinds_filters_and_counts() {
        assert_eq!(kind_of("boss"), ("boss", "필드 보스", "alarm-clock"));
        assert_eq!(kind_of("이상한").1, "기타");
        assert_eq!(kind_of("").0, "etc");
        assert_eq!(filter_label("wave"), "몬스터 웨이브");
        assert_eq!(query_kind("all"), None);
        assert_eq!(query_kind("etc"), Some("etc"));
        assert_eq!(count_text(3), "3건");
        assert_eq!(count_text(200), "최근 200건");
        assert_eq!(
            empty_state(false, "boss"),
            ("기록된 알림이 없습니다.", false)
        );
        assert_eq!(
            empty_state(true, "boss"),
            ("이 종류의 알림 기록이 없습니다.", true)
        );
        assert!(!empty_state(true, "all").1);
    }

    #[test]
    fn korean_datetime() {
        let day = 1_796_774_400_000 / 86_400_000 * 86_400_000;
        let at = |h: i64, m: i64, s: i64| {
            to_local(&FixedOffset(0), day + ((h * 60 + m) * 60 + s) * 1000)
        };
        assert_eq!(ko_datetime(&at(14, 5, 9)), "2026. 12. 9. 오후 2:05:09");
        assert_eq!(ko_datetime(&at(0, 0, 0)), "2026. 12. 9. 오전 12:00:00");
        assert_eq!(ko_datetime(&at(12, 30, 0)), "2026. 12. 9. 오후 12:30:00");
        assert_eq!(
            missed_line(&at(9, 0, 0)),
            "절전 중 놓침 · 예정 2026. 12. 9. 오전 9:00:00"
        );
    }
}
