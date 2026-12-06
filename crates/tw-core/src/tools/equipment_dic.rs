//! 장비 사전 (기존 `equipment-dic-renderer.ts`): 검색·분류 거르기, 상세 표, 비교함(최대 4개)과 비교표, 진화·계수 계산기로 넘길 값.
//!
//! 기능 계약
//! - 목록은 큰 분류(전체·무기·갑옷·손목·아티팩트·세트), 세부 분류, 검색어(이름·분류, 자음만 적으면 초성)로 거른다.
//!   큰 분류를 바꾸면 세부 분류는 "전체"로 돌아간다. 세부 분류 고르기는 큰 분류에 분류가 둘 이상일 때만 보이고,
//!   고르기 안의 검색어로 분류 이름을 거른다("전체"는 늘 보인다).
//! - 상세: 이름·분류·큰 분류·세부 설명(`분류: …`), 장착 레벨·요구 능력치·합성 횟수·딜레이(비었으면 `-`),
//!   능력치 표(기본 범위·최대 강화 수치, 공격력·피해 저항 줄은 강조). 어빌리티는 슬롯·기본 효과·추가 효과를 보인다.
//! - 진화 비용 계산 단추는 진화 계산기에 맞는 부위이고 이름에 아카드·엔키라·인퍼널·아퀼루스·어비스·이클립스가 들어갈 때만,
//!   계수 계산기 입력 단추는 어빌리티가 아닐 때만 보인다.
//! - 비교함: 같은 장비는 한 번, 최대 4개. 비교표는 능력치마다 최대 강화 수치(없으면 기본 범위의 큰 값)가 가장 큰 칸을 강조하고,
//!   장착 레벨·요구 능력치·합성 횟수·딜레이 줄을 붙인다. 비교함이 비면 비교표를 닫는다.
//! - 기존 화면은 비교표를 연 채 목록에서 장비를 고르면 상세와 비교표가 함께 보였다. TWeak는 장비를 고르면 비교표를 닫고 상세를 보인다.
//! - 회귀: `tests/equipment_dic_golden.rs`(기존 렌더러를 돌린 결과와 비교).

use crate::tools::coefficient::matches_search;
use crate::tools::evolution::Category;

pub const ALL: &str = "전체";
pub const ABILITY: &str = "어빌리티";
pub const GROUPS: [&str; 6] = [ALL, "무기", "갑옷", "손목", "아티팩트", "세트"];
pub const BASKET_MAX: usize = 4;
pub const DUPLICATE_MESSAGE: &str = "이미 비교함에 추가된 아이템입니다.";
pub const FULL_MESSAGE: &str = "최대 4개까지만 비교할 수 있습니다.";
pub const NO_STATS: &str = "활성화된 능력치 정보가 없습니다.";
/// 능력치 키 중 표에 넣지 않는 것 (어빌리티 기본 효과)
pub const MAIN_EFFECT_KEY: &str = "기본효과";
/// 진화 계산기 재료가 있는 장비 이름
const EVO_NAMES: [&str; 6] = [
    "아카드",
    "엔키라",
    "인퍼널",
    "아퀼루스",
    "어비스",
    "이클립스",
];

/// 사전 장비 한 개 (값이 없으면 빈 글)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Item {
    pub name: String,
    pub category: String,
    pub sub_category: String,
    pub group: String,
    pub part: String,
    pub image: String,
    /// 기본 범위 (사전 순서)
    pub stats: Vec<(String, String)>,
    /// 최대 강화 수치 (사전 순서)
    pub max_stats: Vec<(String, String)>,
    pub delay: String,
    pub synth: String,
    pub level_req: String,
    pub stat_req: String,
    pub slots: String,
    pub effects: String,
}

fn lookup<'a>(list: &'a [(String, String)], key: &str) -> &'a str {
    list.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.as_str())
        .unwrap_or("")
}

fn or_dash(s: &str) -> String {
    if s.is_empty() { "-".into() } else { s.into() }
}

fn trimmed_or(s: &str, empty: &str) -> String {
    if s.trim().is_empty() {
        empty.into()
    } else {
        s.into()
    }
}

impl Item {
    pub fn stat(&self, key: &str) -> &str {
        lookup(&self.stats, key)
    }
    pub fn max_stat(&self, key: &str) -> &str {
        lookup(&self.max_stats, key)
    }
    pub fn is_ability(&self) -> bool {
        self.group == ABILITY
    }

    /// 기본 범위·최대 강화 키를 합친 목록 (기본 효과는 뺀다)
    fn stat_keys(&self) -> Vec<&str> {
        let mut keys: Vec<&str> = Vec::new();
        for (k, _) in self.stats.iter().chain(&self.max_stats) {
            if !keys.contains(&k.as_str()) {
                keys.push(k);
            }
        }
        keys.retain(|k| *k != MAIN_EFFECT_KEY);
        keys
    }

