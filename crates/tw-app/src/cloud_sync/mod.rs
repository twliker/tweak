//! 프로필 Google Drive 동기화 서비스 (기존 `profileCloudSync.ts`). 규칙은 [`tw_sync`]에 있다.
//!
//! 기능 계약
//! - 로그인·연결 방법 선택·지금 동기화 같은 동작은 [`Actions`]로만 한다. 화면은 [`CloudBoard`]를 보고 그린다
//!   (화면 테스트는 가짜 [`Actions`]와 직접 채운 상태를 쓴다).
//! - "나중에 설정"은 동기화만 끄고 Google 로그인은 남긴다. 다시 켤 때는 브라우저 로그인 없이 첫 연결 선택부터 한다.
//! - 동기화를 쓰고 있었는데 로그인이 끊기면 알림을 한 번 띄운다.
//! - 앱을 끝낼 때는 이 PC의 변경만 최대 3초(업데이트 설치 중이면 0.5초) 보내 보고 끝낸다. 못 보낸 변경은 다음 실행에서 보낸다.
//! - OAuth 앱 정보 없이 빌드했으면 로그인이 안내 문구로 실패한다.

pub mod backup;
mod host;
mod platform;
pub mod presentation;
mod transport;

use std::cell::{Cell, RefCell};
use std::future::{Future, poll_fn};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::task::Poll;
use std::time::{Duration, Instant};

use gpui_kit::{App, AppContext as _, AsyncApp, Context, Entity, Global};
use serde_json::{Value, json};
use tw_store::profiles::ProfileStore;
use tw_sync::auth::{GoogleAuth, UserProfile};
use tw_sync::coordinator::{Choice, Connection, Coordinator, SHUTDOWN_MS, Transport};
use tw_sync::drive::GoogleDrive;

use crate::device_settings::DeviceSettings;
use crate::game_model::GameModel;
use crate::recording;
use crate::wake::Wake;
use host::{AUTO_KEY, EMAIL_KEY, ENABLED_KEY, Host};
use presentation::Status;

/// 할 일이 있는지 보는 간격
const TICK: Duration = Duration::from_millis(500);
/// 바뀌었다는 알림이 없어도 상태를 다시 읽는 간격 (이 PC에서 바꾼 값이 전송 대기로 보이게 한다)
const STATUS_EVERY: Duration = Duration::from_secs(5);
const UPDATE_FLUSH_MS: u64 = 500;

/// 설정 화면에서 하는 동작
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Login,
    CancelLogin,
    /// "나중에 설정" 뒤 다시 켜기
    Resume,
    Logout,
    SetAuto(bool),
    Sync,
    Choose(Choice),
    Resolve {
        key: String,
        candidate: String,
    },
    ShowBackup,
}

pub trait Actions {
    fn run(&self, action: Action, cx: &mut App);
}

pub struct ActionsHandle(pub Rc<dyn Actions>);
impl Global for ActionsHandle {}

/// 동작을 한다. 서비스가 없으면(기록 엔진을 준비하지 못함) 아무것도 하지 않는다.
pub fn run(action: Action, cx: &mut App) {
    if let Some(actions) = cx.try_global::<ActionsHandle>().map(|h| h.0.clone()) {
        actions.run(action, cx);
    }
}

/// 화면에 보일 동기화 상태
#[derive(Default)]
pub struct CloudBoard {
    pub status: Status,
    /// 진행 중인 동작
    pub busy: Option<Action>,
    /// 마지막 동작의 결과 (문구, 오류인지)
    pub feedback: Option<(String, bool)>,
    /// 동작마다 늘어난다. 로그아웃 뒤 늦게 끝난 동작을 가린다.
    serial: u64,
}

pub struct CloudBoardHandle(pub Entity<CloudBoard>);
impl Global for CloudBoardHandle {}

impl CloudBoard {
    pub fn init(cx: &mut App) -> Entity<CloudBoard> {
        let board = cx.new(|_| CloudBoard::default());
        cx.set_global(CloudBoardHandle(board.clone()));
        board
    }

    pub fn try_global(cx: &App) -> Option<Entity<CloudBoard>> {
        cx.try_global::<CloudBoardHandle>().map(|h| h.0.clone())
    }

    pub fn start(&mut self, action: Action, cx: &mut Context<Self>) -> u64 {
        self.busy = Some(action);
        self.feedback = None;
        self.serial += 1;
        cx.notify();
        self.serial
    }

