//! 등록 아이템 획득 데스크톱 알림 묶기 (기존 `desktopNotification.showSupportedDesktopNotification`의 `lootBatches`).
//!
//! 기능 계약
//! - 같은 아이템을 짧게 연달아 얻으면 처음 얻은 때부터 750ms 동안 개수를 더해 알림 하나("이름 × 개수")로 띄운다.
//! - 개수가 양의 정수가 아니면 묶지 않고 받은 문구를 바로 띄운다.
//! - 다른 아이템끼리는 묶지 않는다. 기록·게임 경고·소리는 이 묶음과 상관없다(데스크톱 알림만 묶는다).

/// 묶는 시간 (ms)
pub const WINDOW_MS: i64 = 750;
/// 알림 제목
pub const TITLE: &str = "아이템 획득 알림";

#[derive(Debug, Default)]
pub struct LootNotices {
    /// (아이템 이름, 개수, 띄울 시각)
    batches: Vec<(String, u64, i64)>,
}

impl LootNotices {
    /// 획득 하나. 바로 띄울 본문이 있으면 돌려준다.
    pub fn push(&mut self, message: &str, item: &str, count: f64, now_ms: i64) -> Option<String> {
        let valid = count.is_finite()
            && count >= 1.0
            && count.fract() == 0.0
            && count <= 9_007_199_254_740_991.0;
        if !valid {
            return Some(message.to_string());
        }
        let count = count as u64;
        match self.batches.iter_mut().find(|b| b.0 == item) {
            Some(batch) => batch.1 += count,
            None => self
                .batches
                .push((item.to_string(), count, now_ms + WINDOW_MS)),
        }
        None
    }

    /// 시간이 된 묶음의 본문 (얻은 순서대로).
    pub fn due(&mut self, now_ms: i64) -> Vec<String> {
        let mut out = Vec::new();
        self.batches.retain(|(name, count, at)| {
            if *at <= now_ms {
                out.push(format!("{name} × {}", group(*count)));
                false
            } else {
                true
            }
        });
        out
    }
}

/// 세 자리마다 쉼표 (`toLocaleString`)
fn group(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_item_within_window_becomes_one_notice() {
        let mut n = LootNotices::default();
        assert_eq!(n.push("a 획득", "엘리시온", 1.0, 0), None);
        assert_eq!(n.push("a 획득", "엘리시온", 2.0, 300), None);
        assert_eq!(n.push("b 획득", "루비", 1500.0, 400), None);
        assert!(n.due(749).is_empty());
        assert_eq!(n.due(750), vec!["엘리시온 × 3".to_string()]);
        assert_eq!(n.due(1150), vec!["루비 × 1,500".to_string()]);
        // 띄운 뒤 다시 얻으면 새 묶음
        assert_eq!(n.push("a", "엘리시온", 1.0, 2000), None);
        assert_eq!(n.due(2750), vec!["엘리시온 × 1".to_string()]);
    }

    #[test]
    fn bad_count_is_shown_right_away() {
        let mut n = LootNotices::default();
        assert_eq!(n.push("문구", "x", 0.0, 0).as_deref(), Some("문구"));
        assert_eq!(n.push("문구", "x", 1.5, 0).as_deref(), Some("문구"));
        assert_eq!(n.push("문구", "x", f64::NAN, 0).as_deref(), Some("문구"));
        assert!(n.due(10_000).is_empty());
    }

    #[test]
    fn groups_thousands() {
        assert_eq!(group(1), "1");
        assert_eq!(group(1000), "1,000");
        assert_eq!(group(1234567), "1,234,567");
    }
}
