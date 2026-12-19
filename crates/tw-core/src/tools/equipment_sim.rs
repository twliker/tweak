//! 장비 강화·인챈트·인크립트 기댓값 계산기 (기존 `shared/equipmentSimulator.ts`와 `renderer/equipment-simulator.ts`).
//!
//! 계산은 기존과 같은 순서의 실수 연산(마르코프 흡수 연쇄 역행렬, 축복치 누적 기하분포, 인크립트 생존 확률)으로 한다.
//! 입력 칸은 기존 화면과 같은 규칙으로 값을 정리한다([`EnhanceForm`], [`EnchantForm`], [`IncryptForm`]).
//! 기존 모듈의 무작위 진행(`run*Simulation`)은 화면에서 쓰지 않아 옮기지 않았다.

use super::{js_number_string, js_number_text, sanitize_number};
use crate::xp_display::{js_locale_digits, js_to_fixed};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Currency {
    Seed,
    Elso,
}

impl Currency {
    pub fn key(self) -> &'static str {
        match self {
            Currency::Seed => "seed",
            Currency::Elso => "elso",
        }
    }
    /// 고르기 글
    pub fn option_label(self) -> &'static str {
        match self {
            Currency::Seed => "SEED (시드)",
            Currency::Elso => "엘소 (귀속재화)",
        }
    }
    /// "1회 수수료 (…)" 글
    pub fn fee_label(self) -> String {
        format!(
            "1회 수수료 ({})",
            match self {
                Currency::Seed => "SEED",
                Currency::Elso => "엘소",
            }
        )
    }
}

// ---------------------------------------------------------------------------
// 숫자 표기
// ---------------------------------------------------------------------------

/// `toLocaleString(undefined, {minimumFractionDigits: d, maximumFractionDigits: d})`
pub fn fmt(v: f64, d: usize) -> String {
    let text = js_locale_digits(v, d);
    if d == 0 || !v.is_finite() {
        return text;
    }
    match text.split_once('.') {
        Some((int, frac)) => format!("{int}.{frac:0<d$}"),
        None => format!("{text}.{}", "0".repeat(d)),
    }
}

fn unit_text(v: f64, unit: &str) -> String {
    if v >= 1e8 {
        let eok = (v / 1e8).floor();
        let man = ((v % 1e8) / 1e4).floor();
        if man > 0.0 {
            format!("{}억 {}만 {unit}", fmt(eok, 0), fmt(man, 0))
        } else {
            format!("{}억 {unit}", fmt(eok, 0))
        }
    } else if v >= 1e4 {
        format!("{}만 {unit}", fmt((v / 1e4).floor(), 0))
    } else {
        format!("{} {unit}", fmt(v, 0))
    }
}

/// 시드 표기 (`formatSeed`)
pub fn format_seed(v: f64) -> String {
    unit_text(v, "SEED")
}

/// 엘소 표기 (`formatElso`)
pub fn format_elso(v: f64) -> String {
    unit_text(v, "엘소")
}

pub fn format_fee(c: Currency, v: f64) -> String {
    match c {
        Currency::Seed => format_seed(v),
        Currency::Elso => format_elso(v),
    }
}

fn pct(v: f64, d: usize) -> String {
    js_to_fixed(v * 100.0, d)
}

// ---------------------------------------------------------------------------
// 행렬
// ---------------------------------------------------------------------------

/// 가우스-조던 역행렬 (특이행렬이면 `None`)
pub fn invert_matrix(m: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = m.len();
    let mut a: Vec<Vec<f64>> = m.to_vec();
    let mut inv: Vec<Vec<f64>> = (0..n)
        .map(|i| (0..n).map(|j| if i == j { 1.0 } else { 0.0 }).collect())
        .collect();
    for i in 0..n {
        let mut pivot = a[i][i];
        let mut pivot_row = i;
        for (r, row) in a.iter().enumerate().skip(i + 1) {
            if row[i].abs() > pivot.abs() {
                pivot = row[i];
                pivot_row = r;
            }
        }
        if pivot.abs() < 1e-15 {
            return None;
        }
        if pivot_row != i {
            a.swap(i, pivot_row);
            inv.swap(i, pivot_row);
        }
        let denom = a[i][i];
        for c in 0..n {
            a[i][c] /= denom;
            inv[i][c] /= denom;
        }
        for r in 0..n {
            if r != i {
                let factor = a[r][i];
                for c in 0..n {
                    a[r][c] -= factor * a[i][c];
                    inv[r][c] -= factor * inv[i][c];
                }
            }
        }
    }
    Some(inv)
}

// ---------------------------------------------------------------------------
// 1. 장비 강화
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Penalty {
    None,
    Minus(usize),
    Reset,
}

#[derive(Clone, Copy, Debug)]
pub struct EnhanceRate {
    pub success: f64,
    pub penalty_rate: f64,
    pub penalty: Penalty,
}

const fn er(success: f64, penalty_rate: f64, penalty: Penalty) -> EnhanceRate {
    EnhanceRate {
        success,
        penalty_rate,
        penalty,
    }
}

pub static ENHANCE_RATES: [EnhanceRate; 20] = [
    er(1.0, 0.0, Penalty::None),
    er(0.7, 0.0, Penalty::None),
    er(0.5, 0.0, Penalty::None),
    er(0.3, 0.0, Penalty::None),
    er(0.2, 0.0, Penalty::None),
    er(0.1, 0.0, Penalty::None),
    er(0.07, 0.0, Penalty::None),
    er(0.07, 1.0, Penalty::Minus(1)),
    er(0.05, 1.0, Penalty::Minus(2)),
    er(0.05, 1.0, Penalty::Minus(3)),
    er(0.05, 1.0, Penalty::Reset),
    er(0.0001, 0.0, Penalty::None),
    er(0.0001, 0.0, Penalty::None),
    er(0.00009, 0.0, Penalty::None),
    er(0.00008, 0.0, Penalty::None),
    er(0.00007, 0.0, Penalty::None),
    er(0.00006, 0.0, Penalty::None),
    er(0.00005, 0.0, Penalty::None),
    er(0.00004, 0.0, Penalty::None),
    er(0.00003, 0.0, Penalty::None),
];

/// 노패널티 강화권 확률 (값 글, 확률, 고르기 글)
pub const NO_PENALTY_RATES: [(&str, f64, &str); 4] = [
    ("1.0", 1.0, "100% 노패널티 강화권"),
    ("0.10", 0.10, "10% 노패널티 강화권"),
    ("0.05", 0.05, "5% 노패널티 강화권"),
    ("0.0001", 0.0001, "0.01% 노패널티 강화권"),
];

