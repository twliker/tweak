//! 마정석 계산기 (기존 `magic-stone-calculator.html` 스크립트의 계산·표기).
//!
//! 기능 계약
//! - 금화 주머니 직접 입력과 마정석 네 등급의 개수로 금화 주머니 수를 더한다(하급 1·중급 10·상급 100·최상급 1,000개분).
//!   금화 주머니 하나는 50만 시드다. 칸 값은 `parseInt(...) || 0`(음수도 그대로 더한다, 기존과 같다).
//! - 모험 일지 기록 문구는 "💰 마정석 교환: <주머니 수>개 (<시드 요약>)", 금액은 주머니×50만. 금액이 0 이하면 기록하지 않는다.
//! - 어벤던로드 세션: 지역별 입장 횟수·누 조우·입장료와 등급별 순 획득, 전체 등급별 획득·뺏김, 입장료(미귀속 포함), 최종 수익.
//!   "입력란 자동 채우기"는 등급별 (획득−뺏김, 0 미만이면 0)을 칸에 넣는다(0이면 빈 칸).
//! - 회귀: `tw-store/tests/calc_pages_golden.rs`(기존 화면 스크립트를 돌린 결과와 비교).

use super::{js_number_string, locale};
use crate::trackers::abandoned::AbandonedState;

pub const SEED_PER_POUCH: f64 = 500_000.0;
pub const GRADES: [&str; 4] = ["하급", "중급", "상급", "최상급"];

/// 등급 그림 (`assets/items/magic_stone/` 아래)
pub fn grade_image(grade: &str) -> String {
    format!("assets/items/magic_stone/{grade}마정석.png")
}

const UNITS: [(f64, &str); 3] = [
    (1_000_000_000_000.0, "조"),
    (100_000_000.0, "억"),
    (10_000.0, "만"),
];

/// `formatSeedShort`: "+1억 5000만", "-3만", 만 미만이면 "+1,234".
pub fn seed_short(seed: f64) -> String {
    if seed == 0.0 {
        return "0".into();
    }
    let abs = seed.abs();
    let sign = if seed < 0.0 { "-" } else { "+" };
    let mut result = String::new();
    let mut rem = abs;
    for (value, label) in UNITS {
        if rem >= value {
            result.push_str(&format!(
                "{}{label} ",
                js_number_string((rem / value).floor())
            ));
            rem %= value;
        }
    }
    let result = result.trim();
    if result.is_empty() {
        format!("{sign}{}", locale(abs))
    } else {
        format!("{sign}{result}")
    }
}

/// `formatSeedAmount`(공통 화면 도구): "5억 3000만 시드", 만 미만이면 "1,234 시드".
pub fn seed_amount(seed: f64) -> String {
    if seed == 0.0 {
        return "0 시드".into();
    }
    if seed < 0.0 {
        return format!("-{}", seed_amount(seed.abs()));
    }
    let mut result = String::new();
    let mut remaining = seed;
    for (value, label) in UNITS {
        if remaining >= value {
            result.push_str(&format!(
                "{}{label} ",
                js_number_string((remaining / value).floor())
            ));
            remaining %= value;
        }
    }
    if result.is_empty() {
        result = locale(remaining);
    }
    format!("{} 시드", result.trim())
}

/// 칸 값 (`parseInt(value) || 0`)
pub fn count(text: &str) -> f64 {
    super::js_parse_int(text)
        .filter(|n| *n != 0.0)
        .unwrap_or(0.0)
}

/// 계산 결과
#[derive(Clone, Debug, PartialEq)]
pub struct Totals {
    pub pouches: f64,
    pub seed: f64,
}

