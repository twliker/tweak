//! 자동 업데이트 (기존 `updater.ts`, 규칙은 [`tw_core::update`]).
//!
//! 업데이트 조건과 방식은 기존과 같다. 받고 설치하는 수단만 Electron(`electron-updater`) 대신 GitHub 릴리스와 설치 파일을 쓴다.
//!
//! - 켤 때: 업데이트 창(기존 스플래시)을 띄우고 확인한 뒤 앱에 들어간다. 확인이 5초 안에 끝나지 않으면 먼저 들어간다.
//!   - 시험판을 쓰는 중 새 시험판: 앱에 들어가고 표시만 한다(알림 없음).
//!   - 자동 업데이트를 켰으면: 앱을 잠그고(업데이트 창만 보임) 최신 버전을 받는다.
//!   - 꺼도 필수 업데이트가 있으면: 잠그고 가장 새 필수 버전을 받는다.
//!   - 아니면: 앱에 들어가고 앱 정보 탭 표시와 Windows 알림(누르면 환경 설정)으로 알린다.
//!   - 최신이거나 확인에 실패하면 0.6초 뒤 앱에 들어간다. 받다가 실패하면 잠금을 풀고 들어간다.
//! - 받으면 1.5초 뒤 설치한다. 저장하지 않은 입력이 있으면 먼저 묻고([`crate::exit_guard`]), 일반 업데이트에서 미루면
//!   잠금을 풀고 앱에 들어가며 TWeak을 끝낼 때 설치한다(기존 `autoInstallOnAppQuit`). 필수 업데이트는 저장할 기회만 준다.
//! - 받는 동안 작업 표시줄에 진행률을 보인다.
//! - 환경 설정 › 앱 정보의 "업데이트 확인"도 같은 규칙을 따른다(자동 업데이트를 켰으면 잠그고 받는다).
//! - Microsoft Store 설치본: Store 패키지 업데이트를 직접 확인한다. 필수이거나 자동 업데이트를 켰으면 잠그고 설치하고,
//!   아니면 알리기만 한다. 설치를 마치면 끝내고 새 패키지를 다시 켠다. 필수 업데이트 설치에 실패하면 잠금을 유지하고
//!   업데이트 창에 "다시 시도"·"Store 열기"를 보인다.
//! - 시작 실패(프로필 데이터 준비 실패) 뒤 "새 버전 확인": 설정과 상관없이 새 버전을 받아 설치한다. 없거나 실패하거나
//!   진행이 멈추면(확인 20초, 받기 120초) 끝낸다. GitHub 설치본만 할 수 있다.
//! - 받기: GitHub 주소의 `https`만, 넘어가기 5번까지, 크기와(알려 주면) SHA-256을 확인한 뒤 `updates` 폴더에 둔다.
//! - 릴리스 저장소는 빌드할 때 `TWEAK_UPDATE_REPO`(`owner/repo`)로 정한다. 정하지 않았거나 개발 실행이면 확인하지 않는다.
//! - 인터넷은 [`crate::web`] 포트로, 설치·Store·알림은 [`UpdateHost`] 뒤에 둔다(테스트는 가짜).

use std::cell::Cell;
use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use gpui_kit::*;
use sha2::{Digest, Sha256};
use tw_core::exit_guard::Purpose;
use tw_core::update::{self, Decision, Offer, SplashStatus};
use tw_win32::{StoreCheck, StoreInstall};

use crate::web::Web;

const USER_AGENT: &str = "TWeak-Updater";
const MAX_REDIRECTS: usize = 5;
const DOWNLOAD_TIMEOUT_MS: u32 = 60_000;

/// Microsoft Store 패키지 업데이트 (뒤 스레드에서 쓴다)
pub trait StoreUpdates: Send + Sync {
    fn check(&self) -> Result<StoreCheck, String>;
    /// `owner`는 동의 창을 띄울 창(없으면 0), `progress`는 0~100
    fn install(
        &self,
        owner: isize,
        progress: Arc<dyn Fn(u8) + Send + Sync>,
    ) -> Result<StoreInstall, String>;
}

pub trait UpdateHost {
    fn current_version(&self) -> String;
    /// 릴리스 목록 주소. 확인하지 않을 때는 그 이유
    fn feed(&self) -> Result<String, String>;
    fn download_dir(&self) -> PathBuf;
    /// Microsoft Store로 설치했는지
    fn store_mode(&self) -> bool;
    fn store(&self) -> Arc<dyn StoreUpdates>;
    /// Windows의 Store 업데이트·다운로드 화면을 연다
    fn open_store(&self) -> Result<(), String>;
    /// Store 업데이트로 Windows가 TWeak을 끝내면 다시 켜게 등록한다
    fn register_store_restart(&self) -> bool;
    /// TWeak이 끝나면 새 패키지를 켜는 도우미를 띄운다
    fn relaunch_after_exit(&self) -> Result<(), String>;
    /// 설치 파일을 실행한다 (조용히 설치한 뒤 TWeak을 다시 켠다)
    fn launch_installer(&self, path: &Path) -> Result<(), String>;
    /// 작업 표시줄 진행률 (`None`이면 지운다)
    fn taskbar_progress(&self, fraction: Option<f64>, cx: &mut App);
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Idle,
    /// 확인하지 않는다 (이유)
    Off(String),
    Checking,
    Latest,
    Available(Offer),
    Downloading {
        offer: Offer,
        received: u64,
        total: u64,
    },
    Downloaded {
        offer: Offer,
        path: PathBuf,
    },
    /// Store에 새 버전이 있다 (설치를 기다림)
    StoreAvailable {
        version: Option<String>,
        mandatory: bool,
    },
    StoreInstalling {
        version: Option<String>,
        mandatory: bool,
        percent: u8,
    },
    /// Store 설치를 마쳤다 (곧 끝내고 다시 켠다)
    StoreReady,
    Error(String),
}

/// Store에서 찾은 업데이트 (기존 `pendingStoreUpdate`)
#[derive(Clone, Debug, PartialEq)]
struct StorePending {
    version: Option<String>,
    mandatory: bool,
}

type Ready = Box<dyn FnOnce(&mut App)>;

pub struct Updater {
    pub state: State,
    host: Rc<dyn UpdateHost>,
    /// 업데이트 창에 보일 상태 (`None`이면 창을 띄우지 않는다)
    pub splash: Option<SplashStatus>,
    /// 앱에 들어가기(또는 시작 실패 뒤 끝내기). 한 번만 부른다 (기존 `notifyReady`).
    ready: Option<Ready>,
    /// 켤 때 확인을 이미 시작했다 (기존 `isSetup`)
    setup: bool,
    /// 시작 실패 뒤 확인 중 (기존 `startupFailureRecovery`)
    recovery: bool,
    /// 받는 업데이트가 필수인지 (기존 `isMandatory`)
    mandatory: bool,
    store_pending: Option<StorePending>,
    store_installing: bool,
    /// 설치 확인을 묻는 중 (겹쳐 묻지 않는다)
    restart_asking: bool,
    /// 끝낼 때 설치할 파일
    pending_install: Option<PathBuf>,
    launched: Cell<bool>,
    task: Option<Task<()>>,
    ticker: Option<Task<()>>,
    /// 켤 때 기다림·시작 실패 뒤 멈춤 감시
    timer: Option<Task<()>>,
}

struct UpdaterHandle(Entity<Updater>);
impl Global for UpdaterHandle {}

impl Updater {
    /// Microsoft Store 설치본인지 (설정 화면 문구가 GitHub·Store로 갈린다)
    pub fn store_mode(&self) -> bool {
        self.host.store_mode()
    }

    pub fn init(host: Rc<dyn UpdateHost>, cx: &mut App) -> Entity<Updater> {
        let state = if host.store_mode() {
            State::Idle
        } else {
            match host.feed() {
                Ok(_) => State::Idle,
                Err(why) => State::Off(why),
            }
        };
        let entity = cx.new(|_| Updater {
            state,
            host,
            splash: None,
            ready: None,
            setup: false,
            recovery: false,
            mandatory: false,
            store_pending: None,
            store_installing: false,
            restart_asking: false,
            pending_install: None,
            launched: Cell::new(false),
            task: None,
            ticker: None,
            timer: None,
        });
        cx.set_global(UpdaterHandle(entity.clone()));
        cx.observe(&entity, |_, cx| crate::update_window::sync(cx))
            .detach();
        cx.observe_global::<crate::all_windows::AllWindows>(crate::update_window::sync)
            .detach();
        entity
    }

