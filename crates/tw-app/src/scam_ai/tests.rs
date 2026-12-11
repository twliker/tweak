//! AI 준비·실행 테스트. 가짜 웹(정해 둔 작은 파일)·가짜 운영체제(ZIP 풀기·서버 프로세스)와 임시 폴더만 쓴다.
//! 실제 모델·바이너리를 받지 않고, 실제 llama-server를 띄우지 않는다.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::TestAppContext;
use serde_json::json;
use sha2::{Digest, Sha256};
use tw_core::scam_model::{Asset, Catalog, GPU_VARIANT_KEY, JOURNAL_FILE, MANIFEST_FILE};

use super::install::{self, AiFiles};
use super::server::LlamaServer;
use super::{AiHost, ScamAi, ServerProcess};
use crate::device_settings::DeviceSettings;
use crate::scam_board::{self, AiState, ScamAnalyzer};
use crate::web::fake::FakeWeb;
use crate::web::{Web, WebHandle};

static NEXT: AtomicUsize = AtomicUsize::new(0);

pub(crate) const MODEL: &[u8] = b"GGUF-MODEL-BYTES-0123456789";

pub(crate) struct TempDir(pub PathBuf);
impl TempDir {
    pub fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "tweak-scamai-{name}-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn sha(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn asset(url: &str, name: &str, bytes: &[u8]) -> Asset {
    Asset {
        url: url.into(),
        file_name: name.into(),
        sha256: sha(bytes),
        size: bytes.len() as u64,
    }
}

const ZIPS: [(&str, &str, &[u8]); 4] = [
    ("vulkan", "vulkan.zip", b"ZIP-VULKAN"),
    ("cpu", "cpu.zip", b"ZIP-CPU"),
    ("cuda-12.4", "cuda.zip", b"ZIP-CUDA"),
    ("cuda-12.4", "cudart.zip", b"ZIP-CUDART"),
];

/// 작은 가짜 공식 목록
pub(crate) fn catalog() -> Catalog {
    let mut variants: Vec<(String, Vec<Asset>)> = Vec::new();
    for (variant, name, bytes) in ZIPS {
        let a = asset(&format!("https://github.com/rel/{name}"), name, bytes);
        match variants.iter_mut().find(|(v, _)| v == variant) {
            Some((_, list)) => list.push(a),
            None => variants.push((variant.into(), vec![a])),
        }
    }
    Catalog {
        model: asset(
            "https://huggingface.co/u/m.gguf?download=true",
            "m.gguf",
            MODEL,
        ),
        variants,
    }
}

/// 가짜 웹에 목록의 파일을 둔다.
pub(crate) fn serve(web: &FakeWeb) {
    web.reply_bytes("m.gguf", 200, MODEL.to_vec());
    for (_, name, bytes) in ZIPS {
        web.reply_bytes(name, 200, bytes.to_vec());
    }
}

pub(crate) struct FakeProcess {
    pid: u32,
    alive: Arc<AtomicBool>,
}
impl ServerProcess for FakeProcess {
    fn pid(&self) -> u32 {
        self.pid
    }
    fn alive(&mut self) -> bool {
        self.alive.load(Ordering::Relaxed)
    }
    fn kill(&mut self) {
        self.alive.store(false, Ordering::Relaxed);
    }
}

/// 가짜 운영체제: ZIP 이름에 따라 파일을 만들고, 띄운 서버 인자를 남긴다.
#[derive(Default)]
pub(crate) struct FakeHost {
    pub gpus: Vec<String>,
    /// GPU 층을 쓰면 바로 꺼지는 서버
    pub gpu_fails: bool,
    pub spawned: Mutex<Vec<Vec<String>>>,
    pub alive: Mutex<Vec<Arc<AtomicBool>>>,
    pub next_pid: AtomicU32,
}
impl AiHost for FakeHost {
    fn gpu_names(&self) -> Vec<String> {
        self.gpus.clone()
    }
    fn extract_zip(&self, zip: &Path, dest: &Path) -> Result<(), String> {
        let name = zip.file_name().unwrap().to_string_lossy().into_owned();
        let files: &[(&str, &str)] = match name.as_str() {
            "vulkan.zip" => &[
                ("llama-server.exe", "EXE-VULKAN"),
                ("ggml-vulkan.dll", "DLL-V"),
                ("README.md", "x"),
            ],
            "cpu.zip" => &[("llama-server.exe", "EXE-CPU"), ("ggml.dll", "DLL-C")],
            "cuda.zip" => &[("llama-server.exe", "EXE-CUDA"), ("ggml-cuda.dll", "DLL")],
            "cudart.zip" => &[("sub/cudart64_12.dll", "CUDART")],
            _ => return Err("모르는 ZIP".into()),
        };
        for (path, text) in files {
            let p = dest.join(path);
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(p, text).unwrap();
        }
        Ok(())
    }
    fn spawn(&self, _: &Path, args: &[String]) -> Result<Box<dyn ServerProcess>, String> {
        self.spawned.lock().unwrap().push(args.to_vec());
        let gpu = args
            .windows(2)
            .any(|w| w[0] == "--n-gpu-layers" && w[1] != "0");
        let alive = Arc::new(AtomicBool::new(!(gpu && self.gpu_fails)));
        self.alive.lock().unwrap().push(alive.clone());
        Ok(Box::new(FakeProcess {
            pid: 100 + self.next_pid.fetch_add(1, Ordering::Relaxed),
            alive,
        }))
    }
}

