//! llama-server 실행과 판정 요청 (기존 `scam/serverManager.ts`). [`crate::scam_board::ScamAnalyzer`] 구현.
//!
//! - 처음 판정할 때 띄운다: 설치 파일 해시를 한 번 확인하고, 모델을 확인한 뒤 `127.0.0.1:18765`에서 듣게 한다.
//!   `/health`를 1초마다 60초까지 물어 준비를 기다린다. GPU 종류가 실패하면 CPU(GPU 층 0)로 다시 띄운다.
//! - 판정은 한 번에 하나씩(줄 세우기) 보내고, SSE 응답 조각을 이어 붙인다. 제한 시간 120초.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use tw_core::scam_model::{self, SseParser};

use super::install::AiFiles;
use super::{AiHost, ServerProcess};
use crate::scam_board::ScamAnalyzer;
use crate::web::Web;

/// 서버 상태 (창 표시)
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ServerStatus {
    pub running: bool,
    pub ready: bool,
    pub pid: Option<u32>,
}

#[derive(Default)]
struct State {
    process: Option<Box<dyn ServerProcess>>,
    ready: bool,
    verified: Option<String>,
}

pub struct LlamaServer {
    web: Arc<dyn Web>,
    host: Arc<dyn AiHost>,
    files: AiFiles,
    variant: Mutex<String>,
    /// 모델·서버 파일이 갖춰졌나 (창이 그릴 때마다 디스크를 보지 않게 [`Self::refresh`]로 정한다)
    installed: AtomicBool,
    state: Mutex<State>,
    queue: Mutex<()>,
    poll: Duration,
    health_timeout: Duration,
}

impl LlamaServer {
    pub fn new(
        web: Arc<dyn Web>,
        host: Arc<dyn AiHost>,
        files: AiFiles,
        variant: String,
        poll: Duration,
        health_timeout: Duration,
    ) -> Self {
        let server = Self {
            web,
            host,
            files,
            variant: Mutex::new(variant),
            installed: AtomicBool::new(false),
            state: Mutex::default(),
            queue: Mutex::new(()),
            poll,
            health_timeout,
        };
        server.refresh();
        server
    }

    pub fn files(&self) -> &AiFiles {
        &self.files
    }

    pub fn variant(&self) -> String {
        self.variant.lock().unwrap().clone()
    }

    pub fn set_variant(&self, variant: &str) {
        *self.variant.lock().unwrap() = variant.to_string();
        self.refresh();
    }

    /// 설치 상태를 다시 본다.
    pub fn refresh(&self) {
        let ok = self.files.model_plausible() && self.files.server_ready(&self.variant());
        self.installed.store(ok, Ordering::Relaxed);
    }

    pub fn status(&self) -> ServerStatus {
        let mut s = self.state.lock().unwrap();
        let ready = s.ready;
        match s.process.as_mut() {
            Some(p) => {
                if p.alive() {
                    ServerStatus {
                        running: true,
                        ready,
                        pid: Some(p.pid()),
                    }
                } else {
                    ServerStatus::default()
                }
            }
            None => ServerStatus::default(),
        }
    }

    /// 서버를 끝낸다 (파일을 바꾸기 전, 앱을 끝낼 때).
    pub fn stop(&self) {
        let mut s = self.state.lock().unwrap();
        if let Some(mut p) = s.process.take() {
            p.kill();
            eprintln!("[SCAM] llama-server 종료");
        }
        s.ready = false;
    }

    fn healthy(&self) -> bool {
        self.web
            .get(&scam_model::health_url(), &[])
            .is_ok_and(|r| r.ok())
    }

    fn launch(&self, s: &mut State, layers: u32) -> Result<(), String> {
        let model = self.files.model_path().to_string_lossy().into_owned();
        let args = scam_model::server_args(&model, layers);
        let process = self.host.spawn(&self.files.server_exe(), &args)?;
        eprintln!(
            "[SCAM] llama-server 시작 (PID {}, GPU 층 {layers})",
            process.pid()
        );
        s.process = Some(process);
        let started = Instant::now();
        loop {
            let alive = s.process.as_mut().is_some_and(|p| p.alive());
            if !alive {
                break;
            }
            if self.healthy() {
                s.ready = true;
                return Ok(());
            }
            if started.elapsed() >= self.health_timeout {
                break;
            }
            std::thread::sleep(self.poll);
        }
        if let Some(mut p) = s.process.take() {
            p.kill();
        }
        Err("llama-server가 준비되지 않았습니다.".into())
    }

    fn ensure_started(&self) -> Result<(), String> {
        let mut s = self.state.lock().unwrap();
        if s.ready && s.process.as_mut().is_some_and(|p| p.alive()) {
            return Ok(());
        }
        s.ready = false;
        if let Some(mut p) = s.process.take() {
            p.kill();
        }
        let variant = self.variant();
        if s.verified.as_deref() != Some(variant.as_str()) {
            self.files.verify_server(&variant)?;
            self.files.verify_model()?;
            s.verified = Some(variant.clone());
        }
        if variant != "cpu" {
            match self.launch(&mut s, 99) {
                Ok(()) => return Ok(()),
                Err(e) => eprintln!("[SCAM] GPU 실행 실패, CPU로 다시 시작: {e}"),
            }
        }
        self.launch(&mut s, 0)
    }
}

impl ScamAnalyzer for LlamaServer {
    fn ready(&self) -> bool {
        self.installed.load(Ordering::Relaxed)
    }

    fn analyze(
        &self,
        system: &str,
        user: &str,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<String, String> {
        let _turn = self.queue.lock().unwrap();
        self.ensure_started()?;
        let body = scam_model::chat_body(system, user);
        let mut parser = SseParser::default();
        let mut text = String::new();
        let head = self.web.stream(
            "POST",
            &scam_model::chat_url(),
            &[("Content-Type", "application/json")],
            Some(body.as_bytes()),
            scam_model::LLM_TIMEOUT_MS,
            &mut |chunk| {
                for token in parser.push(chunk) {
                    on_token(&token);
                    text.push_str(&token);
                }
                true
            },
        );
        let head = match head {
            Ok(h) => h,
            Err(e) => {
                // 연결이 끊겼으면 다음 판정 때 다시 띄운다.
                self.state.lock().unwrap().ready = false;
                return Err(e);
            }
        };
        if !(200..300).contains(&head.status) {
            return Err(format!("llama-server 응답 오류: HTTP {}", head.status));
        }
        if text.trim().is_empty() {
            return Err("llama-server 응답이 비어 있습니다.".into());
        }
        Ok(text)
    }
}
