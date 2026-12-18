//! 앱 동작 설정 (기존 `followGameWindow`·`windowSnapEnabled`·`autoOpenContentsChecker`·`contentsAutoCollapse`·
//! 숙제창 크기·`showHudShortcuts`·`diaryKeepDays`). 모두 이 PC 설정이다.
//!
//! - 게임창 따라가기(기본 켬): 끄면 옮길 수 있는 오버레이가 지금 화면 위치에 머문다.
//! - 창끼리 모서리 맞춤(기본 끔): 켜면 끌어 놓은 오버레이를 가까운 창·화면 가장자리에 맞춘다.
//! - 숙제창 상태 유지·자동 복원(기본 끔): 숙제창을 연 채 끝내면 다음 실행 때 다시 연다.
//! - 숙제창 자동 접기(기본 끔): 마지막 조작 후 15초, 마우스가 창 밖이고 입력·확인 중이 아니면 제목줄로 접는다.
//! - HUD 단축키 표시(기본 켬), 일지 보관 기간(기본 180일, 0은 영구).

use crate::local_time::{civil_from_days, days_from_civil};

pub const FOLLOW_GAME_KEY: &str = "followGameWindow";
pub const SNAP_KEY: &str = "windowSnapEnabled";
pub const AUTO_OPEN_CHECKLIST_KEY: &str = "autoOpenContentsChecker";
/// 숙제창이 열려 있는지 (끝낼 때의 상태)
pub const CHECKLIST_OPEN_KEY: &str = "contentsCheckerEnabled";
pub const AUTO_COLLAPSE_KEY: &str = "contentsAutoCollapse";
pub const CHECKLIST_WIDTH_KEY: &str = "contentsCheckerWidth";
pub const CHECKLIST_HEIGHT_KEY: &str = "contentsCheckerHeight";
pub const SHOW_HUD_SHORTCUTS_KEY: &str = "showHudShortcuts";
pub const DIARY_KEEP_DAYS_KEY: &str = "diaryKeepDays";
/// 게임창 따라가기를 끈 동안의 화면 위치 (기능 id → `[x, y]` 물리 픽셀).
/// 기존 앱의 `fixedWindowPositions`는 모양이 달라 이 PC 설정으로 받지 않으므로 이름을 따로 쓴다.
pub const FIXED_POSITIONS_KEY: &str = "overlayFixedPositions";

pub const DIARY_KEEP_DEFAULT: i64 = 180;
pub const DIARY_KEEP_MAX: i64 = 3_650;
/// 숙제창 기본 크기와 범위 (논리 픽셀)
pub const CHECKLIST_DEFAULT_SIZE: (f64, f64) = (420., 900.);
pub const CHECKLIST_MIN_SIZE: (f64, f64) = (320., 240.);
pub const CHECKLIST_MAX_SIZE: (f64, f64) = (2_000., 2_000.);
/// 접었을 때 숙제창 높이 (기존 `.win-header` 56px)
pub const COLLAPSED_HEIGHT: f64 = 56.;
/// 자동 접기까지 기다리는 시간
pub const AUTO_COLLAPSE_MS: i64 = 15_000;

/// 저장된 숙제창 크기 (없거나 이상하면 기본값, 범위 안으로).
pub fn checklist_size(width: Option<f64>, height: Option<f64>) -> (f64, f64) {
    let fit = |v: Option<f64>, d: f64, min: f64, max: f64| {
        v.filter(|v| v.is_finite() && *v > 0.)
            .unwrap_or(d)
            .clamp(min, max)
            .round()
    };
    (
        fit(
            width,
            CHECKLIST_DEFAULT_SIZE.0,
            CHECKLIST_MIN_SIZE.0,
            CHECKLIST_MAX_SIZE.0,
        ),
        fit(
            height,
            CHECKLIST_DEFAULT_SIZE.1,
            CHECKLIST_MIN_SIZE.1,
            CHECKLIST_MAX_SIZE.1,
        ),
    )
}