    /// `serial`의 동작이 끝났다.
    pub fn done(
        &mut self,
        serial: u64,
        result: Result<Option<String>, String>,
        cx: &mut Context<Self>,
    ) {
        if serial != self.serial {
            return;
        }
        self.busy = None;
        self.feedback = match result {
            Ok(text) => text.map(|t| (t, false)),
            Err(e) => Some((e, true)),
        };
        cx.notify();
    }
}

/// 지금 보일 표시 (연결하지 않았으면 `None`)
pub fn indicator(checklist: bool, cx: &App) -> Option<presentation::Presentation> {
    presentation::presentation(&CloudBoard::try_global(cx)?.read(cx).status, checklist)
}

type Open = Arc<dyn Fn(&str) -> Result<(), String> + Send + Sync>;

pub struct CloudSync {
    data_dir: PathBuf,
    auth: Arc<GoogleAuth>,
    store: &'static ProfileStore<'static>,
    host: Rc<Host>,
    coordinator: Rc<Coordinator>,
    /// 로그인 주소를 여는 길
    open: Open,
    cancel_login: RefCell<Option<Arc<AtomicBool>>>,
    stopping: Cell<bool>,
    reauth_told: Cell<bool>,
    read_at: Cell<Option<Instant>>,
}

struct CloudSyncHandle(Rc<CloudSync>);
impl Global for CloudSyncHandle {}

type Done = Result<Option<String>, String>;

fn save(cx: &mut App, values: &[(&str, Value)], error: &str) -> Result<(), String> {
    for (k, v) in values {
        DeviceSettings::set(cx, k, Some(v.clone())).map_err(|e| {
            eprintln!("[동기화] {e}");
            error.to_string()
        })?;
    }
    Ok(())
}

impl CloudSync {
    /// 서비스를 만들어 건다. 스케줄러는 [`CloudSync::spawn`]으로 시작한다.
    pub fn install(
        data_dir: &Path,
        auth: Arc<GoogleAuth>,
        store: &'static ProfileStore<'static>,
        transport: Rc<dyn Transport>,
        open: Open,
        now: impl Fn() -> i64 + 'static,
        cx: &mut App,
    ) -> Rc<Self> {
        if CloudBoard::try_global(cx).is_none() {
            CloudBoard::init(cx);
        }
        let host = Host::new(cx.to_async(), data_dir, auth.clone(), store);
        host.refresh(cx);
        let coordinator = Coordinator::new(store, transport, host.clone(), now, platform::random);
        host.connect(&coordinator);
        let service = Rc::new(CloudSync {
            data_dir: data_dir.to_path_buf(),
            auth,
            store,
            host,
            coordinator,
            open,
            cancel_login: RefCell::default(),
            stopping: Cell::default(),
            reauth_told: Cell::default(),
            read_at: Cell::default(),
        });
        cx.set_global(CloudSyncHandle(service.clone()));
        cx.set_global(ActionsHandle(Rc::new(Service(service.clone()))));
        service.publish(cx);
        service
    }

