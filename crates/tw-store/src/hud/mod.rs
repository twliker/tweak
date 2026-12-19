//! 기능 계약 — 프로필별 HUD 진행 상태 (기존 `profileRecording.ts`의 체크포인트·복원, `recoverLiveProgress`)
//!
//! - 전환 전에 원래 프로필의 추적기 상태를 로컬 DB에 남기고([`HudRuntime::checkpoint`]) 새 프로필 것만 되살린다([`HudRuntime::restore`]).
//!   경험치 측정 시간은 비활성 시간을 빼고, 버프·현황판·도전과제는 원래 끝날 시각을 유지한다.
//! - 다른 세션의 도전과제·어벤던로드 숨김·발굴지·보급은 잇지 않는다.
//! - 저장 뒤에 들어온 기록은 HUD만 다시 재생한다: 대기 경로 줄(원문) 전부 → 바로 반영한 줄(원본 로그 구간) 순서다.
//!   원본을 읽지 못하면 그 구간의 HUD만 잃는다. 이미 끝난 버프와 지난 경고는 되살리지 않는다.
//! - 반영하지 못한 진행이 있으면([`HudRuntime::progress_failed`]) 저장을 멈춘다. 저장된 상태를 일부만 반영한 값으로 덮지 않는다.
//! - 회귀: `tests/hud_golden.rs`.

pub mod snapshot;
pub mod trackers;

use std::cell::RefCell;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::rc::Rc;

use serde_json::{Value, json};
use tw_core::chat::{BuffTriggers, ChatLogLineNormalizer, ChatParser};
use tw_core::local_time::LocalOffset;

pub use trackers::{
    EventScope, Hud, HudEnv, HudEvent, HudSettings, HudSink, HudTrackers, PROGRESS_EVENTS,
    load_buffs, parse_buffs,
};

use crate::logfiles::detect_encoding;
use crate::profiles::parser_events::{
    ListenerKind, ListenerOutcome, ProfileEventConsumers, RecordScope, is_quest_command,
    recover_progress,
};
use crate::profiles::service::{Effect, ProfileSelection};
use crate::profiles::{ProfileError, ProfileStore, Result, RuntimeRange};
use crate::recording::{ChecklistSession, event_json};

const ENCODING_HEAD: u64 = 64 * 1024;

/// 추적기를 진행 소비자로 잇는다. 기록 소비자는 없다.
pub struct HudProgress(pub Rc<Hud>);

impl ProfileEventConsumers for HudProgress {
    fn listeners(&self, event: &str) -> Vec<ListenerKind> {
        if PROGRESS_EVENTS.contains(&event) {
            vec![ListenerKind::Progress]
        } else {
            Vec::new()
        }
    }
    fn record(
        &self,
        _: &str,
        _: usize,
        _: &Value,
        _: &RecordScope,
        _: &mut Vec<Effect>,
    ) -> Result<ListenerOutcome> {
        Ok(ListenerOutcome::NotRecorded)
    }
    fn progress(&self, event: &str, _: usize, data: &Value, scope: &RecordScope) -> Effect {
        let hud = self.0.clone();
        let (event, data, scope) = (event.to_string(), data.clone(), EventScope::from(scope));
        Box::new(move || hud.apply(&event, &data, &scope))
    }
    fn elso_points(&self, _: &str) -> Option<f64> {
        None
    }
    fn records_loot_line(&self, _: &Value) -> bool {
        false
    }
}

/// 프로필별 HUD 상태의 저장과 복원.
pub struct HudRuntime<'s> {
    store: &'s ProfileStore<'s>,
    checklist: Rc<ChecklistSession<'s>>,
    hud: Rc<Hud>,
    buffs: BuffTriggers,
    local: &'s dyn LocalOffset,
    session: RefCell<Option<String>>,
}

