//! 동기화 스케줄러 (기존 `profileSyncCoordinator.ts`).
//!
//! - 한 번에 하나만 돈다. 저장 성공과 전송 성공은 따로다. 전송이 실패해도 이 PC의 저장은 그대로다.
//! - PC마다 자기 파일만 쓰고, 변경 목록으로 다른 PC의 변경을 확인한다. 확인 위치(cursor)와 전송 완료는 성공한 뒤에만 남긴다.
//! - 처음 연결하면 사용자가 방법(병합·가져오기·나중에)을 고르기 전까지 올리지 않는다.
//! - 도구 창에 작성 중인 입력이 있으면 다른 PC의 변경 반영만 미루고 이 PC의 변경은 보낸다.
//! - 끝낼 때는 다른 PC의 변경을 받지 않고 이 PC의 변경만 보낸다. 받지 않은 것은 다음 실행에서 받는다.
//! - 화면 스레드에서 돈다. [`Hooks`]는 화면·기록 엔진이고, 시각·난수는 밖에서 받는다(테스트는 가상 시각).
//!
//! 정해 둔 때가 됐는지는 부르는 쪽이 [`Coordinator::run_due_work`]를 자주 불러 확인한다. 때가 아니면 요청하지 않는다.

use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::rc::Rc;
use std::sync::Arc;
use std::task::{Context, Poll, Waker};

use serde_json::{Value, json};
use tw_store::profiles::validate::{MAX_CELLS, MAX_DECODED_BYTES};
use tw_store::profiles::{
    ProfileStore, RemoteProfile, SyncContext, SyncReview, remote_preview, same_json,
};

use crate::SyncError;
use crate::drive::{DriveFile, Metrics, Scan, Uploaded, file_name};

const ACTIVE_MS: i64 = 30_000;
const IDLE_MS: i64 = 300_000;
const USER_DEBOUNCE_MS: i64 = 3_000;
const USER_MAX_MS: i64 = 10_000;
const IDLE_AUTO_DEBOUNCE_MS: i64 = 30_000;
const IDLE_AUTO_MAX_MS: i64 = 60_000;
const RETRY_MAX_MS: f64 = 900_000.0;
/// 편집 중이라 미룬 반영을 다시 확인하는 간격
pub const EDITOR_RETRY_MS: i64 = 15_000;
/// 끝낼 때 전송을 기다리는 시간
pub const SHUTDOWN_MS: u64 = 3_000;
/// 방금 확인했으면 다시 묻지 않는 시간
const RECENT_MS: i64 = 2_000;
const NEVER: i64 = i64::MAX;

pub type LocalFuture<'a, T> = Pin<Box<dyn Future<Output = T> + 'a>>;
/// 성공하면 사용자에게 알릴 안내(없으면 `None`)
pub type Outcome = Result<Option<String>, SyncError>;
pub type Check = Box<dyn Fn() -> Result<(), SyncError>>;

/// 전송. 실제는 백그라운드 스레드의 [`crate::drive::GoogleDrive`], 테스트는 메모리 안의 클라우드.
pub trait Transport {
    fn scan(&self, cursor: Option<String>) -> LocalFuture<'_, Result<Scan, SyncError>>;
    fn download(&self, file: DriveFile) -> LocalFuture<'_, Result<Value, SyncError>>;
    fn allocate(&self) -> LocalFuture<'_, Result<String, SyncError>>;
    /// `before_send`는 실제로 쓰기 직전에 부른다. 실패하면 쓰지 않는다.
    fn upload(
        &self,
        id: String,
        envelope: Arc<Value>,
        existing: bool,
        expected_version: Option<String>,
        before_send: Check,
    ) -> LocalFuture<'_, Result<Uploaded, SyncError>>;
    fn cancel(&self);
    fn metrics(&self) -> Metrics {
        Metrics::default()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// 양쪽을 합친다
    Merge,
    /// 이 PC의 데이터를 Google 데이터로 바꾼다
    Remote,
    /// 나중에 설정한다
    Local,
}

/// 반영하면 프로필을 다시 골라야 하는지
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reselect {
    No,
    Always,
    /// 지금 쓰는 프로필이 이것이면
    IfActive(String),
}

/// 반영할 때의 프로필 상태
#[derive(Clone, Debug, Default)]
pub struct ApplyContext {
    /// 기록하고 있는 프로필
    pub active: Option<String>,
    /// 설정 창이 보고 있는 프로필
    pub settings: Option<String>,
    /// 빈 기본 프로필을 원격 프로필로 바꿔도 되는지 (첫 연결에서 편집 창을 잠갔을 때만)
    pub reuse_placeholder: bool,
}

pub type ApplyAction = Box<dyn FnOnce(&ApplyContext) -> Result<(), SyncError>>;

/// 화면·기록 엔진 쪽.
///
/// [`Hooks::account`]·[`Hooks::enabled`]·[`Hooks::auto`]는 반영하는 동안에도 부르므로 바로 답해야 한다.
pub trait Hooks {
    /// 로그인한 계정 (소문자 이메일)
    fn account(&self) -> Option<String>;
    fn enabled(&self) -> bool;
    fn auto(&self) -> bool;
    fn active_profile(&self) -> Option<String>;
    fn settings_profile(&self) -> Option<String>;
    /// 저장을 마쳐 지금 반영·전송해도 되는지
    fn ready(&self) -> bool;
    /// 첫 연결·계정 전환 전에 편집 창을 잠근다. 성공했으면 [`Hooks::finish_import`]가 꼭 뒤따른다.
    fn before_import(&self, choice: Choice) -> LocalFuture<'_, Result<(), SyncError>>;
    fn finish_import(&self, committed: bool) -> LocalFuture<'_, ()>;
    /// 기록을 멈추고 `action`을 실행한 뒤 설정·화면을 다시 읽는다.
    fn apply(
        &self,
        action: ApplyAction,
        reselect: Reselect,
        deleting: Option<String>,
    ) -> LocalFuture<'_, Outcome>;
    /// 이 변경을 지금 반영해도 되는지 (지울 프로필의 스톱워치·대기 기록)
    fn assert_review(&self, _key: &str) -> Result<(), SyncError> {
        Ok(())
    }
    /// 상태가 바뀌었다 (화면을 다시 그린다)
    fn changed(&self);
    /// 로그에 남길 안내
    fn report(&self, _message: &str) {}
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Connection {
    #[default]
    Disconnected,
    Checking,
    /// 첫 연결 방법을 골라야 한다
    Choice,
    Ready,
}

/// 전송 크기와 보류한 값
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sizing {
    pub full_bytes: u64,
    pub upload_bytes: u64,
    pub deferred_tools: u64,
    pub deferred_labels: Vec<String>,
    pub held_cells: u64,
    pub held_labels: Vec<String>,
}

impl Sizing {
    fn read(v: &Value) -> Self {
        let n = |k: &str| v[k].as_f64().unwrap_or(0.0) as u64;
        let list = |k: &str| {
            v[k].as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        };
        Sizing {
            full_bytes: n("fullBytes"),
            upload_bytes: n("uploadBytes"),
            deferred_tools: n("deferredTools"),
            deferred_labels: list("deferredLabels"),
            held_cells: n("heldCells"),
            held_labels: list("heldLabels"),
        }
    }
}

/// 설정 화면에 보일 상태
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Details {
    pub connection: Connection,
    /// 보내지 않은 변경 수
    pub pending: u64,
    pub reviews: Vec<SyncReview>,
    /// 첫 연결에서 가져올 수 있는 프로필
    pub remote_profiles: Vec<RemoteProfile>,
    /// 이름·서버를 확인해야 하는 원격 프로필 수
    pub remote_identity_conflicts: usize,
    pub damaged_files: usize,
    pub oversized_tool_values: usize,
    pub sizing: Option<Sizing>,
    /// 이 PC의 파일이 손상돼 전송을 멈췄다
    pub upload_blocked: bool,
    pub last_checked_at: Option<i64>,
    pub last_uploaded_at: Option<i64>,
    /// 편집 중이라 반영을 미룬 안내
    pub remote_deferred: Option<String>,
    pub backup_available: bool,
    pub metrics: Metrics,
}

#[derive(Clone)]
struct CachedFile {
    file: DriveFile,
    envelope: Arc<Value>,
}

type Files = BTreeMap<String, CachedFile>;

#[derive(Clone)]
struct Retry {
    at: f64,
    failures: u32,
    network: bool,
    /// 서버가 대기를 지시했다 (429·Retry-After). 끝낼 때의 전송도 이 대기는 지킨다.
    server_backoff: bool,
    error: Option<String>,
    serial: u64,
}

struct Deferral {
    account: String,
    editor: String,
}

/// 진행 중인 실행. 같은 실행을 기다리는 쪽이 결과를 나눠 받는다.
#[derive(Default)]
struct Run {
    account: Option<String>,
    result: RefCell<Option<Outcome>>,
    wakers: RefCell<Vec<Waker>>,
}

struct Wait(Rc<Run>);

impl Future for Wait {
    type Output = Outcome;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Outcome> {
        if let Some(r) = self.0.result.borrow().clone() {
            return Poll::Ready(r);
        }
        self.0.wakers.borrow_mut().push(cx.waker().clone());
        Poll::Pending
    }
}

/// 실행이 끝나거나 버려지면 기다리는 쪽을 깨운다.
struct RunGuard<'c> {
    owner: &'c Coordinator,
    run: Rc<Run>,
}

impl RunGuard<'_> {
    fn finish(self, result: Outcome) -> Outcome {
        *self.run.result.borrow_mut() = Some(result.clone());
        result
    }
}

impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        self.run
            .result
            .borrow_mut()
            .get_or_insert_with(|| Err(SyncError::cancelled()));
        self.owner.running.borrow_mut().take();
        for w in self.run.wakers.borrow_mut().drain(..) {
            w.wake();
        }
    }
}

/// 첫 연결 선택·변경 적용 중 표시. 버려져도 풀린다.
struct CommandGuard<'c>(&'c Cell<bool>);

impl Drop for CommandGuard<'_> {
    fn drop(&mut self) {
        self.0.set(false);
    }
}

/// 실행 하나가 아직 유효한지 확인하는 값
#[derive(Clone)]
struct Session {
    generation: u64,
    account: String,
    manual: bool,
    /// 미룬 반영을 마치려고 시작했다 (자동 동기화가 꺼져 있어도 끝낸다)
    finishing: bool,
}

struct DriveRead {
    scan: Scan,
    previous: Files,
    files: Files,
    damaged: BTreeMap<String, DriveFile>,
    skipped_remote: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Mode {
    Auto,
    Manual,
    Shutdown { ignore_retry: bool },
}

pub struct Coordinator {
    store: &'static ProfileStore<'static>,
    transport: Rc<dyn Transport>,
    hooks: Rc<dyn Hooks>,
    now: Box<dyn Fn() -> i64>,
    random: Box<dyn Fn() -> f64>,
    running: RefCell<Option<Rc<Run>>>,
    command: Cell<bool>,
    generation: Cell<u64>,
    active: Cell<bool>,
    retries: RefCell<HashMap<String, Retry>>,
    retry_serial: Cell<u64>,
    network_revision: Cell<u64>,
    last_success: Cell<i64>,
    next_pull: Cell<i64>,
    last_selection: RefCell<Option<String>>,
    uploading: Cell<bool>,
    flush_requested: Cell<bool>,
    request_serial: Cell<u64>,
    deferral: RefCell<Option<Deferral>>,
    /// 반영을 미룬 파일의 본문. 같은 판을 다시 확인할 때 내려받지 않는다.
    held: RefCell<HashMap<String, CachedFile>>,
}

fn bump(cell: &Cell<u64>) {
    cell.set(cell.get() + 1);
}

fn deferred_notice(editor: &str) -> String {
    format!(
        "{editor}에서 작성 중인 내용이 있어 Google 동기화 반영(다른 PC 변경·숙제 초기화)을 잠시 미뤘습니다. 이 PC의 변경은 계속 전송하며, 편집을 마치면 다시 반영합니다."
    )
}

impl Coordinator {
    pub fn new(
        store: &'static ProfileStore<'static>,
        transport: Rc<dyn Transport>,
        hooks: Rc<dyn Hooks>,
        now: impl Fn() -> i64 + 'static,
        random: impl Fn() -> f64 + 'static,
    ) -> Rc<Self> {
        let start = now();
        Rc::new(Coordinator {
            store,
            transport,
            hooks,
            now: Box::new(now),
            random: Box::new(random),
            running: RefCell::default(),
            command: Cell::default(),
            generation: Cell::default(),
            active: Cell::default(),
            retries: RefCell::default(),
            retry_serial: Cell::default(),
            network_revision: Cell::default(),
            last_success: Cell::default(),
            next_pull: Cell::new(start),
            last_selection: RefCell::default(),
            uploading: Cell::default(),
            flush_requested: Cell::default(),
            request_serial: Cell::default(),
            deferral: RefCell::default(),
            held: RefCell::default(),
        })
    }

    // ---- 저장한 상태 ----

    /// 저장한 값 (없거나 `null`이면 `None`)
    fn meta(&self, k: &str) -> Result<Option<Value>, SyncError> {
        Ok(self.store.sync_meta(k)?.filter(|v| !v.is_null()))
    }

    fn meta_text(&self, k: &str) -> Result<Option<String>, SyncError> {
        Ok(self
            .meta(k)?
            .and_then(|v| v.as_str().map(String::from))
            .filter(|t| !t.is_empty()))
    }

    fn meta_ms(&self, k: &str) -> Result<Option<i64>, SyncError> {
        Ok(self.meta(k)?.and_then(|v| v.as_f64()).map(|n| n as i64))
    }

