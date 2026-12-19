//! 기능 계약 — 경험치 세션 (기존 `modules/xpTracker.ts`의 상태 계산)
//!
//! - 사용자가 시작한 세션 동안 총량·EPM·분별 히스토리를 계산한다. 처치 수와 사냥 효율은 "올랐습니다"
//!   사냥 기록만 쓴다. "상승했습니다" 콘텐츠 보상은 총량에만 넣는다.
//! - 자동 휴식: 마지막 획득 뒤 `auto_pause_seconds`(30~300, 기본 60)가 지나면 측정을 멈추고 그 대기 시간
//!   전체를 측정에서 뺀다. 다음 양수 획득(제때 읽힌 기록)부터 다시 잰다. 수동 정지는 자동 재개하지 않는다.
//! - 늦게 읽힌 기록(기록 재생·지연)은 세션을 다시 시작하지 않는다. 측정 구간 안의 늦은 기록만 발생 시각의
//!   분 칸에 넣는다.
//! - 경험의 정수: 정확한 100억 감소만 교환으로 센다(`essence`). 경고 누적은 세션 상태와 무관하게 항상 진행한다.
//!   교환이 아닌 음수 경험치는 합계에서 뺀다.
//! - 도전과제(대장간·골고다·공허): 채팅 매크로 문구로 시작, 20분 안에 목표 처치 수를 채우면 완료.
//! - 창 메시지·소리는 [`XpEffect`]로 돌려준다. 시각(ms)과 설정은 바깥에서 받는다.
//! - 회귀: `tests/tracker_golden.rs`의 경험치 세션 비교(TS 클래스를 가짜 시계로 돌린 기대값).

use super::efficiency::{EfficiencyMonitor, EfficiencyState, EfficiencyWarning};
use super::essence::update_warning;

pub const QUEST_DURATION_MS: i64 = 1_200_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum QuestType {
    Forge,
    Golgotha,
    Void,
}

impl QuestType {
    /// [`Self::key`]의 반대.
    pub fn from_key(key: &str) -> Option<Self> {
        [QuestType::Forge, QuestType::Golgotha, QuestType::Void]
            .into_iter()
            .find(|q| q.key() == key)
    }
    pub fn key(self) -> &'static str {
        match self {
            QuestType::Forge => "forge",
            QuestType::Golgotha => "golgotha",
            QuestType::Void => "void",
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            QuestType::Forge => "대장간",
            QuestType::Golgotha => "골고다",
            QuestType::Void => "공허",
        }
    }
    pub fn target(self) -> i64 {
        match self {
            QuestType::Forge => 1500,
            QuestType::Golgotha => 1000,
            QuestType::Void => 800,
        }
    }
    fn from_chat(message: &str) -> Option<Self> {
        if message.contains("[twOverlay] 대장간 도전과제 시작") {
            Some(QuestType::Forge)
        } else if message.contains("[twOverlay] 골고다 도전과제 시작") {
            Some(QuestType::Golgotha)
        } else if message.contains("[twOverlay] 공허 도전과제 시작") {
            Some(QuestType::Void)
        } else {
            None
        }
    }
}

/// 설정 원본 값. 범위 보정은 이 모듈이 한다(기존과 같은 기본값·범위).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct XpSettings {
    pub auto_pause_enabled: bool,
    pub auto_pause_seconds: Option<f64>,
    pub efficiency_enabled: bool,
    pub drop_percent: Option<f64>,
    pub min_amount: Option<f64>,
    /// 설정 `essenceAlertEnabled` (false면 정수 경고를 내지 않음)
    pub essence_alert_enabled: bool,
}

impl Default for XpSettings {
    fn default() -> Self {
        Self {
            auto_pause_enabled: true,
            auto_pause_seconds: None,
            efficiency_enabled: true,
            drop_percent: None,
            min_amount: None,
            essence_alert_enabled: true,
        }
    }
}

impl XpSettings {
    /// 효율 경고 기준: (감소 %, 최소 획득량).
    pub fn efficiency_thresholds(&self) -> (f64, f64) {
        (self.drop(), self.min())
    }
    fn pause_ms(&self) -> i64 {
        let s = self
            .auto_pause_seconds
            .filter(|v| *v != 0.0 && v.is_finite())
            .unwrap_or(60.0);
        (s.clamp(30.0, 300.0) * 1000.0) as i64
    }
    fn drop(&self) -> f64 {
        self.drop_percent
            .filter(|v| *v != 0.0 && v.is_finite())
            .unwrap_or(20.0)
            .clamp(10.0, 50.0)
    }
    fn min(&self) -> f64 {
        match self.min_amount {
            Some(v) if v.is_finite() && v >= 0.0 => v,
            _ => 2_000_000.0,
        }
    }
}

