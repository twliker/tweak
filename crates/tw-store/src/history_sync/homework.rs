//! 과거 로그의 숙제 완료를 모험일지 행으로 (기존 `chatLogSyncManager.ts`의 `collectRestoredHomeworkCycleProgress`·
//! `buildSyncedHomeworkLogs`·`parseHomeworkCycleStart`).
//!
//! 기능 계약
//! - 파일별·주기별·숙제별 집계를 장부의 복원 행(로그 날짜마다)으로 펼친다. 보이지 않는 숙제, 횟수·시각이 없는 값은 뺀다.
//! - 주기·숙제마다 파일 날짜 순으로 합쳐 최대 횟수에 처음 닿은 시각을 완료로 본다.
//!   장부가 있는 주기(프로필 모드의 지난 주기)는 장부만으로 판단한다(이번 집계는 이미 장부에 들어가 있다).
//! - 일지는 날짜·숙제마다 한 행이라 같은 날 두 주기의 완료가 나오면 더 늦은 완료만 남긴다.

use std::collections::{BTreeMap, HashMap};

use tw_core::homework_ledger::{CycleContribution, CycleLedger, fold_ledger, fold_progress};
use tw_core::local_time::{LocalOffset, to_local};

use super::analyzer::HomeworkDefs;
use super::model::CycleCount;
use crate::diary::{RestoredCycleRow, SyncedHomeworkLog};

/// 파일 하나의 주기별 숙제 집계와 로그 날짜.
pub struct FileCycles<'a> {
    pub date: &'a str,
    pub by_cycle: &'a BTreeMap<String, BTreeMap<String, CycleCount>>,
}

/// `daily:1700000000000` → 주기 시작 (기존 `parseHomeworkCycleStart`).
pub fn parse_cycle_start(cycle_key: &str) -> f64 {
    let rest = cycle_key.split_once(':').map_or(cycle_key, |(_, r)| r);
    rest.trim().parse::<f64>().unwrap_or(f64::NAN)
}

fn counted(defs: &HomeworkDefs, id: &str, c: &CycleCount) -> bool {
    defs.iter().any(|(k, d)| k == id && d.is_visible) && c.count > 0.0 && c.latest_timestamp > 0.0
}

/// 기존 `collectRestoredHomeworkCycleProgress`.
pub fn collect_restored(files: &[FileCycles], defs: &HomeworkDefs) -> Vec<RestoredCycleRow> {
    let mut out = Vec::new();
    for file in files {
        for (cycle_key, items) in file.by_cycle {
            for (id, c) in items {
                if !counted(defs, id, c) {
                    continue;
                }
                out.push(RestoredCycleRow {
                    item_id: id.clone(),
                    cycle_start: parse_cycle_start(cycle_key) as i64,
                    log_date: file.date.into(),
                    count: c.count as i64,
                    is_increment: c.is_increment,
                    occurred_at: c.latest_timestamp as i64,
                });
            }
        }
    }
    out
}

