//! 시에나의 기운 골든: 기존 시뮬레이터를 같은 난수로 돌린 결과(`tools/golden/gen-siena-golden.js`)와 비교한다.

use serde_json::{Value, json};
use tw_core::tools::siena::{
    self as core, Auto, Currency, EquipType, ExtraKind, Grade, Lcg, Sim, Tab,
};

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/siena_golden.json")).unwrap()
}

fn grade(v: &Value) -> Grade {
    Grade::from_label(v.as_str().unwrap()).unwrap()
}

fn run_auto(sim: &mut Sim, kind: Auto, rng: &mut Lcg) {
    if sim.start_auto(kind) {
        while sim.auto_step(rng) {}
    }
}

fn apply(sim: &mut Sim, a: &Value, rng: &mut Lcg) {
    let s = |k: &str| a[k].as_str().unwrap();
    let n = |k: &str| a[k].as_u64().unwrap() as usize;
    match s("op") {
        "equip" => sim.set_equip(if s("v") == "weapon" {
            EquipType::Weapon
        } else {
            EquipType::Armor
        }),
        "currency" => sim.set_currency(if s("v") == "seed" {
            Currency::Seed
        } else {
            Currency::Elso
        }),
        "tab" => sim.set_tab(*Tab::ALL.iter().find(|t| t.key() == s("v")).unwrap()),
        "amplify" => {
            sim.amplify(rng);
        }
        "instant" => {
            sim.set_instant_rank(n("v"));
            sim.instant_set_rank(rng);
        }
        "target" => sim.set_target_rank(n("v")),
        "autoAmplify" => run_auto(sim, Auto::Amplify, rng),
        "resetStats" => sim.reset_stats(rng),
        "lock" => sim.toggle_lock(n("i")),
        "statTarget" => sim.set_stat_target(s("name"), grade(&a["grade"])),
        "autoStats" => run_auto(sim, Auto::Stats, rng),
        "kind" => sim.set_extra_kind(if s("v") == "all" {
            ExtraKind::All
        } else {
            ExtraKind::Single
        }),
        "select" => sim.select_extra(n("i")),
        "resetExtra" => sim.reset_extra(rng),
        "extraTarget" => sim.set_extra_target(s("group"), grade(&a["grade"])),
        "autoExtra" => run_auto(sim, Auto::Extra, rng),
        "slotCost" => sim.reset_slot_single_cost(n("i")),
        "allCost" => sim.reset_all_cost(),
        "reset" => sim.reset(),
        op => panic!("{op}"),
    }
}

fn snapshot(sim: &Sim) -> Value {
    let t = &sim.totals;
    let h = sim.header();
    json!({
        "rank": sim.rank,
        "stats": sim.stats.iter().map(|x| json!([x.name, x.value, x.grade.label(), x.locked])).collect::<Vec<_>>(),
        "extras": sim.extras.iter().map(|o| {
            let c = &o.cost;
            json!({
                "name": o.name, "value": o.value, "unit": o.unit, "group": o.group, "grade": o.grade.label(),
                "open": o.open, "selected": o.selected,
                "cost": [c.seed, c.elso, c.book_all_seed, c.book_all_elso, c.book_single_seed, c.book_single_elso,
                    c.book_all, c.book_single, c.attempts],
            })
        }).collect::<Vec<_>>(),
        "money": [t.seed_amplify, t.elso_amplify, t.seed_stats, t.elso_stats, t.seed_extra, t.elso_extra],
        "mats": [t.powder, t.soul, t.hammer, t.book_all, t.book_single, t.book_all_seed, t.book_all_elso,
            t.book_single_seed, t.book_single_elso],
        "counts": [t.cnt_amplify, t.cnt_stats, t.cnt_extra],
        "statTarget": sim.stat_target,
        "header": [h.rank, h.rate, h.stat_count, h.extra_count, h.lock],
        "cost": sim.cost_panel().texts(),
        "expect": sim.expectation().texts(),
        "logLen": sim.log.len(),
        "log": sim.log.iter().take(5).map(|e| json!([
            e.message, e.kind.key(), if e.count > 1 { format!("x{}", e.count) } else { String::new() }
        ])).collect::<Vec<_>>(),
    })
}

/// 숫자는 값으로 비교한다 (정수·소수 표기 차이 무시).
fn same(a: &Value, b: &Value) -> bool {
    match (a, b) {
        (Value::Number(x), Value::Number(y)) => x.as_f64() == y.as_f64(),
        (Value::Array(x), Value::Array(y)) => {
            x.len() == y.len() && x.iter().zip(y).all(|(a, b)| same(a, b))
        }
        (Value::Object(x), Value::Object(y)) => {
            x.len() == y.len() && x.iter().all(|(k, v)| y.get(k).is_some_and(|w| same(v, w)))
        }
        _ => a == b,
    }
}

#[test]
fn simulations_match() {
    let g = golden();
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() >= 70);
    for (ci, case) in cases.iter().enumerate() {
        let mut rng = Lcg(case["seed"].as_u64().unwrap());
        let mut sim = Sim::new();
        for (si, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            if !step["action"].is_null() {
                apply(&mut sim, &step["action"], &mut rng);
            }
            let got = snapshot(&sim);
            let want = &step["state"];
            if !same(&got, want) {
                for k in want.as_object().unwrap().keys() {
                    if !same(&got[k], &want[k]) {
                        panic!(
                            "case {ci} step {si} {:?} {k}\n got {}\nwant {}",
                            step["action"], got[k], want[k]
                        );
                    }
                }
            }
        }
    }
}

#[test]
fn number_formats_match() {
    for row in golden()["format"].as_array().unwrap() {
        let n = row[0].as_f64().unwrap();
        assert_eq!(core::korean(n, false), row[1], "{n}");
        assert_eq!(core::korean(n, true), row[2], "{n}");
        assert_eq!(core::korean_fixed(n), row[3], "{n}");
    }
}

#[test]
fn extra_all_probability_matches() {
    for row in golden()["extraAll"].as_array().unwrap() {
        let p = core::extra_all_success_probability(
            row[0].as_u64().unwrap() as usize,
            row[1].as_str().unwrap(),
            grade(&row[2]),
        );
        let want: f64 = row[3].as_str().unwrap().parse().unwrap();
        assert_eq!(p, want, "{row}");
    }
}
