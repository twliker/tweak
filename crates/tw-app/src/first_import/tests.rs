//! 처음 가져오기 테스트 (가짜 시스템 기능, 임시 폴더의 합성 기록).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, App, AppContext as _, ElementId, TestAppContext};
use tw_core::local_time::FixedOffset;
use tw_import::cleanup::{Autorun, CleanupPlan, UninstallInfo};
use tw_import::sources::{LegacySource, SourceKind};
use tw_import::{ImportError, ProcessProbe};

use super::{POLL, candidates, open};
use crate::app_settings::AppSettings;
use crate::app_settings::memory::MemorySettings;
use crate::import_flow::tests::{Temp, legacy};
use crate::import_flow::{self, Prepared, ResultView};
use crate::import_host::{ImportHost, Preparer};
use crate::recording;

struct Idle;
impl ProcessProbe for Idle {
    fn running(&self) -> Option<Vec<String>> {
        Some(Vec::new())
    }
}

struct Fake {
    data: PathBuf,
    sources: RefCell<Vec<LegacySource>>,
    running: Cell<bool>,
    fail: Arc<Mutex<Option<String>>>,
}

impl ImportHost for Fake {
    fn data_dir(&self) -> PathBuf {
        self.data.clone()
    }
    fn sources(&self) -> Vec<LegacySource> {
        self.sources.borrow().clone()
    }
    fn old_app_running(&self) -> bool {
        self.running.get()
    }
    fn preparer(&self) -> Preparer {
        let (data, fail) = (self.data.clone(), self.fail.clone());
        Box::new(move |source| -> Result<Prepared, String> {
            if let Some(e) = fail.lock().unwrap().take() {
                return Err(e);
            }
            static LOCAL: FixedOffset = FixedOffset::KST;
            import_flow::prepare(
                &source,
                &data,
                &Idle,
                recording::validate_store,
                &LOCAL,
                1_796_439_600_000,
            )
        })
    }
    fn restart(&self, _: &mut App) {
        panic!("다시 시작하지 않는다");
    }
    fn cleanup_plan(&self, _: &ResultView) -> Result<CleanupPlan, String> {
        unreachable!()
    }
    fn run_uninstaller(&self, _: &UninstallInfo) -> Result<(), String> {
        unreachable!()
    }
    fn open_store_settings(&self) -> Result<(), String> {
        unreachable!()
    }
    fn remove_autorun(&self, _: &Autorun) -> Result<(), String> {
        unreachable!()
    }
}

fn setup(cx: &mut TestAppContext, t: &Temp) -> Rc<Fake> {
    cx.update(|cx| {
        gpui_kit::init(cx);
        AppSettings::init(Box::new(MemorySettings::default()), cx);
    });
    let data = t.0.join("TWeak");
    std::fs::create_dir_all(&data).unwrap();
    Rc::new(Fake {
        data,
        sources: RefCell::new(vec![legacy(t)]),
        running: Cell::new(false),
        fail: Arc::default(),
    })
}

/// 창을 열고, 앱을 이어서 켠 횟수를 돌려준다.
fn start(cx: &mut TestAppContext, fake: &Rc<Fake>) -> (AnyWindowHandle, Rc<Cell<usize>>) {
    let booted = Rc::new(Cell::new(0));
    let (host, count) = (fake.clone(), booted.clone());
    let handle = cx.update(|cx| {
        open(
            candidates(&fake.data, &**fake, false),
            host,
            move |_| count.set(count.get() + 1),
            cx,
        )
        .unwrap()
    });
    (handle, booted)
}

