//! TWeak이 꺼져 있던 날의 채팅 로그 (과거 로그 복원 안내).
//!
//! 기능 계약
//! - 오늘 전 [`WINDOW_DAYS`]일 안에 채팅 로그 파일이 있는데 처리 구간(`log_ranges`)이 하나도 없는 날을 놓친 날로 본다.
//!   실시간 읽기·시작 때 복구·과거 로그 복원이 모두 구간을 남기므로, 구간이 없으면 TWeak이 그날 로그를 한 번도 읽지 않았다.
//! - TWeak이 처음 읽은 날보다 앞선 날은 세지 않는다(새로 설치했을 때 오래된 로그로 알리지 않게).
//!   읽은 구간이 하나도 없으면 알리지 않는다.
//! - [`MIN_FILE_BYTES`]보다 작은 파일(머리글만 있는 파일)은 세지 않는다.
//! - 같은 날로 두 번 알리지 않는다. 알린 가장 늦은 날을 `app_meta`에 남기고, 그보다 늦은 놓친 날이 생겼을 때만 다시 알린다.

use std::collections::BTreeSet;
use std::path::Path;

use rusqlite::{Connection, OptionalExtension};

use super::{ProfileStore, Result};
use crate::history_sync::model::{date_days, days_date, target_files};

/// 오늘 전 며칠까지 보는지 (지난주 숙제 주기까지 덮는다)
pub const WINDOW_DAYS: i64 = 14;
/// 이보다 작은 파일은 내용이 없는 것으로 본다
pub const MIN_FILE_BYTES: u64 = 1024;
const REMINDED_KEY: &str = "missed-log-reminder:last-date";

/// 로그 파일이 있는 날 중 읽은 구간이 없는 날 (날짜 오름차순).
pub fn missed_dates(
    file_dates: &[String],
    covered: &BTreeSet<String>,
    first_seen: Option<&str>,
) -> Vec<String> {
    let Some(first) = first_seen else {
        return Vec::new();
    };
    let mut out: Vec<String> = file_dates
        .iter()
        .filter(|d| d.as_str() >= first && !covered.contains(*d))
        .cloned()
        .collect();
    out.sort();
    out.dedup();
    out
}

/// 이번에 알릴지: 놓친 날 중 가장 늦은 날이 지난번에 알린 날보다 늦을 때만.
pub fn should_remind(missed: &[String], last_reminded: Option<&str>) -> bool {
    match (missed.last(), last_reminded) {
        (None, _) => false,
        (Some(_), None) => true,
        (Some(latest), Some(last)) => latest.as_str() > last,
    }
}

/// 처음 읽은 날과 `from` 이후 읽은 구간이 있는 날.
fn coverage(conn: &Connection, from: &str) -> rusqlite::Result<(Option<String>, BTreeSet<String>)> {
    let first: Option<String> = conn
        .prepare_cached("SELECT MIN(log_date) FROM log_ranges")?
        .query_row([], |r| r.get(0))
        .optional()?
        .flatten();
    let covered = conn
        .prepare_cached("SELECT DISTINCT log_date FROM log_ranges WHERE log_date>=?")?
        .query_map([from], |r| r.get::<_, String>(0))?
        .collect::<rusqlite::Result<BTreeSet<_>>>()?;
    Ok((first, covered))
}

/// `dir`에서 오늘 전 [`WINDOW_DAYS`]일 안의 내용 있는 로그 파일 날짜.
fn recent_file_dates(dir: &Path, today: &str) -> Option<(String, Vec<String>)> {
    let today_days = date_days(today)?;
    let from = days_date(today_days - WINDOW_DAYS);
    let until = days_date(today_days - 1);
    let files = target_files(dir, Some(&from), &until).ok()?;
    let dates = files
        .into_iter()
        .filter(|f| std::fs::metadata(&f.path).is_ok_and(|m| m.len() >= MIN_FILE_BYTES))
        .map(|f| f.date)
        .collect();
    Some((from, dates))
}

