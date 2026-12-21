//! 환경 설정 › 채팅 › 탭·채널·제외 필터 편집 (기존 `settings.html`의 "오버레이 상단 기본 탭 표시",
//! "통합 탭 노출 채널 선택", "사용자 정의(커스텀) 탭 관리", "채팅 오버레이 제외 필터").
//!
//! - 모두 이 PC 설정이고 누르는 즉시 저장한다. 채팅 창은 설정이 바뀌면 바로 다시 거른다([`crate::chat_board`]).
//! - 기본 탭: 체크한 탭만 채팅 창 위에 보인다. 모두 끄면 통합 탭이 남는다.
//! - 통합 탭 채널: 체크한 채널만 통합 탭에 보인다.
//! - 사용자 정의 탭: 이름(10글자까지)과 채널(하나 이상)을 고르고 "탭 추가". 시스템 채널을 넣으면 시스템 메시지
//!   색을 고를 수 있다(하나도 안 고르면 모두). 삭제는 한 번 더 눌러 확인한다.
//! - 제외 필터: 일반 문구는 5글자 이상, 정규식은 `/패턴/i` 또는 `regex:패턴`. 같은 문구는 다시 넣지 않는다.
//! - 규칙: [`tw_store::chat_settings`]의 편집 함수.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use serde_json::Value;
use tw_core::chat_feed::{BUILT_IN_TABS, Channel, tab_label};
use tw_store::chat_settings::{
    self, BLACKLIST_KEY, CUSTOM_TABS_KEY, SELECTED_CHANNELS_KEY, SYSTEM_COLORS, VISIBLE_TABS_KEY,
    custom_tabs,
};

use crate::device_settings::DeviceSettings;
use crate::recording::now_ms;
use crate::theme::{alpha, tw};
use crate::widgets::{TipExt as _, button, card, check_mark, heading, icon, note};

/// 쪽마다 보일 부분
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListsPart {
    Tabs,
    Filters,
}

pub struct ChatListsEditor {
    part: ListsPart,
    pub filter_input: Entity<InputState>,
    pub tab_name: Entity<InputState>,
    /// 새 탭에 넣을 채널 (고르는 중)
    pub draft_channels: Vec<String>,
    /// 새 탭에 넣을 시스템 메시지 색 (처음엔 모두)
    pub draft_colors: Vec<String>,
    /// 한 번 더 누르면 지울 사용자 탭
    pub delete_confirm: Option<String>,
    pub message: Option<(SharedString, bool)>,
    _subscriptions: Vec<Subscription>,
}

type Cx<'a> = Context<'a, ChatListsEditor>;

impl ChatListsEditor {
    /// 아직 더하지 않은 탭 이름·차단어가 있는지
    /// 작성 중인 사용자 정의 탭 (기존 `hasPendingCustomChatTabDraft`: 이름이나 고른 채널이 있다)
    pub fn has_tab_draft(&self, cx: &App) -> bool {
        !self.tab_name.read(cx).value().trim().is_empty() || !self.draft_channels.is_empty()
    }