impl Totals {
    /// 칸 값: 직접 입력, 하급, 중급, 상급, 최상급
    pub fn from_counts(direct: f64, stones: [f64; 4]) -> Self {
        let pouches =
            direct + stones[0] + stones[1] * 10.0 + stones[2] * 100.0 + stones[3] * 1000.0;
        Self {
            pouches,
            seed: pouches * SEED_PER_POUCH,
        }
    }
    pub fn pouches_text(&self) -> String {
        locale(self.pouches)
    }
    pub fn seed_text(&self) -> String {
        locale(self.seed)
    }
    pub fn seed_formatted(&self) -> String {
        seed_amount(self.seed)
    }
    /// 일지 기록 (문구, 금액). 기록할 수 없으면 `None`.
    pub fn diary_entry(&self) -> Option<(String, i64)> {
        const MAX_SAFE: f64 = 9_007_199_254_740_991.0;
        let amount = self.pouches * SEED_PER_POUCH;
        let safe = |n: f64| n.fract() == 0.0 && n.abs() <= MAX_SAFE;
        if !safe(self.pouches) || !safe(amount) || amount <= 0.0 {
            return None;
        }
        Some((
            format!(
                "💰 마정석 교환: {}개 ({})",
                locale(self.pouches),
                self.seed_formatted()
            ),
            amount as i64,
        ))
    }
}

fn net(gains: Option<&i64>, losses: Option<&i64>) -> i64 {
    gains.copied().unwrap_or(0) - losses.copied().unwrap_or(0)
}

/// "입력란 자동 채우기": 등급별 칸 글.
pub fn fill_from_session(state: &AbandonedState) -> [String; 4] {
    GRADES.map(|g| {
        let n = net(state.stone_gains.get(g), state.stone_losses.get(g)).max(0);
        if n == 0 { String::new() } else { n.to_string() }
    })
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionLine {
    pub region: String,
    /// "3회 (누 1회) | -1억"
    pub summary: String,
    /// (등급, 순 획득) — 0이 아닌 것만
    pub stones: Vec<(&'static str, i64)>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoneLine {
    pub grade: &'static str,
    pub gain: i64,
    pub loss: i64,
}

/// 세션 표시 (`updateSessionUI`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    /// 비었으면 "세션 데이터 없음"
    pub regions: Vec<RegionLine>,
    /// 누 조우 (0이면 숨김)
    pub nu: Option<String>,
    pub stones: Vec<StoneLine>,
    pub fee: String,
    pub profit: String,
    pub profit_positive: bool,
}

pub fn session(state: &AbandonedState) -> Session {
    let regions = state
        .region_details
        .0
        .iter()
        .map(|(region, rd)| RegionLine {
            region: region.clone(),
            summary: format!(
                "{}회{} | {}",
                rd.count,
                if rd.nu_encounters != 0 {
                    format!(" (누 {}회)", rd.nu_encounters)
                } else {
                    String::new()
                },
                seed_short(-(rd.total_fee as f64))
            ),
            stones: GRADES
                .iter()
                .map(|g| (*g, net(rd.stone_gains.get(g), rd.stone_losses.get(g))))
                .filter(|(_, n)| *n != 0)
                .collect(),
        })
        .collect();
    let stones = GRADES
        .iter()
        .map(|g| StoneLine {
            grade: g,
            gain: state.stone_gains.get(g).copied().unwrap_or(0),
            loss: state.stone_losses.get(g).copied().unwrap_or(0),
        })
        .filter(|s| s.gain != 0 || s.loss != 0)
        .collect();
    let fee = if state.unassigned_fee > 0 {
        format!(
            "{} (미귀속 {})",
            seed_short(-(state.total_fee as f64)),
            seed_short(-(state.unassigned_fee as f64))
        )
    } else {
        seed_short(-(state.total_fee as f64))
    };
    Session {
        regions,
        nu: (state.nu_encounters > 0).then(|| format!("누 조우 {}회", state.nu_encounters)),
        stones,
        fee,
        profit: seed_short(state.profit as f64),
        profit_positive: state.profit >= 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_totals() {
        assert_eq!(seed_short(0.0), "0");
        assert_eq!(seed_short(-150_000_000.0), "-1억 5000만");
        assert_eq!(seed_short(1234.0), "+1,234");
        assert_eq!(seed_amount(530_001_234.0), "5억 3000만 시드");
        assert_eq!(seed_amount(1234.0), "1,234 시드");
        let t = Totals::from_counts(count("2"), [count("1"), count("x"), count("3"), count("")]);
        assert_eq!(t.pouches, 303.0);
        assert_eq!(
            t.diary_entry(),
            Some((
                "💰 마정석 교환: 303개 (1억 5150만 시드)".into(),
                151_500_000
            ))
        );
        assert_eq!(Totals::from_counts(0.0, [0.0; 4]).diary_entry(), None);
    }
}
