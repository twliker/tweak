//! 경험치 화면에 보일 글자 (GPUI와 떼어 테스트한다).
//!
//! 기존 게임 위 경험치 위젯(`game-overlay.html`의 `#xp-hud`·경험치 감소 알림·도전과제)과
//! 상세 창(`xp-hud.html`의 측정 현황)과 같은 문구·계산이다. 숫자 표기는 `tw_core::xp_display`가 맡는다.

use tw_core::trackers::xp_session::{PauseReason, XpStats};
use tw_core::xp_display::*;

use crate::recording::QuestView;

/// 측정 시간: 쉬기 전까지 쌓인 시간 + 지금 측정 중이면 이번 구간.
pub fn elapsed_ms(stats: &XpStats, now_ms: i64) -> i64 {
    stats.accumulated_time
        + if stats.is_active {
            (now_ms - stats.start_time).max(0)
        } else {
            0
        }
}

/// 게임 위 위젯.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WidgetText {
    pub activity: &'static str,
    /// 자동 휴식이면 경고 색
    pub idle: bool,
    pub total: String,
    pub epm: String,
    pub kills: String,
    /// 측정 중이 아니면 뒤에 `⏸`
    pub elapsed: String,
    pub paused: bool,
}

pub fn widget_text(stats: &XpStats, now_ms: i64) -> WidgetText {
    WidgetText {
        activity: widget_activity_label(
            stats.is_active,
            stats.pause_reason,
            Some(stats.efficiency.status),
        ),
        idle: stats.pause_reason == Some(PauseReason::Idle),
        total: compact_xp(stats.total as f64),
        epm: compact_xp(stats.epm as f64),
        kills: js_locale_number(stats.kills as f64),
        elapsed: format!(
            "{}{}",
            elapsed_text(elapsed_ms(stats, now_ms)),
            if stats.is_active { "" } else { " ⏸" }
        ),
        paused: !stats.is_active,
    }
}

/// 도전과제 줄: `대장간 도전과제 120/1500 · 18:42 남음`.
pub fn quest_text(quest: &QuestView, now_ms: i64) -> String {
    let remaining = quest.start_time + 1_200_000 - now_ms;
    format!(
        "{} 도전과제 {}/{} · {} 남음",
        quest.quest.name(),
        quest.current_kills,
        quest.quest.target(),
        remaining_text(remaining)
    )
}

/// 남은 시간: 1분 이상 `m:ss`, 미만 `ss초` (기존 `formatMs`).
pub fn remaining_text(ms: i64) -> String {
    let total = (ms.max(0) + 999) / 1000;
    let (m, s) = (total / 60, total % 60);
    if m > 0 {
        format!("{m}:{s:02}")
    } else {
        format!("{s}초")
    }
}

/// 상세 창 측정 현황.
#[derive(Clone, Debug, PartialEq)]
pub struct DetailText {
    pub total: String,
    pub epm: String,
    pub moving_epm: String,
    pub essence_per_hour: String,
    pub essence_eta: String,
    /// 0~100
    pub essence_progress: f64,
    pub kills: String,
    pub xp_per_kill: String,
    pub status: &'static str,
    pub button: &'static str,
    pub elapsed: String,
    pub efficiency_status: &'static str,
    pub efficiency_comparison: String,
    pub chart: Vec<i64>,
}

pub fn detail_text(stats: &XpStats, now_ms: i64) -> DetailText {
    DetailText {
        total: unit_xp_text(stats.total as f64),
        epm: unit_xp_text(stats.epm as f64),
        moving_epm: unit_xp_text(stats.moving_epm as f64),
        essence_per_hour: essence_per_hour(stats.moving_epm),
        essence_eta: essence_eta(stats.xp_since_last_exchange, stats.moving_epm),
        essence_progress: essence_progress(stats.xp_since_last_exchange),
        kills: format!("{}마리", js_locale_number(stats.kills as f64)),
        xp_per_kill: unit_xp_text(xp_per_kill(stats.hunting_xp, stats.kills) as f64),
        status: detail_activity_label(stats.is_active, stats.pause_reason),
        button: session_button_label(stats.is_active, stats.pause_reason),
        elapsed: elapsed_text(elapsed_ms(stats, now_ms)),
        efficiency_status: efficiency_status_label(stats.efficiency.status),
        efficiency_comparison: efficiency_comparison(&stats.efficiency),
        chart: chart_values(&stats.history),
    }
}

#[cfg(test)]
mod tests {
    use tw_core::trackers::efficiency::{EfficiencyState, EfficiencyStatus};
    use tw_core::trackers::xp_session::QuestType;

    use super::*;

    fn stats() -> XpStats {
        XpStats {
            total: 1_234_567_890,
            hunting_xp: 1_000_000_000,
            epm: 15_000_000,
            moving_epm: 25_000_000,
            last_gain: 0,
            history: vec![10, 20],
            kills: 1234,
            essence_count: 0,
            xp_since_last_exchange: 2_500_000_000,
            start_time: 1_000_000,
            accumulated_time: 60_000,
            is_active: true,
            pause_reason: None,
            efficiency: EfficiencyState {
                status: EfficiencyStatus::Warming,
                average: 0,
                sample_count: 3,
                warmup_seconds: 50,
                warning: None,
            },
        }
    }

    #[test]
    fn widget_shows_compact_numbers_and_running_time() {
        let w = widget_text(&stats(), 1_000_000 + 3_661_000);
        assert_eq!(w.activity, "측정 중 · 사냥 기준 준비");
        assert_eq!(w.total, "12.3억");
        assert_eq!(w.epm, "1,500만");
        assert_eq!(w.kills, "1,234");
        assert_eq!(w.elapsed, "01:02:01");
        let mut paused = stats();
        paused.is_active = false;
        paused.pause_reason = Some(PauseReason::Idle);
        let w = widget_text(&paused, 9_999_999);
        assert_eq!(
            (w.activity, w.idle, w.elapsed.as_str()),
            ("자동 휴식 · 획득 시 재개", true, "00:01:00 ⏸")
        );
    }

    #[test]
    fn detail_matches_existing_screen() {
        let d = detail_text(&stats(), 1_000_000);
        assert_eq!(d.total, "12억3456만");
        assert_eq!(d.moving_epm, "2500만");
        assert_eq!(d.essence_per_hour, "0.15개");
        assert_eq!(d.essence_eta, "300분 남음");
        assert_eq!(d.essence_progress, 25.0);
        assert_eq!(d.kills, "1,234마리");
        assert_eq!(d.xp_per_kill, "81만");
        assert_eq!((d.status, d.button), ("측정 중", "일시정지"));
        assert_eq!(d.chart.len(), 30);
        assert_eq!(d.efficiency_status, "현재 사냥 기준 준비 중");
    }

    #[test]
    fn quest_line() {
        let q = QuestView {
            quest: QuestType::Forge,
            start_time: 0,
            current_kills: 120,
        };
        assert_eq!(
            quest_text(&q, 78_000),
            "대장간 도전과제 120/1500 · 18:42 남음"
        );
        assert_eq!(remaining_text(42_100), "43초");
    }
}
