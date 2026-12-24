//! 이번 주에 숙제로 얻은 시드와 한도 (설계 `docs/talesdb-features.md` 3-4).
//!
//! 기능 계약
//! - 항목 = 한 번 값 × 이번 주 횟수(주간 횟수까지) → 묶음 한도에서 자름 → 지역 한도에서 자름.
//! - 한 번 값은 주간 값을 주간 횟수로 나눈 추정이다.
//! - 난이도가 있는 항목은 고른 난이도의 값을 쓴다. 고르지 않았으면 첫 번째다. 저장 값은 `{"<숙제 ID>": "<난이도>"}`이고
//!   첫 번째 난이도, 모르는 숙제와 난이도는 적지 않는다.
//! - 일반 지역 한도는 60억이고, 루미나의 회랑 효과 "주간 SEED 상한 증가" 1레벨마다 1%씩 10레벨에 66억까지 는다
//!   (넥슨 고객센터 "루미나의 회랑 보상 안내"). 레벨은 같은 저장 값에 `"corridor": "<레벨>"`로 두고 0이면 적지 않는다.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use serde_json::Value;

const JSON: &str = include_str!("../../../../assets/data/weekly_seed.json");

#[derive(Clone, Debug, PartialEq)]
pub struct Choice {
    pub id: String,
    pub name: String,
    pub each: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    /// 숙제 ID
    pub id: String,
    pub name: String,
    pub each: u64,
    /// 시드를 받는 주간 횟수
    pub times: u64,
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Group {
    pub name: String,
    pub cap: Option<u64>,
    pub items: Vec<Item>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Zone {
    pub name: String,
    /// 회랑 효과가 없을 때의 한도
    pub cap: u64,
    /// 루미나의 회랑 효과로 한도가 느는지
    pub corridor: bool,
    pub groups: Vec<Group>,
}

/// 숙제 ID → 고른 난이도, [`CORRIDOR`] → 회랑 효과 레벨
pub type Choices = BTreeMap<String, String>;

const CORRIDOR: &str = "corridor";
/// 회랑 효과 "주간 SEED 상한 증가"의 최대 레벨 (1레벨마다 1%)
pub const CORRIDOR_MAX: u64 = 10;

pub fn corridor(choices: &Choices) -> u64 {
    choices
        .get(CORRIDOR)
        .and_then(|l| l.parse().ok())
        .filter(|l| *l <= CORRIDOR_MAX)
        .unwrap_or(0)
}

pub fn set_corridor(choices: &mut Choices, level: u64) {
    if (1..=CORRIDOR_MAX).contains(&level) {
        choices.insert(CORRIDOR.into(), level.to_string());
    } else {
        choices.remove(CORRIDOR);
    }
}

impl Zone {
    /// 회랑 효과까지 더한 한도
    pub fn cap_with(&self, choices: &Choices) -> u64 {
        let level = if self.corridor { corridor(choices) } else { 0 };
        self.cap / 100 * (100 + level)
    }
}

impl Item {
    pub fn choice<'a>(&'a self, choices: &Choices) -> Option<&'a Choice> {
        let picked = choices.get(&self.id);
        self.choices
            .iter()
            .find(|c| Some(&c.id) == picked)
            .or(self.choices.first())
    }

    pub fn each(&self, choices: &Choices) -> u64 {
        self.choice(choices).map_or(self.each, |c| c.each)
    }
}

pub fn zones() -> &'static [Zone] {
    static DATA: OnceLock<Vec<Zone>> = OnceLock::new();
    DATA.get_or_init(|| {
        let text = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
        let list = |v: &Value, k: &str| v[k].as_array().cloned().unwrap_or_default();
        let num = |v: &Value, k: &str| v[k].as_u64();
        let all: Vec<Value> = serde_json::from_str(JSON).expect("weekly_seed.json");
        all.iter()
            .map(|z| Zone {
                name: text(z, "name"),
                cap: num(z, "cap").expect("지역 한도"),
                corridor: z["corridor"] == true,
                groups: list(z, "groups")
                    .iter()
                    .map(|g| Group {
                        name: text(g, "name"),
                        cap: num(g, "cap"),
                        items: list(g, "items")
                            .iter()
                            .map(|i| Item {
                                id: text(i, "id"),
                                name: text(i, "name"),
                                each: num(i, "each").unwrap_or(0),
                                times: num(i, "times").expect("주간 횟수"),
                                choices: list(i, "choices")
                                    .iter()
                                    .map(|c| Choice {
                                        id: text(c, "id"),
                                        name: text(c, "name"),
                                        each: num(c, "each").unwrap_or(0),
                                    })
                                    .collect(),
                            })
                            .collect(),
                    })
                    .collect(),
            })
            .collect()
    })
}

fn items() -> impl Iterator<Item = &'static Item> {
    zones()
        .iter()
        .flat_map(|z| &z.groups)
        .flat_map(|g| &g.items)
}

