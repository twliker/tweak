//! 이전 프로필 기록 정리 (기존 `diaryArchivedProfiles.ts`·`diaryArchiveIpc.ts`).
//!
//! 기능 계약
//! - 지워졌거나 더 이상 없는 프로필이 남긴 일지·숙제·타이머·알람 기록만 보인다. 지금 쓰는 프로필과
//!   미배정 기록, 이미 정리한 프로필은 넣지 않는다. 이름이 없으면 `이전 프로필 N`.
//! - "무시하기"는 원본 행을 지우거나 고치지 않고 `diary_profile_meta`에 `unassigned-profile:{id}`를 남긴다.
//!   그러면 조회 범위 규칙([`DiaryDb::profile_predicate`])이 그 기록을 미배정으로 읽는다.
//!   지금 쓰는 프로필로 추측해 옮기지 않는다.

use rusqlite::{OptionalExtension, params};

use super::{DiaryDb, DiaryError, Result};

const PREFIX: &str = "unassigned-profile:";

#[derive(Clone, Debug, PartialEq)]
pub struct ArchivedProfile {
    pub id: String,
    pub name: String,
    pub record_count: i64,
    pub first_date: String,
    pub last_date: String,
}

fn valid_id(id: &str) -> bool {
    (1..=128).contains(&id.len())
        && id
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, b':' | b'_' | b'-'))
}

