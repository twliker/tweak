//! 과거 로그 동기화 실행 (기존 `syncWeeklyChatLogs`·`runProfileAwareSync`·`stopHistoricalChatLogSync`와 설정 창의 `triggerManualSync`).
//!
//! 기능 계약
//! - 한 번에 하나만 돈다. 앱을 끄는 중이면 시작하지 않고, 끄기 시작하면 다음 묶음부터 저장하지 않고 멈춘다.
//! - 지금 프로필로 복원 잠금을 잡고(그동안 프로필 전환·삭제를 막는다) 끝나면 성공·실패와 관계없이 푼다.
//!   잠금 동안 받은 원래 세션의 자동 기록은 끝날 때 재생한다.
//! - 파일 검사와 로그 분석은 백그라운드 스레드에서 하고, 묶음 저장·체크리스트 반영은 메인 스레드에서 확정한 뒤 다음 묶음으로 간다.
//! - 진행 문구와 결과 문구는 기존 설정 창과 같다.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use gpui_kit::{App, AsyncApp, BorrowAppContext, Global, Task};
use serde_json::Value;
use tw_store::chatlog::manager::PauseToken;
use tw_store::history_sync::analyzer::{
    AnalyzeInput, AnalyzerSink, Batch, FailedFile, Phase, Progress, WorkerTarget, analyze,
};
use tw_store::history_sync::model::Inspection;
use tw_store::history_sync::restore::{RestoreOwner, STORE_CHANGED};
use tw_store::history_sync::run::{
    InspectJob, LiveHandoff, Prepared, Report, SyncInput, SyncRun, inspect_files,
};
use tw_store::live_chat::LiveChat;
use tw_store::logfiles::ChatLogEncoding;
use tw_store::profiles::parser_events::ParsedEventReplay;
use tw_store::profiles::service::ProfileService;

use crate::device_settings::DeviceSettings;
use crate::recording::{self, RecordingModel};

/// 묶음 저장 확인을 기다리는 시간 (기존 워커 ACK 30초)
const ACK_TIMEOUT: Duration = Duration::from_secs(30);
const POLL: Duration = Duration::from_millis(16);

/// 설정 창이 보는 동기화 상태.
#[derive(Default)]
pub struct HistorySync {
    pub running: bool,
    /// 상태 상자 문구 (없으면 상자를 숨긴다)
    pub text: Option<String>,
    stopping: Arc<AtomicBool>,
    task: Option<Task<()>>,
}
impl Global for HistorySync {}

fn state(cx: &mut App) -> &mut HistorySync {
    if !cx.has_global::<HistorySync>() {
        cx.set_global(HistorySync::default());
    }
    cx.global_mut::<HistorySync>()
}

pub fn running(cx: &App) -> bool {
    cx.try_global::<HistorySync>().is_some_and(|s| s.running)
}

pub fn status_text(cx: &App) -> Option<String> {
    cx.try_global::<HistorySync>().and_then(|s| s.text.clone())
}

fn set_text(text: String, cx: &mut App) {
    cx.update_global::<HistorySync, _>(|s, _| s.text = Some(text));
}

/// 앱 종료: 시작하지 않고, 도는 중이면 다음 묶음부터 멈춘다 (기존 `stopHistoricalChatLogSync`).
pub fn shutdown(cx: &mut App) {
    state(cx).stopping.store(true, Ordering::SeqCst);
}

/// 진행 문구 (기존 `renderManualChatLogSyncProgress`).
pub fn progress_text(info: &Progress) -> String {
    let names: Vec<&str> = info
        .failed_files
        .iter()
        .map(|f| f.file_name.as_str())
        .collect();
    let failed = if names.is_empty() {
        String::new()
    } else {
        format!(" · 읽기 실패: {}", names.join(", "))
    };
    match info.phase {
        Phase::Preparing => format!(
            "파일 확인 중 {}/{} ({}%){failed}",
            info.current_file_index, info.total_files, info.percent
        ),
        Phase::CatchingUp => {
            format!("동기화 중 새로 들어온 오늘 로그까지 반영하고 있습니다...{failed}")
        }
        Phase::Finalizing => format!("분석 결과를 정리하고 있습니다...{failed}"),
        Phase::Analyzing => format!(
            "로그 분석 중 {}/{} · {} ({}%){failed}",
            info.current_file_index, info.total_files, info.current_file, info.percent
        ),
    }
}

