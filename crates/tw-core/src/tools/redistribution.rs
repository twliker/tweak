//! 재분배 시뮬레이터: 레벨업과 스탯 포인트 (설계 `docs/talesdb-features.md` 3-7).
//!
//! 기능 계약
//! - 레벨이 오르면 고른 계열의 주 스탯이 1 오르고, 보조 스탯은 확률(50·55·60%)로 1 오르고, 레벨 구간표만큼 포인트를 받는다.
//!   HP·MP·SP는 계열의 최소~최대만큼 오른다.
//! - 포인트로 스탯을 1 올리는 값은 시작 비용 + ⌊(스탯 × 5 + 레벨) ÷ 125⌋이고, 스탯마다 HP·MP·SP가 정해진 만큼 오른다.
//! - 고정 확률은 그 계열로 올린 n번째 레벨에서 ⌊(p × n + 10) ÷ 100⌋이 하나 늘 때 보조 스탯이 오른다.
//!   변동 확률은 레벨마다 굴린 결과를 받아 쓴다.
//! - 레벨과 스탯은 310까지다. 상태는 처음부터 한 일([`Step`])의 목록이고, 다시 돌려 지금 값을 낸다.

use std::sync::OnceLock;

use serde_json::{Value, json};

const JSON: &str = include_str!("../../../../assets/data/redistribution.json");

pub const MAX_LEVEL: u32 = 310;
pub const MAX_STAT: u32 = 310;
pub const STATS: [&str; 7] = ["STAB", "HACK", "INT", "DEF", "MR", "DEX", "AGI"];
const STAT_KEYS: [&str; 7] = ["stab", "hack", "int", "def", "mr", "dex", "agi"];
/// 포인트로 스탯을 1 올릴 때 늘어나는 HP·MP·SP
const STAT_GAIN: [[u32; 3]; 7] = [
    [7, 1, 8],
    [15, 2, 4],
    [1, 20, 2],
    [135, 0, 3],
    [2, 20, 6],
    [5, 3, 30],
    [8, 2, 10],
];
/// 보조 스탯이 오를 확률(%)과 필요한 아이템
pub const PERCENTS: [(u32, &str); 3] = [
    (50, "기본"),
    (55, "시엔 크리스탈"),
    (60, "해방된 시엔 크리스탈"),
];

/// 스킬 계열
#[derive(Clone, Debug, PartialEq)]
pub struct Series {
    pub name: String,
    pub main: usize,
    pub sub: usize,
    /// 레벨마다 오르는 HP·MP·SP (최소, 최대)
    pub grow: [[u32; 2]; 3],
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Type {
    pub name: String,
    /// 1레벨의 HP·MP·SP
    pub vital: [u32; 3],
    pub base: [u32; 7],
    pub cost: [u32; 7],
    pub icon: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Character {
    pub name: String,
    pub types: Vec<Type>,
    pub series: Vec<&'static Series>,
}

fn num(v: &Value) -> u32 {
    v.as_u64().and_then(|n| n.try_into().ok()).unwrap_or(0)
}

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_string()
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn data() -> &'static Value {
    static DATA: OnceLock<Value> = OnceLock::new();
    DATA.get_or_init(|| serde_json::from_str(JSON).expect("redistribution.json"))
}

fn all_series() -> &'static [Series] {
    static DATA: OnceLock<Vec<Series>> = OnceLock::new();
    DATA.get_or_init(|| {
        let stat = |v: &Value| {
            STAT_KEYS
                .iter()
                .position(|k| v == k)
                .expect("계열의 스탯 이름")
        };
        list(&data()["series"])
            .iter()
            .map(|s| Series {
                name: text(&s["name"]),
                main: stat(&s["main"]),
                sub: stat(&s["sub"]),
                grow: ["hp", "mp", "sp"].map(|k| [num(&s[k][0]), num(&s[k][1])]),
                icon: text(&s["icon"]),
            })
            .collect()
    })
}

pub fn characters() -> &'static [Character] {
    static DATA: OnceLock<Vec<Character>> = OnceLock::new();
    DATA.get_or_init(|| {
        list(&data()["characters"])
            .iter()
            .map(|c| Character {
                name: text(&c["name"]),
                types: list(&c["types"])
                    .iter()
                    .map(|t| Type {
                        name: text(&t["name"]),
                        vital: ["hp", "mp", "sp"].map(|k| num(&t[k])),
                        base: std::array::from_fn(|i| num(&t["base"][i])),
                        cost: std::array::from_fn(|i| num(&t["cost"][i])),
                        icon: text(&t["icon"]),
                    })
                    .collect(),
                series: list(&c["series"])
                    .iter()
                    .map(|name| {
                        all_series()
                            .iter()
                            .find(|s| *name == s.name)
                            .expect("계열 이름")
                    })
                    .collect(),
            })
            .collect()
    })
}

