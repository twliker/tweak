//! 환경 설정 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;
use tw_core::HotkeyAction;
use tw_store::device_config::ConfigSource;

use super::pages::{Block, Card, HotkeyPage};
use super::schema::{self, Field, Kind, Scope, format_number};
use super::{DEFAULT_LOG_DIR, SettingsView};
use crate::app_settings::AppSettings;
use crate::device_settings::DeviceSettings;
use crate::game_model::GameModelHandle;
use crate::theme::{alpha, tw};
use crate::widgets::{
    NumberBox, RangeBar, Select, TipExt as _, button, card, heading, icon, note, switch,
};

type Cx<'a> = Context<'a, SettingsView>;

/// 이 칸 수까지는 막대로 고른다.
const BAR_STEPS: f64 = 40.;

/// 보라색 아이콘 상자 (`.win-icon-box`)
pub fn icon_box(name: &str) -> Div {
    div()
        .size(px(36.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(10.))
        .border_1()
        .border_color(alpha(tw::PURPLE_500, 0.22))
        .bg(alpha(tw::PURPLE_500, 0.1))
        .child(icon(name, 18., tw::PURPLE_500))
}

/// 본문 맨 위의 쪽 제목 (`.settings-page-header`)
fn page_header(view: &SettingsView, cx: &mut Cx) -> Div {
    let (group, page) = view.place;
    div()
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(14.))
        .px(px(18.))
        .py(px(16.))
        .rounded(px(24.))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .bg(linear_gradient(
            110.,
            linear_color_stop(alpha(tw::PURPLE_500, 0.12), 0.),
            linear_color_stop(alpha(tw::WHITE, 0.03), 0.7),
        ))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(icon_box(group.icon))
                .child(
                    div()
                        .flex_1()
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_300))
                                .child(group.label),
                        )
                        .child(
                            div()
                                .id("page-title")
                                .text_size(px(18.))
                                .font_weight(FontWeight::EXTRA_BOLD)
                                .text_color(rgb(tw::WHITE))
                                .child(page.label)
                                .test_support(),
                        ),
                )
                .when(view.page_fields().next().is_some(), |d| {
                    d.child(
                        button("reset-tab", "기본값으로", false)
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.reset_page(cx)))
                            .test_support(),
                    )
                }),
        )
        .children(profile_context(cx))
        .children(profile_notice(view).map(|notice| {
            div()
                .pt(px(10.))
                .border_t_1()
                .border_color(alpha(tw::WHITE, 0.08))
                .child(notice)
        }))
        .when_some(view.message.clone(), |d, (text, error)| {
            d.child(
                div()
                    .id("settings-message")
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(if error { tw::RED_400 } else { tw::EMERALD_400 }))
                    .child(text)
                    .test_support(),
            )
        })
}

/// 쪽의 조각 하나를 그린다.
fn block(
    view: &SettingsView,
    block: &Block,
    pulse: Option<f32>,
    cx: &mut Cx,
) -> Option<AnyElement> {
    let flash = block.section().is_some() && view.flash_section == block.section();
    // 기존 `highlightSettingsTarget`의 `.highlight-pulse-effect`
    let paint = |el: Div| crate::highlight::pulse_paint(el, pulse.filter(|_| flash));
    let card_block = match block {
        Block::Fields(section) => {
            // 조각이 하나뿐이고 제목이 쪽 제목과 같은 말이면 생략한다.
            let titled = view.place.1.blocks.len() > 1 || *section != view.place.1.label;
            let fields: Vec<_> = schema::fields(section)
                .map(|f| field_row(view, f, cx))
                .collect();
            return Some(
                paint(card().p(px(24.)).gap(px(10.)))
                    .when(titled, |d| d.child(super::section_title(section)))
                    .children(fields)
                    .into_any_element(),
            );
        }
        Block::Card(card) => card,
    };
    Some(match card_block {
        Card::LauncherMenus => super::launcher_menus::contents(cx).into_any_element(),
        Card::BrowserHome => browser_home(view, cx).into_any_element(),
        Card::QuickSlots => view.slots.clone().into_any_element(),
        Card::NotificationPosition => {
            super::notification_position::contents(paint(card()), cx).into_any_element()
        }
        Card::HudPosition => super::hud_position::contents(paint(card()), cx).into_any_element(),
        Card::TodaySummary => paint(card()).child(view.today.clone()).into_any_element(),
        Card::ChatLook(_) => view.chat_look.clone().into_any_element(),
        Card::ChatLists(_) => view.chat_lists.clone().into_any_element(),
        Card::LogFolder => paint(chat_log(view, cx)).into_any_element(),
        Card::SupplyPads => paint(supply_pads(view, cx)).into_any_element(),
        Card::HudComponents => paint(hud_components(view, cx)).into_any_element(),
        Card::GameGimmicks => paint(game_gimmicks(view, cx)).into_any_element(),
        Card::QuestPosition => paint(card())
            .child(view.quest_position.clone())
            .into_any_element(),
        Card::Shortcuts => shortcuts(cx).into_any_element(),
        Card::Loot => paint(card()).child(view.loot.clone()).into_any_element(),
        Card::Shout => paint(card()).child(view.shout.clone()).into_any_element(),
        Card::ExitMessage => exit_message(view).into_any_element(),
        Card::CustomSounds => super::sounds::custom_sounds_card(view, cx).into_any_element(),
        Card::Hotkeys(page) => hotkeys(view, *page, cx).into_any_element(),
        Card::Cloud => paint(div()).child(view.cloud.clone()).into_any_element(),
        Card::HistorySync => view.history_sync.clone().into_any_element(),
        Card::ImportOld => import_old(cx).into_any_element(),
        Card::Backup => backup_card(view, cx).into_any_element(),
        Card::Profiles => profiles(cx).into_any_element(),
        Card::Share => paint(card()).child(view.share.clone()).into_any_element(),
        Card::FastPing => view.fast_ping.clone().into_any_element(),
        Card::Version => version_card(cx).into_any_element(),
        Card::About => about(view, cx).into_any_element(),
        Card::Help => help(cx).into_any_element(),
    })
}

/// 채팅 쪽 끝의 "채팅 오버레이 설정 즉시 적용" (기존 `applyChatOverlaySettingsOnly`).
/// 채팅 설정은 바꾸는 즉시 채팅 창에 반영되므로, 누르면 채팅 창을 다시 그리고 적용됐다고 알린다.
fn chat_apply(cx: &mut Cx) -> impl IntoElement {
    // 기존: 폭 전체, indigo-600 .3 바탕·indigo-300 글·indigo-500 .3 테두리, 12px 900, 둥글기 12,
    // 새로고침 그림, `shadow-lg shadow-indigo-950/20`
    div().flex().child(
        div()
            .id("chat-apply")
            .w_full()
            .py(px(10.))
            .flex()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .rounded(px(12.))
            .bg(alpha(tw::INDIGO_600, 0.3))
            .border_1()
            .border_color(alpha(tw::INDIGO_500, 0.3))
            .hover(|s| {
                s.bg(alpha(tw::INDIGO_600, 0.5))
                    .border_color(alpha(tw::INDIGO_500, 0.5))
            })
            .shadow(crate::theme::tinted_shadow(
                crate::theme::Shadow::Lg,
                0x1e1b4b,
                0.2,
            ))
            .cursor_pointer()
            .text_size(px(12.))
            .font_weight(FontWeight::BLACK)
            .text_color(rgb(tw::INDIGO_300))
            .child(icon("refresh-cw", 16., tw::INDIGO_300))
            .child("채팅 오버레이 설정 즉시 적용")
            .key_click().on_click(cx.listener(|this, _, _, cx| {
                // 기존: 작성 중인 탭이 있으면 적용하지 않고 알린다.
                if this.chat_lists.read(cx).has_tab_draft(cx) {
                    this.message = Some((
                        "작성 중인 사용자 정의 탭이 있습니다. 이름과 채널을 확인한 뒤 먼저 “탭 추가”를 눌러 주세요. 작성 내용은 그대로 유지됩니다.".into(),
                        true,
                    ));
                    cx.notify();
                    return;
                }
                crate::chat_board::ChatBoard::global(cx).update(cx, |_, cx| cx.notify());
                this.message = Some(("오버레이에 즉시 적용되었습니다!".into(), false));
                cx.notify();
            }))
            .test_support(),
    )
}

pub fn render(view: &mut SettingsView, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let lit = view.flash.pulse(window);
    if !view.flash.active() {
        view.flash_section = None;
    }
    let page = view.place.1;
    if let Some(section) = view.pending_scroll.take()
        && let Some(i) = page
            .blocks
            .iter()
            .position(|b| b.section() == Some(section))
    {
        // 맨 위 조각이면 쪽 제목부터 보인다.
        view.scroll.scroll_to_item(if i == 0 { 0 } else { i + 1 });
    }
    let narrow = f32::from(window.viewport_size().width) <= super::nav::NARROW;
    let blocks: Vec<_> = page
        .blocks
        .iter()
        .filter_map(|b| block(view, b, lit, cx))
        .enumerate()
        .map(|(i, el)| {
            // 기존 `.sub-tab-content.active`: 쪽을 바꾸면 0.3초 동안 4px 아래에서 떠오르며 나타난다.
            div().flex_none().relative().child(el).with_animation(
                SharedString::from(format!("page-fade-{}-{i}", page.id)),
                Animation::new(std::time::Duration::from_millis(300)),
                |el, t| {
                    let e = 1. - (1. - t).powi(2);
                    el.opacity(e).top(px(4. * (1. - e)))
                },
            )
        })
        .collect();
    // TWeak 추가: 오른쪽 위 여백 띠로도 창을 끈다. 스크롤 영역 밖이라 내용·단추를 덮지 않고, 위 여백(40/좁으면 24)은 띠 + 남은 여백으로 같다.
    let strip = if narrow { 16. } else { 24. };
    let body = div()
        .id("settings-body")
        .track_scroll(&view.scroll)
        .scrollbar_for(&view.scroll, Tone::PANEL)
        .flex_1()
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(20.))
        .p(px(if narrow { 24. } else { 40. }))
        .pt(px(if narrow { 24. } else { 40. } - strip))
        .bg(alpha(0x0f121e, 0.98))
        .child(page_header(view, cx))
        .children(blocks)
        .when(page.id.starts_with("chat-"), |d| d.child(chat_apply(cx)));

    div()
        .id("settings")
        .track_focus(&view.focus)
        .on_key_down(
            cx.listener(|this, event: &KeyDownEvent, window, cx| this.on_key(event, window, cx)),
        )
        .size_full()
        .flex()
        .bg(rgb(crate::theme::PANEL))
        .text_color(crate::theme::text_primary())
        .child(super::nav::sidebar(view, window, cx))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .id("content-drag")
                        .window_control_area(WindowControlArea::Drag)
                        .flex_none()
                        .h(px(strip))
                        .bg(alpha(0x0f121e, 0.98)),
                )
                .child(body.h_auto().flex_1().min_h_0()),
        )
}

