//! 동기화 셀·파일 검증 (기존 `profileSyncModel.ts`의 `validPortableSetting`·`syncCellStatus`·`validateSyncCell`·
//! `validateProfileSyncEnvelope`, 그리고 동기화 설정 키에 해당하는 `config.ts`의 `sanitizeExternalConfigPatch` 규칙).
//!
//! - 모르는 범위·설정·필드는 `Unknown`으로 건너뛴다. 새 버전 PC가 키를 더해도 그 PC의 파일 전체를 버리지 않는다.
//! - 아는 키의 잘못된 값과 손상된 구조는 `Invalid`로 거부한다. 받은 파일은 통째로 보류하고, 이 PC의 셀은 그 셀만 전송에서 뺀다.

use std::collections::HashSet;

use serde_json::{Map, Value};
use unicode_normalization::UnicodeNormalization;

use super::keys::{
    PROFILE_SETTING_KEYS, is_profile_server, is_profile_tool_key, is_shared_sync_key,
    is_syncable_tool_value, portable_setting, valid_profile_name,
};
use crate::js;

pub const MAX_FILE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_DECODED_BYTES: usize = 64 * 1024 * 1024;
pub const MAX_CELLS: usize = 400_000;
const EXTERNAL_PATCH_MAX_BYTES: usize = 2 * 1024 * 1024;
const BLOCKED: [&str; 3] = ["__proto__", "prototype", "constructor"];
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellStatus {
    Valid,
    Unknown,
    Invalid,
}

fn check(ok: bool) -> CellStatus {
    if ok {
        CellStatus::Valid
    } else {
        CellStatus::Invalid
    }
}

fn safe_integer(v: &Value) -> Option<f64> {
    v.as_f64()
        .filter(|f| f.fract() == 0.0 && f.abs() <= MAX_SAFE)
}

fn is_integer(v: &Value) -> bool {
    v.as_f64()
        .is_some_and(|f| f.is_finite() && f.fract() == 0.0)
}

/// 기존 설정 기본값의 형식 (동기화 설정 키만).
fn default_kind(k: &str) -> &'static str {
    match k {
        "userServer"
        | "xpAutoPauseSeconds"
        | "xpEfficiencyDropPercent"
        | "xpEfficiencyMinAmount"
        | "huntingExpKillsPerHour"
        | "abandonedAutoHideMinutes" => "number",
        "lootKeywords"
        | "buffTimerWarnSeconds"
        | "huntingExpDopings"
        | "huntingExpGrounds"
        | "fieldBossNotifyOffsets"
        | "bossEntryCountdownBosses"
        | "tradeKeywords"
        | "wordAlarmKeywords"
        | "shoutKeywords"
        | "nicknameNotes"
        | "discordKeywords"
        | "discordRules" => "array",
        "buffTimerBuffs" | "fieldBossSettings" => "object",
        "huntingExpSelectedGroundId" | "pinnedNoteText" | "tradeServer" => "string",
        "customAlerts" | "galleryKeywords" => "undefined",
        _ => "boolean",
    }
}

fn number_range(k: &str) -> Option<(f64, f64)> {
    Some(match k {
        "xpAutoPauseSeconds" => (30.0, 300.0),
        "xpEfficiencyDropPercent" => (10.0, 50.0),
        "xpEfficiencyMinAmount" => (0.0, 100_000_000.0),
        "abandonedAutoHideMinutes" => (0.0, 1_440.0),
        "huntingExpKillsPerHour" => (0.0, 10_000_000.0),
        _ => return None,
    })
}

fn safe_json(v: &Value, depth: usize) -> bool {
    if depth > 10 {
        return false;
    }
    match v {
        Value::Null | Value::Bool(_) => true,
        Value::Number(n) => n.as_f64().is_some_and(f64::is_finite),
        Value::String(s) => js::length(s) <= 20_000,
        Value::Array(a) => a.len() <= 5_000 && a.iter().all(|c| safe_json(c, depth + 1)),
        Value::Object(m) => {
            m.len() <= 2_000
                && m.iter().all(|(k, c)| {
                    !BLOCKED.contains(&k.as_str())
                        && js::length(k) <= 200
                        && safe_json(c, depth + 1)
                })
        }
    }
}

fn js_typeof(v: &Value) -> &'static str {
    match v {
        Value::Null | Value::Array(_) | Value::Object(_) => "object",
        Value::Bool(_) => "boolean",
        Value::Number(_) => "number",
        Value::String(_) => "string",
    }
}

