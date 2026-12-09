//! 분 단위 알림의 시계 (기존 `minuteAlignedScheduler.ts`).
//!
//! 기능 계약
//! - 자주(1초쯤마다) 불러도 분이 바뀌었을 때만 한 번 "지금 분"을 돌려준다. 같은 분이나 시계가 거꾸로 가면 아무것도 없다.
//! - 앞선 검사와 이번 검사 사이에 통째로 지나간 분(지금 분 제외, 최근 24시간까지)은 "놓친 분"으로 따로 돌려준다.
//!   앱이 절전 등으로 멈췄던 동안의 알림을 울리지 않고 기록만 하는 데 쓴다. 처음 검사에는 놓친 분이 없다.
//! - 분마다 한 번만 돌려주므로 쓰는 쪽은 같은 분에 같은 알림을 두 번 울리지 않는다.
//! - 회귀: 이 파일의 테스트, `custom_alert`·`field_boss` 테스트.

use crate::local_time::LocalDateTime;

pub const MINUTE_MS: i64 = 60_000;
/// 놓친 분을 돌아보는 길이
pub const LOOKBACK_MINUTES: i64 = 24 * 60;

/// 이번 검사에서 볼 분들
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Minutes {
    /// 놓친 분의 시작 (UTC ms, 오래된 순)
    pub missed: Vec<i64>,
    /// 지금 (UTC ms)
    pub now: i64,
}

#[derive(Debug, Default)]
pub struct MinuteClock {
    last_minute: Option<i64>,
}

impl MinuteClock {
    pub fn tick(&mut self, now_ms: i64) -> Option<Minutes> {
        let minute = now_ms.div_euclid(MINUTE_MS);
        let last = self.last_minute;
        if last.is_some_and(|l| minute <= l) {
            return None;
        }
        self.last_minute = Some(minute);
        let missed = match last {
            Some(l) => ((l + 1).max(minute - LOOKBACK_MINUTES)..minute)
                .map(|m| m * MINUTE_MS)
                .collect(),
            None => Vec::new(),
        };
        Some(Minutes {
            missed,
            now: now_ms,
        })
    }
}

/// `YYYY-MM-DD HH:mm`
pub fn minute_key(t: &LocalDateTime) -> String {
    format!(
        "{:04}-{:02}-{:02} {:02}:{:02}",
        t.year, t.month, t.day, t.hour, t.minute
    )
}

/// `HH:mm`
pub fn hhmm(t: &LocalDateTime) -> String {
    format!("{:02}:{:02}", t.hour, t.minute)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_once_per_minute_and_lists_skipped_minutes() {
        let mut c = MinuteClock::default();
        let base = 1_000 * MINUTE_MS;
        assert_eq!(
            c.tick(base + 5),
            Some(Minutes {
                missed: vec![],
                now: base + 5
            })
        );
        assert_eq!(c.tick(base + 59_000), None);
        assert_eq!(c.tick(base - 1), None);
        assert_eq!(c.tick(base + MINUTE_MS).unwrap().missed, Vec::<i64>::new());
        let t = c.tick(base + 4 * MINUTE_MS + 10).unwrap();
        assert_eq!(t.missed, vec![base + 2 * MINUTE_MS, base + 3 * MINUTE_MS]);
        let t = c.tick(base + 4 * MINUTE_MS + 3 * 86_400_000).unwrap();
        assert_eq!(t.missed.len() as i64, LOOKBACK_MINUTES);
    }
}