    fn meta_flag(&self, k: &str) -> Result<bool, SyncError> {
        Ok(self.meta(k)? == Some(Value::Bool(true)))
    }

    fn set(&self, k: &str, v: impl Into<Value>) -> Result<(), SyncError> {
        Ok(self.store.set_sync_meta(k, &v.into())?)
    }

    fn cached_files(&self) -> Result<Files, SyncError> {
        let Some(Value::Object(map)) = self.meta("files")? else {
            return Ok(Files::new());
        };
        Ok(map
            .into_iter()
            .filter_map(|(id, mut entry)| {
                let file = serde_json::from_value(entry["file"].take()).ok()?;
                let envelope = Arc::new(entry["envelope"].take());
                Some((id, CachedFile { file, envelope }))
            })
            .collect())
    }

    fn set_files(&self, files: &Files) -> Result<(), SyncError> {
        let map = files
            .iter()
            .map(|(id, f)| (id.clone(), json!({"file": f.file, "envelope": *f.envelope})))
            .collect();
        self.set("files", Value::Object(map))
    }

    fn damaged(&self) -> Result<Vec<DriveFile>, SyncError> {
        Ok(self
            .meta("damagedFiles")?
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default())
    }

    fn transaction<T>(&self, f: impl FnOnce() -> Result<T, SyncError>) -> Result<T, SyncError> {
        /// 저장소 오류와 동기화 오류를 함께 나른다.
        struct Failure(SyncError);
        impl<E: std::fmt::Display> From<E> for Failure {
            fn from(e: E) -> Self {
                Failure(SyncError::msg(format!("프로필 저장소 오류: {e}")))
            }
        }
        self.store
            .transaction(|| f().map_err(Failure))
            .map_err(|e| e.0)
    }

    fn is_bound(&self, account: &str) -> Result<bool, SyncError> {
        Ok(self.meta_text("boundAccount")?.as_deref() == Some(account))
    }

    fn awaiting_choice(&self, account: Option<&str>) -> Result<bool, SyncError> {
        Ok(account.is_some()
            && self.meta_text("stagedAccount")?.as_deref() == account
            && self.meta_flag("awaitingChoice")?)
    }

    fn own_file_damaged<'f>(
        &self,
        files: impl IntoIterator<Item = &'f DriveFile>,
    ) -> Result<bool, SyncError> {
        let own = self.meta_text("ownFile")?;
        let device = self.store.sync_device()?;
        Ok(files
            .into_iter()
            .any(|f| Some(&f.id) == own.as_ref() || f.device() == Some(&device)))
    }

    /// 받은 파일만 합친 프로필 목록
    fn preview(&self) -> Result<(Vec<RemoteProfile>, usize), SyncError> {
        let files = self.cached_files()?;
        Ok(remote_preview(files.values().map(|f| &*f.envelope))?)
    }

    // ---- 상태 ----

    fn retry(&self) -> Option<Retry> {
        let account = self.hooks.account()?;
        self.retries.borrow().get(&account).cloned()
    }

    pub fn error(&self) -> Option<String> {
        self.retry().and_then(|r| r.error)
    }

    pub fn retry_count(&self) -> u32 {
        self.retry().map_or(0, |r| r.failures)
    }

    pub fn is_syncing(&self) -> bool {
        self.running.borrow().is_some() || self.command.get()
    }

    pub fn is_uploading(&self) -> bool {
        self.uploading.get()
    }

    pub fn last_synced_at(&self) -> Option<i64> {
        self.meta_ms("lastSuccess").ok().flatten()
    }

    /// 연결 전 백업 파일
    pub fn backup_path(&self) -> Option<String> {
        self.meta_text("backupPath").ok().flatten()
    }

    pub fn details(&self) -> Result<Details, SyncError> {
        let account = self.hooks.account();
        let choice = self.awaiting_choice(account.as_deref())?;
        let (remote_profiles, remote_identity_conflicts) = if choice {
            self.preview()?
        } else {
            (Vec::new(), 0)
        };
        let damaged = self.damaged()?;
        let same = account.is_some() && self.meta_text("transportAccount")? == account;
        let connection = match &account {
            Some(a) if self.hooks.enabled() => {
                if self.is_bound(a)? {
                    Connection::Ready
                } else if choice {
                    Connection::Choice
                } else {
                    Connection::Checking
                }
            }
            _ => Connection::Disconnected,
        };
        let never = |_: &str| false;
        let ctx = SyncContext {
            settings_profile: self.hooks.settings_profile(),
            can_reuse_placeholder: &never,
        };
        let deferral = self.deferral.borrow();
        Ok(Details {
            connection,
            pending: self.store.sync_pending()? as u64,
            reviews: self
                .store
                .sync_reviews(self.hooks.active_profile().as_deref(), true, &ctx)?,
            remote_profiles,
            remote_identity_conflicts,
            oversized_tool_values: self.store.oversized_tool_count()?,
            sizing: if same {
                self.meta("uploadSizing")?.map(|v| Sizing::read(&v))
            } else {
                None
            },
            upload_blocked: same && self.own_file_damaged(&damaged)?,
            damaged_files: damaged.len(),
            last_checked_at: if same {
                self.meta_ms("lastCheckedAt")?
                    .or_else(|| self.last_synced_at())
            } else {
                None
            },
            last_uploaded_at: if same {
                self.meta_ms("lastUploadedAt")?
            } else {
                None
            },
            remote_deferred: deferral
                .as_ref()
                .filter(|d| same && Some(&d.account) == account.as_ref())
                .map(|d| deferred_notice(&d.editor)),
            backup_available: self.meta_flag("backupAvailable")?,
            metrics: self.transport.metrics(),
        })
    }

    // ---- 언제 할지 ----

    /// 진행 중인 작업을 취소한다 (로그아웃).
    pub fn cancel(&self) {
        bump(&self.generation);
        self.transport.cancel();
    }

    /// 게임 창이 보이는지. 보이면 30초마다, 아니면 5분마다 확인한다.
    pub fn activity_changed(&self, active: bool) {
        if self.active.replace(active) == active {
            return;
        }
        if active || self.has_pending() {
            self.request();
        } else {
            self.next_pull.set((self.now)() + IDLE_MS);
        }
    }

    /// 다음 확인을 바로 한다.
    pub fn request(&self) {
        if (self.now)() - self.last_success.get() < RECENT_MS && !self.has_pending() {
            return;
        }
        bump(&self.request_serial);
        self.next_pull.set((self.now)());
        self.flush_requested.set(true);
    }

    /// 네트워크가 다시 이어졌다. 연결 실패로 기다리던 것을 바로 다시 한다(서버가 지시한 대기는 지킨다).
    pub fn network_reconnected(&self) {
        bump(&self.network_revision);
        self.retries.borrow_mut().retain(|_, r| !r.network);
        self.request();
    }

    fn has_pending(&self) -> bool {
        self.store.sync_pending().is_ok_and(|n| n > 0.0)
    }

