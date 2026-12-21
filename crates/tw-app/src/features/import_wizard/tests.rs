//! 가져오기 마법사 UI 테스트 (가짜 시스템 기능, 임시 데이터 폴더).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    App, AppContext as _, Bounds, Entity, Point, TestAppContext, WindowBounds, WindowHandle,
    WindowOptions, px, size,
};
use serde_json::json;
use tw_import::backup::BackupReport;
use tw_import::cleanup::{Autorun, CleanupPlan, UninstallInfo};
use tw_import::install::{Decision, ImportSummary};
use tw_import::snapshot::Snapshot;
use tw_import::sources::{LegacySource, SourceKind};

use super::{CleanupAction, ImportView, Step, ZipUse};
use crate::import_flow::{self, Prepared, ResultView};
use crate::import_host::{ImportHost, ImportHostHandle, Preparer};
use crate::recording;

struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn temp(name: &str) -> Temp {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("tw-wizard-{name}-{}-{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    Temp(dir)
}

fn source(dir: &str, db: bool) -> LegacySource {
    LegacySource {
        kind: SourceKind::Installer,
        dir: PathBuf::from(dir),
        has_database: db,
        database_bytes: if db { 78_000_000 } else { 0 },
        has_config: true,
        last_modified: None,
    }
}

struct Fake {
    data: PathBuf,
    running: Cell<bool>,
    /// 다음 준비 결과
    next: Arc<Mutex<Option<Result<Decision, String>>>>,
    restarted: Cell<bool>,
    done: RefCell<Vec<CleanupAction>>,
}

impl ImportHost for Fake {
    fn data_dir(&self) -> PathBuf {
        self.data.clone()
    }
    fn sources(&self) -> Vec<LegacySource> {
        vec![
            source("C:/a/twOverlay", true),
            source("C:/b/tw-overlay", false),
        ]
    }
    fn old_app_running(&self) -> bool {
        self.running.get()
    }
    fn preparer(&self) -> Preparer {
        let next = self.next.clone();
        let data = self.data.clone();
        Box::new(move |source| {
            let decision = next.lock().unwrap().take().unwrap()?;
            let staging = data.join(import_flow::STAGING).join("snapshot");
            std::fs::create_dir_all(&staging).unwrap();
            std::fs::write(staging.join("app-data.db"), b"").unwrap();
            Ok(Prepared {
                source,
                snapshot: Snapshot {
                    database: staging.join("app-data.db"),
                    schema_version: 9,
                    migration: String::new(),
                    bytes: 1,
                },
                fingerprint: "fp".into(),
                device: Some("dev".into()),
                summary: ImportSummary {
                    profiles: vec![("일번".into(), Some("7".into())), ("".into(), None)],
                    diary_days: 112,
                    diary_first: Some("2026-08-01".into()),
                    diary_last: Some("2026-12-04".into()),
                    activities: 7337,
                    pending_sessions: 1,
                },
                decision,
                backup: BackupReport {
                    path: data.join("backups/twOverlay-x.zip"),
                    files: 415,
                    bytes: 1,
                    unreadable: Vec::new(),
                },
            })
        })
    }
    fn restart(&self, _: &mut App) {
        self.restarted.set(true);
    }
    fn cleanup_plan(&self, r: &ResultView) -> Result<CleanupPlan, String> {
        assert!(r.success);
        Ok(CleanupPlan {
            uninstaller: Some(UninstallInfo {
                key: "k".into(),
                display_name: "twOverlay 3.4.2".into(),
                display_version: "3.4.2".into(),
                uninstall_string: "\"C:/u.exe\" /S".into(),
            }),
            open_store_settings: false,
            autorun: Autorun {
                run_names: vec!["com.filbertlab.twoverlay".into()],
                files: Vec::new(),
            },
        })
    }
    fn run_uninstaller(&self, _: &UninstallInfo) -> Result<(), String> {
        self.done.borrow_mut().push(CleanupAction::Uninstall);
        Ok(())
    }
    fn open_store_settings(&self) -> Result<(), String> {
        self.done.borrow_mut().push(CleanupAction::StoreSettings);
        Ok(())
    }
    fn remove_autorun(&self, _: &Autorun) -> Result<(), String> {
        self.done.borrow_mut().push(CleanupAction::Autorun);
        Ok(())
    }
}

fn setup(cx: &mut TestAppContext, t: &Temp) -> Rc<Fake> {
    let fake = Rc::new(Fake {
        data: t.0.clone(),
        running: Cell::new(false),
        next: Arc::new(Mutex::new(None)),
        restarted: Cell::new(false),
        done: RefCell::new(Vec::new()),
    });
    let host = fake.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        cx.set_global(ImportHostHandle(host));
    });
    fake
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<ImportView>, Entity<ImportView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(620.), px(1600.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |_, cx| cx.new(ImportView::new))
            .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<ImportView>, ids: &[&'static str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            window.click(*id, cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: WindowHandle<ImportView>, id: &'static str) -> bool {
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

#[gpui_kit::test]
fn prepares_queues_and_restarts(cx: &mut TestAppContext) {
    let t = temp("queue");
    let fake = setup(cx, &t);
    fake.running.set(true);
    let (handle, view) = open(cx);
    assert!(visible(cx, handle, "source-0"));
    assert!(visible(cx, handle, "old-running"));
    click(cx, handle, &["next"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.step, Step::Choose);
        assert_eq!(
            v.error.as_deref(),
            Some("TW-Overlay가 실행 중입니다. 종료한 뒤 다시 가져와 주세요.")
        );
    });
    // 설정만 있는 후보는 고를 수는 있지만 가져올 수 없다.
    fake.running.set(false);
    click(cx, handle, &["recheck", "source-1", "next"]);
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.error.as_deref(),
            Some("가져올 TW-Overlay 데이터가 없습니다.")
        );
    });
    *fake.next.lock().unwrap() = Some(Ok(Decision::Fresh));
    click(cx, handle, &["source-0", "next"]);
    assert!(visible(cx, handle, "working"));
    cx.run_until_parked();
    assert!(visible(cx, handle, "summary"));
    view.read_with(cx, |v, _| {
        let Step::Review(p) = &v.step else {
            panic!("확인 단계가 아닙니다");
        };
        assert_eq!(p.source.dir, PathBuf::from("C:/a/twOverlay"));
    });
    click(cx, handle, &["apply"]);
    assert!(visible(cx, handle, "queued"));
    assert!(import_flow::has_pending(&t.0));
    click(cx, handle, &["restart"]);
    assert!(fake.restarted.get());
    // 취소하면 준비한 사본을 지운다.
    click(cx, handle, &["cancel-queue"]);
    assert!(!import_flow::has_pending(&t.0));
    view.read_with(cx, |v, _| assert_eq!(v.step, Step::Choose));
    // 다시 열면 대기 중인 가져오기를 이어서 보인다.
    *fake.next.lock().unwrap() = Some(Ok(Decision::Fresh));
    click(cx, handle, &["next"]);
    cx.run_until_parked();
    click(cx, handle, &["apply"]);
    let (handle2, _) = open(cx);
    assert!(visible(cx, handle2, "queued"));
}