fn click(cx: &mut TestAppContext, handle: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &'static str) -> bool {
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn tick(cx: &mut TestAppContext) {
    cx.executor().advance_clock(POLL);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn waits_for_the_old_app_then_imports_without_a_restart(cx: &mut TestAppContext) {
    let t = Temp::new("first");
    let fake = setup(cx, &t);
    fake.running.set(true);
    let (handle, booted) = start(cx, &fake);
    cx.run_until_parked();
    tick(cx);
    assert!(visible(cx, handle, "first-import-skip"));
    assert_eq!(booted.get(), 0);
    assert!(
        !fake.data.join("app-data.db").exists(),
        "기다리는 동안 기록을 만들지 않는다"
    );

    fake.running.set(false);
    tick(cx);
    assert_eq!(booted.get(), 1);
    assert!(cx.update(|cx| cx.windows().is_empty()));
    assert!(fake.data.join("app-data.db").is_file());
    assert!(!fake.data.join(import_flow::STAGING).exists());
    let result = import_flow::load_result(&fake.data).unwrap();
    assert!(result.success && !result.seen, "결과는 마법사가 보여 준다");
    assert_eq!(
        std::fs::read_dir(fake.data.join("backups"))
            .unwrap()
            .count(),
        1,
        "원본 백업을 남긴다"
    );
    let source = &fake.sources.borrow()[0];
    assert!(
        source.dir.join("app-data.db").is_file(),
        "원본은 그대로 둔다"
    );
    // 가져온 단축키가 바로 쓰인다.
    cx.update(|cx| {
        assert_ne!(
            AppSettings::get(cx).hotkeys,
            tw_core::Settings::default().hotkeys
        );
    });
    // 다음부터는 저절로 하지 않는다.
    assert!(candidates(&fake.data, &*fake, false).is_empty());
}

#[gpui_kit::test]
fn failure_can_be_retried_or_skipped(cx: &mut TestAppContext) {
    let t = Temp::new("first-fail");
    let fake = setup(cx, &t);
    *fake.fail.lock().unwrap() = Some("기존 데이터가 손상되었습니다: x".into());
    let (handle, booted) = start(cx, &fake);
    cx.run_until_parked();
    assert!(visible(cx, handle, "first-import-retry"));
    assert_eq!(booted.get(), 0);

    // 확인한 뒤 기존 앱을 다시 켰으면 실패로 보지 않고 다시 기다린다.
    *fake.fail.lock().unwrap() = Some(ImportError::OldAppRunning.to_string());
    fake.running.set(false);
    click(cx, handle, "first-import-retry");
    cx.run_until_parked();
    assert_eq!(booted.get(), 1);

    let t = Temp::new("first-skip");
    let fake = setup_again(&t);
    fake.running.set(true);
    let (handle, booted) = start(cx, &fake);
    cx.run_until_parked();
    click(cx, handle, "first-import-skip");
    cx.run_until_parked();
    assert_eq!(booted.get(), 1);
    fake.running.set(false);
    tick(cx);
    assert_eq!(
        booted.get(),
        1,
        "가져오지 않기로 했으면 기다리기를 그만둔다"
    );
    assert!(!fake.data.join("app-data.db").exists());
}

fn setup_again(t: &Temp) -> Rc<Fake> {
    let data = t.0.join("TWeak");
    std::fs::create_dir_all(&data).unwrap();
    Rc::new(Fake {
        data,
        sources: RefCell::new(vec![legacy(t)]),
        running: Cell::new(false),
        fail: Arc::default(),
    })
}

#[gpui_kit::test]
fn asks_which_record_when_there_are_two(cx: &mut TestAppContext) {
    let t = Temp::new("first-two");
    let fake = setup(cx, &t);
    let store = LegacySource {
        kind: SourceKind::Store,
        ..fake.sources.borrow()[0].clone()
    };
    let empty = LegacySource {
        has_database: false,
        ..store.clone()
    };
    fake.sources.borrow_mut().extend([store, empty]);
    assert_eq!(
        candidates(&fake.data, &*fake, false).len(),
        2,
        "기록이 없는 폴더는 뺀다"
    );
    assert!(
        candidates(&fake.data, &*fake, true).is_empty(),
        "시험 실행에서는 하지 않는다"
    );
    let (handle, booted) = start(cx, &fake);
    cx.run_until_parked();
    assert_eq!(booted.get(), 0, "고르기 전에는 가져오지 않는다");
    click(cx, handle, ("first-import-source", 1usize));
    cx.run_until_parked();
    assert_eq!(booted.get(), 1);
    assert_eq!(
        import_flow::load_result(&fake.data).unwrap().kind,
        SourceKind::Store
    );
}
