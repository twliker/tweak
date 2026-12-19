//! 어벤던로드·발굴지·보급품 화면 상태 (기존 `game-overlay.html`의 `#abandoned-widget`·`#digsite-widget`·
//! 어벤던로드 10회 알림, `companion-hud.ts`의 보급품 발판 안내).
//!
//! 기능 계약
//! - 추적기가 보낸 어벤던로드 상태·발굴지 현황·보급품 판을 그대로 둔다. 보일지는 각 화면 규칙
//!   ([`tw_core::field_hud_display`])과 프로필 설정(발굴지 안내·보급품 안내)으로 정한다.
//! - 어벤던로드 지역 10회 도달은 "어벤던로드 알림"이 켜져 있으면 화면 가운데 알림(4.5초)을 띄우고,
//!   알람 이력에 남긴 뒤 소리를 울린다(기존 `abandonedAlertSound`·`abandonedAlertVolume` 기본값 `orb.mp3`·40%).

use std::time::{Duration, Instant};

use serde_json::{Map, Value};
use tw_core::field_hud_display::{digsite_visible, supply_colors};
use tw_core::trackers::abandoned::{AbandonedEffect, AbandonedState};
use tw_core::trackers::digsite::DigsiteBoard;
use tw_core::trackers::supply::SupplyRun;

/// 10회 알림 카드가 보이는 시간 (기존 `ar-alert-show` 4.5초)
pub const TEN_ALERT: Duration = Duration::from_millis(4_500);
/// 10회 알림음 (설정 묶음 전 기본값)
pub const TEN_SOUND: &str = "orb.mp3";
pub const TEN_VOLUME: u8 = 40;

/// 어벤던로드 10회 알림음 (이 PC 설정 `abandonedAlertSound`·`abandonedAlertVolume`, `none`이면 소리 없음)
pub fn ten_sound(device: &serde_json::Map<String, serde_json::Value>) -> Option<(String, u8)> {
    tw_core::mechanic_alert::sound_choice(
        device,
        "abandonedAlertSound",
        "abandonedAlertVolume",
        TEN_SOUND,
        TEN_VOLUME,
    )
}
/// 10회 알림 토스트 문구 (기존 `label`)
pub const TEN_TOAST: &str = "어벤던로드 10회 완료";

/// 프로필별 설정 (없으면 모두 켜짐).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FieldSettings {
    pub digsite: bool,
    pub supply: bool,
    pub abandoned_alert: bool,
}

impl Default for FieldSettings {
    fn default() -> Self {
        Self {
            digsite: true,
            supply: true,
            abandoned_alert: true,
        }
    }
}

impl FieldSettings {
    pub fn from_values(values: &Map<String, Value>) -> Self {
        let on = |k: &str| values.get(k).and_then(Value::as_bool) != Some(false);
        Self {
            digsite: on("digsiteHudEnabled"),
            supply: on("supplyHelperEnabled"),
            abandoned_alert: on("abandonedAlertEnabled"),
        }
    }
}

/// 알람 이력 문구 (기존 `logMessage`).
pub fn ten_log_message(region: &str) -> String {
    format!("[어벤던로드] {region} 지역 10회 도달")
}

#[derive(Clone, Debug, PartialEq)]
pub struct TenAlert {
    pub region: String,
    pub at: Instant,
}

impl TenAlert {
    /// 기존 애니메이션: 0.54초 동안 나타나고(크기 0.35→1.07), 마지막 0.45초 동안 사라진다.
    pub fn opacity(&self, now: Instant) -> f32 {
        let p = now.saturating_duration_since(self.at).as_secs_f32() / TEN_ALERT.as_secs_f32();
        if p < 0.12 {
            p / 0.12
        } else if p < 0.9 {
            1.
        } else {
            ((1. - p) / 0.1).max(0.)
        }
    }

