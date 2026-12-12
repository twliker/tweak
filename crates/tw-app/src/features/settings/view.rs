//! 환경 설정 창 그리기.

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;
use tw_core::HotkeyAction;
use tw_store::device_config::ConfigSource;

use super::schema::{self, Field, Kind, Scope, Tab, format_number};
use super::{DEFAULT_LOG_DIR, SettingsView};
use crate::app_settings::AppSettings;
use crate::device_settings::DeviceSettings;
use crate::game_model::GameModelHandle;
use crate::theme::{alpha, tw};
use crate::widgets::{button, card, heading, icon, note, switch};

type Cx<'a> = Context<'a, SettingsView>;

/// 빠른 검색 칸과 결과 (기존 `settings-quick-search`).
fn search_box(view: &SettingsView, cx: &mut Cx) -> Div {
    let query = view.search.read(cx).value().to_string();
    let results = super::search::search(&query);
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .pb(px(8.))
        .child(gpui_kit::component::input::Input::new(&view.search))
        .when(!query.trim().is_empty() && results.is_empty(), |d| {
            d.child(
                div()
                    .id("search-empty")
                    .p(px(6.))
                    .text_size(px(11.))
                    .text_color(rgb(tw::SLATE_500))
                    .child("일치하는 설정 항목이 없습니다.")
                    .test_support(),
            )
        })
        .children(results.into_iter().enumerate().map(|(i, e)| {
            let target = e.target;
            div()
                .id(("search-result", i))
                .flex()
                .flex_col()
                .px(px(8.))
                .py(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .bg(alpha(tw::WHITE, 0.04))
                .hover(|s| s.bg(alpha(tw::VIOLET_500, 0.15)))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(e.title),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::VIOLET_300))
                        .child(e.category),
                )
                .on_click(
                    cx.listener(move |this, _, window, cx| this.go_search(target, window, cx)),
                )
                .test_support()
        }))
}

pub fn render(view: &mut SettingsView, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let lit = view.flash.lit(window);
    if !view.flash.active() {
        view.flash_section = None;
    }
    let mut nav = div()
        .w(px(180.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(2.))
        .p(px(10.))
        .border_r_1()
        .border_color(alpha(tw::WHITE, 0.08));
    nav = nav.child(search_box(view, cx));
    for tab in Tab::ALL {
        let selected = view.tab == tab;
        nav = nav.child(
            div()
                .id(SharedString::from(format!("tab-{}", tab.key())))
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(7.))
                .rounded(px(8.))
                .cursor_pointer()
                .text_size(px(13.))
                .when(selected, |d| {
                    d.bg(alpha(tw::VIOLET_500, 0.2))
                        .text_color(rgb(tw::VIOLET_300))
                        .font_weight(FontWeight::BOLD)
                })
                .when(!selected, |d| {
                    d.text_color(rgb(tw::SLATE_300))
                        .hover(|s| s.bg(alpha(tw::WHITE, 0.05)))
                })
                .child(icon(
                    tab.icon(),
                    15.,
                    if selected {
                        tw::VIOLET_300
                    } else {
                        tw::SLATE_400
                    },
                ))
                .child(tab.label())
                .when(tab == Tab::About && crate::updater::badge(cx), |d| {
                    d.child(
                        div()
                            .id("update-badge")
                            .ml_auto()
                            .size(px(7.))
                            .rounded_full()
                            .bg(rgb(tw::RED_500))
                            .test_support(),
                    )
                })
                .on_click(cx.listener(move |this, _, _, cx| this.select_tab(tab, cx)))
                .test_support(),
        );
    }

    let mut body = div()
        .id("settings-body")
        .track_scroll(&view.scroll)
        .flex_1()
        .min_w_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(18.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(17.))
                        .font_weight(FontWeight::BLACK)
                        .child(view.tab.label()),
                )
                .when(schema::fields(view.tab).next().is_some(), |d| {
                    d.child(
                        button("reset-tab", "기본값으로", false)
                            .on_click(cx.listener(|this, _, _, cx| this.reset_tab(cx)))
                            .test_support(),
                    )
                }),
        );
    let pending = view.pending_scroll.take();
    let notice = profile_notice(view);
    if let Some(section) = pending
        && let Some(pos) = section_titles(view.tab).iter().position(|t| *t == section)
    {
        // 본문 순서: 제목 줄, (프로필 안내), 설정 묶음들
        view.scroll
            .scroll_to_item(1 + usize::from(notice.is_some()) + pos);
    }
    if let Some(notice) = notice {
        body = body.child(notice);
    }
    body = body.children(field_sections(view, lit, cx));
    body = match view.tab {
        Tab::General => body
            .child(exit_message(view, cx))
            .child(browser_home(view, cx))
            .child(super::sounds::custom_sounds_card(view, cx)),
        Tab::Hud => body
            .child(super::notification_position::contents(
                section_card(view, super::NOTIFICATION_SECTION, lit, card()),
                cx,
            ))
            .child(section_card(view, super::TODAY_SECTION, lit, card()).child(view.today.clone())),
        Tab::Alerts => body.child(ethos_preview(cx)).child(shortcuts(cx)),
        Tab::Chat => body
            .child(view.chat_look.clone())
            .child(div().h(px(12.)))
            .child(view.chat_lists.clone()),
        Tab::ChatLog => body
            .child(section_card(
                view,
                super::LOG_FOLDER_SECTION,
                lit,
                chat_log(view, cx),
            ))
            .child(section_card(view, super::LOOT_SECTION, lit, card()).child(view.loot.clone()))
            .child(section_card(view, super::SHOUT_SECTION, lit, card()).child(view.shout.clone())),
        Tab::Hotkeys => body.child(hotkeys(view, cx)),
        Tab::Data => body
            .child(section_card(view, super::CLOUD_SECTION, lit, div()).child(view.cloud.clone()))
            .child(section_card(view, super::SHARE_SECTION, lit, card()).child(view.share.clone()))
            .child(data(view, cx)),
        Tab::Optimize => body.child(view.fast_ping.clone()),
        Tab::About => {
            let update = update_card(cx);
            body.child(about(view, cx)).children(update)
        }
    };
    if let Some((text, error)) = view.message.clone() {
        body = body.child(
            div()
                .id("settings-message")
                .text_size(px(12.))
                .text_color(rgb(if error { tw::RED_400 } else { tw::EMERALD_400 }))
                .child(text)
                .test_support(),
        );
    }
    let _ = window;

    div()
        .id("settings")
        .track_focus(&view.focus)
        .on_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| this.on_key(event, cx)))
        .size_full()
        .flex()
        .bg(crate::theme::panel_glass())
        .text_color(crate::theme::text_primary())
        .child(nav)
        .child(body)
}

