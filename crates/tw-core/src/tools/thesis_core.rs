//! 테시스 코어 계산기 (기존 `thesis-core-calculator.html` 스크립트의 계산·표기).
//!
//! 기능 계약
//! - 단계는 0진화 0단계 ~ 4진화 4단계의 25개다. 시작 단계(0~23)에서 목표 단계(1~24)까지 한 단계씩 강화하는 기댓값을 낸다.
//!   시작이 목표보다 앞이 아니면 계산하지 않는다(경고, 결과 0, 상자 비용만 계산).
//! - 단계마다 성공 확률(지역: 머큐리얼/어비스, 이클립스/루비코나)로 나눈 기대 소모량을 더한다.
//!   부스탯 조각은 재료·비용이 절반, 강화 비용 할인율(0~100%)은 비용에만, 6조각 전체는 합계를 반올림한 뒤 6배.
//! - 화폐는 시드(만 시드 단위) 또는 엘소. 상자 구매 비용(수량×개당 만 시드)은 시드로 따로 더한다.
//! - 표기는 기존 화면 문구와 같다(골든 비교).
//! - 입력은 `tc_*` 키로 저장하고 다시 열 때 되살린다. 기존 화면은 알 수 없는 저장 값을 읽으면 멈췄는데, 여기서는 그 값만 기본값으로 둔다.
//! - 회귀: `tw-store/tests/calc_pages_golden.rs`(기존 화면 스크립트를 돌린 결과와 비교).

use super::{js_number_string, js_round, locale};
use crate::xp_display::js_to_fixed;

pub const STATE_COUNT: usize = 25;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Region {
    MercurialAbyss,
    EclipseRubicona,
}

impl Region {
    pub fn key(self) -> &'static str {
        match self {
            Region::MercurialAbyss => "mercurial_abyss",
            Region::EclipseRubicona => "eclipse_rubicona",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "mercurial_abyss" => Some(Region::MercurialAbyss),
            "eclipse_rubicona" => Some(Region::EclipseRubicona),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatType {
    Main,
    Sub,
}

impl StatType {
    pub fn key(self) -> &'static str {
        match self {
            StatType::Main => "main",
            StatType::Sub => "sub",
        }
    }
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "main" => Some(StatType::Main),
            "sub" => Some(StatType::Sub),
            _ => None,
        }
    }
}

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
    pub fn parse(s: &str) -> Option<Self> {
        match s {
            "seed" => Some(Currency::Seed),
            "elso" => Some(Currency::Elso),
            _ => None,
        }
    }
}

/// 단계 이름 ("2진화 3단계")
pub fn state_label(index: usize) -> String {
    format!("{}진화 {}단계", index / 5, index % 5)
}

/// 1조각 스탯
pub fn stat_upgrade(index: usize) -> f64 {
    let step = (index % 5) as f64;
    match index / 5 {
        0 => 1.0 + step,
        1 => 6.0 + step,
        2 => 12.0 + step * 2.0,
        3 => 23.0 + step * 3.0,
        _ => 40.0 + step * 10.0,
    }
}

/// 6세트 효과
pub fn set_effect(index: usize) -> &'static str {
    match index / 5 {
        0 => "최종 댐증+800",
        1 => "최종 댐증+1,400",
        2 => "최종 댐증 1%",
        3 => "최종 댐증 2%",
        _ => "최종 댐증 5%",
    }
}

