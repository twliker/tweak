//! 1:1 대화 사기꾼 탐지 실행 (규칙은 [`tw_core::scam`], 창은 [`crate::features::scam_detector`]).
//!
//! - 1초마다 [`tick_at`]: 켜져 있으면 메신저 로그 폴더를 살펴 새로 생긴 `.html`마다 세션을 열고(창도 연다),
//!   세션 파일의 새 줄(EUC-KR)을 읽어 말을 쌓고, 분석할 때가 된 세션을 분석하고, 10분 말이 없는 세션은 분석 뒤 닫는다.
//!   꺼지면 모든 세션을 닫는다. 감시를 시작할 때 이미 있던 파일은 열지 않는다(기존 폴더 감시와 같다).
//! - 분석은 [`ScamAnalyzer`] 포트로 한다. AI가 꺼져 있거나(`scamLlmDisabled`) 준비되지 않았으면 건너뛰고, 테스트 세션은 가상 판정을 쓴다.
//!   판정이 위험·주의로 바뀌면 알림음(`scamAlertSound`, 음량 50)과 토스트로 알린다. 최근 결과 20개를 둔다.
//! - 원본 대화 파일은 읽기만 한다. 테스트 대화는 메신저 로그 폴더에 새 파일로 만든다.

use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gpui_kit::{App, AppContext as _, Entity, Global};
use serde_json::Value;
use tw_core::alert_toast::Request;
use tw_core::scam::{
    self, ALERT_VOLUME, AnalysisRecord, ENABLED_KEY, LLM_DISABLED_KEY, MAX_RESULTS, MSGER_PATH_KEY,
    Opened, Pushed, SOUND_KEY, Sessions, Verdict,
};
use tw_core::tools::eta_ranking::Index;
use tw_store::logfiles::ChatLogEncoding;

use crate::device_settings::DeviceSettings;

/// 대화를 판정하는 AI (llama-server는 다음 묶음). 뒤 스레드에서 부른다.
pub trait ScamAnalyzer: Send + Sync {
    /// 모델·서버가 준비됐나
    fn ready(&self) -> bool;
    /// 판정 글을 받는다. 받는 대로 조각을 `on_token`에 넘긴다(기존 `scam-analysis-token`).
    fn analyze(
        &self,
        system: &str,
        user: &str,
        on_token: &mut dyn FnMut(&str),
    ) -> Result<String, String>;
}

/// 아직 설치되지 않은 AI
pub struct NotInstalled;
impl ScamAnalyzer for NotInstalled {
    fn ready(&self) -> bool {
        false
    }
    fn analyze(&self, _: &str, _: &str, _: &mut dyn FnMut(&str)) -> Result<String, String> {
        Err("AI 모델이 설치되지 않았습니다.".into())
    }
}

pub struct ScamAnalyzerHandle(pub Arc<dyn ScamAnalyzer>);
impl Global for ScamAnalyzerHandle {}

fn analyzer(cx: &App) -> Arc<dyn ScamAnalyzer> {
    cx.try_global::<ScamAnalyzerHandle>().map_or_else(
        || Arc::new(NotInstalled) as Arc<dyn ScamAnalyzer>,
        |h| h.0.clone(),
    )
}

/// AI 분석 상태 (창의 안내 띠)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AiState {
    Disabled,
    NotInstalled,
    Ready,
}

#[derive(Default)]
struct Reader {
    offset: u64,
    partial: Vec<u8>,
}

#[derive(Default)]
pub struct ScamBoard {
    pub sessions: Sessions,
    /// 최근 결과 (새 것이 앞)
    pub results: VecDeque<AnalysisRecord>,
    /// 세션별 AI 판정 글 (받는 대로 흘려 보인다. 다음 분석을 시작하면 비운다)
    pub streams: HashMap<String, String>,
    /// 감시 중인 폴더
    pub watching: Option<PathBuf>,
    known: HashSet<String>,
    readers: HashMap<String, Reader>,
    tests: HashSet<String>,
    close_after: HashSet<String>,
    eta: Option<Index>,
}

pub struct ScamBoardHandle(pub Entity<ScamBoard>);
impl Global for ScamBoardHandle {}

