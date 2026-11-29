//! 과거 채팅 로그 동기화 결과 반영 (기존 diaryDb.ts의 `batchInsertSyncResults`).
//!
//! - 한 묶음을 한 번에 넣고, 실패하면 전부 되돌린다(중간 개수는 돌려주지 않는다).
//! - 원본 이벤트 ID(`chat_sync_committed_events`)로 같은 줄을 두 번 넣지 않는다. 다른 프로필로 다시 넣거나
//!   기존 미배정 기록을 몰래 재배정하지 않는다.
//! - 프로필 복원(`scoped_log_records`)은 이벤트와 실제 일지 행을 잇는다(`diary_chat_activity_events`).
//!   재분석은 빠진 것만 되살리고(`repair_only`), 사용자가 지운 실시간 기록과 판단이 갈리는 행은 보류한다.
//! - 날짜 교체(`replace_automatic_date`)는 그 날짜의 대상 프로필 자동 득템·엘소·자동 계산 행과 그날 외치기를 지우고 다시 넣는다.
//! - 프로필 복원이 아니면 마정석·엘소·금화는 날짜별 총합과 저장된 값 중 큰 쪽(또는 총합)으로 맞춘다.

use rusqlite::{OptionalExtension, params};
use tw_core::local_time::local_midnight_utc_ms;

use super::activity::{chat_activity_content, chat_activity_signature, magic_stone_grade};
use super::days::POINTS_CALC_RECORD;
use super::fees::{ELSO_DAILY_CONTENT, GOLD_POUCH_DAILY_CONTENT, is_canonical_fee};
use super::{DiaryDb, DiaryError, Result};

/// 득템·경험의 정수·SEED 한 줄.
#[derive(Clone, Debug, Default)]
pub struct SyncActivity {
    pub event_id: Option<String>,
    pub repair_only: bool,
    pub line_key: Option<String>,
    pub source_fingerprint: Option<String>,
    pub source_offset: Option<i64>,
    pub date: String,
    pub time_only: String,
    /// 득템은 일지 문구, SEED는 계산 문구
    pub content: String,
    /// 득템은 개수, SEED는 금액
    pub amount: i64,
}

/// 엘소·금화 주머니 한 건.
#[derive(Clone, Debug, Default)]
pub struct SyncAmount {
    pub event_id: Option<String>,
    pub date: String,
    pub time_only: String,
    pub amount: i64,
}

#[derive(Clone, Debug, Default)]
pub struct SyncShout {
    pub event_id: Option<String>,
    /// 초
    pub full_timestamp: i64,
    pub sender: String,
    pub message: String,
    pub shout_kind: Option<String>,
}

#[derive(Clone, Debug, Default)]
pub struct BatchSyncData {
    pub loots: Vec<SyncActivity>,
    pub essences: Vec<SyncActivity>,
    pub seeds: Vec<SyncActivity>,
    pub elso_points: Vec<SyncAmount>,
    pub gold_pouch_seeds: Vec<SyncAmount>,
    pub shouts: Vec<SyncShout>,
    pub replace_automatic_date: Option<String>,
    pub scoped_log_records: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchSyncResult {
    pub loots_added: i64,
    pub essences_added: i64,
    pub seeds_added: i64,
    pub elso_points_added: i64,
    pub shouts_added: i64,
    pub activities_repaired: i64,
    pub activities_held: i64,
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

/// 등급별 (마지막 시각, 합계), 넣은 순서 유지
type StoneGrades = Vec<(String, (String, i64))>;

/// 넣은 순서를 지키는 작은 맵.
fn slot<'a, V: Default>(list: &'a mut Vec<(String, V)>, key: &str) -> &'a mut V {
    let i = match list.iter().position(|(k, _)| k == key) {
        Some(i) => i,
        None => {
            list.push((key.to_string(), V::default()));
            list.len() - 1
        }
    };
    &mut list[i].1
}

