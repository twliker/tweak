//! 골든 테스트: 어벤던로드. 기존 TS `abandonedTracker` 클래스를 가짜 시계·가짜 타이머로 돌린 결과
//! (`fixtures/abandoned_golden.json`, `tools/golden/gen-abandoned-golden.js`)와 매 단계 창 메시지를 비교한다.

use serde_json::{Map, Value, json};
use tw_core::trackers::abandoned::{
    AbandonedEffect, AbandonedRoad, AbandonedState, AbandonedTime, OrderedMap,
};

fn i(v: &Value) -> i64 {
    v.as_i64()
        .or_else(|| v.as_f64().map(|f| f as i64))
        .unwrap_or_else(|| panic!("정수가 아님: {v}"))
}

fn map_json<V>(m: &OrderedMap<V>, f: impl Fn(&V) -> Value) -> Value {
    Value::Object(
        m.0.iter()
            .map(|(k, v)| (k.clone(), f(v)))
            .collect::<Map<_, _>>(),
    )
}

fn state_json(s: &AbandonedState) -> Value {
    let mut v = json!({
        "regions": map_json(&s.regions, |n| json!(n)),
        "profit": s.profit, "isActive": s.is_active, "isEnabled": s.is_enabled,
        "stoneGains": map_json(&s.stone_gains, |n| json!(n)),
        "stoneLosses": map_json(&s.stone_losses, |n| json!(n)),
        "totalFee": s.total_fee, "unassignedFee": s.unassigned_fee,
        "currentRegion": s.current_region, "nuEncounters": s.nu_encounters,
        "regionDetails": map_json(&s.region_details, |d| json!({
            "count": d.count, "totalFee": d.total_fee,
            "stoneGains": map_json(&d.stone_gains, |n| json!(n)),
            "stoneLosses": map_json(&d.stone_losses, |n| json!(n)),
            "nuEncounters": d.nu_encounters,
        })),
    });
    if let Some(t) = s.last_nu_broadcast_time {
        v["lastNuBroadcastTime"] = json!(t);
    }
    if let Some(t) = &s.last_nu_broadcast_text {
        v["lastNuBroadcastText"] = json!(t);
    }
    v
}

fn effects_json(effects: &[AbandonedEffect], alert_enabled: bool) -> Vec<Value> {
    effects
        .iter()
        .filter_map(|e| match e {
            AbandonedEffect::Update(s) => Some(json!(["abandoned-update", state_json(s)])),
            AbandonedEffect::TenReached { region, count } => alert_enabled
                .then(|| json!(["abandoned-alert", { "region": region, "count": count }])),
        })
        .collect()
}

#[test]
fn abandoned_matches_typescript() {
    let scenarios: Value =
        serde_json::from_str(include_str!("fixtures/abandoned_golden.json")).expect("golden JSON");
    let mut checked = 0;
    for (si, scenario) in scenarios.as_array().unwrap().iter().enumerate() {
        let start = &scenario["start"];
        let cfg = &start["config"];
        let offset = i(&start["offset"]);
        let alert = cfg["abandonedAlertEnabled"] != json!(false);
        let at = |now: i64| AbandonedTime::at(now, now + offset);
        let (mut road, effects) = AbandonedRoad::start(
            cfg["abandonedEnabled"] != json!(false),
            cfg["abandonedAutoHideMinutes"].as_i64(),
            at(i(&start["clock"])),
        );
        assert_eq!(
            json!(effects_json(&effects, alert)),
            start["effects"],
            "시나리오 {si} 시작"
        );

        for (n, step) in scenario["steps"].as_array().unwrap().iter().enumerate() {
            let now = i(&step["now"]);
            let record = &step["record"];
            let event_at = record["observedAt"].as_i64().unwrap_or(now);
            let transient = record["transient"].as_bool().unwrap();
            let ev = AbandonedTime {
                now,
                corrected_now: now + offset,
                event_at,
                event_corrected_at: event_at + offset,
            };
            let ctx = || format!("시나리오 {si} 단계 {n} {}", step["action"]);

            let timer_effects = road.advance(at(now));
            assert_eq!(
                json!(effects_json(&timer_effects, alert)),
                step["timerEffects"],
                "타이머: {}",
                ctx()
            );

            let a = &step["action"];
            let s = |k: &str| a[k].as_str().unwrap().to_string();
            let mut out = Vec::new();
            match a["type"].as_str().unwrap() {
                "entry" => {
                    out = effects_json(
                        &road.on_entry(&s("region"), i(&a["count"]), transient, ev),
                        alert,
                    )
                }
                "fee" => out = effects_json(&road.on_fee(i(&a["amount"]), ev), alert),
                "stoneGain" => {
                    out = effects_json(
                        &road.on_stone_gain(&format!(" {}", s("grade")), i(&a["count"]), ev),
                        alert,
                    )
                }
                "stoneLoss" => {
                    out = effects_json(&road.on_stone_loss(&s("grade"), i(&a["count"]), ev), alert)
                }
                "nu" => out = effects_json(&road.on_nu_broadcast(&s("timestamp"), ev), alert),
                "forceVisible" => {
                    out = effects_json(
                        &road.force_visible(a["visible"].as_bool().unwrap(), at(now)),
                        alert,
                    )
                }
                "toggle" => out = effects_json(&road.toggle_visibility(at(now)), alert),
                "applyEnabled" => {
                    out = effects_json(&road.apply_enabled(a["enabled"].as_bool().unwrap()), alert)
                }
                "beginGameSession" => out = effects_json(&road.begin_game_session(at(now)), alert),
                "reset" => out = effects_json(&road.reset(at(now)), alert),
                "getState" => {
                    let (state, effects) = road.get_state(at(now));
                    out = effects_json(&effects, alert);
                    out.push(json!(["state", state_json(&state)]));
                }
                "wait" => {}
                other => panic!("{other}"),
            }
            assert_eq!(json!(out), step["effects"], "동작: {}", ctx());
            checked += 1;
        }
    }
    println!("{checked}단계 비교");
}