    /// 상세의 장착 레벨·요구 능력치·합성 횟수·딜레이 (공백뿐이면 `-`)
    pub fn meta(&self) -> [String; 4] {
        [&self.level_req, &self.stat_req, &self.synth, &self.delay].map(|s| trimmed_or(s, "-"))
    }

    pub fn sub_category_text(&self) -> Option<String> {
        (!self.sub_category.is_empty()).then(|| format!("분류: {}", self.sub_category))
    }

    /// 진화 계산기 분류·부위 (`mapEquipmentToEvoParams`)
    pub fn evo_target(&self) -> Option<(Category, &'static str)> {
        match self.group.as_str() {
            "무기" => return Some((Category::Weapon, "")),
            "손목" => return Some((Category::Equipment, "shield")),
            _ => {}
        }
        let part = match self.part.as_str() {
            "helm" => "helm",
            "amulet" => "amulet",
            "armor" => "armor",
            "gauntlet" => "gloves",
            "boots" => "boots",
            "wing" => "wings",
            _ => return None,
        };
        Some((Category::Equipment, part))
    }

    pub fn shows_evolution(&self) -> bool {
        self.evo_target().is_some() && EVO_NAMES.iter().any(|n| self.name.contains(n))
    }

    pub fn shows_coefficient(&self) -> bool {
        !self.is_ability()
    }

    pub fn detail(&self) -> DetailBody {
        if self.is_ability() {
            return DetailBody::Ability {
                slots: if self.slots.trim().is_empty() {
                    "-".into()
                } else {
                    format!("{}개", self.slots)
                },
                main: trimmed_or(self.stat(MAIN_EFFECT_KEY), "없음"),
                effects: trimmed_or(&self.effects, "없음"),
            };
        }
        DetailBody::Stats(
            self.stat_keys()
                .into_iter()
                .map(|k| StatRow {
                    label: stat_label(k),
                    base: or_dash(self.stat(k)),
                    max: or_dash(self.max_stat(k)),
                    special: k == "damage_pct" || k == "dmg_red_pct",
                })
                .collect(),
        )
    }
}

/// 능력치 이름표 (`statNameMap`, 없으면 키를 대문자로)
pub fn stat_label(key: &str) -> String {
    match key {
        "stab" => "찌르기 (STAB)",
        "hack" => "베기 (HACK)",
        "def" => "물리방어 (DEF)",
        "mag_atk" => "마법공격 (INT)",
        "mag_def" => "마법방어 (MR)",
        "hit" => "명중률 (DEX)",
        "eva" => "회피율 (AGI)",
        "agi" => "민첩성 (AGI)",
        "cri" => "크리티컬 (CRI)",
        "damage_pct" => "공격력",
        "dmg_red_pct" => "피해 저항",
        k => return k.to_uppercase(),
    }
    .into()
}

