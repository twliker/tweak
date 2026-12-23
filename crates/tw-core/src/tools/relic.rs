//! 렐릭 강화 계산 (기존 `shared/relicCalculator.ts`, 표기는 `relic-calculator-renderer.ts`).
//!
//! 기능 계약
//! - 단계 표: 신조의 렐릭 1~10강, 루나리아 렐릭 1~10강(능력치당 MAX·강화 재료·SEED(만)·진화 재료). 원본 표 그대로.
//! - 강화 확률: 공식 20×20 표 규칙(`getEnhanceProbability`). 0~2단계는 난이도가 단계 이하여도 10%.
//! - 기댓값: 단계마다 남은 성공 횟수 ÷ 확률만큼 시도하고, 목표 전 단계마다 진화(100% 성공, 능력치 계승)를 더한다.
//!   확률이 0인 단계에 남은 성공이 있으면 계산할 수 없다(`None`).
//! - 시뮬레이션: 같은 규칙으로 한 번씩 굴린다. 난수는 밖에서 넣는다(0 이상 1 미만).
//! - 입력은 범위 안으로 맞춘다(단계·목표·난이도 1~20·지금 합계 0~합계 MAX, 소수는 버림).
//! - 회귀: `tests/tools_golden.rs`(기존 모듈을 돌린 기대값).

use crate::xp_display::js_locale_digits;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    /// 펜던트 (능력치 5개)
    Right,
    /// 브레이슬릿 (능력치 4개)
    Left,
}

impl Side {
    pub fn stat_count(self) -> i64 {
        match self {
            Side::Right => 5,
            Side::Left => 4,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Side::Right => "right",
            Side::Left => "left",
        }
    }

