//! 추적기 묶음: 로그 이벤트를 추적기에 넘기고, 시간이 지나 생기는 일을 처리하고, 상태를 저장 모양으로 잡는다.

use std::cell::RefCell;
use std::collections::HashSet;
use std::path::Path;
use std::rc::Rc;
use std::sync::LazyLock;

use regex::Regex;
use serde_json::{Map, Value, json};
use tw_core::chat::parser::xp_counts_as_kill;
use tw_core::chat::{BuffTrigger, BuffTriggers, TriggerPattern};
use tw_core::local_time::{LocalOffset, days_from_civil};
use tw_core::trackers::abandoned::{AbandonedEffect, AbandonedRoad, AbandonedTime};
use tw_core::trackers::buff_timer::{
    ActiveBuff, BuffDef, BuffSettings, BuffState, BuffTimer, BuffWarning, MissedWarning,
};
use tw_core::trackers::digsite::{DigsiteBoard, DigsiteEvent, DigsiteTracker};
use tw_core::trackers::supply::{SupplyInstruction, SupplyRun};
use tw_core::trackers::xp_session::{XpEffect, XpInput, XpSession, XpSettings, XpStats};

use super::snapshot;
use crate::profiles::parser_events::RecordScope;

/// 진행(HUD) 소비자가 있는 이벤트.
pub const PROGRESS_EVENTS: &[&str] = &[
    "NORMAL_CHAT",
    "XP_CHANGED",
    "ABANDONED_FEE",
    "ABANDONED_ENTRY",
    "MAGIC_STONE_GAIN",
    "MAGIC_STONE_LOSS",
    "ABANDONED_NU_ACQUISITION",
    "DIGSITE_ENTRY",
    "DIGSITE_NORMAL_REWARD",
    "DIGSITE_PORTAL_VISIT",
    "DIGSITE_PORTAL_REWARD",
    "DIGSITE_ALTERNATE_REWARD",
    "SUPPLY_RECAPTURE",
    "BUFF_USED",
];

static BUFF_TIME: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"([0-9]{1,2})[:시]\s*([0-9]{1,2})[:분]?\s*([0-9]{1,2})?초?").unwrap()
});

/// 추적기가 쓰는 설정 (지금 프로필).
#[derive(Clone, Debug, Default)]
pub struct HudSettings {
    /// `xpAutoStart`
    pub xp_auto_start: bool,
    pub xp: XpSettings,
    /// `abandonedEnabled` (없으면 켜짐)
    pub abandoned_enabled: Option<bool>,
    /// `abandonedAutoHideMinutes`
    pub abandoned_auto_hide_minutes: Option<i64>,
    pub buffs: BuffSettings,
    /// `buffTimerWarnSeconds` (없으면 60초·10초)
    pub buff_warn_seconds: Option<Vec<i64>>,
}

/// 시계와 설정.
pub trait HudEnv {
    /// PC 시계 (ms)
    fn now(&self) -> i64;
    /// 인터넷 보정 시각
    fn corrected_now(&self) -> i64;
    /// PC 시각을 보정 시간축으로 옮긴다.
    fn to_corrected(&self, local_ms: i64) -> i64;
    fn settings(&self) -> HudSettings;
}

/// 화면·소리로 내보낼 일.
#[derive(Clone, Debug, PartialEq)]
pub enum HudEvent {
    Xp(XpEffect),
    /// 경험치 표시가 바뀌었다 ([`HudTrackers::xp_stats`]). 앱이 150ms로 묶는다.
    XpChanged,
    Buffs(Vec<BuffState>),
    BuffWarning(BuffWarning),
    Abandoned(AbandonedEffect),
    Digsite(DigsiteBoard),
    Supply(SupplyRun),
}

pub trait HudSink {
    fn emit(&self, event: HudEvent);
}

