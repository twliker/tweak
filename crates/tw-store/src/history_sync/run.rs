//! 과거 로그 동기화 실행 (기존 `chatLogSyncManager.ts`의 `runChatLogSync`, 프로필 모드).
//!
//! 기능 계약
//! - 기간: 모험일지 보관 기간의 시작일(영구 보관이면 처음 파일부터) ~ 오늘. 폴더가 없으면 실패, 파일이 없으면 0건 성공.
//! - 오늘 파일이 대상이면 실시간 감시를 완전한 줄에서 멈추고 오늘 파일을 맨 앞에서 먼저 읽는다.
//!   오늘 파일은 멈춘 시점의 마지막 완전한 줄까지만 읽고, 다 읽어 확정하면 그 뒤에 쌓인 줄을 감시가 이어 읽는다.
//! - 분석 정책 지문(득템 정책 판·키워드·숙제 규칙과 재생 제외 구간·각 정책 판)이 바뀌면 완료한 파일도 처음부터 다시 읽는다.
//! - 이어 읽기는 재분석이 아니고, 지문·날짜·정책이 같고 확정 위치가 지금 크기 이하일 때만이다.
//!   이어 읽을 때 파일별 체크리스트 숙제 집계는 그 파일 날짜가 아직 지금 주기에 들 때만 다시 쓴다.
//! - 묶음은 확정(기록·줄 귀속·처리 구간·진행 위치를 한 transaction) 뒤에만 다음으로 간다.
//!   오늘 파일 교체 묶음은 분석 중 파일이 바뀌었으면(늘어난 것을 감시가 이어 읽을 수 있는 경우 제외) 교체를 보류한다.
//! - 모든 파일을 읽지 못하면 실패. 끝에 숙제 일지(장부 기준)와 지금 주기 체크리스트 횟수를 반영한다.
//! - 어떤 경우에도 멈춘 실시간 감시는 다시 잇는다(실패하면 지금 파일에서 다시 시작). 앱 종료 중이면 잇지 않는다.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tw_core::local_time::{LocalOffset, local_midnight_utc_ms, to_local};
use tw_core::loot_record::normalize_notification_keywords;

use super::analyzer::{
    Batch, FailedFile, HomeworkDef, HomeworkDefs, Phase, Progress, WorkerTarget,
};
use super::homework::{FileCycles, build_logs, collect_restored, parse_cycle_start};
use super::model::{
    FileState, HomeworkCount, Inspection, SyncState, TargetFile, date_days, inspect,
    retention_start, target_files, with_retry,
};
use super::restore::RestoreOwner;
use crate::checklist::model::reset_cycle_key;
use crate::diary::{BatchSyncData, ExclusionRange};
use crate::js;
use crate::logfiles::ChatLogEncoding;
use crate::profiles::keys::{cycle_end, cycle_start};
use crate::profiles::{ProfileError, sync_state_key};
use crate::recording::ChecklistSession;

pub const STOPPED: &str = "앱 종료로 과거 로그 복원을 중단했습니다.";

/// 실시간 감시 넘겨받기 (기존 `chatLogManager`의 `pauseForHistoricalSync`·`resumeAfterHistoricalSync`·`resumeAfterLocalRestore`).
pub trait LiveHandoff {
    /// 오늘 파일 감시를 멈춘다. 그 파일을 감시하지 않으면 `None`. (이어 읽을 위치, 인코딩)
    fn pause(&mut self, today_file: &Path) -> Result<Option<(u64, ChatLogEncoding)>, String>;
    /// 이 위치부터 감시를 잇는다. 이어 읽은 byte 수.
    fn resume(&mut self, start_offset: u64, encoding: ChatLogEncoding) -> Result<u64, String>;
    /// 잇지 못했을 때 지금 파일에서 감시를 다시 시작한다.
    fn restart(&mut self);
}

/// 동기화 입력 (기존 `cfg`·`options`).
pub struct SyncInput {
    pub chat_log_dir: Option<PathBuf>,
    /// 모험일지 보관 일수 (0이면 영구)
    pub diary_keep_days: f64,
    /// 프로필의 `lootKeywords`
    pub loot_keywords: Value,
    /// 프로필의 숙제 항목
    pub homework_items: Vec<Value>,
    pub profile_name: String,
    pub reanalyze: bool,
    pub now_ms: i64,
}

