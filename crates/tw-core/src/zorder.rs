//! 기능 계약 — 게임 위 오버레이 z-order (기존 TW-Overlay `zOrderController.ts`를 그대로 옮김)
//!
//! 테일즈위버의 Win32 z-order는 읽기만 하고, TWeak 오버레이 창 묶음만 정해진 순서로
//! 게임 바로 위에 배치한다.
//!
//! [변경 금지 불변식]
//! 1. 게임 또는 TWeak가 전경일 때만 TWeak 오버레이를 임시 Topmost로 올린다.
//! 2. 외부 창이 전경이면 모니터·화면 겹침과 무관하게 모든 오버레이를 게임의 원래 계층으로
//!    즉시 내리고 `게임 < TWeak < 기존 외부 창`을 복원한다.
//! 3. 강등 전에 게임 위의 첫 보이는 외부 창을 anchor로 읽어 외부 창 순서를 보존한다.
//!    사용자가 "게임과 함께 올라오기"를 끄고 게임 밖에 둔 창(`apart`)만 예외로, 묶음에 넣지 않고 일반 창처럼 둔다.
//! 4. 게임·외부 창에는 절대 쓰기(SetWindowPos/Topmost/NotTopmost)를 하지 않는다.
//!
//! 이 정책은 창모드·창모드 전체화면·다중 모니터 실게임에서 확정됐다. 새 증상 때문에
//! 모니터별·창 영역별 예외를 다시 넣지 말고, 이 불변식 안에서 고친다.
//!
//! [권한] 게임과 앱의 무결성 수준이 다르면 z-order 읽기·배치가 거부되거나 불안정할 수 있다.
//! 일반 권한에서 맨 위로 올리기와 일반 창 뒤에 넣기는 되지만, 관리자 권한 창 바로 뒤에 넣는 `SetWindowPos`는
//! 액세스 거부(5)로 실패한다(2026-12-21 실제 게임 창으로 확인). 그래서 앱은 항상 관리자 권한으로 켠다
//! (`tw-app/src/elevate.rs`). 기존 앱의 `requireAdministrator` 계약과 같다.
//!
//! 회귀: 이 파일의 테스트(가짜 창 스택).

/// 창 식별자. Win32에서는 HWND 값, 0은 "없음".
pub type WindowId = u64;

/// `SetWindowPos`의 insert-after 위치.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InsertAfter {
    Top,
    Topmost,
    NotTopmost,
    Window(WindowId),
}

/// z-order를 읽고 오버레이 창만 옮기는 플랫폼 포트.
pub trait ZOrderNative {
    fn foreground(&self) -> WindowId;
    fn rect(&self, id: WindowId) -> Option<crate::Rect>;
    /// 바로 위 창 (Win32 `GetWindow(GW_HWNDPREV)`). 없으면 0.
    fn window_above(&self, id: WindowId) -> WindowId;
    fn is_topmost(&self, id: WindowId) -> bool;
    fn is_visible(&self, id: WindowId) -> bool;
    /// 오버레이 창에만 호출한다. 성공하면 true.
    fn set_after(&mut self, id: WindowId, after: InsertAfter) -> bool;
}

