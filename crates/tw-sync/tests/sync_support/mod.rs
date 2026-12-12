//! 동기화 스케줄러 시험 도구: 메모리 안의 클라우드, 가상 시각, 프로필 저장소를 가진 가짜 PC.
//!
//! `tw-app`의 동기화 서비스 테스트도 다른 PC 역할로 쓴다.
//! 네트워크·실제 계정은 쓰지 않는다. 저장소는 메모리 DB이고, 되돌린 DB 시험만 임시 폴더의 파일을 연다.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashSet};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use serde_json::{Value, json};
use tw_store::diary::DiaryDb;
use tw_store::profiles::{
    ClockStamp, DEFAULT_PROFILE_ID, ProfileClock, ProfileDefaults, ProfileOptions, ProfileStore,
    ProfileUpdate, RandomIds, create_new_store,
    keys::{PROFILE_SETTING_KEYS, SHARED_SETTING_KEYS},
    parse_profile_defaults,
};
use tw_sync::SyncError;
use tw_sync::coordinator::*;
use tw_sync::drive::{DriveFile, Scan, Uploaded, file_name};

const ASSETS: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/data");

pub struct Entry {
    pub file: DriveFile,
    pub envelope: Value,
    pub at: u64,
}

/// 여러 PC가 함께 쓰는 클라우드와 시각
pub struct World {
    pub now: Cell<i64>,
    pub cloud: RefCell<BTreeMap<String, Entry>>,
    pub revision: Cell<u64>,
    allocated: Cell<u64>,
    pub uploads: Cell<u32>,
    pub scans: Cell<u32>,
    pub downloads: Cell<u32>,
    /// 올리면 429 (60초 대기)
    pub fail_upload: Cell<bool>,
    /// 저장은 되지만 응답을 잃는다
    pub lose_ack: Cell<bool>,
    /// 올린 판을 알려 주지 않는다
    pub omit_meta: Cell<bool>,
    pub offline: Cell<bool>,
    /// 확인하면 429 (값은 Retry-After ms)
    pub limit_scan: Cell<Option<f64>>,
    pub damaged: RefCell<HashSet<String>>,
    pub scan_closed: Cell<bool>,
    pub upload_closed: Cell<bool>,
}

impl World {
    pub fn new() -> Rc<Self> {
        Rc::new(World {
            now: Cell::new(1_793_750_400_000),
            cloud: RefCell::default(),
            revision: Cell::default(),
            allocated: Cell::default(),
            uploads: Cell::default(),
            scans: Cell::default(),
            downloads: Cell::default(),
            fail_upload: Cell::default(),
            lose_ack: Cell::default(),
            omit_meta: Cell::default(),
            offline: Cell::default(),
            limit_scan: Cell::default(),
            damaged: RefCell::default(),
            scan_closed: Cell::default(),
            upload_closed: Cell::default(),
        })
    }

    pub fn tick(&self, ms: i64) {
        self.now.set(self.now.get() + ms);
    }

    pub fn next_revision(&self) -> u64 {
        self.revision.set(self.revision.get() + 1);
        self.revision.get()
    }

    pub fn clear_cloud(&self) {
        self.cloud.borrow_mut().clear();
        self.next_revision();
    }

    pub fn put(&self, id: &str, envelope: Value) -> String {
        let at = self.next_revision();
        let device = envelope["device"].as_str().unwrap();
        let file = DriveFile {
            id: id.into(),
            name: file_name(device),
            version: Some(at.to_string()),
            md5_checksum: Some(at.to_string()),
            app_properties: [("twProfileSync", "1"), ("device", device)]
                .map(|(k, v)| (k.to_string(), v.to_string()))
                .into(),
            ..Default::default()
        };
        self.cloud
            .borrow_mut()
            .insert(id.into(), Entry { file, envelope, at });
        at.to_string()
    }

    /// 이 기기가 올린 본문
    pub fn published(&self, device: &str) -> Value {
        self.cloud
            .borrow()
            .values()
            .find(|e| e.envelope["device"] == device)
            .expect("올린 파일")
            .envelope
            .clone()
    }

    pub fn file_of(&self, device: &str) -> String {
        let cloud = self.cloud.borrow();
        let found = cloud.iter().find(|(_, e)| e.envelope["device"] == device);
        found.expect("올린 파일").0.clone()
    }
}

fn bump(c: &Cell<u32>) {
    c.set(c.get() + 1);
}

async fn opened(closed: &Cell<bool>) {
    std::future::poll_fn(|_| {
        if closed.get() {
            Poll::Pending
        } else {
            Poll::Ready(())
        }
    })
    .await
}

