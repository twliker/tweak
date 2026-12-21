//! Discord 알림 GPUI 테스트 (가짜 프로필 설정, 임시 기기 설정, 가짜 웹 요청: 실제로 보내지 않는다).

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, ElementId, Entity, SharedString, TestAppContext,
};
use serde_json::{Map, Value, json};
use tw_core::chat::{ChatEvent, ChatEventKind, ShoutKind};
use tw_core::discord::{
    DUPLICATE, ENABLED_KEY, NO_TARGET, NO_URL, RULES_KEY, TEST_FAILED, TEST_SENT, URL_KEY,
};
use tw_core::launcher::MenuAction;

use super::{DiscordAlarmView, ID};
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::recording;
use crate::settings_source::{ProfileSettings, SettingsSource, SettingsSourceHandle};
use crate::web::WebHandle;
use crate::web::fake::FakeWeb;
use crate::window_registry::WindowRegistry;

static NEXT: AtomicUsize = AtomicUsize::new(0);
const HOOK: &str = "https://discord.com/api/webhooks/1/abc";

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[derive(Default)]
struct Profiles {
    profile: RefCell<Option<ProfileSettings>>,
}

impl SettingsSource for Profiles {
    fn current(&self, _: &mut App) -> Result<Option<ProfileSettings>, String> {
        Ok(self.profile.borrow().clone())
    }
    fn save(&self, _: &str, key: &str, value: Option<Value>, _: &mut App) -> Result<(), String> {
        if let Some(p) = self.profile.borrow_mut().as_mut() {
            p.values.insert(key.into(), value.unwrap_or(Value::Null));
        }
        Ok(())
    }
}

struct Setup {
    profiles: Rc<Profiles>,
    web: Arc<FakeWeb>,
    _dir: Dir,
}

