//! 엘소 포인트·금화 주머니 환산 SEED 버퍼와 복구 기록 (기존 diaryDb.ts의 `addElsoPoints`·`addGoldPouchSeed`·
//! `flushPendingElso`·`flushPendingGoldPouchSeed`·복구 journal).
//!
//! - 자주 들어오는 금액은 (날짜, 입력 때의 프로필·기기·세션)별로 메모리에 모았다가 한 번에 저장한다.
//!   저장 시점(기존 3초 디바운스)은 부르는 쪽이 정한다. 날짜 조회는 저장 전 금액도 합쳐 보여 준다.
//! - 저장은 먼저 복구 기록 파일(작업 ID 포함)을 쓰고 DB에 반영한 뒤 지운다. DB에는 작업 ID를 함께 남겨,
//!   비정상 종료 뒤 다시 열 때 같은 기록을 정확히 한 번만 반영한다. 깨진 복구 기록은 `.corrupt-<시각>`으로 옮긴다.
//! - 날짜별 한 행에 더한다. 여러 기기·세션이 합쳐지면 그 귀속 칸만 비운다. 금화 행을 처음 만들 때 점수 10점.

use std::fs;
use std::io::Write as _;
use std::path::PathBuf;

use rusqlite::OptionalExtension;
use serde_json::{Value, json};

use super::fees::{ELSO_DAILY_CONTENT, GOLD_POUCH_DAILY_CONTENT};
use super::{DiaryDb, DiaryError, RecordContext, Result};

const MAX_SAFE: i64 = 9_007_199_254_740_991;
const ELSO_JOURNAL: &str = "elso-recovery.json";
const GOLD_JOURNAL: &str = "gold-pouch-seed-recovery.json";

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PendingEntry {
    pub context: RecordContext,
    pub date: String,
    pub latest_time: String,
    pub total_amount: i64,
}

/// 넣은 순서를 지키는 대기 목록 (기존 JS `Map`).
#[derive(Default)]
pub(crate) struct PendingAmounts {
    pub elso: Vec<PendingEntry>,
    pub gold: Vec<PendingEntry>,
}

#[derive(Clone, Copy)]
enum Kind {
    Elso,
    Gold,
}

impl Kind {
    fn journal(self) -> &'static str {
        match self {
            Kind::Elso => ELSO_JOURNAL,
            Kind::Gold => GOLD_JOURNAL,
        }
    }
    fn operations_table(self) -> &'static str {
        match self {
            Kind::Elso => "elso_flush_operations",
            Kind::Gold => "gold_pouch_flush_operations",
        }
    }
    fn row(self) -> (&'static str, &'static str) {
        match self {
            Kind::Elso => ("elso", ELSO_DAILY_CONTENT),
            Kind::Gold => ("calc", GOLD_POUCH_DAILY_CONTENT),
        }
    }
}

struct Journal {
    operation_id: String,
    entries: Vec<PendingEntry>,
}

fn journal_json(j: &Journal, now_ms: i64) -> Value {
    json!({
        "schemaVersion": 2,
        "operationId": j.operation_id,
        "createdAt": now_ms,
        "entries": j.entries.iter().map(|e| json!({
            "profileId": e.context.profile_id, "deviceId": e.context.device_id, "sessionId": e.context.session_id,
            "date": e.date, "latestTime": e.latest_time, "totalAmount": e.total_amount,
        })).collect::<Vec<_>>(),
    })
}