/// `buffs.json`의 버프 정의와 로그 감지 규칙.
pub fn parse_buffs(text: &str) -> serde_json::Result<(Vec<BuffDef>, BuffTriggers)> {
    let buffs: Vec<Value> = serde_json::from_str(text)?;
    let s = |v: &Value, k: &str| v[k].as_str().unwrap_or_default().to_string();
    let mut triggers = Vec::new();
    let mut defs = Vec::new();
    for b in &buffs {
        for t in b["chatTriggers"].as_array().into_iter().flatten() {
            let Some(pattern) = t["pattern"].as_str().and_then(TriggerPattern::from_key) else {
                continue;
            };
            triggers.push(BuffTrigger {
                buff_id: s(b, "id"),
                pattern,
                keyword: s(t, "keyword"),
                contains: t["matchType"] == "contains",
            });
        }
        defs.push(BuffDef {
            id: s(b, "id"),
            name: s(b, "name"),
            duration_ms: b["durationMs"].as_i64().unwrap_or(0),
            group: b["group"].as_str().map(String::from),
            image: s(b, "image"),
        });
    }
    Ok((defs, BuffTriggers::new(triggers)))
}

pub fn load_buffs(path: &Path) -> std::io::Result<(Vec<BuffDef>, BuffTriggers)> {
    Ok(parse_buffs(&std::fs::read_to_string(path)?)?)
}

/// 추적기 상태.
/// 틱이 이만큼(ms) 비었으면 절전했던 것으로 본다 (앱의 깨어남 확인과 같은 15초)
pub const SLEEP_GAP_MS: i64 = 15_000;

pub struct HudTrackers {
    pub xp: XpSession,
    pub buffs: BuffTimer,
    pub abandoned: AbandonedRoad,
    pub digsite: DigsiteTracker,
    pub supply: SupplyRun,
    warn_seconds: Vec<i64>,
    efficiency_key: Option<(bool, u64, u64)>,
}

type Events = Vec<HudEvent>;

fn text<'v>(data: &'v Value, key: &str) -> Result<&'v str, String> {
    data.get(key)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("기록에 {key} 값이 없습니다."))
}

fn int(data: &Value, key: &str) -> Result<i64, String> {
    data.get(key)
        .and_then(Value::as_f64)
        .filter(|f| f.is_finite())
        .map(|f| f as i64)
        .ok_or_else(|| format!("기록에 {key} 값이 없습니다."))
}

fn warn_seconds(settings: &HudSettings) -> Vec<i64> {
    settings
        .buff_warn_seconds
        .clone()
        .unwrap_or_else(|| vec![60, 10])
}

fn efficiency_key(settings: &HudSettings) -> (bool, u64, u64) {
    let (drop, min) = settings.xp.efficiency_thresholds();
    (
        settings.xp.efficiency_enabled,
        drop.to_bits(),
        min.to_bits(),
    )
}

/// 로그에 적힌 버프 사용 시각 (PC 지역 시각). 읽지 못하면 지금 (기존 `_parseLogTimestamp`).
fn buff_start(data: &Value, local: &dyn LocalOffset, now: i64) -> i64 {
    let get = |k: &str| data.get(k).and_then(Value::as_str).unwrap_or_default();
    let parts: Vec<Option<i64>> = get("date").split('-').map(|p| p.parse().ok()).collect();
    let (Some(c), [Some(y), Some(m), Some(d), ..]) =
        (BUFF_TIME.captures(get("timestamp")), &parts[..])
    else {
        return now;
    };
    let part = |i: usize| c.get(i).map_or(0, |p| p.as_str().parse().unwrap_or(0));
    let month = y * 12 + m - 1;
    let days = days_from_civil(month.div_euclid(12), month.rem_euclid(12) + 1, 1) + d - 1;
    let wall = days * 86_400_000 + ((part(1) * 60 + part(2)) * 60 + part(3)) * 1000;
    let guess = wall - i64::from(local.offset_minutes(wall)) * 60_000;
    wall - i64::from(local.offset_minutes(guess)) * 60_000
}

impl HudTrackers {
    /// 앱 시작 (기존 각 추적기의 `start`).
    pub fn start(defs: Vec<BuffDef>, env: &dyn HudEnv) -> (Self, Events) {
        let settings = env.settings();
        let now = env.now();
        let (abandoned, effects) = AbandonedRoad::start(
            settings.abandoned_enabled.unwrap_or(true),
            settings.abandoned_auto_hide_minutes,
            AbandonedTime::at(now, env.corrected_now()),
        );
        let trackers = HudTrackers {
            xp: XpSession::new(settings.xp_auto_start, now),
            buffs: BuffTimer::new(defs, now),
            abandoned,
            digsite: DigsiteTracker::default(),
            supply: SupplyRun::default(),
            warn_seconds: warn_seconds(&settings),
            efficiency_key: Some(efficiency_key(&settings)),
        };
        (
            trackers,
            effects.into_iter().map(HudEvent::Abandoned).collect(),
        )
    }

