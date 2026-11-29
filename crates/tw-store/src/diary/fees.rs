//! 기능 계약 — 구버전 입장료와 재복원 입장료의 이중 집계 보정 (기존 `diaryLegacyFees.ts`)
//!
//! - 날짜·초·음수 금액이 같은 구형 지불 원문과 새 입장료 문구만 1:1로 잇는다(`diary_fee_duplicates`).
//!   구형 행은 기기·세션이 없어야 하고, 원문 금액과 저장 금액이 맞아야 한다. 손상된 자료는 숨기지 않는다.
//! - 같은 소유자 쌍을 먼저 확정하고, 남은 구형 행은 소유자가 없거나 삭제된 경우만 살아 있는 프로필의 새 행과 잇는다.
//! - 원본 행은 지우지 않는다. 조회는 `diary_visible_activity_logs` view가 이 표로 구형 행을 가린다.
//! - DB를 열 때(전체)와 새 입장료를 넣을 때(그 날짜)만 다시 계산한다.

use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;

use super::{DiaryDb, Result};

pub const GOLD_POUCH_DAILY_CONTENT: &str = "[자동] 금화 주머니 환산";
pub const ELSO_DAILY_CONTENT: &str = "엘소 포인트 획득";

static CANONICAL_FEE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(
        r"^\[자동\] 어벤던로드 입장료 \(-([1-9][0-9]{0,2}(?:,[0-9]{3})+|[1-9][0-9]*) SEED\)$",
    )
    .unwrap()
});
static ORIGINAL_FEE: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^\[자동\] 입장료 ([0-9,조억만\s]+) Seed를 지불\s*하였습니다\.\s*\(-[0-9,조억만\s]+(?: SEED| 시드)?\)$")
        .unwrap()
});
static PAID_PART: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"([0-9]+)(조|억|만|$)").unwrap());

const MAX_SAFE: i128 = 9_007_199_254_740_991;

pub fn is_canonical_fee(content: &str) -> bool {
    CANONICAL_FEE.is_match(content)
}

/// 지불 원문의 정수·조/억/만 단위만 검증한다 (기존 `paidAmount`).
fn paid_amount(text: &str) -> Option<i64> {
    let value: String = text
        .chars()
        .filter(|c| *c != ',' && !c.is_whitespace())
        .collect();
    let (mut total, mut matched, mut previous) = (0i128, String::new(), i128::MAX);
    for part in PAID_PART.captures_iter(&value) {
        let unit: i128 = match &part[2] {
            "조" => 1_000_000_000_000,
            "억" => 100_000_000,
            "만" => 10_000,
            _ => 1,
        };
        if unit >= previous {
            return None;
        }
        previous = unit;
        matched.push_str(&part[0]);
        // 아주 긴 숫자는 안전 정수를 넘으므로 거부된다.
        let n: i128 = part[1].parse().unwrap_or(i128::MAX / 2);
        total = total.saturating_add(n.saturating_mul(unit));
    }
    (matched == value && total > 0 && total <= MAX_SAFE).then_some(total as i64)
}

/// JS `Number(text)`의 정수 부분만 흉내 낸다 (시각 칸 검사용).
fn js_time_part(text: &str) -> Option<i64> {
    let t = text.trim();
    if t.is_empty() {
        return Some(0);
    }
    if t.bytes().all(|b| b.is_ascii_digit()) {
        return t.parse().ok();
    }
    let f: f64 = t.parse().ok()?;
    (f.is_finite() && f.fract() == 0.0 && !t.contains(['i', 'n', 'N', 'I'])).then_some(f as i64)
}

/// (날짜, 시·분·초, 금액), 구형 행, 새 문구 행
type FeeGroup = ((String, [i64; 3], i64), Vec<FeeRow>, Vec<FeeRow>);

struct FeeRow {
    record_uuid: String,
    profile_id: Option<String>,
}

