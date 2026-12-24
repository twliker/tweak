//! 기능 계약 — 로그 이벤트의 일지·숙제 기록 (기존 `modules/chatLogProcessor.ts`의 `onProfileEvent` 소비자)
//!
//! - 입장료·SEED·득템·엘소·금화 주머니·마정석·경험의 정수 교환을 지금 귀속 프로필의 일지에 남긴다. 자동 기록 행에는 원본 로그의
//!   파일과 줄 시작 위치를 함께 남긴다(다시 분석할 때 그 줄과 짝을 맞춘다).
//! - 숙제 이벤트는 체크리스트 대기 규칙으로 반영하고, 바뀐 체크리스트를 같은 쓰기 묶음에 저장한다([`ChecklistSession`]).
//!   반영하지 않는 사유는 그대로 돌려준다(대기 배정에서 그 기록을 대기에 남긴다).
//! - 득템 알림·팔색조 5회차 알림은 최신 기록일 때만 commit 뒤에 낸다([`RecordNotifier`]).
//! - 기록 실패는 오류로 돌려주어 그 묶음을 되돌린다. 되돌릴 때 메모리의 체크리스트도 되돌린다.
//! - 회귀: `tests/recording_golden.rs` (기존 앱의 파서부터 DB까지 같은 줄을 넣어 DB 전체를 비교).

use std::cell::RefCell;
use std::rc::Rc;

use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};
use tw_core::chat::content::Field;
use tw_core::chat::{ChatEvent, ChatEventKind};
use tw_core::homework_events::{EventFields, is_homework_event, resolve_homework_event};
use tw_core::local_time::{LocalOffset, days_from_civil};
use tw_core::loot::matches_registered_loot;
use tw_core::loot_record::{
    format_loot_diary_content, format_seed_amount, gold_pouch_seed_amount, group_thousands,
    loot_item_record, normalize_notification_keywords, parse_elso_message, records_loot_line,
};

use crate::checklist::{
    Character, Checklist, ChecklistClock, ChecklistDiary, ChecklistEnv, ChecklistState, Completion,
    DetectedHomework, DiaryHomeworkStats, LateProgress,
};
use crate::diary::{ActivityKind, CompletionIdentity, DiaryDb, HomeworkKind, LateHomeworkProgress};
use crate::profiles::keys::{PROFILE_SETTING_KEYS, SHARED_SETTING_KEYS};
use crate::profiles::parser_events::{ListenerOutcome, RecordScope, essence_exchange_count};
use crate::profiles::service::Effect;
use crate::profiles::{ProfileError, ProfileStore, ProfileUpdate, Result};

/// 파서 이벤트의 이름과 값 (기존 파서가 내는 객체와 키 순서가 같다).
pub fn event_json(event: &ChatEvent) -> (&'static str, Value) {
    let mut m = Map::new();
    let base = |m: &mut Map<String, Value>| {
        m.insert("date".into(), json!(event.date));
        m.insert("timestamp".into(), json!(event.timestamp));
    };
    match &event.kind {
        ChatEventKind::RewardChat { message, color } => {
            base(&mut m);
            m.insert("message".into(), json!(message));
            m.insert("color".into(), json!(color));
        }
        ChatEventKind::ItemLooted { message, item } => {
            base(&mut m);
            m.insert("message".into(), json!(message));
            m.insert("itemName".into(), json!(item.item_name));
            m.insert("count".into(), json!(item.count));
            m.insert("source".into(), json!(item.source.key()));
            m.insert("isOwn".into(), json!(item.is_own));
        }
        ChatEventKind::SeedGained { message, amount }
        | ChatEventKind::XpChanged { message, amount } => {
            base(&mut m);
            m.insert("amount".into(), json!(amount));
            m.insert("message".into(), json!(message));
        }
        ChatEventKind::TradeShout {
            sender,
            message,
            kind,
        } => {
            base(&mut m);
            m.insert("sender".into(), json!(sender));
            m.insert("message".into(), json!(message));
            m.insert("shoutKind".into(), json!(kind.key()));
        }
        ChatEventKind::NormalChat {
            sender,
            message,
            color,
        } => {
            base(&mut m);
            m.insert("sender".into(), json!(sender));
            m.insert("message".into(), json!(message));
            m.insert("color".into(), json!(color));
        }
        ChatEventKind::Content(c) => {
            let fields: Vec<(&str, Value)> = c
                .fields
                .iter()
                .map(|(k, f)| {
                    let v = match f {
                        Field::Int(n) => json!(n),
                        Field::Text(s) => json!(s),
                        Field::Bool(b) => json!(b),
                        Field::TextList(l) => json!(l),
                    };
                    (*k, v)
                })
                .collect();
            let message = ("message", json!(c.message));
            let put = |m: &mut Map<String, Value>, list: Vec<(&str, Value)>| {
                for (k, v) in list {
                    m.insert(k.into(), v);
                }
            };
            match c.name {
                // 보급 탈환 지시는 값이 앞에 온다.
                "SUPPLY_RECAPTURE" => {
                    put(&mut m, fields);
                    base(&mut m);
                    put(&mut m, vec![message]);
                }
                name => {
                    base(&mut m);
                    let message_first = MESSAGE_FIRST.contains(&name);
                    if message_first {
                        put(&mut m, vec![message.clone()]);
                    }
                    put(&mut m, fields);
                    if !message_first {
                        put(&mut m, vec![message]);
                    }
                }
            }
        }
    }
    (event.kind.name(), Value::Object(m))
}