fn nickname_key(s: &str) -> String {
    js::trim(&s.nfc().collect::<String>()).to_lowercase()
}

fn is_nickname_notes(v: &Value) -> bool {
    let Value::Array(a) = v else { return false };
    if a.len() > 1000 {
        return false;
    }
    let mut keys = HashSet::new();
    a.iter().all(|note| {
        let Value::Object(n) = note else { return false };
        let server = n.get("server").and_then(Value::as_f64);
        if !matches!(server, Some(s) if s == 7.0 || s == 16.0) {
            return false;
        }
        let (Some(Value::String(nick)), Some(Value::String(text))) =
            (n.get("nickname"), n.get("note"))
        else {
            return false;
        };
        if js::trim(nick).is_empty()
            || js::length(nick) > 40
            || js::trim(text).is_empty()
            || js::length(text) > 200
        {
            return false;
        }
        keys.insert(format!(
            "{}:{}",
            js::number_text(server.unwrap()),
            nickname_key(nick)
        ))
    })
}

/// `sanitizeExternalConfigPatch({[k]: value})`가 받아 주는지 (동기화 설정 키만).
fn sanitize_ok(k: &str, value: &Value) -> bool {
    let mut patch = Map::new();
    patch.insert(k.to_string(), value.clone());
    let patch = Value::Object(patch);
    if !safe_json(&patch, 0) || js::stringify(&patch).len() > EXTERNAL_PATCH_MAX_BYTES {
        return false;
    }
    match default_kind(k) {
        "array" if !value.is_array() => return false,
        "object" if !value.is_object() => return false,
        kind @ ("number" | "string" | "boolean") if js_typeof(value) != kind => return false,
        "undefined" if !value.is_array() => return false,
        _ => {}
    }
    match k {
        "nicknameNotes" if !is_nickname_notes(value) => return false,
        "pinnedNoteText" if !value.as_str().is_some_and(|s| js::length(s) <= 1000) => return false,
        "buffTimerWarnSeconds" => {
            let ok = value.as_array().is_some_and(|a| {
                a.len() <= 100
                    && a.iter().all(|v| {
                        is_integer(v) && v.as_f64().is_some_and(|n| (0.0..=86_400.0).contains(&n))
                    })
            });
            if !ok {
                return false;
            }
        }
        "galleryKeywords" => {
            let ok = value.as_array().is_some_and(|a| {
                a.len() <= 2_000
                    && a.iter()
                        .all(|v| v.as_str().is_some_and(|s| js::length(s) <= 500))
            });
            if !ok {
                return false;
            }
        }
        "bossEntryCountdownBosses" => {
            let ok = value.as_array().is_some_and(|a| {
                let unique: HashSet<String> = a.iter().map(js::stringify).collect();
                a.len() <= 2
                    && unique.len() == a.len()
                    && a.iter()
                        .all(|v| matches!(v.as_str(), Some("혼란한 대지" | "파멸의 기원")))
            });
            if !ok {
                return false;
            }
        }
        _ => {}
    }
    if let Some((lo, hi)) = number_range(k)
        && !value
            .as_f64()
            .is_some_and(|n| n.is_finite() && n >= lo && n <= hi)
    {
        return false;
    }
    true
}

