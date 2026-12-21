//! 사용 통계 규칙 (기존 `analytics.ts`·`analyticsProtocol.ts`, GA4 Measurement Protocol).
//!
//! - 사용자가 끄지 않았고(`analyticsEnabled`, 기본 켬) 측정 ID·비밀 값을 넣어 빌드했을 때만 보낸다.
//! - client_id는 `난수.초` 형식의 익명 값으로 PC에 남겨 다시 켜도 같은 값을 쓴다. 기존 앱의 값이 이 형식이면 이어 쓰고,
//!   아니면 새로 만든다. 세션 ID(켠 시각 초)와 세션 번호는 켤 때마다 바뀐다.
//! - 이벤트 이름은 글자·숫자·`_`만, 글자로 시작, 40자까지. 문자열 값은 100자까지. 채팅 내용·경로 같은 개인정보는 넣지 않는다.
//! - 모든 이벤트에 앱 이름(`app_name: tweak`, 같은 측정 ID를 쓰는 TW-Overlay와 나누려고 TWeak이 더함), 앱 버전, 배포 채널(`ms_store`·`github`), 세션, 참여 시간(1ms 이상), 실행기 방식이 붙는다.

use serde_json::{Map, Value, json};

/// 이 PC 설정 키 (기본 켬)
pub const ENABLED_KEY: &str = "analyticsEnabled";
/// 살아 있음 이벤트 간격 (10분)
pub const HEARTBEAT_MS: u64 = 600_000;
/// TW-Overlay 이벤트와 나누는 값 (이벤트 값과 사용자 속성 `app_name`). TW-Overlay는 이 값을 보내지 않는다.
pub const APP_NAME: &str = "tweak";
const RANDOM_MAX: u64 = 2_147_483_647;
const NAME_MAX: usize = 40;
const STRING_MAX: usize = 100;

pub fn enabled(value: Option<&Value>) -> bool {
    value != Some(&Value::Bool(false))
}

/// `123.456` 꼴 (둘 다 1 이상 정수)
pub fn is_valid_client_id(id: &str) -> bool {
    let Some((a, b)) = id.split_once('.') else {
        return false;
    };
    let ok =
        |s: &str| !s.is_empty() && !s.starts_with('0') && s.chars().all(|c| c.is_ascii_digit());
    ok(a) && ok(b)
}

pub fn create_client_id(now_ms: i64, random: u64) -> String {
    let secs = (now_ms / 1000).max(1);
    let r = random % (RANDOM_MAX - 1) + 1;
    format!("{r}.{secs}")
}

/// 저장된 값을 쓰거나 새로 만든다.
pub fn normalize_client_id(saved: Option<&str>, now_ms: i64, random: u64) -> String {
    match saved {
        Some(id) if is_valid_client_id(id) => id.to_string(),
        _ => create_client_id(now_ms, random),
    }
}

pub fn normalize_event_name(name: &str) -> String {
    let mut out = String::new();
    let mut last_sep = false;
    for c in name.trim().chars() {
        if c.is_alphanumeric() || c == '_' {
            if c == '_' {
                if last_sep {
                    continue;
                }
                last_sep = true;
            } else {
                last_sep = false;
            }
            out.push(c);
        } else if !last_sep {
            out.push('_');
            last_sep = true;
        }
    }
    let out = out.trim_matches('_').to_string();
    let out = if out.chars().next().is_some_and(char::is_alphabetic) {
        out
    } else {
        format!("event_{}", if out.is_empty() { "unknown" } else { &out })
    };
    out.chars().take(NAME_MAX).collect()
}

pub fn normalize_params(params: Map<String, Value>) -> Map<String, Value> {
    params
        .into_iter()
        .map(|(k, v)| match v {
            Value::String(s) => (k, Value::String(s.chars().take(STRING_MAX).collect())),
            other => (k, other),
        })
        .collect()
}

pub fn distribution_source(store: bool) -> &'static str {
    if store { "ms_store" } else { "github" }
}

/// 한 세션의 공통 값
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Session {
    pub client_id: String,
    pub session_id: i64,
    pub session_number: i64,
    pub app_version: String,
    pub store: bool,
}