    pub fn has_input(&self, cx: &App) -> bool {
        [&self.filter_input, &self.tab_name]
            .iter()
            .any(|i| !i.read(cx).value().trim().is_empty())
            || !self.draft_channels.is_empty()
    }

    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        let filter_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("제외할 문구(5자 이상) 또는 정규식(/패턴/i) 입력...")
        });
        let tab_name = cx.new(|cx| {
            InputState::new(window, cx).placeholder("새 탭 이름 입력 (예: 거래+귓, 사냥용)...")
        });
        let subscriptions = vec![
            // 기존 `#custom-tab-name-input maxlength="10"`
            crate::widgets::limit::max_length(&tab_name, 10, window, cx),
            cx.observe_global::<DeviceSettings>(|_, cx| cx.notify()),
            cx.subscribe_in(
                &filter_input,
                window,
                |this, _, e: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = e {
                        this.add_filter(window, cx);
                    }
                },
            ),
        ];
        Self {
            part: ListsPart::Tabs,
            filter_input,
            tab_name,
            draft_channels: Vec::new(),
            draft_colors: SYSTEM_COLORS.map(|(id, ..)| id.to_string()).to_vec(),
            delete_confirm: None,
            message: None,
            _subscriptions: subscriptions,
        }
    }

    pub fn show(&mut self, part: ListsPart, cx: &mut Cx) {
        self.part = part;
        cx.notify();
    }

    fn save(&mut self, key: &str, value: Value, cx: &mut Cx) -> bool {
        match DeviceSettings::set(cx, key, Some(value)) {
            Ok(()) => true,
            Err(e) => {
                self.message = Some((e.into(), true));
                cx.notify();
                false
            }
        }
    }

    pub fn toggle_visible_tab(&mut self, tab: &str, cx: &mut Cx) {
        let v = chat_settings::toggle_visible_tab(&DeviceSettings::values(cx), tab);
        self.save(VISIBLE_TABS_KEY, v, cx);
    }

    pub fn toggle_channel(&mut self, channel: &str, cx: &mut Cx) {
        let v = chat_settings::toggle_selected_channel(&DeviceSettings::values(cx), channel);
        self.save(SELECTED_CHANNELS_KEY, v, cx);
    }

    pub fn add_filter(&mut self, window: &mut Window, cx: &mut Cx) {
        let text = self.filter_input.read(cx).value().to_string();
        // 기존: 빈 칸이면 아무 말 없이 넘긴다.
        if text.trim().is_empty() {
            return;
        }
        match chat_settings::add_blacklist(&DeviceSettings::values(cx), &text) {
            Ok(v) => {
                if self.save(BLACKLIST_KEY, v, cx) {
                    self.filter_input
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    self.message = None;
                }
            }
            Err(e) => {
                // 중복이면 입력을 비운다 (기존과 같다).
                if e.contains("이미") {
                    self.filter_input
                        .update(cx, |s, cx| s.set_value("", window, cx));
                } else {
                    // 기존: 잘못된 문구·정규식이면 입력 칸에 다시 초점
                    self.filter_input.update(cx, |s, cx| s.focus(window, cx));
                }
                self.message = Some((e.into(), true));
            }
        }
        cx.notify();
    }

    pub fn remove_filter(&mut self, index: usize, cx: &mut Cx) {
        let v = chat_settings::remove_blacklist(&DeviceSettings::values(cx), index);
        self.save(BLACKLIST_KEY, v, cx);
    }

    pub fn toggle_draft_channel(&mut self, channel: &str, cx: &mut Cx) {
        toggle(&mut self.draft_channels, channel);
        cx.notify();
    }

    pub fn toggle_draft_color(&mut self, color: &str, cx: &mut Cx) {
        toggle(&mut self.draft_colors, color);
        cx.notify();
    }

    pub fn add_tab(&mut self, window: &mut Window, cx: &mut Cx) {
        let values = DeviceSettings::values(cx);
        let existing = custom_tabs(values.get(CUSTOM_TABS_KEY));
        let mut ms = now_ms();
        while existing.iter().any(|t| t.id == format!("custom_{ms}")) {
            ms += 1;
        }
        let name = self.tab_name.read(cx).value().to_string();
        match chat_settings::add_custom_tab(
            &values,
            &name,
            &self.draft_channels,
            &self.draft_colors,
            &format!("custom_{ms}"),
        ) {
            Ok(v) => {
                if self.save(CUSTOM_TABS_KEY, v, cx) {
                    self.tab_name
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    self.draft_channels.clear();
                    self.message = Some((
                        format!("'{}' 탭을 추가했습니다.", name.trim()).into(),
                        false,
                    ));
                }
            }
            Err(e) => {
                // 기존: 이름이 비었으면 이름 칸에 초점
                if name.trim().is_empty() {
                    self.tab_name.update(cx, |s, cx| s.focus(window, cx));
                }
                self.message = Some((e.into(), true));
            }
        }
        cx.notify();
    }

    /// 첫 번째는 확인을 묻고, 두 번째에 지운다.
    pub fn delete_tab(&mut self, id: String, cx: &mut Cx) {
        if self.delete_confirm.as_deref() != Some(id.as_str()) {
            self.delete_confirm = Some(id);
            cx.notify();
            return;
        }
        self.delete_confirm = None;
        let v = chat_settings::remove_custom_tab(&DeviceSettings::values(cx), &id);
        self.save(CUSTOM_TABS_KEY, v, cx);
        cx.notify();
    }
}