    pub fn scale(&self, now: Instant) -> f32 {
        let p = now.saturating_duration_since(self.at).as_secs_f32() / TEN_ALERT.as_secs_f32();
        if p < 0.12 {
            0.35 + (1.07 - 0.35) * p / 0.12
        } else if p < 0.34 {
            1.07 - 0.07 * (p - 0.12) / 0.22
        } else if p < 0.9 {
            1.
        } else {
            1. + 0.06 * (p - 0.9) / 0.1
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct FieldBoard {
    pub abandoned: AbandonedState,
    pub digsite: DigsiteBoard,
    pub supply: SupplyRun,
    pub ten_alert: Option<TenAlert>,
    pub settings: FieldSettings,
}

impl FieldBoard {
    /// 어벤던로드 효과를 반영한다. 10회 도달 알림을 띄웠으면 알람·소리용 지역 이름을 돌려준다.
    pub fn apply_abandoned(&mut self, effect: AbandonedEffect, at: Instant) -> Option<String> {
        match effect {
            AbandonedEffect::Update(state) => {
                self.abandoned = state;
                None
            }
            AbandonedEffect::TenReached { region, .. } => {
                if !self.settings.abandoned_alert {
                    return None;
                }
                self.ten_alert = Some(TenAlert {
                    region: region.clone(),
                    at,
                });
                Some(region)
            }
        }
    }

    pub fn wants_abandoned(&self) -> bool {
        self.abandoned.is_active
    }

    pub fn wants_digsite(&self, now_ms: i64) -> bool {
        digsite_visible(&self.digsite, self.settings.digsite, now_ms)
    }

    pub fn supply_order(&self, now_ms: i64) -> &[String] {
        supply_colors(&self.supply, self.settings.supply, now_ms)
    }

    /// 가운데 알림 창(10회 알림·보급품 발판)이 있어야 하는지.
    pub fn wants_center(&self, now_ms: i64) -> bool {
        self.ten_alert.is_some() || !self.supply_order(now_ms).is_empty()
    }

    /// 다 보인 10회 알림을 지운다. 지웠으면 true.
    pub fn prune(&mut self, now: Instant) -> bool {
        if self
            .ten_alert
            .as_ref()
            .is_some_and(|a| now.saturating_duration_since(a.at) >= TEN_ALERT)
        {
            self.ten_alert = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ten_alert_follows_setting_and_expires() {
        let t0 = Instant::now();
        let mut b = FieldBoard::default();
        let ten = || AbandonedEffect::TenReached {
            region: "카디프".into(),
            count: 10,
        };
        assert_eq!(b.apply_abandoned(ten(), t0), Some("카디프".into()));
        assert!(b.wants_center(0));
        let a = b.ten_alert.clone().unwrap();
        assert_eq!(a.opacity(t0), 0.);
        assert_eq!(a.opacity(t0 + Duration::from_secs(2)), 1.);
        assert!((a.scale(t0 + Duration::from_millis(540)) - 1.07).abs() < 1e-3);
        assert!(!b.prune(t0 + Duration::from_secs(4)));
        assert!(b.prune(t0 + TEN_ALERT));
        assert!(!b.wants_center(0));
        b.settings.abandoned_alert = false;
        assert_eq!(b.apply_abandoned(ten(), t0), None);
        assert_eq!(
            ten_log_message("카디프"),
            "[어벤던로드] 카디프 지역 10회 도달"
        );
        let mut v = Map::new();
        v.insert("supplyHelperEnabled".into(), Value::Bool(false));
        let s = FieldSettings::from_values(&v);
        assert!(s.digsite && !s.supply && s.abandoned_alert);
    }
}

/// 게임 가운데 같은 자리의 알림 (기믹 알림 창과 필드 가운데 알림 창이 나눠 그린다)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CenterAlert {
    Mechanic(tw_core::mechanic_alert::AlertKind),
    /// 보급품 발판 순서
    Supply,
    /// 어벤던로드 10회
    Ten,
}

/// 지금 가운데에 보일 알림 하나 (기존 `notification-priority.ts`: 겹치면 차례가 높고 나중 것만 보인다).
pub fn center_winner(
    mechanic: &tw_core::mechanic_alert::MechanicBoard,
    field: &FieldBoard,
    now_ms: i64,
    now: Instant,
) -> Option<CenterAlert> {
    let mut candidates: Vec<(CenterAlert, u8, i64)> = mechanic
        .shown
        .iter()
        .filter(|s| s.gone_at() > now_ms)
        .map(|s| {
            let kind = s.alert.kind();
            (CenterAlert::Mechanic(kind), kind.center_priority(), s.at)
        })
        .collect();
    if !field.supply_order(now_ms).is_empty() {
        let since = field.supply.order_expires_at - tw_core::trackers::supply::ORDER_MS;
        candidates.push((CenterAlert::Supply, 3, since));
    }
    if let Some(ten) = &field.ten_alert {
        let since = now_ms - now.saturating_duration_since(ten.at).as_millis() as i64;
        candidates.push((CenterAlert::Ten, 1, since));
    }
    tw_core::notification_layout::center_winner(&candidates)
}

#[cfg(test)]
mod center_tests {
    use std::time::{Duration, Instant};

    use tw_core::mechanic_alert::{Alert, AlertKind, MechanicBoard};
    use tw_core::trackers::supply::SupplyRun;

    use super::*;

    #[test]
    fn supply_and_ten_compete_with_mechanic_alerts() {
        let now = 1_000_000;
        let at = Instant::now();
        let mut field = FieldBoard::default();
        field.settings.supply = true;
        let mut mech = MechanicBoard::default();
        assert_eq!(center_winner(&mech, &field, now, at), None);

        // 보급품(행동 기믹 3)은 나중에 뜬 도전과제(1)에 가리지 않는다.
        field.supply = SupplyRun {
            expires_at: now + 600_000,
            order_expires_at: now + 8_000,
            colors: vec!["파랑".into()],
        };
        mech.show(Alert::Pitta, now);
        assert_eq!(
            center_winner(&mech, &field, now, at),
            Some(CenterAlert::Supply)
        );

        // 같은 차례면 나중 것: 보급품보다 나중에 뜬 로카고스
        mech.show(
            Alert::Lokagos {
                exclude: false,
                zone: tw_core::mechanic_alert::Zone::Delta,
            },
            now + 1,
        );
        assert_eq!(
            center_winner(&mech, &field, now + 1, at),
            Some(CenterAlert::Mechanic(AlertKind::Lokagos))
        );

        // 10회 알림(1)은 같은 차례의 나중 것과만 겨룬다.
        let field = FieldBoard {
            ten_alert: Some(TenAlert {
                region: "카디프".into(),
                at,
            }),
            ..Default::default()
        };
        let mut mech = MechanicBoard::default();
        mech.show(Alert::Pitta, now - 5_000);
        assert_eq!(
            center_winner(&mech, &field, now, at + Duration::from_millis(10)),
            Some(CenterAlert::Ten)
        );
    }
}