/// `toLocaleString()`
fn locale(n: f64) -> String {
    if n.fract() == 0.0 && n.abs() < 9.0e15 {
        tw_core::loot_record::group_thousands(n as i64)
    } else {
        format!("{n}")
    }
}

/// 결과 문구 (기존 `triggerManualSync`의 완료 처리).
pub fn result_text(res: &Report, reanalyze: bool) -> String {
    if !res.success {
        return format!(
            "복원하지 못했습니다: {}",
            res.error.as_deref().unwrap_or("로그 파일 없음")
        );
    }
    let names: Vec<&str> = res
        .failed_files
        .iter()
        .map(|f| f.file_name.as_str())
        .collect();
    let target = if res.profile_name.is_empty() {
        String::new()
    } else {
        format!(" · {}", res.profile_name)
    };
    let prefix = if res.partial {
        format!("⚠️ 일부 복원 완료 (실패: {})", names.join(", "))
    } else {
        format!("✅ 과거 로그 복원 완료!{target}")
    };
    let today = if res.today_rebuild_deferred {
        " · 오늘 로그는 분석 중 새 기록이 생겨 기존 기록을 보존하며 병합했습니다."
    } else if res.today_catch_up_processed {
        " · 동기화 중 새로 들어온 오늘 로그까지 반영했습니다."
    } else {
        ""
    };
    let rebuilt = if reanalyze {
        " · 완료된 로그도 다시 분석했습니다."
    } else {
        ""
    };
    let deferred = if res.automatic_record_rebuild_deferred_files.is_empty() {
        String::new()
    } else {
        format!(
            " · 파일 변경으로 기존 기록 보존: {}",
            res.automatic_record_rebuild_deferred_files.join(", ")
        )
    };
    let mut text = format!(
        "{prefix}{rebuilt}{today}{deferred} (파일 {}/{}개 | 반영 결과: 득템 {}건, 숙제 일지 {}건, 현재 주기 체크 {}종, 외치기 {}건, SEED {}건, 엘소 {}P, 정수 {}개 | 총 검출: 득템 {}건, 현재 주기 숙제 {}종, 외치기 {}건, SEED {}건, 엘소 {}P, 정수 {}개)",
        res.total_files - res.failed_files.len(),
        res.total_files,
        res.loots_added,
        res.homework_logs_detected.unwrap_or(0),
        res.homework_updated,
        res.shouts_added,
        res.seeds_added,
        locale(res.elso_points_added as f64),
        res.essences_added,
        res.loots_detected,
        res.homework_detected,
        res.shouts_detected,
        res.seeds_detected,
        locale(res.elso_points_detected),
        res.essences_detected,
    );
    if res.automatic_records_rebuilt_dates > 0 {
        text += &format!(
            " · 누락된 자동 기록을 {}일에서 복구했습니다.",
            res.automatic_records_rebuilt_dates
        );
    }
    if res.activity_records_held > 0 {
        text += &format!(
            " · 출처를 확인할 수 없는 자동 기록 {}건은 기존 합계를 유지했습니다.",
            res.activity_records_held
        );
    }
    if let Some(w) = &res.pending_replay_warning {
        text += &format!(" · {w}");
    }
    text
}

/// 실시간 감시 넘겨받기.
struct EngineLive<'a> {
    service: &'a mut ProfileService<'static>,
    live: &'a LiveChat<'static>,
    token: &'a mut Option<PauseToken>,
}

