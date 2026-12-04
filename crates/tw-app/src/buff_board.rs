//! 버프 타이머 화면 상태 (기존 `game-overlay.html`의 버프 HUD·가운데 알림·켜고 끄기 안내와
//! `buffTimerManager.ts`의 `_triggerWarning`).
//!
//! 기능 계약
//! - 추적기가 보낸 버프 목록(남은 시간이 짧은 순)을 그대로 보인다.
//! - 경고: "화면 알림"이 켜져 있으면 임박(5초 이내) 경고에서 뱃지를 깜빡이고, "가운데 알림"도 켜져 있으면
//!   5초 경고에서 화면 가운데에 2초 보인 뒤 0.3초 동안 사라지는 알림을 띄운다.
//!   "소리 알림"이 켜져 있으면 알람 이력에 남기고 소리를 울린다.
//! - Ctrl+Shift+B로 HUD를 숨기거나 다시 보이고, 3.5초 동안 켜짐·꺼짐 안내를 띄운다.

use std::time::{Duration, Instant};

use serde_json::{Map, Value};
use tw_core::buff_display::{shows_center_alert, warning_text};
use tw_core::trackers::buff_timer::{BuffPhase, BuffState, BuffWarning};

/// 가운데 알림이 보이는 시간 (2초 + 사라지는 0.3초)
pub const CENTER_ALERT_SHOWN: Duration = Duration::from_millis(2_000);
pub const CENTER_ALERT_FADE: Duration = Duration::from_millis(300);
/// 켜짐·꺼짐 안내
pub const TOGGLE_TOAST: Duration = Duration::from_millis(3_500);
/// 임박 경고 깜빡임 (0.32초)
pub const FLASH: Duration = Duration::from_millis(320);

/// 프로필별 버프 알림 설정 (없으면 모두 켜짐).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BuffAlertSettings {
    pub visual: bool,
    pub audio: bool,
    pub center: bool,
}

impl Default for BuffAlertSettings {
    fn default() -> Self {
        Self {
            visual: true,
            audio: true,
            center: true,
        }
    }
}

impl BuffAlertSettings {
    pub fn from_values(values: &Map<String, Value>) -> Self {
        let on = |k: &str| values.get(k).and_then(Value::as_bool) != Some(false);
        Self {
            visual: on("buffTimerVisualAlert"),
            audio: on("buffTimerAudioAlert"),
            center: on("buffTimerCenterAlert"),
        }
    }
}

/// 경고 하나에 할 일.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WarningActions {
    pub flash: bool,
    pub center: bool,
    /// 소리를 울리고 알람 이력에 남길 문구
    pub sound: Option<String>,
}

