//! 활동 기록과 점수, 마정석 일합계 (기존 diaryDb.ts의 `addActivityLog*`·`removeActivityLog`·
//! `removeManualActivityLogById`·`addMagicStoneDaily`).
//!
//! - 보스 처치·계산 기록은 각각 10점. 지우면 같은 점수를 뺀다(0 아래로는 내려가지 않는다).
//! - 보스 처치는 같은 날 같은 내용이면 다시 넣지 않는다. 동기화용 넣기는 날짜·시각·내용이 같으면 넣지 않는다.
//! - 새 어벤던로드 입장료 문구를 자동으로 넣으면 그날 입장료 이중 집계를 다시 계산한다.
//! - 사용자가 지운 실시간 기록은 원본 위치로 삭제 표식을 남겨 재분석이 되살리지 않게 한다.
//! - 마정석은 프로필마다 하루에 등급별 한 행에 더한다.

use std::sync::LazyLock;

use regex::Regex;
use rusqlite::{OptionalExtension, params};

use super::days::{POINTS_BOSS_KILL, POINTS_CALC_RECORD};
use super::fees::is_canonical_fee;
use super::{DiaryDb, Result};

static MAGIC_STONE_GRADE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(최상급|상급|중급|하급)\s*마정석").unwrap());
static TRAILING_PAREN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r" \([^()]*\)$").unwrap());
static LEADING_ZEROS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^0+([0-9])").unwrap());

/// 원본 위치가 있는 행 (파일 ID, 줄 위치, 종류, 내용, 시각, 금액, 프로필).
type SourcedRow = (i64, i64, String, String, String, i64, Option<String>);

/// 쓸 수 있는 활동 종류.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ActivityKind {
    Boss,
    Calc,
    Memo,
    Loot,
    Homework,
}

impl ActivityKind {
    pub fn as_str(self) -> &'static str {
        match self {
            ActivityKind::Boss => "boss",
            ActivityKind::Calc => "calc",
            ActivityKind::Memo => "memo",
            ActivityKind::Loot => "loot",
            ActivityKind::Homework => "homework",
        }
    }

    pub fn parse(s: &str) -> Option<Self> {
        Some(match s {
            "boss" => ActivityKind::Boss,
            "calc" => ActivityKind::Calc,
            "memo" => ActivityKind::Memo,
            "loot" => ActivityKind::Loot,
            "homework" => ActivityKind::Homework,
            _ => return None,
        })
    }

    fn points(self) -> i64 {
        match self {
            ActivityKind::Boss => POINTS_BOSS_KILL,
            ActivityKind::Calc => POINTS_CALC_RECORD,
            _ => 0,
        }
    }
}

fn kind_points(kind: &str) -> i64 {
    ActivityKind::parse(kind).map_or(0, ActivityKind::points)
}

fn magic_stone_grade(content: &str) -> Option<&str> {
    MAGIC_STONE_GRADE
        .captures(content)
        .map(|c| c.get(1).unwrap().as_str())
}

/// 재분석이 같은 줄을 알아보는 서명 (기존 `chatActivitySignature`).
fn chat_activity_signature(kind: &str, content: &str, time: &str, amount: i64) -> String {
    let content = if kind == "calc" && content.starts_with("[자동] ") {
        TRAILING_PAREN.replace(content, "").into_owned()
    } else {
        content.to_string()
    };
    let time = LEADING_ZEROS.replace(time, "$1");
    serde_json::json!([kind, content, time, amount]).to_string()
}