/// 기존 파서가 `message`를 값보다 먼저 쓰는 이벤트.
const MESSAGE_FIRST: &[&str] = &["ORIGIN_OF_DOOM_ACTIVITY"];

struct Fields<'v>(&'v Value);

impl EventFields for Fields<'_> {
    fn number(&self, key: &str) -> Option<f64> {
        self.0.get(key)?.as_f64()
    }
    fn text(&self, key: &str) -> Option<&str> {
        self.0.get(key)?.as_str()
    }
    fn flag(&self, key: &str) -> Option<bool> {
        self.0.get(key)?.as_bool()
    }
}

fn text<'v>(data: &'v Value, key: &str) -> &'v str {
    data.get(key).and_then(Value::as_str).unwrap_or_default()
}

fn number(data: &Value, key: &str) -> f64 {
    data.get(key).and_then(Value::as_f64).unwrap_or(f64::NAN)
}

/// 안전한 정수.
fn safe_integer(f: f64) -> Option<i64> {
    (f.fract() == 0.0 && f.abs() <= 9_007_199_254_740_991.0).then_some(f as i64)
}

/// `12시 03분 05초` → `12:03:05`
fn time_only(timestamp: &str) -> String {
    timestamp
        .replace(' ', "")
        .replace(['시', '분'], ":")
        .replacen('초', "", 1)
}

/// 같은 채팅 줄을 다시 처리해도 같은 숙제 이벤트 ID (기존 `createHomeworkSourceEventId`).
pub fn homework_source_event_id(event: &str, homework_id: &str, data: &Value) -> String {
    let key = crate::js::stringify(&json!([
        event,
        homework_id,
        text(data, "date"),
        text(data, "timestamp"),
        text(data, "message")
    ]));
    Sha256::digest(key.as_bytes())
        .iter()
        .take(16)
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// 채팅 줄의 시각 (PC 지역 시각). 읽지 못하면 지금 (기존 `parseHomeworkSourceTimestamp`).
pub fn homework_source_timestamp(data: &Value, local: &dyn LocalOffset, now: f64) -> f64 {
    let digits = |s: &str, max: usize| -> Option<i64> {
        (!s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_digit()))
            .then(|| s.parse().ok())
            .flatten()
    };
    let date: Vec<&str> = text(data, "date").split('-').collect();
    let [y, m, d] = date[..] else { return now };
    let (Some(y), Some(m), Some(d)) = (
        digits(y, 4).filter(|_| y.len() == 4),
        digits(m, 2),
        digits(d, 2),
    ) else {
        return now;
    };
    static TIME: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
        regex::Regex::new(r"([0-9]{1,2})\s*시\s*([0-9]{1,2})\s*분\s*([0-9]{1,2})\s*초").unwrap()
    });
    let Some(t) = TIME.captures(text(data, "timestamp")) else {
        return now;
    };
    let part = |i: usize| t[i].parse::<i64>().unwrap_or(0);
    let month = y * 12 + m - 1;
    let days = days_from_civil(month.div_euclid(12), month.rem_euclid(12) + 1, 1) + d - 1;
    let wall = days * 86_400_000 + ((part(1) * 60 + part(2)) * 60 + part(3)) * 1000;
    let guess = wall - i64::from(local.offset_minutes(wall)) * 60_000;
    (wall - i64::from(local.offset_minutes(guess)) * 60_000) as f64
}

