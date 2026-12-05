//! 어벤던로드·발굴지·보급품 HUD 표시 규칙 (기존 `game-overlay.html`의 `updateAbandonedUI`·
//! `updateAbandonedBroadcastUI`·`updateDigsiteUI`·`updateDigsiteRemaining`, `companion-hud.ts`의 `renderSupply`).

use crate::trackers::abandoned::AbandonedState;
use crate::trackers::digsite::{
    ALTERNATE_REWARD_MAX, DigsiteBoard, NORMAL_REWARD_MAX, PORTAL_REWARD_MAX,
};
use crate::trackers::supply::{ORDER_MS, RUN_MS, SupplyRun};
use crate::xp_display::compact_xp;

/// 마정석 등급 (보이는 순서)
pub const STONE_GRADES: [&str; 4] = ["하급", "중급", "상급", "최상급"];

/// 글자 색 구분 (기존 Tailwind 색 이름)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Rose,
    Amber,
    Emerald,
    Slate,
    /// 아직 공지가 없을 때 (`text-slate-500`)
    Muted,
}

impl Tone {
    pub fn key(self) -> &'static str {
        match self {
            Tone::Rose => "text-rose-400",
            Tone::Amber => "text-amber-400",
            Tone::Emerald => "text-emerald-400",
            Tone::Slate => "text-slate-400",
            Tone::Muted => "text-slate-500",
        }
    }
}

/// 누 전체 공지 경과 표시.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BroadcastAge {
    pub text: String,
    pub tone: Tone,
    pub title: String,
}

pub fn broadcast_age(state: &AbandonedState, now: i64) -> BroadcastAge {
    let Some(at) = state.last_nu_broadcast_time.filter(|t| *t != 0) else {
        return BroadcastAge {
            text: "-".into(),
            tone: Tone::Muted,
            title: "수신된 누 전체 공지 없음".into(),
        };
    };
    let diff_min = (now - at).max(0) / 60_000;
    let diff_hour = diff_min / 60;
    let (text, tone) = if diff_min < 1 {
        ("방금 전".to_string(), Tone::Rose)
    } else if diff_min < 10 {
        (format!("{diff_min}분 전"), Tone::Rose)
    } else if diff_min < 30 {
        (format!("{diff_min}분 전"), Tone::Amber)
    } else if diff_hour < 1 {
        (format!("{diff_min}분 전"), Tone::Emerald)
    } else if diff_hour < 24 {
        (format!("{diff_hour}시간 전"), Tone::Emerald)
    } else {
        ("1일 이상".to_string(), Tone::Slate)
    };
    BroadcastAge {
        text,
        tone,
        title: format!(
            "마지막 공지: {} ({diff_min}분 전)",
            state.last_nu_broadcast_text.as_deref().unwrap_or("")
        ),
    }
}

/// 지역 한 줄: 이름, `n/10`, 10회 이상이면 강조.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RegionRow {
    pub region: String,
    pub count: String,
    pub max: bool,
}

pub fn region_rows(state: &AbandonedState) -> Vec<RegionRow> {
    state
        .regions
        .0
        .iter()
        .map(|(region, count)| RegionRow {
            region: region.clone(),
            count: format!("{count}/10"),
            max: *count >= 10,
        })
        .collect()
}

/// 마정석 순획득 (0이 아닌 등급만, `+3`·`-1`).
pub fn net_stones(state: &AbandonedState) -> Vec<(&'static str, String, bool)> {
    STONE_GRADES
        .iter()
        .filter_map(|g| {
            let net = state.stone_gains.get(g).copied().unwrap_or(0)
                - state.stone_losses.get(g).copied().unwrap_or(0);
            (net != 0).then(|| {
                (
                    *g,
                    format!("{}{net}", if net > 0 { "+" } else { "" }),
                    net > 0,
                )
            })
        })
        .collect()
}

