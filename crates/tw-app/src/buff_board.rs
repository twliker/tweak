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
use tw_core::motion::{EASE, EASE_IN, OVERSHOOT, STANDARD, fraction, lerp};
use tw_core::trackers::buff_timer::{BuffPhase, BuffState, BuffWarning};

/// 가운데 알림이 보이는 시간 (2초 + 사라지는 0.3초)
pub const CENTER_ALERT_SHOWN: Duration = Duration::from_millis(2_000);
pub const CENTER_ALERT_FADE: Duration = Duration::from_millis(300);
/// 가운데 알림이 나타나는 시간
pub const CENTER_ALERT_ENTER: Duration = Duration::from_millis(200);
/// 뱃지가 나타나고 사라지는 시간
pub const BADGE_ENTER: Duration = Duration::from_millis(350);
pub const BADGE_LEAVE: Duration = Duration::from_millis(280);
/// 켜짐·꺼짐 안내 (뒤에 0.3초 동안 사라진다)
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
    /// 나타나고 사라지는 움직임. 0.2초 동안 아래에서 올라오며 커지고, 마지막 0.3초 동안 위로 사라진다.
    pub fn pose(&self, now: Instant) -> Pose {
        if now.saturating_duration_since(self.at) <= CENTER_ALERT_SHOWN {
            return Pose::entering(fraction(self.at, now, CENTER_ALERT_ENTER), 0.88);
        }
        let k = EASE.at(fraction(
            self.at + CENTER_ALERT_SHOWN,
            now,
            CENTER_ALERT_FADE,
        ));
        Pose {
            opacity: 1. - k,
            y: -6. * k,
            scale: lerp(1., 0.92, k),
        }
    }
}

/// 움직이는 요소의 지금 모양
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pose {
    pub opacity: f32,
    /// 아래로 밀린 거리
    pub y: f32,
    pub scale: f32,
}

impl Pose {
    pub const REST: Pose = Pose {
        opacity: 1.,
        y: 0.,
        scale: 1.,
    };

    /// 아래 10에서 올라오며 `small`배에서 살짝 넘쳤다 제 크기가 된다.
    pub fn entering(p: f32, small: f32) -> Pose {
        let k = OVERSHOOT.at(p);
        Pose {
            opacity: k.clamp(0., 1.),
            y: 10. * (1. - k),
            scale: lerp(small, 1., k),
        }
    }