impl ScamBoard {
    pub fn try_global(cx: &App) -> Option<Entity<ScamBoard>> {
        cx.try_global::<ScamBoardHandle>().map(|h| h.0.clone())
    }
}

/// 감시판을 만든다. `run`이면 1초 고리를 돌린다(테스트는 [`tick_at`]을 직접 부른다).
pub fn init(run: bool, cx: &mut App) {
    let board = cx.new(|_| ScamBoard::default());
    cx.set_global(ScamBoardHandle(board));
    if run {
        cx.spawn(async move |cx| {
            loop {
                cx.background_executor().timer(Duration::from_secs(1)).await;
                cx.update(|cx| tick_at(crate::recording::now_ms(), cx));
            }
        })
        .detach();
    }
}

fn device_bool(cx: &App, key: &str) -> bool {
    DeviceSettings::get(cx, key).and_then(|v| v.as_bool()) == Some(true)
}

pub fn enabled(cx: &App) -> bool {
    device_bool(cx, ENABLED_KEY)
}

pub fn ai_state(cx: &App) -> AiState {
    if device_bool(cx, LLM_DISABLED_KEY) {
        AiState::Disabled
    } else if analyzer(cx).ready() {
        AiState::Ready
    } else {
        AiState::NotInstalled
    }
}

/// 메신저 로그 폴더 (고른 폴더, 없으면 채팅 로그 폴더 옆 `MsgerLog`)
pub fn msger_log_dir(cx: &App) -> Option<PathBuf> {
    let values = DeviceSettings::values(cx);
    let chat = values
        .get("chatLogPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(crate::recording::DEFAULT_CHAT_LOG_DIR)
        .to_string();
    scam::msger_log_dir(
        values.get(MSGER_PATH_KEY).and_then(Value::as_str),
        Some(Path::new(&chat)),
    )
}

pub fn alert_sound(cx: &App) -> String {
    DeviceSettings::get(cx, SOUND_KEY)
        .and_then(|v| v.as_str().map(str::to_string))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| scam::DEFAULT_SOUND.into())
}

fn html_files(dir: &Path) -> Vec<String> {
    let mut files: Vec<String> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| {
            p.is_file()
                && p.extension()
                    .is_some_and(|e| e.eq_ignore_ascii_case("html"))
        })
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    files.sort();
    files
}

fn update<R>(cx: &mut App, f: impl FnOnce(&mut ScamBoard, &mut App) -> R) -> Option<R> {
    let board = ScamBoard::try_global(cx)?;
    let mut out = None;
    board.update(cx, |b, cx| {
        out = Some(f(b, cx));
        cx.notify();
    });
    out
}

/// 감시 한 번 (1초마다)
pub fn tick_at(now: i64, cx: &mut App) {
    let Some(board) = ScamBoard::try_global(cx) else {
        return;
    };
    if !enabled(cx) {
        if board.read(cx).watching.is_some() || !board.read(cx).sessions.active.is_empty() {
            stop(cx);
        }
        return;
    }
    // 폴더 감시 시작: 지금 있는 파일은 건너뛴다
    if board.read(cx).watching.is_none()
        && let Some(dir) = msger_log_dir(cx).filter(|d| d.is_dir())
    {
        board.update(cx, |b, _| {
            b.known.extend(html_files(&dir));
            b.watching = Some(dir);
        });
    }
    let fresh: Vec<String> = {
        let b = board.read(cx);
        b.watching
            .as_deref()
            .map(html_files)
            .unwrap_or_default()
            .into_iter()
            .filter(|f| !b.known.contains(f))
            .collect()
    };
    for f in fresh {
        let is_test = board.read(cx).tests.contains(&f);
        open_session(&f, is_test, now, cx);
    }
    let paths: Vec<String> = board
        .read(cx)
        .sessions
        .active
        .iter()
        .map(|s| s.path.clone())
        .collect();
    for path in &paths {
        read_new_lines(path, now, cx);
    }
    let mut due = Vec::new();
    board.update(cx, |b, cx| {
        for s in &mut b.sessions.active {
            if s.inactive(now) {
                due.push((s.path.clone(), true));
            } else if s.due(now) {
                due.push((s.path.clone(), false));
            }
        }
        cx.notify();
    });
    for (path, close) in due {
        analyze(&path, close, now, cx);
    }
}