fn setup(cx: &mut TestAppContext, with_profile: bool) -> Setup {
    let dir = std::env::temp_dir().join(format!(
        "tweak-discord-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir); // 지난 실행이 남긴 폴더를 지운다 (같은 프로세스 번호 재사용 대비)
    std::fs::create_dir_all(&dir).unwrap();
    let profiles = Rc::new(Profiles::default());
    if with_profile {
        *profiles.profile.borrow_mut() = Some(ProfileSettings {
            id: "p1".into(),
            name: "본캐".into(),
            values: Map::new(),
        });
    }
    let web = Arc::new(FakeWeb::default());
    let (p, w, data) = (profiles.clone(), web.clone(), dir.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        WindowRegistry::init(cx);
        DeviceSettings::init(&data, cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(SettingsSourceHandle(p));
        cx.set_global(WebHandle(w));
    });
    Setup {
        profiles,
        web,
        _dir: Dir(dir),
    }
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<DiscordAlarmView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<DiscordAlarmView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("디스코드 알림 창")
}

fn has(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) -> bool {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

/// 입력 칸 하나에 글을 넣는다.
fn type_into(
    cx: &mut TestAppContext,
    h: AnyWindowHandle,
    view: &Entity<DiscordAlarmView>,
    pick: fn(&DiscordAlarmView) -> Entity<gpui_kit::component::input::InputState>,
    text: &str,
) {
    let input = view.read_with(cx, |v, _| pick(v));
    cx.update_window(h, |_, window, cx| {
        input.update(cx, |s, cx| s.set_value(text.to_string(), window, cx));
    })
    .unwrap();
}

fn message(cx: &mut TestAppContext, view: &Entity<DiscordAlarmView>) -> Option<(String, bool)> {
    view.read_with(cx, |v, _| {
        v.message
            .clone()
            .map(|(m, e): (SharedString, bool)| (m.to_string(), e))
    })
}

fn device(cx: &mut TestAppContext, key: &str) -> Option<Value> {
    cx.update(|cx| DeviceSettings::values(cx).get(key).cloned())
}

#[gpui_kit::test]
fn rules_need_a_profile_and_save_to_it(cx: &mut TestAppContext) {
    assert_eq!(
        menu_target(MenuAction::ToggleDiscordAlarm),
        Target::Feature(ID)
    );
    let s = setup(cx, false);
    let (h, view) = open(cx);
    assert!(has(cx, h, "discord-message"));
    type_into(cx, h, &view, |v| v.keyword.clone(), "지원");
    click(cx, h, "add-rule");
    assert!(view.read_with(cx, |v, _| v.rules.is_empty()));
    cx.update(|cx| {
        cx.windows().iter().for_each(|w| {
            let _ = w.update(cx, |_, window, _| window.remove_window());
        })
    });

    *s.profiles.profile.borrow_mut() = Some(ProfileSettings {
        id: "p1".into(),
        name: "본캐".into(),
        values: Map::new(),
    });
    let (h, view) = open(cx);
    assert!(has(cx, h, "rule-list"));
    // 외치기를 빼고, 보낸 사람을 넣어 더한다
    click(cx, h, ("target", 2usize));
    type_into(cx, h, &view, |v| v.sender.clone(), " 철수 ");
    type_into(cx, h, &view, |v| v.keyword.clone(), " 지원 ");
    click(cx, h, "add-rule");
    assert!(has(cx, h, ("rule", 0usize)));
    let saved = s.profiles.profile.borrow().as_ref().unwrap().values.clone();
    assert_eq!(
        saved[RULES_KEY],
        json!([{"keyword": "지원", "targetNormal": true, "targetClub": true, "targetShout": false, "targetSender": "철수"}])
    );
    assert_eq!(saved["discordKeywords"], json!(["지원"]));
    let cleared = view.read_with(cx, |v, cx| {
        (
            v.keyword.read(cx).value().to_string(),
            v.sender.read(cx).value().to_string(),
        )
    });
    assert_eq!(cleared, (String::new(), String::new()));
    // 감지 대상도 모두 켠 처음 상태로 돌아간다.
    assert_eq!(view.read_with(cx, |v, _| v.targets), [true; 3]);

    // 같은 단어, 대상 없음
    type_into(cx, h, &view, |v| v.keyword.clone(), "지원");
    click(cx, h, "add-rule");
    assert_eq!(message(cx, &view), Some((DUPLICATE.into(), true)));
    for i in 0..3usize {
        click(cx, h, ("target", i));
    }
    type_into(cx, h, &view, |v| v.keyword.clone(), "대기");
    click(cx, h, "add-rule");
    assert_eq!(message(cx, &view), Some((NO_TARGET.into(), true)));
    assert_eq!(view.read_with(cx, |v, _| v.rules.len()), 1);

    click(cx, h, ("remove-rule", 0usize));
    assert!(view.read_with(cx, |v, _| v.rules.is_empty()));
    assert_eq!(
        s.profiles.profile.borrow().as_ref().unwrap().values[RULES_KEY],
        json!([])
    );
}

#[gpui_kit::test]
fn toggle_url_and_test_send(cx: &mut TestAppContext) {
    let s = setup(cx, true);
    let (h, view) = open(cx);
    click(cx, h, "enabled-row");
    assert_eq!(device(cx, ENABLED_KEY), Some(json!(true)));

    // 주소 없이 테스트
    click(cx, h, "test-webhook");
    assert_eq!(message(cx, &view), Some((NO_URL.into(), true)));

    // 디스코드 주소가 아니면 보내지 않는다 (주소는 저장한다)
    type_into(cx, h, &view, |v| v.url.clone(), "https://example.com/hook");
    click(cx, h, "test-webhook");
    assert_eq!(message(cx, &view), Some((TEST_FAILED.into(), true)));
    assert_eq!(device(cx, URL_KEY), Some(json!("https://example.com/hook")));
    assert!(s.web.sent().is_empty());

    type_into(cx, h, &view, |v| v.url.clone(), HOOK);
    click(cx, h, "test-webhook");
    assert_eq!(message(cx, &view), Some((TEST_SENT.into(), false)));
    let sent = s.web.sent();
    assert_eq!(sent.len(), 1);
    assert_eq!((sent[0].method, sent[0].url.as_str()), ("POST", HOOK));
    let body: Value = serde_json::from_str(&sent[0].body).unwrap();
    assert_eq!(body["username"], "TW-Overlay 테스트 봇");

    // 연결 실패
    s.web.fail("webhooks/2", "연결 끊김");
    type_into(
        cx,
        h,
        &view,
        |v| v.url.clone(),
        "https://discord.com/api/webhooks/2/x",
    );
    click(cx, h, "test-webhook");
    assert_eq!(message(cx, &view), Some((TEST_FAILED.into(), true)));
    type_into(cx, h, &view, |v| v.url.clone(), HOOK);
    s.web.reply("discord.com", 404, "");
    click(cx, h, "test-webhook");
    assert_eq!(message(cx, &view), Some((TEST_FAILED.into(), true)));
    // 실패해도 켜기·주소는 그대로
    assert_eq!(device(cx, ENABLED_KEY), Some(json!(true)));
    assert_eq!(device(cx, URL_KEY), Some(json!(HOOK)));
}

fn event(kind: ChatEventKind) -> (ChatEvent, bool) {
    (
        ChatEvent {
            date: "2026-12-10".into(),
            timestamp: "[ 12시 0분 0초 ]".into(),
            kind,
        },
        true,
    )
}

#[gpui_kit::test]
fn live_chat_matches_rules_and_sends_when_enabled(cx: &mut TestAppContext) {
    let s = setup(cx, true);
    let rules = tw_core::discord::rules_from(
        json!({"discordRules": [{"keyword": "지원", "targetNormal": true, "targetClub": false, "targetShout": true}]})
            .as_object()
            .unwrap(),
    );
    let normal = |sender: &str, message: &str, color: &str| {
        event(ChatEventKind::NormalChat {
            sender: sender.into(),
            message: message.into(),
            color: color.into(),
        })
    };
    let shout = |message: &str, kind| {
        event(ChatEventKind::TradeShout {
            sender: "상인".into(),
            message: message.into(),
            kind,
        })
    };
    let mut replayed = normal("철수", "지원 해줘", "#ffffff");
    replayed.1 = false;
    let events = vec![
        normal("철수", "지원 해줘", "#ffffff"),
        normal("영희", "클럽 지원", tw_core::chat::COLORS.club),
        shout("지원 구해요", ShoutKind::Paid),
        shout("지원 공지", ShoutKind::Notice),
        replayed,
    ];
    let hits = recording::watch_discord(&rules, &events);
    assert_eq!(
        hits,
        vec![
            ("철수".into(), "지원 해줘".into(), "지원".into()),
            ("상인".into(), "지원 구해요".into(), "지원".into()),
        ]
    );

    // 꺼져 있으면 보내지 않는다
    cx.update(|cx| crate::discord::send_word("철수", "지원 해줘", "지원", cx));
    cx.run_until_parked();
    assert!(s.web.sent().is_empty());

    cx.update(|cx| {
        DeviceSettings::set(cx, ENABLED_KEY, Some(json!(true))).unwrap();
        DeviceSettings::set(cx, URL_KEY, Some(json!(HOOK))).unwrap();
        crate::discord::send_word("철수", "지원 해줘", "지원", cx);
    });
    cx.run_until_parked();
    let sent = s.web.sent();
    assert_eq!(sent.len(), 1);
    let body: Value = serde_json::from_str(&sent[0].body).unwrap();
    assert_eq!(body["embeds"][0]["description"], "**철수**: 지원 해줘");
    assert_eq!(body["embeds"][0]["title"], "💬 지정 단어 감지 [@지원]");
}

/// 창을 연 채 프로필을 바꾸면 그 프로필의 규칙을 보인다 (이전 프로필에 저장하지 않는다).
#[gpui_kit::test]
fn follows_the_active_profile(cx: &mut TestAppContext) {
    let s = setup(cx, true);
    let (_h, view) = open(cx);
    s.profiles.profile.borrow_mut().as_mut().unwrap().id = "p2".into();
    cx.update(|cx| {
        recording::RecordingModel::global(cx).update(cx, |m, cx| {
            m.active = Some("p2".into());
            cx.notify();
        })
    });
    cx.run_until_parked();
    assert_eq!(
        view.read_with(cx, |v, _| v.profile.clone()),
        Some("p2".into())
    );
}