#[gpui_kit::test]
fn replace_needs_consent_and_errors_return_to_choose(cx: &mut TestAppContext) {
    let t = temp("replace");
    let fake = setup(cx, &t);
    let (handle, view) = open(cx);
    *fake.next.lock().unwrap() = Some(Err("기존 데이터가 손상되었습니다: x".into()));
    click(cx, handle, &["next"]);
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.step, Step::Choose);
        assert_eq!(v.error.as_deref(), Some("기존 데이터가 손상되었습니다: x"));
    });

    *fake.next.lock().unwrap() = Some(Ok(Decision::Replace { previous: None }));
    click(cx, handle, &["next"]);
    cx.run_until_parked();
    assert!(visible(cx, handle, "decision"));
    click(cx, handle, &["apply"]);
    view.read_with(cx, |v, _| {
        assert!(matches!(v.step, Step::Review(_)));
        assert!(v.error.is_some());
    });
    click(cx, handle, &["confirm-replace", "apply"]);
    assert!(visible(cx, handle, "queued"));

    // 이미 가져온 원본은 적용 단추가 없다.
    click(cx, handle, &["cancel-queue"]);
    *fake.next.lock().unwrap() = Some(Ok(Decision::AlreadyImported));
    click(cx, handle, &["next"]);
    cx.run_until_parked();
    assert!(visible(cx, handle, "already"));
    assert!(!visible(cx, handle, "apply"));
}

