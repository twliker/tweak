//! 기능 계약 — 파서 이벤트의 프로필 기록 경로 (기존 `modules/profileParserEvents.ts`, `profileLogSource.ts`의 원본 순번)
//!
//! - 원시 채팅 표시는 파서에 남기고, 프로필이 가진 처리(일지·숙제·HUD)만 이 경로를 탄다. 같은 이벤트의 여러 소비자를
//!   한 건으로 보관한다([`ProfileEventConsumers`]). 일반 채팅은 도전과제 명령만 받는다.
//! - 이벤트 ID는 원본 줄 키와 이벤트별 순번으로 만든다(`live-line:{줄 키}:{이벤트}:{순번}`). 줄 키가 없으면 위치 기반 ID다.
//!   이미 행이 있는 이벤트는 그 상태를 따르고(재시도), 이미 반영한 처리 구간·줄 귀속의 줄은 거른다.
//! - 경험치 줄(정수 교환 아님)은 HUD에만 쓰인다. 소유를 확정할 수 없는 경험치 줄은 남기지 않는다.
//! - 반영([`ParsedEventReplay`]): 처리 구간이 먼저다. 무시했거나 다른 프로필이 반영한 줄은 이 프로필에 기록하지 않는다.
//!   일지·숙제에 남는 줄은 줄 귀속을 잡는다. 진행(HUD) 소비자는 지금 세션의 기록에서만 commit 뒤에 실행한다.
//!   대기 배정에서 거부되거나 기록할 내용이 없는 이벤트는 원본 귀속과 화면 효과를 남기지 않는다.
//! - 기록이 남는 이벤트인지([`event_durable`]): 경험치는 정수 교환만, 획득은 자기 획득·엘소 문구만, 진행 소비자만 있으면 아니다.
//! - 순간 알림(기믹·출현) 이벤트는 이 경로를 타지 않는다. 이전 버전이 대기에 넣은 것은 알림 없이 완료한다.
//! - 회귀: `tests/live_golden.rs`.

use std::collections::HashMap;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value};
use sha2::{Digest, Sha256};
use tw_core::local_time::{LocalOffset, days_from_civil, last_day_of_month};

use super::service::{Effect, LiveRecord, ProfileReplay, ProfileService, Replayed};
use super::{EventDurability, LogSource, ProfileError, ProfileStore, Result};
use crate::js;

/// 기록 없이 화면·소리만 내는 순간 알림 이벤트.
pub const MECHANIC_ALERT_EVENTS: &[&str] = &[
    "ETHOS_PASSWORD",
    "ABYSS_APOSTLE_PATTERN",
    "WAVE_MONSTER_WARNING",
    "LOKAGOS_PATTERN",
    "ARCHITECT_LASER_PATTERN",
    "ARCHITECT_MOVE_PATTERN",
    "GOETIA_PATTERN",
    "ABYSS_TREASURE_COMPLETE",
    "SPECIAL_MONSTER_SPAWN",
    "GOLGOTHA_SPECIAL_MONSTER_SPAWN",
];

/// 다른 세션에서도 이어 갈 수 있는 진행.
const RESUMABLE_PROGRESS: &[&str] = &[
    "XP_CHANGED",
    "BUFF_USED",
    "ABANDONED_FEE",
    "ABANDONED_ENTRY",
    "MAGIC_STONE_GAIN",
    "MAGIC_STONE_LOSS",
    "ABANDONED_NU_ACQUISITION",
];

const RANGE_TAKEN: &str = "원본 로그가 이미 다른 기록 대상에 연결되어 있습니다.";
const XP_PER_ESSENCE: f64 = 10_000_000_000.0;
const MAX_SAFE: f64 = 9_007_199_254_740_991.0;

static QUEST_COMMAND: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\[twOverlay\] (?:대장간|골고다|공허) 도전과제 시작").unwrap());
static EVENT_TIME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(\d{1,2})[:시]\s*(\d{1,2})[:분]\s*(\d{1,2})(?:초)?$").unwrap());
static DIGITS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+").unwrap());

