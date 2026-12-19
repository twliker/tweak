//! 기능 계약 — 채팅 로그 기반 버프 타이머 (기존 `modules/buffTimerManager.ts`의 상태 계산)
//!
//! - 시작 입력은 파서의 `BUFF_USED`뿐이다. 지속시간·이름은 `buffs.json` 정의를 쓴다.
//! - 같은 버프의 같거나 더 오래된 로그로 현재 타이머를 되돌리거나 연장하지 않는다. 이자벨 대미지는 재감지를 무시한다.
//! - `buffTimerEnabled`와 버프별 켜기·끄기를 모두 적용한다. 같은 `group`의 실제 버프는 서로 교체하고,
//!   설정 화면의 테스트 버프(`used_by == "test"`)는 예외로 여러 개를 함께 보여 준다.
//! - 매 틱(1초) 로그 시각 기준으로 남은 시간을 계산한다. 사용자 임계값과 고정 5초 경고를 각각 한 번만 낸다.
//! - 절전 중 지난 경고는 복귀 뒤 소리로 몰아 내지 않고 "놓친 알람" 이력으로만 남긴다([`BuffTimer::resume`]).
//! - 활성 버프 순서는 기존 JS `Map`과 같다: 같은 버프를 다시 켜면 자리를 유지하고, 지웠다 켜면 맨 뒤로 간다.
//! - 화면 갱신·소리·이력 기록은 앱이 한다. 시각(ms)과 설정은 바깥에서 받는다.

use std::collections::HashMap;

pub const FINAL_WARN_SEC: i64 = 5;
const MISSED_LOOKBACK_MS: i64 = 24 * 60 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuffDef {
    pub id: String,
    pub name: String,
    pub duration_ms: i64,
    pub group: Option<String>,
    pub image: String,
}

#[derive(Clone, Debug, Default)]
pub struct BuffSettings {
    pub enabled: bool,
    /// 버프별 켜기·끄기. 없으면 켜짐
    pub per_buff: HashMap<String, bool>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ActiveBuff {
    pub buff_id: String,
    pub name: String,
    pub duration_ms: i64,
    pub start_time: i64,
    pub used_by: String,
    /// 이미 경고한 임계값(초)
    pub warned: Vec<i64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuffPhase {
    Normal,
    /// 사용자 임계값 이내
    Warn1,
    /// 5초 이내
    Warn2,
}

impl BuffPhase {
    pub fn key(self) -> &'static str {
        match self {
            BuffPhase::Normal => "normal",
            BuffPhase::Warn1 => "warn1",
            BuffPhase::Warn2 => "warn2",
        }
    }
}

/// HUD에 보낼 버프 하나 (남은 시간이 짧은 순으로 정렬해 보냄).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuffState {
    pub buff_id: String,
    pub name: String,
    pub image: String,
    pub duration_ms: i64,
    pub remaining_ms: i64,
    pub used_by: String,
    pub phase: BuffPhase,
}

/// 틱에서 생긴 경고 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BuffWarning {
    pub buff_id: String,
    pub name: String,
    pub image: String,
    pub warn_sec: i64,
    pub phase: BuffPhase,
}

impl BuffWarning {
    /// "1분" / "10초"
    pub fn remaining_label(&self) -> String {
        remaining_label(self.warn_sec)
    }
}

pub fn remaining_label(warn_sec: i64) -> String {
    if warn_sec >= 60 {
        format!("{}분", warn_sec / 60)
    } else {
        format!("{warn_sec}초")
    }
}

/// 절전 중 놓친 경고 (`getMissedBuffWarnings`)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MissedWarning {
    pub buff_id: String,
    pub name: String,
    pub start_time: i64,
    pub warn_sec: i64,
    pub scheduled_at: i64,
    pub dedupe_key: String,
}

/// 절전 중 놓친 버프 경고의 이력 제목
pub const MISSED_TITLE: &str = "절전 중 놓친 알람";