    /// 능력치 이름 (화면 입력 칸)
    pub fn stats(self) -> &'static [(&'static str, &'static str)] {
        match self {
            Side::Right => &[
                ("stab", "찌르기 공격력"),
                ("slash", "베기 공격력"),
                ("magic", "마법 공격력"),
                ("hit", "명중률 보정"),
                ("critical", "크리티컬"),
            ],
            Side::Left => &[
                ("physical-defense", "물리 방어력"),
                ("magic-defense", "마법 방어력"),
                ("dodge", "회피율 보정"),
                ("agility", "민첩성 보정"),
            ],
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stage {
    pub id: String,
    pub sinjo: bool,
    pub level: u32,
    pub label: String,
    pub right_cap: i64,
    pub left_cap: i64,
    pub enhance_material: &'static str,
    pub enhance_material_count: f64,
    pub enhance_seed_man: f64,
    pub evolution_material: Option<&'static str>,
    pub evolution_material_count: f64,
    pub evolution_seed_man: f64,
}

const SINJO_CAPS: [(i64, i64); 10] = [
    (25, 20),
    (50, 45),
    (55, 50),
    (60, 60),
    (65, 65),
    (70, 70),
    (75, 75),
    (80, 80),
    (90, 90),
    (100, 100),
];
const SINJO_POWDER: [f64; 10] = [0., 5., 7., 10., 12., 14., 16., 17., 18., 19.];
const SINJO_ENHANCE_SEED: [f64; 10] = [
    0., 900., 1500., 1500., 1600., 1650., 1700., 1750., 1800., 1850.,
];
const SINJO_ESSENCE: [f64; 10] = [0., 3., 6., 10., 15., 21., 28., 36., 45., 54.];
const SINJO_EVOLUTION_SEED: [f64; 10] = [
    0., 14000., 16000., 18000., 20000., 22000., 24000., 26000., 28000., 30000.,
];
const LUNARIA_CAPS: [i64; 10] = [110, 120, 130, 140, 150, 160, 170, 180, 190, 200];
const LUNARIA_FRAGMENTS: [f64; 10] = [9., 11., 12., 14., 15., 18., 21., 24., 27., 30.];
const LUNARIA_ENHANCE_SEED: [f64; 10] = [
    2000., 2200., 2200., 2200., 2200., 2250., 2300., 2350., 2400., 2450.,
];
const LUNARIA_MOONSTONES: [f64; 10] = [1., 3., 6., 10., 15., 21., 28., 36., 45., 0.];
const LUNARIA_EVOLUTION_SEED: [f64; 10] = [
    10000., 12000., 14000., 16000., 18000., 20000., 22000., 24000., 26000., 0.,
];

pub const STAGE_COUNT: usize = 20;

/// 단계 표 (신조 1~10강, 루나리아 1~10강).
pub fn stages() -> Vec<Stage> {
    let mut out = Vec::with_capacity(STAGE_COUNT);
    for (i, (right, left)) in SINJO_CAPS.iter().enumerate() {
        out.push(Stage {
            id: format!("sinjo-{}", i + 1),
            sinjo: true,
            level: i as u32 + 1,
            label: format!("신조의 렐릭 {}강", i + 1),
            right_cap: *right,
            left_cap: *left,
            enhance_material: "응축 가루",
            enhance_material_count: SINJO_POWDER[i],
            enhance_seed_man: SINJO_ENHANCE_SEED[i],
            evolution_material: (i != 0).then_some("신조의 정수"),
            evolution_material_count: SINJO_ESSENCE[i],
            evolution_seed_man: SINJO_EVOLUTION_SEED[i],
        });
    }
    for (i, cap) in LUNARIA_CAPS.iter().enumerate() {
        out.push(Stage {
            id: format!("lunaria-{}", i + 1),
            sinjo: false,
            level: i as u32 + 1,
            label: format!("루나리아 렐릭 {}강", i + 1),
            right_cap: *cap,
            left_cap: *cap,
            enhance_material: "달의 파편",
            enhance_material_count: LUNARIA_FRAGMENTS[i],
            enhance_seed_man: LUNARIA_ENHANCE_SEED[i],
            evolution_material: (i != 9).then_some("월광석"),
            evolution_material_count: LUNARIA_MOONSTONES[i],
            evolution_seed_man: LUNARIA_EVOLUTION_SEED[i],
        });
    }
    out
}

pub fn stage_cap(index: usize, side: Side) -> i64 {
    let (right, left) = if index < 10 {
        SINJO_CAPS[index]
    } else {
        (LUNARIA_CAPS[index - 10], LUNARIA_CAPS[index - 10])
    };
    match side {
        Side::Right => right,
        Side::Left => left,
    }
}

/// 강화 성공 확률 (0~1).
pub fn enhance_probability(index: usize, difficulty: i64) -> f64 {
    let d = difficulty.clamp(1, 20);
    let s = index as i64;
    if s <= 2 && d <= s {
        return 0.1;
    }
    let delta = d - s;
    if delta < 0 {
        0.0
    } else if delta == 0 {
        0.1
    } else if delta <= 3 {
        0.2
    } else {
        ((20 + (delta - 3) * 2) as f64 / 100.0).min(1.0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Input {
    pub side: Side,
    pub current: f64,
    pub target: f64,
    pub difficulty: f64,
    pub current_total: f64,
}

/// 범위 안으로 맞춘 입력.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Checked {
    pub side: Side,
    pub current: usize,
    pub target: usize,
    pub difficulty: i64,
    pub current_total: i64,
}

fn trunc(v: f64) -> i64 {
    if v.is_finite() { v.trunc() as i64 } else { 0 }
}

pub fn check(input: &Input) -> Checked {
    let last = STAGE_COUNT as i64 - 1;
    let current = trunc(input.current).clamp(0, last) as usize;
    let target = trunc(input.target).min(last).max(current as i64) as usize;
    let max_total = stage_cap(current, input.side) * input.side.stat_count();
    Checked {
        side: input.side,
        current,
        target,
        difficulty: trunc(input.difficulty).clamp(1, 20),
        current_total: trunc(input.current_total).clamp(0, max_total),
    }
}

/// 소모량 (재료는 처음 나온 순서).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Cost {
    pub attempts: f64,
    pub successes: f64,
    pub seed_man: f64,
    pub materials: Vec<(String, f64)>,
    pub evolution_materials: Vec<(String, f64)>,
    pub evolutions: u32,
}

fn add(bucket: &mut Vec<(String, f64)>, name: Option<&str>, count: f64) {
    let Some(name) = name else { return };
    if count <= 0.0 {
        return;
    }
    match bucket.iter_mut().find(|(n, _)| n == name) {
        Some((_, c)) => *c += count,
        None => bucket.push((name.to_string(), count)),
    }
}

fn run(input: &Input, mut stage_cost: impl FnMut(&Stage, f64, f64, &mut Cost)) -> Option<Cost> {
    let input = check(input);
    let table = stages();
    let mut result = Cost::default();
    let mut inherited = input.current_total;
    let count = input.side.stat_count();
    for (index, stage) in table
        .iter()
        .enumerate()
        .take(input.target + 1)
        .skip(input.current)
    {
        let needed = (stage_cap(index, input.side) * count - inherited).max(0);
        let p = enhance_probability(index, input.difficulty);
        if needed > 0 && p <= 0.0 {
            return None;
        }
        stage_cost(stage, needed as f64, p, &mut result);
        inherited += needed;
        if index < input.target {
            result.evolutions += 1;
            result.seed_man += stage.evolution_seed_man;
            add(
                &mut result.evolution_materials,
                stage.evolution_material,
                stage.evolution_material_count,
            );
        }
    }
    Some(result)
}

/// 목표 MAX까지 평균 소모량.
pub fn expectation(input: &Input) -> Option<Cost> {
    run(input, |stage, needed, p, result| {
        let attempts = needed / if p == 0.0 { 1.0 } else { p };
        result.successes += needed;
        result.attempts += attempts;
        result.seed_man += attempts * stage.enhance_seed_man;
        add(
            &mut result.materials,
            Some(stage.enhance_material),
            attempts * stage.enhance_material_count,
        );
    })
}

/// 한 번 굴린 소모량. `random`은 0 이상 1 미만을 돌려준다.
pub fn simulate(input: &Input, random: &mut dyn FnMut() -> f64) -> Option<Cost> {
    run(input, |stage, needed, p, result| {
        let mut needed = needed;
        while needed > 0.0 {
            result.attempts += 1.0;
            result.seed_man += stage.enhance_seed_man;
            add(
                &mut result.materials,
                Some(stage.enhance_material),
                stage.enhance_material_count,
            );
            if random() < p {
                needed -= 1.0;
                result.successes += 1.0;
            }
        }
    })
}

/// 화면 표기 `formatSeed` (만 단위 값 → `1억 2,345만 6,789 SEED`).
pub fn format_seed(seed_man: f64) -> String {
    let mut remaining = (seed_man * 10_000.0).round().max(0.0);
    if remaining == 0.0 {
        return "0 SEED".into();
    }
    let mut parts = Vec::new();
    for (value, label) in [(1e12, "조"), (1e8, "억"), (1e4, "만")] {
        if remaining >= value {
            parts.push(format!(
                "{}{label}",
                js_locale_digits((remaining / value).floor(), 3)
            ));
            remaining %= value;
        }
    }
    if remaining > 0.0 {
        parts.push(js_locale_digits(remaining, 3));
    }
    format!("{} SEED", parts.join(" "))
}

/// 지금 단계 안내 (`refreshGuide`).
pub fn guide(input: &Input) -> (String, String) {
    let c = check(input);
    let cap = stage_cap(c.current, c.side);
    let max = cap * c.side.stat_count();
    (
        format!(
            "능력치당 MAX {cap} · 합계 MAX {} · 강화 성공 {}회 남음",
            js_locale_digits(max as f64, 0),
            js_locale_digits((max - c.current_total).max(0) as f64, 0)
        ),
        format!(
            "강화 성공 확률 {:.2}%",
            enhance_probability(c.current, c.difficulty) * 100.0
        ),
    )
}

/// 재료 목록 표기 (`costs`).
pub fn materials_text(cost: &Cost) -> Vec<String> {
    cost.materials
        .iter()
        .chain(&cost.evolution_materials)
        .map(|(name, count)| format!("{name} {}개", js_locale_digits(*count, 2)))
        .collect()
}
