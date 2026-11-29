//! 도구 기록: 알람 이력, 스톱워치 기록, 외치기 기록, 지정 단어 알림, 사냥터 경로, 오래된 일지 정리.
//! SQL과 처리 순서는 기존 `diaryDb.ts`의 같은 이름 함수와 같다.

use rusqlite::{OptionalExtension, Row, params, params_from_iter};

use super::{DiaryDb, ProfileFilter, Result};

const DAY_MS: i64 = 24 * 60 * 60 * 1000;
const DAY_SEC: i64 = 24 * 60 * 60;
/// 알람 유형 (기타 `etc` 제외). 목록에 없는 예전 유형은 기타로 조회한다.
const KNOWN_ALARM_TYPES: [&str; 5] = ["boss", "custom", "word", "wave", "buff"];

#[derive(Clone, Debug, Default)]
pub struct AlarmMeta {
    pub scheduled_at: Option<i64>,
    pub recorded_at: Option<i64>,
    /// "fired"(기본) 또는 "missed-sleep"
    pub delivery_status: Option<String>,
    pub dedupe_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct AlarmLog {
    pub id: i64,
    pub timestamp: i64,
    pub kind: String,
    pub title: String,
    pub message: String,
    pub profile_id: Option<String>,
    pub record_uuid: Option<String>,
    pub record_device_id: Option<String>,
    pub record_session_id: Option<String>,
    pub scheduled_at: i64,
    pub recorded_at: i64,
    pub delivery_status: String,
    pub dedupe_key: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimerRecordInput {
    pub date: String,
    pub duration: i64,
    pub title: String,
    pub series: String,
    pub core_master: String,
    pub coefficient: f64,
    pub char_main: i64,
    pub char_sub: i64,
    pub base_main: i64,
    pub enchant_main: i64,
    pub base_sub: i64,
    pub enchant_sub: i64,
    pub accuracy: i64,
    pub raw_profile_data: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TimerRecord {
    pub id: i64,
    pub record: TimerRecordInput,
    /// `title` 열이 NULL일 수 있다 (예전 기록)
    pub title_is_null: bool,
    pub profile_id: Option<String>,
    pub record_uuid: Option<String>,
    pub record_device_id: Option<String>,
    pub record_session_id: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ShoutRow {
    pub id: i64,
    pub timestamp: i64,
    pub sender: String,
    pub message: String,
    pub shout_kind: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordAlarmRow {
    pub id: i64,
    pub alarm_timestamp: i64,
    pub keyword: String,
    pub sender: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordAlarmContext {
    pub id: i64,
    pub alarm_id: i64,
    pub timestamp: i64,
    pub sender: String,
    pub message: String,
    pub color: String,
}

/// 단어 알림에 같이 저장하는 전후 대화 한 줄. `timestamp_ms`는 ms(저장은 초).
#[derive(Clone, Debug)]
pub struct ContextLine {
    pub timestamp_ms: i64,
    pub sender: String,
    pub message: String,
    pub color: String,
}

fn timer_from_row(r: &Row<'_>) -> rusqlite::Result<TimerRecord> {
    let title: Option<String> = r.get("title")?;
    Ok(TimerRecord {
        id: r.get("id")?,
        title_is_null: title.is_none(),
        record: TimerRecordInput {
            date: r.get("date")?,
            duration: r.get("duration")?,
            title: title.unwrap_or_default(),
            series: r.get("series")?,
            core_master: r.get("core_master")?,
            coefficient: r.get("coefficient")?,
            char_main: r.get("char_main")?,
            char_sub: r.get("char_sub")?,
            base_main: r.get("base_main")?,
            enchant_main: r.get("enchant_main")?,
            base_sub: r.get("base_sub")?,
            enchant_sub: r.get("enchant_sub")?,
            accuracy: r.get("accuracy")?,
            raw_profile_data: r.get("raw_profile_data")?,
        },
        profile_id: r.get("profile_id")?,
        record_uuid: r.get("record_uuid")?,
        record_device_id: r.get("record_device_id")?,
        record_session_id: r.get("record_session_id")?,
    })
}

fn shout_from_row(r: &Row<'_>) -> rusqlite::Result<ShoutRow> {
    Ok(ShoutRow {
        id: r.get("id")?,
        timestamp: r.get("timestamp")?,
        sender: r.get("sender")?,
        message: r.get("message")?,
        shout_kind: r.get("shout_kind")?,
    })
}

impl DiaryDb {
    // ---- 알람 이력 ----

    /// 알람 한 건 기록 (`addAlarmLog`). 같은 프로필의 같은 `dedupe_key`는 한 번만 남는다.
    /// 기록 시각 기준 24시간보다 오래된 이력은 지운다.
    pub fn add_alarm_log(
        &self,
        kind: &str,
        title: &str,
        message: &str,
        meta: &AlarmMeta,
        now_ms: i64,
    ) -> bool {
        let recorded_at = meta.recorded_at.unwrap_or(now_ms);
        let scheduled_at = meta.scheduled_at.unwrap_or(recorded_at);
        let status = meta.delivery_status.as_deref().unwrap_or("fired");
        if status != "fired" && status != "missed-sleep" {
            return false;
        }
        let dedupe = meta
            .dedupe_key
            .as_deref()
            .map(str::trim)
            .filter(|k| !k.is_empty());
        let profile = self.record_context().profile_id;
        let tx = || -> rusqlite::Result<()> {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute(
                "INSERT INTO alarm_logs
                   (timestamp, scheduled_at, recorded_at, delivery_status, dedupe_key, type, title, message,profile_id)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?,?)
                 ON CONFLICT DO NOTHING",
                params![recorded_at, scheduled_at, recorded_at, status, dedupe, kind, title, message, profile],
            )?;
            tx.execute(
                "DELETE FROM alarm_logs WHERE recorded_at < ?",
                [recorded_at - DAY_MS],
            )?;
            tx.commit()
        };
        tx().is_ok()
    }

    /// 알람 이력 조회 (`getAlarmLogs`): 최신순. 유형 필터는 건수 제한 전에 적용한다.
    pub fn alarm_logs(
        &self,
        limit: i64,
        filter: &ProfileFilter,
        kind: Option<&str>,
    ) -> Result<Vec<AlarmLog>> {
        let (scope, mut args) = Self::profile_predicate(filter)?;
        let type_sql = match kind {
            Some("etc") => {
                args.extend(KNOWN_ALARM_TYPES.iter().map(|s| s.to_string()));
                format!(
                    "AND (type IS NULL OR type NOT IN ({}))",
                    vec!["?"; KNOWN_ALARM_TYPES.len()].join(",")
                )
            }
            Some(k) => {
                args.push(k.to_string());
                "AND type = ?".into()
            }
            None => String::new(),
        };
        let sql = format!(
            "SELECT id,timestamp,type,title,message,profile_id,record_uuid,record_device_id,record_session_id,
                    scheduled_at, recorded_at, delivery_status, dedupe_key
             FROM alarm_logs WHERE 1=1 {scope} {type_sql}
             ORDER BY recorded_at DESC, id DESC LIMIT ?"
        );
        let mut stmt = self.conn.prepare(&sql)?;
        let n = args.len();
        let rows = stmt.query_map(
            params_from_iter(
                args.iter()
                    .map(|s| s as &dyn rusqlite::ToSql)
                    .chain([&limit as &dyn rusqlite::ToSql]),
            ),
            |r| {
                Ok(AlarmLog {
                    id: r.get(0)?,
                    timestamp: r.get(1)?,
                    kind: r.get(2)?,
                    title: r.get(3)?,
                    message: r.get(4)?,
                    profile_id: r.get(5)?,
                    record_uuid: r.get(6)?,
                    record_device_id: r.get(7)?,
                    record_session_id: r.get(8)?,
                    scheduled_at: r.get(9)?,
                    recorded_at: r.get(10)?,
                    delivery_status: r.get(11)?,
                    dedupe_key: r.get(12)?,
                })
            },
        )?;
        let _ = n;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    pub fn clear_alarm_logs(&self) -> bool {
        self.conn.execute("DELETE FROM alarm_logs", []).is_ok()
    }

    // ---- 스톱워치 기록 ----

    pub fn add_timer_record(&self, r: &TimerRecordInput) -> bool {
        self.conn
            .execute(
                "INSERT INTO timer_records (date, duration, title, series, core_master, coefficient, char_main, char_sub, base_main, enchant_main, base_sub, enchant_sub, accuracy, raw_profile_data)
                 VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                params![
                    r.date, r.duration, r.title, r.series, r.core_master, r.coefficient, r.char_main, r.char_sub,
                    r.base_main, r.enchant_main, r.base_sub, r.enchant_sub, r.accuracy, r.raw_profile_data
                ],
            )
            .is_ok()
    }

    /// 스톱워치 기록 조회 (`getTimerRecords`): 날짜 최신순. 프로필 지정·미배정 조회에서는 살아 있는 프로필만
    /// 그 프로필로 보고, 삭제·유실된 소유자의 기록은 미배정으로 본다.
    pub fn timer_records(&self, filter: &ProfileFilter) -> Vec<TimerRecord> {
        const LIVE: &str = "EXISTS(SELECT 1 FROM play_profiles p WHERE p.id=timer_records.profile_id AND p.deleted_at IS NULL)";
        let (scope, args) = match filter {
            ProfileFilter::All => (String::new(), vec![]),
            ProfileFilter::Unassigned => (format!(" AND NOT {LIVE}"), vec![]),
            ProfileFilter::Profile(id) => {
                (format!(" AND profile_id=? AND {LIVE}"), vec![id.clone()])
            }
        };
        let query = || -> rusqlite::Result<Vec<TimerRecord>> {
            let mut stmt = self.conn.prepare(&format!(
                "SELECT * FROM timer_records WHERE 1=1{scope} ORDER BY date DESC"
            ))?;
            let rows = stmt.query_map(params_from_iter(args.iter()), timer_from_row)?;
            rows.collect()
        };
        query().unwrap_or_default()
    }

    pub fn timer_record(&self, id: i64) -> Option<TimerRecord> {
        self.conn
            .query_row(
                "SELECT * FROM timer_records WHERE id=?",
                [id],
                timer_from_row,
            )
            .optional()
            .ok()
            .flatten()
    }

    pub fn update_timer_record_title(&self, id: i64, title: &str) -> bool {
        self.conn
            .execute(
                "UPDATE timer_records SET title = ? WHERE id = ?",
                params![title, id],
            )
            .is_ok()
    }

    /// 계열·코어 마스터·계수와 계산 입력을 고친다 (`updateTimerRecordSeriesAndCore`).
    pub fn update_timer_record_series_and_core(&self, id: i64, r: &TimerRecordInput) -> bool {
        self.conn
            .execute(
                "UPDATE timer_records
                 SET series = ?, core_master = ?, coefficient = ?,
                     char_main = ?, char_sub = ?, base_main = ?, enchant_main = ?,
                     base_sub = ?, enchant_sub = ?, accuracy = ?
                 WHERE id = ?",
                params![
                    r.series,
                    r.core_master,
                    r.coefficient,
                    r.char_main,
                    r.char_sub,
                    r.base_main,
                    r.enchant_main,
                    r.base_sub,
                    r.enchant_sub,
                    r.accuracy,
                    id
                ],
            )
            .is_ok()
    }

    pub fn delete_timer_record(&self, id: i64) -> bool {
        self.conn
            .execute("DELETE FROM timer_records WHERE id = ?", [id])
            .is_ok()
    }

    // ---- 외치기 기록 (초 단위 Unix 시각) ----

    /// 외치기 한 줄 (`addShoutLog`). 24시간보다 오래된 기록을 지우고, 같은 발신자·내용이 5초 안에 있으면 넣지 않는다.
    /// `custom_timestamp`가 0이거나 없으면 지금 시각.
    pub fn add_shout_log(
        &self,
        sender: &str,
        message: &str,
        custom_timestamp: Option<i64>,
        kind: Option<&str>,
        now_ms: i64,
    ) -> bool {
        let now = custom_timestamp
            .filter(|t| *t != 0)
            .unwrap_or(now_ms.div_euclid(1000));
        let tx = || -> rusqlite::Result<()> {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute(
                "DELETE FROM shout_history WHERE timestamp < ?",
                [now - DAY_SEC],
            )?;
            let exists = tx
                .query_row(
                    "SELECT id FROM shout_history WHERE sender = ? AND message = ? AND ABS(timestamp - ?) <= 5",
                    params![sender, message, now],
                    |r| r.get::<_, i64>(0),
                )
                .optional()?
                .is_some();
            if !exists {
                tx.execute(
                    "INSERT INTO shout_history (timestamp, sender, message, shout_kind) VALUES (?, ?, ?, ?)",
                    params![now, sender, message, kind],
                )?;
            }
            tx.commit()
        };
        tx().is_ok()
    }

    pub fn has_shout_log(&self, timestamp: i64, sender: &str, message: &str) -> bool {
        self.conn
            .query_row(
                "SELECT id FROM shout_history WHERE sender = ? AND message = ? AND ABS(timestamp - ?) <= 5",
                params![sender, message, timestamp],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .ok()
            .flatten()
            .is_some()
    }

    /// 과거 로그 복원용: 5초 안에 같은 외치기가 없을 때만 넣는다. 넣었으면 true.
    pub fn add_shout_log_with_timestamp_if_absent(
        &self,
        timestamp: i64,
        sender: &str,
        message: &str,
    ) -> bool {
        if self.has_shout_log(timestamp, sender, message) {
            return false;
        }
        self.conn
            .execute(
                "INSERT INTO shout_history (timestamp, sender, message, shout_kind) VALUES (?, ?, ?, ?)",
                params![timestamp, sender, message, Option::<String>::None],
            )
            .is_ok()
    }

    /// 같은 발신자·내용이 남긴 기록에서 5초 안에 다시 나온 행을 지운다 (`deduplicateShoutHistory`).
    pub fn deduplicate_shout_history(&self) {
        let run = || -> rusqlite::Result<()> {
            let rows: Vec<(i64, i64, String, String)> = {
                let mut stmt = self.conn.prepare(
                    "SELECT id, timestamp, sender, message FROM shout_history
                     ORDER BY sender ASC, message ASC, timestamp ASC, id ASC",
                )?;
                stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                    .collect::<rusqlite::Result<_>>()?
            };
            let tx = self.conn.unchecked_transaction()?;
            let mut previous: Option<(&str, &str)> = None;
            let mut kept_at: Option<i64> = None;
            for (id, ts, sender, message) in &rows {
                if previous != Some((sender.as_str(), message.as_str())) {
                    previous = Some((sender, message));
                    kept_at = Some(*ts);
                    continue;
                }
                if kept_at.is_some_and(|k| ts - k <= 5) {
                    tx.execute("DELETE FROM shout_history WHERE id = ?", [id])?;
                } else {
                    kept_at = Some(*ts);
                }
            }
            tx.commit()
        };
        let _ = run();
    }

    /// 최근 `hours`시간 외치기 (`getShoutHistory`). 검색어가 있으면 내용·발신자에서 찾는다.
    pub fn shout_history(&self, hours: i64, query: &str, now_ms: i64) -> Vec<ShoutRow> {
        let since = now_ms.div_euclid(1000) - hours * 3600;
        let q = query.trim();
        let run = || -> rusqlite::Result<Vec<ShoutRow>> {
            if q.is_empty() {
                let mut stmt = self.conn.prepare(
                    "SELECT * FROM shout_history WHERE timestamp > ? ORDER BY timestamp DESC",
                )?;
                stmt.query_map([since], shout_from_row)?.collect()
            } else {
                let like = format!("%{q}%");
                let mut stmt = self.conn.prepare(
                    "SELECT * FROM shout_history WHERE timestamp > ? AND (message LIKE ? OR sender LIKE ?)
                     ORDER BY timestamp DESC",
                )?;
                stmt.query_map(params![since, like, like], shout_from_row)?
                    .collect()
            }
        };
        run().unwrap_or_default()
    }

    // ---- 지정 단어 알림 ----

    /// 단어 알림과 전후 대화를 함께 저장한다 (`addWordAlarmHistory`). 실패하면 -1.
    pub fn add_word_alarm_history(
        &self,
        keyword: &str,
        sender: &str,
        message: &str,
        context: &[ContextLine],
        now_ms: i64,
    ) -> i64 {
        let now = now_ms.div_euclid(1000);
        let run = || -> rusqlite::Result<i64> {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute(
                "DELETE FROM word_alarm_history WHERE alarm_timestamp < ?",
                [now - DAY_SEC],
            )?;
            tx.execute(
                "INSERT INTO word_alarm_history (alarm_timestamp, keyword, sender, message) VALUES (?, ?, ?, ?)",
                params![now, keyword, sender, message],
            )?;
            let id = tx.last_insert_rowid();
            for c in context {
                tx.execute(
                    "INSERT INTO word_alarm_chat_context (alarm_id, timestamp, sender, message, color) VALUES (?, ?, ?, ?, ?)",
                    params![id, c.timestamp_ms.div_euclid(1000), c.sender, c.message, c.color],
                )?;
            }
            tx.commit()?;
            Ok(id)
        };
        run().unwrap_or(-1)
    }

    /// 알림 뒤에 이어진 대화 한 줄을 덧붙인다. 알림이 없으면 false.
    pub fn add_word_alarm_context_line(
        &self,
        alarm_id: i64,
        timestamp_ms: i64,
        sender: &str,
        message: &str,
        color: &str,
    ) -> bool {
        let exists = self
            .conn
            .query_row(
                "SELECT id FROM word_alarm_history WHERE id = ?",
                [alarm_id],
                |r| r.get::<_, i64>(0),
            )
            .optional()
            .ok()
            .flatten()
            .is_some();
        exists
            && self
                .conn
                .execute(
                    "INSERT INTO word_alarm_chat_context (alarm_id, timestamp, sender, message, color) VALUES (?, ?, ?, ?, ?)",
                    params![alarm_id, timestamp_ms.div_euclid(1000), sender, message, color],
                )
                .is_ok()
    }

    pub fn word_alarm_history(&self, hours: i64, now_ms: i64) -> Vec<WordAlarmRow> {
        let since = now_ms.div_euclid(1000) - hours * 3600;
        let run = || -> rusqlite::Result<Vec<WordAlarmRow>> {
            let mut stmt = self.conn.prepare(
                "SELECT * FROM word_alarm_history WHERE alarm_timestamp > ? ORDER BY alarm_timestamp DESC",
            )?;
            stmt.query_map([since], |r| {
                Ok(WordAlarmRow {
                    id: r.get("id")?,
                    alarm_timestamp: r.get("alarm_timestamp")?,
                    keyword: r.get("keyword")?,
                    sender: r.get("sender")?,
                    message: r.get("message")?,
                })
            })?
            .collect()
        };
        run().unwrap_or_default()
    }

    pub fn word_alarm_context(&self, alarm_id: i64) -> Vec<WordAlarmContext> {
        let run = || -> rusqlite::Result<Vec<WordAlarmContext>> {
            let mut stmt = self.conn.prepare(
                "SELECT * FROM word_alarm_chat_context WHERE alarm_id = ? ORDER BY timestamp ASC",
            )?;
            stmt.query_map([alarm_id], |r| {
                Ok(WordAlarmContext {
                    id: r.get("id")?,
                    alarm_id: r.get("alarm_id")?,
                    timestamp: r.get("timestamp")?,
                    sender: r.get("sender")?,
                    message: r.get("message")?,
                    color: r.get("color")?,
                })
            })?
            .collect()
        };
        run().unwrap_or_default()
    }

    pub fn delete_word_alarm_history_item(&self, id: i64) -> bool {
        self.conn
            .execute("DELETE FROM word_alarm_history WHERE id = ?", [id])
            .is_ok()
    }

    pub fn clear_word_alarm_history(&self) -> bool {
        self.conn
            .execute("DELETE FROM word_alarm_history", [])
            .is_ok()
    }

    // ---- 사냥터 경로 ----

    /// 사냥터 목록 (열 순서 그대로: id, name, image_path, zoom, s, ox, oy, fx, fy, is_swap)
    pub fn hunting_grounds(&self) -> Vec<HuntingGroundRow> {
        let run = || -> rusqlite::Result<Vec<_>> {
            let mut stmt = self.conn.prepare("SELECT * FROM hunting_grounds")?;
            stmt.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                ))
            })?
            .collect()
        };
        run().unwrap_or_default()
    }

    /// 경로 점 목록 (x, y, 색). 색이 비어 있으면 None.
    pub fn hunting_path(&self, ground_id: &str) -> Vec<(i64, i64, Option<String>)> {
        let run = || -> rusqlite::Result<Vec<_>> {
            let mut stmt = self
                .conn
                .prepare("SELECT x, y, color FROM hunting_paths WHERE hunting_ground_id = ? ORDER BY seq ASC")?;
            stmt.query_map([ground_id], |r| {
                let color: Option<String> = r.get(2)?;
                Ok((r.get(0)?, r.get(1)?, color.filter(|c| !c.is_empty())))
            })?
            .collect()
        };
        run().unwrap_or_default()
    }

    /// 경로를 통째로 바꾼다. 빈 색은 NULL로 저장한다.
    pub fn save_hunting_path(&self, ground_id: &str, points: &[(i64, i64, Option<String>)]) {
        let run = || -> rusqlite::Result<()> {
            let tx = self.conn.unchecked_transaction()?;
            tx.execute(
                "DELETE FROM hunting_paths WHERE hunting_ground_id = ?",
                [ground_id],
            )?;
            for (seq, (x, y, color)) in points.iter().enumerate() {
                let color = color.as_deref().filter(|c| !c.is_empty());
                tx.execute(
                    "INSERT INTO hunting_paths (hunting_ground_id, seq, x, y, color) VALUES (?, ?, ?, ?, ?)",
                    params![ground_id, seq as i64, x, y, color],
                )?;
            }
            tx.commit()
        };
        let _ = run();
    }

    // ---- 정리 ----

    /// `cutoff_date`(YYYY-MM-DD, 로컬 날짜)보다 이전의 일지·숙제·활동과 관련 보조 기록을 지운다 (`cleanOldDiaryData`).
    pub fn clean_old_data(&self, cutoff_date: &str) {
        let run = || -> rusqlite::Result<()> {
            let tx = self.conn.unchecked_transaction()?;
            for table in [
                "homework_logs",
                "activity_logs",
                "diary_profile_days",
                "diary_legacy_homework_days",
                "diary_homework_snapshots",
                "diary_chat_activity_events",
                "diary_live_activity_events",
                "diary_deleted_sources",
            ] {
                tx.execute(
                    &format!("DELETE FROM {table} WHERE date < ?"),
                    [cutoff_date],
                )?;
            }
            tx.execute(
                "INSERT INTO diary_profile_meta(key,value) VALUES('activity_pruned_before',?)
                 ON CONFLICT(key) DO UPDATE SET value=MAX(value,excluded.value)",
                [cutoff_date],
            )?;
            tx.execute("DELETE FROM diaries WHERE date < ?", [cutoff_date])?;
            tx.commit()
        };
        let _ = run();
    }
}

/// 사냥터 한 줄 (id, name, image_path, zoom, s, ox, oy, fx, fy, is_swap).
pub type HuntingGroundRow = (String, String, String, f64, f64, f64, f64, f64, f64, i64);
