//! 동기화 서비스 테스트: 임시 폴더의 실제 기록 엔진과 메모리 안의 클라우드.
//!
//! 네트워크·실제 계정·실제 채팅 로그는 쓰지 않는다. 다른 PC는 `tw-sync`의 시험 도구로 만든다.

#[allow(dead_code)]
#[path = "../../../tw-sync/tests/sync_support/mod.rs"]
mod sync_support;

use std::cell::Cell;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AnyWindowHandle, App, AppContext as _, Context, Entity, IntoElement, Render, TestAppContext,
    Window, WindowOptions, div,
};
use serde_json::{Value, json};
use tw_core::exit_guard::DraftState;
use tw_store::profiles::{RemoteProfile, ReviewCandidate, SyncReview};
use tw_sync::auth::{Cipher, Credentials, GoogleAuth};
use tw_sync::coordinator::{Choice, Connection, Details, Sizing};
use tw_sync::http::{Http, Request, Response};

use super::presentation::Status;
use super::{Action, Actions, ActionsHandle, CloudBoard, CloudSync, backup, run};
use crate::device_settings::DeviceSettings;
use crate::exit_guard::DraftHolder;
use crate::feature::{FeatureId, FeatureRegistry};
use crate::features::settings::SettingsView;
use crate::profile_applied::ProfileApplied;
use crate::profile_switch::ProfileDraft;
use crate::profiles_source::ProfileAction;
use crate::recording;
use crate::window_registry::WindowRegistry;
use sync_support::{MemoryDrive, Pc, TempDir, World};

const EMAIL: &str = "test@example.invalid";

struct Plain;
impl Cipher for Plain {
    fn encrypt(&self, plain: &[u8]) -> Result<Vec<u8>, String> {
        Ok(plain.to_vec())
    }
    fn decrypt(&self, data: &[u8]) -> Result<Vec<u8>, String> {
        Ok(data.to_vec())
    }
}

struct NoHttp;
impl Http for NoHttp {
    fn send(&self, _: &Request) -> Result<Response, String> {
        Err("테스트에서는 인터넷에 나가지 않는다".into())
    }
}

/// 저장 안 한 입력이 있는 편집 창과 작성 중인 계산기
#[derive(Default)]
struct Editor {
    dirty: bool,
    busy: bool,
    applied: usize,
    tools_changed: bool,
}
impl DraftHolder for Editor {
    fn draft_state(&self, _: &App) -> DraftState {
        if self.dirty {
            DraftState::Dirty
        } else {
            DraftState::Clean
        }
    }
}
impl ProfileDraft for Editor {
    fn draft_profile(&self) -> Option<String> {
        None
    }
    fn save_draft(&mut self, _: &mut Window, _: &mut Context<Self>) {}
    fn discard_draft(&mut self, _: &mut Window, _: &mut Context<Self>) {}
}
impl Render for Editor {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}

struct Fixture {
    world: Rc<World>,
    service: Rc<CloudSync>,
    editor: Entity<Editor>,
    other: Pc,
    dir: TempDir,
}

/// 로그인한 이 PC와, 프로필 하나를 이미 올려 둔 다른 PC
fn fixture(name: &str, cx: &mut TestAppContext) -> Fixture {
    let dir = TempDir::new(&format!("app-{name}"));
    let path = dir.0.clone();
    std::fs::create_dir_all(path.join("chat")).unwrap();
    std::fs::write(
        path.join(tw_sync::auth::TOKEN_FILE),
        r#"{"access_token":"x","refresh_token":"y","expiry_date":0}"#,
    )
    .unwrap();
    std::fs::write(
        path.join(tw_sync::auth::PROFILE_FILE),
        json!({ "email": EMAIL }).to_string(),
    )
    .unwrap();
    let world = World::new();
    world.now.set(recording::now_ms());
    let other = Pc::new(&world, "PC-B", true);
    other.connect(Choice::Merge);
    other.later();

    let drive = world.clone();
    let (service, editor) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::game_model::GameModel::init(cx);
        cx.set_global(FeatureRegistry::default());
        WindowRegistry::init(cx);
        DeviceSettings::init(&path, cx);
        for (key, value) in [
            ("chatLogPath", json!(path.join("chat").to_string_lossy())),
            ("googleSyncEnabled", json!(true)),
            ("googleSyncAutoSync", json!(false)),
        ] {
            DeviceSettings::set(cx, key, Some(value)).unwrap();
        }
        recording::init(&path, cx);
        let store = recording::read_engine(cx, |e| e.store).expect("기록 엔진");
        let auth = Arc::new(GoogleAuth::new(
            &path,
            Arc::new(NoHttp),
            Arc::new(Plain),
            Credentials::default(),
            recording::now_ms,
        ));
        let clock = drive.clone();
        let service = CloudSync::install(
            &path,
            auth,
            store,
            Rc::new(MemoryDrive(drive)),
            Arc::new(|_| Err("열지 않는다".into())),
            move || clock.now.get(),
            cx,
        );
        let mut editor = None;
        gpui_kit::open_window(WindowOptions::default(), cx, |window, cx| {
            let view = cx.new(|cx| {
                crate::profile_switch::watch::<Editor>(
                    FeatureId("t-note"),
                    "고정 메모",
                    window,
                    cx,
                );
                crate::tool_drafts::watch(
                    FeatureId("t-tool"),
                    "계수 계산기",
                    "계수 계산기의 이름 입력을 완료하거나 취소한 뒤 프로필을 전환해 주세요.",
                    |v: &Editor| v.busy,
                    cx,
                );
                crate::profile_applied::watch(
                    window,
                    cx,
                    |v: &mut Editor, a: ProfileApplied, _, _| {
                        v.applied += 1;
                        v.tools_changed = a.tools_changed;
                    },
                )
                .detach();
                Editor::default()
            });
            editor = Some(view.clone());
            view
        })
        .unwrap();
        (service, editor.unwrap())
    });
    Fixture {
        world,
        service,
        editor,
        other,
        dir,
    }
}

