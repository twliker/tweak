//! 숙제 완료 장부와 과거 로그 숙제 반영 (기존 diaryDb.ts의 `recordHomeworkCompletion`·`cancelHomeworkCompletion`·
//! 숙제 주기 장부(`homework_cycle_progress`)·`recordLateHomeworkProgress`·`upsertSyncedHomeworkLogs`).
//!
//! - 체크리스트 완료는 일지 행 UUID를 고정 ID로 쓴다(`diary_homework_completions`). 예전 행은 저장된 완료 시각과
//!   프로필 또는 이전한 캐릭터 ID가 정확히 하나로 맞을 때만 잇는다. 취소는 ID와 재생 제외 구간을 남긴다.
//! - 주기 장부 출처: `checklist`(기준값), `event:<원본 ID>`(주기가 지난 뒤 배정, 한 번만), `restore:<로그 날짜>`
//!   (그 날짜 복원 집계, 다시 복원하면 그 행만 교체). 집계는 `tw_core::homework_ledger::fold_ledger`.
//! - 지난 주기 완료는 그 주기에 완료가 이미 있거나, 그 날짜에 다른 주기의 완료 행이 있으면 남기지 않는다.
//! - 과거 로그 숙제는 대상 날짜의 `chat-log-sync` 행만 바꾼다. `checklist` 행은 덮어쓰지 않는다. 구버전 행이 같은
//!   완료면 새 행 대신 그 행을 프로필로 옮긴다(일일 점수도 함께 옮겨 전체 합계는 그대로).

use std::collections::{BTreeSet, HashMap};

use rusqlite::{OptionalExtension, params, params_from_iter};
use tw_core::homework_ledger::{CycleContribution, CycleLedger, fold_ledger};
use tw_core::local_time::to_local;

use super::days::{POINTS_DAILY_HOMEWORK, POINTS_WEEKLY_HOMEWORK};
use super::{DiaryDb, DiaryError, HomeworkKind, Result};

/// 체크리스트 완료 하나의 정체.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompletionIdentity {
    pub item_id: String,
    pub completed_at: i64,
    pub cycle_start: i64,
}

/// 재생 제외 구간 [start, end]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ExclusionRange {
    pub start: i64,
    pub end: i64,
}

/// 과거 로그 복원이 집계한 그 날짜 로그의 주기별 진행.
#[derive(Clone, Debug)]
pub struct RestoredCycleRow {
    pub item_id: String,
    pub cycle_start: i64,
    pub log_date: String,
    pub count: i64,
    pub is_increment: bool,
    pub occurred_at: i64,
}

/// 주기가 지난 뒤 들어온 숙제 기록.
#[derive(Clone, Debug)]
pub struct LateHomeworkProgress {
    pub item_id: String,
    pub source_key: String,
    pub count: i64,
    pub is_increment: bool,
    pub occurred_at: i64,
    pub cycle_start: i64,
    pub cycle_end: i64,
    pub max_count: i64,
    pub name: String,
    pub category: String,
    pub kind: HomeworkKind,
}

/// 과거 로그에서 확정된 숙제 완료.
#[derive(Clone, Debug)]
pub struct SyncedHomeworkLog {
    pub date: String,
    pub content_id: String,
    pub content_name: String,
    pub category: String,
    /// `daily`·`weekly`가 아니면 버린다.
    pub kind: String,
    pub completed_at: f64,
}

fn valid_date(d: &str) -> bool {
    d.len() == 10
        && d.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'-'
            } else {
                b.is_ascii_digit()
            }
        })
}

fn restored_source(log_date: &str) -> String {
    format!("restore:{log_date}")
}

fn is_dated_restore(source: &str) -> bool {
    source.strip_prefix("restore:").is_some_and(valid_date)
}

impl DiaryDb {
    fn owner(&self) -> Option<String> {
        self.current_profile()
    }