fn toggle(list: &mut Vec<String>, key: &str) {
    if let Some(i) = list.iter().position(|k| k == key) {
        list.remove(i);
    } else {
        list.push(key.to_string());
    }
}

/// 칩 모양 체크 (기존 `bg-black/40 px-2.5 py-1 rounded-lg border-white/5` 안 체크박스)
pub(super) fn check(id: SharedString, label: impl Into<SharedString>, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(6.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(8.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_300))
        .child(check_mark(on, 13., tw::INDIGO_500))
        .child(label.into())
}

/// 통합 탭 채널 칸 (기존 `p-2 bg-black/10 rounded-lg` 안 `font-bold hover:text-white` 체크)
fn channel_cell(id: SharedString, label: &'static str, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(8.))
        .p(px(8.))
        .rounded(px(8.))
        .bg(alpha(tw::BLACK, 0.1))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .cursor_pointer()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_300))
        .hover(|s| s.text_color(rgb(tw::WHITE)))
        .child(check_mark(on, 16., 0x4f46e5))
        .child(label)
}

fn channel_label(key: &str) -> &'static str {
    Channel::from_key(key).map_or("?", Channel::badge)
}

impl Render for ChatListsEditor {
    fn render(&mut self, _window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let values = DeviceSettings::values(cx);
        let visible = chat_settings::visible_tabs(&values);
        let channels = chat_settings::selected_channels(&values);
        let filters = chat_settings::blacklist(&values);
        let tabs = custom_tabs(values.get(CUSTOM_TABS_KEY));

        let tab_row = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(BUILT_IN_TABS.map(|tab| {
                let label = tab_label(tab);
                check(
                    format!("visible-tab-{tab}").into(),
                    label,
                    visible.iter().any(|t| t == tab),
                )
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_visible_tab(tab, cx)))
                .test_support()
            }));
        let channel_row = div()
            .grid()
            .grid_cols(3)
            .gap(px(8.))
            .children(Channel::ALL.map(|c| {
                let key = c.key();
                channel_cell(
                    format!("basic-channel-{key}").into(),
                    c.badge(),
                    channels.iter().any(|k| k == key),
                )
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_channel(key, cx)))
                .test_support()
            }));

        let draft_row = div()
            .flex()
            .flex_wrap()
            .gap(px(8.))
            .children(Channel::ALL.map(|c| {
                let key = c.key();
                check(
                    format!("new-tab-channel-{key}").into(),
                    c.badge(),
                    self.draft_channels.iter().any(|k| k == key),
                )
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_draft_channel(key, cx)))
                .test_support()
            }));
        let with_system = self.draft_channels.iter().any(|c| c == "system");
        // 기존 `#custom-tab-sys-colors-area`: 색 점이 붙은 체크 칸, 올리면 예시 풍선
        let colors = div()
            .grid()
            .grid_cols(3)
            .gap(px(8.))
            .children(SYSTEM_COLORS.map(|(id, label, rgb_, sample)| {
                let on = self.draft_colors.iter().any(|c| c == id);
                div()
                    .id(SharedString::from(format!("new-tab-color-{id}")))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .p(px(6.))
                    .rounded(px(8.))
                    .bg(alpha(tw::BLACK, 0.3))
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.05))
                    .cursor_pointer()
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_300))
                    .child(check_mark(on, 14., rgb_))
                    .child(div().size(px(10.)).flex_none().rounded_full().bg(rgb(rgb_)))
                    .child(div().min_w_0().child(label))
                    .tip(sample)
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_draft_color(id, cx)))
                    .test_support()
            }));
        let tab_list =
            tabs.iter().enumerate().map(|(i, t)| {
                let id = t.id.clone();
                let confirming = self.delete_confirm.as_deref() == Some(t.id.as_str());
                let color_badges = if t.channels.iter().any(|c| c == "system")
                    && !t.system_color_filters.is_empty()
                    && t.system_color_filters.len() < 6
                {
                    t.system_color_filters.clone()
                } else {
                    Vec::new()
                };
                div()
                    .id(("custom-tab", i))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(10.))
                    .py(px(6.))
                    .rounded(px(8.))
                    .bg(crate::theme::alpha(tw::WHITE, 0.03))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .child(t.name.clone()),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .flex_wrap()
                            .gap(px(4.))
                            .children(t.channels.iter().map(|c| {
                                badge(channel_label(c), tw::INDIGO_500, tw::INDIGO_300, 10.)
                            }))
                            .children(color_badges.iter().enumerate().filter_map(|(k, c)| {
                                SYS_COLOR_BADGES.iter().find(|(id, ..)| id == c).map(
                                    |(_, label, base, fg, desc)| {
                                        div()
                                            .id(SharedString::from(format!("tab-{i}-color-{k}")))
                                            .cursor(crate::window_look::HELP_CURSOR)
                                            .child(badge(label, *base, *fg, 9.))
                                            .tip(*desc)
                                    },
                                )
                            })),
                    )
                    .map(|row| {
                        let delete = cx.listener(move |this: &mut Self, _: &ClickEvent, _, cx| {
                            this.delete_tab(id.clone(), cx)
                        });
                        if confirming {
                            // 기존 `confirm("'이름' 탭을 삭제하시겠습니까?")`
                            row.child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(rgb(tw::ROSE_400))
                                    .child(format!("'{}' 탭을 삭제하시겠습니까?", t.name)),
                            )
                            .child(
                                button(("custom-tab-delete", i), "삭제", true)
                                    .key_click()
                                    .on_click(delete)
                                    .test_support(),
                            )
                            .child(
                                button(("custom-tab-cancel", i), "취소", false)
                                    .key_click()
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.delete_confirm = None;
                                        cx.notify();
                                    }))
                                    .test_support(),
                            )
                        } else {
                            // 기존 휴지통 단추 (`text-slate-400 hover:text-rose-400 hover:bg-white/5`)
                            row.child(
                                div()
                                    .id(("custom-tab-delete", i))
                                    .group("custom-tab-delete")
                                    .p(px(4.))
                                    .rounded(px(4.))
                                    .cursor_pointer()
                                    .hover(|s| s.bg(crate::theme::alpha(tw::WHITE, 0.05)))
                                    .child(
                                        icon("trash-2", 14., tw::SLATE_400)
                                            .group_hover("custom-tab-delete", |s| {
                                                s.text_color(rgb(tw::ROSE_400))
                                            }),
                                    )
                                    .key_click()
                                    .on_click(delete)
                                    .tip("탭 삭제")
                                    .test_support(),
                            )
                        }
                    })
            });
        let filter_list = filters.iter().enumerate().map(|(i, f)| {
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .px(px(8.))
                .py(px(2.))
                .rounded(px(999.))
                .border_1()
                .border_color(crate::theme::alpha(tw::ROSE_400, 0.3))
                .text_size(px(12.))
                .text_color(rgb(tw::ROSE_400))
                .child(f.clone())
                .child(
                    div()
                        .id(("filter-remove", i))
                        .cursor_pointer()
                        .child("×")
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.remove_filter(i, cx)))
                        .test_support(),
                )
        });

        let body = div().flex().flex_col().gap(px(20.));
        let body = match self.part {
            ListsPart::Tabs => body
                .child(
                card()
                    .child(heading("오버레이 상단 기본 탭 표시"))
                    .child(note("체크한 기본 탭만 채팅 오버레이 상단에 표시합니다. 모두 해제하면 통합 탭이 자동으로 유지됩니다."))
                    .child(tab_row),
            )
                .child(
                card()
                    .child(heading("통합 탭 노출 채널 선택"))
                    .child(note("체크한 채널만 통합 탭에 보입니다."))
                    .child(channel_row),
            )
                .child(
                card()
                    .child(heading("사용자 정의(커스텀) 탭 관리"))
                    .child(note("선택한 채널들을 하나의 새 탭으로 묶습니다. 탭 이름을 입력하고 반드시 ‘탭 추가’를 눌러 주세요."))
                    // 기존 탭 추가 입력 상자 (`p-3.5 bg-black/30 rounded-xl border-white/5`)
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .p(px(14.))
                            .rounded(px(12.))
                            .bg(alpha(tw::BLACK, 0.3))
                            .border_1()
                            .border_color(alpha(tw::WHITE, 0.05))
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap(px(8.))
                                    .child(div().flex_1().child(Input::new(&self.tab_name).no_menu()))
                                    .child(
                                        div()
                                            .id("custom-tab-add")
                                            .flex()
                                            .flex_none()
                                            .items_center()
                                            .gap(px(4.))
                                            .px(px(16.))
                                            .py(px(6.))
                                            .rounded(px(12.))
                                            .bg(rgb(tw::INDIGO_600))
                                            .shadow(crate::theme::shadow(
                                                crate::theme::Shadow::Sm,
                                            ))
                                            .hover(|s| s.bg(rgb(tw::INDIGO_500)))
                                            .cursor_pointer()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(tw::WHITE))
                                            .child(icon("plus", 14., tw::WHITE))
                                            .child("탭 추가")
                                            .key_click().on_click(cx.listener(|this, _, window, cx| this.add_tab(window, cx)))
                                            .test_support(),
                                    ),
                            )
                            .child(
                                div()
                                    // `text-[10px]`·`text-[11px]`는 style.css 최소 12px 규칙으로 12px
                                    .text_size(px(12.))
                                    .text_color(alpha(tw::INDIGO_300, 0.8))
                                    .child("이름과 채널을 선택한 뒤 탭 추가를 눌러야 등록됩니다. 작성 중인 내용은 즉시 적용 버튼만 눌러도 사라지지 않습니다."),
                            )
                            .child(
                                div()
                                    .flex()
                                    .flex_col()
                                    .gap(px(6.))
                                    .child(
                                        div()
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::BOLD)
                                            .text_color(rgb(tw::SLATE_400))
                                            .child("포함할 채널 선택:"),
                                    )
                                    .child(draft_row),
                            )
                            .when(with_system, |d| {
                                d.child(
                                    div()
                                        .flex()
                                        .flex_col()
                                        .gap(px(8.))
                                        .p(px(10.))
                                        .rounded(px(12.))
                                        .bg(alpha(tw::BLACK, 0.4))
                                        .border_1()
                                        .border_color(alpha(tw::INDIGO_500, 0.2))
                                        .child(
                                            div()
                                                .flex()
                                                .items_center()
                                                .gap(px(4.))
                                                .text_size(px(12.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(rgb(tw::INDIGO_300))
                                                .child(icon("palette", 12., tw::INDIGO_300))
                                                .child("포함할 시스템 메시지 색상 선택:"),
                                        )
                                        .child(colors),
                                )
                            }),
                    )
                    .when(tabs.is_empty(), |d| {
                        // 기존 `text-xs text-slate-500 p-2 text-center bg-black/20 rounded-lg`
                        d.child(
                            div()
                                .p(px(8.))
                                .rounded(px(8.))
                                .bg(alpha(tw::BLACK, 0.2))
                                .text_center()
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_500))
                                .child("등록된 커스텀 탭이 없습니다. 상단에서 원하는 탭을 추가해보세요."),
                        )
                    })
                    .children(tab_list),
            ),
            ListsPart::Filters => body
                .child(
                card()
                    .child(heading("채팅 오버레이 제외 필터"))
                    .child(note("등록된 문구가 포함된 메시지는 채팅 오버레이에만 표시되지 않습니다. (다른 기능에는 영향 없음)"))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.))
                            .child(div().flex_1().child(Input::new(&self.filter_input).no_menu()))
                            .child(
                                button("filter-add", "추가", true)
                                    .key_click().on_click(cx.listener(|this, _, window, cx| this.add_filter(window, cx)))
                                    .test_support(),
                            ),
                    )
                    .child(if filters.is_empty() {
                        note("등록된 제외 필터가 없습니다. (최소 5글자 이상)")
                    } else {
                        div().flex().flex_wrap().gap(px(6.)).children(filter_list)
                    })
                    .child(note("* 부분 일치 / 정규식(Regex) 지원: 일반 문구는 최소 5글자 이상, 정규식은 /패턴/i 형태로 등록할 수 있습니다. (예: /남은 공격 횟수/, /\\[엘소\\s*\\d+\\]/i)"))
                    .child(note("* 일반·시스템·클럽 등 채팅 종류 구분 없이 등록된 문구/정규식에 매칭되는 모든 채팅에 적용됩니다.")),
            ),
        };
        body.when_some(self.message.clone(), |d, (text, error)| {
            d.child(
                div()
                    .id("chat-lists-message")
                    .text_size(px(12.))
                    .text_color(rgb(if error { tw::RED_400 } else { tw::EMERALD_400 }))
                    .child(text)
                    .test_support(),
            )
        })
    }
}

