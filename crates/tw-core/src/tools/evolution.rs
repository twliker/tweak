//! 진화 재료 비용 계산기 (기존 `shared/evolutionCalculator.ts`와 `evolution-calculator-renderer.ts`의 계산 부분).
//!
//! 기능 계약
//! - 진화 범위(무기 4단계·장비 5단계, 부위 7개)의 재료를 단계 순서대로 모아 수량을 더한다.
//!   어비스→이클립스 단계의 인장 관련 네 재료는 이클립스 전용 비용에서 한 번만 계산하므로 재료 목록에서 뺀다.
//! - 비용: 재료(시드 단가×수량, 태청금액신단을 엘소로 사면 개당 23,000 엘소), 인챈트 주문서(개수×단가),
//!   그 밖의 후처리 비용 여섯 가지, 이클립스 베이스 장비 구매비(직접 진화가 아닐 때만), 인장(직접 제작이면 달의 광물·룬의 원석
//!   비용과 달의 약초 고정 6억 5,000만, 대리 제작이면 지불 비용 하나). 단가는 만 시드 단위로 받는다.
//! - 0 이하·숫자가 아닌 값은 0으로 본다. 개수·수량은 정수로 내린다.
//! - 표기: "1조 2억 3,456만 7,890"처럼 조·억·만 단위.
//! - 회귀: `tests/tools_golden.rs`(기존 JS 결과와 비교)와 이 파일의 테스트.

use crate::xp_display::js_locale_digits;

pub const MOON_HERB_FIXED_COST_SEED: f64 = 650_000_000.0;
pub const HISTORY_SCHEMA_VERSION: u32 = 1;
/// 엘소로 살 수 있는 재료와 개당 엘소
pub const ELSO_MATERIAL: &str = "태청금액신단";
pub const ELSO_UNIT_PRICE: f64 = 15_000.0;
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

/// 이클립스 전용 카드에서 따로 계산하는 재료
pub const ECLIPSE_SPECIAL_MATERIALS: [&str; 4] = [
    "가공된 달의 광물",
    "룬의 원석",
    "달의 약초",
    "가짜 달여왕 군단의 인장",
];
pub const STEP_ORDER_EQUIPMENT: [&str; 5] = [
    "EnkiriaToShinEnkiria",
    "ShinEnkiriaToInfernal",
    "InfernalToAquilus",
    "AquilusToAbyss",
    "AbyssToEclipse",
];
pub const STEP_ORDER_WEAPON: [&str; 4] = [
    "AcadToInfernal",
    "InfernalToAquilus",
    "AquilusToAbyss",
    "AbyssToEclipse",
];
pub const ECLIPSE_STEP: &str = "AbyssToEclipse";

pub fn step_label(step: &str) -> &str {
    match step {
        "EnkiriaToShinEnkiria" => "엔키라→칼라그",
        "ShinEnkiriaToInfernal" => "칼라그→인퍼널",
        "AcadToInfernal" => "아카드→인퍼널",
        "InfernalToAquilus" => "인퍼널→아퀼루스",
        "AquilusToAbyss" => "아퀼루스→어비스",
        "AbyssToEclipse" => "어비스→이클립스",
        other => other,
    }
}

/// 장비 부위 (id, 이름). 화면의 선택 단추 순서.
pub const PARTS: [(&str, &str); 7] = [
    ("helm", "투구"),
    ("armor", "갑옷"),
    ("gloves", "손"),
    ("boots", "다리"),
    ("wings", "몸"),
    ("amulet", "머리"),
    ("shield", "손목"),
];

pub fn part_label(part: &str) -> Option<&'static str> {
    PARTS.iter().find(|(id, _)| *id == part).map(|(_, l)| *l)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Category {
    Weapon,
    Equipment,
}