pub struct MemoryDrive(pub Rc<World>);

impl Transport for MemoryDrive {
    fn scan(&self, cursor: Option<String>) -> LocalFuture<'_, Result<Scan, SyncError>> {
        Box::pin(async move {
            let w = &self.0;
            bump(&w.scans);
            opened(&w.scan_closed).await;
            if w.offline.get() {
                return Err(SyncError::Network("offline fixture".into()));
            }
            if let Some(retry_after_ms) = w.limit_scan.get() {
                return Err(SyncError::Drive {
                    message: "account quota fixture".into(),
                    status: 429,
                    retry_after_ms,
                });
            }
            let since = cursor.as_ref().map(|c| c.parse::<u64>().unwrap());
            Ok(Scan {
                files: w
                    .cloud
                    .borrow()
                    .values()
                    .filter(|e| since.is_none_or(|s| e.at > s))
                    .map(|e| e.file.clone())
                    .collect(),
                removed: vec![],
                cursor: w.revision.get().to_string(),
                full: since.is_none(),
            })
        })
    }

    fn download(&self, file: DriveFile) -> LocalFuture<'_, Result<Value, SyncError>> {
        Box::pin(async move {
            bump(&self.0.downloads);
            if self.0.damaged.borrow().contains(&file.id) {
                return Err(SyncError::InvalidFile("damaged".into()));
            }
            Ok(self.0.cloud.borrow()[&file.id].envelope.clone())
        })
    }

    fn allocate(&self) -> LocalFuture<'_, Result<String, SyncError>> {
        Box::pin(async move {
            self.0.allocated.set(self.0.allocated.get() + 1);
            Ok(format!("file-{}", self.0.allocated.get()))
        })
    }

    fn upload(
        &self,
        id: String,
        envelope: Arc<Value>,
        existing: bool,
        _expected_version: Option<String>,
        before_send: Check,
    ) -> LocalFuture<'_, Result<Uploaded, SyncError>> {
        Box::pin(async move {
            let w = &self.0;
            before_send()?;
            bump(&w.uploads);
            if w.fail_upload.get() {
                return Err(SyncError::Drive {
                    message: "quota fixture".into(),
                    status: 429,
                    retry_after_ms: 60_000.0,
                });
            }
            opened(&w.upload_closed).await;
            let prior = w
                .cloud
                .borrow()
                .get(&id)
                .map(|e| e.envelope["device"].clone());
            assert_eq!(
                existing,
                prior.is_some(),
                "있던 파일만 갱신하고 새 파일은 정한 ID로 만든다"
            );
            if let Some(device) = prior {
                assert_eq!(device, envelope["device"], "다른 PC의 파일에는 쓰지 않는다");
            }
            let version = w.put(&id, (*envelope).clone());
            if w.lose_ack.take() {
                return Err(SyncError::msg("upload response lost"));
            }
            Ok(if w.omit_meta.get() {
                Uploaded::default()
            } else {
                Uploaded {
                    version: Some(version.clone()),
                    md5_checksum: Some(version),
                }
            })
        })
    }

    fn cancel(&self) {}
}

struct Clock(Rc<World>);

impl ProfileClock for Clock {
    fn stamp(&self) -> ClockStamp {
        ClockStamp {
            utc_ms: self.0.now.get(),
            source: "unverified".into(),
            uncertainty_ms: None,
        }
    }
    fn now_ms(&self) -> i64 {
        self.0.now.get()
    }
}

/// 가짜 화면: 로그인 계정·설정과 부른 횟수
pub struct State {
    pub account: RefCell<Option<String>>,
    pub enabled: Cell<bool>,
    pub auto: Cell<bool>,
    pub active: RefCell<Option<String>>,
    pub settings: RefCell<Option<String>>,
    pub dirty_editor: Cell<bool>,
    pub quitting: Cell<bool>,
    pub tool_busy: RefCell<Option<String>>,
    pub active_reads: Cell<u32>,
    pub backups: Cell<u32>,
    /// 첫 연결을 마친 결과
    pub imports: RefCell<Vec<bool>>,
    pub applies: Cell<u32>,
    pub selections: Cell<u32>,
    pub reports: RefCell<Vec<String>>,
}

impl State {
    pub fn set_account(&self, email: &str) {
        *self.account.borrow_mut() = Some(email.into());
    }
}

struct FakeHooks {
    state: Rc<State>,
    store: &'static ProfileStore<'static>,
}