/// 기존 `buildSyncedHomeworkLogs`. `ledger`가 값을 주면 그 주기는 장부로 판단한다.
pub fn build_logs(
    files: &[FileCycles],
    defs: &HomeworkDefs,
    character_name: &str,
    character_id: &str,
    local: &dyn LocalOffset,
    ledger: &dyn Fn(&str, i64) -> Option<CycleLedger>,
) -> Vec<SyncedHomeworkLog> {
    let mut ordered: Vec<&FileCycles> = files.iter().collect();
    ordered.sort_by(|a, b| a.date.cmp(b.date));
    // 주기·숙제 → 기여 (처음 본 순서 유지)
    let mut groups: Vec<(String, String, Vec<CycleContribution>)> = Vec::new();
    let mut index: HashMap<(String, String), usize> = HashMap::new();
    for file in ordered {
        for (cycle_key, items) in file.by_cycle {
            for (id, c) in items {
                if !counted(defs, id, c) {
                    continue;
                }
                let key = (cycle_key.clone(), id.clone());
                let at = *index.entry(key).or_insert_with(|| {
                    groups.push((cycle_key.clone(), id.clone(), Vec::new()));
                    groups.len() - 1
                });
                groups[at].2.push(CycleContribution {
                    count: c.count as i64,
                    is_increment: c.is_increment,
                    occurred_at: c.latest_timestamp as i64,
                });
            }
        }
    }
    let mut completions: Vec<SyncedHomeworkLog> = Vec::new();
    let mut by_day: HashMap<(String, String), usize> = HashMap::new();
    for (cycle_key, id, contributions) in groups {
        let Some((_, def)) = defs.iter().find(|(k, _)| *k == id) else {
            continue;
        };
        let max = def.max_count as i64;
        let completed = match ledger(&id, parse_cycle_start(&cycle_key) as i64) {
            Some(recorded) => fold_ledger(&recorded, max).completed_at,
            None => fold_progress(0, &contributions, max).completed_at,
        };
        let Some(completed_at) = completed else {
            continue;
        };
        let entry = SyncedHomeworkLog {
            date: to_local(local, completed_at).date_key(),
            content_id: format!("{id}_{character_id}"),
            content_name: format!("[{character_name}] {}", def.name),
            category: def.category.clone(),
            kind: def
                .rule
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .into(),
            completed_at: completed_at as f64,
        };
        let day = (entry.date.clone(), entry.content_id.clone());
        match by_day.get(&day) {
            Some(&i) => {
                if completions[i].completed_at < entry.completed_at {
                    completions[i] = entry;
                }
            }
            None => {
                by_day.insert(day, completions.len());
                completions.push(entry);
            }
        }
    }
    completions
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::history_sync::analyzer::HomeworkDef;
    use serde_json::json;
    use tw_core::local_time::FixedOffset;

    fn def(name: &str, max: f64, visible: bool) -> HomeworkDef {
        HomeworkDef {
            rule: json!({"type": "weekly", "hour": 0, "dayOfWeek": 1}),
            cycle_key: "weekly:0".into(),
            max_count: max,
            name: name.into(),
            category: "주간".into(),
            is_visible: visible,
            replay_exclusions: None,
        }
    }

    #[test]
    fn completion_reaches_max_across_files() {
        let defs: HomeworkDefs = vec![
            ("a".into(), def("A", 2.0, true)),
            ("hidden".into(), def("H", 1.0, false)),
        ];
        // 2026-12-14 01:00 KST, 2026-12-15 02:00 KST
        let t1 = 1_797_177_600_000.0;
        let t2 = t1 + 25.0 * 3_600_000.0;
        let day1 = BTreeMap::from([(
            "weekly:1".to_string(),
            BTreeMap::from([
                (
                    "a".to_string(),
                    CycleCount {
                        count: 1.0,
                        is_increment: true,
                        latest_timestamp: t1,
                    },
                ),
                (
                    "hidden".to_string(),
                    CycleCount {
                        count: 1.0,
                        is_increment: true,
                        latest_timestamp: t1,
                    },
                ),
            ]),
        )]);
        let day2 = BTreeMap::from([(
            "weekly:1".to_string(),
            BTreeMap::from([(
                "a".to_string(),
                CycleCount {
                    count: 1.0,
                    is_increment: true,
                    latest_timestamp: t2,
                },
            )]),
        )]);
        let files = [
            FileCycles {
                date: "2026-12-15",
                by_cycle: &day2,
            },
            FileCycles {
                date: "2026-12-14",
                by_cycle: &day1,
            },
        ];
        let logs = build_logs(&files, &defs, "나", "p1", &FixedOffset::KST, &|_, _| None);
        assert_eq!(logs.len(), 1);
        assert_eq!(logs[0].content_id, "a_p1");
        assert_eq!(logs[0].content_name, "[나] A");
        assert_eq!(logs[0].completed_at, t2);
        assert_eq!(logs[0].date, "2026-12-15");
        assert_eq!(collect_restored(&files, &defs).len(), 2);
        assert_eq!(
            parse_cycle_start("daily:1700000000000"),
            1_700_000_000_000.0
        );
    }
}