    /// 체크리스트 완료를 일지에 남긴다. 같은 완료가 이미 이어져 있으면 그 행을 체크리스트 출처로 둔다.
    pub fn record_homework_completion(
        &self,
        date: &str,
        identity: &CompletionIdentity,
        name: &str,
        category: &str,
        kind: HomeworkKind,
    ) -> Result<bool> {
        let Some(owner) = self.owner() else {
            return Ok(false);
        };
        let content_id = format!("{}_{owner}", identity.item_id);
        self.savepoint(|| {
            if let Some(linked) = self.find_homework_completion(&owner, identity)? {
                self.conn
                    .prepare_cached(
                        "UPDATE homework_logs SET source='checklist' WHERE record_uuid=? AND profile_id=? AND source='chat-log-sync'",
                    )?
                    .execute([&linked, &owner])?;
                return Ok(true);
            }
            if !self.add_homework_log(date, &content_id, name, category, kind, identity.completed_at)? {
                return Ok(false);
            }
            let uuid: Option<String> = self
                .conn
                .prepare_cached("SELECT record_uuid FROM homework_logs WHERE date=? AND content_id=? AND profile_id=?")?
                .query_row([date, &content_id, &owner], |r| r.get(0))
                .optional()?;
            let Some(uuid) = uuid else {
                return Err(DiaryError::Sql(rusqlite::Error::QueryReturnedNoRows));
            };
            // 같은 날 안에 리셋되면 표시 행이 다음 주기로 넘어간다.
            self.conn
                .prepare_cached(
                    "INSERT INTO diary_homework_completions VALUES(?,?,?,?,?,NULL)
                     ON CONFLICT(record_uuid) DO UPDATE SET completed_at=excluded.completed_at,cycle_start=excluded.cycle_start",
                )?
                .execute(params![uuid, owner, identity.item_id, identity.completed_at, identity.cycle_start])?;
            Ok(true)
        })
    }

    fn find_homework_completion(
        &self,
        owner: &str,
        identity: &CompletionIdentity,
    ) -> Result<Option<String>> {
        let existing: Option<String> = self
            .conn
            .prepare_cached(
                "SELECT c.record_uuid FROM diary_homework_completions c
                 JOIN homework_logs h ON h.record_uuid=c.record_uuid
                 WHERE c.profile_id=? AND c.item_id=? AND c.completed_at=? AND c.cancelled_at IS NULL",
            )?
            .query_row(params![owner, identity.item_id, identity.completed_at], |r| r.get(0))
            .optional()?;
        if existing.is_some() {
            return Ok(existing);
        }
        let candidates: Vec<String> = {
            let mut stmt = self.conn.prepare_cached(
                "SELECT h.record_uuid FROM homework_logs h
                 WHERE h.completed_at=? AND NOT EXISTS(SELECT 1 FROM diary_homework_completions c WHERE c.record_uuid=h.record_uuid)
                   AND ((h.profile_id=? AND h.content_id=?)
                     OR (h.profile_id IS NULL AND h.source='checklist' AND EXISTS(
                       SELECT 1 FROM legacy_character_profiles l WHERE l.profile_id=? AND h.content_id=? || '_' || l.character_id)))
                 LIMIT 2",
            )?;
            stmt.query_map(
                params![
                    identity.completed_at,
                    owner,
                    format!("{}_{owner}", identity.item_id),
                    owner,
                    identity.item_id
                ],
                |r| r.get(0),
            )?
            .collect::<rusqlite::Result<_>>()?
        };
        if candidates.len() != 1 {
            return Ok(None);
        }
        let id = candidates.into_iter().next().unwrap();
        self.conn
            .prepare_cached("INSERT INTO diary_homework_completions VALUES(?,?,?,?,?,NULL)")?
            .execute(params![
                id,
                owner,
                identity.item_id,
                identity.completed_at,
                identity.cycle_start
            ])?;
        Ok(Some(id))
    }