    fn spawn(self: &Rc<Self>, cx: &mut App) {
        let service = self.clone();
        cx.spawn(async move |cx| {
            while !service.stopping.get() {
                cx.background_executor().timer(TICK).await;
                cx.update(|cx| service.tick(cx));
            }
        })
        .detach();
        let service = self.clone();
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(TICK).await;
                if service.stopping.get() {
                    break;
                }
                // 실패는 엔진이 상태에 남기고 다시 시도한다.
                if let Ok(Some(warning)) = service.coordinator.run_due_work().await {
                    eprintln!("[동기화] {warning}");
                }
            }
        })
        .detach();
        let mut playing = None;
        let service = Rc::downgrade(self);
        cx.observe(&GameModel::global(cx), move |model, cx| {
            let game = model.read(cx).game;
            let now = game.map(|g| !g.minimized);
            if now != playing
                && let Some(s) = service.upgrade()
            {
                s.coordinator.activity_changed(now == Some(true));
                if playing.is_none() {
                    s.coordinator.request();
                }
            }
            playing = now;
        })
        .detach();
    }

    /// 스케줄러에 답할 값과 화면 상태를 맞춘다.
    pub fn tick(&self, cx: &mut App) {
        self.host.refresh(cx);
        let old = self
            .read_at
            .get()
            .is_none_or(|at| at.elapsed() >= STATUS_EVERY);
        if self.host.take_dirty() || old {
            self.publish(cx);
        }
    }

    fn status(&self, cx: &App) -> Status {
        let linked = self.auth.is_logged_in();
        let email = self
            .auth
            .profile()
            .map(|p| p.email)
            .filter(|e| !e.is_empty())
            .or_else(|| {
                DeviceSettings::get(cx, EMAIL_KEY).and_then(|v| v.as_str().map(String::from))
            })
            .unwrap_or_default();
        let flag = |key: &str| DeviceSettings::get(cx, key).and_then(|v| v.as_bool());
        let details = linked
            .then(|| {
                self.coordinator
                    .details()
                    .map_err(|e| eprintln!("[동기화] 상태를 읽지 못했습니다: {e}"))
                    .ok()
            })
            .flatten();
        let local_profiles = match &details {
            Some(d) if d.connection == Connection::Choice => {
                self.store.list(false).map_or(0, |l| {
                    l.iter().filter(|p| !p.name.trim().is_empty()).count()
                })
            }
            _ => 0,
        };
        Status {
            details,
            linked,
            reauth: !linked && flag(ENABLED_KEY) == Some(true) && !email.is_empty(),
            email,
            auto: flag(AUTO_KEY) != Some(false),
            syncing: self.coordinator.is_syncing(),
            uploading: self.coordinator.is_uploading(),
            error: self.coordinator.error(),
            retries: self.coordinator.retry_count(),
            local_profiles,
        }
    }

    fn publish(&self, cx: &mut App) {
        self.read_at.set(Some(Instant::now()));
        let status = self.status(cx);
        let reauth = status.reauth;
        if let Some(board) = CloudBoard::try_global(cx)
            && board.read(cx).status != status
        {
            board.update(cx, |b, cx| {
                b.status = status;
                cx.notify();
            });
        }
        crate::launcher_board::set_cloud(indicator(false, cx), cx);
        if reauth && !self.reauth_told.replace(reauth) {
            crate::alert_toast::show(tw_core::alert_toast::Request::google_login(), cx);
        } else if !reauth {
            self.reauth_told.set(false);
        }
    }

    // ---- 동작 ----

    async fn login(&self, cx: &AsyncApp) -> Done {
        let cancel = Arc::new(AtomicBool::new(false));
        *self.cancel_login.borrow_mut() = Some(cancel.clone());
        let (auth, open) = (self.auth.clone(), self.open.clone());
        let result: Result<UserProfile, String> = cx
            .background_executor()
            .spawn(async move { tw_sync::login::login(&auth, &cancel, &*open) })
            .await;
        self.cancel_login.borrow_mut().take();
        let profile = result?;
        cx.update(|cx| {
            save(
                cx,
                &[
                    (ENABLED_KEY, json!(true)),
                    (EMAIL_KEY, json!(profile.email)),
                ],
                "Google 연결 설정을 저장하지 못했습니다.",
            )?;
            self.tick(cx);
            Ok::<_, String>(())
        })?;
        self.coordinator.sync().await.map_err(|e| e.to_string())?;
        Ok((self.connection() == Connection::Ready)
            .then(|| "Google에 다시 연결했습니다.".to_string()))
    }

    fn connection(&self) -> Connection {
        self.coordinator
            .details()
            .map_or(Connection::Checking, |d| d.connection)
    }

    async fn resume(&self, cx: &AsyncApp) -> Done {
        let email = self
            .auth
            .account()
            .and_then(|_| self.auth.profile())
            .map(|p| p.email)
            .ok_or("Google 로그인이 만료되었습니다. 다시 로그인해 주세요.")?;
        self.coordinator
            .resume_connection()
            .map_err(|e| e.to_string())?;
        cx.update(|cx| {
            save(
                cx,
                &[(ENABLED_KEY, json!(true)), (EMAIL_KEY, json!(email))],
                "Google 동기화 설정을 저장하지 못했습니다. 다시 시도해 주세요.",
            )?;
            self.tick(cx);
            Ok::<_, String>(())
        })?;
        self.coordinator.sync().await.map_err(|e| e.to_string())?;
        Ok(Some(
            if self.connection() == Connection::Choice {
                "사용할 데이터를 선택한 뒤 동기화 시작을 눌러 주세요."
            } else {
                "Google 동기화를 다시 켰습니다."
            }
            .into(),
        ))
    }

    fn logout(&self, cx: &mut App) {
        if let Some(cancel) = &*self.cancel_login.borrow() {
            cancel.store(true, Ordering::Relaxed);
        }
        self.coordinator.cancel();
        self.auth.logout();
        let _ = save(
            cx,
            &[(ENABLED_KEY, json!(false)), (EMAIL_KEY, json!(""))],
            "",
        );
        self.host.refresh(cx);
        self.publish(cx);
    }

    async fn sync(&self) -> Done {
        use tw_sync::coordinator::Hooks as _;
        if self.auth.account().is_none() || !self.host.enabled() {
            return Err("Google 계정으로 동기화를 먼저 연결해 주세요.".into());
        }
        let warning = self.coordinator.sync().await.map_err(|e| e.to_string())?;
        let d = self.coordinator.details().map_err(|e| e.to_string())?;
        let message = if d.connection == Connection::Choice {
            "처음 연결할 데이터를 선택해 주세요.".into()
        } else if d.upload_blocked {
            "이 PC의 Google 파일을 읽을 수 없어 전송을 보류했습니다. 변경은 이 PC에 보관됩니다."
                .into()
        } else if let Some(deferred) = d.remote_deferred {
            deferred
        } else if d.damaged_files > 0 {
            format!(
                "읽을 수 없는 Google 파일 {}개를 보류했습니다.",
                d.damaged_files
            )
        } else {
            "동기화를 완료했습니다.".into()
        };
        Ok(Some(with_warning(message, warning)))
    }

    async fn choose(&self, choice: Choice, cx: &AsyncApp) -> Done {
        let warning = self
            .coordinator
            .choose(choice)
            .await
            .map_err(|e| e.to_string())?;
        if choice == Choice::Local {
            cx.update(|cx| {
                save(
                    cx,
                    &[(ENABLED_KEY, json!(false))],
                    "Google 동기화를 끄는 설정을 저장하지 못했습니다.",
                )?;
                self.host.refresh(cx);
                Ok::<_, String>(())
            })?;
        }
        let select = cx.update(|cx| {
            recording::read_engine(cx, |e| {
                e.rec.service.status().is_ok_and(|s| {
                    s.selection_required && s.profiles.iter().any(|p| !p.name.trim().is_empty())
                })
            })
        });
        let hint = if select == Some(true) {
            " 프로필 관리에서 사용할 프로필을 선택해 주세요."
        } else {
            ""
        };
        let message = match choice {
            Choice::Local => {
                "이 PC에 계속 저장합니다. 나중에 Google 동기화를 설정할 수 있습니다.".into()
            }
            Choice::Remote => format!("Google 데이터를 가져왔습니다.{hint}"),
            Choice::Merge => format!("Google 동기화를 설정했습니다.{hint}"),
        };
        Ok(Some(with_warning(message, warning)))
    }

    async fn resolve(&self, key: &str, candidate: &str) -> Done {
        let warning = self
            .coordinator
            .resolve(key, candidate)
            .await
            .map_err(|e| e.to_string())?;
        Ok(Some(match warning {
            Some(w) => format!("변경을 적용했습니다. {w}"),
            None => "적용했습니다.".into(),
        }))
    }

    fn show_backup(&self) -> Result<(), String> {
        let path = self
            .coordinator
            .backup_path()
            .and_then(|p| backup::shown(&self.data_dir, &p))
            .ok_or("백업 파일을 찾지 못했습니다.")?;
        tw_win32::reveal_file(&path)
    }
}

