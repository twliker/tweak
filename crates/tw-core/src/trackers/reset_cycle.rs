//! 기능 계약 — 숙제 초기화 주기 (기존 `shared/homeworkResetCycle.ts`)
//!
//! PC 시간대와 관계없이 게임의 한국 시각(UTC+9) 경계를 쓴다. 일간은 매일 `hour`시, 주간은 `day_of_week`
//! 요일(0=일요일) `hour`시에 바뀐다. 모든 시각은 Unix ms.

const KOREA_OFFSET_MS: i64 = 9 * 60 * 60 * 1000;
pub const DAY_MS: i64 = 86_400_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ResetRule {
    Daily { hour: u32 },
    Weekly { day_of_week: u32, hour: u32 },
}

pub fn cycle_start(rule: ResetRule, timestamp: i64) -> i64 {
    let at = timestamp + KOREA_OFFSET_MS;
    let day = at.div_euclid(DAY_MS);
    let hour = match rule {
        ResetRule::Daily { hour } | ResetRule::Weekly { hour, .. } => i64::from(hour),
    };
    let mut boundary = day * DAY_MS + hour * 3_600_000;
    match rule {
        ResetRule::Daily { .. } => {
            if at < boundary {
                boundary -= DAY_MS;
            }
        }
        ResetRule::Weekly { day_of_week, .. } => {
            // 1970-01-01은 목요일(4)
            let weekday = (day + 4).rem_euclid(7);
            let diff = (weekday - i64::from(day_of_week) + 7).rem_euclid(7);
            boundary -= diff * DAY_MS;
            if diff == 0 && at < boundary {
                boundary -= 7 * DAY_MS;
            }
        }
    }
    boundary - KOREA_OFFSET_MS
}

pub fn cycle_end(rule: ResetRule, timestamp: i64) -> i64 {
    let days = match rule {
        ResetRule::Daily { .. } => 1,
        ResetRule::Weekly { .. } => 7,
    };
    cycle_start(rule, timestamp) + days * DAY_MS
}
