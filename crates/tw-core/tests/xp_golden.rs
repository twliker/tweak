//! 골든 테스트: 경험치 세션. 기존 TS `xpTracker` 클래스를 가짜 시계로 돌린 결과(`fixtures/xp_golden.json`,
//! `tools/golden/gen-xp-golden.js`)와 Rust 상태기의 매 단계 통계·효과를 비교한다.

use serde_json::{Value, json};
use tw_core::trackers::xp_session::{
    PauseReason, QUEST_DURATION_MS, XpEffect, XpInput, XpSession, XpSettings, XpStats,
};

fn i(v: &Value) -> i64 {
    v.as_i64()
        .or_else(|| v.as_f64().map(|f| f as i64))
        .unwrap_or_else(|| panic!("정수가 아님: {v}"))
}

fn settings(cfg: &Value) -> XpSettings {
    XpSettings {
        auto_pause_enabled: cfg["xpAutoPauseEnabled"] != json!(false),
        auto_pause_seconds: cfg["xpAutoPauseSeconds"].as_f64(),
        efficiency_enabled: cfg["xpEfficiencyAlertEnabled"] != json!(false),
        drop_percent: cfg["xpEfficiencyDropPercent"].as_f64(),
        min_amount: cfg["xpEfficiencyMinAmount"].as_f64(),
        essence_alert_enabled: cfg["essenceAlertEnabled"] != json!(false),
    }
}

/// 기존 클래스가 창으로 보낸 메시지 목록으로 바꾼다: [받는 창, 채널, 내용].
fn effect_json(e: &XpEffect) -> Vec<Value> {
    const OVERLAY: &str = "game-overlay.html";
    let one = |v: Value| {
        let mut a = vec![json!(OVERLAY)];
        a.extend(v.as_array().unwrap().iter().cloned());
        vec![Value::Array(a)]
    };
    match e {
        XpEffect::EssenceAlert => one(json!(["essence-alert"])),
        XpEffect::EfficiencyAlert(w) => {
            let warning = json!({ "at": w.at, "average": w.average, "current": w.current, "dropPercent": w.drop_percent });
            vec![
                json!([OVERLAY, "xp-efficiency-alert", warning]),
                json!(["xp-hud.html", "xp-efficiency-alert", warning]),
            ]
        }
        XpEffect::QuestStarted {
            quest,
            start_time,
            start_kills,
        } => one(json!(["quest-started", {
            "questType": quest.key(), "startTime": start_time, "duration": QUEST_DURATION_MS,
            "startKills": start_kills, "targetKills": quest.target()
        }])),
        XpEffect::QuestProgress { current_kills } => {
            one(json!(["quest-update", { "currentKills": current_kills }]))
        }
        XpEffect::QuestComplete { quest } => {
            one(json!(["quest-complete", { "questType": quest.key() }]))
        }
        XpEffect::QuestCancelled => one(json!(["quest-cancelled"])),
    }
}

fn stats_json(s: &XpStats, full_history: bool) -> Value {
    let history = if full_history {
        json!(s.history)
    } else {
        let len = s.history.len();
        json!({ "len": len, "sum": s.history.iter().sum::<i64>(), "last": &s.history[len.saturating_sub(5)..] })
    };
    let e = &s.efficiency;
    json!({
        "total": s.total, "huntingXp": s.hunting_xp, "epm": s.epm, "movingEpm": s.moving_epm,
        "lastGain": s.last_gain, "history": history, "kills": s.kills, "essenceCount": s.essence_count,
        "xpSinceLastExchange": s.xp_since_last_exchange, "startTime": s.start_time,
        "accumulatedTime": s.accumulated_time, "isActive": s.is_active,
        "pauseReason": match s.pause_reason {
            None => Value::Null,
            Some(PauseReason::Idle) => json!("idle"),
            Some(PauseReason::Manual) => json!("manual"),
        },
        "efficiency": {
            "status": e.status.key(), "average": e.average, "sampleCount": e.sample_count,
            "warmupSeconds": e.warmup_seconds,
            "warning": e.warning.map(|w| json!({ "at": w.at, "average": w.average, "current": w.current, "dropPercent": w.drop_percent })),
        },
    })
}

/// 정수·실수 표기 차이를 없앤다.
fn normalize(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Object(m) => {
            Value::Object(m.iter().map(|(k, v)| (k.clone(), normalize(v))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        other => other.clone(),
    }
}

#[test]
fn xp_session_matches_typescript() {
    let scenarios: Value =
        serde_json::from_str(include_str!("fixtures/xp_golden.json")).expect("golden JSON");
    let mut steps_checked = 0;
    let mut effect_kinds = std::collections::BTreeSet::new();
    for (si, scenario) in scenarios.as_array().unwrap().iter().enumerate() {
        let start = &scenario["start"];
        let cfg = &start["config"];
        let set = settings(cfg);
        let mut session = XpSession::new(cfg["xpAutoStart"] == json!(true), i(&start["clock"]));

        for (n, step) in scenario["steps"].as_array().unwrap().iter().enumerate() {
            let now = i(&step["now"]);
            let record = &step["record"];
            let transient = record["transient"].as_bool().unwrap();
            let replaying = record["replaying"].as_bool().unwrap();
            let occurred_at = record["observedAt"].as_i64().unwrap_or(now);

            let mut effects = session.advance(now);
            let action = &step["action"];
            match action["type"].as_str().unwrap() {
                "xp" => effects.extend(session.on_xp(
                    XpInput {
                        amount: i(&action["amount"]),
                        counts_as_kill: action["verb"] == "올랐습니다",
                        transient,
                        replaying,
                        occurred_at,
                    },
                    now,
                    &set,
                )),
                "chat" => effects.extend(session.on_chat(
                    action["message"].as_str().unwrap(),
                    occurred_at,
                    now,
                )),
                "start" => session.start_session(now),
                "stop" => session.stop_session(now),
                "reset" => effects.extend(session.reset(now)),
                "resetEfficiency" => session.reset_efficiency_baseline(),
                "wait" => {}
                other => panic!("{other}"),
            }
            let actual_effects: Vec<Value> = effects.iter().flat_map(effect_json).collect();
            for e in &actual_effects {
                effect_kinds.insert(e[1].as_str().unwrap().to_string());
            }
            let ctx = || format!("시나리오 {si} 단계 {n} {action}");
            assert_eq!(
                normalize(&json!(actual_effects)),
                normalize(&step["effects"]),
                "효과: {}",
                ctx()
            );
            let stats = session.stats(now, &set);
            assert_eq!(
                normalize(&stats_json(&stats, n % 25 == 0)),
                normalize(&step["stats"]),
                "통계: {}",
                ctx()
            );
            steps_checked += 1;
        }
    }
    println!("{steps_checked}단계 비교, 효과 종류 {effect_kinds:?}");
    for kind in [
        "essence-alert",
        "xp-efficiency-alert",
        "quest-started",
        "quest-update",
        "quest-complete",
        "quest-cancelled",
    ] {
        assert!(
            effect_kinds.contains(kind),
            "{kind} 효과가 시나리오에 한 번도 없음"
        );
    }
}