/// 세션을 연다 (새 세션이면 창도 연다).
pub fn open_session(path: &str, is_test: bool, now: i64, cx: &mut App) {
    let opened = update(cx, |b, _| {
        b.known.insert(path.to_string());
        let opened = b.sessions.open(path, is_test, now);
        if opened == Opened::Started {
            b.readers.insert(path.to_string(), Reader::default());
        }
        opened
    });
    if opened == Some(Opened::Started) {
        eprintln!("[SCAM] 새 1:1 대화 감지: {}", scam::file_name(path));
        open_window(cx);
    }
}

/// 새 대화를 알아채면 창을 연다. 전체 창을 숨긴 동안은 열지 않는다 (기존 `openScamDetectorWindow`:
/// `areAllWindowsHidden()`이면 false — 자동 열기가 숨김을 풀면 안 된다).
fn open_window(cx: &mut App) {
    if crate::all_windows::hidden(cx) {
        return;
    }
    let id = crate::features::scam_detector::ID;
    let open = cx
        .try_global::<crate::window_registry::WindowRegistry>()
        .is_some_and(|r| r.is_open(id));
    if !open && let Err(e) = crate::window_registry::WindowRegistry::open_quietly(id, cx) {
        eprintln!("[SCAM] 사기꾼 탐지 창 자동 열기 실패: {e}");
    }
}

fn user_server(cx: &mut App) -> u32 {
    match crate::settings_source::source(cx).map(|s| s.current(cx)) {
        Some(Ok(Some(p))) => p
            .values
            .get("userServer")
            .and_then(Value::as_u64)
            .map_or(tw_core::tools::eta_ranking::DEFAULT_SERVER, |v| v as u32),
        _ => tw_core::tools::eta_ranking::DEFAULT_SERVER,
    }
}

fn eta_level(name: &str, cx: &mut App) -> Option<f64> {
    let server = user_server(cx);
    let missing = ScamBoard::try_global(cx).is_some_and(|b| b.read(cx).eta.is_none());
    if missing {
        let index = crate::features::eta_ranking::data(cx)
            .cached()
            .map(Index::new)
            .unwrap_or_default();
        update(cx, |b, _| b.eta = Some(index));
    }
    let board = ScamBoard::try_global(cx)?;
    let b = board.read(cx);
    b.eta
        .as_ref()?
        .search(server, name.trim())
        .into_iter()
        .find(|e| e.nickname == name.trim())
        .map(|e| e.level)
}

fn read_new_lines(path: &str, now: i64, cx: &mut App) {
    let Some(board) = ScamBoard::try_global(cx) else {
        return;
    };
    let offset = board.read(cx).readers.get(path).map_or(0, |r| r.offset);
    let Ok(bytes) = std::fs::read(path) else {
        return;
    };
    if bytes.len() as u64 <= offset {
        return;
    }
    let chunk = bytes[offset as usize..].to_vec();
    let lines: Vec<String> = board.update(cx, |b, _| {
        let reader = b.readers.entry(path.to_string()).or_default();
        reader.offset = bytes.len() as u64;
        reader.partial.extend_from_slice(&chunk);
        let mut lines = Vec::new();
        while let Some(i) = reader.partial.iter().position(|c| *c == b'\n') {
            let line: Vec<u8> = reader.partial.drain(..=i).collect();
            lines.push(ChatLogEncoding::EucKr.decode(&line[..line.len() - 1]));
        }
        lines
    });
    for line in lines {
        let Some(mut msg) = scam::parse_line(&line) else {
            continue;
        };
        if !msg.is_system && !msg.is_self {
            msg.eta_level = eta_level(&msg.sender, cx);
        }
        let pushed = update(cx, |b, _| {
            b.sessions.get_mut(path).map(|s| s.push(msg, now))
        });
        if pushed.flatten() == Some(Pushed::Ended) {
            eprintln!("[SCAM] 대화 종료 감지: {}", scam::file_name(path));
            analyze(path, true, now, cx);
            return;
        }
    }
}

enum Mode {
    Llm,
    Mock,
    Skip,
}

