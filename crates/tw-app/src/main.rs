//! TWeak.
//!
//! 이 파일은 조립(composition root)만 한다. 구체 구현(Win32, JSON 파일)을 고르는 곳은 여기뿐이고,
//! 화면과 명령은 `tw-core`의 trait와 앱 내부 모듈만 본다.

// 배포용은 콘솔 창을 띄우지 않는다. 개발 빌드는 오류 출력을 보려고 콘솔을 둔다.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod abandoned_control;
mod alert_sound;
mod alert_toast;
mod all_windows;
mod analytics;
mod app_behavior;
mod app_settings;
mod assets;
mod auto_start;
mod board_fetch;
mod buff_board;
mod chat_board;
mod chat_fonts;
mod chat_log_status;
mod checklist_source;
mod cloud_sync;
mod commands;
mod confirm_window;
mod data_backup;
mod debug_log;
mod device_settings;
mod diary_source;
mod diary_target;
mod discord;
mod dungeon_timer;
mod effect_stage;
mod elevate;
mod esc_close;
mod eta_levels;
mod exit_guard;
mod fast_ping;
mod feature;
mod features;
mod field_board;
mod first_import;
mod focus_keys;
mod gallery_board;
mod game_away;
mod game_model;
mod game_raise;
mod highlight;
mod history_sync;
mod hud_edit;
mod icons;
mod import_flow;
mod import_host;
mod internet_time;
mod launcher_board;
#[cfg(test)]
mod layout_rules;
mod links;
#[cfg(test)]
mod load_tests;
mod loot_items;
mod mechanic_alert;
mod messenger_watch;
mod missed_logs;
mod notification_edit;
mod notify;
mod overlay;
mod perf;
mod platform;
mod profile_applied;
mod profile_switch;
mod profile_tools;
mod profiles_source;
mod recording;
mod resize_grip;
mod scam_ai;
mod scam_board;
mod second_tick;
mod settings_share;
mod settings_source;
mod theme;
mod today_board;
mod tool_drafts;
mod tool_store;
mod tool_window;
mod trade_board;
mod tray;
mod tray_menu;
mod update_window;
mod updater;
mod wake;
mod web;
mod widgets;
mod window_frame;
mod window_look;
mod window_registry;
mod zorder_windows;

use std::path::PathBuf;

use gpui_kit::QuitMode;
use tw_core::{GameTracker, ZOrderController};

use crate::app_settings::AppSettings;
use crate::commands::Command;
use crate::feature::FeatureRegistry;
use crate::game_model::GameModel;
use crate::platform::Platform;
use crate::tray::Tray;
use crate::window_registry::WindowRegistry;

/// 사용자 데이터 폴더 (`%APPDATA%\TWeak`). 기존 TW-Overlay(`%APPDATA%\twOverlay`)와 겹치지 않는다.
fn data_dir() -> PathBuf {
    // 개발 확인용으로 `TWEAK_DATA_DIR`을 주면 그 폴더를 쓴다.
    if let Some(dir) = std::env::var_os("TWEAK_DATA_DIR") {
        return PathBuf::from(dir);
    }
    std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir)
        .join("TWeak")
}