    /// 보낼 변경을 언제 보낼지. 자동 감지로 생긴 변경은 게임을 하지 않을 때 더 모은다.
    fn due_upload(&self) -> Result<i64, SyncError> {
        if !self.has_pending() || self.own_file_damaged(&self.damaged()?)? {
            return Ok(NEVER);
        }
        let mut planned = NEVER;
        for (kind, slow) in [("User", false), ("Automatic", !self.active.get())] {
            let first = self.meta_ms(&format!("pending{kind}Since"))?;
            let last = self.meta_ms(&format!("last{kind}ChangeAt"))?;
            if let (Some(first), Some(last)) = (first.filter(|n| *n != 0), last.filter(|n| *n != 0))
            {
                let (quiet, longest) = if slow {
                    (IDLE_AUTO_DEBOUNCE_MS, IDLE_AUTO_MAX_MS)
                } else {
                    (USER_DEBOUNCE_MS, USER_MAX_MS)
                };
                planned = planned.min((last + quiet).min(first + longest));
            }
        }
        if planned == NEVER {
            let since = self.meta_ms("pendingSince")?.filter(|n| *n != 0);
            return Ok(since.unwrap_or_else(&self.now) + USER_DEBOUNCE_MS);
        }
        Ok(planned)
    }

    /// 자동 실행해도 되는지. 자동 동기화를 꺼도 사용자가 시작한 동기화에서 미룬 반영은 마저 끝낸다.
    fn auto_allowed(&self, account: &str) -> bool {
        self.hooks.auto()
            || self
                .deferral
                .borrow()
                .as_ref()
                .is_some_and(|d| d.account == account)
    }

    /// 때가 됐으면 동기화한다. 자주 불러도 된다.
    pub async fn run_due_work(self: &Rc<Self>) -> Outcome {
        let Some(account) = self.hooks.account() else {
            return Ok(None);
        };
        if !self.hooks.enabled()
            || !self.auto_allowed(&account)
            || self.is_syncing()
            || self.awaiting_choice(Some(&account))?
            || self.meta_flag("localOnly")?
        {
            return Ok(None);
        }
        let selection = self.hooks.active_profile();
        if *self.last_selection.borrow() != selection {
            *self.last_selection.borrow_mut() = selection;
            self.request();
        }
        let wait = self.retry().map_or(0.0, |r| r.at);
        let due = self.next_pull.get().min(self.due_upload()?) as f64;
        if ((self.now)() as f64) < wait.max(due) {
            return Ok(None);
        }
        if !self.hooks.ready() {
            let at = wait.max((self.now)() as f64 + 1000.0);
            let mut retries = self.retries.borrow_mut();
            let entry = retries.entry(account).or_insert_with(|| Retry {
                at,
                failures: 0,
                network: false,
                server_backoff: false,
                error: None,
                serial: 0,
            });
            entry.at = at;
            return Ok(None);
        }
        self.run(Mode::Auto).await
    }

    /// 지금 동기화
    pub async fn sync(self: &Rc<Self>) -> Outcome {
        self.run(Mode::Manual).await
    }

    /// 끝내기 전: 이 PC의 변경만 보낸다. 모으는 시간은 기다리지 않지만 자동 동기화 설정과 서버가 지시한 대기는 지킨다.
    pub async fn flush_for_shutdown(self: &Rc<Self>) -> Outcome {
        let generation = self.generation.get();
        let serial = |r: Option<Retry>| r.map(|r| (r.serial, r.server_backoff));
        let before = serial(self.retry());
        let running = self.running.borrow().clone();
        if let Some(run) = running {
            let _ = Wait(run).await;
        }
        // 종료 때문에 실패한 확인이 방금 남긴 대기는 이 전송을 막지 않는다.
        let after = serial(self.retry());
        let ignore_retry =
            after.is_some_and(|(id, server)| !server && before.is_none_or(|(b, _)| b != id));
        if generation == self.generation.get() && self.has_pending() && self.hooks.ready() {
            return self.run(Mode::Shutdown { ignore_retry }).await;
        }
        Ok(None)
    }

    // ---- 실행 ----

    fn check_connection(&self, s: &Session) -> Result<(), SyncError> {
        if s.generation != self.generation.get()
            || self.hooks.account().as_deref() != Some(&s.account)
        {
            return Err(SyncError::cancelled());
        }
        Ok(())
    }

    fn check(&self, s: &Session) -> Result<(), SyncError> {
        self.check_connection(s)?;
        if !self.hooks.enabled() || !s.manual && !self.hooks.auto() && !s.finishing {
            return Err(SyncError::Stopped);
        }
        Ok(())
    }

    async fn run(self: &Rc<Self>, mode: Mode) -> Outcome {
        let mut mode = mode;
        let mut account = self.hooks.account();
        loop {
            let running = self.running.borrow().clone();
            let Some(run) = running else { break };
            if mode != Mode::Manual {
                return Wait(run).await;
            }
            // 이전 계정의 늦은 실패로 새 계정의 첫 확인을 취소하지 않는다.
            let same = run.account == account;
            let result = Wait(run).await;
            if same {
                result?;
            }
            if self.hooks.account() != account {
                return Ok(None);
            }
            mode = Mode::Manual;
            account = self.hooks.account();
        }
        let manual = mode == Mode::Manual;
        if self.command.get() {
            return if manual {
                Err(SyncError::msg(
                    "데이터 선택을 마친 뒤 다시 동기화해 주세요.",
                ))
            } else {
                Ok(None)
            };
        }
        let Some(account) = account else {
            return Ok(None);
        };
        let now = (self.now)();
        let waiting = mode != Mode::Shutdown { ignore_retry: true }
            && self.retry().is_some_and(|r| (now as f64) < r.at);
        if !self.hooks.enabled()
            || !manual
                && (self.awaiting_choice(Some(&account))?
                    || !self.auto_allowed(&account)
                    || waiting)
        {
            return Ok(None);
        }
        if waiting {
            return Err(SyncError::msg(if self.hooks.auto() {
                "Google 요청을 잠시 쉬고 있습니다. 대기 시간이 지나면 자동으로 다시 시도합니다."
            } else {
                "Google 요청을 잠시 쉬고 있습니다. 잠시 후 지금 동기화를 다시 눌러 주세요."
            }));
        }
        if !self.has_pending()
            && now - self.last_success.get() < RECENT_MS
            && self.is_bound(&account)?
            && !self.store.deferred_deletion_ready()?
            && !(manual && !self.damaged()?.is_empty())
        {
            return Ok(None);
        }
        let upload_allowed = matches!(mode, Mode::Manual | Mode::Shutdown { .. })
            || self.flush_requested.get()
            || now >= self.due_upload()?;
        self.flush_requested.set(false);
        let session = Session {
            generation: self.generation.get(),
            account: account.clone(),
            manual,
            finishing: self
                .deferral
                .borrow()
                .as_ref()
                .is_some_and(|d| d.account == account),
        };
        let request_serial = self.request_serial.get();
        let network_revision = self.network_revision.get();
        let run = Rc::new(Run {
            account: Some(account.clone()),
            ..Default::default()
        });
        *self.running.borrow_mut() = Some(run.clone());
        let guard = RunGuard { owner: self, run };
        self.hooks.changed();

        let shutdown = matches!(mode, Mode::Shutdown { .. });
        let result = match self.exchange(&session, shutdown, upload_allowed).await {
            Err(SyncError::Stopped) => Ok(None),
            Err(e) => {
                self.record_failure(&session, &e, network_revision);
                Err(e)
            }
            ok => ok,
        };
        self.uploading.set(false);
        let now = (self.now)();
        let asked_again = request_serial != self.request_serial.get()
            && now - self.last_success.get() > RECENT_MS;
        let mut next = if asked_again {
            now
        } else {
            let interval = if self.active.get() {
                ACTIVE_MS
            } else {
                IDLE_MS
            };
            now + (interval as f64 * (0.9 + 0.2 * (self.random)())).round() as i64
        };
        // 편집 때문에 미룬 반영은 짧게 다시 확인한다.
        let deferred = self
            .deferral
            .borrow()
            .as_ref()
            .is_some_and(|d| d.account == account);
        if deferred {
            next = next.min(now + EDITOR_RETRY_MS);
        }
        self.next_pull.set(next);
        let result = guard.finish(result);
        self.hooks.changed();
        result
    }