fn loot_line_records(data: &Value, keywords: &[String]) -> bool {
    records_loot_line(
        text(data, "itemName"),
        number(data, "count"),
        data.get("isOwn") == Some(&Value::Bool(true)),
        text(data, "message"),
        keywords,
    )
}

// ---- 체크리스트 ----

/// 저장소 시계로 본 체크리스트 시각 (보정 시계와 PC 시계).
pub struct StoreClock<'s>(pub &'s ProfileStore<'s>);

impl ChecklistClock for StoreClock<'_> {
    fn now(&self) -> f64 {
        self.0.options.clock.stamp().utc_ms as f64
    }
    fn to_corrected(&self, local_ms: f64) -> f64 {
        let stamp = self.0.options.clock.stamp();
        if stamp.source != "internet" || !local_ms.is_finite() {
            return local_ms;
        }
        local_ms + (stamp.utc_ms as f64 - self.wall())
    }
    fn wall(&self) -> f64 {
        self.0.options.clock.now_ms() as f64
    }
}

/// 일지 DB를 쓰는 체크리스트 일지. 실패는 남겨 두었다가 [`ChecklistSession`]이 오류로 돌려준다.
struct SessionDiary<'d> {
    db: &'d DiaryDb,
    now: i64,
    error: Option<ProfileError>,
}

impl SessionDiary<'_> {
    fn done(&mut self, r: crate::diary::Result<bool>) -> bool {
        match r {
            Ok(v) => v,
            Err(e) => {
                self.error.get_or_insert(e.into());
                false
            }
        }
    }
}

fn kind_of(kind: &str) -> HomeworkKind {
    if kind == "weekly" {
        HomeworkKind::Weekly
    } else {
        HomeworkKind::Daily
    }
}

fn identity(c: &Completion) -> CompletionIdentity {
    CompletionIdentity {
        item_id: c.item_id.clone(),
        completed_at: c.completed_at as i64,
        cycle_start: c.cycle_start as i64,
    }
}

impl ChecklistDiary for SessionDiary<'_> {
    fn snapshot_homework_cycle_base(
        &mut self,
        item_id: &str,
        cycle_start: f64,
        count: f64,
    ) -> bool {
        let r = self
            .db
            .snapshot_homework_cycle_base(item_id, cycle_start as i64, count, self.now);
        self.done(r)
    }
    fn record_homework_completion(
        &mut self,
        date: &str,
        completion: &Completion,
        name: &str,
        category: &str,
        kind: &str,
    ) -> bool {
        let r = self.db.record_homework_completion(
            date,
            &identity(completion),
            name,
            category,
            kind_of(kind),
        );
        self.done(r)
    }
    fn cancel_homework_completion(&mut self, completion: &Completion, cancelled_at: f64) -> bool {
        let r = self
            .db
            .cancel_homework_completion(&identity(completion), cancelled_at as i64);
        self.done(r)
    }
    fn remove_homework_log(&mut self, date: &str, content_id: &str) -> bool {
        // 지울 행이 없어도 성공이다.
        let r = self.db.remove_homework_log(date, content_id).map(|_| true);
        self.done(r)
    }
    fn update_homework_stats(&mut self, date: &str, s: &DiaryHomeworkStats) -> bool {
        let r = self.db.update_homework_stats(
            date,
            s.daily_done,
            s.daily_total,
            s.weekly_done,
            s.weekly_total,
        );
        self.done(r)
    }
    fn is_homework_replay_excluded(&mut self, profile: &str, item: &str, timestamp: f64) -> bool {
        match self
            .db
            .is_homework_replay_excluded(profile, item, timestamp as i64)
        {
            Ok(v) => v,
            Err(e) => {
                self.error.get_or_insert(e.into());
                false
            }
        }
    }
    fn record_late_homework_progress(
        &mut self,
        i: &LateProgress,
    ) -> std::result::Result<bool, String> {
        let input = LateHomeworkProgress {
            item_id: i.item_id.clone(),
            source_key: i.source_key.clone(),
            count: i.count as i64,
            is_increment: i.is_increment,
            occurred_at: i.occurred_at as i64,
            cycle_start: i.cycle_start as i64,
            cycle_end: i.cycle_end as i64,
            max_count: i.max_count as i64,
            name: i.name.clone(),
            category: i.category.as_str().unwrap_or_default().to_string(),
            kind: kind_of(&i.kind),
        };
        self.db
            .record_late_homework_progress(&input)
            .map_err(|e| e.to_string())
    }
}