/// 프로필 설정 묶음이면 어느 프로필에 저장하는지.
/// 기존 `#settings-profile-context`: 프로필을 고른 동안 모든 쪽 머리에 보인다.
fn profile_context(cx: &App) -> Option<impl IntoElement> {
    let (name, server) = crate::widgets::active_profile_label(cx)?;
    Some(
        div()
            .id("settings-profile-context")
            .pt(px(10.))
            .border_t_1()
            .border_color(alpha(tw::WHITE, 0.08))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_200))
                    .child(format!("프로필 설정: {name} · {server}")),
            )
            .child(
                div()
                    .mt(px(4.))
                    .text_size(px(13.))
                    .text_color(rgb(tw::SLATE_400))
                    .child(
                        "프로필별 설정은 이 프로필에, 창 배치·음량 등 공통 설정은 모든 프로필에 적용합니다.",
                    ),
            )
            .test_support(),
    )
}

/// 프로필이 없거나 읽지 못해 프로필 설정을 바꿀 수 없을 때만 알린다.
fn profile_notice(view: &SettingsView) -> Option<impl IntoElement> {
    if !view.page_fields().any(|f| f.scope == Scope::Profile) {
        return None;
    }
    let (text, color) = match &view.profile {
        Ok(Some(_)) => return None,
        Ok(None) => (
            "프로필을 고른 뒤 바꿀 수 있습니다. 이 PC 설정은 바로 바꿀 수 있습니다.".into(),
            tw::AMBER_400,
        ),
        Err(e) => (format!("프로필 설정을 읽지 못했습니다: {e}"), tw::RED_400),
    };
    Some(
        div()
            .id("profile-notice")
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(10.))
            .py(px(7.))
            .rounded(px(8.))
            .bg(alpha(tw::WHITE, 0.04))
            .text_size(px(12.))
            .text_color(rgb(color))
            .child(icon("user-round", 14., color))
            .child(div().flex_1().min_w_0().child(text))
            .when(matches!(view.profile, Ok(None)), |d| {
                d.child(crate::widgets::choose_profile_button())
            })
            .test_support(),
    )
}

/// 기능별 상세 설정 (기존 `#sound-shortcuts-grid`)
fn shortcuts(cx: &mut Cx) -> Div {
    let mut grid = div().flex().flex_wrap().gap(px(10.));
    for s in &super::SHORTCUTS {
        let jump = s.jump;
        grid = grid.child(
            div()
                .id(SharedString::from(format!("shortcut-{}", s.key)))
                .group(SharedString::from(format!("shortcut-{}", s.key)))
                .w(px(220.))
                .p(px(12.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .rounded(px(12.))
                .bg(alpha(tw::WHITE, 0.05))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .cursor_pointer()
                .hover(|st| st.border_color(alpha(tw::VIOLET_500, 0.3)))
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.jump(jump, cx)))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .child(icon(s.icon, 14., s.color))
                                .group_hover(
                                    SharedString::from(format!("shortcut-{}", s.key)),
                                    |st| st.text_color(rgb(tw::WHITE)),
                                )
                                .child(s.title),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_500))
                                .child(s.detail),
                        ),
                )
                .child(
                    icon("chevron-right", 15., tw::SLATE_500)
                        .group_hover(SharedString::from(format!("shortcut-{}", s.key)), |st| {
                            st.text_color(rgb(tw::SLATE_300))
                        }),
                )
                .test_support(),
        );
    }
    card()
        .child(super::section_label(
            "link",
            tw::PURPLE_400,
            "기능별 상세 설정",
        ))
        .child(grid)
}

fn field_row(view: &SettingsView, f: &'static Field, cx: &mut Cx) -> Div {
    let values = view.values_for(f.scope, cx);
    let enabled = values.is_some();
    let values = values.unwrap_or_default();
    let key = f.key;
    let control: AnyElement = match f.kind {
        Kind::Toggle { .. } => {
            let mut s = switch(
                SharedString::from(format!("toggle-{key}")),
                f.is_on(&values),
                enabled,
            );
            if enabled {
                s = s
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle(key, cx)));
            }
            s.test_support().into_any_element()
        }
        Kind::Number {
            min,
            max,
            step,
            unit,
            ..
        } => {
            let current = f.current(&values);
            let now = current.as_f64().unwrap_or(min);
            let view = cx.entity();
            let commit = move |v: f64, _: &mut Window, cx: &mut App| {
                view.update(cx, |this, cx| this.set_number(key, v, cx));
            };
            // 칸 수가 적은 값은 막대로, 넓은 값은 직접 적는 칸으로 (원본의 range·number와 같다)
            let editor = if (max - min) / step <= BAR_STEPS {
                let step = if key.contains("olume") { 1. } else { step };
                RangeBar::new(
                    SharedString::from(format!("range-{key}")),
                    now,
                    (min, max, step),
                    commit,
                )
                .text(move |v| format_number(&serde_json::json!(v), unit))
                .disabled(!enabled)
                .into_any_element()
            } else {
                NumberBox::new(key, now, (min, max, step), commit)
                    .unit(unit)
                    .disabled(!enabled)
                    .into_any_element()
            };
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(editor)
                .when(key.starts_with("volume") || key.ends_with("Volume"), |d| {
                    let muted = current.as_f64() == Some(0.);
                    // 기존 `updateMuteButtonState`: 음소거면 빨강 글자·테두리 + "음소거 해제"
                    let mut b = div()
                        .id(SharedString::from(format!("mute-{key}")))
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(4.))
                        .px(px(8.))
                        .py(px(4.))
                        .rounded(px(4.))
                        .bg(alpha(tw::WHITE, 0.05))
                        .border_1()
                        .border_color(if muted {
                            alpha(tw::RED_500, 0.3)
                        } else {
                            alpha(tw::WHITE, 0.1)
                        })
                        .cursor_pointer()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(if muted { tw::RED_400 } else { tw::SLATE_400 }))
                        .hover(|s| s.text_color(rgb(tw::WHITE)))
                        .child(
                            svg()
                                .path(crate::icons::icon_path(if muted {
                                    "volume-x"
                                } else {
                                    "volume-2"
                                }))
                                .size(px(14.))
                                .text_color(rgb(if muted { tw::RED_400 } else { tw::SLATE_400 }))
                                .group_hover(SharedString::from(format!("mute-{key}")), |s| {
                                    s.text_color(rgb(tw::WHITE))
                                }),
                        )
                        .group(SharedString::from(format!("mute-{key}")))
                        .child(if muted {
                            "음소거 해제"
                        } else {
                            "음소거"
                        });
                    if enabled {
                        b = b
                            .key_click()
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_mute(key, cx)));
                    }
                    d.child(b.test_support())
                })
                .into_any_element()
        }
        Kind::Radio { options, .. } => {
            let current = f.current(&values);
            // 실행 창 배치 아래에는 기존처럼 독 단축키를 알린다.
            let dock_note = (key == "sidebarPosition").then(|| {
                let chord = AppSettings::try_get(cx)
                    .and_then(|s| {
                        s.hotkeys
                            .iter()
                            .find(|(a, _)| *a == HotkeyAction::ToggleDock)
                            .map(|(_, c)| c.to_string())
                    })
                    .unwrap_or_else(|| "미지정".into());
                note(format!("* 독 배치 단축키: {chord}로 보이기/숨기기 토글"))
            });
            return div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(div().flex().flex_wrap().children(options.iter().map(
                    |(value, label, detail)| {
                        let (value, on) = (*value, current.as_str() == Some(*value));
                        radio(
                            SharedString::from(format!("choice-{key}-{value}")),
                            label,
                            detail,
                            on,
                        )
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.choose(key, value, cx)))
                        .test_support()
                    },
                )))
                .children(dock_note);
        }
        Kind::Choice { options, .. } => {
            let current = f.current(&values);
            let mut select = Select::new(SharedString::from(format!("select-{key}")))
                .width(240.)
                .disabled(!enabled);
            for (value, label) in options {
                let value: &'static str = value;
                select = select.option(
                    SharedString::from(format!("choice-{key}-{value}")),
                    *label,
                    current.as_str() == Some(value),
                    cx.listener(move |this, _, _, cx| this.choose(key, value, cx)),
                );
            }
            select.into_any_element()
        }
        Kind::NumberChoice { options, .. } => {
            let current = f.current(&values).as_i64();
            let mut select = Select::new(SharedString::from(format!("select-{key}")))
                .width(240.)
                .disabled(!enabled);
            // 목록에 없는 값(기존 앱에서 직접 적은 일수)은 따로 보인다.
            if let Some(v) = current.filter(|v| !options.iter().any(|(k, _)| k == v)) {
                select = select.option(
                    SharedString::from(format!("choice-{key}-{v}")),
                    format!("{v}일 (가져온 값)"),
                    true,
                    |_, _, _| {},
                );
            }
            for (value, label) in options {
                let value: i64 = *value;
                select = select.option(
                    SharedString::from(format!("choice-{key}-{value}")),
                    *label,
                    current == Some(value),
                    cx.listener(move |this, _, _, cx| this.choose_number(key, value, cx)),
                );
            }
            select.into_any_element()
        }
        Kind::Sound { .. } => sound_control(f, &values, enabled, cx).into_any_element(),
    };
    // 켜고 끄는 항목은 테두리 있는 줄로, 켜면 보랏빛이 돈다 (`.settings-primary-options > label`).
    let boxed = matches!(f.kind, Kind::Toggle { .. });
    let lit = boxed && f.is_on(&values);
    let text = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .min_w_0()
        .flex_1()
        .child(
            div()
                .text_size(px(13.))
                .flex()
                .items_center()
                .gap(px(8.))
                .when(boxed, |d| {
                    d.text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::WHITE))
                })
                .children(schema::icon(key).map(|name| icon(name, 16., tw::PURPLE_500)))
                // 기존 `<label class="group">` 안 글자: 줄에 올리면 흰색
                .child(
                    div()
                        .group_hover(SharedString::from(format!("row-{key}")), |s| {
                            s.text_color(rgb(tw::WHITE))
                        })
                        .child(f.label),
                ),
        )
        .when(!f.help.is_empty(), |d| d.child(note(f.help)))
        .when(
            f.scope == Scope::Device && view.page_has_both_scopes(),
            |d| d.child(note("이 PC에만 적용")),
        )
        .children(
            (key == "autoLaunch")
                .then(|| auto_start_notice(cx))
                .flatten(),
        );
    div()
        .group(SharedString::from(format!("row-{key}")))
        .flex_shrink_0()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(14.))
        .when(boxed, |d| {
            d.hover(|s| s.border_color(alpha(tw::PURPLE_500, 0.3)))
                .min_h(px(60.))
                .py(px(12.))
                .rounded(px(12.))
                .border_1()
                .border_color(if lit {
                    alpha(tw::PURPLE_500, 0.22)
                } else {
                    alpha(tw::WHITE, 0.08)
                })
                .bg(if lit {
                    alpha(tw::PURPLE_500, 0.07)
                } else {
                    alpha(tw::WHITE, 0.03)
                })
        })
        .child(text)
        .child(control)
}