/// 프로필 설정 묶음이면 어느 프로필에 저장하는지.
fn profile_notice(view: &SettingsView) -> Option<impl IntoElement> {
    if !schema::fields(view.tab).any(|f| f.scope == Scope::Profile) {
        return None;
    }
    let (text, color) = match &view.profile {
        Ok(Some(p)) => (
            format!(
                "'{}' 프로필 설정입니다. 다른 프로필은 따로 정합니다.",
                if p.name.is_empty() {
                    "이름 없음"
                } else {
                    &p.name
                }
            ),
            tw::SLATE_300,
        ),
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
            .child(text)
            .test_support(),
    )
}

/// 설정 표 밖의 카드. 찾아온 카드면 깜빡인다.
fn section_card(view: &SettingsView, title: &'static str, lit: bool, el: Div) -> Div {
    let flash = lit && view.flash_section == Some(title);
    crate::highlight::paint(el, flash, tw::VIOLET_500)
}

/// 탭의 설정 묶음 제목 (보이는 순서). 표 항목 다음에 표 밖의 카드가 온다.
fn section_titles(tab: Tab) -> Vec<&'static str> {
    let mut titles: Vec<&'static str> = Vec::new();
    for f in schema::fields(tab) {
        if !titles.contains(&f.section) {
            titles.push(f.section);
        }
    }
    match tab {
        Tab::ChatLog => titles.extend([
            super::LOG_FOLDER_SECTION,
            super::LOOT_SECTION,
            super::SHOUT_SECTION,
        ]),
        Tab::Hud => titles.extend([super::NOTIFICATION_SECTION, super::TODAY_SECTION]),
        Tab::Data => titles.extend([super::CLOUD_SECTION, super::SHARE_SECTION]),
        _ => {}
    }
    titles
}