/// 한 프로필의 체크리스트를 메모리에 두고 저장소에 쓴다 (기존 설정 캐시의 숙제 부분).
///
/// 저장 실패·묶음 취소 뒤에는 [`Self::refresh`]로 저장소 값을 다시 읽는다.
pub struct ChecklistSession<'s> {
    store: &'s ProfileStore<'s>,
    local: &'s dyn LocalOffset,
    /// 기록 한 줄마다 [`Self::begin`]이 잡아 두므로 내용을 복사하지 않고 함께 쓴다.
    loaded: RefCell<Option<(String, Rc<Checklist>)>>,
    checkpoint: RefCell<Option<(String, Rc<Checklist>)>>,
    detected: Rc<RefCell<Option<DetectedHomework>>>,
}

impl<'s> ChecklistSession<'s> {
    pub fn new(store: &'s ProfileStore<'s>, local: &'s dyn LocalOffset) -> Self {
        ChecklistSession {
            store,
            local,
            loaded: RefCell::new(None),
            checkpoint: RefCell::new(None),
            detected: Rc::default(),
        }
    }

    /// 다음에 쓸 때 저장소에서 다시 읽는다.
    pub fn refresh(&self) {
        *self.loaded.borrow_mut() = None;
    }

    /// 여러 소비자를 부르기 전 상태를 잡아 둔다 (기존 `withConfirmedWrites`).
    pub fn begin(&self) {
        *self.checkpoint.borrow_mut() = self.loaded.borrow().clone();
    }

    /// 잡아 둔 상태로 돌린다.
    pub fn abort(&self) {
        *self.loaded.borrow_mut() = self.checkpoint.borrow_mut().take();
    }

    /// 오늘 요약에 보일 최근 자동 감지 숙제.
    pub fn detected(&self) -> Option<DetectedHomework> {
        self.detected.borrow().clone()
    }

    pub fn restore_detected(&self, value: Option<DetectedHomework>) {
        *self.detected.borrow_mut() = value;
    }