impl LiveHandoff for EngineLive<'_> {
    fn pause(
        &mut self,
        today_file: &std::path::Path,
    ) -> Result<Option<(u64, ChatLogEncoding)>, String> {
        let token = self
            .live
            .with_env(self.service, |m, env, ids| {
                m.pause_for_historical_sync(env, ids, today_file, true)
            })
            .map_err(|e| e.to_string())?;
        let out = token.as_ref().map(|t| (t.resume_offset, t.encoding));
        *self.token = token;
        Ok(out)
    }

    fn resume(&mut self, start_offset: u64, encoding: ChatLogEncoding) -> Result<u64, String> {
        let token = self
            .token
            .clone()
            .ok_or_else(|| "실시간 채팅 로그 동기화 대기 토큰이 유효하지 않습니다.".to_string())?;
        self.live
            .with_env(self.service, |m, env, ids| {
                m.resume_after_historical_sync(env, ids, &token, start_offset, encoding)
            })
            .map(|c| c.processed_bytes)
            .map_err(|e| e.to_string())
    }

    fn restart(&mut self) {
        if let Some(token) = self.token.clone() {
            let r = self.live.with_env(self.service, |m, env, ids| {
                m.resume_after_local_restore(env, ids, &token)
            });
            if let Err(e) = r {
                eprintln!("[동기화] 실시간 감시를 다시 시작하지 못했습니다: {e}");
            }
        }
    }
}

/// 분석 스레드가 보내는 것.
enum Msg {
    Progress(Progress),
    Inspected(Vec<Result<Inspection, String>>),
    Batch(Box<Batch>, mpsc::Sender<Result<(), String>>),
    Done(Result<Vec<FailedFile>, String>),
}

struct ChannelSink {
    tx: mpsc::Sender<Msg>,
}

impl AnalyzerSink for ChannelSink {
    fn progress(&mut self, progress: Progress) {
        let _ = self.tx.send(Msg::Progress(progress));
    }

    fn batch(&mut self, batch: Batch) -> Result<(), String> {
        let id = batch.batch_id.clone();
        let (ack, wait) = mpsc::channel();
        self.tx
            .send(Msg::Batch(Box::new(batch), ack))
            .map_err(|_| "메인 프로세스가 채팅 로그 배치를 거부했습니다.".to_string())?;
        match wait.recv_timeout(ACK_TIMEOUT) {
            Ok(r) => r,
            Err(_) => Err(format!("채팅 로그 배치 ACK 시간 초과: {id}")),
        }
    }
}

/// 복원 중에 함께 들고 다니는 것.
struct Job {
    run: Box<SyncRun<'static>>,
    lease: tw_store::profiles::service::HistoricalRestore,
    token: Option<PauseToken>,
}

/// 받을 것이 올 때까지 기다린다. 보내는 쪽이 끝났으면 `None`.
async fn recv(rx: &mpsc::Receiver<Msg>, cx: &mut AsyncApp) -> Option<Msg> {
    loop {
        match rx.try_recv() {
            Ok(m) => return Some(m),
            Err(mpsc::TryRecvError::Empty) => cx.background_executor().timer(POLL).await,
            Err(mpsc::TryRecvError::Disconnected) => return None,
        }
    }
}

/// 진행률을 상태 문구로 (기존 `chat-log-sync-progress`).
fn show_progress(p: &Progress, cx: &mut App) {
    set_text(progress_text(p), cx);
}

/// 동기화를 시작한다 (설정 창 단추). `reanalyze`는 완료한 파일도 다시 분석한다.
pub fn start(reanalyze: bool, cx: &mut App) {
    if state(cx).running {
        return;
    }
    let stopping = state(cx).stopping.clone();
    let initial = if reanalyze {
        "완료된 파일을 포함해 채팅 로그 전체를 확인하고 있습니다..."
    } else {
        "모험일지 보관 기간 안의 채팅 로그 파일을 확인하고 있습니다..."
    };
    cx.update_global::<HistorySync, _>(|s, _| {
        s.running = true;
        s.text = Some(initial.into());
    });
    let task = cx.spawn(async move |cx| {
        let report = drive(reanalyze, stopping, cx).await;
        cx.update(|cx| {
            let text = match report {
                Ok(r) => result_text(&r, reanalyze),
                Err(e) => format!("복원하지 못했습니다: Error: {e}"),
            };
            cx.update_global::<HistorySync, _>(|s, _| {
                s.running = false;
                s.text = Some(text);
                s.task = None;
            });
            // 일지·외치기 창을 다시 읽게 한다 (기존 `diary-updated`·`shout-history-updated`).
            RecordingModel::global(cx).update(cx, |m, cx| {
                m.today.dirty = true;
                m.diary_revision += 1;
                m.shout_revision += 1;
                cx.notify();
            });
            crate::checklist_source::notify_changed(cx);
        });
    });
    state(cx).task = Some(task);
}