/// 날마다 하는 숙제라 이번 주 횟수를 모험 일지에서 세어야 하는지
pub fn is_daily(id: &str) -> bool {
    id.starts_with("daily-")
}

/// 이 화면이 세는 일일 숙제 ID
pub fn daily_ids() -> Vec<&'static str> {
    items()
        .map(|i| i.id.as_str())
        .filter(|i| is_daily(i))
        .collect()
}

pub fn parse_choices(raw: &str) -> Choices {
    let Ok(Value::Object(map)) = serde_json::from_str(raw) else {
        return Choices::new();
    };
    let mut choices: Choices = items()
        .filter_map(|i| {
            let picked = map.get(&i.id)?.as_str()?;
            i.choices
                .iter()
                .skip(1)
                .any(|c| c.id == picked)
                .then(|| (i.id.clone(), picked.to_string()))
        })
        .collect();
    let level = map.get(CORRIDOR).and_then(Value::as_str);
    set_corridor(
        &mut choices,
        level.and_then(|l| l.parse().ok()).unwrap_or(0),
    );
    choices
}

/// 저장할 글. 모두 처음 값이면 `None`(지운다).
pub fn choices_text(choices: &Choices) -> Option<String> {
    (!choices.is_empty()).then(|| serde_json::to_string(choices).expect("글 짝"))
}