/// Windows 시작 앱 상태가 고른 값과 다르거나 적용하지 못했을 때 (기존 "Windows 자동 실행" 안내 창)
fn auto_start_notice(cx: &mut Cx) -> Option<Div> {
    let n = crate::auto_start::notice(cx)?;
    Some(
        div()
            .mt(px(6.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .child(
                crate::widgets::ui::notice(
                    "auto-start-notice",
                    format!("{} {}", n.message, n.detail),
                    tw::AMBER_400,
                )
                .test_support(),
            )
            .child(
                div()
                    .flex()
                    .gap(px(6.))
                    .when(n.open_settings, |d| {
                        d.child(
                            crate::widgets::ui::button(
                                "auto-start-settings",
                                Some("external-link"),
                                "시작 앱 설정 열기",
                                true,
                                true,
                            )
                            .key_click()
                            .on_click(|_, _, cx| {
                                crate::auto_start::open_startup_settings();
                                crate::auto_start::dismiss(cx);
                            })
                            .test_support(),
                        )
                    })
                    .child(
                        crate::widgets::ui::button("auto-start-dismiss", None, "닫기", true, true)
                            .key_click()
                            .on_click(|_, _, cx| crate::auto_start::dismiss(cx))
                            .test_support(),
                    ),
            ),
    )
}

/// 설명이 붙은 동그란 고르기 한 칸
fn radio(id: SharedString, label: &'static str, detail: &'static str, on: bool) -> Stateful<Div> {
    let group = id.clone();
    div()
        .id(id)
        .group(group.clone())
        .w(relative(0.5))
        .flex()
        .items_center()
        .gap(px(12.))
        .py(px(10.))
        // 원본 `label.cursor-pointer`: 평소 화살표, 누르는 동안만 손가락
        .cursor_pointer()
        .child(
            div()
                .size(px(20.))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border_2()
                .border_color(rgb(if on { tw::PURPLE_600 } else { tw::SLATE_500 }))
                .when(on, |d| {
                    d.child(div().size(px(10.)).rounded_full().bg(rgb(tw::PURPLE_600)))
                }),
        )
        .child(
            div()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .group_hover(group, |s| s.text_color(rgb(tw::WHITE)))
                        .child(label),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_500))
                        .child(detail),
                ),
        )
}

/// 알림음 고르기 칸과 미리듣기.
fn sound_control(
    f: &'static Field,
    values: &serde_json::Map<String, serde_json::Value>,
    enabled: bool,
    cx: &mut Cx,
) -> Div {
    use crate::features::word_alarm::{sound_list, sound_name};
    use tw_core::mechanic_alert::NO_SOUND;
    const NONE_LABEL: &str = "사용 안 함 (소리 없음)";
    let key = f.key;
    let current = f.current(values);
    let current = current.as_str().unwrap_or_default().to_string();
    let list = sound_list(&crate::device_settings::DeviceSettings::values(cx));
    let name = if current == NO_SOUND {
        NONE_LABEL.to_string()
    } else {
        sound_name(&list, &current)
    };
    // 기존 `px-3 py-1.5 bg-slate-800 hover:bg-slate-700 text-slate-300 font-bold rounded-lg text-xs`
    let mut preview = div()
        .id(SharedString::from(format!("preview-{key}")))
        .flex_none()
        .px(px(12.))
        .py(px(6.))
        .rounded(px(8.))
        .bg(rgb(tw::SLATE_800))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(tw::SLATE_700)))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_300))
        .child("▶ 미리듣기");
    if enabled {
        preview = preview
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.preview_sound(key, cx)));
    }
    let options = std::iter::once((NO_SOUND.to_string(), NONE_LABEL.to_string()))
        .chain(list.into_iter().map(|s| (s.file, s.name)));
    let mut select = Select::new(SharedString::from(format!("sound-{key}")))
        .width(200.)
        .placeholder(name)
        .disabled(!enabled);
    for (i, (file, label)) in options.enumerate() {
        let on = file == current;
        select = select.option(
            SharedString::from(format!("sound-{key}-{i}")),
            label,
            on,
            cx.listener(move |this, _, _, cx| this.choose_sound(key, &file, cx)),
        );
    }
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .child(select)
        .child(preview.when(!enabled, |d| d.opacity(0.4)).test_support())
}

/// 에토스 화살표 미리보기 (기존 "화면 미리보기")
/// 오버레이 HUD 컴포넌트 목록 (기존): 위젯마다 설명과 "단축키"·"상세 설정" 바로가기, 끝에 발굴지 현황 HUD 켜기.
fn hud_components(view: &SettingsView, cx: &mut Cx) -> Div {
    #[derive(Clone, Copy)]
    enum Detail {
        None,
        Page(&'static str),
        Jump(super::Jump),
        Open(crate::feature::FeatureId),
    }
    let items: [(&str, &str, &str, u32, &'static str, Detail); 5] = [
        (
            "timer",
            "스톱워치 타이머 HUD",
            "클리어 타임 측정 (단축키: Ctrl+Shift+S)",
            tw::INDIGO_400,
            "shortcut-tools",
            Detail::None,
        ),
        (
            "notebook-tabs",
            "오늘의 요약 HUD",
            "일일 획득 SEED/ELSO/아이템/숙제 현황",
            0x2dd4bf,
            "shortcut-hud",
            Detail::Page("today-summary"),
        ),
        (
            "trending-up",
            "실시간 경험치(XP) HUD",
            "HUD 표시·위치와 경험의 정수 알림을 이 기능 창에서 관리",
            tw::EMERALD_400,
            "shortcut-tools",
            Detail::Jump(super::Jump::XpHud),
        ),
        (
            "gem",
            "어밴던로드 위젯",
            "지역별 횟수, 실시간 마정석 수익 HUD",
            tw::AMBER_400,
            "shortcut-hud",
            Detail::Open(crate::features::magic_stone::ID),
        ),
        (
            "flask-conical",
            "지능형 버프 HUD",
            "도핑 버프 잔여 시간 원형 링 모니터링",
            tw::PURPLE_400,
            "shortcut-hud",
            Detail::Jump(super::Jump::BuffTimer),
        ),
    ];
    let digsite = schema::FIELDS
        .iter()
        .find(|f| f.key == "digsiteHudEnabled")
        .expect("발굴지 항목");
    // 기존 `grid grid-cols-1 md:grid-cols-2 gap-3`
    let mut list = div().grid().grid_cols(2).gap(px(12.));
    // "상세 설정" 단추 색 (`bg-…-600/20 hover:bg-…-600/30 text-…-300 border-…-500/30`)
    let detail_look = |glyph: &str| match glyph {
        "notebook-tabs" => (0x0d9488, 0x14b8a6, 0x5eead4),
        "trending-up" => (0x059669, 0x10b981, 0x6ee7b7),
        "gem" => (0xd97706, 0xf59e0b, 0xfcd34d),
        _ => (tw::PURPLE_600, tw::PURPLE_500, tw::PURPLE_300),
    };
    for (i, (glyph, title, detail, color, shortcut_page, more)) in items.into_iter().enumerate() {
        let (dbg, dborder, dtext) = detail_look(glyph);
        list = list.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(12.))
                .p(px(16.))
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.2))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_200))
                                .child(icon(glyph, 16., color).flex_none())
                                .child(title),
                        )
                        .child(
                            div()
                                .mt(px(2.))
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_500))
                                .child(detail),
                        ),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .flex_none()
                        .gap(px(6.))
                        .child(
                            hud_button(
                                ("hud-item-shortcut", i),
                                "단축키",
                                (tw::WHITE, 0.05, 0.1),
                                tw::WHITE,
                                0.05,
                                tw::SLATE_300,
                            )
                            .key_click()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if let Some(place) = super::pages::find(shortcut_page) {
                                    this.select_page(place, cx);
                                }
                            }))
                            .test_support(),
                        )
                        .when(!matches!(more, Detail::None), |d| {
                            d.child(
                                hud_button(
                                    ("hud-item-detail", i),
                                    "상세 설정",
                                    (dbg, 0.2, 0.3),
                                    dborder,
                                    0.3,
                                    dtext,
                                )
                                .key_click()
                                .on_click(cx.listener(move |this, _, _, cx| match more {
                                    Detail::None => {}
                                    Detail::Page(id) => {
                                        if let Some(place) = super::pages::find(id) {
                                            this.select_page(place, cx);
                                        }
                                    }
                                    Detail::Jump(j) => this.jump(j, cx),
                                    Detail::Open(id) => this.open_feature(id, cx),
                                }))
                                .test_support(),
                            )
                        }),
                ),
        );
    }
    card()
        .p(px(24.))
        .gap(px(10.))
        .child(super::section_label(
            "layout-grid",
            tw::PURPLE_400,
            super::HUD_LIST_SECTION,
        ))
        .child(list)
        .child(field_row(view, digsite, cx))
}

