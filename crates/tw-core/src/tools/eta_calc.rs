//! 에타 계산기: 목표 레벨까지 드는 재료와 날 (설계 `docs/talesdb-features.md` 3-5).
//!
//! 기능 계약
//! - 필요한 양은 레벨표에서 현재 레벨 이상, 목표 레벨 미만인 줄의 합이다. 가진 재료는 낮은 레벨부터 쓴 것으로 보고 뺀다.
//! - 걸리는 날은 재료마다 올림(남은 양 ÷ 고른 곳에서 하루에 얻는 양)이다. 쓰는 레벨 구간이 겹치는 재료끼리는
//!   가장 오래 걸리는 것만, 겹치지 않는 구간끼리는 더한다.
//! - 하루에 얻는 양을 모르는 재료(경험의 정수, 에오니스 라피스, 시든 꽃, 설계자의 반지)는 날에서 뺀다.
//! - TP는 고른 곳의 하루 TP × 걸리는 날이다.
//! - 저장 값은 JSON 하나다. 읽지 못한 칸은 처음 값(현재 1, 목표 100, 에타의 의지와 레벨업 상자)으로 둔다.

use std::sync::OnceLock;

use serde_json::{Map, Value, json};

const JSON: &str = include_str!("../../../../assets/data/eta_levels.json");

pub const MAX_LEVEL: u64 = 100;
pub const MAX_OWNED: u64 = 999_999;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Material {
    /// 레벨표의 칸 이름이자 그림 이름
    pub key: &'static str,
    pub name: &'static str,
}

const fn material(key: &'static str, name: &'static str) -> Material {
    Material { key, name }
}