fn files(dir: &TempDir) -> AiFiles {
    AiFiles {
        data_dir: dir.0.clone(),
        catalog: catalog(),
    }
}

fn layers(args: &[String]) -> &str {
    let i = args.iter().position(|a| a == "--n-gpu-layers").unwrap();
    &args[i + 1]
}

#[test]
fn installs_and_replaces_server() {
    let dir = TempDir::new("install");
    let f = files(&dir);
    let web = FakeWeb::default();
    serve(&web);
    let host = FakeHost::default();
    let mut got = 0u64;
    install::install_server(&web, &host, &f, "vulkan", None, 1, &mut |n| got += n).unwrap();
    assert_eq!(got, 10);
    let bin = f.bin_dir();
    assert_eq!(
        std::fs::read_to_string(bin.join("llama-server.exe")).unwrap(),
        "EXE-VULKAN"
    );
    assert!(bin.join("ggml-vulkan.dll").is_file() && bin.join(MANIFEST_FILE).is_file());
    assert!(!bin.join("README.md").exists(), "실행 파일·DLL만 둔다");
    assert!(f.server_ready("vulkan") && !f.server_ready("cpu"));
    f.verify_server("vulkan").unwrap();

    // CUDA: 두 ZIP을 합치고, 하위 폴더의 DLL도 모은다. 전 설치는 남기지 않는다.
    install::install_server(&web, &host, &f, "cuda-12.4", Some("vulkan"), 2, &mut |_| {}).unwrap();
    assert!(bin.join("cudart64_12.dll").is_file() && !bin.join("ggml-vulkan.dll").exists());
    assert!(f.server_ready("cuda-12.4"));
    let names: Vec<String> = std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["bin"], "임시 폴더·설치 기록이 남지 않는다");

    // 설치 파일을 바꾸면 해시 확인에서 걸린다(크기는 같게).
    std::fs::write(bin.join("ggml-cuda.dll"), "XXX").unwrap();
    assert!(f.server_ready("cuda-12.4"));
    assert!(f.verify_server("cuda-12.4").unwrap_err().contains("무결성"));

    // 받기가 실패하면 기존 설치를 그대로 둔다.
    web.reply("cpu.zip", 404, "");
    let e = install::install_server(&web, &host, &f, "cpu", Some("cuda-12.4"), 3, &mut |_| {});
    assert_eq!(e, Err("다운로드 실패: HTTP 404".into()));
    assert!(f.server_ready("cuda-12.4"));
    assert!(!dir.0.join("bin-install-3").exists());
}