/// 보급품 발판 안내 (기존 `data-ui-accent="homework"` 카드): 켜기와 발판 순서 예시.
fn supply_pads(view: &SettingsView, cx: &mut Cx) -> Div {
    let field = schema::FIELDS
        .iter()
        .find(|f| f.key == "supplyHelperEnabled")
        .expect("보급품 항목");
    let pad = |name: &'static str, label: &'static str| {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(4.))
            .children(
                crate::assets::asset_file(&format!("img/supply-pads/{name}.png"))
                    .map(|p| img(p).w(px(68.)).h(px(44.)).aspect_ratio(68. / 44.)),
            )
            .child(label)
    };
    let arrow = || div().text_color(rgb(tw::SLATE_400)).child("→");
    card()
        .p(px(24.))
        .gap(px(10.))
        .child(heading(super::game_alarms::SUPPLY_SECTION))
        .child(field_row(view, field, cx))
        .child(
            // 기존 `.ui-preview`(16 여백, 흰 .08 테두리, 검은 .4 바탕, slate-300 글)와
            // `.ui-preview-label`(12px slate-400, 아래 12), 줄은 `justify-center gap-3 text-sm`
            div()
                .p(px(16.))
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.4))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.08))
                .text_color(rgb(tw::SLATE_300))
                .child(
                    div()
                        .mb(px(12.))
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .child("발판 순서 예시"),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .justify_center()
                        .gap(px(12.))
                        .text_size(px(14.))
                        .child(pad("blue", "파랑"))
                        .child(arrow())
                        .child(pad("yellow", "노랑"))
                        .child(arrow())
                        .child(pad("red", "빨강")),
                ),
        )
        .child(note(
            "입장 안내 후 암호가 나오면 게임 화면에 10초간 표시합니다. 성공·실패하면 바로 사라집니다. 다른 기믹과 같은 게임 진행 알림 위치를 사용합니다.",
        ))
        // 기존 `.ui-actions`: "발판 안내 저장"(`.ui-button-primary`)과 옆 `.ui-status`
        .child(
            div()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(12.))
                .child(
                    crate::widgets::ui::primary_button(
                        "supply-save",
                        Some("save"),
                        "발판 안내 저장",
                        false,
                        true,
                    )
                    .key_click().on_click(cx.listener(|this, _, _, cx| this.save_supply(cx)))
                    .test_support(),
                )
                .children(view.supply_saved.map(|ok| {
                    div()
                        .id("supply-status")
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .child(if ok {
                            "저장했습니다."
                        } else {
                            "저장하지 못했습니다."
                        })
                        .test_support()
                })),
        )
}

/// 인게임 기믹 및 시스템 알림: 묶음을 눌러 접고 펼친다 (기존 `<details>`).
fn game_gimmicks(view: &SettingsView, cx: &mut Cx) -> Div {
    let mut c = card()
        .p(px(24.))
        .gap(px(12.))
        .child(heading(super::game_alarms::GIMMICK_SECTION));
    for (i, (name, detail, keys)) in super::game_alarms::GROUPS.iter().enumerate() {
        // 기존: 보스 기믹·콘텐츠 알림만 `<details>`(눌러서 접기/펼치기), 기타 묶음은 늘 펼친 칸
        let foldable = i < 2;
        let open = !foldable || !view.collapsed.contains(name);
        let name: &'static str = name;
        let rows: Vec<Div> = keys
            .iter()
            .filter_map(|k| schema::FIELDS.iter().find(|f| f.key == *k))
            .map(|f| field_row(view, f, cx))
            .collect();
        c = c.child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .rounded(px(12.))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .bg(alpha(tw::BLACK, 0.15))
                .p(px(12.))
                .child(
                    div()
                        .id(("gimmick-group", i))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(name)
                        .when(foldable, |d| {
                            d.cursor_pointer()
                                .child(icon(
                                    if open {
                                        "chevron-down"
                                    } else {
                                        "chevron-right"
                                    },
                                    16.,
                                    tw::SLATE_400,
                                ))
                                .key_click()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if !this.collapsed.remove(name) {
                                        this.collapsed.insert(name);
                                    }
                                    cx.notify();
                                }))
                                .tip("눌러서 접기/펼치기")
                        })
                        .test_support(),
                )
                .when(open && !detail.is_empty(), |d| d.child(note(*detail)))
                .when(open, |d| d.children(rows))
                .when(open && i == 0, |d| {
                    d.child(
                        div().flex().child(
                            // 기존 `#btn-ethos-visual-preview`: indigo-600 바탕 흰 글, 12px 700,
                            // 둥글기 8, 눈 그림, `shadow-md shadow-indigo-500/20`
                            div()
                                .id("preview-ethos")
                                .px(px(12.))
                                .py(px(6.))
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .rounded(px(8.))
                                .bg(rgb(tw::INDIGO_600))
                                .hover(|s| s.bg(rgb(tw::INDIGO_500)))
                                .shadow(crate::theme::tinted_shadow(
                                    crate::theme::Shadow::Md,
                                    tw::INDIGO_500,
                                    0.2,
                                ))
                                .cursor_pointer()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::WHITE))
                                .child(icon("eye", 14., tw::WHITE))
                                .child("화면 미리보기")
                                .key_click()
                                .on_click(cx.listener(|_, _, _, cx| {
                                    crate::mechanic_alert::preview_ethos(cx)
                                }))
                                .test_support(),
                        ),
                    )
                }),
        );
    }
    c
}

impl SettingsView {
    fn page_has_both_scopes(&self) -> bool {
        let mut fields = self.page_fields();
        let first = fields.next().map(|f| f.scope);
        fields.any(|f| Some(f.scope) != first)
    }
}

fn exit_message(view: &SettingsView) -> Div {
    card()
        .child(heading("게임 종료 안내 문구"))
        .child(note(
            "메시지는 선택 사항입니다. 비워 두면 기본 안내가 표시됩니다.",
        ))
        .child(Input::new(&view.exit_message).no_menu())
}

/// 기존 "브라우저 기본 설정": 기본 웹사이트(Home URL)와 오버레이 너비·높이.
fn browser_home(view: &SettingsView, cx: &mut Cx) -> Div {
    let fields: Vec<_> = schema::fields(super::BROWSER_SECTION)
        .map(|f| field_row(view, f, cx))
        .collect();
    card()
        .p(px(24.))
        .gap(px(10.))
        .child(heading(super::BROWSER_SECTION))
        .child(super::section_label(
            "house",
            tw::PURPLE_400,
            "기본 웹사이트 (Home URL)",
        ))
        .child(Input::new(&view.home_url).no_menu())
        .children(fields)
}

/// 채팅 로그 › 연결 (기존 "채팅 로그 폴더 경로" 카드와 "채팅 로그가 작동하지 않나요?" 안내).
fn chat_log(view: &SettingsView, cx: &mut Cx) -> Div {
    let saved = DeviceSettings::values(cx)
        .get("chatLogPath")
        .and_then(Value::as_str)
        .map(|s| s.trim().to_string())
        .unwrap_or_default();
    // 칸이 비면 TWeak이 읽는 기본 위치를 확인한다.
    let typed = view.log_path.read(cx).value().trim().to_string();
    let target = if typed.is_empty() {
        DEFAULT_LOG_DIR.to_string()
    } else {
        typed.clone()
    };
    let status = {
        let mut cache = view.log_status.borrow_mut();
        match cache.as_ref() {
            Some((path, status)) if *path == target => status.clone(),
            _ => {
                let status = super::log_status(&target, typed == saved);
                *cache = Some((target.clone(), status.clone()));
                status
            }
        }
    };
    let (fg, tone) = match status.tone {
        super::LogTone::Ok => (tw::EMERALD_300, tw::EMERALD_500),
        super::LogTone::Warn => (tw::AMBER_300, tw::AMBER_500),
        super::LogTone::Error => (tw::RED_300, tw::RED_500),
    };
    let button_row = div()
        .flex()
        .flex_wrap()
        .gap(px(8.))
        .child(
            log_button(
                "log-find-running",
                "folder-search",
                "실행 중인 게임에서 찾기",
                false,
            )
            .key_click()
            .on_click(cx.listener(|this, _, window, cx| this.find_running_game_log(window, cx)))
            .test_support(),
        )
        .child(
            log_button("log-pick-folder", "folder-open", "폴더 선택", false)
                .key_click()
                .on_click(cx.listener(|this, _, window, cx| this.pick_log_folder(window, cx)))
                .test_support(),
        )
        .child(
            log_button("log-start", "play", "인식 시작", true)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.start_log_watch(cx)))
                .test_support(),
        )
        .child(
            log_button("log-path-default", "rotate-ccw", "기본 위치로", false)
                .key_click()
                .on_click(cx.listener(|this, _, window, cx| this.default_log_path(window, cx)))
                .test_support(),
        );
    let folder = card()
        .child(super::section_label(
            "folder-search",
            tw::INDIGO_400,
            "채팅 로그 폴더 경로",
        ))
        .child(Input::new(&view.log_path).no_menu())
        .child(button_row)
        .child(note(
            "* 테일즈위버가 설치된 폴더 내의 ChatLog 폴더를 선택해주세요.",
        ))
        .when_some(view.log_find.clone(), |d, text| {
            d.child(div().id("log-find-result").child(note(text.to_string())))
        })
        .child(
            div()
                .id("log-status")
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(12.))
                .bg(alpha(tone, 0.1))
                .border_1()
                .border_color(alpha(tone, 0.3))
                .text_size(px(12.))
                .text_color(rgb(fg))
                .child(icon(
                    if status.tone == super::LogTone::Ok {
                        "circle-check"
                    } else {
                        "circle-alert"
                    },
                    14.,
                    fg,
                ))
                .child(div().flex_1().min_w_0().child(status.text)),
        );
    let guide = card()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_200))
                .child(icon("circle-help", 16., tw::BLUE_400))
                .child("채팅 로그가 작동하지 않나요?"),
        )
        .child(note(
            "테일즈위버 게임 내 [옵션(O) > 게임 > 인터페이스] 탭에서 채팅 로그 항목이 ON으로 설정되어 있어야 실시간 분석이 가능합니다.",
        ))
        .children(crate::assets::asset_file("img/chat-log.png").map(|path| {
            div()
                .rounded(px(8.))
                .overflow_hidden()
                .border_1()
                .border_color(alpha(tw::WHITE, 0.1))
                // 둥근 틀이 그림을 잘라 주지 않으므로 그림 모서리도 깎는다 (틀 8 - 테두리 1).
                .child(img(path).w_full().rounded(px(7.)).object_fit(ObjectFit::Contain))
        }));
    div()
        .flex()
        .flex_col()
        .gap(px(20.))
        .child(folder)
        .child(guide)
}

