//! 기능 계약 — 숙제 주기 장부 집계 (기존 `shared/homeworkCycleProgress.ts`)
//!
//! - 한 숙제의 한 리셋 주기에 들어온 진행 기록을 시각 순으로 접는다. 증분은 더하고 절대 횟수는 큰 쪽을 쓴다.
//!   완료 시각은 최대 횟수에 처음 닿은 기록의 시각이다.
//! - 장부 세 출처: 체크리스트 기준값(base), 주기가 지난 뒤 배정된 기록(events), 과거 로그 복원(restored).
//!   restored는 base·events와 같은 줄을 겹쳐 담을 수 있어 더하지 않는다.
//!   진행 = max(fold(base, events), fold(0, restored)). base가 이미 최대면 완료 시각은 비운다.

/// 진행 기록 하나 (채팅 로그 1건 또는 복원 파일 1개의 집계).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CycleContribution {
    pub count: i64,
    pub is_increment: bool,
    /// 원본 로그 시각(ms)
    pub occurred_at: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CycleProgress {
    pub count: i64,
    pub completed_at: Option<i64>,
}

/// 프로필·숙제·주기 하나의 장부.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CycleLedger {
    pub base: i64,
    pub events: Vec<CycleContribution>,
    pub restored: Vec<CycleContribution>,
}

/// 기존 `foldHomeworkCycleProgress`.
pub fn fold_progress(
    base: i64,
    contributions: &[CycleContribution],
    max_count: i64,
) -> CycleProgress {
    let max = max_count.max(1);
    let mut count = base.max(0);
    let mut completed_at = None;
    let mut ordered: Vec<(usize, &CycleContribution)> = contributions
        .iter()
        .enumerate()
        .filter(|(_, c)| c.count > 0 && c.occurred_at > 0)
        .collect();
    ordered.sort_by(|a, b| a.1.occurred_at.cmp(&b.1.occurred_at).then(a.0.cmp(&b.0)));
    for (_, c) in ordered {
        let previous = count;
        count = if c.is_increment {
            count + c.count
        } else {
            count.max(c.count)
        };
        if previous < max && count >= max && completed_at.is_none() {
            completed_at = Some(c.occurred_at);
        }
    }
    CycleProgress {
        count: count.min(max),
        completed_at,
    }
}

/// 기존 `foldHomeworkCycleLedger`.
pub fn fold_ledger(ledger: &CycleLedger, max_count: i64) -> CycleProgress {
    let max = max_count.max(1);
    if ledger.base.max(0) >= max {
        return CycleProgress {
            count: max,
            completed_at: None,
        };
    }
    let recorded = fold_progress(ledger.base, &ledger.events, max);
    let restored = fold_progress(0, &ledger.restored, max);
    let completed_at = match (recorded.completed_at, restored.completed_at) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    };
    CycleProgress {
        count: recorded.count.max(restored.count),
        completed_at,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(count: i64, inc: bool, at: i64) -> CycleContribution {
        CycleContribution {
            count,
            is_increment: inc,
            occurred_at: at,
        }
    }

    #[test]
    fn restored_is_not_added_to_events() {
        let ledger = CycleLedger {
            base: 1,
            events: vec![c(1, true, 30)],
            restored: vec![c(2, false, 20), c(1, true, 40)],
        };
        assert_eq!(
            fold_ledger(&ledger, 3),
            CycleProgress {
                count: 3,
                completed_at: Some(40)
            }
        );
        assert_eq!(
            fold_ledger(&ledger, 2),
            CycleProgress {
                count: 2,
                completed_at: Some(20)
            }
        );
    }

    #[test]
    fn full_base_has_no_completion_time() {
        let ledger = CycleLedger {
            base: 5,
            ..Default::default()
        };
        assert_eq!(fold_ledger(&ledger, 3).completed_at, None);
    }
}
