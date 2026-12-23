//! 계수 계산기에서 부위마다 펼쳐 적는 추가 칸 (설계 `docs/talesdb-features.md` 3-8).
//!
//! 기능 계약
//! - 칸은 모두 [`FIELDS`]에 있고, 값은 (키, 글)로 둔다. 빈 칸은 두지 않으므로 아무것도 적지 않으면 예전 저장 값과 같다.
//! - 켜고 끄는 칸은 `"1"`, 고르는 칸은 고른 값, 숫자 칸은 적은 글이다. 모르는 키나 고를 수 없는 값은 읽을 때 버린다.
//! - 계수에 드는 칸은 [`super::coefficient::calculate`]가, 대미지에만 쓰는 칸(`damage`)은 [`super::damage`]가 읽는다.

use std::collections::BTreeMap;

use super::coefficient::AttackType;

/// 적은 칸 (키 → 글)
pub type Values = BTreeMap<String, String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Toggle,
    Number,
    /// (값, 이름). 첫 선택지의 값은 빈 글이다.
    Choice(&'static [(&'static str, &'static str)]),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Field {
    /// 부위 (장비 `PARTS`의 id 또는 `avatar`·`cuff`·`effect`·`relic`·`title`·`link`·`core`)
    pub row: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub kind: Kind,
    /// 대미지에만 쓴다 (계수는 그대로)
    pub damage: bool,
}