impl Category {
    pub fn key(self) -> &'static str {
        match self {
            Category::Weapon => "weapon",
            Category::Equipment => "equipment",
        }
    }
    pub fn steps(self) -> &'static [&'static str] {
        match self {
            Category::Weapon => &STEP_ORDER_WEAPON,
            Category::Equipment => &STEP_ORDER_EQUIPMENT,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Payment {
    Seed,
    Elso,
}

#[derive(Clone, Debug, PartialEq)]
pub struct MaterialInput {
    pub name: String,
    pub quantity: f64,
    pub unit_price_man: f64,
    pub payment: Payment,
    pub elso_unit_price: f64,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct ExtraCosts {
    pub enchant_scroll_count: f64,
    pub enchant_scroll_unit_price_man: f64,
    pub enchant_attempt_cost_man: f64,
    pub magic_reform_cost_man: f64,
    pub additional_option_cost_man: f64,
    pub ability_mount_cost_man: f64,
    pub attribute_grant_cost_man: f64,
    pub enhancement_cost_man: f64,
}

impl ExtraCosts {
    /// 저장 키와 값 (기존 `extras` 필드 순서).
    pub fn fields_mut(&mut self) -> [(&'static str, &mut f64); 8] {
        [
            ("enchantScrollCount", &mut self.enchant_scroll_count),
            (
                "enchantScrollUnitPriceMan",
                &mut self.enchant_scroll_unit_price_man,
            ),
            ("enchantAttemptCostMan", &mut self.enchant_attempt_cost_man),
            ("magicReformCostMan", &mut self.magic_reform_cost_man),
            (
                "additionalOptionCostMan",
                &mut self.additional_option_cost_man,
            ),
            ("abilityMountCostMan", &mut self.ability_mount_cost_man),
            ("attributeGrantCostMan", &mut self.attribute_grant_cost_man),
            ("enhancementCostMan", &mut self.enhancement_cost_man),
        ]
    }

    pub fn fields(&self) -> [(&'static str, f64); 8] {
        let mut copy = self.clone();
        copy.fields_mut().map(|(k, v)| (k, *v))
    }

    /// 0 이하·숫자가 아닌 값은 0, 개수는 정수로.
    pub fn sanitized(&self) -> Self {
        let mut s = self.clone();
        for (key, v) in s.fields_mut() {
            *v = safe_number(*v, key == "enchantScrollCount");
        }
        s
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BaseType {
    DirectEvolution,
    AbyssEquipment,
    FakeArmament,
}

impl BaseType {
    pub const ALL: [BaseType; 3] = [
        BaseType::DirectEvolution,
        BaseType::AbyssEquipment,
        BaseType::FakeArmament,
    ];
    pub fn key(self) -> &'static str {
        match self {
            BaseType::DirectEvolution => "direct-evolution",
            BaseType::AbyssEquipment => "abyss-equipment",
            BaseType::FakeArmament => "fake-armament",
        }
    }
    pub fn parse(s: &str) -> Self {
        match s {
            "abyss-equipment" => BaseType::AbyssEquipment,
            "fake-armament" => BaseType::FakeArmament,
            _ => BaseType::DirectEvolution,
        }
    }
    /// 이력 카드의 베이스 문구 (`eclipseBaseTypeLabel`)
    pub fn label(self) -> &'static str {
        match self {
            BaseType::DirectEvolution => "직접 어비스까지 진화",
            BaseType::AbyssEquipment => "어비스 장비 구매",
            BaseType::FakeArmament => "가짜 달여왕 군단의 무구 구매",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SealMethod {
    SelfMade,
    Proxy,
}

impl SealMethod {
    pub fn key(self) -> &'static str {
        match self {
            SealMethod::SelfMade => "self",
            SealMethod::Proxy => "proxy",
        }
    }
    pub fn parse(s: &str) -> Self {
        if s == "proxy" {
            SealMethod::Proxy
        } else {
            SealMethod::SelfMade
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct EclipseOptions {
    pub enabled: bool,
    pub base_type: BaseType,
    pub base_equipment_cost_man: f64,
    pub seal_method: SealMethod,
    pub proxy_fee_man: f64,
    pub moon_mineral_cost_man: f64,
    pub rune_stone_cost_man: f64,
}

impl Default for EclipseOptions {
    fn default() -> Self {
        Self {
            enabled: false,
            base_type: BaseType::DirectEvolution,
            base_equipment_cost_man: 0.0,
            seal_method: SealMethod::SelfMade,
            proxy_fee_man: 0.0,
            moon_mineral_cost_man: 0.0,
            rune_stone_cost_man: 0.0,
        }
    }
}

impl EclipseOptions {
    pub fn sanitized(&self) -> Self {
        Self {
            base_equipment_cost_man: safe_number(self.base_equipment_cost_man, false),
            proxy_fee_man: safe_number(self.proxy_fee_man, false),
            moon_mineral_cost_man: safe_number(self.moon_mineral_cost_man, false),
            rune_stone_cost_man: safe_number(self.rune_stone_cost_man, false),
            ..self.clone()
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CostResult {
    pub material_seed: f64,
    pub enchant_scroll_seed: f64,
    pub other_enhancement_seed: f64,
    pub eclipse_base_seed: f64,
    pub eclipse_seal_seed: f64,
    pub total_seed: f64,
    pub total_elso: f64,
}

/// `safeEvolutionNumber`: 0 이하·NaN·무한은 0, 최대 안전 정수로 자르고, 정수면 내린다.
pub fn safe_number(v: f64, integer: bool) -> f64 {
    if !v.is_finite() || v <= 0.0 {
        return 0.0;
    }
    let safe = v.min(MAX_SAFE);
    if integer { safe.floor() } else { safe }
}

/// 만 시드 → 시드 (`evolutionManToSeed`)
pub fn man_to_seed(v: f64) -> f64 {
    (safe_number(v, false) * 10_000.0).round()
}

/// `calculateEvolutionCost`
pub fn calculate(
    materials: &[MaterialInput],
    extras: &ExtraCosts,
    eclipse: &EclipseOptions,
) -> CostResult {
    let extras = extras.sanitized();
    let eclipse = eclipse.sanitized();
    let mut material_seed = 0.0;
    let mut total_elso = 0.0;
    for m in materials {
        let name = m.name.trim();
        if name.is_empty() {
            continue;
        }
        let quantity = safe_number(m.quantity, true);
        match m.payment {
            Payment::Elso => {
                total_elso += (quantity * safe_number(m.elso_unit_price, false)).round()
            }
            Payment::Seed => material_seed += (quantity * man_to_seed(m.unit_price_man)).round(),
        }
    }
    let enchant_scroll_seed =
        (extras.enchant_scroll_count * man_to_seed(extras.enchant_scroll_unit_price_man)).round();
    let other_enhancement_seed = man_to_seed(extras.enchant_attempt_cost_man)
        + man_to_seed(extras.magic_reform_cost_man)
        + man_to_seed(extras.additional_option_cost_man)
        + man_to_seed(extras.ability_mount_cost_man)
        + man_to_seed(extras.attribute_grant_cost_man)
        + man_to_seed(extras.enhancement_cost_man);
    let eclipse_base_seed = if eclipse.enabled && eclipse.base_type != BaseType::DirectEvolution {
        man_to_seed(eclipse.base_equipment_cost_man)
    } else {
        0.0
    };
    let eclipse_seal_seed = match (eclipse.enabled, eclipse.seal_method) {
        (false, _) => 0.0,
        (true, SealMethod::Proxy) => man_to_seed(eclipse.proxy_fee_man),
        (true, SealMethod::SelfMade) => {
            man_to_seed(eclipse.moon_mineral_cost_man)
                + man_to_seed(eclipse.rune_stone_cost_man)
                + MOON_HERB_FIXED_COST_SEED
        }
    };
    CostResult {
        material_seed,
        enchant_scroll_seed,
        other_enhancement_seed,
        eclipse_base_seed,
        eclipse_seal_seed,
        total_seed: material_seed
            + enchant_scroll_seed
            + other_enhancement_seed
            + eclipse_base_seed
            + eclipse_seal_seed,
        total_elso,
    }
}

/// `formatEvolutionSeed`: "1조 2억 3,456만 7,890" (0 이하면 "0").
pub fn format_seed(v: f64) -> String {
    let value = safe_number(v, true);
    if value <= 0.0 {
        return "0".into();
    }
    let mut remain = value;
    let mut parts = Vec::new();
    for (unit, name) in [
        (1_000_000_000_000.0, "조"),
        (100_000_000.0, "억"),
        (10_000.0, "만"),
    ] {
        let q = (remain / unit).floor();
        if q > 0.0 {
            parts.push(format!("{}{name}", js_locale_digits(q, 0)));
            remain %= unit;
        }
    }
    if remain > 0.0 {
        parts.push(js_locale_digits(remain, 0));
    }
    parts.join(" ")
}

/// 재료 그림 파일 이름 (`assets/items/` 아래). 공백·하이픈을 뺀 이름, 몇몇은 배포 그림 이름이 다르다.
pub fn item_image_file(name: &str) -> String {
    let normalized: String = name
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .collect();
    match normalized.as_str() {
        "고대기사의건틀릿파편" => "고대기사의건틀렛파편.png".into(),
        "수르트의무기파편" => "수르트무기파편.png".into(),
        "용암거인의건틀릿파편" => "용암거긴의건틀렛파편.png".into(),
        _ => format!("{normalized}.png"),
    }
}

// ---- 진화 데이터 (`assets/data/evolution_data.json`) ----

pub type Recipe = Vec<(String, f64)>;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct EvolutionData {
    pub weapon_chain: Vec<String>,
    /// (단계, 재료)
    pub weapon: Vec<(String, Recipe)>,
    pub equipment_chain: Vec<String>,
    /// (부위, (단계, 재료))
    pub parts: Vec<(String, Vec<(String, Recipe)>)>,
}

impl EvolutionData {
    pub fn chain(&self, category: Category) -> &[String] {
        match category {
            Category::Weapon => &self.weapon_chain,
            Category::Equipment => &self.equipment_chain,
        }
    }

    fn recipes(&self, category: Category, part: &str) -> Option<&Vec<(String, Recipe)>> {
        match category {
            Category::Weapon => Some(&self.weapon),
            Category::Equipment => self.parts.iter().find(|(p, _)| p == part).map(|(_, r)| r),
        }
    }

    /// 고른 단계들의 재료를 모은다 (`aggregateMaterials`). 처음 나온 순서를 지킨다.
    pub fn aggregate(&self, category: Category, part: &str, steps: &[&str]) -> Vec<Aggregated> {
        let mut out: Vec<Aggregated> = Vec::new();
        let Some(recipes) = self.recipes(category, part) else {
            return out;
        };
        for step in steps {
            let Some((_, materials)) = recipes.iter().find(|(s, _)| s == step) else {
                continue;
            };
            for (name, quantity) in materials {
                if *step == ECLIPSE_STEP && ECLIPSE_SPECIAL_MATERIALS.contains(&name.as_str()) {
                    continue;
                }
                let entry = match out.iter_mut().position(|a| &a.name == name) {
                    Some(i) => &mut out[i],
                    None => {
                        out.push(Aggregated {
                            name: name.clone(),
                            quantity: 0.0,
                            steps: Vec::new(),
                        });
                        out.last_mut().unwrap()
                    }
                };
                entry.quantity += quantity;
                if !entry.steps.iter().any(|s| s == step) {
                    entry.steps.push((*step).to_string());
                }
            }
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Aggregated {
    pub name: String,
    pub quantity: f64,
    pub steps: Vec<String>,
}

/// 고른 범위의 단계 (`getSelectedSteps`). 시작이 목표보다 앞이 아니면 없음.
pub fn selected_steps(category: Category, from: usize, to: usize) -> Vec<&'static str> {
    let order = category.steps();
    if from >= to {
        return Vec::new();
    }
    order[from.min(order.len())..to.min(order.len())].to_vec()
}

/// 시작 단계를 맞추고 (0..=체인-2), 목표를 시작 다음 이후로 맞춘다 (`rebuildStepSelectors`·`rebuildTargetSelector`).
pub fn clamp_range(chain_len: usize, from: usize, to: usize) -> (usize, usize) {
    if chain_len < 2 {
        return (0, 0);
    }
    let from = from.min(chain_len - 2);
    let minimum_to = (from + 1).min(chain_len - 1);
    (from, to.clamp(minimum_to, chain_len - 1))
}

/// 장비 이름에 들어 있는 단계를 시작으로 (`handleAutoSelect`). 없으면 0.
pub fn auto_from_index(chain: &[String], item_name: &str) -> usize {
    chain
        .iter()
        .position(|tier| item_name.contains(tier.as_str()))
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data() -> EvolutionData {
        let r = |items: &[(&str, f64)]| -> Recipe {
            items.iter().map(|(n, q)| (n.to_string(), *q)).collect()
        };
        EvolutionData {
            weapon_chain: ["아카드", "인퍼널", "아퀼루스", "어비스", "이클립스"]
                .map(String::from)
                .to_vec(),
            weapon: vec![
                ("AcadToInfernal".into(), r(&[("돌", 2.0), ("풀", 1.0)])),
                ("InfernalToAquilus".into(), r(&[("돌", 3.0)])),
                (
                    "AbyssToEclipse".into(),
                    r(&[("룬의 원석", 6.0), ("돌", 1.0)]),
                ),
            ],
            equipment_chain: vec![],
            parts: vec![],
        }
    }

    #[test]
    fn aggregates_in_first_seen_order_and_skips_eclipse_specials() {
        let d = data();
        let steps = selected_steps(Category::Weapon, 0, 4);
        assert_eq!(steps, STEP_ORDER_WEAPON.to_vec());
        let a = d.aggregate(Category::Weapon, "", &steps);
        assert_eq!(a.len(), 2);
        assert_eq!((a[0].name.as_str(), a[0].quantity), ("돌", 6.0));
        assert_eq!(
            a[0].steps,
            vec!["AcadToInfernal", "InfernalToAquilus", "AbyssToEclipse"]
        );
        assert_eq!(a[1].name, "풀");
        assert!(selected_steps(Category::Weapon, 2, 2).is_empty());
        assert!(d.aggregate(Category::Equipment, "helm", &steps).is_empty());
    }

    #[test]
    fn clamps_ranges_and_auto_selects() {
        assert_eq!(clamp_range(5, 9, 0), (3, 4));
        assert_eq!(clamp_range(5, 1, 1), (1, 2));
        assert_eq!(clamp_range(6, 0, 99), (0, 5));
        let chain = data().weapon_chain;
        assert_eq!(auto_from_index(&chain, "인퍼널 소드"), 1);
        assert_eq!(auto_from_index(&chain, "모르는 검"), 0);
    }

    #[test]
    fn eclipse_and_extras() {
        let extras = ExtraCosts {
            enchant_scroll_count: 2.7,
            enchant_scroll_unit_price_man: 10.0,
            magic_reform_cost_man: -5.0,
            ..Default::default()
        };
        let eclipse = EclipseOptions {
            enabled: true,
            base_type: BaseType::DirectEvolution,
            base_equipment_cost_man: 100.0,
            ..Default::default()
        };
        let r = calculate(&[], &extras, &eclipse);
        assert_eq!(r.enchant_scroll_seed, 200_000.0);
        assert_eq!(r.eclipse_base_seed, 0.0);
        assert_eq!(r.eclipse_seal_seed, MOON_HERB_FIXED_COST_SEED);
        assert_eq!(format_seed(r.total_seed), "6억 5,020만");
        assert_eq!(
            item_image_file("프시키의 파편 - 분리"),
            "프시키의파편분리.png"
        );
    }
}
