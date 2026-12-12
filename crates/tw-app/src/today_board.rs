//! 오늘 요약 HUD 상태 (기존 `renderer/game-overlay/today-summary.ts`, `shortcutManager.ts`의 Ctrl+Shift+Y).
//!
//! 기능 계약
//! - 고른 프로필이 있을 때만 요약이 있다. 숨김이 아니면 일지가 바뀐 뒤, 프로필이 바뀐 뒤, 1분마다 다시 읽는다.
//! - Ctrl+Shift+Y는 접힘 → 펼침 → 숨김 → 접힘 순서로 바꾼다. 처음은 접힘이다(기존 기본값).
//!   상태는 이 PC 설정(`showTodaySummaryHud`·`todaySummaryCollapsed`)에 저장하고, 설정 창에서 바꿔도 바로 따른다.

use std::time::{Duration, Instant};

use serde_json::{Map, Value};
use tw_core::today_display::{COLLAPSED_KEY, SHOW_KEY};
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

impl TodayMode {
    pub fn from_settings(values: &Map<String, Value>) -> Self {
        let on = |key| values.get(key).and_then(Value::as_bool) != Some(false);
        match (on(SHOW_KEY), on(COLLAPSED_KEY)) {
            (false, _) => Self::Hidden,
            (true, true) => Self::Collapsed,
            (true, false) => Self::Expanded,
        }
    }

    /// 저장할 설정. 숨길 때는 접힘을 그대로 둔다.
    pub fn settings(self) -> Vec<(&'static str, bool)> {
        match self {
            Self::Hidden => vec![(SHOW_KEY, false)],
            Self::Collapsed => vec![(SHOW_KEY, true), (COLLAPSED_KEY, true)],
            Self::Expanded => vec![(SHOW_KEY, true), (COLLAPSED_KEY, false)],
        }
    }

    /// Ctrl+Shift+Y의 다음 상태
    pub fn next(self) -> Self {
        match self {
            Self::Hidden => Self::Collapsed,
            Self::Collapsed => Self::Expanded,
            Self::Expanded => Self::Hidden,
        }
    }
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
    /// 상태를 바꾼다. 숨겼다가 보이면 다시 읽는다. 바뀌었는지 돌려준다.
    pub fn set_mode(&mut self, mode: TodayMode) -> bool {
        if self.mode == mode {
            return false;
        }
        self.dirty |= self.mode == TodayMode::Hidden;
        self.mode = mode;
        true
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
        b.set_mode(b.mode.next());
        assert_eq!(b.mode, TodayMode::Expanded);
        b.set_mode(b.mode.next());
        assert!(!b.wants_hud() && !b.needs_refresh(Some("p2"), t0));
        b.set_mode(b.mode.next());
        assert_eq!(b.mode, TodayMode::Collapsed);
        assert!(b.dirty);
        b.set(None, None, t0);
        assert!(!b.wants_hud());
    }

    #[test]
    fn mode_is_kept_in_settings() {
        assert_eq!(TodayMode::from_settings(&Map::new()), TodayMode::Collapsed);
        for mode in [TodayMode::Collapsed, TodayMode::Expanded, TodayMode::Hidden] {
            let mut values = Map::new();
            for (k, v) in mode.settings() {
                values.insert(k.into(), v.into());
            }
            assert_eq!(TodayMode::from_settings(&values), mode);
        }
    }
}