fn success_rate(region: Region, tier: usize, idx: usize) -> f64 {
    const MERCURIAL: [&[f64]; 5] = [
        &[1.0, 0.8, 0.6, 0.35],
        &[0.25, 0.2, 0.2, 0.2, 0.2],
        &[0.15, 0.15, 0.15, 0.15, 0.15],
        &[0.08, 0.08, 0.08, 0.08, 0.08],
        &[0.05, 0.05, 0.05, 0.05, 0.05],
    ];
    const ECLIPSE: [&[f64]; 5] = [
        &[1.0, 0.7, 0.5, 0.2],
        &[0.1, 0.07, 0.07, 0.07, 0.07],
        &[0.05, 0.05, 0.05, 0.05, 0.05],
        &[0.02, 0.02, 0.02, 0.02, 0.02],
        &[0.01, 0.01, 0.01, 0.01, 0.01],
    ];
    let table = match region {
        Region::MercurialAbyss => MERCURIAL,
        Region::EclipseRubicona => ECLIPSE,
    };
    table[tier][idx]
}

/// (가루, 결정, 만 시드, 엘소, 확률 단계, 확률 칸) — 단계 i → i+1
const TRANSITIONS: [(f64, f64, f64, f64, usize, usize); 24] = [
    (10., 0., 400., 600., 0, 0),
    (20., 0., 440., 660., 0, 1),
    (30., 0., 480., 720., 0, 2),
    (40., 0., 520., 780., 0, 3),
    (50., 0., 560., 840., 1, 0),
    (60., 0., 600., 900., 1, 1),
    (70., 0., 640., 960., 1, 2),
    (80., 0., 680., 1020., 1, 3),
    (90., 0., 720., 1060., 1, 4),
    (100., 0., 760., 1140., 2, 0),
    (110., 0., 800., 1200., 2, 1),
    (120., 0., 840., 1260., 2, 2),
    (130., 0., 880., 1320., 2, 3),
    (140., 0., 920., 1380., 2, 4),
    (200., 5., 1200., 1800., 3, 0),
    (210., 5., 1240., 1860., 3, 1),
    (220., 5., 1280., 1920., 3, 2),
    (230., 5., 1320., 1980., 3, 3),
    (240., 5., 1360., 2040., 3, 4),
    (250., 5., 1400., 2100., 4, 0),
    (260., 5., 1440., 2160., 4, 1),
    (270., 5., 1480., 2220., 4, 2),
    (290., 5., 1520., 2280., 4, 3),
    (290., 5., 1560., 2340., 4, 4),
];

#[derive(Clone, Debug, PartialEq)]
pub struct Input {
    pub region: Region,
    pub stat: StatType,
    pub currency: Currency,
    /// 1 또는 6
    pub qty: f64,
    /// 0~100
    pub discount: f64,
    pub from: usize,
    pub to: usize,
    /// `parseInt(...) || 0`
    pub box_qty: f64,
    pub box_price: f64,
}

impl Default for Input {
    fn default() -> Self {
        Self {
            region: Region::MercurialAbyss,
            stat: StatType::Main,
            currency: Currency::Seed,
            qty: 1.0,
            discount: 0.0,
            from: 0,
            to: STATE_COUNT - 1,
            box_qty: 0.0,
            box_price: 0.0,
        }
    }
}

/// 상세 표 한 줄
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub label: String,
    pub rate: String,
    pub material_unit: String,
    pub cost_unit: String,
    pub expect: String,
}

/// 화면에 보이는 값 (기존 요소 글자)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Display {
    /// 범위 경고
    pub warning: bool,
    pub powder: String,
    pub crystal: String,
    pub currency: String,
    pub currency_label: &'static str,
    pub currency_unit: &'static str,
    /// 시드일 때만 보인다
    pub currency_korean: Option<String>,
    pub rows: Vec<Row>,
    pub stat_change: String,
    pub set_change: String,
    pub total_box_cost: String,
    pub total_reinforce_cost: String,
    pub final_total: String,
    pub final_unit: String,
    pub final_korean: String,
}

