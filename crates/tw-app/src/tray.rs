//! 작업 표시줄 트레이 아이콘과 메뉴 (기존 `modules/tray.ts`).
//!
//! 메뉴는 사이드바·Dock과 같은 메뉴 표로 만든다(`tw_core::launcher::tray_layout`): 분류별 하위 메뉴, 시스템 메뉴,
//! 전체 창 숨기기(숨긴 동안은 "숨긴 창 복원")·환경 설정·앱 종료. 아직 옮기지 않은 메뉴는 흐리게(누를 수 없게) 보인다. 개발 빌드에서만
//! 개발 확인용 화면을 "TWeak 화면" 하위 메뉴에 둔다. 오른쪽 클릭할 때마다 지금 설정으로 만들어 [`tray_menu`]가 그린다.
//! 트레이 아이콘은 메인(GPUI) 스레드에서 만들어야 그 스레드의 메시지 루프로 누름 이벤트가 온다.
//! 데스크톱 알림도 이 아이콘의 풍선 알림으로 띄운다.

use gpui_kit::*;
use tray_icon::{
    Icon, MouseButton as TrayButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent,
};
use tw_core::launcher::{LauncherItem, Menu, TrayEntry, category, tray_layout};

use crate::commands::{self, Command};
use crate::feature::FeatureRegistry;
use crate::features;
use crate::features::launcher_view::item_look;
use crate::launcher_board::{LauncherBoard, Target, menu_target};
use crate::notify::{self, DesktopNotifier};
use crate::theme::tw;
use crate::tray_menu::{self, MenuIcon, Row};

pub const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");
/// tray-icon 0.27은 아이콘 번호(uID)를 1부터 매긴다. TWeak은 트레이 아이콘을 하나만 만든다.
const TRAY_UID: u32 = 1;
/// tray-icon 0.27이 아이콘 알림에 쓰는 메시지 번호(`WM_USER_TRAYICON`). 풍선 누름도 이 메시지로 온다.
const TRAY_CALLBACK_MSG: u32 = 6002;

pub struct Tray {
    _icon: TrayIcon,
}

impl Global for Tray {}

struct TrayBalloon(isize);

impl DesktopNotifier for TrayBalloon {
    fn show(&self, title: &str, body: &str) -> Result<(), String> {
        tw_win32::tray_balloon(self.0, TRAY_UID, title, body)
    }
}

/// 사이드바·Dock의 그 칸과 같은 아이콘·색 (켜짐·꺼짐에 따라 바뀌는 것도 같다)
fn icon_of(item: &LauncherItem, cx: &App) -> Option<MenuIcon> {
    let look = item_look(item, LauncherBoard::global(cx).read(cx), cx);
    Some(MenuIcon {
        name: look.icon.into(),
        image: look.image,
        color: look.color,
    })
}

fn menu_row(m: &'static Menu, cx: &App) -> Row {
    let item = if m.system {
        LauncherItem::System(m)
    } else {
        LauncherItem::Direct(m)
    };
    Row::Item {
        label: m.label.into(),
        icon: icon_of(&item, cx),
        command: Command::Menu(m.action),
        enabled: menu_target(m.action) != Target::Pending,
    }
}