pub const MATERIALS: [Material; 7] = [
    material("essence", "경험의 정수"),
    material("lapis", "루이나 라피스"),
    material("gemma", "루이나 젬마"),
    material("genero", "제네로 젬마"),
    material("eonis", "에오니스 라피스"),
    material("flower", "시든 꽃"),
    material("ring", "설계자의 반지"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Source {
    pub key: &'static str,
    pub name: &'static str,
    /// 하루에 얻는 양: 루이나 라피스, 루이나 젬마, 제네로 젬마
    daily: [u64; 3],
    /// 하루에 드는 TP
    pub tp: u64,
}

pub const SOURCES: [Source; 5] = [
    Source {
        key: "will",
        name: "에타의 의지",
        daily: [10, 2, 2],
        tp: 0,
    },
    Source {
        key: "box",
        name: "에타의 의지 레벨업 상자",
        daily: [10, 2, 2],
        tp: 0,
    },
    Source {
        key: "golgotha",
        name: "골고다의 협곡",
        daily: [0, 2, 2],
        tp: 0,
    },
    Source {
        key: "quest",
        name: "의뢰서",
        daily: [10, 2, 2],
        tp: 1000,
    },
    Source {
        key: "questTp",
        name: "의뢰서 TP 교환",
        daily: [10, 2, 2],
        tp: 1000,
    },
];

impl Source {
    /// 하루에 얻는 양 (모르는 재료는 `None`)
    pub fn daily(&self, material: &str) -> Option<u64> {
        let at = ["lapis", "gemma", "genero"]
            .iter()
            .position(|k| *k == material)?;
        Some(self.daily[at])
    }
}

struct Row {
    level: u64,
    /// 억
    exp: u64,
    /// 억
    seed: u64,
    materials: [u64; MATERIALS.len()],
    max_damage: u64,
}

fn rows() -> &'static [Row] {
    static DATA: OnceLock<Vec<Row>> = OnceLock::new();
    DATA.get_or_init(|| {
        let all: Vec<Value> = serde_json::from_str(JSON).expect("eta_levels.json");
        all.iter()
            .map(|r| {
                let num = |k: &str| r[k].as_u64().unwrap_or(0);
                Row {
                    level: num("level"),
                    exp: num("exp"),
                    seed: num("seed"),
                    materials: MATERIALS.map(|m| num(m.key)),
                    max_damage: num("maxDamage"),
                }
            })
            .collect()
    })
}

/// 그 레벨의 최대 대미지
pub fn max_damage(level: u64) -> Option<u64> {
    rows()
        .iter()
        .find(|r| r.level == level)
        .map(|r| r.max_damage)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Form {
    pub from: u64,
    pub to: u64,
    /// [`SOURCES`] 차례
    pub sources: [bool; SOURCES.len()],
    /// 가진 재료 ([`MATERIALS`] 차례)
    pub owned: [u64; MATERIALS.len()],
}

impl Default for Form {
    fn default() -> Self {
        Self {
            from: 1,
            to: MAX_LEVEL,
            sources: [true, true, false, false, false],
            owned: [0; MATERIALS.len()],
        }
    }
}

impl Form {
    pub fn parse(raw: &str) -> Self {
        let mut form = Self::default();
        let Ok(v) = serde_json::from_str::<Value>(raw) else {
            return form;
        };
        let level = |k: &str| v[k].as_u64().filter(|n| (1..=MAX_LEVEL).contains(n));
        form.from = level("from").unwrap_or(form.from);
        form.to = level("to").unwrap_or(form.to);
        if let Some(picked) = v["sources"].as_array() {
            form.sources = SOURCES.map(|s| picked.iter().any(|p| p == s.key));
        }
        form.owned = MATERIALS.map(|m| v["owned"][m.key].as_u64().unwrap_or(0).min(MAX_OWNED));
        form
    }

    /// 저장할 글 (처음 값 그대로면 `None`)
    pub fn text(&self) -> Option<String> {
        if *self == Self::default() {
            return None;
        }
        let sources: Vec<&str> = SOURCES
            .iter()
            .zip(self.sources)
            .filter(|(_, on)| *on)
            .map(|(s, _)| s.key)
            .collect();
        let owned: Map<String, Value> = MATERIALS
            .iter()
            .zip(self.owned)
            .filter(|(_, n)| *n > 0)
            .map(|(m, n)| (m.key.to_string(), n.into()))
            .collect();
        Some(
            json!({"from": self.from, "to": self.to, "sources": sources, "owned": owned})
                .to_string(),
        )
    }

    fn daily(&self, material: &str) -> Option<u64> {
        SOURCES
            .iter()
            .zip(self.sources)
            .map(|(s, on)| s.daily(material).map(|n| if on { n } else { 0 }))
            .sum()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Days {
    /// 더 모을 것이 없다
    Done,
    Take(u64),
    /// 얻는 곳을 고르지 않았다
    NoSource,
    /// 하루에 얻는 양을 모른다
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Need {
    pub material: Material,
    /// 구간에 드는 전체
    pub total: u64,
    /// 가진 것을 뺀 나머지
    pub left: u64,
    /// 모자란 재료를 쓰는 첫 레벨과 마지막 레벨
    pub levels: Option<(u64, u64)>,
    pub days: Days,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Plan {
    /// 억
    pub exp: u64,
    /// 억
    pub seed: u64,
    /// 구간에 드는 재료만
    pub needs: Vec<Need>,
    /// 셀 수 있는 재료를 모두 모으는 날. 얻는 곳을 안 고른 재료가 있으면 `None`
    pub days: Option<u64>,
    /// 걸리는 날 동안 드는 TP
    pub tp: Option<u64>,
}

/// 목표가 현재보다 높지 않으면 `None`
pub fn plan(form: &Form) -> Option<Plan> {
    if form.from >= form.to {
        return None;
    }
    let range: Vec<&Row> = rows()
        .iter()
        .filter(|r| (form.from..form.to).contains(&r.level))
        .collect();
    let needs: Vec<Need> = MATERIALS
        .iter()
        .enumerate()
        .filter_map(|(i, m)| {
            let total: u64 = range.iter().map(|r| r.materials[i]).sum();
            if total == 0 {
                return None;
            }
            let left = total.saturating_sub(form.owned[i]);
            let mut used = 0;
            let short: Vec<u64> = range
                .iter()
                .filter(|r| {
                    used += r.materials[i];
                    r.materials[i] > 0 && used > form.owned[i]
                })
                .map(|r| r.level)
                .collect();
            let days = match (left, form.daily(m.key)) {
                (0, _) => Days::Done,
                (_, None) => Days::Unknown,
                (_, Some(0)) => Days::NoSource,
                (n, Some(daily)) => Days::Take(n.div_ceil(daily)),
            };
            Some(Need {
                material: *m,
                total,
                left,
                levels: short.first().copied().zip(short.last().copied()),
                days,
            })
        })
        .collect();
    let days = (!needs.iter().any(|n| n.days == Days::NoSource)).then(|| total_days(&needs));
    let tp: u64 = SOURCES
        .iter()
        .zip(form.sources)
        .filter(|(_, on)| *on)
        .map(|(s, _)| s.tp)
        .sum();
    Some(Plan {
        exp: range.iter().map(|r| r.exp).sum(),
        seed: range.iter().map(|r| r.seed).sum(),
        needs,
        days,
        tp: days.map(|d| d * tp),
    })
}

/// 겹치는 구간은 가장 긴 날, 겹치지 않는 구간끼리는 합
fn total_days(needs: &[Need]) -> u64 {
    let mut spans: Vec<(u64, u64, u64)> = needs
        .iter()
        .filter_map(|n| match (n.days, n.levels) {
            (Days::Take(d), Some((first, last))) => Some((first, last, d)),
            _ => None,
        })
        .collect();
    spans.sort();
    let mut groups: Vec<(u64, u64)> = Vec::new();
    for (first, last, days) in spans {
        match groups.last_mut() {
            Some((end, longest)) if first <= *end => {
                *end = last.max(*end);
                *longest = days.max(*longest);
            }
            _ => groups.push((last, days)),
        }
    }
    groups.iter().map(|(_, d)| d).sum()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form(from: u64, to: u64) -> Form {
        Form {
            from,
            to,
            ..Form::default()
        }
    }

    fn need(p: &Plan, key: &str) -> Need {
        p.needs
            .iter()
            .find(|n| n.material.key == key)
            .unwrap()
            .clone()
    }

    #[test]
    fn whole_range_matches_the_table() {
        let p = plan(&form(1, 100)).unwrap();
        assert_eq!((p.exp, p.seed), (6900, 490));
        let totals: Vec<u64> = p.needs.iter().map(|n| n.total).collect();
        assert_eq!(totals, [23_000, 960, 500, 1_960, 15, 760, 1]);
        // 라피스 960÷20, 젬마 500÷4, 제네로 1,960÷4. 쓰는 레벨이 겹치지 않아 더한다
        assert_eq!(need(&p, "lapis").days, Days::Take(48));
        assert_eq!(need(&p, "gemma").levels, Some((21, 40)));
        assert_eq!(p.days, Some(48 + 125 + 490));
        assert_eq!(p.tp, Some(0));
        for key in ["essence", "eonis", "flower", "ring"] {
            assert_eq!(need(&p, key).days, Days::Unknown, "{key}");
        }
    }

    #[test]
    fn target_level_itself_is_not_paid() {
        let p = plan(&form(99, 100)).unwrap();
        assert_eq!((p.exp, p.seed), (100, 10));
        assert_eq!(need(&p, "genero").total, 40);
        // 에오니스 라피스는 90레벨에서 쓴다
        assert!(
            plan(&form(80, 90))
                .unwrap()
                .needs
                .iter()
                .all(|n| n.material.key != "ring")
        );
        assert_eq!(need(&plan(&form(90, 91)).unwrap(), "ring").total, 1);
        assert_eq!(plan(&form(50, 50)), None);
        assert_eq!(plan(&form(51, 50)), None);
    }

    #[test]
    fn owned_materials_cover_the_lowest_levels_first() {
        let mut f = form(21, 41);
        f.owned[2] = 26;
        let gemma = need(&plan(&f).unwrap(), "gemma");
        assert_eq!((gemma.total, gemma.left), (500, 474));
        assert_eq!(gemma.levels, Some((22, 40)));
        assert_eq!(gemma.days, Days::Take(119));
        f.owned[2] = 500;
        let p = plan(&f).unwrap();
        assert_eq!(need(&p, "gemma").days, Days::Done);
        assert_eq!(p.days, Some(0));
        f.owned[2] = 9_999;
        assert_eq!(need(&plan(&f).unwrap(), "gemma").left, 0);
    }

    #[test]
    fn overlapping_levels_take_the_longest() {
        let n = |first, last, days| Need {
            material: MATERIALS[1],
            total: 1,
            left: 1,
            levels: Some((first, last)),
            days: Days::Take(days),
        };
        assert_eq!(total_days(&[n(1, 20, 5), n(20, 30, 9), n(31, 40, 2)]), 11);
        assert_eq!(total_days(&[n(1, 50, 5), n(10, 20, 3), n(40, 60, 4)]), 5);
    }

    #[test]
    fn sources_change_days_and_tp() {
        let mut f = form(1, 100);
        f.sources = [true, true, true, true, true];
        let p = plan(&f).unwrap();
        // 라피스 40, 젬마 10, 제네로 10
        assert_eq!(p.days, Some(24 + 50 + 196));
        assert_eq!(p.tp, Some(270 * 2000));
        // 골고다의 협곡에서는 라피스가 나오지 않는다
        f.sources = [false, false, true, false, false];
        let p = plan(&f).unwrap();
        assert_eq!(need(&p, "lapis").days, Days::NoSource);
        assert_eq!((p.days, p.tp), (None, None));
    }

    #[test]
    fn saves_and_restores() {
        assert_eq!(Form::default().text(), None);
        let mut f = form(41, 61);
        f.sources = [false, true, true, false, false];
        f.owned[3] = 12;
        assert_eq!(Form::parse(&f.text().unwrap()), f);
        assert_eq!(Form::parse("깨진 값"), Form::default());
        let bad = Form::parse(r#"{"from":0,"to":101,"owned":{"lapis":-3,"gemma":1e9}}"#);
        assert_eq!(bad.from..bad.to, 1..100);
        assert_eq!((bad.owned[1], bad.owned[2]), (0, 0));
        // 모두 끈 것도 그대로 되살린다
        f.sources = [false; 5];
        assert_eq!(Form::parse(&f.text().unwrap()).sources, [false; 5]);
    }

    #[test]
    fn max_damage_of_a_level() {
        assert_eq!(max_damage(1), Some(3_160_000));
        assert_eq!(max_damage(100), Some(29_500_000));
        assert_eq!(max_damage(101), None);
    }
}
