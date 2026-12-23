//! 대미지 계산 (설계 `docs/talesdb-features.md` 3-6): 계수 계산기에 적은 상태로 1타·총 대미지·잡는 횟수를 낸다.
//!
//! 기능 계약
//! - 최종 계수 = ⌊스탯 계수 + 장비 계수⌋ + ⌊장비 계수 ÷ 125⌋ × 25. 장비 계수의 지역 코어는 고른 몬스터의 것이다(연마강화 마스터 기준).
//! - 1타는 `최종 계수 + 1 − 방어`에 스킬·치명타 → 속성 → 시에나 → 최종 대미지 → 계열 공격력·피해 감소·고정 감소 → 각성 → 공격 피해량
//!   → 추가 감소 → 받는 피해 증가를 차례로 적용하고 단계마다 소수를 버린다. 물리 계열과 마법 계열은 계열 공격력과 피해 감소의 순서가 다르다.
//!   결과는 1 이상, 에타 레벨의 최대 대미지 이하이다.
//! - 1타의 최댓값은 `⌊⌊스탯 계수 + DEX × 3⌋ ÷ 18⌋`만큼 높은 계수로 셈한다.
//! - 총 대미지 = ⌊(1타 × 타수 + 무기 추가 대미지) × (1 + 추가 대미지 ÷ 100)⌋. 키메라에는 무기 추가 대미지가 붙지 않는다.
//! - 한도: 공격 피해량은 이자벨 50·일반 30(도핑, [`super::buff_book`])·스킬 65·기본발동 80·특수 65, 계열 공격력 73, 최종 대미지 45,
//!   받는 피해 증가 40, 능력치 감소 20. "직접 더하기" 칸은 한도 밖에서 더한다.
//! - 장비에 붙는 값은 [`super::calc_fields`]의 `damage` 칸에서, 나머지는 [`FIELDS`]에서 읽는다. 장비를 고르지 않았거나 뺀 줄은 0이다.
//! - 캐릭터·스킬 배율·에타 레벨이 없으면 계산하지 않고 무엇이 없는지 알린다.
//! - 몬스터 수치와 식은 실제 기록에서 거꾸로 구한 값이다. 찌르기·베기는 기록이 모자라 물리복합과 같은 순서로 둔다([`Report::unverified`]).
//! - 회귀: `tests/damage_golden.rs`(TalesDB 식을 돌린 결과와 비교).

use std::sync::OnceLock;

use serde_json::Value;

use super::buff_book::DamagePart;
use super::calc_fields::{self as fields, Field, Kind, Values};
use super::coefficient::{AttackType, Form, Numbers, PARTS, part_index};
use super::{js_number_string, locale};

// ---------- 자료 ----------

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Monster {
    pub id: String,
    pub group: String,
    pub name: String,
    pub stat_def: f64,
    pub fixed_def: f64,
    pub fixed_cut: f64,
    pub cut_a: f64,
    pub cut_b: f64,
    pub boss_cut: f64,
    pub attribute: f64,
    pub hp: f64,
    /// 붙는 지역 코어 (`none`이면 없음)
    pub core: String,
}