fn main() {
    elevate::adopt_env();
    // 관리자 권한으로 네트워크 값만 바꾸고 끝내는 실행
    if let Some(code) = fast_ping::run_helper() {
        std::process::exit(code);
    }
    // Store 업데이트를 마치고 앞 프로세스가 끝나면 새 패키지를 켜는 실행 (기존 Store 도우미의 다시 켜기)
    if let Some(code) = updater::run_relaunch_helper() {
        std::process::exit(code);
    }
    // 게임이 관리자 권한이라 TWeak도 관리자 권한이어야 창 순서를 맞출 수 있다. 아니면 권한을 얻어 다시 켠다.
    if elevate::relaunch() {
        return;
    }
    // 창을 모두 닫아도 트레이에 남는다. 종료는 트레이 메뉴의 "TWeak 종료"로만 한다.
    gpui_kit::application()
        // 메뉴 아이콘은 Lucide 전체에서 이름으로 고른다 (사용자 사이트 아이콘도 이름으로 저장된다).
        .with_assets(gpui_kit::assets::AllAssets)
        .with_quit_mode(QuitMode::Explicit)
        .run(|cx| {
            gpui_kit::init(cx);
            theme::apply(cx);
            window_look::init(cx);
            // 기존 브라우저처럼 Tab·Shift+Tab으로 입력 칸을 옮긴다.
            focus_keys::init(cx);
            widgets::selectable::init(cx);
            widgets::number_keys::init(cx);
            widgets::init_edit_keys(cx);
            // 다시 시작했으면 이전 프로세스가 데이터를 닫을 때까지 기다리고,
            // 준비한 백업 복구는 설정·DB를 열기 전에 적용한다.
            data_backup::wait_for_previous();
            // 이미 켜져 있으면 그 앱에 알리고 끝낸다 (기존 `requestSingleInstanceLock`).
            let Some(instance) = tw_win32::acquire_instance(&data_dir().to_string_lossy()) else {
                cx.quit();
                return;
            };
            // 오류·진단 줄을 데이터 폴더의 debug.log에 남긴다 (기존 `logger.ts`)
            debug_log::install(&data_dir());
            // Store 업데이트 뒤 다시 켜기 예약은 이제 필요 없다.
            if tw_win32::is_packaged() {
                std::thread::spawn(tw_win32::cancel_store_restart);
            }
            cx.set_global(platform::Instance {
                lock: instance,
                quit: std::env::current_exe()
                    .ok()
                    .and_then(|exe| tw_win32::QuitSignal::listen(&exe)),
            });
            let restore_notice = data_backup::startup(&data_dir(), recording::now_ms());
            if let Some((text, _)) = &restore_notice {
                eprintln!("[복구] {text}");
            }
            cx.set_global(data_backup::DataBackup {
                data_dir: data_dir(),
                host: std::rc::Rc::new(data_backup::AppBackupHost),
                notice: restore_notice,
            });

            AppSettings::init(
                Box::new(tw_store::JsonSettingsFile::new(
                    data_dir().join("settings.json"),
                )),
                cx,
            );
            // 준비한 데이터 가져오기는 기록 엔진이 DB를 열기 전에 적용한다.
            let data = data_dir();
            if let Some(result) = import_flow::apply_pending(
                &data,
                &AppSettings::get(cx).hotkeys,
                recording::now_ms(),
            ) {
                match result {
                    Ok(applied) => {
                        if let Some(next) = applied.hotkeys {
                            AppSettings::update(cx, |s| s.hotkeys = next);
                        }
                    }
                    Err(e) => eprintln!("[가져오기] 적용하지 못했습니다: {e}"),
                }
            }
            let import_host = std::rc::Rc::new(import_host::Win32Import {
                data_dir: data.clone(),
            });
            cx.set_global(import_host::ImportHostHandle(import_host.clone()));
            // 처음 켰고 기존 TW-Overlay 기록이 있으면, 기록 엔진이 빈 DB를 만들기 전에 가져온다.
            let test_run = std::env::var_os("TWEAK_DATA_DIR").is_some();
            let sources = first_import::candidates(&data, &*import_host, test_run);
            if sources.is_empty() {
                boot(import_host, !test_run, cx);
                return;
            }
            let host = import_host.clone();
            if let Err(e) = first_import::open(sources, host, |cx| boot(import_host, true, cx), cx)
            {
                eprintln!("[가져오기] 창을 열지 못했습니다: {e:#}");
                cx.quit();
            }
        });
}

