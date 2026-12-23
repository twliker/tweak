//! 재분배 목표 맞추기: 310레벨에서 원하는 스탯이 되는 과정을 찾는다 (설계 `docs/talesdb-features.md` 3-7).
//!
//! 기능 계약
//! - 계열 하나로 끝까지 가는 일정과, 도중에 다른 계열로 한 번 바꾸는 일정을 모두 견준다. 보조 스탯은 고정 확률이다.
//! - 일정마다 레벨업으로 오를 몫을 빼고 모자란 만큼만 포인트로 산다. 살 차례는 몇 가지([`Order`])를 다 해 본다.
//! - 목표를 모두 채우는 과정 가운데 포인트가 가장 많이 남는 것을, 못 채우면 가장 덜 모자란 것을 고른다.
//!   같으면 계열을 바꾸지 않는 것이 먼저다. 가장 좋은 답이라는 보장은 없다.
//! - 오래 걸리므로 `stop`이 참이 되면 그만두고 `None`을 돌려준다.

use super::redistribution::{
    Character, MAX_LEVEL, MAX_STAT, Run, State, Step, Type, cost, fixed_sub, points_at,
};

/// 스탯마다 바라는 값 (없으면 상관없음)
pub type Goals = [Option<u32>; 7];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Order {
    /// 지금 가장 싼 것
    Cheapest,
    /// 곧 비싸질 것
    SoonDearer,
    /// 레벨업으로 많이 올라 갈수록 비싸질 것
    GrowsMost,
}

const ORDERS: [Order; 3] = [Order::Cheapest, Order::SoonDearer, Order::GrowsMost];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Schedule {
    first: usize,
    /// 이 레벨부터 `second`로 올린다
    until: u32,
    second: usize,
}