/// 보낼 본문
pub fn payload(
    session: &Session,
    name: &str,
    params: Map<String, Value>,
    engagement_ms: i64,
    launcher_mode: &str,
) -> Value {
    let mut p = normalize_params(params);
    p.insert("app_name".into(), json!(APP_NAME));
    p.insert("app_version".into(), json!(session.app_version));
    p.insert(
        "distribution_source".into(),
        json!(distribution_source(session.store)),
    );
    p.insert("ga_session_id".into(), json!(session.session_id));
    p.insert("ga_session_number".into(), json!(session.session_number));
    p.insert("engagement_time_msec".into(), json!(engagement_ms.max(1)));
    p.insert("launcher_mode".into(), json!(launcher_mode));
    json!({
        "client_id": session.client_id,
        "user_properties": {"app_name": {"value": APP_NAME}},
        "events": [{"name": normalize_event_name(name), "params": p}],
    })
}

pub fn collect_url(measurement_id: &str, api_secret: &str) -> Option<String> {
    let ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
    };
    (ok(measurement_id) && ok(api_secret) && measurement_id != "G-XXXXXXXXXX").then(|| {
        format!(
            "https://www.google-analytics.com/mp/collect?measurement_id={measurement_id}&api_secret={api_secret}"
        )
    })
}

/// 이 분에 출현하는 필드보스의 통계 이벤트 이름 (기존 `boss_time_<이름>`)
pub fn boss_time_events(hh_mm: &str) -> Vec<String> {
    crate::field_boss::SCHEDULE
        .iter()
        .filter(|(t, _)| *t == hh_mm)
        .map(|(_, name)| {
            format!(
                "boss_time_{}",
                name.split_whitespace().collect::<Vec<_>>().join("_")
            )
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn client_ids() {
        assert!(is_valid_client_id("123.456"));
        for bad in ["", "0.1", "1.", ".1", "a.1", "1.2.3", "550e8400-e29b"] {
            assert!(!is_valid_client_id(bad), "{bad}");
        }
        let id = create_client_id(1_700_000_000_500, 0);
        assert_eq!(id, "1.1700000000");
        assert!(is_valid_client_id(&create_client_id(0, u64::MAX)));
        assert_eq!(normalize_client_id(Some("7.8"), 0, 1), "7.8");
        assert_eq!(normalize_client_id(Some("uuid-like"), 5000, 4), "5.5");
        assert_eq!(normalize_client_id(None, 5000, 4), "5.5");
    }

    #[test]
    fn names_and_params() {
        assert_eq!(
            normalize_event_name("toggle-shout-history"),
            "toggle_shout_history"
        );
        assert_eq!(normalize_event_name("  a  b__c "), "a_b_c");
        assert_eq!(normalize_event_name("9lives"), "event_9lives");
        assert_eq!(normalize_event_name("!!"), "event_unknown");
        assert_eq!(
            normalize_event_name("boss_time_혼란한_대지"),
            "boss_time_혼란한_대지"
        );
        assert_eq!(normalize_event_name(&"x".repeat(50)).len(), 40);
        let mut m = Map::new();
        m.insert("s".into(), json!("가".repeat(150)));
        m.insert("n".into(), json!(3));
        let m = normalize_params(m);
        assert_eq!(m["s"].as_str().unwrap().chars().count(), 100);
        assert_eq!(m["n"], json!(3));
    }

    #[test]
    fn payload_and_urls() {
        let s = Session {
            client_id: "1.2".into(),
            session_id: 10,
            session_number: 3,
            app_version: "1.0.0".into(),
            store: true,
        };
        let mut p = Map::new();
        p.insert("tabId".into(), json!("about"));
        let v = payload(&s, "toggle-settings", p, 0, "dock");
        assert_eq!(v["client_id"], "1.2");
        let e = &v["events"][0];
        assert_eq!(e["name"], "toggle_settings");
        assert_eq!(e["params"]["tabId"], "about");
        assert_eq!(e["params"]["distribution_source"], "ms_store");
        assert_eq!(e["params"]["engagement_time_msec"], 1);
        assert_eq!(e["params"]["ga_session_number"], 3);
        assert_eq!(e["params"]["launcher_mode"], "dock");
        assert_eq!(e["params"]["app_name"], "tweak");
        assert_eq!(v["user_properties"]["app_name"]["value"], "tweak");
        assert!(
            collect_url("G-ABC123", "sec_ret-1")
                .unwrap()
                .contains("measurement_id=G-ABC123&api_secret=sec_ret-1")
        );
        assert!(collect_url("", "x").is_none());
        assert!(collect_url("G-XXXXXXXXXX", "x").is_none());
        assert!(collect_url("G-1&x=y", "x").is_none());
        assert!(enabled(None) && !enabled(Some(&json!(false))));
        assert_eq!(
            boss_time_events("00:00"),
            ["boss_time_골론", "boss_time_혼란한_대지"]
        );
        assert!(boss_time_events("00:01").is_empty());
    }
}