/// 설정을 읽고 가져오기를 끝낸 뒤 나머지를 켠다. `offered`면 기존 앱 기록을 가져올지 이미 정했다.
fn boot(import_host: std::rc::Rc<import_host::Win32Import>, offered: bool, cx: &mut gpui_kit::App) {
    let data = data_dir();
    let fresh = !data.join("app-data.db").exists();
    let mut features = FeatureRegistry::default();
    features::register_all(&mut features);
    cx.set_global(features);
    WindowRegistry::init(cx);
    GameModel::init(cx);
    device_settings::DeviceSettings::init(&data_dir(), cx);
    chat_log_status::auto_find_on_start(cx);
    settings_share::adopt_legacy_positions(cx);
    chat_fonts::ChatFontBook::init(&data_dir(), cx);
    commands::restore_click_through(cx);
    tool_store::init(&data_dir(), cx);
    web::init(cx);
    features::eta_ranking::init(&data_dir(), cx);
    eta_levels::start(cx);
    recording::init(&data_dir(), cx);
    gallery_board::init(true, cx);
    trade_board::init(true, cx);
    scam_board::init(true, cx);
    scam_ai::init(&data_dir(), cx);
    alert_sound::AlertSound::init(&data_dir(), cx);
    launcher_board::LauncherBoard::init(cx);
    internet_time::start(cx);
    wake::start(cx);
    cloud_sync::init(&data_dir(), cx);
    auto_start::init(cx);
    fast_ping::init(cx);
    app_behavior::init(cx);

    features::game_exit::init(cx);
    game_away::init(cx);
    analytics::install_crash_hook(&data_dir());
    analytics::init(
        std::rc::Rc::new(analytics::AppAnalyticsHost),
        &data_dir(),
        cx,
    );
    updater::Updater::init(
        std::rc::Rc::new(updater::AppUpdateHost {
            data_dir: data_dir(),
        }),
        cx,
    );
    // 기존처럼 업데이트를 확인한 뒤 앱에 들어간다. 프로필 데이터를 준비하지 못했으면 들어가지 않는다.
    let launch = Launch {
        data: data.clone(),
        offer_import: fresh && !offered,
        import_host,
    };
    let failed = recording::RecordingModel::global(cx)
        .read(cx)
        .unavailable
        .clone();
    match failed {
        Some(error) => startup_failure(error.to_string(), cx),
        None => updater::start(move |cx| launch_main_app(launch, cx), cx),
    }
}

/// 설정 파일을 그대로 읽지 못했으면 실행 창을 연 뒤 한 번 알린다 (기존 `config.consumeLoadWarning` 물음 창).
fn show_config_warning(cx: &mut gpui_kit::App) {
    use tw_store::device_config::ConfigSource;
    let device = match device_settings::DeviceSettings::source(cx) {
        Some(ConfigSource::Recovered {
            kept_as: Some(kept),
        }) => Some(format!(
            "이 PC 설정 파일이 손상되어 기본 설정으로 시작했습니다. 손상된 원본은 별도 파일({kept})로 보존했습니다."
        )),
        Some(ConfigSource::Recovered { kept_as: None }) => {
            Some("이 PC 설정 파일을 읽지 못해 기본 설정으로 시작했습니다.".to_string())
        }
        _ => None,
    };
    let app = app_settings::AppSettings::load_notice(cx).map(|t| format!("{t}."));
    let lines: Vec<String> = device.into_iter().chain(app).collect();
    if lines.is_empty() {
        return;
    }
    let dialog = confirm_window::Dialog {
        id: "config-warning-button",
        title: "일부 설정을 별도 보관했습니다",
        message: "일부 설정을 별도 보관했습니다".into(),
        detail: format!("{}\n앱은 계속 사용하셔도 됩니다.", lines.join("\n")),
        buttons: vec!["확인"],
        cancel: 0,
    };
    if let Err(e) = confirm_window::open(dialog, |_, _| {}, cx) {
        eprintln!("[설정] 경고 창을 열지 못했습니다: {e}");
    }
}

/// 앱에 들어갈 때 쓸 값
struct Launch {
    data: std::path::PathBuf,
    /// 처음 쓰는데 기존 앱 기록을 가져올지 아직 묻지 않았다
    offer_import: bool,
    import_host: std::rc::Rc<import_host::Win32Import>,
}