const ENHANCE: &[(&str, &str)] = &[
    ("", "없음"),
    ("1", "+1"),
    ("2", "+2"),
    ("3", "+3"),
    ("4", "+4"),
    ("5", "+5"),
    ("6", "+6"),
    ("7", "+7"),
    ("8", "+8"),
    ("9", "+9"),
    ("10", "+10"),
    ("11", "+11"),
    ("12", "+12"),
    ("13", "+13"),
    ("14", "+14"),
    ("15", "+15"),
];
const GRADE: &[(&str, &str)] = &[
    ("", "중"),
    ("최상", "최상"),
    ("상", "상"),
    ("하", "하"),
    ("최하", "최하"),
];
const ABIL_WEAPON: &[(&str, &str)] = &[
    ("", "없음"),
    ("8", "고대 정령 8%"),
    ("9", "심연 9%"),
    ("10", "상실 10%"),
    ("11", "야성 11%"),
];
const ABIL_HAND: &[(&str, &str)] = &[
    ("", "없음"),
    ("6", "고대 정령 6%"),
    ("7", "심연 7%"),
    ("8", "상실 8%"),
    ("9", "야성 9%"),
];
const GEM: &[(&str, &str)] = &[
    ("", "없음"),
    ("45", "45%"),
    ("46", "46%"),
    ("47", "47%"),
    ("48", "48%"),
];
const KIND_DAMAGE: &[(&str, &str)] = &[
    ("", "없음"),
    ("boss18", "일반 보스 18%"),
    ("boss19", "일반 보스 19%"),
    ("boss20", "일반 보스 20%"),
    ("boss21", "일반 보스 21%"),
    ("fever10", "피버 10%"),
    ("fever11", "피버 11%"),
    ("fever12", "피버 12%"),
    ("fever13", "피버 13%"),
    ("undead11", "언데드 11%"),
    ("undead12", "언데드 12%"),
    ("undead13", "언데드 13%"),
    ("undead14", "언데드 14%"),
    ("undead15", "언데드 15%"),
];
const WRIST_SERIES: &[(&str, &str)] = &[
    ("", "없음"),
    ("25", "25%"),
    ("26", "26%"),
    ("27", "27%"),
    ("28", "28%"),
];
const ARTIFACT: &[(&str, &str)] = &[
    ("", "고른 장비대로"),
    ("0", "없음"),
    ("20", "계열 공격력 20%"),
    ("30", "계열 공격력 30%"),
    ("35", "계열 공격력 35%"),
    ("atk20", "공격 피해량 20% (힘)"),
    ("atk30", "공격 피해량 30% (힘)"),
    ("atk35", "공격 피해량 35% (힘)"),
];
const CUFF_ABIL: &[(&str, &str)] = &[
    ("", "없음"),
    ("7", "+7"),
    ("8", "+8"),
    ("9", "+9"),
    ("10", "+10"),
    ("11", "+11"),
    ("12", "+12"),
    ("13", "+13"),
    ("14", "+14"),
    ("15", "+15"),
];
const RELIC_ABIL: &[(&str, &str)] = &[
    ("", "없음"),
    ("1", "+1"),
    ("2", "+2"),
    ("3", "+3"),
    ("4", "+4"),
    ("5", "+5"),
    ("6", "+6"),
    ("7", "+7"),
    ("8", "+8"),
    ("9", "+9"),
    ("10", "+10"),
    ("11", "+11"),
    ("12", "+12"),
    ("13", "+13"),
    ("14", "+14"),
    ("15", "+15"),
];
const RELIC_ATK: &[(&str, &str)] = &[
    ("", "없음"),
    ("5", "5%"),
    ("6", "6%"),
    ("7", "7%"),
    ("8", "8%"),
    ("9", "9%"),
    ("10", "10%"),
];
const MOON_KIND: &[(&str, &str)] = &[("", "계열 공격력"), ("atk", "공격 피해량")];
const MOON_VALUE: &[(&str, &str)] = &[
    ("", "없음"),
    ("1", "1%"),
    ("2", "2%"),
    ("3", "3%"),
    ("4", "4%"),
    ("5", "5%"),
    ("6", "6%"),
    ("7", "7%"),
    ("8", "8%"),
    ("9", "9%"),
    ("10", "10%"),
];
const TITLE_CHOICES: &[(&str, &str)] = &[
    ("", "직접 입력"),
    ("범 내려온다 - 찌르기", "범 내려온다 - 찌르기"),
    ("범 내려온다 - 베기", "범 내려온다 - 베기"),
    ("범 내려온다 - 마법 공격", "범 내려온다 - 마법 공격"),
    ("범 내려온다 - 마법 방어", "범 내려온다 - 마법 방어"),
    ("신묘한 검은토끼 - 찌르기", "신묘한 검은토끼 - 찌르기"),
    ("신묘한 검은토끼 - 베기", "신묘한 검은토끼 - 베기"),
    ("신묘한 검은토끼 - 마법 공격", "신묘한 검은토끼 - 마법 공격"),
    ("신묘한 검은토끼 - 마법 방어", "신묘한 검은토끼 - 마법 방어"),
    ("영검한 청룡 - 찌르기", "영검한 청룡 - 찌르기"),
    ("영검한 청룡 - 베기", "영검한 청룡 - 베기"),
    ("영검한 청룡 - 마법 공격", "영검한 청룡 - 마법 공격"),
    ("영검한 청룡 - 마법 방어", "영검한 청룡 - 마법 방어"),
    ("청아한 달토끼", "청아한 달토끼"),
    ("영성의 푸른 뱀 - 찌르기", "영성의 푸른 뱀 - 찌르기"),
    ("영성의 푸른 뱀 - 베기", "영성의 푸른 뱀 - 베기"),
    ("영성의 푸른 뱀 - 마법 공격", "영성의 푸른 뱀 - 마법 공격"),
    ("영성의 푸른 뱀 - 마법 방어", "영성의 푸른 뱀 - 마법 방어"),
    ("영염의 적마 - 찌르기", "영염의 적마 - 찌르기"),
    ("영염의 적마 - 베기", "영염의 적마 - 베기"),
    ("영염의 적마 - 마법 공격", "영염의 적마 - 마법 공격"),
    ("영염의 적마 - 마법 방어", "영염의 적마 - 마법 방어"),
    ("새벽의 군주", "새벽의 군주"),
    ("이클립스 칭호", "이클립스 칭호"),
];