/// 소비자 종류. 기록 소비자는 일지·숙제에, 진행 소비자는 HUD에 쓴다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListenerKind {
    Record,
    Progress,
}

/// 기록 소비자 하나의 결과 (기존 `void | false | string`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ListenerOutcome {
    Recorded,
    /// `false`: 기록할 내용이 없음
    NotRecorded,
    /// 이 기록을 이 프로필에 반영하지 않는 사유
    Skipped(String),
}

/// 기록 범위 (기존 `collectRecordEffects`의 문맥과 일지 활동 원본).
#[derive(Clone, Debug, PartialEq)]
pub struct RecordScope<'s> {
    /// 순간 알림(소리 등)을 내도 되는 최신 기록인지
    pub transient: bool,
    /// 기록 시각 (로그 시각, 없으면 감지 시각)
    pub observed_at: f64,
    /// 대기 배정 재생인지
    pub replaying: bool,
    /// 원본 위치 (`source`)
    pub source: Option<&'s Value>,
}

/// 프로필 이벤트 소비자 묶음 (기존 `onProfileEvent`·`onProfileProgress` 등록부).
pub trait ProfileEventConsumers {
    /// 이 이벤트의 소비자 (등록 순서). 비었으면 구독하지 않는 이벤트다.
    fn listeners(&self, event: &str) -> Vec<ListenerKind>;
    /// 기록 소비자를 부른다. commit 뒤 효과는 `effects`에 넣는다.
    fn record(
        &self,
        event: &str,
        index: usize,
        data: &Value,
        scope: &RecordScope,
        effects: &mut Vec<Effect>,
    ) -> Result<ListenerOutcome>;
    /// 진행 소비자를 commit 뒤에 부르는 효과.
    fn progress(&self, event: &str, index: usize, data: &Value, scope: &RecordScope) -> Effect;
    /// 엘소 문구의 포인트 (기존 `parseElsoMessage`). 읽지 못하면 `None`.
    fn elso_points(&self, message: &str) -> Option<f64>;
    /// 획득 줄이 지금 설정으로 일지에 남는지 (기존 `recordsLootLine`).
    fn records_loot_line(&self, data: &Value) -> bool;
    /// 획득 줄을 어느 프로필에 배정하든 일지에 남을 수 있는지 (저장된 모든 프로필의 등록 아이템을 합쳐 본다).
    fn records_loot_line_any(&self, data: &Value) -> bool {
        self.records_loot_line(data)
    }
    /// 마정석을 어느 프로필에 배정하든 일지에 남을 수 있는지. 판단할 수 없으면 `None`.
    fn records_magic_stone_any(&self, _grade: &str) -> Option<bool> {
        None
    }
    /// 한 이벤트의 소비자를 부르기 전. [`Self::abort`]가 부르면 이때 상태로 돌린다 (기존 `withConfirmedWrites`).
    fn begin(&self) {}
    /// 소비자가 실패했거나 기록을 거부했다.
    fn abort(&self) {}
    /// v3.3 이전 숙제 대기 기록 (기존 기록 경로의 `legacy-homework`).
    fn replay_legacy_homework(&self, _value: &Value, _event_id: &str) -> Result<Replayed> {
        Ok(Replayed::Skipped(
            "이전 숙제 기록의 필수 정보가 누락되어 배정할 수 없습니다.".into(),
        ))
    }
}

/// 경험의 정수 교환 개수 (기존 `getEssenceExchangeCount`).
pub fn essence_exchange_count(amount: f64) -> f64 {
    if amount.fract() != 0.0 || amount.abs() > MAX_SAFE || amount >= 0.0 {
        return 0.0;
    }
    let loss = amount.abs();
    if loss < XP_PER_ESSENCE || loss % XP_PER_ESSENCE != 0.0 {
        return 0.0;
    }
    loss / XP_PER_ESSENCE
}

