//! 기능 계약 — 발굴지 한 판 현황판 (기존 `modules/digsiteTracker.ts`의 `applyDigsiteBoardEvent`)
//!
//! - `DIGSITE_ENTRY`가 한 판의 시작이다. 일반 지역 8개, 포탈 보상 4개, 포탈 1~4 방문, 이공간 1개를 따로 센다.
//! - 종료 채팅이 없으므로 입장 시각부터 5분 동안만 표시한다. 상자·포탈 로그가 와도 만료를 늘리지 않는다.
//! - 중복 로그는 각 최대치에서 멈춘다. 입장 전·만료 뒤 로그는 무시한다.
//! - 시각은 ms 단위로 바깥에서 받는다(타이머 없음). 화면 알림·만료 예약은 앱이 맡는다.

pub const VISIBLE_MS: i64 = 5 * 60 * 1000;
pub const NORMAL_REWARD_MAX: u32 = 8;
pub const PORTAL_REWARD_MAX: u32 = 4;
pub const ALTERNATE_REWARD_MAX: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DigsiteEvent {
    Entry,
    NormalReward,
    /// 1~4
    PortalVisit(u8),
    PortalReward,
    AlternateReward,
    Expire,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct DigsiteBoard {
    pub is_active: bool,
    pub normal_rewards: u32,
    pub portal_rewards: u32,
    /// 포탈 1~4 방문 여부 (인덱스 0 = 포탈 1)
    pub portal_visits: [bool; 4],
    pub alternate_rewards: u32,
    pub started_at: Option<i64>,
    pub expires_at: Option<i64>,
}

impl DigsiteBoard {
    pub fn apply(&self, event: DigsiteEvent, now: i64) -> Self {
        let now = now.max(0);
        if event == DigsiteEvent::Entry {
            return Self {
                is_active: true,
                started_at: Some(now),
                expires_at: Some(now + VISIBLE_MS),
                ..Self::default()
            };
        }
        let expired = self.expires_at.is_none_or(|at| now >= at);
        if event == DigsiteEvent::Expire || !self.is_active || expired {
            return Self {
                is_active: false,
                ..*self
            };
        }
        let mut next = *self;
        match event {
            DigsiteEvent::NormalReward => {
                next.normal_rewards = (next.normal_rewards + 1).min(NORMAL_REWARD_MAX)
            }
            DigsiteEvent::PortalReward => {
                next.portal_rewards = (next.portal_rewards + 1).min(PORTAL_REWARD_MAX)
            }
            DigsiteEvent::AlternateReward => {
                next.alternate_rewards = (next.alternate_rewards + 1).min(ALTERNATE_REWARD_MAX)
            }
            DigsiteEvent::PortalVisit(p) if (1..=4).contains(&p) => {
                next.portal_visits[usize::from(p - 1)] = true
            }
            _ => {}
        }
        next
    }
}
