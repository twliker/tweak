//! 기능 계약 — 발굴지 한 판 현황판 (기존 `modules/digsiteTracker.ts`의 `applyDigsiteBoardEvent`)
//!
//! - `DIGSITE_ENTRY`가 한 판의 시작이다. 일반 지역 8개, 포탈 보상 4개, 포탈 1~4 방문, 이공간 1개를 따로 센다.
//! - 종료 채팅이 없으므로 입장 시각부터 5분 동안만 표시한다. 상자·포탈 로그가 와도 만료를 늘리지 않는다.
//! - 중복 로그는 각 최대치에서 멈춘다. 입장 전·만료 뒤 로그는 무시한다.
//! - 시각은 ms 단위로 바깥에서 받는다(타이머 없음). 자동 숨김은 [`DigsiteTracker`]가 맡는다.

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

/// 현황판과 자동 숨김 (기존 `DigsiteTracker`). 각 함수는 화면을 갱신해야 하면 `true`를 돌려준다.
#[derive(Clone, Debug, Default)]
pub struct DigsiteTracker {
    board: DigsiteBoard,
    hide_at: Option<i64>,
}

impl DigsiteTracker {
    pub fn board(&self) -> &DigsiteBoard {
        &self.board
    }

    /// `event_at`은 로그 시각, `now`는 지금 시각. 이미 5분이 지난 입장은 표시하지 않는다.
    pub fn apply(&mut self, event: DigsiteEvent, event_at: i64, now: i64) -> bool {
        let was_active = self.board.is_active;
        self.board = self.board.apply(event, event_at);
        if event == DigsiteEvent::Entry {
            match self.board.expires_at.filter(|at| *at > now) {
                Some(at) => self.hide_at = Some(at),
                None => self.board.is_active = false,
            }
            return true;
        }
        if was_active && !self.board.is_active {
            self.hide_at = None;
        }
        was_active
    }

    /// 입장 5분 뒤 숨김. 매 틱 부른다.
    pub fn advance(&mut self, now: i64) -> bool {
        if self.hide_at.is_none_or(|at| at > now) {
            return false;
        }
        self.hide_at = None;
        self.board = self.board.apply(DigsiteEvent::Expire, now);
        true
    }

    /// 프로필 복원 (`restoreProfileState`). 남은 시간만큼만 표시한다.
    pub fn restore(&mut self, board: Option<DigsiteBoard>, now: i64) {
        self.board = board.unwrap_or_default();
        self.hide_at = self.board.expires_at.filter(|at| *at > now);
        if !self.board.is_active || self.hide_at.is_none() {
            self.board.is_active = false;
            self.hide_at = None;
        }
    }

    /// 새 게임 프로세스: 이전 진행을 비운다.
    pub fn reset(&mut self) {
        *self = Self::default();
    }
}