/// 지금 설정과 창 상태로 만든 트레이 메뉴
fn menu_rows(cx: &App) -> Vec<Row> {
    let hidden = LauncherBoard::global(cx).read(cx).settings.hidden.clone();
    let mut rows = Vec::new();
    for entry in tray_layout(&hidden) {
        let row = match entry {
            TrayEntry::Submenu(label, menus) => Row::Submenu {
                label: label.into(),
                icon: menus
                    .first()
                    .and_then(|m| m.category.and_then(category))
                    .and_then(|category| {
                        let menus = menus.clone();
                        icon_of(&LauncherItem::Category { category, menus }, cx)
                    }),
                rows: menus.into_iter().map(|m| menu_row(m, cx)).collect(),
            },
            TrayEntry::Item(m) => menu_row(m, cx),
            TrayEntry::Separator => Row::Separator,
            TrayEntry::ToggleAllHidden => {
                let (label, hidden) = cx
                    .try_global::<crate::all_windows::AllWindows>()
                    .map_or(("전체 창 숨기기", false), |w| {
                        (w.0.tray_label(), w.0.is_hidden())
                    });
                Row::Item {
                    label: label.into(),
                    // 사이드바·Dock에 없는 메뉴라 아이콘을 따로 정한다.
                    icon: Some(MenuIcon {
                        name: if hidden { "eye" } else { "eye-off" }.into(),
                        image: None,
                        color: tw::SLATE_400,
                    }),
                    command: Command::ToggleAllWindows,
                    enabled: true,
                }
            }
            TrayEntry::Settings => Row::Item {
                label: "환경 설정".into(),
                icon: icon_of(&LauncherItem::Settings, cx),
                command: Command::OpenFeature(features::settings::ID),
                enabled: true,
            },
            TrayEntry::Quit => {
                // 개발 확인용 화면 목록은 개발 빌드에만 둔다(기존 트레이에는 없다).
                if cfg!(debug_assertions) {
                    let screens = cx
                        .global::<FeatureRegistry>()
                        .iter()
                        .filter(|f| f.show_in_dock())
                        .map(|f| Row::Item {
                            label: format!("{} 열기", f.title()).into(),
                            icon: None,
                            command: Command::OpenFeature(f.id()),
                            enabled: true,
                        })
                        .collect();
                    rows.push(Row::Submenu {
                        label: "TWeak 화면".into(),
                        icon: None,
                        rows: screens,
                    });
                }
                Row::Item {
                    label: "앱 종료".into(),
                    icon: icon_of(&LauncherItem::Quit, cx),
                    command: Command::Quit,
                    enabled: true,
                }
            }
        };
        rows.push(row);
    }
    rows
}

/// `cursor`(화면 물리 픽셀)에서 트레이 메뉴를 연다.
pub fn open_menu(cursor: (i32, i32), cx: &mut App) -> Option<AnyWindowHandle> {
    let rows = menu_rows(cx);
    tray_menu::open(cursor, rows, commands::run, cx)
        .inspect_err(|e| eprintln!("[트레이] 메뉴를 열지 못했습니다: {e:#}"))
        .ok()
}

impl Tray {
    pub fn init(cx: &mut App) -> Result<()> {
        let icon = TrayIconBuilder::new()
            .with_tooltip("TWeak")
            .with_icon(load_icon()?)
            .build()?;
        notify::install(Box::new(TrayBalloon(icon.window_handle() as isize)), cx);
        if let Err(e) = tw_win32::watch_balloons(icon.window_handle() as isize, TRAY_CALLBACK_MSG) {
            eprintln!("[트레이] {e}");
        }
        cx.set_global(Tray { _icon: icon });
        Ok(())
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

    /// 꺼내지 않은 아이콘 사건이 있는지.
    pub fn pending() -> bool {
        !TrayIconEvent::receiver().is_empty()
    }

    /// 쌓인 아이콘 사건을 처리한다: 오른쪽 클릭은 메뉴를 열고, 두 번 클릭은 명령으로 바꿔 돌려준다.
    pub fn drain_commands(cx: &mut App) -> Vec<Command> {
        if !cx.has_global::<Tray>() {
            return Vec::new();
        }
        let mut commands = Vec::new();
        for event in TrayIconEvent::receiver().try_iter() {
            match event {
                TrayIconEvent::DoubleClick {
                    button: TrayButton::Left,
                    ..
                } => commands.push(Command::ShowApp),
                TrayIconEvent::Click {
                    button: TrayButton::Right,
                    button_state: MouseButtonState::Up,
                    position,
                    ..
                } => {
                    open_menu((position.x as i32, position.y as i32), cx);
                }
                _ => {}
            }
        }
        commands
    }
}

fn load_icon() -> Result<Icon> {
    let image = image::load_from_memory(ICON_PNG)?.into_rgba8();
    let (width, height) = image.dimensions();
    Ok(Icon::from_rgba(image.into_raw(), width, height)?)
}
