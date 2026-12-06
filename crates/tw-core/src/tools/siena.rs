//! 시에나의 기운 강화 시뮬레이터 (기존 `siena-aura-renderer.ts`).
//!
//! 증폭(0~10단계, 단계마다 능력치 1칸, 3·7·10단계에 추가 옵션 칸), 능력치 재설정(잠금), 추가 옵션 재설정
//! (환류의 서: 열린 칸 전부, 정환의 서: 고른 칸 하나, 같은 종류는 두 칸에 나오지 않음), 자동 진행, 누적 비용·재료·횟수,
//! 기댓값을 기존과 같은 순서로 계산한다. 난수는 [`Random`]으로 받아 같은 난수면 기존과 같은 결과가 나온다.

use super::{js_number_string, js_round, locale};
use crate::xp_display::js_to_fixed;

/// `Math.random()` 대신 쓰는 난수 (0 이상 1 미만)
pub trait Random {
    fn next_f64(&mut self) -> f64;
}

/// 64비트 LCG (위 53비트 / 2^53). 골든 생성기와 같은 수열.
#[derive(Clone, Debug)]
pub struct Lcg(pub u64);

impl Random for Lcg {
    fn next_f64(&mut self) -> f64 {
        self.0 = self
            .0
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (self.0 >> 11) as f64 / (1u64 << 53) as f64
    }
}

pub const AMPLIFY_PROBABILITIES: [f64; 10] =
    [1.0, 0.8, 0.6, 0.4, 0.2, 0.1, 0.03, 0.02, 0.01, 0.005];
pub const AM_COST_SEED: [f64; 10] = [
    100000000.0,
    110000000.0,
    121000000.0,
    133100000.0,
    146410000.0,
    175692000.0,
    210830400.0,
    252996480.0,
    303595776.0,
    455393664.0,
];
pub const AM_COST_ELSO: [f64; 10] = [
    15000.0, 16500.0, 18150.0, 19965.0, 21961.0, 26354.0, 31625.0, 37950.0, 45540.0, 68310.0,
];
pub const AM_COST_POWDER: [f64; 10] = [10.0, 12.0, 14.0, 16.0, 19.0, 26.0, 36.0, 50.0, 70.0, 119.0];
pub const AM_COST_SOUL: [f64; 10] = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 2.0, 3.0];
pub const STAT_RESET_COST_SEED: [f64; 10] = [
    1000000.0, 2000000.0, 3000000.0, 4000000.0, 5000000.0, 6000000.0, 7000000.0, 8000000.0,
    9000000.0, 10000000.0,
];
pub const STAT_RESET_COST_ELSO: [f64; 10] = [
    150.0, 300.0, 450.0, 600.0, 750.0, 900.0, 1050.0, 1200.0, 1350.0, 1500.0,
];
pub const STAT_RESET_COST_HAMMER: [f64; 10] = [1.0, 1.0, 2.0, 2.0, 3.0, 3.0, 4.0, 4.0, 5.0, 5.0];
pub const EXTRA_RESET_ALL_SEED: f64 = 1000000.0;
pub const EXTRA_RESET_ALL_ELSO: f64 = 150.0;
pub const EXTRA_RESET_SINGLE_SEED: f64 = 100000000.0;
pub const EXTRA_RESET_SINGLE_ELSO: f64 = 15000.0;
/// 추가 옵션 칸이 열리는 단계
pub const EXTRA_SLOT_RANKS: [usize; 3] = [3, 7, 10];
pub const MAX_RANK: usize = 10;
const LOG_LIMIT: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Grade {
    Low,
    Mid,
    High,
}

