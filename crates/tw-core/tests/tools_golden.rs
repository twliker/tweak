//! 계산기 도구 골든: 기존 앱 계산 모듈을 돌린 기대값(`tools/golden/gen-tools-golden.js`)과 비교한다.

use serde_json::Value;
use tw_core::tools::{hunting_exp, relic};
use tw_core::xp_display::js_locale_digits;

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/tools_golden.json")).unwrap()
}

fn lcg(seed: u64) -> impl FnMut() -> f64 {
    let mut s = seed;
    move || {
        s = s
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        (s >> 11) as f64 / (1u64 << 53) as f64
    }
}

fn close(a: f64, b: f64, ctx: &str) {
    let tol = 1e-9 * a.abs().max(b.abs()).max(1.0);
    assert!((a - b).abs() <= tol, "{ctx}: {a} != {b}");
}

fn pairs(v: &Value) -> Vec<(String, f64)> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|p| (p[0].as_str().unwrap().to_string(), p[1].as_f64().unwrap()))
        .collect()
}

fn check_cost(cost: Option<relic::Cost>, expected: &Value, ctx: &str) {
    let Some(c) = cost else {
        assert!(expected.is_null(), "{ctx}: 계산 불가가 아님");
        return;
    };
    assert!(!expected.is_null(), "{ctx}: 계산 불가여야 함");
    close(c.attempts, expected["attempts"].as_f64().unwrap(), ctx);
    close(c.successes, expected["successes"].as_f64().unwrap(), ctx);
    close(c.seed_man, expected["seedMan"].as_f64().unwrap(), ctx);
    assert_eq!(
        c.evolutions as f64,
        expected["evolutions"].as_f64().unwrap(),
        "{ctx}"
    );
    for (mine, theirs) in [
        (&c.materials, pairs(&expected["materials"])),
        (
            &c.evolution_materials,
            pairs(&expected["evolutionMaterials"]),
        ),
    ] {
        assert_eq!(mine.len(), theirs.len(), "{ctx}");
        for ((a, x), (b, y)) in mine.iter().zip(&theirs) {
            assert_eq!(a, b, "{ctx}");
            close(*x, *y, ctx);
        }
    }
    assert_eq!(
        relic::format_seed(c.seed_man),
        expected["seedText"],
        "{ctx}"
    );
    assert_eq!(
        Value::from(relic::materials_text(&c)),
        expected["materialsText"],
        "{ctx}"
    );
}

#[test]
fn relic_matches_typescript() {
    let g = golden();
    let stages = relic::stages();
    for (s, e) in stages.iter().zip(g["stages"].as_array().unwrap()) {
        assert_eq!(s.id, e["id"].as_str().unwrap());
        assert_eq!(s.label, e["label"].as_str().unwrap());
        assert_eq!(s.right_cap as f64, e["rightCap"].as_f64().unwrap());
        assert_eq!(s.left_cap as f64, e["leftCap"].as_f64().unwrap());
        assert_eq!(s.enhance_material, e["enhanceMaterial"].as_str().unwrap());
        assert_eq!(
            s.enhance_material_count,
            e["enhanceMaterialCount"].as_f64().unwrap()
        );
        assert_eq!(s.enhance_seed_man, e["enhanceSeedMan"].as_f64().unwrap());
        assert_eq!(s.evolution_material, e["evolutionMaterial"].as_str());
        assert_eq!(
            s.evolution_material_count,
            e["evolutionMaterialCount"].as_f64().unwrap()
        );
        assert_eq!(
            s.evolution_seed_man,
            e["evolutionSeedMan"].as_f64().unwrap()
        );
    }
    for (i, row) in g["probability"].as_array().unwrap().iter().enumerate() {
        for (d, p) in row.as_array().unwrap().iter().enumerate() {
            assert_eq!(
                relic::enhance_probability(i, d as i64),
                p.as_f64().unwrap(),
                "{i}/{d}"
            );
        }
    }
    for (n, case) in g["relic"].as_array().unwrap().iter().enumerate() {
        let i = &case["input"];
        let input = relic::Input {
            side: if i["side"] == "right" {
                relic::Side::Right
            } else {
                relic::Side::Left
            },
            current: i["currentStageIndex"].as_f64().unwrap(),
            target: i["targetStageIndex"].as_f64().unwrap(),
            difficulty: i["difficulty"].as_f64().unwrap(),
            current_total: i["currentStatTotal"].as_f64().unwrap(),
        };
        let ctx = format!("relic {n} {i}");
        let (a, b) = relic::guide(&input);
        assert_eq!(
            [Value::from(a), Value::from(b)],
            case["guide"].as_array().unwrap()[..],
            "{ctx}"
        );
        check_cost(relic::expectation(&input), &case["expectation"], &ctx);
        let mut random = lcg(case["seed"].as_u64().unwrap());
        check_cost(
            relic::simulate(&input, &mut random),
            &case["simulation"],
            &ctx,
        );
    }
}

