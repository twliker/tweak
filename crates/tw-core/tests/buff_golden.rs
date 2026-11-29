//! 골든 테스트: 버프 타이머. 기존 TS `buffTimerManager` 클래스를 가짜 시계로 돌린 결과
//! (`fixtures/buff_golden.json`, `tools/golden/gen-buff-golden.js`)와 매 단계 창 메시지·이력 기록을 비교한다.
//!
//! Rust 상태기는 경고·HUD 상태만 계산한다. 시각 경고·소리 경고 설정에 따라 창 메시지와 이력을 만드는 부분은
//! 기존 앱과 같은 규칙으로 이 테스트가 흉내 낸다(앱에서 옮길 부분).

use std::collections::HashMap;

use serde_json::{Value, json};
use tw_core::trackers::buff_timer::{
    BuffDef, BuffPhase, BuffSettings, BuffState, BuffTimer, remaining_label,
};

const BUFFS_JSON: &str = include_str!("../../../assets/data/buffs.json");

fn i(v: &Value) -> i64 {
    v.as_i64()
        .or_else(|| v.as_f64().map(|f| f as i64))
        .unwrap_or_else(|| panic!("정수가 아님: {v}"))
}

fn defs() -> Vec<BuffDef> {
    let buffs: Value = serde_json::from_str(BUFFS_JSON).unwrap();
    buffs
        .as_array()
        .unwrap()
        .iter()
        .map(|b| BuffDef {
            id: b["id"].as_str().unwrap().into(),
            name: b["name"].as_str().unwrap().into(),
            duration_ms: i(&b["durationMs"]),
            group: b["group"].as_str().map(String::from),
            image: b["image"].as_str().unwrap_or_default().into(),
        })
        .collect()
}

fn states_json(states: &[BuffState]) -> Value {
    Value::Array(
        states
            .iter()
            .map(|s| {
                json!({
                    "buffId": s.buff_id, "name": s.name, "image": s.image, "durationMs": s.duration_ms,
                    "remainingMs": s.remaining_ms, "usedBy": s.used_by, "phase": s.phase.key(),
                })
            })
            .collect(),
    )
}

#[test]
fn buff_timer_matches_typescript() {
    let scenarios: Value =
        serde_json::from_str(include_str!("fixtures/buff_golden.json")).expect("golden JSON");
    let mut checked = 0;
    for (si, scenario) in scenarios.as_array().unwrap().iter().enumerate() {
        let cfg = &scenario["start"]["config"];
        let settings = BuffSettings {
            enabled: cfg["buffTimerEnabled"] != json!(false),
            per_buff: cfg["buffTimerBuffs"]
                .as_object()
                .map(|m| {
                    m.iter()
                        .map(|(k, v)| (k.clone(), v.as_bool().unwrap_or(true)))
                        .collect()
                })
                .unwrap_or_else(HashMap::new),
        };
        let warn: Vec<i64> = cfg["buffTimerWarnSeconds"]
            .as_array()
            .map(|a| a.iter().map(i).collect())
            .unwrap_or_else(|| vec![60, 10]);
        let visual = cfg["buffTimerVisualAlert"] != json!(false);
        let audio = cfg["buffTimerAudioAlert"] != json!(false);
        let center = cfg["buffTimerCenterAlert"] != json!(false);
        let mut timer = BuffTimer::new(defs(), i(&scenario["start"]["clock"]));

        for (n, step) in scenario["steps"].as_array().unwrap().iter().enumerate() {
            let (at, now) = (i(&step["at"]), i(&step["now"]));
            let action = &step["action"];
            let mut out: Vec<Value> = Vec::new();
            let hud = |timer: &BuffTimer, t: i64, out: &mut Vec<Value>| {
                out.push(json!([
                    "buff-timer-update",
                    states_json(&timer.states(t, &warn))
                ]))
            };
            match action["type"].as_str().unwrap() {
                "activate" => {
                    if timer.activate(
                        action["buffId"].as_str().unwrap(),
                        action["usedBy"].as_str().unwrap(),
                        action["customDurationMs"].as_i64(),
                        action["startTime"].as_i64(),
                        at,
                        &settings,
                    ) {
                        hud(&timer, at, &mut out);
                    }
                }
                "deactivate" => {
                    if timer.deactivate(action["buffId"].as_str().unwrap()) {
                        hud(&timer, at, &mut out);
                    }
                }
                "clearTest" => {
                    if timer.clear_test_buffs() {
                        hud(&timer, at, &mut out);
                    }
                }
                "clearAll" => {
                    if timer.clear_all() {
                        hud(&timer, at, &mut out);
                    }
                }
                "sleep" => {
                    timer.suspend(at);
                    let resumed = at + i(&action["sleepMs"]);
                    let results: Vec<bool> = action["results"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|b| b.as_bool().unwrap())
                        .collect();
                    let missed = timer.resume(resumed, &warn);
                    let recorded: Vec<bool> = (0..missed.len())
                        .map(|k| results.get(k).copied().unwrap_or(true))
                        .collect();
                    for (w, ok) in missed.iter().zip(&recorded) {
                        out.push(json!(["alarm", "buff", "절전 중 놓친 알람",
                            format!("[{}] {} 남음", w.name, remaining_label(w.warn_sec)),
                            { "scheduledAt": w.scheduled_at, "recordedAt": resumed,
                              "deliveryStatus": "missed-sleep", "dedupeKey": w.dedupe_key },
                            ok]));
                    }
                    timer.confirm_missed(&missed, &recorded, resumed);
                }
                "tick" => {}
                other => panic!("{other}"),
            }

            let (warnings, update) = timer.tick(now, &warn);
            for w in &warnings {
                if visual {
                    out.push(json!(["buff-timer-warning", {
                        "buffId": w.buff_id, "buffName": w.name, "image": w.image,
                        "phase": w.phase.key(), "warnSec": w.warn_sec, "buffTimerCenterAlert": center,
                    }]));
                }
                if audio {
                    let label = if w.phase == BuffPhase::Warn2 {
                        format!("[임박] {} 5초 전!", w.name)
                    } else {
                        format!("[경고] {} {} 남음", w.name, w.remaining_label())
                    };
                    out.push(json!([
                        "alarm",
                        "buff",
                        "버프 타이머 알림",
                        label,
                        null,
                        true
                    ]));
                }
            }
            if update {
                hud(&timer, now, &mut out);
            }
            assert_eq!(
                Value::Array(out),
                step["effects"],
                "시나리오 {si} 단계 {n} {action}"
            );
            checked += 1;
        }
    }
    println!("{checked}단계 비교");
}