impl Monster {
    /// 고르기 목록의 이름
    pub fn label(&self) -> String {
        match self.group.as_str() {
            "" | "사냥터 필드" => self.name.clone(),
            g if g.ends_with(&self.name) => g.to_string(),
            g => format!("{g} · {}", self.name),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Skill {
    pub attack: AttackType,
    pub name: String,
    pub power: f64,
    pub crit: f64,
    pub hits: f64,
    /// 그림 파일 이름
    pub icon: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Effect {
    pub attack: f64,
    pub taken: f64,
    pub reduce: f64,
    pub additional: f64,
    pub main_stat: f64,
}

impl Effect {
    /// `공격 피해량 20, 받는 피해 20`
    pub fn text(&self) -> String {
        [
            ("공격 피해량", self.attack),
            ("받는 피해", self.taken),
            ("능력치 감소", self.reduce),
            ("추가 대미지", self.additional),
            ("주스탯", self.main_stat),
        ]
        .into_iter()
        .filter(|(_, v)| *v > 0.0)
        .map(|(name, v)| format!("{name} {}", js_number_string(v)))
        .collect::<Vec<_>>()
        .join(", ")
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CharacterBuff {
    pub name: String,
    pub attacks: Vec<AttackType>,
    pub on: Effect,
    /// 켜지 않아도 붙는 효과
    pub off: Effect,
    /// 같은 묶음끼리는 하나만 켠다
    pub exclusive: String,
    /// 그림 파일 이름. 없으면 빈 글
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Character {
    pub name: String,
    pub skills: Vec<Skill>,
    pub buffs: Vec<CharacterBuff>,
}

pub struct Data {
    pub monsters: Vec<Monster>,
    pub characters: Vec<Character>,
    /// 에타 레벨(1부터)마다 (최대 대미지, 각성 배율 %)
    pub levels: Vec<(f64, f64)>,
}

fn list(json: &str) -> Vec<Value> {
    serde_json::from_str(json).expect("대미지 자료")
}

fn text(v: &Value, key: &str) -> String {
    v[key].as_str().unwrap_or_default().to_string()
}

fn num(v: &Value, key: &str) -> f64 {
    v[key].as_f64().unwrap_or(0.0)
}

fn effect(v: &Value) -> Effect {
    Effect {
        attack: num(v, "attack"),
        taken: num(v, "taken"),
        reduce: num(v, "reduce"),
        additional: num(v, "additional"),
        main_stat: num(v, "mainStat"),
    }
}

pub fn data() -> &'static Data {
    static DATA: OnceLock<Data> = OnceLock::new();
    DATA.get_or_init(|| Data {
        monsters: list(include_str!("../../../../assets/data/monsters.json"))
            .iter()
            .map(|v| Monster {
                id: text(v, "id"),
                group: text(v, "group"),
                name: text(v, "name"),
                stat_def: num(v, "statDef"),
                fixed_def: num(v, "fixedDef"),
                fixed_cut: num(v, "fixedCut"),
                cut_a: num(v, "cutA"),
                cut_b: num(v, "cutB"),
                boss_cut: num(v, "bossCut"),
                attribute: num(v, "attribute"),
                hp: num(v, "hp"),
                core: text(v, "core"),
            })
            .collect(),
        characters: list(include_str!("../../../../assets/data/damage_skills.json"))
            .iter()
            .map(|v| {
                let each = |key: &str| v[key].as_array().cloned().unwrap_or_default();
                let attack = |v: &Value| v.as_str().and_then(AttackType::parse);
                Character {
                    name: text(v, "character"),
                    skills: each("skills")
                        .iter()
                        .filter_map(|s| {
                            Some(Skill {
                                attack: attack(&s["type"])?,
                                name: text(s, "name"),
                                power: num(s, "power"),
                                crit: num(s, "crit"),
                                hits: num(s, "hits"),
                                icon: text(s, "icon"),
                            })
                        })
                        .collect(),
                    buffs: each("buffs")
                        .iter()
                        .map(|b| CharacterBuff {
                            name: text(b, "name"),
                            attacks: b["types"]
                                .as_array()
                                .into_iter()
                                .flatten()
                                .filter_map(attack)
                                .collect(),
                            on: effect(&b["on"]),
                            off: effect(&b["off"]),
                            exclusive: text(b, "exclusive"),
                            icon: text(b, "icon"),
                        })
                        .collect(),
                }
            })
            .collect(),
        levels: list(include_str!("../../../../assets/data/eta_levels.json"))
            .iter()
            .map(|v| (num(v, "maxDamage"), num(v, "awakening")))
            .collect(),
    })
}

pub fn character(name: &str) -> Option<&'static Character> {
    data().characters.iter().find(|c| c.name == name)
}

// ---------- 설정 칸 ----------

const LINK_FINAL: &[(&str, &str)] = &[
    ("", "없음"),
    ("1", "4%"),
    ("2", "8%"),
    ("3", "12%"),
    ("4", "16%"),
    ("5", "20%"),
];
const UP_TO_5: &[(&str, &str)] = &[
    ("", "0%"),
    ("1", "1%"),
    ("2", "2%"),
    ("3", "3%"),
    ("4", "4%"),
    ("5", "5%"),
];
const DEEP_RUNE: &[(&str, &str)] = &[("", "없음"), ("3", "3%"), ("6", "6%"), ("9", "9%")];
const SNIPER: &[(&str, &str)] = &[
    ("", "없음"),
    ("5", "5%"),
    ("10", "10%"),
    ("15", "15%"),
    ("20", "20%"),
    ("25", "25%"),
    ("28", "28%"),
    ("31", "31%"),
    ("34", "34%"),
    ("37", "37%"),
    ("40", "40%"),
];
const CUSTOM_CORE: &[(&str, &str)] = &[
    ("", "없음"),
    ("abyss", "어비스"),
    ("eclipse", "이클립스"),
    ("rubicona", "루비코나"),
    ("mercurial", "머큐리얼"),
];

/// 설정 묶음 (키, 이름). 캐릭터 버프는 캐릭터마다 달라 [`Character::buffs`]에서 만든다.
pub const GROUPS: [(&str, &str); 6] = [
    ("skill", "스킬"),
    ("crit", "치명타 · 최종 대미지"),
    ("attack", "공격 피해량 · 추가 대미지"),
    ("party", "파티에서 받는 버프"),
    ("extra", "직접 더하기"),
    ("monster", "직접 적는 몬스터"),
];

#[rustfmt::skip]
pub const FIELDS: &[Field] = &[
    Field { row: "skill", key: "power", label: "스킬 배율 %", kind: Kind::Number, damage: true },
    Field { row: "skill", key: "crit", label: "치명타 배율 %", kind: Kind::Number, damage: true },
    Field { row: "skill", key: "hits", label: "타수", kind: Kind::Number, damage: true },
    Field { row: "skill", key: "etaLevel", label: "에타 레벨", kind: Kind::Number, damage: true },
    Field { row: "skill", key: "element", label: "속성 값", kind: Kind::Number, damage: true },
    Field { row: "skill", key: "combo", label: "콤보 (1.15배)", kind: Kind::Toggle, damage: true },
    Field { row: "crit", key: "weak", label: "약점 공격 (치명타 배율 +40%)", kind: Kind::Toggle, damage: true },
    Field { row: "crit", key: "judge", label: "심판 단계 (0~40)", kind: Kind::Number, damage: true },
    Field { row: "crit", key: "linkCrit", label: "소울링크 치명타 단계 (0~20)", kind: Kind::Number, damage: true },
    Field { row: "crit", key: "linkFinal", label: "소울링크 최종 대미지", kind: Kind::Choice(LINK_FINAL), damage: true },
    Field { row: "crit", key: "setMercurial", label: "머큐리얼 코어 세트", kind: Kind::Choice(UP_TO_5), damage: true },
    Field { row: "crit", key: "setAbyss", label: "어비스 코어 세트", kind: Kind::Choice(UP_TO_5), damage: true },
    Field { row: "crit", key: "setEclipse", label: "이클립스 코어 세트", kind: Kind::Choice(UP_TO_5), damage: true },
    Field { row: "crit", key: "setRubicona", label: "루비코나 코어 세트", kind: Kind::Choice(UP_TO_5), damage: true },
    Field { row: "crit", key: "corridor", label: "회랑 최종 대미지", kind: Kind::Choice(UP_TO_5), damage: true },
    Field { row: "crit", key: "club", label: "클럽 공격력 증가 (최종 +5%)", kind: Kind::Toggle, damage: true },
    Field { row: "attack", key: "fever", label: "피버 (공격 피해량 +10%)", kind: Kind::Toggle, damage: true },
    Field { row: "attack", key: "deepRune", label: "심화 룬 공격 피해량", kind: Kind::Choice(DEEP_RUNE), damage: true },
    Field { row: "attack", key: "sniper", label: "저격 연마 추가 대미지", kind: Kind::Choice(SNIPER), damage: true },
    Field { row: "party", key: "party.벼락치기", label: "벼락치기 (공격 피해량 20)", kind: Kind::Toggle, damage: true },
    Field { row: "party", key: "party.아리아", label: "아리아 (받는 피해 20)", kind: Kind::Toggle, damage: true },
    Field { row: "party", key: "party.하드웨폰", label: "하드웨폰 (공격 피해량 20)", kind: Kind::Toggle, damage: true },
    Field { row: "party", key: "party.포이즌 노바", label: "포이즌 노바 (공격 피해량 20, 받는 피해 20, 능력치 감소 25)", kind: Kind::Toggle, damage: true },
    Field { row: "party", key: "party.업라이징", label: "업라이징 (공격 피해량 18, 받는 피해 10)", kind: Kind::Toggle, damage: true },
    Field { row: "party", key: "party.선버스트", label: "선버스트 (공격 피해량 2, 능력치 감소 20)", kind: Kind::Toggle, damage: true },
    Field { row: "party", key: "party.빛의 노래", label: "빛의 노래 (공격 피해량 10)", kind: Kind::Toggle, damage: true },
    Field { row: "extra", key: "x.attack", label: "공격 피해량 %", kind: Kind::Number, damage: true },
    Field { row: "extra", key: "x.series", label: "계열 공격력 %", kind: Kind::Number, damage: true },
    Field { row: "extra", key: "x.additional", label: "추가 대미지 %", kind: Kind::Number, damage: true },
    Field { row: "extra", key: "x.siena", label: "시에나 공격력 %", kind: Kind::Number, damage: true },
    Field { row: "extra", key: "x.crit", label: "치명타 배율 %", kind: Kind::Number, damage: true },
    Field { row: "extra", key: "x.final", label: "최종 대미지 %", kind: Kind::Number, damage: true },
    Field { row: "extra", key: "x.taken", label: "받는 피해 증가 %", kind: Kind::Number, damage: true },
    Field { row: "extra", key: "x.reduce", label: "능력치 감소 %", kind: Kind::Number, damage: true },
    Field { row: "monster", key: "m.statDef", label: "스탯 방어", kind: Kind::Number, damage: true },
    Field { row: "monster", key: "m.fixedDef", label: "고정 방어", kind: Kind::Number, damage: true },
    Field { row: "monster", key: "m.cutA", label: "피해 감소 1단계 %", kind: Kind::Number, damage: true },
    Field { row: "monster", key: "m.cutB", label: "피해 감소 2단계 %", kind: Kind::Number, damage: true },
    Field { row: "monster", key: "m.fixedCut", label: "고정 감소", kind: Kind::Number, damage: true },
    Field { row: "monster", key: "m.bossCut", label: "추가 감소 %", kind: Kind::Number, damage: true },
    Field { row: "monster", key: "m.attribute", label: "속성", kind: Kind::Number, damage: true },
    Field { row: "monster", key: "m.hp", label: "HP", kind: Kind::Number, damage: true },
    Field { row: "monster", key: "m.core", label: "붙는 코어", kind: Kind::Choice(CUSTOM_CORE), damage: true },
];

/// 파티 버프 칸(`party.<이름>`)의 스킬 그림. 그 스킬을 쓰는 캐릭터의 버프에서 찾는다.
pub fn party_icon(key: &str) -> Option<&'static str> {
    let name = key.strip_prefix("party.")?;
    data()
        .characters
        .iter()
        .flat_map(|c| &c.buffs)
        .find(|b| b.name == name)
        .map(|b| b.icon.as_str())
}

/// 파티 버프 (이름, 공격 피해량, 받는 피해 증가, 능력치 감소)
const PARTY: [(&str, f64, f64, f64); 7] = [
    ("벼락치기", 20.0, 0.0, 0.0),
    ("아리아", 0.0, 20.0, 0.0),
    ("하드웨폰", 20.0, 0.0, 0.0),
    ("포이즌 노바", 20.0, 20.0, 25.0),
    ("업라이징", 18.0, 10.0, 0.0),
    ("선버스트", 2.0, 0.0, 20.0),
    ("빛의 노래", 10.0, 0.0, 0.0),
];

/// 직접 적은 몬스터를 뜻하는 `monster` 값
pub const CUSTOM: &str = "custom";

/// 저장된 설정에서 아는 칸만 남긴다.
pub fn clean(values: &Values) -> Values {
    let known = |key: &str, v: &str| {
        if let Some(f) = FIELDS.iter().find(|f| f.key == key) {
            return f.kind.accepts(v);
        }
        let mine = values.get("character").and_then(|name| character(name));
        match key {
            "character" => character(v).is_some(),
            "skill" => mine.is_some_and(|c| c.skills.iter().any(|s| s.name == v)),
            "monster" => v == CUSTOM || data().monsters.iter().any(|m| m.id == v),
            _ => key.strip_prefix("buff.").is_some_and(|name| {
                v == "1" && mine.is_some_and(|c| c.buffs.iter().any(|b| b.name == name))
            }),
        }
    };
    values
        .iter()
        .filter(|(k, v)| known(k, v))
        .map(|(k, v)| (k.clone(), v.clone()))
        .collect()
}

/// 캐릭터를 바꾼다: 그 캐릭터의 버프를 지우고 계열에 맞는 첫 스킬을 채운다.
pub fn set_character(values: &mut Values, name: &str, attack: AttackType) {
    values.retain(|k, _| !k.starts_with("buff."));
    fields::set(values, "character", name);
    let skill = character(name).and_then(|c| c.skills.iter().find(|s| s.attack == attack));
    set_skill(values, skill);
}

/// 스킬을 고르면 배율·치명타 배율·타수를 채운다.
pub fn set_skill(values: &mut Values, skill: Option<&Skill>) {
    let n = |v: Option<f64>| v.map(js_number_string).unwrap_or_default();
    fields::set(values, "skill", skill.map_or("", |s| s.name.as_str()));
    fields::set(values, "power", &n(skill.map(|s| s.power)));
    fields::set(values, "crit", &n(skill.map(|s| s.crit)));
    fields::set(values, "hits", &n(skill.map(|s| s.hits)));
}

/// 계열을 바꾸면 고른 스킬을 그 계열의 첫 스킬로 바꾼다 (이미 그 계열이면 그대로).
/// 그 계열의 스킬이 없는 캐릭터는 비우고, 스킬 없이 직접 적은 배율은 둔다.
pub fn match_attack(values: &mut Values, attack: AttackType) {
    let Some(c) = values.get("character").and_then(|n| character(n)) else {
        return;
    };
    let now = values
        .get("skill")
        .and_then(|n| c.skills.iter().find(|s| s.name == *n));
    if now.is_some_and(|s| s.attack == attack) {
        return;
    }
    let next = c.skills.iter().find(|s| s.attack == attack);
    if now.is_some() || next.is_some() {
        set_skill(values, next);
    }
}

/// 지금 계열에서 쓰는 캐릭터 버프
pub fn character_buffs(
    values: &Values,
    attack: AttackType,
) -> impl Iterator<Item = &'static CharacterBuff> {
    values
        .get("character")
        .and_then(|n| character(n))
        .into_iter()
        .flat_map(|c| &c.buffs)
        .filter(move |b| b.attacks.contains(&attack))
}

/// 캐릭터 버프를 켜고 끈다. 함께 못 쓰는 버프는 끈다.
pub fn toggle_buff(values: &mut Values, name: &str) {
    let key = format!("buff.{name}");
    if values.remove(&key).is_some() {
        return;
    }
    if let Some(c) = values.get("character").and_then(|n| character(n))
        && let Some(b) = c.buffs.iter().find(|b| b.name == name)
        && !b.exclusive.is_empty()
    {
        for other in c.buffs.iter().filter(|o| o.exclusive == b.exclusive) {
            values.remove(&format!("buff.{}", other.name));
        }
    }
    values.insert(key, "1".into());
}

/// 고른 몬스터 (고르지 않았으면 골고다의 협곡)
pub fn monster(values: &Values) -> Monster {
    let id = values.get("monster").map_or("골고다 협곡", String::as_str);
    if id == CUSTOM {
        let n = |k: &str| fields::number(values, k);
        let pct = |k: &str| n(k).min(100.0);
        return Monster {
            id: CUSTOM.into(),
            group: String::new(),
            name: "직접 적은 몬스터".into(),
            stat_def: n("m.statDef"),
            fixed_def: n("m.fixedDef"),
            fixed_cut: n("m.fixedCut"),
            cut_a: pct("m.cutA"),
            cut_b: pct("m.cutB"),
            boss_cut: pct("m.bossCut"),
            attribute: n("m.attribute"),
            hp: n("m.hp"),
            core: values
                .get("m.core")
                .cloned()
                .unwrap_or_else(|| "none".into()),
        };
    }
    data()
        .monsters
        .iter()
        .find(|m| m.id == id)
        .cloned()
        .unwrap_or_default()
}

// ---------- 한 타 ----------

/// 한 타를 셈하는 값. 비율은 모두 %.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Hit {
    pub physical: bool,
    pub power: f64,
    pub crit: f64,
    pub crit_factor: f64,
    pub combo: bool,
    pub element: f64,
    pub siena: f64,
    pub final_damage: f64,
    pub series: f64,
    /// 물리/마법 피해 증폭 10%
    pub amp: bool,
    pub attack: f64,
    pub taken: f64,
    pub reduce: f64,
    /// 각성 배율 % (254 = 2.54배)
    pub awakening: f64,
    pub cap: f64,
}

/// 소수 넷째 자리까지의 정수
fn q(v: f64) -> i128 {
    (v * 10000.0).round() as i128
}

/// 내림(x × (1 + pct/100))
fn up(x: i128, pct: f64) -> i128 {
    (x * (1_000_000 + q(pct))).div_euclid(1_000_000)
}

/// x − 내림(x × pct/100)
fn cut(x: i128, pct: f64) -> i128 {
    x - (x * q(pct)).div_euclid(1_000_000)
}

/// 속성 배율 % (100~150, 소수 버림)
pub fn element_percent(mine: f64, monster: f64) -> f64 {
    (((mine - monster) * 0.625 + 100.0).clamp(100.0, 150.0) + 1e-9).floor()
}

/// 능력치 감소를 적용한 방어. 고정 방어는 깎이지 않는다.
pub fn defense(m: &Monster, reduce: f64) -> f64 {
    (m.stat_def * (100.0 - reduce) / 100.0 - 1e-9)
        .ceil()
        .max(0.0)
        + m.fixed_def
}

/// 최종 계수
pub fn final_coefficient(stat: f64, equip: f64) -> f64 {
    (stat + equip + 1e-9).floor() + (equip / 125.0 + 1e-9).floor() * 25.0
}

/// 최댓값에 더하는 계수
pub fn spread(stat: f64, dex: f64) -> f64 {
    ((stat + dex * 3.0 + 1e-9).floor() / 18.0).floor()
}

/// 단계마다의 값. 마지막이 1타이다.
pub fn hit_steps(h: &Hit, m: &Monster, coefficient: f64) -> Vec<(&'static str, i128)> {
    let mut steps = Vec::new();
    let mut put = |name: &'static str, v: i128| {
        steps.push((name, v));
        v
    };
    let base = put(
        "계수 − 방어",
        (coefficient + 1.0 - defense(m, h.reduce)).floor() as i128,
    );
    let crit = (q(h.crit) * (100 + h.crit_factor.floor() as i128)).div_euclid(1_000_000);
    let combo = if h.combo { 115 } else { 100 };
    let mut x = put(
        "스킬 · 치명타",
        (base * q(h.power) * crit * combo).div_euclid(10_000_000_000),
    );
    let element = element_percent(h.element, m.attribute) as i128;
    x = put("속성", (x * element).div_euclid(100));
    x = put("시에나", up(x, h.siena));
    x = put("최종 대미지", up(x, h.final_damage));
    let fixed = m.fixed_cut as i128;
    if h.physical {
        x = put("피해 감소", cut(x, m.cut_b) - fixed);
        if h.amp {
            x = put("피해 증폭", up(x, 10.0));
        }
        x = put("계열 공격력", up(x, h.series));
        if m.cut_a > 0.0 {
            x = put("피해 감소 (둘째)", cut(x, m.cut_a));
        }
    } else {
        x = put("계열 공격력", up(x, h.series));
        if m.cut_a > 0.0 {
            x = put("피해 감소", cut(x, m.cut_a));
        }
        if h.amp {
            x = put("피해 증폭", up(x, 10.0));
        }
        x = put("피해 감소 (둘째)", cut(x, m.cut_b) - fixed);
    }
    x = put("각성", (x * q(h.awakening)).div_euclid(1_000_000));
    // 게임은 공격 피해량만 실수로 곱한다 (딱 정수가 되는 값에서 1 작게 나온다)
    x = put(
        "공격 피해량",
        x + (x as f64 * (h.attack / 100.0)).floor() as i128,
    );
    if m.boss_cut > 0.0 {
        x = put("추가 감소", cut(x, m.boss_cut));
    }
    if h.taken > 0.0 {
        x = put("받는 피해 증가", up(x, h.taken));
    }
    put("1타", x.max(1).min(h.cap as i128));
    steps
}

/// 스킬 한 번의 총 대미지
pub fn total(hit: f64, hits: f64, weapon: f64, additional: f64, m: &Monster) -> f64 {
    let weapon = if m.id.contains("키메라") {
        0.0
    } else {
        weapon
    };
    ((hit * hits + weapon) * (1.0 + additional / 100.0)).floor()
}

// ---------- 무기 추가 대미지 ----------

/// 무기 종류마다 (종류, 스탯 번호와 배수 두 개). 스탯은 찌르기·베기·마공·마방.
type WeaponGroup = (&'static [&'static str], [(usize, f64); 2]);