/// 기존 `validate*RecoveryJournal`. 버전 1은 귀속을 추정하지 않고 비운다.
fn parse_journal(text: &str) -> std::result::Result<Journal, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let version = v["schemaVersion"].as_i64();
    let id = v["operationId"].as_str().unwrap_or_default();
    if !matches!(version, Some(1 | 2)) || id.chars().count() < 8 {
        return Err("복구 기록 메타데이터가 유효하지 않습니다.".into());
    }
    let entries = v["entries"].as_array().filter(|e| !e.is_empty());
    if !v["createdAt"].as_f64().is_some_and(f64::is_finite) || entries.is_none() {
        return Err("복구 기록 항목이 유효하지 않습니다.".into());
    }
    let date_ok = |d: &str| {
        d.len() == 10
            && d.bytes().enumerate().all(|(i, b)| {
                if i == 4 || i == 7 {
                    b == b'-'
                } else {
                    b.is_ascii_digit()
                }
            })
    };
    let owner = |e: &Value, key: &str| -> std::result::Result<Option<String>, String> {
        if version == Some(1) {
            return Ok(None);
        }
        match &e[key] {
            Value::Null => Ok(None),
            Value::String(s) if !s.is_empty() && s.encode_utf16().count() <= 200 => {
                Ok(Some(s.clone()))
            }
            _ => Err("복구 기록의 프로필 정보가 유효하지 않습니다.".into()),
        }
    };
    let mut out = Vec::new();
    for e in entries.unwrap() {
        let date = e["date"].as_str().filter(|d| date_ok(d));
        let time = e["latestTime"].as_str();
        let amount = e["totalAmount"]
            .as_i64()
            .filter(|n| *n > 0 && *n <= MAX_SAFE);
        let (Some(date), Some(time), Some(amount)) = (date, time, amount) else {
            return Err("복구 기록에 잘못된 항목이 있습니다.".into());
        };
        out.push(PendingEntry {
            context: RecordContext {
                profile_id: owner(e, "profileId")?,
                device_id: owner(e, "deviceId")?,
                session_id: owner(e, "sessionId")?,
            },
            date: date.into(),
            latest_time: time.into(),
            total_amount: amount,
        });
    }
    Ok(Journal {
        operation_id: id.into(),
        entries: out,
    })
}

impl DiaryDb {
    /// 실시간 엘소 포인트를 버퍼에 더한다. 0 이하·안전 정수 밖은 무시한다.
    pub fn add_elso_points(&self, date: &str, time: &str, points: i64) -> Result<()> {
        self.buffer(Kind::Elso, date, time, points)
    }

    /// 실시간 금화 주머니 환산 SEED를 버퍼에 더한다.
    pub fn add_gold_pouch_seed(&self, date: &str, time: &str, amount: i64) -> Result<()> {
        self.buffer(Kind::Gold, date, time, amount)
    }

    pub fn has_pending_elso(&self) -> bool {
        !self.pending.borrow().elso.is_empty() || self.journal_exists(Kind::Elso)
    }

    pub fn has_pending_gold_pouch(&self) -> bool {
        !self.pending.borrow().gold.is_empty() || self.journal_exists(Kind::Gold)
    }

    pub fn flush_pending_elso(&self, now_ms: i64) -> Result<bool> {
        self.flush(Kind::Elso, now_ms)
    }

    pub fn flush_pending_gold_pouch(&self, now_ms: i64) -> Result<bool> {
        self.flush(Kind::Gold, now_ms)
    }

    fn buffer(&self, kind: Kind, date: &str, time: &str, amount: i64) -> Result<()> {
        if amount <= 0 || amount > MAX_SAFE {
            return Ok(());
        }
        let context = self.record_context();
        // 쓰기 묶음 안(동기화 묶음·대기 이벤트)에서는 미루지 않고 같은 묶음에 바로 더한다.
        if !self.conn.is_autocommit() {
            let (row_type, content) = kind.row();
            return self.accumulate_daily_amount(
                row_type,
                content,
                &PendingEntry {
                    context,
                    date: date.into(),
                    latest_time: time.into(),
                    total_amount: amount,
                },
            );
        }
        let mut pending = self.pending.borrow_mut();
        let list = match kind {
            Kind::Elso => &mut pending.elso,
            Kind::Gold => &mut pending.gold,
        };
        let idx = match list
            .iter()
            .position(|e| e.date == date && e.context == context)
        {
            Some(i) => i,
            None => {
                list.push(PendingEntry {
                    context,
                    date: date.into(),
                    latest_time: time.into(),
                    total_amount: 0,
                });
                list.len() - 1
            }
        };
        let entry = &mut list[idx];
        if entry.total_amount + amount > MAX_SAFE {
            return Err(DiaryError::AmountOverflow);
        }
        entry.total_amount += amount;
        entry.latest_time = time.into();
        Ok(())
    }

    fn journal_path(&self, kind: Kind) -> Option<PathBuf> {
        self.recovery_dir.as_ref().map(|d| d.join(kind.journal()))
    }

