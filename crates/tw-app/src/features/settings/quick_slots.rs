//! 환경 설정 › 창 › 퀵슬롯 (기존 `renderEditList`·`openIconPicker`).
//!
//! - 이름, 아이콘 또는 글자 하나, 주소, 외부 브라우저로 열지를 고치고 카드를 끌어 순서를 바꾼다.
//! - 고친 내용은 "저장 및 적용"을 누를 때 저장한다. 주소가 빈 칸은 버리고 `https://`가 없으면 붙인다.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use std::rc::Rc;

use gpui_kit::assets::IconName;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_store::launcher_settings::{QUICK_SLOTS_KEY, SlotDraft, slot_drafts, slots_value};

use crate::device_settings::DeviceSettings;
use crate::theme::{alpha, tw};
use crate::widgets::{button, check_mark, icon, note};

const ICON_COLUMNS: usize = 8;

struct Row {
    label: Entity<InputState>,
    url: Entity<InputState>,
    text: Entity<InputState>,
    icon: String,
    text_mode: bool,
    external: bool,
}

pub struct QuickSlotsEditor {
    rows: Vec<Row>,
    saved: Vec<SlotDraft>,
    /// 아이콘을 고르는 중인 칸
    picking: Option<usize>,
    pub(super) icon_query: Entity<InputState>,
    /// 설정 본문 스크롤 (슬롯을 더하면 맨 아래로, 기존 `addNewSlot`의 `scrollTo(scrollHeight)`)
    page: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

/// 끌고 있는 카드
struct DragSlot(usize);

struct Ghost(SharedString);

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(12.))
            .bg(rgb(crate::theme::PANEL))
            .border_1()
            .border_color(alpha(tw::PURPLE_500, 0.6))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .child(self.0.clone())
    }
}

type Cx<'a> = Context<'a, QuickSlotsEditor>;

/// 아이콘 파일 이름들 (`icons/book-open.svg` → `book-open`)
fn icon_names(query: &str) -> Vec<String> {
    let q = query.trim().to_lowercase().replace(' ', "-");
    IconName::ALL
        .iter()
        .map(|i| {
            let path = i.path();
            path.trim_start_matches("icons/")
                .trim_end_matches(".svg")
                .to_string()
        })
        .filter(|n| n.contains(&q) || n.replace('-', "").contains(&q))
        .collect()
}

impl QuickSlotsEditor {
    pub fn new(page: ScrollHandle, window: &mut Window, cx: &mut Cx) -> Self {
        let icon_query = cx.new(|cx| InputState::new(window, cx).placeholder("아이콘 검색..."));
        let subscriptions = vec![cx.subscribe(&icon_query, |_, _, e: &InputEvent, cx| {
            if matches!(e, InputEvent::Change) {
                cx.notify();
            }
        })];
        let saved = slot_drafts(&DeviceSettings::values(cx));
        Self {
            rows: saved.iter().map(|s| Self::row(s, window, cx)).collect(),
            saved,
            picking: None,
            icon_query,
            page,
            _subscriptions: subscriptions,
        }
    }

