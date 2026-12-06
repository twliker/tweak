//! HUD 상태의 저장 모양 (기존 `RuntimeSnapshot`의 각 부분과 같은 JSON).

use serde_json::{Map, Value, json};
use tw_core::trackers::abandoned::{AbandonedSnapshot, AbandonedState, OrderedMap, RegionDetail};
use tw_core::trackers::buff_timer::ActiveBuff;
use tw_core::trackers::digsite::DigsiteBoard;
use tw_core::trackers::supply::SupplyRun;
use tw_core::trackers::xp_session::{QuestType, XpQuestSnapshot, XpSnapshot};

use crate::checklist::DetectedHomework;

fn int(v: &Value, key: &str) -> i64 {
    opt_int(v, key).unwrap_or(0)
}

fn opt_int(v: &Value, key: &str) -> Option<i64> {
    v.get(key)?
        .as_f64()
        .filter(|f| f.is_finite())
        .map(|f| f as i64)
}

fn flag(v: &Value, key: &str) -> bool {
    v.get(key).is_some_and(crate::js::truthy)
}

fn text(v: &Value, key: &str) -> String {
    v.get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

fn object<'v>(v: &'v Value, key: &str) -> Option<&'v Value> {
    v.get(key).filter(|o| o.is_object())
}

fn ints(v: Option<&Value>) -> Vec<i64> {
    v.and_then(Value::as_array)
        .map(|l| l.iter().map(|n| n.as_f64().unwrap_or(0.0) as i64).collect())
        .unwrap_or_default()
}

pub fn xp_json(s: &XpSnapshot) -> Value {
    json!({
        "version": 1,
        "total": s.total,
        "huntingXp": s.hunting_xp,
        "measuredXp": s.measured_xp,
        "kills": s.kills,
        "elapsedMs": s.elapsed_ms,
        "active": s.active,
        "autoPaused": s.auto_paused,
        "history": s.history,
        "currentMinute": s.current_minute,
        "minuteIndex": s.minute_index,
        "warningXp": s.warning_xp,
        "essences": s.essences,
        "quest": s.quest.map(|q| json!({
            "type": q.kind.key(),
            "startKills": q.start_kills,
            "startTime": q.start_time,
        })),
    })
}

pub fn xp_from(v: &Value) -> XpSnapshot {
    XpSnapshot {
        total: int(v, "total"),
        hunting_xp: opt_int(v, "huntingXp"),
        measured_xp: opt_int(v, "measuredXp"),
        kills: int(v, "kills"),
        elapsed_ms: int(v, "elapsedMs"),
        active: flag(v, "active"),
        auto_paused: flag(v, "autoPaused"),
        history: ints(v.get("history")),
        current_minute: int(v, "currentMinute"),
        minute_index: int(v, "minuteIndex"),
        warning_xp: int(v, "warningXp"),
        essences: int(v, "essences"),
        quest: object(v, "quest").and_then(|q| {
            Some(XpQuestSnapshot {
                kind: QuestType::from_key(q.get("type")?.as_str()?)?,
                start_kills: int(q, "startKills"),
                start_time: int(q, "startTime"),
            })
        }),
    }
}

pub fn buffs_json(list: &[ActiveBuff]) -> Value {
    list.iter()
        .map(|b| {
            json!({
                "buffId": b.buff_id,
                "name": b.name,
                "durationMs": b.duration_ms,
                "startTime": b.start_time,
                "usedBy": b.used_by,
                "warnedAt": b.warned,
            })
        })
        .collect()
}

pub fn buffs_from(v: &Value) -> Vec<ActiveBuff> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter(|b| b.is_object())
        .map(|b| ActiveBuff {
            buff_id: text(b, "buffId"),
            name: text(b, "name"),
            duration_ms: int(b, "durationMs"),
            start_time: int(b, "startTime"),
            used_by: text(b, "usedBy"),
            warned: ints(b.get("warnedAt")),
        })
        .collect()
}

fn counts_json(m: &OrderedMap<i64>) -> Value {
    Value::Object(m.0.iter().map(|(k, n)| (k.clone(), json!(n))).collect())
}

fn counts_from(v: &Value, key: &str) -> OrderedMap<i64> {
    OrderedMap(
        object(v, key)
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .map(|(k, n)| (k.clone(), n.as_f64().unwrap_or(0.0) as i64))
            .collect(),
    )
}

/// 화면에도 보내는 어벤던로드 상태.
pub fn abandoned_state_json(s: &AbandonedState) -> Value {
    let details: Map<String, Value> = s
        .region_details
        .0
        .iter()
        .map(|(k, d)| {
            let detail = json!({
                "count": d.count,
                "totalFee": d.total_fee,
                "stoneGains": counts_json(&d.stone_gains),
                "stoneLosses": counts_json(&d.stone_losses),
                "nuEncounters": d.nu_encounters,
            });
            (k.clone(), detail)
        })
        .collect();
    let mut out = json!({
        "regions": counts_json(&s.regions),
        "profit": s.profit,
        "isActive": s.is_active,
        "isEnabled": s.is_enabled,
        "stoneGains": counts_json(&s.stone_gains),
        "stoneLosses": counts_json(&s.stone_losses),
        "totalFee": s.total_fee,
        "unassignedFee": s.unassigned_fee,
        "currentRegion": s.current_region,
        "regionDetails": details,
        "nuEncounters": s.nu_encounters,
    });
    if let Some(t) = s.last_nu_broadcast_time {
        out["lastNuBroadcastTime"] = json!(t);
    }
    if let Some(t) = &s.last_nu_broadcast_text {
        out["lastNuBroadcastText"] = json!(t);
    }
    out
}

