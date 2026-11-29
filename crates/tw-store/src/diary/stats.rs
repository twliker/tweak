//! 월간 요약·통계·득템 이력·수익 그래프·기간 내보내기 (기존 diaryDb.ts의 `getMonthlySummary`·
//! `getMonthlyStatistics`·`getLootHistory`·`getMonthlyRevenueData`·`getDiaryExportSnapshot`).
//!
//! - 모든 수익 조회는 `diary_visible_activity_logs`(구형 입장료 가림)를 쓴다. 구버전 일합계 '확인 필요'는 전체
//!   범위에서만 합계에서 빼고 따로 보여 준다.
//! - 경험의 정수는 월간 정수 합계·달력에는 남고, 일반 득템 목록과 득템 이력에서는 빠진다.
//! - 월간 요약·통계는 대기 금액을 먼저 저장하고, 수익 그래프·내보내기는 금화 대기 금액을 먼저 저장한다.
//! - 내보내기는 숙제·표시 대상 득템·확정 SEED만 읽는다. 10만 행을 넘으면 기간을 나누라고 안내한다.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use rusqlite::{Row, params_from_iter};
use tw_core::local_time::{days_from_civil, last_day_of_month, to_local, weekday_from_monday};
use tw_core::loot::{counts_toward_loot_total, is_always_tracked_loot};

use super::days::locale_cmp;
use super::{DiaryDb, DiaryError, ProfileFilter, Result};

static LOOT_COUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\[?([0-9,]+)\]?개").unwrap());