/// `conn`과 폴더로 놓친 날을 구한다.
pub fn missed_log_dates_in(
    conn: &Connection,
    dir: &Path,
    today: &str,
) -> rusqlite::Result<Vec<String>> {
    let Some((from, dates)) = recent_file_dates(dir, today) else {
        return Ok(Vec::new());
    };
    if dates.is_empty() {
        return Ok(Vec::new());
    }
    let (first, covered) = coverage(conn, &from)?;
    Ok(missed_dates(&dates, &covered, first.as_deref()))
}

impl ProfileStore<'_> {
    /// 오늘 전 [`WINDOW_DAYS`]일 안에서 TWeak이 읽지 않은 로그가 있는 날.
    pub fn missed_log_dates(&self, dir: &Path, today: &str) -> Result<Vec<String>> {
        Ok(missed_log_dates_in(self.conn(), dir, today)?)
    }

    /// 알릴 놓친 날. 알릴 게 있으면 알린 날을 남기고 돌려준다(같은 날로 다시 알리지 않는다).
    pub fn take_missed_log_reminder(&self, dir: &Path, today: &str) -> Result<Option<Vec<String>>> {
        let missed = self.missed_log_dates(dir, today)?;
        let last = self.app_meta(REMINDED_KEY)?;
        if !should_remind(&missed, last.as_deref()) {
            return Ok(None);
        }
        if let Some(latest) = missed.last() {
            self.set_app_meta(REMINDED_KEY, latest)?;
        }
        Ok(Some(missed))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &[&str]) -> Vec<String> {
        v.iter().map(|x| x.to_string()).collect()
    }

    #[test]
    fn days_without_ranges_are_missed() {
        let covered: BTreeSet<String> = s(&["2026-12-15", "2026-12-18"]).into_iter().collect();
        let files = s(&[
            "2026-12-14",
            "2026-12-15",
            "2026-12-16",
            "2026-12-17",
            "2026-12-18",
        ]);
        assert_eq!(
            missed_dates(&files, &covered, Some("2026-12-15")),
            s(&["2026-12-16", "2026-12-17"])
        );
        // 아무것도 읽은 적이 없으면 알리지 않는다.
        assert!(missed_dates(&files, &BTreeSet::new(), None).is_empty());
    }

    #[test]
    fn reminds_only_for_newer_missed_days() {
        let missed = s(&["2026-12-16", "2026-12-17"]);
        assert!(should_remind(&missed, None));
        assert!(should_remind(&missed, Some("2026-12-16")));
        assert!(!should_remind(&missed, Some("2026-12-17")));
        assert!(!should_remind(&[], None));
    }

    #[test]
    fn reads_folder_and_ranges() {
        let dir = std::env::temp_dir().join(format!(
            "tw-missed-logs-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let big = vec![b'a'; MIN_FILE_BYTES as usize];
        for date in [
            "2026_12_10",
            "2026_12_17",
            "2026_12_18",
            "2026_12_19",
            "2026_12_20",
        ] {
            std::fs::write(dir.join(format!("TWChatLog_{date}.html")), &big).unwrap();
        }
        // 머리글만 있는 작은 파일은 세지 않는다.
        std::fs::write(dir.join("TWChatLog_2026_12_16.html"), b"head").unwrap();
        let conn = Connection::open_in_memory().unwrap();
        conn.execute_batch(
            "CREATE TABLE log_ranges(file_id INTEGER, start_offset INTEGER, end_offset INTEGER, log_date TEXT);
             INSERT INTO log_ranges VALUES(1,0,10,'2026-12-15'),(2,0,10,'2026-12-17');",
        )
        .unwrap();
        // 12-10: 처음 읽은 날(12-15)보다 앞, 12-20: 오늘, 12-16: 작은 파일, 12-17: 읽음.
        assert_eq!(
            missed_log_dates_in(&conn, &dir, "2026-12-20").unwrap(),
            s(&["2026-12-18", "2026-12-19"])
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