    fn record_failure(&self, s: &Session, e: &SyncError, network_revision: u64) {
        if self.check_connection(s).is_err() {
            return;
        }
        let (status, retry_after) = match e {
            SyncError::Drive {
                status,
                retry_after_ms,
                ..
            } => (*status, Some(retry_after_ms.max(0.0))),
            _ => (0, None),
        };
        if matches!(status, 404 | 412) {
            // 파일 목록부터 다시 읽는다.
            let _ = self.set("cursor", Value::Null);
        }
        let failures = self.retry_count() + 1;
        let network = matches!(e, SyncError::Network(_));
        let reconnected = network && network_revision != self.network_revision.get();
        let backoff = RETRY_MAX_MS.min(1000.0 * 2f64.powi(failures.min(10) as i32))
            * (0.8 + 0.4 * (self.random)());
        bump(&self.retry_serial);
        self.retries.borrow_mut().insert(
            s.account.clone(),
            Retry {
                at: if reconnected {
                    0.0
                } else {
                    (self.now)() as f64 + backoff.max(retry_after.unwrap_or(0.0))
                },
                failures,
                network,
                server_backoff: status == 429 || retry_after.is_some_and(|ms| ms > 0.0),
                error: Some(e.to_string()),
                serial: self.retry_serial.get(),
            },
        );
    }

    /// 계정이 바뀌면 이전 계정의 확인 위치·파일을 비운다. 프로필 데이터는 그대로다.
    fn reset_transport(&self, account: &str) -> Result<(), SyncError> {
        self.last_success.set(0);
        self.held.borrow_mut().clear();
        *self.deferral.borrow_mut() = None;
        self.transaction(|| {
            for k in [
                "cursor",
                "ownFile",
                "ownPublished",
                "awaitingChoice",
                "localOnly",
                "lastSuccess",
                "lastCheckedAt",
                "lastUploadedAt",
                "uploadSizing",
            ] {
                self.set(k, Value::Null)?;
            }
            self.set("files", json!({}))?;
            self.set("damagedFiles", json!([]))?;
            self.set("transportAccount", account)
        })
    }

    async fn read_drive(&self, s: &Session, shutdown: bool) -> Result<DriveRead, SyncError> {
        let cursor = self.meta_text("cursor")?;
        let scan = self.transport.scan(cursor).await?;
        self.check(s)?;
        let own = self.meta_text("ownFile")?;
        let previous = self.cached_files()?;
        let mut files = if scan.full {
            Files::new()
        } else {
            previous.clone()
        };
        let previous_damage: BTreeMap<String, DriveFile> = self
            .damaged()?
            .into_iter()
            .map(|f| (f.id.clone(), f))
            .collect();
        let mut damaged = if scan.full {
            BTreeMap::new()
        } else {
            previous_damage.clone()
        };
        for id in &scan.removed {
            files.remove(id);
            damaged.remove(id);
        }
        let mut changed: BTreeMap<String, DriveFile> = scan
            .files
            .iter()
            .map(|f| (f.id.clone(), f.clone()))
            .collect();
        if s.manual && !scan.full {
            for (id, file) in &damaged {
                changed.entry(id.clone()).or_insert_with(|| file.clone());
            }
        }
        let mut skipped_remote = false;
        for (id, file) in changed {
            let cached = previous.get(&id);
            let same = |c: &CachedFile| file.same_revision(&c.file);
            // 자기 파일 ID를 아직 모르면 자기 파일을 찾기 위해 모두 받는다.
            if shutdown && own.as_ref().is_some_and(|o| *o != id) && !cached.is_some_and(same) {
                skipped_remote = true;
                continue;
            }
            let known_bad = previous_damage
                .get(&id)
                .is_some_and(|bad| file.same_revision(bad));
            if known_bad && !s.manual {
                if let Some(c) = cached {
                    files.insert(id.clone(), c.clone());
                }
                damaged.insert(id, file);
                continue;
            }
            let held = self.held.borrow().get(&id).cloned();
            let reused = cached
                .filter(|c| same(c))
                .or(held.as_ref().filter(|c| same(c)))
                .map(|c| c.envelope.clone());
            let body = match reused {
                Some(envelope) => Ok(envelope),
                None => self.transport.download(file.clone()).await.map(Arc::new),
            };
            self.check(s)?;
            match body {
                Ok(envelope) => {
                    damaged.remove(&id);
                    files.insert(id, CachedFile { file, envelope });
                }
                // 한 파일의 형식 오류는 그 파일만 보류한다.
                Err(SyncError::InvalidFile(_)) => {
                    if let Some(c) = cached {
                        files.insert(id.clone(), c.clone());
                    }
                    damaged.insert(id, file);
                }
                Err(e) => return Err(e),
            }
        }
        Ok(DriveRead {
            scan,
            previous,
            files,
            damaged,
            skipped_remote,
        })
    }

    /// 확인 결과를 확정한다. 미뤄 둔 반영도 끝난 것이다(반영했거나 받을 변경이 없다).
    fn save_drive(
        &self,
        cursor: &str,
        files: &Files,
        damaged: &BTreeMap<String, DriveFile>,
    ) -> Result<(), SyncError> {
        self.held.borrow_mut().clear();
        *self.deferral.borrow_mut() = None;
        self.set_files(files)?;
        self.set("cursor", cursor)?;
        self.set("damagedFiles", json!(damaged.values().collect::<Vec<_>>()))?;
        self.set("lastCheckedAt", (self.now)())
    }