impl Hooks for FakeHooks {
    fn account(&self) -> Option<String> {
        self.state.account.borrow().clone()
    }
    fn enabled(&self) -> bool {
        self.state.enabled.get()
    }
    fn auto(&self) -> bool {
        self.state.auto.get()
    }
    fn active_profile(&self) -> Option<String> {
        bump(&self.state.active_reads);
        self.state.active.borrow().clone()
    }
    fn settings_profile(&self) -> Option<String> {
        self.state.settings.borrow().clone()
    }
    fn ready(&self) -> bool {
        true
    }
    fn before_import(&self, _: Choice) -> LocalFuture<'_, Result<(), SyncError>> {
        bump(&self.state.backups);
        Box::pin(async { Ok(()) })
    }
    fn finish_import(&self, committed: bool) -> LocalFuture<'_, ()> {
        self.state.imports.borrow_mut().push(committed);
        Box::pin(async {})
    }
    fn apply(
        &self,
        action: ApplyAction,
        reselect: Reselect,
        deleting: Option<String>,
    ) -> LocalFuture<'_, Outcome> {
        Box::pin(async move {
            let s = &self.state;
            if deleting.is_some() && deleting == *s.settings.borrow() && s.dirty_editor.get() {
                return Err(SyncError::msg("fixture dirty profile editor"));
            }
            if s.quitting.get() {
                return Err(SyncError::msg("fixture quitting"));
            }
            if let Some(editor) = s.tool_busy.borrow().clone() {
                return Err(SyncError::ApplyDeferred(editor));
            }
            bump(&s.applies);
            let active = s.active.borrow().clone();
            let select = match &reselect {
                Reselect::No => false,
                Reselect::Always => true,
                Reselect::IfActive(id) => active.as_ref() == Some(id),
            };
            if select {
                bump(&s.selections);
                *s.active.borrow_mut() = None;
            }
            action(&ApplyContext {
                active: s.active.borrow().clone(),
                settings: s.settings.borrow().clone(),
                reuse_placeholder: true,
            })?;
            self.store.ensure_empty_profile()?;
            Ok(None)
        })
    }
    fn changed(&self) {}
    fn report(&self, message: &str) {
        self.state.reports.borrow_mut().push(message.into());
    }
}

/// 빌려 쓰는 순서대로 돌려주는 저장소. [`Pc`]의 마지막 필드라 다른 참조가 모두 없어진 뒤 해제한다.
struct Owned {
    store: *mut ProfileStore<'static>,
    options: *mut ProfileOptions,
    db: *mut DiaryDb,
}

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: `open`이 `Box::leak`으로 만든 포인터이고, 이 값을 빌린 스케줄러는 먼저 해제됐다.
        unsafe {
            drop(Box::from_raw(self.store));
            drop(Box::from_raw(self.options));
            drop(Box::from_raw(self.db));
        }
    }
}

pub struct Pc {
    pub world: Rc<World>,
    pub sync: Rc<Coordinator>,
    pub state: Rc<State>,
    pub store: &'static ProfileStore<'static>,
    pub db: &'static DiaryDb,
    _owned: Owned,
}

fn defaults() -> ProfileDefaults {
    let text = std::fs::read_to_string(format!("{ASSETS}/profile-defaults.json")).unwrap();
    ProfileDefaults {
        values: parse_profile_defaults(&text).unwrap(),
        homework: tw_store::checklist::load_default_items(Path::new(ASSETS)).unwrap(),
    }
}

impl Pc {
    /// `named`면 이름·서버를 정한 프로필이 있는 PC, 아니면 처음 설치한 PC.
    pub fn new(world: &Rc<World>, device: &str, named: bool) -> Pc {
        let db = create_new_store(Path::new(":memory:"), &defaults(), world.now.get()).unwrap();
        if named {
            // 프로필 ID는 PC마다 다르다. 같은 ID는 같은 캐릭터로 동기화된다.
            let (id, conn) = (format!("profile-{device}"), db.connection());
            conn.execute_batch("PRAGMA foreign_keys=OFF").unwrap();
            for (table, column) in [
                ("play_profiles", "id"),
                ("profile_settings", "profile_id"),
                ("profile_homework", "profile_id"),
            ] {
                let sql = format!("UPDATE {table} SET {column}=?1 WHERE {column}=?2");
                conn.execute(&sql, [id.as_str(), DEFAULT_PROFILE_ID])
                    .unwrap();
            }
            conn.execute("UPDATE play_profiles SET name=?", [device])
                .unwrap();
            conn.execute(
                "INSERT INTO profile_settings VALUES(?,'userServer','7')",
                [id],
            )
            .unwrap();
            conn.execute_batch("PRAGMA foreign_keys=ON").unwrap();
        }
        Self::open(world, device, db)
    }