    fn journal_exists(&self, kind: Kind) -> bool {
        self.journal_path(kind).is_some_and(|p| p.exists())
    }

    pub(crate) fn replay_journals(&self, now_ms: i64) -> Result<()> {
        self.replay(Kind::Elso, now_ms)?;
        self.replay(Kind::Gold, now_ms).map(|_| ())
    }

    /// 남은 복구 기록을 작업 ID 기준으로 정확히 한 번 반영한다.
    fn replay(&self, kind: Kind, now_ms: i64) -> Result<bool> {
        let Some(path) = self.journal_path(kind).filter(|p| p.exists()) else {
            return Ok(true);
        };
        let journal = match fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|t| parse_journal(&t))
        {
            Ok(j) => j,
            Err(_) => {
                let quarantine = PathBuf::from(format!("{}.corrupt-{now_ms}", path.display()));
                fs::rename(&path, quarantine)?;
                return Ok(true);
            }
        };
        self.apply(kind, &journal, now_ms)?;
        // 작업 ID가 DB에 있으므로 파일이 남아도 중복 반영되지 않는다.
        let _ = fs::remove_file(&path);
        Ok(true)
    }

    fn flush(&self, kind: Kind, now_ms: i64) -> Result<bool> {
        let has_pending = match kind {
            Kind::Elso => self.has_pending_elso(),
            Kind::Gold => self.has_pending_gold_pouch(),
        };
        if !self.conn.is_autocommit() && has_pending {
            return Err(DiaryError::PendingInTransaction);
        }
        self.replay(kind, now_ms)?;
        let entries: Vec<PendingEntry> = {
            let mut pending = self.pending.borrow_mut();
            let list = match kind {
                Kind::Elso => &mut pending.elso,
                Kind::Gold => &mut pending.gold,
            };
            std::mem::take(list)
        };
        let journal = Journal {
            operation_id: uuid::Uuid::new_v4().to_string(),
            entries: entries
                .iter()
                .filter(|e| e.total_amount > 0)
                .cloned()
                .collect(),
        };
        if journal.entries.is_empty() {
            return Ok(true);
        }
        if let Some(path) = self.journal_path(kind)
            && let Err(e) = write_journal(&path, &journal_json(&journal, now_ms))
        {
            // 복구 기록조차 못 쓰면 버퍼로 되돌린다.
            self.restore(kind, entries);
            return Err(e.into());
        }
        // 복구 기록을 쓴 뒤 실패하면 그 파일이 다음 실행의 원본이다.
        self.apply(kind, &journal, now_ms)?;
        if let Some(path) = self.journal_path(kind) {
            let _ = fs::remove_file(path);
        }
        Ok(true)
    }

    fn restore(&self, kind: Kind, entries: Vec<PendingEntry>) {
        let mut pending = self.pending.borrow_mut();
        let list = match kind {
            Kind::Elso => &mut pending.elso,
            Kind::Gold => &mut pending.gold,
        };
        for e in entries {
            match list
                .iter_mut()
                .find(|c| c.date == e.date && c.context == e.context)
            {
                Some(c) => {
                    c.total_amount += e.total_amount;
                    c.latest_time = e.latest_time;
                }
                None => list.push(e),
            }
        }
    }

    fn apply(&self, kind: Kind, journal: &Journal, now_ms: i64) -> Result<bool> {
        self.savepoint(|| {
            let inserted = self.conn.execute(
                &format!(
                    "INSERT OR IGNORE INTO {} (operation_id, committed_at) VALUES (?, ?)",
                    kind.operations_table()
                ),
                rusqlite::params![journal.operation_id, now_ms],
            )?;
            if inserted == 0 {
                return Ok(false);
            }
            let (row_type, content) = kind.row();
            for entry in &journal.entries {
                self.accumulate_daily_amount(row_type, content, entry)?;
            }
            Ok(true)
        })
    }

    /// 날짜별 누적 행에 입력 당시 프로필로 더한다 (기존 `accumulateDailyAmount`).
    pub(crate) fn accumulate_daily_amount(
        &self,
        row_type: &str,
        content: &str,
        entry: &PendingEntry,
    ) -> Result<()> {
        let c = &entry.context;
        self.ensure_diary_exists(&entry.date, c.profile_id.as_deref())?;
        let existing: Option<i64> = self
            .conn
            .prepare_cached(
                "SELECT id FROM activity_logs WHERE date=? AND type=? AND content=? AND profile_id IS ? ORDER BY id LIMIT 1",
            )?
            .query_row(
                rusqlite::params![entry.date, row_type, content, c.profile_id],
                |r| r.get(0),
            )
            .optional()?;
        match existing {
            Some(id) => {
                self.conn
                    .prepare_cached(
                        "UPDATE activity_logs SET amount=COALESCE(amount,0)+?,time=MAX(time,?),
                         record_device_id=CASE WHEN record_device_id IS ? THEN record_device_id ELSE NULL END,
                         record_session_id=CASE WHEN record_session_id IS ? THEN record_session_id ELSE NULL END WHERE id=?",
                    )?
                    .execute(rusqlite::params![
                        entry.total_amount,
                        entry.latest_time,
                        c.device_id,
                        c.session_id,
                        id
                    ])?;
            }
            None => {
                self.conn
                    .prepare_cached(
                        "INSERT INTO activity_logs(date,type,content,time,amount,source,profile_id,record_uuid,record_device_id,record_session_id)
                         VALUES(?,?,?,?,?,'automatic',?,?,?,?)",
                    )?
                    .execute(rusqlite::params![
                        entry.date,
                        row_type,
                        content,
                        entry.latest_time,
                        entry.total_amount,
                        c.profile_id,
                        uuid::Uuid::new_v4().to_string(),
                        c.device_id,
                        c.session_id
                    ])?;
                if row_type == "calc" {
                    self.add_score(
                        &entry.date,
                        super::days::POINTS_CALC_RECORD,
                        c.profile_id.as_deref(),
                    )?;
                }
            }
        }
        Ok(())
    }
}