    fn load(&self, profile: &str) -> Result<Checklist> {
        if let Some((id, c)) = self.loaded.borrow().as_ref()
            && id == profile
        {
            return Ok(Checklist::clone(c));
        }
        let projection = self.store.projection(profile)?;
        let name = self
            .store
            .list(false)?
            .into_iter()
            .find(|p| p.id == profile)
            .map(|p| p.name)
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "기본 프로필".into());
        Ok(Checklist::new(ChecklistState {
            items: projection.homework,
            presets: vec![Character {
                id: profile.into(),
                name,
            }],
            selected: Some(profile.into()),
            pending: projection
                .pending_homeworks
                .as_array()
                .cloned()
                .unwrap_or_default(),
            last_reset_check: projection.last_contents_reset_check,
            auto_assign_single: Some(true),
        }))
    }

    /// 체크리스트를 고치고 바뀌었으면 저장한다. 돌려주는 효과는 commit 뒤에 실행한다(최근 감지 표시).
    pub fn edit<T>(
        &self,
        profile: &str,
        f: impl FnOnce(&mut Checklist, &mut ChecklistEnv) -> crate::checklist::Result<T>,
    ) -> Result<(T, Vec<Effect>)> {
        let mut checklist = self.load(profile)?;
        let before = checklist.state.clone();
        let clock = StoreClock(self.store);
        let mut diary = SessionDiary {
            db: self.store.db,
            now: self.store.options.clock.now_ms(),
            error: None,
        };
        let options = self.store.options;
        let mut new_id = |prefix: &str| format!("{prefix}-{}", options.ids.new_uuid());
        let result = {
            let mut env = ChecklistEnv {
                clock: &clock,
                local: self.local,
                diary: &mut diary,
                profile_id: self.store.record_profile(),
                new_id: &mut new_id,
            };
            f(&mut checklist, &mut env)
        };
        if let Some(e) = diary.error {
            return Err(e);
        }
        let value = result.map_err(|e| ProfileError::Message(e.to_string()))?;
        if checklist.state != before {
            self.save(profile, &checklist)?;
        }
        let mut effects: Vec<Effect> = Vec::new();
        if let Some(d) = checklist.latest_detected.take() {
            let slot = self.detected.clone();
            effects.push(Box::new(move || {
                let mut slot = slot.borrow_mut();
                if slot.as_ref().is_none_or(|l| l.timestamp <= d.timestamp) {
                    *slot = Some(d);
                }
            }));
        }
        *self.loaded.borrow_mut() = Some((profile.to_string(), Rc::new(checklist)));
        Ok((value, effects))
    }

    /// 오늘 요약용: 숙제 항목, 캐릭터(= 프로필), 최근 자동 감지 한 줄. 상태는 바꾸지 않는다.
    pub fn summary_source(
        &self,
        profile: &str,
    ) -> Result<(
        Vec<Value>,
        Character,
        Option<crate::checklist::DetectedSummary>,
    )> {
        let detected = self.detected();
        let (out, _) = self.edit(profile, move |c, env| {
            c.latest_detected = detected;
            let summary = c.latest_detected_summary(env, env.clock.now());
            let character = c.state.presets.first().cloned().unwrap_or(Character {
                id: profile.to_string(),
                name: "기본 프로필".into(),
            });
            Ok((c.state.items.clone(), character, summary))
        })?;
        Ok(out)
    }

    /// 지난 주기 숙제를 초기화한다 (프로필 선택 뒤, 주기 확인).
    pub fn check_reset(&self, profile: &str) -> Result<Vec<Effect>> {
        Ok(self.edit(profile, |c, env| c.check_reset(env))?.1)
    }

    fn save(&self, profile: &str, checklist: &Checklist) -> Result<()> {
        let projection = self.store.projection(profile)?;
        let pick = |keys: &[&str]| -> Map<String, Value> {
            keys.iter()
                .filter_map(|k| Some((k.to_string(), projection.values.get(*k)?.clone())))
                .collect()
        };
        self.store.save_projection(
            profile,
            &ProfileUpdate {
                settings: pick(&PROFILE_SETTING_KEYS),
                shared: pick(&SHARED_SETTING_KEYS),
                homework: checklist.items_json(),
                pending_homeworks: Some(Value::Array(checklist.pending_json())),
                last_contents_reset_check: checklist.state.last_reset_check.clone(),
            },
        )
    }
}

// ---- 기록 소비자 ----

/// commit 뒤 알림.
pub trait RecordNotifier {
    /// 등록 아이템 획득 알림.
    fn loot(&self, message: &str, item_name: &str, count: f64);
    /// 팔색조 언덕 SS 5회차 진입 알림.
    fn pitta(&self);
}

/// 일지·숙제 기록 소비자.
pub struct DiaryRecorder<'s> {
    store: &'s ProfileStore<'s>,
    pub checklist: Rc<ChecklistSession<'s>>,
    notifier: Rc<dyn RecordNotifier>,
    local: &'s dyn LocalOffset,
    active_profile: Box<dyn Fn() -> Option<String> + 's>,
}

impl<'s> DiaryRecorder<'s> {
    pub fn new(
        store: &'s ProfileStore<'s>,
        checklist: Rc<ChecklistSession<'s>>,
        notifier: Rc<dyn RecordNotifier>,
        local: &'s dyn LocalOffset,
        active_profile: Box<dyn Fn() -> Option<String> + 's>,
    ) -> Self {
        DiaryRecorder {
            store,
            checklist,
            notifier,
            local,
            active_profile,
        }
    }

    /// 기록 소비자가 있는 이벤트인지 (이벤트마다 하나다).
    pub fn handles(event: &str) -> bool {
        matches!(
            event,
            "ABANDONED_FEE" | "SEED_GAINED" | "ITEM_LOOTED" | "MAGIC_STONE_GAIN" | "XP_CHANGED"
        ) || is_homework_event(event)
    }

