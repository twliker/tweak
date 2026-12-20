//! 작업 표시줄 트레이 아이콘과 메뉴 (기존 `modules/tray.ts`).
//!
//! 메뉴는 사이드바·Dock과 같은 메뉴 표로 만든다(`tw_core::launcher::tray_layout`): 분류별 하위 메뉴, 시스템 메뉴,
//! 전체 창 숨기기(숨긴 동안은 "숨긴 창 복원")·환경 설정·앱 종료. 아직 옮기지 않은 메뉴는 흐리게(누를 수 없게) 보인다. 개발 빌드에서만
//! 개발 확인용 화면을 "TWeak 화면" 하위 메뉴에 둔다. 숨긴 메뉴가 바뀌면 메뉴를 다시 만든다(기존 `updateTrayMenu`).
//! 고를 때마다 [`Command`]로 바뀌어 pump가 실행한다. 트레이 아이콘은 메인(GPUI) 스레드에서 만들어야 그 스레드의
//! 메시지 루프로 메뉴 이벤트가 온다. 데스크톱 알림도 이 아이콘의 풍선 알림으로 띄운다.

use gpui_kit::*;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem, Submenu};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tw_core::launcher::{TrayEntry, tray_layout};

use crate::commands::Command;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{LauncherBoard, Target, menu_target};
use crate::notify::{self, DesktopNotifier};

pub const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");
/// tray-icon 0.27은 아이콘 번호(uID)를 1부터 매긴다. TWeak은 트레이 아이콘을 하나만 만든다.
const TRAY_UID: u32 = 1;
/// tray-icon 0.27이 아이콘 알림에 쓰는 메시지 번호(`WM_USER_TRAYICON`). 풍선 누름도 이 메시지로 온다.
const TRAY_CALLBACK_MSG: u32 = 6002;

pub struct Tray {
    _icon: TrayIcon,
    items: Vec<(MenuId, Command)>,
    /// 전체 창 숨기기·복원 (문구가 바뀐다)
    all_windows: Option<MenuItem>,
    /// 메뉴를 만들 때 숨긴 메뉴
    hidden: Vec<String>,
}

impl Global for Tray {}

struct TrayBalloon(isize);

impl DesktopNotifier for TrayBalloon {
    fn show(&self, title: &str, body: &str) -> Result<(), String> {
        tw_win32::tray_balloon(self.0, TRAY_UID, title, body)
    }
}

/// 메뉴 표로 만든 트레이 메뉴와, 메뉴 항목 → 명령 짝
struct BuiltMenu {
    menu: Menu,
    items: Vec<(MenuId, Command)>,
    all_windows: Option<MenuItem>,
}

fn build_menu(hidden: &[String], cx: &App) -> Result<BuiltMenu> {
    let menu = Menu::new();
    let mut items = Vec::new();
    let mut all_windows = None;
    for entry in tray_layout(hidden) {
        match entry {
            TrayEntry::Submenu(label, menus) => {
                let sub = Submenu::new(label, true);
                for m in menus {
                    let item = MenuItem::new(m.label, ready(m.action), None);
                    sub.append(&item)?;
                    items.push((item.id().clone(), Command::Menu(m.action)));
                }
                menu.append(&sub)?;
            }
            TrayEntry::Item(m) => {
                let item = MenuItem::new(m.label, ready(m.action), None);
                menu.append(&item)?;
                items.push((item.id().clone(), Command::Menu(m.action)));
            }
            TrayEntry::Separator => menu.append(&PredefinedMenuItem::separator())?,
            TrayEntry::ToggleAllHidden => {
                let label = cx
                    .try_global::<crate::all_windows::AllWindows>()
                    .map(|w| w.0.tray_label())
                    .unwrap_or("전체 창 숨기기");
                let item = MenuItem::new(label, true, None);
                menu.append(&item)?;
                items.push((item.id().clone(), Command::ToggleAllWindows));
                all_windows = Some(item);
            }
            TrayEntry::Settings => {
                let item = MenuItem::new("환경 설정", true, None);
                menu.append(&item)?;
                items.push((
                    item.id().clone(),
                    Command::OpenFeature(features::settings::ID),
                ));
            }
            TrayEntry::Quit => {
                // 개발 확인용 화면 목록은 개발 빌드에만 둔다(기존 트레이에는 없다).
                if cfg!(debug_assertions) {
                    let screens = Submenu::new("TWeak 화면", true);
                    for feature in cx.global::<FeatureRegistry>().iter() {
                        if !feature.show_in_dock() {
                            continue;
                        }
                        let item = MenuItem::new(format!("{} 열기", feature.title()), true, None);
                        screens.append(&item)?;
                        items.push((item.id().clone(), Command::OpenFeature(feature.id())));
                    }
                    menu.append(&screens)?;
                }
                let quit = MenuItem::new("앱 종료", true, None);
                menu.append(&quit)?;
                items.push((quit.id().clone(), Command::Quit));
            }
        }
    }

    Ok(BuiltMenu {
        menu,
        items,
        all_windows,
    })
}