/// 앱에 들어간다 (기존 `launchMainApp`): 게임 감시·트레이·실행 창·시작 안내.
fn launch_main_app(launch: Launch, cx: &mut gpui_kit::App) {
    let Launch {
        data,
        offer_import,
        import_host,
    } = launch;
    // 단축키는 게임·TWeak 창이 앞에 올 때 등록한다 (첫 확인은 바로 한다).
    platform::start(
        Platform {
            tracker: GameTracker::new(Box::new(tw_win32::Win32GameLocator)),
            zorder: ZOrderController::new(Box::new(tw_win32::Win32ZOrder)),
            events: tw_win32::PlatformEvents::start(Vec::new()),
            applied_hotkeys: Vec::new(),
            focused: false,
            foreground_size: Default::default(),
            mode: Default::default(),
            active_mode: None,
            epoch: std::time::Instant::now(),
            displays: tw_win32::display_signature(),
            displays_pending: false,
            foreground_owner: None,
            recent: Default::default(),
            dock_interactive: false,
            chat_search: None,
            last_event: std::time::Instant::now(),
            show_requested: false,
        },
        cx,
    );
    if let Err(e) = Tray::init(cx) {
        eprintln!("[tray] 트레이 아이콘을 만들지 못했습니다: {e:#}");
    }

    let launcher = launcher_board::LauncherBoard::global(cx)
        .read(cx)
        .launcher_id();
    commands::execute(Command::OpenFeature(launcher), cx);
    show_config_warning(cx);
    missed_logs::schedule(cx);
    messenger_watch::start(cx);
    // 화면 대조용: `TWEAK_OPEN=기능,기능`으로 창을 바로 열고 `TWEAK_PROFILE=이름`으로 프로필을, `TWEAK_PAGE=쪽`으로 설정 쪽을 고른다 (개발 빌드만).
    #[cfg(debug_assertions)]
    if let Ok(ids) = std::env::var("TWEAK_OPEN") {
        let mut reselect = None;
        // `TWEAK_PROFILE=이름@서버`면 그 프로필이 없을 때 만든다 (대조용 시험 데이터).
        if let Ok(value) = std::env::var("TWEAK_PROFILE") {
            let (name, server) = match value.split_once('@') {
                Some((n, s)) => (n.to_string(), s.parse::<i64>().ok()),
                None => (value.clone(), None),
            };
            let mut id = recording::RecordingModel::global(cx)
                .read(cx)
                .profiles
                .iter()
                .find(|p| p.name == name)
                .map(|p| p.id.clone());
            if id.is_none()
                && let Some(server) = server
            {
                id = recording::with_engine(cx, |e| e.rec.service.create(&name, server, None))
                    .and_then(|r| r.ok())
                    .and_then(|r| r.profile_id);
            }
            if let Some(id) = id {
                recording::with_engine(cx, |e| e.rec.select(&id));
                reselect = Some(id);
            }
        }
        // `TWEAK_TRAY=x,y,키 키…`: 켜고 2초 뒤 그 자리에서 트레이 메뉴를 열고 키를 누른다.
        if let Ok(value) = std::env::var("TWEAK_TRAY") {
            let value: &'static str = Box::leak(value.into_boxed_str());
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(2))
                    .await;
                let parts: Vec<&str> = value.splitn(3, ',').collect();
                let number = |i: usize| parts.get(i).and_then(|v| v.parse().ok()).unwrap_or(0);
                let cursor = (number(0), number(1));
                let keys: Vec<_> = parts
                    .get(2)
                    .map_or("", |v| *v)
                    .split_whitespace()
                    .filter_map(|key| gpui_kit::Keystroke::parse(key).ok())
                    .collect();
                cx.update(|cx| {
                    let Some(menu) = tray::open_menu(cursor, cx) else {
                        return;
                    };
                    for key in keys {
                        let _ = menu.update(cx, |_, window, cx| {
                            window.draw(cx).clear(cx);
                            window.dispatch_keystroke(key, cx)
                        });
                    }
                });
            })
            .detach();
        }
        // `TWEAK_FLYOUT=분류`: 마우스를 올린 것처럼 분류 메뉴 창을 연다.
        if let Ok(name) = std::env::var("TWEAK_FLYOUT")
            && let Some(c) = tw_core::launcher::category(&name)
        {
            launcher_board::LauncherBoard::global(cx).update(cx, |b, _| b.open_flyout(c.id));
        }
        let open = move |cx: &mut gpui_kit::App| {
            for id in ids.split(',').map(str::trim).filter(|s| !s.is_empty()) {
                let id: &'static str = Box::leak(id.to_string().into_boxed_str());
                commands::run(Command::OpenFeature(feature::FeatureId(id)), cx);
            }
        };
        match reselect {
            // 게임이 켜져 있으면 세션을 알아챈 뒤 다시 고르라고 하므로, 잠시 뒤 한 번 더 고르고 창을 연다
            // (먼저 열면 프로필이 바뀌며 열어 둔 입력 칸이 닫힌다).
            Some(id) => cx
                .spawn(async move |cx| {
                    cx.background_executor()
                        .timer(std::time::Duration::from_secs(4))
                        .await;
                    cx.update(|cx| {
                        recording::with_engine(cx, |e| e.rec.select(&id));
                        open(cx);
                    });
                })
                .detach(),
            None => open(cx),
        }
        // `TWEAK_EFFECT=firework|jelly`: 게임 창을 알아챈 뒤 화면 효과를 띄운다.
        if let Ok(effect) = std::env::var("TWEAK_EFFECT") {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(6))
                    .await;
                cx.update(|cx| {
                    let kind = if effect == "jelly" {
                        tw_core::effects::EffectKind::JellyRain
                    } else {
                        tw_core::effects::EffectKind::Firework
                    };
                    effect_stage::trigger(kind, cx);
                });
            })
            .detach();
        }
        // `TWEAK_EDIT=hud|notification`: 게임 창을 알아챌 때를 기다렸다가 위치 편집 모드로 들어간다.
        if let Ok(edit) = std::env::var("TWEAK_EDIT") {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(6))
                    .await;
                cx.update(|cx| match edit.as_str() {
                    "hud" => hud_edit::HudBoard::global(cx).update(cx, |b, cx| b.start(cx)),
                    "notification" => {
                        notification_edit::EditBoard::global(cx).update(cx, |b, cx| b.start(cx))
                    }
                    _ => {}
                });
            })
            .detach();
        }
        // `TWEAK_GUIDE_TAB=번호`: 사용 가이드를 그 탭으로 연다.
        if let Some(tab) = std::env::var("TWEAK_GUIDE_TAB")
            .ok()
            .and_then(|t| t.parse::<usize>().ok())
        {
            features::docs::open_guide_tab(tab, cx);
        }
        if let Some(place) = std::env::var("TWEAK_PAGE")
            .ok()
            .and_then(|p| features::settings::pages::find(&p))
        {
            let _ = window_registry::WindowRegistry::open_with::<features::settings::SettingsView>(
                features::settings::ID,
                cx,
                |v, _, cx| v.select_page(place, cx),
            );
        }
        // `TWEAK_CLOUD=1`: 동기화 표시를 누른 것처럼 환경 설정의 Google 동기화로 연다.
        if std::env::var("TWEAK_CLOUD").is_ok() {
            features::settings::open_cloud_sync(cx);
        }
        // `TWEAK_DEMO=lumina-sample,equip-select`: 창을 연 뒤 그림이 나오는 상태로 바꾼다.
        if let Ok(demo) = std::env::var("TWEAK_DEMO") {
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(std::time::Duration::from_secs(6))
                    .await;
                cx.update(|cx| {
                    use window_registry::WindowRegistry as W;
                    for step in demo.split(',') {
                        let _ = match step.trim() {
                            "lumina-sample" => W::open_with::<features::lumina::LuminaView>(
                                features::lumina::ID,
                                cx,
                                |v, _, cx| v.load_sample(1, cx),
                            ),
                            "equip-select" => {
                                W::open_with::<features::equipment_dic::EquipmentDicView>(
                                    features::equipment_dic::ID,
                                    cx,
                                    |v, _, cx| v.select(0, cx),
                                )
                            }
                            "equip-compare" => {
                                W::open_with::<features::equipment_dic::EquipmentDicView>(
                                    features::equipment_dic::ID,
                                    cx,
                                    |v, _, cx| {
                                        v.select(0, cx);
                                        v.add_to_compare(cx);
                                        v.select(1, cx);
                                    },
                                )
                            }
                            // 저장 안 한 입력 물음을 띄운다 (물음 창 모양 확인용, 답은 버린다).
                            "exit-confirm" => {
                                let drafts =
                                    [("고정 메모", tw_core::exit_guard::DraftState::Dirty)];
                                match tw_core::exit_guard::question(
                                    &drafts,
                                    tw_core::exit_guard::Purpose::Quit,
                                ) {
                                    Some((q, _)) => confirm_window::open(
                                        confirm_window::Dialog {
                                            id: "demo-confirm",
                                            title: q.title,
                                            message: q.message,
                                            detail: q.detail,
                                            buttons: q.buttons.iter().map(|b| b.0).collect(),
                                            cancel: 0,
                                        },
                                        |_, _| {},
                                        cx,
                                    )
                                    .map(|_| ()),
                                    None => continue,
                                }
                            }
                            // 보스 토스트를 띄운다 (기록 프로필 고르기 모양 확인용).
                            "boss-toast" => {
                                alert_toast::show(
                                    tw_core::alert_toast::Request::boss("아칸", "14:30", 0, false),
                                    cx,
                                );
                                Ok(())
                            }
                            // 감지하는 버프를 모두 켠다 (버프 HUD 줄 수 확인용).
                            "buffs" => {
                                let test = recording::BuffCommand::Test(1_200_000);
                                recording::buff_command(test, cx).map_err(anyhow::Error::msg)
                            }
                            "path-overlay" => W::open_with::<features::hunting_path::EditorView>(
                                features::hunting_path::ID,
                                cx,
                                |v, window, cx| v.enter_overlay(window, cx),
                            ),
                            // 어비스 → 이클립스: 이클립스 칸이 한눈에 보이게 한다.
                            "evo-abyss" => W::open_with::<features::evolution::EvolutionView>(
                                features::evolution::ID,
                                cx,
                                |v, window, cx| v.set_from(3, window, cx),
                            ),
                            "evo-bottom" => W::open_with::<features::evolution::EvolutionView>(
                                features::evolution::ID,
                                cx,
                                |v, _, cx| {
                                    let max = v.main_scroll.max_offset();
                                    v.main_scroll
                                        .set_offset(gpui_kit::point(gpui_kit::px(0.), -max.y));
                                    cx.notify();
                                },
                            ),
                            _ => Ok(()),
                        };
                    }
                });
            })
            .detach();
        }
        return;
    }
    // 가져오기 결과를 아직 보지 않았거나, 기존 앱에서 "TWeak으로 옮기기"를 눌러 켰거나(`--import`),
    // 처음 쓰는데 기존 앱 데이터가 있으면 마법사를 연다.
    let unseen = import_flow::load_result(&data).is_some_and(|r| !r.seen);
    let wizard = unseen
        || ((offer_import || std::env::args().any(|a| a == "--import"))
            && import_host::ImportHost::sources(&*import_host)
                .iter()
                .any(|s| s.has_database));
    if wizard {
        commands::run(Command::OpenFeature(features::import_wizard::ID), cx);
    }
    // 처음이면 사용 가이드, 아니면 확인하지 않은 업데이트 안내 (마법사와 겹치면 다음에)
    features::docs::open_on_startup(wizard, cx);
    // 지난번에 브라우저 오버레이를 열어 둔 채 끝냈으면 다시 연다.
    features::browser_overlay::restore(cx);
}