    /// 이 DB 파일로 다시 켠 PC
    pub fn restored(world: &Rc<World>, device: &str, path: &Path) -> Pc {
        Self::open(world, device, DiaryDb::open_existing(path).unwrap())
    }

    fn open(world: &Rc<World>, device: &str, db: DiaryDb) -> Pc {
        let db: *mut DiaryDb = Box::leak(Box::new(db));
        let options: *mut ProfileOptions = Box::leak(Box::new(ProfileOptions {
            device_id: device.into(),
            defaults: defaults(),
            clock: Box::new(Clock(world.clone())),
            ids: Box::new(RandomIds),
        }));
        // SAFETY: 방금 만든 포인터이고 `Owned`가 해제할 때까지 움직이지 않는다.
        let (db_ref, options_ref) = unsafe { (&*db, &*options) };
        let store: *mut ProfileStore<'static> =
            Box::leak(Box::new(ProfileStore::open(db_ref, options_ref).unwrap()));
        // SAFETY: 위와 같다.
        let store_ref: &'static ProfileStore<'static> = unsafe { &*store };
        let state = Rc::new(State {
            account: RefCell::new(Some("test@example.invalid".into())),
            enabled: Cell::new(true),
            auto: Cell::new(true),
            active: RefCell::default(),
            settings: RefCell::default(),
            dirty_editor: Cell::default(),
            quitting: Cell::default(),
            tool_busy: RefCell::default(),
            active_reads: Cell::default(),
            backups: Cell::default(),
            imports: RefCell::default(),
            applies: Cell::default(),
            selections: Cell::default(),
            reports: RefCell::default(),
        });
        let clock = world.clone();
        let sync = Coordinator::new(
            store_ref,
            Rc::new(MemoryDrive(world.clone())),
            Rc::new(FakeHooks {
                state: state.clone(),
                store: store_ref,
            }),
            move || clock.now.get(),
            || 0.5,
        );
        Pc {
            world: world.clone(),
            sync,
            state,
            store: store_ref,
            db: db_ref,
            _owned: Owned { store, options, db },
        }
    }

    // ---- 짧은 이름 ----

    /// 지금 동기화
    #[track_caller]
    pub fn sync(&self) -> Option<String> {
        block_on(self.sync.sync()).expect("동기화")
    }
    /// 3초 뒤 지금 동기화
    #[track_caller]
    pub fn later(&self) -> Option<String> {
        self.world.tick(3000);
        self.sync()
    }
    #[track_caller]
    pub fn sync_fails(&self, text: &str) {
        fails(block_on(self.sync.sync()), text);
    }
    #[track_caller]
    pub fn due(&self) {
        block_on(self.sync.run_due_work()).expect("예약한 동기화");
    }
    #[track_caller]
    pub fn choose(&self, choice: Choice) {
        block_on(self.sync.choose(choice)).expect("첫 연결");
    }
    #[track_caller]
    pub fn choose_fails(&self, choice: Choice, text: &str) {
        fails(block_on(self.sync.choose(choice)), text);
    }
    #[track_caller]
    pub fn flush(&self) {
        block_on(self.sync.flush_for_shutdown()).expect("종료 전송");
    }
    /// 연결하고 이 방법으로 첫 설정까지 마친다.
    #[track_caller]
    pub fn connect(&self, choice: Choice) {
        self.later();
        assert_eq!(self.details().connection, Connection::Choice);
        self.choose(choice);
    }
    pub fn details(&self) -> Details {
        self.sync.details().unwrap()
    }
    pub fn pending(&self) -> f64 {
        self.store.sync_pending().unwrap()
    }
    pub fn first(&self) -> String {
        self.store.list(false).unwrap()[0].id.clone()
    }
    pub fn ids(&self) -> Vec<String> {
        let list = self.store.list(false).unwrap();
        list.into_iter().map(|p| p.id).collect()
    }
    pub fn name(&self, id: &str) -> String {
        let list = self.store.list(false).unwrap();
        list.into_iter().find(|p| p.id == id).unwrap().name
    }
    pub fn set(&self, id: &str, key: &str, value: impl Into<Value>) {
        self.store
            .save_setting(id, key, Some(&value.into()))
            .unwrap();
    }
    pub fn note(&self, id: &str, text: &str) {
        self.set(id, "pinnedNoteText", text);
    }
    pub fn get(&self, id: &str, key: &str) -> Value {
        self.store.setting(id, key).unwrap()
    }
    pub fn meta(&self, key: &str) -> Value {
        self.store.sync_meta(key).unwrap().unwrap_or(Value::Null)
    }
    pub fn local(&self, remote: &str) -> Option<String> {
        self.store.local_profile_of(remote).unwrap()
    }
    pub fn device(&self) -> String {
        self.store.sync_device().unwrap()
    }
    /// 숙제 목록을 고쳐 저장한다.
    pub fn edit_homework(&self, id: &str, edit: impl FnOnce(&mut Vec<Value>)) {
        let p = self.store.projection(id).unwrap();
        let pick = |keys: &[&str]| {
            p.values
                .iter()
                .filter(|(k, _)| keys.contains(&k.as_str()))
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect()
        };
        let mut update = ProfileUpdate {
            settings: pick(&PROFILE_SETTING_KEYS),
            shared: pick(&SHARED_SETTING_KEYS),
            homework: p.homework.clone(),
            pending_homeworks: Some(p.pending_homeworks.clone()),
            last_contents_reset_check: p.last_contents_reset_check.clone(),
        };
        edit(&mut update.homework);
        self.store.save_projection(id, &update).unwrap();
    }
    pub fn task(&self, id: &str, task: &str) -> Option<Value> {
        let items = self.store.homework(id).unwrap();
        items.into_iter().find(|i| i["id"] == task)
    }
    pub fn count_of(&self, id: &str, task: &str) -> Value {
        self.task(id, task).unwrap()["completedState"][id]["currentCount"].clone()
    }
    /// DB를 파일로 복사한다.
    pub fn backup(&self, path: &Path) {
        self.db
            .connection()
            .execute("VACUUM INTO ?", [path.to_str().unwrap()])
            .unwrap();
    }
}