    fn setting(&self, profile: &str, key: &str) -> Result<Value> {
        Ok(match self.store.setting(profile, key)? {
            Value::Null => self
                .store
                .options
                .defaults
                .values
                .get(key)
                .cloned()
                .unwrap_or(Value::Null),
            v => v,
        })
    }

    fn loot_keywords(&self) -> Result<Vec<String>> {
        let Some(profile) = self
            .store
            .record_profile()
            .or_else(|| (self.active_profile)())
        else {
            return Ok(Vec::new());
        };
        Ok(self
            .setting(&profile, "lootKeywords")?
            .as_array()
            .map(|l| {
                l.iter()
                    .filter_map(Value::as_str)
                    .map(String::from)
                    .collect()
            })
            .unwrap_or_default())
    }

    fn clean_keywords(&self) -> Result<Vec<String>> {
        Ok(normalize_notification_keywords(
            self.loot_keywords()?.iter().map(String::as_str),
        ))
    }

    /// 획득 줄이 지금 설정으로 일지에 남는지 (줄 귀속 판단). 설정을 읽지 못하면 남는 것으로 본다.
    pub fn records_loot_line(&self, data: &Value) -> bool {
        self.clean_keywords()
            .map_or(true, |keywords| loot_line_records(data, &keywords))
    }

    /// 저장된 모든 프로필과 지금 프로필의 등록 아이템. 미배정 기록은 어느 프로필에 배정될지 모른다.
    fn any_profile_keywords(&self) -> Vec<String> {
        let mut values: Vec<Value> = Vec::new();
        if let Some(profile) = (self.active_profile)() {
            values.extend(self.setting(&profile, "lootKeywords").ok());
        }
        values.extend(
            self.store
                .setting_values("lootKeywords")
                .unwrap_or_default(),
        );
        normalize_notification_keywords(
            values
                .iter()
                .filter_map(Value::as_array)
                .flatten()
                .filter_map(Value::as_str),
        )
    }

    /// 획득 줄을 어느 프로필에 배정하든 일지에 남을 수 있는지.
    pub fn records_loot_line_any(&self, data: &Value) -> bool {
        loot_line_records(data, &self.any_profile_keywords())
    }

    /// 마정석을 어느 프로필에 배정하든 일지에 남을 수 있는지.
    pub fn records_magic_stone_any(&self, grade: &str) -> bool {
        matches_registered_loot(&self.any_profile_keywords(), &format!("{grade} 마정석"))
    }

    pub fn elso_points(&self, message: &str) -> Option<f64> {
        Some(parse_elso_message(message))
    }

    /// 이벤트 하나를 기록한다. 일지 쓰기에는 줄의 원본 위치가 붙는다.
    pub fn record(
        &self,
        event: &str,
        data: &Value,
        scope: &RecordScope,
        effects: &mut Vec<Effect>,
    ) -> Result<ListenerOutcome> {
        let origin = scope.source.and_then(|s| {
            let fingerprint = s
                .get("fingerprint")
                .and_then(Value::as_str)
                .filter(|f| !f.is_empty())?;
            let start = safe_integer(s.get("start")?.as_f64()?)?;
            Some((fingerprint.to_string(), start))
        });
        self.store
            .db
            .with_activity_source(origin, || self.record_event(event, data, scope, effects))
    }