#[derive(Clone, Debug)]
pub struct EnhanceOptions {
    pub start: f64,
    pub target: f64,
    pub lucky: f64,
    pub talisman: f64,
    pub no_penalty: bool,
    pub no_penalty_rate: f64,
    pub currency: Currency,
    pub cost_per_stage: [f64; 20],
    pub stone_price: f64,
    pub talisman_price: f64,
    pub scroll_price: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct StageStat {
    pub stage: usize,
    pub success_rate: f64,
    pub penalty_rate: f64,
    pub step_attempts: f64,
    pub step_fee: f64,
    pub step_item: f64,
    pub cumulative_attempts: f64,
    pub cumulative_fee: f64,
    pub cumulative_item: f64,
    pub visits: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnhanceExpectation {
    pub start: usize,
    pub target: usize,
    pub attempts: f64,
    pub drops: f64,
    pub lucky: f64,
    pub talismans: f64,
    pub currency: Currency,
    pub fee: f64,
    pub item: f64,
    pub stages: Vec<StageStat>,
}

struct Chain {
    q: Vec<Vec<f64>>,
    stones: Vec<f64>,
    talismans: Vec<f64>,
    drop: Vec<f64>,
    rates: Vec<(f64, f64)>,
}

fn clamp_stage(v: f64) -> usize {
    v.trunc().clamp(0.0, 20.0) as usize
}

fn build_chain(o: &EnhanceOptions, n: usize) -> Chain {
    let mut c = Chain {
        q: vec![vec![0.0; n]; n],
        stones: vec![0.0; n],
        talismans: vec![0.0; n],
        drop: vec![0.0; n],
        rates: Vec::with_capacity(n),
    };
    for s in 0..n {
        let rate = ENHANCE_RATES[s.min(19)];
        let p_succ = if o.no_penalty {
            o.no_penalty_rate
        } else {
            let stones = o.lucky.clamp(0.0, 5.0);
            c.stones[s] = stones;
            (rate.success + stones * 0.01).min(1.0)
        };
        let mut penalty_rate = 0.0;
        if !o.no_penalty && rate.penalty != Penalty::None {
            let t = o.talisman.clamp(0.0, 5.0);
            c.talismans[s] = t;
            penalty_rate = (rate.penalty_rate - t * 0.1).max(0.0);
        }
        let p_fail = 1.0 - p_succ;
        let p_drop = p_fail * penalty_rate;
        let p_stay = p_fail * (1.0 - penalty_rate);
        c.drop[s] = p_drop;
        if s + 1 < n {
            c.q[s][s + 1] += p_succ;
        }
        c.q[s][s] += p_stay;
        if p_drop > 0.0 {
            let dest = match rate.penalty {
                Penalty::None => s,
                Penalty::Minus(k) => s.saturating_sub(k),
                Penalty::Reset => 0,
            };
            if dest < n {
                c.q[s][dest] += p_drop;
            }
        }
        c.rates.push((p_succ, penalty_rate));
    }
    c
}

fn fundamental(q: &[Vec<f64>]) -> Option<Vec<Vec<f64>>> {
    let n = q.len();
    let m: Vec<Vec<f64>> = (0..n)
        .map(|r| {
            (0..n)
                .map(|c| if r == c { 1.0 - q[r][c] } else { -q[r][c] })
                .collect()
        })
        .collect();
    invert_matrix(&m)
}

/// (시도, 행운석, 부적, 수수료)
fn solve(o: &EnhanceOptions, start: usize, target: usize) -> (f64, f64, f64, f64) {
    // 이미 지난 구간 (기존은 여기서 예외가 나 화면이 멈췄다)
    if start >= target {
        return (0.0, 0.0, 0.0, 0.0);
    }
    let c = build_chain(o, target);
    let Some(inv) = fundamental(&c.q) else {
        return (0.0, 0.0, 0.0, 0.0);
    };
    let (mut att, mut stn, mut tlm, mut fee) = (0.0, 0.0, 0.0, 0.0);
    for st in 0..target {
        let v = inv[start][st];
        att += v;
        stn += v * c.stones[st];
        tlm += v * c.talismans[st];
        fee += v * o.cost_per_stage[st];
    }
    (att, stn, tlm, fee)
}

impl EnhanceOptions {
    fn item(&self, stones: f64, talismans: f64, attempts: f64) -> f64 {
        stones * self.stone_price + talismans * self.talisman_price + attempts * self.scroll_price
    }
}

/// 마르코프 흡수 연쇄 기댓값 (`calculateEnhanceExpectation`)
pub fn enhance_expectation(o: &EnhanceOptions) -> EnhanceExpectation {
    let start = clamp_stage(o.start);
    let target = clamp_stage(o.target).max(start);
    let empty = |stages| EnhanceExpectation {
        start,
        target,
        attempts: 0.0,
        drops: 0.0,
        lucky: 0.0,
        talismans: 0.0,
        currency: o.currency,
        fee: 0.0,
        item: 0.0,
        stages,
    };
    if start >= target {
        return empty(Vec::new());
    }
    let n = target;
    let chain = build_chain(o, n);
    let mut stages: Vec<StageStat> = chain
        .rates
        .iter()
        .enumerate()
        .map(|(s, &(succ, pen))| StageStat {
            stage: s,
            success_rate: succ,
            penalty_rate: pen,
            ..Default::default()
        })
        .collect();
    let Some(inv) = fundamental(&chain.q) else {
        return empty(stages);
    };
    let (mut attempts, mut drops, mut lucky, mut talismans, mut fee) = (0.0, 0.0, 0.0, 0.0, 0.0);
    for s in 0..n {
        let visits = inv[start][s];
        let st = &mut stages[s];
        st.visits = visits;
        let (a, sn, t, f) = solve(o, s, s + 1);
        st.step_attempts = a;
        st.step_fee = f;
        st.step_item = o.item(sn, t, a);
        let (a, sn, t, f) = solve(o, start, s + 1);
        st.cumulative_attempts = a;
        st.cumulative_fee = f;
        st.cumulative_item = o.item(sn, t, a);
        attempts += visits;
        drops += visits * chain.drop[s];
        lucky += visits * chain.stones[s];
        talismans += visits * chain.talismans[s];
        fee += visits * o.cost_per_stage[s];
    }
    EnhanceExpectation {
        start,
        target,
        attempts,
        drops,
        lucky,
        talismans,
        currency: o.currency,
        fee,
        item: o.item(lucky, talismans, attempts),
        stages,
    }
}

// ---------------------------------------------------------------------------
// 2. 인챈트
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EnchantStat {
    Stab,
    Hack,
    Int,
    Def,
    Mr,
    Hit,
    Crit,
    Eva,
    Agi,
}

impl EnchantStat {
    /// 화면 순서
    pub const ALL: [EnchantStat; 9] = [
        EnchantStat::Stab,
        EnchantStat::Hack,
        EnchantStat::Int,
        EnchantStat::Def,
        EnchantStat::Mr,
        EnchantStat::Hit,
        EnchantStat::Crit,
        EnchantStat::Eva,
        EnchantStat::Agi,
    ];
    pub fn key(self) -> &'static str {
        match self {
            EnchantStat::Stab => "stab",
            EnchantStat::Hack => "hack",
            EnchantStat::Int => "int",
            EnchantStat::Def => "def",
            EnchantStat::Mr => "mr",
            EnchantStat::Hit => "hit",
            EnchantStat::Crit => "crit",
            EnchantStat::Eva => "eva",
            EnchantStat::Agi => "agi",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            EnchantStat::Stab => "찌르기 공격력 (STAB)",
            EnchantStat::Hack => "베기 공격력 (HACK)",
            EnchantStat::Int => "마법 공격력 (INT)",
            EnchantStat::Def => "물리 방어력 (DEF)",
            EnchantStat::Mr => "마법 방어력 (MR)",
            EnchantStat::Hit => "명중률 보정 (HIT)",
            EnchantStat::Crit => "크리티컬 (CRIT)",
            EnchantStat::Eva => "회피율 보정 (EVA)",
            EnchantStat::Agi => "민첩성 보정 (AGI)",
        }
    }
    pub fn primary(self) -> bool {
        matches!(
            self,
            EnchantStat::Stab
                | EnchantStat::Hack
                | EnchantStat::Def
                | EnchantStat::Mr
                | EnchantStat::Int
        )
    }
}

/// 인챈트 강화 주문서 0~5장: 주요 스탯 (+4, +5, +6)
pub const ENCHANT_PRIMARY: [[f64; 3]; 6] = [
    [0.7, 0.2, 0.1],
    [0.5, 0.3, 0.2],
    [0.3, 0.4, 0.3],
    [0.1, 0.5, 0.4],
    [0.0, 0.5, 0.5],
    [0.0, 0.4, 0.6],
];
/// 보조 스탯 (+2, +3)
pub const ENCHANT_SECONDARY: [[f64; 2]; 6] = [
    [0.8, 0.2],
    [0.65, 0.35],
    [0.5, 0.5],
    [0.35, 0.65],
    [0.2, 0.8],
    [0.05, 0.95],
];

#[derive(Clone, Copy, Debug)]
pub struct EnchantPreset {
    pub id: &'static str,
    pub name: &'static str,
    pub stat_gain: f64,
    pub success: f64,
    pub blessing: f64,
}

const fn ep(
    id: &'static str,
    name: &'static str,
    stat_gain: f64,
    success: f64,
    blessing: f64,
) -> EnchantPreset {
    EnchantPreset {
        id,
        name,
        stat_gain,
        success,
        blessing,
    }
}

pub static ENCHANT_PRESETS: [EnchantPreset; 21] = [
    ep(
        "custom_var",
        "일반 인챈트 (강화 주문서 사용: 4~6 또는 2~3)",
        0.0,
        0.02,
        0.02,
    ),
    ep(
        "p_4",
        "[+4] 인챈트 주문서 (성공률 2%, 축복치 +2%p)",
        4.0,
        0.02,
        0.02,
    ),
    ep(
        "p_5",
        "[+5] 인챈트 주문서 (성공률 2%, 축복치 +2%p)",
        5.0,
        0.02,
        0.02,
    ),
    ep(
        "p_6",
        "[+6] 인챈트 주문서 (성공률 2%, 축복치 +2%p)",
        6.0,
        0.02,
        0.02,
    ),
    ep(
        "p_6_30",
        "[+6] 인챈트 주문서 (성공률 30%, 축복치 +2%p)",
        6.0,
        0.30,
        0.02,
    ),
    ep(
        "p_7",
        "[+7] 인챈트 주문서 (성공률 2%, 축복치 +2%p)",
        7.0,
        0.02,
        0.02,
    ),
    ep(
        "p_8_nobless",
        "[+8] 인챈트 주문서 (성공률 2%, 축복치 없음)",
        8.0,
        0.02,
        0.0,
    ),
    ep(
        "p_9_nobless",
        "[+9] 인챈트 주문서 (성공률 2%, 축복치 없음)",
        9.0,
        0.02,
        0.0,
    ),
    ep(
        "p_10_nobless",
        "[+10] 인챈트 주문서 (성공률 2%, 축복치 없음)",
        10.0,
        0.02,
        0.0,
    ),
    ep(
        "p_12_nobless",
        "[+12] 인챈트 주문서 (성공률 2%, 축복치 없음)",
        12.0,
        0.02,
        0.0,
    ),
    ep(
        "p_14_nobless",
        "[+14] 인챈트 주문서 (성공률 2%, 축복치 없음)",
        14.0,
        0.02,
        0.0,
    ),
    ep(
        "p_15_nobless",
        "[+15] 인챈트 주문서 (성공률 2%, 축복치 없음)",
        15.0,
        0.02,
        0.0,
    ),
    ep(
        "p_16_nobless",
        "[+16] 인챈트 주문서 (성공률 2%, 축복치 없음)",
        16.0,
        0.02,
        0.0,
    ),
    ep(
        "s_2",
        "[+2] 보조 인챈트 주문서 (성공률 2%, 축복치 +1%p)",
        2.0,
        0.02,
        0.01,
    ),
    ep(
        "s_3",
        "[+3] 보조 인챈트 주문서 (성공률 2%, 축복치 +1%p)",
        3.0,
        0.02,
        0.01,
    ),
    ep(
        "s_4",
        "[+4] 보조 인챈트 주문서 (성공률 2%, 축복치 +1%p)",
        4.0,
        0.02,
        0.01,
    ),
    ep(
        "s_5",
        "[+5] 보조 인챈트 주문서 (성공률 2%, 축복치 +1%p)",
        5.0,
        0.02,
        0.01,
    ),
    ep(
        "s_6",
        "[+6] 보조 인챈트 주문서 (성공률 2%, 축복치 +1%p)",
        6.0,
        0.02,
        0.01,
    ),
    ep(
        "s_7",
        "[+7] 보조 인챈트 주문서 (성공률 2%, 축복치 +1%p)",
        7.0,
        0.02,
        0.01,
    ),
    ep(
        "s_10_nobless",
        "[+10] 보조 인챈트 주문서 (성공률 2%, 축복치 없음)",
        10.0,
        0.02,
        0.0,
    ),
    ep(
        "s_12_nobless",
        "[+12] 보조 인챈트 주문서 (성공률 2%, 축복치 없음)",
        12.0,
        0.02,
        0.0,
    ),
];

pub const CUSTOM_PRESET: &str = "custom_var";
/// 주문서 고르기의 첫 줄 (일반 인챈트)
pub const CUSTOM_LABEL: &str = "일반 인챈트 (+4~6 또는 +2~3 변동 상승)";

impl EnchantPreset {
    /// 고르기 글
    pub fn option_label(&self) -> String {
        format!(
            "{} (+{} 확정, 성공률 {}%{})",
            self.name,
            js_number_string(self.stat_gain),
            pct(self.success, 0),
            if self.blessing == 0.0 {
                ", 축복치 없음"
            } else {
                ""
            }
        )
    }
}

pub fn preset(id: &str) -> Option<&'static EnchantPreset> {
    ENCHANT_PRESETS.iter().find(|p| p.id == id)
}