#[gpui_kit::test]
fn shows_result_once_and_runs_cleanup(cx: &mut TestAppContext) {
    let t = temp("result");
    let fake = setup(cx, &t);
    std::fs::write(
        t.0.join(import_flow::RESULT),
        json!({"version": 1, "kind": "installer", "dir": "C:/a/twOverlay", "success": true,
            "imported": ["프로필 2개"], "notImported": ["Google Drive 연결: TWeak에서 다시 로그인해 주세요."],
            "seen": false})
        .to_string(),
    )
    .unwrap();
    let (handle, view) = open(cx);
    assert!(visible(cx, handle, "result-summary"));
    // Google 연결은 못 옮긴 것이 아니라 마무리에 둔다. 처리 내역은 접혀 있다.
    assert!(!visible(cx, handle, "not-imported"));
    assert!(visible(cx, handle, "connect-google"));
    assert!(!visible(cx, handle, "imported"));
    assert!(!visible(cx, handle, "import-again"));
    click(cx, handle, &["result-details"]);
    assert!(visible(cx, handle, "imported"));
    // 한 번 보이면 본 것으로 적는다.
    assert!(import_flow::load_result(&t.0).unwrap().seen);
    click(cx, handle, &["cleanup-uninstall"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.dialog, Some(CleanupAction::Uninstall))
    });
    click(cx, handle, &["dialog-ok", "cleanup-autorun", "dialog-ok"]);
    assert_eq!(
        *fake.done.borrow(),
        vec![CleanupAction::Uninstall, CleanupAction::Autorun]
    );
    view.read_with(cx, |v, _| assert!(v.notice.as_ref().is_some_and(|n| n.1)));
    // "완료"는 창을 닫는다.
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("result-close", cx);
    })
    .unwrap();
    assert!(cx.update(|cx| cx.windows().is_empty()));
    // 다시 열어도 결과가 먼저 나오고, 여기서 다시 가져올 수 있다.
    let (handle2, view2) = open(cx);
    assert!(visible(cx, handle2, "result-summary"));
    click(cx, handle2, &["import-again"]);
    view2.read_with(cx, |v, _| assert_eq!(v.step, Step::Choose));
    click(cx, handle2, &["show-result"]);
    assert!(visible(cx, handle2, "result-summary"));
}

#[gpui_kit::test]
fn result_shows_what_is_missing_and_retries_failures(cx: &mut TestAppContext) {
    let t = temp("missing");
    setup(cx, &t);
    let write = |success: bool, missing: &str| {
        std::fs::write(
            t.0.join(import_flow::RESULT),
            json!({"version": 1, "kind": "installer", "dir": "C:/a/twOverlay", "success": success,
                "imported": [], "notImported": [missing], "seen": false})
            .to_string(),
        )
        .unwrap();
    };
    write(true, "도구 화면 저장 값(계산기 설정 등): x");
    let (handle, _) = open(cx);
    assert!(visible(cx, handle, "not-imported"));
    assert!(
        visible(cx, handle, "pick-zip"),
        "빠진 값을 채울 길을 바로 보인다"
    );
    write(false, "가져오지 못했습니다: x");
    let (handle, view) = open(cx);
    assert!(visible(cx, handle, "not-imported"));
    assert!(!visible(cx, handle, "connect-google"));
    click(cx, handle, &["back-home"]);
    view.read_with(cx, |v, _| assert_eq!(v.step, Step::Choose));
}

