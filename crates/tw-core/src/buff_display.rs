//! 버프 타이머 화면 표시 규칙 (기존 `game-overlay.html`의 버프 HUD, `buff-timer.html`의 활성 버프 목록,
//! `buffTimerManager.ts`의 경고 문구).

use crate::trackers::buff_timer::{BuffPhase, remaining_label};

/// 게임 위 뱃지의 남은 시간: 1분 이상 `m:ss`, 미만 `Ns` (기존 `game-overlay.html`의 `formatMs`).
pub fn badge_time(ms: i64) -> String {
    let total = ceil_seconds(ms).max(0);
    let (m, s) = (total / 60, total % 60);
    if m > 0 {
        format!("{m}:{s:02}")
    } else {
        format!("{s}s")
    }
}

/// 버프 타이머 창의 남은 시간: `N시간 M분`, `M분 S초`, `S초`, 0 이하는 `0초` (기존 `buff-timer.html`의 `formatMs`).
pub fn list_time(ms: i64) -> String {
    if ms <= 0 {
        return "0초".into();
    }
    let total = ceil_seconds(ms);
    let (h, m, s) = (total / 3600, total % 3600 / 60, total % 60);
    if h > 0 {
        format!("{h}시간 {m}분")
    } else if m > 0 {
        format!("{m}분 {s}초")
    } else {
        format!("{s}초")
    }
}

/// `Math.ceil(ms / 1000)` (음수는 0 쪽으로 올린다).
fn ceil_seconds(ms: i64) -> i64 {
    ms.div_euclid(1000) + i64::from(ms.rem_euclid(1000) != 0)
}

/// 이미지가 없을 때 뱃지에 쓰는 분류 (기존 `getCatClass`·`getCatLabel`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BuffCategory {
    Exp,
    Drop,
    Stats,
    Damage,
    Utility,
}

impl BuffCategory {
    pub fn of(buff_id: &str) -> Self {
        if buff_id.starts_with("exp_") {
            Self::Exp
        } else if buff_id.starts_with("rare_") {
            Self::Drop
        } else if buff_id.starts_with("stat_") {
            Self::Stats
        } else if buff_id.starts_with("dmg_") {
            Self::Damage
        } else {
            Self::Utility
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Exp => "E",
            Self::Drop => "R",
            Self::Stats => "S",
            Self::Damage => "D",
            Self::Utility => "U",
        }
    }

    /// 글자 색 (기존 CSS `cat-*`의 color)
    pub fn color(self) -> u32 {
        match self {
            Self::Exp => 0x4ade80,
            Self::Drop => 0xc084fc,
            Self::Stats => 0x60a5fa,
            Self::Damage => 0xfb923c,
            Self::Utility => 0x2dd4bf,
        }
    }

    /// 바탕 색 (기존 CSS `cat-*`의 background, 투명도 .22로 쓴다)
    pub fn fill(self) -> u32 {
        match self {
            Self::Exp => 0x22c55e,
            Self::Drop => 0xa855f7,
            Self::Stats => 0x3b82f6,
            Self::Damage => 0xf97316,
            Self::Utility => 0x14b8a6,
        }
    }
}

/// 링에 채울 비율 0~1 (기존 `remainingMs / durationMs`, 길이가 0이면 0).
pub fn ring_fraction(remaining_ms: i64, duration_ms: i64) -> f32 {
    if duration_ms > 0 {
        (remaining_ms as f64 / duration_ms as f64).clamp(0., 1.) as f32
    } else {
        0.
    }
}

/// 소리 알림과 알람 이력에 남기는 문구 (기존 `_triggerWarning`의 `label2`).
pub fn warning_text(name: &str, warn_sec: i64, phase: BuffPhase) -> String {
    if phase == BuffPhase::Warn2 {
        format!("[임박] {name} 5초 전!")
    } else {
        format!("[경고] {name} {} 남음", remaining_label(warn_sec))
    }
}

/// 화면 가운데 큰 알림은 "가운데 알림" 설정이 켜져 있고 5초 경고일 때만 띄운다.
pub fn shows_center_alert(center_alert_enabled: bool, warn_sec: i64) -> bool {
    center_alert_enabled && warn_sec == 5
}

/// 임박(warn2) 경고를 받은 뱃지의 깜빡임 투명도: 0~100ms 0.25, ~210ms 1, ~320ms 0.25, 그 뒤 1.
pub fn flash_opacity(elapsed_ms: u128) -> f32 {
    match elapsed_ms {
        0..100 => 0.25,
        100..210 => 1.,
        210..320 => 0.25,
        _ => 1.,
    }
}

/// 버프 타이머가 감지하는 버프 (ID, 이름, 지속 시간, 그림). 기존 `TRACKED_BUFFS`
pub const TRACKED: [(&str, &str, &str, &str); 13] = [
    ("exp_heart", "경험의 심장", "20분 유지", "경험의심장"),
    ("rare_heart", "레어의 심장", "20분 유지", "레어의심장"),
    (
        "stat_exorcist",
        "퇴마사의 은총",
        "20분 유지",
        "퇴마사의은총",
    ),
    (
        "stat_sami_sunryeong",
        "사미선령지채",
        "5분 유지",
        "사미선령지채",
    ),
    ("rare_loto", "로토의 부적", "30분 유지", "로토의부적"),
    ("util_ampoule", "속성 앰플", "1시간 유지", "속성앰플"),
    (
        "dmg_izabel",
        "이자벨의 비법 (대미지)",
        "30분 유지",
        "이자벨의비법_대미지",
    ),
    (
        "util_illumination",
        "일루미네이션 축제 음료",
        "2시간 유지",
        "일루미네이션축체음료",
    ),
    (
        "insight_elixir_large",
        "통찰의 비약(대)",
        "5분 유지",
        "통찰대",
    ),
    (
        "insight_elixir_special",
        "통찰의 비약(특대)",
        "1분 유지",
        "통찰특대",
    ),
    (
        "exp_eos_supreme",
        "최상급 에오스의 파편",
        "30분 유지",
        "최상급_에오스의_파편",
    ),
    (
        "exp_sweetpotato_legend",
        "전설의 군고구마",
        "30분 유지",
        "전설의_군고구마",
    ),
    (
        "exp_earlybird",
        "얼리버드 경험치 부스터",
        "30분 유지",
        "얼리버드_경험치_부스터",
    ),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times() {
        assert_eq!(badge_time(61_000), "1:01");
        assert_eq!(badge_time(59_001), "1:00");
        assert_eq!(badge_time(4_200), "5s");
        assert_eq!(badge_time(-10), "0s");
        assert_eq!(list_time(3_600_000), "1시간 0분");
        assert_eq!(list_time(61_500), "1분 2초");
        assert_eq!(list_time(0), "0초");
        assert_eq!(list_time(1), "1초");
    }

    #[test]
    fn category_and_warning() {
        assert_eq!(BuffCategory::of("rare_heart").label(), "R");
        assert_eq!(BuffCategory::of("insight_elixir").label(), "U");
        assert_eq!(
            warning_text("경험의 심장", 60, BuffPhase::Warn1),
            "[경고] 경험의 심장 1분 남음"
        );
        assert_eq!(
            warning_text("경험의 심장", 5, BuffPhase::Warn2),
            "[임박] 경험의 심장 5초 전!"
        );
        assert!(shows_center_alert(true, 5) && !shows_center_alert(true, 10));
        assert_eq!(ring_fraction(30, 0), 0.);
        assert_eq!(ring_fraction(50, 100), 0.5);
        assert_eq!([0, 150, 250, 400].map(flash_opacity), [0.25, 1., 0.25, 1.]);
    }
}
