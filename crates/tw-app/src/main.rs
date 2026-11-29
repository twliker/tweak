//! TWeak.
//!
//! 이 파일은 조립(composition root)만 한다. 구체 구현(Win32)을 고르는 곳은 여기뿐이고,
//! 화면과 명령은 `tw-core`의 trait와 앱 내부 모듈만 본다.

mod commands;
mod feature;
mod features;
mod game_model;
mod overlay;
mod platform;
mod theme;
mod tray;
mod window_registry;

use gpui_kit::QuitMode;
use tw_core::{GameTracker, ZOrderController, default_bindings};

use crate::commands::Command;
use crate::feature::FeatureRegistry;
use crate::game_model::GameModel;
use crate::platform::Platform;
use crate::tray::Tray;
use crate::window_registry::WindowRegistry;

fn main() {
    // 창을 모두 닫아도 트레이에 남는다. 종료는 트레이 메뉴의 "TWeak 종료"로만 한다.
    gpui_kit::application()
        .with_quit_mode(QuitMode::Explicit)
        .run(|cx| {
            gpui_kit::init(cx);
            theme::apply(cx);

            let mut features = FeatureRegistry::default();
            features::register_all(&mut features);
            cx.set_global(features);
            WindowRegistry::init(cx);
            GameModel::init(cx);

            platform::start(
                Platform {
                    tracker: GameTracker::new(Box::new(tw_win32::Win32GameLocator)),
                    zorder: ZOrderController::new(Box::new(tw_win32::Win32ZOrder)),
                    events: tw_win32::PlatformEvents::start(default_bindings()),
                },
                cx,
            );
            if let Err(e) = Tray::init(cx) {
                eprintln!("[tray] 트레이 아이콘을 만들지 못했습니다: {e:#}");
            }

            for id in [features::hud::ID, features::dock::ID, features::lab::ID] {
                commands::run(Command::OpenFeature(id), cx);
            }
        });
}
