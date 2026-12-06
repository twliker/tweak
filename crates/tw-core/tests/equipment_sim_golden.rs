//! 장비 기댓값 계산기 골든: 기존 화면에 무작위 입력을 넣은 결과(`tools/golden/gen-equipment-sim-golden.js`)와 비교한다.

use serde_json::{Value, json};
use tw_core::tools::equipment_sim::{
    CUSTOM_LABEL, CUSTOM_PRESET, Currency, ENCHANT_PRESETS, EnchantPrice, EnchantStat,
    EnhancePrice, Field, Forms, IncryptPrice, IncryptType, NO_PENALTY_RATES,
};

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/equipment_sim_golden.json")).unwrap()
}

fn currency(v: &str) -> Currency {
    if v == "elso" {
        Currency::Elso
    } else {
        Currency::Seed
    }
}

fn apply(f: &mut Forms, a: &Value) {
    let v = a["v"].as_str().unwrap_or("");
    let n = || v.parse::<usize>().unwrap();
    match a["op"].as_str().unwrap() {
        "toggle" => f.enhance.no_penalty = !f.enhance.no_penalty,
        "stageFee" => f
            .enhance
            .set_stage_fee(a["stage"].as_u64().unwrap() as usize, v),
        "select" => match a["id"].as_str().unwrap() {
            "enhance-current-stage" => f.enhance.set_current(n()),
            "enhance-target-stage" => f.enhance.set_target(n()),
            "enhance-lucky-stone" => f.enhance.lucky = n(),
            "enhance-talisman" => f.enhance.talisman = n(),
            "enhance-nopenalty-rate" => {
                f.enhance.rate = NO_PENALTY_RATES.iter().position(|r| r.0 == v).unwrap()
            }
            "enhance-currency-type" => f.enhance.currency = currency(v),
            "enchant-preset-select" => f.enchant.set_preset(v),
            "enchant-stat-type" => {
                f.enchant.stat = *EnchantStat::ALL.iter().find(|s| s.key() == v).unwrap()
            }
            "enchant-scroll-count" => f.enchant.set_scrolls(n()),
            "enchant-currency-type" => f.enchant.currency = currency(v),
            "incrypt-scroll-type" => f
                .incrypt
                .set_kind(*IncryptType::ALL.iter().find(|k| k.key() == v).unwrap()),
            "incrypt-currency-type" => f.incrypt.set_currency(currency(v)),
            id => panic!("{id}"),
        },
        "input" => {
            let id = a["id"].as_str().unwrap();
            let field = *Field::ALL.iter().find(|f| f.key() == id).unwrap();
            assert!(f.enabled(field), "{id}");
            f.input(field, v);
        }
        op => panic!("{op}"),
    }
}

fn snapshot(f: &Forms) -> Value {
    let e = &f.enhance;
    let ev = e.view();
    let c = &f.enchant;
    let cv = c.view();
    let i = &f.incrypt;
    let iv = i.view();
    let custom = c.custom();
    json!({
        "enhance": {
            "fields": [
                e.no_penalty.to_string(), e.current.to_string(), e.target.to_string(), e.lucky.to_string(),
                e.talisman.to_string(), NO_PENALTY_RATES[e.rate].0, e.currency.key(),
                e.price(EnhancePrice::Fee), e.price(EnhancePrice::Stone), e.price(EnhancePrice::Talisman),
                e.price(EnhancePrice::Scroll),
            ],
            "feeLabel": e.currency.fee_label(),
            "hidden": [e.no_penalty, e.no_penalty, !e.no_penalty],
            "metrics": ev.metric_texts(),
            "table": ev.table_texts(),
            "inputs": ev.rows.iter().map(|r| json!([r.stage.to_string(), r.fee_value, r.fee_placeholder])).collect::<Vec<_>>(),
        },
        "enchant": {
            "fields": [
                c.preset, c.stat.key(), c.scrolls.to_string(), c.blessing, c.target, c.currency.key(),
                c.price(EnchantPrice::Fee), c.price(EnchantPrice::Scroll), c.price(EnchantPrice::Enhance),
            ],
            "feeLabel": c.currency.fee_label(),
            "badge": cv.badge,
            "guide": cv.guide,
            "disabled": [!custom, !custom, !custom, !custom],
            "metrics": cv.metric_texts(),
        },
        "incrypt": {
            "fields": [
                i.kind.key(), i.current, i.target, i.protect, i.currency.key(),
                i.price(IncryptPrice::Fee), i.price(IncryptPrice::Scroll), i.price(IncryptPrice::Protect),
                i.price(IncryptPrice::Equip),
            ],
            "protectMax": tw_core::tools::js_number_string(i.protect_max),
            "maxLabel": iv.protect_max_label,
            "protectDim": i.protect_max == 0.0,
            "feeLabel": i.currency.fee_label(),
            "badge": iv.badge,
            "guide": iv.guide_texts(),
            "metrics": iv.metric_texts(),
            "summary": iv.summary,
            "steps": iv.step_texts(),
            "wrapperHidden": iv.steps.is_empty(),
        },
    })
}

#[test]
fn form_events_match() {
    let g = golden();
    let cases = g["cases"].as_array().unwrap();
    assert!(cases.len() >= 60);
    for (ci, case) in cases.iter().enumerate() {
        let mut f = Forms::default();
        for (si, step) in case["steps"].as_array().unwrap().iter().enumerate() {
            if !step["action"].is_null() {
                apply(&mut f, &step["action"]);
            }
            let got = snapshot(&f);
            let want = &step["state"];
            if got != *want {
                for tab in ["enhance", "enchant", "incrypt"] {
                    for (k, w) in want[tab].as_object().unwrap() {
                        if got[tab][k] != *w {
                            panic!(
                                "case {ci} step {si} {}\n{tab}.{k}\n got {}\nwant {}",
                                step["action"], got[tab][k], w
                            );
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn preset_labels_match() {
    let g = golden();
    let mut want: Vec<(String, String)> = g["options"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| (o[0].as_str().unwrap().into(), o[1].as_str().unwrap().into()))
        .collect();
    assert_eq!(want.remove(0), (CUSTOM_PRESET.into(), CUSTOM_LABEL.into()));
    let got: Vec<(String, String)> = ENCHANT_PRESETS
        .iter()
        .map(|p| (p.id.into(), p.option_label()))
        .collect();
    assert_eq!(got, want);
}
