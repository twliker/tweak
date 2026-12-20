//! TWeak 도메인 로직과 포트(trait).
//!
//! 이 crate는 GPUI, `windows`, 네트워크·DB·직렬화 crate에 의존하지 않는다(문자열 처리용 `regex`, `unicode-normalization`만 쓴다). 플랫폼 구현은
//! 바깥 crate(`tw-win32`, `tw-store` 등)가 여기의 trait를 구현하고, 조립은 `tw-app`의 `main`에서만 한다.

pub mod alarm_history;
pub mod alert_toast;
pub mod analytics;
pub mod app_behavior;
pub mod boss_entry;
pub mod browser_overlay;
pub mod buff_display;
pub mod chat;
pub mod chat_feed;
pub mod custom_alert;
pub mod debug_log;
pub mod diary_export;
pub mod diary_view;
pub mod discord;
pub mod docs;
pub mod dungeon_timer;
pub mod effects;
pub mod exit_guard;
pub mod fast_ping;
pub mod field_boss;
pub mod field_hud_display;
pub mod files;
pub mod focused_chat;
pub mod gallery;
pub mod game;
pub mod game_away;
pub mod game_exit;
pub mod game_mode;
pub mod geometry;
pub mod hidden_windows;
pub mod highlight;
pub mod homework_events;
pub mod homework_ledger;
pub mod hotkey;
pub mod launcher;
mod launcher_catalog;
pub mod local_time;
pub mod lookalike;
pub mod loot;
pub mod loot_keywords;
pub mod loot_notice;
pub mod loot_record;
pub mod mechanic_alert;
pub mod minute_clock;
pub mod monitor_prefs;
pub mod motion;
pub mod nickname_notes;
pub mod notification_layout;
pub mod pinned_note;
pub mod placement;
pub mod position;
pub mod profile_diag;
pub mod profile_switch;
pub mod running_game_path;
pub mod scam;
pub mod scam_model;
pub mod settings;
pub mod settings_share;
pub mod shout_history;
pub mod shout_keywords;
pub mod snap;
pub mod sound_queue;
pub mod sound_settings;
pub mod stopwatch;
pub mod today_display;
pub mod tool_windows;
pub mod tools;
pub mod tracker;
pub mod trackers;
pub mod trade;
pub mod update;
pub mod web_monitor;
pub mod window_resize;
pub mod word_alarm;
pub mod xp_display;
pub mod zorder;
pub mod zorder_group;

pub use game::{ForegroundSize, GameWindow, GameWindowId, GameWindowLocator, is_game_window};
pub use geometry::{Rect, Size};
pub use hotkey::{
    BindingError, HotkeyAction, KeyChord, active_bindings, default_bindings, rebind, reset_one,
    unbind,
};
pub use placement::{HudAnchor, place_hud};
pub use position::{GameCorner, RelativePosition};
pub use settings::{LoadSource, LoadedSettings, SaveError, Settings, SettingsRepository};
pub use snap::{SNAP_DISTANCE, SnapResult, snap};
pub use tracker::{GameEvent, GameSignal, GameTracker};
pub use zorder::{InsertAfter, ZOrderController, ZOrderNative, ZOrderState};
pub use zorder_group::{GroupParts, RecentWindows, ordered_group};