/// JS `Number(value)` (숫자·문자열·불만).
fn js_number(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let t = js::trim(s);
            if t.is_empty() {
                0.0
            } else {
                t.parse().unwrap_or(f64::NAN)
            }
        }
        Some(Value::Bool(b)) => f64::from(u8::from(*b)),
        Some(Value::Null) => 0.0,
        _ => f64::NAN,
    }
}

/// JS `String(value)`.
fn js_string(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Number(n) => js::number_text(n.as_f64().unwrap_or(f64::NAN)),
        Value::Bool(b) => b.to_string(),
        Value::Null => "null".into(),
        Value::Array(_) | Value::Object(_) => js::stringify(v),
    }
}

/// 일지·숙제에 남을 수 있는 이벤트인지. 판단할 수 없으면 `None`(보존한다).
pub fn event_durable(
    consumers: &dyn ProfileEventConsumers,
    event: &str,
    data: Option<&Value>,
) -> Option<bool> {
    match event {
        "XP_CHANGED" => data.map(|d| essence_exchange_count(js_number(d.get("amount"))) > 0.0),
        "ITEM_LOOTED" => data.map(|d| {
            d.get("isOwn") != Some(&Value::Bool(false)) || {
                let message = d
                    .get("message")
                    .filter(|m| !m.is_null())
                    .map_or(String::new(), js_string);
                // 엘소 문구를 읽지 못하면 남는 줄로 본다.
                consumers.elso_points(&message).is_none_or(|p| p > 0.0)
            }
        }),
        _ => {
            let list = consumers.listeners(event);
            (!list.is_empty() && list.iter().all(|k| *k == ListenerKind::Progress)).then_some(false)
        }
    }
}

/// 획득 줄의 모양인지.
fn is_loot_line(data: &Value) -> bool {
    data.get("itemName").is_some_and(Value::is_string)
        && data.get("message").is_some_and(Value::is_string)
        && data.get("isOwn").is_some_and(Value::is_boolean)
        && data.get("count").is_some_and(Value::is_number)
}

/// 줄 귀속을 지금 남길지. 획득 줄은 지금 설정으로 일지에 실제 남는 줄만 남긴다.
pub fn persists_line_owner(
    consumers: &dyn ProfileEventConsumers,
    event: &str,
    data: &Value,
) -> bool {
    if event == "ITEM_LOOTED" && is_loot_line(data) {
        return consumers.records_loot_line(data);
    }
    event_durable(consumers, event, Some(data)).unwrap_or(true)
}

/// 지금 설정으로 이 기록을 반영하면 일지·숙제에 무엇이든 남는지 (기존 `recordsProfileEventNow`).
/// 등록 아이템처럼 설정이 바뀌면 남을 수 있는 줄도 지금 남지 않으면 거짓이다. 판단할 수 없으면 보관 범위를 따른다.
pub fn records_event_now(consumers: &dyn ProfileEventConsumers, payload: &Value) -> bool {
    let event = payload.get("event").and_then(Value::as_str);
    let Some(event) = event
        .filter(|_| payload.get("kind").and_then(Value::as_str) == Some("parsed-profile-event"))
    else {
        return true;
    };
    let data = payload.get("data");
    let now = match (event, data) {
        ("ITEM_LOOTED", Some(d)) if is_loot_line(d) => Some(consumers.records_loot_line_any(d)),
        ("MAGIC_STONE_GAIN", Some(d)) => d
            .get("grade")
            .and_then(Value::as_str)
            .and_then(|g| consumers.records_magic_stone_any(g)),
        _ => None,
    };
    now.or_else(|| event_durable(consumers, event, data))
        .unwrap_or(true)
}

/// 대기 정리용 판정 ([`EventDurability`]).
pub struct ConsumerDurability<'c>(pub &'c dyn ProfileEventConsumers);

impl EventDurability for ConsumerDurability<'_> {
    fn durable(&self, event: &str, data: Option<&Value>) -> Option<bool> {
        event_durable(self.0, event, data)
    }
}

