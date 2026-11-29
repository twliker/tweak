//! 체크리스트의 순수 규칙 (기존 contentsChecker.ts의 내보낸 순수 함수들)과 JSON 도우미.

use serde_json::{Map, Value, json};

use super::{Character, obj_set};
use crate::js;
use crate::profiles::keys::{cycle_end, cycle_start};

/// JS에서 `undefined`가 된 키의 자리. 저장·비교 전에 [`materialize`]로 뺀다.
pub(crate) const UNDEF: &str = "\u{0}__undefined__";

pub(crate) const MAX_PENDING_SOURCE_EVENT_IDS: usize = 128;

pub(crate) fn is_undef(v: &Value) -> bool {
    matches!(v, Value::String(s) if s == UNDEF)
}

pub(crate) fn undef() -> Value {
    Value::String(UNDEF.into())
}

/// `undefined` 자리를 뺀 JSON (`JSON.stringify` 결과와 같은 값).
pub(crate) fn materialize(v: &Value) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(_, x)| !is_undef(x))
                .map(|(k, x)| (k.clone(), materialize(x)))
                .collect(),
        ),
        Value::Array(a) => Value::Array(
            a.iter()
                .map(|x| {
                    if is_undef(x) {
                        Value::Null
                    } else {
                        materialize(x)
                    }
                })
                .collect(),
        ),
        other => other.clone(),
    }
}

/// 값 (없거나 `undefined`면 `None`).
pub(crate) fn get<'a>(o: &'a Value, k: &str) -> Option<&'a Value> {
    o.get(k).filter(|v| !is_undef(v))
}

pub(crate) fn num(o: &Value, k: &str) -> Option<f64> {
    get(o, k).and_then(Value::as_f64)
}

pub(crate) fn truthy(v: Option<&Value>) -> bool {
    v.is_some_and(js::truthy)
}

pub(crate) fn is_true(o: &Value, k: &str) -> bool {
    get(o, k) == Some(&Value::Bool(true))
}

/// `obj.k = undefined` (키가 없으면 끝에 자리를 만든다).
pub(crate) fn set_undef(o: &mut Map<String, Value>, k: &str) {
    obj_set(o, k, undef());
}

pub(crate) fn item_id(item: &Value) -> String {
    match get(item, "id") {
        Some(Value::String(s)) => s.clone(),
        Some(other) => js::stringify(other),
        None => "undefined".into(),
    }
}

pub(crate) fn rule(item: &Value) -> Value {
    get(item, "resetRule").cloned().unwrap_or(Value::Null)
}

pub(crate) fn rule_type(item: &Value) -> String {
    get(item, "resetRule")
        .and_then(|r| get(r, "type"))
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

/// `item.maxCount || 1`
pub(crate) fn max_count(item: &Value) -> f64 {
    num(item, "maxCount")
        .filter(|n| *n != 0.0 && !n.is_nan())
        .unwrap_or(1.0)
}

/// `item.category || '기타'`
pub(crate) fn category_name(item: &Value) -> String {
    match get(item, "category") {
        Some(v) if js::truthy(v) => v
            .as_str()
            .map(String::from)
            .unwrap_or_else(|| js::stringify(v)),
        _ => "기타".into(),
    }
}

pub(crate) fn cs(rule: &Value, at: f64) -> f64 {
    cycle_start(rule, at).unwrap_or(f64::NAN)
}

pub(crate) fn ce(rule: &Value, at: f64) -> f64 {
    cycle_end(rule, at).unwrap_or(f64::NAN)
}

/// 기존 `getHomeworkResetCycleKey`.
pub(crate) fn reset_cycle_key(rule: &Value, at: f64) -> String {
    let kind = get(rule, "type").map_or("undefined".to_string(), |t| {
        t.as_str()
            .map(String::from)
            .unwrap_or_else(|| js::stringify(t))
    });
    format!("{kind}:{}", js::number_text(cs(rule, at)))
}

/// 직전 리셋 시점 기준 초기화 판정 (기존 `shouldReset`).
pub(crate) fn should_reset(rule: &Value, last: f64, now: f64) -> bool {
    last.trunc() < cs(rule, now.trunc())
}

/// 기존 `getStateCount`.
pub(crate) fn state_count(state: Option<&Value>, max: f64) -> f64 {
    let Some(s) = state else { return 0.0 };
    // `??`는 null도 없음으로 본다. 숫자가 아니면 0이다.
    let raw = match get(s, "currentCount").filter(|v| !v.is_null()) {
        Some(c) => c.as_f64().unwrap_or(f64::NAN),
        None => {
            if truthy(get(s, "isCompleted")) {
                max
            } else {
                0.0
            }
        }
    };
    let raw = if raw.is_finite() { raw.trunc() } else { 0.0 };
    raw.min(max).max(0.0)
}

pub(crate) fn completed_state(item: &mut Value) -> &mut Map<String, Value> {
    let o = item.as_object_mut().unwrap();
    if !o.get("completedState").is_some_and(Value::is_object) {
        obj_set(o, "completedState", json!({}));
    }
    o.get_mut("completedState")
        .unwrap()
        .as_object_mut()
        .unwrap()
}

pub(crate) fn state_of<'a>(item: &'a Value, character: &str) -> Option<&'a Value> {
    get(item, "completedState").and_then(|c| get(c, character))
}

