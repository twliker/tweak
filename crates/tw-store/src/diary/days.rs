//! 날짜별 일지와 프로필 일합계, 날짜·월 조회 (기존 diaryDb.ts의 `ensureDiaryExists`·`syncDiaryAggregate`·
//! `getDiaryByDate`·`getDiariesByMonth`·`readUnassignedDiaryDays`).
//!
//! - `diary_profile_days`가 프로필별 원본이고 `diaries`는 그 합계다. 구버전 전체 스냅샷 날짜는 프로필별 숙제
//!   통계가 모두 있을 때만 프로필 값으로 바꾼다.
//! - 구버전 일합계의 '확인 필요' 표시는 짝이 함께 보이는 전체 범위에서만 적용한다.
//! - 날짜 조회는 메모리에 대기 중인 엘소·금화를 디스크에 쓰지 않고 합쳐 보여 준다.
//!   월 조회는 대기 금액을 먼저 저장한다.

use std::collections::HashMap;

use rusqlite::{OptionalExtension, Row, params_from_iter};
use tw_core::loot::{is_always_tracked_loot, matches_registered_loot};

use super::pending::PendingEntry;
use super::{DiaryDb, ProfileFilter, Result};

/// 포인트 규칙
pub(crate) const POINTS_DAILY_HOMEWORK: i64 = 10;
pub(crate) const POINTS_WEEKLY_HOMEWORK: i64 = 0;
pub(crate) const POINTS_BOSS_KILL: i64 = 10;
pub(crate) const POINTS_CALC_RECORD: i64 = 10;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DiaryEntry {
    pub date: String,
    pub total_score: i64,
    pub monster_id: String,
    pub daily_done: i64,
    pub daily_total: i64,
    pub weekly_done: i64,
    pub weekly_total: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HomeworkLog {
    pub id: i64,
    pub date: String,
    pub content_id: String,
    pub content_name: String,
    pub category: String,
    pub kind: String,
    pub completed_at: i64,
    pub source: String,
    pub profile_id: Option<String>,
    pub record_uuid: Option<String>,
    pub record_device_id: Option<String>,
    pub record_session_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ActivityLog {
    /// 대기 중인 엘소·금화를 합쳐 만든 행은 음수다.
    pub id: i64,
    pub date: String,
    pub kind: String,
    pub content: String,
    pub time: String,
    pub amount: i64,
    pub source: String,
    pub profile_id: Option<String>,
    pub record_uuid: Option<String>,
    pub record_device_id: Option<String>,
    pub record_session_id: Option<String>,
    pub source_file_id: Option<i64>,
    pub source_offset: Option<i64>,
    /// 구버전 일합계 '확인 필요' (합계에서 뺀다)
    pub legacy_review: bool,
    pub legacy_gold_review: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct DiaryData {
    pub diary: DiaryEntry,
    pub homework_logs: Vec<HomeworkLog>,
    pub activity_logs: Vec<ActivityLog>,
}

/// 달력의 주간 숙제 분모를 채울 현재 체크리스트 기준.
#[derive(Clone, Debug)]
pub enum WeeklyTotals {
    /// 소유자가 하나뿐인 주에만 쓴다.
    Uniform(f64),
    PerProfile(HashMap<String, f64>),
}

fn entry_row(r: &Row) -> rusqlite::Result<DiaryEntry> {
    Ok(DiaryEntry {
        date: r.get("date")?,
        total_score: r.get::<_, Option<i64>>("total_score")?.unwrap_or(0),
        monster_id: r
            .get::<_, Option<String>>("monster_id")?
            .unwrap_or_default(),
        daily_done: r.get::<_, Option<i64>>("daily_done")?.unwrap_or(0),
        daily_total: r.get::<_, Option<i64>>("daily_total")?.unwrap_or(0),
        weekly_done: r.get::<_, Option<i64>>("weekly_done")?.unwrap_or(0),
        weekly_total: r.get::<_, Option<i64>>("weekly_total")?.unwrap_or(0),
    })
}

fn homework_row(r: &Row) -> rusqlite::Result<HomeworkLog> {
    Ok(HomeworkLog {
        id: r.get("id")?,
        date: r.get("date")?,
        content_id: r.get("content_id")?,
        content_name: r.get("content_name")?,
        category: r.get("category")?,
        kind: r.get("type")?,
        completed_at: r.get("completed_at")?,
        source: r.get("source")?,
        profile_id: r.get("profile_id")?,
        record_uuid: r.get("record_uuid")?,
        record_device_id: r.get("record_device_id")?,
        record_session_id: r.get("record_session_id")?,
    })
}

pub(crate) fn activity_row(r: &Row) -> rusqlite::Result<ActivityLog> {
    Ok(ActivityLog {
        id: r.get("id")?,
        date: r.get("date")?,
        kind: r.get("type")?,
        content: r.get("content")?,
        time: r.get("time")?,
        amount: r.get::<_, Option<i64>>("amount")?.unwrap_or(0),
        source: r.get("source")?,
        profile_id: r.get("profile_id")?,
        record_uuid: r.get("record_uuid")?,
        record_device_id: r.get("record_device_id")?,
        record_session_id: r.get("record_session_id")?,
        source_file_id: r.get("source_file_id")?,
        source_offset: r.get("source_offset")?,
        legacy_review: r.get::<_, i64>("legacy_review")? != 0,
        legacy_gold_review: r.get::<_, i64>("legacy_gold_review")? != 0,
    })
}

/// `YYYY-MM-DD`가 든 주의 월요일 (기존 `getCalendarWeekKey`).
fn week_key(date: &str) -> String {
    let mut it = date.split('-').map(|p| p.parse::<i64>().unwrap_or(0));
    let (y, m, d) = (
        it.next().unwrap_or(0),
        it.next().unwrap_or(1),
        it.next().unwrap_or(1),
    );
    let days = days_from_civil(y, m, d);
    // 1970-01-01은 목요일. 월요일=0
    let since_monday = (days + 3).rem_euclid(7);
    let (y, m, d) = civil_from_days(days - since_monday);
    format!("{y:04}-{m:02}-{d:02}")
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    // 달·날이 범위를 넘어도 JS Date처럼 넘겨 계산한다.
    let y = y + (m - 1).div_euclid(12);
    let m = (m - 1).rem_euclid(12) + 1;
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468 + (d - 1)
}

fn civil_from_days(z: i64) -> (i64, i64, i64) {
    let z = z + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// JS `localeCompare`(ICU 기본 정렬) 근사. 시각 문자열에서는 문장부호(`:`)가 숫자보다 앞선다.
pub(crate) fn locale_cmp(a: &str, b: &str) -> std::cmp::Ordering {
    let rank = |c: char| -> (u8, u32) {
        if c.is_whitespace() {
            (0, c as u32)
        } else if c.is_ascii_punctuation() {
            (1, c as u32)
        } else if c.is_ascii_digit() {
            (2, c as u32)
        } else {
            (3, c as u32)
        }
    };
    a.chars().map(rank).cmp(b.chars().map(rank))
}

/// JS `String(Number(part))` (월 문자열 정규화용).
fn js_number_text(part: Option<&str>) -> (String, bool) {
    let Some(t) = part.map(str::trim) else {
        return ("NaN".into(), false);
    };
    if t.is_empty() {
        return ("0".into(), true);
    }
    match t.parse::<f64>() {
        Ok(f) if f.is_finite() && !t.contains(['i', 'n', 'N', 'I']) => {
            if f.fract() == 0.0 {
                (format!("{}", f as i64), true)
            } else {
                (format!("{f}"), true)
            }
        }
        _ => ("NaN".into(), false),
    }
}

impl DiaryDb {
    pub(crate) fn current_profile(&self) -> Option<String> {
        self.record_context().profile_id
    }

    pub(crate) fn ensure_diary_exists(&self, date: &str, profile_id: Option<&str>) -> Result<()> {
        self.conn
            .prepare_cached("INSERT OR IGNORE INTO diaries (date) VALUES (?)")?
            .execute([date])?;
        self.conn
            .prepare_cached(
                "INSERT OR IGNORE INTO diary_profile_days(date,profile_id) VALUES(?,?)",
            )?
            .execute(rusqlite::params![date, profile_id])?;
        Ok(())
    }

    pub(crate) fn sync_diary_aggregate(&self, date: &str) -> Result<()> {
        let exists = |sql: &str| -> Result<bool> {
            Ok(self
                .conn
                .prepare_cached(sql)?
                .query_row([date], |_| Ok(()))
                .optional()?
                .is_some())
        };
        let use_legacy = exists("SELECT 1 FROM diary_legacy_homework_days WHERE date=?")?;
        let complete = use_legacy
            && !exists(
                "SELECT 1 FROM legacy_character_profiles l WHERE NOT EXISTS(
                 SELECT 1 FROM diary_homework_snapshots s WHERE s.date=? AND s.profile_id=l.profile_id)",
            )?;
        let scope = if !use_legacy {
            ""
        } else if complete {
            "AND profile_id IS NOT NULL"
        } else {
            "AND (profile_id IS NULL OR profile_id NOT IN (SELECT profile_id FROM legacy_character_profiles))"
        };
        self.conn
            .prepare_cached(&format!(
                "UPDATE diaries SET
                 total_score=(SELECT COALESCE(SUM(total_score),0) FROM diary_profile_days WHERE date=?1),
                 (daily_done,daily_total,weekly_done,weekly_total)=(SELECT COALESCE(SUM(daily_done),0),COALESCE(SUM(daily_total),0),
                   COALESCE(SUM(weekly_done),0),COALESCE(SUM(weekly_total),0) FROM diary_profile_days WHERE date=?1 {scope})
                 WHERE date=?1"
            ))?
            .execute([date])?;
        Ok(())
    }

    pub(crate) fn add_score(
        &self,
        date: &str,
        points: i64,
        profile_id: Option<&str>,
    ) -> Result<()> {
        self.ensure_diary_exists(date, profile_id)?;
        self.conn
            .prepare_cached(
                "UPDATE diary_profile_days SET total_score=total_score+? WHERE date=? AND profile_id IS ?",
            )?
            .execute(rusqlite::params![points, date, profile_id])?;
        self.sync_diary_aggregate(date)
    }

    pub(crate) fn subtract_score(
        &self,
        date: &str,
        points: i64,
        profile_id: Option<&str>,
    ) -> Result<()> {
        self.conn
            .prepare_cached(
                "UPDATE diary_profile_days SET total_score=MAX(0,total_score-?) WHERE date=? AND profile_id IS ?",
            )?
            .execute(rusqlite::params![points, date, profile_id])?;
        self.sync_diary_aggregate(date)
    }

    /// 체크리스트의 숙제 완료 통계를 현재 프로필의 그날 값으로 저장한다.
    pub fn update_homework_stats(
        &self,
        date: &str,
        daily_done: i64,
        daily_total: i64,
        weekly_done: i64,
        weekly_total: i64,
    ) -> Result<bool> {
        let profile = self.current_profile();
        self.savepoint(|| {
            self.ensure_diary_exists(date, profile.as_deref())?;
            self.conn
                .prepare_cached(
                    "UPDATE diary_profile_days SET daily_done=?, daily_total=?, weekly_done=?, weekly_total=?
                     WHERE date=? AND profile_id IS ?",
                )?
                .execute(rusqlite::params![
                    daily_done,
                    daily_total,
                    weekly_done,
                    weekly_total,
                    date,
                    profile
                ])?;
            if let Some(p) = &profile {
                self.conn
                    .prepare_cached("INSERT OR IGNORE INTO diary_homework_snapshots VALUES(?,?)")?
                    .execute([date, p])?;
            }
            self.sync_diary_aggregate(date)
        })?;
        Ok(true)
    }

    /// 몬스터 스티커 (전체 일지와 현재 프로필 일합계에 함께 저장).
    pub fn update_diary_monster(&self, date: &str, monster_id: &str) -> Result<bool> {
        let profile = self.current_profile();
        self.savepoint(|| {
            self.ensure_diary_exists(date, profile.as_deref())?;
            self.conn
                .prepare_cached("UPDATE diaries SET monster_id = ? WHERE date = ?")?
                .execute([monster_id, date])?;
            self.conn
                .prepare_cached(
                    "UPDATE diary_profile_days SET monster_id=? WHERE date=? AND profile_id IS ?",
                )?
                .execute(rusqlite::params![monster_id, date, profile])?;
            Ok(())
        })?;
        Ok(true)
    }

    /// 삭제·무시 처리해 미배정으로 옮긴 프로필인지 (기존 `isReclassifiedDiaryOwner`).
    pub(crate) fn is_reclassified_owner(&self, id: Option<&str>) -> Result<bool> {
        let Some(id) = id else { return Ok(false) };
        let live = self
            .conn
            .prepare_cached("SELECT 1 FROM play_profiles WHERE id=? AND deleted_at IS NULL")?
            .query_row([id], |_| Ok(()))
            .optional()?
            .is_some();
        if live {
            return Ok(false);
        }
        Ok(self
            .conn
            .prepare_cached("SELECT 1 FROM diary_profile_meta WHERE key=?")?
            .query_row([format!("unassigned-profile:{id}")], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// 프로필이 저장한 득템 등록 목록. 설정이 없거나 배열이 아니면 `None`.
    fn profile_loot_keywords(&self, profile_id: &str) -> Result<Option<Vec<String>>> {
        let raw: Option<String> = self
            .conn
            .prepare_cached(
                "SELECT value FROM profile_settings WHERE profile_id=? AND key='lootKeywords'",
            )?
            .query_row([profile_id], |r| r.get(0))
            .optional()?;
        Ok(raw
            .and_then(|v| serde_json::from_str::<serde_json::Value>(&v).ok())
            .and_then(|v| match v {
                serde_json::Value::Array(items) => Some(
                    items
                        .into_iter()
                        .filter_map(|i| i.as_str().map(String::from))
                        .collect(),
                ),
                _ => None,
            }))
    }

    /// 자동 득템은 그 행을 기록한 프로필의 등록 목록을 따른다 (기존 `filterVisibleLootLogs`).
    pub(crate) fn filter_visible_loot(
        &self,
        logs: Vec<ActivityLog>,
        loot_keywords: Option<&[String]>,
    ) -> Result<Vec<ActivityLog>> {
        self.filter_visible(logs, loot_keywords, |l| {
            (
                l.profile_id.as_deref(),
                l.kind.as_str(),
                l.source.as_str(),
                l.content.as_str(),
            )
        })
    }

    /// 아무 행 모양에나 쓰는 득템 표시 판정. `parts`는 (프로필, 종류, 출처, 내용).
    pub(crate) fn filter_visible<T>(
        &self,
        rows: Vec<T>,
        loot_keywords: Option<&[String]>,
        parts: impl Fn(&T) -> (Option<&str>, &str, &str, &str),
    ) -> Result<Vec<T>> {
        if loot_keywords.is_none() {
            return Ok(rows);
        }
        let mut cache: HashMap<String, Option<Vec<String>>> = HashMap::new();
        let mut out = Vec::with_capacity(rows.len());
        for row in rows {
            let (profile, kind, source, content) = parts(&row);
            let keep = match profile {
                Some(profile) if kind == "loot" && source != "manual" => {
                    if !cache.contains_key(profile) {
                        cache.insert(profile.to_string(), self.profile_loot_keywords(profile)?);
                    }
                    match &cache[profile] {
                        None => true,
                        Some(keys) => {
                            is_always_tracked_loot(content)
                                || matches_registered_loot(keys, content)
                        }
                    }
                }
                _ => true,
            };
            if keep {
                out.push(row);
            }
        }
        Ok(out)
    }

    fn unassigned_days(&self, start: &str, end: &str) -> Result<Vec<DiaryEntry>> {
        let (scope, _) = Self::profile_predicate(&ProfileFilter::Unassigned)?;
        let sql = format!(
            "WITH coverage AS (SELECT date,
               NOT EXISTS(SELECT 1 FROM legacy_character_profiles l WHERE NOT EXISTS(
                 SELECT 1 FROM diary_homework_snapshots s WHERE s.date=d.date AND s.profile_id=l.profile_id)) AS complete,
               EXISTS(SELECT 1 FROM diary_homework_snapshots s WHERE s.date=d.date
                 AND profile_id IN (SELECT profile_id FROM legacy_character_profiles){scope}) AS includes_archived
               FROM diary_legacy_homework_days d WHERE date BETWEEN ?1 AND ?2),
             visible AS (
               SELECT d.*,CASE
                 WHEN c.date IS NULL THEN 1
                 WHEN profile_id IS NULL THEN NOT (c.complete AND c.includes_archived)
                 WHEN profile_id IN (SELECT profile_id FROM legacy_character_profiles) THEN c.complete
                 ELSE 1 END AS include_homework FROM diary_profile_days d
               LEFT JOIN coverage c ON c.date=d.date WHERE d.date BETWEEN ?1 AND ?2{scope}
             ) SELECT date,SUM(total_score) AS total_score,MAX(monster_id) AS monster_id,
               SUM(daily_done*include_homework) AS daily_done,SUM(daily_total*include_homework) AS daily_total,
               SUM(weekly_done*include_homework) AS weekly_done,SUM(weekly_total*include_homework) AS weekly_total
               FROM visible GROUP BY date ORDER BY date"
        );
        let mut stmt = self.conn.prepare_cached(&sql)?;
        let rows = stmt.query_map([start, end], entry_row)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// 날짜 하루의 일지 (기존 `getDiaryByDate`).
    pub fn diary_by_date(
        &self,
        date: &str,
        loot_keywords: Option<&[String]>,
        filter: &ProfileFilter,
    ) -> Result<DiaryData> {
        let (scope, args) = Self::profile_predicate(filter)?;
        let mut with_date = vec![date.to_string()];
        with_date.extend(args.iter().cloned());
        let diary = match filter {
            ProfileFilter::All => self
                .conn
                .prepare_cached("SELECT * FROM diaries WHERE date=?")?
                .query_row([date], entry_row)
                .optional()?,
            ProfileFilter::Unassigned => self.unassigned_days(date, date)?.into_iter().next(),
            ProfileFilter::Profile(_) => self
                .conn
                .prepare_cached(&format!(
                    "SELECT date,total_score,monster_id,daily_done,daily_total,weekly_done,weekly_total
                     FROM diary_profile_days WHERE date=?{scope}"
                ))?
                .query_row(params_from_iter(&with_date), entry_row)
                .optional()?,
        };
        let homework: Vec<HomeworkLog> = {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT * FROM homework_logs WHERE date=?{scope} ORDER BY completed_at ASC"
            ))?;
            stmt.query_map(params_from_iter(&with_date), homework_row)?
                .collect::<rusqlite::Result<_>>()?
        };
        let mut activity: Vec<ActivityLog> = {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT * FROM diary_visible_activity_logs WHERE date=?{scope} ORDER BY time ASC"
            ))?;
            stmt.query_map(params_from_iter(&with_date), activity_row)?
                .collect::<rusqlite::Result<_>>()?
        };
        if !matches!(filter, ProfileFilter::All) {
            for log in &mut activity {
                log.legacy_review = false;
                log.legacy_gold_review = false;
            }
        }

        let (elso, gold) = {
            let p = self.pending.borrow();
            (p.elso.clone(), p.gold.clone())
        };
        for (entries, kind, content) in [
            (&elso, "elso", super::ELSO_DAILY_CONTENT),
            (&gold, "calc", super::GOLD_POUCH_DAILY_CONTENT),
        ] {
            for pending in entries {
                self.merge_pending(&mut activity, pending, date, filter, kind, content)?;
            }
        }
        activity.sort_by(|a, b| locale_cmp(&a.time, &b.time).then(a.id.cmp(&b.id)));

        let unassigned = matches!(filter, ProfileFilter::Unassigned);
        let mut activity = self.filter_visible_loot(activity, loot_keywords)?;
        let mut homework = homework;
        if unassigned {
            activity.iter_mut().for_each(|r| r.profile_id = None);
            homework.iter_mut().for_each(|r| r.profile_id = None);
        }
        Ok(DiaryData {
            diary: diary.unwrap_or_else(|| DiaryEntry {
                date: date.to_string(),
                ..DiaryEntry::default()
            }),
            homework_logs: homework,
            activity_logs: activity,
        })
    }

    fn merge_pending(
        &self,
        activity: &mut Vec<ActivityLog>,
        pending: &PendingEntry,
        date: &str,
        filter: &ProfileFilter,
        kind: &str,
        content: &str,
    ) -> Result<()> {
        if pending.date != date || pending.total_amount <= 0 {
            return Ok(());
        }
        let owner = pending.context.profile_id.as_deref();
        let reclassified =
            !matches!(filter, ProfileFilter::All) && self.is_reclassified_owner(owner)?;
        match filter {
            ProfileFilter::Unassigned if owner.is_some() && !reclassified => return Ok(()),
            ProfileFilter::Profile(id) if owner != Some(id.as_str()) || reclassified => {
                return Ok(());
            }
            _ => {}
        }
        if let Some(existing) = activity
            .iter_mut()
            .find(|l| l.kind == kind && l.content == content && l.profile_id.as_deref() == owner)
        {
            existing.amount += pending.total_amount;
            if pending.latest_time > existing.time {
                existing.time = pending.latest_time.clone();
            }
            if existing.record_device_id != pending.context.device_id {
                existing.record_device_id = None;
            }
            if existing.record_session_id != pending.context.session_id {
                existing.record_session_id = None;
            }
        } else {
            let id = -1 - activity.len() as i64;
            activity.push(ActivityLog {
                id,
                date: date.to_string(),
                kind: kind.to_string(),
                content: content.to_string(),
                time: pending.latest_time.clone(),
                amount: pending.total_amount,
                source: "automatic".into(),
                profile_id: pending.context.profile_id.clone(),
                record_uuid: None,
                record_device_id: pending.context.device_id.clone(),
                record_session_id: pending.context.session_id.clone(),
                source_file_id: None,
                source_offset: None,
                legacy_review: false,
                legacy_gold_review: false,
            });
        }
        Ok(())
    }

    /// 달력용 월 요약 (앞뒤 7일 포함). 주간 숙제 완료는 그 주의 고유 완료 행으로 보완한다 (기존 `getDiariesByMonth`).
    pub fn diaries_by_month(
        &self,
        year_month: &str,
        current_weekly_totals: &WeeklyTotals,
        filter: &ProfileFilter,
        now_ms: i64,
    ) -> Result<Vec<DiaryEntry>> {
        self.flush_pending_elso(now_ms)?;
        self.flush_pending_gold_pouch(now_ms)?;
        let mut parts = year_month.split('-');
        let (y, _) = js_number_text(parts.next());
        let (m, m_ok) = js_number_text(parts.next());
        let m = if m_ok && m.len() < 2 {
            format!("0{m}")
        } else {
            m
        };
        let anchor = format!("{y}-{m}-01");
        let (scope, args) = Self::profile_predicate(filter)?;
        let mut range_args = vec![anchor.clone(), anchor.clone()];
        range_args.extend(args.iter().cloned());

        let diaries: Vec<DiaryEntry> = if matches!(filter, ProfileFilter::Unassigned) {
            let (start, end): (Option<String>, Option<String>) = self.conn.query_row(
                "SELECT date(?, '-7 days') AS start,date(?, '+1 month', '+7 days') AS end",
                [&anchor, &anchor],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )?;
            match (start, end) {
                (Some(s), Some(e)) => self.unassigned_days(&s, &e)?,
                _ => Vec::new(),
            }
        } else {
            let table = if matches!(filter, ProfileFilter::All) {
                "diaries"
            } else {
                "diary_profile_days"
            };
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT date,total_score,monster_id,daily_done,daily_total,weekly_done,weekly_total
                 FROM {table} WHERE date BETWEEN date(?, '-7 days') AND date(?, '+1 month', '+7 days') {scope} ORDER BY date"
            ))?;
            stmt.query_map(params_from_iter(&range_args), entry_row)?
                .collect::<rusqlite::Result<_>>()?
        };

        #[derive(Default)]
        struct Stats {
            done: i64,
            total: i64,
            items: std::collections::HashSet<String>,
        }
        let mut by_week: HashMap<String, HashMap<Option<String>, Stats>> = HashMap::new();
        {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT date,profile_id,weekly_done,weekly_total FROM diary_profile_days
                 WHERE date>=date(?, '-7 days') AND date<=date(?, '+1 month', '+7 days')
                 AND (weekly_done>0 OR weekly_total>0) {scope} ORDER BY date ASC"
            ))?;
            let rows = stmt.query_map(params_from_iter(&range_args), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, Option<String>>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                ))
            })?;
            for row in rows {
                let (date, owner, done, total) = row?;
                let stats = by_week
                    .entry(week_key(&date))
                    .or_default()
                    .entry(owner)
                    .or_default();
                stats.done = done;
                if total > 0 {
                    stats.total = total;
                }
            }
        }
        {
            let mut stmt = self.conn.prepare_cached(&format!(
                "SELECT date, content_id, profile_id FROM homework_logs WHERE type = 'weekly'
                 AND date >= date(?, '-7 days') AND date <= date(?, '+1 month', '+7 days') {scope}"
            ))?;
            let rows = stmt.query_map(params_from_iter(&range_args), |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, Option<String>>(2)?,
                ))
            })?;
            for row in rows {
                let (date, content_id, owner) = row?;
                by_week
                    .entry(week_key(&date))
                    .or_default()
                    .entry(owner)
                    .or_default()
                    .items
                    .insert(content_id);
            }
        }

        if !matches!(filter, ProfileFilter::Profile(_)) {
            let archived_legacy = matches!(filter, ProfileFilter::Unassigned)
                && self
                    .conn
                    .prepare_cached(&format!(
                        "SELECT 1 FROM legacy_character_profiles WHERE profile_id IS NOT NULL{scope}"
                    ))?
                    .query_row(params_from_iter(&args), |_| Ok(()))
                    .optional()?
                    .is_some();
            let legacy_ids: Vec<String> = {
                let mut stmt = self
                    .conn
                    .prepare_cached("SELECT DISTINCT profile_id FROM legacy_character_profiles")?;
                stmt.query_map([], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            };
            // 주마다 그 주의 마지막 구버전 날짜 (넣은 순서 유지)
            let mut legacy_weeks: Vec<(String, String)> = Vec::new();
            {
                let mut stmt = self.conn.prepare_cached(
                    "SELECT d.date FROM diary_legacy_homework_days d JOIN diary_profile_days p ON p.date=d.date
                     WHERE p.profile_id IS NULL AND p.weekly_total>0 AND d.date BETWEEN date(?, '-7 days') AND date(?, '+1 month', '+7 days')
                     ORDER BY d.date",
                )?;
                let rows = stmt.query_map([&anchor, &anchor], |r| r.get::<_, String>(0))?;
                for date in rows {
                    let date = date?;
                    let week = week_key(&date);
                    match legacy_weeks.iter_mut().find(|(w, _)| *w == week) {
                        Some(slot) => slot.1 = date,
                        None => legacy_weeks.push((week, date)),
                    }
                }
            }
            let mut snapshots_by_week: HashMap<String, std::collections::HashSet<String>> =
                HashMap::new();
            {
                let mut stmt = self.conn.prepare_cached(
                    "SELECT date,profile_id FROM diary_homework_snapshots
                     WHERE date BETWEEN date(?, '-7 days') AND date(?, '+1 month', '+7 days')",
                )?;
                let rows = stmt.query_map([&anchor, &anchor], |r| {
                    Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
                })?;
                for row in rows {
                    let (date, profile) = row?;
                    let week = week_key(&date);
                    let Some((_, legacy_date)) = legacy_weeks.iter().find(|(w, _)| *w == week)
                    else {
                        continue;
                    };
                    if date < *legacy_date {
                        continue;
                    }
                    snapshots_by_week.entry(week).or_default().insert(profile);
                }
            }
            for (week, _) in &legacy_weeks {
                let covered = legacy_ids
                    .iter()
                    .all(|id| snapshots_by_week.get(week).is_some_and(|s| s.contains(id)));
                if let Some(owners) = by_week.get_mut(week) {
                    if covered {
                        if matches!(filter, ProfileFilter::All) || archived_legacy {
                            owners.remove(&None);
                        }
                    } else {
                        for id in &legacy_ids {
                            owners.remove(&Some(id.clone()));
                        }
                    }
                }
            }
        }

        Ok(diaries
            .into_iter()
            .map(|mut entry| {
                let (mut weekly_done, mut weekly_total) = (0i64, 0i64);
                if let Some(owners) = by_week.get(&week_key(&entry.date)) {
                    for (owner, stats) in owners {
                        let done = stats.done.max(stats.items.len() as i64);
                        let fallback = match current_weekly_totals {
                            WeeklyTotals::Uniform(n) => {
                                if owners.len() == 1 {
                                    *n
                                } else {
                                    0.0
                                }
                            }
                            WeeklyTotals::PerProfile(map) => owner
                                .as_ref()
                                .and_then(|o| map.get(o).copied())
                                .unwrap_or(0.0),
                        };
                        weekly_done += done;
                        let total = if stats.total != 0 {
                            stats.total
                        } else if done != 0 && fallback.is_finite() {
                            fallback.trunc() as i64
                        } else {
                            0
                        };
                        weekly_total += done.max(total);
                    }
                }
                entry.weekly_done = weekly_done;
                entry.weekly_total = weekly_total;
                entry
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn week_key_is_monday() {
        assert_eq!(week_key("2026-11-29"), "2026-11-23"); // 일요일
        assert_eq!(week_key("2026-11-23"), "2026-11-23"); // 월요일
        assert_eq!(week_key("2026-03-01"), "2026-02-23");
        assert_eq!(week_key("2024-01-01"), "2024-01-01");
    }

    #[test]
    fn colon_sorts_before_digits() {
        assert_eq!(locale_cmp("1:00:00", "10:00:00"), std::cmp::Ordering::Less);
        assert_eq!(locale_cmp("09:00:00", "10:00:00"), std::cmp::Ordering::Less);
    }
}