/// 동기화 한 번 (기존 `runProfileAwareSync`).
async fn drive(
    reanalyze: bool,
    stopping: Arc<AtomicBool>,
    cx: &mut AsyncApp,
) -> Result<Report, String> {
    if stopping.load(Ordering::SeqCst) {
        return Err("앱을 종료하고 있어 과거 로그를 복원하지 않았습니다.".into());
    }
    let stop = stopping.clone();
    let is_stopping = move || stop.load(Ordering::SeqCst);
    // 시작: 잠금을 잡고 대상을 고른다.
    let begun = cx.update(|cx| begin(reanalyze, &is_stopping, cx));
    let (mut job, jobs) = match begun? {
        Begun::Done(report) => return Ok(report),
        Begun::Inspect(job, jobs) => (job, jobs),
    };
    let outcome = analyze_all(&mut job, jobs, &is_stopping, cx).await;
    // 끝: 남은 감시를 잇고 잠금을 푼다.
    cx.update(|cx| finish(job, outcome, &is_stopping, cx))
}

// 한 번의 동기화에 한 번 만드는 값이라 크기 차이는 문제 되지 않는다.
#[allow(clippy::large_enum_variant)]
enum Begun {
    Done(Report),
    Inspect(Box<Job>, Vec<InspectJob>),
}

fn begin(reanalyze: bool, stopping: &dyn Fn() -> bool, cx: &mut App) -> Result<Begun, String> {
    let expected = RecordingModel::global(cx).read(cx).active.clone();
    let device = DeviceSettings::values(cx);
    let chat_log_dir = device
        .get("chatLogPath")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .map(std::path::PathBuf::from);
    let keep_days = device
        .get("diaryKeepDays")
        .and_then(Value::as_f64)
        .unwrap_or(180.0);
    recording::with_engine(cx, |engine| -> Result<Begun, String> {
        let store = engine.store;
        let owner = RestoreOwner::open(store).map_err(|e| e.to_string())?;
        let (service, live, _) = engine.history_parts();
        let lease = service.begin_historical_restore(expected.as_deref())?;
        let profile = lease.profile_id.clone();
        let owner = owner.bind(&profile, lease.session_id.as_deref());
        let mut token = None;
        let input = (|| -> Result<SyncInput, String> {
            let projection = store.projection(&profile).map_err(|e| e.to_string())?;
            let name = store
                .list(false)
                .map_err(|e| e.to_string())?
                .into_iter()
                .find(|p| p.id == profile)
                .map(|p| p.name)
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "기본 프로필".into());
            Ok(SyncInput {
                chat_log_dir: chat_log_dir.clone(),
                diary_keep_days: keep_days,
                loot_keywords: projection
                    .values
                    .get("lootKeywords")
                    .cloned()
                    .unwrap_or(Value::Null),
                homework_items: projection.homework,
                profile_name: name,
                reanalyze,
                now_ms: recording::now_ms(),
            })
        })();
        let begun = input.and_then(|input| {
            let name = input.profile_name.clone();
            let mut handoff = EngineLive {
                service,
                live,
                token: &mut token,
            };
            SyncRun::begin(owner, recording::local(), input, &mut handoff, stopping)
                .map(|p| (p, name))
        });
        match begun {
            Ok((Prepared::Done(mut report), name)) => {
                let warning = finish_lease(engine, &lease);
                report.profile_id = profile;
                report.profile_name = name;
                report.pending_replay_warning = warning;
                Ok(Begun::Done(report))
            }
            Ok((Prepared::Inspect(run, jobs), _)) => {
                Ok(Begun::Inspect(Box::new(Job { run, lease, token }), jobs))
            }
            Err(e) => {
                finish_lease(engine, &lease);
                Err(e)
            }
        }
    })
    .unwrap_or_else(|| Err("기록 엔진이 준비되지 않았습니다.".into()))
}