/// 원본 줄 키 (기존 `createChatLogLineKey`).
pub fn chat_log_line_key(date: &str, timestamp: &str, line: &str, offset: &str) -> String {
    let time = DIGITS
        .find_iter(timestamp)
        .map(|m| format!("{:0>2}", m.as_str()))
        .collect::<Vec<_>>()
        .join(":");
    let mut h = Sha256::new();
    h.update(format!("{date}\0{time}\0{offset}\0").as_bytes());
    h.update(line.as_bytes());
    h.finalize().iter().map(|b| format!("{b:02x}")).collect()
}

/// 이벤트의 원본과 ID.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EventOrigin {
    pub source: Option<Map<String, Value>>,
    pub event_id: Option<String>,
    pub legacy_id: Option<String>,
}

/// 지금 해석 중인 원본 줄과 이벤트 순번 (기존 `withProfileLogSource`·`nextProfileLogSource`).
#[derive(Clone, Debug, Default)]
pub struct ProfileLogCursor {
    current: Option<Map<String, Value>>,
    line: Option<String>,
    sequence: u64,
    occurrences: HashMap<String, u64>,
}

impl ProfileLogCursor {
    pub fn new() -> Self {
        Self::default()
    }

    /// 이 원본 줄을 해석하는 동안 순번을 새로 센다. 끝나면 앞의 상태로 돌린다.
    pub fn with_source<T>(
        &mut self,
        source: Option<Map<String, Value>>,
        line: Option<String>,
        work: impl FnOnce(&mut Self) -> T,
    ) -> T {
        let saved = std::mem::replace(
            self,
            ProfileLogCursor {
                current: source,
                line,
                sequence: 0,
                occurrences: HashMap::new(),
            },
        );
        let result = work(self);
        *self = saved;
        result
    }

    /// 지금 줄의 원본 줄 키 (줄이 없으면 `None`). 처음 부르면 만든다.
    pub fn line_key(&mut self, date: &str, timestamp: &str) -> Option<String> {
        let current = self.current.as_mut()?;
        let line = self.line.as_ref()?;
        if !current.get("lineKey").is_some_and(js::truthy) {
            let offset = current.get("start").map_or("undefined".into(), js_string);
            js::set(
                current,
                "lineKey",
                Value::String(chat_log_line_key(date, timestamp, line, &offset)),
            );
        }
        current.get("lineKey").map(js_string)
    }

    pub fn next(&mut self, event: &str, date: &str, timestamp: &str) -> EventOrigin {
        let Some(current) = self.current.as_mut() else {
            return EventOrigin::default();
        };
        if let Some(line) = &self.line
            && !current.get("lineKey").is_some_and(js::truthy)
        {
            let offset = current.get("start").map_or("undefined".into(), js_string);
            js::set(
                current,
                "lineKey",
                Value::String(chat_log_line_key(date, timestamp, line, &offset)),
            );
        }
        let text = |k: &str| current.get(k).map_or("undefined".into(), js_string);
        let legacy_id = format!(
            "live:{}:{}:{event}:{}",
            text("fingerprint"),
            text("start"),
            self.sequence
        );
        self.sequence += 1;
        let occurrence = self.occurrences.entry(event.to_string()).or_insert(0);
        let n = *occurrence;
        *occurrence += 1;
        let line_key = current
            .get("lineKey")
            .filter(|k| js::truthy(k))
            .map(js_string);
        EventOrigin {
            source: Some(current.clone()),
            event_id: Some(match line_key {
                Some(k) => format!("live-line:{k}:{event}:{n}"),
                None => legacy_id.clone(),
            }),
            legacy_id: Some(legacy_id),
        }
    }
}

pub(crate) fn is_quest_command(data: &Value) -> bool {
    data.get("message")
        .and_then(Value::as_str)
        .is_some_and(|m| QUEST_COMMAND.is_match(m))
}