    /// 지금 경험치 통계. 자동 휴식·분 넘김을 먼저 반영한다.
    pub fn xp_stats(&mut self, env: &dyn HudEnv) -> XpStats {
        self.xp.stats(env.now(), &env.settings().xp)
    }

    fn at(env: &dyn HudEnv) -> AbandonedTime {
        AbandonedTime::at(env.now(), env.corrected_now())
    }

    fn buffs_event(&self, env: &dyn HudEnv) -> HudEvent {
        HudEvent::Buffs(self.buffs.states(env.now(), &self.warn_seconds))
    }

    /// 버프 하나를 손으로 지운다 (기존 `deactivateBuff`). 있었을 때만 HUD를 새로 보낸다.
    pub fn deactivate_buff(&mut self, buff_id: &str, env: &dyn HudEnv) -> Events {
        if self.buffs.deactivate(buff_id) {
            vec![self.buffs_event(env)]
        } else {
            Vec::new()
        }
    }

    /// 감지하는 버프를 모두 `duration_ms` 동안 켜 본다 (기존 `buff-timer-test`). 저장하지 않는다.
    pub fn test_buffs(&mut self, duration_ms: i64, env: &dyn HudEnv) -> Events {
        let (now, settings) = (env.now(), env.settings());
        for (id, ..) in tw_core::buff_display::TRACKED {
            self.buffs
                .activate(id, "test", Some(duration_ms), None, now, &settings.buffs);
        }
        vec![self.buffs_event(env)]
    }

    /// 테스트 버프를 지운다 (기존 `buff-timer-clear-test`).
    pub fn clear_test_buffs(&mut self, env: &dyn HudEnv) -> Events {
        if self.buffs.clear_test_buffs() {
            vec![self.buffs_event(env)]
        } else {
            Vec::new()
        }
    }

    /// 어벤던로드 HUD 보이기·숨기기 (Ctrl+Shift+A, 기존 `toggleVisibility`).
    pub fn toggle_abandoned(&mut self, env: &dyn HudEnv) -> Events {
        let effects = self.abandoned.toggle_visibility(Self::at(env));
        effects.into_iter().map(HudEvent::Abandoned).collect()
    }

    /// 어벤던로드 HUD 바로 보이기·숨기기 (마정석 계산기 "즉시 표시"·"즉시 숨김", 기존 `forceVisible`).
    pub fn force_abandoned(&mut self, visible: bool, env: &dyn HudEnv) -> Events {
        let effects = self.abandoned.force_visible(visible, Self::at(env));
        effects.into_iter().map(HudEvent::Abandoned).collect()
    }

    /// 어벤던로드 통계 초기화 (마정석 계산기 "현황 초기화", 기존 `resetAbandoned`).
    pub fn reset_abandoned(&mut self, env: &dyn HudEnv) -> Events {
        let effects = self.abandoned.reset(Self::at(env));
        effects.into_iter().map(HudEvent::Abandoned).collect()
    }

    /// 새 게임 프로세스 (기존 `pollingLoop`의 `isNewGameSession`): 어벤던로드 숨김 의도를 풀고 발굴지 현황을 비운다.
    pub fn begin_game_session(&mut self, env: &dyn HudEnv) -> Events {
        let mut out: Events = self
            .abandoned
            .begin_game_session(Self::at(env))
            .into_iter()
            .map(HudEvent::Abandoned)
            .collect();
        self.digsite.reset();
        out.push(HudEvent::Digsite(*self.digsite.board()));
        out
    }

    /// 모든 버프를 지운다 (기존 `clearAllBuffs`, Ctrl+Shift+E). 있었을 때만 HUD를 새로 보낸다.
    pub fn clear_all_buffs(&mut self, env: &dyn HudEnv) -> Events {
        if self.buffs.clear_all() {
            vec![self.buffs_event(env)]
        } else {
            Vec::new()
        }
    }