/// 세션을 분석한다. `close`면 분석이 끝난 뒤(분석하지 않으면 바로) 닫는다.
pub fn analyze(path: &str, close: bool, now: i64, cx: &mut App) {
    let ai = ai_state(cx);
    let Some(board) = ScamBoard::try_global(cx) else {
        return;
    };
    enum Step {
        Gone,
        Busy,
        Close,
        Done(Option<scam::Analysis>),
        Ask(String, usize),
    }
    let step = board.update(cx, |b, cx| {
        cx.notify();
        let Some(s) = b.sessions.get_mut(path) else {
            return Step::Gone;
        };
        if s.analyzing {
            if close {
                b.close_after.insert(path.to_string());
            }
            return Step::Busy;
        }
        if s.messages.is_empty() {
            return if close { Step::Close } else { Step::Busy };
        }
        let mode = match (ai, s.is_test) {
            (AiState::Ready, _) => Mode::Llm,
            (_, true) => Mode::Mock,
            _ => Mode::Skip,
        };
        match mode {
            Mode::Skip => {
                s.skip_analysis(now);
                if close { Step::Close } else { Step::Done(None) }
            }
            Mode::Mock => {
                s.begin_analysis(now);
                let analysis = scam::mock_analysis(&s.messages);
                let alert = s.finish(analysis.verdict);
                let verdict = alert.then(|| analysis.clone());
                b.results.push_front(AnalysisRecord {
                    path: path.to_string(),
                    analyzed_at: now,
                    analysis,
                });
                b.results.truncate(MAX_RESULTS);
                if close {
                    b.close_after.insert(path.to_string());
                }
                Step::Done(verdict)
            }
            Mode::Llm => {
                let saved = s.begin_analysis(now);
                b.streams.insert(path.to_string(), String::new());
                if close {
                    b.close_after.insert(path.to_string());
                }
                Step::Ask(scam::user_message(&s.messages), saved)
            }
        }
    });
    match step {
        Step::Gone | Step::Busy => {}
        Step::Close => close_session(path, now, cx),
        Step::Done(verdict) => {
            if let Some(a) = verdict {
                alert(&a, cx);
            }
            finish_close(path, now, cx);
        }
        Step::Ask(user, saved) => {
            eprintln!("[SCAM] 분석 시작: {}", scam::file_name(path));
            let ai = analyzer(cx);
            let path = path.to_string();
            let text = Arc::new(Mutex::new(String::new()));
            let done = Arc::new(AtomicBool::new(false));
            stream_to_board(path.clone(), text.clone(), done.clone(), cx);
            cx.spawn(async move |cx| {
                let sink = text.clone();
                let raw = cx
                    .background_spawn(async move {
                        ai.analyze(scam::SYSTEM_PROMPT, &user, &mut |token| {
                            if let Ok(mut t) = sink.lock() {
                                t.push_str(token);
                            }
                        })
                    })
                    .await;
                done.store(true, Ordering::Relaxed);
                let streamed = text.lock().map(|t| t.clone()).unwrap_or_default();
                cx.update(|cx| {
                    let now = crate::recording::now_ms();
                    let alert_verdict = update(cx, |b, _| {
                        if let Some(st) = b.streams.get_mut(&path) {
                            *st = streamed;
                        }
                        let s = b.sessions.get_mut(&path)?;
                        match raw {
                            Ok(raw) => {
                                let analysis = scam::parse_response(&raw);
                                let alert = s.finish(analysis.verdict);
                                let verdict = alert.then(|| analysis.clone());
                                b.results.push_front(AnalysisRecord {
                                    path: path.clone(),
                                    analyzed_at: now,
                                    analysis,
                                });
                                b.results.truncate(MAX_RESULTS);
                                verdict
                            }
                            Err(e) => {
                                eprintln!("[SCAM] 분석 실패: {e}");
                                s.analysis_failed(saved);
                                None
                            }
                        }
                    })
                    .flatten();
                    if let Some(a) = alert_verdict {
                        alert(&a, cx);
                    }
                    finish_close(&path, now, cx);
                });
            })
            .detach();
        }
    }
}