    fn store_apply(
        &self,
        ctx: &ApplyContext,
        accepted: &[String],
        reuse: bool,
        whole: bool,
    ) -> Result<(), SyncError> {
        let store = self.store;
        let allowed = ctx.reuse_placeholder;
        let pristine =
            move |id: &str| allowed && store.is_pristine_placeholder(id).unwrap_or(false);
        let active = if whole { None } else { ctx.active.as_deref() };
        Ok(self.store.sync_apply(
            active,
            accepted,
            !whole,
            reuse,
            &SyncContext {
                settings_profile: ctx.settings.clone(),
                can_reuse_placeholder: &pristine,
            },
        )?)
    }

    async fn exchange(
        self: &Rc<Self>,
        s: &Session,
        shutdown: bool,
        upload_allowed: bool,
    ) -> Outcome {
        if !self.hooks.ready() {
            return Err(SyncError::msg("프로필 저장 작업을 마친 뒤 동기화합니다."));
        }
        if self.meta_text("transportAccount")?.as_deref() != Some(&s.account) {
            self.reset_transport(&s.account)?;
        }
        let read = self.read_drive(s, shutdown).await?;
        if !self.hooks.ready() {
            return Err(SyncError::msg(
                "수신 중 로컬 저장이 시작되어 다음 확인 때 반영합니다.",
            ));
        }
        let own_file = self.meta_text("ownFile")?;
        let own_damaged = self.own_file_damaged(read.damaged.values())?;
        let missing = self.meta_flag("ownPublished")?
            && own_file
                .as_ref()
                .is_some_and(|id| !read.files.contains_key(id) && !read.damaged.contains_key(id));
        let mut rolled_back = missing;
        for f in read.files.values() {
            rolled_back = rolled_back || self.store.writer_rolled_back(&f.envelope)?;
        }
        if rolled_back {
            // 되돌린 DB이거나 이 PC의 파일이 사라졌다: 덮어쓰지 않고 다시 고르게 한다.
            if let Some(bound) = self.meta_text("boundAccount")?
                && self.meta_text("profileDataAccount")?.is_none()
            {
                self.set("profileDataAccount", bound)?;
            }
            self.set("needsRebase", true)?;
            self.set("boundAccount", "")?;
        }
        if !self.is_bound(&s.account)? {
            // 종료 중 받지 않은 파일이 있으면 확인 결과를 남기지 않는다.
            if !read.skipped_remote {
                self.transaction(|| {
                    self.save_drive(&read.scan.cursor, &read.files, &read.damaged)?;
                    self.set("stagedAccount", s.account.as_str())?;
                    self.set("awaitingChoice", true)
                })?;
                self.retries.borrow_mut().remove(&s.account);
            }
            return Ok(None);
        }
        let (mut warning, deferred_remote) = self.receive(s, &read, shutdown).await?;
        self.check(s)?;
        if self.meta_flag("localOnly")? {
            return Ok(warning);
        }
        if upload_allowed && !own_damaged && self.has_pending() {
            let notice = self.send(s, read.files, deferred_remote).await?;
            warning = match (warning, notice) {
                (Some(a), Some(b)) => Some(format!("{a} {b}")),
                (a, b) => a.or(b),
            };
        }
        let now = (self.now)();
        self.last_success.set(now);
        self.set("lastSuccess", now)?;
        self.retries.borrow_mut().remove(&s.account);
        Ok(warning)
    }

    /// 받은 변경을 반영한다. 둘째 값은 반영을 미뤘는지.
    async fn receive(
        self: &Rc<Self>,
        s: &Session,
        read: &DriveRead,
        shutdown: bool,
    ) -> Result<(Option<String>, bool), SyncError> {
        // 이전 버전에서 자동 0회에 가려진 숙제는 이미 받은 파일에서도 한 번 되살린다.
        let reconcile = self
            .meta("homeworkProgressReconciled")?
            .and_then(|v| v.as_f64())
            != Some(2.0);
        // 판만 바뀌고 본문이 같으면 다시 반영하지 않는다.
        let changed: Vec<(String, CachedFile)> = read
            .files
            .iter()
            .filter(|(id, f)| {
                reconcile
                    || read.previous.get(*id).is_none_or(|p| {
                        !f.file.same_revision(&p.file)
                            && !Arc::ptr_eq(&f.envelope, &p.envelope)
                            && !same_json(&f.envelope, &p.envelope)
                    })
            })
            .map(|(id, f)| (id.clone(), f.clone()))
            .collect();
        if shutdown {
            let deferred = !changed.is_empty() || read.skipped_remote;
            if !deferred {
                self.transaction(|| {
                    self.save_drive(&read.scan.cursor, &read.files, &read.damaged)
                })?;
            }
            return Ok((None, deferred));
        }
        // 시계 보정이나 리셋 경계에 닿으면 같은 파일의 진행도 다시 계산한다.
        let now = self.store.sync_now().utc_ms;
        let project = self.meta_ms("homeworkProjectedAt")?.unwrap_or(0) > now
            || self
                .meta_ms("nextHomeworkProjectionAt")?
                .is_some_and(|at| at <= now);
        if changed.is_empty() && !project && !self.store.deferred_deletion_ready()? {
            self.transaction(|| self.save_drive(&read.scan.cursor, &read.files, &read.damaged))?;
            return Ok((None, false));
        }
        let action: ApplyAction = {
            let (this, s) = (self.clone(), s.clone());
            let (cursor, files, damaged) = (
                read.scan.cursor.clone(),
                read.files.clone(),
                read.damaged.clone(),
            );
            let envelopes: Vec<Arc<Value>> =
                changed.iter().map(|(_, f)| f.envelope.clone()).collect();
            Box::new(move |ctx| {
                this.transaction(|| {
                    this.check(&s)?;
                    let device = this.store.sync_device()?;
                    for envelope in &envelopes {
                        this.store.merge_envelope(envelope)?;
                        if envelope["device"].as_str() == Some(&device) {
                            this.store.acknowledge_envelope(envelope, None, None)?;
                        }
                    }
                    this.store_apply(ctx, &[], false, false)?;
                    this.save_drive(&cursor, &files, &damaged)?;
                    this.set("homeworkProgressReconciled", 2)
                })
            })
        };
        match self.hooks.apply(action, Reselect::No, None).await {
            Ok(warning) => Ok((warning, false)),
            Err(SyncError::ApplyDeferred(editor)) => {
                self.check(s)?;
                self.held.borrow_mut().extend(changed);
                let known = self
                    .deferral
                    .borrow()
                    .as_ref()
                    .is_some_and(|d| d.account == s.account && d.editor == editor);
                if !known {
                    self.hooks.report(&deferred_notice(&editor));
                }
                *self.deferral.borrow_mut() = Some(Deferral {
                    account: s.account.clone(),
                    editor,
                });
                Ok((None, true))
            }
            Err(e) => Err(e),
        }
    }

