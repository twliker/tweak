//! 자동 업데이트 (기존 `updater.ts`, 규칙은 [`tw_core::update`]).
//!
//! - 켤 때 한 번, 그리고 환경 설정 › 앱 정보의 "업데이트 확인"으로 GitHub 릴리스 목록을 본다.
//! - 자동 업데이트를 켰거나 필수 업데이트면 바로 받고, 받으면 설치 파일을 실행하고 TWeak을 끝낸다(기존처럼 받자마자 설치).
//!   아니면 알림 토스트와 앱 정보 탭의 표시로 알리고, "받아서 설치"를 누르면 받는다.
//! - 받기: GitHub 주소의 `https`만, 넘어가기 5번까지, 크기와(알려 주면) SHA-256을 확인한 뒤 `updates` 폴더에 둔다.
//!   설치를 시작하지 못하면 끝낼 때 다시 실행한다(기존 `autoInstallOnAppQuit`).
//! - Microsoft Store로 설치했으면 스토어가 업데이트한다. "업데이트 확인"은 스토어의 업데이트 화면을 연다.
//! - 릴리스 저장소는 빌드할 때 `TWEAK_UPDATE_REPO`(`owner/repo`)로 정한다. 정하지 않았거나 개발 실행이면 확인하지 않는다.
//! - 인터넷은 [`crate::web`] 포트로, 설치·스토어는 [`UpdateHost`] 뒤에 둔다(테스트는 가짜).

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
use tw_core::update::{self, Decision, Offer};

use crate::web::Web;

const USER_AGENT: &str = "TWeak-Updater";
const MAX_REDIRECTS: usize = 5;
const DOWNLOAD_TIMEOUT_MS: u32 = 60_000;

pub trait UpdateHost {
    fn current_version(&self) -> String;
    /// 릴리스 목록 주소. 확인하지 않을 때는 그 이유
    fn feed(&self) -> Result<String, String>;
    fn download_dir(&self) -> PathBuf;
    /// Microsoft Store로 설치했는지
    fn store_mode(&self) -> bool;
    fn open_store(&self) -> Result<(), String>;
    /// 설치 파일을 실행한다 (조용히 설치한 뒤 TWeak을 다시 켠다)
    fn launch_installer(&self, path: &Path) -> Result<(), String>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum State {
    Idle,
    /// 확인하지 않는다 (이유)
    Off(String),
    Store,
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
    Error(String),
}

pub struct Updater {
    pub state: State,
    host: Rc<dyn UpdateHost>,
    /// 끝낼 때 설치할 파일
    pending_install: Option<PathBuf>,
    launched: Cell<bool>,
    task: Option<Task<()>>,
    ticker: Option<Task<()>>,
}

struct UpdaterHandle(Entity<Updater>);
impl Global for UpdaterHandle {}

impl Updater {
    pub fn init(host: Rc<dyn UpdateHost>, cx: &mut App) -> Entity<Updater> {
        let state = if host.store_mode() {
            State::Store
        } else {
            match host.feed() {
                Ok(_) => State::Idle,
                Err(why) => State::Off(why),
            }
        };
        let entity = cx.new(|_| Updater {
            state,
            host,
            pending_install: None,
            launched: Cell::new(false),
            task: None,
            ticker: None,
        });
        cx.set_global(UpdaterHandle(entity.clone()));
        entity
    }

