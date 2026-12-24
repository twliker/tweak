//! `tw-core` 포트의 Win32 구현.
//!
//! `unsafe`는 이 crate 안에만 두고, 바깥에는 안전한 함수와 타입만 내보낸다.

#[cfg(windows)]
mod child;
#[cfg(windows)]
mod console;
#[cfg(windows)]
mod cursor;
#[cfg(windows)]
mod dir_watch;
#[cfg(windows)]
mod dpapi;
#[cfg(windows)]
mod events;
#[cfg(windows)]
mod files;
#[cfg(windows)]
mod focus;
#[cfg(windows)]
mod http;
#[cfg(windows)]
mod instance;
#[cfg(windows)]
mod local_time;
#[cfg(windows)]
mod locator;
#[cfg(windows)]
mod network;
#[cfg(windows)]
mod overlay;
#[cfg(windows)]
mod process;
mod quit_signal;
#[cfg(windows)]
mod registry;
#[cfg(windows)]
mod restart_task;
#[cfg(windows)]
mod screen;
#[cfg(windows)]
mod session;
#[cfg(windows)]
mod shell;
#[cfg(windows)]
mod sound;
#[cfg(windows)]
mod startup_task;
#[cfg(windows)]
mod store_update;
#[cfg(windows)]
mod zorder;

#[cfg(windows)]
pub use child::{HiddenChild, run_hidden, spawn_hidden};
#[cfg(windows)]
pub use console::swap_stderr;
#[cfg(windows)]
pub use cursor::use_cursor_images;
#[cfg(windows)]
pub use dir_watch::{DirChange, DirWatch};
#[cfg(windows)]
pub use dpapi::{protect, unprotect};
#[cfg(windows)]
pub use events::{PlatformEvent, PlatformEvents, session_end_done};
#[cfg(windows)]
pub use files::Win32FileIdentity;
#[cfg(windows)]
pub use focus::{foreground_window, raise_game, restore_game_focus};
#[cfg(windows)]
pub use http::{
    HttpHead, HttpReply, HttpResponse, http_exchange, http_get, http_post, http_stream,
};
#[cfg(windows)]
pub use instance::{InstanceLock, acquire_instance};
#[cfg(windows)]
pub use local_time::SystemLocalOffset;
#[cfg(windows)]
pub use locator::{Win32GameLocator, process_path};
#[cfg(windows)]
pub use network::{RegistryTcpSettings, is_elevated, run_elevated, split_args, start_elevated};
#[cfg(windows)]
pub use overlay::OverlayWindow;
#[cfg(windows)]
pub use process::{is_packaged, running_process_names, wait_for_exit};
pub use quit_signal::QuitSignal;
#[cfg(windows)]
pub use registry::{
    UninstallKey, delete_run_entry, documents_folder, run_entries, set_run_entry,
    talesweaver_install_location, uninstall_keys,
};
#[cfg(windows)]
pub use restart_task::{cancel_store_restart, schedule_store_restart};
#[cfg(windows)]
pub use screen::{
    cursor_over_own_window, cursor_position, display_signature, has_caption, left_button_down,
    monitor_bounds, monitor_scale, on_screen, primary_work_area, window_under_cursor, work_area,
};
#[cfg(windows)]
pub use session::{network_online, session_locked};
#[cfg(windows)]
pub use shell::{
    BalloonEvent, has_balloon_events, open_file, open_url, open_windows_page, reveal_file,
    set_taskbar_progress, take_balloon_events, tray_balloon, watch_balloons,
};
#[cfg(windows)]
pub use sound::{init_com_for_tools, play_effect_sound, play_sound, probe_sound, sound_playing};
#[cfg(windows)]
pub use startup_task::set_startup_task;
#[cfg(windows)]
pub use store_update::{
    StoreCheck, StoreInstall, activate_package_app, current_app_user_model_id,
    register_store_restart, store_check, store_install,
};
#[cfg(windows)]
pub use zorder::Win32ZOrder;
