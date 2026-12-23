//! 시간 측정 계산 골든: 기존 계산 코드(`tools/golden/gen-stopwatch-golden.js`)를 돌린 결과와 비교한다.

use serde_json::Value;
use tw_store::coefficient_storage::buff_effects;
use tw_store::stopwatch::{self, Calc};

const BUFFS: &str = include_str!("../../tw-core/tests/fixtures/legacy_buffs.json");

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/stopwatch_golden.json")).unwrap()
}

fn close(a: f64, b: &Value, what: &str, case: usize) {
    let b = b.as_f64().unwrap_or_else(|| panic!("{case} {what}: {b}"));
    assert!(
        (a - b).abs() <= 1e-9 * b.abs().max(1.0),
        "{case} {what}: {a} != {b}"
    );
}

fn check_calc(c: &Calc, out: &Value, case: usize) {
    close(c.char_main, &out["charMain"], "charMain", case);
    close(c.char_sub, &out["charSub"], "charSub", case);
    close(c.base_main, &out["baseMain"], "baseMain", case);
    close(c.enchant_main, &out["enchantMain"], "enchantMain", case);
    close(c.base_sub, &out["baseSub"], "baseSub", case);
    close(c.enchant_sub, &out["enchantSub"], "enchantSub", case);
    close(c.total_hit, &out["totalHit"], "totalHit", case);
    close(c.buff.0, &out["buffEffects"]["fixed"], "fixed", case);
    close(c.buff.1, &out["buffEffects"]["percent"], "percent", case);
    close(c.coefficient, &out["coefficient"], "coefficient", case);
}

/// 기존 도핑 계산(`(값+고정)*(1+비율/100)`)이 소수 오차로 1 어긋나는 입력인지
fn legacy_rounding_error(data: &Value, c: &Calc) -> bool {
    let (fixed, pct, _) = c.buff;
    ["stab", "hack", "int", "mr", "dex"].iter().any(|k| {
        let v = match &data["stats"][k] {
            Value::String(s) => s.trim().parse().unwrap_or(0.0),
            v => v.as_f64().unwrap_or(0.0),
        };
        let x: f64 = v + fixed;
        (x * (1.0 + pct / 100.0)).floor() != (x * (100.0 + pct) / 100.0).floor()
    })
}

#[test]
fn recalculation_matches_original() {
    let g = golden();
    let effects = buff_effects(BUFFS);
    let cases = g["calc"].as_array().unwrap();
    assert_eq!(cases.len(), 300);
    let mut skipped = 0;
    for (i, case) in cases.iter().enumerate() {
        let c = stopwatch::recalculate(
            &case["data"],
            case["series"].as_str().unwrap(),
            case["core"].as_str().unwrap(),
            case["presets"].as_str(),
            &effects,
        );
        if legacy_rounding_error(&case["data"], &c) {
            skipped += 1;
            continue;
        }
        check_calc(&c, &case["out"], i);
    }
    println!("소수 오차로 뺀 경우 {skipped}/300");
    assert!(skipped < 30, "{skipped}/300");
}

#[test]
fn capture_matches_original() {
    let g = golden();
    let effects = buff_effects(BUFFS);
    let cases = g["capture"].as_array().unwrap();
    assert_eq!(cases.len(), 120);
    for (i, case) in cases.iter().enumerate() {
        let values = case["values"].clone();
        let get = move |k: &str| values.get(k).and_then(Value::as_str).map(String::from);
        let r = stopwatch::capture(&get, &effects);
        let out = &case["out"];
        assert_eq!(r.series, out["series"], "{i} series");
        assert_eq!(r.core_master, out["core_master"], "{i} core");
        assert_eq!(r.raw_profile_data, out["raw_profile_data"], "{i} raw");
        close(r.coefficient, &out["coefficient"], "coefficient", i);
        for (k, v) in [
            ("char_main", r.char_main),
            ("char_sub", r.char_sub),
            ("base_main", r.base_main),
            ("enchant_main", r.enchant_main),
            ("base_sub", r.base_sub),
            ("enchant_sub", r.enchant_sub),
            ("accuracy", r.accuracy),
        ] {
            assert_eq!(v, out[k].as_f64().unwrap().round() as i64, "{i} {k}");
        }
        // 기록에 남은 값으로 다시 셈해도 같은 결과
        let again = stopwatch::recalculated(&r, None, None, None, &effects).unwrap();
        close(again.coefficient, &out["coefficient"], "recalculated", i);
        assert!(!stopwatch::needs_presets(&r.raw_profile_data));
    }
}

#[test]
fn profile_tag_and_old_records() {
    let tagged = stopwatch::tag_profile(r#"{"a":1,"stopwatchPlayProfileId":"x"}"#, "p1", "본캐");
    assert_eq!(
        tagged,
        r#"{"a":1,"stopwatchPlayProfileId":"p1","stopwatchPlayProfileName":"본캐"}"#
    );
    assert!(stopwatch::needs_presets(r#"{"buffPreset":"p1"}"#));
    assert!(!stopwatch::needs_presets(r#"{"buffPreset":"standard"}"#));
    assert!(!stopwatch::needs_presets(
        r#"{"buffPreset":"p1","stopwatchBuffEffects":{"fixed":1,"percent":0}}"#
    ));
    let effects = buff_effects(BUFFS);
    let r = stopwatch::capture(&|_| None, &effects);
    assert!(stopwatch::recalculated(&r, Some("xx"), None, None, &effects).is_err());
    let m = stopwatch::recalculated(&r, Some("magatk"), Some("abyss"), None, &effects).unwrap();
    assert_eq!(
        (m.series.as_str(), m.core_master.as_str()),
        ("magatk", "abyss")
    );
    let mut broken = r.clone();
    broken.raw_profile_data = "깨짐".into();
    assert!(stopwatch::recalculated(&broken, None, None, None, &effects).is_err());
}
