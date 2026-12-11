//! 사기꾼 탐지 AI 준비·실행 (규칙은 [`tw_core::scam_model`], 창은 [`crate::features::scam_detector`]).
//!
//! - [`install`]: 모델·llama-server 받기·확인·설치, 꺼진 설치 되살리기. [`server`]: 서버 실행과 판정([`crate::scam_board::ScamAnalyzer`]).
//! - 운영체제 일(그래픽카드 이름, ZIP 풀기, 서버 프로세스)은 [`AiHost`] 포트로 한다. 실제는 [`Win32AiHost`], 테스트는 가짜.
//! - "모델 다운로드": 그래픽카드를 찾아 종류를 고르고, 서버가 없으면 설치, 모델이 없으면 받고, 있으면 확인한다.
//!   "교체": 고른 그래픽카드 종류로 서버만 다시 설치한다(돌던 서버는 먼저 끈다). 설치한 종류는 `scamGpuVariant`에 남긴다.
//! - 받는 중 진행률은 0.25초마다 창에 알린다. 한 번에 한 작업만 한다.

pub mod install;
pub mod server;

#[cfg(test)]
pub(crate) mod tests;

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Entity, Global};
use serde_json::json;
use tw_core::scam_model::{self, Catalog, DEFAULT_VARIANT, GPU_VARIANT_KEY};

use crate::device_settings::DeviceSettings;
use crate::scam_board::ScamAnalyzerHandle;
use install::AiFiles;
use server::LlamaServer;

/// 서버 프로세스
pub trait ServerProcess: Send {
    fn pid(&self) -> u32;
    fn alive(&mut self) -> bool;
    fn kill(&mut self);
}

/// 운영체제 일
pub trait AiHost: Send + Sync {
    /// 그래픽카드 이름들
    fn gpu_names(&self) -> Vec<String>;
    /// ZIP을 `dest`에 푼다.
    fn extract_zip(&self, zip: &Path, dest: &Path) -> Result<(), String>;
    /// 창 없이 띄운다.
    fn spawn(&self, exe: &Path, args: &[String]) -> Result<Box<dyn ServerProcess>, String>;
}

/// 실제 운영체제 (PowerShell 그래픽카드 조회, Windows `tar.exe`, 작업 개체에 넣은 자식 프로세스)
pub struct Win32AiHost;

#[cfg(windows)]
impl ServerProcess for tw_win32::HiddenChild {
    fn pid(&self) -> u32 {
        tw_win32::HiddenChild::pid(self)
    }
    fn alive(&mut self) -> bool {
        tw_win32::HiddenChild::alive(self)
    }
    fn kill(&mut self) {
        tw_win32::HiddenChild::kill(self)
    }
}

fn system32(exe: &str) -> String {
    std::env::var_os("SystemRoot")
        .map(|r| {
            PathBuf::from(r)
                .join("System32")
                .join(exe)
                .to_string_lossy()
                .into_owned()
        })
        .unwrap_or_else(|| exe.to_string())
}

#[cfg(windows)]
impl AiHost for Win32AiHost {
    fn gpu_names(&self) -> Vec<String> {
        let ps = system32("WindowsPowerShell\\v1.0\\powershell.exe");
        tw_win32::run_hidden(
            &ps,
            &[
                "-NoProfile",
                "-NonInteractive",
                "-Command",
                "Get-CimInstance Win32_VideoController | Select-Object -ExpandProperty Name",
            ],
        )
        .map(|(_, out)| out.lines().map(str::to_string).collect())
        .unwrap_or_default()
    }

    fn extract_zip(&self, zip: &Path, dest: &Path) -> Result<(), String> {
        let zip = zip.to_string_lossy();
        let dest = dest.to_string_lossy();
        let (code, _) = tw_win32::run_hidden(&system32("tar.exe"), &["-xf", &zip, "-C", &dest])?;
        if code == 0 {
            Ok(())
        } else {
            Err(format!("ZIP 압축 해제 실패 (코드 {code})"))
        }
    }

    fn spawn(&self, exe: &Path, args: &[String]) -> Result<Box<dyn ServerProcess>, String> {
        tw_win32::spawn_hidden(exe, args).map(|c| Box::new(c) as Box<dyn ServerProcess>)
    }
}

#[cfg(not(windows))]
impl AiHost for Win32AiHost {
    fn gpu_names(&self) -> Vec<String> {
        Vec::new()
    }
    fn extract_zip(&self, _: &Path, _: &Path) -> Result<(), String> {
        Err("지원하지 않는 운영체제입니다.".into())
    }
    fn spawn(&self, _: &Path, _: &[String]) -> Result<Box<dyn ServerProcess>, String> {
        Err("지원하지 않는 운영체제입니다.".into())
    }
}

/// 진행 중인 작업
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Job {
    /// 그래픽카드를 찾는 중
    Detecting,
    /// 받는 중 (`label`, 받은 양, 전체)
    Downloading {
        label: String,
        received: u64,
        total: u64,
    },
}