impl Fixture {
    /// 동작을 끝까지 하고 결과 문구를 돌려준다.
    fn act(&self, action: Action, cx: &mut TestAppContext) -> (String, bool) {
        self.world.tick(3000);
        cx.update(|cx| run(action, cx));
        cx.run_until_parked();
        cx.update(|cx| {
            let b = CloudBoard::try_global(cx).unwrap().read(cx);
            assert_eq!(b.busy, None);
            b.feedback.clone().unwrap_or_default()
        })
    }

    fn status(&self, cx: &mut TestAppContext) -> Status {
        cx.update(|cx| {
            self.service.tick(cx);
            CloudBoard::try_global(cx).unwrap().read(cx).status.clone()
        })
    }

    fn backups(&self) -> usize {
        std::fs::read_dir(backup::folder(&self.dir.0)).map_or(0, |l| l.count())
    }

    fn names(&self) -> Vec<String> {
        let list = self.service.store.list(false).unwrap();
        list.into_iter().map(|p| p.name).collect()
    }

    fn first(&self) -> String {
        self.service.store.list(false).unwrap()[0].id.clone()
    }

    fn note(&self) -> Value {
        self.service
            .store
            .setting(&self.first(), "pinnedNoteText")
            .unwrap()
    }
}

/// 첫 연결을 마치고 받은 프로필을 고른다.
fn connected(name: &str, cx: &mut TestAppContext) -> Fixture {
    let f = fixture(name, cx);
    f.act(Action::Sync, cx);
    let (text, error) = f.act(Action::Choose(Choice::Merge), cx);
    assert!(!error, "{text}");
    let id = f.first();
    cx.update(|cx| {
        let source = crate::profiles_source::source(cx).unwrap();
        assert!(source.run(ProfileAction::Select(id), cx).unwrap().success);
    });
    f
}

#[gpui_kit::test]
fn first_connection_backs_up_and_imports(cx: &mut TestAppContext) {
    let f = fixture("first", cx);
    assert_eq!(f.status(cx).connection(), Connection::Checking);
    assert_eq!(
        f.act(Action::Sync, cx).0,
        "처음 연결할 데이터를 선택해 주세요."
    );
    let s = f.status(cx);
    assert_eq!(s.connection(), Connection::Choice);
    assert_eq!(s.details.unwrap().remote_profiles.len(), 1);

    // 저장 안 한 입력·작성 중인 계산기가 있으면 아무것도 바꾸지 않는다.
    f.editor.update(cx, |e, _| e.dirty = true);
    let (text, error) = f.act(Action::Choose(Choice::Remote), cx);
    assert!(
        error && text.contains("고정 메모의 작성 중인 내용"),
        "{text}"
    );
    f.editor.update(cx, |e, _| {
        e.dirty = false;
        e.busy = true;
    });
    let (text, error) = f.act(Action::Choose(Choice::Remote), cx);
    assert!(
        error && text.starts_with("계수 계산기에서 작성 중인"),
        "{text}"
    );
    assert_eq!((f.backups(), f.names()), (0, vec![String::new()]));
    f.editor.update(cx, |e, _| e.busy = false);

    let (text, error) = f.act(Action::Choose(Choice::Remote), cx);
    assert_eq!(
        (text.as_str(), error),
        (
            "Google 데이터를 가져왔습니다. 프로필 관리에서 사용할 프로필을 선택해 주세요.",
            false
        )
    );
    assert_eq!((f.backups(), f.names()), (1, vec!["PC-B".to_string()]));
    let s = f.status(cx);
    assert_eq!(s.connection(), Connection::Ready);
    assert!(s.details.unwrap().backup_available);
    let path = f.service.coordinator.backup_path().unwrap();
    assert!(backup::shown(&f.dir.0, &path).is_some());
    assert_eq!(f.editor.read_with(cx, |e, _| e.applied), 1);
    cx.update(|cx| {
        let required = recording::read_engine(cx, |e| {
            let s = &e.rec.service;
            assert!(!s.is_busy());
            s.config().selection()
        })
        .unwrap();
        assert_eq!(required.selection_required, Some(true));
        assert_eq!(required.active_profile_id, Some(f.first()));
    });
}