/// 동기화로 받은 설정 값이 올바른지 (기존 `validPortableSetting`).
pub fn valid_portable_setting(field: &str, value: &Value) -> bool {
    if value.is_null() {
        return true;
    }
    if !js::equal(value, &portable_setting(field, value)) || !sanitize_ok(field, value) {
        return false;
    }
    let object = |v: &Value| v.is_object();
    let number = |v: &Value| v.as_f64().is_some_and(f64::is_finite);
    let string = |v: Option<&Value>| v.is_some_and(Value::is_string);
    let every = |check: &dyn Fn(&Map<String, Value>) -> bool| {
        value
            .as_array()
            .is_some_and(|a| a.iter().all(|v| v.as_object().is_some_and(check)))
    };
    let boolean = |v: Option<&Value>| v.is_some_and(Value::is_boolean);
    match field {
        "lootKeywords" | "tradeKeywords" | "wordAlarmKeywords" | "shoutKeywords"
        | "galleryKeywords" | "discordKeywords" => value
            .as_array()
            .is_some_and(|a| a.iter().all(Value::is_string)),
        "buffTimerBuffs" => value
            .as_object()
            .is_some_and(|m| m.values().all(Value::is_boolean)),
        "fieldBossNotifyOffsets" => value.as_array().is_some_and(|a| {
            a.iter()
                .all(|v| number(v) && v.as_f64().is_some_and(|n| (0.0..=1440.0).contains(&n)))
        }),
        "fieldBossSettings" => value.as_object().is_some_and(|m| {
            m.values()
                .all(|v| object(v) && string(v.get("name")) && boolean(v.get("enabled")))
        }),
        "customAlerts" => every(&|v| {
            let offsets_ok = v.get("offsets").and_then(Value::as_array).is_some_and(|o| {
                o.iter()
                    .all(|n| number(n) && n.as_f64().is_some_and(|x| (0.0..=1440.0).contains(&x)))
            });
            let kind = v.get("type").and_then(Value::as_str);
            let timing_ok = match kind {
                Some("daily") => v.get("time").and_then(Value::as_str).is_some_and(|t| {
                    let b = t.as_bytes();
                    t.is_ascii()
                        && b.len() == 5
                        && b[2] == b':'
                        && t[..2].parse::<u32>().is_ok_and(|h| h < 24)
                        && b[..2].iter().all(u8::is_ascii_digit)
                        && t[3..].parse::<u32>().is_ok_and(|m| m < 60)
                        && b[3..].iter().all(u8::is_ascii_digit)
                }),
                _ => v.get("minute").is_some_and(|m| {
                    is_integer(m) && m.as_f64().is_some_and(|n| (0.0..60.0).contains(&n))
                }),
            };
            string(v.get("id"))
                && boolean(v.get("enabled"))
                && matches!(kind, Some("daily" | "hourly"))
                && string(v.get("message"))
                && offsets_ok
                && timing_ok
        }),
        "huntingExpDopings" => every(&|v| {
            string(v.get("id"))
                && string(v.get("name"))
                && v.get("percent").is_some_and(number)
                && string(v.get("duration"))
                && boolean(v.get("enabled"))
                && (v.get("note").is_none() || string(v.get("note")))
        }),
        "huntingExpGrounds" => every(&|v| {
            string(v.get("id"))
                && string(v.get("name"))
                && v.get("baseXp")
                    .is_some_and(|b| number(b) && b.as_f64().is_some_and(|x| x >= 0.0))
        }),
        "discordRules" => every(&|v| {
            string(v.get("keyword"))
                && ["targetNormal", "targetClub", "targetShout"]
                    .iter()
                    .all(|k| boolean(v.get(*k)))
                && (v.get("targetSender").is_none() || string(v.get("targetSender")))
        }),
        _ => true,
    }
}

const HOMEWORK_SYNC_FIELDS: [&str; 13] = [
    "name",
    "category",
    "autoDescription",
    "autoType",
    "deleted",
    "excluded",
    "isVisible",
    "isCustom",
    "auto",
    "position",
    "maxCount",
    "resetRule",
    "progress",
];

fn valid_sync_id(s: &str, max: usize) -> bool {
    !s.is_empty()
        && s.len() <= max
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b':' | b'_' | b'-'))
        && !BLOCKED.contains(&s)
}