impl Job {
    pub fn percent(&self) -> Option<u8> {
        match self {
            Job::Detecting => None,
            Job::Downloading {
                received, total, ..
            } => Some(scam_model::progress(*received, *total)),
        }
    }
}

/// 알림 글 (글, 성공인가)
pub type Notice = Option<(String, bool)>;

pub struct ScamAi {
    pub server: Arc<LlamaServer>,
    host: Arc<dyn AiHost>,
    web: Arc<dyn crate::web::Web>,
    pub job: Option<Job>,
    /// "감지됨: … → …"
    pub gpu_info: Option<String>,
    /// 모델 다운로드 결과
    pub notice: Notice,
    /// 서버 교체 결과
    pub binary_notice: Notice,
}

pub struct ScamAiHandle(pub Entity<ScamAi>);
impl Global for ScamAiHandle {}

impl ScamAi {
    pub fn try_global(cx: &App) -> Option<Entity<ScamAi>> {
        cx.try_global::<ScamAiHandle>().map(|h| h.0.clone())
    }

    pub fn files(&self) -> &AiFiles {
        self.server.files()
    }

    /// 모델 상태 글
    pub fn status_text(&self) -> String {
        let variant = self.server.variant();
        let files = self.files();
        scam_model::status_text(
            self.job.as_ref().and_then(Job::percent),
            files.model_plausible(),
            files.server_ready(&variant),
            files.server_present(),
        )
    }
}

/// 실제 설정으로 단다.
pub fn init(data_dir: &Path, cx: &mut App) {
    init_with(
        AiFiles {
            data_dir: data_dir.to_path_buf(),
            catalog: Catalog::official(),
        },
        Arc::new(Win32AiHost),
        Duration::from_millis(scam_model::HEALTH_POLL_MS),
        Duration::from_millis(scam_model::HEALTH_TIMEOUT_MS as u64),
        cx,
    );
}

/// 설치를 되살리고, 서버를 만들어 판정 포트로 단다.
pub fn init_with(
    files: AiFiles,
    host: Arc<dyn AiHost>,
    poll: Duration,
    health_timeout: Duration,
    cx: &mut App,
) {
    if let Some(variant) = install::recover(&files) {
        let _ = DeviceSettings::set(cx, GPU_VARIANT_KEY, Some(json!(variant)));
    }
    let variant = installed_variant(cx);
    let web = crate::web::web(cx);
    let server = Arc::new(LlamaServer::new(
        web.clone(),
        host.clone(),
        files,
        variant,
        poll,
        health_timeout,
    ));
    cx.set_global(ScamAnalyzerHandle(server.clone()));
    let ai = cx.new(|_| ScamAi {
        server,
        host,
        web,
        job: None,
        gpu_info: None,
        notice: None,
        binary_notice: None,
    });
    cx.set_global(ScamAiHandle(ai));
}

/// 설치한 서버 종류 (이 PC 설정, 기본 Vulkan)
pub fn installed_variant(cx: &App) -> String {
    DeviceSettings::get(cx, GPU_VARIANT_KEY)
        .and_then(|v| v.as_str().map(str::to_string))
        .unwrap_or_else(|| DEFAULT_VARIANT.into())
}

/// 앱을 끝낼 때 서버를 끈다.
pub fn shutdown(cx: &mut App) {
    if let Some(ai) = ScamAi::try_global(cx) {
        ai.read(cx).server.stop();
    }
}

pub fn stop_server(cx: &mut App) {
    if let Some(ai) = ScamAi::try_global(cx) {
        ai.read(cx).server.stop();
        ai.update(cx, |_, cx| cx.notify());
    }
}

type Work = Box<dyn FnOnce(&mut dyn FnMut(u64)) -> Result<(), String> + Send>;

/// 받기 작업을 뒤에서 돌리고 0.25초마다 진행률을 알린다.
fn run_job(
    ai: Entity<ScamAi>,
    label: String,
    total: u64,
    work: Work,
    done: impl FnOnce(Result<(), String>, &mut App) + 'static,
    cx: &mut App,
) {
    ai.update(cx, |a, cx| {
        a.job = Some(Job::Downloading {
            label,
            received: 0,
            total,
        });
        cx.notify();
    });
    let received = Arc::new(AtomicU64::new(0));
    let result: Arc<Mutex<Option<Result<(), String>>>> = Arc::default();
    let (r, out) = (received.clone(), result.clone());
    cx.background_spawn(async move {
        let res = work(&mut |n| {
            r.fetch_add(n, Ordering::Relaxed);
        });
        *out.lock().unwrap() = Some(res);
    })
    .detach();
    let mut done = Some(done);
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(250))
                .await;
            let finished = result.lock().unwrap().take();
            let now = received.load(Ordering::Relaxed);
            let stop = cx.update(|cx| {
                ai.update(cx, |a, cx| {
                    if let Some(Job::Downloading { received, .. }) = a.job.as_mut() {
                        *received = now;
                    }
                    cx.notify();
                });
                match finished {
                    Some(res) => {
                        ai.update(cx, |a, cx| {
                            a.job = None;
                            a.server.refresh();
                            cx.notify();
                        });
                        if let Some(done) = done.take() {
                            done(res, cx);
                        }
                        true
                    }
                    None => false,
                }
            });
            if stop {
                break;
            }
        }
    })
    .detach();
}