#[gpui_kit::test]
fn applies_remote_changes_and_defers_while_editing(cx: &mut TestAppContext) {
    let f = connected("apply", cx);
    f.other.note(&f.other.first(), "다른 PC에서 적은 메모");
    f.other.later();
    f.editor.update(cx, |e, _| e.busy = true);
    let (text, error) = f.act(Action::Sync, cx);
    assert!(!error && text.contains("계수 계산기"), "{text}");
    assert_eq!(f.note(), json!(""));
    assert!(f.status(cx).details.unwrap().remote_deferred.is_some());

    f.editor.update(cx, |e, _| {
        e.busy = false;
        // 프로필을 바꾸지 않는 반영은 편집 창의 입력을 막지 않는다.
        e.dirty = true;
        e.applied = 0;
    });
    let (text, error) = f.act(Action::Sync, cx);
    assert_eq!((text.as_str(), error), ("동기화를 완료했습니다.", false));
    assert_eq!(f.note(), json!("다른 PC에서 적은 메모"));
    let seen = f.editor.read_with(cx, |e, _| (e.applied, e.tools_changed));
    assert_eq!(seen, (1, false));
    cx.update(|cx| {
        // 쓰던 프로필은 그대로이고 엔진도 새 설정을 쓴다.
        let model = recording::RecordingModel::global(cx);
        assert!(!model.read(cx).selection_required);
        assert_eq!(
            recording::read_engine(cx, |e| e.rec.service.is_busy()),
            Some(false)
        );
    });

    // 이 PC의 변경도 다른 PC로 간다.
    f.service
        .store
        .save_setting(&f.first(), "pinnedNoteText", Some(&json!("이 PC의 답")))
        .unwrap();
    f.act(Action::Sync, cx);
    f.other.later();
    assert_eq!(
        f.other.get(&f.other.first(), "pinnedNoteText"),
        json!("이 PC의 답")
    );
}

#[gpui_kit::test]
fn deleting_the_playing_profile_needs_a_choice(cx: &mut TestAppContext) {
    let f = connected("delete", cx);
    let id = f.other.first();
    f.other.store.create("새 캐릭터", 7, None).unwrap();
    f.other.store.remove(&id).unwrap();
    f.other.later();
    f.act(Action::Sync, cx);
    let d = f.status(cx).details.unwrap();
    let review = d
        .reviews
        .iter()
        .find(|r| r.key.ends_with(",\"deleted\"]"))
        .expect("삭제 확인")
        .clone();
    let mine = f.first();
    assert!(f.names().contains(&"PC-B".to_string()));
    let action = Action::Resolve {
        key: review.key.clone(),
        candidate: review.candidates[0].id.clone(),
    };
    f.editor.update(cx, |e, _| e.dirty = true);
    let (text, error) = f.act(action.clone(), cx);
    assert!(error && text.contains("고정 메모"), "{text}");
    f.editor.update(cx, |e, _| e.dirty = false);
    let (text, error) = f.act(action, cx);
    assert!(!error, "{text}");
    assert_eq!(f.names(), ["새 캐릭터"]);
    cx.update(|cx| {
        let model = recording::RecordingModel::global(cx).read(cx);
        assert!(model.selection_required);
        assert!(model.profiles.iter().all(|p| p.id != mine));
    });
}