struct Batch<'a> {
    db: &'a DiaryDb,
    data: &'a BatchSyncData,
    profile: Option<String>,
    prune_before: Option<String>,
    now_ms: i64,
    inserted_keys: Vec<String>,
    result: BatchSyncResult,
}

impl Batch<'_> {
    fn conn(&self) -> &rusqlite::Connection {
        &self.db.conn
    }

    fn insert_activity(
        &self,
        date: &str,
        kind: &str,
        content: &str,
        time: &str,
        amount: i64,
    ) -> Result<i64> {
        self.conn()
            .prepare_cached(
                "INSERT INTO activity_logs (date, type, content, time, amount, source) VALUES (?, ?, ?, ?, ?, 'automatic')",
            )?
            .execute(params![date, kind, content, time, amount])?;
        Ok(self.conn().last_insert_rowid())
    }

    /// 원본 이벤트를 이 프로필 몫으로 잡는다 (기존 `claimEvent`).
    fn claim(
        &self,
        event_id: Option<&str>,
        allow_existing: bool,
        owner: Option<&str>,
    ) -> Result<bool> {
        let Some(id) = event_id else { return Ok(true) };
        let existing: Option<Option<String>> = self
            .conn()
            .prepare_cached("SELECT profile_id FROM chat_sync_committed_events WHERE event_id=?")?
            .query_row([id], |r| r.get(0))
            .optional()?;
        if let Some(existing) = existing {
            return Ok(allow_existing && existing.as_deref() == owner);
        }
        Ok(self
            .conn()
            .prepare_cached("INSERT OR IGNORE INTO chat_sync_committed_events (event_id, committed_at,profile_id) VALUES (?, ?,?)")?
            .execute(params![id, self.now_ms, owner])?
            > 0)
    }

    fn claim_default(&self, event_id: Option<&str>) -> Result<bool> {
        let allow = self.data.replace_automatic_date.is_some();
        let owner = self.profile.clone();
        self.claim(event_id, allow, owner.as_deref())
    }

    fn insert_distinct_new(
        &mut self,
        date: &str,
        kind: &str,
        content: &str,
        time: &str,
        amount: i64,
    ) -> Result<bool> {
        let key = serde_json::json!([date, time, content]).to_string();
        if !self.data.scoped_log_records
            && !self.inserted_keys.contains(&key)
            && self
                .conn()
                .prepare_cached("SELECT id FROM activity_logs WHERE date = ? AND time = ? AND content = ? AND profile_id IS ?")?
                .query_row(params![date, time, content, self.profile], |_| Ok(()))
                .optional()?
                .is_some()
        {
            return Ok(false);
        }
        self.insert_activity(date, kind, content, time, amount)?;
        self.inserted_keys.push(key);
        Ok(true)
    }

    /// 일대일로 맞는 이전 자동 행 (최대 2개).
    fn matches(
        &self,
        kind: &str,
        content: &str,
        item: &SyncActivity,
        amount: i64,
        owner: Option<&str>,
        legacy: bool,
    ) -> Result<Vec<i64>> {
        let normalized = chat_activity_content(kind, content);
        let mut stmt = self.conn().prepare_cached(
            "SELECT id,content FROM activity_logs WHERE date=? AND type=? AND ltrim(time,'0')=ltrim(?,'0')
             AND amount=? AND source='automatic' AND profile_id IS ?
             AND (?=0 OR record_device_id IS NULL AND record_session_id IS NULL)
             AND NOT EXISTS(SELECT 1 FROM diary_chat_activity_events e WHERE e.activity_id=activity_logs.id)
             ORDER BY id",
        )?;
        let mut rows = stmt.query(params![
            item.date,
            kind,
            item.time_only,
            amount,
            owner,
            legacy as i64
        ])?;
        let mut ids = Vec::new();
        while let Some(r) = rows.next()? {
            let c: String = r.get(1)?;
            if chat_activity_content(kind, &c) == normalized {
                ids.push(r.get(0)?);
            }
            if ids.len() == 2 {
                break;
            }
        }
        Ok(ids)
    }

    /// 기존 `reconcileActivity`. 새 행을 넣었으면 `true`.
    fn reconcile(
        &mut self,
        item: &SyncActivity,
        kind: &str,
        content: &str,
        amount: i64,
    ) -> Result<bool> {
        let date = item.date.as_str();
        let time = item.time_only.as_str();
        if item.repair_only && self.prune_before.as_deref().is_some_and(|p| date < p) {
            return Ok(false);
        }
        let event_id = match (&item.event_id, self.data.scoped_log_records) {
            (Some(id), true) => id.clone(),
            _ => {
                return Ok(self.claim_default(item.event_id.as_deref())?
                    && self.insert_distinct_new(date, kind, content, time, amount)?);
            }
        };
        let signature = chat_activity_signature(kind, content, time, amount);
        let receipt: Option<Option<String>> = self
            .conn()
            .prepare_cached("SELECT profile_id FROM chat_sync_committed_events WHERE event_id=?")?
            .query_row([&event_id], |r| r.get(0))
            .optional()?;
        if let Some(owner) = &receipt
            && (*owner != self.profile || !item.repair_only)
        {
            return Ok(false);
        }
        let linked: Option<(Option<i64>, Option<String>, i64)> = self
            .conn()
            .prepare_cached(
                "SELECT activity_id,review,legacy FROM diary_chat_activity_events WHERE event_id=?",
            )?
            .query_row([&event_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
            .optional()?;
        if let Some((activity_id, review, legacy)) = &linked {
            if review.as_deref().is_some_and(|r| !r.is_empty()) {
                self.result.activities_held += 1;
                return Ok(false);
            }
            if *activity_id == Some(0) {
                return Ok(false);
            }
            if let Some(id) = activity_id.filter(|id| *id != 0) {
                let owner = if *legacy != 0 {
                    None
                } else {
                    self.profile.clone()
                };
                let existing: Option<(String, String)> = self
                    .conn()
                    .prepare_cached(
                        "SELECT content,time FROM activity_logs WHERE id=? AND date=? AND type=? AND amount=?
                         AND source='automatic' AND profile_id IS ?",
                    )?
                    .query_row(params![id, date, kind, amount, owner], |r| Ok((r.get(0)?, r.get(1)?)))
                    .optional()?;
                if existing.is_some_and(|(c, t)| {
                    chat_activity_signature(kind, &c, &t, amount) == signature
                }) {
                    return Ok(false);
                }
            }
            if *legacy != 0 {
                self.result.activities_held += 1;
                return Ok(false);
            }
        }
        if item.repair_only
            && receipt.is_none()
            && let Some(line_key) = item.line_key.as_deref().filter(|k| !k.is_empty())
        {
            let sources: Vec<(i64, i64, Option<String>, Option<String>)> = {
                let mut stmt = self.conn().prepare_cached(
                    "SELECT e.id,e.activity_id,a.content,a.time FROM diary_live_activity_events e
                     LEFT JOIN activity_logs a ON a.id=e.activity_id AND a.date=e.date AND a.profile_id IS e.profile_id
                       AND a.type=? AND a.amount=? AND a.source='automatic'
                     WHERE e.line_key=? AND e.date=? AND e.profile_id IS ? AND e.signature=? LIMIT 2",
                )?;
                stmt.query_map(
                    params![kind, amount, line_key, date, self.profile, signature],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
                )?
                .collect::<rusqlite::Result<_>>()?
            };
            if sources.len() > 1 {
                self.result.activities_held += 1;
                return Ok(false);
            }
            if let Some((source_id, activity_id, c, t)) = sources.into_iter().next() {
                let same = matches!((&c, &t), (Some(c), Some(t)) if chat_activity_signature(kind, c, t, amount) == signature);
                if activity_id == 0 || same {
                    return Ok(false);
                }
                let new_id = self.insert_activity(date, kind, content, time, amount)?;
                self.conn()
                    .prepare_cached(
                        "UPDATE diary_live_activity_events SET activity_id=? WHERE id=?",
                    )?
                    .execute([new_id, source_id])?;
                self.result.activities_repaired += 1;
                return Ok(true);
            }
        }
        let mut activity_id: Option<i64> = None;
        if item.repair_only && linked.is_none() {
            let profile = self.profile.clone();
            if !self
                .matches(kind, content, item, amount, profile.as_deref(), false)?
                .is_empty()
            {
                return Ok(false); // 이전 설치의 확정 행을 추정으로 바꾸지 않는다.
            }
            if receipt.is_none() {
                let file_id: Option<i64> = match (&item.source_fingerprint, item.source_offset) {
                    (Some(fp), Some(offset))
                        if !fp.is_empty() && offset.abs() <= 9_007_199_254_740_991 =>
                    {
                        self.conn()
                            .prepare_cached(
                                "SELECT file_id AS id FROM log_file_aliases WHERE fingerprint=?",
                            )?
                            .query_row([fp], |r| r.get(0))
                            .optional()?
                    }
                    _ => None,
                };
                let Some(file_id) = file_id else {
                    self.result.activities_held += 1;
                    return Ok(false);
                };
                let offset = item.source_offset.unwrap();
                let sourced: Vec<(String, String)> = {
                    let mut stmt = self.conn().prepare_cached(
                        "SELECT content,time FROM activity_logs WHERE source_file_id=? AND source_offset=? AND date=? AND type=? AND amount=?
                         AND source='automatic' AND profile_id IS ?",
                    )?;
                    stmt.query_map(
                        params![file_id, offset, date, kind, amount, self.profile],
                        |r| Ok((r.get(0)?, r.get(1)?)),
                    )?
                    .collect::<rusqlite::Result<_>>()?
                };
                if sourced
                    .iter()
                    .any(|(c, t)| chat_activity_signature(kind, c, t, amount) == signature)
                {
                    return Ok(false);
                }
                let deleted = self
                    .conn()
                    .prepare_cached("SELECT 1 FROM diary_deleted_sources WHERE file_id=? AND source_offset=? AND signature=?")?
                    .query_row(params![file_id, offset, signature], |_| Ok(()))
                    .optional()?
                    .is_some();
                if deleted {
                    return Ok(false);
                }
                self.conn()
                    .prepare_cached(
                        "INSERT INTO activity_logs(date,type,content,time,amount,source,source_file_id,source_offset) VALUES(?,?,?,?,?,'automatic',?,?)",
                    )?
                    .execute(params![date, kind, content, time, amount, file_id, offset])?;
                self.result.activities_repaired += 1;
                return Ok(true);
            }
        } else if !item.repair_only {
            let rows = self.matches(kind, content, item, amount, None, true)?;
            if rows.len() > 1 {
                if !self.claim_default(Some(&event_id))? {
                    return Ok(false);
                }
                let review = serde_json::json!({"type": kind, "content": content, "timeOnly": time, "amount": amount});
                self.conn()
                    .prepare_cached("INSERT INTO diary_chat_activity_events(event_id,date,review) VALUES(?,?,?)")?
                    .execute(params![event_id, date, review.to_string()])?;
                self.result.activities_held += 1;
                return Ok(false);
            }
            activity_id = rows.first().copied();
        }
        if receipt.is_none() && !self.claim_default(Some(&event_id))? {
            return Ok(false);
        }
        let inserted = activity_id.is_none();
        let activity_id = match activity_id {
            Some(id) => id,
            None => self.insert_activity(date, kind, content, time, amount)?,
        };
        self.conn()
            .prepare_cached(
                "INSERT INTO diary_chat_activity_events(event_id,date,activity_id,legacy) VALUES(?,?,?,?)
                 ON CONFLICT(event_id) DO UPDATE SET activity_id=excluded.activity_id",
            )?
            .execute(params![event_id, date, activity_id, if inserted { 0 } else { 1 }])?;
        if item.repair_only && inserted {
            self.result.activities_repaired += 1;
        }
        Ok(inserted)
    }

    fn run(&mut self) -> Result<()> {
        let db = self.db;
        let data = self.data;
        let profile = self.profile.clone();
        let owner = profile.as_deref();

        if let Some(date) = &data.replace_automatic_date {
            if !valid_date(date) {
                return Err(DiaryError::InvalidSyncBatch(
                    "자동 채팅 로그 기록 교체 날짜가 유효하지 않습니다.",
                ));
            }
            let other_date = data
                .loots
                .iter()
                .chain(&data.essences)
                .chain(&data.seeds)
                .map(|i| &i.date)
                .chain(
                    data.elso_points
                        .iter()
                        .chain(&data.gold_pouch_seeds)
                        .map(|i| &i.date),
                )
                .any(|d| d != date);
            if other_date {
                return Err(DiaryError::InvalidSyncBatch(
                    "자동 채팅 로그 기록 교체 배치에 다른 날짜가 포함되어 있습니다.",
                ));
            }
            let y: i64 = date[0..4].parse().unwrap();
            let m: i64 = date[5..7].parse().unwrap();
            let d: i64 = date[8..10].parse().unwrap();
            let start = local_midnight_utc_ms(db.local.as_ref(), y, m, d).div_euclid(1000);
            let end = local_midnight_utc_ms(db.local.as_ref(), y, m, d + 1).div_euclid(1000);
            if data
                .shouts
                .iter()
                .any(|s| s.full_timestamp < start || s.full_timestamp >= end)
            {
                return Err(DiaryError::InvalidSyncBatch(
                    "자동 채팅 로그 외치기 교체 배치에 다른 날짜가 포함되어 있습니다.",
                ));
            }
            let previous: i64 = self.conn().query_row(
                "SELECT COUNT(*) AS count FROM activity_logs
                 WHERE date = ? AND source = 'automatic' AND type = 'calc' AND content LIKE '[자동] %' AND profile_id IS ?",
                params![date, owner],
                |r| r.get(0),
            )?;
            if previous > 0 {
                db.subtract_score(date, previous * POINTS_CALC_RECORD, owner)?;
            }
            self.conn().execute(
                "DELETE FROM activity_logs WHERE date = ? AND source = 'automatic' AND profile_id IS ? AND (
                   type = 'loot' OR type = 'elso' OR (type = 'calc' AND content LIKE '[자동] %'))",
                params![date, owner],
            )?;
            self.conn().execute(
                "DELETE FROM shout_history WHERE timestamp >= ? AND timestamp < ?",
                params![start, end],
            )?;
        }

        // 득템과 마정석
        let mut stones: Vec<(String, StoneGrades)> = Vec::new();
        for item in &data.loots {
            db.ensure_diary_exists(&item.date, owner)?;
            if item.content.contains("마정석") {
                if !self.claim(item.event_id.as_deref(), !data.scoped_log_records, owner)? {
                    continue;
                }
                let grade = magic_stone_grade(&item.content)
                    .unwrap_or("하급")
                    .to_string();
                if data.scoped_log_records {
                    db.add_magic_stone_daily(&item.date, &item.time_only, &grade, item.amount)?;
                    self.result.loots_added += item.amount;
                    continue;
                }
                let info = slot(slot(&mut stones, &item.date), &grade);
                info.1 += if item.amount != 0 { item.amount } else { 1 };
                info.0 = item.time_only.clone();
            } else if self.reconcile(item, "loot", &item.content, item.amount)? {
                self.result.loots_added += 1;
            }
        }
        for (date, grades) in stones {
            for (grade, (latest, total)) in grades {
                let content = format!("[득템] [{grade} 마정석]");
                match db.find_magic_stone_daily_row(&date, &grade, owner)? {
                    Some((id, amount)) => {
                        if amount != total {
                            if total > amount {
                                self.result.loots_added += total - amount;
                            }
                            self.conn()
                                .prepare_cached("UPDATE activity_logs SET content = ?, time = ?, amount = ? WHERE id = ?")?
                                .execute(params![content, latest, total, id])?;
                        }
                    }
                    None => {
                        self.insert_activity(&date, "loot", &content, &latest, total)?;
                        self.result.loots_added += total;
                    }
                }
            }
        }

        // 경험의 정수 (실제 개수로 센다)
        for item in &data.essences {
            db.ensure_diary_exists(&item.date, owner)?;
            if self.reconcile(item, "loot", &item.content, item.amount)? {
                self.result.essences_added += item.amount;
            }
        }

        // SEED
        for item in &data.seeds {
            db.ensure_diary_exists(&item.date, owner)?;
            if self.reconcile(item, "calc", &item.content, item.amount)? {
                if !item.repair_only {
                    db.add_score(&item.date, POINTS_CALC_RECORD, owner)?;
                }
                self.result.seeds_added += 1;
            }
        }
        let mut fee_dates: Vec<&str> = Vec::new();
        for item in data.seeds.iter().filter(|i| is_canonical_fee(&i.content)) {
            if !fee_dates.contains(&item.date.as_str()) {
                fee_dates.push(&item.date);
            }
        }
        for date in fee_dates {
            db.reconcile_fees(Some(date))?;
        }

        // 금화 주머니: 날짜별 총액과 저장 값 중 큰 쪽
        for item in &data.gold_pouch_seeds {
            if !self.claim(item.event_id.as_deref(), !data.scoped_log_records, owner)? {
                continue;
            }
            if data.scoped_log_records {
                db.add_gold_pouch_seed(&item.date, &item.time_only, item.amount)?;
                self.result.seeds_added += 1;
                continue;
            }
            db.ensure_diary_exists(&item.date, owner)?;
            let existing: Option<(i64, Option<i64>)> = self
                .conn()
                .prepare_cached(
                    "SELECT id, amount FROM activity_logs WHERE date = ? AND type = 'calc' AND content = ? AND profile_id IS ? ORDER BY id ASC LIMIT 1",
                )?
                .query_row(params![item.date, GOLD_POUCH_DAILY_CONTENT, owner], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            match existing {
                Some((id, amount)) => {
                    if item.amount > amount.unwrap_or(0) {
                        self.conn()
                            .prepare_cached(
                                "UPDATE activity_logs SET time = ?, amount = ? WHERE id = ?",
                            )?
                            .execute(params![item.time_only, item.amount, id])?;
                        self.result.seeds_added += 1;
                    }
                }
                None if item.amount > 0 => {
                    self.insert_activity(
                        &item.date,
                        "calc",
                        GOLD_POUCH_DAILY_CONTENT,
                        &item.time_only,
                        item.amount,
                    )?;
                    db.add_score(&item.date, POINTS_CALC_RECORD, owner)?;
                    self.result.seeds_added += 1;
                }
                None => {}
            }
        }

        // 엘소: 날짜별 총합으로 맞춘다
        let mut elso: Vec<(String, (String, i64))> = Vec::new();
        for item in &data.elso_points {
            if !self.claim(item.event_id.as_deref(), !data.scoped_log_records, owner)? {
                continue;
            }
            if data.scoped_log_records {
                db.add_elso_points(&item.date, &item.time_only, item.amount)?;
                self.result.elso_points_added += item.amount;
                continue;
            }
            let info = slot(&mut elso, &item.date);
            info.1 += item.amount;
            info.0 = item.time_only.clone();
        }
        for (date, (latest, total)) in elso {
            db.ensure_diary_exists(&date, owner)?;
            let existing: Option<(i64, Option<i64>)> = self
                .conn()
                .prepare_cached("SELECT id, amount FROM activity_logs WHERE date = ? AND type = 'elso' AND profile_id IS ? ORDER BY id ASC LIMIT 1")?
                .query_row(params![date, owner], |r| Ok((r.get(0)?, r.get(1)?)))
                .optional()?;
            match existing {
                Some((id, amount)) => {
                    let amount = amount.unwrap_or(0);
                    if amount != total {
                        if total > amount {
                            self.result.elso_points_added += total - amount;
                        }
                        self.conn()
                            .prepare_cached(
                                "UPDATE activity_logs SET time = ?, amount = ? WHERE id = ?",
                            )?
                            .execute(params![latest, total, id])?;
                    }
                }
                None => {
                    self.insert_activity(&date, "elso", ELSO_DAILY_CONTENT, &latest, total)?;
                    self.result.elso_points_added += total;
                }
            }
        }

        // 외치기 (5초 안 같은 발신자·내용은 넣지 않는다)
        for item in &data.shouts {
            if !self.claim(
                item.event_id.as_deref(),
                data.replace_automatic_date.is_some(),
                None,
            )? {
                continue;
            }
            let exists = self
                .conn()
                .prepare_cached("SELECT id FROM shout_history WHERE sender = ? AND message = ? AND ABS(timestamp - ?) <= 5")?
                .query_row(params![item.sender, item.message, item.full_timestamp], |_| Ok(()))
                .optional()?
                .is_some();
            if !exists {
                self.conn()
                    .prepare_cached("INSERT INTO shout_history (timestamp, sender, message, shout_kind) VALUES (?, ?, ?, ?)")?
                    .execute(params![item.full_timestamp, item.sender, item.message, item.shout_kind])?;
                self.result.shouts_added += 1;
            }
        }
        Ok(())
    }
}

impl DiaryDb {
    /// 과거 로그 동기화 결과 한 묶음을 넣는다. 대기 중인 엘소·금화를 먼저 저장한다.
    pub fn batch_insert_sync_results(
        &self,
        data: &BatchSyncData,
        now_ms: i64,
    ) -> Result<BatchSyncResult> {
        self.flush_pending_elso(now_ms)?;
        self.flush_pending_gold_pouch(now_ms)?;
        let prune_before = if data.scoped_log_records {
            self.conn
                .query_row(
                    "SELECT value FROM diary_profile_meta WHERE key='activity_pruned_before'",
                    [],
                    |r| r.get(0),
                )
                .optional()?
        } else {
            None
        };
        let mut batch = Batch {
            db: self,
            data,
            profile: self.current_profile(),
            prune_before,
            now_ms,
            inserted_keys: Vec::new(),
            result: BatchSyncResult::default(),
        };
        self.savepoint(|| batch.run())?;
        Ok(batch.result)
    }

    /// 같은 날·같은 귀속의 등급별 마정석 일일 행 (가장 오래된 행).
    pub(crate) fn find_magic_stone_daily_row(
        &self,
        date: &str,
        grade: &str,
        profile_id: Option<&str>,
    ) -> Result<Option<(i64, i64)>> {
        let mut stmt = self.conn.prepare_cached(
            "SELECT id, amount, content FROM activity_logs
             WHERE date = ? AND type = 'loot' AND content LIKE '%마정석%' AND profile_id IS ? ORDER BY id ASC",
        )?;
        let mut rows = stmt.query(params![date, profile_id])?;
        while let Some(r) = rows.next()? {
            let content: String = r.get(2)?;
            if magic_stone_grade(&content) == Some(grade) {
                return Ok(Some((r.get(0)?, r.get::<_, Option<i64>>(1)?.unwrap_or(0))));
            }
        }
        Ok(None)
    }
}