/// `formatKoreanWon`: 만 시드 값을 "= 약 1억 5,000만 시드"로 (0 이하면 빈 글).
pub fn korean_won(value_man: f64) -> String {
    if value_man.is_nan() || value_man <= 0.0 {
        return String::new();
    }
    let mut remain = value_man * 10_000.0;
    let mut result = String::new();
    for (unit, name) in [
        (1_000_000_000_000.0, "조"),
        (100_000_000.0, "억"),
        (10_000.0, "만"),
    ] {
        let q = (remain / unit).floor();
        if q > 0.0 {
            result.push_str(&format!("{}{name} ", js_number_string(q)));
            remain %= unit;
        }
    }
    if remain > 0.0 {
        result.push_str(&locale(remain));
    } else {
        result = result.trim().to_string();
    }
    format!("= 약 {result} 시드")
}

pub fn display(input: &Input) -> Display {
    let seed = input.currency == Currency::Seed;
    let man = if seed { "만" } else { "" };
    let (currency_label, currency_unit) = if seed {
        ("시드 소모 기댓값", "만 시드")
    } else {
        ("엘소 소모 기댓값", "엘소")
    };
    let total_box = input.box_qty * input.box_price;
    let total_box_cost = format!("{} 만 시드", locale(total_box));
    if input.from >= input.to || input.to >= STATE_COUNT {
        return Display {
            warning: true,
            powder: "0".into(),
            crystal: "0".into(),
            currency: "0".into(),
            currency_label,
            currency_unit,
            currency_korean: seed.then(String::new),
            rows: Vec::new(),
            stat_change: "-".into(),
            set_change: "-".into(),
            total_box_cost,
            total_reinforce_cost: "계산 불가".into(),
            final_total: "계산 불가".into(),
            final_unit: String::new(),
            final_korean: String::new(),
        };
    }
    let stat_mul = if input.stat == StatType::Sub {
        0.5
    } else {
        1.0
    };
    let discount_mul = 1.0 - input.discount / 100.0;
    let (mut powder, mut crystal, mut cost) = (0.0, 0.0, 0.0);
    let mut rows = Vec::new();
    for (i, &(p, c, s, e, tier, idx)) in TRANSITIONS
        .iter()
        .enumerate()
        .take(input.to)
        .skip(input.from)
    {
        let rate = success_rate(input.region, tier, idx);
        let powder_unit = p * stat_mul;
        let crystal_unit = c * stat_mul;
        let cost_unit = (if seed { s } else { e }) * discount_mul * stat_mul;
        let expect = |unit: f64| if rate > 0.0 { unit / rate } else { 0.0 };
        let (pe, ce, se) = (expect(powder_unit), expect(crystal_unit), expect(cost_unit));
        powder += pe;
        crystal += ce;
        cost += se;
        rows.push(Row {
            label: format!(
                "{} ➔ {}",
                state_label(i).replace("단계", "강"),
                state_label(i + 1).replace("단계", "강")
            ),
            rate: format!(
                "{}%",
                js_to_fixed(rate * 100.0, if rate < 0.1 { 1 } else { 0 })
            ),
            material_unit: format!(
                "{}가루 / {}",
                js_number_string(powder_unit),
                if crystal_unit > 0.0 {
                    format!("{}결정", js_number_string(crystal_unit))
                } else {
                    "-".into()
                }
            ),
            cost_unit: format!("{}{man}", locale(js_round(cost_unit))),
            expect: format!(
                "{}가루 / {}{}{man}",
                js_number_string(js_round(pe)),
                if ce > 0.0 {
                    format!("{}결정 / ", js_number_string(js_round(ce)))
                } else {
                    String::new()
                },
                locale(js_round(se))
            ),
        });
    }
    let powder = js_round(powder) * input.qty;
    let crystal = js_round(crystal) * input.qty;
    let reinforce = js_round(cost) * input.qty;
    let (stat_from, stat_to) = (stat_upgrade(input.from), stat_upgrade(input.to));
    let (set_from, set_to) = (set_effect(input.from), set_effect(input.to));
    let (final_total, final_unit, final_korean) = if seed {
        let total = total_box + reinforce;
        (locale(total), "만 시드".to_string(), korean_won(total))
    } else {
        (
            format!("{}만 시드 + {}", locale(total_box), locale(reinforce)),
            "엘소".to_string(),
            String::new(),
        )
    };
    Display {
        warning: false,
        powder: locale(powder),
        crystal: locale(crystal),
        currency: locale(reinforce),
        currency_label,
        currency_unit,
        currency_korean: seed.then(|| korean_won(reinforce)),
        rows,
        stat_change: format!(
            "1조각 스탯 +{} ({} ➔ {})",
            js_to_fixed(stat_to - stat_from, 1),
            js_to_fixed(stat_from, 1),
            js_to_fixed(stat_to, 1)
        ),
        set_change: if set_from == set_to {
            format!("{set_to} (변화 없음)")
        } else {
            format!("{set_from} ➔ {set_to}")
        },
        total_box_cost,
        total_reinforce_cost: format!(
            "{}{}",
            locale(reinforce),
            if seed { " 만 시드" } else { " 엘소" }
        ),
        final_total,
        final_unit,
        final_korean,
    }
}