    /// 로그 이벤트 하나. 값이 깨져 반영하지 못하면 오류다.
    pub fn apply(
        &mut self,
        event: &str,
        data: &Value,
        scope: &EventScope,
        env: &dyn HudEnv,
        local: &dyn LocalOffset,
    ) -> Result<Events, String> {
        let now = env.now();
        let settings = env.settings();
        let observed = scope.observed_at as i64;
        match event {
            "NORMAL_CHAT" => {
                let effects = self.xp.on_chat(text(data, "message")?, observed, now);
                Ok(effects.into_iter().map(HudEvent::Xp).collect())
            }
            "XP_CHANGED" => {
                let message = data.get("message").and_then(Value::as_str);
                let amount = data.get("amount").and_then(Value::as_f64);
                let (Some(kill), Some(amount)) = (
                    message.and_then(xp_counts_as_kill),
                    amount.filter(|a| a.is_finite()),
                ) else {
                    return Ok(Vec::new());
                };
                let input = XpInput {
                    amount: amount as i64,
                    counts_as_kill: kill,
                    transient: scope.transient,
                    replaying: scope.replaying,
                    occurred_at: observed,
                };
                let effects = self.xp.on_xp(input, now, &settings.xp);
                let mut out: Events = effects.into_iter().map(HudEvent::Xp).collect();
                out.push(HudEvent::XpChanged);
                Ok(out)
            }
            "BUFF_USED" => {
                let start = buff_start(data, local, now);
                let shown = self.buffs.activate(
                    text(data, "buffId")?,
                    data.get("usedBy").and_then(Value::as_str).unwrap_or("self"),
                    None,
                    Some(start),
                    now,
                    &settings.buffs,
                );
                Ok(if shown {
                    vec![self.buffs_event(env)]
                } else {
                    Vec::new()
                })
            }
            "SUPPLY_RECAPTURE" => {
                let instruction = match data.get("phase").and_then(Value::as_str) {
                    Some("start") => SupplyInstruction::Start,
                    Some("end") => SupplyInstruction::End,
                    _ => SupplyInstruction::Order(snapshot::supply_from(data).colors),
                };
                Ok(if self.supply.observe(&instruction, observed) {
                    vec![HudEvent::Supply(self.supply.clone())]
                } else {
                    Vec::new()
                })
            }
            "DIGSITE_ENTRY"
            | "DIGSITE_NORMAL_REWARD"
            | "DIGSITE_PORTAL_VISIT"
            | "DIGSITE_PORTAL_REWARD"
            | "DIGSITE_ALTERNATE_REWARD" => {
                let kind = match event {
                    "DIGSITE_ENTRY" => DigsiteEvent::Entry,
                    "DIGSITE_NORMAL_REWARD" => DigsiteEvent::NormalReward,
                    "DIGSITE_PORTAL_REWARD" => DigsiteEvent::PortalReward,
                    "DIGSITE_ALTERNATE_REWARD" => DigsiteEvent::AlternateReward,
                    _ => DigsiteEvent::PortalVisit(
                        u8::try_from(int(data, "portal").unwrap_or(0)).unwrap_or(0),
                    ),
                };
                Ok(if self.digsite.apply(kind, observed, now) {
                    vec![HudEvent::Digsite(*self.digsite.board())]
                } else {
                    Vec::new()
                })
            }
            _ => self.apply_abandoned(event, data, scope, env, &settings),
        }
    }

    fn apply_abandoned(
        &mut self,
        event: &str,
        data: &Value,
        scope: &EventScope,
        env: &dyn HudEnv,
        settings: &HudSettings,
    ) -> Result<Events, String> {
        let observed = scope.observed_at as i64;
        let t = AbandonedTime {
            now: env.now(),
            corrected_now: env.corrected_now(),
            event_at: observed,
            event_corrected_at: env.to_corrected(observed),
        };
        self.abandoned
            .set_auto_hide_minutes(settings.abandoned_auto_hide_minutes);
        let road = &mut self.abandoned;
        let effects = match event {
            "ABANDONED_FEE" => road.on_fee(int(data, "amount")?, t),
            "ABANDONED_ENTRY" => road.on_entry(
                text(data, "region")?,
                int(data, "count")?,
                scope.transient,
                t,
            ),
            "MAGIC_STONE_GAIN" => road.on_stone_gain(text(data, "grade")?, int(data, "count")?, t),
            "MAGIC_STONE_LOSS" => road.on_stone_loss(text(data, "grade")?, int(data, "count")?, t),
            "ABANDONED_NU_ACQUISITION" => road.on_nu_broadcast(text(data, "timestamp")?, t),
            _ => Vec::new(),
        };
        Ok(effects.into_iter().map(HudEvent::Abandoned).collect())
    }

