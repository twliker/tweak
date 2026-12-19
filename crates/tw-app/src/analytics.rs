//! 사용 통계 전송 (기존 `analytics.ts`, 규칙은 [`tw_core::analytics`]).
//!
//! - 측정 ID·비밀 값은 빌드할 때 `TWEAK_GA_MEASUREMENT_ID`·`TWEAK_GA_API_SECRET`로 넣는다. 넣지 않았거나 개발 실행이거나
//!   `TWEAK_DISABLE_ANALYTICS=1`이면 보내지 않는다. 사용자가 환경 설정 › 앱 정보에서 끄면 바로 멈춘다.
//! - 보내는 것: 앱 시작(`app_open`), 10분마다 살아 있음(`app_heartbeat`), 창·기능 열기와 단축키 명령, 환경 설정 탭,
//!   일지 정리, 필드보스 출현 시각, 지난번 비정상 종료(`app_error`, 오류 종류만). 채팅 내용·경로·이름은 보내지 않는다.
//! - client_id·세션 번호는 데이터 폴더의 `analytics.json`에 둔다. 처음이면 기존 앱 설정의 `ga_client_id`를 이어 쓴다.
//! - 인터넷은 [`crate::web`] 포트로 뒤 스레드에서 보내고, 실패해도 다시 보내지 않는다(기존과 같다).

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::*;
use serde_json::{Map, Value, json};
use tw_core::analytics::{self as rules, Session};

use crate::device_settings::DeviceSettings;

const STATE_FILE: &str = "analytics.json";
const CRASH_FILE: &str = "analytics-crash.json";

pub trait AnalyticsHost {
    /// 보낼 주소. 보내지 않는 빌드면 `None`
    fn collect_url(&self) -> Option<String>;
    fn store_mode(&self) -> bool;
    fn app_version(&self) -> String;
    fn now_ms(&self) -> i64;
    fn random(&self) -> u64;
}

pub struct Analytics {
    host: Rc<dyn AnalyticsHost>,
    data_dir: PathBuf,
    session: Option<Session>,
    last_engagement: i64,
    boss_keys: HashSet<String>,
}

impl Global for Analytics {}

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn write_state(dir: &Path, client_id: &str, session_number: i64) {
    let path = dir.join(STATE_FILE);
    let tmp = path.with_extension("json.tmp");
    let body = json!({"clientId": client_id, "sessionNumber": session_number});
    if std::fs::write(&tmp, body.to_string()).is_ok() {
        let _ = std::fs::rename(&tmp, &path);
    }
}

/// 사용자가 켜 두었고 이 빌드가 보낼 수 있는지
pub fn allowed(cx: &App) -> bool {
    cx.try_global::<Analytics>()
        .is_some_and(|a| a.host.collect_url().is_some())
        && rules::enabled(DeviceSettings::get(cx, rules::ENABLED_KEY).as_ref())
}

impl Analytics {
    fn ensure_session(&mut self) -> Session {
        if let Some(s) = &self.session {
            return s.clone();
        }
        let state = read_json(&self.data_dir.join(STATE_FILE));
        let saved = state
            .as_ref()
            .and_then(|v| v["clientId"].as_str().map(str::to_string))
            .or_else(|| {
                read_json(&self.data_dir.join(tw_store::device_config::IMPORTED))
                    .and_then(|v| v["ga_client_id"].as_str().map(str::to_string))
            });
        let now = self.host.now_ms();
        let client_id = rules::normalize_client_id(saved.as_deref(), now, self.host.random());
        let session_number = state
            .as_ref()
            .and_then(|v| v["sessionNumber"].as_i64())
            .unwrap_or(0)
            + 1;
        write_state(&self.data_dir, &client_id, session_number);
        // 배포판 debug.log에도 남는 시작 줄 (기존 `[Analytics] 시작됨`)
        eprintln!(
            "[Analytics] 시작됨 (ClientID: {}..., Session#: {session_number})",
            client_id.split('-').next().unwrap_or_default()
        );
        self.last_engagement = now;
        let session = Session {
            client_id,
            session_id: now / 1000,
            session_number,
            app_version: self.host.app_version(),
            store: self.host.store_mode(),
        };
        self.session = Some(session.clone());
        session
    }
}