pub fn choose(choices: &mut Choices, item: &Item, choice: &str) {
    if item.choices.iter().skip(1).any(|c| c.id == choice) {
        choices.insert(item.id.clone(), choice.to_string());
    } else {
        choices.remove(&item.id);
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct ItemSum {
    pub item: &'static Item,
    /// 이번 주에 한 횟수 (시드를 받는 횟수까지)
    pub done: u64,
    pub each: u64,
    pub seed: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct GroupSum {
    pub group: &'static Group,
    pub items: Vec<ItemSum>,
    /// 한도로 자르기 전
    pub raw: u64,
    pub seed: u64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ZoneSum {
    pub zone: &'static Zone,
    pub groups: Vec<GroupSum>,
    /// 회랑 효과까지 더한 지역 한도
    pub cap: u64,
    /// 지역 한도로 자르기 전 (묶음 한도는 적용)
    pub raw: u64,
    pub seed: u64,
}

impl GroupSum {
    pub fn is_full(&self) -> bool {
        self.group.cap.is_some_and(|c| self.raw >= c)
    }
}

impl ZoneSum {
    pub fn is_full(&self) -> bool {
        self.raw >= self.cap
    }
}

/// `done`: 숙제 ID → 이번 주 횟수
pub fn calculate(done: impl Fn(&str) -> u64, choices: &Choices) -> Vec<ZoneSum> {
    zones()
        .iter()
        .map(|zone| {
            let groups: Vec<GroupSum> = zone
                .groups
                .iter()
                .map(|group| {
                    let items: Vec<ItemSum> = group
                        .items
                        .iter()
                        .map(|item| {
                            let done = done(&item.id).min(item.times);
                            let each = item.each(choices);
                            ItemSum {
                                item,
                                done,
                                each,
                                seed: each * done,
                            }
                        })
                        .collect();
                    let raw = items.iter().map(|i| i.seed).sum();
                    GroupSum {
                        group,
                        items,
                        raw,
                        seed: group.cap.map_or(raw, |c| raw.min(c)),
                    }
                })
                .collect();
            let raw = groups.iter().map(|g| g.seed).sum();
            let cap = zone.cap_with(choices);
            ZoneSum {
                zone,
                groups,
                cap,
                raw,
                seed: raw.min(cap),
            }
        })
        .collect()
}

/// `31억 1,500만`, `6억`, `3,000만`, `0`
pub fn seed_text(n: u64) -> String {
    let (eok, man) = (n / 100_000_000, n % 100_000_000 / 10_000);
    let comma = |v: u64| super::locale(v as f64);
    match (eok, man) {
        (0, 0) => "0".into(),
        (0, m) => format!("{}만", comma(m)),
        (e, 0) => format!("{}억", comma(e)),
        (e, m) => format!("{}억 {}만", comma(e), comma(m)),
    }
}

/// 좁은 칸에 쓰는 짧은 금액: `62.4억`, `12.34억`(소수 둘째 자리 아래는 버림). 1억보다 적으면 [`seed_text`]와 같다.
pub fn seed_short(n: u64) -> String {
    let (eok, part) = (n / 100_000_000, n % 100_000_000 / 1_000_000);
    match (eok, part) {
        (0, _) => seed_text(n),
        (e, 0) => format!("{e}억"),
        (e, p) if p % 10 == 0 => format!("{e}.{}억", p / 10),
        (e, p) => format!("{e}.{p:02}억"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const EOK: u64 = 100_000_000;
    const MAN: u64 = 10_000;

    fn sum<'a>(all: &'a [ZoneSum], group: &str) -> &'a GroupSum {
        all.iter()
            .flat_map(|z| &z.groups)
            .find(|g| g.group.name == group)
            .unwrap()
    }

    #[test]
    fn caps_groups_then_zones() {
        let all = calculate(|_| 99, &Choices::new());
        // 묶음 한도까지만 적용한 합
        assert_eq!(all[0].raw, 93 * EOK + 1500 * MAN);
        for (name, raw, seed) in [
            ("이클립스", 5325 * 100 * MAN, 5325 * 100 * MAN),
            ("이클립스 코어 마스터", 1680 * 100 * MAN, 8 * EOK),
            ("어비스 주간", 735 * 100 * MAN, 735 * 100 * MAN),
            ("어비스 코어 마스터", 735 * 100 * MAN, 7 * EOK),
            ("머큐리얼 코어 마스터", 1050 * 100 * MAN, 6 * EOK),
        ] {
            assert_eq!(
                (sum(&all, name).raw, sum(&all, name).seed),
                (raw, seed),
                "{name}"
            );
            assert!(sum(&all, name).is_full(), "{name}");
        }
        assert_eq!(all[0].seed, 60 * EOK);
        assert_eq!(all[1].seed, 28 * EOK);
        assert!(all[0].is_full() && all[1].is_full());
    }

    #[test]
    fn counts_runs_and_difficulty() {
        let done = |id: &str| match id {
            "weekly-apethiria-raid" => 3,
            "weekly-eclipse-boss" => 15,
            "daily-joy" => 2,
            _ => 0,
        };
        let mut choices = Choices::new();
        let all = calculate(done, &choices);
        // 토벌전은 14번에서 멈춘다
        assert_eq!(sum(&all, "이클립스").seed, 36_000 * MAN + 56_000 * MAN);
        assert!(!sum(&all, "이클립스").is_full());
        assert_eq!(all[1].seed, 4 * EOK);
        let raid = items().find(|i| i.id == "weekly-apethiria-raid").unwrap();
        choose(&mut choices, raid, "normal");
        let all = calculate(done, &choices);
        assert_eq!(sum(&all, "이클립스").seed, 31_500 * MAN + 56_000 * MAN);
    }

    #[test]
    fn choices_keep_only_known_changes() {
        let raw = r#"{"weekly-apethiria-raid":"normal","weekly-shinjo-nest":"hard","weekly-orly-defense":"x","y":"z"}"#;
        let mut c = parse_choices(raw);
        assert_eq!(
            choices_text(&c).as_deref(),
            Some(r#"{"weekly-apethiria-raid":"normal"}"#)
        );
        let raid = items().find(|i| i.id == "weekly-apethiria-raid").unwrap();
        choose(&mut c, raid, "hard");
        assert_eq!(choices_text(&c), None);
        assert!(parse_choices("x").is_empty());
    }

    #[test]
    fn corridor_level_raises_only_the_general_cap() {
        let mut c = Choices::new();
        for (level, cap) in [(0, 6000), (1, 6060), (5, 6300), (10, 6600), (11, 6000)] {
            set_corridor(&mut c, level);
            let all = calculate(|_| 99, &c);
            assert_eq!(all[0].seed, cap * 100 * MAN, "{level}");
            assert_eq!((all[0].cap, all[1].cap), (cap * 100 * MAN, 28 * EOK));
        }
        assert_eq!(choices_text(&c), None);
        set_corridor(&mut c, 3);
        let text = choices_text(&c).unwrap();
        assert_eq!(text, r#"{"corridor":"3"}"#);
        assert_eq!(parse_choices(&text), c);
        for bad in [
            r#"{"corridor":"11"}"#,
            r#"{"corridor":"x"}"#,
            r#"{"corridor":3}"#,
        ] {
            assert!(parse_choices(bad).is_empty(), "{bad}");
        }
    }

    #[test]
    fn every_item_is_a_known_homework() {
        let contents = include_str!("../../../../assets/data/contents.json");
        for i in items() {
            assert!(contents.contains(&format!("\"{}\"", i.id)), "{}", i.id);
            assert!(i.choices.is_empty() == (i.each > 0), "{}", i.id);
        }
        assert_eq!(daily_ids(), ["daily-joy", "daily-sorrow"]);
    }

    #[test]
    fn writes_korean_amounts() {
        assert_eq!(seed_text(31 * EOK + 1500 * MAN), "31억 1,500만");
        assert_eq!(seed_text(6 * EOK), "6억");
        assert_eq!(seed_text(3000 * MAN), "3,000만");
        assert_eq!(seed_text(0), "0");
        assert_eq!(seed_short(62 * EOK + 4000 * MAN), "62.4억");
        assert_eq!(seed_short(12 * EOK + 3450 * MAN), "12.34억");
        assert_eq!(seed_short(EOK + 500 * MAN), "1.05억");
        assert_eq!(seed_short(66 * EOK), "66억");
        assert_eq!(seed_short(3000 * MAN), "3,000만");
    }
}