impl DiaryDb {
    fn is_live_profile(&self, id: &str) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT 1 FROM play_profiles WHERE id=? AND deleted_at IS NULL")?
            .query_row([id], |_| Ok(()))
            .optional()?
            .is_some())
    }

    fn is_reclassified(&self, id: &str) -> Result<bool> {
        Ok(self
            .conn
            .prepare_cached("SELECT 1 FROM diary_profile_meta WHERE key=?")?
            .query_row([format!("{PREFIX}{id}")], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// 정리할 이전 프로필 기록 (기존 `readArchivedDiaryProfiles`)
    pub fn archived_profiles(&self) -> Result<Vec<ArchivedProfile>> {
        let rows: Vec<(String, i64, String, String, Option<String>, bool)> = {
            let mut stmt = self.conn.prepare_cached(
                "SELECT r.profile_id,COUNT(*),MIN(r.date),MAX(r.date),p.name,
                   (p.id IS NOT NULL AND p.deleted_at IS NULL) AS live FROM (
                   SELECT profile_id,date FROM activity_logs UNION ALL SELECT profile_id,date FROM homework_logs
                   UNION ALL SELECT profile_id,date FROM timer_records
                   UNION ALL SELECT profile_id,date(timestamp/1000,'unixepoch','localtime') AS date FROM alarm_logs
                 ) r LEFT JOIN play_profiles p ON p.id=r.profile_id
                 WHERE r.profile_id IS NOT NULL GROUP BY r.profile_id ORDER BY MIN(r.date),r.profile_id",
            )?;
            stmt.query_map([], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get::<_, i64>(5)? != 0,
                ))
            })?
            .collect::<rusqlite::Result<_>>()?
        };
        let mut out = Vec::new();
        for (index, (id, count, first, last, name, live)) in rows.into_iter().enumerate() {
            if live || self.is_reclassified(&id)? {
                continue;
            }
            out.push(ArchivedProfile {
                id,
                name: name
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| format!("이전 프로필 {}", index + 1)),
                record_count: count,
                first_date: first,
                last_date: last,
            });
        }
        Ok(out)
    }

    /// 이전 프로필 기록을 미배정으로 옮기고 남은 목록을 돌려준다 (기존 `reclassifyArchivedDiaryProfile`).
    pub fn reclassify_archived_profile(
        &self,
        id: &str,
        now_ms: i64,
    ) -> Result<Vec<ArchivedProfile>> {
        if !valid_id(id) {
            return Err(DiaryError::Rejected(
                "정리할 이전 프로필을 다시 선택하세요.",
            ));
        }
        self.savepoint(|| {
            if self.is_live_profile(id)? {
                return Err(DiaryError::Rejected(
                    "사용 중인 프로필의 기록은 이 기능으로 옮길 수 없습니다.",
                ));
            }
            if !self.is_reclassified(id)? {
                if !self.archived_profiles()?.iter().any(|p| p.id == id) {
                    return Err(DiaryError::Rejected(
                        "정리할 이전 프로필 기록을 찾을 수 없습니다.",
                    ));
                }
                self.conn.execute(
                    "INSERT INTO diary_profile_meta(key,value) VALUES(?,?)
                     ON CONFLICT(key) DO UPDATE SET value=excluded.value",
                    params![
                        format!("{PREFIX}{id}"),
                        format!("{{\"reclassifiedAt\":{now_ms}}}")
                    ],
                )?;
            }
            self.archived_profiles()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diary::ProfileFilter;

    #[test]
    fn archived_profiles_move_to_unassigned() {
        let db = DiaryDb::create_in_memory().unwrap();
        db.conn
            .execute_batch(
                "INSERT INTO play_profiles(id,name,created_at,deleted_at) VALUES
                   ('live','본캐',1,NULL),('gone','부캐',1,5);
                 INSERT INTO diaries(date) VALUES('2026-11-01'),('2026-11-02'),('2026-11-03'),('2026-11-05');
                 INSERT INTO activity_logs(date,type,content,time,amount,source,profile_id) VALUES
                   ('2026-11-02','calc','판매','10:00:00',100,'manual','gone'),
                   ('2026-11-05','calc','판매','10:00:00',200,'manual','gone'),
                   ('2026-11-01','calc','판매','10:00:00',300,'manual','legacy-x'),
                   ('2026-11-03','calc','판매','10:00:00',400,'manual','live'),
                   ('2026-11-03','calc','판매','11:00:00',500,'manual',NULL);",
            )
            .unwrap();
        let list = db.archived_profiles().unwrap();
        assert_eq!(
            list.iter()
                .map(|p| (p.id.as_str(), p.name.as_str(), p.record_count))
                .collect::<Vec<_>>(),
            vec![("legacy-x", "이전 프로필 1", 1), ("gone", "부캐", 2)]
        );
        assert_eq!(
            (list[1].first_date.as_str(), list[1].last_date.as_str()),
            ("2026-11-02", "2026-11-05")
        );

        let unassigned_sum = |db: &DiaryDb| -> i64 {
            let (scope, _) = DiaryDb::profile_predicate(&ProfileFilter::Unassigned).unwrap();
            db.conn
                .query_row(
                    &format!("SELECT SUM(amount) FROM activity_logs WHERE 1=1{scope}"),
                    [],
                    |r| r.get(0),
                )
                .unwrap()
        };
        assert_eq!(unassigned_sum(&db), 500);

        let left = db.reclassify_archived_profile("gone", 9).unwrap();
        assert_eq!(left.len(), 1);
        assert_eq!(unassigned_sum(&db), 800);
        // 원본 행은 그대로다.
        let kept: i64 = db
            .conn
            .query_row(
                "SELECT COUNT(*) FROM activity_logs WHERE profile_id='gone'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(kept, 2);
        // 다시 해도 같다.
        assert_eq!(db.reclassify_archived_profile("gone", 10).unwrap().len(), 1);

        assert_eq!(
            db.reclassify_archived_profile("live", 9)
                .unwrap_err()
                .to_string(),
            "사용 중인 프로필의 기록은 이 기능으로 옮길 수 없습니다."
        );
        assert_eq!(
            db.reclassify_archived_profile("nobody", 9)
                .unwrap_err()
                .to_string(),
            "정리할 이전 프로필 기록을 찾을 수 없습니다."
        );
        assert_eq!(
            db.reclassify_archived_profile("bad id!", 9)
                .unwrap_err()
                .to_string(),
            "정리할 이전 프로필을 다시 선택하세요."
        );
    }
}