/// 저장 키 (기존 `localStorage` 키와 같다)
pub const KEYS: [&str; 9] = [
    "tc_region",
    "tc_stat_type",
    "tc_currency",
    "tc_qty",
    "tc_discount",
    "tc_from",
    "tc_to",
    "tc_box_price",
    "tc_box_qty",
];

/// 화면 입력 상태. 상자 칸은 사용자가 친 글 그대로 둔다.
#[derive(Clone, Debug, PartialEq)]
pub struct Form {
    pub region: Region,
    pub stat: StatType,
    pub currency: Currency,
    /// 1 또는 6
    pub qty: u8,
    /// 0~100 정수
    pub discount: f64,
    pub from: usize,
    pub to: usize,
    pub box_qty: String,
    pub box_price: String,
}

impl Default for Form {
    fn default() -> Self {
        Self {
            region: Region::MercurialAbyss,
            stat: StatType::Main,
            currency: Currency::Seed,
            qty: 1,
            discount: 0.0,
            from: 0,
            to: STATE_COUNT - 1,
            box_qty: "0".into(),
            box_price: "0".into(),
        }
    }
}

/// 할인율 칸 (`updateDiscount`): 정수로 읽고 0~100으로 자른다. 읽지 못하면 0.
pub fn parse_discount(text: &str) -> f64 {
    super::js_parse_int(text)
        .map(|r| r.clamp(0.0, 100.0))
        .unwrap_or(0.0)
}

fn box_value(text: &str) -> f64 {
    super::js_parse_int(text).unwrap_or(0.0)
}

impl Form {
    pub fn input(&self) -> Input {
        Input {
            region: self.region,
            stat: self.stat,
            currency: self.currency,
            qty: f64::from(self.qty),
            discount: self.discount,
            from: self.from,
            to: self.to,
            box_qty: box_value(&self.box_qty),
            box_price: box_value(&self.box_price),
        }
    }