/// 기존 배지: `bg-{색}-500/20 text-{색}-300 border-{색}-500/30 font-semibold px-1.5 py-0.5 rounded`
fn badge(text: &str, base: u32, fg: u32, size: f32) -> Div {
    div()
        .px(px(6.))
        .py(px(2.))
        .rounded(px(4.))
        .border_1()
        .border_color(crate::theme::alpha(base, 0.3))
        .bg(crate::theme::alpha(base, 0.2))
        .text_size(px(size))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(fg))
        .child(text.to_string())
}

/// 기존 `SYS_COLOR_LABELS`: 색 ID → (배지 글, 바탕색, 글자색, 풍선 설명)
const SYS_COLOR_BADGES: [(&str, &str, u32, u32, &str); 6] = [
    (
        "purple",
        "보라",
        tw::PURPLE_500,
        tw::PURPLE_300,
        "보라색: 경험치 획득, 버프, 소모품, 코어 발동",
    ),
    (
        "yellow",
        "노랑",
        0xeab308,
        0xfde047,
        "노란색: 아이템 획득(득템), 긴급 공지, 핫타임",
    ),
    (
        "red",
        "빨강",
        0xf43f5e,
        0xfda4af,
        "붉은색: 시스템 공지, 단축키 팁, 거래소 안내",
    ),
    (
        "green",
        "초록",
        tw::EMERALD_500,
        0x6ee7b7,
        "초록색: 남은 공격 횟수, 던전 진행, 상태이상, 앰플",
    ),
    (
        "blue",
        "파랑",
        tw::SKY_500,
        tw::SKY_300,
        "파란색: 인게임 채팅로그 기능 알림 등",
    ),
    (
        "gray",
        "흰색/회색",
        tw::SLATE_500,
        tw::SLATE_300,
        "흰색/회색: 보스 기믹 대사, NPC 일반 대사, SEED 획득",
    ),
];