/// 이름을 정한 A와 새로 설치한 B가 같은 계정에 연결된 상태
pub struct Pair {
    pub world: Rc<World>,
    pub a: Pc,
    pub b: Pc,
    pub aid: String,
    pub bid: String,
    /// 동기화에서 쓰는 프로필 ID
    pub remote: String,
}

pub fn pair() -> Pair {
    let world = World::new();
    let (a, b) = (
        Pc::new(&world, "PC-A", true),
        Pc::new(&world, "PC-B", false),
    );
    a.connect(Choice::Merge);
    a.sync();
    b.connect(Choice::Remote);
    let (aid, bid) = (a.first(), b.first());
    let envelope = a.store.sync_envelope().unwrap();
    let remote = cells(&envelope)
        .find_map(|(k, _)| (k[0] == "profile").then(|| k[1].clone()))
        .unwrap();
    assert_eq!(b.local(&remote), Some(bid.clone()));
    *a.state.active.borrow_mut() = Some(aid.clone());
    *b.state.active.borrow_mut() = Some(bid.clone());
    let p = Pair {
        world,
        a,
        b,
        aid,
        bid,
        remote,
    };
    p.exchange();
    p
}

impl Pair {
    /// A → B → A 순서로 확인한다.
    #[track_caller]
    pub fn exchange(&self) {
        self.a.later();
        self.b.later();
        self.a.later();
    }
}

/// 본문의 (키 조각, 셀)
pub fn cells(envelope: &Value) -> impl Iterator<Item = (Vec<String>, &Value)> {
    envelope["cells"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| (serde_json::from_str(k).unwrap(), v))
}

pub fn key(parts: &[&str]) -> String {
    json!(parts).to_string()
}

#[track_caller]
pub fn fails(result: Outcome, text: &str) {
    let error = result.expect_err(text).to_string();
    assert!(error.contains(text), "{error}");
}

pub fn poll<T>(future: &mut Pin<Box<dyn Future<Output = T> + '_>>) -> Poll<T> {
    future
        .as_mut()
        .poll(&mut Context::from_waker(Waker::noop()))
}

#[track_caller]
pub fn block_on<T>(future: impl Future<Output = T>) -> T {
    let mut future: Pin<Box<dyn Future<Output = T> + '_>> = Box::pin(future);
    for _ in 0..100 {
        if let Poll::Ready(v) = poll(&mut future) {
            return v;
        }
    }
    panic!("끝나지 않는 작업");
}

/// 시험이 끝나면 지우는 폴더. 안의 DB를 연 [`Pc`]보다 먼저 선언한다.
pub struct TempDir(pub PathBuf);

impl TempDir {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("tweak-sync-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        TempDir(dir)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
