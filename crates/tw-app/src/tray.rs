//! 작업 표시줄 트레이 아이콘과 메뉴.
//!
//! 메뉴 항목은 등록된 기능 목록으로 만든다. 고를 때마다 [`Command`]로 바뀌어 pump가 실행한다.
//! 트레이 아이콘은 메인(GPUI) 스레드에서 만들어야 그 스레드의 메시지 루프로 메뉴 이벤트가 온다.

use gpui_kit::*;
use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, TrayIcon, TrayIconBuilder};

use crate::commands::Command;
use crate::feature::FeatureRegistry;

const ICON_PNG: &[u8] = include_bytes!("../assets/icon.png");

pub struct Tray {
    _icon: TrayIcon,
    items: Vec<(MenuId, Command)>,
}

impl Global for Tray {}

impl Tray {
    pub fn init(cx: &mut App) -> Result<()> {
        let menu = Menu::new();
        let mut items = Vec::new();
        for feature in cx.global::<FeatureRegistry>().iter() {
            let item = MenuItem::new(format!("{} 열기", feature.title()), true, None);
            menu.append(&item)?;
            items.push((item.id().clone(), Command::OpenFeature(feature.id())));
        }
        menu.append(&PredefinedMenuItem::separator())?;
        let quit = MenuItem::new("TWeak 종료", true, None);
        menu.append(&quit)?;
        items.push((quit.id().clone(), Command::Quit));

        let icon = TrayIconBuilder::new()
            .with_tooltip("TWeak")
            .with_icon(load_icon()?)
            .with_menu(Box::new(menu))
            .build()?;
        cx.set_global(Tray { _icon: icon, items });
        Ok(())
    }

    /// 쌓인 메뉴 선택을 명령으로 바꿔 꺼낸다.
    pub fn drain_commands(cx: &App) -> Vec<Command> {
        let Some(tray) = cx.try_global::<Tray>() else {
            return Vec::new();
        };
        MenuEvent::receiver()
            .try_iter()
            .filter_map(|event| {
                tray.items
                    .iter()
                    .find(|(id, _)| *id == event.id)
                    .map(|(_, command)| *command)
            })
            .collect()
    }
}

fn load_icon() -> Result<Icon> {
    let image = image::load_from_memory(ICON_PNG)?.into_rgba8();
    let (width, height) = image.dimensions();
    Ok(Icon::from_rgba(image.into_raw(), width, height)?)
}