impl MissedWarning {
    /// 이력 문구: `[이름] 1분 남음`·`[이름] 30초 남음` (기존 `_recordMissedSleepWarnings`)
    pub fn log_message(&self) -> String {
        let label = if self.warn_sec >= 60 {
            format!("{}분", self.warn_sec / 60)
        } else {
            format!("{}초", self.warn_sec)
        };
        format!("[{}] {label} 남음", self.name)
    }
}

/// 경고 임계값 목록: 사용자 값 + 5초, 중복 없이 큰 순.
fn thresholds(warn_seconds: &[i64]) -> Vec<i64> {
    let mut all: Vec<i64> = warn_seconds
        .iter()
        .copied()
        .chain([FINAL_WARN_SEC])
        .collect();
    all.sort_unstable_by(|a, b| b.cmp(a));
    all.dedup();
    all
}

pub fn missed_warnings<'a>(
    buffs: impl IntoIterator<Item = &'a ActiveBuff>,
    from: i64,
    to: i64,
    warn_seconds: &[i64],
) -> Vec<MissedWarning> {
    if to <= from {
        return Vec::new();
    }
    let ths: Vec<i64> = thresholds(warn_seconds)
        .into_iter()
        .filter(|v| *v > 0)
        .collect();
    let mut missed = Vec::new();
    for buff in buffs {
        for &warn_sec in &ths {
            if buff.duration_ms <= warn_sec * 1000 || buff.warned.contains(&warn_sec) {
                continue;
            }
            let scheduled_at = buff.start_time + buff.duration_ms - warn_sec * 1000;
            if scheduled_at < from || scheduled_at > to {
                continue;
            }
            missed.push(MissedWarning {
                buff_id: buff.buff_id.clone(),
                name: buff.name.clone(),
                start_time: buff.start_time,
                warn_sec,
                scheduled_at,
                dedupe_key: format!("buff:{}:{}:{}", buff.buff_id, buff.start_time, warn_sec),
            });
        }
    }
    missed.sort_by(|a, b| {
        a.scheduled_at
            .cmp(&b.scheduled_at)
            .then(b.warn_sec.cmp(&a.warn_sec))
    });
    missed
}

fn ceil_sec(ms: i64) -> i64 {
    (ms + 999).div_euclid(1000)
}

#[derive(Clone, Debug)]
pub struct BuffTimer {
    defs: HashMap<String, BuffDef>,
    active: Vec<ActiveBuff>,
    last_tick_at: i64,
    suspended_at: Option<i64>,
    suspended: Option<Vec<ActiveBuff>>,
}

impl BuffTimer {
    pub fn new(defs: impl IntoIterator<Item = BuffDef>, now: i64) -> Self {
        Self {
            defs: defs.into_iter().map(|d| (d.id.clone(), d)).collect(),
            active: Vec::new(),
            last_tick_at: now,
            suspended_at: None,
            suspended: None,
        }
    }

    pub fn active(&self) -> &[ActiveBuff] {
        &self.active
    }

    fn get(&self, id: &str) -> Option<&ActiveBuff> {
        self.active.iter().find(|b| b.buff_id == id)
    }