/// 이벤트 하나를 보낸다 (보낼 수 없으면 아무것도 하지 않는다).
pub fn track(name: &str, params: Map<String, Value>, cx: &mut App) {
    if !allowed(cx) {
        return;
    }
    let launcher = cx
        .try_global::<crate::launcher_board::LauncherBoardHandle>()
        .map(|h| h.0.read(cx).mode().key())
        .unwrap_or("right");
    let (url, body) = {
        let a = cx.global_mut::<Analytics>();
        let Some(url) = a.host.collect_url() else {
            return;
        };
        let session = a.ensure_session();
        let now = a.host.now_ms();
        let engagement = now - a.last_engagement;
        a.last_engagement = now;
        (
            url,
            rules::payload(&session, name, params, engagement, launcher).to_string(),
        )
    };
    let web = crate::web::web(cx);
    cx.background_spawn(async move {
        match web.post(
            &url,
            &[("Content-Type", "application/json")],
            body.as_bytes(),
        ) {
            Ok(r) if r.ok() => {}
            Ok(r) => eprintln!("[Analytics] 전송 실패 (상태 코드: {})", r.status),
            Err(e) => eprintln!("[Analytics] 전송 에러: {e}"),
        }
    })
    .detach();
}

/// 값 없는 이벤트
pub fn event(name: &str, cx: &mut App) {
    track(name, Map::new(), cx);
}

/// 앱 시작 때. `app_open`을 보내고 살아 있음·보스 시각 확인을 돌린다.
pub fn init(host: Rc<dyn AnalyticsHost>, data_dir: &Path, cx: &mut App) {
    cx.set_global(Analytics {
        host,
        data_dir: data_dir.to_path_buf(),
        session: None,
        last_engagement: 0,
        boss_keys: HashSet::new(),
    });
    report_last_crash(cx);
    event("app_open", cx);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(rules::HEARTBEAT_MS))
                .await;
            cx.update(|cx| event("app_heartbeat", cx));
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_secs(20))
                .await;
            cx.update(boss_tick);
        }
    })
    .detach();
}

/// 이 분에 출현하는 필드보스마다 한 번씩 보낸다 (기존 `boss_time_<이름>`).
pub fn boss_tick(cx: &mut App) {
    if !allowed(cx) {
        return;
    }
    let now = cx.global::<Analytics>().host.now_ms();
    let t = tw_core::local_time::to_local(crate::recording::local(), now);
    let hh_mm = format!("{:02}:{:02}", t.hour, t.minute);
    let day = format!("{:04}-{:02}-{:02}", t.year, t.month, t.day);
    let mut due = Vec::new();
    {
        let a = cx.global_mut::<Analytics>();
        if a.boss_keys.iter().any(|k| !k.starts_with(&day)) || a.boss_keys.len() > 500 {
            a.boss_keys.clear();
        }
        for name in rules::boss_time_events(&hh_mm) {
            if a.boss_keys.insert(format!("{day} {hh_mm} {name}")) {
                due.push(name);
            }
        }
    }
    for name in due {
        event(&name, cx);
    }
}

/// 일지 정리 (기존 `diary_data_cleanup`)
pub fn diary_cleanup(keep_days: i64, trigger: &str, cx: &mut App) {
    let mut p = Map::new();
    p.insert("keepDays".into(), json!(keep_days));
    p.insert("trigger".into(), json!(trigger));
    track("diary_data_cleanup", p, cx);
}

/// 비정상 종료를 남긴다 (다음 시작 때 오류 종류만 보낸다. 메시지·경로는 보내지 않는다).
pub fn install_crash_hook(data_dir: &Path) {
    let path = data_dir.join(CRASH_FILE);
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let _ = std::fs::write(&path, json!({"error_name": "panic"}).to_string());
        previous(info);
    }));
}

fn report_last_crash(cx: &mut App) {
    let path = cx.global::<Analytics>().data_dir.join(CRASH_FILE);
    let Some(v) = read_json(&path) else {
        return;
    };
    let _ = std::fs::remove_file(&path);
    let mut p = Map::new();
    p.insert(
        "error_name".into(),
        json!(v["error_name"].as_str().unwrap_or("panic")),
    );
    p.insert("error_kind".into(), json!("runtime_error"));
    track("app_error", p, cx);
}

/// 실제 앱
pub struct AppAnalyticsHost;