/// 기능별 상세 설정 (기존 `#sound-shortcuts-grid`)
fn shortcuts(cx: &mut Cx) -> Div {
    let mut grid = div().flex().flex_wrap().gap(px(10.));
    for s in &super::SHORTCUTS {
        let jump = s.jump;
        grid = grid.child(
            div()
                .id(SharedString::from(format!("shortcut-{}", s.key)))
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
                .on_click(cx.listener(move |this, _, _, cx| this.jump(jump, cx)))
                .child(
                    div()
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
                                .child(s.title),
                        )
                        .child(
                            div()
                                .text_size(px(11.))
                                .text_color(rgb(tw::SLATE_500))
                                .child(s.detail),
                        ),
                )
                .child(icon("chevron-right", 15., tw::SLATE_500))
                .test_support(),
        );
    }
    card().child(heading("기능별 상세 설정")).child(grid)
}

fn field_sections(view: &SettingsView, lit: bool, cx: &mut Cx) -> Vec<Div> {
    let mut sections: Vec<(&'static str, Vec<&'static Field>)> = Vec::new();
    for f in schema::fields(view.tab) {
        match sections.iter_mut().find(|(s, _)| *s == f.section) {
            Some((_, list)) => list.push(f),
            None => sections.push((f.section, vec![f])),
        }
    }
    sections
        .into_iter()
        .map(|(title, fields)| {
            let flash = lit && view.flash_section == Some(title);
            let mut c =
                crate::highlight::paint(card(), flash, tw::VIOLET_500).child(heading(title));
            for f in fields {
                c = c.child(field_row(view, f, cx));
            }
            c
        })
        .collect()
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
                s = s.on_click(cx.listener(move |this, _, _, cx| this.toggle(key, cx)));
            }
            s.test_support().into_any_element()
        }
        Kind::Number { unit, .. } => {
            let current = f.current(&values);
            let mut dec = button(SharedString::from(format!("dec-{key}")), "−", false);
            let mut inc = button(SharedString::from(format!("inc-{key}")), "+", false);
            if enabled {
                dec = dec.on_click(cx.listener(move |this, _, _, cx| this.step(key, false, cx)));
                inc = inc.on_click(cx.listener(move |this, _, _, cx| this.step(key, true, cx)));
            }
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .when(!enabled, |d| d.opacity(0.4))
                .child(dec.test_support())
                .child(
                    div()
                        .id(SharedString::from(format!("value-{key}")))
                        .min_w(px(90.))
                        .text_center()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .child(format_number(&current, unit)),
                )
                .child(inc.test_support())
                .when(key.starts_with("volume") || key.ends_with("Volume"), |d| {
                    let muted = current.as_f64() == Some(0.);
                    let mut b = button(
                        SharedString::from(format!("mute-{key}")),
                        if muted {
                            "음소거 해제"
                        } else {
                            "음소거"
                        },
                        muted,
                    );
                    if enabled {
                        b = b
                            .on_click(cx.listener(move |this, _, _, cx| this.toggle_mute(key, cx)));
                    }
                    d.child(b.test_support())
                })
                .into_any_element()
        }
        Kind::Choice { options, .. } => {
            let current = f.current(&values);
            let mut list = div().flex().flex_wrap().gap(px(6.));
            for (value, label) in options {
                let value: &'static str = value;
                let mut b = button(
                    SharedString::from(format!("choice-{key}-{value}")),
                    *label,
                    current.as_str() == Some(value),
                );
                if enabled {
                    b = b.on_click(cx.listener(move |this, _, _, cx| this.choose(key, value, cx)));
                }
                list = list.child(b.test_support());
            }
            list.into_any_element()
        }
        Kind::NumberChoice { options, .. } => {
            let current = f.current(&values).as_i64();
            let mut list = div().flex().flex_wrap().gap(px(6.));
            // 목록에 없는 값(기존 앱에서 직접 적은 일수)은 따로 보인다.
            if let Some(v) = current.filter(|v| !options.iter().any(|(k, _)| k == v)) {
                list = list.child(
                    button(
                        SharedString::from(format!("choice-{key}-{v}")),
                        format!("{v}일 (가져온 값)"),
                        true,
                    )
                    .test_support(),
                );
            }
            for (value, label) in options {
                let value: i64 = *value;
                let mut b = button(
                    SharedString::from(format!("choice-{key}-{value}")),
                    *label,
                    current == Some(value),
                );
                if enabled {
                    b = b.on_click(
                        cx.listener(move |this, _, _, cx| this.choose_number(key, value, cx)),
                    );
                }
                list = list.child(b.test_support());
            }
            list.into_any_element()
        }
        Kind::Sound { .. } => sound_control(view, f, &values, enabled, cx).into_any_element(),
    };
    let vertical = matches!(
        f.kind,
        Kind::Choice { .. } | Kind::NumberChoice { .. } | Kind::Sound { .. }
    );
    let text = div()
        .flex()
        .flex_col()
        .gap(px(2.))
        .min_w_0()
        .flex_1()
        .child(div().text_size(px(13.)).child(f.label))
        .when(!f.help.is_empty(), |d| d.child(note(f.help)))
        .when(
            f.scope == Scope::Device && view.tab_has_both_scopes(),
            |d| d.child(note("이 PC에만 적용")),
        );
    if vertical {
        div()
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(text)
            .child(control)
    } else {
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(text)
            .child(control)
    }
}