    pub fn try_global(cx: &App) -> Option<Entity<Updater>> {
        cx.try_global::<UpdaterHandle>().map(|h| h.0.clone())
    }

    /// 앱에 들어가기 전인지 (업데이트 창을 띄워 둔다)
    pub fn waiting_to_launch(&self) -> bool {
        self.ready.is_some()
    }
}

/// 새 버전이 있어 표시할지 (앱 정보 탭 점)
pub fn badge(cx: &App) -> bool {
    Updater::try_global(cx).is_some_and(|u| {
        matches!(
            u.read(cx).state,
            State::Available(_)
                | State::Downloading { .. }
                | State::Downloaded { .. }
                | State::StoreAvailable { .. }
                | State::StoreInstalling { .. }
        )
    })
}

fn auto_enabled(cx: &App) -> bool {
    update::auto_update_enabled(
        crate::device_settings::DeviceSettings::get(cx, update::AUTO_UPDATE_KEY).as_ref(),
    )
}

fn with(cx: &mut App, f: impl FnOnce(&mut Updater)) {
    if let Some(updater) = Updater::try_global(cx) {
        updater.update(cx, |u, cx| {
            f(u);
            cx.notify();
        });
    }
}

fn read<T>(cx: &App, f: impl FnOnce(&Updater) -> T) -> Option<T> {
    Updater::try_global(cx).map(|u| f(u.read(cx)))
}

/// 앱에 들어간다 (한 번만). 잠겨 있지 않으면 업데이트 창도 닫힌다.
fn notify_ready(cx: &mut App) {
    let Some(ready) = Updater::try_global(cx).and_then(|u| u.update(cx, |u, _| u.ready.take()))
    else {
        return;
    };
    ready(cx);
    with(cx, |u| {
        if !u.recovery {
            u.splash = None;
        }
    });
}

/// `ms` 뒤 앱에 들어간다 (기존 `setTimeout(notifyReady, 600)`).
fn ready_after(ms: u64, cx: &mut App) {
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(ms))
            .await;
        cx.update(notify_ready);
    })
    .detach();
}

/// 업데이트 잠금 (기존 `setMandatoryUpdateLock`)
fn set_lock(lock: bool, cx: &mut App) {
    let keep: Vec<isize> = crate::update_window::hwnd(cx).into_iter().collect();
    crate::all_windows::set_update_lock(lock, &keep, cx);
    if !lock {
        // 앱에 이미 들어갔으면 업데이트 창을 닫는다.
        with(cx, |u| {
            if u.ready.is_none() {
                u.splash = None;
            }
        });
    }
}

/// 기다림 감시를 건다 (기존 `armTimer`). 시간이 지나면 시작 실패 뒤면 끝내고, 아니면 앱에 들어간다.
fn arm_timer(ms: u64, cx: &mut App) {
    let task = cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(ms))
            .await;
        cx.update(|cx| {
            let recovery = read(cx, |u| u.recovery).unwrap_or(false);
            with(cx, |u| u.timer = None);
            if recovery {
                eprintln!(
                    "[UPDATER] 시작 실패 뒤 업데이트 확인·다운로드가 진행되지 않아 앱을 종료합니다."
                );
                set_lock(false, cx);
            } else {
                eprintln!("[UPDATER] 업데이트 확인 시간 초과 (5초). 앱을 시작합니다.");
            }
            notify_ready(cx);
        });
    });
    with(cx, |u| u.timer = Some(task));
}

fn clear_timer(cx: &mut App) {
    with(cx, |u| u.timer = None);
}

/// 켤 때 확인한다 (기존 `setupUpdater(launchMainApp)`). 확인을 마치면(또는 하지 않으면) `on_ready`로 앱에 들어간다.
pub fn start(on_ready: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    let Some(updater) = Updater::try_global(cx) else {
        on_ready(cx);
        return;
    };
    if updater.read(cx).setup {
        return;
    }
    let host = updater.read(cx).host.clone();
    updater.update(cx, |u, _| {
        u.setup = true;
        u.ready = Some(Box::new(on_ready));
    });
    if host.store_mode() {
        check_store(cx);
        return;
    }
    if let Err(why) = host.feed() {
        with(cx, |u| u.state = State::Off(why));
        notify_ready(cx);
        return;
    }
    let recovery = read(cx, |u| u.recovery).unwrap_or(false);
    arm_timer(
        if recovery {
            update::STARTUP_FAILURE_CHECK_TIMEOUT_MS
        } else {
            update::STARTUP_CHECK_TIMEOUT_MS
        },
        cx,
    );
    check_github(cx);
}

/// 시작 실패 뒤 새 버전을 확인할 수 있는 설치본인지 (Store·개발 실행·저장소 없음은 못 한다)
pub fn can_check_after_startup_failure(cx: &App) -> bool {
    read(cx, |u| !u.host.store_mode() && u.host.feed().is_ok()).unwrap_or(false)
}

/// 시작 실패 뒤 "새 버전 확인" (기존 `checkUpdateAfterStartupFailure`).
/// 새 버전이 있으면 설정과 상관없이 받아 설치하고, 없거나 실패하거나 멈추면 `on_finished`(끝내기)를 한 번 부른다.
pub fn check_after_startup_failure(on_finished: impl FnOnce(&mut App) + 'static, cx: &mut App) {
    let setup = read(cx, |u| u.setup).unwrap_or(true);
    if !can_check_after_startup_failure(cx) || setup {
        if setup {
            eprintln!("[UPDATER] 업데이트 확인이 이미 시작되어 시작 실패 뒤 확인을 건너뜁니다.");
        }
        on_finished(cx);
        return;
    }
    with(cx, |u| {
        u.recovery = true;
        u.splash = Some(SplashStatus::Checking { store: false });
    });
    start(on_finished, cx);
}

/// 환경 설정 › 앱 정보의 "업데이트 확인" (기존 `manualCheckForUpdate`)
pub fn check(manual: bool, cx: &mut App) {
    let _ = manual;
    let Some((host, busy)) = read(cx, |u| {
        (
            u.host.clone(),
            matches!(
                u.state,
                State::Checking
                    | State::Downloading { .. }
                    | State::Downloaded { .. }
                    | State::StoreInstalling { .. }
                    | State::StoreReady
            ) || u.store_installing,
        )
    }) else {
        return;
    };
    if busy {
        return;
    }
    if host.store_mode() {
        check_store(cx);
        return;
    }
    if let Err(why) = host.feed() {
        with(cx, |u| u.state = State::Off(why));
        return;
    }
    check_github(cx);
}

fn check_github(cx: &mut App) {
    let Some(host) = read(cx, |u| u.host.clone()) else {
        return;
    };
    let Ok(url) = host.feed() else {
        return;
    };
    let web = crate::web::web(cx);
    let current = host.current_version();
    with(cx, |u| {
        u.state = State::Checking;
        if u.ready.is_some() {
            u.splash = Some(SplashStatus::Checking { store: false });
        }
    });
    let job = cx.background_spawn(async move { fetch(web.as_ref(), &url) });
    let task = cx.spawn(async move |cx| {
        let result = job.await;
        cx.update(|cx| finish_check(result, &current, cx));
    });
    with(cx, |u| u.task = Some(task));
}

fn fetch(web: &dyn Web, url: &str) -> Result<Vec<update::Release>, String> {
    update::check_url(url)?;
    let r = web.get(
        url,
        &[
            ("User-Agent", USER_AGENT),
            ("Accept", "application/vnd.github+json"),
        ],
    )?;
    if !r.ok() {
        return Err(format!(
            "업데이트 정보를 가져오지 못했습니다 (HTTP {}). 잠시 후 다시 확인해 주세요.",
            r.status
        ));
    }
    update::parse_releases(&r.body)
}

/// 새 버전을 Windows 알림으로 알린다. 누르면 환경 설정을 연다.
fn notify_new_version(version: Option<&str>, cx: &mut App) {
    let (title, body) = update::notification(version);
    crate::notify::show_action(
        title,
        &body,
        |cx| {
            let _ = crate::window_registry::WindowRegistry::open(crate::features::settings::ID, cx);
        },
        cx,
    );
}