    fn record_event(
        &self,
        event: &str,
        data: &Value,
        scope: &RecordScope,
        effects: &mut Vec<Effect>,
    ) -> Result<ListenerOutcome> {
        let db = self.store.db;
        let date = text(data, "date");
        let time = time_only(text(data, "timestamp"));
        match event {
            "ABANDONED_FEE" => {
                let Some(amount) = safe_integer(number(data, "amount")).filter(|a| *a > 0) else {
                    return Ok(ListenerOutcome::Recorded);
                };
                let content = format!(
                    "[자동] 어벤던로드 입장료 (-{} SEED)",
                    group_thousands(amount)
                );
                db.add_activity_log(date, &time, ActivityKind::Calc, &content, -amount)?;
            }
            "SEED_GAINED" => {
                let amount = number(data, "amount") as i64;
                let content = format!(
                    "[자동] {} ({})",
                    text(data, "message"),
                    format_seed_amount(amount)
                );
                db.add_activity_log(date, &time, ActivityKind::Calc, &content, amount)?;
            }
            "ITEM_LOOTED" => return self.record_loot(data, date, &time, scope, effects),
            "MAGIC_STONE_GAIN" => {
                let grade = text(data, "grade");
                if matches_registered_loot(&self.loot_keywords()?, &format!("{grade} 마정석")) {
                    db.add_magic_stone_daily(date, &time, grade, number(data, "count") as i64)?;
                }
            }
            "XP_CHANGED" => {
                let count = essence_exchange_count(number(data, "amount"));
                if count > 0.0 {
                    let content = format_loot_diary_content("경험의 정수");
                    db.add_activity_log(date, &time, ActivityKind::Loot, &content, count as i64)?;
                }
            }
            _ => return self.record_homework(event, data, scope, effects),
        }
        Ok(ListenerOutcome::Recorded)
    }

    fn record_loot(
        &self,
        data: &Value,
        date: &str,
        time: &str,
        scope: &RecordScope,
        effects: &mut Vec<Effect>,
    ) -> Result<ListenerOutcome> {
        let db = self.store.db;
        let (message, item) = (text(data, "message"), text(data, "itemName"));
        let count = number(data, "count");
        let own = data.get("isOwn") == Some(&Value::Bool(true));
        let elso = parse_elso_message(message);
        if elso > 0.0
            && let Some(points) = safe_integer(elso)
        {
            db.add_elso_points(date, time, points)?;
        }
        let gold = gold_pouch_seed_amount(item, count, own);
        if gold > 0.0
            && let Some(amount) = safe_integer(gold)
        {
            db.add_gold_pouch_seed(date, time, amount)?;
        }
        let (always, record) = loot_item_record(item, message, own, &self.clean_keywords()?);
        if record {
            let content = format_loot_diary_content(item);
            db.add_activity_log(date, time, ActivityKind::Loot, &content, count as i64)?;
            if !always && scope.transient {
                let notifier = self.notifier.clone();
                let (message, item) = (message.to_string(), item.to_string());
                effects.push(Box::new(move || notifier.loot(&message, &item, count)));
            }
        }
        // 한 줄에서 숙제 이벤트도 나올 수 있다. 기록하지 않은 일반 아이템이 그 줄을 먼저 차지하면 안 된다.
        Ok(if record || elso > 0.0 || gold > 0.0 {
            ListenerOutcome::Recorded
        } else {
            ListenerOutcome::NotRecorded
        })
    }

    fn record_homework(
        &self,
        event: &str,
        data: &Value,
        scope: &RecordScope,
        effects: &mut Vec<Effect>,
    ) -> Result<ListenerOutcome> {
        let Some(profile) = self.store.record_profile() else {
            return Ok(ListenerOutcome::Recorded);
        };
        let mut outcome = ListenerOutcome::Recorded;
        if let Some(effect) = resolve_homework_event(event, &Fields(data)) {
            let source = homework_source_event_id(event, effect.id, data);
            let now = self.store.options.clock.now_ms() as f64;
            let logged_at = homework_source_timestamp(data, self.local, now);
            let (reason, done) = self.checklist.edit(&profile, |c, env| {
                c.queue_pending_homework(
                    env,
                    effect.id,
                    effect.count,
                    effect.is_increment,
                    Some(&source),
                    logged_at,
                )
            })?;
            effects.extend(done);
            if let Some(reason) = reason {
                outcome = ListenerOutcome::Skipped(reason);
            }
        }
        if event == "PITTA_ENTRY" && scope.transient {
            let grade = crate::js::trim(text(data, "grade")).to_uppercase();
            let fifth = data.get("energy").and_then(Value::as_f64).unwrap_or(0.0) == 16.0;
            let enabled = self.setting(&profile, "pittaHillAlertEnabled")? != Value::Bool(false);
            if fifth && enabled && (grade == "SS" || grade == "SSS") {
                let notifier = self.notifier.clone();
                effects.push(Box::new(move || notifier.pitta()));
            }
        }
        Ok(outcome)
    }
}