/// 셀 키와 값 (기존 `syncCellStatus`).
pub fn cell_status(k: &str, value: &Value) -> CellStatus {
    let Ok(Value::Array(raw)) = serde_json::from_str::<Value>(k) else {
        return CellStatus::Invalid;
    };
    let mut p = Vec::with_capacity(raw.len());
    for v in &raw {
        let Value::String(s) = v else {
            return CellStatus::Invalid;
        };
        if s.is_empty() || js::length(s) > 200 || BLOCKED.contains(&s.as_str()) {
            return CellStatus::Invalid;
        }
        p.push(s.as_str());
    }
    if p.is_empty() {
        return CellStatus::Invalid;
    }
    if p[0] == "shared" {
        return if p.len() == 2 && is_shared_sync_key(p[1]) {
            check(valid_portable_setting(p[1], value))
        } else {
            CellStatus::Unknown
        };
    }
    if !["setting", "profile", "tool", "homework"].contains(&p[0]) {
        return CellStatus::Unknown;
    }
    if !p.get(1).is_some_and(|id| valid_sync_id(id, 128)) {
        return CellStatus::Invalid;
    }
    match p[0] {
        "setting" => {
            if p.len() == 3 && PROFILE_SETTING_KEYS.contains(&p[2]) {
                check(
                    value.is_null()
                        || if p[2] == "userServer" {
                            is_profile_server(value)
                        } else {
                            valid_portable_setting(p[2], value)
                        },
                )
            } else {
                CellStatus::Unknown
            }
        }
        "profile" => {
            if p.len() != 3 {
                return CellStatus::Unknown;
            }
            match p[2] {
                "name" => check(value.as_str().is_some_and(valid_profile_name) || value.is_null()),
                "created" => check(safe_integer(value).is_some_and(|n| n >= 0.0)),
                "deleted" => check(value.is_boolean()),
                _ => CellStatus::Unknown,
            }
        }
        "tool" => {
            if p.len() == 3 && is_profile_tool_key(p[2]) {
                check(value.is_null() || value.as_str().is_some_and(is_syncable_tool_value))
            } else {
                CellStatus::Unknown
            }
        }
        _ => {
            if p.len() != 4 || !HOMEWORK_SYNC_FIELDS.contains(&p[3]) {
                return CellStatus::Unknown;
            }
            if value.is_null() {
                return CellStatus::Valid;
            }
            match p[3] {
                "name" | "category" | "autoDescription" => {
                    check(value.as_str().is_some_and(|s| js::length(s) <= 4000))
                }
                "autoType" => check(value.as_str() == Some("semi")),
                "deleted" | "excluded" | "isVisible" | "isCustom" | "auto" => {
                    check(value.is_boolean())
                }
                "position" => {
                    check(safe_integer(value).is_some_and(|n| (0.0..100_000.0).contains(&n)))
                }
                "maxCount" => {
                    check(safe_integer(value).is_some_and(|n| (1.0..=1_000_000.0).contains(&n)))
                }
                "resetRule" => {
                    let Value::Object(r) = value else {
                        return CellStatus::Invalid;
                    };
                    let int_in = |v: Option<&Value>, lo: f64, hi: f64| {
                        v.is_none_or(|v| {
                            is_integer(v) && v.as_f64().is_some_and(|n| n >= lo && n <= hi)
                        })
                    };
                    check(
                        r.keys()
                            .all(|k| ["type", "hour", "dayOfWeek"].contains(&k.as_str()))
                            && matches!(r.get("type").map(js_string), Some(t) if t == "daily" || t == "weekly")
                            && int_in(r.get("hour"), 0.0, 23.0)
                            && int_in(r.get("dayOfWeek"), 0.0, 6.0),
                    )
                }
                _ => {
                    let Value::Object(v) = value else {
                        return CellStatus::Invalid;
                    };
                    let state_ok = v.get("state").and_then(Value::as_object).is_some_and(|s| {
                        s.iter().all(|(k, n)| match k.as_str() {
                            "isCompleted" => n.is_boolean(),
                            "currentCount" | "lastCompletedAt" => {
                                safe_integer(n).is_some_and(|x| x >= 0.0)
                            }
                            _ => false,
                        })
                    });
                    check(
                        v.len() == 2 && v.get("cycle").and_then(safe_integer).is_some() && state_ok,
                    )
                }
            }
        }
    }
}

/// JS `String(v)`
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        other => js::stringify(other),
    }
}

