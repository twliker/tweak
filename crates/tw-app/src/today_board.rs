//! 오늘 요약 HUD 상태 (기존 `renderer/game-overlay/today-summary.ts`, `shortcutManager.ts`의 Ctrl+Shift+Y).
//!
//! 기능 계약
//! - 고른 프로필이 있을 때만 요약이 있다. 숨김이 아니면 일지가 바뀐 뒤, 프로필이 바뀐 뒤, 1분마다 다시 읽는다.
//! - Ctrl+Shift+Y는 접힘 → 펼침 → 숨김 → 접힘 순서로 바꾼다. 처음은 접힘이다(기존 기본값).
//!   이 상태 저장(`showTodaySummaryHud`·`todaySummaryCollapsed`)은 설정 묶음(8)에서 옮긴다.

use std::time::{Duration, Instant};

use tw_store::today_summary::TodaySummary;

/// 바뀐 게 없어도 다시 읽는 간격 (기존 1분마다 날짜 확인)
pub const REFRESH_EVERY: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TodayMode {
    #[default]
    Collapsed,
    Expanded,
    Hidden,
}

#[derive(Clone, Debug, Default)]
pub struct TodayBoard {
    pub summary: Option<TodaySummary>,
    pub mode: TodayMode,
    /// 일지가 바뀌어 다시 읽어야 함
    pub dirty: bool,
    pub last_refresh: Option<Instant>,
    /// 마지막으로 읽은 프로필
    pub profile: Option<String>,
}

impl TodayBoard {
    /// Ctrl+Shift+Y
    pub fn cycle(&mut self) {
        self.mode = match self.mode {
            TodayMode::Hidden => TodayMode::Collapsed,
            TodayMode::Collapsed => TodayMode::Expanded,
            TodayMode::Expanded => TodayMode::Hidden,
        };
        if self.mode == TodayMode::Collapsed {
            self.dirty = true;
        }
    }

    /// 지금 다시 읽어야 하는지.
    pub fn needs_refresh(&self, profile: Option<&str>, now: Instant) -> bool {
        if self.mode == TodayMode::Hidden {
            return false;
        }
        self.dirty
            || self.profile.as_deref() != profile
            || self
                .last_refresh
                .is_none_or(|at| now.saturating_duration_since(at) >= REFRESH_EVERY)
    }

    pub fn set(&mut self, profile: Option<String>, summary: Option<TodaySummary>, now: Instant) {
        self.profile = profile;
        self.summary = summary;
        self.dirty = false;
        self.last_refresh = Some(now);
    }

    pub fn wants_hud(&self) -> bool {
        self.mode != TodayMode::Hidden && self.summary.is_some()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cycle_and_refresh() {
        let t0 = Instant::now();
        let mut b = TodayBoard::default();
        assert!(b.needs_refresh(Some("p1"), t0));
        b.set(Some("p1".into()), Some(TodaySummary::default()), t0);
        assert!(b.wants_hud() && !b.needs_refresh(Some("p1"), t0));
        assert!(b.needs_refresh(Some("p2"), t0));
        assert!(b.needs_refresh(Some("p1"), t0 + REFRESH_EVERY));
        b.cycle();
        assert_eq!(b.mode, TodayMode::Expanded);
        b.cycle();
        assert!(!b.wants_hud() && !b.needs_refresh(Some("p2"), t0));
        b.cycle();
        assert_eq!(b.mode, TodayMode::Collapsed);
        assert!(b.dirty);
        b.set(None, None, t0);
        assert!(!b.wants_hud());
    }
}