/// 누 조우 줄: 보일 때만 `(n회, [(등급, -개수)])`.
pub fn nu_row(state: &AbandonedState) -> Option<(String, Vec<(&'static str, String)>)> {
    let lost: Vec<_> = STONE_GRADES
        .iter()
        .filter_map(|g| {
            let c = state.stone_losses.get(g).copied().unwrap_or(0);
            (c > 0).then(|| (*g, format!("-{c}")))
        })
        .collect();
    (state.nu_encounters > 0 || !lost.is_empty())
        .then(|| (format!("{}회", state.nu_encounters), lost))
}

/// 실시간 수익 (`+1.5억`, 음수는 `-…`)과 양수인지.
pub fn profit_text(profit: i64) -> (String, bool) {
    let positive = profit >= 0;
    (
        format!(
            "{}{}",
            if positive { "+" } else { "" },
            compact_xp(profit as f64)
        ),
        positive,
    )
}

/// 마정석 그림 경로 (앱 `assets` 기준).
pub fn stone_image(grade: &str) -> String {
    format!("items/magic_stone/{grade}마정석.png")
}

/// 발굴지 현황판이 보이는지 (설정이 켜져 있고, 활성이며, 만료 전).
pub fn digsite_visible(board: &DigsiteBoard, enabled: bool, now: i64) -> bool {
    enabled && board.is_active && board.expires_at.unwrap_or(0) > now
}

/// 발굴지 남은 시간 `mm:ss` (올림).
pub fn digsite_remaining(board: &DigsiteBoard, now: i64) -> String {
    let ms = (board.expires_at.unwrap_or(0) - now).max(0);
    let total = (ms + 999) / 1000;
    format!("{:02}:{:02}", total / 60, total % 60)
}

/// 발굴지 칸: (일반 `n/8`, 포탈 보상 `n/4`, 이공간 `n/1`).
pub fn digsite_counts(board: &DigsiteBoard) -> (String, String, String) {
    (
        format!("{}/8", board.normal_rewards.min(NORMAL_REWARD_MAX)),
        format!("{}/4", board.portal_rewards.min(PORTAL_REWARD_MAX)),
        format!("{}/1", board.alternate_rewards.min(ALTERNATE_REWARD_MAX)),
    )
}

/// 포탈 칸 순서(2열 격자: 2·4 / 1·3)와 방문 여부.
pub fn digsite_portals(board: &DigsiteBoard) -> [(u8, bool); 4] {
    [2u8, 4, 1, 3].map(|p| (p, board.portal_visits[usize::from(p - 1)]))
}

pub fn portal_status(visited: bool) -> &'static str {
    if visited { "방문" } else { "미방문" }
}

/// 지금 보일 보급품 발판 순서 (판 안이고 암호를 본 지 10초 안일 때만).
pub fn supply_colors(run: &SupplyRun, enabled: bool, now: i64) -> &[String] {
    let active = now < run.expires_at && run.expires_at - now <= RUN_MS;
    let fresh = now < run.order_expires_at && run.order_expires_at - now <= ORDER_MS;
    if enabled && active && fresh {
        &run.colors
    } else {
        &[]
    }
}

/// 발판 색 그림 (`img/supply-pads/…`). 모르는 색이면 `None`.
pub fn supply_pad_image(color: &str) -> Option<&'static str> {
    Some(match color {
        "파랑" => "img/supply-pads/blue.png",
        "노랑" => "img/supply-pads/yellow.png",
        "빨강" => "img/supply-pads/red.png",
        "검정" => "img/supply-pads/black.png",
        "흰색" => "img/supply-pads/white.png",
        _ => return None,
    })
}

/// 보급품 안내가 다시 그려져야 할 다음 시각 (보이는 동안만).
pub fn supply_next_change(run: &SupplyRun, now: i64) -> Option<i64> {
    (!supply_colors(run, true, now).is_empty()).then(|| run.expires_at.min(run.order_expires_at))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::trackers::abandoned::OrderedMap;

    #[test]
    fn abandoned_texts() {
        let mut s = AbandonedState {
            regions: OrderedMap(vec![("카디프".into(), 10), ("엘티르".into(), 3)]),
            stone_gains: OrderedMap(vec![("상급".into(), 2), ("하급".into(), 1)]),
            stone_losses: OrderedMap(vec![("하급".into(), 3)]),
            nu_encounters: 1,
            ..Default::default()
        };
        assert_eq!(region_rows(&s)[0].count, "10/10");
        assert!(region_rows(&s)[0].max && !region_rows(&s)[1].max);
        assert_eq!(
            net_stones(&s),
            vec![("하급", "-2".into(), false), ("상급", "+2".into(), true)]
        );
        assert_eq!(
            nu_row(&s),
            Some(("1회".into(), vec![("하급", "-3".into())]))
        );
        assert_eq!(profit_text(150_000_000), ("+1.5억".into(), true));
        assert!(!profit_text(-5_000_000).1);
        assert_eq!(broadcast_age(&s, 0).text, "-");
        s.last_nu_broadcast_time = Some(1_000);
        assert_eq!(broadcast_age(&s, 1_000 + 25 * 60_000).tone, Tone::Amber);
    }

    #[test]
    fn digsite_and_supply() {
        let b = DigsiteBoard {
            is_active: true,
            normal_rewards: 3,
            portal_visits: [true, false, false, true],
            expires_at: Some(300_000),
            ..Default::default()
        };
        assert!(digsite_visible(&b, true, 1) && !digsite_visible(&b, false, 1));
        assert_eq!(digsite_remaining(&b, 1), "05:00");
        assert_eq!(digsite_remaining(&b, 299_001), "00:01");
        assert_eq!(digsite_counts(&b).0, "3/8");
        assert_eq!(
            digsite_portals(&b),
            [(2, false), (4, true), (1, true), (3, false)]
        );
        let run = SupplyRun {
            expires_at: 1_000_000,
            order_expires_at: 20_000,
            colors: vec!["파랑".into(), "빨강".into()],
        };
        assert_eq!(supply_colors(&run, true, 15_000).len(), 2);
        assert!(supply_colors(&run, true, 20_000).is_empty());
        assert!(supply_colors(&run, false, 15_000).is_empty());
        assert_eq!(supply_next_change(&run, 15_000), Some(20_000));
        assert_eq!(supply_pad_image("흰색"), Some("img/supply-pads/white.png"));
    }
}