/// 일지 보관 기간 (없으면 180, 0..=3650).
pub fn diary_keep_days(value: Option<i64>) -> i64 {
    value.unwrap_or(DIARY_KEEP_DEFAULT).clamp(0, DIARY_KEEP_MAX)
}

/// 이 날짜보다 이전 일지를 지운다 (기존 `cleanOldDiaryData`: 오늘에서 보관 일수를 뺀 날). 0이면 지우지 않는다.
pub fn diary_cutoff(today: (i64, i64, i64), keep_days: i64) -> Option<String> {
    if keep_days <= 0 {
        return None;
    }
    let (y, m, d) = civil_from_days(days_from_civil(today.0, today.1, today.2) - keep_days);
    Some(format!("{y:04}-{m:02}-{d:02}"))
}

/// 숙제창 자동 접기 판단 (기존 `auto-collapse.ts`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AutoCollapse {
    pub collapsed: bool,
    last_activity_ms: i64,
}

impl AutoCollapse {
    pub fn new(now_ms: i64) -> Self {
        Self {
            collapsed: false,
            last_activity_ms: now_ms,
        }
    }

    /// 창 안에서 움직이거나 누르거나 입력했다.
    pub fn activity(&mut self, now_ms: i64) {
        self.last_activity_ms = now_ms;
    }

    /// 펼친다 (마우스를 올리거나 펼치기 단추, 확인 창이 열림, 설정이 꺼짐). 바뀌었으면 true.
    pub fn expand(&mut self, now_ms: i64) -> bool {
        self.last_activity_ms = now_ms;
        std::mem::replace(&mut self.collapsed, false)
    }

    /// 주기적으로 부른다. 접어야 하면 접고 true.
    /// `busy`: 입력 중·확인 창·감지 선택창처럼 접으면 안 되는 상태.
    pub fn tick(&mut self, now_ms: i64, enabled: bool, inside: bool, busy: bool) -> bool {
        if self.collapsed || !enabled || inside || busy {
            if inside || busy {
                self.last_activity_ms = now_ms;
            }
            return false;
        }
        if now_ms - self.last_activity_ms >= AUTO_COLLAPSE_MS {
            self.collapsed = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_and_retention() {
        assert_eq!(checklist_size(None, None), (420., 900.));
        assert_eq!(checklist_size(Some(100.), Some(5000.)), (320., 2000.));
        assert_eq!(checklist_size(Some(f64::NAN), Some(500.4)), (420., 500.));
        assert_eq!(diary_keep_days(None), 180);
        assert_eq!(diary_keep_days(Some(-3)), 0);
        assert_eq!(diary_keep_days(Some(9_999)), 3_650);
        assert_eq!(
            diary_cutoff((2026, 12, 11), 180).as_deref(),
            Some("2026-06-14")
        );
        assert_eq!(diary_cutoff((2026, 3, 1), 1).as_deref(), Some("2026-02-28"));
        assert_eq!(diary_cutoff((2026, 3, 1), 0), None);
    }

    #[test]
    fn collapses_after_quiet_time_outside() {
        let mut a = AutoCollapse::new(0);
        assert!(!a.tick(14_999, true, false, false));
        assert!(a.tick(15_000, true, false, false));
        assert!(a.collapsed);
        assert!(!a.tick(40_000, true, false, false));
        assert!(a.expand(40_000));
        assert!(!a.expand(40_000));
        // 마우스가 안에 있거나 바쁘거나 꺼져 있으면 접지 않는다.
        assert!(!a.tick(60_000, true, true, false));
        assert!(!a.tick(60_000, true, false, true));
        assert!(!a.tick(60_000, false, false, false));
        // 안에 있던 동안은 조작한 것으로 본다.
        let mut b = AutoCollapse::new(0);
        assert!(!b.tick(10_000, true, true, false));
        assert!(!b.tick(20_000, true, false, false));
        assert!(b.tick(25_000, true, false, false));
        b.expand(30_000);
        b.activity(40_000);
        assert!(!b.tick(54_000, true, false, false));
        assert!(b.tick(55_000, true, false, false));
    }
}
