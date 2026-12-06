//! 테시스 코어·마정석 계산기 골든: 기존 화면 스크립트(`tools/golden/gen-calc-pages-golden.js`)를 돌린 결과와 비교한다.

use serde_json::Value;
use tw_core::tools::{magic_stone, thesis_core};
use tw_store::hud::snapshot::abandoned_state_from;

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/calc_pages_golden.json")).unwrap()
}

fn s(v: &Value) -> &str {
    v.as_str().unwrap_or_else(|| panic!("글이 아님: {v}"))
}

fn check_display(d: &thesis_core::Display, want: &Value, seed: bool, ctx: &str) {
    assert_eq!(d.warning, want["warning"].as_bool().unwrap(), "{ctx}");
    for (got, key) in [
        (&d.powder, "powder"),
        (&d.crystal, "crystal"),
        (&d.currency, "currency"),
        (&d.stat_change, "statChange"),
        (&d.set_change, "setChange"),
        (&d.total_box_cost, "totalBoxCost"),
        (&d.total_reinforce_cost, "totalReinforceCost"),
        (&d.final_total, "finalTotal"),
        (&d.final_unit, "finalUnit"),
        (&d.final_korean, "finalKorean"),
    ] {
        // 기존 화면은 음수 상자 수 × 0을 "-0"으로 보였다. TWeak는 "0"으로 보인다.
        let want = s(&want[key]).strip_prefix("-0").map_or_else(
            || s(&want[key]).to_string(),
            |rest| {
                if rest.starts_with(|c: char| c.is_ascii_digit() || c == ',') {
                    s(&want[key]).to_string()
                } else {
                    format!("0{rest}")
                }
            },
        );
        assert_eq!(got, &want, "{ctx} {key}");
    }
    // 가짜 화면에는 처음 글이 없어, 비어 있으면 기존 화면이 아직 쓰지 않은 것이다.
    for (got, key) in [
        (d.currency_label, "currencyLabel"),
        (d.currency_unit, "currencyUnit"),
    ] {
        if !s(&want[key]).is_empty() {
            assert_eq!(got, s(&want[key]), "{ctx} {key}");
        }
    }
    // 엘소일 때는 숨겨진 칸이라 지난 글이 남아 있다.
    if seed || d.warning {
        assert_eq!(
            d.currency_korean.clone().unwrap_or_default(),
            s(&want["currencyKorean"]),
            "{ctx} korean"
        );
    }
    let rows: Vec<Vec<String>> = d
        .rows
        .iter()
        .map(|r| {
            vec![
                r.label.clone(),
                r.rate.clone(),
                r.material_unit.clone(),
                r.cost_unit.clone(),
                r.expect.clone(),
            ]
        })
        .collect();
    let want_rows: Vec<Vec<String>> = serde_json::from_value(want["rows"].clone()).unwrap();
    assert_eq!(rows, want_rows, "{ctx} rows");
}

#[test]
fn thesis_display_matches_original_page() {
    let g = golden();
    let cases = g["thesis"].as_array().unwrap();
    assert_eq!(cases.len(), 400);
    for (i, c) in cases.iter().enumerate() {
        let inp = &c["input"];
        let discount = thesis_core::parse_discount(s(&inp["discount"]));
        assert_eq!(
            discount,
            c["discountRate"].as_f64().unwrap(),
            "#{i} discount"
        );
        let form = thesis_core::Form {
            region: thesis_core::Region::parse(s(&inp["region"])).unwrap(),
            stat: thesis_core::StatType::parse(s(&inp["stat"])).unwrap(),
            currency: thesis_core::Currency::parse(s(&inp["currency"])).unwrap(),
            qty: inp["qty"].as_u64().unwrap() as u8,
            discount,
            from: s(&inp["from"]).parse().unwrap(),
            to: s(&inp["to"]).parse().unwrap(),
            box_qty: s(&inp["boxQty"]).into(),
            box_price: s(&inp["boxPrice"]).into(),
        };
        let d = thesis_core::display(&form.input());
        check_display(
            &d,
            &c["display"],
            form.currency == thesis_core::Currency::Seed,
            &format!("#{i}"),
        );
    }
}

#[test]
fn thesis_restore_matches_original_page() {
    let g = golden();
    let cases = g["thesisRestore"].as_array().unwrap();
    assert_eq!(cases.len(), 120);
    for (i, c) in cases.iter().enumerate() {
        let storage = c["storage"].as_object().unwrap();
        let form = thesis_core::Form::restore(|k| storage.get(k).and_then(Value::as_str));
        let st = &c["state"];
        assert_eq!(form.region.key(), s(&st["region"]), "#{i}");
        assert_eq!(form.stat.key(), s(&st["stat"]), "#{i}");
        assert_eq!(form.currency.key(), s(&st["currency"]), "#{i}");
        assert_eq!(u64::from(form.qty), st["qty"].as_u64().unwrap(), "#{i}");
        assert_eq!(form.discount, st["discount"].as_f64().unwrap(), "#{i}");
        assert_eq!(form.from.to_string(), s(&st["from"]), "#{i}");
        assert_eq!(form.to.to_string(), s(&st["to"]), "#{i}");
        assert_eq!(form.box_qty, s(&st["boxQty"]), "#{i}");
        assert_eq!(form.box_price, s(&st["boxPrice"]), "#{i}");
        let d = thesis_core::display(&form.input());
        check_display(
            &d,
            &c["display"],
            form.currency == thesis_core::Currency::Seed,
            &format!("restore #{i}"),
        );
        // 되살리는 동안에는 저장하지 않는다.
        assert_eq!(c["storage"], c["storageAfter"], "#{i}");
    }
}