/// 알림음 고르기: 지금 고른 이름 단추(누르면 목록)와 미리듣기.
fn sound_control(
    view: &SettingsView,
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
    let mut select = button(
        SharedString::from(format!("sound-{key}")),
        format!("{name} ▾"),
        false,
    );
    let mut preview = button(
        SharedString::from(format!("preview-{key}")),
        "▶ 미리듣기",
        false,
    );
    if enabled {
        select =
            select.on_click(cx.listener(move |this, _, _, cx| this.toggle_sound_list(key, cx)));
        preview = preview.on_click(cx.listener(move |this, _, _, cx| this.preview_sound(key, cx)));
    }
    let options = std::iter::once((NO_SOUND.to_string(), NONE_LABEL.to_string()))
        .chain(list.into_iter().map(|s| (s.file, s.name)));
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .when(!enabled, |d| d.opacity(0.4))
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(select.test_support())
                .child(preview.test_support()),
        )
        .when(view.sound_open == Some(key), |d| {
            d.child(
                div()
                    .flex()
                    .flex_wrap()
                    .gap(px(6.))
                    .children(options.enumerate().map(|(i, (file, label))| {
                        let on = file == current;
                        button(SharedString::from(format!("sound-{key}-{i}")), label, on)
                            .on_click(
                                cx.listener(move |this, _, _, cx| {
                                    this.choose_sound(key, &file, cx)
                                }),
                            )
                            .test_support()
                    })),
            )
        })
}

/// 에토스 화살표 미리보기 (기존 "화면 미리보기")
fn ethos_preview(cx: &mut Cx) -> Div {
    card()
        .child(heading("에토스 화면 미리보기"))
        .child(note(
            "지금 색·크기·거리로 게임 화면 가운데에 \"번개\"(12시) 화살표를 5초 보입니다. 게임이 켜져 있어야 보입니다.",
        ))
        .child(
            div().flex().child(
                button("preview-ethos", "화면 미리보기", true)
                    .on_click(cx.listener(|_, _, _, cx| crate::mechanic_alert::preview_ethos(cx)))
                    .test_support(),
            ),
        )
}

impl SettingsView {
    fn tab_has_both_scopes(&self) -> bool {
        let mut fields = schema::fields(self.tab);
        let first = fields.next().map(|f| f.scope);
        fields.any(|f| Some(f.scope) != first)
    }
}

fn exit_message(view: &SettingsView, cx: &mut Cx) -> Div {
    card()
        .child(heading("게임 종료 안내 문구"))
        .child(note(
            "게임 종료 리마인더에 보일 문구입니다. 선택 사항이며, 비워 두면 기본 안내가 보입니다.",
        ))
        .child(Input::new(&view.exit_message))
        .child(
            div().flex().child(
                button("exit-message-save", "적용", true)
                    .on_click(cx.listener(|this, _, _, cx| this.save_exit_message(cx)))
                    .test_support(),
            ),
        )
}

fn browser_home(view: &SettingsView, cx: &mut Cx) -> Div {
    card()
        .child(heading("브라우저 오버레이 홈 주소"))
        .child(note(
            "메뉴의 홈 단추와 처음 여는 브라우저 오버레이가 보여 줄 주소입니다. https://를 빼고 적어도 됩니다.",
        ))
        .child(Input::new(&view.home_url))
        .child(
            div().flex().child(
                button("home-url-save", "적용", true)
                    .on_click(cx.listener(|this, _, window, cx| this.save_home_url(window, cx)))
                    .test_support(),
            ),
        )
}

