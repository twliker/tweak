//! 기능 계약 — 어벤던로드 세션 (기존 `modules/abandonedTracker.ts`의 상태 계산)
//!
//! - 지역 도전(`ABANDONED_ENTRY`), 입장료(`ABANDONED_FEE`), 마정석 획득·소실(`MAGIC_STONE_GAIN/LOSS`)로
//!   지역별 도전 횟수·입장료·마정석 증감·누 조우 횟수와 추정 수익을 만든다.
//! - 입장료와 지역 입장 로그는 순서가 일정하지 않아 15초 안이면 앞뒤 도착을 모두 짝짓는다. 짝이 없는
//!   입장료도 수익에서 바로 빼고 `unassigned_fee`로 남긴다.
//! - 누 마정석 대량 획득 서버 공지는 시각만 남긴다. 숨긴 HUD를 띄우지 않고, 초기화해도 지우지 않는다.
//! - 10회 도달은 실시간 기록일 때만 [`AbandonedEffect::TenReached`]로 알린다(알림·소리는 앱).
//! - 사용자가 숨긴 HUD는 활동으로 다시 띄우지 않는다. 명시적 표시나 다음 게임 세션에서만 풀린다.
//! - 통계는 한국 시각 월요일 06시마다 비운다. 판정은 인터넷 보정 시각(`corrected`)으로 한다.
//!   지난 주기의 늦은 기록은 받지 않는다.
//! - 기존 구현의 두 타이머(자동 숨김, 최대 60초마다 주기 확인)를 만료 시각과 생성 순서로 흉내 내
//!   화면 갱신이 나가는 시점까지 같게 한다. [`AbandonedRoad::advance`]를 매 틱 부른다.

use super::reset_cycle::{ResetRule, cycle_end, cycle_start};

pub const FEE_MATCH_WINDOW_MS: i64 = 15_000;
const RESET_RULE: ResetRule = ResetRule::Weekly {
    day_of_week: 1,
    hour: 6,
};

pub fn fee_matches(first: i64, second: i64) -> bool {
    let elapsed = second - first;
    (0..FEE_MATCH_WINDOW_MS).contains(&elapsed)
}

/// 마정석 등급별 SEED 가치.
pub fn stone_value(grade: &str) -> i64 {
    match grade {
        "하급" => 500_000,
        "중급" => 5_000_000,
        "상급" => 50_000_000,
        "최상급" => 500_000_000,
        _ => 0,
    }
}

/// 넣은 순서를 지키는 작은 문자열 키 맵 (기존 JS 객체와 같은 순서로 보여 주기 위해).
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct OrderedMap<V>(pub Vec<(String, V)>);