#[test]
fn download_checks_hash_hosts_and_redirects() {
    let dir = TempDir::new("download");
    let f = files(&dir);
    let web = FakeWeb::default();
    let model = &f.catalog.model;

    // 내용이 다르면 버린다.
    web.reply_bytes("m.gguf", 200, b"GGUF-MODEL-BYTES-XXXXXXXXXX".to_vec());
    let e = install::install_model(&web, &f, &mut |_| {}).unwrap_err();
    assert!(e.contains("무결성"), "{e}");
    assert!(!f.model_path().exists());
    assert!(!f.model_path().with_file_name("m.gguf.part").exists());

    // 너무 크면 중간에 멈춘다.
    web.reply_bytes("m.gguf", 200, [MODEL, b"++"].concat());
    assert!(
        install::install_model(&web, &f, &mut |_| {})
            .unwrap_err()
            .contains("큽니다")
    );

    // 허용한 호스트로 넘어가기는 따른다.
    web.redirect(
        "huggingface.co/u/m.gguf",
        "https://cas-bridge.xethub.hf.co/blob/1",
    );
    web.reply_bytes("cas-bridge", 200, MODEL.to_vec());
    install::install_model(&web, &f, &mut |_| {}).unwrap();
    assert!(f.model_plausible());
    let urls: Vec<String> = web.sent().iter().map(|s| s.url.clone()).collect();
    assert!(urls.ends_with(&[
        model.url.clone(),
        "https://cas-bridge.xethub.hf.co/blob/1".into()
    ]));

    // 다른 호스트로는 넘어가지 않는다.
    web.redirect("cas-bridge", "https://evil.example/blob");
    let e = install::download(&web, model, &dir.0.join("x"), &mut |_| {}).unwrap_err();
    assert!(e.contains("허용되지 않은"), "{e}");
    // 넘어가기가 계속되면 멈춘다.
    web.redirect("cas-bridge", "/blob/2");
    web.redirect("blob/2", "https://cas-bridge.xethub.hf.co/blob/1");
    let e = install::download(&web, model, &dir.0.join("x"), &mut |_| {}).unwrap_err();
    assert!(e.contains("너무 많습니다"), "{e}");
}

#[test]
fn model_stamp_skips_rehash_until_file_changes() {
    let dir = TempDir::new("stamp");
    let f = files(&dir);
    let web = FakeWeb::default();
    serve(&web);
    install::install_model(&web, &f, &mut |_| {}).unwrap();
    let stamp = f.model_path().with_file_name("model-verification.json");
    let value: serde_json::Value = serde_json::from_slice(&std::fs::read(&stamp).unwrap()).unwrap();
    assert_eq!(value["sha256"], json!(f.catalog.model.sha256));
    f.verify_model().unwrap();
    // 같은 크기로 바꾸면(수정 시각이 바뀐다) 다시 해시해 걸린다.
    std::thread::sleep(Duration::from_millis(20));
    std::fs::write(f.model_path(), [b'X'; 27]).unwrap();
    assert!(f.verify_model().unwrap_err().contains("무결성"));
    std::fs::write(f.model_path(), b"short").unwrap();
    assert!(f.verify_model().unwrap_err().contains("크기"));
}

#[test]
fn recover_rolls_back_interrupted_swap() {
    let dir = TempDir::new("recover");
    let f = files(&dir);
    let web = FakeWeb::default();
    serve(&web);
    install::install_server(
        &web,
        &FakeHost::default(),
        &f,
        "vulkan",
        None,
        1,
        &mut |_| {},
    )
    .unwrap();
    // cpu로 바꾸던 중 꺼짐: 전 설치는 옮겨졌고 새 bin은 반쯤 들어갔다.
    let previous = dir.0.join("bin-previous-9");
    std::fs::rename(f.bin_dir(), &previous).unwrap();
    std::fs::create_dir_all(f.bin_dir()).unwrap();
    std::fs::write(f.bin_dir().join("llama-server.exe"), "half").unwrap();
    std::fs::create_dir_all(dir.0.join("bin-install-9")).unwrap();
    let journal = tw_core::scam_model::Journal {
        variant: "cpu".into(),
        had_previous: true,
        previous_variant: Some("vulkan".into()),
        staging_dir: dir.0.join("bin-install-9").to_string_lossy().into_owned(),
        previous_dir: previous.to_string_lossy().into_owned(),
        target_dir: f.bin_dir().to_string_lossy().into_owned(),
    };
    std::fs::write(dir.0.join(JOURNAL_FILE), journal.to_value().to_string()).unwrap();
    assert_eq!(install::recover(&f), Some("vulkan".into()));
    assert!(f.server_ready("vulkan"));
    let names: Vec<String> = std::fs::read_dir(&dir.0)
        .unwrap()
        .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
        .collect();
    assert_eq!(names, ["bin"]);
    // 기록이 없으면 아무것도 바꾸지 않는다.
    assert_eq!(install::recover(&f), None);
    assert!(f.server_ready("vulkan"));
}

fn ready_server(
    dir: &TempDir,
    web: Arc<FakeWeb>,
    host: Arc<FakeHost>,
    variant: &str,
) -> LlamaServer {
    let f = files(dir);
    serve(&web);
    install::install_server(&*web, &*host, &f, variant, None, 1, &mut |_| {}).unwrap();
    install::install_model(&*web, &f, &mut |_| {}).unwrap();
    LlamaServer::new(
        web,
        host,
        f,
        variant.into(),
        Duration::from_millis(1),
        Duration::from_millis(30),
    )
}