/// 화면에 보낸 어벤던로드 상태를 다시 읽는다 (골든 비교에도 쓴다).
pub fn abandoned_state_from(v: &Value) -> AbandonedState {
    AbandonedState {
        regions: counts_from(v, "regions"),
        profit: int(v, "profit"),
        is_active: flag(v, "isActive"),
        is_enabled: flag(v, "isEnabled"),
        stone_gains: counts_from(v, "stoneGains"),
        stone_losses: counts_from(v, "stoneLosses"),
        total_fee: int(v, "totalFee"),
        unassigned_fee: int(v, "unassignedFee"),
        current_region: text(v, "currentRegion"),
        nu_encounters: int(v, "nuEncounters"),
        region_details: OrderedMap(
            object(v, "regionDetails")
                .and_then(Value::as_object)
                .into_iter()
                .flatten()
                .map(|(k, d)| {
                    let detail = RegionDetail {
                        count: int(d, "count"),
                        total_fee: int(d, "totalFee"),
                        stone_gains: counts_from(d, "stoneGains"),
                        stone_losses: counts_from(d, "stoneLosses"),
                        nu_encounters: int(d, "nuEncounters"),
                    };
                    (k.clone(), detail)
                })
                .collect(),
        ),
        last_nu_broadcast_time: opt_int(v, "lastNuBroadcastTime"),
        last_nu_broadcast_text: v
            .get("lastNuBroadcastText")
            .and_then(Value::as_str)
            .map(String::from),
    }
}

pub fn abandoned_json(s: &AbandonedSnapshot) -> Value {
    json!({
        "cycleStart": s.cycle_start,
        "state": abandoned_state_json(&s.state),
        "suppressed": s.suppressed,
        "pendingFee": s.pending_fee.map(|(amount, at)| json!({"amount": amount, "detectedAt": at})),
        "lastRegion": s.last_region,
        "lastEntryTime": s.last_entry_time,
        "hideDeadline": s.hide_deadline,
    })
}

pub fn abandoned_from(v: &Value) -> AbandonedSnapshot {
    AbandonedSnapshot {
        cycle_start: opt_int(v, "cycleStart"),
        state: abandoned_state_from(v.get("state").unwrap_or(&Value::Null)),
        suppressed: flag(v, "suppressed"),
        pending_fee: object(v, "pendingFee").map(|p| (int(p, "amount"), int(p, "detectedAt"))),
        last_region: v
            .get("lastRegion")
            .and_then(Value::as_str)
            .map(String::from),
        last_entry_time: int(v, "lastEntryTime"),
        hide_deadline: int(v, "hideDeadline"),
    }
}

pub fn digsite_json(b: &DigsiteBoard) -> Value {
    let visits: Map<String, Value> = b
        .portal_visits
        .iter()
        .enumerate()
        .map(|(i, v)| ((i + 1).to_string(), json!(v)))
        .collect();
    json!({
        "isActive": b.is_active,
        "normalRewards": b.normal_rewards,
        "portalRewards": b.portal_rewards,
        "portalVisits": visits,
        "alternateRewards": b.alternate_rewards,
        "startedAt": b.started_at,
        "expiresAt": b.expires_at,
    })
}

pub fn digsite_from(v: &Value) -> DigsiteBoard {
    let visits = v.get("portalVisits").unwrap_or(&Value::Null);
    DigsiteBoard {
        is_active: flag(v, "isActive"),
        normal_rewards: int(v, "normalRewards") as u32,
        portal_rewards: int(v, "portalRewards") as u32,
        portal_visits: std::array::from_fn(|i| flag(visits, &(i + 1).to_string())),
        alternate_rewards: int(v, "alternateRewards") as u32,
        started_at: opt_int(v, "startedAt"),
        expires_at: opt_int(v, "expiresAt"),
    }
}

pub fn supply_json(s: &SupplyRun) -> Value {
    json!({"expiresAt": s.expires_at, "orderExpiresAt": s.order_expires_at, "colors": s.colors})
}

pub fn supply_from(v: &Value) -> SupplyRun {
    SupplyRun {
        expires_at: int(v, "expiresAt"),
        order_expires_at: int(v, "orderExpiresAt"),
        colors: v
            .get("colors")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(String::from)
            .collect(),
    }
}

pub fn detected_json(d: Option<&DetectedHomework>) -> Value {
    d.map_or(Value::Null, |d| {
        json!({"id": d.id, "count": crate::js::num(d.count), "timestamp": crate::js::num(d.timestamp)})
    })
}

pub fn detected_from(v: &Value) -> Option<DetectedHomework> {
    Some(DetectedHomework {
        id: v.get("id")?.as_str()?.to_string(),
        count: v.get("count")?.as_f64()?,
        timestamp: v.get("timestamp")?.as_f64()?,
    })
}