    /// 절전에서 돌아왔으면(틱이 [`SLEEP_GAP_MS`] 넘게 비었으면) 그 사이 지난 버프 경고를 소리 없이
    /// "절전 중 놓친 알람"으로 남긴다 (기존 `powerMonitor` `resume` → `_recordMissedSleepWarnings`).
    /// 틱보다 먼저 불러서, 지난 경고가 복귀 뒤 한꺼번에 울리지 않게 한다. `record`는 이력을 남겼는지 돌려준다.
    pub fn recover_sleep(
        &mut self,
        now: i64,
        record: &mut dyn FnMut(&MissedWarning) -> bool,
    ) -> usize {
        if now - self.buffs.last_tick_at() < SLEEP_GAP_MS {
            return 0;
        }
        let missed = self.buffs.resume(now, &self.warn_seconds);
        let recorded: Vec<bool> = missed.iter().map(record).collect();
        self.buffs.confirm_missed(&missed, &recorded, now);
        missed.len()
    }

    /// 1초 틱: 자동 휴식, 도전과제 마감, 버프 만료·경고, 자동 숨김, 주간 초기화.
    pub fn tick(&mut self, env: &dyn HudEnv) -> Events {
        let now = env.now();
        let settings = env.settings();
        let mut out: Events = Vec::new();
        out.extend(self.xp.advance(now).into_iter().map(HudEvent::Xp));
        let was_active = self.xp.is_active();
        self.xp.check_inactivity(now, &settings.xp);
        if self.xp.is_active() {
            self.xp.check_minute_rollover(now);
        }
        if was_active {
            out.push(HudEvent::XpChanged);
        }
        let (warnings, changed) = self.buffs.tick(now, &self.warn_seconds);
        out.extend(warnings.into_iter().map(HudEvent::BuffWarning));
        if changed {
            out.push(self.buffs_event(env));
        }
        let effects = self.abandoned.advance(Self::at(env));
        out.extend(effects.into_iter().map(HudEvent::Abandoned));
        if self.digsite.advance(now) {
            out.push(HudEvent::Digsite(*self.digsite.board()));
        }
        out
    }

    /// 경험치 알림·자동 휴식 설정이 바뀌었다 (기존 `refreshActivitySettings`).
    pub fn refresh_activity_settings(&mut self, env: &dyn HudEnv) -> Events {
        let settings = env.settings();
        let key = efficiency_key(&settings);
        if self.efficiency_key != Some(key) {
            self.efficiency_key = Some(key);
            self.xp.reset_efficiency_baseline();
        }
        if !settings.xp.auto_pause_enabled && self.xp.is_auto_paused() {
            self.xp.stop_session(env.now());
        }
        vec![HudEvent::XpChanged]
    }

    /// 버프 경고 시간 설정을 다시 읽는다 (기존 `refreshConfig`).
    pub fn refresh_buff_settings(&mut self, env: &dyn HudEnv) {
        self.warn_seconds = warn_seconds(&env.settings());
    }

    /// 저장할 추적기 값 (`xp`·`buffs`·`abandoned`·`digsite`·`supply`). 어벤던로드 주기가 바뀌었으면 먼저 비운다.
    pub fn capture(&mut self, env: &dyn HudEnv) -> (Map<String, Value>, Events) {
        let (abandoned, effects) = self.abandoned.capture(Self::at(env));
        let mut m = Map::new();
        m.insert("xp".into(), snapshot::xp_json(&self.xp.capture(env.now())));
        m.insert("buffs".into(), snapshot::buffs_json(&self.buffs.capture()));
        m.insert("abandoned".into(), snapshot::abandoned_json(&abandoned));
        m.insert(
            "digsite".into(),
            snapshot::digsite_json(self.digsite.board()),
        );
        m.insert("supply".into(), snapshot::supply_json(&self.supply));
        (m, effects.into_iter().map(HudEvent::Abandoned).collect())
    }