const WEAPONS: [WeaponGroup; 6] = [
    (
        &[
            "세검",
            "단검",
            "창",
            "스몰소드",
            "물리총",
            "클로",
            "핸드런처",
        ],
        [(0, 6.67), (1, 1.0)],
    ),
    (
        &["장검", "태도", "메이스", "단도", "봉", "플레일"],
        [(0, 4.55), (1, 4.55)],
    ),
    (
        &[
            "평도",
            "도끼",
            "채찍",
            "카라",
            "물리검",
            "사이드",
            "아밍소드",
            "소드셰이프",
        ],
        [(1, 6.67), (0, 1.0)],
    ),
    (
        &["스태프", "완드", "마법총", "셉터", "토템"],
        [(2, 6.95), (3, 1.05)],
    ),
    (&["대검"], [(2, 4.55), (1, 3.85)]),
    (&["로드", "핸드벨", "마법검", "해머"], [(3, 7.7), (2, 0.7)]),
];

/// +1~+11의 강화 상수
const ENHANCE: [f64; 11] = [
    2.0, 5.0, 9.0, 15.0, 23.0, 34.0, 48.0, 71.0, 103.0, 144.0, 200.0,
];
/// +12~+15의 등급별 가장 높은 강화 상수 (최상·상·중·하·최하)
const ENHANCE_TOP: [[f64; 5]; 4] = [
    [1400.0, 1364.0, 1189.0, 909.0, 769.0],
    [2300.0, 2259.0, 2059.0, 1739.0, 1579.0],
    [3300.0, 3254.0, 3029.0, 2669.0, 2489.0],
    [4400.0, 4349.0, 4099.0, 3699.0, 3499.0],
];