    fn row(slot: &SlotDraft, window: &mut Window, cx: &mut Cx) -> Row {
        let mut input = |value: &str, hint: &'static str| {
            let value = value.to_string();
            cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(hint)
                    .default_value(value)
            })
        };
        Row {
            label: input(&slot.label, "이름"),
            url: input(&slot.url, "https://"),
            // 기존 글자 아이콘 칸 `maxlength="1"`
            text: {
                let state = input(&slot.text, "L");
                state.update(cx, |s, cx| {
                    s.set_validator(|t, _| t.encode_utf16().count() <= 1, cx)
                });
                state
            },
            icon: slot.icon.clone(),
            text_mode: slot.text_mode,
            external: slot.external,
        }
    }

    pub fn drafts(&self, cx: &App) -> Vec<SlotDraft> {
        let text = |i: &Entity<InputState>| i.read(cx).value().to_string();
        self.rows
            .iter()
            .map(|r| SlotDraft {
                label: text(&r.label),
                icon: r.icon.clone(),
                url: text(&r.url),
                external: r.external,
                text_mode: r.text_mode,
                text: text(&r.text),
            })
            .collect()
    }

    pub fn is_dirty(&self, cx: &App) -> bool {
        self.drafts(cx) != self.saved
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Cx) -> Result<(), String> {
        let value = slots_value(&self.drafts(cx))?;
        DeviceSettings::set(cx, QUICK_SLOTS_KEY, Some(value))?;
        self.saved = slot_drafts(&DeviceSettings::values(cx));
        let saved = self.saved.clone();
        self.rows = saved.iter().map(|s| Self::row(s, window, cx)).collect();
        cx.notify();
        Ok(())
    }

    fn add(&mut self, window: &mut Window, cx: &mut Cx) {
        let slot = SlotDraft {
            label: "새 링크".into(),
            icon: "link".into(),
            ..Default::default()
        };
        self.rows.push(Self::row(&slot, window, cx));
        self.page.scroll_to_bottom();
        cx.notify();
    }

    fn set_text_mode(&mut self, i: usize, on: bool, window: &mut Window, cx: &mut Cx) {
        let row = &mut self.rows[i];
        row.text_mode = on;
        if on && row.text.read(cx).value().is_empty() {
            let first = row.label.read(cx).value().chars().next().unwrap_or('L');
            let value = first.to_uppercase().to_string();
            row.text.update(cx, |s, cx| s.set_value(value, window, cx));
        }
        cx.notify();
    }

    /// `from`을 `to` 자리로 옮긴다.
    pub fn move_slot(&mut self, from: usize, to: usize, cx: &mut Cx) {
        if from != to && from < self.rows.len() && to < self.rows.len() {
            let row = self.rows.remove(from);
            self.rows.insert(to, row);
            cx.notify();
        }
    }

    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.rows.len()
    }

    #[cfg(test)]
    pub fn url_input(&self, i: usize) -> Entity<InputState> {
        self.rows[i].url.clone()
    }

    fn card(&self, i: usize, cx: &mut Cx) -> AnyElement {
        let row = &self.rows[i];
        let caption = |text: &'static str| {
            div()
                .mb(px(4.))
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_500))
                .child(text)
        };
        let mode = |id: &'static str, label: &'static str, text_mode: bool, cx: &mut Cx| {
            let on = row.text_mode == text_mode;
            div()
                .id((id, i))
                .flex_1()
                .py(px(4.))
                .rounded(px(4.))
                .text_center()
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .cursor_pointer()
                .when(on, |d| {
                    // 기존 `bg-purple-600 text-white shadow-lg shadow-purple-900/40`
                    d.bg(rgb(tw::PURPLE_600)).text_color(rgb(tw::WHITE)).shadow(
                        crate::theme::tinted_shadow(crate::theme::Shadow::Lg, tw::PURPLE_900, 0.4),
                    )
                })
                .when(!on, |d| d.text_color(rgb(tw::SLATE_500)))
                .child(label)
                .key_click()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.set_text_mode(i, text_mode, window, cx)
                }))
                .test_support()
        };
        let mark: AnyElement = if row.text_mode {
            div()
                .w(px(44.))
                .child(Input::new(&row.text).no_menu())
                .into_any_element()
        } else {
            div()
                .id(("slot-icon", i))
                .size(px(40.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(12.))
                .border_1()
                .border_color(alpha(tw::PURPLE_500, 0.3))
                .bg(alpha(tw::PURPLE_500, 0.1))
                .hover(|s| s.border_color(rgb(tw::PURPLE_500)))
                .cursor_pointer()
                .child(icon(&row.icon, 20., tw::PURPLE_400))
                .key_click()
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.icon_query
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    this.picking = Some(i);
                    cx.notify();
                }))
                .test_support()
                .into_any_element()
        };
        let label: SharedString = row.label.read(cx).value();
        let external = row.external;
        div()
            .w(relative(0.5))
            .p(px(8.))
            .child(
                div()
                    .id(("slot-card", i))
                    .group("slot")
                    .relative()
                    .flex()
                    .flex_col()
                    .gap(px(16.))
                    .p(px(20.))
                    .rounded(px(16.))
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.1))
                    .bg(alpha(tw::WHITE, 0.05))
                    .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                    .on_drag(DragSlot(i), move |_, _, _, cx| {
                        let label = label.clone();
                        cx.new(|_| Ghost(label))
                    })
                    .drag_over::<DragSlot>(|s, _, _, _| {
                        s.border_color(rgb(tw::PURPLE_500))
                            .bg(alpha(tw::PURPLE_500, 0.1))
                    })
                    .on_drop(
                        cx.listener(move |this, d: &DragSlot, _, cx| this.move_slot(d.0, i, cx)),
                    )
                    .child(
                        div()
                            .flex()
                            .items_end()
                            .gap(px(12.))
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(caption("라벨"))
                                    .child(no_drag(Input::new(&row.label).no_menu())),
                            )
                            .child(
                                div()
                                    .w(px(104.))
                                    .flex()
                                    .gap(px(4.))
                                    .p(px(4.))
                                    .mb(px(2.))
                                    .rounded(px(8.))
                                    .bg(alpha(tw::BLACK, 0.4))
                                    .child(mode("slot-mode-icon", "아이콘", false, cx))
                                    .child(mode("slot-mode-text", "글자", true, cx)),
                            )
                            .child(mark),
                    )
                    .child(
                        div()
                            .child(caption("URL"))
                            .child(no_drag(Input::new(&row.url).no_menu())),
                    )
                    .child(
                        div()
                            .id(("slot-external", i))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            // 원본 `label.cursor-pointer`: 평소 화살표, 누르는 동안만 손가락
                            .cursor_pointer()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_500))
                            .hover(|s| s.text_color(rgb(tw::SLATE_300)))
                            .child(check_mark(external, 16., tw::PURPLE_600))
                            .child("외부 브라우저로 열기")
                            .key_click()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.rows[i].external ^= true;
                                cx.notify();
                            }))
                            .test_support(),
                    )
                    .child(
                        div()
                            .id(("slot-remove", i))
                            .absolute()
                            .top(px(-12.))
                            .right(px(-12.))
                            .size(px(32.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .border_2()
                            .border_color(rgb(tw::SLATE_900))
                            .bg(rgb(tw::RED_500))
                            .opacity(0.)
                            .group_hover("slot", |s| s.opacity(1.))
                            .cursor_pointer()
                            .child(icon("trash-2", 16., tw::WHITE))
                            .key_click()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.rows.remove(i);
                                cx.notify();
                            }))
                            .test_support(),
                    )
                    .test_support(),
            )
            .into_any_element()
    }

    fn picker(&self, slot: usize, window: &Window, cx: &mut Cx) -> AnyElement {
        let query = self.icon_query.read(cx).value().to_string();
        let names = Rc::new(icon_names(&query));
        let count = names.len();
        let view = cx.entity();
        let screen = window.viewport_size();
        let grid =
            uniform_list(
                "icon-grid",
                count.div_ceil(ICON_COLUMNS),
                move |range, _, _| {
                    range
                        .map(|line| {
                            let start = line * ICON_COLUMNS;
                            let end = (start + ICON_COLUMNS).min(names.len());
                            div().flex().gap(px(8.)).pb(px(8.)).children(
                                names[start..end].iter().map(|name| {
                                    let (view, picked) = (view.clone(), name.clone());
                                    div()
                                        .id(SharedString::from(format!("icon-{name}")))
                                        .size(px(40.))
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .rounded(px(12.))
                                        .cursor_pointer()
                                        .hover(|s| s.bg(alpha(tw::PURPLE_500, 0.2)))
                                        .child(icon(name, 20., tw::SLATE_400))
                                        .key_click()
                                        .on_click(move |_, _, cx| {
                                            view.update(cx, |this, cx| {
                                                if let Some(row) = this.rows.get_mut(slot) {
                                                    row.icon = picked.clone();
                                                }
                                                this.picking = None;
                                                cx.notify();
                                            })
                                        })
                                        .test_support()
                                }),
                            )
                        })
                        .collect::<Vec<_>>()
                },
            )
            .flex_1()
            .min_h_0();
        let panel = div()
            .id("icon-picker")
            .w(px(440.))
            .h(px(500.).min(screen.height - px(40.)))
            .flex()
            .flex_col()
            .gap(px(12.))
            .p(px(24.))
            .rounded(px(24.))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.1))
            .bg(rgb(crate::theme::PANEL))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::WHITE))
                    .child("아이콘 선택")
                    .child(
                        div()
                            .id("icon-picker-close")
                            .p(px(4.))
                            .cursor_pointer()
                            .child(icon("x", 18., tw::SLATE_400))
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.picking = None;
                                cx.notify();
                            }))
                            .test_support(),
                    ),
            )
            .child(Input::new(&self.icon_query).no_menu())
            .child(note(if query.trim().is_empty() {
                format!("전체 {count}개 아이콘")
            } else {
                format!("{count}개의 아이콘 발견")
            }))
            .when(count == 0, |d| d.child(note("검색 결과가 없습니다.")))
            .child(grid)
            .test_support();
        deferred(
            anchored().position(point(px(0.), px(0.))).child(
                div()
                    .w(screen.width)
                    .h(screen.height)
                    .occlude()
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(alpha(tw::BLACK, 0.7))
                    .child(panel),
            ),
        )
        .with_priority(3)
        .into_any_element()
    }
}

/// 입력 칸을 끌어도 카드가 끌려가지 않게 한다 (기존 `stopPropagation`).
fn no_drag(el: impl IntoElement) -> Div {
    div()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .child(el)
}

impl Render for QuickSlotsEditor {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let cards: Vec<_> = (0..self.rows.len()).map(|i| self.card(i, cx)).collect();
        let picker = self.picking.map(|i| self.picker(i, window, cx));
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(16.))
                    .child(
                        div()
                            .flex_1()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .text_size(px(18.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::WHITE))
                            .child(crate::widgets::icon("layout-grid", 20., tw::PURPLE_500))
                            .child("퀵슬롯 관리"),
                    )
                    .child(note("슬롯을 드래그하여 순서를 바꿀 수 있습니다."))
                    .child(
                        button("slot-add", "+ 슬롯 추가", false)
                            .key_click()
                            .on_click(cx.listener(|this, _, window, cx| this.add(window, cx)))
                            .test_support(),
                    ),
            )
            .child(div().flex().flex_wrap().m(px(-8.)).children(cards))
            .children(picker)
    }
}