const SSE: &str = "data: {\"choices\":[{\"delta\":{\"content\":\"1. 판정: 정상\\n\"}}]}\n\ndata: {\"choices\":[{\"delta\":{\"content\":\"2. 이유: 없음\"}}]}\n\ndata: [DONE]\n\n";

#[test]
fn server_starts_on_demand_and_streams_answer() {
    let dir = TempDir::new("server");
    let web = Arc::new(FakeWeb::default());
    let host = Arc::new(FakeHost::default());
    let server = ready_server(&dir, web.clone(), host.clone(), "vulkan");
    assert!(server.ready());
    assert_eq!(
        server.status(),
        Default::default(),
        "판정 전에는 띄우지 않는다"
    );
    web.reply("/v1/chat/completions", 200, SSE);
    let mut tokens = Vec::new();
    let text = server
        .analyze("SYS", "USER", &mut |t| tokens.push(t.to_string()))
        .unwrap();
    assert_eq!(text, "1. 판정: 정상\n2. 이유: 없음");
    assert_eq!(tokens, ["1. 판정: 정상\n", "2. 이유: 없음"]);
    let spawned = host.spawned.lock().unwrap().clone();
    assert_eq!(spawned.len(), 1);
    assert_eq!(layers(&spawned[0]), "99");
    let status = server.status();
    assert!(status.running && status.ready && status.pid == Some(100));
    let sent = web.sent();
    let chat = sent
        .iter()
        .find(|s| s.url.ends_with("/v1/chat/completions"))
        .unwrap();
    assert_eq!(chat.method, "POST");
    assert!(chat.url.starts_with("http://127.0.0.1:18765/"));
    assert!(chat.body.contains("\"stream\":true") && chat.body.contains("USER"));

    // 두 번째 판정은 띄운 서버를 그대로 쓴다.
    server.analyze("SYS", "USER2", &mut |_| {}).unwrap();
    assert_eq!(host.spawned.lock().unwrap().len(), 1);
    // 서버가 꺼지면 다시 띄운다.
    server.stop();
    assert!(!server.status().running);
    server.analyze("SYS", "USER3", &mut |_| {}).unwrap();
    assert_eq!(host.spawned.lock().unwrap().len(), 2);

    web.reply("/v1/chat/completions", 500, "");
    assert!(
        server
            .analyze("S", "U", &mut |_| {})
            .unwrap_err()
            .contains("500")
    );
    web.reply("/v1/chat/completions", 200, "data: [DONE]\n");
    assert!(
        server
            .analyze("S", "U", &mut |_| {})
            .unwrap_err()
            .contains("비어")
    );
}

#[test]
fn gpu_failure_falls_back_to_cpu_and_cpu_variant_skips_gpu() {
    let dir = TempDir::new("fallback");
    let web = Arc::new(FakeWeb::default());
    let host = Arc::new(FakeHost {
        gpu_fails: true,
        ..Default::default()
    });
    let server = ready_server(&dir, web.clone(), host.clone(), "vulkan");
    web.reply("/v1/chat/completions", 200, SSE);
    server.analyze("S", "U", &mut |_| {}).unwrap();
    let spawned = host.spawned.lock().unwrap().clone();
    assert_eq!(
        spawned.iter().map(|a| layers(a)).collect::<Vec<_>>(),
        ["99", "0"]
    );

    let dir2 = TempDir::new("cpu");
    let host2 = Arc::new(FakeHost::default());
    let cpu = ready_server(&dir2, web.clone(), host2.clone(), "cpu");
    cpu.analyze("S", "U", &mut |_| {}).unwrap();
    let spawned = host2.spawned.lock().unwrap().clone();
    assert_eq!(spawned.iter().map(|a| layers(a)).collect::<Vec<_>>(), ["0"]);

    // 서버가 끝내 준비되지 않으면(건강 확인 실패) 끄고 실패를 알린다.
    let dir3 = TempDir::new("unhealthy");
    let web3 = Arc::new(FakeWeb::default());
    let host3 = Arc::new(FakeHost::default());
    let s3 = ready_server(&dir3, web3.clone(), host3.clone(), "cpu");
    web3.reply("/health", 503, "");
    assert!(
        s3.analyze("S", "U", &mut |_| {})
            .unwrap_err()
            .contains("준비되지")
    );
    assert!(
        host3
            .alive
            .lock()
            .unwrap()
            .iter()
            .all(|a| !a.load(Ordering::Relaxed))
    );
    assert!(!s3.status().running);
}