#[derive(Clone, Debug, PartialEq)]
pub struct StatRow {
    pub label: String,
    pub base: String,
    pub max: String,
    /// 공격력·피해 저항 (강조)
    pub special: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum DetailBody {
    /// 능력치 표 (비었으면 [`NO_STATS`])
    Stats(Vec<StatRow>),
    Ability {
        slots: String,
        main: String,
        effects: String,
    },
}

/// 범위 글의 큰 값 (`getMaxBaseStatValue`): 괄호 안은 빼고 숫자 중 가장 큰 값, 없으면 -1.
pub fn max_base_stat(s: &str) -> f64 {
    let mut cleaned = String::new();
    let mut rest = s;
    // /\([^)]*\)/g: 여는 괄호부터 처음 닫는 괄호까지 지운다(닫는 괄호가 없으면 그대로 둔다).
    while let Some(open) = rest.find('(') {
        match rest[open..].find(')') {
            Some(close) => {
                cleaned.push_str(&rest[..open]);
                rest = &rest[open + close + 1..];
            }
            None => break,
        }
    }
    cleaned.push_str(rest);
    cleaned
        .split(|c: char| !c.is_ascii_digit())
        .filter(|t| !t.is_empty())
        .map(|t| t.parse::<f64>().unwrap_or(f64::INFINITY))
        .fold(None, |m: Option<f64>, v| Some(m.map_or(v, |m| m.max(v))))
        .unwrap_or(-1.0)
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompareCell {
    pub base: String,
    /// 최대 강화 수치 (`(맥스 …)`)
    pub limit: Option<String>,
    pub winner: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CompareTable {
    /// (능력치 이름표, 칸)
    pub stats: Vec<(String, Vec<CompareCell>)>,
    /// (이름표, 칸)
    pub meta: Vec<(&'static str, Vec<String>)>,
}

pub const META_LABELS: [&str; 4] = ["장착 레벨", "요구 능력치", "합성 횟수 (Synth)", "딜레이"];

/// 비교표 (`renderCompareTable`)
pub fn compare_table(items: &[&Item]) -> CompareTable {
    let mut keys: Vec<&str> = Vec::new();
    for item in items {
        for (k, _) in item.stats.iter().chain(&item.max_stats) {
            if !keys.contains(&k.as_str()) {
                keys.push(k);
            }
        }
    }
    keys.retain(|k| *k != MAIN_EFFECT_KEY);
    let stats = keys
        .into_iter()
        .map(|k| {
            let vals: Vec<f64> = items
                .iter()
                .map(|i| {
                    let limit = max_base_stat(i.max_stat(k));
                    if limit > 0.0 {
                        limit
                    } else {
                        max_base_stat(i.stat(k))
                    }
                })
                .collect();
            let highest = vals.iter().copied().fold(f64::NEG_INFINITY, f64::max);
            let cells = items
                .iter()
                .zip(&vals)
                .map(|(i, v)| CompareCell {
                    base: or_dash(i.stat(k)),
                    limit: (!i.max_stat(k).is_empty()).then(|| i.max_stat(k).to_string()),
                    winner: highest > 0.0 && *v == highest,
                })
                .collect();
            (stat_label(k), cells)
        })
        .collect();
    let meta = META_LABELS
        .iter()
        .enumerate()
        .map(|(n, label)| {
            let cells = items
                .iter()
                .map(|i| or_dash([&i.level_req, &i.stat_req, &i.synth, &i.delay][n]))
                .collect();
            (*label, cells)
        })
        .collect();
    CompareTable { stats, meta }
}

/// 큰 분류의 세부 분류 (처음 나온 순서). 전체이거나 분류가 하나뿐이면 비어 있다(고르기를 숨긴다).
pub fn sub_categories(items: &[Item], group: &str) -> Vec<String> {
    if group == ALL {
        return Vec::new();
    }
    let mut cats: Vec<String> = Vec::new();
    for i in items.iter().filter(|i| i.group == group) {
        if !i.category.is_empty() && !cats.contains(&i.category) {
            cats.push(i.category.clone());
        }
    }
    if cats.len() <= 1 { Vec::new() } else { cats }
}

/// 세부 분류 고르기 안 검색 (`filterSubDropdownOptions`)
pub fn sub_option_visible(text: &str, query: &str) -> bool {
    let text = text.to_lowercase();
    let q = query.to_lowercase();
    text.contains(q.trim()) || text == ALL
}

/// 보이는 화면
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pane {
    Empty,
    Detail,
    Compare,
}

/// 사전 화면 상태
#[derive(Clone, Debug, Default)]
pub struct Dictionary {
    pub items: Vec<Item>,
    pub group: String,
    pub sub: String,
    pub query: String,
    pub sub_query: String,
    pub dropdown_open: bool,
    pub selected: Option<usize>,
    /// 비교함 (장비 번호)
    pub basket: Vec<usize>,
    pub compare_open: bool,
}

impl Dictionary {
    pub fn new(items: Vec<Item>) -> Self {
        Self {
            items,
            group: ALL.into(),
            sub: ALL.into(),
            ..Default::default()
        }
    }

    /// 거른 목록 (장비 번호)
    pub fn visible(&self) -> Vec<usize> {
        self.items
            .iter()
            .enumerate()
            .filter(|(_, i)| {
                (self.group == ALL || i.group == self.group)
                    && (self.sub == ALL || i.category == self.sub)
                    && matches_search(&i.name, &i.category, &self.query)
            })
            .map(|(n, _)| n)
            .collect()
    }

    pub fn count_text(&self) -> String {
        format!("{}개", self.visible().len())
    }

    pub fn sub_options(&self) -> Vec<String> {
        sub_categories(&self.items, &self.group)
    }

    /// 고르기 안에 보이는 선택지 ("전체" 포함)
    pub fn visible_sub_options(&self) -> Vec<String> {
        std::iter::once(ALL.to_string())
            .chain(self.sub_options())
            .filter(|o| sub_option_visible(o, &self.sub_query))
            .collect()
    }

    pub fn set_query(&mut self, q: &str) {
        self.query = q.into();
    }

    pub fn set_group(&mut self, g: &str) {
        self.group = g.into();
        self.sub = ALL.into();
        self.sub_query.clear();
        self.dropdown_open = false;
    }

    pub fn toggle_dropdown(&mut self) {
        self.dropdown_open = !self.dropdown_open;
        if self.dropdown_open {
            self.sub_query.clear();
        }
    }

    pub fn close_dropdown(&mut self) {
        self.dropdown_open = false;
    }

    pub fn set_sub_query(&mut self, q: &str) {
        self.sub_query = q.into();
    }

    pub fn pick_sub(&mut self, s: &str) {
        self.sub = s.into();
        self.dropdown_open = false;
    }

    pub fn select(&mut self, index: usize) {
        if index < self.items.len() {
            self.selected = Some(index);
            self.compare_open = false;
        }
    }

    pub fn selected_item(&self) -> Option<&Item> {
        self.selected.map(|i| &self.items[i])
    }

    pub fn pane(&self) -> Pane {
        if self.compare_open {
            Pane::Compare
        } else if self.selected.is_some() {
            Pane::Detail
        } else {
            Pane::Empty
        }
    }

    /// 비교 추가. 넣지 못하면 알릴 글.
    pub fn add_to_compare(&mut self) -> Option<&'static str> {
        let sel = self.selected?;
        if self.basket.contains(&sel) {
            return Some(DUPLICATE_MESSAGE);
        }
        if self.basket.len() >= BASKET_MAX {
            return Some(FULL_MESSAGE);
        }
        self.basket.push(sel);
        None
    }

    pub fn clear_basket(&mut self) {
        self.basket.clear();
        self.compare_open = false;
    }

    pub fn remove_compare(&mut self, index: usize) {
        if index < self.basket.len() {
            self.basket.remove(index);
        }
        if self.basket.is_empty() {
            self.compare_open = false;
        }
    }

    pub fn show_compare(&mut self) {
        self.compare_open = true;
    }

    pub fn close_compare(&mut self) {
        self.compare_open = false;
    }

    pub fn basket_items(&self) -> Vec<&Item> {
        self.basket.iter().map(|&i| &self.items[i]).collect()
    }

    pub fn compare(&self) -> CompareTable {
        compare_table(&self.basket_items())
    }

    /// 진화 비용 계산으로 넘길 (분류, 부위, 이름)
    pub fn evolution_selection(&self) -> Option<(Category, &'static str, String)> {
        let item = self.selected_item().filter(|i| i.shows_evolution())?;
        let (cat, part) = item.evo_target()?;
        Some((cat, part, item.name.clone()))
    }

    /// 계수 계산기로 넘길 장비 번호
    pub fn coefficient_selection(&self) -> Option<usize> {
        self.selected.filter(|&i| self.items[i].shows_coefficient())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(name: &str, group: &str, category: &str) -> Item {
        Item {
            name: name.into(),
            group: group.into(),
            category: category.into(),
            ..Default::default()
        }
    }

    #[test]
    fn max_base_stat_reads_ranges() {
        assert_eq!(max_base_stat("122-132"), 132.0);
        assert_eq!(max_base_stat("30 (+50)"), 30.0);
        assert_eq!(max_base_stat("21~22"), 22.0);
        assert_eq!(max_base_stat("?"), -1.0);
        assert_eq!(max_base_stat(""), -1.0);
        assert_eq!(max_base_stat("(5"), 5.0);
    }

    #[test]
    fn basket_rules() {
        let items = (0..6)
            .map(|n| item(&format!("a{n}"), "무기", "검"))
            .collect();
        let mut d = Dictionary::new(items);
        assert_eq!(d.add_to_compare(), None);
        assert!(d.basket.is_empty());
        for n in 0..4 {
            d.select(n);
            assert_eq!(d.add_to_compare(), None);
        }
        assert_eq!(d.add_to_compare(), Some(DUPLICATE_MESSAGE));
        d.select(5);
        assert_eq!(d.add_to_compare(), Some(FULL_MESSAGE));
        d.show_compare();
        assert_eq!(d.pane(), Pane::Compare);
        d.select(4);
        assert_eq!(d.pane(), Pane::Detail);
        d.show_compare();
        for _ in 0..4 {
            d.remove_compare(0);
        }
        assert_eq!(d.pane(), Pane::Detail);
    }

    #[test]
    fn evolution_targets() {
        let mut i = item("이클립스 헬름", "세트", "x");
        i.part = "helm".into();
        assert!(i.shows_evolution());
        i.part = "gauntlet".into();
        assert_eq!(i.evo_target(), Some((Category::Equipment, "gloves")));
        i.part = "artifact".into();
        assert!(!i.shows_evolution());
        let w = item("세크리드 크리스", "무기", "단검");
        assert_eq!(w.evo_target(), Some((Category::Weapon, "")));
        assert!(!w.shows_evolution());
    }
}
