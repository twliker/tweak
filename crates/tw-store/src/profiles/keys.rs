//! 프로필 데이터의 소유권 목록과 동기화로 보내는 설정 모양 (기존 `shared/playProfiles.ts`·`shared/profileTools.ts`,
//! `profileSyncModel.ts`의 `portableSetting`), 저장된 초기화 규칙 JSON의 주기 계산 (`shared/homeworkResetCycle.ts`).

use serde_json::{Map, Value};

use crate::js;

/// 프로필마다 따로 두는 설정.
pub const PROFILE_SETTING_KEYS: [&str; 44] = [
    "userServer",
    "lootKeywords",
    "customAlerts",
    "buffTimerEnabled",
    "buffTimerBuffs",
    "buffTimerWarnSeconds",
    "buffTimerAudioAlert",
    "buffTimerVisualAlert",
    "buffTimerCenterAlert",
    "xpAutoStart",
    "xpAutoPauseEnabled",
    "xpAutoPauseSeconds",
    "xpEfficiencyAlertEnabled",
    "xpEfficiencyDropPercent",
    "xpEfficiencyMinAmount",
    "ignoreNegativeXp",
    "huntingExpDopings",
    "huntingExpGrounds",
    "huntingExpSelectedGroundId",
    "huntingExpKillsPerHour",
    "huntingExpHappyHour",
    "fieldBossNotifyEnabled",
    "fieldBossNotifyOffsets",
    "fieldBossSettings",
    "bossEntryCountdownBosses",
    "pinnedNoteText",
    "abandonedEnabled",
    "abandonedAutoHideMinutes",
    "digsiteHudEnabled",
    "essenceAlertEnabled",
    "specialMonsterAlertEnabled",
    "golgothaAlertEnabled",
    "abandonedAlertEnabled",
    "pittaHillAlertEnabled",
    "questCompleteAlertEnabled",
    "abyssTreasureAlertEnabled",
    "waveMonsterWarningEnabled",
    "ethosAlertEnabled",
    "abyssApostleAlertEnabled",
    "lokagosAlertEnabled",
    "supplyHelperEnabled",
    // `ADDED_SETTING_KEYS` (기존 앱은 모르는 키로 두고 지나간다)
    "huntingExpHappyHourDouble",
    "huntingExpPetSanctum",
    "huntingExpAddedDopings",
];

/// TWeak이 더한 프로필 설정. 기존 앱과 같은 변경 기록을 남기려고, 값이 없으면 기록에 적지 않는다.
pub const ADDED_SETTING_KEYS: [&str; 3] = [
    "huntingExpHappyHourDouble",
    "huntingExpPetSanctum",
    "huntingExpAddedDopings",
];

/// 프로필 공통 설정.
pub const SHARED_SETTING_KEYS: [&str; 12] = [
    "tradeServer",
    "tradeKeywords",
    "tradeNotify",
    "wordAlarmEnabled",
    "wordAlarmKeywords",
    "wordAlarmHistoryEnabled",
    "shoutKeywords",
    "galleryKeywords",
    "galleryNotify",
    "nicknameNotes",
    "discordKeywords",
    "discordRules",
];

/// 계산기 입력·도핑 선택처럼 프로필마다 두는 도구 값.
pub const PROFILE_TOOL_KEYS: [&str; 10] = [
    "buff_presets",
    "buff_current_selection",
    "buff_active_preset_id",
    "tw-coefficient-calculator-profiles-v1",
    "tw-coefficient-calculator-profiles-v1_last",
    "tw-coefficient-calculator-settings-v7final",
    // TWeak에서 더한 것
    "tw-coefficient-damage-v1",
    "tw-weekly-seed-v1",
    "tw-eta-calculator-v1",
    "tw-redistribution-v1",
];
pub const MAX_PROFILE_TOOL_VALUE_LENGTH: usize = 2 * 1024 * 1024;

pub fn is_profile_setting(k: &str) -> bool {
    PROFILE_SETTING_KEYS.contains(&k)
}

/// 동기화로 보내는 공통 설정 (닉네임 메모는 이 PC에만 둔다).
pub fn is_shared_sync_key(k: &str) -> bool {
    k != "nicknameNotes" && SHARED_SETTING_KEYS.contains(&k)
}

pub fn is_profile_tool_key(k: &str) -> bool {
    PROFILE_TOOL_KEYS.contains(&k)
}

pub fn is_syncable_tool_value(v: &str) -> bool {
    js::length(v) <= MAX_PROFILE_TOOL_VALUE_LENGTH
}

/// 서버 값은 7 또는 16 (기존 `isProfileServer`).
pub fn is_profile_server(v: &Value) -> bool {
    matches!(v.as_f64(), Some(n) if n == 7.0 || n == 16.0)
}

pub const MAX_PROFILE_NAME_LENGTH: usize = 100;

/// 기존 `assertProfileName`.
pub fn valid_profile_name(name: &str) -> bool {
    let t = js::trim(name);
    !t.is_empty()
        && js::length(t) <= MAX_PROFILE_NAME_LENGTH
        && !name.chars().any(|c| (c as u32) < 0x20)
}