impl<'s> HudRuntime<'s> {
    pub fn new(
        store: &'s ProfileStore<'s>,
        checklist: Rc<ChecklistSession<'s>>,
        hud: Rc<Hud>,
        buffs: BuffTriggers,
        local: &'s dyn LocalOffset,
    ) -> Self {
        // 새 기록 경로(앱 시작·다시 연결)는 아직 어느 프로필의 HUD도 쓰지 않는다.
        *hud.active.borrow_mut() = None;
        hud.failed.borrow_mut().clear();
        HudRuntime {
            store,
            checklist,
            hud,
            buffs,
            local,
            session: RefCell::default(),
        }
    }

    pub fn hud(&self) -> &Rc<Hud> {
        &self.hud
    }

    /// 지금 프로필의 HUD 상태를 저장한다. 반영하지 못한 진행이 있으면 저장하지 않는다.
    pub fn checkpoint(&self) -> Result<()> {
        let Some(id) = self.hud.active() else {
            return Ok(());
        };
        if self.hud.failed.borrow().contains(&id) {
            return Ok(());
        }
        // 미룬 경험치 구간을 먼저 쓴다. 그 구간의 HUD 복원 행은 아래 저장이 스냅샷과 함께 비운다.
        self.store.flush_deferred_range()?;
        let parts = self.hud.update(|t, env| t.capture(env));
        let detected = snapshot::detected_json(self.checklist.detected().as_ref());
        let value = trackers::runtime_value(self.session.borrow().as_deref(), parts, detected);
        self.store.save_runtime_state(&id, &value)
    }

    /// 선택한 프로필이 없는 상태로 비운다.
    pub fn suspend(&self) {
        // 선택된 상태인데 이 상태가 이어지면 경험치·버프 HUD가 기록을 받지 않는다 (다음 전환의 restore가 다시 켠다).
        tw_core::profile_diag::transition_every("hud-runtime", "suspended", None, 0);
        *self.hud.active.borrow_mut() = None;
        *self.session.borrow_mut() = None;
        self.hud
            .update(|t, env| ((), t.restore(None, false, false, env)));
        self.checklist.restore_detected(None);
    }

    /// 이 프로필의 진행을 반영하지 못했다.
    pub fn progress_failed(&self, id: &str) {
        tw_core::profile_diag::transition_every(
            "hud-runtime",
            &format!(
                "progress-failed:{}",
                tw_core::profile_diag::short_id(Some(id))
            ),
            None,
            0,
        );
        self.hud.failed.borrow_mut().insert(id.to_string());
    }

    /// 선택이 확정됐다. 같은 프로필이면 설정만 다시 읽고, 바뀌었으면 저장된 상태를 되살린다.
    pub fn restore(&self, next: &ProfileSelection, session: Option<&str>) -> Result<()> {
        let id = next
            .active_profile_id
            .clone()
            .filter(|id| !id.is_empty() && next.selection_required != Some(true));
        if let Some(id) = &id
            && self.hud.active().as_ref() == Some(id)
            && !self.hud.failed.borrow().contains(id)
        {
            self.hud
                .update(|t, env| (t.refresh_buff_settings(env), Vec::new()));
            return Ok(());
        }
        self.suspend();
        let Some(id) = id else { return Ok(()) };
        let saved = Some(self.store.runtime_state(&id)?).filter(crate::js::truthy);
        if let Some(s) = &saved
            && s.get("version").and_then(Value::as_f64) != Some(1.0)
        {
            return Err(ProfileError::Message(
                "지원하지 않는 프로필 진행 상태입니다.".into(),
            ));
        }
        *self.hud.active.borrow_mut() = Some(id.clone());
        *self.session.borrow_mut() = session.map(String::from);
        let recorded = saved
            .as_ref()
            .and_then(|s| s.get("sessionId"))
            .and_then(Value::as_str);
        let same_session = saved.is_some() && recorded == session;
        self.hud
            .update(|t, env| ((), t.restore(saved.as_ref(), true, same_session, env)));
        let detected = saved.as_ref().and_then(|s| s.get("detected"));
        self.checklist
            .restore_detected(detected.and_then(snapshot::detected_from));
        let events = self.store.pending_runtime_events(&id)?;
        let segments = self.store.runtime_ranges(&id)?;
        if events.is_empty() && segments.is_empty() {
            self.hud.failed.borrow_mut().remove(&id);
            note_active(&id, session);
            return Ok(());
        }
        self.hud.failed.borrow_mut().insert(id.clone());
        self.hud.take_failure();
        let progress = HudProgress(self.hud.clone());
        for event in &events {
            recover_progress(&progress, self.local, event, session)?;
            self.check_failure()?;
        }
        recover_live_progress(
            &progress,
            self.local,
            &self.buffs,
            &segments,
            recorded,
            session,
            self.hud.env.now(),
        )?;
        self.check_failure()?;
        self.hud.update(|t, env| ((), vec![t.settle_buffs(env)]));
        self.hud.failed.borrow_mut().remove(&id);
        note_active(&id, session);
        self.checkpoint()
    }