/// 경험치 변동 한 줄.
#[derive(Clone, Copy, Debug)]
pub struct XpInput {
    /// 감소는 음수
    pub amount: i64,
    /// "올랐습니다" 사냥 기록 (처치로 셈)
    pub counts_as_kill: bool,
    /// 실시간 기록인지 (알림·소리를 낼 수 있음). 기존 `transientEffectsAllowed`
    pub transient: bool,
    /// 과거 기록 재생 중인지. 기존 `isReplayingRecord`
    pub replaying: bool,
    /// 로그에 적힌 발생 시각 (ms)
    pub occurred_at: i64,
}

/// 앱이 화면·소리로 처리할 효과.
#[derive(Clone, Debug, PartialEq)]
pub enum XpEffect {
    /// 경험의 정수 자동 교환 미감지 경고 (실시간일 때만)
    EssenceAlert,
    EfficiencyAlert(EfficiencyWarning),
    QuestStarted {
        quest: QuestType,
        start_time: i64,
        start_kills: i64,
    },
    QuestProgress {
        current_kills: i64,
    },
    QuestComplete {
        quest: QuestType,
    },
    QuestCancelled,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PauseReason {
    Idle,
    Manual,
}

#[derive(Clone, Debug, PartialEq)]
pub struct XpStats {
    pub total: i64,
    pub hunting_xp: i64,
    pub epm: i64,
    pub moving_epm: i64,
    pub last_gain: i64,
    pub history: Vec<i64>,
    pub kills: i64,
    pub essence_count: i64,
    pub xp_since_last_exchange: i64,
    pub start_time: i64,
    pub accumulated_time: i64,
    pub is_active: bool,
    pub pause_reason: Option<PauseReason>,
    pub efficiency: EfficiencyState,
}

#[derive(Clone, Debug)]
struct HistorySnapshot {
    minutes: Vec<i64>,
    minute: i64,
    current: i64,
}

#[derive(Clone, Copy, Debug)]
struct Quest {
    kind: QuestType,
    start_kills: i64,
    start_time: i64,
    deadline: i64,
}

/// 프로필에 저장하는 도전과제.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct XpQuestSnapshot {
    pub kind: QuestType,
    pub start_kills: i64,
    pub start_time: i64,
}

/// 프로필에 저장하는 측정 상태 (기존 `XpProfileState`). 이전 버전에 없던 값은 `None`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct XpSnapshot {
    pub total: i64,
    pub hunting_xp: Option<i64>,
    pub measured_xp: Option<i64>,
    pub kills: i64,
    pub elapsed_ms: i64,
    pub active: bool,
    pub auto_paused: bool,
    pub history: Vec<i64>,
    pub current_minute: i64,
    pub minute_index: i64,
    pub warning_xp: i64,
    pub essences: i64,
    pub quest: Option<XpQuestSnapshot>,
}

#[derive(Clone, Debug)]
pub struct XpSession {
    session_xp: i64,
    hunting_xp: i64,
    measured_xp: i64,
    kills: i64,
    start_time: i64,
    minute_history: Vec<i64>,
    last_minute: i64,
    current_minute_xp: i64,
    history_before_idle: Option<HistorySnapshot>,
    active: bool,
    auto_paused: bool,
    last_activity_at: Option<i64>,
    efficiency: EfficiencyMonitor,
    accumulated_time: i64,
    warning_xp: i64,
    essences: i64,
    quest: Option<Quest>,
    last_gain: i64,
}