impl<T: ZOrderNative + ?Sized> ZOrderNative for Box<T> {
    fn foreground(&self) -> WindowId {
        (**self).foreground()
    }
    fn rect(&self, id: WindowId) -> Option<crate::Rect> {
        (**self).rect(id)
    }
    fn window_above(&self, id: WindowId) -> WindowId {
        (**self).window_above(id)
    }
    fn is_topmost(&self, id: WindowId) -> bool {
        (**self).is_topmost(id)
    }
    fn is_visible(&self, id: WindowId) -> bool {
        (**self).is_visible(id)
    }
    fn set_after(&mut self, id: WindowId, after: InsertAfter) -> bool {
        (**self).set_after(id, after)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ZOrderState {
    Inactive,
    GameActive,
    OverlayActive,
    ExternalOtherMonitor,
    ExternalGameMonitor,
}

impl ZOrderState {
    pub fn is_game_or_app_focused(self) -> bool {
        matches!(self, Self::GameActive | Self::OverlayActive)
    }
}

/// 쓰기 없이 현재 창 관계를 상태 하나로 분류한다.
pub fn resolve_state(
    game: WindowId,
    overlays: &[WindowId],
    foreground: WindowId,
    game_rect: Option<crate::Rect>,
    foreground_rect: Option<crate::Rect>,
) -> ZOrderState {
    if foreground == game {
        return ZOrderState::GameActive;
    }
    if overlays.contains(&foreground) {
        return ZOrderState::OverlayActive;
    }
    // 좌표를 못 읽은 시스템 창과 전경 공백은 같은 모니터로 보수 처리해 외부 UI를 가리지 않는다.
    match (foreground, game_rect, foreground_rect) {
        (0, _, _) | (_, None, _) | (_, _, None) => ZOrderState::ExternalGameMonitor,
        (_, Some(g), Some(f)) if overlaps(g, f) => ZOrderState::ExternalGameMonitor,
        _ => ZOrderState::ExternalOtherMonitor,
    }
}

fn overlaps(a: crate::Rect, b: crate::Rect) -> bool {
    a.x < b.right() && a.right() > b.x && a.y < b.bottom() && a.bottom() > b.y
}

const MAX_DEPTH: usize = 256;

/// 오버레이 창 묶음의 z-order를 맞추는 상태 관리자.
pub struct ZOrderController<N> {
    native: N,
    state: ZOrderState,
    last_group: Vec<WindowId>,
    /// 마지막으로 순서를 고친 기록 (기존 `[Z_ORDER] Overlay-only …` 로그)
    report: Option<String>,
}

impl<N: ZOrderNative> ZOrderController<N> {
    pub fn new(native: N) -> Self {
        Self {
            native,
            state: ZOrderState::Inactive,
            last_group: Vec::new(),
            report: None,
        }
    }

    pub fn state(&self) -> ZOrderState {
        self.state
    }

    pub fn native(&self) -> &N {
        &self.native
    }

    /// 포트를 바꿀 때 (실제 창 시험에서 앞 창을 정한다)
    pub fn native_mut(&mut self) -> &mut N {
        &mut self.native
    }

    /// 순서를 고쳤으면 그 기록을 꺼낸다 (고칠 것이 없던 호출은 남기지 않는다).
    pub fn take_report(&mut self) -> Option<String> {
        self.report.take()
    }

    /// `overlays`는 위에서 아래 순서다.
    pub fn reconcile(&mut self, game: WindowId, overlays: &[WindowId]) -> ZOrderState {
        self.reconcile_apart(game, overlays, &[])
    }

    /// [`reconcile`](Self::reconcile)과 같되 `apart` 창은 늘 위에서 내리기만 하고 그 뒤로는 순서를 건드리지 않는다.
    pub fn reconcile_apart(
        &mut self,
        game: WindowId,
        overlays: &[WindowId],
        apart: &[WindowId],
    ) -> ZOrderState {
        let group: Vec<WindowId> = overlays.iter().copied().filter(|&h| h != 0).collect();
        if game == 0 || (group.is_empty() && apart.is_empty()) {
            return self.state;
        }
        let ours: Vec<WindowId> = group.iter().chain(apart).copied().collect();
        let foreground = self.native.foreground();
        let game_rect = self.native.rect(game);
        let fg_rect = (foreground != 0)
            .then(|| self.native.rect(foreground))
            .flatten();
        let target = resolve_state(game, &ours, foreground, game_rect, fg_rect);
        self.lower_apart(apart, &ours, game, foreground, target);
        if !group.is_empty() {
            self.reconcile_group(&group, game, foreground, target);
        }
        self.state = target;
        self.last_group = group;
        target
    }

    /// 종료할 때 오버레이를 Topmost 계층에서 내린다.
    pub fn release(&mut self) {
        let group = std::mem::take(&mut self.last_group);
        for id in group {
            if self.native.is_topmost(id) {
                self.native.set_after(id, InsertAfter::NotTopmost);
            }
        }
        self.state = ZOrderState::Inactive;
    }

    /// 따로 두는 창이 늘 위에 있으면 내린다. 다른 프로그램을 쓰는 중이면 그 프로그램 앞으로 튀지 않게 게임 쪽에 넣는다.
    fn lower_apart(
        &mut self,
        apart: &[WindowId],
        ours: &[WindowId],
        game: WindowId,
        fg: WindowId,
        target: ZOrderState,
    ) {
        for &h in apart {
            if !self.native.is_topmost(h) {
                continue;
            }
            let focused = target.is_game_or_app_focused();
            let anchor = self.placement_anchor(game, ours, fg, false, focused);
            self.native.set_after(h, InsertAfter::NotTopmost);
            if !focused {
                self.native.set_after(h, anchor);
            }
        }
    }

    fn reconcile_group(
        &mut self,
        group: &[WindowId],
        game: WindowId,
        fg: WindowId,
        target: ZOrderState,
    ) {
        let focused = target.is_game_or_app_focused();
        let game_topmost = self.native.is_topmost(game);
        let desired_topmost = focused || game_topmost;
        let band_ok = group
            .iter()
            .all(|&h| self.native.is_topmost(h) == desired_topmost);
        if band_ok && self.stack_intact(group, game, focused) {
            return;
        }
        // 계층을 바꾸기 전에 anchor를 읽어야 외부 창 앞으로 튀는 전환 회귀를 막는다.
        let anchor = self.placement_anchor(game, group, fg, desired_topmost, focused);
        let band = if desired_topmost {
            InsertAfter::Topmost
        } else {
            InsertAfter::NotTopmost
        };
        let mut ok = true;
        for &h in group {
            if self.native.is_topmost(h) != desired_topmost {
                ok &= self.native.set_after(h, band);
            }
        }
        let mut after = anchor;
        for &h in group {
            ok &= self.native.set_after(h, after);
            after = InsertAfter::Window(h);
        }
        ok &= group
            .iter()
            .all(|&h| self.native.is_topmost(h) == desired_topmost)
            && self.stack_intact(group, game, focused);
        self.report = Some(format!(
            "[Z_ORDER] Overlay-only {:?}->{:?} {} foreground={fg} anchor={anchor:?} game={game} gameTopmost={} overlayTopmost={desired_topmost}",
            self.state,
            target,
            if ok { "succeeded" } else { "failed" },
            game_topmost,
        ));
    }

    fn placement_anchor(
        &self,
        game: WindowId,
        group: &[WindowId],
        fg: WindowId,
        desired_topmost: bool,
        focused: bool,
    ) -> InsertAfter {
        let top_of_band = if desired_topmost {
            InsertAfter::Topmost
        } else {
            InsertAfter::Top
        };
        if focused || fg == game || group.contains(&fg) {
            return top_of_band;
        }
        // 외부 앱 사용 중에는 게임에서 위로 올라가며 첫 보이는 외부 창을 찾는다.
        let mut current = self.native.window_above(game);
        for _ in 0..MAX_DEPTH {
            if current == 0 {
                break;
            }
            if self.native.is_visible(current) && !group.contains(&current) {
                // 시작 메뉴 같은 Topmost 창 뒤에 넣으면 우리 창도 Topmost가 될 수 있다.
                return if !desired_topmost && self.native.is_topmost(current) {
                    InsertAfter::Top
                } else {
                    InsertAfter::Window(current)
                };
            }
            current = self.native.window_above(current);
        }
        top_of_band
    }

    fn visible_above(&self, id: WindowId) -> WindowId {
        let mut current = self.native.window_above(id);
        for _ in 0..MAX_DEPTH {
            if current == 0 || self.native.is_visible(current) {
                return current;
            }
            current = self.native.window_above(current);
        }
        0
    }

    fn is_above(&self, candidate: WindowId, reference: WindowId) -> bool {
        let mut current = self.native.window_above(reference);
        for _ in 0..MAX_DEPTH {
            if current == 0 {
                return false;
            }
            if current == candidate {
                return true;
            }
            current = self.native.window_above(current);
        }
        false
    }

    fn stack_intact(&self, group: &[WindowId], game: WindowId, focused: bool) -> bool {
        let Some(&lowest) = group.last() else {
            return false;
        };
        for pair in group.windows(2) {
            if self.visible_above(pair[1]) != pair[0] {
                return false;
            }
        }
        if focused {
            self.is_above(lowest, game)
        } else {
            self.visible_above(game) == lowest
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Rect;

    /// 위에서 아래 순서의 창 스택을 흉내 낸다. 쓰기 기록으로 불변식 4를 검사한다.
    struct FakeStack {
        /// (id, topmost, visible, rect) — 인덱스 0이 맨 위
        windows: Vec<(WindowId, bool, bool, Rect)>,
        foreground: WindowId,
        writes: Vec<WindowId>,
    }

    impl FakeStack {
        fn order(&self) -> Vec<WindowId> {
            self.windows.iter().map(|w| w.0).collect()
        }
        fn pos(&self, id: WindowId) -> usize {
            self.windows.iter().position(|w| w.0 == id).unwrap()
        }
    }

    impl ZOrderNative for FakeStack {
        fn foreground(&self) -> WindowId {
            self.foreground
        }
        fn rect(&self, id: WindowId) -> Option<Rect> {
            self.windows.iter().find(|w| w.0 == id).map(|w| w.3)
        }
        fn window_above(&self, id: WindowId) -> WindowId {
            let i = self.pos(id);
            if i == 0 { 0 } else { self.windows[i - 1].0 }
        }
        fn is_topmost(&self, id: WindowId) -> bool {
            self.windows.iter().find(|w| w.0 == id).is_some_and(|w| w.1)
        }
        fn is_visible(&self, id: WindowId) -> bool {
            self.windows.iter().find(|w| w.0 == id).is_some_and(|w| w.2)
        }
        fn set_after(&mut self, id: WindowId, after: InsertAfter) -> bool {
            self.writes.push(id);
            let mut w = self.windows.remove(self.pos(id));
            let topmost_count = |s: &Self| s.windows.iter().take_while(|w| w.1).count();
            let index = match after {
                InsertAfter::Topmost => {
                    w.1 = true;
                    0
                }
                InsertAfter::NotTopmost => {
                    w.1 = false;
                    topmost_count(self)
                }
                InsertAfter::Top => {
                    if w.1 {
                        0
                    } else {
                        topmost_count(self)
                    }
                }
                InsertAfter::Window(a) => {
                    w.1 = self.is_topmost(a);
                    self.pos(a) + 1
                }
            };
            self.windows.insert(index, w);
            true
        }
    }

    const GAME: WindowId = 100;
    const HUD: WindowId = 1;
    const DOCK: WindowId = 2;
    const BROWSER: WindowId = 50;
    const TASKBAR: WindowId = 900;
    const LEFT: Rect = Rect::new(0, 0, 2560, 1440);
    const RIGHT: Rect = Rect::new(2560, 0, 2560, 1440);

    fn stack(foreground: WindowId, windows: Vec<(WindowId, bool, bool, Rect)>) -> FakeStack {
        FakeStack {
            windows,
            foreground,
            writes: Vec::new(),
        }
    }

    #[test]
    fn game_active_lifts_overlays_topmost_above_game() {
        let s = stack(
            GAME,
            vec![
                (TASKBAR, true, true, LEFT),
                (BROWSER, false, true, LEFT),
                (GAME, false, true, LEFT),
                (HUD, false, true, LEFT),
                (DOCK, false, true, LEFT),
            ],
        );
        let mut c = ZOrderController::new(s);
        assert_eq!(c.reconcile(GAME, &[HUD, DOCK]), ZOrderState::GameActive);
        let n = c.native();
        assert!(n.is_topmost(HUD) && n.is_topmost(DOCK));
        assert!(n.pos(HUD) < n.pos(DOCK) && n.pos(DOCK) < n.pos(GAME));
        assert!(n.writes.iter().all(|&w| w == HUD || w == DOCK), "불변식 4");
    }

    #[test]
    fn external_foreground_drops_overlays_right_above_game() {
        // 게임 활성 상태에서 시작해 브라우저가 전경을 얻는다.
        let s = stack(
            BROWSER,
            vec![
                (HUD, true, true, LEFT),
                (DOCK, true, true, LEFT),
                (TASKBAR, true, true, LEFT),
                (BROWSER, false, true, LEFT),
                (GAME, false, true, LEFT),
            ],
        );
        let mut c = ZOrderController::new(s);
        assert_eq!(
            c.reconcile(GAME, &[HUD, DOCK]),
            ZOrderState::ExternalGameMonitor
        );
        let n = c.native();
        assert!(!n.is_topmost(HUD) && !n.is_topmost(DOCK));
        // 게임 < TWeak < 기존 외부 창
        assert_eq!(n.order(), vec![TASKBAR, BROWSER, HUD, DOCK, GAME]);
        assert!(n.writes.iter().all(|&w| w == HUD || w == DOCK), "불변식 4");
    }

    #[test]
    fn external_on_other_monitor_also_drops() {
        let s = stack(
            BROWSER,
            vec![
                (HUD, true, true, LEFT),
                (BROWSER, false, true, RIGHT),
                (GAME, false, true, LEFT),
            ],
        );
        let mut c = ZOrderController::new(s);
        assert_eq!(c.reconcile(GAME, &[HUD]), ZOrderState::ExternalOtherMonitor);
        assert_eq!(c.native().order(), vec![BROWSER, HUD, GAME]);
    }

    /// 게임 밖에 따로 둔 창은 게임을 눌러도 위에 둔 다른 프로그램을 가리지 않고, 다른 창을 눌러도 그대로 있다.
    #[test]
    fn a_window_set_apart_stays_where_it_is() {
        const MEMO: WindowId = 3;
        let s = stack(
            GAME,
            vec![
                (GAME, false, true, LEFT),
                (BROWSER, false, true, RIGHT),
                (MEMO, false, true, RIGHT),
                (HUD, false, true, LEFT),
            ],
        );
        let mut c = ZOrderController::new(s);
        assert_eq!(
            c.reconcile_apart(GAME, &[HUD], &[MEMO]),
            ZOrderState::GameActive
        );
        assert_eq!(c.native().order(), vec![HUD, GAME, BROWSER, MEMO]);
        c.native_mut().foreground = BROWSER;
        c.reconcile_apart(GAME, &[HUD], &[MEMO]);
        assert_eq!(c.native().order(), vec![HUD, GAME, BROWSER, MEMO]);
        assert!(!c.native().writes.contains(&MEMO));
        // 그 창을 누르면 TWeak을 쓰는 중이다
        c.native_mut().foreground = MEMO;
        assert_eq!(
            c.reconcile_apart(GAME, &[HUD], &[MEMO]),
            ZOrderState::OverlayActive
        );
        assert!(c.native().is_topmost(HUD) && !c.native().is_topmost(MEMO));
    }

    /// 늘 위에 있던 창을 따로 두면 내린다. 다른 프로그램을 쓰는 중이면 그 앞으로 튀지 않는다.
    #[test]
    fn a_window_set_apart_leaves_the_topmost_band() {
        const MEMO: WindowId = 3;
        for (fg, order) in [
            (MEMO, vec![MEMO, BROWSER, GAME]),
            (BROWSER, vec![BROWSER, MEMO, GAME]),
        ] {
            let mut c = ZOrderController::new(stack(
                fg,
                vec![
                    (MEMO, true, true, RIGHT),
                    (BROWSER, false, true, RIGHT),
                    (GAME, false, true, LEFT),
                ],
            ));
            c.reconcile_apart(GAME, &[], &[MEMO]);
            assert!(!c.native().is_topmost(MEMO));
            assert_eq!(c.native().order(), order);
        }
    }

    #[test]
    fn intact_stack_makes_no_writes() {
        let s = stack(
            GAME,
            vec![
                (HUD, true, true, LEFT),
                (DOCK, true, true, LEFT),
                (GAME, false, true, LEFT),
            ],
        );
        let mut c = ZOrderController::new(s);
        c.reconcile(GAME, &[HUD, DOCK]);
        assert!(c.native().writes.is_empty());
    }

    #[test]
    fn release_lowers_topmost_overlays() {
        let s = stack(
            GAME,
            vec![(HUD, false, true, LEFT), (GAME, false, true, LEFT)],
        );
        let mut c = ZOrderController::new(s);
        c.reconcile(GAME, &[HUD]);
        assert!(c.native().is_topmost(HUD));
        c.release();
        assert!(!c.native().is_topmost(HUD));
        assert_eq!(c.state(), ZOrderState::Inactive);
    }

    #[test]
    fn unknown_foreground_rect_is_treated_as_game_monitor() {
        assert_eq!(
            resolve_state(GAME, &[HUD], 0, Some(LEFT), None),
            ZOrderState::ExternalGameMonitor
        );
    }

    /// 기존 `checkWindowFocusControllerContracts`의 z-order 시나리오를 그대로 옮긴 가짜 창 관계.
    /// "바로 위 창" 표만 두고, 쓰기는 그 표만 고친다 (기존 시험과 같은 규칙).
    struct OriginalFake {
        foreground: WindowId,
        topmost: std::collections::HashSet<WindowId>,
        above: std::collections::HashMap<WindowId, WindowId>,
        rects: std::collections::HashMap<WindowId, Rect>,
        hidden: WindowId,
        calls: Vec<(WindowId, InsertAfter)>,
    }

    impl ZOrderNative for OriginalFake {
        fn foreground(&self) -> WindowId {
            self.foreground
        }
        fn rect(&self, id: WindowId) -> Option<Rect> {
            self.rects.get(&id).copied()
        }
        fn window_above(&self, id: WindowId) -> WindowId {
            self.above.get(&id).copied().unwrap_or(0)
        }
        fn is_topmost(&self, id: WindowId) -> bool {
            self.topmost.contains(&id)
        }
        fn is_visible(&self, id: WindowId) -> bool {
            id != self.hidden
        }
        fn set_after(&mut self, id: WindowId, after: InsertAfter) -> bool {
            self.calls.push((id, after));
            match after {
                InsertAfter::NotTopmost => {
                    self.topmost.remove(&id);
                }
                InsertAfter::Topmost => {
                    self.topmost.insert(id);
                }
                InsertAfter::Window(a) if self.topmost.contains(&a) => {
                    self.topmost.insert(id);
                }
                _ => {}
            }
            let above = match after {
                InsertAfter::Window(a) => a,
                _ => 0,
            };
            self.above.insert(id, above);
            true
        }
    }

    #[test]
    fn original_regression_scenario_in_both_window_modes() {
        for base in [100u64, 200] {
            let game = base;
            let first = base + 1;
            let second = base + 2;
            let hidden = base + 3;
            let ext_a = base + 4;
            let ext_b = base + 5;
            let taskbar = base + 6;
            let fake = OriginalFake {
                foreground: game,
                topmost: Default::default(),
                above: [
                    (game, hidden),
                    (hidden, second),
                    (second, first),
                    (first, 0),
                ]
                .into_iter()
                .collect(),
                rects: [
                    (game, Rect::new(0, 0, 100, 100)),
                    (ext_a, Rect::new(10, 0, 80, 100)),
                    (ext_b, Rect::new(20, 0, 60, 100)),
                    (taskbar, Rect::new(0, 90, 100, 10)),
                ]
                .into_iter()
                .collect(),
                hidden,
                calls: Vec::new(),
            };
            let group = [first, second];
            let mut z = ZOrderController::new(fake);

            // 게임 활성 동안 우리 창만 Topmost로 올린다.
            assert_eq!(z.reconcile(game, &group), ZOrderState::GameActive);
            let n = z.native();
            assert!(n.topmost.contains(&first) && n.topmost.contains(&second));
            assert!(n.calls.contains(&(first, InsertAfter::Topmost)));
            assert!(n.calls.iter().all(|c| c.0 != game));
            assert!(z.take_report().is_some());

            // A와 B가 게임 위에 있을 때 우리 창 하나가 A를 뚫고 올라온 회귀: A 아래·게임 위로 묶음만 복원.
            let set = |z: &mut ZOrderController<OriginalFake>, pairs: &[(WindowId, WindowId)]| {
                for &(k, v) in pairs {
                    z.native.above.insert(k, v);
                }
            };
            z.native.foreground = ext_b;
            set(
                &mut z,
                &[
                    (game, second),
                    (second, hidden),
                    (hidden, ext_a),
                    (ext_a, first),
                    (first, ext_b),
                    (ext_b, 0),
                ],
            );
            let before = z.native().calls.len();
            assert_eq!(z.reconcile(game, &group), ZOrderState::ExternalGameMonitor);
            let repair = &z.native().calls[before..];
            assert!(repair.contains(&(first, InsertAfter::Window(ext_a))));
            assert!(repair.contains(&(second, InsertAfter::Window(first))));
            assert!(repair.iter().all(|c| ![game, ext_a, ext_b].contains(&c.0)));
            assert!(z.take_report().is_some_and(|r| r.contains("succeeded")));

            // 정상 순서에서 B를 다른 모니터로 옮겨도 쓰지 않는다.
            set(
                &mut z,
                &[
                    (game, second),
                    (second, first),
                    (first, ext_a),
                    (ext_a, ext_b),
                    (ext_b, 0),
                ],
            );
            z.native.rects.insert(ext_b, Rect::new(200, 0, 100, 100));
            let before = z.native().calls.len();
            assert_eq!(z.reconcile(game, &group), ZOrderState::ExternalOtherMonitor);
            assert_eq!(z.native().calls.len(), before);
            assert!(z.take_report().is_none());
            assert!(!z.native().topmost.contains(&first) && !z.native().topmost.contains(&second));

            // Topmost 작업 표시줄은 anchor로 삼지 않고 우리 창을 일반 계층에 둔다.
            z.native.foreground = taskbar;
            z.native.topmost.insert(taskbar);
            z.native.topmost.insert(first);
            set(&mut z, &[(game, taskbar), (taskbar, first)]);
            let before = z.native().calls.len();
            z.reconcile(game, &group);
            let repair = &z.native().calls[before..];
            assert!(repair.contains(&(first, InsertAfter::NotTopmost)));
            assert!(repair.contains(&(first, InsertAfter::Top)));

            // 게임 자체가 Topmost일 때만 우리 창을 같은 계층에 둔다.
            z.native.foreground = game;
            z.native.topmost.insert(game);
            z.native.topmost.remove(&first);
            z.native.topmost.remove(&second);
            set(&mut z, &[(game, 0)]);
            let before = z.native().calls.len();
            z.reconcile(game, &group);
            let repair = &z.native().calls[before..];
            assert!(repair.contains(&(first, InsertAfter::Topmost)));
            assert!(repair.iter().all(|c| c.0 != game));

            z.release();
            assert_eq!(z.state(), ZOrderState::Inactive);
        }
    }
}