/// 기존 앱 "백업 만들기"와 같은 모양의 ZIP
fn legacy_zip(t: &Temp, name: &str, values: serde_json::Value) -> PathBuf {
    let dir = t.0.join(format!("{name}-src"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("renderer-storage.json"),
        json!({"schemaVersion": 1, "values": values}).to_string(),
    )
    .unwrap();
    let zip = t.0.join(format!("{name}.zip"));
    tw_import::backup::backup_folder(&dir, &zip, &tw_core::local_time::FixedOffset::KST).unwrap();
    zip
}

#[gpui_kit::test]
fn tool_values_come_from_chosen_backup_zip(cx: &mut TestAppContext) {
    use crate::tool_store::{MemoryToolStore, ToolStoreHandle};
    let t = temp("zip");
    let fake = setup(cx, &t);
    let tools = Rc::new(MemoryToolStore::default());
    tools
        .values
        .borrow_mut()
        .insert("tc_qty".into(), "99".into());
    let handle_store = tools.clone();
    cx.update(|cx| cx.set_global(ToolStoreHandle(handle_store)));
    let good = legacy_zip(&t, "good", json!({"tc_qty": "7", "tc_to": "5"}));
    let odd = legacy_zip(&t, "odd", json!({"token": "x"}));
    let (handle, view) = open(cx);

    // 가져올 데이터가 있으면 처음 화면에는 두지 않는다 (확인 단계에서 고른다)
    assert!(!visible(cx, handle, "pick-zip"));
    // 바로 채우기: 없는 값만 넣는다
    view.update(cx, |v, cx| {
        v.zip_picked(good.clone(), ZipUse::FillNow, cx);
        assert!(v.renderer_busy);
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        let (text, ok) = v.renderer_notice.clone().unwrap();
        assert!(ok && !v.renderer_busy);
        assert!(
            text.starts_with("도구 화면 저장 값 1개를 가져왔습니다. 이미 쓰던 값 1개는 그대로")
        );
    });
    assert_eq!(tools.values.borrow()["tc_qty"], "99");
    assert_eq!(tools.values.borrow()["tc_to"], "5");

    // 확인 단계: 함께 가져올 파일로 적어 둔다. 잘못된 파일은 고르지 못한다
    *fake.next.lock().unwrap() = Some(Ok(Decision::Fresh));
    click(cx, handle, &["next"]);
    cx.run_until_parked();
    assert!(!visible(cx, handle, "zip-notice"));
    view.update(cx, |v, cx| v.zip_picked(odd, ZipUse::WithImport, cx));
    cx.run_until_parked();
    assert!(visible(cx, handle, "zip-notice"));
    assert!(!visible(cx, handle, "zip-chosen"));
    view.update(cx, |v, cx| {
        v.zip_picked(good.clone(), ZipUse::WithImport, cx)
    });
    cx.run_until_parked();
    assert!(visible(cx, handle, "zip-chosen"));
    assert!(!visible(cx, handle, "zip-notice"));
    click(cx, handle, &["drop-zip"]);
    assert!(!visible(cx, handle, "zip-chosen"));
    view.update(cx, |v, cx| {
        v.zip_picked(good.clone(), ZipUse::WithImport, cx)
    });
    // 읽는 중에는 적용하지 않는다
    view.update(cx, |v, cx| {
        v.apply(cx);
        assert!(matches!(v.step, Step::Review(_)));
    });
    cx.run_until_parked();
    click(cx, handle, &["apply"]);
    let pending: serde_json::Value = serde_json::from_str(
        &std::fs::read_to_string(t.0.join(import_flow::STAGING).join("pending.json")).unwrap(),
    )
    .unwrap();
    assert_eq!(pending["rendererZip"], json!(good.to_string_lossy()));
    // 함께 가져오기는 다시 시작할 때 적용하므로 지금 값은 그대로다
    assert_eq!(tools.values.borrow()["tc_qty"], "99");
}