fn chat_log(view: &SettingsView, cx: &mut Cx) -> Div {
    let saved = DeviceSettings::values(cx)
        .get("chatLogPath")
        .and_then(Value::as_str)
        .map(str::to_string)
        .filter(|s| !s.trim().is_empty());
    card()
        .child(heading(super::LOG_FOLDER_SECTION))
        .child(note(
            "테일즈위버 채팅 로그(TWChatLog_*.html)가 쌓이는 폴더입니다. 비워 두면 기본 설치 위치를 읽습니다.",
        ))
        .child(Input::new(&view.log_path))
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(
                    button("log-path-save", "적용", true)
                        .on_click(cx.listener(|this, _, _, cx| this.save_log_path(cx)))
                        .test_support(),
                )
                .child(
                    button("log-path-default", "기본 위치로", false)
                        .on_click(
                            cx.listener(|this, _, window, cx| this.default_log_path(window, cx)),
                        )
                        .test_support(),
                ),
        )
        .child(
            div().id("log-path-current").child(note(format!(
                "지금 저장된 폴더: {}",
                saved.unwrap_or_else(|| format!("기본 위치 ({DEFAULT_LOG_DIR})"))
            ))),
        )
        .child(note("바꾼 폴더는 다음에 TWeak을 켤 때부터 읽습니다."))
}

fn hotkeys(view: &SettingsView, cx: &mut Cx) -> Div {
    let settings = AppSettings::get(cx);
    let unavailable = cx
        .try_global::<GameModelHandle>()
        .map(|h| h.0.read(cx).unavailable_hotkeys.clone())
        .unwrap_or_default();
    let mut c = card().child(heading("전역 단축키")).child(note(
        "Ctrl 또는 Alt를 함께 누르는 조합만 쓸 수 있습니다. 게임 창이나 TWeak 창이 앞에 있을 때만 동작하고, 다른 프로그램을 쓰는 동안에는 키를 가로채지 않습니다.",
    ));
    for action in HotkeyAction::ALL {
        let chord = settings
            .hotkeys
            .iter()
            .find(|(a, _)| *a == action)
            .map(|(_, c)| c.to_string());
        let capturing = view.capturing == Some(action);
        let status = if capturing {
            Some(("입력 대기 중", tw::VIOLET_300))
        } else if unavailable.contains(&action) {
            Some(("다른 프로그램이 사용 중", tw::RED_400))
        } else {
            None
        };
        c = c.child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(div().w(px(250.)).text_size(px(13.)).child(action.label()))
                .child(
                    div()
                        .id(SharedString::from(format!("chord-{}", action.key())))
                        .w(px(140.))
                        .text_size(px(13.))
                        .text_color(rgb(tw::SLATE_300))
                        .child(chord.unwrap_or_else(|| "등록 안 됨".into())),
                )
                .child(
                    button(
                        SharedString::from(format!("change-{}", action.key())),
                        "변경",
                        capturing,
                    )
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.start_capture(action, window, cx)
                    }))
                    .test_support(),
                )
                .child(
                    button(
                        SharedString::from(format!("unbind-{}", action.key())),
                        "해제",
                        false,
                    )
                    .on_click(cx.listener(move |this, _, _, cx| this.unbind_hotkey(action, cx)))
                    .test_support(),
                )
                .when_some(status, |el, (text, color)| {
                    el.child(div().text_size(px(11.)).text_color(rgb(color)).child(text))
                }),
        );
    }
    let mut c = c.child(
        div().flex().child(
            button("reset-hotkeys", "단축키 기본값으로", false)
                .on_click(cx.listener(|this, _, _, cx| this.reset_hotkeys(cx)))
                .test_support(),
        ),
    );
    if let Some(text) = AppSettings::load_notice(cx) {
        c = c.child(note(text.to_string()).text_color(rgb(tw::RED_400)));
    }
    if let Some(text) = AppSettings::last_save_error(cx) {
        c = c.child(note(text.to_string()).text_color(rgb(tw::RED_400)));
    }
    c
}