impl AnalyticsHost for AppAnalyticsHost {
    fn collect_url(&self) -> Option<String> {
        if cfg!(debug_assertions) || std::env::var("TWEAK_DISABLE_ANALYTICS").as_deref() == Ok("1")
        {
            return None;
        }
        rules::collect_url(
            option_env!("TWEAK_GA_MEASUREMENT_ID")?,
            option_env!("TWEAK_GA_API_SECRET")?,
        )
    }
    fn store_mode(&self) -> bool {
        tw_win32::is_packaged()
    }
    fn app_version(&self) -> String {
        env!("CARGO_PKG_VERSION").into()
    }
    fn now_ms(&self) -> i64 {
        crate::recording::now_ms()
    }
    fn random(&self) -> u64 {
        use std::hash::{BuildHasher, Hasher};
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_i64(crate::recording::now_ms());
        h.finish()
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::sync::Arc;

    use gpui_kit::TestAppContext;
    use serde_json::{Map, Value, json};

    use super::{
        AnalyticsHost, CRASH_FILE, PathBuf, Rc, STATE_FILE, boss_tick, diary_cleanup, event, init,
        rules,
    };
    use crate::commands::Command;
    use crate::device_settings::DeviceSettings;
    use crate::web::fake::FakeWeb;
    use crate::web::{Web, WebHandle};

    struct FakeHost {
        url: Option<String>,
        now: Cell<i64>,
    }

    impl AnalyticsHost for FakeHost {
        fn collect_url(&self) -> Option<String> {
            self.url.clone()
        }
        fn store_mode(&self) -> bool {
            false
        }
        fn app_version(&self) -> String {
            "1.0.0".into()
        }
        fn now_ms(&self) -> i64 {
            self.now.get()
        }
        fn random(&self) -> u64 {
            41
        }
    }

    struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    const URL: &str = "https://www.google-analytics.com/mp/collect?measurement_id=G-T&api_secret=s";

    /// 이 PC 시각으로 0시 0분인 때
    fn local_midnight() -> i64 {
        let base = 1_765_000_000_000;
        let t = tw_core::local_time::to_local(crate::recording::local(), base);
        base - ((t.hour * 3600 + t.minute * 60 + t.second) as i64) * 1000 - base % 1000
    }

    fn setup(
        cx: &mut TestAppContext,
        name: &str,
        url: Option<&str>,
        prepare: impl FnOnce(&PathBuf),
    ) -> (Temp, Arc<FakeWeb>, Rc<FakeHost>) {
        let dir = std::env::temp_dir().join(format!(
            "tw-analytics-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        prepare(&dir);
        let web = Arc::new(FakeWeb::default());
        web.reply("google-analytics.com", 204, "");
        let host = Rc::new(FakeHost {
            url: url.map(str::to_string),
            now: Cell::new(local_midnight() + 30 * 60_000),
        });
        let (w, h, d) = (web.clone(), host.clone(), dir.clone());
        cx.update(|cx| {
            gpui_kit::init(cx);
            DeviceSettings::init(&d, cx);
            cx.set_global(WebHandle(w as Arc<dyn Web>));
            init(h as Rc<dyn AnalyticsHost>, &d, cx);
        });
        cx.run_until_parked();
        (Temp(dir), web, host)
    }

    fn events(web: &FakeWeb) -> Vec<Value> {
        web.sent()
            .iter()
            .map(|s| {
                assert_eq!(s.url, URL);
                serde_json::from_str::<Value>(&s.body).unwrap()
            })
            .collect()
    }

    #[gpui_kit::test]
    fn sends_app_open_and_events_with_session(cx: &mut TestAppContext) {
        let (t, web, host) = setup(cx, "open", Some(URL), |d| {
            std::fs::create_dir_all(d.join("imported/twOverlay")).unwrap();
            std::fs::write(
                d.join("imported/twOverlay/config.json"),
                r#"{"ga_client_id":"777.1700000000"}"#,
            )
            .unwrap();
        });
        let sent = events(&web);
        assert_eq!(sent.len(), 1);
        assert_eq!(sent[0]["client_id"], "777.1700000000");
        let e = &sent[0]["events"][0];
        assert_eq!(e["name"], "app_open");
        assert_eq!(e["params"]["ga_session_number"], 1);
        assert_eq!(e["params"]["distribution_source"], "github");
        host.now.set(host.now.get() + 5000);
        cx.update(|cx| {
            event("toggle-settings", cx);
            diary_cleanup(180, "boot", cx);
        });
        cx.run_until_parked();
        let sent = events(&web);
        let find = |n: &str| {
            sent.iter()
                .find(|v| v["events"][0]["name"] == n)
                .unwrap()
                .clone()
        };
        assert_eq!(
            find("toggle_settings")["events"][0]["params"]["engagement_time_msec"],
            5000
        );
        assert_eq!(
            find("diary_data_cleanup")["events"][0]["params"]["trigger"],
            "boot"
        );
        let state: Value =
            serde_json::from_str(&std::fs::read_to_string(t.0.join(STATE_FILE)).unwrap()).unwrap();
        assert_eq!(
            state,
            json!({"clientId": "777.1700000000", "sessionNumber": 1})
        );
        // 끄면 바로 멈춘다.
        cx.update(|cx| {
            DeviceSettings::set(cx, rules::ENABLED_KEY, Some(json!(false))).unwrap();
            event("app_heartbeat", cx);
        });
        cx.run_until_parked();
        assert_eq!(events(&web).len(), 3);
    }

    #[gpui_kit::test]
    fn next_start_continues_client_and_counts_sessions(cx: &mut TestAppContext) {
        let (_t, web, _) = setup(cx, "next", Some(URL), |d| {
            std::fs::write(
                d.join(STATE_FILE),
                r#"{"clientId":"5.6","sessionNumber":4}"#,
            )
            .unwrap();
            std::fs::write(d.join(CRASH_FILE), r#"{"error_name":"panic"}"#).unwrap();
        });
        let mut sent = events(&web);
        assert_eq!(sent.len(), 2);
        // 뒤 스레드에서 보내므로 도착 순서는 정하지 않는다.
        sent.sort_by_key(|v| v["events"][0]["name"].as_str().unwrap().to_string());
        assert_eq!(sent[0]["events"][0]["name"], "app_error");
        assert_eq!(
            sent[0]["events"][0]["params"]["error_kind"],
            "runtime_error"
        );
        assert_eq!(sent[1]["events"][0]["name"], "app_open");
        assert_eq!(sent[1]["client_id"], "5.6");
        assert_eq!(sent[1]["events"][0]["params"]["ga_session_number"], 5);
        assert!(!_t.0.join(CRASH_FILE).exists());
    }

    #[gpui_kit::test]
    fn unconfigured_or_disabled_sends_nothing(cx: &mut TestAppContext) {
        let (_t, web, _) = setup(cx, "none", None, |_| {});
        cx.update(|cx| event("x", cx));
        cx.run_until_parked();
        assert!(web.sent().is_empty());

        let mut cx2 = TestAppContext::single();
        let (_t2, web2, _) = setup(&mut cx2, "off", Some(URL), |d| {
            std::fs::write(
                d.join("device-config.json"),
                r#"{"analyticsEnabled":false}"#,
            )
            .unwrap();
        });
        assert!(web2.sent().is_empty());
        assert!(!_t2.0.join(STATE_FILE).exists());
    }

    #[gpui_kit::test]
    fn boss_times_are_sent_once_per_minute(cx: &mut TestAppContext) {
        let (_t, web, host) = setup(cx, "boss", Some(URL), |_| {});
        host.now.set(local_midnight() + 10_000);
        cx.update(boss_tick);
        cx.update(boss_tick);
        cx.run_until_parked();
        let mut names: Vec<String> = events(&web)
            .iter()
            .map(|v| v["events"][0]["name"].as_str().unwrap().to_string())
            .filter(|n| n != "app_open")
            .collect();
        names.sort();
        let mut expected = rules::boss_time_events("00:00");
        expected.sort();
        assert_eq!(names, expected);
        assert!(!names.is_empty());
    }

    #[test]
    fn command_event_names() {
        assert_eq!(
            Command::ToggleClickThrough.analytics_name().as_deref(),
            Some("toggle_click_through")
        );
        assert_eq!(
            Command::OpenFeature(crate::features::settings::ID)
                .analytics_name()
                .as_deref(),
            Some("toggle_settings")
        );
        assert_eq!(Command::Quit.analytics_name(), None);
        let _ = Map::<String, Value>::new();
    }
}