    /// 저장된 값으로 되돌린다. `saved`가 없으면 빈 상태다. `selected`가 거짓이면 선택한 프로필이 없다.
    /// 다른 세션의 도전과제·숨김·발굴지·보급은 잇지 않는다.
    pub fn restore(
        &mut self,
        saved: Option<&Value>,
        selected: bool,
        same_session: bool,
        env: &dyn HudEnv,
    ) -> Events {
        let now = env.now();
        let settings = env.settings();
        let part = |key: &str| {
            saved
                .and_then(|s| s.get(key))
                .filter(|v| crate::js::truthy(v))
        };
        let session_part = |key: &str| part(key).filter(|_| same_session);
        let xp = part("xp").map(|v| {
            let mut xp = snapshot::xp_from(v);
            xp.quest = xp.quest.filter(|_| same_session);
            xp
        });
        let mut out: Events = self
            .xp
            .restore(xp.as_ref(), selected, settings.xp_auto_start, now)
            .into_iter()
            .map(HudEvent::Xp)
            .collect();
        self.efficiency_key = None;
        out.push(HudEvent::XpChanged);
        let buffs = part("buffs").map(snapshot::buffs_from).unwrap_or_default();
        out.push(self.restore_buffs(&buffs, env));
        let abandoned = part("abandoned").map(|v| {
            let mut a = snapshot::abandoned_from(v);
            a.suppressed &= same_session;
            a
        });
        let effects = self.abandoned.restore(
            abandoned.as_ref(),
            settings.abandoned_enabled != Some(false),
            Self::at(env),
        );
        out.extend(effects.into_iter().map(HudEvent::Abandoned));
        self.digsite
            .restore(session_part("digsite").map(snapshot::digsite_from), now);
        out.push(HudEvent::Digsite(*self.digsite.board()));
        self.supply = session_part("supply")
            .map(snapshot::supply_from)
            .unwrap_or_default();
        out.push(HudEvent::Supply(self.supply.clone()));
        out
    }

    fn restore_buffs(&mut self, buffs: &[ActiveBuff], env: &dyn HudEnv) -> HudEvent {
        self.refresh_buff_settings(env);
        self.buffs.restore(buffs, env.now(), &self.warn_seconds);
        self.buffs_event(env)
    }

    /// 재생한 버프에서 이미 끝난 것과 지난 경고를 뺀다.
    pub fn settle_buffs(&mut self, env: &dyn HudEnv) -> HudEvent {
        let captured = self.buffs.capture();
        self.restore_buffs(&captured, env)
    }
}

/// 이벤트의 기록 시각과 종류 ([`RecordScope`]에서 추적기가 쓰는 부분).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EventScope {
    pub observed_at: f64,
    pub transient: bool,
    pub replaying: bool,
}

impl From<&RecordScope<'_>> for EventScope {
    fn from(s: &RecordScope) -> Self {
        EventScope {
            observed_at: s.observed_at,
            transient: s.transient,
            replaying: s.replaying,
        }
    }
}

/// 추적기를 여러 곳(commit 뒤 효과, 화면, 저장)이 나눠 쓰는 손잡이.
///
/// 화면에 알리는 동안에는 추적기를 빌리지 않으므로 [`HudSink`]가 다시 부를 수 있다.
pub struct Hud {
    trackers: RefCell<HudTrackers>,
    pub(super) env: Rc<dyn HudEnv>,
    sink: Rc<dyn HudSink>,
    local: Rc<dyn LocalOffset>,
    pub(super) active: RefCell<Option<String>>,
    pub(super) failed: RefCell<HashSet<String>>,
    failure: RefCell<Option<String>>,
}

impl Hud {
    pub fn start(
        defs: Vec<BuffDef>,
        env: Rc<dyn HudEnv>,
        sink: Rc<dyn HudSink>,
        local: Rc<dyn LocalOffset>,
    ) -> Rc<Self> {
        let (trackers, events) = HudTrackers::start(defs, env.as_ref());
        let hud = Rc::new(Hud {
            trackers: RefCell::new(trackers),
            env,
            sink,
            local,
            active: RefCell::default(),
            failed: RefCell::default(),
            failure: RefCell::default(),
        });
        hud.emit(events);
        hud
    }