fn data(view: &SettingsView, cx: &mut Cx) -> Div {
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
        _ => "이 PC 설정은 TWeak에 저장되어 있습니다.".to_string(),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(12.))
        .child(
            card()
                .child(heading("기존 TW-Overlay 데이터"))
                .child(note(
                    "모험일지·프로필·숙제·설정을 TWeak으로 옮깁니다. 옮기기 전 원본을 백업 ZIP으로 남깁니다.",
                ))
                .child(
                    div().flex().gap(px(6.)).child(
                        button("open-import", "데이터 가져오기", true)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_feature(crate::features::import_wizard::ID, cx)
                            }))
                            .test_support(),
                    ),
                )
                .child(div().id("config-source").child(note(source)).test_support()),
        )
        .child(backup_card(view, cx))
        .child(
            card()
                .child(heading("프로필"))
                .child(note(
                    "프로필 추가·이름과 서버 바꾸기·순서·삭제, 미배정 기록 배정은 프로필 창에서 합니다.",
                ))
                .child(
                    div().flex().child(
                        button("open-profiles", "프로필 관리", false)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.open_feature(crate::features::profiles::ID, cx)
                            }))
                            .test_support(),
                    ),
                ),
        )
        .child(
            card()
                .child(heading("오버레이 위치"))
                .child(note(
                    "클릭 투과를 끄면 HUD를 끌어서 옮길 수 있습니다. 옮긴 위치는 게임 창을 기준으로 기억합니다.",
                ))
                .child(
                    div().flex().child(
                        button("reset-positions", "위치 초기화", false)
                            .on_click(cx.listener(|this, _, _, cx| this.reset_positions(cx)))
                            .test_support(),
                    ),
                ),
        )
}

/// 전체 데이터 백업·복구 (기존 설정 › 데이터의 "전체 데이터 백업 및 복구").
fn backup_card(view: &SettingsView, cx: &mut Cx) -> Div {
    let notice = cx
        .try_global::<crate::data_backup::DataBackup>()
        .and_then(|b| b.notice.clone());
    card()
        .child(heading("전체 데이터 백업 및 복구"))
        .child(note(
            "설정·프로필·모험일지·숙제·커스텀 알림음·글꼴을 ZIP 하나로 저장합니다. 복구하면 TWeak이 다시 시작되며, 복구 전 데이터는 데이터 폴더의 backups에 남깁니다.",
        ))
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
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(
                    button("backup-create", "백업 파일 만들기", true)
                        .on_click(cx.listener(|this, _, _, cx| this.pick_backup_target(cx)))
                        .test_support(),
                )
                .child(
                    button("backup-restore", "백업에서 복구", false)
                        .on_click(cx.listener(|this, _, _, cx| this.pick_backup_source(cx)))
                        .test_support(),
                ),
        )
        .when_some(view.restore_candidate.clone(), |c, path| {
            c.child(
                div()
                    .id("restore-confirm-box")
                    .flex()
                    .flex_col()
                    .gap(px(6.))
                    .p(px(10.))
                    .rounded(px(8.))
                    .bg(alpha(tw::AMBER_500, 0.12))
                    .child(note(format!(
                        "{}(으)로 복구하고 TWeak을 다시 시작할까요? 지금 데이터는 backups 폴더에 남깁니다.",
                        path.display()
                    )))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(
                                button("restore-confirm", "복구하고 다시 시작", true)
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.confirm_restore(cx)),
                                    )
                                    .test_support(),
                            )
                            .child(
                                button("restore-cancel", "취소", false)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.restore_candidate = None;
                                        cx.notify();
                                    }))
                                    .test_support(),
                            ),
                    )
                    .test_support(),
            )
        })
}