/// 무기 강화의 추가 대미지. `stats`는 무기의 (주, 부) 기본+강화 스탯.
/// 모르는 무기 종류는 0이다. 직접 적은 값(`enhDamage`)이 있으면 그것을 쓴다. 싱크는 단계마다 10%.
pub fn weapon_damage(x: &Values, weapon: &str, attack: AttackType, stats: (f64, f64)) -> f64 {
    let sync = fields::number(x, "enhSync").round().min(20.0);
    let boost = |v: f64| (v * (10.0 + sync) / 10.0 + 1e-6).floor();
    let direct = fields::number(x, "enhDamage");
    if direct > 0.0 {
        return boost(direct.floor());
    }
    let level = fields::number(x, "enhLevel") as usize;
    let Some((_, weights)) = WEAPONS.iter().find(|(types, _)| types.contains(&weapon)) else {
        return 0.0;
    };
    let grade = match x.get("enhGrade").map(String::as_str) {
        Some("최상") => 0,
        Some("상") => 1,
        Some("하") => 3,
        Some("최하") => 4,
        _ => 2,
    };
    let constant = match level {
        1..=11 => ENHANCE[level - 1],
        12..=15 => ENHANCE_TOP[level - 12][grade],
        _ => return 0.0,
    };
    let (main, sub) = attack.stat_index();
    let [(a, wa), (b, wb)] = *weights;
    // 무기의 두 스탯이 계열의 두 스탯과 같으면 이름대로, 아니면 순서대로 곱한다
    let same = [a, b].iter().all(|i| *i == main || *i == sub);
    let (va, vb) = if same && a == sub {
        (stats.1, stats.0)
    } else {
        stats
    };
    let weighted = (va * wa + vb * wb + 1e-9).floor();
    boost((constant * weighted / 5.0 + 1e-9).floor())
}