impl Schedule {
    /// `level`에서 다음 레벨로 갈 때의 계열
    fn at(&self, level: u32) -> usize {
        if level < self.until {
            self.first
        } else {
            self.second
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub run: Run,
    /// 목표에 모자란 스탯의 합 (0이면 모두 채웠다)
    pub short: u32,
    /// 남은 포인트
    pub left: u32,
}

/// 레벨마다 그때까지 레벨업으로 오른 몫. 목표를 넘지 않는 한 310에 막히지 않으므로 막힘은 따지지 않는다.
type Free = Vec<[u32; 7]>;

fn free(character: &Character, schedule: &Schedule, percent: u32, out: &mut Free) {
    out.clear();
    let mut now = [0; 7];
    let mut count = [0; 2];
    out.push(now);
    out.push(now);
    for level in 1..MAX_LEVEL {
        let at = usize::from(level >= schedule.until && schedule.first != schedule.second);
        let series = character.series[schedule.at(level)];
        count[at] += 1;
        now[series.main] += 1;
        now[series.sub] += u32::from(fixed_sub(percent, count[at]));
        out.push(now);
    }
}

/// 살 것을 정해 (모자란 합, 남은 포인트)를 낸다. `log`가 있으면 (레벨, 스탯)을 산 차례대로 적는다.
fn play(
    kind: &Type,
    goals: &Goals,
    free: &Free,
    order: Order,
    mut log: Option<&mut Vec<(u32, usize)>>,
) -> (u32, u32) {
    let last = free[MAX_LEVEL as usize];
    let mut need: [u32; 7] = std::array::from_fn(|i| {
        goals[i].map_or(0, |g| {
            g.min(MAX_STAT).saturating_sub(kind.base[i] + last[i])
        })
    });
    let mut bought = [0; 7];
    let mut points = 0;
    for level in 1..=MAX_LEVEL {
        points += points_at(level);
        let now = free[level as usize];
        let stat = |i: usize, bought: &[u32; 7]| (kind.base[i] + now[i] + bought[i]).min(MAX_STAT);
        loop {
            let price = |i: usize| cost(kind.cost[i], stat(i, &bought), level);
            // 앞으로 레벨업으로 비싸질 만큼 (같은 값이면 급한 것)
            let growth = |i: usize| last[i] - now[i];
            let to_rise = |i: usize| 125 - (stat(i, &bought) * 5 + level) % 125;
            let best = (0..7).filter(|i| need[*i] > 0).min_by_key(|i| match order {
                Order::Cheapest => (price(*i), to_rise(*i)),
                Order::SoonDearer => (to_rise(*i), price(*i)),
                Order::GrowsMost => (MAX_STAT - growth(*i).min(MAX_STAT), price(*i)),
            });
            let Some(i) = best else { break };
            // 마지막 레벨에서는 살 수 있는 것부터 산다
            let i = if price(i) <= points {
                i
            } else if level == MAX_LEVEL {
                match (0..7)
                    .filter(|i| need[*i] > 0 && price(*i) <= points)
                    .min_by_key(|i| price(*i))
                {
                    Some(i) => i,
                    None => break,
                }
            } else {
                break;
            };
            points -= price(i);
            need[i] -= 1;
            bought[i] += 1;
            if let Some(log) = log.as_deref_mut() {
                log.push((level, i));
            }
        }
    }
    (need.iter().sum(), points)
}

/// 과정을 [`Run`]으로 적는다. 이어지는 레벨업과 구매는 하나로 묶는다.
fn steps(schedule: &Schedule, percent: u32, buys: &[(u32, usize)]) -> Vec<Step> {
    let mut out: Vec<Step> = Vec::new();
    let mut buys = buys.iter().peekable();
    for level in 1..=MAX_LEVEL {
        while let Some((_, stat)) = buys.next_if(|(l, _)| *l == level) {
            match out.last_mut() {
                Some(Step::Buy { stat: s, count }) if s == stat => *count += 1,
                _ => out.push(Step::Buy {
                    stat: *stat,
                    count: 1,
                }),
            }
        }
        if level == MAX_LEVEL {
            break;
        }
        let next = schedule.at(level);
        match out.last_mut() {
            Some(Step::Level { series, count, .. }) if *series == next => *count += 1,
            _ => out.push(Step::Level {
                series: next,
                percent,
                count: 1,
                rolls: None,
            }),
        }
    }
    out
}

/// 목표에 가장 가까운 과정을 찾는다. 목표가 하나도 없거나 그만두라고 하면 `None`.
pub fn search(
    character: usize,
    kind: usize,
    percent: u32,
    goals: &Goals,
    stop: &dyn Fn() -> bool,
) -> Option<Found> {
    if goals.iter().all(Option::is_none) {
        return None;
    }
    let empty = Run {
        character,
        kind,
        steps: Vec::new(),
    };
    let (who, what) = (empty.character(), empty.kind());
    let count = who.series.len();
    // 한 계열로 끝까지 가는 것이 앞이라, 결과가 같으면 바꾸지 않는 것이 남는다
    let single = (0..count).map(|s| Schedule {
        first: s,
        until: MAX_LEVEL,
        second: s,
    });
    let double = (0..count).flat_map(|first| {
        (0..count)
            .filter(move |second| *second != first)
            .flat_map(move |second| {
                (2..MAX_LEVEL).map(move |until| Schedule {
                    first,
                    until,
                    second,
                })
            })
    });
    let mut table = Free::with_capacity(MAX_LEVEL as usize + 1);
    let mut best: Option<((u32, u32), Schedule, Order)> = None;
    for (i, schedule) in single.chain(double).enumerate() {
        if i % 64 == 0 && stop() {
            return None;
        }
        free(who, &schedule, percent, &mut table);
        for order in ORDERS {
            let (short, left) = play(what, goals, &table, order, None);
            let score = (short, u32::MAX - left);
            if best.is_none_or(|(b, _, _)| score < b) {
                best = Some((score, schedule, order));
            }
        }
    }
    let ((short, _), schedule, order) = best?;
    free(who, &schedule, percent, &mut table);
    let mut buys = Vec::new();
    let (_, left) = play(what, goals, &table, order, Some(&mut buys));
    Some(Found {
        run: Run {
            steps: steps(&schedule, percent, &buys),
            ..empty
        },
        short,
        left,
    })
}

/// 목표에 모자란 스탯 (번호, 모자란 값)
pub fn missing(state: &State, goals: &Goals) -> Vec<(usize, u32)> {
    goals
        .iter()
        .enumerate()
        .filter_map(|(i, g)| {
            let short = g.unwrap_or(0).saturating_sub(state.stats[i]);
            (short > 0).then_some((i, short))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::super::redistribution::characters;
    use super::*;

    fn goals(list: &[(usize, u32)]) -> Goals {
        let mut g = Goals::default();
        for (i, v) in list {
            g[*i] = Some(*v);
        }
        g
    }

    fn only(series: &str, goals: &Goals) -> (u32, u32) {
        let who = &characters()[0];
        let s = who.series.iter().position(|s| s.name == series).unwrap();
        let mut table = Free::new();
        let schedule = Schedule {
            first: s,
            until: MAX_LEVEL,
            second: s,
        };
        free(who, &schedule, 50, &mut table);
        ORDERS
            .iter()
            .map(|o| play(&who.types[0], goals, &table, *o, None))
            .min_by_key(|(short, left)| (*short, u32::MAX - left))
            .unwrap()
    }

    /// 찾은 과정을 직접 하기 규칙으로 다시 돌려도 같은 결과여야 한다
    fn check(found: &Found, goals: &Goals) -> State {
        let state = found.run.state();
        assert_eq!(state.level, MAX_LEVEL);
        assert_eq!(state.points, found.left);
        let short: u32 = missing(&state, goals).iter().map(|(_, n)| n).sum();
        assert_eq!(short, found.short);
        state
    }

    #[test]
    fn hand_checked_lucian() {
        let g = goals(&[(0, 310), (1, 200)]);
        assert_eq!(only("검계열", &g), (0, 1267));
        assert_eq!(only("도계열", &g).0, 9, "STAB 301에서 멈춘다");
        let found = search(0, 0, 50, &g, &|| false).unwrap();
        assert_eq!(found.short, 0);
        assert!(found.left >= 1267, "{}", found.left);
        let state = check(&found, &g);
        assert!(state.stats[0] >= 310 && state.stats[1] >= 200);
    }

    #[test]
    fn unreachable_goals_get_as_close_as_possible() {
        let g = [Some(310); 7];
        let found = search(0, 0, 60, &g, &|| false).unwrap();
        assert!(found.short > 0);
        check(&found, &g);
    }

    #[test]
    fn every_character_replays_to_the_same_result() {
        for (c, who) in characters().iter().enumerate() {
            // 계열이 많으면 오래 걸려 적은 캐릭터만 본다
            if who.series.len() > 3 {
                continue;
            }
            let g = goals(&[(who.series[1].main, 300), (who.series[1].sub, 220), (3, 90)]);
            check(&search(c, 0, 55, &g, &|| false).unwrap(), &g);
        }
    }

    #[test]
    fn stops_and_needs_a_goal() {
        assert_eq!(search(0, 0, 50, &Goals::default(), &|| false), None);
        assert_eq!(search(0, 0, 50, &goals(&[(0, 100)]), &|| true), None);
    }
}