impl Tray {
    pub fn init(cx: &mut App) -> Result<()> {
        let hidden = LauncherBoard::global(cx).read(cx).settings.hidden.clone();
        let BuiltMenu {
            menu,
            items,
            all_windows,
        } = build_menu(&hidden, cx)?;
        let icon = TrayIconBuilder::new()
            .with_tooltip("TWeak")
            .with_icon(load_icon()?)
            .with_menu(Box::new(menu))
            .build()?;
        notify::install(Box::new(TrayBalloon(icon.window_handle() as isize)), cx);
        if let Err(e) = tw_win32::watch_balloons(icon.window_handle() as isize, TRAY_CALLBACK_MSG) {
            eprintln!("[트레이] {e}");
        }
        cx.set_global(Tray {
            _icon: icon,
            items,
            all_windows,
            hidden,
        });
        // 기존 `updateTrayMenu`: 숨긴 메뉴가 바뀌면 트레이 메뉴도 바로 다시 만든다.
        let board = LauncherBoard::global(cx);
        cx.observe(&board, |board, cx| {
            let hidden = board.read(cx).settings.hidden.clone();
            Tray::rebuild(hidden, cx);
        })
        .detach();
        Ok(())
    }

    /// 숨긴 메뉴가 바뀌었으면 메뉴를 다시 만든다.
    fn rebuild(hidden: Vec<String>, cx: &mut App) {
        if cx.try_global::<Tray>().is_none_or(|t| t.hidden == hidden) {
            return;
        }
        match build_menu(&hidden, cx) {
            Ok(built) => cx.update_global::<Tray, _>(|tray, _| {
                tray._icon.set_menu(Some(Box::new(built.menu)));
                tray.items = built.items;
                tray.all_windows = built.all_windows;
                tray.hidden = hidden;
            }),
            Err(e) => eprintln!("[트레이] 메뉴 다시 만들기 실패: {e}"),
        }
    }

    /// 전체 창 숨기기 메뉴 문구를 지금 상태에 맞춘다.
    pub fn refresh(cx: &App) {
        let (Some(tray), Some(w)) = (
            cx.try_global::<Tray>(),
            cx.try_global::<crate::all_windows::AllWindows>(),
        ) else {
            return;
        };
        if let Some(item) = &tray.all_windows {
            item.set_text(w.0.tray_label());
        }
    }

    /// 풍선 알림을 누르거나 사라진 일을 처리한다.
    pub fn pump_balloons(cx: &mut App) {
        for event in tw_win32::take_balloon_events() {
            match event {
                tw_win32::BalloonEvent::Clicked => notify::clicked(cx),
                tw_win32::BalloonEvent::Closed => notify::closed(cx),
            }
        }
    }

    /// 꺼내지 않은 메뉴 선택·아이콘 사건이 있는지.
    pub fn pending() -> bool {
        !TrayIconEvent::receiver().is_empty() || !MenuEvent::receiver().is_empty()
    }

    /// 쌓인 메뉴 선택과 아이콘 두 번 클릭을 명령으로 바꿔 꺼낸다.
    pub fn drain_commands(cx: &App) -> Vec<Command> {
        let Some(tray) = cx.try_global::<Tray>() else {
            return Vec::new();
        };
        let double_clicks = TrayIconEvent::receiver()
            .try_iter()
            .filter(|e| matches!(e, TrayIconEvent::DoubleClick { .. }))
            .map(|_| Command::ShowApp);
        let mut commands: Vec<Command> = double_clicks.collect();
        commands.extend(MenuEvent::receiver().try_iter().filter_map(|event| {
            tray.items
                .iter()
                .find(|(id, _)| *id == event.id)
                .map(|(_, command)| *command)
        }));
        commands
    }
}

fn ready(action: tw_core::launcher::MenuAction) -> bool {
    menu_target(action) != Target::Pending
}

fn load_icon() -> Result<Icon> {
    let image = image::load_from_memory(ICON_PNG)?.into_rgba8();
    let (width, height) = image.dimensions();
    Ok(Icon::from_rgba(image.into_raw(), width, height)?)
}