/// 버전·업데이트 상태 (기존 앱 정보 › 버전·업데이트)
fn update_card(cx: &mut Context<SettingsView>) -> Option<Div> {
    use crate::updater::State;
    let updater = crate::updater::Updater::try_global(cx)?;
    let state = updater.read(cx).state.clone();
    let (title, desc, error): (String, Option<String>, bool) = match &state {
        State::Idle => ("업데이트를 확인하지 않았습니다.".into(), None, false),
        State::Off(why) => (
            "업데이트를 확인하지 않습니다.".into(),
            Some(why.clone()),
            false,
        ),
        State::Store => (
            "Microsoft Store가 업데이트합니다.".into(),
            Some("\"업데이트 확인\"을 누르면 스토어의 업데이트 화면을 엽니다.".into()),
            false,
        ),
        State::Checking => ("업데이트 확인 중…".into(), None, false),
        State::Latest => ("최신 버전을 쓰고 있습니다.".into(), None, false),
        State::Available(o) => (
            format!(
                "{}새 버전 v{}이(가) 있습니다.",
                if o.mandatory { "[필수] " } else { "" },
                o.release.version
            ),
            (o.latest != o.release.version).then(|| {
                format!(
                    "가장 새 버전은 v{}입니다. 필수 버전을 먼저 설치합니다.",
                    o.latest
                )
            }),
            false,
        ),
        State::Downloading {
            offer,
            received,
            total,
        } => (
            format!(
                "v{} 받는 중… {}%",
                offer.release.version,
                if *total == 0 {
                    0
                } else {
                    received * 100 / total
                }
            ),
            None,
            false,
        ),
        State::Downloaded { offer, .. } => (
            format!(
                "v{}을(를) 받았습니다. 설치하고 다시 시작합니다.",
                offer.release.version
            ),
            None,
            false,
        ),
        State::Error(e) => ("업데이트하지 못했습니다.".into(), Some(e.clone()), true),
    };
    let notes = match &state {
        State::Available(o)
        | State::Downloading { offer: o, .. }
        | State::Downloaded { offer: o, .. } => Some(o.notes.clone()).filter(|n| !n.is_empty()),
        _ => None,
    };
    let action = match &state {
        State::Available(_) => Some(("update-download", "받아서 설치")),
        State::Downloaded { .. } => Some(("update-install", "다시 시작해 설치")),
        State::Checking | State::Downloading { .. } => None,
        _ => Some(("update-check", "업데이트 확인")),
    };
    Some(
        card()
            .child(heading("버전·업데이트"))
            .child(
                div()
                    .id("update-status")
                    .text_size(px(13.))
                    .text_color(rgb(if error { tw::RED_400 } else { tw::SLATE_200 }))
                    .child(title)
                    .test_support(),
            )
            .when_some(desc, |c, d| c.child(note(d)))
            .when_some(notes, |c, n| {
                c.child(
                    div()
                        .id("update-notes")
                        .max_h(px(220.))
                        .overflow_y_scroll()
                        .p(px(10.))
                        .rounded(px(8.))
                        .bg(alpha(tw::WHITE, 0.04))
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_300))
                        .whitespace_normal()
                        .child(n)
                        .test_support(),
                )
            })
            .when_some(action, |c, (id, label)| {
                c.child(
                    div().flex().child(
                        button(id, label, true)
                            .on_click(cx.listener(move |_, _, _, cx| match id {
                                "update-download" => crate::updater::download(cx),
                                "update-install" => crate::updater::install(cx),
                                _ => crate::updater::check(true, cx),
                            }))
                            .test_support(),
                    ),
                )
            }),
    )
}

fn about(view: &SettingsView, cx: &mut Context<SettingsView>) -> Div {
    // 로고를 3초 안에 7번 누르면 젤리삐 비 (기존 이스터 에그)
    let logo = div()
        .id("app-logo")
        .size(px(48.))
        .flex_none()
        .cursor_pointer()
        .child(
            img(std::sync::Arc::new(Image::from_bytes(
                ImageFormat::Png,
                crate::tray::ICON_PNG.to_vec(),
            )))
            .size_full()
            .object_fit(ObjectFit::Contain),
        )
        .on_click(cx.listener(|this, _, _, cx| {
            if this.logo_clicks.click(crate::recording::now_ms()) {
                crate::effect_stage::trigger(tw_core::effects::EffectKind::JellyRain, cx);
            }
        }))
        .test_support();
    card()
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(logo)
                .child(heading("TWeak")),
        )
        .child(
            div()
                .id("app-version")
                .text_size(px(13.))
                .child(format!("버전 {}", env!("CARGO_PKG_VERSION")))
                .test_support(),
        )
        .when_some(view.data_dir.clone(), |c, dir| {
            c.child(note(format!("데이터 폴더: {}", dir.display())))
        })
        .child(note(
            "테일즈위버 채팅 로그를 읽어 경험치·버프·숙제·모험일지를 정리해 보여 주는 도우미입니다.",
        ))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    button("open-guide", "사용 가이드", false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_doc(crate::features::docs::GUIDE_ID, cx)
                        }))
                        .test_support(),
                )
                .child(
                    button("open-notice", "업데이트 안내", false)
                        .on_click(cx.listener(|this, _, _, cx| {
                            this.open_doc(crate::features::docs::NOTICE_ID, cx)
                        }))
                        .test_support(),
                ),
        )
}
