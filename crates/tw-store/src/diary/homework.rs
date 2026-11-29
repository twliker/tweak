//! 숙제 완료 기록 (기존 diaryDb.ts의 `addHomeworkLog`·`removeHomeworkLog`).
//!
//! - 현재 프로필의 같은 날·같은 숙제는 한 행이다. 이미 있으면 체크리스트 값으로 덮어쓴다
//!   (사용자 조작·실시간 감지가 과거 동기화보다 우선, 출처 `checklist`).
//! - 일일 숙제는 10점, 주간 숙제는 0점. 체크 해제는 같은 점수를 뺀다.

use rusqlite::{OptionalExtension, params};

use super::days::{POINTS_DAILY_HOMEWORK, POINTS_WEEKLY_HOMEWORK};
use super::{DiaryDb, Result};

/// 숙제 주기.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HomeworkKind {
    Daily,
    Weekly,
}

impl HomeworkKind {
    pub fn as_str(self) -> &'static str {
        match self {
            HomeworkKind::Daily => "daily",
            HomeworkKind::Weekly => "weekly",
        }
    }

    fn points(self) -> i64 {
        match self {
            HomeworkKind::Daily => POINTS_DAILY_HOMEWORK,
            HomeworkKind::Weekly => POINTS_WEEKLY_HOMEWORK,
        }
    }
}

impl DiaryDb {
    pub fn add_homework_log(
        &self,
        date: &str,
        content_id: &str,
        content_name: &str,
        category: &str,
        kind: HomeworkKind,
        completed_at: i64,
    ) -> Result<bool> {
        let profile = self.current_profile();
        self.savepoint(|| {
            self.ensure_diary_exists(date, profile.as_deref())?;
            let existing: Option<i64> = self
                .conn
                .prepare_cached("SELECT id FROM homework_logs WHERE date = ? AND content_id = ? AND profile_id IS ?")?
                .query_row(params![date, content_id, profile], |r| r.get(0))
                .optional()?;
            if let Some(id) = existing {
                self.conn
                    .prepare_cached(
                        "UPDATE homework_logs SET content_name = ?, category = ?, type = ?, completed_at = ?, source = 'checklist'
                         WHERE id = ?",
                    )?
                    .execute(params![content_name, category, kind.as_str(), completed_at, id])?;
                return Ok(());
            }
            self.conn
                .prepare_cached(
                    "INSERT INTO homework_logs (date, content_id, content_name, category, type, completed_at, source, profile_id)
                     VALUES (?, ?, ?, ?, ?, ?, 'checklist', ?)",
                )?
                .execute(params![date, content_id, content_name, category, kind.as_str(), completed_at, profile])?;
            self.add_score(date, kind.points(), profile.as_deref())
        })?;
        Ok(true)
    }

    pub fn remove_homework_log(&self, date: &str, content_id: &str) -> Result<bool> {
        let profile = self.current_profile();
        self.savepoint(|| {
            let existing: Option<String> = self
                .conn
                .prepare_cached("SELECT type FROM homework_logs WHERE date = ? AND content_id = ? AND profile_id IS ?")?
                .query_row(params![date, content_id, profile], |r| r.get(0))
                .optional()?;
            let Some(kind) = existing else { return Ok(()) };
            self.conn
                .prepare_cached("DELETE FROM homework_logs WHERE date = ? AND content_id = ? AND profile_id IS ?")?
                .execute(params![date, content_id, profile])?;
            let points = match kind.as_str() {
                "daily" => Some(POINTS_DAILY_HOMEWORK),
                "weekly" => Some(POINTS_WEEKLY_HOMEWORK),
                _ => None,
            };
            if let Some(points) = points {
                self.subtract_score(date, points, profile.as_deref())?;
            }
            Ok(())
        })?;
        Ok(true)
    }
}