impl XpSession {
    /// `auto_start`: 설정 `xpAutoStart`가 true면 바로 측정을 시작한다.
    pub fn new(auto_start: bool, now: i64) -> Self {
        Self {
            session_xp: 0,
            hunting_xp: 0,
            measured_xp: 0,
            kills: 0,
            start_time: now,
            minute_history: Vec::new(),
            last_minute: 0,
            current_minute_xp: 0,
            history_before_idle: None,
            active: auto_start,
            auto_paused: false,
            last_activity_at: auto_start.then_some(now),
            efficiency: EfficiencyMonitor::default(),
            accumulated_time: 0,
            warning_xp: 0,
            essences: 0,
            quest: None,
            last_gain: 0,
        }
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    fn elapsed_ms(&self, now: i64) -> i64 {
        if self.active {
            self.accumulated_time + (now - self.start_time)
        } else {
            self.accumulated_time
        }
    }

    /// 자동 휴식 중인지.
    pub fn is_auto_paused(&self) -> bool {
        self.auto_paused
    }

    /// 프로필 저장용 상태 (`captureProfileState`).
    pub fn capture(&self, now: i64) -> XpSnapshot {
        XpSnapshot {
            total: self.session_xp,
            hunting_xp: Some(self.hunting_xp),
            measured_xp: Some(self.measured_xp),
            kills: self.kills,
            elapsed_ms: self.elapsed_ms(now),
            active: self.active,
            auto_paused: self.auto_paused,
            history: self.minute_history.clone(),
            current_minute: self.current_minute_xp,
            minute_index: self.last_minute,
            warning_xp: self.warning_xp,
            essences: self.essences,
            quest: self.quest.map(|q| XpQuestSnapshot {
                kind: q.kind,
                start_kills: q.start_kills,
                start_time: q.start_time,
            }),
        }
    }

    /// 프로필 복원 (`restoreProfileState`). 프로필에 없던 시간은 측정에 더하지 않고 도전과제의 마감 시각은 유지한다.
    /// `selected`가 거짓이면 선택한 프로필이 없는 상태로 비운다. 저장된 상태가 없으면 `auto_start`로 시작한다.
    pub fn restore(
        &mut self,
        state: Option<&XpSnapshot>,
        selected: bool,
        auto_start: bool,
        now: i64,
    ) -> Vec<XpEffect> {
        let active = selected && state.map_or(auto_start, |s| s.active);
        let empty = XpSnapshot::default();
        let s = state.unwrap_or(&empty);
        *self = Self {
            session_xp: s.total,
            // 예전 저장값은 사냥과 콘텐츠 보상을 나누지 않았다.
            hunting_xp: s
                .hunting_xp
                .unwrap_or(if s.kills > 0 { s.total } else { 0 }),
            measured_xp: s.measured_xp.unwrap_or(s.total),
            kills: s.kills,
            accumulated_time: s.elapsed_ms,
            auto_paused: s.auto_paused,
            minute_history: s.history.clone(),
            current_minute_xp: s.current_minute,
            last_minute: s.minute_index,
            warning_xp: s.warning_xp,
            essences: s.essences,
            ..Self::new(active, now)
        };
        let state_name = if self.active {
            "active"
        } else if self.auto_paused {
            "auto-paused"
        } else {
            "stopped"
        };
        crate::profile_diag::transition_every(
            "xp-session",
            state_name,
            Some(format!("reason=profile-restore selected={selected}")),
            0,
        );
        let mut effects = vec![XpEffect::QuestCancelled];
        if let Some(q) = s.quest.filter(|_| selected) {
            let deadline = q.start_time + QUEST_DURATION_MS;
            if deadline > now {
                self.quest = Some(Quest {
                    kind: q.kind,
                    start_kills: q.start_kills,
                    start_time: q.start_time,
                    deadline,
                });
                effects.push(XpEffect::QuestStarted {
                    quest: q.kind,
                    start_time: q.start_time,
                    start_kills: q.start_kills,
                });
            }
        }
        effects
    }

    /// 도전과제 마감 등 시간이 지나 생기는 일을 처리한다. 매 틱(1초)마다 부른다.
    pub fn advance(&mut self, now: i64) -> Vec<XpEffect> {
        match self.quest {
            Some(q) if now >= q.deadline => {
                self.quest = None;
                vec![XpEffect::QuestCancelled]
            }
            _ => Vec::new(),
        }
    }

    pub fn check_minute_rollover(&mut self, now: i64) {
        let now_minute = self.elapsed_ms(now).div_euclid(60_000);
        while now_minute < self.last_minute {
            self.current_minute_xp += self.minute_history.pop().unwrap_or(0);
            self.last_minute -= 1;
        }
        if now_minute > self.last_minute {
            if self.history_before_idle.is_none() {
                self.history_before_idle = Some(HistorySnapshot {
                    minutes: self.minute_history.clone(),
                    minute: self.last_minute,
                    current: self.current_minute_xp,
                });
            }
            for i in 0..(now_minute - self.last_minute) {
                self.minute_history
                    .push(if i == 0 { self.current_minute_xp } else { 0 });
                if self.minute_history.len() > 30 {
                    self.minute_history.remove(0);
                }
            }
            self.current_minute_xp = 0;
            self.last_minute = now_minute;
        }
    }

    /// 자동 휴식 판정. 마지막 획득 이후 대기 시간 전체를 측정에서 뺀다.
    pub fn check_inactivity(&mut self, now: i64, settings: &XpSettings) {
        let Some(last) = self.last_activity_at else {
            return;
        };
        if !self.active || !settings.auto_pause_enabled || now - last < settings.pause_ms() {
            return;
        }
        self.accumulated_time += (last - self.start_time).max(0);
        self.active = false;
        self.auto_paused = true;
        crate::profile_diag::transition_every(
            "xp-session",
            "auto-paused",
            Some(format!("idle={}s", ((now - last) as f64 / 1000.).round())),
            0,
        );
        if let Some(h) = self.history_before_idle.take() {
            self.minute_history = h.minutes;
            self.last_minute = h.minute;
            self.current_minute_xp = h.current;
        }
        self.check_minute_rollover(now);
        self.efficiency.reset();
    }

    pub fn start_session(&mut self, now: i64) {
        if self.active {
            return;
        }
        self.auto_paused = false;
        self.active = true;
        crate::profile_diag::transition_every("xp-session", "active", None, 0);
        self.start_time = now;
        self.last_activity_at = Some(now);
        self.history_before_idle = None;
        self.efficiency.reset();
    }

    pub fn stop_session(&mut self, now: i64) {
        if self.active {
            self.accumulated_time += (now - self.start_time).max(0);
            self.active = false;
            self.check_minute_rollover(now);
        }
        self.auto_paused = false;
        crate::profile_diag::transition_every("xp-session", "stopped", None, 0);
        self.last_activity_at = None;
        self.history_before_idle = None;
        self.efficiency.reset();
    }

    pub fn reset(&mut self, now: i64) -> Vec<XpEffect> {
        let mut effects = Vec::new();
        if self.quest.take().is_some() {
            effects.push(XpEffect::QuestCancelled);
        }
        self.session_xp = 0;
        self.hunting_xp = 0;
        self.measured_xp = 0;
        self.kills = 0;
        self.start_time = now;
        self.accumulated_time = 0;
        self.minute_history.clear();
        self.history_before_idle = None;
        self.current_minute_xp = 0;
        self.last_minute = 0;
        self.last_activity_at = self.active.then_some(now);
        self.efficiency.reset();
        self.essences = 0;
        self.last_gain = 0;
        effects
    }

    pub fn reset_efficiency_baseline(&mut self) {
        self.efficiency.reset();
    }

    /// 일반 대화 한 줄 (도전과제 시작 매크로 감지).
    pub fn on_chat(&mut self, message: &str, occurred_at: i64, now: i64) -> Vec<XpEffect> {
        let Some(kind) = QuestType::from_chat(message) else {
            return Vec::new();
        };
        let remaining = occurred_at + QUEST_DURATION_MS - now;
        if remaining <= 0 || self.quest.is_some_and(|q| occurred_at < q.start_time) {
            return Vec::new();
        }
        self.quest = Some(Quest {
            kind,
            start_kills: self.kills,
            start_time: occurred_at,
            deadline: now + remaining,
        });
        vec![XpEffect::QuestStarted {
            quest: kind,
            start_time: occurred_at,
            start_kills: self.kills,
        }]
    }

    /// 경험치 변동 한 줄.
    pub fn on_xp(&mut self, input: XpInput, now: i64, settings: &XpSettings) -> Vec<XpEffect> {
        let mut effects = Vec::new();
        self.check_inactivity(now, settings);

        // 경고 누적은 세션 상태와 무관하게 먼저 처리한다.
        let warning = update_warning(self.warning_xp, input.amount);
        self.warning_xp = warning.accumulated_xp;
        if warning.exchange_count > 0 {
            if self.active {
                self.essences += warning.exchange_count;
            }
            self.last_gain = 0;
            return effects;
        }
        if warning.should_alert && input.transient && settings.essence_alert_enabled {
            effects.push(XpEffect::EssenceAlert);
        }
        if input.amount < 0 {
            return effects;
        }
        // 제때 읽힌 기록: 실시간이면서 재생이 아님. 세션 재개·활동 시각·분 칸에 쓴다.
        let timely = input.transient && !input.replaying;
        if input.amount > 0 && self.auto_paused && timely {
            self.start_session(now);
        } else if input.amount > 0 && self.auto_paused {
            // 진단: 자동 휴식 중 늦게 읽힌 경험치는 측정을 다시 시작하지 않는다.
            crate::profile_diag::transition(
                "xp-session",
                "auto-paused:late-xp-not-resumed",
                Some(format!(
                    "age={}s",
                    ((now - input.occurred_at) as f64 / 1000.).round()
                )),
            );
        }
        if !self.active && !self.auto_paused {
            self.last_gain = 0;
            return effects;
        }
        let amount = input.amount;
        self.check_minute_rollover(now);
        self.session_xp = (self.session_xp + amount).max(0);

        let occurred = input.occurred_at;
        if input.counts_as_kill
            && self.active
            && (timely || (occurred >= self.start_time && occurred <= now))
        {
            self.measured_xp += amount;
            let minute = if timely {
                self.last_minute
            } else {
                self.last_minute
                    .min((self.accumulated_time + occurred - self.start_time).div_euclid(60_000))
            };
            let index = self.minute_history.len() as i64 - (self.last_minute - minute);
            if minute == self.last_minute {
                self.current_minute_xp += amount;
            } else if index >= 0 {
                self.minute_history[index as usize] += amount;
            }
        }
        let activity_at = (amount > 0 && timely).then_some(now);
        if let Some(at) = activity_at {
            self.history_before_idle = None;
            self.last_activity_at = Some(at);
        }
        if amount > 0 && input.counts_as_kill {
            self.hunting_xp += amount;
            self.kills += 1;
            if let Some(at) = activity_at
                && settings.efficiency_enabled
                && let Some(w) =
                    self.efficiency
                        .observe(amount as f64, at, settings.drop(), settings.min())
                && input.transient
            {
                effects.push(XpEffect::EfficiencyAlert(w));
            }
            if let Some(q) = self.quest {
                if !timely && occurred < q.start_time {
                    self.quest = Some(Quest {
                        start_kills: q.start_kills + 1,
                        ..q
                    });
                } else {
                    let current = self.kills - q.start_kills;
                    if current >= q.kind.target() {
                        self.quest = None;
                        if input.transient {
                            effects.push(XpEffect::QuestComplete { quest: q.kind });
                        }
                    } else {
                        effects.push(XpEffect::QuestProgress {
                            current_kills: current,
                        });
                    }
                }
            }
        }
        self.last_gain = if timely { amount } else { 0 };
        effects
    }

    /// HUD 통계. 기존 `getStats`처럼 자동 휴식·분 넘김을 먼저 반영한다.
    pub fn stats(&mut self, now: i64, settings: &XpSettings) -> XpStats {
        self.check_inactivity(now, settings);
        if self.active {
            self.check_minute_rollover(now);
        }
        let elapsed = self.elapsed_ms(now);
        let elapsed_mins = elapsed as f64 / 60_000.0;
        let epm = (self.measured_xp as f64 / elapsed_mins.max(1.0)).floor() as i64;
        let recent = self.minute_history.len().min(5);
        let moving_epm = if recent > 0 {
            let sum: i64 = self.minute_history[self.minute_history.len() - recent..]
                .iter()
                .sum::<i64>()
                + self.current_minute_xp;
            let denominator = recent as f64 + (elapsed % 60_000) as f64 / 60_000.0;
            (sum as f64 / denominator.max(0.001)).floor() as i64
        } else {
            epm
        };
        let mut history = self.minute_history.clone();
        history.push(self.current_minute_xp);
        XpStats {
            total: self.session_xp,
            hunting_xp: self.hunting_xp,
            epm,
            moving_epm,
            last_gain: self.last_gain,
            history,
            kills: self.kills,
            essence_count: self.essences,
            xp_since_last_exchange: self.warning_xp,
            start_time: self.start_time,
            accumulated_time: self.accumulated_time,
            is_active: self.active,
            pause_reason: if self.active {
                None
            } else if self.auto_paused {
                Some(PauseReason::Idle)
            } else {
                Some(PauseReason::Manual)
            },
            efficiency: self
                .efficiency
                .state(now, settings.efficiency_enabled, self.active),
        }
    }
}