/// 동기화 결과 (기존 `SyncResultReport`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Report {
    pub profile_id: String,
    pub profile_name: String,
    pub pending_replay_warning: Option<String>,
    pub success: bool,
    pub start_date: String,
    pub end_date: String,
    pub total_files: usize,
    pub total_lines: f64,
    pub loots_added: i64,
    pub homework_updated: i64,
    pub homework_logs_detected: Option<usize>,
    pub shouts_added: i64,
    pub seeds_added: i64,
    pub elso_points_added: i64,
    pub essences_added: i64,
    pub loots_detected: f64,
    pub homework_detected: usize,
    pub shouts_detected: f64,
    pub seeds_detected: f64,
    pub elso_points_detected: f64,
    pub essences_detected: f64,
    pub today_rebuilt: bool,
    pub today_rebuild_deferred: bool,
    pub today_catch_up_processed: bool,
    pub today_catch_up_bytes: u64,
    pub reanalyzed_completed_logs: bool,
    pub automatic_records_rebuilt_dates: usize,
    pub activity_records_held: i64,
    pub automatic_record_rebuild_deferred_files: Vec<String>,
    pub partial: bool,
    pub failed_files: Vec<FailedFile>,
    pub error: Option<String>,
}

/// 준비 결과: 바로 끝났거나 분석할 대상이 있다.
// 한 번의 동기화에 한 번 만드는 값이라 크기 차이는 문제 되지 않는다.
#[allow(clippy::large_enum_variant)]
pub enum Prepared<'s> {
    Done(Report),
    /// 이 파일들을 검사한 뒤 [`SyncRun::accept`]
    Inspect(Box<SyncRun<'s>>, Vec<InspectJob>),
}

/// 검사할 파일 하나 (백그라운드로 보낸다).
#[derive(Clone, Debug)]
pub struct InspectJob {
    pub target: TargetFile,
    /// 이전에 지문에 쓴 길이
    pub previous_bytes: Option<u64>,
    /// 실시간 감시를 멈춘 오늘 파일: 마지막 완전한 줄까지만
    pub last_complete_only: bool,
}

/// 파일들을 검사한다 (기존 `inspectChatLogFileAsyncWithRetry`, 백그라운드). 앱 종료 중이면 남은 파일은 멈춤 오류다.
pub fn inspect_files(
    jobs: &[InspectJob],
    stopping: &dyn Fn() -> bool,
    wait: &mut dyn FnMut(u64),
    progress: &mut dyn FnMut(Progress),
) -> Vec<Result<Inspection, String>> {
    let total = jobs.len();
    let mut failed: Vec<FailedFile> = Vec::new();
    let mut out = Vec::new();
    for (index, job) in jobs.iter().enumerate() {
        let t = &job.target;
        let result = with_retry(|| inspect(&t.path, &t.date, job.previous_bytes), wait)
            .map_err(|e| e.to_string())
            .and_then(|mut i| {
                if stopping() {
                    return Err(STOPPED.to_string());
                }
                if job.last_complete_only {
                    i.snapshot_size =
                        crate::chatlog::find_last_complete_offset(&t.path, Some(i.snapshot_size))
                            .map_err(|e| e.to_string())?;
                }
                Ok(i)
            });
        if let Err(e) = &result
            && e != STOPPED
        {
            failed.push(FailedFile {
                file_name: t.file_name.clone(),
                date: t.date.clone(),
                error: format!("Error: {e}"),
            });
        }
        progress(preparing(&t.file_name, &t.date, index, total, &failed));
        out.push(result);
    }
    out
}

/// 분석 중인 동기화 (메인 스레드).
pub struct SyncRun<'s> {
    owner: RestoreOwner<'s>,
    local: &'s dyn LocalOffset,
    pub targets: Vec<WorkerTarget>,
    pub homework: HomeworkDefs,
    pub loot_keywords: Vec<String>,
    policy: String,
    /// 검사를 기다리는 대상
    pending: Vec<TargetFile>,
    now_ms: i64,
    state: SyncState,
    preflight_failed: Vec<FailedFile>,
    total_files: usize,
    start_date: String,
    end_date: String,
    today: String,
    reanalyze: bool,
    profile_name: String,
    // 실시간 감시
    paused: Option<ChatLogEncoding>,
    resumed: bool,
    resume_offset: u64,
    catch_up_bytes: u64,
    // 확정한 결과
    committed: [i64; 5],
    today_rebuilt: bool,
    today_rebuild_deferred: bool,
    rebuilt_dates: BTreeSet<String>,
    rebuilt_count: usize,
    held: i64,
    deferred_files: Vec<String>,
}