#[derive(Clone, Debug)]
pub struct EnchantOptions {
    pub stat: EnchantStat,
    pub fixed_gain: Option<f64>,
    pub base_rate: f64,
    pub blessing_gain: Option<f64>,
    pub scrolls: f64,
    pub initial_blessing: f64,
    pub currency: Currency,
    pub fee: f64,
    pub scroll_price: f64,
    pub enhance_price: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnchantExpectation {
    pub attempts_per_success: f64,
    pub stat_per_success: f64,
    pub distribution: Vec<(f64, f64)>,
    pub scrolls_per_success: f64,
    pub enhance_per_success: f64,
    pub currency: Currency,
    pub fee_per_success: f64,
    pub item_per_success: f64,
}

pub const MAX_ENCHANT_TARGET: f64 = 100.0;
pub const MAX_INCRYPT_TARGET: f64 = 20.0;

pub fn normalize_enchant_target(v: f64) -> f64 {
    if v.is_finite() {
        v.trunc().clamp(1.0, MAX_ENCHANT_TARGET)
    } else {
        1.0
    }
}

pub fn normalize_incrypt_target(v: f64) -> f64 {
    if v.is_finite() {
        v.trunc().clamp(1.0, MAX_INCRYPT_TARGET)
    } else {
        1.0
    }
}

/// 축복치 누적 기하분포 기댓값 (`calculateEnchantExpectation`, 목표 성공당 평균)
pub fn enchant_expectation(o: &EnchantOptions, target: f64) -> EnchantExpectation {
    let primary = o.stat.primary();
    let base = o.base_rate;
    let gain = o.blessing_gain.unwrap_or(if primary { 0.02 } else { 0.01 });
    let fixed = o.fixed_gain.filter(|g| *g > 0.0);
    let scrolls = if fixed.is_some() {
        0.0
    } else {
        o.scrolls.clamp(0.0, 5.0)
    };
    let expected = |initial: f64| -> f64 {
        let first = (base + initial).clamp(0.0, 1.0);
        if gain <= 0.0 {
            return if first > 0.0 {
                1.0 / first
            } else {
                f64::INFINITY
            };
        }
        let mut e = 0.0;
        let mut fail = 1.0;
        let max_k = (((1.0 - base - initial) / gain).ceil() + 1.0).max(1.0);
        let mut k = 1.0;
        while k <= max_k + 10.0 {
            let blessing = initial + (k - 1.0) * gain;
            let succ = (base + blessing).min(1.0);
            e += k * (fail * succ);
            fail *= 1.0 - succ;
            if succ >= 1.0 || fail <= 1e-12 {
                break;
            }
            k += 1.0;
        }
        e
    };
    let target = normalize_enchant_target(target);
    let initial = o.initial_blessing.clamp(0.0, 1.0);
    let first = expected(initial);
    let per = if target == 1.0 {
        first
    } else {
        (first + expected(0.0) * (target - 1.0)) / target
    };
    let mut distribution = Vec::new();
    let stat = if let Some(g) = fixed {
        distribution.push((g, 1.0));
        g
    } else if primary {
        let t = ENCHANT_PRIMARY[scrolls as usize];
        for (v, p) in [(4.0, t[0]), (5.0, t[1]), (6.0, t[2])] {
            if p > 0.0 {
                distribution.push((v, p));
            }
        }
        4.0 * t[0] + 5.0 * t[1] + 6.0 * t[2]
    } else {
        let t = ENCHANT_SECONDARY[scrolls as usize];
        distribution.push((2.0, t[0]));
        distribution.push((3.0, t[1]));
        2.0 * t[0] + 3.0 * t[1]
    };
    let enhance = if fixed.is_some() { 0.0 } else { per * scrolls };
    EnchantExpectation {
        attempts_per_success: per,
        stat_per_success: stat,
        distribution,
        scrolls_per_success: per,
        enhance_per_success: enhance,
        currency: o.currency,
        fee_per_success: per * o.fee,
        item_per_success: per * o.scroll_price + enhance * o.enhance_price,
    }
}

// ---------------------------------------------------------------------------
// 3. 인크립트
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum IncryptType {
    Lord,
    Guardian,
    Blessed,
    Royal,
    Vianu,
    Eta,
    NoPenalty1,
    NoPenalty001,
}

#[derive(Clone, Copy, Debug)]
pub struct IncryptInfo {
    pub name: &'static str,
    pub option: &'static str,
    pub success: f64,
    pub destroy: f64,
    pub max_protect: f64,
}

impl IncryptType {
    pub const ALL: [IncryptType; 8] = [
        IncryptType::Lord,
        IncryptType::Guardian,
        IncryptType::Blessed,
        IncryptType::Royal,
        IncryptType::Vianu,
        IncryptType::Eta,
        IncryptType::NoPenalty1,
        IncryptType::NoPenalty001,
    ];
    pub fn key(self) -> &'static str {
        match self {
            IncryptType::Lord => "lord",
            IncryptType::Guardian => "guardian",
            IncryptType::Blessed => "blessed",
            IncryptType::Royal => "royal",
            IncryptType::Vianu => "vianu",
            IncryptType::Eta => "eta",
            IncryptType::NoPenalty1 => "nopenalty_1pct",
            IncryptType::NoPenalty001 => "nopenalty_001pct",
        }
    }
    pub fn info(self) -> IncryptInfo {
        let i = |name, option, success, destroy, max_protect| IncryptInfo {
            name,
            option,
            success,
            destroy,
            max_protect,
        };
        match self {
            IncryptType::Lord => i("로드 인크립트", "로드 인크립트 (21%)", 0.21, 1.0, 60.0),
            IncryptType::Guardian => i("가호의 인크립트", "가호의 인크립트 (26%)", 0.26, 1.0, 50.0),
            IncryptType::Blessed => i(
                "축복받은 인크립트",
                "축복받은 인크립트 (31%)",
                0.31,
                1.0,
                40.0,
            ),
            IncryptType::Royal => i("왕실 인크립트", "왕실 인크립트 (36%)", 0.36, 1.0, 30.0),
            IncryptType::Vianu => i(
                "비아누의 인크립트",
                "비아누의 인크립트 (0.07%~)",
                0.0007,
                0.0,
                0.0,
            ),
            IncryptType::Eta => i("에타 인크립트", "에타 인크립트 (1%)", 0.01, 0.0, 0.0),
            IncryptType::NoPenalty1 => i(
                "1% 노패널티 인크립트 스크롤",
                "1% 노패널티 인크립트",
                0.01,
                0.0,
                0.0,
            ),
            IncryptType::NoPenalty001 => i(
                "0.01% 노패널티 인크립트 스크롤",
                "0.01% 노패널티 인크립트",
                0.0001,
                0.0,
                0.0,
            ),
        }
    }
}