/// 그 레벨이 될 때 받는 포인트
pub fn points_at(level: u32) -> u32 {
    static DATA: OnceLock<Vec<u32>> = OnceLock::new();
    let table = DATA.get_or_init(|| {
        (0..=MAX_LEVEL)
            .map(|l| {
                list(&data()["ladder"])
                    .iter()
                    .find(|r| l > 1 && (num(&r[0])..=num(&r[1])).contains(&l))
                    .map_or(0, |r| num(&r[2]))
            })
            .collect()
    });
    table.get(level as usize).copied().unwrap_or(0)
}

/// 스탯을 1 올리는 포인트
pub fn cost(start: u32, stat: u32, level: u32) -> u32 {
    start + (stat * 5 + level) / 125
}

/// 이 레벨에서 비용이 다음으로 오르는 스탯 값 (310까지 그대로면 `None`)
pub fn next_rise(stat: u32, level: u32) -> Option<u32> {
    let step = (stat * 5 + level) / 125 + 1;
    let at = (125 * step - level).div_ceil(5);
    (at < MAX_STAT).then_some(at)
}

/// 고정 확률에서 그 계열의 `n`번째 레벨업에 보조 스탯이 오르는지
pub fn fixed_sub(percent: u32, n: u32) -> bool {
    let sum = |n: u32| (percent * n + 10) / 100;
    n > 0 && sum(n) > sum(n - 1)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    /// 계열로 여러 레벨을 올린다. `rolls`가 있으면 변동 확률의 결과(레벨마다 하나)다.
    Level {
        series: usize,
        percent: u32,
        count: u32,
        rolls: Option<Vec<bool>>,
    },
    Buy {
        stat: usize,
        count: u32,
    },
}

