//! 진화 계산기를 기존 JS 결과(`tools/golden/gen-evolution-golden.js`)와 비교한다.

use serde_json::Value;
use tw_core::tools::evolution::{calculate, format_seed, item_image_file};
use tw_store::evolution_storage::{
    eclipse_from, extras_from, history_from, history_text, materials_from, result_to_value,
};

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/evolution_golden.json")).unwrap()
}

#[test]
fn cost_matches_typescript() {
    let g = golden();
    for (i, case) in g["calc"].as_array().unwrap().iter().enumerate() {
        let input = &case["input"];
        let result = calculate(
            &materials_from(input.get("materials")),
            &extras_from(input.get("extras")),
            &eclipse_from(input.get("eclipse")),
        );
        assert_eq!(
            tw_store::js_stringify(&result_to_value(&result)),
            tw_store::js_stringify(&case["result"]),
            "계산 {i}: {input}"
        );
    }
}

#[test]
fn seed_format_matches_typescript() {
    for row in golden()["formats"].as_array().unwrap() {
        let v = row[0].as_f64().unwrap();
        assert_eq!(format_seed(v), row[1].as_str().unwrap(), "{v}");
    }
}

#[test]
fn history_sanitizing_matches_typescript() {
    let g = golden();
    let now = g["now"].as_f64().unwrap();
    for (i, case) in g["history"].as_array().unwrap().iter().enumerate() {
        let input = case.get("input").cloned().unwrap_or(Value::Null);
        assert_eq!(
            history_text(&history_from(&input, now)),
            case["output"].as_str().unwrap(),
            "이력 {i}: {input}"
        );
    }
}

#[test]
fn item_images_match_typescript() {
    for row in golden()["images"].as_array().unwrap() {
        assert_eq!(
            item_image_file(row[0].as_str().unwrap()),
            row[1].as_str().unwrap()
        );
    }
}