/// 확인 결과 (기존 `update-available`·`update-not-available`·`error`)
fn finish_check(result: Result<Vec<update::Release>, String>, current: &str, cx: &mut App) {
    clear_timer(cx);
    let auto = auto_enabled(cx);
    let decision = match result {
        Ok(list) => update::decide(current, &list, auto),
        Err(e) => {
            eprintln!("[UPDATER] 업데이트 확인 실패: {e}");
            fail(e, cx);
            return;
        }
    };
    let offer = match decision {
        Decision::Latest => {
            with(cx, |u| {
                u.state = State::Latest;
                if u.ready.is_some() {
                    u.splash = Some(SplashStatus::Latest);
                }
            });
            ready_after(update::READY_DELAY_MS, cx);
            return;
        }
        Decision::Available(offer) => *offer,
    };
    let recovery = read(cx, |u| u.recovery).unwrap_or(false);
    let found = SplashStatus::Found {
        version: Some(offer.release.version.clone()),
        mandatory: offer.mandatory,
        store: false,
    };
    if recovery {
        // 시작 실패 뒤: 앱을 시작할 수 없으므로 설정과 상관없이 받아 설치한다.
        if !read(cx, |u| u.ready.is_some()).unwrap_or(false) {
            return; // 이미 끝내기로 한 뒤 늦게 온 결과
        }
        arm_timer(update::STARTUP_FAILURE_DOWNLOAD_STALL_MS, cx);
        lock_and_download(offer, found, cx);
        return;
    }
    if update::silent_offer(current, &offer.release.version) {
        // 시험판을 쓰는 중 새 시험판: 앱에 들어가고 표시만 한다.
        with(cx, |u| u.state = State::Available(offer));
        notify_ready(cx);
        return;
    }
    if offer.auto_download {
        lock_and_download(offer, found, cx);
        return;
    }
    let version = offer.release.version.clone();
    with(cx, |u| u.state = State::Available(offer));
    notify_ready(cx);
    notify_new_version(Some(&version), cx);
}

/// 확인·받기·설치 시작 실패 (기존 `error` 이벤트): 잠금을 풀고 0.6초 뒤 앱에 들어간다.
fn fail(message: String, cx: &mut App) {
    with(cx, |u| {
        u.state = State::Error(message);
        u.mandatory = false;
        u.restart_asking = false;
        if u.ready.is_some() {
            u.splash = Some(SplashStatus::Error);
        }
    });
    set_lock(false, cx);
    if let Some(host) = read(cx, |u| u.host.clone()) {
        host.taskbar_progress(None, cx);
    }
    ready_after(update::READY_DELAY_MS, cx);
}

fn lock_and_download(offer: Offer, found: SplashStatus, cx: &mut App) {
    with(cx, |u| {
        u.mandatory = offer.mandatory;
        u.splash = Some(found);
        u.state = State::Available(offer);
    });
    set_lock(true, cx);
    download(cx);
}

/// 고른 업데이트를 받는다. 받으면 1.5초 뒤 설치한다. Store 설치본이면 Store 업데이트를 설치한다 (기존 `startDownload`).
pub fn download(cx: &mut App) {
    let Some(updater) = Updater::try_global(cx) else {
        return;
    };
    if updater.read(cx).host.store_mode() {
        start_store_install(cx);
        return;
    }
    let (offer, dir) = {
        let u = updater.read(cx);
        let State::Available(offer) = &u.state else {
            return;
        };
        (offer.clone(), u.host.download_dir())
    };
    let Some(installer) = offer.release.installer.clone() else {
        fail(
            format!("v{} 릴리스에 설치 파일이 없습니다.", offer.release.version),
            cx,
        );
        return;
    };
    let web = crate::web::web(cx);
    let received = Arc::new(AtomicU64::new(0));
    let counter = received.clone();
    let total = installer.size;
    updater.update(cx, |u, cx| {
        u.mandatory = u.mandatory || offer.mandatory;
        u.state = State::Downloading {
            offer: offer.clone(),
            received: 0,
            total,
        };
        cx.notify();
    });
    let job = cx
        .background_spawn(async move { fetch_installer(web.as_ref(), &installer, &dir, &counter) });
    let task = cx.spawn(async move |cx| {
        let result = job.await;
        cx.update(|cx| finish_download(result, offer, cx));
    });
    let weak = updater.downgrade();
    let ticker = cx.spawn(async move |cx| {
        let mut last = u64::MAX;
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let now = received.load(Ordering::Relaxed);
            let progressed = now != last;
            last = now;
            let alive = cx.update(|cx| {
                let Some(u) = weak.upgrade() else {
                    return false;
                };
                let (percent, mandatory, host, recovery, waiting) = {
                    let r = u.read(cx);
                    let State::Downloading { total, .. } = &r.state else {
                        return false;
                    };
                    (
                        if *total == 0 {
                            0
                        } else {
                            (now * 100 / total).min(100) as u8
                        },
                        r.mandatory,
                        r.host.clone(),
                        r.recovery,
                        r.ready.is_some(),
                    )
                };
                u.update(cx, |u, cx| {
                    if let State::Downloading { received: r, .. } = &mut u.state {
                        *r = now;
                    }
                    if u.splash.is_some() {
                        u.splash = Some(SplashStatus::Downloading { percent, mandatory });
                    }
                    cx.notify();
                });
                host.taskbar_progress(Some(percent as f64 / 100.0), cx);
                // 시작 실패 뒤 받기는 진행이 이어지는 동안만 기다린다.
                if recovery && waiting && progressed {
                    arm_timer(update::STARTUP_FAILURE_DOWNLOAD_STALL_MS, cx);
                }
                true
            });
            if !alive {
                break;
            }
        }
    });
    updater.update(cx, |u, _| {
        u.task = Some(task);
        u.ticker = Some(ticker);
    });
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 설치 파일을 받아 확인하고 `dir`에 둔다.
pub fn fetch_installer(
    web: &dyn Web,
    installer: &update::Installer,
    dir: &Path,
    received: &AtomicU64,
) -> Result<PathBuf, String> {
    let name = Path::new(&installer.name)
        .file_name()
        .filter(|n| n.to_string_lossy() == installer.name)
        .ok_or("설치 파일 이름이 올바르지 않습니다.")?;
    fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    remove_old_installers(dir);
    let dest = dir.join(name);
    let part = dir.join(format!("{}.part", installer.name));
    let result = (|| -> Result<(), String> {
        let mut url = installer.url.clone();
        for _ in 0..=MAX_REDIRECTS {
            update::check_url(&url)?;
            let mut file = File::create(&part).map_err(|e| e.to_string())?;
            let mut hasher = Sha256::new();
            let mut got = 0u64;
            let mut error = None;
            received.store(0, Ordering::Relaxed);
            let head = web.stream(
                "GET",
                &url,
                &[
                    ("User-Agent", USER_AGENT),
                    ("Accept", "application/octet-stream"),
                ],
                None,
                DOWNLOAD_TIMEOUT_MS,
                &mut |chunk| {
                    got += chunk.len() as u64;
                    if got > installer.size {
                        error = Some("받은 크기가 예상보다 큽니다.".to_string());
                        return false;
                    }
                    if let Err(e) = file.write_all(chunk) {
                        error = Some(e.to_string());
                        return false;
                    }
                    hasher.update(chunk);
                    received.store(got, Ordering::Relaxed);
                    true
                },
            )?;
            if let Some(e) = error {
                return Err(e);
            }
            if (300..400).contains(&head.status) {
                let location = head
                    .location
                    .ok_or_else(|| format!("받을 주소 이동 정보가 없습니다 ({})", head.status))?;
                url = tw_core::scam_model::resolve_location(&url, &location);
                continue;
            }
            if !(200..300).contains(&head.status) {
                return Err(format!("업데이트를 받지 못했습니다: HTTP {}", head.status));
            }
            if got != installer.size
                || installer
                    .sha256
                    .as_ref()
                    .is_some_and(|h| *h != hex(&hasher.finalize()))
            {
                return Err("받은 업데이트 파일 검사에 실패했습니다.".into());
            }
            return file.sync_all().map_err(|e| e.to_string());
        }
        Err("받을 주소 이동이 너무 많습니다.".into())
    })();
    match result {
        Ok(()) => {
            fs::rename(&part, &dest).map_err(|e| e.to_string())?;
            Ok(dest)
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

/// 지난번에 받아 둔 설치 파일(`.exe`, 받다 만 `.part`)을 지운다. 업데이트 폴더는 TWeak만 쓰므로
/// 판마다 25MB쯤 되는 파일이 쌓이지 않게 새로 받기 전에 비운다. 지우지 못한 파일(실행 중 등)은 그대로 둔다.
fn remove_old_installers(dir: &Path) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let old = path
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("exe") || e.eq_ignore_ascii_case("part"));
        if old && path.is_file() {
            let _ = fs::remove_file(&path);
        }
    }
}