#[test]
fn tampered_files_block_start() {
    let dir = TempDir::new("tamper");
    let web = Arc::new(FakeWeb::default());
    let host = Arc::new(FakeHost::default());
    let server = ready_server(&dir, web.clone(), host.clone(), "vulkan");
    std::fs::write(server.files().bin_dir().join("ggml-vulkan.dll"), "XXXXX").unwrap();
    assert!(
        server
            .analyze("S", "U", &mut |_| {})
            .unwrap_err()
            .contains("무결성")
    );
    assert!(host.spawned.lock().unwrap().is_empty());
}

/// GPUI: 앱 전역으로 달고 받기·교체를 끝까지 돌린다.
pub(crate) fn setup_gpui(cx: &mut TestAppContext, dir: &Path, host: Arc<FakeHost>) -> Arc<FakeWeb> {
    let web = Arc::new(FakeWeb::default());
    serve(&web);
    let (w, d) = (web.clone(), dir.to_path_buf());
    cx.update(|cx| {
        cx.set_global(WebHandle(w as Arc<dyn Web>));
        super::init_with(
            AiFiles {
                data_dir: d,
                catalog: catalog(),
            },
            host,
            Duration::from_millis(1),
            Duration::from_millis(30),
            cx,
        );
    });
    web
}

/// 받기 작업이 끝날 때까지 시계를 돌린다.
pub(crate) fn finish_jobs(cx: &mut TestAppContext) {
    for _ in 0..20 {
        cx.run_until_parked();
        let busy = cx.update(|cx| ScamAi::try_global(cx).unwrap().read(cx).job.is_some());
        if !busy {
            return;
        }
        cx.executor().advance_clock(Duration::from_millis(300));
    }
    panic!("받기 작업이 끝나지 않았습니다");
}

#[gpui_kit::test]
fn download_and_replace_through_app(cx: &mut TestAppContext) {
    let dir = TempDir::new("gpui");
    let data = dir.0.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        DeviceSettings::init(&data, cx);
    });
    let host = Arc::new(FakeHost {
        gpus: vec!["Name".into(), "AMD Radeon RX 7800".into()],
        ..Default::default()
    });
    setup_gpui(cx, &data, host.clone());
    assert_eq!(
        cx.update(|cx| scam_board::ai_state(cx)),
        AiState::NotInstalled
    );
    let text = cx.update(|cx| ScamAi::try_global(cx).unwrap().read(cx).status_text());
    assert_eq!(text, "⬇️ 모델 및 llama-server 다운로드 필요");

    cx.update(super::start_download);
    finish_jobs(cx);
    let (info, notice) = cx.update(|cx| {
        let ai = ScamAi::try_global(cx).unwrap().read(cx);
        (ai.gpu_info.clone(), ai.notice.clone())
    });
    assert_eq!(
        info.as_deref(),
        Some("감지됨: AMD Radeon RX 7800 → ⚡ Vulkan GPU")
    );
    assert_eq!(
        notice,
        Some(("✅ 모델 및 llama-server 준비 완료".into(), true))
    );
    assert_eq!(cx.update(|cx| scam_board::ai_state(cx)), AiState::Ready);
    assert_eq!(
        cx.update(|cx| DeviceSettings::get(cx, GPU_VARIANT_KEY)),
        Some(json!("vulkan"))
    );

    // CPU 전용으로 교체
    cx.update(|cx| super::redownload_binary("none", cx));
    finish_jobs(cx);
    let notice = cx.update(|cx| {
        ScamAi::try_global(cx)
            .unwrap()
            .read(cx)
            .binary_notice
            .clone()
    });
    assert_eq!(notice, Some(("✅ 🖥 CPU 전용 교체 완료".into(), true)));
    assert_eq!(
        cx.update(|cx| DeviceSettings::get(cx, GPU_VARIANT_KEY)),
        Some(json!("cpu"))
    );
    assert_eq!(cx.update(|cx| scam_board::ai_state(cx)), AiState::Ready);
    assert_eq!(
        std::fs::read_to_string(data.join("bin/llama-server.exe")).unwrap(),
        "EXE-CPU"
    );
}
