//! TWeak 도메인 로직과 포트(trait).
//!
//! 이 crate는 GPUI, `windows`, 네트워크·DB crate에 의존하지 않는다. 플랫폼 구현은
//! 바깥 crate(`tw-win32` 등)가 여기의 trait를 구현하고, 조립은 `tw-app`의 `main`에서만 한다.

pub mod game;
pub mod geometry;
pub mod hotkey;
pub mod placement;
pub mod tracker;
pub mod zorder;

pub use game::{GameWindow, GameWindowId, GameWindowLocator, is_game_window};
pub use geometry::{Rect, Size};
pub use hotkey::{HotkeyAction, KeyChord, default_bindings};
pub use placement::{HudAnchor, place_hud};
pub use tracker::{GameEvent, GameSignal, GameTracker};
pub use zorder::{InsertAfter, ZOrderController, ZOrderNative, ZOrderState};