#[derive(Clone, Debug, PartialEq)]
pub struct DatedAmount {
    pub date: String,
    pub content: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonthlySummary {
    pub total_loots: i64,
    pub total_seed: i64,
    /// 0이면 없음
    pub legacy_gold_review_seed: i64,
    /// 통계 탭 누적 득템 (일반 득템만)
    pub loot_list: Vec<DatedAmount>,
    /// 활동 달력 배지 (경험의 정수 포함)
    pub calendar_loot_list: Vec<DatedAmount>,
    pub seed_list: Vec<DatedAmount>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MonthlyStatistics {
    pub attendance_days: i64,
    pub total_days: i64,
    pub total_bosses: i64,
    pub total_loots: i64,
    pub total_essences: i64,
    pub total_seed: i64,
    pub legacy_gold_review_seed: i64,
    pub total_elso: i64,
    pub top_bosses: Vec<(String, i64)>,
    /// 월~일
    pub weekly_activity: [i64; 7],
    /// 최대 6주
    pub weekly_seed_list: [i64; 6],
    pub heatmap: Vec<(String, i64)>,
    pub grade: &'static str,
    /// 06-12, 12-18, 18-24, 00-06
    pub hourly_activity: [i64; 4],
}

#[derive(Clone, Debug, PartialEq)]
pub struct LootHistoryRow {
    pub profile_id: Option<String>,
    pub date: String,
    pub time: String,
    pub content: String,
    pub amount: i64,
    pub source: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportRow {
    pub date: String,
    pub time: String,
    /// 수익·지출·득템·숙제·확인 필요
    pub kind: &'static str,
    pub content: String,
    pub amount: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportSnapshot {
    pub start: String,
    pub end: String,
    pub rows: Vec<ExportRow>,
    pub total_seed: i64,
    pub legacy_gold_review_seed: i64,
}

/// 조회용 활동 행 (필요한 열만).
struct StatRow {
    date: String,
    time: String,
    kind: String,
    content: String,
    amount: i64,
    source: String,
    profile_id: Option<String>,
    legacy_review: bool,
    legacy_gold_review: bool,
}

fn stat_row(r: &Row) -> rusqlite::Result<StatRow> {
    Ok(StatRow {
        date: r.get("date")?,
        // 월간 요약은 기존 쿼리처럼 시각 열을 읽지 않는다(같은 쿼리 계획 → 같은 동률 순서).
        time: match r.as_ref().column_index("time") {
            Ok(i) => r.get::<_, Option<String>>(i)?.unwrap_or_default(),
            Err(_) => String::new(),
        },
        kind: r.get("type")?,
        content: r.get("content")?,
        amount: r.get::<_, Option<i64>>("amount")?.unwrap_or(0),
        source: r.get("source")?,
        profile_id: r.get("profile_id")?,
        legacy_review: r.get::<_, i64>("legacy_review")? != 0,
        legacy_gold_review: r.get::<_, i64>("legacy_gold_review")? != 0,
    })
}

/// JS `parseInt(text, 10)`
fn js_parse_int(text: &str) -> Option<i64> {
    let t = text.trim_start();
    let (sign, rest) = match t.as_bytes().first() {
        Some(b'-') => (-1, &t[1..]),
        Some(b'+') => (1, &t[1..]),
        _ => (1, t),
    };
    let digits: String = rest.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse::<i64>().ok().map(|n| sign * n)
}

/// `YYYY-MM`을 (연, 월)로. 잘못되면 `None`.
fn parse_year_month(year_month: &str) -> Option<(i64, i64)> {
    let mut parts = year_month.split('-');
    let y = parts.next()?.trim().parse().ok()?;
    let m = parts.next()?.trim().parse().ok()?;
    Some((y, m))
}

/// 기존 `getMonthDateRange`.
fn month_range(year_month: &str) -> Result<(String, String, i64, i64)> {
    let (y, m) = parse_year_month(year_month).ok_or(DiaryError::InvalidMonth)?;
    let last = last_day_of_month(y, m);
    Ok((
        format!("{y}-{m:02}-01"),
        format!("{y}-{m:02}-{last:02}"),
        y,
        m,
    ))
}

/// JS 객체 키 순서: 배열 인덱스 모양 키가 숫자 순으로 먼저, 나머지는 넣은 순서.
fn js_object_order(entries: Vec<(String, i64)>) -> Vec<(String, i64)> {
    let is_index = |k: &str| {
        !k.is_empty()
            && k.bytes().all(|b| b.is_ascii_digit())
            && (k == "0" || !k.starts_with('0'))
            && k.parse::<u64>().is_ok_and(|n| n < 4_294_967_295)
    };
    let (mut index, rest): (Vec<_>, Vec<_>) = entries.into_iter().partition(|(k, _)| is_index(k));
    index.sort_by_key(|(k, _)| k.parse::<u64>().unwrap());
    index.into_iter().chain(rest).collect()
}

impl DiaryDb {
    fn stat_rows(
        &self,
        sql_tail: &str,
        start: &str,
        end: &str,
        filter: &ProfileFilter,
    ) -> Result<Vec<StatRow>> {
        let (scope, args) = Self::profile_predicate(filter)?;
        let mut all = vec![start.to_string(), end.to_string()];
        all.extend(args);
        let sql = sql_tail.replace("{scope}", &scope);
        let mut rows: Vec<StatRow> = {
            let mut stmt = self.conn.prepare_cached(&sql)?;
            stmt.query_map(params_from_iter(&all), stat_row)?
                .collect::<rusqlite::Result<_>>()?
        };
        if !matches!(filter, ProfileFilter::All) {
            for r in &mut rows {
                r.legacy_review = false;
                r.legacy_gold_review = false;
            }
        }
        Ok(rows)
    }

    fn visible_stat_rows(
        &self,
        rows: Vec<StatRow>,
        keys: Option<&[String]>,
    ) -> Result<Vec<StatRow>> {
        self.filter_visible(rows, keys, |r| {
            (
                r.profile_id.as_deref(),
                r.kind.as_str(),
                r.source.as_str(),
                r.content.as_str(),
            )
        })
    }

    /// 월간 요약 (득템 수, 누적 SEED, 목록).
    pub fn monthly_summary(
        &self,
        year_month: &str,
        loot_keywords: Option<&[String]>,
        filter: &ProfileFilter,
        now_ms: i64,
    ) -> Result<MonthlySummary> {
        self.flush_pending_elso(now_ms)?;
        self.flush_pending_gold_pouch(now_ms)?;
        let (start, end, _, _) = month_range(year_month)?;
        let rows = self.stat_rows(
            "SELECT date,type,content,amount,source,profile_id,legacy_review,legacy_gold_review FROM diary_visible_activity_logs
             WHERE date>=? AND date<=? AND type IN ('loot','calc'){scope} ORDER BY date DESC,time DESC",
            &start,
            &end,
            filter,
        )?;
        let mut out = MonthlySummary {
            total_loots: 0,
            total_seed: 0,
            legacy_gold_review_seed: 0,
            loot_list: Vec::new(),
            calendar_loot_list: Vec::new(),
            seed_list: Vec::new(),
        };
        for log in self.visible_stat_rows(rows, loot_keywords)? {
            if log.kind == "loot" {
                if log.legacy_review {
                    continue;
                }
                let amount = if log.amount != 0 { log.amount } else { 1 };
                let item = DatedAmount {
                    date: log.date.clone(),
                    content: log.content.clone(),
                    amount,
                };
                if !is_always_tracked_loot(&log.content) {
                    out.loot_list.push(item.clone());
                }
                out.calendar_loot_list.push(item);
                if counts_toward_loot_total(&log.content) {
                    out.total_loots += amount;
                }
            } else if log.kind == "calc" {
                if log.legacy_gold_review {
                    out.legacy_gold_review_seed += log.amount;
                } else {
                    out.total_seed += log.amount;
                    out.seed_list.push(DatedAmount {
                        date: log.date,
                        content: log.content,
                        amount: log.amount,
                    });
                }
            }
        }
        Ok(out)
    }

    /// 월간 통계 (인포그래픽).
    pub fn monthly_statistics(
        &self,
        year_month: &str,
        loot_keywords: Option<&[String]>,
        filter: &ProfileFilter,
        now_ms: i64,
    ) -> Result<MonthlyStatistics> {
        self.flush_pending_elso(now_ms)?;
        self.flush_pending_gold_pouch(now_ms)?;
        let (start, end, y, m) = month_range(year_month)?;
        let rows = self.stat_rows(
            "SELECT date,time,type,content,amount,source,profile_id,legacy_review,legacy_gold_review FROM diary_visible_activity_logs
             WHERE date>=? AND date<=?{scope}",
            &start,
            &end,
            filter,
        )?;
        let logs = self.visible_stat_rows(rows, loot_keywords)?;
        let first_day = weekday_from_monday(days_from_civil(y, m, 1));
        let mut s = MonthlyStatistics {
            attendance_days: 0,
            total_days: last_day_of_month(y, m),
            total_bosses: 0,
            total_loots: 0,
            total_essences: 0,
            total_seed: 0,
            legacy_gold_review_seed: 0,
            total_elso: 0,
            top_bosses: Vec::new(),
            weekly_activity: [0; 7],
            weekly_seed_list: [0; 6],
            heatmap: Vec::new(),
            grade: "D",
            hourly_activity: [0; 4],
        };
        let mut days: Vec<&str> = Vec::new();
        let mut bosses: Vec<(String, i64)> = Vec::new();
        for log in &logs {
            if !days.contains(&log.date.as_str()) {
                days.push(&log.date);
            }
            // JS `new Date('YYYY-MM-DD')`는 UTC 자정이고 요일은 지역 시각으로 본다.
            let weekday = parse_date_days(&log.date)
                .map(|d| to_local(self.local.as_ref(), d * 86_400_000).weekday_from_monday);
            if let Some(w) = weekday {
                s.weekly_activity[w as usize] += 1;
            }
            if !log.time.is_empty()
                && let Some(hour) = js_parse_int(log.time.split(':').next().unwrap_or(""))
            {
                let slot = match hour {
                    6..=11 => 0,
                    12..=17 => 1,
                    18..=23 => 2,
                    _ => 3,
                };
                s.hourly_activity[slot] += 1;
            }
            match s.heatmap.iter_mut().find(|(d, _)| *d == log.date) {
                Some(e) => e.1 += 1,
                None => s.heatmap.push((log.date.clone(), 1)),
            }
            match log.kind.as_str() {
                "boss" => {
                    s.total_bosses += 1;
                    let name = log
                        .content
                        .replacen("[보스 처치] ", "", 1)
                        .trim()
                        .to_string();
                    match bosses.iter_mut().find(|(n, _)| *n == name) {
                        Some(e) => e.1 += 1,
                        None => bosses.push((name, 1)),
                    }
                }
                "loot" => {
                    if log.legacy_review {
                        continue;
                    }
                    let amount = if log.amount != 0 { log.amount } else { 1 };
                    if log.content.contains("경험의 정수") {
                        s.total_essences += amount;
                    } else if counts_toward_loot_total(&log.content) {
                        s.total_loots += amount;
                    }
                }
                "calc" => {
                    if log.legacy_gold_review {
                        s.legacy_gold_review_seed += log.amount;
                        continue;
                    }
                    s.total_seed += log.amount;
                    if let Some(day) = js_parse_int(log.date.split('-').nth(2).unwrap_or("")) {
                        let week = (day + first_day - 1).div_euclid(7);
                        if (0..6).contains(&week) {
                            s.weekly_seed_list[week as usize] += log.amount;
                        }
                    }
                }
                "elso" if !log.legacy_review => s.total_elso += log.amount,
                _ => {}
            }
        }
        s.attendance_days = days.len() as i64;
        let mut top = js_object_order(bosses);
        top.sort_by_key(|e| std::cmp::Reverse(e.1));
        top.truncate(3);
        s.top_bosses = top;
        s.heatmap = js_object_order(std::mem::take(&mut s.heatmap));
        s.grade = match s.attendance_days {
            25.. => "S",
            20.. => "A",
            12.. => "B",
            5.. => "C",
            _ => "D",
        };
        Ok(s)
    }

    /// 주간·월간 득템 목록 (경험의 정수 제외).
    pub fn loot_history(
        &self,
        start: &str,
        end: &str,
        loot_keywords: Option<&[String]>,
        filter: &ProfileFilter,
    ) -> Result<Vec<LootHistoryRow>> {
        let (scope, args) = Self::profile_predicate(filter)?;
        let mut all: Vec<rusqlite::types::Value> = vec![
            start.to_string().into(),
            end.to_string().into(),
            (!matches!(filter, ProfileFilter::All) as i64).into(),
        ];
        all.extend(args.into_iter().map(Into::into));
        let rows: Vec<LootHistoryRow> = {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT date,time,content,amount,source,profile_id FROM diary_visible_activity_logs
                 WHERE date >= ? AND date <= ? AND type = 'loot' AND (legacy_review=0 OR ?) {scope}
                 ORDER BY date DESC, time DESC"
            ))?;
            stmt.query_map(params_from_iter(&all), |r| {
                Ok(LootHistoryRow {
                    date: r.get(0)?,
                    time: r.get(1)?,
                    content: r.get(2)?,
                    amount: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
                    source: r.get(4)?,
                    profile_id: r.get(5)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        let general: Vec<LootHistoryRow> = rows
            .into_iter()
            .filter(|r| !is_always_tracked_loot(&r.content))
            .collect();
        self.filter_visible(general, loot_keywords, |r| {
            (
                r.profile_id.as_deref(),
                "loot",
                r.source.as_str(),
                r.content.as_str(),
            )
        })
    }

    /// 그 달의 날짜별 수익 합계 (없는 날은 0).
    pub fn monthly_revenue(
        &self,
        year_month: &str,
        filter: &ProfileFilter,
        now_ms: i64,
    ) -> Result<Vec<(String, i64)>> {
        self.flush_pending_gold_pouch(now_ms)?;
        let (start, end, y, m) = month_range(year_month)?;
        let (scope, args) = Self::profile_predicate(filter)?;
        let mut all: Vec<rusqlite::types::Value> = vec![
            start.into(),
            end.into(),
            (!matches!(filter, ProfileFilter::All) as i64).into(),
        ];
        all.extend(args.into_iter().map(Into::into));
        let daily: HashMap<String, i64> = {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT date, SUM(amount) as daily_sum FROM diary_visible_activity_logs
                 WHERE date >= ? AND date <= ? AND type = 'calc' AND (legacy_review=0 OR ?) {scope}
                 GROUP BY date ORDER BY date ASC"
            ))?;
            stmt.query_map(params_from_iter(&all), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                ))
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        Ok((1..=last_day_of_month(y, m))
            .map(|d| {
                let date = format!("{y}-{m:02}-{d:02}");
                let amount = daily.get(&date).copied().unwrap_or(0);
                (date, amount)
            })
            .collect())
    }

    /// 기간 내보내기 (미리보기와 파일 저장이 같은 스냅샷을 쓴다).
    pub fn diary_export_snapshot(
        &self,
        start: &str,
        end: &str,
        loot_keywords: &[String],
        filter: &ProfileFilter,
        now_ms: i64,
    ) -> Result<ExportSnapshot> {
        self.flush_pending_gold_pouch(now_ms)?;
        self.savepoint(|| {
            let activities = self.stat_rows(
                "SELECT date,time,type,content,amount,source,profile_id,legacy_review,legacy_gold_review FROM diary_visible_activity_logs
                 WHERE date >= ? AND date <= ? AND type IN ('homework', 'loot', 'calc'){scope} ORDER BY date, time, id LIMIT 100001",
                start,
                end,
                filter,
            )?;
            let (scope, args) = Self::profile_predicate(filter)?;
            let mut all = vec![start.to_string(), end.to_string()];
            all.extend(args);
            let homework: Vec<(String, String, i64)> = {
                let mut stmt = self.conn.prepare_cached(&format!(
                    "SELECT date, content_name, completed_at FROM homework_logs WHERE date >= ? AND date <= ?{scope}
                     ORDER BY date, completed_at, id LIMIT 100001"
                ))?;
                stmt.query_map(params_from_iter(&all), |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
                    .collect::<rusqlite::Result<_>>()?
            };
            if activities.len() + homework.len() > 100_000 {
                return Err(DiaryError::ExportTooLarge);
            }
            let visible = self.visible_stat_rows(activities, Some(loot_keywords))?;
            let legacy_gold_review_seed = visible
                .iter()
                .filter(|r| r.legacy_gold_review)
                .map(|r| r.amount)
                .sum();
            let mut rows: Vec<ExportRow> = visible
                .into_iter()
                .map(|r| {
                    let kind = if r.legacy_review {
                        "확인 필요"
                    } else if r.kind == "calc" {
                        if r.amount < 0 { "지출" } else { "수익" }
                    } else if r.kind == "loot" {
                        "득템"
                    } else {
                        "숙제"
                    };
                    let amount = match r.kind.as_str() {
                        "loot" if r.amount > 0 => r.amount,
                        "loot" => LOOT_COUNT
                            .captures(&r.content)
                            .and_then(|c| c[1].replace(',', "").parse::<i64>().ok())
                            .filter(|n| *n != 0)
                            .unwrap_or(1),
                        "calc" => r.amount,
                        _ => 1,
                    };
                    ExportRow {
                        date: r.date,
                        time: r.time,
                        kind,
                        content: r.content,
                        amount,
                    }
                })
                .collect();
            rows.extend(homework.into_iter().map(|(date, name, completed_at)| ExportRow {
                date,
                time: to_local(self.local.as_ref(), completed_at).time_text(),
                kind: "숙제",
                content: name,
                amount: 1,
            }));
            rows.sort_by(|a, b| locale_cmp(&a.date, &b.date).then_with(|| locale_cmp(&a.time, &b.time)));
            let total_seed = rows
                .iter()
                .filter(|r| r.kind == "수익" || r.kind == "지출")
                .map(|r| r.amount)
                .sum();
            Ok(ExportSnapshot {
                start: start.to_string(),
                end: end.to_string(),
                rows,
                total_seed,
                legacy_gold_review_seed,
            })
        })
    }
}

/// `YYYY-MM-DD` → 1970-01-01부터의 일 수 (JS ISO 날짜 해석).
fn parse_date_days(date: &str) -> Option<i64> {
    let b = date.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return None;
    }
    let y: i64 = date[0..4].parse().ok()?;
    let m: i64 = date[5..7].parse().ok()?;
    let d: i64 = date[8..10].parse().ok()?;
    if !(1..=12).contains(&m) || d < 1 || d > last_day_of_month(y, m) {
        return None;
    }
    Some(days_from_civil(y, m, d))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn js_helpers() {
        assert_eq!(js_parse_int(" 09"), Some(9));
        assert_eq!(js_parse_int("x"), None);
        assert_eq!(
            js_object_order(vec![("b".into(), 1), ("10".into(), 2), ("2".into(), 3)]),
            vec![("2".into(), 3), ("10".into(), 2), ("b".into(), 1)]
        );
        assert_eq!(month_range("2026-2").unwrap().1, "2026-02-28");
    }
}