/// "모델 다운로드": 그래픽카드를 찾고, 없는 것만 받는다.
pub fn start_download(cx: &mut App) {
    let Some(ai) = ScamAi::try_global(cx) else {
        return;
    };
    if ai.read(cx).job.is_some() {
        return;
    }
    let host = ai.update(cx, |a, cx| {
        a.job = Some(Job::Detecting);
        a.notice = None;
        cx.notify();
        a.host.clone()
    });
    cx.spawn(async move |cx| {
        let gpu = cx
            .background_spawn(async move { scam_model::detect_variant(&host.gpu_names()) })
            .await;
        cx.update(|cx| begin_install(ai, gpu, cx));
    })
    .detach();
}

fn begin_install(ai: Entity<ScamAi>, gpu: scam_model::Gpu, cx: &mut App) {
    let variant = gpu.variant.to_string();
    let label = scam_model::variant_label(&variant).to_string();
    let (server, web, host) = ai.update(cx, |a, _| {
        a.gpu_info = Some(format!("감지됨: {} → {label}", gpu.name));
        (a.server.clone(), a.web.clone(), a.host.clone())
    });
    let files = server.files().clone();
    let need_server = !files.server_ready(&variant);
    let need_model = !files.model_plausible();
    let mut total = if need_model {
        files.catalog.model.size
    } else {
        0
    };
    if need_server {
        total += files
            .catalog
            .assets(&variant)
            .map_or(0, |a| a.iter().map(|x| x.size).sum());
    }
    let previous = installed_variant(cx);
    let stamp = crate::recording::now_ms();
    let v = variant.clone();
    let work: Work = Box::new(move |on_bytes| {
        if need_server {
            server.stop();
            let prev = files.server_present().then_some(previous.as_str());
            install::install_server(&*web, &*host, &files, &v, prev, stamp, on_bytes)?;
        }
        if need_model {
            install::install_model(&*web, &files, on_bytes)
        } else {
            files.verify_model()
        }
    });
    run_job(
        ai.clone(),
        format!("다운로드 중... ({label})"),
        total,
        work,
        move |res, cx| {
            let notice = match res {
                Ok(()) => {
                    save_variant(&variant, cx);
                    ("✅ 모델 및 llama-server 준비 완료".to_string(), true)
                }
                Err(e) => {
                    // 서버만 설치되고 모델이 실패했어도 설치한 종류는 남긴다.
                    let files = ai.read(cx).files().clone();
                    if files.server_ready(&variant) {
                        save_variant(&variant, cx);
                    }
                    (format!("다운로드 실패: {e}"), false)
                }
            };
            ai.update(cx, |a, cx| {
                a.notice = Some(notice);
                cx.notify();
            });
        },
        cx,
    );
}

fn save_variant(variant: &str, cx: &mut App) {
    let _ = DeviceSettings::set(cx, GPU_VARIANT_KEY, Some(json!(variant)));
    if let Some(ai) = ScamAi::try_global(cx) {
        ai.read(cx).server.set_variant(variant);
    }
}

/// "교체": 고른 그래픽카드 종류로 서버를 다시 설치한다.
pub fn redownload_binary(choice: &str, cx: &mut App) {
    let Some(ai) = ScamAi::try_global(cx) else {
        return;
    };
    let Some(variant) = scam_model::variant_for_choice(choice) else {
        return;
    };
    if ai.read(cx).job.is_some() {
        return;
    }
    let variant = variant.to_string();
    let (server, web, host) = ai.update(cx, |a, _| {
        a.binary_notice = Some((format!("⬇️ {variant} 바이너리 다운로드 중..."), true));
        (a.server.clone(), a.web.clone(), a.host.clone())
    });
    let files = server.files().clone();
    let total = files
        .catalog
        .assets(&variant)
        .map_or(0, |a| a.iter().map(|x| x.size).sum());
    let previous = installed_variant(cx);
    let stamp = crate::recording::now_ms();
    let v = variant.clone();
    let work: Work = Box::new(move |on_bytes| {
        server.stop();
        let prev = files.server_present().then_some(previous.as_str());
        install::install_server(&*web, &*host, &files, &v, prev, stamp, on_bytes)
    });
    run_job(
        ai.clone(),
        format!("바이너리 교체 중... ({variant})"),
        total,
        work,
        move |res, cx| {
            let notice = match res {
                Ok(()) => {
                    save_variant(&variant, cx);
                    (
                        format!("✅ {} 교체 완료", scam_model::variant_label(&variant)),
                        true,
                    )
                }
                Err(e) => (format!("❌ 실패: {e}"), false),
            };
            ai.update(cx, |a, cx| {
                a.binary_notice = Some(notice);
                cx.notify();
            });
        },
        cx,
    );
}
