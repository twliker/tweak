//! 기능 계약 — 게임 창 추적 상태기
//!
//! - 입력은 두 가지다. 플랫폼 hook이 알려 주는 "이 창이 바뀜"(`WindowChanged`)과 주기 폴링(`Poll`).
//!   hook은 즉시 반응용이고, 폴링은 hook 누락·게임 재시작·처음 찾기를 복구하는 보조 경로다.
//!   두 경로는 같은 상태 규칙을 따른다(기존 TW-Overlay `tracker.ts`와 같음).
//! - 출력은 상태가 실제로 바뀐 경우에만 [`GameEvent`] 하나다. 같은 상태가 반복되면 아무것도 내지 않는다.
//! - 다른 창의 hook 신호는 무시한다. 찾은 창이 사라지면 `Lost`를 내고, 다음 폴링에서 다시 찾는다.
//! - 보이던 게임이 최소화됐거나, 찾은 게임이 사라졌다는 판정은 연달아 [`CONFIRM_SAMPLES`]번 같아야 낸다
//!   (기존 `TRANSIENT_STATE_CONFIRM_SAMPLES`: 순간 오판으로 창을 숨기거나 종료 안내를 띄우지 않는다).
//!   확인을 기다리는 동안은 [`GameTracker::needs_recheck`]가 참이라 곧 다시 본다.
//! - 회귀: 이 파일의 테스트(가짜 locator).

use crate::game::{GameWindow, GameWindowId, GameWindowLocator};

/// 추적기에 들어오는 신호.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameSignal {
    /// 플랫폼 hook: 이 창의 위치·크기·최소화 상태가 바뀜
    WindowChanged(GameWindowId),
    /// 주기 폴링
    Poll,
}

/// 상태가 바뀌었을 때 내는 이벤트.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameEvent {
    /// 게임 창을 새로 찾음 (처음 또는 재시작 뒤)
    Found(GameWindow),
    /// 위치·크기가 바뀜
    Moved(GameWindow),
    Minimized(GameWindow),
    Restored(GameWindow),
    /// 게임 창이 사라짐
    Lost,
}

/// 사라짐·최소화를 확정하는 연속 판정 수
pub const CONFIRM_SAMPLES: u8 = 2;

/// 게임 창 하나를 추적한다. 플랫폼 접근은 [`GameWindowLocator`]로만 한다.
pub struct GameTracker<L> {
    locator: L,
    current: Option<GameWindow>,
    /// 사라짐·최소화로 본 연속 횟수 (확정 전)
    pending: u8,
}

impl<L: GameWindowLocator> GameTracker<L> {
    pub fn new(locator: L) -> Self {
        Self {
            locator,
            current: None,
            pending: 0,
        }
    }

    /// 사라짐·최소화 판정을 확인하려고 곧 다시 봐야 하는지.
    pub fn needs_recheck(&self) -> bool {
        self.pending > 0
    }

    pub fn current(&self) -> Option<GameWindow> {
        self.current
    }

    pub fn handle(&mut self, signal: GameSignal) -> Option<GameEvent> {
        let next = match (signal, self.current) {
            (GameSignal::WindowChanged(id), Some(game)) if id == game.id => {
                self.locator.refresh(id)
            }
            (GameSignal::WindowChanged(_), _) => return None,
            (GameSignal::Poll, Some(game)) => self
                .locator
                .refresh(game.id)
                .or_else(|| self.locator.find()),
            (GameSignal::Poll, None) => self.locator.find(),
        };
        let leaving = match (self.current, next) {
            (Some(_), None) => true,
            (Some(before), Some(after)) => {
                before.id == after.id && !before.minimized && after.minimized
            }
            _ => false,
        };
        if leaving {
            self.pending += 1;
            if self.pending < CONFIRM_SAMPLES {
                return None;
            }
        }
        self.pending = 0;
        let event = transition(self.current, next);
        self.current = next;
        event
    }
}