/// 프로필 데이터 준비 실패 (기존 `handleProfileStartupFailure`): 앱에 들어가지 않고 끝낸다. 업데이트를 받을 수 있는
/// 설치본이면 끝내기 전에 새 버전을 확인할지 묻고, 확인하면 새 버전을 받아 설치하거나(없거나 실패하면) 끝낸다.
fn startup_failure(error: String, cx: &mut gpui_kit::App) {
    eprintln!("[BOOT] 프로필 준비 실패: {error}");
    let reason = format!("{error}\n\n원본과 backups 폴더는 보존됩니다.");
    let can_check = updater::can_check_after_startup_failure(cx);
    let dialog = if can_check {
        confirm_window::Dialog {
            id: "startup-failure-button",
            title: "프로필 데이터 준비 실패",
            message: "프로필 데이터를 준비하지 못해 앱을 시작할 수 없습니다.".into(),
            detail: format!(
                "{reason}\n\n이 문제를 고친 새 버전이 나왔을 수 있습니다. [새 버전 확인]을 누르면 업데이트를 확인해, \
                 새 버전이 있으면 받아서 설치한 뒤 다시 시작하고 없으면 앱을 종료합니다.\n\
                 새 버전으로도 계속 실패하면 저장 공간과 폴더 권한을 확인해 주세요."
            ),
            buttons: vec!["새 버전 확인", "종료"],
            cancel: 1,
        }
    } else {
        confirm_window::Dialog {
            id: "startup-failure-button",
            title: "프로필 데이터 준비 실패",
            message: "프로필 데이터를 준비하지 못해 앱을 시작할 수 없습니다.".into(),
            detail: format!("{reason} 앱을 종료한 뒤 저장 공간과 폴더 권한을 확인해 주세요."),
            buttons: vec!["확인"],
            cancel: 0,
        }
    };
    let answer = move |i: usize, cx: &mut gpui_kit::App| {
        if can_check && i == 0 {
            eprintln!("[BOOT] 프로필 준비 실패 뒤 새 버전을 확인합니다.");
            updater::check_after_startup_failure(
                |cx| {
                    eprintln!("[BOOT] 새 버전을 설치하지 않고 앱을 종료합니다.");
                    platform::quit(cx);
                },
                cx,
            );
        } else {
            platform::quit(cx);
        }
    };
    if let Err(e) = confirm_window::open(dialog, answer, cx) {
        eprintln!("[BOOT] 프로필 준비 실패 안내를 표시하지 못했습니다: {e:#}");
        platform::quit(cx);
    }
}