fn with_warning(message: String, warning: Option<String>) -> String {
    match warning {
        Some(w) => format!("{message} {w}"),
        None => message,
    }
}

struct Service(Rc<CloudSync>);

impl Actions for Service {
    fn run(&self, action: Action, cx: &mut App) {
        let s = self.0.clone();
        let Some(board) = CloudBoard::try_global(cx) else {
            return;
        };
        let say = |text: Option<(String, bool)>, cx: &mut App| {
            board.update(cx, |b, cx| {
                b.feedback = text;
                cx.notify();
            });
        };
        // 다른 동작이 진행 중이어도 되는 것
        match &action {
            Action::CancelLogin => {
                if let Some(cancel) = &*s.cancel_login.borrow() {
                    cancel.store(true, Ordering::Relaxed);
                }
                return;
            }
            Action::Logout => {
                s.logout(cx);
                board.update(cx, |b, cx| {
                    b.serial += 1;
                    b.busy = None;
                    b.feedback = None;
                    cx.notify();
                });
                return;
            }
            Action::ShowBackup => {
                say(s.show_backup().err().map(|e| (e, true)), cx);
                return;
            }
            Action::SetAuto(on) => {
                let saved = save(
                    cx,
                    &[(AUTO_KEY, json!(on))],
                    "자동 동기화 설정을 저장하지 못했습니다.",
                );
                s.host.refresh(cx);
                if *on {
                    s.coordinator.request();
                }
                s.publish(cx);
                say(saved.err().map(|e| (e, true)), cx);
                return;
            }
            _ => {}
        }
        if board.read(cx).busy.is_some() || s.stopping.get() {
            return;
        }
        s.host.refresh(cx);
        let serial = board.update(cx, |b, cx| b.start(action.clone(), cx));
        cx.spawn(async move |cx| {
            let result = match &action {
                Action::Login => s.login(cx).await,
                Action::Resume => s.resume(cx).await,
                Action::Sync => s.sync().await,
                Action::Choose(choice) => s.choose(*choice, cx).await,
                Action::Resolve { key, candidate } => s.resolve(key, candidate).await,
                Action::CancelLogin | Action::Logout | Action::SetAuto(_) | Action::ShowBackup => {
                    Ok(None)
                }
            };
            cx.update(|cx| {
                s.host.refresh(cx);
                s.publish(cx);
                board.update(cx, |b, cx| b.done(serial, result, cx));
            });
        })
        .detach();
    }
}