#[rustfmt::skip]
pub const FIELDS: &[Field] = &[
    Field { row: "helm", key: "polish.helm", label: "광택제", kind: Kind::Toggle, damage: false },
    Field { row: "helm", key: "off.helm", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "helm", key: "sienaAtk.helm", label: "시에나 공격력 %", kind: Kind::Number, damage: true },
    Field { row: "helm", key: "helmetSkill", label: "전설의 스킬 공격력 (배율 +10)", kind: Kind::Toggle, damage: true },
    Field { row: "armor", key: "polish.armor", label: "연마제", kind: Kind::Toggle, damage: false },
    Field { row: "armor", key: "off.armor", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "armor", key: "sienaAtk.armor", label: "시에나 공격력 %", kind: Kind::Number, damage: true },
    Field { row: "weapon", key: "polish.weapon", label: "연마제", kind: Kind::Toggle, damage: false },
    Field { row: "weapon", key: "sienaMain.weapon", label: "시에나 주스탯", kind: Kind::Number, damage: false },
    Field { row: "weapon", key: "sienaSub.weapon", label: "시에나 부스탯", kind: Kind::Number, damage: false },
    Field { row: "weapon", key: "abil2.weapon", label: "어빌 2 주스탯", kind: Kind::Number, damage: false },
    Field { row: "weapon", key: "off.weapon", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "weapon", key: "sienaAtk.weapon", label: "시에나 공격력 %", kind: Kind::Number, damage: true },
    Field { row: "weapon", key: "enhLevel", label: "무기 강화", kind: Kind::Choice(ENHANCE), damage: true },
    Field { row: "weapon", key: "enhGrade", label: "강화 등급", kind: Kind::Choice(GRADE), damage: true },
    Field { row: "weapon", key: "enhSync", label: "싱크", kind: Kind::Number, damage: true },
    Field { row: "weapon", key: "enhDamage", label: "무기 추가 대미지 직접", kind: Kind::Number, damage: true },
    Field { row: "weapon", key: "abilAtk.weapon", label: "어빌리티 종류", kind: Kind::Choice(ABIL_WEAPON), damage: true },
    Field { row: "weapon", key: "amp", label: "물리/마법 피해 증폭 10%", kind: Kind::Toggle, damage: true },
    Field { row: "weapon", key: "gem", label: "강화석 추가 대미지", kind: Kind::Choice(GEM), damage: true },
    Field { row: "weapon", key: "kindDamage", label: "무기 부가 옵션", kind: Kind::Choice(KIND_DAMAGE), damage: true },
    Field { row: "wrist", key: "polish.wrist", label: "광택제", kind: Kind::Toggle, damage: false },
    Field { row: "wrist", key: "sienaMain.wrist", label: "시에나 주스탯", kind: Kind::Number, damage: false },
    Field { row: "wrist", key: "sienaSub.wrist", label: "시에나 부스탯", kind: Kind::Number, damage: false },
    Field { row: "wrist", key: "off.wrist", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "wrist", key: "sienaAtk.wrist", label: "시에나 공격력 %", kind: Kind::Number, damage: true },
    Field { row: "wrist", key: "wristSeries", label: "계열 공격력 부가", kind: Kind::Choice(WRIST_SERIES), damage: true },
    Field { row: "wrist", key: "abilAtk.wrist", label: "어빌리티 종류 (이솔렛)", kind: Kind::Choice(ABIL_WEAPON), damage: true },
    Field { row: "amulet", key: "polish.amulet", label: "광택제", kind: Kind::Toggle, damage: false },
    Field { row: "amulet", key: "off.amulet", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "amulet", key: "sienaAtk.amulet", label: "시에나 공격력 %", kind: Kind::Number, damage: true },
    Field { row: "wing", key: "polish.wing", label: "광택제", kind: Kind::Toggle, damage: false },
    Field { row: "wing", key: "off.wing", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "wing", key: "sienaAtk.wing", label: "시에나 공격력 %", kind: Kind::Number, damage: true },
    Field { row: "gauntlet", key: "polish.gauntlet", label: "광택제", kind: Kind::Toggle, damage: false },
    Field { row: "gauntlet", key: "off.gauntlet", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "gauntlet", key: "sienaAtk.gauntlet", label: "시에나 공격력 %", kind: Kind::Number, damage: true },
    Field { row: "gauntlet", key: "abilAtk.hand", label: "어빌리티 종류", kind: Kind::Choice(ABIL_HAND), damage: true },
    Field { row: "boots", key: "polish.boots", label: "광택제", kind: Kind::Toggle, damage: false },
    Field { row: "boots", key: "off.boots", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "boots", key: "sienaAtk.boots", label: "시에나 공격력 %", kind: Kind::Number, damage: true },
    Field { row: "artifact", key: "polish.artifact", label: "광택제", kind: Kind::Toggle, damage: false },
    Field { row: "artifact", key: "off.artifact", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "artifact", key: "artifactEffect", label: "아티팩트 효과", kind: Kind::Choice(ARTIFACT), damage: true },
    Field { row: "avatar", key: "off.avatar", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "cuff", key: "cuffAbil", label: "어빌리티 주스탯", kind: Kind::Choice(CUFF_ABIL), damage: false },
    Field { row: "cuff", key: "off.cuff", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "effect", key: "polish.effect", label: "광택제", kind: Kind::Toggle, damage: false },
    Field { row: "effect", key: "off.effect", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "relic", key: "relicAbil", label: "어빌리티 주스탯", kind: Kind::Choice(RELIC_ABIL), damage: false },
    Field { row: "relic", key: "off.relic", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "relic", key: "relicAtk", label: "안식 어빌리티 공격 피해량", kind: Kind::Choice(RELIC_ATK), damage: true },
    Field { row: "relic", key: "moonKind", label: "은월의 결정(우) 종류", kind: Kind::Choice(MOON_KIND), damage: true },
    Field { row: "relic", key: "moonValue", label: "은월의 결정(우) 수치", kind: Kind::Choice(MOON_VALUE), damage: true },
    Field { row: "title", key: "title", label: "칭호", kind: Kind::Choice(TITLE_CHOICES), damage: false },
    Field { row: "title", key: "off.title", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "link", key: "linkMain", label: "주스탯", kind: Kind::Number, damage: false },
    Field { row: "link", key: "linkSub", label: "부스탯", kind: Kind::Number, damage: false },
    Field { row: "link", key: "off.link", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
    Field { row: "core", key: "off.core", label: "계산에서 빼기", kind: Kind::Toggle, damage: false },
];

/// 칭호
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Title {
    pub name: &'static str,
    /// 찌르기·베기·마공·마방
    pub stats: [f64; 4],
    /// 공격 피해량 %
    pub attack: f64,
    /// 추가 대미지 %
    pub additional: f64,
    /// 추가 대미지가 붙는 몬스터의 코어 (비었으면 어디서나)
    pub core: &'static str,
}

#[rustfmt::skip]
pub const TITLES: &[Title] = &[
    Title { name: "범 내려온다 - 찌르기", stats: [50.0, 0.0, 0.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "범 내려온다 - 베기", stats: [0.0, 50.0, 0.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "범 내려온다 - 마법 공격", stats: [0.0, 0.0, 50.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "범 내려온다 - 마법 방어", stats: [0.0, 0.0, 0.0, 50.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "신묘한 검은토끼 - 찌르기", stats: [60.0, 0.0, 0.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "신묘한 검은토끼 - 베기", stats: [0.0, 60.0, 0.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "신묘한 검은토끼 - 마법 공격", stats: [0.0, 0.0, 60.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "신묘한 검은토끼 - 마법 방어", stats: [0.0, 0.0, 0.0, 60.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "영검한 청룡 - 찌르기", stats: [70.0, 0.0, 0.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "영검한 청룡 - 베기", stats: [0.0, 70.0, 0.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "영검한 청룡 - 마법 공격", stats: [0.0, 0.0, 70.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "영검한 청룡 - 마법 방어", stats: [0.0, 0.0, 0.0, 70.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "청아한 달토끼", stats: [0.0, 0.0, 0.0, 0.0], attack: 10.0, additional: 0.0, core: "" },
    Title { name: "영성의 푸른 뱀 - 찌르기", stats: [80.0, 0.0, 0.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "영성의 푸른 뱀 - 베기", stats: [0.0, 80.0, 0.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "영성의 푸른 뱀 - 마법 공격", stats: [0.0, 0.0, 80.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "영성의 푸른 뱀 - 마법 방어", stats: [0.0, 0.0, 0.0, 80.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "영염의 적마 - 찌르기", stats: [90.0, 0.0, 0.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "영염의 적마 - 베기", stats: [0.0, 90.0, 0.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "영염의 적마 - 마법 공격", stats: [0.0, 0.0, 90.0, 0.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "영염의 적마 - 마법 방어", stats: [0.0, 0.0, 0.0, 90.0], attack: 20.0, additional: 0.0, core: "" },
    Title { name: "새벽의 군주", stats: [60.0, 60.0, 60.0, 60.0], attack: 0.0, additional: 15.0, core: "" },
    Title { name: "이클립스 칭호", stats: [40.0, 40.0, 40.0, 40.0], attack: 0.0, additional: 20.0, core: "eclipse" },
];

impl Title {
    /// 계열에 맞는 (주, 부) 스탯
    pub fn main_sub(&self, t: AttackType) -> (f64, f64) {
        let (m, s) = t.stat_index();
        (self.stats[m], self.stats[s])
    }
}

pub fn title(values: &Values) -> Option<&'static Title> {
    let name = values.get("title")?;
    TITLES.iter().find(|t| t.name == name)
}

pub fn fields(row: &str) -> impl Iterator<Item = &'static Field> {
    FIELDS.iter().filter(move |f| f.row == row)
}

/// 적은 숫자 (없거나 숫자가 아니면 0, 음수도 0)
pub fn number(values: &Values, key: &str) -> f64 {
    values
        .get(key)
        .map_or(0.0, |v| super::coefficient::value(v))
}

pub fn on(values: &Values, key: &str) -> bool {
    values.contains_key(key)
}

/// 값을 적는다. 빈 글이면 지운다.
pub fn set(values: &mut Values, key: &str, value: &str) {
    if value.is_empty() {
        values.remove(key);
    } else {
        values.insert(key.to_string(), value.to_string());
    }
}

impl Kind {
    /// 이 칸에 둘 수 있는 값인지 (빈 글은 두지 않는다)
    pub fn accepts(self, value: &str) -> bool {
        match self {
            Kind::Toggle => value == "1",
            Kind::Number => !value.is_empty() && value.parse::<f64>().is_ok_and(f64::is_finite),
            Kind::Choice(list) => !value.is_empty() && list.iter().any(|(v, _)| *v == value),
        }
    }
}

/// 연마제·광택제로 오르는 강화 주스탯: 올림(기본 주스탯 × 3%)
pub fn polish_bonus(base_main: f64) -> f64 {
    (base_main * 3.0 / 100.0).ceil()
}

/// 접어 둔 줄에 보일 요약 (`연마 +6 · 시에나 +10`)
pub fn summary(values: &Values, row: &str, base_main: f64) -> String {
    let mut parts = Vec::new();
    if on(values, &format!("off.{row}")) {
        parts.push("계산에서 뺌".to_string());
    }
    // 소울링크 칸은 표에 바로 보이므로 요약하지 않는다
    for f in fields(row).filter(|f| !f.key.starts_with("off.") && f.row != "link") {
        let Some(v) = values.get(f.key) else { continue };
        parts.push(match f.kind {
            _ if f.key.starts_with("polish.") => format!(
                "{} +{}",
                f.label.trim_end_matches('제'),
                super::js_number_string(polish_bonus(base_main))
            ),
            _ if f.key == "title" => v.clone(),
            Kind::Toggle => f.label.to_string(),
            Kind::Number => format!("{} {v}", f.label),
            Kind::Choice(list) => {
                let name = list.iter().find(|(k, _)| k == v).map_or("", |(_, n)| n);
                format!("{} {name}", f.label)
            }
        });
    }
    parts.join(" · ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_unique_and_choices_start_empty() {
        let mut seen = std::collections::HashSet::new();
        for f in FIELDS {
            assert!(seen.insert(f.key), "{} 겹침", f.key);
            if let Kind::Choice(list) = f.kind {
                assert_eq!(list[0].0, "", "{}", f.key);
            }
        }
        assert_eq!(TITLES.len(), 23);
        assert_eq!(TITLE_CHOICES.len(), 24);
    }

    #[test]
    fn accepts_only_known_values() {
        assert!(Kind::Toggle.accepts("1"));
        assert!(!Kind::Toggle.accepts("0"));
        assert!(Kind::Number.accepts("12.5"));
        assert!(!Kind::Number.accepts("abc"));
        assert!(Kind::Choice(CUFF_ABIL).accepts("15"));
        assert!(!Kind::Choice(CUFF_ABIL).accepts("16"));
        assert!(!Kind::Choice(CUFF_ABIL).accepts(""));
    }

    #[test]
    fn summary_shows_what_was_written() {
        let mut v = Values::new();
        assert_eq!(summary(&v, "weapon", 197.0), "");
        set(&mut v, "polish.weapon", "1");
        set(&mut v, "sienaMain.weapon", "10");
        assert_eq!(summary(&v, "weapon", 197.0), "연마 +6 · 시에나 주스탯 10");
        set(&mut v, "off.weapon", "1");
        assert!(summary(&v, "weapon", 197.0).starts_with("계산에서 뺌"));
        assert_eq!(polish_bonus(100.0), 3.0);
        assert_eq!(polish_bonus(0.0), 0.0);
    }
}
