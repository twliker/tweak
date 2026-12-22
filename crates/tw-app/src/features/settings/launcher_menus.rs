//! 환경 설정 › 런처 › 메뉴 표시 (기존 `renderer/settings/menu-management.ts`).
//!
//! 분류마다 메뉴를 두 줄로 늘어놓고 체크를 끄면 사이드바·Dock·트레이에서 숨긴다. 시스템 메뉴는 여기서 숨기지 않는다.

use crate::widgets::KeyClick as _;
use crate::window_look::LetterSpacing as _;
use gpui_kit::*;
use serde_json::json;
use tw_core::launcher::{CATEGORIES, MENUS};
use tw_store::launcher_settings::{HIDDEN_MENUS_KEY, launcher_settings};

use super::SettingsView;
use crate::device_settings::DeviceSettings;
use crate::features::launcher_view::{glyph, tw_color};
use crate::theme::{alpha, tw};
use crate::widgets::{card, check_mark, icon, note};

type Cx<'a> = Context<'a, SettingsView>;

fn hidden(cx: &App) -> Vec<String> {
    launcher_settings(&DeviceSettings::values(cx)).hidden
}

impl SettingsView {
    pub fn toggle_menu(&mut self, id: &str, cx: &mut Cx) {
        let mut list = hidden(cx);
        match list.iter().position(|h| h == id) {
            Some(i) => {
                list.remove(i);
            }
            None => list.push(id.to_string()),
        }
        if let Err(e) = DeviceSettings::set(cx, HIDDEN_MENUS_KEY, Some(json!(list))) {
            self.message = Some((e.into(), true));
        }
        cx.notify();
    }
}

pub fn contents(cx: &mut Cx) -> Div {
    let hidden = hidden(cx);
    let mut categories: Vec<_> = CATEGORIES.iter().collect();
    categories.sort_by_key(|c| c.tray_order);
    let mut body = card().gap(px(16.)).child(super::section_label(
        "list-checks",
        crate::theme::tw::PURPLE_400,
        "사이드바 메뉴 관리",
    ));
    for c in categories {
        let menus: Vec<_> = MENUS
            .iter()
            .filter(|m| m.category == Some(c.id) && !m.system)
            .collect();
        if menus.is_empty() {
            continue;
        }
        let color = tw_color(c.color);
        let cells: Vec<_> = menus
            .into_iter()
            .map(|m| {
                let on = !hidden.iter().any(|h| h == m.id);
                div()
                    .id(SharedString::from(format!("menu-visible-{}", m.id)))
                    .w(relative(0.5))
                    .flex()
                    .items_center()
                    .gap(px(12.))
                    .py(px(4.))
                    // 원본 `label.cursor-pointer`: 평소 화살표, 누르는 동안만 손가락
                    .cursor_pointer()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_400))
                    .hover(|s| s.text_color(rgb(tw::WHITE)))
                    .child(check_mark(on, 16., tw::PURPLE_600))
                    .child(glyph(m.icon, m.image, tw_color(m.color), 14.))
                    .child(m.label)
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_menu(m.id, cx)))
                    .test_support()
            })
            .collect();
        body = body.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .pb(px(4.))
                        .border_b_1()
                        .border_color(alpha(tw::WHITE, 0.05))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(color))
                        .child(icon(c.icon, 14., color))
                        .tracking_widest()
                        .child(c.settings_label.unwrap_or(c.label)),
                )
                .child(div().flex().flex_wrap().pl(px(4.)).children(cells)),
        );
    }
    body.child(note("* 체크 해제 시 사이드바에서 해당 메뉴가 숨겨집니다."))
}