    /// 저장 값에서 되살린다 (`loadSettings`). 빈 값은 건너뛴다.
    /// 기존 화면은 알 수 없는 지역·조각 수·단계를 읽으면 멈췄다. 여기서는 그 값만 기본값으로 둔다.
    pub fn restore<'a>(get: impl Fn(&str) -> Option<&'a str>) -> Self {
        let mut form = Self::default();
        let present = |k: &str| get(k).filter(|v| !v.is_empty());
        if let Some(v) = present("tc_region").and_then(Region::parse) {
            form.region = v;
        }
        if let Some(v) = present("tc_stat_type").and_then(StatType::parse) {
            form.stat = v;
        }
        if let Some(v) = present("tc_currency").and_then(Currency::parse) {
            form.currency = v;
        }
        match present("tc_qty").and_then(super::js_parse_int) {
            Some(q) if q == 1.0 || q == 6.0 => form.qty = q as u8,
            _ => {}
        }
        if let Some(v) = present("tc_discount") {
            form.discount = parse_discount(v);
        }
        let step = |k: &str, range: std::ops::Range<usize>| {
            present(k)
                .and_then(super::js_parse_int)
                .filter(|n| *n >= range.start as f64 && *n < range.end as f64)
                .map(|n| n as usize)
        };
        if let Some(v) = step("tc_from", 0..STATE_COUNT - 1) {
            form.from = v;
        }
        if let Some(v) = step("tc_to", 1..STATE_COUNT) {
            form.to = v;
        }
        if let Some(v) = present("tc_box_price") {
            form.box_price = v.to_string();
        }
        if let Some(v) = present("tc_box_qty") {
            form.box_qty = v.to_string();
        }
        form
    }

    /// 바뀔 때마다 모든 키를 저장한다 (`saveSettings`).
    pub fn storage_values(&self) -> Vec<(&'static str, String)> {
        vec![
            ("tc_region", self.region.key().into()),
            ("tc_stat_type", self.stat.key().into()),
            ("tc_currency", self.currency.key().into()),
            ("tc_qty", self.qty.to_string()),
            ("tc_discount", js_number_string(self.discount)),
            ("tc_from", self.from.to_string()),
            ("tc_to", self.to.to_string()),
            ("tc_box_price", self.box_price.clone()),
            ("tc_box_qty", self.box_qty.clone()),
        ]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 기존 `check-renderer-behavior.ts`의 `checkThesisCoreCalculator`와 같은 입력·결과
    #[test]
    fn same_numbers_as_the_original_screen_check() {
        let mut form = Form {
            region: Region::EclipseRubicona,
            stat: StatType::Sub,
            currency: Currency::Elso,
            qty: 6,
            discount: 20.0,
            from: 23,
            to: 24,
            box_qty: "3".into(),
            box_price: "50".into(),
        };
        let d = display(&form.input());
        assert_eq!(
            [
                &d.powder,
                &d.crystal,
                &d.currency,
                &d.total_box_cost,
                &d.total_reinforce_cost
            ],
            ["87,000", "1,500", "561,600", "150 만 시드", "561,600 엘소"]
        );
        for (currency, cost, total, unit) in [
            (Currency::Seed, "960", "1,200", "만 시드"),
            (Currency::Elso, "1,440", "240만 시드 + 1,440", "엘소"),
        ] {
            form.currency = currency;
            (form.from, form.to) = (2, 1);
            form.box_qty = "4".into();
            form.box_price = "60".into();
            let bad = display(&form.input());
            assert!(bad.warning);
            assert_eq!(bad.total_reinforce_cost, "계산 불가");
            assert_eq!(bad.final_total, "계산 불가");
            assert_eq!(
                (bad.final_unit.as_str(), bad.final_korean.as_str()),
                ("", "")
            );
            assert_eq!(bad.total_box_cost, "240 만 시드");
            form.from = 0;
            let d = display(&form.input());
            assert_eq!(d.currency, cost);
            assert_eq!(
                (d.final_total.as_str(), d.final_unit.as_str()),
                (total, unit)
            );
        }
    }

    #[test]
    fn full_route_and_invalid_range() {
        let d = display(&Input::default());
        assert!(!d.warning);
        assert_eq!(d.rows.len(), 24);
        assert_eq!(d.rows[0].label, "0진화 0강 ➔ 0진화 1강");
        assert_eq!(d.stat_change, "1조각 스탯 +79.0 (1.0 ➔ 80.0)");
        let bad = display(&Input {
            from: 5,
            to: 5,
            box_qty: 2.0,
            box_price: 300.0,
            ..Default::default()
        });
        assert!(bad.warning);
        assert_eq!(bad.total_box_cost, "600 만 시드");
        assert_eq!(bad.final_total, "계산 불가");
        assert_eq!(korean_won(15_000.0), "= 약 1억 5000만 시드");
        assert_eq!(korean_won(0.0), "");
    }
}