/// 단축키 쪽 (기존 `#section-shortcuts`): 제목과 "게임 오버레이 설정으로 이동", 동적 단축키 안내, 동작별 줄, 끝의 도움말.
fn hotkeys(view: &SettingsView, page: HotkeyPage, cx: &mut Cx) -> Div {
    use HotkeyAction::*;
    let settings = AppSettings::get(cx);
    let unavailable = cx
        .try_global::<GameModelHandle>()
        .map(|h| h.0.read(cx).unavailable_hotkeys.clone())
        .unwrap_or_default();
    let order = page.actions();
    let title = div()
        .flex()
        .items_center()
        .justify_between()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .text_size(px(18.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::WHITE))
                .child(icon("keyboard", 20., tw::PURPLE_500))
                .child("단축키 설정"),
        )
        .child(
            div()
                .id("hotkeys-overlay-settings")
                .flex()
                .items_center()
                .gap(px(6.))
                .px(px(12.))
                .py(px(6.))
                .rounded(px(12.))
                .bg(alpha(tw::PURPLE_600, 0.2))
                .border_1()
                .border_color(alpha(tw::PURPLE_500, 0.3))
                .hover(|s| s.bg(alpha(tw::PURPLE_600, 0.3)))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::PURPLE_300))
                .child(icon("layers", 14., tw::PURPLE_300))
                .child("게임 오버레이 설정으로 이동")
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| {
                    if let Some(place) = super::pages::find("launcher-layout") {
                        this.select_page(place, cx);
                    }
                }))
                .test_support(),
        );
    let guide = div()
        .flex()
        .items_start()
        .gap(px(12.))
        .p(px(16.))
        .rounded(px(16.))
        .bg(alpha(tw::AMBER_500, 0.1))
        .border_1()
        .border_color(alpha(tw::AMBER_500, 0.3))
        // 기존 `shadow-lg shadow-amber-900/10`
        .shadow(crate::theme::tinted_shadow(
            crate::theme::Shadow::Lg,
            0x78350f,
            0.1,
        ))
        .child(icon("triangle-alert", 20., tw::AMBER_400))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::AMBER_300))
                        .child("동적 단축키 안내"),
                )
                .child(
                    div()
                        .mt(px(4.))
                        .text_size(px(12.))
                        .line_height(relative(1.6))
                        .text_color(rgb(tw::SLATE_400))
                        .whitespace_normal()
                        .child(
                            "단축키는 테일즈위버 또는 본 프로그램이 활성화(포커스)된 상태에서만 작동합니다. 바탕화면이나 다른 프로그램을 사용 중일 때는 작동하지 않아 단축키 충돌을 방지합니다.",
                        ),
                ),
        );
    let mut list = div().flex().flex_col().gap(px(24.));
    for &action in order {
        let chord = settings
            .hotkeys
            .iter()
            .find(|(a, _)| *a == action)
            .map(|(_, c)| c.to_string());
        let capturing = view.capturing == Some(action);
        let shown = if capturing {
            "키를 입력하세요...".to_string()
        } else {
            chord.clone().unwrap_or_default()
        };
        let placeholder = if action == ToggleAllWindows {
            "미지정"
        } else {
            "단축키 입력..."
        };
        let empty = shown.is_empty();
        let group = SharedString::from(format!("hotkey-row-{}", action.key()));
        list = list.child(
            div()
                .group(group.clone())
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .p(px(16.))
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.2))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(4.))
                        .child(
                            div()
                                .text_size(px(14.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_200))
                                .child(action.label()),
                        )
                        .child(
                            div()
                                .text_size(px(12.))
                                .line_height(relative(1.6))
                                .text_color(rgb(if action == ToggleAllWindows {
                                    tw::SLATE_300
                                } else {
                                    tw::SLATE_500
                                }))
                                .child(action.help()),
                        )
                        .when(unavailable.contains(&action), |d| {
                            d.child(
                                div()
                                    .text_size(px(12.))
                                    .text_color(rgb(tw::RED_400))
                                    .child("다른 프로그램이 사용 중"),
                            )
                        }),
                )
                .child(
                    div()
                        .relative()
                        .flex_none()
                        .child(crate::widgets::pulse(
                            div()
                                .id(SharedString::from(format!("change-{}", action.key())))
                                .w(px(192.))
                                .py(px(10.))
                                .px(px(16.))
                                .rounded(px(8.))
                                .bg(alpha(tw::BLACK, 0.4))
                                .border_1()
                                .border_color(if capturing {
                                    rgb(tw::PURPLE_500)
                                } else {
                                    alpha(tw::WHITE, 0.1)
                                })
                                // 기존 입력 대기: `animate-pulse !border-purple-500 ring-2 ring-purple-500/20`
                                .when(capturing, |d| {
                                    crate::widgets::FocusLook::border(rgb(tw::PURPLE_500))
                                        .ring(2., alpha(tw::PURPLE_500, 0.2))
                                        .apply(d)
                                })
                                .cursor_pointer()
                                .flex()
                                .justify_center()
                                .text_size(px(12.))
                                .text_color(rgb(if empty { tw::SLATE_500 } else { tw::PURPLE_400 }))
                                .child(
                                    div()
                                        .id(SharedString::from(format!("chord-{}", action.key())))
                                        .child(if empty {
                                            placeholder.to_string()
                                        } else {
                                            shown
                                        }),
                                )
                                .key_click()
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.start_capture(action, window, cx)
                                }))
                                .test_support(),
                            SharedString::from(format!("capture-pulse-{}", action.key())),
                            capturing,
                            1.,
                        ))
                        .child(
                            div()
                                .id(SharedString::from(format!("reset-{}", action.key())))
                                .absolute()
                                .top(px(-8.))
                                .right(px(-8.))
                                .size(px(20.))
                                .rounded_full()
                                .bg(rgb(tw::SLATE_800))
                                .border_1()
                                .border_color(alpha(tw::WHITE, 0.1))
                                .flex()
                                .items_center()
                                .justify_center()
                                .cursor_pointer()
                                .invisible()
                                .group_hover(group, |s| s.visible())
                                .child(icon("rotate-ccw", 12., tw::SLATE_300))
                                .key_click()
                                .on_click(
                                    cx.listener(move |this, _, _, cx| {
                                        this.reset_hotkey(action, cx)
                                    }),
                                )
                                .test_support(),
                        ),
                ),
        );
    }
    let help = div()
        .mt(px(16.))
        .flex()
        .items_start()
        .gap(px(12.))
        .p(px(16.))
        .rounded(px(12.))
        .bg(alpha(tw::BLUE_500, 0.05))
        .border_1()
        .border_color(alpha(tw::BLUE_500, 0.1))
        .child(icon("circle-help", 16., tw::BLUE_400))
        .child(
            div()
                .flex_1()
                // `text-[11px]`는 style.css 최소 12px 규칙으로 12px
                .text_size(px(12.))
                .line_height(relative(1.6))
                .font_weight(FontWeight::BOLD)
                .italic()
                .text_color(rgb(tw::SLATE_500))
                .child("* 위 단축키 입력칸을 클릭한 후, 원하는 키 조합(예: Ctrl+Shift+T)을 직접 누르세요."),
        );
    let mut c = div()
        .flex()
        .flex_col()
        .gap(px(24.))
        .child(title)
        .child(guide)
        .child(
            div()
                .p(px(24.))
                .rounded(px(16.))
                .bg(alpha(tw::WHITE, 0.05))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(list)
                .child(help),
        );
    if let Some(text) = AppSettings::load_notice(cx) {
        c = c.child(note(text.to_string()).text_color(rgb(tw::RED_400)));
    }
    if let Some(text) = AppSettings::last_save_error(cx) {
        c = c.child(note(text.to_string()).text_color(rgb(tw::RED_400)));
    }
    c
}

fn import_old(cx: &mut Cx) -> Div {
    let source = match DeviceSettings::source(cx) {
        Some(ConfigSource::Imported) => {
            "이 PC 설정은 기존 TW-Overlay 설정에서 가져와 시작했습니다.".to_string()
        }
        Some(ConfigSource::Recovered {
            kept_as: Some(kept),
        }) => format!("이 PC 설정 파일이 깨져 {kept}(으)로 옮겨 두고 기본값으로 시작했습니다."),
        Some(ConfigSource::Recovered { kept_as: None }) => {
            "이 PC 설정 파일을 읽지 못해 기본값으로 시작했습니다.".to_string()
        }
        // 알릴 것이 없으면 줄을 두지 않는다.
        _ => String::new(),
    };
    // 바로 위 "과거 채팅 로그 데이터 동기화" 카드와 같은 짜임: 왼쪽 그림 제목·설명, 오른쪽 단추
    card()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(16.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .child(super::section_label(
                            "import",
                            tw::PURPLE_400,
                            "기존 TW-Overlay 데이터",
                        ))
                        .child(
                            note(
                                "모험일지·프로필·숙제·설정을 TWeak으로 옮깁니다. 옮기기 전 원본을 백업 ZIP으로 남깁니다.",
                            )
                            .mt(px(4.)),
                        ),
                )
                .child(
                    crate::widgets::ui::primary_button(
                        "open-import",
                        Some("download"),
                        "데이터 가져오기",
                        false,
                        true,
                    )
                    .key_click().on_click(cx.listener(|this, _, _, cx| {
                        this.open_feature(crate::features::import_wizard::ID, cx)
                    }))
                    .test_support(),
                ),
        )
        // 이 PC 설정을 어디서 시작했는지 (`.ui-inset`)
        .when(!source.is_empty(), |d| {
            d.child(
                crate::widgets::ui::inset()
                    .id("config-source")
                    .flex_row()
                    .items_center()
                    .gap(px(10.))
                    .child(icon("info", 16., tw::SLATE_400))
                    .child(crate::widgets::ui::description(source))
                    .test_support(),
            )
        })
}