#[gpui_kit::test]
fn later_resume_and_logout_keep_local_data(cx: &mut TestAppContext) {
    let f = fixture("later", cx);
    f.act(Action::Sync, cx);
    let (text, _) = f.act(Action::Choose(Choice::Local), cx);
    assert!(text.starts_with("이 PC에 계속 저장합니다."));
    let s = f.status(cx);
    assert!(s.linked && s.connection() == Connection::Disconnected);
    let (text, error) = f.act(Action::Resume, cx);
    assert!(!error && text.contains("사용할 데이터를 선택"), "{text}");
    assert_eq!(f.status(cx).connection(), Connection::Choice);

    f.act(Action::Logout, cx);
    let s = f.status(cx);
    assert!(!s.linked && !s.reauth && s.email.is_empty());
    assert!(!f.dir.0.join(tw_sync::auth::TOKEN_FILE).exists());
    assert_eq!(f.names(), [""]);
    assert_eq!(
        f.act(Action::Sync, cx),
        ("Google 계정으로 동기화를 먼저 연결해 주세요.".into(), true)
    );
    // 앱 정보 없이 빌드했으면 로그인은 안내로 끝난다.
    let (text, error) = f.act(Action::Login, cx);
    assert!(error && text.contains("Client ID"), "{text}");
}

#[gpui_kit::test]
fn lost_login_is_told_once(cx: &mut TestAppContext) {
    let f = fixture("reauth", cx);
    let toasts = |cx: &mut TestAppContext| {
        cx.update(|cx| {
            crate::alert_toast::ToastBoard::global(cx)
                .read(cx)
                .toasts
                .items
                .len()
        })
    };
    cx.update(|cx| DeviceSettings::set(cx, "googleSyncUserEmail", Some(json!(EMAIL))).unwrap());
    assert_eq!(toasts(cx), 0);
    f.service.auth.logout();
    for _ in 0..3 {
        cx.update(|cx| f.service.publish(cx));
    }
    assert!(f.status(cx).reauth);
    assert_eq!(toasts(cx), 1);
}

#[gpui_kit::test]
async fn flush_sends_only_local_changes(cx: &mut TestAppContext) {
    let f = connected("flush", cx);
    f.act(Action::Sync, cx);
    f.other.note(&f.other.first(), "받지 않을 메모");
    f.other.later();
    cx.update(|cx| DeviceSettings::set(cx, "googleSyncAutoSync", Some(json!(true))).unwrap());
    f.service
        .store
        .save_setting(&f.first(), "buffTimerWarnSeconds", Some(&json!(17)))
        .unwrap();
    f.world.tick(3000);
    let uploads = f.world.uploads.get();
    super::flush(false, &cx.to_async()).await;
    assert_eq!(f.world.uploads.get(), uploads + 1);
    assert_eq!(f.note(), json!(""), "끝낼 때는 받지 않는다");
    assert!(f.service.stopping.get());
}

// ---- 설정 카드 ----

#[derive(Default)]
struct FakeActions(std::cell::RefCell<Vec<Action>>);
impl Actions for FakeActions {
    fn run(&self, action: Action, _: &mut App) {
        self.0.borrow_mut().push(action);
    }
}

struct Card {
    window: AnyWindowHandle,
    actions: Rc<FakeActions>,
    board: Entity<CloudBoard>,
}

fn card(cx: &mut TestAppContext) -> Card {
    let opened: Rc<Cell<Option<AnyWindowHandle>>> = Rc::default();
    let (board, actions) = cx.update(|cx| {
        gpui_kit::init(cx);
        crate::game_model::GameModel::init(cx);
        recording::init_without_engine(cx);
        cx.set_global(FeatureRegistry::default());
        WindowRegistry::init(cx);
        crate::app_settings::AppSettings::init(
            Box::new(crate::app_settings::memory::MemorySettings::default()),
            cx,
        );
        let board = CloudBoard::init(cx);
        let actions = Rc::new(FakeActions::default());
        cx.set_global(ActionsHandle(actions.clone()));
        let options = WindowOptions {
            window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds {
                origin: Default::default(),
                size: gpui_kit::size(gpui_kit::px(900.), gpui_kit::px(1600.)),
            })),
            ..Default::default()
        };
        let (handle, view) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| SettingsView::new(window, cx))
        })
        .unwrap();
        view.update(cx, |v, cx| {
            v.select_page(
                crate::features::settings::pages::find("google-sync").unwrap(),
                cx,
            )
        });
        opened.set(Some(handle));
        (board, actions)
    });
    Card {
        window: opened.get().unwrap(),
        actions,
        board,
    }
}