/// 로그 시각 (PC 지역 시각으로 적힌 날짜·시각). 읽지 못하면 NaN (기존 `profileEventTimestamp`).
pub fn profile_event_timestamp(data: &Value, local: &dyn LocalOffset) -> f64 {
    let (Some(date), Some(timestamp)) = (
        data.get("date").and_then(Value::as_str),
        data.get("timestamp").and_then(Value::as_str),
    ) else {
        return f64::NAN;
    };
    let Some(c) = EVENT_TIME.captures(timestamp) else {
        return f64::NAN;
    };
    let part = |i: usize| c[i].parse::<i64>().unwrap_or(99);
    let (h, mi, s) = (part(1), part(2), part(3));
    let b = date.as_bytes();
    if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
        return f64::NAN;
    }
    let (Ok(y), Ok(m), Ok(d)) = (
        date[0..4].parse::<i64>(),
        date[5..7].parse::<i64>(),
        date[8..10].parse::<i64>(),
    ) else {
        return f64::NAN;
    };
    let time_ok = mi < 60 && s < 60 && (h < 24 || (h == 24 && mi == 0 && s == 0));
    if !(1..=12).contains(&m) || d < 1 || d > last_day_of_month(y, m) || !time_ok {
        return f64::NAN;
    }
    let local_ms = days_from_civil(y, m, d) * 86_400_000 + ((h * 60 + mi) * 60 + s) * 1000;
    let guess = local_ms - i64::from(local.offset_minutes(local_ms)) * 60_000;
    (local_ms - i64::from(local.offset_minutes(guess)) * 60_000) as f64
}

/// 대기·실시간 기록으로 보관하는 파서 이벤트.
struct ParsedEvent<'v> {
    event: &'v str,
    data: &'v Value,
    session_id: Option<&'v str>,
    observed_at: f64,
    source: Option<&'v Value>,
}

fn read_parsed_event<'v>(
    consumers: &dyn ProfileEventConsumers,
    value: &'v Value,
) -> Result<ParsedEvent<'v>> {
    let invalid = || ProfileError::Message("지원하지 않는 프로필 대기 기록입니다.".into());
    let o = value.as_object().ok_or_else(invalid)?;
    let event = o.get("event").and_then(Value::as_str).unwrap_or_default();
    let data = o
        .get("data")
        .filter(|d| js::truthy(d))
        .ok_or_else(invalid)?;
    let observed_at = o
        .get("observedAt")
        .and_then(Value::as_f64)
        .filter(|f| f.is_finite());
    if o.get("kind").and_then(Value::as_str) != Some("parsed-profile-event")
        || o.get("version").and_then(Value::as_f64) != Some(1.0)
        || (consumers.listeners(event).is_empty() && !MECHANIC_ALERT_EVENTS.contains(&event))
        || !data.get("date").is_some_and(Value::is_string)
        || !data.get("timestamp").is_some_and(Value::is_string)
        || observed_at.is_none()
    {
        return Err(invalid());
    }
    Ok(ParsedEvent {
        event,
        data,
        session_id: o
            .get("sessionId")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty()),
        observed_at: observed_at.unwrap(),
        source: o.get("source").filter(|s| js::truthy(s)),
    })
}

/// 파서 이벤트 반영 (기존 `replay`·`replayProfileParserEvent`).
pub struct ParsedEventReplay<'c> {
    pub consumers: &'c dyn ProfileEventConsumers,
    pub local: &'c dyn LocalOffset,
}

enum RecordAbort {
    NoRecorded,
    Skipped(String),
    Error(ProfileError),
}

impl From<rusqlite::Error> for RecordAbort {
    fn from(e: rusqlite::Error) -> Self {
        RecordAbort::Error(e.into())
    }
}

impl From<ProfileError> for RecordAbort {
    fn from(e: ProfileError) -> Self {
        RecordAbort::Error(e)
    }
}