#[test]
fn thesis_saved_values_round_trip() {
    let form = thesis_core::Form {
        region: thesis_core::Region::EclipseRubicona,
        stat: thesis_core::StatType::Sub,
        currency: thesis_core::Currency::Elso,
        qty: 6,
        discount: 35.0,
        from: 4,
        to: 17,
        box_qty: "3".into(),
        box_price: "1.5".into(),
    };
    let values = form.storage_values();
    assert_eq!(
        values.iter().map(|(k, _)| *k).collect::<Vec<_>>(),
        thesis_core::KEYS
    );
    let back = thesis_core::Form::restore(|k| {
        values
            .iter()
            .find(|(key, _)| *key == k)
            .map(|(_, v)| v.as_str())
    });
    assert_eq!(back, form);
}

fn session_text(sess: &magic_stone::Session) -> (String, String) {
    let regions = if sess.regions.is_empty() {
        "세션 데이터 없음".to_string()
    } else {
        sess.regions
            .iter()
            .map(|r| {
                let mut parts = vec![r.region.clone(), r.summary.clone()];
                parts.extend(r.stones.iter().map(|(_, n)| {
                    if *n > 0 {
                        format!("+{n}")
                    } else {
                        n.to_string()
                    }
                }));
                parts.join(" ")
            })
            .collect::<Vec<_>>()
            .join(" ")
    };
    let stones = sess
        .stones
        .iter()
        .map(|st| {
            if st.loss > 0 {
                format!("{} 획득 {} 뺏김 {}", st.grade, st.gain, st.loss)
            } else {
                format!("{} 획득 {}", st.grade, st.gain)
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    (regions, stones)
}

#[test]
fn magic_stone_matches_original_page() {
    let g = golden();
    let magic = &g["magic"];
    let calc = magic["calc"].as_array().unwrap();
    assert_eq!(calc.len(), 300);
    for (i, c) in calc.iter().enumerate() {
        let input: Vec<f64> = c["input"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| magic_stone::count(s(v)))
            .collect();
        let t =
            magic_stone::Totals::from_counts(input[0], [input[1], input[2], input[3], input[4]]);
        assert_eq!(t.pouches_text(), s(&c["pouches"]), "calc #{i}");
        assert_eq!(t.seed_text(), s(&c["seed"]), "calc #{i}");
        assert_eq!(t.seed_formatted(), s(&c["formatted"]), "calc #{i}");
    }

    for pair in magic["short"].as_array().unwrap() {
        assert_eq!(
            magic_stone::seed_short(pair[0].as_f64().unwrap()),
            s(&pair[1])
        );
    }

    let sessions = magic["sessions"].as_array().unwrap();
    assert_eq!(sessions.len(), 200);
    for (i, c) in sessions.iter().enumerate() {
        let state = abandoned_state_from(&c["state"]);
        let sess = magic_stone::session(&state);
        let (regions, stones) = session_text(&sess);
        assert_eq!(regions, s(&c["regions"]), "session #{i}");
        assert_eq!(
            sess.regions.is_empty(),
            c["totalsHidden"].as_bool().unwrap(),
            "session #{i}"
        );
        // 지역이 없으면 기존 화면은 합계 칸을 숨기고 고치지 않는다.
        if !sess.regions.is_empty() {
            assert_eq!(stones, s(&c["stones"]), "session #{i}");
            assert_eq!(sess.nu.as_deref(), c["nu"].as_str(), "session #{i}");
        }
        assert_eq!(sess.fee, s(&c["fee"]), "session #{i}");
        assert_eq!(sess.profit, s(&c["profit"]), "session #{i}");
        assert_eq!(
            sess.profit_positive,
            c["profitPositive"].as_bool().unwrap(),
            "session #{i}"
        );
    }
}

#[test]
fn magic_stone_fill_matches_original_page() {
    let g = golden();
    let fills = g["fills"].as_array().unwrap();
    assert_eq!(fills.len(), 60);
    for (i, f) in fills.iter().enumerate() {
        let state = abandoned_state_from(&f["state"]);
        let want: Vec<String> = serde_json::from_value(f["result"].clone()).unwrap();
        assert_eq!(
            magic_stone::fill_from_session(&state).to_vec(),
            want,
            "fill #{i}"
        );
    }
}
