//! 골든 테스트: 추적기 순수 함수를 기존 TW-Overlay(TS)와 같은 입력으로 돌려 결과를 비교한다.
//! 기대값: `tools/golden/gen-tracker-golden.js` → `fixtures/tracker_golden.json` (고정 시드 난수 시나리오)

use std::sync::LazyLock;

use serde_json::{Value, json};
use tw_core::trackers::digsite::{DigsiteBoard, DigsiteEvent};
use tw_core::trackers::efficiency::{EfficiencyMonitor, EfficiencyState, EfficiencyWarning};
use tw_core::trackers::essence::{exchange_count, update_warning};
use tw_core::trackers::reset_cycle::{ResetRule, cycle_end, cycle_start};
use tw_core::trackers::supply::{SupplyInstruction, SupplyRun};

static GOLDEN: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("fixtures/tracker_golden.json")).expect("golden JSON")
});

fn i(v: &Value) -> i64 {
    v.as_i64()
        .or_else(|| v.as_f64().map(|f| f as i64))
        .unwrap_or_else(|| panic!("정수가 아님: {v}"))
}

fn digsite_json(s: &DigsiteBoard) -> Value {
    json!({
        "isActive": s.is_active,
        "normalRewards": s.normal_rewards,
        "portalRewards": s.portal_rewards,
        "portalVisits": { "1": s.portal_visits[0], "2": s.portal_visits[1], "3": s.portal_visits[2], "4": s.portal_visits[3] },
        "alternateRewards": s.alternate_rewards,
        "startedAt": s.started_at,
        "expiresAt": s.expires_at,
    })
}

#[test]
fn digsite_matches_typescript() {
    let mut steps = 0;
    for run in GOLDEN["digsite"].as_array().unwrap() {
        let mut state = DigsiteBoard::default();
        for step in run.as_array().unwrap() {
            let e = &step["event"];
            let event = match e["type"].as_str().unwrap() {
                "entry" => DigsiteEvent::Entry,
                "normal-reward" => DigsiteEvent::NormalReward,
                "portal-visit" => DigsiteEvent::PortalVisit(i(&e["portal"]) as u8),
                "portal-reward" => DigsiteEvent::PortalReward,
                "alternate-reward" => DigsiteEvent::AlternateReward,
                "expire" => DigsiteEvent::Expire,
                other => panic!("{other}"),
            };
            state = state.apply(event, i(&step["now"]));
            assert_eq!(digsite_json(&state), step["state"], "단계 {steps}: {e}");
            steps += 1;
        }
    }
    assert!(steps >= 800);
}

#[test]
fn supply_matches_typescript() {
    for run in GOLDEN["supply"].as_array().unwrap() {
        let mut r = SupplyRun::default();
        for step in run.as_array().unwrap() {
            let e = &step["event"];
            let instruction = match e["phase"].as_str().unwrap() {
                "start" => SupplyInstruction::Start,
                "end" => SupplyInstruction::End,
                _ => SupplyInstruction::Order(
                    e["colors"]
                        .as_array()
                        .unwrap()
                        .iter()
                        .map(|c| c.as_str().unwrap().to_string())
                        .collect(),
                ),
            };
            let changed = r.observe(&instruction, i(&step["now"]));
            assert_eq!(changed, step["changed"].as_bool().unwrap(), "{e}");
            assert_eq!(
                json!({ "expiresAt": r.expires_at, "orderExpiresAt": r.order_expires_at, "colors": r.colors }),
                step["state"]
            );
        }
    }
}

#[test]
fn essence_matches_typescript() {
    for case in GOLDEN["essence"].as_array().unwrap() {
        let (current, amount) = (i(&case["current"]), i(&case["amount"]));
        let u = update_warning(current, amount);
        assert_eq!(
            json!({ "accumulatedXp": u.accumulated_xp, "exchangeCount": u.exchange_count, "shouldAlert": u.should_alert }),
            case["update"],
            "current={current} amount={amount}"
        );
        assert_eq!(exchange_count(amount), i(&case["exchangeCount"]));
    }
}

fn warning_json(w: &Option<EfficiencyWarning>) -> Value {
    match w {
        None => Value::Null,
        Some(w) => {
            json!({ "at": w.at, "average": w.average, "current": w.current, "dropPercent": w.drop_percent })
        }
    }
}

fn state_json(s: &EfficiencyState) -> Value {
    json!({
        "status": s.status.key(),
        "average": s.average,
        "sampleCount": s.sample_count,
        "warmupSeconds": s.warmup_seconds,
        "warning": warning_json(&s.warning),
    })
}

/// JSON 숫자를 f64로 맞춰 비교한다(정수·실수 표기 차이 무시).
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
fn efficiency_matches_typescript() {
    let mut alerts = 0;
    for run in GOLDEN["efficiency"].as_array().unwrap() {
        let mut m = EfficiencyMonitor::default();
        for (n, step) in run.as_array().unwrap().iter().enumerate() {
            let alert = m.observe(
                step["amount"].as_f64().unwrap(),
                i(&step["now"]),
                step["drop"].as_f64().unwrap(),
                step["minAmount"].as_f64().unwrap(),
            );
            alerts += usize::from(alert.is_some());
            assert_eq!(
                normalize(&warning_json(&alert)),
                normalize(&step["alert"]),
                "단계 {n} 경고"
            );
            let state = m.state(
                i(&step["stateAt"]),
                step["enabled"].as_bool().unwrap(),
                step["active"].as_bool().unwrap(),
            );
            assert_eq!(
                normalize(&state_json(&state)),
                normalize(&step["state"]),
                "단계 {n} 상태"
            );
        }
    }
    assert!(
        alerts > 0,
        "경고가 한 번도 나지 않은 시나리오는 의미가 없다"
    );
}

#[test]
fn reset_cycle_matches_typescript() {
    for case in GOLDEN["resetCycle"].as_array().unwrap() {
        let r = &case["rule"];
        let hour = i(&r["hour"]) as u32;
        let rule = if r["type"] == "daily" {
            ResetRule::Daily { hour }
        } else {
            ResetRule::Weekly {
                day_of_week: i(&r["dayOfWeek"]) as u32,
                hour,
            }
        };
        let at = i(&case["at"]);
        assert_eq!(cycle_start(rule, at), i(&case["start"]), "{r} at={at}");
        assert_eq!(cycle_end(rule, at), i(&case["end"]), "{r} at={at}");
    }
}