fn finish_download(result: Result<PathBuf, String>, offer: Offer, cx: &mut App) {
    let path = match result {
        Ok(path) => path,
        Err(e) => {
            eprintln!("[UPDATER] 업데이트를 받지 못했습니다: {e}");
            fail(e, cx);
            return;
        }
    };
    // 설치 확인에 답하는 동안에는 멈춤 감시를 멈춘다.
    clear_timer(cx);
    with(cx, |u| {
        u.pending_install = Some(path.clone());
        u.state = State::Downloaded { offer, path };
        if u.splash.is_some() {
            u.splash = Some(SplashStatus::Ready);
        }
    });
    if let Some(host) = read(cx, |u| u.host.clone()) {
        host.taskbar_progress(None, cx);
    }
    cx.spawn(async move |cx| {
        cx.background_executor()
            .timer(Duration::from_millis(update::INSTALL_DELAY_MS))
            .await;
        cx.update(install);
    })
    .detach();
}

/// 받은 업데이트를 설치한다 (기존 `requestUpdateRestart`, 설정의 "다시 시작해 설치"도 같다).
/// 저장하지 않은 입력이 있으면 먼저 묻는다. 일반 업데이트에서 미루면 잠금을 풀고 앱에 들어가며, 끝낼 때 설치한다.
pub fn install(cx: &mut App) {
    let Some((mandatory, asking, downloaded)) = read(cx, |u| {
        (
            u.mandatory,
            u.restart_asking,
            matches!(u.state, State::Downloaded { .. }),
        )
    }) else {
        return;
    };
    if asking || !downloaded {
        return;
    }
    if cx.has_global::<crate::commands::QuitRequested>() {
        eprintln!(
            "[UPDATER] 앱 종료가 이미 진행 중이어서 재시작 대신 종료할 때 업데이트를 설치합니다."
        );
        return;
    }
    with(cx, |u| u.restart_asking = true);
    let purpose = if mandatory {
        Purpose::MandatoryUpdate
    } else {
        Purpose::Update
    };
    crate::exit_guard::request_or(
        purpose,
        |cx| {
            with(cx, |u| u.restart_asking = false);
            if cx.has_global::<crate::commands::QuitRequested>() {
                return;
            }
            launch(cx);
        },
        |cx| {
            with(cx, |u| u.restart_asking = false);
            eprintln!(
                "[UPDATER] 저장하지 않은 입력이 있어 업데이트 설치를 미룹니다. 앱을 종료하면 설치됩니다."
            );
            set_lock(false, cx);
            notify_ready(cx);
            // 시작 실패 뒤에는 설치가 시작되지 않고 멈춘 경우에만 멈춤 감시로 끝낸다.
            if read(cx, |u| u.recovery && u.ready.is_some()).unwrap_or(false) {
                arm_timer(update::STARTUP_FAILURE_DOWNLOAD_STALL_MS, cx);
            }
        },
        cx,
    );
}

/// 받은 설치 파일을 실행하고 TWeak을 끝낸다.
fn launch(cx: &mut App) {
    let Some((host, path)) = read(cx, |u| match &u.state {
        State::Downloaded { path, .. } => Some((u.host.clone(), path.clone())),
        _ => None,
    })
    .flatten() else {
        return;
    };
    match host.launch_installer(&path) {
        Ok(()) => {
            with(cx, |u| {
                u.launched.set(true);
                u.pending_install = None;
            });
            crate::platform::quit(cx);
        }
        Err(e) => {
            // 설치를 시작하지 못하면 앱을 계속 쓰고, 끝낼 때 다시 시도한다.
            eprintln!("[UPDATER] 설치를 시작하지 못했습니다: {e}");
            fail(
                format!(
                    "업데이트 설치를 시작하지 못했습니다. TWeak을 끝낼 때 다시 시도합니다. ({e})"
                ),
                cx,
            );
        }
    }
}

/// 설치 파일을 이미 실행했거나 끝낼 때 실행할 것인지 (설치가 앱이 끝나기를 기다린다)
pub fn installing(cx: &App) -> bool {
    Updater::try_global(cx).is_some_and(|u| {
        let u = u.read(cx);
        u.launched.get() || u.pending_install.is_some() || matches!(u.state, State::StoreReady)
    })
}

/// 다른 설치 프로그램이 설치하려고 TWeak을 끈다: 받아 둔 업데이트를 설치하지 않는다.
pub fn forget_pending_install(cx: &mut App) {
    if Updater::try_global(cx).is_some() {
        with(cx, |u| u.pending_install = None);
    }
}

/// TWeak을 끝낼 때: 받아 두고 설치하지 못한 업데이트가 있으면 설치를 시작한다.
pub fn shutdown(cx: &mut App) {
    let Some(updater) = Updater::try_global(cx) else {
        return;
    };
    let u = updater.read(cx);
    if u.launched.get() {
        return;
    }
    if let Some(path) = &u.pending_install {
        if let Err(e) = u.host.launch_installer(path) {
            eprintln!("[UPDATER] 끝낼 때 설치를 시작하지 못했습니다: {e}");
        }
        u.launched.set(true);
    }
}

// ── Microsoft Store ──

/// Store 업데이트 확인과 정책 (기존 `checkStoreUpdatePolicy`)
fn check_store(cx: &mut App) {
    let Some(host) = read(cx, |u| u.host.clone()) else {
        return;
    };
    with(cx, |u| {
        u.state = State::Checking;
        if u.ready.is_some() {
            u.splash = Some(SplashStatus::Checking { store: true });
        }
    });
    let store = host.store();
    let job = cx.background_spawn(async move { store.check() });
    let task = cx.spawn(async move |cx| {
        let result = job.await;
        cx.update(|cx| finish_store_check(result, cx));
    });
    with(cx, |u| u.task = Some(task));
}

fn finish_store_check(result: Result<StoreCheck, String>, cx: &mut App) {
    let check = match result {
        Ok(c) => c,
        Err(e) => {
            eprintln!("[STORE_UPDATE] Check failed: {e}");
            with(cx, |u| u.store_pending = None);
            fail(e, cx);
            return;
        }
    };
    if !check.update_available {
        with(cx, |u| {
            u.store_pending = None;
            u.mandatory = false;
            u.state = State::Latest;
            if u.ready.is_some() {
                u.splash = Some(SplashStatus::Latest);
            }
        });
        ready_after(update::READY_DELAY_MS, cx);
        return;
    }
    // 기존 도우미는 버전을 알려 주지 않는다.
    let version = update::normalize_store_version(None);
    let auto = auto_enabled(cx);
    with(cx, |u| {
        u.store_pending = Some(StorePending {
            version: version.clone(),
            mandatory: check.mandatory,
        });
        u.mandatory = check.mandatory;
    });
    eprintln!(
        "[STORE_UPDATE] Update available: mandatory={}, auto={auto}, silent={}",
        check.mandatory, check.can_silently_install
    );
    if !update::store_installs_now(check.mandatory, auto) {
        with(cx, |u| {
            u.state = State::StoreAvailable {
                version: version.clone(),
                mandatory: false,
            }
        });
        notify_ready(cx);
        notify_new_version(version.as_deref(), cx);
        return;
    }
    start_store_install(cx);
}

/// Store 설치 (기존 `startStoreUpdateInstallation`). 설치 중 Windows가 TWeak을 끝낼 수 있으므로 먼저 입력을 확인하고
/// 다시 켜기를 등록한다. 결과가 돌아오면 끝내고 새 패키지를 켠다.
pub fn start_store_install(cx: &mut App) {
    let Some((installing, pending)) = read(cx, |u| (u.store_installing, u.store_pending.clone()))
    else {
        return;
    };
    if installing {
        return;
    }
    let Some(pending) = pending else {
        check_store(cx);
        return;
    };
    with(cx, |u| u.store_installing = true);
    let purpose = if pending.mandatory {
        Purpose::MandatoryUpdate
    } else {
        Purpose::Update
    };
    let declined = pending.clone();
    crate::exit_guard::request_or(
        purpose,
        move |cx| {
            if cx.has_global::<crate::commands::QuitRequested>() {
                // 끝내는 중이면 시작하지 않는다. 다음 실행의 확인이 다시 안내한다.
                with(cx, |u| u.store_installing = false);
                return;
            }
            run_store_install(pending, cx);
        },
        move |cx| {
            eprintln!("[STORE_UPDATE] 저장하지 않은 입력이 있어 Store 업데이트 설치를 미룹니다.");
            with(cx, |u| {
                u.store_installing = false;
                u.state = State::StoreAvailable {
                    version: declined.version,
                    mandatory: false,
                };
            });
            notify_ready(cx);
        },
        cx,
    );
}