/// 앱 시작 때. 기록 엔진이 없으면(DB를 열지 못함) 동기화하지 않는다.
pub fn init(data_dir: &Path, cx: &mut App) {
    CloudBoard::init(cx);
    let Some(store) = recording::read_engine(cx, |e| e.store) else {
        return;
    };
    let http = Arc::new(platform::WinHttp);
    let auth = Arc::new(GoogleAuth::new(
        data_dir,
        http.clone(),
        Arc::new(platform::UserCipher),
        platform::credentials(),
        recording::now_ms,
    ));
    let drive = Arc::new(GoogleDrive::new(
        http,
        auth.clone(),
        recording::now_ms,
        Box::new(|sample| crate::internet_time::clock().0.observe(sample)),
    ));
    let transport = Rc::new(transport::DriveTransport::new(
        drive,
        cx.background_executor().clone(),
    ));
    // 강제 종료로 남은 연결 전 백업 작업 폴더를 정리한다. 이때는 만드는 중인 백업이 없다.
    backup::clean_stages(data_dir);
    let service = CloudSync::install(
        data_dir,
        auth,
        store,
        transport,
        Arc::new(tw_win32::open_url),
        recording::now_ms,
        cx,
    );
    service.spawn(cx);
}

/// 절전에서 깨어남·잠금 해제·네트워크가 다시 이어짐
pub fn wake(event: Wake, cx: &mut App) {
    let Some(s) = cx.try_global::<CloudSyncHandle>().map(|h| h.0.clone()) else {
        return;
    };
    match event {
        Wake::Resumed | Wake::Unlocked => s.coordinator.request(),
        Wake::Reconnected => s.coordinator.network_reconnected(),
    }
}

/// 앱을 끝내기 전: 이 PC의 변경을 보내 본다. 정한 시간이 지나면 그만둔다.
pub async fn flush(updating: bool, cx: &AsyncApp) {
    let Some(s) = cx.update(|cx| cx.try_global::<CloudSyncHandle>().map(|h| h.0.clone())) else {
        return;
    };
    s.stopping.set(true);
    if let Some(cancel) = &*s.cancel_login.borrow() {
        cancel.store(true, Ordering::Relaxed);
    }
    cx.update(|cx| {
        if let Some(Err(e)) = recording::with_engine(cx, |e| e.rec.checkpoint()) {
            eprintln!("[동기화] 종료 전 상태를 저장하지 못했습니다: {e}");
        }
        s.host.refresh(cx);
    });
    let limit = if updating {
        UPDATE_FLUSH_MS
    } else {
        SHUTDOWN_MS
    };
    let mut timer = Box::pin(cx.background_executor().timer(Duration::from_millis(limit)));
    let mut work = Box::pin(s.coordinator.flush_for_shutdown());
    let finished = poll_fn(|cx| {
        if work.as_mut().poll(cx).is_ready() {
            Poll::Ready(true)
        } else if timer.as_mut().poll(cx).is_ready() {
            Poll::Ready(false)
        } else {
            Poll::Pending
        }
    })
    .await;
    if !finished {
        s.coordinator.cancel();
    }
}

#[cfg(test)]
mod tests;