/// 받는 중인 판정 글을 조금씩 감시판에 옮긴다 (끝나면 멈춘다).
fn stream_to_board(path: String, text: Arc<Mutex<String>>, done: Arc<AtomicBool>, cx: &mut App) {
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor()
                .timer(Duration::from_millis(STREAM_FRAME_MS))
                .await;
            if done.load(Ordering::Relaxed) {
                break;
            }
            let now = text.lock().map(|t| t.clone()).unwrap_or_default();
            cx.update(|cx| {
                let Some(board) = ScamBoard::try_global(cx) else {
                    return;
                };
                board.update(cx, |b, cx| {
                    if let Some(st) = b.streams.get_mut(&path)
                        && *st != now
                    {
                        *st = now;
                        cx.notify();
                    }
                });
            });
        }
    })
    .detach();
}

/// 흘려 보이는 글을 옮기는 간격
const STREAM_FRAME_MS: u64 = 60;

fn finish_close(path: &str, now: i64, cx: &mut App) {
    let pending = update(cx, |b, _| b.close_after.remove(path)).unwrap_or(false);
    if pending {
        close_session(path, now, cx);
    }
}

/// 기존 `sendAlert`: 소리와 이름표 카드, 그리고 `scam-alert` 판정 카드(이유·참고용 안내)를 띄운다.
fn alert(analysis: &scam::Analysis, cx: &mut App) {
    let sound = alert_sound(cx);
    crate::alert_sound::play(&sound, ALERT_VOLUME, cx);
    crate::alert_toast::show(Request::message(analysis.verdict.alert_label()), cx);
    crate::alert_toast::show(
        Request::scam(
            analysis.verdict == Verdict::Scam,
            &analysis.reason,
            &analysis.detected_types,
        ),
        cx,
    );
}

/// 세션을 닫는다 (대기열이면 빼기만). 자리가 나면 대기 세션을 연다.
pub fn close_session(path: &str, now: i64, cx: &mut App) {
    let next = update(cx, |b, _| {
        b.readers.remove(path);
        b.streams.remove(path);
        b.tests.remove(path);
        b.close_after.remove(path);
        let next = b.sessions.close(path, |p| Path::new(p).is_file(), now);
        if let Some(n) = &next {
            b.readers.insert(n.clone(), Reader::default());
        }
        next
    })
    .flatten();
    eprintln!("[SCAM] 세션 종료: {}", scam::file_name(path));
    if let Some(n) = next {
        eprintln!("[SCAM] 대기열에서 세션 시작: {}", scam::file_name(&n));
    }
}

/// 감시를 멈추고 세션을 모두 닫는다.
pub fn stop(cx: &mut App) {
    update(cx, |b, _| {
        let results = std::mem::take(&mut b.results);
        *b = ScamBoard {
            results,
            ..Default::default()
        };
    });
}

/// 폴더를 바꾼 뒤: 다음 확인에서 새 폴더를 감시한다(세션은 그대로).
pub fn folder_changed(cx: &mut App) {
    update(cx, |b, _| {
        b.watching = None;
    });
}

pub fn clear_results(cx: &mut App) {
    update(cx, |b, _| b.results.clear());
}

/// 테스트 대화 파일을 만들고 세션을 연다 (기존 `injectTestSession`).
pub fn inject_test(scenario: &str, now: i64, cx: &mut App) -> Result<(), String> {
    let dir = msger_log_dir(cx)
        .ok_or("MsgerLog 경로를 알 수 없습니다. ChatLog 경로를 먼저 설정해주세요.")?;
    std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    let t = tw_core::local_time::to_local(crate::recording::local(), now);
    let name = scam::test_file_name(
        t.year as i32,
        t.month as u32,
        t.day as u32,
        t.hour as u32,
        t.minute as u32,
        t.second as u32,
        now.rem_euclid(1000) as u32,
    );
    let path = dir.join(name);
    let text = scam::test_lines(scenario, t.hour as u32, t.minute as u32).join("\n") + "\n";
    let (bytes, _, _) = encoding_rs::EUC_KR.encode(&text);
    std::fs::write(&path, &bytes).map_err(|e| e.to_string())?;
    let path = path.to_string_lossy().into_owned();
    update(cx, |b, _| {
        b.tests.insert(path.clone());
    });
    open_session(&path, true, now, cx);
    Ok(())
}