fn is_state_in_current_cycle(state: Option<&Value>, rule: &Value, now: f64) -> bool {
    let Some(s) = state else { return false };
    let last = num(s, "lastCompletedAt");
    match last {
        Some(l) if l.is_finite() && l > 0.0 => !should_reset(rule, l, now),
        _ => false,
    }
}

/// 같은 정식 ID로 모인 레거시 상태 병합 (기존 `mergeHomeworkCompletedState`).
pub fn merge_homework_completed_state(
    existing: Option<&Value>,
    incoming: Option<&Value>,
    rule: &Value,
    max: f64,
    now: f64,
) -> Value {
    let safe_max = if max.is_nan() || max == 0.0 { 1.0 } else { max }
        .trunc()
        .max(1.0);
    let existing_current = is_state_in_current_cycle(existing, rule, now);
    let incoming_current = is_state_in_current_cycle(incoming, rule, now);
    let ts = |s: Option<&Value>| {
        s.and_then(|s| num(s, "lastCompletedAt"))
            .filter(|n| *n != 0.0 && !n.is_nan())
            .unwrap_or(0.0)
    };
    let (et, it) = (ts(existing), ts(incoming));
    let count = if existing_current != incoming_current {
        state_count(if existing_current { existing } else { incoming }, safe_max)
    } else if existing_current && incoming_current {
        state_count(existing, safe_max).max(state_count(incoming, safe_max))
    } else {
        state_count(if it > et { incoming } else { existing }, safe_max)
    };
    let last = et.max(it);
    let excluded = existing.is_some_and(|s| is_true(s, "isExcluded"))
        || incoming.is_some_and(|s| is_true(s, "isExcluded"));
    let mut out = Map::new();
    out.insert("isCompleted".into(), Value::Bool(count >= safe_max));
    out.insert("currentCount".into(), js::num(count));
    if last != 0.0 {
        out.insert("lastCompletedAt".into(), js::num(last));
    }
    if excluded {
        out.insert("isExcluded".into(), Value::Bool(true));
    }
    Value::Object(out)
}

