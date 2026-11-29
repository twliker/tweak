//! 기능 계약 — 경험의 정수 교환 판정과 자동 교환 미감지 경고 (기존 `shared/experienceEssence.ts`)
//!
//! - 수동·자동 교환 모두 공통으로 남는 "경험치가 100억 감소" 줄만 교환으로 본다. 정확한 100억 배수만
//!   정수 개수로 바꾸고, 근사값이나 일반 음수 경험치는 교환이 아니다.
//! - 경고 누적은 마지막 교환 뒤 얻은 양수 경험치만 더한다. 교환을 보면 0으로 돌린다.
//! - 10억 여유를 두고 110억·210억·310억… 경계를 넘을 때 한 번만 경고한다. 한 번에 여러 경계를 넘어도 한 번.

pub const XP_PER_ESSENCE: i64 = 10_000_000_000;
pub const WARNING_BUFFER_XP: i64 = 1_000_000_000;
/// JS `Number.MAX_SAFE_INTEGER` (기존과 같은 상한)
const MAX_SAFE: i64 = 9_007_199_254_740_991;

pub fn exchange_count(amount: i64) -> i64 {
    if amount >= 0 || amount.unsigned_abs() > MAX_SAFE as u64 {
        return 0;
    }
    let loss = -amount;
    if loss < XP_PER_ESSENCE || loss % XP_PER_ESSENCE != 0 {
        return 0;
    }
    loss / XP_PER_ESSENCE
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WarningUpdate {
    pub accumulated_xp: i64,
    pub exchange_count: i64,
    pub should_alert: bool,
}

pub fn update_warning(current_xp: i64, amount: i64) -> WarningUpdate {
    let accumulated = if current_xp > 0 && current_xp <= MAX_SAFE {
        current_xp
    } else {
        0
    };
    let exchanged = exchange_count(amount);
    if exchanged > 0 {
        return WarningUpdate {
            accumulated_xp: 0,
            exchange_count: exchanged,
            should_alert: false,
        };
    }
    if amount <= 0 || amount > MAX_SAFE {
        return WarningUpdate {
            accumulated_xp: accumulated,
            exchange_count: 0,
            should_alert: false,
        };
    }
    let next = (accumulated + amount).min(MAX_SAFE);
    let tier = |xp: i64| (xp - WARNING_BUFFER_XP).max(0) / XP_PER_ESSENCE;
    WarningUpdate {
        accumulated_xp: next,
        exchange_count: 0,
        should_alert: tier(next) > tier(accumulated),
    }
}