fn transition(before: Option<GameWindow>, after: Option<GameWindow>) -> Option<GameEvent> {
    match (before, after) {
        (None, None) => None,
        (Some(_), None) => Some(GameEvent::Lost),
        (None, Some(g)) => Some(GameEvent::Found(g)),
        (Some(b), Some(a)) if b.id != a.id => Some(GameEvent::Found(a)),
        (Some(b), Some(a)) if !b.minimized && a.minimized => Some(GameEvent::Minimized(a)),
        (Some(b), Some(a)) if b.minimized && !a.minimized => Some(GameEvent::Restored(a)),
        (Some(b), Some(a)) if b.bounds != a.bounds && !a.minimized => Some(GameEvent::Moved(a)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::rc::Rc;

    use super::*;
    use crate::geometry::Rect;

    /// 테스트가 화면 상태를 바꿀 수 있는 가짜 locator.
    #[derive(Clone, Default)]
    struct FakeScreen(Rc<RefCell<Option<GameWindow>>>);

    impl FakeScreen {
        fn set(&self, game: Option<GameWindow>) {
            *self.0.borrow_mut() = game;
        }
    }

    impl GameWindowLocator for FakeScreen {
        fn find(&self) -> Option<GameWindow> {
            *self.0.borrow()
        }
        fn refresh(&self, id: GameWindowId) -> Option<GameWindow> {
            self.0.borrow().filter(|g| g.id == id)
        }
    }

    fn game(id: u64, x: i32, minimized: bool) -> GameWindow {
        GameWindow {
            id: GameWindowId(id),
            pid: 1,
            bounds: Rect::new(x, 0, 1280, 720),
            minimized,
        }
    }

    #[test]
    fn finds_on_poll_and_ignores_repeats() {
        let screen = FakeScreen::default();
        let mut t = GameTracker::new(screen.clone());
        assert_eq!(t.handle(GameSignal::Poll), None);
        screen.set(Some(game(7, 0, false)));
        assert_eq!(
            t.handle(GameSignal::Poll),
            Some(GameEvent::Found(game(7, 0, false)))
        );
        assert_eq!(t.handle(GameSignal::Poll), None);
    }

    #[test]
    fn hook_reports_move_minimize_restore() {
        let screen = FakeScreen::default();
        screen.set(Some(game(7, 0, false)));
        let mut t = GameTracker::new(screen.clone());
        t.handle(GameSignal::Poll);

        screen.set(Some(game(7, 50, false)));
        let id = GameWindowId(7);
        assert_eq!(
            t.handle(GameSignal::WindowChanged(id)),
            Some(GameEvent::Moved(game(7, 50, false)))
        );
        screen.set(Some(game(7, 50, true)));
        // 한 번은 확인을 기다린다.
        assert_eq!(t.handle(GameSignal::WindowChanged(id)), None);
        assert!(t.needs_recheck());
        assert_eq!(
            t.handle(GameSignal::Poll),
            Some(GameEvent::Minimized(game(7, 50, true)))
        );
        assert!(!t.needs_recheck());
        screen.set(Some(game(7, 50, false)));
        assert_eq!(
            t.handle(GameSignal::WindowChanged(id)),
            Some(GameEvent::Restored(game(7, 50, false)))
        );
    }

    #[test]
    fn one_wrong_sample_does_not_hide_the_game() {
        let screen = FakeScreen::default();
        screen.set(Some(game(7, 0, false)));
        let mut t = GameTracker::new(screen.clone());
        t.handle(GameSignal::Poll);
        screen.set(None);
        assert_eq!(t.handle(GameSignal::Poll), None);
        screen.set(Some(game(7, 0, false)));
        assert_eq!(t.handle(GameSignal::Poll), None);
        assert!(!t.needs_recheck());
        assert_eq!(t.current(), Some(game(7, 0, false)));
    }

    #[test]
    fn ignores_other_windows() {
        let screen = FakeScreen::default();
        screen.set(Some(game(7, 0, false)));
        let mut t = GameTracker::new(screen.clone());
        t.handle(GameSignal::Poll);
        screen.set(Some(game(7, 99, false)));
        assert_eq!(t.handle(GameSignal::WindowChanged(GameWindowId(8))), None);
    }

    #[test]
    fn lost_then_found_after_restart() {
        let screen = FakeScreen::default();
        screen.set(Some(game(7, 0, false)));
        let mut t = GameTracker::new(screen.clone());
        t.handle(GameSignal::Poll);

        screen.set(None);
        assert_eq!(t.handle(GameSignal::Poll), None);
        assert_eq!(t.handle(GameSignal::Poll), Some(GameEvent::Lost));
        assert_eq!(t.current(), None);
        screen.set(Some(game(9, 0, false)));
        assert_eq!(
            t.handle(GameSignal::Poll),
            Some(GameEvent::Found(game(9, 0, false)))
        );
    }
}