fn profiles(cx: &mut Cx) -> Div {
    card()
        .child(heading("프로필"))
        .child(note(
            "프로필 추가·이름과 서버 바꾸기·순서·삭제, 미배정 기록 배정은 프로필 창에서 합니다.",
        ))
        .child(
            div().flex().child(
                button("open-profiles", "프로필 관리", false)
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.open_feature(crate::features::profiles::ID, cx)
                    }))
                    .test_support(),
            ),
        )
}

/// 전체 데이터 백업·복구 (기존 설정 › 데이터의 "전체 데이터 백업 및 복구").
fn backup_card(view: &SettingsView, cx: &mut Cx) -> Div {
    let notice = cx
        .try_global::<crate::data_backup::DataBackup>()
        .and_then(|b| b.notice.clone());
    // 기존 백업 카드: 백업·불러오기 두 줄과 주의사항
    let row = |title: &'static str, desc: &'static str, action: AnyElement| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(12.))
            .bg(alpha(tw::BLACK, 0.2))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.05))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_200))
                            .child(title),
                    )
                    .child(note(desc)),
            )
            .child(div().flex_none().child(action))
    };
    card()
        .child(heading("백업 & 복구 설정"))
        .child(row(
            "전체 데이터 백업",
            "모든 설정과 일지 데이터를 하나의 압축 파일(.zip)로 저장합니다.",
            button("backup-create", "백업하기", true)
                .key_click().on_click(cx.listener(|this, _, _, cx| this.pick_backup_target(cx)))
                .test_support()
                .into_any_element(),
        ))
        .child(row(
            "데이터 불러오기 (복구)",
            "이전에 백업한 파일을 선택하여 모든 데이터를 복구합니다.",
            button("backup-restore", "불러오기", false)
                .key_click().on_click(cx.listener(|this, _, _, cx| this.ask_restore(cx)))
                .test_support()
                .into_any_element(),
        ))
        .child(
            div()
                .flex()
                .items_start()
                .gap(px(10.))
                .p(px(16.))
                .rounded(px(12.))
                .bg(alpha(tw::RED_500, 0.05))
                .border_1()
                .border_color(alpha(tw::RED_500, 0.1))
                .child(icon("triangle-alert", 16., tw::RED_400))
                .child(
                    div()
                        .flex_1()
                        .child(
                            // 기존 `text-[11px] text-red-300 font-bold` (최소 12px 규칙으로 12px)
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::RED_300))
                                .child("주의사항"),
                        )
                        .child(
                            // 기존 `text-[11px] text-slate-500 mt-1 leading-relaxed`, 가운데 문장은 red-400
                            div()
                                .mt_1()
                                .text_size(px(12.))
                                .line_height(relative(1.625))
                                .text_color(rgb(tw::SLATE_500))
                                .child(restore_caution()),
                        )
                        .child(note(
                            "백업에는 설정·프로필·모험일지·숙제·커스텀 알림음·글꼴이 들어가며, 복구 전 데이터는 데이터 폴더의 backups에 남깁니다.",
                        ).text_color(rgb(tw::SLATE_500))),
                ),
        )
        .when_some(notice, |c, (text, error)| {
            c.child(
                div()
                    .id("restore-notice")
                    .child(note(text).text_color(rgb(if error {
                        tw::RED_400
                    } else {
                        tw::EMERALD_400
                    })))
                    .test_support(),
            )
        })
        .when(view.restore_asking, |c| {
            c.child(
                div()
                    .id("restore-confirm-box")
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(alpha(tw::AMBER_500, 0.12))
                    // 기존 `confirm` 문구
                    .child(note(
                        "데이터를 불러오시겠습니까? 현재 기록이 모두 교체되며 앱이 재시작됩니다.",
                    ))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(
                                button("restore-confirm", "확인", true)
                                    .key_click().on_click(
                                        cx.listener(|this, _, _, cx| this.confirm_restore(cx)),
                                    )
                                    .test_support(),
                            )
                            .child(
                                button("restore-cancel", "취소", false)
                                    .key_click().on_click(cx.listener(|this, _, _, cx| {
                                        this.restore_asking = false;
                                        cx.notify();
                                    }))
                                    .test_support(),
                            ),
                    )
                    .test_support(),
            )
        })
}

/// 업데이트 쪽 화면 상태 (기존 `onUpdateStatus`의 state별 문구·단추)
struct UpdateView {
    title: String,
    desc: Option<String>,
    percent: Option<u64>,
    notes: Option<String>,
    /// (id, 글, 누를 수 있는지, 초록 단추인지)
    action: (&'static str, &'static str, bool, bool),
}

fn update_view(state: &crate::updater::State, cx: &App) -> Option<UpdateView> {
    use crate::updater::State;
    let version = env!("CARGO_PKG_VERSION");
    let check = ("update-check", "업데이트 확인", true, false);
    let found = |v: Option<&str>, mandatory: bool| match (v, mandatory) {
        (Some(v), true) => format!("필수 업데이트 발견! (v{v})"),
        (None, true) => "필수 업데이트 발견!".to_string(),
        (Some(v), false) => format!("새 버전 발견! (v{v})"),
        (None, false) => "새 업데이트 발견!".to_string(),
    };
    let store = crate::updater::Updater::try_global(cx).is_some_and(|u| u.read(cx).store_mode());
    let notes = |o: &tw_core::update::Offer| Some(o.notes.clone()).filter(|n| !n.is_empty());
    Some(match state {
        // 처음에는 안내 영역 없이 "업데이트 확인" 단추만 (기존 `#update-message-area.hidden`)
        State::Idle => UpdateView {
            title: String::new(),
            desc: None,
            percent: None,
            notes: None,
            action: check,
        },
        State::Off(why) => UpdateView {
            title: "업데이트를 확인하지 않습니다".into(),
            desc: Some(why.clone()),
            percent: None,
            notes: None,
            action: check,
        },
        State::Checking => UpdateView {
            title: "업데이트 확인 중".into(),
            desc: Some(if store {
                "Microsoft Store에서 새로운 버전을 찾고 있습니다...".into()
            } else {
                "GitHub 서버에서 새로운 버전을 찾고 있습니다...".into()
            }),
            percent: None,
            notes: None,
            action: ("update-check", "확인 중", false, false),
        },
        State::Latest => UpdateView {
            title: "최신 버전 사용 중".into(),
            desc: Some(format!("현재 최신 버전을 사용하고 있습니다. (v{version})")),
            percent: None,
            notes: None,
            action: check,
        },
        State::Available(o) if o.mandatory => UpdateView {
            title: found(Some(&o.release.version), true),
            desc: Some("이 버전은 반드시 설치해야 합니다. 자동으로 다운로드를 시작합니다.".into()),
            percent: None,
            notes: notes(o),
            action: ("update-download", "필수 업데이트 진행 중", false, false),
        },
        State::Available(o) => UpdateView {
            title: found(Some(&o.release.version), false),
            desc: Some(if o.latest != o.release.version {
                format!(
                    "가장 새 버전은 v{}입니다. 필수 버전을 먼저 설치합니다.",
                    o.latest
                )
            } else {
                "새로운 업데이트를 다운로드할 준비가 되었습니다.".into()
            }),
            percent: None,
            notes: notes(o),
            action: ("update-download", "다운로드 시작", true, false),
        },
        State::StoreAvailable { version, mandatory } => UpdateView {
            title: found(version.as_deref(), *mandatory),
            desc: Some(if *mandatory {
                "이 버전은 반드시 설치해야 합니다. 자동으로 다운로드를 시작합니다.".into()
            } else {
                "새로운 업데이트를 다운로드할 준비가 되었습니다.".into()
            }),
            percent: None,
            notes: None,
            action: if *mandatory {
                ("update-download", "필수 업데이트 진행 중", false, false)
            } else {
                (
                    "update-download",
                    "Microsoft Store에서 업데이트",
                    true,
                    false,
                )
            },
        },
        // 기존 `startDownload`: 눌렀을 때부터 첫 진행률이 올 때까지는 단추가 "준비 중..."이고
        // 안내가 서버에 파일을 요청하는 중이라고 바뀐다 (제목·변경 사항은 그대로).
        State::Downloading {
            offer, received: 0, ..
        } if !offer.mandatory => UpdateView {
            title: found(Some(&offer.release.version), false),
            desc: Some("업데이트 서버에서 파일을 요청하고 있습니다.".into()),
            percent: None,
            notes: notes(offer),
            action: ("update-download", "준비 중...", false, false),
        },
        State::Downloading {
            received, total, ..
        } => UpdateView {
            title: "업데이트 다운로드 중".into(),
            desc: Some("백그라운드에서 설치 파일을 다운로드하고 있습니다.".into()),
            percent: Some(if *total == 0 {
                0
            } else {
                received * 100 / total
            }),
            notes: None,
            action: ("update-download", "다운로드 중", false, false),
        },
        State::StoreInstalling { percent, .. } => UpdateView {
            title: "업데이트 다운로드 중".into(),
            desc: Some("Microsoft Store에서 업데이트를 다운로드하고 있습니다.".into()),
            // 진행률이 오기 전에는 멈춘 0% 막대를 보이지 않는다.
            percent: (*percent > 0).then_some(u64::from(*percent)),
            notes: None,
            action: ("update-download", "다운로드 중", false, false),
        },
        State::StoreReady => UpdateView {
            title: "업데이트 설치 준비 완료".into(),
            desc: Some("앱을 종료하고 업데이트 설치를 시작합니다.".into()),
            percent: None,
            notes: None,
            action: ("update-install", "재시작 및 설치", false, true),
        },
        State::Downloaded { offer, .. } => UpdateView {
            title: "업데이트 설치 준비 완료".into(),
            desc: Some("모든 파일이 준비되었습니다. 재시작하여 업데이트를 완료하세요.".into()),
            percent: None,
            notes: notes(offer),
            action: ("update-install", "재시작 및 설치", true, true),
        },
        State::Error(e) => UpdateView {
            title: "업데이트 오류 발생".into(),
            desc: Some(format!("오류: {e}")),
            percent: None,
            notes: None,
            action: ("update-check", "다시 시도", true, false),
        },
    })
}