    /// 버프 뱃지가 위로 8 올라가며 작아진다.
    pub fn badge_leaving(p: f32) -> Pose {
        let k = EASE_IN.at(p);
        Pose {
            opacity: 1. - k,
            y: -8. * k,
            scale: lerp(1., 0.82, k),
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
    /// 마지막 0.3초 동안 흐려지며 왼쪽으로 밀린 정도 (0~1)
    pub fn left(&self, now: Instant) -> f32 {
        STANDARD.at(fraction(self.at + TOGGLE_TOAST, now, CENTER_ALERT_FADE))
    }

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
    /// 나타나는 뱃지와 시작 시각
    pub entering: Vec<(String, Instant)>,
    /// 사라지는 뱃지와 시작 시각
    pub leaving: Vec<(BuffState, Instant)>,
    /// 깜빡이는 뱃지와 시작 시각
    pub flashes: Vec<(String, Instant)>,
    /// Ctrl+Shift+B나 버프 타이머 창에서 숨겼는지
    pub hidden: bool,
    pub toast: Option<ToggleToast>,
}

impl BuffBoard {
    /// 활성 버프 목록을 바꾼다. 새 뱃지는 나타나고, 빠진 뱃지는 사라지기 시작한다.
    pub fn set_states(&mut self, states: Vec<BuffState>, at: Instant) {
        let has = |list: &[BuffState], id: &str| list.iter().any(|s| s.buff_id == id);
        for old in std::mem::take(&mut self.states) {
            if !has(&states, &old.buff_id) {
                self.entering.retain(|(id, _)| id != &old.buff_id);
                self.leaving.push((old, at));
            } else {
                self.states.push(old);
            }
        }
        for new in &states {
            if !has(&self.states, &new.buff_id) {
                self.leaving.retain(|(s, _)| s.buff_id != new.buff_id);
                self.entering.push((new.buff_id.clone(), at));
            }
        }
        self.states = states;
    }

    /// 뱃지가 나타나는 중이면 지난 비율 (0~1)
    pub fn enter_fraction(&self, buff_id: &str, now: Instant) -> Option<f32> {
        self.entering
            .iter()
            .find(|(id, _)| id == buff_id)
            .map(|(_, at)| fraction(*at, now, BADGE_ENTER))
    }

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
        let count = |b: &Self| {
            (
                b.alerts.len(),
                b.flashes.len(),
                b.toast.is_some(),
                b.entering.len(),
                b.leaving.len(),
            )
        };
        let before = count(self);
        let within = |at: Instant, d: Duration| now.saturating_duration_since(at) < d;
        self.entering.retain(|(_, at)| within(*at, BADGE_ENTER));
        self.leaving.retain(|(_, at)| within(*at, BADGE_LEAVE));
        self.alerts.retain(|a| {
            now.saturating_duration_since(a.at) < CENTER_ALERT_SHOWN + CENTER_ALERT_FADE
        });
        self.flashes
            .retain(|(_, at)| now.saturating_duration_since(*at) < FLASH);
        if self.toast.is_some_and(|t| {
            now.saturating_duration_since(t.at) >= TOGGLE_TOAST + CENTER_ALERT_FADE
        }) {
            self.toast = None;
        }
        before != count(self)
    }

    /// 시각에 맞춰 지울 알림·깜빡임·안내가 남았는지.
    pub fn timed(&self) -> bool {
        !(self.alerts.is_empty()
            && self.flashes.is_empty()
            && self.entering.is_empty()
            && self.leaving.is_empty())
            || self.toast.is_some()
    }

    /// 게임 위 버프 HUD 창이 있어야 하는지.
    pub fn wants_hud(&self) -> bool {
        !self.hidden && !(self.states.is_empty() && self.leaving.is_empty())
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
        let pose = |ms| b.alerts[0].pose(t0 + Duration::from_millis(ms));
        assert_eq!((pose(0).opacity, pose(0).y, pose(0).scale), (0., 10., 0.88));
        assert_eq!((pose(200), pose(2_000)), (Pose::REST, Pose::REST));
        assert!(pose(2_150).opacity > 0. && pose(2_150).opacity < 0.5);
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
        let toast = b.toast.unwrap();
        assert_eq!(toast.left(t0 + TOGGLE_TOAST), 0.);
        assert!(!b.prune(t0 + TOGGLE_TOAST));
        assert_eq!(toast.left(t0 + TOGGLE_TOAST + CENTER_ALERT_FADE), 1.);
        assert!(b.prune(t0 + TOGGLE_TOAST + CENTER_ALERT_FADE));
    }

    #[test]
    fn badges_enter_and_leave() {
        let t0 = Instant::now();
        let ms = |n| t0 + Duration::from_millis(n);
        let state = |id: &str| BuffState {
            buff_id: id.into(),
            name: id.into(),
            image: String::new(),
            duration_ms: 1_000,
            remaining_ms: 500,
            used_by: "log".into(),
            phase: BuffPhase::Normal,
        };
        let mut b = BuffBoard::default();
        b.set_states(vec![state("a"), state("b")], t0);
        assert_eq!(b.enter_fraction("a", t0), Some(0.));
        // 남은 시간만 바뀌면 다시 나타나지 않는다
        assert!(b.prune(ms(350)));
        b.set_states(vec![state("a"), state("b")], ms(400));
        assert_eq!(b.enter_fraction("a", ms(400)), None);
        // 마지막 뱃지가 사라지는 동안 창을 둔다
        b.set_states(Vec::new(), ms(1_000));
        assert!(b.wants_hud() && b.leaving.len() == 2);
        // 사라지는 중에 다시 켜지면 나타난다
        b.set_states(vec![state("b")], ms(1_100));
        assert_eq!(b.leaving.len(), 1);
        assert_eq!(b.enter_fraction("b", ms(1_100)), Some(0.));
        b.set_states(Vec::new(), ms(1_200));
        assert!(b.entering.is_empty());
        assert!(!b.prune(ms(1_279)));
        assert!(b.prune(ms(1_480)));
        assert!(!b.wants_hud());
    }
}