    /// 이 PC의 변경을 보낸다. 실행할 때의 본문을 고정하므로 보내는 동안 생긴 변경은 남는다.
    async fn send(
        self: &Rc<Self>,
        s: &Session,
        mut files: Files,
        deferred_remote: bool,
    ) -> Outcome {
        let boundary = self.store.legacy_boundary()?;
        let device = self.store.sync_device()?;
        let own = self.meta_text("ownFile")?;
        let remote = match &own {
            Some(id) => files.get(id),
            None => files
                .values()
                .find(|f| f.envelope["device"].as_str() == Some(&device)),
        };
        let plan = self.store.plan_upload(remote.map(|f| &*f.envelope))?;
        let sizing = Sizing::read(&plan.sizing);
        self.set("uploadSizing", plan.sizing.clone())?;
        let cells = plan.envelope["cells"].as_object().map_or(0, |c| c.len());
        if sizing.upload_bytes > MAX_DECODED_BYTES as u64 || cells > MAX_CELLS {
            return Err(SyncError::msg(
                "계산기 값을 보류한 뒤에도 전송 한도를 초과했습니다. 이 PC의 데이터는 보존됩니다.",
            ));
        }
        let id = match own {
            Some(id) => id,
            None => {
                let id = match remote {
                    Some(f) => f.file.id.clone(),
                    None => {
                        let id = self.transport.allocate().await?;
                        self.check(s)?;
                        id
                    }
                };
                // 응답을 잃어도 같은 ID로 이어서 보낸다.
                self.set("ownFile", id.as_str())?;
                id
            }
        };
        let envelope = Arc::new(plan.envelope);
        let version = files.get(&id).and_then(|f| f.file.version.clone());
        self.uploading.set(true);
        self.hooks.changed();
        self.check(s)?;
        let before_send: Check = {
            let (this, s) = (self.clone(), s.clone());
            Box::new(move || this.check(&s))
        };
        let uploaded = self
            .transport
            .upload(
                id.clone(),
                envelope.clone(),
                files.contains_key(&id),
                version,
                before_send,
            )
            .await?;
        self.check_connection(s)?;
        self.transaction(|| {
            self.store
                .acknowledge_envelope(&envelope, Some(boundary), Some(&plan.sizing))?;
            self.set("ownPublished", true)?;
            self.set("lastUploadedAt", (self.now)())?;
            // 올린 판을 함께 남겨 다음 확인에서 자기 파일을 다시 받지 않는다.
            // 반영을 미뤘으면 확인해 둔 목록에 자기 파일만 갱신한다.
            if deferred_remote {
                files = self.cached_files()?;
            }
            let known = uploaded.version.is_some();
            let file = DriveFile {
                id: id.clone(),
                name: file_name(&device),
                version: uploaded.version,
                md5_checksum: uploaded.md5_checksum.filter(|_| known),
                app_properties: [("twProfileSync", "1"), ("device", device.as_str())]
                    .map(|(k, v)| (k.to_string(), v.to_string()))
                    .into(),
                ..Default::default()
            };
            files.insert(id, CachedFile { file, envelope });
            self.set_files(&files)
        })?;
        let reported = self.meta("heldCells")?.unwrap_or_else(|| json!([]));
        let held = json!(plan.held);
        if same_json(&reported, &held) {
            return Ok(None);
        }
        self.set("heldCells", held)?;
        if plan.held.is_empty() {
            return Ok(None);
        }
        let labels = if sizing.held_labels.is_empty() {
            "설정".to_string()
        } else {
            sizing.held_labels.join(", ")
        };
        let message = format!(
            "형식을 확인할 수 없는 설정 {}개({labels})는 이 PC에만 보관하고 나머지를 동기화했습니다.",
            plan.held.len()
        );
        self.hooks.report(&message);
        Ok(Some(message))
    }

    // ---- 사용자가 고르는 일 ----

    /// 첫 연결 방법을 적용한다.
    pub async fn choose(self: &Rc<Self>, choice: Choice) -> Outcome {
        if self.is_syncing() || !self.hooks.ready() {
            return Err(SyncError::msg(
                "진행 중인 저장을 마친 뒤 다시 시도해 주세요.",
            ));
        }
        let account = self
            .hooks
            .account()
            .filter(|_| self.hooks.enabled())
            .ok_or_else(|| SyncError::msg("Google 동기화를 다시 연결해 주세요."))?;
        if !self.awaiting_choice(Some(&account))? {
            return Err(SyncError::msg("최신 데이터를 다시 확인해 주세요."));
        }
        let replacement = if choice == Choice::Remote {
            let (profiles, conflicts) = self.preview()?;
            if !self.damaged()?.is_empty() {
                return Err(SyncError::msg(
                    "읽을 수 없는 Google 데이터가 있어 이 PC의 데이터를 교체할 수 없습니다.",
                ));
            }
            if conflicts > 0 {
                return Err(SyncError::msg(
                    "이름 또는 서버를 확인해야 하는 Google 프로필이 있습니다. 양쪽을 병합한 뒤 확인할 변경에서 값을 선택해 주세요.",
                ));
            }
            if profiles.is_empty() {
                return Err(SyncError::msg("Google에 가져올 프로필이 없습니다."));
            }
            Some(profiles)
        } else {
            None
        };
        if choice == Choice::Local {
            self.set("localOnly", true)?;
            self.hooks.changed();
            return Ok(None);
        }
        self.command.set(true);
        let guard = CommandGuard(&self.command);
        self.hooks.changed();
        let session = Session {
            generation: self.generation.get(),
            account,
            manual: true,
            finishing: false,
        };
        let result = match self.hooks.before_import(choice).await {
            Err(e) => Err(e),
            Ok(()) => {
                let result = self.import(&session, choice, replacement).await;
                self.hooks.finish_import(result.is_ok()).await;
                result
            }
        };
        drop(guard);
        if result.is_ok() {
            self.request();
        }
        self.hooks.changed();
        result
    }

    fn check_import(&self, s: &Session) -> Result<(), SyncError> {
        self.check(s)
            .map_err(|_| SyncError::msg("연결 상태가 바뀌었습니다. 다시 확인해 주세요."))
    }

    async fn import(
        self: &Rc<Self>,
        s: &Session,
        choice: Choice,
        replacement: Option<Vec<RemoteProfile>>,
    ) -> Outcome {
        self.check_import(s)?;
        if let Some(profiles) = &replacement {
            self.confirm_unchanged(s, profiles).await?;
        }
        let action: ApplyAction = {
            let (this, s) = (self.clone(), s.clone());
            Box::new(move |ctx| {
                this.transaction(|| this.commit_import(&s, choice, replacement.as_deref(), ctx))
            })
        };
        let reselect = if choice == Choice::Remote {
            Reselect::Always
        } else {
            Reselect::No
        };
        self.hooks.apply(action, reselect, None).await
    }

