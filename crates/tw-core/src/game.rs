//! 기능 계약 — TalesWeaver 창 판정
//!
//! - 창 제목만 믿지 않는다. 제목에 `Talesweaver`가 있고, 실제 프로세스 실행 파일 경로에
//!   `InphaseNXD`가 들어 있는 최상위 창만 게임으로 인정한다(대소문자 무시는 경로에만 적용).
//!   기존 TW-Overlay `src/modules/tracker.ts`의 판정과 같다.
//! - 회귀 픽스처: tw-overlay `scripts/fixtures/FakeTalesWeaver`
//!   (제목 "Talesweaver Z-Order Fixture", 실행 파일 `InphaseNXD-zorder-fixture.exe`).

use crate::geometry::Rect;

/// 게임 프로세스 실행 파일 이름에 들어가는 고정 문자열.
pub const GAME_PROCESS_NAME: &str = "InphaseNXD";
/// 게임 창 제목에 들어가는 고정 문자열.
pub const GAME_TITLE_MARKER: &str = "Talesweaver";

/// 플랫폼 창 식별자. Win32에서는 HWND 값이다.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct GameWindowId(pub u64);

/// 찾은 게임 창의 현재 상태.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameWindow {
    pub id: GameWindowId,
    pub pid: u32,
    /// 그림자 테두리를 뺀 실제 보이는 영역.
    pub bounds: Rect,
    pub minimized: bool,
}

/// 게임 창을 찾고 상태를 다시 읽는 포트.
pub trait GameWindowLocator {
    /// 열려 있는 최상위 창 중 게임 창을 찾는다.
    fn find(&self) -> Option<GameWindow>;
    /// 이미 찾은 창의 현재 상태를 다시 읽는다. 창이 사라졌으면 `None`.
    fn refresh(&self, id: GameWindowId) -> Option<GameWindow>;
}

impl<T: GameWindowLocator + ?Sized> GameWindowLocator for Box<T> {
    fn find(&self) -> Option<GameWindow> {
        (**self).find()
    }
    fn refresh(&self, id: GameWindowId) -> Option<GameWindow> {
        (**self).refresh(id)
    }
}

/// 제목과 실행 파일 경로로 게임 창인지 판정한다.
pub fn is_game_window(title: &str, exe_path: Option<&str>) -> bool {
    if !title.contains(GAME_TITLE_MARKER) {
        return false;
    }
    exe_path.is_some_and(|path| {
        path.to_ascii_lowercase()
            .contains(&GAME_PROCESS_NAME.to_ascii_lowercase())
    })
}

/// 게임이 앞에 없을 때 줄어든 크기 대신 마지막으로 앞에 있을 때의 크기를 쓴다
/// (기존 `resolvePhysicalGameRect`: 비활성일 때 해상도가 줄어드는 것을 막는다). 위치는 그대로 쓴다.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ForegroundSize(Option<(i32, i32)>);

impl ForegroundSize {
    /// 앞에 있으면 크기를 기억하고, 기억한 크기가 있으면 그것으로 바꾼 창을 돌려준다.
    pub fn resolve(&mut self, game: GameWindow, foreground: bool) -> GameWindow {
        if foreground {
            self.0 = Some((game.bounds.width, game.bounds.height));
        }
        let mut resolved = game;
        if let Some((width, height)) = self.0 {
            resolved.bounds.width = width;
            resolved.bounds.height = height;
        }
        resolved
    }

    /// 게임이 끝나면 잊는다 (기존 `resetGameSessionState`).
    pub fn reset(&mut self) {
        self.0 = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_foreground_size_while_inactive() {
        let game = |w, h| GameWindow {
            id: GameWindowId(1),
            pid: 1,
            bounds: Rect::new(10, 20, w, h),
            minimized: false,
        };
        let mut size = ForegroundSize::default();
        // 아직 앞에 온 적이 없으면 지금 크기
        assert_eq!(
            size.resolve(game(800, 600), false).bounds,
            Rect::new(10, 20, 800, 600)
        );
        assert_eq!(
            size.resolve(game(1600, 900), true).bounds,
            Rect::new(10, 20, 1600, 900)
        );
        // 뒤로 가서 줄어도 앞에 있을 때 크기
        assert_eq!(
            size.resolve(game(800, 450), false).bounds,
            Rect::new(10, 20, 1600, 900)
        );
        size.reset();
        assert_eq!(
            size.resolve(game(800, 450), false).bounds,
            Rect::new(10, 20, 800, 450)
        );
    }

    #[test]
    fn accepts_title_and_process_match() {
        assert!(is_game_window(
            "Talesweaver",
            Some(r"C:\Nexon\TalesWeaver\InphaseNXD.exe")
        ));
        assert!(is_game_window(
            "Talesweaver Z-Order Fixture",
            Some(r"C:\fixture\InphaseNXD-zorder-fixture.exe")
        ));
    }

    #[test]
    fn process_path_is_case_insensitive() {
        assert!(is_game_window("Talesweaver", Some(r"c:\x\inphasenxd.EXE")));
    }

    #[test]
    fn rejects_title_only_match() {
        assert!(!is_game_window(
            "Talesweaver 공략 - Chrome",
            Some(r"C:\chrome.exe")
        ));
        assert!(!is_game_window("Talesweaver", None));
    }

    #[test]
    fn rejects_process_only_match() {
        assert!(!is_game_window("다른 창", Some(r"C:\InphaseNXD.exe")));
    }
}