    pub fn try_global(cx: &App) -> Option<Entity<Updater>> {
        cx.try_global::<UpdaterHandle>().map(|h| h.0.clone())
    }
}

/// 새 버전이 있어 표시할지 (앱 정보 탭 점)
pub fn badge(cx: &App) -> bool {
    Updater::try_global(cx).is_some_and(|u| {
        matches!(
            u.read(cx).state,
            State::Available(_) | State::Downloading { .. } | State::Downloaded { .. }
        )
    })
}

fn auto_enabled(cx: &App) -> bool {
    update::auto_update_enabled(
        crate::device_settings::DeviceSettings::get(cx, update::AUTO_UPDATE_KEY).as_ref(),
    )
}

/// 켤 때 확인한다.
pub fn start(cx: &mut App) {
    check(false, cx);
}

/// 업데이트를 확인한다. `manual`이면 환경 설정에서 누른 것이다.
pub fn check(manual: bool, cx: &mut App) {
    let Some(updater) = Updater::try_global(cx) else {
        return;
    };
    let (host, busy) = {
        let u = updater.read(cx);
        (
            u.host.clone(),
            matches!(
                u.state,
                State::Checking | State::Downloading { .. } | State::Downloaded { .. }
            ),
        )
    };
    if busy {
        return;
    }
    if host.store_mode() {
        if manual {
            let result = host.open_store();
            updater.update(cx, |u, cx| {
                u.state = match result {
                    Ok(()) => State::Store,
                    Err(e) => State::Error(format!("Microsoft Store를 열지 못했습니다: {e}")),
                };
                cx.notify();
            });
        }
        return;
    }
    let url = match host.feed() {
        Ok(url) => url,
        Err(why) => {
            updater.update(cx, |u, cx| {
                u.state = State::Off(why);
                cx.notify();
            });
            return;
        }
    };
    let web = crate::web::web(cx);
    let current = host.current_version();
    let auto = auto_enabled(cx);
    updater.update(cx, |u, cx| {
        u.state = State::Checking;
        cx.notify();
    });
    let job = cx.background_spawn(async move { fetch(web.as_ref(), &url) });
    let task = cx.spawn(async move |cx| {
        let result = job.await;
        cx.update(|cx| finish_check(result, &current, auto, manual, cx));
    });
    updater.update(cx, |u, _| u.task = Some(task));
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

fn finish_check(
    result: Result<Vec<update::Release>, String>,
    current: &str,
    auto: bool,
    manual: bool,
    cx: &mut App,
) {
    let Some(updater) = Updater::try_global(cx) else {
        return;
    };
    let decision = result.map(|list| update::decide(current, &list, auto));
    let next = match &decision {
        Ok(Decision::Latest) => State::Latest,
        Ok(Decision::Available(offer)) => State::Available((**offer).clone()),
        Err(e) => State::Error(e.clone()),
    };
    updater.update(cx, |u, cx| {
        u.state = next;
        cx.notify();
    });
    if let Ok(Decision::Available(offer)) = decision {
        if offer.auto_download {
            download(cx);
        } else if !manual {
            crate::alert_toast::show(
                tw_core::alert_toast::Request::message(format!(
                    "TWeak 새 버전 v{}이(가) 나왔습니다. 환경 설정 › 앱 정보에서 받을 수 있습니다.",
                    offer.release.version
                )),
                cx,
            );
        }
    }
}

/// 고른 업데이트를 받는다. 받으면 바로 설치한다.
pub fn download(cx: &mut App) {
    let Some(updater) = Updater::try_global(cx) else {
        return;
    };
    let (offer, dir) = {
        let u = updater.read(cx);
        let State::Available(offer) = &u.state else {
            return;
        };
        (offer.clone(), u.host.download_dir())
    };
    let Some(installer) = offer.release.installer.clone() else {
        updater.update(cx, |u, cx| {
            u.state = State::Error(format!(
                "v{} 릴리스에 설치 파일이 없습니다.",
                offer.release.version
            ));
            cx.notify();
        });
        return;
    };
    let web = crate::web::web(cx);
    let received = Arc::new(AtomicU64::new(0));
    let counter = received.clone();
    let total = installer.size;
    updater.update(cx, |u, cx| {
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
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let alive = weak
                .update(cx, |u, cx| {
                    if let State::Downloading { received: r, .. } = &mut u.state {
                        *r = received.load(Ordering::Relaxed);
                        cx.notify();
                        true
                    } else {
                        false
                    }
                })
                .unwrap_or(false);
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

fn finish_download(result: Result<PathBuf, String>, offer: Offer, cx: &mut App) {
    let Some(updater) = Updater::try_global(cx) else {
        return;
    };
    match result {
        Ok(path) => {
            updater.update(cx, |u, cx| {
                u.pending_install = Some(path.clone());
                u.state = State::Downloaded { offer, path };
                cx.notify();
            });
            install(cx);
        }
        Err(e) => updater.update(cx, |u, cx| {
            u.state = State::Error(e);
            cx.notify();
        }),
    }
}

/// 받은 업데이트를 설치한다. 저장 안 한 입력이 있으면 먼저 묻고, 미루면 TWeak을 끝낼 때 설치한다.
pub fn install(cx: &mut App) {
    use tw_core::exit_guard::Purpose;
    let Some(updater) = Updater::try_global(cx) else {
        return;
    };
    let purpose = match &updater.read(cx).state {
        State::Downloaded { offer, .. } if offer.mandatory => Purpose::MandatoryUpdate,
        _ => Purpose::Update,
    };
    crate::exit_guard::request(purpose, launch, cx);
}

/// 받은 설치 파일을 실행하고 TWeak을 끝낸다.
fn launch(cx: &mut App) {
    let Some(updater) = Updater::try_global(cx) else {
        return;
    };
    let (host, path) = {
        let u = updater.read(cx);
        let State::Downloaded { path, .. } = &u.state else {
            return;
        };
        (u.host.clone(), path.clone())
    };
    match host.launch_installer(&path) {
        Ok(()) => {
            updater.update(cx, |u, _| {
                u.launched.set(true);
                u.pending_install = None;
            });
            cx.set_global(crate::commands::QuitRequested);
        }
        Err(e) => {
            eprintln!("[UPDATER] 설치를 시작하지 못했습니다: {e}");
            crate::alert_toast::show(
                tw_core::alert_toast::Request::message(format!(
                    "업데이트 설치를 시작하지 못했습니다. TWeak을 끝낼 때 다시 시도합니다. ({e})"
                )),
                cx,
            );
        }
    }
}

/// 설치 파일을 이미 실행했거나 끝낼 때 실행할 것인지 (설치가 앱이 끝나기를 기다린다)
pub fn installing(cx: &App) -> bool {
    Updater::try_global(cx).is_some_and(|u| {
        let u = u.read(cx);
        u.launched.get() || u.pending_install.is_some()
    })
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

/// 실제 앱
pub struct AppUpdateHost {
    pub data_dir: PathBuf,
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
    fn open_store(&self) -> Result<(), String> {
        tw_win32::open_url("ms-windows-store://downloadsandupdates")
    }
    fn launch_installer(&self, path: &Path) -> Result<(), String> {
        std::process::Command::new(path)
            .arg("/S")
            .arg("--updated")
            .spawn()
            .map(|_| ())
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::RefCell;

    use gpui_kit::TestAppContext;
    use serde_json::json;

    use super::{
        Cell, Digest, Path, PathBuf, Rc, Sha256, State, UpdateHost, Updater, Web, badge, check,
        download, fs, hex, shutdown, start, update,
    };
    use crate::device_settings::DeviceSettings;
    use crate::web::WebHandle;
    use crate::web::fake::FakeWeb;
    use std::sync::Arc;

    pub(crate) const FEED: &str = "https://api.github.com/repos/twliker/tweak/releases?per_page=30";
    const ASSET: &str =
        "https://github.com/twliker/tweak/releases/download/v1.0.1/TWeak-Setup-1.0.1.exe";

    pub(crate) struct FakeHost {
        dir: PathBuf,
        feed: Result<String, String>,
        store: bool,
        launch_ok: Cell<bool>,
        pub launched: RefCell<Vec<PathBuf>>,
        store_opened: Cell<u32>,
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
            self.store
        }
        fn open_store(&self) -> Result<(), String> {
            self.store_opened.set(self.store_opened.get() + 1);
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
    }

    pub(crate) struct Temp(PathBuf);
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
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

    pub(crate) fn setup(
        cx: &mut TestAppContext,
        name: &str,
        auto: bool,
        feed: Result<String, String>,
        store: bool,
    ) -> (Temp, Arc<FakeWeb>, Rc<FakeHost>) {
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
            store,
            launch_ok: Cell::new(true),
            launched: RefCell::new(Vec::new()),
            store_opened: Cell::new(0),
        });
        let (w, h, d) = (web.clone(), host.clone(), dir.clone());
        cx.update(|cx| {
            gpui_kit::init(cx);
            DeviceSettings::init(&d, cx);
            if !auto {
                DeviceSettings::set(cx, update::AUTO_UPDATE_KEY, Some(json!(false))).unwrap();
            }
            cx.set_global(WebHandle(w as Arc<dyn Web>));
            Updater::init(h as Rc<dyn UpdateHost>, cx);
        });
        (Temp(dir), web, host)
    }

    fn state(cx: &mut TestAppContext) -> State {
        cx.update(|cx| Updater::try_global(cx).unwrap().read(cx).state.clone())
    }

    #[gpui_kit::test]
    fn auto_update_downloads_verifies_and_installs(cx: &mut TestAppContext) {
        let (_t, web, host) = setup(cx, "auto", true, Ok(FEED.into()), false);
        web.reply(FEED, 200, &releases("고침", Some(sha(BYTES))));
        cx.update(start);
        cx.run_until_parked();
        let State::Downloaded { path, offer } = state(cx) else {
            panic!("{:?}", state(cx))
        };
        assert_eq!(offer.release.version, "1.0.1");
        assert_eq!(fs::read(&path).unwrap(), BYTES);
        assert_eq!(*host.launched.borrow(), vec![path]);
        assert!(cx.update(|cx| cx.has_global::<crate::commands::QuitRequested>()));
        // 이미 설치를 시작했으면 끝낼 때 다시 하지 않는다.
        cx.update(shutdown);
        assert_eq!(host.launched.borrow().len(), 1);
        assert!(cx.update(|cx| badge(cx)));
    }

    #[gpui_kit::test]
    fn manual_mode_only_notifies_then_downloads_on_request(cx: &mut TestAppContext) {
        let (_t, web, host) = setup(cx, "manual", false, Ok(FEED.into()), false);
        web.reply(FEED, 200, &releases("고침", None));
        cx.update(start);
        cx.run_until_parked();
        assert!(
            matches!(state(cx), State::Available(ref o) if !o.auto_download && o.notes == "v1.0.1\n고침")
        );
        assert!(cx.update(|cx| crate::alert_toast::any(cx)));
        assert!(host.launched.borrow().is_empty());
        // 설치를 시작하지 못하면 끝낼 때 다시 한다.
        host.launch_ok.set(false);
        cx.update(download);
        cx.run_until_parked();
        assert!(matches!(state(cx), State::Downloaded { .. }));
        assert!(!cx.update(|cx| cx.has_global::<crate::commands::QuitRequested>()));
        cx.update(shutdown);
        assert_eq!(host.launched.borrow().len(), 2);
    }

    #[gpui_kit::test]
    fn mandatory_release_downloads_even_when_auto_is_off(cx: &mut TestAppContext) {
        let (_t, web, _host) = setup(cx, "mandatory", false, Ok(FEED.into()), false);
        web.reply(FEED, 200, &releases("[Mandatory Update] 보안", None));
        cx.update(start);
        cx.run_until_parked();
        assert!(matches!(state(cx), State::Downloaded { ref offer, .. } if offer.mandatory));
    }

    #[gpui_kit::test]
    fn bad_download_and_errors_change_nothing(cx: &mut TestAppContext) {
        let (t, web, host) = setup(cx, "bad", true, Ok(FEED.into()), false);
        web.reply(FEED, 200, &releases("", Some(sha(b"other"))));
        cx.update(start);
        cx.run_until_parked();
        assert!(matches!(state(cx), State::Error(ref e) if e.contains("검사에 실패")));
        assert!(host.launched.borrow().is_empty());
        assert!(!t.0.join("updates/TWeak-Setup-1.0.1.exe").exists());
        assert!(!t.0.join("updates/TWeak-Setup-1.0.1.exe.part").exists());
        // 허용하지 않은 곳으로 넘기면 받지 않는다.
        web.redirect(ASSET, "https://evil.example/x");
        web.reply(FEED, 200, &releases("", None));
        cx.update(|cx| check(true, cx));
        cx.run_until_parked();
        assert!(matches!(state(cx), State::Error(ref e) if e.contains("허용되지 않은")));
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
    }

    #[gpui_kit::test]
    fn unconfigured_and_store_builds(cx: &mut TestAppContext) {
        let (_t, web, _) = setup(cx, "off", true, Err("저장소 없음".into()), false);
        cx.update(start);
        cx.run_until_parked();
        assert_eq!(state(cx), State::Off("저장소 없음".into()));
        assert!(web.sent().is_empty());

        let mut cx2 = TestAppContext::single();
        let (_t, web, host) = setup(&mut cx2, "store", true, Ok(FEED.into()), true);
        cx2.update(start);
        assert_eq!(host.store_opened.get(), 0);
        cx2.update(|cx| check(true, cx));
        assert_eq!(host.store_opened.get(), 1);
        assert_eq!(state(&mut cx2), State::Store);
        assert!(web.sent().is_empty());
    }
}