/// 임시 파일에 쓰고 디스크에 내린 뒤 바꿔 넣는다.
fn write_journal(path: &std::path::Path, value: &Value) -> std::io::Result<()> {
    let temp = PathBuf::from(format!("{}.tmp", path.display()));
    {
        let mut f = fs::File::create(&temp)?;
        f.write_all(value.to_string().as_bytes())?;
        f.sync_all()?;
    }
    crate::atomic_rename::rename_with_retry(&temp, path)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::diary::ProfileFilter;

    fn temp_dir(name: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("tw-pending-{name}-{}-{nanos}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn leftover_journal_is_replayed_once() {
        let dir = temp_dir("replay");
        let journal = Journal {
            operation_id: "op-12345678".into(),
            entries: vec![PendingEntry {
                context: RecordContext::default(),
                date: "2026-11-29".into(),
                latest_time: "10:00:00".into(),
                total_amount: 7,
            }],
        };
        write_journal(&dir.join(ELSO_JOURNAL), &journal_json(&journal, 1)).unwrap();
        let db = DiaryDb::create_in_memory()
            .unwrap()
            .with_recovery_dir(&dir, 2)
            .unwrap();
        assert!(!dir.join(ELSO_JOURNAL).exists());
        // 같은 작업 ID를 다시 넣어도 한 번만 반영된다.
        write_journal(&dir.join(ELSO_JOURNAL), &journal_json(&journal, 1)).unwrap();
        db.replay_journals(3).unwrap();
        let day = db
            .diary_by_date("2026-11-29", None, &ProfileFilter::All)
            .unwrap();
        assert_eq!(day.activity_logs.len(), 1);
        assert_eq!(day.activity_logs[0].amount, 7);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn corrupt_journal_is_quarantined() {
        let dir = temp_dir("corrupt");
        fs::write(dir.join(GOLD_JOURNAL), "{").unwrap();
        let _db = DiaryDb::create_in_memory()
            .unwrap()
            .with_recovery_dir(&dir, 5)
            .unwrap();
        assert!(!dir.join(GOLD_JOURNAL).exists());
        assert!(dir.join(format!("{GOLD_JOURNAL}.corrupt-5")).exists());
        let _ = fs::remove_dir_all(dir);
    }
}