    fn check_failure(&self) -> Result<()> {
        match self.hud.take_failure() {
            Some(e) => Err(ProfileError::Message(e)),
            None => Ok(()),
        }
    }
}

fn read_segment(s: &RuntimeRange) -> std::io::Result<Option<(Vec<u8>, Vec<u8>)>> {
    let mut file = File::open(&s.file_path)?;
    let size = file.metadata()?.len();
    let start = s.start.max(0) as u64;
    let end = (s.end.max(0) as u64).min(size);
    if end <= start {
        return Ok(None);
    }
    let mut bytes = vec![0; (end - start) as usize];
    file.seek(SeekFrom::Start(start))?;
    file.read_exact(&mut bytes)?;
    let mut head = vec![0; size.min(ENCODING_HEAD) as usize];
    file.seek(SeekFrom::Start(0))?;
    file.read_exact(&mut head)?;
    Ok(Some((bytes, head)))
}

/// 저장 뒤 바로 반영한 줄의 HUD를 원본 로그에서 다시 재생한다(기록은 만들지 않는다). 재생한 이벤트 수를 돌려준다.
/// 원본 파일이 없거나 읽지 못하면 그 구간을 건너뛴다 (기존 `recoverLiveProgress`).
pub fn recover_live_progress(
    consumers: &dyn ProfileEventConsumers,
    local: &dyn LocalOffset,
    buffs: &BuffTriggers,
    segments: &[RuntimeRange],
    recorded_session: Option<&str>,
    current_session: Option<&str>,
    now: i64,
) -> Result<usize> {
    let mut replayed = 0;
    for segment in segments {
        let Ok(Some((bytes, head))) = read_segment(segment) else {
            continue;
        };
        let encoding = detect_encoding(&head);
        let mut lines: Vec<String> = bytes
            .split(|b| *b == b'\n')
            .map(|l| {
                let text = encoding.decode(l);
                text.strip_suffix('\r').map(String::from).unwrap_or(text)
            })
            .collect();
        if bytes.ends_with(b"\n") {
            lines.pop();
        }
        let mut normalizer = ChatLogLineNormalizer::new();
        let mut normalized: Vec<String> = lines.iter().flat_map(|l| normalizer.push(l)).collect();
        normalized.extend(normalizer.flush());
        let mut parser = ChatParser::with_buff_triggers(segment.date.clone(), buffs.clone());
        for line in normalized {
            if line.is_empty() || line.contains("회복되었습니다") {
                continue;
            }
            for event in parser.parse_line(&line) {
                let (name, data) = event_json(&event);
                if consumers.listeners(name).is_empty()
                    || (name == "NORMAL_CHAT" && !is_quest_command(&data))
                {
                    continue;
                }
                let payload = json!({
                    "kind": "parsed-profile-event",
                    "version": 1,
                    "event": name,
                    "data": data,
                    "sessionId": recorded_session,
                    "observedAt": now,
                });
                recover_progress(consumers, local, &payload, current_session)?;
                replayed += 1;
            }
        }
    }
    Ok(replayed)
}

/// 진단: 이 프로필로 HUD가 기록을 받기 시작했다
fn note_active(id: &str, session: Option<&str>) {
    let short = tw_core::profile_diag::short_id;
    tw_core::profile_diag::transition_every(
        "hud-runtime",
        &format!("active:{}", short(Some(id))),
        Some(format!("session={}", short(session))),
        0,
    );
}