fn pick(v: &Value, keys: &[&str]) -> Value {
    match v {
        Value::Object(m) => Value::Object(
            m.iter()
                .filter(|(k, _)| keys.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect(),
        ),
        other => other.clone(),
    }
}

/// 동기화로 보낼 설정 모양 (기존 `portableSetting`). 이 PC의 알림음 같은 값은 뺀다.
pub fn portable_setting(field: &str, value: &Value) -> Value {
    let fields: &[&str] = match field {
        "customAlerts" => &[
            "id", "enabled", "type", "time", "minute", "offsets", "message",
        ],
        "huntingExpDopings" => &["id", "name", "percent", "duration", "enabled", "note"],
        "huntingExpGrounds" => &["id", "name", "baseXp"],
        "nicknameNotes" => &["server", "nickname", "note"],
        "discordRules" => &[
            "keyword",
            "targetNormal",
            "targetClub",
            "targetShout",
            "targetSender",
        ],
        _ => &[],
    };
    if field == "customAlerts"
        && let Value::Array(items) = value
    {
        // 구버전 알림의 빠진 offsets·minute는 실행·편집 화면과 같은 기본값으로 채운다.
        return Value::Array(
            items
                .iter()
                .map(|v| {
                    let alert = pick(v, fields);
                    let Value::Object(m) = alert else {
                        return alert;
                    };
                    let mut rest = m.clone();
                    let offsets = rest.shift_remove("offsets");
                    let minute = rest.shift_remove("minute");
                    let hourly = rest.get("type").and_then(Value::as_str) == Some("hourly");
                    let mut out = rest;
                    out.insert(
                        "offsets".into(),
                        offsets
                            .filter(|o| !o.is_null())
                            .unwrap_or_else(|| Value::Array(vec![Value::from(0)])),
                    );
                    if hourly {
                        out.insert(
                            "minute".into(),
                            minute.filter(|m| !m.is_null()).unwrap_or(Value::from(0)),
                        );
                    } else if let Some(m) = minute {
                        out.insert("minute".into(), m);
                    }
                    Value::Object(out)
                })
                .collect(),
        );
    }
    if let Value::Array(items) = value
        && !fields.is_empty()
    {
        return Value::Array(items.iter().map(|v| pick(v, fields)).collect());
    }
    if field == "fieldBossSettings"
        && let Value::Object(m) = value
    {
        return Value::Object(
            m.iter()
                .map(|(k, v)| (k.clone(), pick(v, &["name", "enabled"])))
                .collect::<Map<_, _>>(),
        );
    }
    value.clone()
}

const KOREA_OFFSET_MS: f64 = 9.0 * 3_600_000.0;
const DAY_MS: f64 = 86_400_000.0;

/// 저장된 초기화 규칙 JSON의 주기 시작 (기존 `getHomeworkCycleStart`). 규칙이 없으면 `None`(기존 앱은 예외).
/// `type`이 `daily`가 아니면 주간 계산을 쓴다. 시는 `hour ?? 0`, 요일은 `dayOfWeek ?? 1`.
pub fn cycle_start(rule: &Value, timestamp: f64) -> Option<f64> {
    let Value::Object(r) = rule else { return None };
    let at = (timestamp + KOREA_OFFSET_MS).trunc();
    let day = (at / DAY_MS).floor();
    let hour = r
        .get("hour")
        .filter(|v| !v.is_null())
        .map_or(Some(0.0), Value::as_f64)?
        .trunc();
    let mut boundary = day * DAY_MS + hour * 3_600_000.0;
    if r.get("type").and_then(Value::as_str) == Some("daily") {
        if at < boundary {
            boundary -= DAY_MS;
        }
    } else {
        let reset = r
            .get("dayOfWeek")
            .filter(|v| !v.is_null())
            .map_or(Some(1.0), Value::as_f64)?;
        let weekday = (day + 4.0).rem_euclid(7.0);
        let diff = (weekday - reset + 7.0) % 7.0;
        boundary -= diff.trunc() * DAY_MS;
        if diff == 0.0 && at < boundary {
            boundary -= 7.0 * DAY_MS;
        }
    }
    Some(boundary - KOREA_OFFSET_MS)
}

/// 기존 `getHomeworkCycleEnd`.
pub fn cycle_end(rule: &Value, timestamp: f64) -> Option<f64> {
    let weekly = rule.get("type").and_then(Value::as_str) == Some("weekly");
    Some(cycle_start(rule, timestamp)? + if weekly { 7.0 } else { 1.0 } * DAY_MS)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tw_core::trackers::reset_cycle::{ResetRule, cycle_start as core_start};

    #[test]
    fn json_rule_matches_core_rule() {
        let t = 1_795_964_400_123i64;
        for (rule, core) in [
            (
                json!({"type":"daily","hour":6}),
                ResetRule::Daily { hour: 6 },
            ),
            (
                json!({"type":"weekly","dayOfWeek":3,"hour":6}),
                ResetRule::Weekly {
                    day_of_week: 3,
                    hour: 6,
                },
            ),
        ] {
            for step in 0..20 {
                let ts = t + step * 7_200_000;
                assert_eq!(
                    cycle_start(&rule, ts as f64).unwrap() as i64,
                    core_start(core, ts)
                );
            }
        }
        assert!(cycle_start(&Value::Null, 0.0).is_none());
    }

    #[test]
    fn custom_alert_defaults() {
        let v =
            js::parse(r#"[{"id":"a","type":"hourly","soundFile":"x.mp3","message":"m"}]"#).unwrap();
        assert_eq!(
            js::stringify(&portable_setting("customAlerts", &v)),
            r#"[{"id":"a","type":"hourly","message":"m","offsets":[0],"minute":0}]"#
        );
    }
}