fn run_store_install(pending: StorePending, cx: &mut App) {
    let Some(host) = read(cx, |u| u.host.clone()) else {
        return;
    };
    let registered = host.register_store_restart();
    eprintln!("[STORE_UPDATE] RegisterApplicationRestart={registered}");
    with(cx, |u| {
        u.splash = Some(SplashStatus::Found {
            version: pending.version.clone(),
            mandatory: pending.mandatory,
            store: true,
        });
        u.state = State::StoreInstalling {
            version: pending.version.clone(),
            mandatory: pending.mandatory,
            percent: 0,
        };
    });
    set_lock(true, cx);
    // 동의 창은 업데이트 창을 주인으로 띄운다.
    let owner = crate::update_window::hwnd(cx).unwrap_or(0);
    let percent = Arc::new(AtomicU64::new(u64::MAX));
    let report = percent.clone();
    let store = host.store();
    let job = cx.background_spawn(async move {
        store.install(
            owner,
            Arc::new(move |p| report.store(p as u64, Ordering::Relaxed)),
        )
    });
    let ticker = cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let alive = cx.update(|cx| {
                let p = percent.swap(u64::MAX, Ordering::Relaxed);
                let mut alive = false;
                with(cx, |u| {
                    if let State::StoreInstalling {
                        percent: cur,
                        mandatory,
                        ..
                    } = &mut u.state
                    {
                        alive = true;
                        if p != u64::MAX {
                            *cur = p as u8;
                            u.splash = Some(SplashStatus::Downloading {
                                percent: p as u8,
                                mandatory: *mandatory,
                            });
                        }
                    }
                });
                alive
            });
            if !alive {
                break;
            }
        }
    });
    let task = cx.spawn(async move |cx| {
        let result = job.await;
        cx.update(|cx| finish_store_install(result, pending, cx));
    });
    with(cx, |u| {
        u.task = Some(task);
        u.ticker = Some(ticker);
    });
}

fn finish_store_install(result: Result<StoreInstall, String>, pending: StorePending, cx: &mut App) {
    match result {
        Ok(StoreInstall::PermissionRequired { mandatory }) => store_failed(
            "Microsoft Store의 업데이트 설치 승인이 필요합니다.".into(),
            mandatory || pending.mandatory,
            cx,
        ),
        Ok(StoreInstall::Finished {
            completed: false,
            state,
            mandatory,
            ..
        }) => store_failed(
            format!("Microsoft Store 업데이트가 완료되지 않았습니다. ({state})"),
            mandatory || pending.mandatory,
            cx,
        ),
        Ok(StoreInstall::Finished {
            no_update: true, ..
        }) => {
            with(cx, |u| {
                u.store_pending = None;
                u.mandatory = false;
                u.store_installing = false;
                u.state = State::Latest;
            });
            set_lock(false, cx);
            notify_ready(cx);
        }
        Ok(StoreInstall::Finished { .. }) => {
            eprintln!(
                "[STORE_UPDATE] Store package deployment completed. Quitting for package activation."
            );
            with(cx, |u| {
                u.state = State::StoreReady;
                u.splash = Some(SplashStatus::Ready);
            });
            if let Some(host) = read(cx, |u| u.host.clone())
                && let Err(e) = host.relaunch_after_exit()
            {
                eprintln!("[STORE_UPDATE] 다시 켜기 도우미를 띄우지 못했습니다: {e}");
            }
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(update::STORE_QUIT_DELAY_MS))
                    .await;
                cx.update(crate::platform::quit);
            })
            .detach();
        }
        Err(e) => {
            eprintln!("[STORE_UPDATE] Installation failed: {e}");
            store_failed(e, pending.mandatory, cx);
        }
    }
}

/// Store 설치 실패 (기존 `handleStoreInstallFailure`): 필수면 잠금을 유지하고 다시 시도·Store 열기를 보인다.
fn store_failed(message: String, mandatory: bool, cx: &mut App) {
    with(cx, |u| {
        u.store_installing = false;
        u.mandatory = mandatory;
        u.state = State::Error(message);
    });
    if mandatory {
        with(cx, |u| u.splash = Some(SplashStatus::StoreActionRequired));
        set_lock(true, cx);
        return;
    }
    set_lock(false, cx);
    notify_ready(cx);
}

/// 업데이트 창의 "Store 열기"
pub fn open_store(cx: &mut App) {
    if let Some(host) = read(cx, |u| u.host.clone())
        && let Err(e) = host.open_store()
    {
        eprintln!("[STORE_UPDATE] Failed to open Microsoft Store updates page: {e}");
    }
}

/// 실제 앱
pub struct AppUpdateHost {
    pub data_dir: PathBuf,
}

struct WinStore;

impl StoreUpdates for WinStore {
    fn check(&self) -> Result<StoreCheck, String> {
        tw_win32::store_check()
    }
    fn install(
        &self,
        owner: isize,
        progress: Arc<dyn Fn(u8) + Send + Sync>,
    ) -> Result<StoreInstall, String> {
        let steps = RestartSteps::default();
        let result = tw_win32::store_install(
            owner,
            Arc::new(move |p| {
                progress(p);
                if steps.should_schedule(p) {
                    schedule_restart();
                }
            }),
        );
        // 설치하지 않았으면 켜 둔 앱을 다시 켤 일이 없다.
        if !matches!(
            result,
            Ok(StoreInstall::Finished {
                completed: true,
                no_update: false,
                ..
            })
        ) {
            tw_win32::cancel_store_restart();
        }
        result
    }
}

/// 설치하는 동안 Windows가 TWeak을 끝내므로 설치 직전에 다시 켜기를 맡긴다. 동의 창에서는 다 받은 뒤(80%) 사용자가 설치를
/// 누를 때까지 오래 걸릴 수 있어, 설치가 실제로 나아가면(80% 초과) 시각을 한 번 더 잡는다.
#[derive(Default)]
struct RestartSteps {
    done: std::sync::atomic::AtomicU8,
}

impl RestartSteps {
    fn should_schedule(&self, percent: u8) -> bool {
        let step = match percent {
            0..80 => return false,
            80 => 1,
            _ => 2,
        };
        self.done.fetch_max(step, Ordering::Relaxed) < step
    }
}

fn schedule_restart() {
    let result = tw_win32::current_app_user_model_id()
        .ok_or_else(|| "패키지 앱 정보를 읽지 못했습니다.".to_string())
        .and_then(|id| tw_win32::schedule_store_restart(&id));
    match result {
        Ok(()) => eprintln!("[STORE_UPDATE] 다시 켜기를 예약했습니다."),
        Err(e) => eprintln!("[STORE_UPDATE] 다시 켜기를 예약하지 못했습니다: {e}"),
    }
}

/// 새 패키지를 켜는 도우미 실행 인수 (기존 도우미의 `RestartAfterParentExitAsync`)
pub const RELAUNCH_ARG: &str = "--store-relaunch";

/// `TWeak.exe --store-relaunch <pid> <AUMID>`: 앞 프로세스가 끝나기를(30초까지) 기다린 뒤 0.5초 있다가 새 패키지를 켠다.
pub fn run_relaunch_helper() -> Option<i32> {
    let args: Vec<String> = std::env::args().collect();
    let at = args.iter().position(|a| a == RELAUNCH_ARG)?;
    let pid = args.get(at + 1)?.parse::<u32>().ok()?;
    let aumid = args.get(at + 2)?;
    if !tw_win32::wait_for_exit(pid, 30_000) {
        eprintln!("[STORE_UPDATE] The parent app did not exit within 30 seconds.");
        return Some(1);
    }
    std::thread::sleep(Duration::from_millis(500));
    Some(match tw_win32::activate_package_app(aumid) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("[STORE_UPDATE] 새 패키지를 켜지 못했습니다: {e}");
            1
        }
    })
}