/// 버전·업데이트 카드 (기존 `#section-about [data-settings-pages="updates"]`):
/// 로고·이름·현재 버전과 오른쪽 동작 단추, 아래에 상태 제목·진행 막대·설명·릴리스 노트.
fn version_card(cx: &mut Context<SettingsView>) -> Div {
    // 로고를 3초 안에 7번 누르면 젤리삐 비 (기존 이스터 에그)
    let logo = div()
        .size(px(64.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(16.))
        .bg(alpha(tw::WHITE, 0.05))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .overflow_hidden()
        .child(
            div()
                .id("app-logo")
                .size(px(48.))
                .cursor_pointer()
                .child(
                    img(std::sync::Arc::new(Image::from_bytes(
                        ImageFormat::Png,
                        crate::tray::ICON_PNG.to_vec(),
                    )))
                    .size_full()
                    .aspect_square()
                    .object_fit(ObjectFit::Contain),
                )
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.logo_clicks.click(crate::recording::now_ms()) {
                        crate::effect_stage::trigger(tw_core::effects::EffectKind::JellyRain, cx);
                    }
                }))
                .test_support(),
        );
    let state = crate::updater::Updater::try_global(cx).map(|u| u.read(cx).state.clone());
    let shown = state.as_ref().and_then(|s| update_view(s, cx));
    let action = shown
        .as_ref()
        .map(|v| v.action)
        .map(|(id, label, live, green)| {
            // 기존 `btn-primary px-6 py-2.5`, 준비 완료는 `bg-green-600 hover:bg-green-500`
            let (bg, hover) = if green {
                (0x16a34a, 0x22c55e)
            } else {
                (tw::PURPLE_600, tw::PURPLE_500)
            };
            let button = div()
                .id(id)
                .flex_none()
                .px(px(24.))
                .py(px(10.))
                .rounded(px(12.))
                .bg(rgb(bg))
                .text_size(px(14.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(tw::WHITE))
                // 기존 `shadow-lg shadow-green-900/40`
                .when(green, |d| {
                    d.shadow(crate::theme::tinted_shadow(
                        crate::theme::Shadow::Lg,
                        0x14532d,
                        0.4,
                    ))
                })
                .when(!live, |d| d.opacity(0.5))
                .when(live, |d| {
                    d.cursor_pointer()
                        .hover(move |s| s.bg(rgb(hover)))
                        .key_click()
                        .on_click(cx.listener(move |_, _, _, cx| match id {
                            "update-download" => crate::updater::download(cx),
                            "update-install" => crate::updater::install(cx),
                            _ => crate::updater::check(true, cx),
                        }))
                })
                .child(label)
                .test_support();
            // 기존 다운로드 단추는 `animate-bounce`(1초마다 높이의 25% 튀어 오름)
            if id == "update-download" && live {
                div()
                    .relative()
                    .child(button.with_animation(
                        "update-bounce",
                        Animation::new(std::time::Duration::from_secs(1)).repeat(),
                        |el, t| el.relative().top(px(-10. * bounce_lift(t))),
                    ))
                    .into_any_element()
            } else {
                button.into_any_element()
            }
        });
    let header = div()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(16.))
        .child(
            div().flex().items_center().gap(px(16.)).child(logo).child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(20.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::WHITE))
                            .child("TWeak"),
                    )
                    .child(
                        div()
                            .id("app-version")
                            .mt(px(4.))
                            .flex()
                            .gap(px(4.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_500))
                            .child("현재 버전")
                            .child(
                                div()
                                    .text_color(rgb(tw::PURPLE_400))
                                    .child(env!("CARGO_PKG_VERSION")),
                            )
                            .test_support(),
                    ),
            ),
        )
        .children(action);
    // 기존 `#update-message-area`: 처음(확인 전)에는 숨긴다.
    let message = shown.filter(|v| !v.title.is_empty()).map(|v| {
        div()
            .flex()
            .flex_col()
            .gap(px(12.))
            .pt(px(16.))
            .border_t_1()
            .border_color(alpha(tw::WHITE, 0.05))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .child(
                        div()
                            .id("update-status")
                            .text_size(px(14.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::WHITE))
                            .child(v.title)
                            .test_support(),
                    )
                    .children(v.percent.map(|p| {
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::PURPLE_400))
                            .child(format!("{p}%"))
                    })),
            )
            .children(v.percent.map(|p| {
                div()
                    .w_full()
                    .h(px(8.))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(alpha(tw::WHITE, 0.05))
                    .child(
                        div()
                            .h_full()
                            .w(relative(p.min(100) as f32 / 100.))
                            .bg(rgb(tw::PURPLE_500)),
                    )
            }))
            .children(v.desc.map(|d| {
                // `text-[11px]`는 style.css 최소 12px 규칙으로 12px
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_500))
                    .child(d)
            }))
            .children(v.notes.map(|n| {
                div()
                    .id("update-notes")
                    .mt(px(4.))
                    .max_h(px(192.))
                    .overflow_y_scroll()
                    .p(px(16.))
                    .rounded(px(12.))
                    .bg(alpha(tw::BLACK, 0.4))
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.05))
                    .text_size(px(12.))
                    .line_height(relative(1.625))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(tw::SLATE_400))
                    .whitespace_normal()
                    .child(n)
                    .test_support()
                    .scrollbar_y(Tone::PANEL)
            }))
    });
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .p(px(24.))
        .rounded(px(16.))
        .bg(alpha(tw::WHITE, 0.05))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(header)
        .children(message)
}

/// 도움말 쪽 끝의 앱 정보 카드 (기존 `#section-about [data-settings-pages="help"]`의 `p-6 bg-white/5 rounded-2xl`).
fn about(view: &SettingsView, cx: &mut Context<SettingsView>) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .p(px(24.))
        .rounded(px(16.))
        .bg(alpha(tw::WHITE, 0.05))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(about_links(cx))
        .when_some(view.data_dir.clone(), |c, dir| {
            c.child(note(format!("데이터 폴더: {}", dir.display())))
        })
}

/// 오픈소스 라이선스 고지 (`assets` 안 파일, 메모장 등으로 연다)
const LICENSES: &str = "docs/open-source-licenses.txt";

/// 기존 앱 정보의 개발자·저장소·의견·개인정보처리방침 줄과 저작권 안내.
fn about_links(cx: &mut Cx) -> Div {
    let links: [(&str, &str, &str, &'static str); 4] = [
        (
            "about-github",
            "GitHub 리포지토리",
            "바로가기",
            "https://github.com/twliker/tweak",
        ),
        (
            "about-feedback",
            "서비스 개선 제안 / 버그 제보",
            "의견 보내기",
            "https://forms.gle/n5u4shgfF6unQR8N6",
        ),
        (
            "about-privacy",
            "개인정보처리방침 (Privacy Policy)",
            "확인하기",
            "https://twliker.github.io/tweak/privacy/",
        ),
        // 기존에 없던 줄: 함께 배포하는 오픈소스의 고지 (`tools/licenses.py`가 만든다)
        ("about-licenses", "오픈소스 라이선스", "보기", LICENSES),
    ];
    // 기존 `flex justify-between items-center text-xs` 줄 (이름 slate-500 굵게)
    let line = |label: &'static str, value: AnyElement| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .child(div().text_color(rgb(tw::SLATE_500)).child(label))
            .child(value)
    };
    let mut rows = div().flex().flex_col().gap(px(16.)).child(line(
        "개발자",
        div()
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_300))
            .child("twliker")
            .into_any_element(),
    ));
    for (id, label, action, url) in links {
        rows = rows.child(line(
            label,
            div()
                .id(id)
                .cursor_pointer()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::PURPLE_400))
                .hover(|s| s.text_color(rgb(tw::PURPLE_300)))
                .underline()
                .child(action)
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| {
                    let opened = if url == LICENSES {
                        crate::assets::asset_file(url)
                            .ok_or_else(|| "라이선스 파일을 찾지 못했습니다".to_string())
                            .and_then(|path| crate::links::open_file(&path, cx))
                    } else {
                        crate::links::open_link(url, cx)
                    };
                    if let Err(e) = opened {
                        this.message = Some((e.into(), true));
                        cx.notify();
                    }
                }))
                .test_support()
                .into_any_element(),
        ));
    }
    // 기존 저작권 상자 (`mt-4 pt-4 border-t p-4 bg-white/3 rounded-xl border-white/5`)
    rows.child(
        div()
            .mt(px(16.))
            .p(px(16.))
            .rounded(px(12.))
            .bg(alpha(tw::WHITE, 0.03))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.05))
            .flex()
            .flex_col()
            .text_size(px(11.))
            .line_height(relative(1.625))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_500))
            .child(
                div()
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::SLATE_400))
                    .child("© NEXON Korea Corporation."),
            )
            .child("이 프로그램에서 사용되는 테일즈위버 관련 이미지, 사운드 등의 리소스에 대한 저작권은 ㈜넥슨코리아에 있습니다.")
            .child("TWeak은 넥슨과 무관한 비공식 팬 제작 도구이며, 해당 리소스를 상업적 목적으로 사용하지 않습니다.")
            // 기존에 없던 줄: 사이트·README·릴리즈 글과 같은 책임 안내
            .child(
                div()
                    .mt(px(12.))
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_300))
                    .child("TWeak 사용에 따른 책임은 사용자 본인에게 있으며, 사용 중 발생한 어떠한 문제에 대해서도 제작자는 책임을 지지 않습니다."),
            ),
    )
}