fn err(e: ProfileError) -> String {
    e.to_string()
}

fn text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(v) => js::stringify(v),
        None => "undefined".into(),
    }
}

/// 숙제 규칙 (기존 `homeworkCycleKeys` 만들기). 일간·주간 규칙이 있는 항목만.
pub fn homework_defs(
    items: &[Value],
    exclusions: &[(String, Vec<ExclusionRange>)],
    now_ms: i64,
) -> HomeworkDefs {
    let mut defs: HomeworkDefs = Vec::new();
    for item in items {
        let Some(rule) = item.get("resetRule").filter(|r| r.is_object()) else {
            continue;
        };
        let kind = rule.get("type").and_then(Value::as_str);
        if !matches!(kind, Some("daily" | "weekly")) {
            continue;
        }
        let present = |k: &str| rule.get(k).filter(|v| !v.is_null()).cloned();
        let mut normalized = Map::new();
        normalized.insert("type".into(), json!(kind));
        normalized.insert("hour".into(), present("hour").unwrap_or(json!(0)));
        if kind == Some("weekly") {
            normalized.insert("dayOfWeek".into(), present("dayOfWeek").unwrap_or(json!(1)));
        }
        let rule = Value::Object(normalized);
        let id = text(item.get("id"));
        let max = item
            .get("maxCount")
            .and_then(Value::as_f64)
            .filter(|n| *n != 0.0 && !n.is_nan())
            .unwrap_or(1.0)
            .max(1.0);
        let def = HomeworkDef {
            cycle_key: reset_cycle_key(&rule, now_ms as f64),
            rule,
            max_count: max,
            name: text(item.get("name")),
            category: text(item.get("category")),
            is_visible: item.get("isVisible") != Some(&Value::Bool(false)),
            replay_exclusions: exclusions
                .iter()
                .find(|(k, _)| *k == id)
                .map(|(_, r)| r.iter().map(|r| (r.start as f64, r.end as f64)).collect()),
        };
        match defs.iter_mut().find(|(k, _)| *k == id) {
            Some(slot) => slot.1 = def,
            None => defs.push((id, def)),
        }
    }
    defs
}