/// 복원 잠금을 푼다 (기존 `finish`). 대상 저장소가 그대로면 대기 기록을 재생한다.
fn finish_lease(
    engine: &mut recording::Engine,
    lease: &tw_store::profiles::service::HistoricalRestore,
) -> Option<String> {
    let consumers = engine.rec.consumers.clone();
    let mut replay = ParsedEventReplay {
        consumers: &*consumers,
        local: recording::local(),
    };
    let (service, _, _) = engine.history_parts();
    let valid = service
        .status()
        .is_ok_and(|s| s.active_profile_id == lease.profile_id);
    service.finish_historical_restore(lease, &mut replay, valid)
}

/// 파일 검사와 분석 (백그라운드 스레드), 묶음 저장 (메인 스레드).
async fn analyze_all(
    job: &mut Job,
    jobs: Vec<InspectJob>,
    stopping: &(dyn Fn() -> bool + 'static),
    cx: &mut AsyncApp,
) -> Result<Vec<FailedFile>, String> {
    // 1. 파일 검사
    let (tx, rx) = mpsc::channel();
    let stop_flag = cx.update(|cx| state(cx).stopping.clone());
    {
        let stop_flag = stop_flag.clone();
        let tx = tx.clone();
        std::thread::spawn(move || {
            let stop = || stop_flag.load(Ordering::SeqCst);
            let mut wait = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
            let mut progress = |p: Progress| {
                let _ = tx.send(Msg::Progress(p));
            };
            let out = inspect_files(&jobs, &stop, &mut wait, &mut progress);
            let _ = tx.send(Msg::Inspected(out));
        });
    }
    drop(tx);
    let inspected = loop {
        match recv(&rx, cx).await {
            Some(Msg::Progress(p)) => cx.update(|cx| show_progress(&p, cx)),
            Some(Msg::Inspected(r)) => break r,
            Some(_) => {}
            None => return Err("파일 확인이 끝나지 않았습니다.".into()),
        }
    };
    let run = &mut job.run;
    cx.update(|cx| run.accept(inspected, stopping, &mut |p| show_progress(&p, cx)))?;
    // 2. 분석
    let targets: Vec<WorkerTarget> = run.targets.clone();
    let keywords = run.loot_keywords.clone();
    let homework = run.homework.clone();
    let (tx, rx) = mpsc::channel();
    let job_id = format!("{}-{}", recording::now_ms(), std::process::id());
    std::thread::spawn(move || {
        let mut sink = ChannelSink { tx: tx.clone() };
        let mut wait = |ms: u64| std::thread::sleep(Duration::from_millis(ms));
        let result = analyze(
            AnalyzeInput {
                job_id: &job_id,
                targets: &targets,
                loot_keywords: &keywords,
                homework: &homework,
                local: recording::local(),
                now_ms: recording::now_ms(),
                wait: &mut wait,
            },
            &mut sink,
        );
        let _ = tx.send(Msg::Done(result));
    });
    loop {
        match recv(&rx, cx).await {
            Some(Msg::Progress(p)) => cx.update(|cx| show_progress(&job.run.with_preflight(p), cx)),
            Some(Msg::Batch(batch, ack)) => {
                let token = &mut job.token;
                let run = &mut job.run;
                let result = cx.update(|cx| {
                    let stop = stopping();
                    let mut shown = Vec::new();
                    let r = recording::with_engine(cx, |engine| {
                        let (service, live, _) = engine.history_parts();
                        let mut handoff = EngineLive {
                            service,
                            live,
                            token,
                        };
                        run.commit(*batch, &mut handoff, stop, recording::now_ms(), &mut |p| {
                            shown.push(p)
                        })
                    })
                    .unwrap_or_else(|| Err(STORE_CHANGED.into()));
                    for p in shown {
                        show_progress(&p, cx);
                    }
                    r
                });
                let failed = result.is_err();
                let _ = ack.send(result.clone());
                if failed {
                    // 기존처럼 첫 저장 실패에서 전체를 멈춘다.
                    return Err(result.unwrap_err());
                }
            }
            Some(Msg::Done(result)) => return result,
            Some(Msg::Inspected(_)) => {}
            None => return Err("Worker stopped".into()),
        }
    }
}

/// 마무리 (기존 워커 완료 뒤와 `finally`).
fn finish(
    job: Box<Job>,
    outcome: Result<Vec<FailedFile>, String>,
    stopping: &dyn Fn() -> bool,
    cx: &mut App,
) -> Result<Report, String> {
    let Job {
        run,
        lease,
        mut token,
        ..
    } = *job;
    let profile = run.profile_id().to_string();
    let mut shown = Vec::new();
    let result = recording::with_engine(cx, |engine| {
        let (service, live, checklist) = engine.history_parts();
        let mut handoff = EngineLive {
            service,
            live,
            token: &mut token,
        };
        let report = run.finish(outcome, checklist, &mut handoff, stopping, &mut |p| {
            shown.push(p)
        });
        let warning = finish_lease(engine, &lease);
        report.map(|mut r| {
            r.profile_id = profile.clone();
            r.profile_name = engine
                .store
                .list(false)
                .ok()
                .and_then(|l| l.into_iter().find(|p| p.id == profile))
                .map(|p| p.name)
                .filter(|n| !n.is_empty())
                .unwrap_or_else(|| "기본 프로필".into());
            r.pending_replay_warning = warning;
            r
        })
    })
    .unwrap_or_else(|| Err("기록 엔진이 준비되지 않았습니다.".into()));
    for p in shown {
        show_progress(&p, cx);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::{Phase, Progress, Report, progress_text, result_text};
    use tw_store::history_sync::analyzer::FailedFile;

    #[test]
    fn progress_texts() {
        let mut p = Progress {
            current_file: "TWChatLog_2026_12_01.html".into(),
            current_file_index: 2,
            total_files: 5,
            percent: 40,
            phase: Phase::Analyzing,
            ..Default::default()
        };
        assert_eq!(
            progress_text(&p),
            "로그 분석 중 2/5 · TWChatLog_2026_12_01.html (40%)"
        );
        p.phase = Phase::Preparing;
        p.failed_files = vec![FailedFile {
            file_name: "a.html".into(),
            date: "2026-12-01".into(),
            error: "x".into(),
        }];
        assert_eq!(
            progress_text(&p),
            "파일 확인 중 2/5 (40%) · 읽기 실패: a.html"
        );
        p.phase = Phase::CatchingUp;
        assert_eq!(
            progress_text(&p),
            "동기화 중 새로 들어온 오늘 로그까지 반영하고 있습니다... · 읽기 실패: a.html"
        );
    }

    #[test]
    fn result_texts() {
        let r = Report {
            success: true,
            profile_name: "나".into(),
            total_files: 3,
            loots_added: 2,
            homework_logs_detected: Some(1),
            elso_points_added: 12_000,
            elso_points_detected: 12_000.0,
            activity_records_held: 1,
            ..Default::default()
        };
        assert_eq!(
            result_text(&r, true),
            "✅ 과거 로그 복원 완료! · 나 · 완료된 로그도 다시 분석했습니다. (파일 3/3개 | 반영 결과: 득템 2건, 숙제 일지 1건, 현재 주기 체크 0종, 외치기 0건, SEED 0건, 엘소 12,000P, 정수 0개 | 총 검출: 득템 0건, 현재 주기 숙제 0종, 외치기 0건, SEED 0건, 엘소 12,000P, 정수 0개) · 출처를 확인할 수 없는 자동 기록 1건은 기존 합계를 유지했습니다."
        );
        let failed = Report {
            error: Some("채팅 로그 폴더 경로가 설정되지 않았거나 존재하지 않습니다.".into()),
            ..Default::default()
        };
        assert_eq!(
            result_text(&failed, false),
            "복원하지 못했습니다: 채팅 로그 폴더 경로가 설정되지 않았거나 존재하지 않습니다."
        );
    }
}