/// 처음부터 지금까지 한 일
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct Run {
    pub character: usize,
    pub kind: usize,
    pub steps: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct State {
    pub level: u32,
    pub points: u32,
    pub stats: [u32; 7],
    /// 레벨업으로 오른 몫
    pub free: [u32; 7],
    /// 포인트로 올린 몫
    pub bought: [u32; 7],
    /// HP·MP·SP (최소, 최대)
    pub vital: [[u32; 2]; 3],
    /// 계열마다 올린 레벨 수
    levels: Vec<u32>,
}

impl State {
    pub fn new(character: &Character, kind: &Type) -> Self {
        Self {
            level: 1,
            points: 0,
            stats: kind.base,
            free: [0; 7],
            bought: [0; 7],
            vital: kind.vital.map(|v| [v, v]),
            levels: vec![0; character.series.len()],
        }
    }

    /// 한 레벨 올린다. `roll`이 없으면 고정 확률이다.
    pub fn level_up(
        &mut self,
        character: &Character,
        series: usize,
        percent: u32,
        roll: Option<bool>,
    ) -> bool {
        let Some(s) = character.series.get(series) else {
            return false;
        };
        if self.level >= MAX_LEVEL {
            return false;
        }
        self.level += 1;
        self.levels[series] += 1;
        let sub = roll.unwrap_or_else(|| fixed_sub(percent, self.levels[series]));
        for (at, up) in [(s.main, true), (s.sub, sub)] {
            if up && self.stats[at] < MAX_STAT {
                self.stats[at] += 1;
                self.free[at] += 1;
            }
        }
        for (vital, grow) in self.vital.iter_mut().zip(s.grow) {
            vital[0] += grow[0];
            vital[1] += grow[1];
        }
        self.points += points_at(self.level);
        true
    }

    pub fn cost(&self, kind: &Type, stat: usize) -> u32 {
        cost(kind.cost[stat], self.stats[stat], self.level)
    }

    /// 포인트로 스탯을 1 올린다.
    pub fn buy(&mut self, kind: &Type, stat: usize) -> bool {
        let price = self.cost(kind, stat);
        if self.stats[stat] >= MAX_STAT || self.points < price {
            return false;
        }
        self.points -= price;
        self.stats[stat] += 1;
        self.bought[stat] += 1;
        for (vital, gain) in self.vital.iter_mut().zip(STAT_GAIN[stat]) {
            vital[0] += gain;
            vital[1] += gain;
        }
        true
    }
}

impl Run {
    pub fn character(&self) -> &'static Character {
        &characters()[self.character]
    }

    pub fn kind(&self) -> &'static Type {
        &self.character().types[self.kind]
    }

    /// 처음부터 다시 돌린 지금 상태. 규칙에 어긋나는 일은 건너뛴다.
    pub fn state(&self) -> State {
        let mut state = State::new(self.character(), self.kind());
        for step in &self.steps {
            self.apply(&mut state, step);
        }
        state
    }

    fn apply(&self, state: &mut State, step: &Step) {
        match step {
            Step::Level {
                series,
                percent,
                count,
                rolls,
            } => {
                for i in 0..*count {
                    let roll = rolls
                        .as_ref()
                        .map(|r| r.get(i as usize).copied().unwrap_or(false));
                    state.level_up(self.character(), *series, *percent, roll);
                }
            }
            Step::Buy { stat, count } => {
                for _ in 0..*count {
                    state.buy(self.kind(), *stat);
                }
            }
        }
    }

    /// 한 번에 살 수 있는 만큼(많아야 `count`) 산다. 산 개수를 돌려준다.
    pub fn buy(&mut self, stat: usize, count: u32) -> u32 {
        let mut state = self.state();
        let bought = (0..count)
            .take_while(|_| state.buy(self.kind(), stat))
            .count() as u32;
        if bought > 0 {
            self.steps.push(Step::Buy {
                stat,
                count: bought,
            });
        }
        bought
    }

    /// 최대 레벨 안에서 `count` 레벨 올린다. `roll`이 있으면 변동 확률이다. 올린 레벨 수를 돌려준다.
    pub fn level_up(
        &mut self,
        series: usize,
        percent: u32,
        count: u32,
        roll: Option<&mut dyn FnMut() -> bool>,
    ) -> u32 {
        let count = count.min(MAX_LEVEL - self.state().level);
        if count > 0 && series < self.character().series.len() {
            let rolls = roll.map(|f| (0..count).map(|_| f()).collect());
            self.steps.push(Step::Level {
                series,
                percent,
                count,
                rolls,
            });
            return count;
        }
        0
    }

    /// 한 일을 한 줄씩 적은 글
    pub fn lines(&self) -> Vec<String> {
        let mut state = State::new(self.character(), self.kind());
        self.steps
            .iter()
            .map(|step| {
                let before = state.clone();
                self.apply(&mut state, step);
                match step {
                    Step::Level {
                        series,
                        percent,
                        rolls,
                        ..
                    } => {
                        let s = self.character().series[*series];
                        let up = |i: usize| state.stats[i] - before.stats[i];
                        let how = if rolls.is_some() { "변동" } else { "고정" };
                        format!(
                            "{}→{}레벨 {} ({} {percent}%): {} +{}, {} +{}, 포인트 +{}",
                            before.level,
                            state.level,
                            s.name,
                            how,
                            STATS[s.main],
                            up(s.main),
                            STATS[s.sub],
                            up(s.sub),
                            state.points - before.points
                        )
                    }
                    Step::Buy { stat, .. } => format!(
                        "{}레벨 {} {}→{}, 포인트 -{}",
                        state.level,
                        STATS[*stat],
                        before.stats[*stat],
                        state.stats[*stat],
                        before.points - state.points
                    ),
                }
            })
            .collect()
    }

    pub fn value(&self) -> Value {
        let character = self.character();
        let steps: Vec<Value> = self
            .steps
            .iter()
            .map(|s| match s {
                Step::Level {
                    series,
                    percent,
                    count,
                    rolls,
                } => {
                    let mut v =
                        json!({"x": character.series[*series].name, "p": percent, "n": count});
                    if let Some(rolls) = rolls {
                        let text: String =
                            rolls.iter().map(|r| if *r { '1' } else { '0' }).collect();
                        v["r"] = text.into();
                    }
                    v
                }
                Step::Buy { stat, count } => json!({"s": STAT_KEYS[*stat], "n": count}),
            })
            .collect();
        json!({"character": character.name, "type": self.kind().name, "steps": steps})
    }

    /// 저장한 값. 모르는 캐릭터·타입이면 `None`, 읽지 못한 일부터는 버린다.
    pub fn parse(v: &Value) -> Option<Self> {
        let character = characters().iter().position(|c| v["character"] == c.name)?;
        let who = &characters()[character];
        let kind = who.types.iter().position(|t| v["type"] == t.name)?;
        let steps = list(&v["steps"])
            .iter()
            .map_while(|s| {
                let count = Some(num(&s["n"])).filter(|n| (1..=MAX_LEVEL).contains(n))?;
                if let Some(key) = s["s"].as_str() {
                    let stat = STAT_KEYS.iter().position(|k| *k == key)?;
                    return Some(Step::Buy { stat, count });
                }
                Some(Step::Level {
                    series: who.series.iter().position(|x| s["x"] == x.name)?,
                    percent: Some(num(&s["p"]))
                        .filter(|p| PERCENTS.iter().any(|(known, _)| known == p))?,
                    count,
                    rolls: s["r"]
                        .as_str()
                        .map(|r| r.chars().map(|c| c == '1').collect()),
                })
            })
            .collect();
        Some(Self {
            character,
            kind,
            steps,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(character: &str, kind: &str) -> Run {
        let c = characters()
            .iter()
            .position(|c| c.name == character)
            .unwrap();
        Run {
            character: c,
            kind: characters()[c]
                .types
                .iter()
                .position(|t| t.name == kind)
                .unwrap(),
            steps: Vec::new(),
        }
    }

    #[test]
    fn data_is_complete() {
        assert_eq!(characters().len(), 19);
        assert_eq!(
            characters().iter().map(|c| c.types.len()).sum::<usize>(),
            46
        );
        assert_eq!((1..=MAX_LEVEL).map(points_at).sum::<u32>(), 2288);
        assert_eq!((points_at(1), points_at(2), points_at(310)), (0, 2, 15));
        for c in characters() {
            assert!(c.series.iter().any(|s| s.name == "공통계열"), "{}", c.name);
            for s in &c.series {
                assert_ne!(s.main, s.sub, "{}", s.name);
                assert!(s.grow.iter().all(|g| g[0] <= g[1]), "{}", s.name);
            }
        }
    }

    #[test]
    fn cost_rises_every_125() {
        assert_eq!(cost(1, 4, 1), 1);
        assert_eq!(cost(1, 24, 4), 1);
        assert_eq!(cost(1, 24, 5), 2);
        assert_eq!(cost(3, 309, 310), 3 + 14);
        assert_eq!(next_rise(4, 1), Some(25));
        assert_eq!(next_rise(24, 5), Some(49));
        assert_eq!(next_rise(309, 310), None);
        for level in [1, 77, 310] {
            for stat in 1..MAX_STAT {
                if let Some(at) = next_rise(stat, level) {
                    assert!(at > stat);
                    assert_eq!(cost(0, at - 1, level), cost(0, stat, level));
                    assert_eq!(cost(0, at, level), cost(0, stat, level) + 1);
                }
            }
        }
    }

    #[test]
    fn fixed_probability_counts() {
        let count = |p| (1..=309).filter(|n| fixed_sub(p, *n)).count();
        // 309레벨업 × 55% = 169.95는 170으로 센다
        assert_eq!((count(50), count(55), count(60)), (154, 170, 185));
        assert!(!fixed_sub(60, 1));
        assert!(fixed_sub(50, 2));
    }

    #[test]
    fn levels_and_points() {
        let mut r = run("루시안", "물리복합");
        let sword = r
            .character()
            .series
            .iter()
            .position(|s| s.name == "검계열")
            .unwrap();
        assert_eq!(r.buy(0, 1), 0, "1레벨에는 포인트가 없다");
        assert_eq!(r.level_up(sword, 50, 10, None), 10);
        let s = r.state();
        assert_eq!((s.level, s.points), (11, 5 * 2 + 5 * 3));
        assert_eq!((s.stats[0], s.stats[5]), (14, 2 + 5));
        assert_eq!(s.vital, [[340, 440], [50, 70], [1240, 1280]]);
        // HACK은 1포인트씩: 3 → 13
        assert_eq!(r.buy(1, 10), 10);
        let s = r.state();
        assert_eq!((s.stats[1], s.points, s.bought[1]), (13, 15, 10));
        assert_eq!(s.vital[0], [490, 590]);
        assert_eq!(r.buy(1, 300), 12, "1포인트 열 번, 23부터는 2포인트 두 번");
        assert_eq!(r.level_up(sword, 50, 999, None), 299);
        assert_eq!(r.state().level, MAX_LEVEL);
        assert_eq!(r.level_up(sword, 50, 1, None), 0);
        assert_eq!(r.state().stats[0], MAX_STAT, "스탯은 310까지");
    }

    #[test]
    fn random_rolls_are_kept() {
        let mut r = run("티치엘", "공격형");
        let mut rolls = [true, false, true].into_iter();
        r.level_up(2, 60, 3, Some(&mut || rolls.next().unwrap()));
        let sub = r.character().series[2].sub;
        assert_eq!(r.state().free[sub], 2);
        r.buy(2, 2);
        assert_eq!(Run::parse(&r.value()), Some(r.clone()));
        assert_eq!(r.lines().len(), 2);
        assert!(
            r.lines()[0].starts_with("1→4레벨 백마법 (변동 60%)"),
            "{:?}",
            r.lines()
        );
    }

    #[test]
    fn bad_saves() {
        assert_eq!(
            Run::parse(&json!({"character": "없음", "type": "베기형"})),
            None
        );
        assert_eq!(
            Run::parse(&json!({"character": "보리스", "type": "없음"})),
            None
        );
        let r = Run::parse(&json!({"character": "보리스", "type": "베기형", "steps": [
            {"x": "검계열", "p": 50, "n": 5}, {"x": "없는 계열", "p": 50, "n": 5}, {"s": "hack", "n": 1}
        ]}))
        .unwrap();
        assert_eq!(r.steps.len(), 1);
    }
}