    /// 버프를 켠다(이미 켜져 있으면 다시 시작). HUD를 갱신해야 하면 true.
    pub fn activate(
        &mut self,
        buff_id: &str,
        used_by: &str,
        custom_duration_ms: Option<i64>,
        start_time: Option<i64>,
        now: i64,
        settings: &BuffSettings,
    ) -> bool {
        if !settings.enabled || settings.per_buff.get(buff_id) == Some(&false) {
            return false;
        }
        let is_test = used_by == "test";
        let existing = self.get(buff_id).cloned();
        if let Some(e) = &existing {
            let both_real = !is_test && e.used_by != "test";
            if is_test && e.used_by != "test" {
                return false; // 실제 버프가 켜져 있으면 테스트로 덮지 않음
            }
            if both_real && buff_id == "dmg_izabel" {
                return false;
            }
            if both_real && start_time.unwrap_or(now) <= e.start_time {
                return false;
            }
        }
        let Some(def) = self.defs.get(buff_id).cloned() else {
            return false;
        };
        if def.duration_ms <= 0 {
            return false;
        }
        if !is_test && let Some(group) = def.group.as_deref().filter(|g| *g != "none") {
            let defs = &self.defs;
            self.active.retain(|b| {
                b.buff_id == buff_id
                    || defs.get(&b.buff_id).and_then(|d| d.group.as_deref()) != Some(group)
            });
        }
        let buff = ActiveBuff {
            buff_id: buff_id.to_string(),
            name: def.name.clone(),
            duration_ms: custom_duration_ms.unwrap_or(def.duration_ms),
            start_time: start_time.unwrap_or(now),
            used_by: used_by.to_string(),
            warned: Vec::new(),
        };
        match self.active.iter_mut().find(|b| b.buff_id == buff_id) {
            Some(slot) => *slot = buff,
            None => self.active.push(buff),
        }
        true
    }

    pub fn deactivate(&mut self, buff_id: &str) -> bool {
        let before = self.active.len();
        self.active.retain(|b| b.buff_id != buff_id);
        before != self.active.len()
    }

    /// 매니저 중지 (`stop`)
    pub fn clear(&mut self) {
        self.active.clear();
        self.suspended_at = None;
        self.suspended = None;
    }

    /// 테스트 버프만 지운다 (`clearTestBuffs`). 지운 게 있으면 true.
    pub fn clear_test_buffs(&mut self) -> bool {
        let before = self.active.len();
        self.active.retain(|b| b.used_by != "test");
        before != self.active.len()
    }

    /// 모두 지운다 (`clearAllBuffs`). 지운 게 있으면 true.
    pub fn clear_all(&mut self) -> bool {
        let had = !self.active.is_empty();
        self.active.clear();
        had
    }

    /// 프로필 저장용: 테스트 버프와 정의 없는 버프는 뺀다 (`captureProfileState`).
    pub fn capture(&self) -> Vec<ActiveBuff> {
        self.active
            .iter()
            .filter(|b| b.used_by != "test" && self.defs.contains_key(&b.buff_id))
            .cloned()
            .collect()
    }

    /// 프로필 복원 (`restoreProfileState`): 원래 종료 시각을 유지하고, 이미 지난 경고는 다시 내지 않는다.
    pub fn restore(&mut self, state: &[ActiveBuff], now: i64, warn_seconds: &[i64]) {
        self.active.clear();
        self.suspended_at = None;
        self.suspended = None;
        self.last_tick_at = now;
        for buff in state {
            let remaining = buff.start_time + buff.duration_ms - now;
            if buff.used_by == "test" || !self.defs.contains_key(&buff.buff_id) || remaining <= 0 {
                continue;
            }
            let mut b = buff.clone();
            for s in warn_seconds.iter().copied().chain([FINAL_WARN_SEC]) {
                if remaining <= s * 1000 && !b.warned.contains(&s) {
                    b.warned.push(s);
                }
            }
            match self.active.iter_mut().find(|x| x.buff_id == b.buff_id) {
                Some(slot) => *slot = b,
                None => self.active.push(b),
            }
        }
    }