pub fn warning_actions(w: &BuffWarning, s: BuffAlertSettings) -> WarningActions {
    WarningActions {
        flash: s.visual && w.phase == BuffPhase::Warn2,
        center: s.visual && shows_center_alert(s.center, w.warn_sec),
        sound: s.audio.then(|| warning_text(&w.name, w.warn_sec, w.phase)),
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct CenterAlert {
    pub name: String,
    pub image: String,
    pub at: Instant,
}

impl CenterAlert {
    /// 0~1, 마지막 0.3초 동안 사라진다.
    pub fn opacity(&self, now: Instant) -> f32 {
        let e = now.saturating_duration_since(self.at);
        if e <= CENTER_ALERT_SHOWN {
            1.
        } else {
            let fade = (e - CENTER_ALERT_SHOWN).as_secs_f32() / CENTER_ALERT_FADE.as_secs_f32();
            (1. - fade).max(0.)
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToggleToast {
    pub shown: bool,
    pub active_count: usize,
    pub at: Instant,
}

impl ToggleToast {
    pub fn title(&self) -> &'static str {
        if self.shown {
            "버프 타이머 HUD 켜짐"
        } else {
            "버프 타이머 HUD 꺼짐"
        }
    }

    pub fn detail(&self) -> String {
        match (self.shown, self.active_count) {
            (true, 0) => "활성화된 버프가 없어 타이머 항목은 아직 표시되지 않습니다.".into(),
            (true, n) => format!("활성 버프 {n}개를 표시합니다."),
            (false, _) => "버프 타이머 HUD를 숨겼습니다.".into(),
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct BuffBoard {
    pub states: Vec<BuffState>,
    pub alerts: Vec<CenterAlert>,
    /// 깜빡이는 뱃지와 시작 시각
    pub flashes: Vec<(String, Instant)>,
    /// Ctrl+Shift+B로 숨겼는지 (다음에 켤 때까지)
    pub hidden: bool,
    pub toast: Option<ToggleToast>,
}

impl BuffBoard {
    pub fn show_warning(&mut self, w: &BuffWarning, actions: &WarningActions, at: Instant) {
        if actions.flash {
            self.flashes.retain(|(id, _)| id != &w.buff_id);
            self.flashes.push((w.buff_id.clone(), at));
        }
        if actions.center {
            self.alerts.push(CenterAlert {
                name: w.name.clone(),
                image: w.image.clone(),
                at,
            });
        }
    }

    pub fn toggle_hidden(&mut self, at: Instant) {
        self.hidden = !self.hidden;
        self.toast = Some(ToggleToast {
            shown: !self.hidden,
            active_count: self.states.len(),
            at,
        });
    }

    /// 다 보인 알림·깜빡임·안내를 지운다. 지운 게 있으면 true.
    pub fn prune(&mut self, now: Instant) -> bool {
        let before = (self.alerts.len(), self.flashes.len(), self.toast.is_some());
        self.alerts.retain(|a| {
            now.saturating_duration_since(a.at) < CENTER_ALERT_SHOWN + CENTER_ALERT_FADE
        });
        self.flashes
            .retain(|(_, at)| now.saturating_duration_since(*at) < FLASH);
        if self
            .toast
            .is_some_and(|t| now.saturating_duration_since(t.at) >= TOGGLE_TOAST)
        {
            self.toast = None;
        }
        before != (self.alerts.len(), self.flashes.len(), self.toast.is_some())
    }

    /// 게임 위 버프 HUD 창이 있어야 하는지.
    pub fn wants_hud(&self) -> bool {
        !self.hidden && !self.states.is_empty()
    }

    /// 가운데 알림 창이 있어야 하는지.
    pub fn wants_alerts(&self) -> bool {
        !self.alerts.is_empty() || self.toast.is_some()
    }

    /// 깜빡임 시작 후 지난 시간.
    pub fn flash_elapsed(&self, buff_id: &str, now: Instant) -> Option<Duration> {
        self.flashes
            .iter()
            .find(|(id, _)| id == buff_id)
            .map(|(_, at)| now.saturating_duration_since(*at))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn warning(sec: i64) -> BuffWarning {
        BuffWarning {
            buff_id: "exp_heart".into(),
            name: "경험의 심장".into(),
            image: String::new(),
            warn_sec: sec,
            phase: if sec <= 5 {
                BuffPhase::Warn2
            } else {
                BuffPhase::Warn1
            },
        }
    }

    #[test]
    fn actions_follow_settings() {
        let all = BuffAlertSettings::default();
        assert_eq!(
            warning_actions(&warning(5), all),
            WarningActions {
                flash: true,
                center: true,
                sound: Some("[임박] 경험의 심장 5초 전!".into())
            }
        );
        let w60 = warning_actions(&warning(60), all);
        assert_eq!((w60.flash, w60.center), (false, false));
        assert_eq!(w60.sound.as_deref(), Some("[경고] 경험의 심장 1분 남음"));
        let quiet = BuffAlertSettings {
            visual: false,
            audio: false,
            center: true,
        };
        assert_eq!(
            warning_actions(&warning(5), quiet),
            WarningActions {
                flash: false,
                center: false,
                sound: None
            }
        );
        let mut values = Map::new();
        values.insert("buffTimerCenterAlert".into(), Value::Bool(false));
        let s = BuffAlertSettings::from_values(&values);
        assert!(s.visual && s.audio && !s.center);
    }

    #[test]
    fn board_lifecycle() {
        let t0 = Instant::now();
        let mut b = BuffBoard::default();
        let a = warning_actions(&warning(5), BuffAlertSettings::default());
        b.show_warning(&warning(5), &a, t0);
        assert!(b.wants_alerts() && !b.wants_hud());
        assert!((b.alerts[0].opacity(t0 + Duration::from_millis(2_150)) - 0.5).abs() < 1e-3);
        assert!(!b.prune(t0 + Duration::from_millis(100)));
        assert!(b.prune(t0 + Duration::from_millis(400)));
        assert_eq!(b.flashes.len(), 0);
        assert!(b.prune(t0 + Duration::from_millis(2_300)));
        assert!(!b.wants_alerts());
        b.toggle_hidden(t0);
        assert_eq!(b.toast.unwrap().detail(), "버프 타이머 HUD를 숨겼습니다.");
        b.toggle_hidden(t0);
        assert_eq!(
            b.toast.unwrap().detail(),
            "활성화된 버프가 없어 타이머 항목은 아직 표시되지 않습니다."
        );
        assert!(b.prune(t0 + TOGGLE_TOAST));
    }
}