/// 분석 정책 지문 (기존 `policyFingerprint`, 프로필 모드).
pub fn policy_fingerprint(loot_keywords: &[String], defs: &HomeworkDefs) -> String {
    let mut rules = Map::new();
    for (id, def) in defs {
        let value = match &def.replay_exclusions {
            Some(ranges) => json!({
                "rule": def.rule,
                "replayExclusions": ranges.iter().map(|(s, e)| json!({"start": js::num(*s), "end": js::num(*e)})).collect::<Vec<_>>(),
            }),
            None => def.rule.clone(),
        };
        rules.insert(id.clone(), value);
    }
    let policy = json!({
        "lootMatchingPolicy": 4,
        "profileLogLinePolicy": 1,
        "lootKeywords": loot_keywords,
        "homeworkRules": rules,
        "homeworkDiaryPolicy": 1,
        "architectMineDetectionPolicy": 1,
        "abandonedFeeDiaryPolicy": 1,
        "shoutKindPolicy": 1,
    });
    let mut h = Sha256::new();
    h.update(js::stringify(&policy).as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

fn empty_report(success: bool, start: &str, end: &str, error: Option<&str>) -> Report {
    Report {
        success,
        start_date: start.into(),
        end_date: end.into(),
        error: error.map(String::from),
        ..Default::default()
    }
}

fn preparing(
    name: &str,
    date: &str,
    index: usize,
    total: usize,
    failed: &[FailedFile],
) -> Progress {
    Progress {
        current_file: name.into(),
        current_file_index: index + 1,
        total_files: total,
        percent: (((index + 1) as f64 / total as f64) * 10.0 + 0.5).floor() as i64,
        date: date.into(),
        phase: Phase::Preparing,
        failed_files: failed.to_vec(),
        ..Default::default()
    }
}

/// 기존 `mergeHomeworkAggregate`.
fn merge_homework(target: &mut Vec<(String, HomeworkCount)>, id: &str, d: HomeworkCount) {
    match target.iter_mut().find(|(k, _)| k == id) {
        None => target.push((id.into(), d)),
        Some((_, e)) if d.is_increment => e.count += d.count,
        Some((_, e)) => {
            e.count = e.count.max(d.count);
            e.is_increment = false;
        }
    }
}

impl<'s> SyncRun<'s> {
    /// 대상 파일을 고르고 실시간 감시를 멈춘다 (기존 `runChatLogSync`의 앞부분, 메인 스레드).
    /// 검사할 파일이 있으면 [`Prepared::Inspect`]: 파일 검사([`inspect_files`])는 백그라운드에서 하고 [`Self::accept`]로 돌아온다.
    pub fn begin(
        owner: RestoreOwner<'s>,
        local: &'s dyn LocalOffset,
        input: SyncInput,
        live: &mut dyn LiveHandoff,
        stopping: &dyn Fn() -> bool,
    ) -> Result<Prepared<'s>, String> {
        let today = to_local(local, input.now_ms).date_key();
        let start = retention_start(input.diary_keep_days, &today);
        let mut start_date = start.clone().unwrap_or_default();
        let Some(dir) = input.chat_log_dir.clone().filter(|d| d.exists()) else {
            return Ok(Prepared::Done(empty_report(
                false,
                &start_date,
                &today,
                Some("채팅 로그 폴더 경로가 설정되지 않았거나 존재하지 않습니다."),
            )));
        };
        let mut targets =
            target_files(&dir, start.as_deref(), &today).map_err(|e| e.to_string())?;
        if start.is_none()
            && let Some(first) = targets.first()
        {
            start_date = first.date.clone();
        }
        if stopping() {
            return Err(STOPPED.into());
        }
        if targets.is_empty() {
            return Ok(Prepared::Done(empty_report(
                true,
                &start_date,
                &today,
                None,
            )));
        }
        let mut run = SyncRun {
            owner,
            local,
            targets: Vec::new(),
            homework: Vec::new(),
            loot_keywords: Vec::new(),
            policy: String::new(),
            pending: Vec::new(),
            now_ms: input.now_ms,
            state: SyncState::new(),
            preflight_failed: Vec::new(),
            total_files: targets.len(),
            start_date,
            end_date: today.clone(),
            today: today.clone(),
            reanalyze: input.reanalyze,
            profile_name: input.profile_name.clone(),
            paused: None,
            resumed: false,
            resume_offset: 0,
            catch_up_bytes: 0,
            committed: [0; 5],
            today_rebuilt: false,
            today_rebuild_deferred: false,
            rebuilt_dates: BTreeSet::new(),
            rebuilt_count: 0,
            held: 0,
            deferred_files: Vec::new(),
        };
        if let Some(at) = targets.iter().position(|t| t.date == today)
            && let Some((offset, encoding)) = live.pause(&targets[at].path)?
        {
            run.paused = Some(encoding);
            run.resume_offset = offset;
            // 오늘 자동 기록과 실시간 감시를 먼저 정상화한 뒤 오래된 파일을 분석한다.
            let today_target = targets.remove(at);
            targets.insert(0, today_target);
        }
        match run.plan(targets, &input) {
            Ok(jobs) => Ok(Prepared::Inspect(Box::new(run), jobs)),
            Err(e) => {
                run.release_live(live, stopping());
                Err(e)
            }
        }
    }

    /// 정책·진행 상태를 읽고 검사할 파일 목록을 만든다.
    fn plan(
        &mut self,
        targets: Vec<TargetFile>,
        input: &SyncInput,
    ) -> Result<Vec<InspectJob>, String> {
        self.loot_keywords = match &input.loot_keywords {
            Value::Array(items) => {
                normalize_notification_keywords(items.iter().filter_map(Value::as_str))
            }
            _ => Vec::new(),
        };
        let exclusions = self
            .owner
            .store()
            .db
            .homework_replay_exclusions(&self.owner.profile_id)
            .map_err(|e| e.to_string())?;
        self.homework = homework_defs(&input.homework_items, &exclusions, input.now_ms);
        self.policy = policy_fingerprint(&self.loot_keywords, &self.homework);
        let mut state = self.owner.load().map_err(err)?;
        let keep: BTreeSet<String> = targets.iter().map(|t| sync_state_key(&t.path)).collect();
        state.retain(|k, _| keep.contains(k));
        self.state = state;
        let mut jobs = Vec::new();
        for target in targets {
            let key = sync_state_key(&target.path);
            let probe = self.owner.probe(&key).map_err(err)?;
            jobs.push(InspectJob {
                last_complete_only: self.paused.is_some() && target.date == self.today,
                previous_bytes: probe.map(|p| p.fingerprint_bytes),
                target,
            });
        }
        self.pending = jobs.iter().map(|j| j.target.clone()).collect();
        Ok(jobs)
    }

    /// 파일 검사 결과를 받아 분석 대상을 확정한다 (메인 스레드). 검사 실패는 사전 실패로 남긴다.
    pub fn accept(
        &mut self,
        inspected: Vec<Result<Inspection, String>>,
        stopping: &dyn Fn() -> bool,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<(), String> {
        let targets = std::mem::take(&mut self.pending);
        let total = targets.len();
        let policy = self.policy.clone();
        let now_ms = self.now_ms;
        for (index, (target, inspection)) in targets.iter().zip(inspected).enumerate() {
            let inspection = match inspection {
                Ok(i) => i,
                Err(e) if e == STOPPED => return Err(e),
                Err(e) => {
                    self.preflight_failed.push(FailedFile {
                        file_name: target.file_name.clone(),
                        date: target.date.clone(),
                        error: format!("Error: {e}"),
                    });
                    progress(preparing(
                        &target.file_name,
                        &target.date,
                        index,
                        total,
                        &self.preflight_failed,
                    ));
                    continue;
                }
            };
            let key = sync_state_key(&target.path);
            let previous = self.state.get(&key).cloned();
            let path_text = target.path.to_string_lossy().into_owned();
            let excluded = self
                .owner
                .exclusions(&key, &inspection, &path_text, &target.date)
                .map_err(err)?;
            let finish_today = self.paused.is_some() && target.date == self.today;
            let can_resume = !self.reanalyze
                && previous
                    .as_ref()
                    .is_some_and(|p| p.can_resume(&inspection, &target.date, &policy));
            let durable = match previous.filter(|_| can_resume) {
                Some(mut p) => {
                    // 파일별 숙제 누적치는 그 파일 날짜가 아직 지금 주기에 들 때만 다시 쓴다.
                    let file_end = date_days(&target.date).map_or(0, |days| {
                        let (y, m, d) = tw_core::local_time::civil_from_days(days);
                        local_midnight_utc_ms(self.local, y, m, d) + 86_400_000 - 1
                    });
                    let defs = &self.homework;
                    p.aggregate.homework.retain(|id, _| {
                        defs.iter().any(|(k, def)| {
                            k == id && reset_cycle_key(&def.rule, file_end as f64) == def.cycle_key
                        })
                    });
                    p.snapshot_size = inspection.snapshot_size;
                    p.updated_at = now_ms;
                    p
                }
                None => FileState::new(target, &inspection, &policy, now_ms),
            };
            self.state.insert(key, durable.clone());
            self.targets.push(WorkerTarget {
                file_path: target.path.clone(),
                file_name: target.file_name.clone(),
                date: target.date.clone(),
                fingerprint: durable.fingerprint.clone(),
                policy_fingerprint: policy.clone(),
                fingerprint_bytes: durable.fingerprint_bytes,
                start_offset: durable.confirmed_offset,
                snapshot_size: inspection.snapshot_size,
                encoding: inspection.encoding,
                aggregate: durable.aggregate.clone(),
                replace_on_complete: finish_today,
                catch_up_after_replace: finish_today,
                excluded,
                owner: self.owner.profile_id.clone(),
                known_lines: self.owner.known_lines(&target.date).map_err(err)?,
                legacy_owned: self
                    .owner
                    .legacy_owned_ranges(&inspection.fingerprint)
                    .map_err(err)?,
                applied: self
                    .owner
                    .applied_ranges(&inspection.fingerprint)
                    .map_err(err)?,
                repair_known: self.reanalyze,
            });
            progress(preparing(
                &target.file_name,
                &target.date,
                index,
                total,
                &self.preflight_failed,
            ));
        }
        self.owner.save(&self.state).map_err(err)?;
        if stopping() {
            return Err(STOPPED.into());
        }
        Ok(())
    }

    /// 분석기의 진행률에 사전 검사 실패를 더한다.
    pub fn with_preflight(&self, mut p: Progress) -> Progress {
        let mut failed = self.preflight_failed.clone();
        failed.append(&mut p.failed_files);
        p.failed_files = failed;
        p
    }

    /// 묶음 하나를 확정한다 (기존 워커 `batch` 메시지 처리). 실패하면 동기화 전체를 멈춘다.
    pub fn commit(
        &mut self,
        batch: Batch,
        live: &mut dyn LiveHandoff,
        stopping: bool,
        now_ms: i64,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<(), String> {
        if stopping {
            return Err(STOPPED.into());
        }
        let Some(expected) = self
            .targets
            .iter()
            .find(|t| t.file_path == batch.file_path)
            .filter(|t| {
                t.fingerprint == batch.fingerprint
                    && t.policy_fingerprint == batch.policy_fingerprint
            })
        else {
            return Err(format!(
                "채팅 로그 배치 파일 fingerprint가 일치하지 않습니다: {}",
                batch.file_name
            ));
        };
        let (catch_up, encoding) = (expected.catch_up_after_replace, expected.encoding);
        let mut replace = batch.replace_automatic_date.clone();
        if let Some(date) = &batch.replace_automatic_date {
            let is_today = *date == self.today;
            match std::fs::metadata(&batch.file_path) {
                Ok(meta)
                    if meta.len() == batch.snapshot_size
                        || (catch_up && meta.len() >= batch.snapshot_size) =>
                {
                    if is_today {
                        self.today_rebuilt = true;
                    }
                }
                _ => {
                    // 확인 뒤 실시간 로그가 더해졌다면 교체가 새 기록을 지울 수 있으므로 병합으로 바꾼다.
                    replace = None;
                    self.deferred_files.push(batch.file_name.clone());
                    if is_today {
                        self.today_rebuild_deferred = true;
                    }
                }
            }
        }
        let key = sync_state_key(&batch.file_path);
        let next = FileState {
            aggregate: batch.aggregate.clone(),
            file_path: batch.file_path.to_string_lossy().into_owned(),
            file_name: batch.file_name.clone(),
            date_str: batch.date.clone(),
            fingerprint: batch.fingerprint.clone(),
            policy_fingerprint: batch.policy_fingerprint.clone(),
            fingerprint_bytes: batch.fingerprint_bytes,
            confirmed_offset: batch.confirmed_offset,
            snapshot_size: batch.snapshot_size,
            updated_at: now_ms,
        };
        let data = BatchSyncData {
            loots: batch.loots,
            essences: batch.essences,
            seeds: batch.seeds,
            elso_points: batch.elso_points,
            gold_pouch_seeds: batch.gold_pouch_seeds,
            shouts: batch.shouts,
            replace_automatic_date: None,
            scoped_log_records: true,
        };
        let db = self.owner.store().db;
        let result = self
            .owner
            .commit(&key, &next, &batch.line_keys, &batch.owned_spans, || {
                Ok(db.batch_insert_sync_results(&data, now_ms)?)
            })
            .map_err(err)?;
        if result.activities_repaired > 0 && self.rebuilt_dates.insert(batch.date.clone()) {
            self.rebuilt_count += 1;
        }
        self.held += result.activities_held;
        self.state.insert(key, next);
        if catch_up && replace.as_deref() == Some(self.today.as_str()) {
            self.resume_offset = batch.confirmed_offset;
            if self.paused.is_some() && !self.resumed {
                let a = &batch.aggregate;
                progress(Progress {
                    current_file: batch.file_name.clone(),
                    current_file_index: 1,
                    total_files: self.total_files,
                    percent: 95,
                    date: self.today.clone(),
                    processed_lines: a.total_lines,
                    loots_added: a.loots_detected,
                    shouts_added: a.shouts_detected,
                    homework_updated: a.homework.len() as f64,
                    seeds_added: a.seeds_detected,
                    elso_points_added: a.elso_points_detected,
                    phase: Phase::CatchingUp,
                    failed_files: self.preflight_failed.clone(),
                });
                self.resume_live(live, encoding)?;
            }
        }
        for (slot, n) in self.committed.iter_mut().zip([
            result.loots_added,
            result.essences_added,
            result.seeds_added,
            result.elso_points_added,
            result.shouts_added,
        ]) {
            *slot += n;
        }
        Ok(())
    }

    /// 감시를 잇는다 (기존 `resumeLiveLogs`).
    fn resume_live(
        &mut self,
        live: &mut dyn LiveHandoff,
        encoding: ChatLogEncoding,
    ) -> Result<(), String> {
        let offset = self.resume_offset;
        let bytes = self
            .owner
            .catch_up(|| live.resume(offset, encoding).map_err(ProfileError::Message))
            .map_err(err)?;
        self.resumed = true;
        self.catch_up_bytes = self.catch_up_bytes.max(bytes);
        Ok(())
    }

    /// 아직 잇지 않은 감시를 잇는다 (기존 `finally`). 실패하면 지금 파일에서 다시 시작한다.
    pub fn release_live(&mut self, live: &mut dyn LiveHandoff, stopping: bool) {
        if let Some(encoding) = self.paused
            && !self.resumed
            && !stopping
            && self.resume_live(live, encoding).is_err()
        {
            live.restart();
        }
    }

    /// 분석 결과를 정리한다 (기존 워커 완료 뒤). `analysis`는 분석기 결과(실패 파일 목록 또는 멈춘 오류).
    pub fn finish(
        mut self,
        analysis: Result<Vec<FailedFile>, String>,
        checklist: &ChecklistSession,
        live: &mut dyn LiveHandoff,
        stopping: &dyn Fn() -> bool,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Report, String> {
        let result = self.finish_inner(analysis, checklist, stopping, progress);
        self.release_live(live, stopping());
        result
    }

    fn finish_inner(
        &mut self,
        analysis: Result<Vec<FailedFile>, String>,
        checklist: &ChecklistSession,
        stopping: &dyn Fn() -> bool,
        progress: &mut dyn FnMut(Progress),
    ) -> Result<Report, String> {
        let worker_failed = match analysis {
            Ok(f) => f,
            Err(e) => {
                let mut r = empty_report(false, &self.start_date, &self.end_date, None);
                r.total_files = self.total_files;
                r.error = Some(format!("동기화 분석 중 오류 발생: Error: {e}"));
                return Ok(r);
            }
        };
        let states: Vec<FileState> = self
            .targets
            .iter()
            .filter_map(|t| self.state.get(&sync_state_key(&t.file_path)).cloned())
            .collect();
        let sum = |f: fn(&FileState) -> f64| states.iter().map(f).sum::<f64>();
        let loots_detected = sum(|s| s.aggregate.loots_detected);
        let essences_detected = sum(|s| s.aggregate.essences_detected);
        let seeds_detected = sum(|s| s.aggregate.seeds_detected);
        let shouts_detected = sum(|s| s.aggregate.shouts_detected);
        let elso_detected = sum(|s| s.aggregate.elso_points_detected);
        let total_lines = sum(|s| s.aggregate.total_lines);
        let mut accumulated: Vec<(String, HomeworkCount)> = Vec::new();
        for s in &states {
            for (id, d) in &s.aggregate.homework {
                merge_homework(&mut accumulated, id, *d);
            }
        }
        let mut failed = self.preflight_failed.clone();
        failed.extend(worker_failed);
        let mut report = Report {
            success: true,
            start_date: self.start_date.clone(),
            end_date: self.end_date.clone(),
            total_files: self.total_files,
            total_lines,
            loots_detected,
            homework_detected: accumulated.len(),
            shouts_detected,
            seeds_detected,
            elso_points_detected: elso_detected,
            essences_detected,
            failed_files: failed.clone(),
            ..Default::default()
        };
        if failed.len() == self.total_files {
            report.success = false;
            report.error = Some(format!(
                "모든 채팅 로그 파일을 읽지 못했습니다: {}",
                failed
                    .iter()
                    .map(|f| f.file_name.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
            return Ok(report);
        }
        let [loots, essences, seeds, elso, shouts] = self.committed;
        progress(Progress {
            current_file: String::new(),
            current_file_index: self.total_files,
            total_files: self.total_files,
            percent: 100,
            date: self.end_date.clone(),
            processed_lines: total_lines,
            loots_added: loots as f64,
            shouts_added: shouts as f64,
            homework_updated: 0.0,
            seeds_added: seeds as f64,
            elso_points_added: elso as f64,
            phase: Phase::Finalizing,
            failed_files: failed.clone(),
        });
        // 바깥 DB commit이 실패해도 메모리의 체크리스트를 이전 값으로 돌려 다시 할 수 있게 한다.
        checklist.begin();
        let mut effects = Vec::new();
        let finished = self.owner.with_records(|| {
            self.finish_homework(&states, &accumulated, checklist, stopping, &mut effects)
        });
        let (logs, updated) = match finished {
            Ok(v) => v,
            Err(e) => {
                checklist.abort();
                return Err(err(e));
            }
        };
        for effect in effects {
            effect();
        }
        report.loots_added = loots;
        report.essences_added = essences;
        report.seeds_added = seeds;
        report.elso_points_added = elso;
        report.shouts_added = shouts;
        report.homework_updated = updated;
        report.homework_logs_detected = Some(logs);
        report.today_rebuilt = self.today_rebuilt;
        report.today_rebuild_deferred = self.today_rebuild_deferred;
        report.reanalyzed_completed_logs = self.reanalyze;
        report.automatic_records_rebuilt_dates = self.rebuilt_count;
        report.activity_records_held = self.held;
        report.automatic_record_rebuild_deferred_files = self.deferred_files.clone();
        report.partial = !failed.is_empty();
        Ok(report)
    }

    /// 숙제 일지와 체크리스트 횟수 (기존 `finishHomework`). (일지 수, 바뀐 숙제 수)
    fn finish_homework(
        &self,
        states: &[FileState],
        accumulated: &[(String, HomeworkCount)],
        checklist: &ChecklistSession,
        stopping: &dyn Fn() -> bool,
        effects: &mut Vec<crate::profiles::service::Effect>,
    ) -> crate::profiles::Result<(usize, i64)> {
        if stopping() {
            return Err(ProfileError::Message(STOPPED.into()));
        }
        let db = self.owner.store().db;
        let defs = &self.homework;
        let profile = self.owner.profile_id.as_str();
        // 이번에 분석한 로그 날짜의 복원 행만 바꾼다(다른 날짜 행은 그대로).
        let restored: Vec<FileCycles> = self
            .targets
            .iter()
            .map(|t| FileCycles {
                date: &t.date,
                by_cycle: self
                    .state
                    .get(&sync_state_key(&t.file_path))
                    .map_or(&EMPTY_CYCLES, |s| &s.aggregate.homework_by_cycle),
            })
            .collect();
        let dates: Vec<String> = restored.iter().map(|f| f.date.to_string()).collect();
        db.replace_restored_homework_cycle_progress(&dates, &collect_restored(&restored, defs))?;
        let def_of = |id: &str| defs.iter().find(|(k, _)| k == id).map(|(_, d)| d);
        let is_current = |id: &str, start: f64| {
            def_of(id).is_some_and(|d| parse_cycle_start(&d.cycle_key) == start)
        };
        let ledger = db.homework_cycle_ledger()?;
        let files: Vec<FileCycles> = states
            .iter()
            .map(|s| FileCycles {
                date: &s.date_str,
                by_cycle: &s.aggregate.homework_by_cycle,
            })
            .collect();
        let mut logs = build_logs(
            &files,
            defs,
            &self.profile_name,
            profile,
            self.local,
            &|id, start| {
                if is_current(id, start as f64) {
                    None
                } else {
                    ledger.get(&(id.to_string(), start)).cloned()
                }
            },
        );
        let suffix = profile.len() + 1;
        let mut kept = Vec::new();
        for entry in logs.drain(..) {
            let id = &entry.content_id[..entry.content_id.len().saturating_sub(suffix)];
            let Some(def) = def_of(id) else {
                kept.push(entry);
                continue;
            };
            let (Some(start), Some(end)) = (
                cycle_start(&def.rule, entry.completed_at),
                cycle_end(&def.rule, entry.completed_at),
            ) else {
                kept.push(entry);
                continue;
            };
            if is_current(id, start)
                || (!db.has_homework_completion_in_cycle(id, start as i64, end as i64, false)?
                    && !db.has_other_cycle_homework_log_on_date(
                        id,
                        &entry.date,
                        start as i64,
                        end as i64,
                    )?)
            {
                kept.push(entry);
            }
        }
        let rebuilt: Vec<String> = self.rebuilt_dates.iter().cloned().collect();
        db.upsert_synced_homework_logs(&kept, &rebuilt)?;
        let mut completions: HashMap<String, f64> = HashMap::new();
        for entry in &kept {
            let id = &entry.content_id[..entry.content_id.len().saturating_sub(suffix)];
            if let Some(def) = def_of(id)
                && reset_cycle_key(&def.rule, entry.completed_at) == def.cycle_key
            {
                completions.insert(entry.content_id.clone(), entry.completed_at);
            }
        }
        let mut updated = 0;
        for (id, detected) in accumulated {
            let completed_at = completions.get(&format!("{id}_{profile}")).copied();
            let (changed, mut more) = checklist.edit(profile, |c, env| {
                c.merge_homework_count_from_sync(
                    env,
                    id,
                    detected.count,
                    Some(profile),
                    completed_at,
                )
            })?;
            effects.append(&mut more);
            if changed {
                updated += 1;
            }
        }
        Ok((kept.len(), updated))
    }

    pub fn profile_id(&self) -> &str {
        &self.owner.profile_id
    }
}

static EMPTY_CYCLES: BTreeMap<String, BTreeMap<String, super::model::CycleCount>> = BTreeMap::new();