impl Card {
    fn show(&self, status: Status, cx: &mut TestAppContext) {
        self.board.update(cx, |b, cx| {
            b.status = status;
            cx.notify();
        });
        cx.run_until_parked();
    }
    fn click(&self, id: &'static str, cx: &mut TestAppContext) -> Option<Action> {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            window.click(id, cx);
        })
        .unwrap();
        cx.run_until_parked();
        self.actions.0.borrow_mut().pop()
    }
    fn has(&self, id: &'static str, cx: &mut TestAppContext) -> bool {
        cx.update_window(self.window, |_, window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
        .unwrap()
    }
}

fn linked(details: Details) -> Status {
    Status {
        linked: true,
        auto: true,
        email: EMAIL.into(),
        details: Some(details),
        ..Default::default()
    }
}

#[gpui_kit::test]
fn card_offers_the_steps(cx: &mut TestAppContext) {
    let c = card(cx);
    assert!(!c.has("cloud-logout", cx));
    assert_eq!(c.click("cloud-login", cx), Some(Action::Login));
    c.board.update(cx, |b, cx| {
        b.start(Action::Login, cx);
    });
    assert_eq!(c.click("cloud-cancel-login", cx), Some(Action::CancelLogin));
    assert_eq!(
        c.click("cloud-login", cx),
        None,
        "진행 중에는 다시 누를 수 없다"
    );
    c.board.update(cx, |b, cx| b.done(1, Ok(None), cx));

    // 첫 연결: 방법을 골라야 시작할 수 있다.
    let choice = Details {
        connection: Connection::Choice,
        remote_profiles: vec![RemoteProfile {
            id: "r".into(),
            name: "본캐".into(),
            server: 7,
        }],
        ..Default::default()
    };
    c.show(linked(choice.clone()), cx);
    assert_eq!(c.click("cloud-start", cx), None);
    c.click("cloud-method-remote", cx);
    assert_eq!(
        c.click("cloud-start", cx),
        Some(Action::Choose(Choice::Remote))
    );
    // 읽을 수 없는 파일이 생기면 교체는 고를 수 없고 고른 것도 풀린다.
    c.show(
        linked(Details {
            damaged_files: 1,
            ..choice
        }),
        cx,
    );
    assert!(!c.has("cloud-method-remote", cx));
    assert_eq!(c.click("cloud-start", cx), None);
    assert_eq!(c.click("cloud-recheck", cx), Some(Action::Sync));
    c.click("cloud-method-merge", cx);
    assert_eq!(
        c.click("cloud-start", cx),
        Some(Action::Choose(Choice::Merge))
    );
    assert_eq!(
        c.click("cloud-later", cx),
        Some(Action::Choose(Choice::Local))
    );
}

#[gpui_kit::test]
fn card_resolves_reviews(cx: &mut TestAppContext) {
    let c = card(cx);
    let review = |key: &str, reason: &'static str| SyncReview {
        key: key.into(),
        label: "본캐 · 고정 메모".into(),
        current: json!("이 PC"),
        reason,
        candidates: vec![ReviewCandidate {
            id: "c1".into(),
            device: "PC-B".into(),
            changed_at: json!(1_793_750_400_000_i64),
            value: json!({ "긴": "내용" }),
        }],
    };
    c.show(
        linked(Details {
            connection: Connection::Ready,
            backup_available: true,
            reviews: vec![
                review(r#"["setting","p","pinnedNoteText"]"#, "conflict"),
                review(r#"["profile","p","deleted"]"#, "pending-records"),
            ],
            sizing: Some(Sizing {
                deferred_tools: 1,
                ..Default::default()
            }),
            ..Default::default()
        }),
        cx,
    );
    let resolve = |candidate: &str| {
        Some(Action::Resolve {
            key: r#"["setting","p","pinnedNoteText"]"#.into(),
            candidate: candidate.into(),
        })
    };
    assert_eq!(c.click("cloud-review-0-0", cx), resolve("c1"));
    assert_eq!(c.click("cloud-review-0-local", cx), resolve("local"));
    assert!(c.has("cloud-review-0-0-detail", cx));
    assert!(!c.has("cloud-review-1-0", cx) && !c.has("cloud-review-1-local", cx));
    assert_eq!(c.click("cloud-sync-now", cx), Some(Action::Sync));
    assert_eq!(c.click("cloud-auto", cx), Some(Action::SetAuto(false)));
    assert_eq!(c.click("cloud-backup", cx), Some(Action::ShowBackup));
    assert_eq!(c.click("cloud-logout", cx), Some(Action::Logout));
}