    /// 체크 해제. 표시 행은 지우고 ID·취소 시각은 남긴다. 이어진 행이 없으면 취소 표식만 남긴다.
    pub fn cancel_homework_completion(
        &self,
        identity: &CompletionIdentity,
        cancelled_at: i64,
    ) -> Result<bool> {
        let Some(owner) = self.owner() else {
            return Ok(false);
        };
        self.savepoint(|| {
            let Some(id) = self.find_homework_completion(&owner, identity)? else {
                self.conn
                    .prepare_cached(
                        "INSERT INTO diary_homework_completions SELECT ?,?,?,?,?,? WHERE NOT EXISTS(
                         SELECT 1 FROM diary_homework_completions WHERE profile_id=? AND item_id=? AND completed_at=? AND cancelled_at IS NOT NULL)",
                    )?
                    .execute(params![
                        uuid::Uuid::new_v4().to_string(),
                        owner,
                        identity.item_id,
                        identity.completed_at,
                        identity.cycle_start,
                        cancelled_at,
                        owner,
                        identity.item_id,
                        identity.completed_at
                    ])?;
                return Ok(true);
            };
            let (date, kind, profile): (String, String, Option<String>) = self
                .conn
                .prepare_cached("SELECT date,type,profile_id FROM homework_logs WHERE record_uuid=?")?
                .query_row([&id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?;
            self.conn
                .prepare_cached("UPDATE diary_homework_completions SET cancelled_at=? WHERE record_uuid=?")?
                .execute(params![cancelled_at, id])?;
            self.conn
                .prepare_cached("DELETE FROM homework_logs WHERE record_uuid=?")?
                .execute([&id])?;
            if kind == "daily" {
                self.subtract_score(&date, POINTS_DAILY_HOMEWORK, profile.as_deref())?;
            }
            Ok(true)
        })
    }

    /// 숙제별 재생 제외 구간 (겹치면 합친다).
    pub fn homework_replay_exclusions(
        &self,
        profile_id: &str,
    ) -> Result<Vec<(String, Vec<ExclusionRange>)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT item_id,cycle_start,cancelled_at FROM diary_homework_completions
             WHERE profile_id=? AND cancelled_at IS NOT NULL ORDER BY item_id,cycle_start,cancelled_at",
        )?;
        let rows = stmt.query_map([profile_id], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, i64>(2)?,
            ))
        })?;
        let mut out: Vec<(String, Vec<ExclusionRange>)> = Vec::new();
        for row in rows {
            let (item, start, end) = row?;
            if out.last().is_none_or(|(i, _)| *i != item) {
                out.push((item, Vec::new()));
            }
            let ranges = &mut out.last_mut().unwrap().1;
            match ranges.last_mut() {
                Some(last) if last.end >= start => last.end = last.end.max(end),
                _ => ranges.push(ExclusionRange { start, end }),
            }
        }
        Ok(out)
    }

    pub fn is_homework_replay_excluded(
        &self,
        profile_id: &str,
        item_id: &str,
        timestamp: i64,
    ) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT 1 FROM diary_homework_completions WHERE profile_id=? AND item_id=?
                 AND cycle_start<=? AND cancelled_at>=? LIMIT 1",
            )?
            .query_row(params![profile_id, item_id, timestamp, timestamp], |_| {
                Ok(())
            })
            .optional()?
            .is_some())
    }

    /// 그 주기에 체크리스트가 반영한 횟수를 기준값으로 남긴다.
    pub fn snapshot_homework_cycle_base(
        &self,
        item_id: &str,
        cycle_start: i64,
        count: f64,
        now_ms: i64,
    ) -> Result<bool> {
        let Some(owner) = self.owner() else {
            return Ok(false);
        };
        let count = if count.is_finite() {
            count.trunc().max(0.0) as i64
        } else {
            0
        };
        self.conn
            .prepare_cached(
                "INSERT INTO homework_cycle_progress VALUES(?,?,?,'checklist',?,0,?)
                 ON CONFLICT(profile_id,item_id,cycle_start,source_key) DO UPDATE SET count=excluded.count,occurred_at=excluded.occurred_at",
            )?
            .execute(params![owner, item_id, cycle_start, count, now_ms])?;
        Ok(true)
    }

    /// 현재 프로필의 장부 전체. 키는 (숙제, 주기 시작).
    pub fn homework_cycle_ledger(&self) -> Result<HashMap<(String, i64), CycleLedger>> {
        let mut ledger: HashMap<(String, i64), CycleLedger> = HashMap::new();
        let Some(owner) = self.owner() else {
            return Ok(ledger);
        };
        let mut stmt = self.conn.prepare_cached(
            "SELECT item_id,cycle_start,source_key,count,is_increment,occurred_at FROM homework_cycle_progress WHERE profile_id=?",
        )?;
        let rows = stmt.query_map([&owner], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
            ))
        })?;
        for row in rows {
            let (item, cycle, source, count, inc, at) = row?;
            let restored = source.starts_with("restore:");
            // 개발 빌드가 남긴 'restore:<파일 경로>' 행은 날짜 행과 같은 줄이라 읽지 않는다.
            if restored && !is_dated_restore(&source) {
                continue;
            }
            let entry = ledger.entry((item, cycle)).or_default();
            let c = CycleContribution {
                count,
                is_increment: inc == 1,
                occurred_at: at,
            };
            if source == "checklist" {
                entry.base = count;
            } else if restored {
                entry.restored.push(c);
            } else {
                entry.events.push(c);
            }
        }
        Ok(ledger)
    }

    /// 이번에 복원한 로그 날짜의 장부 행만 바꾼다. 같은 날짜 복사본이 둘이면 큰 값만 남긴다.
    pub fn replace_restored_homework_cycle_progress(
        &self,
        log_dates: &[String],
        rows: &[RestoredCycleRow],
    ) -> Result<()> {
        let Some(owner) = self.owner() else {
            return Ok(());
        };
        self.savepoint(|| {
            let unique: Vec<&String> = {
                let mut seen = BTreeSet::new();
                log_dates.iter().filter(|d| seen.insert(d.as_str())).collect()
            };
            for date in unique {
                self.conn
                    .prepare_cached("DELETE FROM homework_cycle_progress WHERE profile_id=? AND source_key=?")?
                    .execute([&owner, &restored_source(date)])?;
            }
            for row in rows {
                if row.count <= 0 {
                    continue;
                }
                let source = restored_source(&row.log_date);
                if !is_dated_restore(&source) {
                    continue;
                }
                self.conn
                    .prepare_cached(
                        "INSERT INTO homework_cycle_progress VALUES(?,?,?,?,?,?,?)
                         ON CONFLICT(profile_id,item_id,cycle_start,source_key) DO UPDATE SET count=excluded.count,is_increment=excluded.is_increment,occurred_at=excluded.occurred_at
                         WHERE excluded.count>homework_cycle_progress.count",
                    )?
                    .execute(params![
                        owner,
                        row.item_id,
                        row.cycle_start,
                        source,
                        row.count,
                        row.is_increment as i64,
                        row.occurred_at
                    ])?;
            }
            Ok(())
        })
    }

    /// 그 주기에 완료 일지가 있는지. `include_restored=false`면 과거 로그 복원 행은 빼고 본다.
    pub fn has_homework_completion_in_cycle(
        &self,
        item_id: &str,
        cycle_start: i64,
        cycle_end: i64,
        include_restored: bool,
    ) -> Result<bool> {
        let Some(owner) = self.owner() else {
            return Ok(false);
        };
        Ok(self
            .conn
            .prepare_cached(
                "SELECT 1 FROM diary_homework_completions WHERE profile_id=? AND item_id=? AND cycle_start=? AND cancelled_at IS NULL
                 UNION ALL SELECT 1 FROM homework_logs WHERE profile_id=? AND content_id=? AND completed_at>=? AND completed_at<?
                   AND (?=1 OR source<>'chat-log-sync') LIMIT 1",
            )?
            .query_row(
                params![
                    owner,
                    item_id,
                    cycle_start,
                    owner,
                    format!("{item_id}_{owner}"),
                    cycle_start,
                    cycle_end,
                    include_restored as i64
                ],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// `since`(Unix ms)부터 그 숙제를 완료한 날의 수.
    pub fn homework_days_since(&self, profile: &str, item_id: &str, since: i64) -> Result<u64> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT COUNT(DISTINCT date) FROM homework_logs
                 WHERE profile_id=? AND content_id=? AND completed_at>=?",
            )?
            .query_row(
                params![profile, format!("{item_id}_{profile}"), since],
                |r| r.get::<_, i64>(0),
            )?
            .max(0) as u64)
    }

    /// 그 날짜에 다른 주기의 완료 행이 있는지 (한 날짜에 두 주기가 걸칠 때 덮어쓰지 않으려고).
    pub fn has_other_cycle_homework_log_on_date(
        &self,
        item_id: &str,
        date: &str,
        cycle_start: i64,
        cycle_end: i64,
    ) -> Result<bool> {
        let Some(owner) = self.owner() else {
            return Ok(false);
        };
        Ok(self
            .conn
            .prepare_cached(
                "SELECT 1 FROM homework_logs WHERE profile_id=? AND content_id=? AND date=?
                 AND (completed_at<? OR completed_at>=?) LIMIT 1",
            )?
            .query_row(
                params![
                    owner,
                    format!("{item_id}_{owner}"),
                    date,
                    cycle_start,
                    cycle_end
                ],
                |_| Ok(()),
            )
            .optional()?
            .is_some())
    }

    /// 지난 주기 기록을 장부에 더하고, 처음 최대 횟수에 닿으면 원래 시각의 날짜로 완료 일지를 남긴다.
    pub fn record_late_homework_progress(&self, input: &LateHomeworkProgress) -> Result<bool> {
        let Some(owner) = self.owner() else {
            return Err(DiaryError::NoProfile);
        };
        self.savepoint(|| {
            self.conn
                .prepare_cached(
                    "INSERT OR IGNORE INTO homework_cycle_progress VALUES(?,?,?,?,?,?,?)",
                )?
                .execute(params![
                    owner,
                    input.item_id,
                    input.cycle_start,
                    format!("event:{}", input.source_key),
                    input.count.max(0),
                    input.is_increment as i64,
                    input.occurred_at
                ])?;
            let ledger = self.homework_cycle_ledger()?;
            let entry = ledger
                .get(&(input.item_id.clone(), input.cycle_start))
                .cloned()
                .unwrap_or_default();
            let progress = fold_ledger(&entry, input.max_count);
            let Some(completed_at) = progress.completed_at else {
                return Ok(false);
            };
            if self.has_homework_completion_in_cycle(
                &input.item_id,
                input.cycle_start,
                input.cycle_end,
                true,
            )? {
                return Ok(false);
            }
            let date = to_local(self.local.as_ref(), completed_at).date_key();
            if self.has_other_cycle_homework_log_on_date(
                &input.item_id,
                &date,
                input.cycle_start,
                input.cycle_end,
            )? {
                return Ok(false);
            }
            let identity = CompletionIdentity {
                item_id: input.item_id.clone(),
                completed_at,
                cycle_start: input.cycle_start,
            };
            if !self.record_homework_completion(
                &date,
                &identity,
                &input.name,
                &input.category,
                input.kind,
            )? {
                return Err(DiaryError::NoProfile);
            }
            Ok(true)
        })
    }

    fn find_legacy_homework_row(
        &self,
        date: &str,
        content_id: &str,
        profile_id: &str,
    ) -> Result<Option<(i64, String)>> {
        let Some(item_id) = content_id.strip_suffix(&format!("_{profile_id}")) else {
            return Ok(None);
        };
        Ok(self
            .conn
            .prepare_cached(
                "SELECT h.id,h.type FROM homework_logs h JOIN legacy_character_profiles l ON h.content_id=? || '_' || l.character_id
                 WHERE h.date=? AND h.profile_id IS NULL AND l.profile_id=? ORDER BY h.id LIMIT 1",
            )?
            .query_row([item_id, date, profile_id], |r| Ok((r.get(0)?, r.get(1)?)))
            .optional()?)
    }

    fn adopt_legacy_homework_row(
        &self,
        row: &(i64, String),
        date: &str,
        content_id: &str,
        profile_id: &str,
    ) -> Result<bool> {
        let moved = self
            .conn
            .prepare_cached("UPDATE homework_logs SET profile_id=?,content_id=?,source='checklist' WHERE id=? AND profile_id IS NULL")?
            .execute(params![profile_id, content_id, row.0])?
            > 0;
        if moved && row.1 == "daily" {
            self.subtract_score(date, POINTS_DAILY_HOMEWORK, None)?;
            self.add_score(date, POINTS_DAILY_HOMEWORK, Some(profile_id))?;
        }
        Ok(moved)
    }

    /// 과거 채팅 로그에서 확정된 숙제 완료를 반영한다. 바뀐 행 수를 돌려준다 (기존 `upsertSyncedHomeworkLogs`).
    pub fn upsert_synced_homework_logs(
        &self,
        entries: &[SyncedHomeworkLog],
        replace_dates: &[String],
    ) -> Result<i64> {
        let mut dates: Vec<&str> = Vec::new();
        for d in replace_dates {
            if valid_date(d) && !dates.contains(&d.as_str()) {
                dates.push(d);
            }
        }
        let entries: Vec<&SyncedHomeworkLog> = entries
            .iter()
            .filter(|e| {
                valid_date(&e.date)
                    && !e.content_id.is_empty()
                    && !e.content_name.is_empty()
                    && (e.kind == "daily" || e.kind == "weekly")
                    && e.completed_at.is_finite()
                    && e.completed_at > 0.0
            })
            .collect();
        let owner = self.owner();
        self.savepoint(|| {
            let mut changed = 0i64;
            if !dates.is_empty() {
                let placeholders = vec!["?"; dates.len()].join(", ");
                let mut args: Vec<Option<String>> = dates.iter().map(|d| Some(d.to_string())).collect();
                args.push(owner.clone());
                let removed: Vec<(String, i64)> = {
                    let mut stmt = self.conn.prepare(&format!(
                        "SELECT date, COUNT(*) AS count FROM homework_logs
                         WHERE source = 'chat-log-sync' AND type = 'daily' AND date IN ({placeholders}) AND profile_id IS ?
                         GROUP BY date"
                    ))?;
                    stmt.query_map(params_from_iter(&args), |r| Ok((r.get(0)?, r.get(1)?)))?
                        .collect::<rusqlite::Result<_>>()?
                };
                for (date, count) in removed {
                    self.subtract_score(&date, count * POINTS_DAILY_HOMEWORK, owner.as_deref())?;
                }
                changed += self.conn.execute(
                    &format!(
                        "DELETE FROM homework_logs WHERE source = 'chat-log-sync' AND date IN ({placeholders}) AND profile_id IS ?"
                    ),
                    params_from_iter(&args),
                )? as i64;
            }
            for entry in entries {
                // 완료 시각은 정수로 저장한다(SQLite가 실수 정수를 정수로 맞춘다).
                let completed_at = entry.completed_at;
                self.ensure_diary_exists(&entry.date, owner.as_deref())?;
                let existing: Option<(i64, String, String)> = self
                    .conn
                    .prepare_cached("SELECT id, source, type FROM homework_logs WHERE date = ? AND content_id = ? AND profile_id IS ?")?
                    .query_row(params![entry.date, entry.content_id, owner], |r| {
                        Ok((r.get(0)?, r.get(1)?, r.get(2)?))
                    })
                    .optional()?;
                if existing.as_ref().is_some_and(|e| e.1 == "checklist") {
                    continue;
                }
                let legacy = match &owner {
                    Some(o) => self.find_legacy_homework_row(&entry.date, &entry.content_id, o)?,
                    None => None,
                };
                if let (Some(o), Some(legacy)) = (&owner, legacy) {
                    if let Some((id, _, kind)) = &existing {
                        let deleted = self
                            .conn
                            .prepare_cached("DELETE FROM homework_logs WHERE id=? AND source='chat-log-sync'")?
                            .execute([id])?;
                        if deleted > 0 {
                            if kind == "daily" {
                                self.subtract_score(&entry.date, POINTS_DAILY_HOMEWORK, owner.as_deref())?;
                            }
                            changed += 1;
                        }
                    }
                    if self.adopt_legacy_homework_row(&legacy, &entry.date, &entry.content_id, o)? {
                        changed += 1;
                    }
                    continue;
                }
                if let Some((id, _, _)) = existing {
                    changed += self
                        .conn
                        .prepare_cached(
                            "UPDATE homework_logs SET content_name = ?, category = ?, type = ?, completed_at = ?
                             WHERE id = ? AND source = 'chat-log-sync'",
                        )?
                        .execute(params![entry.content_name, entry.category, entry.kind, completed_at, id])?
                        as i64;
                    continue;
                }
                self.conn
                    .prepare_cached(
                        "INSERT INTO homework_logs (date, content_id, content_name, category, type, completed_at, source, profile_id)
                         VALUES (?, ?, ?, ?, ?, ?, 'chat-log-sync', ?)",
                    )?
                    .execute(params![
                        entry.date,
                        entry.content_id,
                        entry.content_name,
                        entry.category,
                        entry.kind,
                        completed_at,
                        owner
                    ])?;
                let points = if entry.kind == "daily" {
                    POINTS_DAILY_HOMEWORK
                } else {
                    POINTS_WEEKLY_HOMEWORK
                };
                self.add_score(&entry.date, points, owner.as_deref())?;
                changed += 1;
            }
            Ok(changed)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diary::RecordContext;

    #[test]
    fn counts_days_of_one_homework_since_the_week_start() {
        let db = DiaryDb::create_in_memory().unwrap();
        let context = |profile: &str| {
            db.set_record_context(RecordContext {
                profile_id: Some(profile.into()),
                ..Default::default()
            })
        };
        let add = |item: &str, date: &str, at: i64| {
            let identity = CompletionIdentity {
                item_id: item.into(),
                completed_at: at,
                cycle_start: at,
            };
            db.record_homework_completion(date, &identity, item, "루비코나", HomeworkKind::Daily)
                .unwrap();
        };
        context("p1");
        add("daily-joy", "2026-12-20", 100);
        add("daily-joy", "2026-12-21", 200);
        add("daily-joy", "2026-12-22", 300);
        add("daily-sorrow", "2026-12-22", 300);
        context("p2");
        add("daily-joy", "2026-12-23", 400);
        let days = |p: &str, id: &str| db.homework_days_since(p, id, 200).unwrap();
        assert_eq!(days("p1", "daily-joy"), 2);
        assert_eq!(days("p1", "daily-sorrow"), 1);
        assert_eq!(days("p2", "daily-joy"), 1);
        assert_eq!(days("p2", "daily-sorrow"), 0);
    }
}