impl ParsedEventReplay<'_> {
    fn record(
        &mut self,
        store: &ProfileStore,
        event: &ParsedEvent,
        event_id: &str,
        current: bool,
        pending_assignment: bool,
    ) -> std::result::Result<Replayed, RecordAbort> {
        let owner = store.record_profile();
        if let Some(source) = event.source {
            let line_key = source
                .get("lineKey")
                .filter(|k| js::truthy(k))
                .map(js_string);
            let fingerprint = source
                .get("fingerprint")
                .filter(|f| js::truthy(f))
                .map(js_string);
            let start = source
                .get("start")
                .and_then(Value::as_f64)
                .filter(|f| f.fract() == 0.0 && f.abs() <= MAX_SAFE);
            // 처리 구간이 먼저다: 무시했거나 다른 프로필이 반영한 줄은 이 프로필에 기록하지 않는다.
            if let (Some(fp), Some(start)) = (&fingerprint, start)
                && let Some((state, profile)) = store.range_at(fp, start as i64)?
                && (state != "applied" || profile != owner)
            {
                let short = tw_core::profile_diag::short_id;
                tw_core::profile_diag::transition(
                    "record-range",
                    &format!("skipped:{state}"),
                    Some(format!(
                        "range-profile={} profile={}",
                        short(profile.as_deref()),
                        short(owner.as_deref())
                    )),
                );
                return Ok(if pending_assignment {
                    Replayed::Skipped(RANGE_TAKEN.into())
                } else {
                    Replayed::Applied(Vec::new())
                });
            }
            let accepted = match &line_key {
                Some(k) => {
                    let date = event
                        .data
                        .get("date")
                        .and_then(Value::as_str)
                        .unwrap_or_default();
                    let persist = persists_line_owner(self.consumers, event.event, event.data);
                    store.claim_log_line(k, date, owner.as_deref(), persist)?
                }
                None => {
                    let src = LogSource::from_json(source).ok_or(ProfileError::InvalidLogSource)?;
                    store.claim_log_range(&src, owner.as_deref())?
                }
            };
            if !accepted {
                let existing = match &line_key {
                    Some(k) => store.line_owner(k)?,
                    None => None,
                };
                if pending_assignment && existing.is_none_or(|p| p != owner) {
                    return Ok(Replayed::Skipped(RANGE_TAKEN.into()));
                }
                return Ok(Replayed::Applied(Vec::new()));
            }
        }
        let listeners = self.consumers.listeners(event.event);
        let has_progress = current && listeners.contains(&ListenerKind::Progress);
        if has_progress && let Some(owner) = &owner {
            store.stage_runtime_event(owner, event_id)?;
        }
        let timestamp = profile_event_timestamp(event.data, self.local);
        let age = store.options.clock.now_ms() as f64 - timestamp;
        let scope = RecordScope {
            transient: current && (-5000.0..10000.0).contains(&age),
            observed_at: if timestamp.is_finite() {
                timestamp
            } else {
                event.observed_at
            },
            replaying: pending_assignment,
            source: event.source,
        };
        self.consumers.begin();
        let result = self.call_listeners(event, &listeners, &scope, current, has_progress);
        if result.is_err() {
            self.consumers.abort();
        }
        result.map(Replayed::Applied)
    }

    fn call_listeners(
        &mut self,
        event: &ParsedEvent,
        listeners: &[ListenerKind],
        scope: &RecordScope,
        current: bool,
        has_progress: bool,
    ) -> std::result::Result<Vec<Effect>, RecordAbort> {
        let pending_assignment = scope.replaying;
        let mut effects = Vec::new();
        let mut recorded = has_progress;
        for (index, kind) in listeners.iter().enumerate() {
            match kind {
                ListenerKind::Record => {
                    let outcome = self.consumers.record(
                        event.event,
                        index,
                        event.data,
                        scope,
                        &mut effects,
                    )?;
                    if pending_assignment && let ListenerOutcome::Skipped(reason) = outcome {
                        return Err(RecordAbort::Skipped(reason));
                    }
                    recorded |= outcome != ListenerOutcome::NotRecorded;
                }
                ListenerKind::Progress if current => {
                    let effect = self
                        .consumers
                        .progress(event.event, index, event.data, scope);
                    effects.push(effect);
                }
                ListenerKind::Progress => {}
            }
        }
        if pending_assignment && !recorded {
            return Err(RecordAbort::NoRecorded);
        }
        Ok(effects)
    }
}