impl DiaryDb {
    /// 입장료 이중 집계 표를 다시 계산한다. `date`가 있으면 그날만 (기존 `reconcileDiaryFees`).
    pub(crate) fn reconcile_fees(&self, date: Option<&str>) -> Result<()> {
        let live: HashSet<String> = {
            let mut stmt = self
                .conn
                .prepare_cached("SELECT id FROM play_profiles WHERE deleted_at IS NULL")?;
            stmt.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        let sql = format!(
            "SELECT record_uuid,date,time,content,amount,profile_id,record_device_id,record_session_id FROM activity_logs
             WHERE type='calc' AND amount<0 AND source IN ('automatic','legacy-unknown') AND content LIKE '[자동] %입장료%'{} ORDER BY id",
            if date.is_some() { " AND date=?" } else { "" }
        );
        // 넣은 순서를 지키는 그룹 (날짜, 시·분·초, 금액)
        let mut groups: Vec<FeeGroup> = Vec::new();
        {
            let mut stmt = self.conn.prepare(&sql)?;
            let mut rows = match date {
                Some(d) => stmt.query([d])?,
                None => stmt.query([])?,
            };
            while let Some(r) = rows.next()? {
                let uuid: Option<String> = r.get(0)?;
                let day: String = r.get(1)?;
                let time: String = r.get(2)?;
                let content: String = r.get(3)?;
                let amount: i64 = r.get(4)?;
                let profile_id: Option<String> = r.get(5)?;
                let device: Option<String> = r.get(6)?;
                let session: Option<String> = r.get(7)?;
                let current = is_canonical_fee(&content);
                if current {
                    let caps = CANONICAL_FEE.captures(&content).unwrap();
                    if paid_amount(&caps[1]) != Some(-amount) {
                        continue;
                    }
                } else {
                    let Some(caps) = ORIGINAL_FEE.captures(&content) else {
                        continue;
                    };
                    if device.is_some()
                        || session.is_some()
                        || paid_amount(&caps[1]) != Some(-amount)
                    {
                        continue;
                    }
                }
                let parts: Vec<Option<i64>> = time.split(':').map(js_time_part).collect();
                if parts.len() != 3 {
                    continue;
                }
                let mut hms = [0i64; 3];
                let mut ok = true;
                for (i, p) in parts.iter().enumerate() {
                    match p {
                        Some(n) if *n >= 0 && *n < [24, 60, 60][i] => hms[i] = *n,
                        _ => ok = false,
                    }
                }
                if !ok {
                    continue;
                }
                let key = (day, hms, amount);
                let row = FeeRow {
                    record_uuid: uuid.unwrap_or_default(),
                    profile_id,
                };
                let idx = match groups.iter().position(|g| g.0 == key) {
                    Some(i) => i,
                    None => {
                        groups.push((key, Vec::new(), Vec::new()));
                        groups.len() - 1
                    }
                };
                if current {
                    groups[idx].2.push(row);
                } else {
                    groups[idx].1.push(row);
                }
            }
        }
        self.savepoint(|| {
            match date {
                Some(d) => self.conn.execute(
                    "DELETE FROM diary_fee_duplicates WHERE legacy_uuid IN (SELECT record_uuid FROM activity_logs WHERE date=?)",
                    [d],
                )?,
                None => self.conn.execute("DELETE FROM diary_fee_duplicates", [])?,
            };
            let mut insert = self
                .conn
                .prepare_cached("INSERT INTO diary_fee_duplicates VALUES(?,?)")?;
            for (_, old, mut current) in groups.drain(..) {
                let mut unmatched = Vec::new();
                for legacy in old {
                    match current.iter().position(|c| c.profile_id == legacy.profile_id) {
                        Some(i) => {
                            insert.execute([&legacy.record_uuid, &current[i].record_uuid])?;
                            current.remove(i);
                        }
                        None => unmatched.push(legacy),
                    }
                }
                for legacy in unmatched {
                    if legacy.profile_id.as_ref().is_some_and(|p| live.contains(p)) {
                        continue;
                    }
                    let Some(i) = current
                        .iter()
                        .position(|c| c.profile_id.as_ref().is_some_and(|p| live.contains(p)))
                    else {
                        continue;
                    };
                    insert.execute([&legacy.record_uuid, &current[i].record_uuid])?;
                    current.remove(i);
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paid_amount_units() {
        assert_eq!(paid_amount("1억 2,000만"), Some(120_000_000));
        assert_eq!(paid_amount("50,000"), Some(50_000));
        assert_eq!(paid_amount("2만 1억"), None);
        assert_eq!(paid_amount("0"), None);
        assert_eq!(paid_amount("12x"), None);
    }

    #[test]
    fn canonical_fee_pattern() {
        assert!(is_canonical_fee(
            "[자동] 어벤던로드 입장료 (-1,000,000 SEED)"
        ));
        assert!(!is_canonical_fee("[자동] 어벤던로드 입장료 (-01 SEED)"));
    }
}