// ---------- 합치기 ----------

/// 한도가 있는 합
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Capped {
    pub sum: f64,
    pub cap: f64,
    /// 한도 밖에서 더하는 값
    pub extra: f64,
}

impl Capped {
    pub fn value(self) -> f64 {
        self.sum.min(self.cap) + self.extra
    }

    /// `35/45%`, 한도를 넘으면 `45/45% (5 초과)`
    pub fn text(self) -> String {
        let over = self.sum - self.cap;
        let mut out = format!(
            "{}/{}%",
            js_number_string(self.sum.min(self.cap)),
            js_number_string(self.cap)
        );
        if over > 0.0 {
            out += &format!(" ({} 초과)", js_number_string(over));
        }
        if self.extra > 0.0 {
            out += &format!(" +{}", js_number_string(self.extra));
        }
        out
    }
}

/// 항목별 합
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sums {
    pub doping: f64,
    pub attack_skill: Capped,
    pub attack_basic: Capped,
    pub attack_special: Capped,
    pub attack_extra: f64,
    pub series: Capped,
    pub final_damage: Capped,
    pub taken: Capped,
    pub reduce: Capped,
    pub crit_factor: f64,
    pub siena: f64,
    pub additional: f64,
    pub weapon: f64,
}

impl Sums {
    /// 공격 피해량 합계
    pub fn attack(&self) -> f64 {
        self.doping
            + self.attack_skill.value()
            + self.attack_basic.value()
            + self.attack_special.value()
            + self.attack_extra
    }
}