#[test]
fn hunting_exp_matches_typescript() {
    let g = golden();
    let defaults = hunting_exp::default_dopings();
    for (d, e) in defaults.iter().zip(g["dopings"].as_array().unwrap()) {
        assert_eq!(d.id, e["id"].as_str().unwrap());
        assert_eq!(d.name, e["name"].as_str().unwrap());
        assert_eq!(d.percent, e["percent"].as_f64().unwrap());
        assert_eq!(d.duration, e["duration"].as_str().unwrap());
        assert_eq!(d.enabled, e["enabled"].as_bool().unwrap());
        assert_eq!(d.note, e["note"].as_str().unwrap());
    }
    // 뒤에 붙은 것은 TWeak이 더한 도핑이다
    let original = g["dopings"].as_array().unwrap().len();
    assert_eq!(defaults[original..], hunting_exp::added_dopings());
    for (d, e) in hunting_exp::default_grounds()
        .iter()
        .zip(g["grounds"].as_array().unwrap())
    {
        assert_eq!(
            (d.id.as_str(), d.name.as_str()),
            (e["id"].as_str().unwrap(), e["name"].as_str().unwrap())
        );
        assert_eq!(d.base_xp, e["baseXp"].as_f64().unwrap());
    }
    for (n, case) in g["hunting"].as_array().unwrap().iter().enumerate() {
        let mut dopings = defaults[..original].to_vec();
        for (i, d) in dopings.iter_mut().enumerate() {
            d.enabled = case["enabled"][i].as_bool().unwrap();
            d.percent = case["percents"][i].as_f64().unwrap();
        }
        let base = case["baseXp"].as_f64().unwrap();
        let happy = hunting_exp::Boost {
            happy_hour: case["happyHour"].as_bool().unwrap(),
            ..Default::default()
        };
        let r = hunting_exp::calculate(
            &dopings,
            base,
            case["killsPerHour"].as_f64().unwrap(),
            happy,
        );
        let e = &case["result"];
        let ctx = format!("hunting {n}");
        close(
            r.applied_percent,
            e["appliedPercent"].as_f64().unwrap(),
            &ctx,
        );
        assert_eq!(
            r.per_kill,
            e["experiencePerKill"].as_f64().unwrap(),
            "{ctx}"
        );
        assert_eq!(
            r.per_hour,
            e["experiencePerHour"].as_f64().unwrap(),
            "{ctx}"
        );
        close(
            r.essence_per_hour,
            e["experienceEssencePerHour"].as_f64().unwrap(),
            &ctx,
        );
        assert_eq!(hunting_exp::format_eok(r.per_hour), case["eok"], "{ctx}");
        assert_eq!(
            hunting_exp::format_essence(r.essence_per_hour),
            case["essence"],
            "{ctx}"
        );
        assert_eq!(
            hunting_exp::formula(base.max(0.0), r.applied_percent, happy),
            case["formula"],
            "{ctx}"
        );
    }
    for row in g["numbers"].as_array().unwrap() {
        let v = row[0].as_f64().unwrap();
        assert_eq!(js_locale_digits(v, 0), row[1], "{v}");
        assert_eq!(js_locale_digits(v, 2), row[2], "{v}");
    }
}