impl UpdateHost for AppUpdateHost {
    fn current_version(&self) -> String {
        env!("CARGO_PKG_VERSION").into()
    }
    fn feed(&self) -> Result<String, String> {
        if cfg!(debug_assertions) {
            return Err("개발 실행에서는 업데이트를 확인하지 않습니다.".into());
        }
        option_env!("TWEAK_UPDATE_REPO")
            .and_then(update::releases_url)
            .ok_or_else(|| "이 빌드에는 업데이트 저장소가 정해지지 않았습니다.".into())
    }
    fn download_dir(&self) -> PathBuf {
        self.data_dir.join("updates")
    }
    fn store_mode(&self) -> bool {
        tw_win32::is_packaged()
    }
    fn store(&self) -> Arc<dyn StoreUpdates> {
        Arc::new(WinStore)
    }
    fn open_store(&self) -> Result<(), String> {
        tw_win32::open_windows_page("ms-windows-store://downloadsandupdates")
    }
    fn register_store_restart(&self) -> bool {
        tw_win32::register_store_restart()
    }
    fn relaunch_after_exit(&self) -> Result<(), String> {
        let aumid =
            tw_win32::current_app_user_model_id().ok_or("패키지 앱 정보를 읽지 못했습니다.")?;
        let exe = std::env::current_exe().map_err(|e| e.to_string())?;
        std::process::Command::new(exe)
            .arg(RELAUNCH_ARG)
            .arg(std::process::id().to_string())
            .arg(aumid)
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn launch_installer(&self, path: &Path) -> Result<(), String> {
        std::process::Command::new(path)
            .arg("/S")
            .arg("--updated")
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
    fn taskbar_progress(&self, fraction: Option<f64>, cx: &mut App) {
        // 기존처럼 메인 창(런처)의 작업 표시줄 단추에 보인다.
        let launcher =
            crate::launcher_board::LauncherBoard::try_global(cx).map(|b| b.read(cx).launcher_id());
        let Some(hwnd) =
            launcher.and_then(|id| crate::window_registry::WindowRegistry::hwnd(id, cx))
        else {
            return;
        };
        let _ = tw_win32::set_taskbar_progress(hwnd, fraction);
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;
    use std::sync::Mutex;
    use std::time::Duration;

    use gpui_kit::{App, TestAppContext};
    use serde_json::json;
    use tw_core::update::SplashStatus;
    use tw_win32::{StoreCheck, StoreInstall};

    use super::{
        Arc, Cell, Digest, Path, PathBuf, Rc, Sha256, State, StoreUpdates, UpdateHost, Updater,
        Web, badge, check, check_after_startup_failure, download, fs, hex, shutdown, start,
        start_store_install, update,
    };
    use crate::device_settings::DeviceSettings;
    use crate::notify::{self, DesktopNotifier};
    use crate::web::WebHandle;
    use crate::web::fake::FakeWeb;

    pub(crate) const FEED: &str = "https://api.github.com/repos/twliker/tweak/releases?per_page=30";
    const ASSET: &str =
        "https://github.com/twliker/tweak/releases/download/v1.0.1/TWeak-Setup-1.0.1.exe";

    #[derive(Default)]
    pub(crate) struct FakeStore {
        pub check: Mutex<Option<Result<StoreCheck, String>>>,
        pub install: Mutex<Vec<Result<StoreInstall, String>>>,
        pub installs: Mutex<u32>,
    }

    impl StoreUpdates for FakeStore {
        fn check(&self) -> Result<StoreCheck, String> {
            self.check
                .lock()
                .unwrap()
                .clone()
                .unwrap_or(Err("확인 없음".into()))
        }
        fn install(
            &self,
            _: isize,
            progress: Arc<dyn Fn(u8) + Send + Sync>,
        ) -> Result<StoreInstall, String> {
            *self.installs.lock().unwrap() += 1;
            progress(14);
            progress(90);
            self.install.lock().unwrap().remove(0)
        }
    }

    pub(crate) struct FakeHost {
        dir: PathBuf,
        feed: Result<String, String>,
        store_mode: bool,
        pub store: Arc<FakeStore>,
        launch_ok: Cell<bool>,
        pub launched: RefCell<Vec<PathBuf>>,
        store_opened: Cell<u32>,
        restart_registered: Cell<u32>,
        relaunched: Cell<u32>,
        progress: RefCell<Vec<Option<f64>>>,
    }

    impl UpdateHost for FakeHost {
        fn current_version(&self) -> String {
            "1.0.0".into()
        }
        fn feed(&self) -> Result<String, String> {
            self.feed.clone()
        }
        fn download_dir(&self) -> PathBuf {
            self.dir.join("updates")
        }
        fn store_mode(&self) -> bool {
            self.store_mode
        }
        fn store(&self) -> Arc<dyn StoreUpdates> {
            self.store.clone()
        }
        fn open_store(&self) -> Result<(), String> {
            self.store_opened.set(self.store_opened.get() + 1);
            Ok(())
        }
        fn register_store_restart(&self) -> bool {
            self.restart_registered
                .set(self.restart_registered.get() + 1);
            true
        }
        fn relaunch_after_exit(&self) -> Result<(), String> {
            self.relaunched.set(self.relaunched.get() + 1);
            Ok(())
        }
        fn launch_installer(&self, path: &Path) -> Result<(), String> {
            self.launched.borrow_mut().push(path.to_path_buf());
            if self.launch_ok.get() {
                Ok(())
            } else {
                Err("막힘".into())
            }
        }
        fn taskbar_progress(&self, fraction: Option<f64>, _: &mut App) {
            self.progress.borrow_mut().push(fraction);
        }
    }

    pub(crate) struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    struct Recorder(Rc<RefCell<Vec<(String, String)>>>);
    impl DesktopNotifier for Recorder {
        fn show(&self, title: &str, body: &str) -> Result<(), String> {
            self.0.borrow_mut().push((title.into(), body.into()));
            Ok(())
        }
    }

    const BYTES: &[u8] = b"pretend-installer-bytes";

    pub(crate) fn releases(notes: &str, digest: Option<String>) -> String {
        json!([{
            "tag_name": "v1.0.1", "name": "1.0.1", "body": notes, "draft": false, "prerelease": false,
            "assets": [{"name": "TWeak-Setup-1.0.1.exe", "browser_download_url": ASSET,
                        "size": BYTES.len(), "digest": digest}]
        }])
        .to_string()
    }

    fn sha(bytes: &[u8]) -> String {
        format!("sha256:{}", hex(&Sha256::digest(bytes)))
    }

    pub(crate) struct Ctx {
        pub _temp: Temp,
        pub web: Arc<FakeWeb>,
        pub host: Rc<FakeHost>,
        pub notes: Rc<RefCell<Vec<(String, String)>>>,
    }

    pub(crate) fn setup(
        cx: &mut TestAppContext,
        name: &str,
        auto: bool,
        feed: Result<String, String>,
        store_mode: bool,
    ) -> (Temp, Arc<FakeWeb>, Rc<FakeHost>) {
        let c = setup_all(cx, name, auto, feed, store_mode);
        (c._temp, c.web, c.host)
    }

    pub(crate) fn setup_all(
        cx: &mut TestAppContext,
        name: &str,
        auto: bool,
        feed: Result<String, String>,
        store_mode: bool,
    ) -> Ctx {
        let dir = std::env::temp_dir().join(format!(
            "tw-updater-{name}-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir_all(&dir).unwrap();
        let web = Arc::new(FakeWeb::default());
        web.redirect(ASSET, "https://objects.githubusercontent.com/blob/1");
        web.reply_bytes("objects.githubusercontent.com/blob/1", 200, BYTES.to_vec());
        let host = Rc::new(FakeHost {
            dir: dir.clone(),
            feed,
            store_mode,
            store: Arc::new(FakeStore::default()),
            launch_ok: Cell::new(true),
            launched: RefCell::new(Vec::new()),
            store_opened: Cell::new(0),
            restart_registered: Cell::new(0),
            relaunched: Cell::new(0),
            progress: RefCell::new(Vec::new()),
        });
        let notes = Rc::new(RefCell::new(Vec::new()));
        let (w, h, d, n) = (web.clone(), host.clone(), dir.clone(), notes.clone());
        cx.update(|cx| {
            gpui_kit::init(cx);
            DeviceSettings::init(&d, cx);
            if !auto {
                DeviceSettings::set(cx, update::AUTO_UPDATE_KEY, Some(json!(false))).unwrap();
            }
            cx.set_global(WebHandle(w as Arc<dyn Web>));
            // 앱에 들어온 것으로 본다(끝내기는 `QuitRequested`로 확인한다).
            cx.set_global(crate::platform::Running);
            notify::install(Box::new(Recorder(n)), cx);
            Updater::init(h as Rc<dyn UpdateHost>, cx);
        });
        Ctx {
            _temp: Temp(dir),
            web,
            host,
            notes,
        }
    }

    fn state(cx: &mut TestAppContext) -> State {
        cx.update(|cx| Updater::try_global(cx).unwrap().read(cx).state.clone())
    }

    fn splash(cx: &mut TestAppContext) -> Option<SplashStatus> {
        cx.update(|cx| Updater::try_global(cx).unwrap().read(cx).splash.clone())
    }

    fn locked(cx: &mut TestAppContext) -> bool {
        cx.update(|cx| crate::all_windows::update_locked(cx))
    }

    fn quit(cx: &mut TestAppContext) -> bool {
        cx.update(|cx| cx.has_global::<crate::commands::QuitRequested>())
    }

    fn wait(cx: &mut TestAppContext, ms: u64) {
        cx.executor().advance_clock(Duration::from_millis(ms));
        cx.run_until_parked();
    }

    /// 켤 때 확인을 시작하고, 앱에 들어간 횟수를 센다.
    fn start_counting(cx: &mut TestAppContext) -> Rc<Cell<u32>> {
        let entered = Rc::new(Cell::new(0));
        let e = entered.clone();
        cx.update(|cx| start(move |_| e.set(e.get() + 1), cx));
        entered
    }

    #[gpui_kit::test]
    fn auto_update_locks_downloads_and_installs_on_startup(cx: &mut TestAppContext) {
        let c = setup_all(cx, "auto", true, Ok(FEED.into()), false);
        c.web.reply(FEED, 200, &releases("고침", Some(sha(BYTES))));
        // 지난번에 받아 둔 설치 파일·받다 만 파일은 새로 받을 때 지우고, 다른 파일은 둔다.
        let updates = c.host.download_dir();
        fs::create_dir_all(&updates).unwrap();
        for old in [
            "TWeak-Setup-0.9.0.exe",
            "TWeak-Setup-0.9.5.exe.part",
            "keep.txt",
        ] {
            fs::write(updates.join(old), b"old").unwrap();
        }
        let entered = start_counting(cx);
        assert_eq!(splash(cx), Some(SplashStatus::Checking { store: false }));
        assert!(cx.update(|cx| crate::update_window::is_open(cx)));
        cx.run_until_parked();
        // 받는 동안 잠그고 앱에 들어가지 않는다.
        let State::Downloaded { path, offer } = state(cx) else {
            panic!("{:?}", state(cx))
        };
        assert_eq!(offer.release.version, "1.0.1");
        assert_eq!(fs::read(&path).unwrap(), BYTES);
        let mut left: Vec<String> = fs::read_dir(&updates)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        left.sort();
        assert_eq!(
            left,
            [
                path.file_name().unwrap().to_string_lossy().into_owned(),
                "keep.txt".into()
            ]
        );
        assert!(locked(cx));
        assert_eq!(splash(cx), Some(SplashStatus::Ready));
        assert_eq!(entered.get(), 0);
        assert_eq!(c.host.progress.borrow().last(), Some(&None));
        // 1.5초 뒤 설치하고 끝낸다.
        assert!(c.host.launched.borrow().is_empty());
        wait(cx, update::INSTALL_DELAY_MS);
        assert_eq!(*c.host.launched.borrow(), vec![path]);
        assert!(quit(cx));
        assert_eq!(entered.get(), 0);
        // 이미 설치를 시작했으면 끝낼 때 다시 하지 않는다.
        cx.update(shutdown);
        assert_eq!(c.host.launched.borrow().len(), 1);
        assert!(cx.update(|cx| badge(cx)));
        assert!(c.notes.borrow().is_empty());
    }

    #[gpui_kit::test]
    fn manual_mode_enters_app_notifies_and_downloads_on_request(cx: &mut TestAppContext) {
        let c = setup_all(cx, "manual", false, Ok(FEED.into()), false);
        c.web.reply(FEED, 200, &releases("고침", None));
        let entered = start_counting(cx);
        cx.run_until_parked();
        assert!(
            matches!(state(cx), State::Available(ref o) if !o.auto_download && o.notes == "v1.0.1\n고침")
        );
        assert_eq!(entered.get(), 1);
        assert!(!locked(cx));
        assert_eq!(splash(cx), None);
        assert!(!cx.update(|cx| crate::update_window::is_open(cx)));
        assert_eq!(
            c.notes.borrow().as_slice(),
            &[(
                "TWeak 업데이트 알림".to_string(),
                "새로운 버전 v1.0.1이(가) 출시되었습니다.".to_string()
            )]
        );
        // 설정에서 받기: 잠그지 않는다. 설치를 시작하지 못하면 끝낼 때 다시 한다.
        c.host.launch_ok.set(false);
        cx.update(download);
        cx.run_until_parked();
        assert!(matches!(state(cx), State::Downloaded { .. }));
        assert!(!locked(cx));
        wait(cx, update::INSTALL_DELAY_MS);
        assert!(matches!(state(cx), State::Error(ref e) if e.contains("끝낼 때 다시 시도")));
        assert!(!quit(cx));
        // 직접 받은 설치 파일이 끄는 중이면 겹치지 않게 설치하지 않는다.
        let before = c.host.launched.borrow().len();
        let kept = cx.update(|cx| super::read(cx, |u| u.pending_install.clone()).flatten());
        assert!(kept.is_some());
        cx.update(super::forget_pending_install);
        cx.update(shutdown);
        assert_eq!(c.host.launched.borrow().len(), before);
        cx.update(|cx| super::with(cx, |u| u.pending_install = kept));
        cx.update(shutdown);
        assert_eq!(c.host.launched.borrow().len(), 2);
    }

    #[gpui_kit::test]
    fn mandatory_release_downloads_even_when_auto_is_off(cx: &mut TestAppContext) {
        let (_t, web, _host) = setup(cx, "mandatory", false, Ok(FEED.into()), false);
        web.reply(FEED, 200, &releases("[Mandatory Update] 보안", None));
        let entered = start_counting(cx);
        cx.run_until_parked();
        assert!(matches!(state(cx), State::Downloaded { ref offer, .. } if offer.mandatory));
        assert!(locked(cx));
        assert_eq!(entered.get(), 0);
    }

    #[gpui_kit::test]
    fn latest_and_failures_enter_app_after_a_moment(cx: &mut TestAppContext) {
        let (t, web, host) = setup(cx, "bad", true, Ok(FEED.into()), false);
        // 받은 파일 검사 실패: 잠금을 풀고 0.6초 뒤 앱에 들어간다.
        web.reply(FEED, 200, &releases("", Some(sha(b"other"))));
        let entered = start_counting(cx);
        cx.run_until_parked();
        assert!(matches!(state(cx), State::Error(ref e) if e.contains("검사에 실패")));
        assert!(!locked(cx));
        assert_eq!(splash(cx), Some(SplashStatus::Error));
        assert_eq!(entered.get(), 0);
        wait(cx, update::READY_DELAY_MS);
        assert_eq!(entered.get(), 1);
        assert_eq!(splash(cx), None);
        assert!(host.launched.borrow().is_empty());
        assert!(!t.0.join("updates/TWeak-Setup-1.0.1.exe").exists());
        assert!(!t.0.join("updates/TWeak-Setup-1.0.1.exe.part").exists());
        // 허용하지 않은 곳으로 넘기면 받지 않는다.
        web.redirect(ASSET, "https://evil.example/x");
        web.reply(FEED, 200, &releases("", None));
        cx.update(|cx| check(true, cx));
        cx.run_until_parked();
        assert!(matches!(state(cx), State::Error(ref e) if e.contains("허용되지 않은")));
        assert!(!locked(cx));
        // 서버 오류
        web.reply(FEED, 503, "");
        cx.update(|cx| check(true, cx));
        cx.run_until_parked();
        assert!(matches!(state(cx), State::Error(ref e) if e.contains("HTTP 503")));
        // 최신
        web.reply(FEED, 200, "[]");
        cx.update(|cx| check(true, cx));
        cx.run_until_parked();
        assert_eq!(state(cx), State::Latest);
        assert!(!cx.update(|cx| badge(cx)));
        wait(cx, update::READY_DELAY_MS);
        assert_eq!(entered.get(), 1, "앱에는 한 번만 들어간다");
    }

    #[gpui_kit::test]
    fn latest_on_startup_shows_then_enters(cx: &mut TestAppContext) {
        let (_t, web, _) = setup(cx, "latest", true, Ok(FEED.into()), false);
        web.reply(FEED, 200, "[]");
        let entered = start_counting(cx);
        cx.run_until_parked();
        assert_eq!(splash(cx), Some(SplashStatus::Latest));
        assert_eq!(entered.get(), 0);
        wait(cx, update::READY_DELAY_MS);
        assert_eq!(entered.get(), 1);
        assert!(!cx.update(|cx| crate::update_window::is_open(cx)));
    }

    #[gpui_kit::test]
    fn unconfigured_build_enters_at_once(cx: &mut TestAppContext) {
        let (_t, web, _) = setup(cx, "off", true, Err("저장소 없음".into()), false);
        let entered = start_counting(cx);
        assert_eq!(entered.get(), 1);
        assert_eq!(state(cx), State::Off("저장소 없음".into()));
        cx.run_until_parked();
        assert!(web.sent().is_empty());
        // 시작 실패 뒤 확인도 할 수 없어 바로 끝낸다.
        let done = Rc::new(Cell::new(false));
        let d = done.clone();
        cx.update(|cx| check_after_startup_failure(move |_| d.set(true), cx));
        assert!(done.get());
    }

    #[gpui_kit::test]
    fn startup_failure_downloads_regardless_of_settings(cx: &mut TestAppContext) {
        let (_t, web, host) = setup(cx, "recovery", false, Ok(FEED.into()), false);
        web.reply(FEED, 200, &releases("고침", None));
        let done = Rc::new(Cell::new(0));
        let d = done.clone();
        cx.update(|cx| check_after_startup_failure(move |_| d.set(d.get() + 1), cx));
        cx.run_until_parked();
        // 자동 업데이트를 꺼도 받아서 설치한다.
        assert!(matches!(state(cx), State::Downloaded { .. }));
        assert!(locked(cx));
        wait(cx, update::INSTALL_DELAY_MS);
        assert_eq!(host.launched.borrow().len(), 1);
        assert!(quit(cx));
        assert_eq!(done.get(), 0);
    }

    #[gpui_kit::test]
    fn startup_failure_quits_when_nothing_new_or_stalled(cx: &mut TestAppContext) {
        let (_t, web, _) = setup(cx, "recovery-latest", true, Ok(FEED.into()), false);
        web.reply(FEED, 200, "[]");
        let done = Rc::new(Cell::new(0));
        let d = done.clone();
        cx.update(|cx| check_after_startup_failure(move |_| d.set(d.get() + 1), cx));
        cx.run_until_parked();
        assert_eq!(done.get(), 0);
        // 끝낼 때까지 업데이트 창을 둔다.
        assert!(cx.update(|cx| crate::update_window::is_open(cx)));
        wait(cx, update::READY_DELAY_MS);
        assert_eq!(done.get(), 1);
        // 멈춤 감시는 다시 부르지 않는다.
        wait(cx, update::STARTUP_FAILURE_CHECK_TIMEOUT_MS);
        assert_eq!(done.get(), 1);
    }

    fn store_check(available: bool, mandatory: bool) -> Result<StoreCheck, String> {
        Ok(StoreCheck {
            update_available: available,
            mandatory,
            can_silently_install: true,
        })
    }

    fn finished(completed: bool, no_update: bool) -> Result<StoreInstall, String> {
        Ok(StoreInstall::Finished {
            state: if completed { "completed" } else { "canceled" }.into(),
            completed,
            mandatory: false,
            no_update,
        })
    }

    #[test]
    fn restart_is_scheduled_before_install_and_once_more_when_it_moves() {
        let steps = super::RestartSteps::default();
        let hits: Vec<u8> = [0, 14, 79, 80, 80, 85, 80, 90, 100]
            .into_iter()
            .filter(|p| steps.should_schedule(*p))
            .collect();
        assert_eq!(hits, [80, 85]);
        assert!(super::RestartSteps::default().should_schedule(100));
    }

    #[gpui_kit::test]
    fn store_auto_update_installs_and_relaunches(cx: &mut TestAppContext) {
        let c = setup_all(cx, "store", true, Ok(FEED.into()), true);
        *c.host.store.check.lock().unwrap() = Some(store_check(true, false));
        c.host
            .store
            .install
            .lock()
            .unwrap()
            .push(finished(true, false));
        let entered = start_counting(cx);
        assert_eq!(splash(cx), Some(SplashStatus::Checking { store: true }));
        cx.run_until_parked();
        assert_eq!(state(cx), State::StoreReady);
        assert_eq!(splash(cx), Some(SplashStatus::Ready));
        assert!(locked(cx));
        assert_eq!(c.host.restart_registered.get(), 1);
        assert_eq!(c.host.relaunched.get(), 1);
        assert!(!quit(cx));
        wait(cx, update::STORE_QUIT_DELAY_MS);
        assert!(quit(cx));
        assert_eq!(entered.get(), 0);
        // GitHub는 보지 않는다.
        assert!(c.web.sent().is_empty());
    }

    #[gpui_kit::test]
    fn store_notify_only_then_install_from_settings(cx: &mut TestAppContext) {
        let c = setup_all(cx, "store-notify", false, Ok(FEED.into()), true);
        *c.host.store.check.lock().unwrap() = Some(store_check(true, false));
        let entered = start_counting(cx);
        cx.run_until_parked();
        assert_eq!(
            state(cx),
            State::StoreAvailable {
                version: None,
                mandatory: false
            }
        );
        assert_eq!(entered.get(), 1);
        assert!(cx.update(|cx| badge(cx)));
        assert_eq!(
            c.notes.borrow()[0].1,
            "새로운 버전이 Microsoft Store에 출시되었습니다."
        );
        // 일반 업데이트 실패: 잠금을 풀고 앱을 계속 쓴다.
        c.host
            .store
            .install
            .lock()
            .unwrap()
            .push(finished(false, false));
        cx.update(download);
        cx.run_until_parked();
        assert!(
            matches!(state(cx), State::Error(ref e) if e == "Microsoft Store 업데이트가 완료되지 않았습니다. (canceled)")
        );
        assert!(!locked(cx));
        assert_eq!(*c.host.store.installs.lock().unwrap(), 1);
    }

    #[gpui_kit::test]
    fn store_mandatory_failure_keeps_the_lock_until_retry(cx: &mut TestAppContext) {
        let c = setup_all(cx, "store-mandatory", false, Ok(FEED.into()), true);
        *c.host.store.check.lock().unwrap() = Some(store_check(true, true));
        c.host
            .store
            .install
            .lock()
            .unwrap()
            .push(Ok(StoreInstall::PermissionRequired { mandatory: true }));
        let entered = start_counting(cx);
        cx.run_until_parked();
        assert!(
            matches!(state(cx), State::Error(ref e) if e == "Microsoft Store의 업데이트 설치 승인이 필요합니다.")
        );
        assert!(locked(cx));
        assert_eq!(splash(cx), Some(SplashStatus::StoreActionRequired));
        assert_eq!(entered.get(), 0);
        cx.update(super::open_store);
        assert_eq!(c.host.store_opened.get(), 1);
        // 다시 시도: 이미 설치됐으면 잠금을 풀고 들어간다.
        c.host
            .store
            .install
            .lock()
            .unwrap()
            .push(finished(true, true));
        cx.update(start_store_install);
        cx.run_until_parked();
        assert_eq!(state(cx), State::Latest);
        assert!(!locked(cx));
        assert_eq!(entered.get(), 1);
    }

    #[gpui_kit::test]
    fn store_check_failure_and_latest(cx: &mut TestAppContext) {
        let c = setup_all(cx, "store-error", true, Ok(FEED.into()), true);
        let entered = start_counting(cx);
        cx.run_until_parked();
        assert!(matches!(state(cx), State::Error(ref e) if e == "확인 없음"));
        wait(cx, update::READY_DELAY_MS);
        assert_eq!(entered.get(), 1);
        *c.host.store.check.lock().unwrap() = Some(store_check(false, false));
        cx.update(|cx| check(true, cx));
        cx.run_until_parked();
        assert_eq!(state(cx), State::Latest);
        assert_eq!(*c.host.store.installs.lock().unwrap(), 0);
    }
}