/// 계산에 드는 것
pub struct Input<'a> {
    pub form: &'a Form,
    pub numbers: &'a Numbers,
    pub settings: &'a Values,
    /// 고른 도핑의 공격 피해량 ([`super::buff_book::damage_parts`])
    pub doping: &'a [DamagePart],
    /// 고른 무기의 종류 (장비 사전 분류)
    pub weapon: &'a str,
}

impl Input<'_> {
    fn row_on(&self, row: &str) -> bool {
        let worn = part_index(row).is_none_or(|p| self.form.rows[p].gear.is_some());
        worn && !fields::on(&self.form.extras, &format!("off.{row}"))
    }

    /// 장비 칸의 값 (뺀 줄은 0)
    fn gear(&self, row: &str, key: &str) -> f64 {
        if self.row_on(row) {
            fields::number(&self.form.extras, key)
        } else {
            0.0
        }
    }

    /// 아티팩트의 (계열 공격력, 공격 피해량)
    fn artifact(&self) -> (f64, f64) {
        if !self.row_on("artifact") {
            return (0.0, 0.0);
        }
        if let Some(v) = self.form.extras.get("artifactEffect") {
            return match v.strip_prefix("atk") {
                Some(n) => (0.0, n.parse().unwrap_or(0.0)),
                None => (v.parse().unwrap_or(0.0), 0.0),
            };
        }
        let name = part_index("artifact")
            .and_then(|p| self.form.rows[p].gear.as_ref())
            .map_or("", |g| g.item.name.as_str());
        let series = [
            ("프시키", 20.0),
            ("아크론", 20.0),
            ("이클립스", 30.0),
            ("에테리얼", 35.0),
        ];
        let found = series.iter().find(|(k, _)| name.starts_with(k));
        (found.map_or(0.0, |(_, v)| *v), 0.0)
    }

    /// 캐릭터 버프와 파티 버프의 합. 같은 버프를 직접 켰으면 파티 몫은 세지 않는다.
    fn buffs(&self) -> Effect {
        let s = self.settings;
        let mut out = Effect::default();
        let mut add = |e: Effect| {
            out.attack += e.attack;
            out.taken += e.taken;
            out.reduce += e.reduce;
            out.additional += e.additional;
            out.main_stat += e.main_stat;
        };
        let mut mine = Vec::new();
        for b in character_buffs(s, self.form.attack) {
            let on = fields::on(s, &format!("buff.{}", b.name));
            if on {
                mine.push(b.name.as_str());
            }
            add(if on { b.on } else { b.off });
        }
        for (name, attack, taken, reduce) in PARTY {
            if fields::on(s, &format!("party.{name}")) && !mine.contains(&name) {
                add(Effect {
                    attack,
                    taken,
                    reduce,
                    ..Effect::default()
                });
            }
        }
        out
    }

    pub fn sums(&self, core: &str) -> Sums {
        let s = self.settings;
        let n = |k: &str| fields::number(s, k);
        let flag = |k: &str, v: f64| if fields::on(s, k) { v } else { 0.0 };
        let buffs = self.buffs();
        let (art_series, art_attack) = self.artifact();
        let moon = self.gear("relic", "moonValue");
        let moon_attack = fields::on(&self.form.extras, "moonKind");
        let title = fields::title(&self.form.extras).filter(|_| self.row_on("title"));
        let isolet = s.get("character").is_some_and(|c| c == "이솔렛");
        let kind = self
            .form
            .extras
            .get("kindDamage")
            .filter(|_| self.row_on("weapon"))
            .map_or(0.0, |v| {
                v.trim_start_matches(|c: char| c.is_ascii_alphabetic())
                    .parse()
                    .unwrap_or(0.0)
            });
        let capped = |sum: f64, cap: f64, extra: f64| Capped { sum, cap, extra };
        Sums {
            doping: self.doping.iter().map(DamagePart::applied).sum(),
            attack_skill: capped(buffs.attack, 65.0, 0.0),
            attack_basic: capped(
                title.map_or(0.0, |t| t.attack)
                    + self.gear("weapon", "abilAtk.weapon")
                    + if isolet {
                        self.gear("wrist", "abilAtk.wrist")
                    } else {
                        0.0
                    }
                    + self.gear("gauntlet", "abilAtk.hand")
                    + self.gear("relic", "relicAtk")
                    + flag("fever", 10.0)
                    + n("deepRune"),
                80.0,
                0.0,
            ),
            attack_special: capped(art_attack + if moon_attack { moon } else { 0.0 }, 65.0, 0.0),
            attack_extra: n("x.attack"),
            series: capped(
                art_series
                    + self.gear("wrist", "wristSeries")
                    + if moon_attack { 0.0 } else { moon },
                73.0,
                n("x.series"),
            ),
            final_damage: capped(
                flag("club", 5.0)
                    + n("setMercurial")
                    + n("setAbyss")
                    + n("setEclipse")
                    + n("setRubicona")
                    + n("linkFinal") * 4.0
                    + n("corridor"),
                45.0,
                n("x.final"),
            ),
            taken: capped(buffs.taken, 40.0, n("x.taken")),
            reduce: capped(buffs.reduce, 20.0, n("x.reduce")),
            crit_factor: flag("weak", 40.0)
                + n("judge").min(40.0) * 0.75
                + n("linkCrit").min(20.0) * 1.5
                + n("x.crit"),
            siena: PARTS
                .iter()
                .map(|p| self.gear(p.id, &format!("sienaAtk.{}", p.id)))
                .sum::<f64>()
                + n("x.siena"),
            additional: n("sniper")
                + self.gear("weapon", "gem")
                + kind
                + buffs.additional
                + title
                    .filter(|t| t.core.is_empty() || t.core == core)
                    .map_or(0.0, |t| t.additional)
                + n("x.additional"),
            weapon: if self.row_on("weapon") {
                weapon_damage(
                    &self.form.extras,
                    self.weapon,
                    self.form.attack,
                    self.numbers.weapon,
                )
            } else {
                0.0
            },
        }
    }

    /// 계산하려면 더 있어야 하는 것
    pub fn missing(&self) -> Vec<&'static str> {
        let mut out = Vec::new();
        if !self.settings.contains_key("character") {
            out.push("캐릭터");
        }
        for (key, label) in [("power", "스킬 배율"), ("etaLevel", "에타 레벨")] {
            if fields::number(self.settings, key) <= 0.0 {
                out.push(label);
            }
        }
        out
    }

    pub fn calculate(&self) -> Option<Report> {
        if !self.missing().is_empty() {
            return None;
        }
        let s = self.settings;
        let attack = self.form.attack;
        let monster = monster(s);
        let sums = self.sums(&monster.core);
        let level = (fields::number(s, "etaLevel").round() as usize).clamp(1, data().levels.len());
        let (cap, awakening) = data().levels[level - 1];
        let stat = self.numbers.stat_coeff;
        // 버프로 오르는 주스탯은 장비 기본 주스탯과 같은 무게이다
        let equip = self.numbers.equip_coeff
            + self.numbers.core(&monster.core)
            + self.buffs().main_stat * attack.base_weight();
        let coefficient = final_coefficient(stat, equip);
        let hit = Hit {
            physical: matches!(
                attack,
                AttackType::Stab | AttackType::Hack | AttackType::Phycomp
            ),
            power: fields::number(s, "power")
                + if self.row_on("helm") && fields::on(&self.form.extras, "helmetSkill") {
                    10.0
                } else {
                    0.0
                },
            crit: match fields::number(s, "crit") {
                0.0 => 100.0,
                v => v,
            },
            crit_factor: sums.crit_factor,
            combo: fields::on(s, "combo"),
            element: fields::number(s, "element"),
            siena: sums.siena,
            final_damage: sums.final_damage.value(),
            series: sums.series.value(),
            amp: self.row_on("weapon") && fields::on(&self.form.extras, "amp"),
            attack: sums.attack(),
            taken: sums.taken.value(),
            reduce: sums.reduce.value().min(100.0),
            awakening,
            cap,
        };
        let steps = hit_steps(&hit, &monster, coefficient);
        let last = |steps: &[(&str, i128)]| steps.last().map_or(0.0, |(_, v)| *v as f64);
        let min = last(&steps);
        let max = last(&hit_steps(
            &hit,
            &monster,
            coefficient + spread(stat, self.numbers.dex),
        ));
        let hits = fields::number(s, "hits").max(1.0);
        let total = |d: f64| total(d, hits, sums.weapon, sums.additional, &monster);
        Some(Report {
            coefficient,
            defense: defense(&monster, hit.reduce),
            hit: (min, max),
            total: (total(min), total(max)),
            hits,
            capped: max >= cap,
            unverified: matches!(attack, AttackType::Stab | AttackType::Hack),
            steps: steps
                .iter()
                .map(|(name, v)| (*name, locale(*v as f64)))
                .collect(),
            monster,
            sums,
        })
    }
}