impl Grade {
    pub const ALL: [Grade; 3] = [Grade::Low, Grade::Mid, Grade::High];
    pub fn label(self) -> &'static str {
        match self {
            Grade::Low => "하",
            Grade::Mid => "중",
            Grade::High => "상",
        }
    }
    /// 자동 목표 고르기 글 ("하 이상", "중 이상", "상")
    pub fn target_label(self) -> &'static str {
        match self {
            Grade::Low => "하 이상",
            Grade::Mid => "중 이상",
            Grade::High => "상",
        }
    }
    pub fn from_label(s: &str) -> Option<Grade> {
        Grade::ALL.into_iter().find(|g| g.label() == s)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EquipType {
    Weapon,
    Armor,
}

impl EquipType {
    pub fn label(self) -> &'static str {
        match self {
            EquipType::Weapon => "무기·손목",
            EquipType::Armor => "방어구",
        }
    }
    pub fn pool(self) -> &'static [StatOption] {
        match self {
            EquipType::Weapon => &WEAPON_STAT_POOL,
            EquipType::Armor => &ARMOR_STAT_POOL,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Currency {
    Seed,
    Elso,
}

impl Currency {
    pub fn upper(self) -> &'static str {
        match self {
            Currency::Seed => "SEED",
            Currency::Elso => "ELSO",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Amplify,
    Stats,
    Extra,
    Summary,
}

impl Tab {
    pub const ALL: [Tab; 4] = [Tab::Amplify, Tab::Stats, Tab::Extra, Tab::Summary];
    pub fn key(self) -> &'static str {
        match self {
            Tab::Amplify => "amplify",
            Tab::Stats => "stats",
            Tab::Extra => "extra",
            Tab::Summary => "summary",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Tab::Amplify => "증폭",
            Tab::Stats => "능력치",
            Tab::Extra => "추가 옵션",
            Tab::Summary => "통계",
        }
    }
}

/// 추가 옵션 재설정 재료
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExtraKind {
    /// 환류의 서 (열린 칸 전부)
    All,
    /// 정환의 서 (고른 칸 하나)
    Single,
}

impl ExtraKind {
    pub fn book(self) -> &'static str {
        match self {
            ExtraKind::All => "환류의 서",
            ExtraKind::Single => "정환의 서",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GradeRange {
    pub min: f64,
    pub max: f64,
    pub chance: f64,
}

const fn g(min: f64, max: f64, chance: f64) -> GradeRange {
    GradeRange { min, max, chance }
}

/// 능력치 종류 (등급 하·중·상 순)
#[derive(Debug)]
pub struct StatOption {
    pub name: &'static str,
    pub grades: [GradeRange; 3],
}

const fn weapon(name: &'static str, low: f64) -> StatOption {
    StatOption {
        name,
        grades: [g(1.0, 2.0, low), g(4.0, 5.0, 0.05), g(6.0, 10.0, 0.005)],
    }
}

const fn armor(name: &'static str, grades: [GradeRange; 3]) -> StatOption {
    StatOption { name, grades }
}

pub static WEAPON_STAT_POOL: [StatOption; 6] = [
    weapon("찌르기", 0.112),
    weapon("베기", 0.110),
    weapon("마공", 0.112),
    weapon("마방", 0.112),
    weapon("마법베기", 0.112),
    weapon("물복", 0.112),
];

const RESIST: [GradeRange; 3] = [g(1.0, 1.0, 0.03), g(2.0, 2.0, 0.02), g(3.0, 3.0, 0.006)];
const CRIT_RESIST: [GradeRange; 3] = [g(1.0, 1.0, 0.06), g(2.0, 2.0, 0.05), g(3.0, 3.0, 0.018)];
const RATE: [GradeRange; 3] = [g(1.0, 2.0, 0.06), g(3.0, 4.0, 0.05), g(5.0, 6.0, 0.018)];
const ARMOR_STAT: [GradeRange; 3] = [g(1.0, 3.0, 0.04), g(4.0, 6.0, 0.03), g(7.0, 10.0, 0.002)];

pub static ARMOR_STAT_POOL: [StatOption; 12] = [
    armor("물리 피해 저항", RESIST),
    armor("마법 피해 저항", RESIST),
    armor("크리 피격 감소", CRIT_RESIST),
    armor("명중률", RATE),
    armor("회피율", RATE),
    armor("찌르기", ARMOR_STAT),
    armor("베기", ARMOR_STAT),
    armor("마공", ARMOR_STAT),
    armor("물방", ARMOR_STAT),
    armor("마방", ARMOR_STAT),
    armor("명보", ARMOR_STAT),
    armor("민보", ARMOR_STAT),
];

/// 추가 옵션 종류 (등급 하·중·상 순)
#[derive(Debug)]
pub struct ExtraOption {
    pub group: &'static str,
    pub name: &'static str,
    pub unit: &'static str,
    pub grades: [GradeRange; 3],
}

const fn extra(
    group: &'static str,
    name: &'static str,
    unit: &'static str,
    grades: [GradeRange; 3],
) -> ExtraOption {
    ExtraOption {
        group,
        name,
        unit,
        grades,
    }
}

pub static EXTRA_OPTION_POOL: [ExtraOption; 9] = [
    extra(
        "공격력",
        "공격력 증가",
        "%",
        [
            g(1.0, 2.0, 0.009),
            g(3.0, 5.0, 0.0042),
            g(8.0, 10.0, 0.0005),
        ],
    ),
    extra(
        "방어력",
        "방어력 증가",
        "%",
        [g(1.0, 2.0, 0.05), g(3.0, 5.0, 0.03), g(8.0, 10.0, 0.0057)],
    ),
    extra(
        "스탯",
        "모든 스탯 증가",
        "",
        [
            g(5.0, 10.0, 0.05),
            g(11.0, 20.0, 0.03),
            g(21.0, 30.0, 0.005),
        ],
    ),
    extra(
        "중딜",
        "중딜레이 감소",
        "%",
        [g(0.5, 0.5, 0.004), g(1.0, 1.0, 0.001), g(2.0, 2.0, 0.0003)],
    ),
    extra(
        "방무",
        "방어 무시 공격 확률",
        "%",
        [g(1.0, 1.0, 0.004), g(2.0, 2.0, 0.001), g(3.0, 3.0, 0.0003)],
    ),
    extra(
        "HP",
        "HP 증가",
        "%",
        [g(5.0, 9.0, 0.1), g(10.0, 14.0, 0.08), g(15.0, 20.0, 0.06)],
    ),
    extra(
        "MP",
        "MP 증가",
        "%",
        [g(1.0, 5.0, 0.1), g(6.0, 10.0, 0.08), g(11.0, 15.0, 0.06)],
    ),
    extra(
        "SP",
        "SP 증가",
        "%",
        [g(1.0, 5.0, 0.1), g(6.0, 10.0, 0.08), g(11.0, 15.0, 0.06)],
    ),
    extra(
        "크리",
        "크리티컬 확률 증가",
        "%",
        [g(1.0, 3.0, 0.05), g(4.0, 7.0, 0.03), g(8.0, 10.0, 0.005)],
    ),
];

/// 추가 옵션 종류 이름 (없으면 종류 글 그대로)
pub fn extra_name(group: &str) -> String {
    EXTRA_OPTION_POOL
        .iter()
        .find(|o| o.group == group)
        .map(|o| o.name.to_string())
        .unwrap_or_else(|| group.to_string())
}

/// 부여된 능력치 한 칸
#[derive(Clone, Debug, PartialEq)]
pub struct Stat {
    pub name: &'static str,
    pub value: f64,
    pub grade: Grade,
    pub locked: bool,
}

/// 추가 옵션 칸의 누적 비용
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ExtraCost {
    pub seed: f64,
    pub elso: f64,
    pub book_all_seed: f64,
    pub book_all_elso: f64,
    pub book_single_seed: f64,
    pub book_single_elso: f64,
    pub book_all: f64,
    pub book_single: f64,
    pub attempts: f64,
}

/// 추가 옵션 칸
#[derive(Clone, Debug, PartialEq)]
pub struct ExtraSlot {
    pub name: &'static str,
    pub value: f64,
    pub unit: &'static str,
    pub group: &'static str,
    pub grade: Grade,
    pub open: bool,
    pub selected: bool,
    pub cost: ExtraCost,
}

impl ExtraSlot {
    pub fn closed() -> Self {
        Self {
            name: "미개방",
            value: 0.0,
            unit: "",
            group: "",
            grade: Grade::Low,
            open: false,
            selected: false,
            cost: ExtraCost::default(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LogKind {
    Success,
    Fail,
    Info,
    Error,
}

impl LogKind {
    pub fn key(self) -> &'static str {
        match self {
            LogKind::Success => "success",
            LogKind::Fail => "fail",
            LogKind::Info => "info",
            LogKind::Error => "error",
        }
    }
}

/// 기록 한 줄 (같은 글이 이어지면 횟수만 늘린다)
#[derive(Clone, Debug, PartialEq)]
pub struct LogEntry {
    pub time: String,
    pub message: String,
    pub kind: LogKind,
    pub count: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Auto {
    Amplify,
    Stats,
    Extra,
}

/// 누적 비용·재료·횟수
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Totals {
    pub seed_amplify: f64,
    pub elso_amplify: f64,
    pub seed_stats: f64,
    pub elso_stats: f64,
    pub seed_extra: f64,
    pub elso_extra: f64,
    pub powder: f64,
    pub soul: f64,
    pub hammer: f64,
    pub book_all: f64,
    pub book_single: f64,
    pub book_all_seed: f64,
    pub book_all_elso: f64,
    pub book_single_seed: f64,
    pub book_single_elso: f64,
    pub cnt_amplify: f64,
    pub cnt_stats: f64,
    pub cnt_extra: f64,
}

/// 시뮬레이터 상태
#[derive(Clone, Debug)]
pub struct Sim {
    pub rank: usize,
    pub equip: EquipType,
    pub currency: Currency,
    pub tab: Tab,
    pub stats: Vec<Stat>,
    pub extras: [ExtraSlot; 3],
    pub totals: Totals,
    /// 최근 기록이 앞
    pub log: Vec<LogEntry>,
    last_log: Option<(String, LogKind)>,
    /// 자동 강화 목표 단계
    pub target_rank: usize,
    /// 즉시 설정 단계 (3·7·10)
    pub instant_rank: usize,
    pub stat_target: &'static str,
    pub stat_grade: Grade,
    pub extra_kind: ExtraKind,
    pub extra_target: &'static str,
    pub extra_grade: Grade,
    running: Option<Auto>,
    stop_requested: bool,
    /// 기록 시각 글을 만든다 (앱은 지금 시각, 테스트는 빈 글)
    pub clock: fn() -> String,
}

impl Default for Sim {
    fn default() -> Self {
        Self::new()
    }
}

fn pick<'a, T>(items: &'a [(T, f64)], rng: &mut dyn Random) -> Option<&'a T> {
    let total = items.iter().fold(0.0, |s, (_, c)| s + c);
    let mut r = rng.next_f64() * total;
    for (item, chance) in items {
        if r < *chance {
            return Some(item);
        }
        r -= chance;
    }
    None
}

fn random_value(min: f64, max: f64, rng: &mut dyn Random) -> f64 {
    (rng.next_f64() * (max - min + 1.0)).floor() + min
}

/// 능력치 하나를 뽑는다.
pub fn draw_stat(equip: EquipType, rng: &mut dyn Random) -> Stat {
    let pool = equip.pool();
    let flat: Vec<((&StatOption, Grade), f64)> = pool
        .iter()
        .flat_map(|o| Grade::ALL.map(|g| ((o, g), o.grades[g as usize].chance)))
        .collect();
    match pick(&flat, rng) {
        Some(&(o, grade)) => {
            let r = o.grades[grade as usize];
            Stat {
                name: o.name,
                value: random_value(r.min, r.max, rng),
                grade,
                locked: false,
            }
        }
        None => Stat {
            name: pool[0].name,
            value: pool[0].grades[0].min,
            grade: Grade::Low,
            locked: false,
        },
    }
}

/// 추가 옵션 하나를 뽑는다 (`exclude` 종류는 빼고). 기존처럼 후보마다 값을 먼저 정한 뒤 고른다.
pub fn draw_extra(exclude: &[&str], rng: &mut dyn Random) -> ExtraSlot {
    let mut flat: Vec<(ExtraSlot, f64)> = Vec::new();
    for o in EXTRA_OPTION_POOL
        .iter()
        .filter(|o| !exclude.contains(&o.group))
    {
        for grade in Grade::ALL {
            let r = o.grades[grade as usize];
            let value = if r.min == r.max {
                r.min
            } else {
                random_value(r.min, r.max, rng)
            };
            let slot = ExtraSlot {
                name: o.name,
                value,
                unit: o.unit,
                group: o.group,
                grade,
                open: true,
                selected: false,
                cost: ExtraCost::default(),
            };
            flat.push((slot, r.chance));
        }
    }
    match pick(&flat, rng) {
        Some(s) => s.clone(),
        None => flat[0].0.clone(),
    }
}

/// 환류의 서 한 번에 목표(종류·등급 이상)가 나올 확률. 열린 칸을 차례로 뽑고 나온 종류는 다음 칸에서 빠진다.
pub fn extra_all_success_probability(open_count: usize, target: &str, grade: Grade) -> f64 {
    struct P {
        group: &'static str,
        weight: f64,
        valid: f64,
    }
    let min = grade as usize;
    let pool: Vec<P> = EXTRA_OPTION_POOL
        .iter()
        .map(|o| P {
            group: o.group,
            weight: o.grades.iter().fold(0.0, |s, g| s + g.chance),
            valid: if o.group == target {
                o.grades
                    .iter()
                    .enumerate()
                    .fold(0.0, |s, (i, g)| s + if i >= min { g.chance } else { 0.0 })
            } else {
                0.0
            },
        })
        .collect();
    fn chance(available: &[&P], remaining: usize, target: &str) -> f64 {
        if remaining == 0 {
            return 0.0;
        }
        let total = available.iter().fold(0.0, |s, o| s + o.weight);
        if total <= 0.0 {
            return 0.0;
        }
        let mut p = 0.0;
        for (i, o) in available.iter().enumerate() {
            if o.group == target {
                p += o.valid / total;
            } else if remaining > 1 {
                let rest: Vec<&P> = available
                    .iter()
                    .enumerate()
                    .filter(|&(j, _)| j != i)
                    .map(|(_, o)| *o)
                    .collect();
                p += o.weight / total * chance(&rest, remaining - 1, target);
            }
        }
        p
    }
    let all: Vec<&P> = pool.iter().collect();
    chance(&all, open_count, target)
}

/// 한국어 단위 표기 (`formatKoreanNumber`, 만 단위 아래는 `remainder`일 때만).
pub fn korean(num: f64, remainder: bool) -> String {
    if num == 0.0 {
        return "0".into();
    }
    const UNITS: [&str; 4] = ["", "만", "억", "조"];
    let sign = if num < 0.0 { "-" } else { "" };
    let orig = num.abs();
    let mut n = orig;
    let mut parts: Vec<String> = Vec::new();
    for (i, unit) in UNITS.iter().enumerate() {
        let chunk = n % 10000.0;
        if chunk > 0.0 && !(i == 0 && !remainder && orig >= 10000.0) {
            parts.insert(0, format!("{}{unit}", locale(chunk)));
        }
        n = (n / 10000.0).floor();
        if n == 0.0 {
            break;
        }
    }
    if parts.is_empty() {
        return format!("{sign}{}", locale(orig));
    }
    format!("{sign}{}", parts.join(" "))
}

/// 자리 고정 한국어 표기 (`formatFixedKorean`, "N조 XXXX억 XXXX만 XXXX").
pub fn korean_fixed(num: f64) -> String {
    if num == 0.0 {
        return "0".into();
    }
    let n = num.abs();
    if n < 10000.0 {
        return locale(n);
    }
    let jo = (n / 1e12).floor();
    let eok = ((n % 1e12) / 1e8).floor();
    let man = ((n % 1e8) / 1e4).floor();
    let rem = n % 1e4;
    let pad = |v: f64| format!("{:0>4}", js_number_string(v));
    let text = if jo > 0.0 {
        format!(
            "{}조 {}억 {}만 {}",
            locale(jo),
            pad(eok),
            pad(man),
            pad(rem)
        )
    } else if eok > 0.0 {
        format!("{}억 {}만 {}", locale(eok), pad(man), pad(rem))
    } else {
        format!("{}만 {}", locale(man), pad(rem))
    };
    format!("{}{}", if num < 0.0 { "-" } else { "" }, text.trim())
}

/// 위 요약 글
#[derive(Clone, Debug, PartialEq)]
pub struct Header {
    pub rank: String,
    pub rate: String,
    pub stat_count: String,
    pub extra_count: String,
    pub lock: String,
}

/// 지금 동작 한 번의 비용
#[derive(Clone, Debug, PartialEq)]
pub enum CostPanel {
    Note(&'static str),
    Pay {
        currency: Currency,
        amount: String,
        materials: String,
    },
}

impl CostPanel {
    pub fn texts(&self) -> Vec<String> {
        match self {
            CostPanel::Note(t) => vec![t.to_string()],
            CostPanel::Pay {
                currency,
                amount,
                materials,
            } => vec![
                "소모 재화".into(),
                format!("{amount} {}", currency.upper()),
                "필요 재료".into(),
                materials.clone(),
            ],
        }
    }
}

pub const SUMMARY_GUIDE: [&str; 3] = [
    "좌측 상단의 기능 탭(증폭, 능력치, 추가 옵션)을 선택하시면, 각 기능에 맞는 맞춤형 기댓값과 소모 내역을 확인할 수 있습니다.",
    "💡 즉시 설정 팁",
    "상단의 '즉시 설정' 버튼을 이용하면 재화 소모 없이 원하는 단계(3/7/10단계)로 시에나를 강화시켜, 추가 옵션이나 능력치 재설정 기댓값을 빠르게 테스트할 수 있습니다.",
];

/// 기댓값 칸
#[derive(Clone, Debug, PartialEq)]
pub enum Expectation {
    /// 가운데 안내 글 (경고면 `true`)
    Message(String, bool),
    Reached,
    Table {
        title: String,
        rows: Vec<(String, String)>,
        note: String,
    },
    Guide,
}

impl Expectation {
    pub fn texts(&self) -> Vec<String> {
        match self {
            Expectation::Message(t, _) => vec![t.clone()],
            Expectation::Reached => vec!["목표 단계 도달 완료".into()],
            Expectation::Table { title, rows, note } => {
                let mut v = vec![title.clone()];
                for (l, r) in rows {
                    v.push(l.clone());
                    v.push(r.clone());
                }
                v.push(note.clone());
                v
            }
            Expectation::Guide => SUMMARY_GUIDE.iter().map(|s| s.to_string()).collect(),
        }
    }
}

fn count_text(v: f64) -> String {
    format!("{}회", locale(js_round(v)))
}

impl Sim {
    pub fn new() -> Self {
        Self {
            rank: 0,
            equip: EquipType::Weapon,
            currency: Currency::Seed,
            tab: Tab::Amplify,
            stats: Vec::new(),
            extras: [
                ExtraSlot::closed(),
                ExtraSlot::closed(),
                ExtraSlot::closed(),
            ],
            totals: Totals::default(),
            log: Vec::new(),
            last_log: None,
            target_rank: MAX_RANK,
            instant_rank: MAX_RANK,
            stat_target: WEAPON_STAT_POOL[0].name,
            stat_grade: Grade::Low,
            extra_kind: ExtraKind::All,
            extra_target: EXTRA_OPTION_POOL[0].group,
            extra_grade: Grade::Low,
            running: None,
            stop_requested: false,
            clock: String::new,
        }
    }

    pub fn running(&self) -> Option<Auto> {
        self.running
    }

    pub fn lock_count(&self) -> usize {
        self.stats.iter().filter(|s| s.locked).count()
    }

    pub fn max_lock(&self) -> usize {
        self.rank.saturating_sub(1)
    }

    pub fn open_count(&self) -> usize {
        self.extras.iter().filter(|o| o.open).count()
    }

    fn selected_open(&self) -> Option<usize> {
        self.extras.iter().position(|o| o.selected && o.open)
    }

    fn add_log(&mut self, message: impl Into<String>, kind: LogKind) {
        let message = message.into();
        if self.last_log.as_ref() == Some(&(message.clone(), kind)) {
            if let Some(top) = self.log.first_mut() {
                top.count += 1;
            }
            return;
        }
        self.last_log = Some((message.clone(), kind));
        self.log.insert(
            0,
            LogEntry {
                time: (self.clock)(),
                message,
                kind,
                count: 1,
            },
        );
        if self.log.len() > LOG_LIMIT {
            self.log.pop();
        }
    }

    // --- 고르기 ---

    pub fn set_tab(&mut self, tab: Tab) {
        if self.running.is_none() {
            self.tab = tab;
        }
    }

    pub fn set_equip(&mut self, equip: EquipType) {
        if self.running.is_some() {
            return;
        }
        self.equip = equip;
        self.reset();
        if !equip.pool().iter().any(|o| o.name == self.stat_target) {
            self.stat_target = equip.pool()[0].name;
        }
        self.add_log(
            format!("장비 부위 변경: [{}]", equip.label()),
            LogKind::Info,
        );
    }

    pub fn set_currency(&mut self, c: Currency) {
        if self.running.is_none() {
            self.currency = c;
        }
    }

    pub fn set_target_rank(&mut self, n: usize) {
        if self.running.is_none() && (1..=MAX_RANK).contains(&n) {
            self.target_rank = n;
        }
    }

    pub fn set_instant_rank(&mut self, n: usize) {
        if self.running.is_none() && EXTRA_SLOT_RANKS.contains(&n) {
            self.instant_rank = n;
        }
    }

    /// 자동 능력치 목표 (지금 부위에 있는 이름만)
    pub fn set_stat_target(&mut self, name: &str, grade: Grade) {
        if self.running.is_some() {
            return;
        }
        if let Some(o) = self.equip.pool().iter().find(|o| o.name == name) {
            self.stat_target = o.name;
            self.stat_grade = grade;
        }
    }

    pub fn set_extra_kind(&mut self, kind: ExtraKind) {
        if self.running.is_none() {
            self.extra_kind = kind;
        }
    }

    pub fn set_extra_target(&mut self, group: &str, grade: Grade) {
        if self.running.is_some() {
            return;
        }
        if let Some(o) = EXTRA_OPTION_POOL.iter().find(|o| o.group == group) {
            self.extra_target = o.group;
            self.extra_grade = grade;
        }
    }

    // --- 동작 ---

    fn unlock_extra(&mut self, i: usize, rng: &mut dyn Random) {
        if self.extras[i].open {
            return;
        }
        let used: Vec<&str> = self
            .extras
            .iter()
            .filter(|o| o.open && !o.group.is_empty())
            .map(|o| o.group)
            .collect();
        let drawn = draw_extra(&used, rng);
        let old = &self.extras[i];
        self.extras[i] = ExtraSlot {
            selected: old.selected,
            cost: old.cost,
            ..drawn
        };
    }

    /// 비용 없이 고른 단계로 (능력치는 모두 새로 뽑는다)
    pub fn instant_set_rank(&mut self, rng: &mut dyn Random) {
        if self.running.is_some() {
            return;
        }
        let target = self.instant_rank;
        if self.rank >= target {
            self.add_log(format!("이미 {target}단계 이상입니다."), LogKind::Error);
            return;
        }
        self.rank = target;
        self.stats = (0..target).map(|_| draw_stat(self.equip, rng)).collect();
        for (i, r) in EXTRA_SLOT_RANKS.iter().enumerate() {
            if self.rank >= *r {
                self.unlock_extra(i, rng);
            }
        }
        self.add_log(
            format!("[즉시 설정] {target}단계로 설정되었습니다. (비용 소모 없음)"),
            LogKind::Info,
        );
    }

    fn amplify_once(&mut self, rng: &mut dyn Random) -> bool {
        let r = self.rank;
        match self.currency {
            Currency::Seed => self.totals.seed_amplify += AM_COST_SEED[r],
            Currency::Elso => self.totals.elso_amplify += AM_COST_ELSO[r],
        }
        self.totals.powder += AM_COST_POWDER[r];
        self.totals.soul += AM_COST_SOUL[r];
        self.totals.cnt_amplify += 1.0;
        if rng.next_f64() < AMPLIFY_PROBABILITIES[r] {
            self.rank += 1;
            self.stats.push(draw_stat(self.equip, rng));
            if let Some(i) = EXTRA_SLOT_RANKS.iter().position(|&x| x == self.rank) {
                self.unlock_extra(i, rng);
            }
            self.add_log(format!("{}단계 증폭 성공!", self.rank), LogKind::Success);
            true
        } else {
            self.add_log(format!("{}단계 증폭 실패", self.rank + 1), LogKind::Fail);
            false
        }
    }

    /// 증폭 한 번. 시도했으면 성공 여부.
    pub fn amplify(&mut self, rng: &mut dyn Random) -> Option<bool> {
        if self.rank >= MAX_RANK || self.running.is_some() {
            return None;
        }
        Some(self.amplify_once(rng))
    }

    fn reset_stats_inner(&mut self, auto: bool, rng: &mut dyn Random) {
        if self.rank == 0 || (self.running.is_some() && !auto) {
            return;
        }
        let locks = self.lock_count();
        if locks == 10 {
            return;
        }
        match self.currency {
            Currency::Seed => self.totals.seed_stats += STAT_RESET_COST_SEED[locks],
            Currency::Elso => self.totals.elso_stats += STAT_RESET_COST_ELSO[locks],
        }
        self.totals.hammer += STAT_RESET_COST_HAMMER[locks];
        self.totals.cnt_stats += 1.0;
        let equip = self.equip;
        for s in self.stats.iter_mut().filter(|s| !s.locked) {
            *s = draw_stat(equip, rng);
        }
        self.add_log(
            format!("능력치 재설정 완료 (잠금: {locks}개)"),
            LogKind::Info,
        );
    }

    /// 잠그지 않은 능력치를 다시 뽑는다.
    pub fn reset_stats(&mut self, rng: &mut dyn Random) {
        self.reset_stats_inner(false, rng);
    }

    pub fn toggle_lock(&mut self, i: usize) {
        if i >= self.stats.len() || self.running.is_some() {
            return;
        }
        let max = self.max_lock();
        if !self.stats[i].locked && self.lock_count() >= max {
            self.add_log(
                format!("현재 단계에서는 최대 {max}개까지만 잠글 수 있습니다."),
                LogKind::Error,
            );
            return;
        }
        self.stats[i].locked = !self.stats[i].locked;
    }

    pub fn select_extra(&mut self, i: usize) {
        if i >= self.extras.len() || !self.extras[i].open || self.running.is_some() {
            return;
        }
        for (j, o) in self.extras.iter_mut().enumerate() {
            o.selected = j == i;
        }
    }

    fn reset_extra_inner(&mut self, auto: bool, rng: &mut dyn Random) {
        if self.running.is_some() && !auto {
            return;
        }
        if self.open_count() == 0 {
            return;
        }
        let seed_paid = self.currency == Currency::Seed;
        match self.extra_kind {
            ExtraKind::All => {
                let cs = if seed_paid { EXTRA_RESET_ALL_SEED } else { 0.0 };
                let ce = if seed_paid { 0.0 } else { EXTRA_RESET_ALL_ELSO };
                if seed_paid {
                    self.totals.seed_extra += EXTRA_RESET_ALL_SEED;
                } else {
                    self.totals.elso_extra += EXTRA_RESET_ALL_ELSO;
                }
                self.totals.book_all += 1.0;
                self.totals.book_all_seed += cs;
                self.totals.book_all_elso += ce;
                let mut used: Vec<&'static str> = Vec::new();
                for i in 0..self.extras.len() {
                    if !self.extras[i].open {
                        continue;
                    }
                    let drawn = draw_extra(&used, rng);
                    used.push(drawn.group);
                    let old = &self.extras[i];
                    let c = old.cost;
                    let cost = ExtraCost {
                        seed: c.seed + cs,
                        elso: c.elso + ce,
                        book_all_seed: c.book_all_seed + cs,
                        book_all_elso: c.book_all_elso + ce,
                        book_all: c.book_all + 1.0,
                        attempts: c.attempts + 1.0,
                        ..c
                    };
                    self.extras[i] = ExtraSlot {
                        selected: old.selected,
                        cost,
                        ..drawn
                    };
                }
            }
            ExtraKind::Single => {
                let Some(t) = self.selected_open() else {
                    if !auto {
                        self.add_log("재설정할 옵션 슬롯을 선택해주세요.", LogKind::Error);
                    }
                    return;
                };
                let cs = if seed_paid {
                    EXTRA_RESET_SINGLE_SEED
                } else {
                    0.0
                };
                let ce = if seed_paid {
                    0.0
                } else {
                    EXTRA_RESET_SINGLE_ELSO
                };
                if seed_paid {
                    self.totals.seed_extra += EXTRA_RESET_SINGLE_SEED;
                } else {
                    self.totals.elso_extra += EXTRA_RESET_SINGLE_ELSO;
                }
                self.totals.book_single += 1.0;
                self.totals.book_single_seed += cs;
                self.totals.book_single_elso += ce;
                let used: Vec<&str> = self
                    .extras
                    .iter()
                    .enumerate()
                    .filter(|&(i, o)| o.open && i != t)
                    .map(|(_, o)| o.group)
                    .collect();
                let drawn = draw_extra(&used, rng);
                let c = self.extras[t].cost;
                let cost = ExtraCost {
                    seed: c.seed + cs,
                    elso: c.elso + ce,
                    book_single_seed: c.book_single_seed + cs,
                    book_single_elso: c.book_single_elso + ce,
                    book_single: c.book_single + 1.0,
                    attempts: c.attempts + 1.0,
                    ..c
                };
                self.extras[t] = ExtraSlot {
                    selected: true,
                    cost,
                    ..drawn
                };
            }
        }
        self.totals.cnt_extra += 1.0;
        if !auto {
            let kind = match self.extra_kind {
                ExtraKind::All => "전체",
                ExtraKind::Single => "지정",
            };
            self.add_log(format!("추가 옵션 재설정 완료 ({kind})"), LogKind::Info);
        }
    }

    /// 추가 옵션을 다시 뽑는다 (환류의 서·정환의 서).
    pub fn reset_extra(&mut self, rng: &mut dyn Random) {
        self.reset_extra_inner(false, rng);
    }

    /// 한 칸의 정환의 서 누적 비용을 지운다.
    pub fn reset_slot_single_cost(&mut self, i: usize) {
        if self.running.is_some() || i >= self.extras.len() || !self.extras[i].open {
            return;
        }
        let c = self.extras[i].cost;
        let t = &mut self.totals;
        t.seed_extra -= c.book_single_seed;
        t.elso_extra -= c.book_single_elso;
        t.cnt_extra -= c.book_single;
        t.book_single -= c.book_single;
        t.book_single_seed -= c.book_single_seed;
        t.book_single_elso -= c.book_single_elso;
        let cost = &mut self.extras[i].cost;
        cost.attempts -= c.book_single;
        cost.seed -= c.book_single_seed;
        cost.elso -= c.book_single_elso;
        cost.book_single = 0.0;
        cost.book_single_seed = 0.0;
        cost.book_single_elso = 0.0;
        self.add_log(
            format!("슬롯 {}의 정환의 서 누적 비용이 초기화되었습니다.", i + 1),
            LogKind::Info,
        );
    }

    /// 환류의 서 누적 비용을 모두 지운다.
    pub fn reset_all_cost(&mut self) {
        if self.running.is_some() {
            return;
        }
        let t = &mut self.totals;
        t.seed_extra -= t.book_all_seed;
        t.elso_extra -= t.book_all_elso;
        t.cnt_extra -= t.book_all;
        t.book_all = 0.0;
        t.book_all_seed = 0.0;
        t.book_all_elso = 0.0;
        for o in self.extras.iter_mut().filter(|o| o.open) {
            let c = &mut o.cost;
            c.attempts -= c.book_all;
            c.seed -= c.book_all_seed;
            c.elso -= c.book_all_elso;
            c.book_all = 0.0;
            c.book_all_seed = 0.0;
            c.book_all_elso = 0.0;
        }
        self.add_log(
            "환류의 서 누적 비용이 일괄 초기화되었습니다.",
            LogKind::Info,
        );
    }

    /// 처음 상태로 (누적 비용·기록도 지운다)
    pub fn reset(&mut self) {
        if self.running.is_some() {
            return;
        }
        self.rank = 0;
        self.stats.clear();
        self.extras = [
            ExtraSlot::closed(),
            ExtraSlot::closed(),
            ExtraSlot::closed(),
        ];
        self.totals = Totals::default();
        self.log.clear();
        self.last_log = None;
    }

    // --- 자동 ---

    /// 자동 진행을 시작한다 (시작하지 못하면 `false`, 이미 진행 중이면 멈춤 요청).
    pub fn start_auto(&mut self, kind: Auto) -> bool {
        if self.running.is_some() {
            self.stop_requested = true;
            return false;
        }
        match kind {
            Auto::Amplify => {
                if self.rank >= self.target_rank {
                    return false;
                }
            }
            Auto::Stats => {
                if self.rank == 0 {
                    return false;
                }
            }
            Auto::Extra => {
                if self.open_count() == 0 {
                    self.add_log("개방된 추가 옵션 슬롯이 없습니다.", LogKind::Error);
                    return false;
                }
                if self.extra_kind == ExtraKind::Single {
                    let Some(t) = self.selected_open() else {
                        self.add_log("재설정할 옵션 슬롯을 선택해주세요.", LogKind::Error);
                        return false;
                    };
                    let target = self.extra_target;
                    if self
                        .extras
                        .iter()
                        .enumerate()
                        .any(|(i, o)| i != t && o.open && o.group == target)
                    {
                        self.add_log(
                            format!(
                                "이미 다른 슬롯에 [{}] 옵션이 존재합니다. 중복 등장이 불가능하므로 목표를 변경해주세요.",
                                extra_name(target)
                            ),
                            LogKind::Error,
                        );
                        return false;
                    }
                }
            }
        }
        self.running = Some(kind);
        self.stop_requested = false;
        true
    }

    /// 진행 중인 자동을 멈추게 한다 (다음 걸음에서 멈춘다).
    pub fn stop_auto(&mut self) {
        if self.running.is_some() {
            self.stop_requested = true;
        }
    }

    pub fn stop_requested(&self) -> bool {
        self.stop_requested
    }

    fn finish_auto(&mut self) -> bool {
        self.running = None;
        false
    }

    /// 자동 한 걸음. 아직 진행 중이면 `true`.
    pub fn auto_step(&mut self, rng: &mut dyn Random) -> bool {
        let Some(kind) = self.running else {
            return false;
        };
        if self.stop_requested {
            return self.finish_auto();
        }
        match kind {
            Auto::Amplify => {
                if self.rank >= self.target_rank {
                    return self.finish_auto();
                }
                self.amplify_once(rng);
                true
            }
            Auto::Stats => {
                self.reset_stats_inner(true, rng);
                let (name, min) = (self.stat_target, self.stat_grade);
                if self
                    .stats
                    .iter()
                    .any(|s| !s.locked && s.name == name && s.grade >= min)
                {
                    self.add_log(
                        format!("목표 능력치 획득: [{name} ({} 이상)]", min.label()),
                        LogKind::Success,
                    );
                    return self.finish_auto();
                }
                true
            }
            Auto::Extra => {
                self.reset_extra_inner(true, rng);
                let (group, min) = (self.extra_target, self.extra_grade);
                let hit = |o: &ExtraSlot| o.open && o.group == group && o.grade >= min;
                let found = match self.extra_kind {
                    ExtraKind::All => self.extras.iter().any(hit),
                    ExtraKind::Single => self
                        .extras
                        .iter()
                        .find(|o| o.selected && o.open)
                        .is_some_and(hit),
                };
                if found {
                    self.add_log(
                        format!(
                            "목표 추가 옵션 획득: [{} ({} 이상)]",
                            extra_name(group),
                            min.label()
                        ),
                        LogKind::Success,
                    );
                    return self.finish_auto();
                }
                true
            }
        }
    }

    // --- 보이는 값 ---

    pub fn header(&self) -> Header {
        Header {
            rank: self.rank.to_string(),
            rate: if self.rank >= MAX_RANK {
                "MAX".into()
            } else {
                format!(
                    "{}%",
                    js_to_fixed(AMPLIFY_PROBABILITIES[self.rank] * 100.0, 1)
                )
            },
            stat_count: format!("{} / 10", self.stats.len()),
            extra_count: format!("{} / 3", self.open_count()),
            lock: format!("{} / {}", self.lock_count(), self.max_lock()),
        }
    }

    fn money(&self, seed: f64, elso: f64) -> String {
        match self.currency {
            Currency::Seed => korean(seed, false),
            Currency::Elso => korean(elso, true),
        }
    }

    pub fn cost_panel(&self) -> CostPanel {
        let currency = self.currency;
        match self.tab {
            Tab::Amplify if self.rank >= MAX_RANK => CostPanel::Note("최고 단계 달성"),
            Tab::Amplify => {
                let r = self.rank;
                CostPanel::Pay {
                    currency,
                    amount: self.money(AM_COST_SEED[r], AM_COST_ELSO[r]),
                    materials: format!(
                        "힌덴의 가루 {}개, 장인의 혼 {}개",
                        js_number_string(AM_COST_POWDER[r]),
                        js_number_string(AM_COST_SOUL[r])
                    ),
                }
            }
            Tab::Stats => {
                let l = self.lock_count();
                CostPanel::Pay {
                    currency,
                    amount: self.money(STAT_RESET_COST_SEED[l], STAT_RESET_COST_ELSO[l]),
                    materials: format!(
                        "에이라의 망치 {}개",
                        js_number_string(STAT_RESET_COST_HAMMER[l])
                    ),
                }
            }
            Tab::Extra => {
                let (s, e) = match self.extra_kind {
                    ExtraKind::All => (EXTRA_RESET_ALL_SEED, EXTRA_RESET_ALL_ELSO),
                    ExtraKind::Single => (EXTRA_RESET_SINGLE_SEED, EXTRA_RESET_SINGLE_ELSO),
                };
                CostPanel::Pay {
                    currency,
                    amount: match currency {
                        Currency::Seed => korean(s, false),
                        Currency::Elso => korean_fixed(e),
                    },
                    materials: format!("{} 1개", self.extra_kind.book()),
                }
            }
            Tab::Summary => CostPanel::Note("모든 기능의 소모 내역이 합산됩니다"),
        }
    }

    pub fn expectation(&self) -> Expectation {
        match self.tab {
            Tab::Amplify => self.amplify_expectation(),
            Tab::Stats => self.stats_expectation(),
            Tab::Extra => self.extra_expectation(),
            Tab::Summary => Expectation::Guide,
        }
    }

    fn amplify_expectation(&self) -> Expectation {
        let target = self.target_rank;
        if self.rank >= target {
            return Expectation::Reached;
        }
        let (mut attempts, mut seed, mut elso, mut powder, mut soul) = (0.0, 0.0, 0.0, 0.0, 0.0);
        for i in self.rank..target {
            let a = 1.0 / AMPLIFY_PROBABILITIES[i];
            attempts += a;
            seed += AM_COST_SEED[i] * a;
            elso += AM_COST_ELSO[i] * a;
            powder += AM_COST_POWDER[i] * a;
            soul += AM_COST_SOUL[i] * a;
        }
        let mut rows = vec![
            ("예상 시도 횟수".to_string(), count_text(attempts)),
            ("예상 SEED".into(), korean(seed.floor(), false)),
            ("예상 ELSO".into(), korean(elso.floor(), true)),
            (
                "예상 힌덴의 가루".into(),
                format!("{}개", locale(powder.floor())),
            ),
        ];
        if soul > 0.0 {
            rows.push((
                "예상 장인의 혼".into(),
                format!("{}개", locale(soul.floor())),
            ));
        }
        Expectation::Table {
            title: format!("{target}단계 도달 예상 비용"),
            rows,
            note: "* 수학적 확률에 기반한 평균 수치입니다.".into(),
        }
    }

    fn stats_expectation(&self) -> Expectation {
        let pool = self.equip.pool();
        let (name, min) = (self.stat_target, self.stat_grade);
        let flat: Vec<(&str, Grade, f64)> = pool
            .iter()
            .flat_map(|o| Grade::ALL.map(|g| (o.name, g, o.grades[g as usize].chance)))
            .collect();
        let total = flat.iter().fold(0.0, |s, x| s + x.2);
        let valid = flat
            .iter()
            .filter(|x| x.0 == name && x.1 >= min)
            .fold(0.0, |s, x| s + x.2);
        let p = valid / total;
        if self.stats.is_empty() {
            return Expectation::Message(
                "증폭으로 능력치를 개방하면 재설정 기댓값을 확인할 수 있습니다.".into(),
                false,
            );
        }
        let locks = self.lock_count();
        let rolls = self.stats.len() - locks;
        if rolls == 0 {
            return Expectation::Message("모든 능력치가 잠겨있습니다.".into(), false);
        }
        let at_least_one = 1.0 - (1.0 - p).powf(rolls as f64);
        let attempts = 1.0 / at_least_one;
        Expectation::Table {
            title: format!("[{name} {} 이상] 획득 예상", min.label()),
            rows: vec![
                ("예상 시도 횟수".into(), count_text(attempts)),
                (
                    "예상 SEED".into(),
                    korean((STAT_RESET_COST_SEED[locks] * attempts).floor(), false),
                ),
                (
                    "예상 ELSO".into(),
                    korean((STAT_RESET_COST_ELSO[locks] * attempts).floor(), true),
                ),
                (
                    "예상 에이라의 망치".into(),
                    format!(
                        "{}개",
                        locale((STAT_RESET_COST_HAMMER[locks] * attempts).floor())
                    ),
                ),
                (
                    "1회 시도 시 획득률".into(),
                    format!("{}%", js_to_fixed(at_least_one * 100.0, 2)),
                ),
            ],
            note: "* 잠금 상태를 반영한 기댓값입니다.".into(),
        }
    }

    fn extra_expectation(&self) -> Expectation {
        let (group, min) = (self.extra_target, self.extra_grade);
        let name = extra_name(group);
        let title = format!("[{name} {} 이상] 획득 예상", min.label());
        let open = self.open_count();
        if open == 0 {
            return Expectation::Message("개방된 추가 옵션 슬롯이 없습니다.".into(), false);
        }
        match self.extra_kind {
            ExtraKind::Single => {
                let Some(t) = self.selected_open() else {
                    return Expectation::Message(
                        "재설정할 옵션 슬롯을 선택해주세요.".into(),
                        false,
                    );
                };
                let others: Vec<&str> = self
                    .extras
                    .iter()
                    .enumerate()
                    .filter(|&(i, o)| o.open && i != t)
                    .map(|(_, o)| o.group)
                    .collect();
                if others.contains(&group) {
                    return Expectation::Message(
                        format!(
                            "이미 다른 슬롯에 [{name}] 옵션이 존재하여 중복 등장할 수 없습니다."
                        ),
                        true,
                    );
                }
                let (mut valid, mut total) = (0.0, 0.0);
                for o in EXTRA_OPTION_POOL
                    .iter()
                    .filter(|o| !others.contains(&o.group))
                {
                    for grade in Grade::ALL {
                        let c = o.grades[grade as usize].chance;
                        total += c;
                        if o.group == group && grade >= min {
                            valid += c;
                        }
                    }
                }
                let p = valid / total;
                let attempts = if p > 0.0 { 1.0 / p } else { 0.0 };
                Expectation::Table {
                    title,
                    rows: vec![
                        ("정환의 서 예상 시도".into(), count_text(attempts)),
                        (
                            "예상 SEED".into(),
                            korean((EXTRA_RESET_SINGLE_SEED * attempts).floor(), false),
                        ),
                        (
                            "예상 ELSO".into(),
                            korean_fixed((EXTRA_RESET_SINGLE_ELSO * attempts).floor()),
                        ),
                        (
                            "1회 시도 시 획득률".into(),
                            format!("{}%", js_to_fixed(p * 100.0, 2)),
                        ),
                    ],
                    note: "* 지정된 단일 슬롯 기준 확률입니다.".into(),
                }
            }
            ExtraKind::All => {
                let p = extra_all_success_probability(open, group, min);
                let attempts = 1.0 / p;
                Expectation::Table {
                    title,
                    rows: vec![
                        ("환류의 서 예상 시도".into(), count_text(attempts)),
                        (
                            "예상 SEED".into(),
                            korean((EXTRA_RESET_ALL_SEED * attempts).floor(), false),
                        ),
                        (
                            "예상 ELSO".into(),
                            korean_fixed((EXTRA_RESET_ALL_ELSO * attempts).floor()),
                        ),
                        (
                            format!("1회(슬롯{open}개) 시 획득률"),
                            format!("{}%", js_to_fixed(p * 100.0, 2)),
                        ),
                    ],
                    note: format!("* 슬롯 {open}개 개방 기준 기댓값입니다."),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lock_limit_and_amplify_cost() {
        let mut sim = Sim::new();
        let mut rng = Lcg(7);
        assert_eq!(sim.amplify(&mut rng), Some(true), "0→1단계는 100%");
        assert_eq!(sim.totals.seed_amplify, 1e8);
        assert_eq!(sim.totals.powder, 10.0);
        sim.toggle_lock(0);
        assert!(!sim.stats[0].locked, "1단계는 잠글 수 없다");
        assert_eq!(sim.log[0].kind, LogKind::Error);
        sim.toggle_lock(0);
        assert_eq!(sim.log[0].count, 2, "같은 기록은 횟수만 는다");
    }

    #[test]
    fn instant_rank_opens_extra_slots() {
        let mut sim = Sim::new();
        let mut rng = Lcg(3);
        sim.set_instant_rank(7);
        sim.instant_set_rank(&mut rng);
        assert_eq!(sim.rank, 7);
        assert_eq!(sim.stats.len(), 7);
        assert_eq!(sim.open_count(), 2);
        assert_ne!(sim.extras[0].group, sim.extras[1].group);
        assert_eq!(sim.totals, Totals::default(), "비용 없음");
    }

    #[test]
    fn auto_extra_needs_selection_in_single_mode() {
        let mut sim = Sim::new();
        let mut rng = Lcg(5);
        sim.instant_set_rank(&mut rng);
        sim.set_extra_kind(ExtraKind::Single);
        assert!(!sim.start_auto(Auto::Extra));
        assert_eq!(sim.log[0].message, "재설정할 옵션 슬롯을 선택해주세요.");
        sim.select_extra(1);
        let own = sim.extras[1].group;
        sim.set_extra_target(own, Grade::Low);
        assert!(sim.start_auto(Auto::Extra));
        assert!(!sim.start_auto(Auto::Stats), "진행 중에 누르면 멈춤 요청");
        assert!(sim.stop_requested());
        assert!(!sim.auto_step(&mut rng));
        assert_eq!(sim.running(), None);
    }
}