    /// 1초 틱: 만료를 지우고 경고를 낸다. 돌려준 `bool`이 true면 HUD를 갱신한다
    /// (기존과 같이 활성 버프가 하나라도 있으면 매 틱 갱신).
    pub fn tick(&mut self, now: i64, warn_seconds: &[i64]) -> (Vec<BuffWarning>, bool) {
        self.last_tick_at = now;
        let mut changed = false;
        let mut warnings = Vec::new();
        let ths = thresholds(warn_seconds);
        let defs = &self.defs;
        self.active.retain_mut(|buff| {
            let remaining = buff.duration_ms - (now - buff.start_time);
            if remaining <= 0 {
                changed = true;
                return false;
            }
            let remaining_sec = ceil_sec(remaining);
            for &warn_sec in &ths {
                if buff.duration_ms > warn_sec * 1000
                    && remaining_sec <= warn_sec
                    && !buff.warned.contains(&warn_sec)
                {
                    buff.warned.push(warn_sec);
                    warnings.push(BuffWarning {
                        buff_id: buff.buff_id.clone(),
                        name: buff.name.clone(),
                        image: defs
                            .get(&buff.buff_id)
                            .map(|d| d.image.clone())
                            .unwrap_or_default(),
                        warn_sec,
                        phase: if warn_sec <= FINAL_WARN_SEC {
                            BuffPhase::Warn2
                        } else {
                            BuffPhase::Warn1
                        },
                    });
                    changed = true;
                }
            }
            true
        });
        (warnings, changed || !self.active.is_empty())
    }

    /// HUD 상태: 남은 시간이 짧은 순 (같으면 켠 순서).
    pub fn states(&self, now: i64, warn_seconds: &[i64]) -> Vec<BuffState> {
        let first_warn = warn_seconds.iter().copied().max();
        let mut states: Vec<BuffState> = self
            .active
            .iter()
            .map(|b| {
                let remaining_ms = (b.duration_ms - (now - b.start_time)).max(0);
                let sec = ceil_sec(remaining_ms);
                let phase = if sec <= FINAL_WARN_SEC {
                    BuffPhase::Warn2
                } else if first_warn.is_some_and(|w| sec <= w) {
                    BuffPhase::Warn1
                } else {
                    BuffPhase::Normal
                };
                BuffState {
                    buff_id: b.buff_id.clone(),
                    name: b.name.clone(),
                    image: self
                        .defs
                        .get(&b.buff_id)
                        .map(|d| d.image.clone())
                        .unwrap_or_default(),
                    duration_ms: b.duration_ms,
                    remaining_ms,
                    used_by: b.used_by.clone(),
                    phase,
                }
            })
            .collect();
        states.sort_by_key(|s| s.remaining_ms);
        states
    }

    /// 마지막 틱 시각 (ms)
    pub fn last_tick_at(&self) -> i64 {
        self.last_tick_at
    }

    /// 절전 시작: 지금 상태를 기억한다.
    pub fn suspend(&mut self, now: i64) {
        self.suspended_at = Some(now);
        self.suspended = Some(self.active.clone());
    }

    /// 절전에서 돌아옴: 그 사이 지난 경고 목록. 앱은 각각을 "놓친 알람" 이력으로 기록하고
    /// 결과를 [`BuffTimer::confirm_missed`]로 알려 준다.
    pub fn resume(&self, now: i64, warn_seconds: &[i64]) -> Vec<MissedWarning> {
        let from = self
            .suspended_at
            .unwrap_or(self.last_tick_at)
            .max(now - MISSED_LOOKBACK_MS);
        let source = self.suspended.as_ref().unwrap_or(&self.active);
        missed_warnings(source, from, now, warn_seconds)
    }

    /// 놓친 경고 기록 결과를 반영한다. `recorded[i]`는 `missed[i]`가 기록됐는지.
    /// 모두 기록됐을 때만 절전 상태를 비운다(실패하면 다음 복귀 때 다시 시도).
    pub fn confirm_missed(&mut self, missed: &[MissedWarning], recorded: &[bool], now: i64) {
        for (w, ok) in missed.iter().zip(recorded) {
            if !ok {
                continue;
            }
            if let Some(b) = self.active.iter_mut().find(|b| b.buff_id == w.buff_id)
                && b.start_time == w.start_time
                && !b.warned.contains(&w.warn_sec)
            {
                b.warned.push(w.warn_sec);
            }
        }
        if recorded.iter().all(|ok| *ok) {
            self.suspended_at = None;
            self.suspended = None;
            self.last_tick_at = now;
        }
    }
}