/// 같은 숙제의 보류 감지를 순서대로 합친다. 같은 원본 ID는 그대로 둔다 (기존 `mergePendingHomeworkEvent`).
#[allow(clippy::too_many_arguments)]
pub fn merge_pending_homework_event(
    existing: Option<&Value>,
    id: &str,
    count: f64,
    is_increment: bool,
    timestamp: f64,
    source_event_id: Option<&str>,
    reset_cycle_key: Option<&str>,
) -> Value {
    let safe_count = if count.is_finite() {
        count.trunc().max(0.0)
    } else {
        0.0
    };
    let same = existing.filter(|e| {
        reset_cycle_key.is_none_or(str::is_empty)
            || get(e, "resetCycleKey").is_none_or(|k| !js::truthy(k))
            || get(e, "resetCycleKey").and_then(Value::as_str) == reset_cycle_key
    });
    let existing_ids: Vec<Value> = same
        .and_then(|e| get(e, "sourceEventIds"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if let Some(sid) = source_event_id.filter(|s| !s.is_empty())
        && existing_ids.iter().any(|v| v.as_str() == Some(sid))
    {
        return same.unwrap().clone();
    }
    let mut ids = existing_ids;
    if let Some(sid) = source_event_id.filter(|s| !s.is_empty()) {
        ids.push(Value::from(sid));
    }
    let ids: Vec<Value> = ids
        .into_iter()
        .rev()
        .take(MAX_PENDING_SOURCE_EVENT_IDS)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    let mut metadata = Map::new();
    if !ids.is_empty() {
        metadata.insert("sourceEventIds".into(), Value::Array(ids));
    }
    if let Some(k) = reset_cycle_key.filter(|k| !k.is_empty()) {
        metadata.insert("resetCycleKey".into(), Value::from(k));
    }
    let Some(prev) = same else {
        let mut out = Map::new();
        out.insert("id".into(), Value::from(id));
        out.insert("count".into(), js::num(safe_count));
        out.insert("isIncrement".into(), Value::Bool(is_increment));
        out.insert("timestamp".into(), js::num(timestamp));
        out.extend(metadata);
        return Value::Object(out);
    };
    let mut out = prev.as_object().cloned().unwrap_or_default();
    obj_set(&mut out, "id", Value::from(id));
    if !is_increment {
        obj_set(&mut out, "count", js::num(safe_count));
        obj_set(&mut out, "isIncrement", Value::Bool(false));
    } else {
        let prev_count = num(prev, "count").unwrap_or(f64::NAN);
        let base = if prev_count.is_nan() {
            f64::NAN
        } else {
            prev_count.max(0.0)
        };
        obj_set(&mut out, "count", js::num(base + safe_count));
        let inc = get(prev, "isIncrement").cloned().unwrap_or_else(undef);
        obj_set(&mut out, "isIncrement", inc);
    }
    obj_set(&mut out, "timestamp", js::num(timestamp));
    for (k, v) in metadata {
        obj_set(&mut out, &k, v);
    }
    Value::Object(out)
}

/// 기존 `resolvePendingHomeworkCount`.
pub fn resolve_pending_homework_count(current: f64, pending: &Value, max: f64) -> f64 {
    let count = num(pending, "count").unwrap_or(f64::NAN);
    let target = if truthy(get(pending, "isIncrement")) {
        current + count
    } else {
        count
    };
    target.min(max).max(0.0)
}

/// 보류 숙제를 반영할 수 있는 미완료 캐릭터 (기존 `getPendingHomeworkCandidateIds`).
pub fn pending_candidate_ids(
    presets: &[Character],
    items: &[Value],
    pending: &[Value],
) -> Vec<String> {
    presets
        .iter()
        .filter(|c| {
            pending.iter().any(|p| {
                let pid = get(p, "id").and_then(Value::as_str).unwrap_or("");
                let Some(item) = items.iter().find(|i| item_id(i) == pid) else {
                    return false;
                };
                let state = state_of(item, &c.id);
                let max = max_count(item);
                !state.is_some_and(|s| truthy(get(s, "isExcluded")))
                    && !state.is_some_and(|s| truthy(get(s, "isCompleted")))
                    && state_count(state, max) < max
            })
        })
        .map(|c| c.id.clone())
        .collect()
}

/// 기존 `shouldAutoAssignSinglePendingCandidate`.
pub fn should_auto_assign_single_candidate(setting: Option<bool>, candidates: &[String]) -> bool {
    setting != Some(false) && candidates.len() == 1
}

/// 보류 감지 뒤 그 숙제의 리셋 경계를 지났는지 (기존 `isPendingHomeworkExpired`).
pub fn is_pending_homework_expired(pending: &Value, rule: &Value, now: f64) -> bool {
    match num(pending, "timestamp") {
        Some(t) if t.is_finite() && t > 0.0 => should_reset(rule, t, now),
        _ => true,
    }
}

/// 지금 뒤 가장 먼저 오는 리셋 경계 (기존 `getNextHomeworkResetAt`).
pub fn get_next_homework_reset_at(items: &[Value], now: f64) -> Option<f64> {
    let mut next: Option<f64> = None;
    for item in items {
        let mut candidate = ce(&rule(item), now);
        if let Some(Value::Object(states)) = get(item, "completedState") {
            for state in states.values().filter(|s| !is_undef(s)) {
                if let Some(e) = num(state, "progressExpiresAt")
                    && e > now
                {
                    candidate = if candidate.is_nan() {
                        f64::NAN
                    } else {
                        candidate.min(e)
                    };
                }
            }
        }
        if next.is_none_or(|n| candidate < n) {
            next = Some(candidate);
        }
    }
    next
}

/// 초기화된 상태 하나.
#[derive(Clone, Debug, PartialEq)]
pub struct ResetEntry {
    pub item_name: Value,
    pub character_id: String,
    pub reset_type: String,
}

/// 지난 주기의 완료 상태를 지금 주기로 정규화한다 (기존 `resetExpiredHomeworkItems`).
pub fn reset_expired_homework_items(source: &[Value], now: f64) -> (Vec<Value>, Vec<ResetEntry>) {
    let mut items = source.to_vec();
    let mut entries = Vec::new();
    for item in &mut items {
        let r = rule(item);
        let kind = rule_type(item);
        let name = get(item, "name").cloned().unwrap_or(Value::Null);
        let Some(Value::Object(states)) = item.get_mut("completedState") else {
            continue;
        };
        for (character, state) in states.iter_mut() {
            let Value::Object(s) = state else { continue };
            let sv = Value::Object(s.clone());
            let active = truthy(get(&sv, "isCompleted"))
                || num(&sv, "currentCount").is_some_and(|c| c > 0.0)
                || truthy(get(&sv, "lastCompletedAt"));
            if !active {
                continue;
            }
            let last = if truthy(get(&sv, "lastCompletedAt")) {
                num(&sv, "lastCompletedAt").unwrap_or(f64::NAN)
            } else {
                0.0
            };
            // JS 비교에서 null은 0이다.
            let expired_at = get(&sv, "progressExpiresAt").map(|v| {
                if v.is_null() {
                    0.0
                } else {
                    v.as_f64().unwrap_or(f64::NAN)
                }
            });
            if !should_reset(&r, last, now) && !expired_at.is_some_and(|e| e <= now) {
                continue;
            }
            obj_set(s, "isCompleted", Value::Bool(false));
            set_undef(s, "lastCompletedAt");
            s.shift_remove("progressExpiresAt");
            obj_set(s, "currentCount", Value::from(0));
            entries.push(ResetEntry {
                item_name: name.clone(),
                character_id: character.clone(),
                reset_type: kind.clone(),
            });
        }
    }
    (items, entries)
}

/// 일지에 보일 완료/전체 (기존 `calculateDiaryHomeworkStats`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct DiaryHomeworkStats {
    pub daily_done: i64,
    pub daily_total: i64,
    pub weekly_done: i64,
    pub weekly_total: i64,
}

pub fn calculate_diary_homework_stats(
    items: &[Value],
    presets: &[Character],
) -> DiaryHomeworkStats {
    let mut s = DiaryHomeworkStats::default();
    for c in presets {
        for item in items {
            let state = state_of(item, &c.id);
            if get(item, "isVisible") == Some(&Value::Bool(false))
                || state.is_some_and(|st| truthy(get(st, "isExcluded")))
            {
                continue;
            }
            let done = state.is_some_and(|st| truthy(get(st, "isCompleted")));
            match rule_type(item).as_str() {
                "daily" => {
                    s.daily_total += 1;
                    s.daily_done += i64::from(done);
                }
                "weekly" => {
                    s.weekly_total += 1;
                    s.weekly_done += i64::from(done);
                }
                _ => {}
            }
        }
    }
    s
}

/// 상태에 진행 시각과 만료 시각을 찍는다 (기존 `stampHomeworkProgress`).
pub(crate) fn stamp_progress(state: &mut Map<String, Value>, rule: &Value, completed_at: f64) {
    obj_set(state, "lastCompletedAt", js::num(completed_at));
    obj_set(state, "progressExpiresAt", js::num(ce(rule, completed_at)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pending_merge_keeps_absolute_then_adds() {
        let first =
            merge_pending_homework_event(None, "a", 3.0, false, 10.0, Some("e1"), Some("daily:0"));
        let second = merge_pending_homework_event(
            Some(&first),
            "a",
            2.0,
            true,
            20.0,
            Some("e2"),
            Some("daily:0"),
        );
        assert_eq!(
            js::stringify(&second),
            r#"{"id":"a","count":5,"isIncrement":false,"timestamp":20,"sourceEventIds":["e1","e2"],"resetCycleKey":"daily:0"}"#
        );
        let same = merge_pending_homework_event(
            Some(&second),
            "a",
            9.0,
            true,
            30.0,
            Some("e2"),
            Some("daily:0"),
        );
        assert_eq!(same, second);
    }

    #[test]
    fn undefined_slot_is_kept_and_dropped_on_save() {
        let mut s = json!({"isCompleted": true, "lastCompletedAt": 5, "currentCount": 1})
            .as_object()
            .unwrap()
            .clone();
        set_undef(&mut s, "lastCompletedAt");
        obj_set(&mut s, "currentCount", Value::from(0));
        assert_eq!(
            js::stringify(&materialize(&Value::Object(s.clone()))),
            r#"{"isCompleted":true,"currentCount":0}"#
        );
        obj_set(&mut s, "lastCompletedAt", Value::from(9));
        assert_eq!(
            js::stringify(&materialize(&Value::Object(s))),
            r#"{"isCompleted":true,"lastCompletedAt":9,"currentCount":0}"#
        );
    }
}