pub const VIANU_RATES: [f64; 13] = [
    0.0007, 0.00065, 0.0006, 0.00055, 0.0005, 0.00045, 0.0004, 0.00035, 0.0003, 0.00025, 0.0002,
    0.00015, 0.0001,
];

#[derive(Clone, Debug)]
pub struct IncryptOptions {
    pub kind: IncryptType,
    pub current: f64,
    pub protect: f64,
    pub currency: Currency,
    pub fee: f64,
    pub scroll_price: f64,
    pub protect_price: f64,
    pub equip_price: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IncryptStage {
    pub from: f64,
    pub to: f64,
    pub success_rate: f64,
    pub step_attempts: f64,
    pub survival: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IncryptExpectation {
    pub kind: IncryptType,
    pub current: f64,
    pub target: f64,
    pub success_rate: f64,
    pub destroy_on_fail: f64,
    pub attempts_per_success: f64,
    pub destroyed_per_success: f64,
    pub survival_until_target: f64,
    pub currency: Currency,
    pub scroll_count: f64,
    pub protect_count: f64,
    pub fee: f64,
    pub item: f64,
    pub equip_loss: f64,
    pub stages: Vec<IncryptStage>,
}

fn vianu_rate(count: f64) -> f64 {
    VIANU_RATES[count.clamp(0.0, 12.0) as usize]
}

/// 인크립트 기댓값 (`calculateIncryptExpectation`)
pub fn incrypt_expectation(o: &IncryptOptions, target: f64) -> IncryptExpectation {
    let info = o.kind.info();
    let vianu = o.kind == IncryptType::Vianu;
    let current = o.current.trunc().clamp(0.0, 19.0);
    let p_succ = if vianu {
        vianu_rate(current)
    } else {
        info.success
    };
    let protects = o.protect.trunc().clamp(0.0, info.max_protect);
    let destroy = (info.destroy - protects * 0.01).max(0.0);
    let n = normalize_incrypt_target(target);
    let target_count = MAX_INCRYPT_TARGET.min(current + n);
    let diff = (target_count - current).max(1.0);
    let mut survival = 1.0;
    let mut single = 0.0;
    let mut reach = 1.0;
    let mut stages = Vec::new();
    let mut s = 0.0;
    while s < diff {
        let from = current + s;
        let rate = if vianu {
            vianu_rate(from)
        } else {
            info.success
        };
        let destroyed = (1.0 - rate) * destroy;
        let decisive = rate + destroyed;
        let mut q = 1.0;
        if decisive <= 0.0 {
            single += reach * (1.0 / rate.max(1e-6));
        } else {
            q = rate / decisive;
            single += reach * (1.0 / decisive);
            survival *= q;
            reach *= q;
        }
        stages.push(IncryptStage {
            from,
            to: from + 1.0,
            success_rate: rate,
            step_attempts: 1.0 / rate.max(1e-6),
            survival: q,
        });
        s += 1.0;
    }
    let destroyed_total = if survival > 0.0 {
        (1.0 - survival) / survival
    } else {
        f64::INFINITY
    };
    let scroll_count = if survival > 0.0 {
        single / survival
    } else {
        f64::INFINITY
    };
    let finite = scroll_count.is_finite();
    let protect_count = if finite {
        scroll_count * protects
    } else {
        f64::INFINITY
    };
    let fee = if finite {
        scroll_count * o.fee
    } else {
        f64::INFINITY
    };
    let item = if finite {
        scroll_count * o.scroll_price + protect_count * o.protect_price
    } else {
        f64::INFINITY
    };
    let equip_loss = if destroyed_total.is_finite() {
        destroyed_total * o.equip_price
    } else {
        f64::INFINITY
    };
    IncryptExpectation {
        kind: o.kind,
        current,
        target: target_count,
        success_rate: p_succ,
        destroy_on_fail: destroy,
        attempts_per_success: scroll_count / diff,
        destroyed_per_success: destroyed_total / diff,
        survival_until_target: survival,
        currency: o.currency,
        scroll_count,
        protect_count,
        fee,
        item,
        equip_loss,
        stages,
    }
}

// ---------------------------------------------------------------------------
// 입력 칸 (기존 화면 규칙)
// ---------------------------------------------------------------------------

/// `Number(text) || 0`
fn num(text: &str) -> f64 {
    let v = js_number_text(text);
    if v.is_nan() || v == 0.0 { 0.0 } else { v }
}

/// 숫자 칸 값 정리 (`normalizeNumericInput`): 빈 글은 그대로, 아니면 [min, max]로(정수면 버림).
pub fn bound(text: &str, min: f64, max: f64, integer: bool) -> String {
    if text.is_empty() {
        return String::new();
    }
    let v = js_number_text(text);
    let finite = if v.is_finite() { v } else { min };
    let n = (if integer { finite.trunc() } else { finite })
        .min(max)
        .max(min);
    if v != n {
        js_number_string(n)
    } else {
        text.to_string()
    }
}

/// 사용자가 친 글 → 숫자 칸 값 (올바른 숫자가 아니면 빈 글, 그 뒤 범위 정리)
pub fn typed(text: &str, min: f64, max: f64) -> String {
    bound(&sanitize_number(text.trim()), min, max, false)
}

/// 단가 칸 (0 이상)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EnhancePrice {
    Fee,
    Stone,
    Talisman,
    Scroll,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnhanceForm {
    pub no_penalty: bool,
    pub current: usize,
    pub target: usize,
    pub lucky: usize,
    pub talisman: usize,
    /// [`NO_PENALTY_RATES`] 번호
    pub rate: usize,
    pub currency: Currency,
    pub fee: String,
    pub stone: String,
    pub talisman_price: String,
    pub scroll: String,
    pub overrides: [Option<f64>; 20],
}

impl Default for EnhanceForm {
    fn default() -> Self {
        Self {
            no_penalty: false,
            current: 0,
            target: 10,
            lucky: 5,
            talisman: 5,
            rate: 0,
            currency: Currency::Seed,
            fee: String::new(),
            stone: String::new(),
            talisman_price: String::new(),
            scroll: String::new(),
            overrides: [None; 20],
        }
    }
}

/// 강화 구간 한 줄
#[derive(Clone, Debug, PartialEq)]
pub struct StageRow {
    pub stage: usize,
    pub label: String,
    pub rate: String,
    pub penalty: Option<String>,
    /// 구간 수수료 칸 값 (비면 공통 단가)
    pub fee_value: String,
    pub fee_placeholder: String,
    pub attempts: String,
    pub fee: String,
    pub item: Option<String>,
    pub cumulative_attempts: String,
    pub cumulative_fee: String,
    pub cumulative_item: Option<String>,
}

pub const STAGE_HEADERS: [&str; 7] = [
    "강화 구간",
    "성공률 / 페널티",
    "1회 수수료 (직접입력)",
    "구간 돌파 기댓값",
    "구간 예상 비용",
    "누적 평균 시도",
    "누적 예상 총비용",
];

#[derive(Clone, Debug, PartialEq)]
pub struct EnhanceView {
    /// (제목, 값들)
    pub metrics: Vec<(String, Vec<String>)>,
    pub rows: Vec<StageRow>,
}

fn metric(title: impl Into<String>, values: Vec<String>) -> (String, Vec<String>) {
    (title.into(), values)
}

fn metric_texts(m: &[(String, Vec<String>)]) -> Vec<String> {
    m.iter()
        .flat_map(|(t, v)| std::iter::once(t.clone()).chain(v.iter().cloned()))
        .collect()
}

impl EnhanceView {
    pub fn metric_texts(&self) -> Vec<String> {
        metric_texts(&self.metrics)
    }
    /// 표 글 (머리 줄 포함, 입력 칸 제외)
    pub fn table_texts(&self) -> Vec<String> {
        if self.rows.is_empty() {
            return Vec::new();
        }
        let mut v: Vec<String> = STAGE_HEADERS.iter().map(|s| s.to_string()).collect();
        for r in &self.rows {
            v.push(r.label.clone());
            v.push(r.rate.clone());
            v.extend(r.penalty.clone());
            v.push(r.attempts.clone());
            v.push(r.fee.clone());
            v.extend(r.item.clone());
            v.push(r.cumulative_attempts.clone());
            v.push(r.cumulative_fee.clone());
            v.extend(r.cumulative_item.clone());
        }
        v
    }
}

impl EnhanceForm {
    pub fn set_current(&mut self, n: usize) {
        self.current = n.min(19);
        if self.target <= self.current {
            self.target = (self.current + 1).min(20);
        }
    }
    pub fn set_target(&mut self, n: usize) {
        self.target = n.clamp(1, 20);
    }
    pub fn price(&self, p: EnhancePrice) -> &str {
        match p {
            EnhancePrice::Fee => &self.fee,
            EnhancePrice::Stone => &self.stone,
            EnhancePrice::Talisman => &self.talisman_price,
            EnhancePrice::Scroll => &self.scroll,
        }
    }
    /// 단가 칸에 친 글 (DOM 값 그대로)
    pub fn set_price(&mut self, p: EnhancePrice, value: &str) {
        let v = bound(value, 0.0, f64::INFINITY, false);
        match p {
            EnhancePrice::Fee => self.fee = v,
            EnhancePrice::Stone => self.stone = v,
            EnhancePrice::Talisman => self.talisman_price = v,
            EnhancePrice::Scroll => self.scroll = v,
        }
    }
    /// 구간 수수료 칸 (비우면 공통 단가, 0은 무료)
    pub fn set_stage_fee(&mut self, stage: usize, value: &str) {
        if stage >= 20 {
            return;
        }
        let v = js_number_text(value);
        self.overrides[stage] = if !value.is_empty() && v.is_finite() {
            Some(v.max(0.0))
        } else {
            None
        };
    }

    pub fn options(&self) -> EnhanceOptions {
        let base = num(&self.fee);
        let mut cost = [0.0; 20];
        for (i, c) in cost.iter_mut().enumerate() {
            *c = self.overrides[i].unwrap_or(base);
        }
        EnhanceOptions {
            start: self.current as f64,
            target: self.target as f64,
            lucky: self.lucky as f64,
            talisman: self.talisman as f64,
            no_penalty: self.no_penalty,
            no_penalty_rate: NO_PENALTY_RATES[self.rate].1,
            currency: self.currency,
            cost_per_stage: cost,
            stone_price: num(&self.stone),
            talisman_price: num(&self.talisman_price),
            scroll_price: num(&self.scroll),
        }
    }

    pub fn view(&self) -> EnhanceView {
        let res = enhance_expectation(&self.options());
        let c = res.currency;
        let metrics = vec![
            metric(
                "평균 총 시도 횟수",
                vec![format!("{}회", fmt(res.attempts, 1))],
            ),
            metric(
                "평균 단계 하락 횟수",
                vec![format!("{}회", fmt(res.drops, 1))],
            ),
            metric(
                "보조 아이템 소모 기댓값",
                vec![
                    format!("행운석: {}개", fmt(res.lucky, 1)),
                    format!("부적: {}개", fmt(res.talismans, 1)),
                ],
            ),
            metric(
                "총 비용 기댓값",
                vec![
                    format_fee(c, res.fee),
                    format!("재료비: {}", format_seed(res.item)),
                ],
            ),
        ];
        let base = num(&self.fee);
        let placeholder = if base == 0.0 {
            "0".to_string()
        } else {
            js_number_string(base)
        };
        let rows = res
            .stages
            .iter()
            .map(|st| StageRow {
                stage: st.stage,
                label: format!("{}강 → {}강", st.stage, st.stage + 1),
                rate: format!("{}%", pct(st.success_rate, 3)),
                penalty: (st.penalty_rate > 0.0)
                    .then(|| format!("(하락 {}%)", pct(st.penalty_rate, 1))),
                fee_value: self.overrides[st.stage]
                    .map(js_number_string)
                    .unwrap_or_default(),
                fee_placeholder: placeholder.clone(),
                attempts: format!("{}회", fmt(st.step_attempts, 1)),
                fee: format_fee(c, st.step_fee),
                item: (st.step_item > 0.0).then(|| format!("재료: {}", format_seed(st.step_item))),
                cumulative_attempts: format!("{}회", fmt(st.cumulative_attempts, 1)),
                cumulative_fee: format_fee(c, st.cumulative_fee),
                cumulative_item: (st.cumulative_item > 0.0)
                    .then(|| format!("재료: {}", format_seed(st.cumulative_item))),
            })
            .collect();
        EnhanceView { metrics, rows }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EnchantPrice {
    Fee,
    Scroll,
    Enhance,
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnchantForm {
    pub preset: &'static str,
    pub stat: EnchantStat,
    pub scrolls: usize,
    pub blessing: String,
    pub target: String,
    pub currency: Currency,
    pub fee: String,
    pub scroll_price: String,
    pub enhance_price: String,
}

impl Default for EnchantForm {
    fn default() -> Self {
        Self {
            preset: CUSTOM_PRESET,
            stat: EnchantStat::Stab,
            scrolls: 5,
            blessing: "0".into(),
            target: "1".into(),
            currency: Currency::Seed,
            fee: String::new(),
            scroll_price: String::new(),
            enhance_price: String::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EnchantView {
    pub badge: String,
    pub guide: String,
    pub metrics: Vec<(String, Vec<String>)>,
}

impl EnchantView {
    pub fn metric_texts(&self) -> Vec<String> {
        metric_texts(&self.metrics)
    }
}

impl EnchantForm {
    pub fn custom(&self) -> bool {
        self.preset == CUSTOM_PRESET
    }
    pub fn set_preset(&mut self, id: &str) {
        if let Some(p) = preset(id) {
            self.preset = p.id;
        }
    }
    /// 보조제 개수 (일반 인챈트일 때만)
    pub fn set_scrolls(&mut self, n: usize) {
        if self.custom() {
            self.scrolls = n.min(5);
        }
    }
    pub fn set_blessing(&mut self, value: &str) {
        self.blessing = bound(value, 0.0, 100.0, false);
    }
    pub fn set_target(&mut self, value: &str) {
        self.target = bound(value, 1.0, MAX_ENCHANT_TARGET, false);
        if !self.target.is_empty() {
            self.target = js_number_string(self.target_count());
        }
    }
    pub fn price(&self, p: EnchantPrice) -> &str {
        match p {
            EnchantPrice::Fee => &self.fee,
            EnchantPrice::Scroll => &self.scroll_price,
            EnchantPrice::Enhance => &self.enhance_price,
        }
    }
    pub fn set_price(&mut self, p: EnchantPrice, value: &str) {
        if p == EnchantPrice::Enhance && !self.custom() {
            return;
        }
        let v = bound(value, 0.0, f64::INFINITY, false);
        match p {
            EnchantPrice::Fee => self.fee = v,
            EnchantPrice::Scroll => self.scroll_price = v,
            EnchantPrice::Enhance => self.enhance_price = v,
        }
    }
    pub fn target_count(&self) -> f64 {
        normalize_enchant_target(js_number_text(&self.target))
    }

    pub fn options(&self) -> EnchantOptions {
        let custom = self.custom();
        let p = preset(self.preset);
        EnchantOptions {
            stat: self.stat,
            fixed_gain: if custom { None } else { p.map(|p| p.stat_gain) },
            base_rate: if custom {
                0.02
            } else {
                p.map(|p| p.success).unwrap_or(0.02)
            },
            blessing_gain: if custom { None } else { p.map(|p| p.blessing) },
            scrolls: self.scrolls as f64,
            initial_blessing: (num(&self.blessing) / 100.0).clamp(0.0, 1.0),
            currency: self.currency,
            fee: num(&self.fee),
            scroll_price: num(&self.scroll_price),
            enhance_price: num(&self.enhance_price),
        }
    }

    pub fn view(&self) -> EnchantView {
        let (badge, guide) = if self.custom() {
            let guide = if self.stat.primary() {
                let r = ENCHANT_PRIMARY[self.scrolls];
                format!(
                    "현재 설정 성공 시 스탯 상승 확률: +4 ({}%), +5 ({}%), +6 ({}%)",
                    pct(r[0], 0),
                    pct(r[1], 0),
                    pct(r[2], 0)
                )
            } else {
                let r = ENCHANT_SECONDARY[self.scrolls];
                format!(
                    "현재 설정 성공 시 스탯 상승 확률: +2 ({}%), +3 ({}%)",
                    pct(r[0], 0),
                    pct(r[1], 0)
                )
            };
            ("기본 성공률 2% · 실패 시 축복치 누적".to_string(), guide)
        } else {
            let p = preset(self.preset).unwrap_or(&ENCHANT_PRESETS[0]);
            let badge = if p.blessing == 0.0 {
                format!("성공률 {}% · 축복치 없음 (독립 시행)", pct(p.success, 0))
            } else {
                format!(
                    "성공률 {}% · 실패 시 축복치 +{}%p",
                    pct(p.success, 0),
                    pct(p.blessing, 0)
                )
            };
            let guide = format!(
                "공식 프리셋 적용: 성공 시 스탯 +{} 확정 상승 | 성공률 {}%",
                js_number_string(p.stat_gain),
                pct(p.success, 0)
            );
            (badge, guide)
        };
        let t = self.target_count();
        let res = enchant_expectation(&self.options(), t);
        let total_attempts = res.attempts_per_success * t;
        let metrics = vec![
            metric(
                "1회 성공당 평균 시도",
                vec![
                    format!("{}회", fmt(res.attempts_per_success, 1)),
                    format!(
                        "({}회 성공 시: 약 {}회)",
                        js_number_string(t),
                        fmt(total_attempts, 1)
                    ),
                ],
            ),
            metric(
                "1회 성공 시 스탯 기댓값",
                vec![
                    format!("+{}", fmt(res.stat_per_success, 2)),
                    format!("(총 기댓값: +{})", fmt(res.stat_per_success * t, 1)),
                ],
            ),
            metric(
                "주문서 소모 기댓값",
                vec![
                    format!("인챈트: {}장", fmt(total_attempts, 1)),
                    format!("보조제: {}장", fmt(res.enhance_per_success * t, 1)),
                ],
            ),
            metric(
                "총 비용 기댓값",
                vec![
                    format_fee(res.currency, res.fee_per_success * t),
                    format!("주문서: {}", format_seed(res.item_per_success * t)),
                ],
            ),
        ];
        EnchantView {
            badge,
            guide,
            metrics,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum IncryptPrice {
    Fee,
    Scroll,
    Protect,
    Equip,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IncryptForm {
    pub kind: IncryptType,
    pub current: String,
    pub target: String,
    pub protect: String,
    /// 장파보 칸의 최대값
    pub protect_max: f64,
    pub currency: Currency,
    pub fee: String,
    pub scroll_price: String,
    pub protect_price: String,
    pub equip_price: String,
}

impl Default for IncryptForm {
    fn default() -> Self {
        let mut f = Self {
            kind: IncryptType::Lord,
            current: "0".into(),
            target: "1".into(),
            protect: "0".into(),
            protect_max: 60.0,
            currency: Currency::Seed,
            fee: String::new(),
            scroll_price: String::new(),
            protect_price: String::new(),
            equip_price: String::new(),
        };
        f.refresh();
        f
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct IncryptStep {
    pub range: String,
    pub rate: String,
    pub attempts: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct IncryptView {
    pub badge: String,
    /// (설명, 강조 글, 뒤 글, 강조가 위험색인가)
    pub guide: Vec<(String, String, String, bool)>,
    pub protect_max_label: String,
    pub metrics: Vec<(String, Vec<String>)>,
    pub summary: String,
    pub steps: Vec<IncryptStep>,
}

impl IncryptView {
    pub fn metric_texts(&self) -> Vec<String> {
        metric_texts(&self.metrics)
    }
    pub fn guide_texts(&self) -> Vec<String> {
        self.guide
            .iter()
            .flat_map(|(a, b, c, _)| [a.clone(), b.clone(), c.clone()])
            .filter(|s| !s.is_empty())
            .collect()
    }
    pub fn step_texts(&self) -> Vec<String> {
        self.steps
            .iter()
            .flat_map(|s| {
                [
                    s.range.clone(),
                    s.rate.clone(),
                    "단계별 기댓값".to_string(),
                    s.attempts.clone(),
                ]
            })
            .collect()
    }
}

impl IncryptForm {
    fn current_count(&self) -> f64 {
        num(&self.current).trunc().clamp(0.0, 19.0)
    }

    /// 종류 바꿈·장파보 입력 뒤 (`refreshIncryptUI`) → 다시 그리기
    fn refresh(&mut self) {
        self.protect_max = self.kind.info().max_protect;
        self.protect = bound(&self.protect, 0.0, self.protect_max, true);
        self.render();
    }

    /// 다시 그릴 때 목표 칸 정리 (`renderIncryptExpectation`)
    fn render(&mut self) {
        let cur = self.render_current();
        if !self.target.is_empty() {
            let mut t = normalize_incrypt_target(js_number_text(&self.target));
            if t <= cur {
                t = MAX_INCRYPT_TARGET.min(cur + 1.0);
            }
            self.target = js_number_string(t);
        }
    }

    fn render_current(&self) -> f64 {
        let v = js_number_text(&self.current);
        if v.is_finite() {
            v.trunc().clamp(0.0, 19.0)
        } else {
            0.0
        }
    }

    fn target_count(&self) -> f64 {
        let cur = self.render_current();
        if self.target.is_empty() {
            MAX_INCRYPT_TARGET.min(cur + 1.0)
        } else {
            js_number_text(&self.target)
        }
    }

    pub fn set_kind(&mut self, k: IncryptType) {
        self.kind = k;
        self.refresh();
    }
    pub fn set_protect(&mut self, value: &str) {
        self.protect = bound(value, 0.0, self.protect_max, false);
        self.refresh();
    }
    pub fn set_current(&mut self, value: &str) {
        self.current = bound(value, 0.0, 19.0, false);
        if !self.current.is_empty() {
            let cur = num(&self.current).trunc().clamp(0.0, 19.0);
            self.current = js_number_string(cur);
            if !self.target.is_empty() && js_number_text(&self.target) <= cur {
                self.target = js_number_string(MAX_INCRYPT_TARGET.min(cur + 1.0));
            }
        }
        self.refresh();
    }
    pub fn set_target(&mut self, value: &str) {
        self.target = bound(value, 1.0, MAX_INCRYPT_TARGET, false);
        if !self.target.is_empty() {
            let t = normalize_incrypt_target(js_number_text(&self.target));
            if t <= num(&self.current) {
                self.current = js_number_string((t - 1.0).max(0.0));
            }
        }
        self.refresh();
    }
    pub fn set_currency(&mut self, c: Currency) {
        self.currency = c;
        self.render();
    }
    pub fn price(&self, p: IncryptPrice) -> &str {
        match p {
            IncryptPrice::Fee => &self.fee,
            IncryptPrice::Scroll => &self.scroll_price,
            IncryptPrice::Protect => &self.protect_price,
            IncryptPrice::Equip => &self.equip_price,
        }
    }
    pub fn set_price(&mut self, p: IncryptPrice, value: &str) {
        let v = bound(value, 0.0, f64::INFINITY, false);
        match p {
            IncryptPrice::Fee => self.fee = v,
            IncryptPrice::Scroll => self.scroll_price = v,
            IncryptPrice::Protect => self.protect_price = v,
            IncryptPrice::Equip => self.equip_price = v,
        }
        self.render();
    }

    pub fn options(&self) -> IncryptOptions {
        IncryptOptions {
            kind: self.kind,
            current: self.current_count(),
            protect: num(&self.protect),
            currency: self.currency,
            fee: num(&self.fee),
            scroll_price: num(&self.scroll_price),
            protect_price: num(&self.protect_price),
            equip_price: num(&self.equip_price),
        }
    }

    pub fn view(&self) -> IncryptView {
        let info = self.kind.info();
        let cur = self.current_count();
        let protects = num(&self.protect);
        let destroy = (info.destroy - protects * 0.01).max(0.0);
        let (badge, guide) = if self.kind == IncryptType::Vianu {
            (
                format!(
                    "현재 {}회차 성공률 {}%",
                    js_number_string(cur),
                    pct(vianu_rate(cur), 3)
                ),
                vec![
                    (
                        "비아누 성공률:".to_string(),
                        "회차별 감소 (0회: 0.070% → 12회+: 0.010%)".to_string(),
                        String::new(),
                        true,
                    ),
                    (
                        "노패널티:".to_string(),
                        "실패 시 장비 파괴 없음 (100% 생존)".to_string(),
                        String::new(),
                        false,
                    ),
                ],
            )
        } else {
            (
                format!("기본 성공률 {}%", pct(info.success, 2)),
                vec![
                    (
                        "실패 시 파괴 확률:".to_string(),
                        format!("{}%", pct(destroy, 0)),
                        format!("(장파보 -{}%p)", js_number_string(protects)),
                        destroy > 0.0,
                    ),
                    (
                        "1회 시도당 생존 확률:".to_string(),
                        format!("{}%", pct(1.0 - (1.0 - info.success) * destroy, 2)),
                        String::new(),
                        false,
                    ),
                ],
            )
        };
        let current_val = self.render_current();
        let target_val = self.target_count();
        let needed = (target_val - current_val).max(1.0);
        let res = incrypt_expectation(&self.options(), needed);
        let metrics = vec![
            metric(
                "목표 성공당 평균 시도",
                vec![
                    format!("{}회", fmt(res.scroll_count, 1)),
                    format!(
                        "({}회 → {}회, 총 {}회 성공)",
                        js_number_string(current_val),
                        js_number_string(res.target),
                        js_number_string(needed)
                    ),
                ],
            ),
            metric(
                format!("장비 1개로 {}회 달성 확률", js_number_string(res.target)),
                vec![
                    format!("{}%", pct(res.survival_until_target, 2)),
                    if res.kind == IncryptType::Vianu {
                        "(노패널티: 파괴 없음)".to_string()
                    } else {
                        "(파괴 없이 완주할 확률)".to_string()
                    },
                ],
            ),
            metric(
                "평균 장비 파괴 기댓값",
                vec![format!("{}개", fmt(res.destroyed_per_success * needed, 2))],
            ),
            metric(
                "총 비용 기댓값",
                vec![
                    format_fee(res.currency, res.fee),
                    format!("재료: {}", format_seed(res.item)),
                    format!("장비손실: {}", format_seed(res.equip_loss)),
                ],
            ),
        ];
        let summary = format!(
            "{}인크 → {}인크 ({}단계 진행)",
            js_number_string(current_val),
            js_number_string(res.target),
            js_number_string(needed)
        );
        let steps = res
            .stages
            .iter()
            .map(|s| IncryptStep {
                range: format!(
                    "{}회 → {}회",
                    js_number_string(s.from),
                    js_number_string(s.to)
                ),
                rate: format!("{}%", pct(s.success_rate, 3)),
                attempts: format!("약 {}회", fmt(s.step_attempts, 1)),
            })
            .collect();
        IncryptView {
            badge,
            guide,
            protect_max_label: format!("/ {}장", js_number_string(self.protect_max)),
            metrics,
            summary,
            steps,
        }
    }
}

// ---------------------------------------------------------------------------
// 세 탭 입력 칸 묶음
// ---------------------------------------------------------------------------

/// 숫자 입력 칸 (기존 화면의 `input[type=number]`)
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Enhance(EnhancePrice),
    EnchantBlessing,
    EnchantTarget,
    Enchant(EnchantPrice),
    IncryptCurrent,
    IncryptTarget,
    IncryptProtect,
    Incrypt(IncryptPrice),
}

impl Field {
    pub const ALL: [Field; 16] = [
        Field::Enhance(EnhancePrice::Fee),
        Field::Enhance(EnhancePrice::Stone),
        Field::Enhance(EnhancePrice::Talisman),
        Field::Enhance(EnhancePrice::Scroll),
        Field::EnchantBlessing,
        Field::EnchantTarget,
        Field::Enchant(EnchantPrice::Fee),
        Field::Enchant(EnchantPrice::Scroll),
        Field::Enchant(EnchantPrice::Enhance),
        Field::IncryptCurrent,
        Field::IncryptTarget,
        Field::IncryptProtect,
        Field::Incrypt(IncryptPrice::Fee),
        Field::Incrypt(IncryptPrice::Scroll),
        Field::Incrypt(IncryptPrice::Protect),
        Field::Incrypt(IncryptPrice::Equip),
    ];

    /// 기존 화면의 칸 id
    pub fn key(self) -> &'static str {
        match self {
            Field::Enhance(EnhancePrice::Fee) => "enhance-price-fee",
            Field::Enhance(EnhancePrice::Stone) => "enhance-price-stone",
            Field::Enhance(EnhancePrice::Talisman) => "enhance-price-talisman",
            Field::Enhance(EnhancePrice::Scroll) => "enhance-price-scroll",
            Field::EnchantBlessing => "enchant-initial-blessing",
            Field::EnchantTarget => "enchant-target-success",
            Field::Enchant(EnchantPrice::Fee) => "enchant-price-fee",
            Field::Enchant(EnchantPrice::Scroll) => "enchant-price-scroll",
            Field::Enchant(EnchantPrice::Enhance) => "enchant-price-enhance-scroll",
            Field::IncryptCurrent => "incrypt-current-count",
            Field::IncryptTarget => "incrypt-target-success",
            Field::IncryptProtect => "incrypt-protect-count",
            Field::Incrypt(IncryptPrice::Fee) => "incrypt-price-fee",
            Field::Incrypt(IncryptPrice::Scroll) => "incrypt-price-scroll",
            Field::Incrypt(IncryptPrice::Protect) => "incrypt-price-protect",
            Field::Incrypt(IncryptPrice::Equip) => "incrypt-price-equip",
        }
    }

    /// 칸 이름 (수수료 칸은 재화에 따라 [`Currency::fee_label`])
    pub fn label(self) -> &'static str {
        match self {
            Field::Enhance(EnhancePrice::Fee)
            | Field::Enchant(EnchantPrice::Fee)
            | Field::Incrypt(IncryptPrice::Fee) => "1회 수수료",
            Field::Enhance(EnhancePrice::Stone) => "행운석 개당 가격 (SEED)",
            Field::Enhance(EnhancePrice::Talisman) => "부적 개당 가격 (SEED)",
            Field::Enhance(EnhancePrice::Scroll) => "강화권 장당 가격 (SEED)",
            Field::EnchantBlessing => "시작 축복치 (%)",
            Field::EnchantTarget => "목표 성공 횟수",
            Field::Enchant(EnchantPrice::Scroll) => "인챈트 주문서 가격 (SEED)",
            Field::Enchant(EnchantPrice::Enhance) => "강화 주문서 가격 (SEED)",
            Field::IncryptCurrent => "현재 인크립트 횟수",
            Field::IncryptTarget => "목표 인크립트 횟수",
            Field::IncryptProtect => "장비 파괴 보호 주문서 (장파보)",
            Field::Incrypt(IncryptPrice::Scroll) => "인크립트 스크롤 (SEED)",
            Field::Incrypt(IncryptPrice::Protect) => "장파보 1장 가격 (SEED)",
            Field::Incrypt(IncryptPrice::Equip) => "장비 본체 원가 (SEED)",
        }
    }
}

/// 세 탭의 입력 상태
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Forms {
    pub enhance: EnhanceForm,
    pub enchant: EnchantForm,
    pub incrypt: IncryptForm,
}

impl Forms {
    /// 칸 값 (DOM 값)
    pub fn value(&self, f: Field) -> &str {
        match f {
            Field::Enhance(p) => self.enhance.price(p),
            Field::EnchantBlessing => &self.enchant.blessing,
            Field::EnchantTarget => &self.enchant.target,
            Field::Enchant(p) => self.enchant.price(p),
            Field::IncryptCurrent => &self.incrypt.current,
            Field::IncryptTarget => &self.incrypt.target,
            Field::IncryptProtect => &self.incrypt.protect,
            Field::Incrypt(p) => self.incrypt.price(p),
        }
    }

    /// 칸을 쓸 수 있는가 (인챈트 강화 주문서 가격은 일반 인챈트일 때만)
    pub fn enabled(&self, f: Field) -> bool {
        f != Field::Enchant(EnchantPrice::Enhance) || self.enchant.custom()
    }

    /// 칸에 값이 들어옴 (DOM 값; 범위 정리와 연동 칸 갱신은 기존 화면과 같다)
    pub fn input(&mut self, f: Field, dom: &str) {
        if !self.enabled(f) {
            return;
        }
        match f {
            Field::Enhance(p) => self.enhance.set_price(p, dom),
            Field::EnchantBlessing => self.enchant.set_blessing(dom),
            Field::EnchantTarget => self.enchant.set_target(dom),
            Field::Enchant(p) => self.enchant.set_price(p, dom),
            Field::IncryptCurrent => self.incrypt.set_current(dom),
            Field::IncryptTarget => self.incrypt.set_target(dom),
            Field::IncryptProtect => self.incrypt.set_protect(dom),
            Field::Incrypt(p) => self.incrypt.set_price(p, dom),
        }
    }

    /// 사용자가 친 글 (숫자 칸이 받지 않는 글은 빈 값)
    pub fn type_text(&mut self, f: Field, text: &str) {
        self.input(f, &sanitize_number(text.trim()));
    }
}

/// 입력 칸에 보이는 글을 칸 값으로 바꿔 써야 하는가.
/// 값이 비었으면(쓰는 중인 글) 그대로 두고, 숫자로 같으면("5.0"과 "5") 그대로 둔다.
pub fn needs_write_back(shown: &str, value: &str) -> bool {
    if value.is_empty() {
        return false;
    }
    let typed = sanitize_number(shown.trim());
    typed.is_empty() || js_number_text(&typed) != js_number_text(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn enchant(initial: f64, gain: Option<f64>) -> EnchantOptions {
        EnchantOptions {
            stat: EnchantStat::Stab,
            fixed_gain: None,
            base_rate: 0.1,
            blessing_gain: gain,
            scrolls: 0.0,
            initial_blessing: initial,
            currency: Currency::Seed,
            fee: 0.0,
            scroll_price: 0.0,
            enhance_price: 0.0,
        }
    }

    fn incrypt(kind: IncryptType, current: f64, scroll_price: f64) -> IncryptOptions {
        IncryptOptions {
            kind,
            current,
            protect: 0.0,
            currency: Currency::Seed,
            fee: 0.0,
            scroll_price,
            protect_price: 0.0,
            equip_price: 0.0,
        }
    }

    /// 기존 `checkCalculatorDom`: 목표 횟수 칸에 넣은 값이 어떻게 바뀌어 보이는가
    #[test]
    fn incrypt_target_field_bounds() {
        let mut f = IncryptForm::default();
        f.set_kind(IncryptType::Vianu);
        for (typed, shown) in [("1e20", "20"), ("-5", "1"), ("1.9", "1"), ("", "")] {
            f.set_target(typed);
            assert_eq!(f.target, shown, "{typed}");
        }
        let first_number = |f: &IncryptForm| -> f64 {
            let m = &f.view().metrics[0].1[0];
            m.chars()
                .filter(|c| c.is_ascii_digit() || *c == '.')
                .collect::<String>()
                .parse()
                .unwrap()
        };
        f.set_target("2");
        assert_eq!(first_number(&f), 2967.0);
        f.set_current("2");
        f.set_target("4");
        assert_eq!(first_number(&f), 3484.8);
        let v = f.view();
        assert!(v.summary.contains("2인크 → 4인크"), "{}", v.summary);
        let steps = v.step_texts().join(" ");
        assert!(
            steps.contains("2회 → 3회") && steps.contains("3회 → 4회"),
            "{steps}"
        );
        f.set_target("20");
        let text = format!("{:?}", f.view());
        assert!(!text.contains("NaN") && !text.contains("inf"), "{text}");
    }

    /// 기존 `checkCalculatorDom`: 초기 축복치 100%면 1회, 두 번째 성공은 축복치 0부터라 2.0회가 아니다
    #[test]
    fn enchant_initial_blessing_view() {
        let mut f = EnchantForm::default();
        f.set_blessing("100");
        f.set_target("1");
        assert_eq!(f.view().metrics[0].1[0], "1.0회");
        f.set_target("2");
        let all = f.view().metric_texts().join(" ");
        assert!(!all.contains("2회 성공 시: 약 2.0회"), "{all}");
    }

    /// 기존 `check-audit-regressions.ts` 계산기 경계 사례
    #[test]
    fn audit_boundary_cases() {
        let full = enchant(1.0, None);
        assert_eq!(enchant_expectation(&full, 1.0).attempts_per_success, 1.0);
        let fresh = enchant_expectation(&enchant(0.0, None), 1.0).attempts_per_success;
        let two = enchant_expectation(&full, 2.0).attempts_per_success;
        assert!((two * 2.0 - (1.0 + fresh)).abs() < 1e-10);
        assert_eq!(
            enchant_expectation(&enchant(1.0, Some(0.0)), 1.0).attempts_per_success,
            1.0
        );

        let vianu = incrypt_expectation(&incrypt(IncryptType::Vianu, 0.0, 10.0), 2.0);
        let expected = 1.0 / 0.0007 + 1.0 / 0.00065;
        assert!((vianu.scroll_count - expected).abs() < 1e-8);
        assert!((vianu.item - expected * 10.0).abs() < 1e-7);
        let later = incrypt_expectation(&incrypt(IncryptType::Vianu, 12.0, 0.0), 2.0);
        assert_eq!(later.scroll_count, 20_000.0);

        let o = incrypt(IncryptType::Vianu, 0.0, 0.0);
        assert_eq!(
            incrypt_expectation(&o, 1e20).scroll_count,
            incrypt_expectation(&o, 20.0).scroll_count
        );
        for (input, target) in [
            (0.0, 1.0),
            (-5.0, 1.0),
            (1.9, 1.0),
            (20.0, 20.0),
            (21.0, 20.0),
            (1e20, 20.0),
            (f64::NAN, 1.0),
            (f64::INFINITY, 1.0),
            (f64::NEG_INFINITY, 1.0),
        ] {
            assert_eq!(normalize_incrypt_target(input), target, "{input}");
            let eta = incrypt(IncryptType::Eta, 0.0, 0.0);
            assert_eq!(
                incrypt_expectation(&eta, input),
                incrypt_expectation(&eta, target)
            );
        }
    }

    #[test]
    fn write_back_rules() {
        assert!(!needs_write_back("1.", ""));
        assert!(!needs_write_back("5.0", "5"));
        assert!(needs_write_back("150", "100"));
        assert!(needs_write_back("", "2"));
        assert!(!needs_write_back("", ""));
        let mut f = Forms::default();
        f.type_text(Field::EnchantBlessing, " 150 ");
        assert_eq!(f.value(Field::EnchantBlessing), "100");
        f.type_text(Field::IncryptTarget, "1,000");
        assert_eq!(f.value(Field::IncryptTarget), "");
        f.enchant.set_preset("p_4");
        f.type_text(Field::Enchant(EnchantPrice::Enhance), "500");
        assert_eq!(f.value(Field::Enchant(EnchantPrice::Enhance)), "");
    }

    #[test]
    fn seed_and_locale_formats() {
        assert_eq!(format_seed(123456789.0), "1억 2,345만 SEED");
        assert_eq!(format_seed(100000000.0), "1억 SEED");
        assert_eq!(format_elso(15000.0), "1만 엘소");
        assert_eq!(format_seed(9999.6), "10,000 SEED");
        assert_eq!(fmt(1.0, 1), "1.0");
        assert_eq!(fmt(1234.56, 2), "1,234.56");
    }

    #[test]
    fn enhance_default_is_finite() {
        let v = EnhanceForm::default().view();
        assert_eq!(v.rows.len(), 10);
        assert_eq!(v.rows[0].rate, "100.000%");
        assert!(v.rows[7].penalty.is_some());
    }

    #[test]
    fn incrypt_target_follows_current() {
        let mut f = IncryptForm::default();
        f.set_current("5");
        assert_eq!(f.target, "6");
        f.set_target("3");
        assert_eq!(f.current, "2");
        f.set_kind(IncryptType::Royal);
        assert_eq!(f.protect_max, 30.0);
        f.set_protect("45");
        assert_eq!(f.protect, "30");
    }
}