    fn emit(&self, events: Events) {
        for e in events {
            self.sink.emit(e);
        }
    }

    /// 추적기를 고치고 생긴 일을 화면에 알린다.
    pub fn update<T>(&self, f: impl FnOnce(&mut HudTrackers, &dyn HudEnv) -> (T, Events)) -> T {
        let (value, events) = f(&mut self.trackers.borrow_mut(), self.env.as_ref());
        self.emit(events);
        value
    }

    pub fn tick(&self) {
        self.update(|t, env| ((), t.tick(env)));
    }

    /// 로그 이벤트 하나. 반영하지 못하면 그 프로필의 저장을 멈춘다(다음 선택 때 다시 복원한다).
    pub fn apply(&self, event: &str, data: &Value, scope: &EventScope) {
        let r = self.trackers.borrow_mut().apply(
            event,
            data,
            scope,
            self.env.as_ref(),
            self.local.as_ref(),
        );
        match r {
            Ok(events) => self.emit(events),
            Err(e) => {
                if let Some(id) = self.active.borrow().as_ref() {
                    self.failed.borrow_mut().insert(id.clone());
                }
                self.failure.borrow_mut().get_or_insert(e);
            }
        }
    }

    /// 마지막으로 확인한 뒤 반영하지 못한 사유.
    pub(super) fn take_failure(&self) -> Option<String> {
        self.failure.borrow_mut().take()
    }

    /// 지금 상태 (저장 모양, 진단용).
    pub fn snapshot(&self) -> Value {
        Value::Object(self.update(|t, env| t.capture(env)))
    }

    /// 지금 HUD를 쓰는 프로필.
    pub fn active(&self) -> Option<String> {
        self.active.borrow().clone()
    }
}

/// 저장 값 하나로 묶는다 (기존 `RuntimeSnapshot`, 키 순서 포함).
pub(super) fn runtime_value(
    session: Option<&str>,
    parts: Map<String, Value>,
    detected: Value,
) -> Value {
    let mut m = Map::new();
    m.insert("version".into(), json!(1));
    m.insert("sessionId".into(), json!(session));
    m.extend(parts);
    m.insert("detected".into(), detected);
    Value::Object(m)
}

#[cfg(test)]
mod sleep_tests {
    use tw_core::trackers::buff_timer::{BuffDef, BuffSettings, BuffTimer};

    /// 절전 뒤 복귀: 그 사이 지난 경고는 "놓친 알람"으로 남기고, 이어지는 틱은 그 경고를 다시 울리지 않는다.
    #[test]
    fn sleep_gap_records_missed_warnings_instead_of_sounding() {
        let def = BuffDef {
            id: "b".into(),
            name: "버프".into(),
            duration_ms: 30 * 60_000,
            group: None,
            image: String::new(),
        };
        let settings = BuffSettings {
            enabled: true,
            ..Default::default()
        };
        let warn = [60];
        let mut t = BuffTimer::new([def], 0);
        assert!(t.activate("b", "self", None, Some(0), 0, &settings));
        let _ = t.tick(1_000, &warn);
        // 29분 동안 틱이 없었다(절전). 1분 경고 시각(29:00)은 지났고 5초 경고는 아직이다.
        let now = 29 * 60_000 + 10_000;
        assert!(now - t.last_tick_at() >= super::SLEEP_GAP_MS);
        let missed = t.resume(now, &warn);
        assert_eq!(missed.len(), 1);
        assert_eq!(missed[0].log_message(), "[버프] 1분 남음");
        t.confirm_missed(&missed, &[true], now);
        let (warnings, _) = t.tick(now, &warn);
        assert!(warnings.is_empty(), "놓친 경고를 소리로 몰아 내지 않는다");
        // 기록에 실패하면 다음 복귀 때 다시 남길 수 있게 둔다.
        let mut t2 = BuffTimer::new(
            [BuffDef {
                id: "b".into(),
                name: "버프".into(),
                duration_ms: 30 * 60_000,
                group: None,
                image: String::new(),
            }],
            0,
        );
        t2.activate("b", "self", None, Some(0), 0, &settings);
        let missed = t2.resume(now, &warn);
        t2.confirm_missed(&missed, &[false], now);
        assert_eq!(t2.resume(now, &warn).len(), 1);
    }
}