/// 결과
#[derive(Clone, Debug, PartialEq)]
pub struct Report {
    pub monster: Monster,
    pub coefficient: f64,
    pub defense: f64,
    /// 1타 (최소, 최대)
    pub hit: (f64, f64),
    /// 스킬 한 번 (최소, 최대)
    pub total: (f64, f64),
    pub hits: f64,
    /// 에타 레벨의 최대 대미지에 닿음
    pub capped: bool,
    /// 기록으로 다 맞추지 못한 계열
    pub unverified: bool,
    /// 계산 과정 (최솟값)
    pub steps: Vec<(&'static str, String)>,
    pub sums: Sums,
}

impl Report {
    /// 잡는 횟수 (HP를 모르면 `None`)
    pub fn kills(&self) -> Option<f64> {
        (self.monster.hp > 0.0 && self.total.0 > 0.0)
            .then(|| (self.monster.hp / self.total.0).ceil())
    }

    /// 한 번에 깎는 HP %
    pub fn share(&self) -> Option<f64> {
        (self.monster.hp > 0.0).then(|| self.total.0 / self.monster.hp * 100.0)
    }

    /// 한 번에 잡으려면 지금의 몇 배여야 하는지
    pub fn need(&self) -> Option<f64> {
        self.kills()
            .filter(|k| *k > 1.0)
            .map(|_| self.monster.hp / self.total.0)
    }
}

/// `1억 4,125만`, 1만보다 작으면 그대로
pub fn big(n: f64) -> String {
    let man = (n / 10_000.0).floor();
    if man < 1.0 {
        return locale(n);
    }
    let (eok, man) = ((man / 10_000.0).floor(), man % 10_000.0);
    match (eok > 0.0, man > 0.0) {
        (true, true) => format!("{}억 {}만", locale(eok), locale(man)),
        (true, false) => format!("{}억", locale(eok)),
        _ => format!("{}만", locale(man)),
    }
}