fn help(cx: &mut Cx) -> Div {
    // 기존 `#settings-guide-actions`: 제목 줄 + 설명과 여는 단추가 있는 두 줄
    let row = |title: &'static str, desc: &'static str, open: Stateful<Div>| {
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .p(px(16.))
            .rounded(px(12.))
            .bg(alpha(tw::BLACK, 0.2))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.05))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_200))
                            .child(title),
                    )
                    .child(
                        div()
                            .text_size(px(12.))
                            .text_color(rgb(tw::SLATE_500))
                            .child(desc),
                    ),
            )
            .child(open.flex_none().test_support())
    };
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .child(super::section_label(
            "circle-help",
            tw::PURPLE_400,
            "앱 안내 및 가이드",
        ))
        .child(row(
            "초기 사용 가이드 팝업",
            "최초 기동 시 노출되었던 핵심 조작법 및 단축키 안내 창을 다시 띄웁니다.",
            button("open-guide", "가이드 열기", true)
                .key_click()
                .on_click(
                    cx.listener(|this, _, _, cx| {
                        this.open_doc(crate::features::docs::GUIDE_ID, cx)
                    }),
                ),
        ))
        .child(row(
            "최근 업데이트 공지 보기",
            "현재 버전의 주요 신규 기능과 개선 사항 안내 창을 다시 띄웁니다.",
            button("open-notice", "공지 열기", true)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.open_doc(crate::features::docs::NOTICE_ID, cx)
                })),
        ))
}

/// 위치 편집 막대 단추의 색 (기존 `#btn-*-hud-edit`·`#btn-*-notif-edit`)
#[derive(Clone, Copy)]
pub enum EditLook {
    /// `bg-purple-600 hover:bg-purple-500`
    Start,
    /// `bg-emerald-600 hover:bg-emerald-500`
    Save,
    /// `bg-slate-800 hover:bg-slate-700 text-slate-300 border-white/10`
    Plain,
}

/// 아이콘이 붙은 위치 편집 단추 (`px-4 py-2.5 rounded-xl text-xs font-bold gap-1.5`)
pub fn edit_button(
    id: &'static str,
    name: &str,
    label: &'static str,
    look: EditLook,
) -> Stateful<Div> {
    let (bg, hover, text) = match look {
        EditLook::Start => (tw::PURPLE_600, tw::PURPLE_500, tw::WHITE),
        EditLook::Save => (0x059669, 0x10b981, tw::WHITE),
        EditLook::Plain => (tw::SLATE_800, tw::SLATE_700, tw::SLATE_300),
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .px(px(if matches!(look, EditLook::Plain) {
            14.
        } else {
            16.
        }))
        .py(px(10.))
        .rounded(px(12.))
        .bg(rgb(bg))
        // 기존 시작 `shadow-lg shadow-purple-900/20`, 저장 `shadow-lg shadow-emerald-900/20`
        .when(matches!(look, EditLook::Start), |d| {
            d.shadow(crate::theme::tinted_shadow(
                crate::theme::Shadow::Lg,
                tw::PURPLE_900,
                0.2,
            ))
        })
        .when(matches!(look, EditLook::Save), |d| {
            d.shadow(crate::theme::tinted_shadow(
                crate::theme::Shadow::Lg,
                0x064e3b,
                0.2,
            ))
        })
        .when(matches!(look, EditLook::Plain), |d| {
            d.border_1().border_color(alpha(tw::WHITE, 0.1))
        })
        .cursor_pointer()
        .hover(move |s| s.bg(rgb(hover)))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(text))
        .child(icon(name, 16., text))
        .child(label)
}

/// HUD 목록 줄의 작은 단추 (`w-20 px-2.5 py-1 rounded-lg text-xs font-semibold`).
/// `bg`는 (색, 평소 투명도, 올렸을 때 투명도)
fn hud_button(
    id: impl Into<ElementId>,
    label: &'static str,
    (bg, rest, hover): (u32, f32, f32),
    border: u32,
    border_alpha: f32,
    text: u32,
) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(80.))
        .px(px(10.))
        .py(px(4.))
        .flex()
        .justify_center()
        .rounded(px(8.))
        .bg(alpha(bg, rest))
        .border_1()
        .border_color(alpha(border, border_alpha))
        .cursor_pointer()
        .hover(move |s| s.bg(alpha(bg, hover)))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(text))
        .child(label)
}

/// 채팅 로그 폴더 단추 (기존 `px-4 py-2 rounded-xl text-xs font-bold gap-2`):
/// 보통 `bg-slate-800 hover:bg-slate-700 text-slate-200`, 인식 시작 `bg-purple-600 hover:bg-purple-500`
fn log_button(id: &'static str, name: &str, label: &'static str, primary: bool) -> Stateful<Div> {
    let (bg, hover, text) = if primary {
        (tw::PURPLE_600, tw::PURPLE_500, tw::WHITE)
    } else {
        (tw::SLATE_800, tw::SLATE_700, tw::SLATE_200)
    };
    div()
        .id(id)
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .px(px(16.))
        .py(px(8.))
        .rounded(px(12.))
        .bg(rgb(bg))
        .hover(move |s| s.bg(rgb(hover)))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(text))
        .child(icon(name, 14., text))
        .child(label)
}

/// 복구 주의 문장: 가운데 "현재의 모든 설정과 … 덮어씌워집니다."만 붉은 글
fn restore_caution() -> StyledText {
    const HEAD: &str = "데이터를 불러오면 ";
    const RED: &str = "현재의 모든 설정과 기록이 백업 파일의 내용으로 덮어씌워집니다.";
    const TAIL: &str = " 복구가 완료되면 프로그램이 자동으로 재시작됩니다.";
    let start = HEAD.len();
    StyledText::new(format!("{HEAD}{RED}{TAIL}")).with_highlights([(
        start..start + RED.len(),
        HighlightStyle {
            color: Some(rgb(tw::RED_400).into()),
            ..Default::default()
        },
    )])
}

/// Tailwind `bounce`의 높이 비율 (0 = 제자리, 1 = 가장 높이): 0%·100% 위, 50% 아래.
/// 내려올 때 ease-in, 올라갈 때 ease-out.
fn bounce_lift(t: f32) -> f32 {
    if t < 0.5 {
        let p = t / 0.5;
        1. - p * p * p
    } else {
        let q = (t - 0.5) / 0.5;
        1. - (1. - q).powi(3)
    }
}

/// 위치 편집 상태 배지의 모양 (기존 `#hud-edit-status-badge`·`#notif-edit-status-badge` 클래스)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BadgeTone {
    /// 대기 중: `bg-slate-800 text-slate-400 border-white/10`
    Idle,
    /// 편집 중: `bg-amber-500/20 text-amber-300 border-amber-500/40`
    Editing,
    /// 저장 완료: emerald
    Saved,
    /// 기본 위치로 초기화됨: indigo
    Reset,
}

/// 위치 편집 상태 배지 (`px-2.5 py-1 rounded-full text-[11px] font-bold border whitespace-nowrap`)
pub fn status_badge(
    id: &'static str,
    text: &'static str,
    tone: BadgeTone,
) -> impl IntoElement + use<> {
    let (bg, fg, border) = match tone {
        BadgeTone::Idle => (rgb(tw::SLATE_800), tw::SLATE_400, alpha(tw::WHITE, 0.1)),
        BadgeTone::Editing => (
            alpha(tw::AMBER_500, 0.2),
            tw::AMBER_300,
            alpha(tw::AMBER_500, 0.4),
        ),
        BadgeTone::Saved => (
            alpha(tw::EMERALD_500, 0.2),
            tw::EMERALD_300,
            alpha(tw::EMERALD_500, 0.4),
        ),
        BadgeTone::Reset => (
            alpha(tw::INDIGO_500, 0.2),
            tw::INDIGO_300,
            alpha(tw::INDIGO_500, 0.4),
        ),
    };
    div()
        .id(id)
        .flex_none()
        .px(px(10.))
        .py(px(4.))
        .rounded_full()
        .border_1()
        .border_color(border)
        .bg(bg)
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .whitespace_nowrap()
        .text_color(rgb(fg))
        .child(text)
        .test_support()
}

#[cfg(test)]
mod update_view_tests {
    use super::update_view;
    use crate::updater::State;
    use gpui_kit::TestAppContext;
    use tw_core::update::{Offer, Release};

    fn offer(mandatory: bool) -> Offer {
        Offer {
            release: Release {
                version: "9.9.9".into(),
                tag: "v9.9.9".into(),
                name: "v9.9.9".into(),
                notes: String::new(),
                prerelease: false,
                draft: false,
                installer: None,
            },
            latest: "9.9.9".into(),
            mandatory,
            auto_download: false,
            notes: String::new(),
        }
    }

    /// 기존 `startDownload`: 첫 진행률이 오기 전에는 "준비 중..."과 요청 안내, 진행률이 오면 다운로드 중.
    #[gpui_kit::test]
    fn download_shows_preparing_until_first_progress(cx: &mut TestAppContext) {
        let view = |state: State, cx: &mut TestAppContext| {
            cx.update(|cx| update_view(&state, cx).map(|v| (v.desc, v.percent, v.action.1)))
                .unwrap()
        };
        let waiting = view(
            State::Downloading {
                offer: offer(false),
                received: 0,
                total: 100,
            },
            cx,
        );
        assert_eq!(
            waiting,
            (
                Some("업데이트 서버에서 파일을 요청하고 있습니다.".into()),
                None,
                "준비 중..."
            )
        );
        let going = view(
            State::Downloading {
                offer: offer(false),
                received: 50,
                total: 100,
            },
            cx,
        );
        assert_eq!((going.1, going.2), (Some(50), "다운로드 중"));
        // 필수 업데이트는 단추를 누르지 않고 받으므로 바로 다운로드 중
        let mandatory = view(
            State::Downloading {
                offer: offer(true),
                received: 0,
                total: 100,
            },
            cx,
        );
        assert_eq!(mandatory.2, "다운로드 중");
        // Store는 진행률이 오기 전에 막대를 보이지 않는다
        let store = |percent| State::StoreInstalling {
            version: None,
            mandatory: false,
            percent,
        };
        assert_eq!(view(store(0), cx).1, None);
        assert_eq!(view(store(14), cx).1, Some(14));
    }
}