impl ProfileReplay for ParsedEventReplay<'_> {
    fn records_now(&self, payload: &Value) -> bool {
        records_event_now(self.consumers, payload)
    }

    fn replay(
        &mut self,
        store: &ProfileStore,
        current_session: Option<&str>,
        payload: &Value,
        event_id: &str,
        pending_assignment: bool,
    ) -> Result<Replayed> {
        if payload.get("kind").and_then(Value::as_str) == Some("legacy-homework") {
            let value = payload.get("value").cloned().unwrap_or(Value::Null);
            return self.consumers.replay_legacy_homework(&value, event_id);
        }
        let event = read_parsed_event(self.consumers, payload)?;
        if MECHANIC_ALERT_EVENTS.contains(&event.event) {
            return Ok(Replayed::Applied(Vec::new()));
        }
        let current = event.session_id.is_some() && event.session_id == current_session;
        if !pending_assignment {
            return self
                .record(store, &event, event_id, current, false)
                .map_err(|e| match e {
                    RecordAbort::Error(e) => e,
                    RecordAbort::Skipped(m) => ProfileError::Message(m),
                    RecordAbort::NoRecorded => {
                        ProfileError::Message("기록할 내용이 없습니다.".into())
                    }
                });
        }
        // 대기 배정에서 거부되거나 기록할 내용이 없는 이벤트는 원본 귀속과 화면 효과를 남기지 않는다.
        match store.transaction(|| self.record(store, &event, event_id, current, true)) {
            Ok(r) => Ok(r),
            Err(RecordAbort::NoRecorded) => Ok(Replayed::Applied(Vec::new())),
            Err(RecordAbort::Skipped(m)) => Ok(Replayed::Skipped(m)),
            Err(RecordAbort::Error(e)) => Err(e),
        }
    }
}

/// 확정된 기록의 HUD만 재생한다. 새 게임에서는 이어 갈 수 있는 진행만 재생한다 (기존 `recoverProfileProgress`).
pub fn recover_progress(
    consumers: &dyn ProfileEventConsumers,
    local: &dyn LocalOffset,
    value: &Value,
    session_id: Option<&str>,
) -> Result<()> {
    let event = read_parsed_event(consumers, value)?;
    if event.session_id != session_id && !RESUMABLE_PROGRESS.contains(&event.event) {
        return Ok(());
    }
    let timestamp = profile_event_timestamp(event.data, local);
    let scope = RecordScope {
        transient: false,
        observed_at: if timestamp.is_finite() {
            timestamp
        } else {
            event.observed_at
        },
        replaying: true,
        source: None,
    };
    let mut effects = Vec::new();
    for (index, kind) in consumers.listeners(event.event).into_iter().enumerate() {
        if kind == ListenerKind::Progress {
            effects.push(consumers.progress(event.event, index, event.data, &scope));
        }
    }
    super::service::run_effects(effects);
    Ok(())
}