impl<V: Default> OrderedMap<V> {
    pub fn get(&self, key: &str) -> Option<&V> {
        self.0.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }
    pub fn entry(&mut self, key: &str) -> &mut V {
        let index = match self.0.iter().position(|(k, _)| k == key) {
            Some(i) => i,
            None => {
                self.0.push((key.to_string(), V::default()));
                self.0.len() - 1
            }
        };
        &mut self.0[index].1
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct RegionDetail {
    pub count: i64,
    pub total_fee: i64,
    pub stone_gains: OrderedMap<i64>,
    pub stone_losses: OrderedMap<i64>,
    pub nu_encounters: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AbandonedState {
    pub regions: OrderedMap<i64>,
    pub profit: i64,
    pub is_active: bool,
    pub is_enabled: bool,
    pub stone_gains: OrderedMap<i64>,
    pub stone_losses: OrderedMap<i64>,
    pub total_fee: i64,
    pub unassigned_fee: i64,
    pub current_region: String,
    pub nu_encounters: i64,
    pub region_details: OrderedMap<RegionDetail>,
    pub last_nu_broadcast_time: Option<i64>,
    pub last_nu_broadcast_text: Option<String>,
}

/// 한 번의 호출에 쓰는 시각들.
#[derive(Clone, Copy, Debug)]
pub struct AbandonedTime {
    /// PC 시계 (타이머)
    pub now: i64,
    /// 인터넷 보정 시각 (주간 초기화 판정)
    pub corrected_now: i64,
    /// 로그 발생 시각 (PC 시계)
    pub event_at: i64,
    /// 로그 발생 시각을 보정 시간축으로 옮긴 값
    pub event_corrected_at: i64,
}

impl AbandonedTime {
    /// 로그와 무관한 호출 (설정 변경, 화면 조작, 틱)
    pub fn at(now: i64, corrected_now: i64) -> Self {
        Self {
            now,
            corrected_now,
            event_at: now,
            event_corrected_at: corrected_now,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AbandonedEffect {
    /// 모든 관련 창에 상태를 보낸다
    Update(AbandonedState),
    /// 지역 10회 도달 (실시간 기록일 때만)
    TenReached { region: String, count: i64 },
}

/// 프로필에 저장하는 상태 (기존 `captureProfileState`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AbandonedSnapshot {
    /// 주기를 저장하지 않던 이전 버전은 `None` (복원할 때 비운다)
    pub cycle_start: Option<i64>,
    pub state: AbandonedState,
    pub suppressed: bool,
    /// 짝을 기다리는 입장료 (금액, 감지 시각)
    pub pending_fee: Option<(i64, i64)>,
    pub last_region: Option<String>,
    pub last_entry_time: i64,
    pub hide_deadline: i64,
}

#[derive(Clone, Copy, Debug)]
struct Timer {
    at: i64,
    seq: u64,
}

#[derive(Clone, Debug)]
pub struct AbandonedRoad {
    state: AbandonedState,
    cycle_start: i64,
    suppressed: bool,
    pending_fee: Option<(i64, i64)>,
    last_region: Option<String>,
    last_entry_time: i64,
    hide_deadline: i64,
    hide_timer: Option<Timer>,
    reset_timer: Option<Timer>,
    seq: u64,
    auto_hide_minutes: i64,
}

impl AbandonedRoad {
    /// 앱 시작 (`start`): 설정의 사용 여부로 시작하고 주기 확인 타이머를 건다.
    ///
    /// 기존 구현처럼 처음 주기는 PC 시계로 정하고 곧바로 보정 시각으로 다시 확인한다. 두 시계가 주간 경계를
    /// 사이에 두면 시작하자마자 한 번 비우며, 그때의 화면 갱신을 함께 돌려준다.
    pub fn start(
        enabled: bool,
        auto_hide_minutes: Option<i64>,
        t: AbandonedTime,
    ) -> (Self, Vec<AbandonedEffect>) {
        let mut road = Self {
            state: AbandonedState {
                is_enabled: true,
                ..Default::default()
            },
            cycle_start: cycle_start(RESET_RULE, t.now),
            suppressed: false,
            pending_fee: None,
            last_region: None,
            last_entry_time: 0,
            hide_deadline: 0,
            hide_timer: None,
            reset_timer: None,
            seq: 0,
            auto_hide_minutes: auto_hide_minutes.unwrap_or(10),
        };
        road.state.is_enabled = enabled;
        let mut out = Vec::new();
        road.check_reset(t, &mut out);
        road.schedule_reset_check(t);
        (road, out)
    }

    pub fn state(&self) -> &AbandonedState {
        &self.state
    }

    /// 자동 숨김 설정(분)이 바뀌었다. 다음 활동부터 쓴다.
    pub fn set_auto_hide_minutes(&mut self, minutes: Option<i64>) {
        self.auto_hide_minutes = minutes.unwrap_or(10);
    }

    /// 프로필 저장용 상태 (`captureProfileState`). 주기가 바뀌었으면 먼저 비운다.
    pub fn capture(&mut self, t: AbandonedTime) -> (AbandonedSnapshot, Vec<AbandonedEffect>) {
        let mut out = Vec::new();
        self.check_reset(t, &mut out);
        let snapshot = AbandonedSnapshot {
            cycle_start: Some(self.cycle_start),
            state: self.state.clone(),
            suppressed: self.suppressed,
            pending_fee: self.pending_fee,
            last_region: self.last_region.clone(),
            last_entry_time: self.last_entry_time,
            hide_deadline: self.hide_deadline,
        };
        (snapshot, out)
    }

    /// 프로필 복원 (`restoreProfileState`). 지난 주기의 통계는 비우고(누 공지는 유지) 사용 여부는 지금 설정을 따른다.
    /// 표시는 원래 숨길 시각까지만 이어 간다.
    pub fn restore(
        &mut self,
        snapshot: Option<&AbandonedSnapshot>,
        enabled: bool,
        t: AbandonedTime,
    ) -> Vec<AbandonedEffect> {
        let mut out = Vec::new();
        let s = snapshot.cloned().unwrap_or_default();
        self.hide_timer = None;
        self.state = s.state;
        self.suppressed = s.suppressed;
        self.pending_fee = s.pending_fee;
        self.last_region = s.last_region.filter(|r| !r.is_empty());
        self.last_entry_time = s.last_entry_time;
        self.hide_deadline = s.hide_deadline;
        self.state.is_enabled = enabled;
        match s.cycle_start {
            Some(cycle) => {
                self.cycle_start = cycle;
                self.check_reset(t, &mut out);
            }
            None => {
                let suppressed = self.suppressed;
                self.reset_inner(t, &mut out);
                self.suppressed = suppressed;
            }
        }
        if !self.state.is_enabled {
            self.state.is_active = false;
        }
        if self.state.is_active && self.hide_deadline > t.now {
            let seq = self.next_seq();
            self.hide_timer = Some(Timer {
                at: self.hide_deadline,
                seq,
            });
        } else {
            self.state.is_active = false;
        }
        self.update(&mut out);
        out
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    fn update(&self, out: &mut Vec<AbandonedEffect>) {
        out.push(AbandonedEffect::Update(self.state.clone()));
    }

    fn schedule_reset_check(&mut self, t: AbandonedTime) {
        let wait = (cycle_end(RESET_RULE, t.corrected_now) - t.corrected_now).clamp(1, 60_000);
        let seq = self.next_seq();
        self.reset_timer = Some(Timer {
            at: t.now + wait,
            seq,
        });
    }

    fn reset_inner(&mut self, t: AbandonedTime, out: &mut Vec<AbandonedEffect>) {
        self.cycle_start = cycle_start(RESET_RULE, t.corrected_now);
        self.state = AbandonedState {
            is_enabled: self.state.is_enabled,
            last_nu_broadcast_time: self.state.last_nu_broadcast_time,
            last_nu_broadcast_text: self.state.last_nu_broadcast_text.take(),
            ..Default::default()
        };
        self.pending_fee = None;
        self.suppressed = false;
        self.last_region = None;
        self.last_entry_time = 0;
        self.hide_timer = None;
        self.hide_deadline = 0;
        self.update(out);
    }

    /// 통계 초기화 (`reset`). 사용 설정과 누 공지 기록은 유지한다.
    pub fn reset(&mut self, t: AbandonedTime) -> Vec<AbandonedEffect> {
        let mut out = Vec::new();
        self.reset_inner(t, &mut out);
        out
    }

    fn check_reset(&mut self, t: AbandonedTime, out: &mut Vec<AbandonedEffect>) {
        if self.cycle_start == cycle_start(RESET_RULE, t.corrected_now) {
            return;
        }
        let suppressed = self.suppressed;
        self.reset_inner(t, out);
        self.suppressed = suppressed;
    }

    fn accept_current_cycle(&mut self, t: AbandonedTime, out: &mut Vec<AbandonedEffect>) -> bool {
        self.check_reset(t, out);
        cycle_start(RESET_RULE, t.event_corrected_at) == self.cycle_start
    }

    fn refresh_activity(&mut self, t: AbandonedTime, out: &mut Vec<AbandonedEffect>) {
        self.hide_timer = None;
        if self.state.is_active {
            self.hide_deadline = t.event_at + self.auto_hide_minutes * 60_000;
            let remaining = self.hide_deadline - t.now;
            let seq = self.next_seq();
            self.hide_timer = Some(Timer {
                at: t.now + remaining.max(0),
                seq,
            });
            if remaining <= 0 {
                self.state.is_active = false;
            }
        }
        self.update(out);
    }

    fn activate_from_activity(&mut self, t: AbandonedTime, out: &mut Vec<AbandonedEffect>) {
        self.state.is_active = !self.suppressed;
        self.refresh_activity(t, out);
    }

    /// 시간이 지나 생기는 일(자동 숨김, 주기 확인)을 기존 타이머 순서대로 처리한다.
    pub fn advance(&mut self, t: AbandonedTime) -> Vec<AbandonedEffect> {
        let mut out = Vec::new();
        loop {
            let due = [
                self.hide_timer.map(|x| (x, true)),
                self.reset_timer.map(|x| (x, false)),
            ]
            .into_iter()
            .flatten()
            .filter(|(x, _)| x.at <= t.now)
            .min_by_key(|(x, _)| (x.at, x.seq));
            match due {
                None => break,
                Some((_, true)) => {
                    self.hide_timer = None;
                    self.state.is_active = false;
                    self.update(&mut out);
                }
                Some((_, false)) => {
                    self.reset_timer = None;
                    self.check_reset(t, &mut out);
                    self.schedule_reset_check(t);
                }
            }
        }
        out
    }

    pub fn on_fee(&mut self, amount: i64, t: AbandonedTime) -> Vec<AbandonedEffect> {
        let mut out = Vec::new();
        if !self.accept_current_cycle(t, &mut out) || !self.state.is_enabled {
            return out;
        }
        let now = t.event_at;
        if let Some(region) = self.last_region.clone()
            && fee_matches(self.last_entry_time, now)
        {
            self.last_region = None;
            self.state.region_details.entry(&region).total_fee += amount;
            self.state.profit -= amount;
            self.state.total_fee += amount;
            self.activate_from_activity(t, &mut out);
            return out;
        }
        self.last_region = None;
        self.state.profit -= amount;
        self.state.total_fee += amount;
        self.state.unassigned_fee += amount;
        self.pending_fee = Some((amount, now));
        self.activate_from_activity(t, &mut out);
        out
    }

    pub fn on_entry(
        &mut self,
        region: &str,
        count: i64,
        transient: bool,
        t: AbandonedTime,
    ) -> Vec<AbandonedEffect> {
        let mut out = Vec::new();
        if !self.accept_current_cycle(t, &mut out) || !self.state.is_enabled {
            return out;
        }
        let now = t.event_at;
        let fee = match self.pending_fee.take() {
            Some((amount, at)) if fee_matches(at, now) => amount,
            _ => 0,
        };
        if fee > 0 {
            self.state.unassigned_fee = (self.state.unassigned_fee - fee).max(0);
            self.last_region = None;
        } else {
            self.last_region = Some(region.to_string());
            self.last_entry_time = now;
        }
        *self.state.regions.entry(region) = count;
        self.state.current_region = region.to_string();
        let detail = self.state.region_details.entry(region);
        detail.count = count;
        detail.total_fee += fee;
        if count == 10 && transient {
            out.push(AbandonedEffect::TenReached {
                region: region.to_string(),
                count,
            });
        }
        self.activate_from_activity(t, &mut out);
        out
    }

    fn stone(
        &mut self,
        grade: &str,
        count: i64,
        gain: bool,
        t: AbandonedTime,
    ) -> Vec<AbandonedEffect> {
        let mut out = Vec::new();
        if !self.accept_current_cycle(t, &mut out) || !self.state.is_enabled {
            return out;
        }
        let grade = grade.trim();
        let value = stone_value(grade) * count;
        if gain {
            self.state.profit += value;
            *self.state.stone_gains.entry(grade) += count;
        } else {
            self.state.profit -= value;
            *self.state.stone_losses.entry(grade) += count;
            self.state.nu_encounters += 1;
        }
        let region = self.state.current_region.clone();
        if !region.is_empty() {
            let detail = self.state.region_details.entry(&region);
            if gain {
                *detail.stone_gains.entry(grade) += count;
            } else {
                *detail.stone_losses.entry(grade) += count;
                detail.nu_encounters += 1;
            }
        }
        self.activate_from_activity(t, &mut out);
        out
    }

    pub fn on_stone_gain(
        &mut self,
        grade: &str,
        count: i64,
        t: AbandonedTime,
    ) -> Vec<AbandonedEffect> {
        self.stone(grade, count, true, t)
    }

    pub fn on_stone_loss(
        &mut self,
        grade: &str,
        count: i64,
        t: AbandonedTime,
    ) -> Vec<AbandonedEffect> {
        self.stone(grade, count, false, t)
    }

    /// 누 마정석 대량 획득 서버 공지. `timestamp_text`는 로그의 시각 문자열.
    pub fn on_nu_broadcast(
        &mut self,
        timestamp_text: &str,
        t: AbandonedTime,
    ) -> Vec<AbandonedEffect> {
        let mut out = Vec::new();
        self.state.last_nu_broadcast_time = Some(t.event_at);
        self.state.last_nu_broadcast_text = Some(timestamp_text.to_string());
        if self.state.is_active {
            self.update(&mut out);
        }
        out
    }

    /// 사용자가 보이기·숨기기 (`forceVisible`)
    pub fn force_visible(&mut self, visible: bool, t: AbandonedTime) -> Vec<AbandonedEffect> {
        let mut out = Vec::new();
        self.check_reset(t, &mut out);
        self.suppressed = !visible;
        self.state.is_active = visible;
        if visible {
            self.refresh_activity(t, &mut out);
            return out;
        }
        self.hide_timer = None;
        self.update(&mut out);
        out
    }

    pub fn toggle_visibility(&mut self, t: AbandonedTime) -> Vec<AbandonedEffect> {
        let visible = !self.state.is_active;
        self.force_visible(visible, t)
    }

    /// 저장된 사용 설정을 반영한다 (`applyEnabled`). 통계는 지우지 않는다.
    pub fn apply_enabled(&mut self, enabled: bool) -> Vec<AbandonedEffect> {
        let mut out = Vec::new();
        self.state.is_enabled = enabled;
        if !enabled {
            self.suppressed = false;
            self.state.is_active = false;
            self.hide_timer = None;
            self.pending_fee = None;
            self.last_region = None;
            self.last_entry_time = 0;
        }
        self.update(&mut out);
        out
    }

    /// 새 게임 프로세스 세션: 이전 숨김 의도를 이어받지 않는다.
    pub fn begin_game_session(&mut self, t: AbandonedTime) -> Vec<AbandonedEffect> {
        let mut out = Vec::new();
        self.check_reset(t, &mut out);
        self.suppressed = false;
        out
    }

    /// 상태 조회 (`getState`): 주기가 바뀌었으면 먼저 비운다.
    pub fn get_state(&mut self, t: AbandonedTime) -> (AbandonedState, Vec<AbandonedEffect>) {
        let mut out = Vec::new();
        self.check_reset(t, &mut out);
        (self.state.clone(), out)
    }
}
