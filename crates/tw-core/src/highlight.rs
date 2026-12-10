//! 기능 계약 — 강조 표시 (기존 `ui-utils.ts`의 `highlightElement`)
//!
//! - 다른 곳(설정의 "기능별 상세 설정")에서 어떤 칸을 가리키면 그 칸의 테두리를 0.3초 간격으로 세 번 깜빡인 뒤(1.8초) 되돌린다.
//! - 0.3초 뒤 켜짐 → 0.6초 꺼짐 → 0.9초 켜짐 → 1.2초 꺼짐 → 1.5초 켜짐 → 1.8초 끝.

pub const STEP_MS: i64 = 300;
pub const STEPS: i64 = 6;

/// 시작하고 `elapsed_ms`가 지났을 때 켜져 있는지. 끝났으면 `None`.
pub fn lit(elapsed_ms: i64) -> Option<bool> {
    if !(0..STEP_MS * STEPS).contains(&elapsed_ms) {
        return None;
    }
    Some((elapsed_ms / STEP_MS) % 2 == 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blinks_three_times() {
        let lits: Vec<_> = (0..6).map(|i| lit(i * STEP_MS + 10)).collect();
        assert_eq!(
            lits,
            [false, true, false, true, false, true].map(Some).to_vec()
        );
        assert_eq!(lit(1_799), Some(true));
        assert_eq!(lit(1_800), None);
        assert_eq!(lit(-1), None);
    }
}