/// 파서 이벤트 하나를 프로필 기록 경로에 넣는다 (기존 `onProfileEvent`의 다리).
///
/// `live`가 있으면(실시간 읽기의 한 줄) 기록을 거기에 모으고, 없으면 바로 배급한다.
/// `observed_at`은 감지 시각(`Date.now`)이다.
#[allow(clippy::too_many_arguments)]
pub fn route_event(
    service: &mut ProfileService,
    consumers: &dyn ProfileEventConsumers,
    local: &dyn LocalOffset,
    cursor: &mut ProfileLogCursor,
    event: &str,
    data: &Value,
    observed_at: f64,
    live: Option<&mut Vec<LiveRecord>>,
) -> Result<()> {
    if consumers.listeners(event).is_empty() || (event == "NORMAL_CHAT" && !is_quest_command(data))
    {
        return Ok(());
    }
    let date = data.get("date").map_or("undefined".into(), js_string);
    let timestamp = data.get("timestamp").map_or("undefined".into(), js_string);
    let origin = cursor.next(event, &date, &timestamp);
    let unassigned = origin
        .source
        .as_ref()
        .is_some_and(|s| s.get("unassigned").is_some_and(js::truthy));
    let store = service.store;
    let primary = match &origin.event_id {
        Some(id) => store.event_record_state(id)?,
        None => None,
    };
    let state = match (&primary, &origin.legacy_id) {
        (Some(s), _) => Some(s.clone()),
        (None, Some(legacy)) if origin.legacy_id != origin.event_id => {
            store.event_record_state(legacy)?
        }
        _ => None,
    };
    if let Some(state) = state {
        match live {
            Some(line) => {
                if !state.resolved {
                    let id = if primary.is_some() {
                        origin.event_id.clone()
                    } else {
                        origin.legacy_id.clone()
                    };
                    line.push(LiveRecord {
                        payload: None,
                        occurred_at: observed_at,
                        event_id: id.unwrap_or_default(),
                        unassigned,
                        hud_only: false,
                    });
                }
            }
            None => {
                let mut replay = ParsedEventReplay { consumers, local };
                service.retry_live_records(&state, &mut replay)?;
            }
        }
        return Ok(());
    }
    // 대기 행 없이 바로 반영한 줄은 프로필별 읽은 범위로 거른다.
    // 진단: 거름·미배정은 오류 없이 HUD·일지에서 빠진다. 선택된 상태에서 새 줄이 계속 여기로 빠지면 멈춘 것처럼 보인다.
    let note = |state: &str| {
        tw_core::profile_diag::transition(
            "live-source",
            state,
            Some(format!(
                "event={event} profile={}",
                tw_core::profile_diag::short_id(service.selected_profile_id().as_deref())
            )),
        );
    };
    let source = origin.source.as_ref();
    if let Some(src) = source {
        let fp = src
            .get("fingerprint")
            .filter(|f| js::truthy(f))
            .map(js_string);
        let start = src
            .get("start")
            .and_then(Value::as_f64)
            .filter(|f| f.fract() == 0.0 && f.abs() <= MAX_SAFE);
        if let (Some(fp), Some(start)) = (fp, start)
            && store.applied_range_covers(&fp, start as i64)?
        {
            note("skipped:range-already-applied");
            return Ok(());
        }
        // 처리 구간이 지워진 줄(파일 교체 뒤 처음부터 다시 읽음)도 일지·숙제에 남는 줄이면 줄 귀속으로 거른다.
        if let Some(k) = src.get("lineKey").filter(|k| js::truthy(k)).map(js_string)
            && store.line_applied_live(&k)?
        {
            note("skipped:line-already-applied");
            return Ok(());
        }
    }
    note(if unassigned {
        "unassigned-source"
    } else {
        "owned"
    });
    let hud_only =
        event == "XP_CHANGED" && event_durable(consumers, event, Some(data)) == Some(false);
    // 소유자를 확정할 수 없는 줄의 경험치는 배정해도 HUD에 재생하지 않으므로 남기지 않는다.
    if hud_only && unassigned {
        return Ok(());
    }
    let session_id = if unassigned {
        None
    } else {
        service.current_session_id().map(String::from)
    };
    let mut payload = Map::new();
    payload.insert("kind".into(), Value::from("parsed-profile-event"));
    payload.insert("version".into(), Value::from(1));
    payload.insert("event".into(), Value::from(event));
    payload.insert("data".into(), data.clone());
    payload.insert("observedAt".into(), js::num(observed_at));
    payload.insert(
        "sessionId".into(),
        session_id.map_or(Value::Null, Value::from),
    );
    if let Some(src) = &origin.source {
        payload.insert("source".into(), Value::Object(src.clone()));
    }
    let payload = Value::Object(payload);
    match (live, &origin.event_id) {
        (Some(line), Some(id)) => line.push(LiveRecord {
            payload: Some(payload),
            occurred_at: observed_at,
            event_id: id.clone(),
            unassigned,
            hud_only,
        }),
        _ => {
            let id = origin
                .event_id
                .clone()
                .unwrap_or_else(|| store.options.ids.new_uuid());
            let mut replay = ParsedEventReplay { consumers, local };
            service.dispatch(&payload, &mut replay, observed_at, Some(&id), unassigned)?;
        }
    }
    Ok(())
}