    /// 바꾸기 직전에 Google 데이터를 다시 읽어, 화면에 보인 것과 같은지 확인한다.
    async fn confirm_unchanged(
        &self,
        s: &Session,
        profiles: &[RemoteProfile],
    ) -> Result<(), SyncError> {
        let before = self.damaged()?.len();
        let read = self.read_drive(s, false).await.map_err(|e| match e {
            SyncError::Stopped => SyncError::msg("연결 상태가 바뀌었습니다. 다시 확인해 주세요."),
            other => other,
        })?;
        let changed = before != read.damaged.len()
            || read.previous.len() != read.files.len()
            || read.files.iter().any(|(id, f)| {
                read.previous.get(id).is_none_or(|p| {
                    !Arc::ptr_eq(&f.envelope, &p.envelope) && !same_json(&f.envelope, &p.envelope)
                })
            });
        self.transaction(|| self.save_drive(&read.scan.cursor, &read.files, &read.damaged))?;
        if changed || !read.damaged.is_empty() {
            return Err(SyncError::msg(
                "Google 데이터가 바뀌었습니다. 갱신된 내용을 확인한 뒤 다시 선택해 주세요.",
            ));
        }
        let mut retained = Vec::new();
        for p in profiles {
            retained.extend(self.store.local_profile_of(&p.id)?);
        }
        if self
            .store
            .profiles_with_pending()?
            .iter()
            .any(|owner| !retained.contains(owner))
        {
            return Err(SyncError::msg(
                "교체 대상 프로필에 저장할 자동 기록이 남아 있습니다. 프로필 관리에서 대기 기록을 먼저 처리해 주세요.",
            ));
        }
        Ok(())
    }

    fn commit_import(
        &self,
        s: &Session,
        choice: Choice,
        replacement: Option<&[RemoteProfile]>,
        ctx: &ApplyContext,
    ) -> Result<(), SyncError> {
        self.check_import(s)?;
        let files = self.cached_files()?;
        let mut previous = None;
        for k in ["profileDataAccount", "boundAccount", "restoreAccountHint"] {
            if previous.is_none() {
                previous = self.meta_text(k)?;
            }
        }
        let changing = previous.is_some_and(|p| p != s.account);
        let whole = choice == Choice::Remote;
        if whole || changing || self.meta_flag("needsRebase")? {
            self.store.rebase_own(!whole, changing)?;
        }
        if let Some(profiles) = replacement {
            let envelopes: Vec<Value> = files.values().map(|f| (*f.envelope).clone()).collect();
            let ids: Vec<String> = profiles.iter().map(|p| p.id.clone()).collect();
            self.store.prepare_remote_import(&envelopes, &ids)?;
        }
        for f in files.values() {
            self.store.merge_envelope(&f.envelope)?;
        }
        self.store_apply(ctx, &[], true, whole)?;
        if let Some(profiles) = replacement {
            let live = self.store.list(false)?;
            for p in profiles {
                let local = self.store.local_profile_of(&p.id)?;
                if !live
                    .iter()
                    .any(|l| !l.name.is_empty() && Some(&l.id) == local.as_ref())
                {
                    return Err(SyncError::msg(
                        "가져올 프로필을 모두 복원하지 못해 이 PC의 데이터를 유지했습니다. 양쪽 병합으로 다시 시도해 주세요.",
                    ));
                }
            }
        }
        self.set("homeworkProgressReconciled", 2)?;
        self.set("profileDataAccount", s.account.as_str())?;
        self.set("boundAccount", s.account.as_str())?;
        self.set("awaitingChoice", false)?;
        self.set("localOnly", false)?;
        self.set("restoreAccountHint", Value::Null)?;
        self.set("needsRebase", false)
    }

    /// 확인할 변경에서 값을 고른다. `candidate`가 `local`이면 이 PC의 값을 쓴다.
    pub async fn resolve(self: &Rc<Self>, key: &str, candidate: &str) -> Outcome {
        if self.is_syncing() || !self.hooks.ready() {
            return Err(SyncError::msg("저장을 마친 뒤 다시 시도해 주세요."));
        }
        let review = self
            .details()?
            .reviews
            .into_iter()
            .find(|r| r.key == key)
            .ok_or_else(|| SyncError::msg("변경 목록이 갱신되었습니다. 다시 확인해 주세요."))?;
        if review.reason == "pending-records" {
            return Err(SyncError::msg(
                "프로필 관리에서 대기 기록을 먼저 처리해 주세요.",
            ));
        }
        self.hooks.assert_review(key)?;
        let parts: Vec<String> = serde_json::from_str(key).unwrap_or_default();
        let part = |i: usize| parts.get(i).map_or("", String::as_str);
        let local = self.store.local_profile_of(part(1))?;
        let chosen = review
            .candidates
            .iter()
            .find(|c| candidate != "local" && c.id == candidate);
        let deleting = part(0) == "profile"
            && part(2) == "deleted"
            && chosen.is_some_and(|c| c.value == Value::Bool(true));
        // 지금 쓰는 프로필의 이름·서버는 값이 정말 바뀔 때만 프로필을 다시 고르게 한다.
        let changes = chosen.is_some_and(|c| !same_json(&c.value, &review.current));
        let reselect = match &local {
            Some(id) if review.reason == "playing-profile" && changes => {
                Reselect::IfActive(id.clone())
            }
            _ => Reselect::No,
        };
        self.command.set(true);
        let guard = CommandGuard(&self.command);
        self.hooks.changed();
        let action: ApplyAction = {
            let this = self.clone();
            let (generation, account) = (self.generation.get(), self.hooks.account());
            let (key, candidate) = (key.to_string(), candidate.to_string());
            Box::new(move |ctx| {
                if generation != this.generation.get()
                    || account != this.hooks.account()
                    || !this.hooks.enabled()
                {
                    return Err(SyncError::msg(
                        "Google 연결이 바뀌었습니다. 다시 확인해 주세요.",
                    ));
                }
                this.transaction(|| {
                    this.store.sync_resolve(&key, &candidate)?;
                    this.store_apply(ctx, &[key], false, false)
                })
            })
        };
        let result = self
            .hooks
            .apply(action, reselect, local.filter(|_| deleting))
            .await
            .map_err(|e| match e {
                SyncError::ApplyDeferred(editor) => SyncError::msg(format!(
                    "{editor}에서 작성 중인 내용을 저장하거나 취소한 뒤 다시 적용해 주세요. 입력은 그대로 유지했습니다."
                )),
                other => other,
            });
        drop(guard);
        if result.is_ok() {
            self.request();
        }
        self.hooks.changed();
        result
    }

    /// "나중에 설정"으로 멈춘 연결을 다시 시작한다. 다음 수동 확인이 첫 연결 선택을 다시 만든다.
    pub fn resume_connection(&self) -> Result<(), SyncError> {
        if self.is_syncing() {
            return Err(SyncError::msg(
                "진행 중인 작업을 마친 뒤 다시 시도해 주세요.",
            ));
        }
        self.transaction(|| {
            self.set("localOnly", false)?;
            self.set("awaitingChoice", false)
        })
    }
}