impl DiaryDb {
    /// 현재 프로필에 같은 날 같은 내용이 있는지.
    pub fn is_activity_logged(&self, date: &str, content: &str) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT id FROM activity_logs WHERE date = ? AND content = ? AND profile_id IS ?",
            )?
            .query_row(params![date, content, self.current_profile()], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// 현재 프로필에 같은 날짜·시각·내용이 있는지 (동기화 중복 방지).
    pub fn has_activity_log(&self, date: &str, time: &str, content: &str) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached(
                "SELECT id FROM activity_logs WHERE date = ? AND time = ? AND content = ? AND profile_id IS ?",
            )?
            .query_row(params![date, time, content, self.current_profile()], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// 같은 날짜·시각·내용이 없을 때만 자동 기록을 넣는다. 넣었으면 `true`.
    pub fn add_activity_log_if_absent(
        &self,
        date: &str,
        time: &str,
        kind: ActivityKind,
        content: &str,
        amount: i64,
    ) -> Result<bool> {
        let profile = self.current_profile();
        self.savepoint(|| {
            self.ensure_diary_exists(date, profile.as_deref())?;
            if self.has_activity_log(date, time, content)? {
                return Ok(false);
            }
            self.conn
                .prepare_cached(
                    "INSERT INTO activity_logs (date, type, content, time, amount, source) VALUES (?, ?, ?, ?, ?, 'automatic')",
                )?
                .execute(params![date, kind.as_str(), content, time, amount])?;
            if matches!(kind, ActivityKind::Boss | ActivityKind::Calc) {
                self.add_score(date, kind.points(), profile.as_deref())?;
            }
            if kind == ActivityKind::Calc && is_canonical_fee(content) {
                self.reconcile_fees(Some(date))?;
            }
            Ok(true)
        })
    }

    /// 자동 감지 기록. 보스 처치가 이미 있으면 넣지 않고 `false`.
    pub fn add_activity_log(
        &self,
        date: &str,
        time: &str,
        kind: ActivityKind,
        content: &str,
        amount: i64,
    ) -> Result<bool> {
        Ok(self
            .add_activity_internal(date, time, kind, content, amount, "automatic")?
            .is_some())
    }

    /// 사용자가 직접 넣은 기록. 개별 삭제용 행 ID를 돌려준다.
    pub fn add_manual_activity_log(
        &self,
        date: &str,
        time: &str,
        kind: ActivityKind,
        content: &str,
        amount: i64,
    ) -> Result<Option<i64>> {
        self.add_activity_internal(date, time, kind, content, amount, "manual")
    }

    fn add_activity_internal(
        &self,
        date: &str,
        time: &str,
        kind: ActivityKind,
        content: &str,
        amount: i64,
        source: &str,
    ) -> Result<Option<i64>> {
        let profile = self.current_profile();
        self.savepoint(|| {
            self.ensure_diary_exists(date, profile.as_deref())?;
            if kind == ActivityKind::Boss && self.is_activity_logged(date, content)? {
                return Ok(None);
            }
            // 실시간 줄의 원본 위치(source_file_id/source_offset)는 로그 처리 묶음에서 채운다.
            self.conn
                .prepare_cached(
                    "INSERT INTO activity_logs (date, type, content, time, amount, source, source_file_id, source_offset)
                     VALUES (?, ?, ?, ?, ?, ?, NULL, NULL)",
                )?
                .execute(params![date, kind.as_str(), content, time, amount, source])?;
            let id = self.conn.last_insert_rowid();
            if source == "automatic" && kind == ActivityKind::Calc && is_canonical_fee(content) {
                self.reconcile_fees(Some(date))?;
            }
            if matches!(kind, ActivityKind::Boss | ActivityKind::Calc) {
                self.add_score(date, kind.points(), profile.as_deref())?;
            }
            Ok(Some(id))
        })
    }

    /// 수동 기록 한 건만 ID로 지운다.
    pub fn remove_manual_activity_log_by_id(&self, id: i64) -> Result<bool> {
        self.savepoint(|| {
            let existing: Option<(String, String, Option<String>)> = self
                .conn
                .prepare_cached("SELECT date,type,profile_id FROM activity_logs WHERE id = ? AND source = 'manual'")?
                .query_row([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
                .optional()?;
            let Some((date, kind, profile)) = existing else {
                return Ok(false);
            };
            let changed = self
                .conn
                .prepare_cached("DELETE FROM activity_logs WHERE id = ? AND source = 'manual'")?
                .execute([id])?;
            if changed != 1 {
                return Ok(false);
            }
            if matches!(kind.as_str(), "boss" | "calc") {
                self.subtract_score(&date, kind_points(&kind), profile.as_deref())?;
            }
            Ok(true)
        })
    }

    /// 현재 프로필의 같은 날·종류·내용 기록을 모두 지운다 (토글 해제). 지웠으면 `true`.
    pub fn remove_activity_log(&self, date: &str, kind: &str, content: &str) -> Result<bool> {
        let profile = self.current_profile();
        self.savepoint(|| {
            for table in ["diary_chat_activity_events", "diary_live_activity_events"] {
                self.conn
                    .prepare_cached(&format!(
                        "UPDATE {table} SET activity_id=0 WHERE activity_id IN
                         (SELECT id FROM activity_logs WHERE date=? AND type=? AND content=? AND profile_id IS ?)"
                    ))?
                    .execute(params![date, kind, content, profile])?;
            }
            let sourced: Vec<SourcedRow> = {
                let mut stmt = self.conn.prepare_cached(
                    "SELECT source_file_id,source_offset,type,content,time,amount,profile_id FROM activity_logs
                     WHERE date=? AND type=? AND content=? AND profile_id IS ? AND source_file_id IS NOT NULL",
                )?;
                stmt.query_map(params![date, kind, content, profile], |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get::<_, Option<i64>>(5)?.unwrap_or(0),
                        r.get(6)?,
                    ))
                })?
                .collect::<rusqlite::Result<_>>()?
            };
            for (file, offset, k, c, t, amount, owner) in sourced {
                self.conn
                    .prepare_cached("INSERT OR IGNORE INTO diary_deleted_sources VALUES(?,?,?,?,?)")?
                    .execute(params![
                        file,
                        offset,
                        chat_activity_signature(&k, &c, &t, amount),
                        owner,
                        date
                    ])?;
            }
            let removed = self
                .conn
                .prepare_cached(
                    "DELETE FROM activity_logs WHERE date = ? AND type = ? AND content = ? AND profile_id IS ?",
                )?
                .execute(params![date, kind, content, profile])? as i64;
            if removed > 0 && matches!(kind, "boss" | "calc") {
                self.subtract_score(date, kind_points(kind) * removed, profile.as_deref())?;
            }
            Ok(removed > 0)
        })
    }

    /// 마정석 등급별 일합계에 더한다.
    pub fn add_magic_stone_daily(
        &self,
        date: &str,
        time: &str,
        grade: &str,
        count: i64,
    ) -> Result<bool> {
        let ctx = self.record_context();
        let content = format!("[득템] [{grade} 마정석]");
        self.savepoint(|| {
            self.ensure_diary_exists(date, ctx.profile_id.as_deref())?;
            let existing = {
                let mut stmt = self.conn.prepare_cached(
                    "SELECT id, amount, content FROM activity_logs
                     WHERE date = ? AND type = 'loot' AND content LIKE '%마정석%' AND profile_id IS ? ORDER BY id ASC",
                )?;
                let rows = stmt.query_map(params![date, ctx.profile_id], |r| {
                    Ok((
                        r.get::<_, i64>(0)?,
                        r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                        r.get::<_, String>(2)?,
                    ))
                })?;
                let mut found = None;
                for row in rows {
                    let (id, amount, c) = row?;
                    if magic_stone_grade(&c) == Some(grade) {
                        found = Some((id, amount));
                        break;
                    }
                }
                found
            };
            match existing {
                Some((id, amount)) => {
                    self.conn
                        .prepare_cached(
                            "UPDATE activity_logs SET content=?,time=MAX(time,?),amount=?,
                             record_device_id=CASE WHEN record_device_id IS ? THEN record_device_id ELSE NULL END,
                             record_session_id=CASE WHEN record_session_id IS ? THEN record_session_id ELSE NULL END WHERE id=?",
                        )?
                        .execute(params![content, time, amount + count, ctx.device_id, ctx.session_id, id])?;
                }
                None => {
                    self.conn
                        .prepare_cached(
                            "INSERT INTO activity_logs (date, type, content, time, amount, source) VALUES (?, 'loot', ?, ?, ?, 'automatic')",
                        )?
                        .execute(params![date, content, time, count])?;
                }
            }
            Ok(true)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn grade_prefers_longest_leftmost() {
        assert_eq!(magic_stone_grade("[득템] [최상급 마정석]"), Some("최상급"));
        assert_eq!(magic_stone_grade("[득템] [상급마정석]"), Some("상급"));
        assert_eq!(magic_stone_grade("[득템] [마정석]"), None);
    }

    #[test]
    fn signature_matches_js() {
        assert_eq!(
            chat_activity_signature("calc", "[자동] 입장료 (-5 SEED)", "09:05:00", -5),
            r#"["calc","[자동] 입장료","9:05:00",-5]"#
        );
        assert_eq!(
            chat_activity_signature("loot", "[득템] [a]", "00:00:01", 1),
            r#"["loot","[득템] [a]","0:00:01",1]"#
        );
    }
}