/// 셀 하나의 변경 정보와 키·값 (기존 `validateSyncCell`).
pub fn validate_cell(k: &str, c: &Value, device: &str, sequence: f64) -> CellStatus {
    let Value::Object(cell) = c else {
        return CellStatus::Invalid;
    };
    let seq = cell.get("sequence").and_then(safe_integer);
    let context = cell.get("context").and_then(Value::as_object);
    let clock = cell.get("clock").and_then(Value::as_object);
    let ok = cell.get("device").and_then(Value::as_str) == Some(device)
        && seq.is_some_and(|s| s >= 1.0 && s <= sequence)
        && context.is_some_and(|ctx| {
            ctx.len() <= 1000
                && ctx.iter().all(|(d, n)| {
                    valid_sync_id(d, 200)
                        && safe_integer(n)
                            .is_some_and(|x| x >= 0.0 && !(d == device && Some(x) >= seq))
                })
        })
        && clock.is_some_and(|cl| {
            let source = cl.get("source").and_then(Value::as_str);
            let unc = cl.get("uncertaintyMs");
            cl.get("utcMs")
                .and_then(safe_integer)
                .is_some_and(|u| u >= 0.0)
                && matches!(source, Some("internet" | "unverified"))
                && if source == Some("internet") {
                    unc.and_then(Value::as_f64)
                        .is_some_and(|u| u.is_finite() && u >= 0.0)
                } else {
                    unc == Some(&Value::Null)
                }
        })
        && cell
            .keys()
            .all(|f| ["device", "sequence", "context", "clock", "value"].contains(&f.as_str()));
    if !ok {
        return CellStatus::Invalid;
    }
    let status = cell_status(k, cell.get("value").unwrap_or(&Value::Null));
    if status == CellStatus::Invalid {
        return status;
    }
    let parts: Vec<String> = serde_json::from_str::<Vec<String>>(k).unwrap_or_default();
    let part = |i: usize| parts.get(i).map_or("", String::as_str);
    let clock = clock.unwrap();
    let progress = part(0) == "homework" && part(3) == "progress";
    let rule = part(0) == "homework" && part(3) == "resetRule";
    let legacy = part(0) == "setting"
        && parts.len() == 3
        && ["pinnedNoteText", "digsiteHudEnabled"].contains(&part(2));
    let bad_time = |v: Option<&Value>, allowed: bool| {
        v.is_some() && (!allowed || !v.and_then(safe_integer).is_some_and(|x| x >= 0.0))
    };
    if bad_time(clock.get("homeworkExpiresAt"), progress)
        || bad_time(clock.get("homeworkCutoffAt"), rule)
        || clock
            .get("legacyMigration")
            .is_some_and(|v| *v != Value::Bool(true) || !legacy)
    {
        return CellStatus::Invalid;
    }
    status
}

/// 다른 PC 파일의 형식 검증 (기존 `validateProfileSyncEnvelope`). 오류는 사용자에게 보일 문구.
pub fn validate_envelope(v: &Value) -> Result<(), String> {
    let Value::Object(e) = v else {
        return Err("동기화 파일이 너무 크거나 올바르지 않습니다.".into());
    };
    if js::stringify(v).len() > MAX_DECODED_BYTES {
        return Err("동기화 파일이 너무 크거나 올바르지 않습니다.".into());
    }
    let device = e.get("device").and_then(Value::as_str).unwrap_or("");
    let sequence = e.get("sequence").and_then(safe_integer);
    let cells = e.get("cells").and_then(Value::as_object);
    if e.get("format").and_then(Value::as_str) != Some("tw-overlay-profiles")
        || e.get("version").and_then(Value::as_f64) != Some(1.0)
        || !valid_sync_id(device, 200)
        || !sequence.is_some_and(|s| s >= 0.0)
        || !cells.is_some_and(|c| c.len() <= MAX_CELLS)
        || e.keys()
            .any(|k| !["format", "version", "device", "sequence", "cells"].contains(&k.as_str()))
    {
        return Err("지원하지 않는 프로필 동기화 형식입니다.".into());
    }
    for (k, c) in cells.unwrap() {
        if validate_cell(k, c, device, sequence.unwrap()) == CellStatus::Invalid {
            return Err(format!(
                "동기화 파일의 항목 또는 변경 정보가 올바르지 않습니다 ({k})."
            ));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn statuses() {
        assert_eq!(
            cell_status(r#"["shared","tradeKeywords"]"#, &json!(["a"])),
            CellStatus::Valid
        );
        assert_eq!(
            cell_status(r#"["shared","nicknameNotes"]"#, &json!([])),
            CellStatus::Unknown
        );
        assert_eq!(
            cell_status(r#"["future","x"]"#, &json!(1)),
            CellStatus::Unknown
        );
        assert_eq!(
            cell_status(r#"["setting","p1","xpAutoPauseSeconds"]"#, &json!(10)),
            CellStatus::Invalid
        );
        assert_eq!(
            cell_status(
                r#"["homework","p1","h","progress"]"#,
                &json!({"cycle":1,"state":{"isCompleted":true}})
            ),
            CellStatus::Valid
        );
        assert_eq!(
            cell_status(
                r#"["homework","p1","h","resetRule"]"#,
                &json!({"type":"daily","hour":24})
            ),
            CellStatus::Invalid
        );
        assert_eq!(
            cell_status(r#"["profile","bad id","name"]"#, &json!("x")),
            CellStatus::Invalid
        );
    }
}
