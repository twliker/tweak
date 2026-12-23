//! 프로필 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_store::profile_overview::{PendingBadge, PendingDetails};
use tw_store::profiles::PendingSession;

use super::model;
use super::{Dialog, ProfilesView};
use crate::icons::icon_path;
use crate::profiles_source::{PAGE_SIZE, ProfileEntry, ProfilesSnapshot};
use crate::recording::{self, server_name};
use crate::theme::{alpha, tw};
use crate::widgets::{DragRow, Select, TipExt as _, drag_handle_with, drop_row};
use crate::window_frame::window_header;

type Cx<'a> = Context<'a, ProfilesView>;

fn icon(name: &str, size: f32, color: u32) -> Svg {
    svg()
        .path(icon_path(name))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    primary: bool,
) -> Stateful<Div> {
    // 기존 `.ui-button`(프로필 창은 32px 높이·12px 글자), 주 단추는 `.ui-button-primary`
    div()
        .id(id)
        .min_h(px(32.))
        .flex()
        .items_center()
        .justify_center()
        .px(px(10.))
        .py(px(5.))
        .rounded(px(12.))
        .border_1()
        .flex_none()
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .whitespace_nowrap()
        .cursor_pointer()
        .when(primary, |d| {
            d.bg(rgb(tw::PURPLE_600))
                .border_color(alpha(tw::WHITE, 0.))
                .text_color(rgb(tw::WHITE))
                .shadow(vec![BoxShadow {
                    color: alpha(0x581c87, 0.2).into(),
                    offset: point(px(0.), px(4.)),
                    blur_radius: px(12.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .hover(|s| s.bg(rgb(tw::PURPLE_500)))
        })
        .when(!primary, |d| {
            d.bg(alpha(tw::WHITE, 0.03))
                .border_color(alpha(tw::WHITE, 0.12))
                .text_color(rgb(tw::SLATE_300))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
        })
        .child(label.into())
}

fn card() -> Div {
    div()
        .p(px(14.))
        .rounded(px(12.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .flex()
        .flex_col()
        .gap(px(10.))
}

fn heading(icon_name: &str, text: &'static str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(14.))
        .font_weight(FontWeight::BOLD)
        .child(icon(icon_name, 15., tw::VIOLET_400))
        .child(text)
}

fn note(text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_400))
        .child(text.into())
}

fn badge_color(b: PendingBadge) -> u32 {
    match b {
        PendingBadge::Loot => tw::SKY_400,
        PendingBadge::Elso => tw::PURPLE_400,
        PendingBadge::Income => tw::EMERALD_400,
        PendingBadge::Expense => tw::RED_400,
        PendingBadge::Homework => tw::AMBER_400,
        PendingBadge::Other => tw::SLATE_400,
    }
}

fn badge(b: PendingBadge) -> Div {
    let color = badge_color(b);
    div()
        .px(px(5.))
        .py(px(1.))
        .rounded(px(4.))
        .flex_none()
        .bg(alpha(color, 0.15))
        .border_1()
        .border_color(alpha(color, 0.35))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(b.label())
}

fn line(b: Option<PendingBadge>, text: String) -> Div {
    div()
        .flex()
        .items_start()
        .gap(px(6.))
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_300))
        .children(b.map(badge))
        .child(div().flex_1().min_w_0().child(text))
}

pub fn render(view: &mut ProfilesView, window: &mut Window, cx: &mut Cx) -> AnyElement {
    let disabled = view.disabled();
    let header = window_header("users-round", tw::WHITE, tw::SLATE_400, "프로필")
        .tool_sub("숙제와 설정을 사용할 프로필 선택");

    let mut body = div()
        .id("profiles-body")
        .track_scroll(&view.body_scroll)
        .scrollbar_for(&view.body_scroll, Tone::PANEL)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.));

    if let Some(s) = view.snapshot.clone() {
        let required = s.selection_required;
        body = body.child(
            // 기존 `#selection-notice.ui-inset`: 선택이 필요하면 보라 바탕 (`data-required`)
            div()
                .id("notice")
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(8.))
                .rounded(px(12.))
                .border_1()
                .border_color(if required {
                    alpha(tw::VIOLET_400, 0.22)
                } else {
                    alpha(tw::WHITE, 0.08)
                })
                .bg(if required {
                    alpha(tw::VIOLET_400, 0.08)
                } else {
                    alpha(tw::BLACK, 0.4)
                })
                .text_size(px(12.))
                .line_height(relative(1.6))
                .text_color(rgb(tw::SLATE_300))
                .child(icon("info", 16., tw::VIOLET_400))
                .child(model::selection_notice(&s))
                .test_support(),
        );
        // 기존 `@media (min-width:760px)`: 편집 칸이 열리면 목록(최소 260, 1)과 편집 칸(최소 300, 1.15)을
        // 나란히 놓고, 목록 줄의 단추는 이름 아래 한 줄로 내린다. 좁으면 편집 칸을 목록 아래에 놓는다.
        let split = view.editor_open && window.viewport_size().width >= px(760.);
        let list = profile_list(view, &s, disabled, split, cx);
        let grow = |mut d: Div, ratio: f32, min: f32| {
            d.style().flex_grow = Some(ratio);
            d.flex_basis(px(0.)).min_w(px(min))
        };
        let columns = div()
            .flex()
            .gap(px(10.))
            .when(split, |d| d.items_start())
            .when(!split, |d| d.flex_col())
            .child(if split {
                grow(list, 1., 260.)
            } else {
                list.w_full()
            })
            .when(view.editor_open, |d| {
                let editor = editor(view, &s, disabled, cx);
                d.child(if split {
                    grow(editor, 1.15, 300.)
                } else {
                    editor.w_full()
                })
            });
        body = body.child(columns);
        if !s.sessions.is_empty() {
            // 기존 `@media (max-width:600px)`: 미배정 기록 줄의 단추를 내용 아래 한 줄로
            let narrow = window.viewport_size().width <= px(600.);
            body = body.child(pending_section(view, &s, disabled, narrow, cx));
        }
        body = body.child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                // 글은 줄을 바꾸고 가져오기 단추는 늘 다 보이게 (좁으면 단추가 창 밖으로 밀렸다)
                .child(div().flex_1().min_w_0().child(note(
                    "모험일지는 이 PC에 보관됩니다. 프로필·숙제·환경설정은 환경설정에서 Google 동기화를 연결할 수 있습니다.",
                )))
                .child(
                    button("btn-import", "TW-Overlay 데이터 가져오기", false)
                        .flex_none()
                        .key_click().on_click(cx.listener(|_, _, _, cx| {
                            crate::commands::run(
                                crate::commands::Command::OpenFeature(
                                    crate::features::import_wizard::ID,
                                ),
                                cx,
                            );
                        }))
                        .test_support(),
                ),
        );
    }

    // 기존 `footer`: 알릴 글도 다시 불러오기도 없으면 숨긴다.
    let show_footer = view.load_failed || view.status.as_ref().is_some_and(|s| !s.0.is_empty());
    let footer = div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(8.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .id("status")
                .text_size(px(12.))
                .text_color(rgb(match &view.status {
                    Some((_, true)) => tw::RED_400,
                    _ => tw::SLATE_300,
                }))
                .child(view.status.as_ref().map_or(String::new(), |s| s.0.clone()))
                .test_support(),
        )
        .when(view.load_failed, |d| {
            d.child(
                button("retry-load", "다시 불러오기", false)
                    .key_click()
                    .on_click(cx.listener(|this, _, window, cx| this.load(window, cx)))
                    .test_support(),
            )
        });

    let root = div()
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::window_bg())
        .text_color(rgb(tw::SLATE_200))
        .child(header)
        .child(body.test_support())
        .when(show_footer, |d| d.child(footer));
    div()
        .id("profiles-keys")
        .track_focus(&view.keys)
        .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
            if this.order_key(&e.keystroke.key, cx) {
                cx.stop_propagation();
            }
        }))
        .size_full()
        .relative()
        .child(root)
        .when_some(view.dialog.clone(), |d, dialog| {
            d.child(confirm(dialog, cx))
        })
        .into_any_element()
}

/// 프로필끼리만 자리를 바꾼다.
const PROFILE_ROWS: &str = "profiles";

fn profile_list(
    view: &ProfilesView,
    s: &ProfilesSnapshot,
    disabled: bool,
    split: bool,
    cx: &mut Cx,
) -> Div {
    let order = view.order_mode;
    let actions = div()
        .flex()
        .gap(px(6.))
        .when(s.profiles.len() >= 2, |d| {
            d.child(
                button(
                    "btn-order",
                    if order {
                        "순서 변경 완료"
                    } else {
                        "순서 변경"
                    },
                    order,
                )
                .when(disabled, |d| d.opacity(0.5))
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.toggle_order(cx)))
                .test_support(),
            )
        })
        .child(
            button("btn-new", "+ 추가", false)
                .when(disabled, |d| d.opacity(0.5))
                .track_focus(&view.new_focus)
                .key_click()
                .on_click(cx.listener(|this, _, window, cx| this.open_editor(None, window, cx)))
                .test_support(),
        );
    let mut list = card()
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(heading("list", "내 프로필"))
                .child(actions),
        )
        .when(order, |d| {
            d.child(note(
                "손잡이를 드래그하거나 ↑·↓로 이동하세요. 변경 즉시 이 PC에 저장됩니다.",
            ))
        })
        .child(note("숨긴 숙제를 제외한 완료 숙제 수입니다."));
    let count = s.profiles.len();
    // 줄 앞 칸: 제목 줄·(순서 바꾸기 안내)·완료 수 안내
    let first_row = 2 + usize::from(order);
    let reveal = view.reveal.borrow().as_ref().and_then(|id| {
        s.profiles
            .iter()
            .position(|p| &p.id == id)
            .map(|i| first_row + i)
    });
    for (i, p) in s.profiles.iter().enumerate() {
        list = list.child(profile_row(view, s, p, (i, count), disabled, split, cx));
    }
    if let Some(at) = reveal {
        let handle = view.body_scroll.clone();
        let pending = view.reveal.clone();
        list = list.on_children_prepainted(move |rows, window, _| {
            let Some(row) = rows.get(at) else { return };
            pending.borrow_mut().take();
            let area = handle.bounds();
            let offset = handle.offset();
            let y = tw_core::docs::nearest_scroll(
                f32::from(offset.y),
                f32::from(row.top() - area.top()),
                f32::from(row.size.height),
                f32::from(area.size.height),
                f32::from(handle.max_offset().y),
            );
            if y != f32::from(offset.y) {
                handle.set_offset(point(offset.x, px(y)));
                window.refresh();
            }
        });
    }
    list
}

fn profile_row(
    view: &ProfilesView,
    s: &ProfilesSnapshot,
    p: &ProfileEntry,
    (index, count): (usize, usize),
    disabled: bool,
    split: bool,
    cx: &mut Cx,
) -> impl IntoElement {
    let editing = view.editor_open && view.editing.as_deref() == Some(p.id.as_str());
    // 기존 `.profile-identity`: 이름·서버·사용 표시를 한 줄로 (넘치면 줄바꿈)
    let mut identity = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_wrap()
        .items_baseline()
        .gap_x(px(10.))
        .gap_y(px(6.))
        .child(
            div()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::WHITE))
                .child(model::display_name(p).to_string()),
        )
        .child(
            div()
                .text_size(px(12.))
                .line_height(relative(1.5))
                .text_color(rgb(tw::SLATE_300))
                .child(if p.server.is_some() {
                    server_name(p.server)
                } else {
                    "사용하려면 서버를 선택하세요."
                }),
        );
    if s.active == p.id {
        identity = identity.child(
            div()
                .id(SharedString::from(format!("active-badge-{}", p.id)))
                .flex()
                .items_center()
                .gap(px(5.))
                .text_size(px(12.))
                .text_color(rgb(tw::VIOLET_400))
                .child(div().size(px(5.)).rounded_full().bg(rgb(tw::VIOLET_400)))
                .child(if s.selection_required {
                    "마지막 사용 프로필"
                } else {
                    "현재 사용 중"
                })
                .test_support(),
        );
    }
    let unavailable = s.homework.is_none();
    let progress = s
        .homework
        .as_ref()
        .and_then(|h| h.profiles.get(&p.id))
        .copied();
    // 기존 `.profile-progress-period`: 일일은 경험치 색, 주간은 숙제 색 막대
    let period = |label: &'static str, key: &'static str, accent: u32, value| {
        let (pct, text, ratio) = model::progress_text(value, unavailable && !s.busy);
        div()
            .id(SharedString::from(format!("progress-{}-{key}", p.id)))
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.))
            // 기존 `.profile-progress-period` 격자: 윗줄 [이름 … 퍼센트 | 완료 수], 아랫줄 막대
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .text_size(px(12.))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .justify_between()
                            .gap(px(8.))
                            .text_color(rgb(tw::SLATE_300))
                            .child(label)
                            .child(pct),
                    )
                    .child(
                        div()
                            .flex_none()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(rgb(tw::WHITE))
                            .child(text),
                    ),
            )
            .child(
                div()
                    .h(px(5.))
                    .rounded(px(12.))
                    .overflow_hidden()
                    .bg(alpha(tw::WHITE, 0.12))
                    .child(div().h_full().bg(rgb(accent)).w(relative(ratio))),
            )
            .test_support()
    };
    let homework = div()
        .flex()
        .gap(px(12.))
        .child(period("일일", "daily", 0x60a5fa, progress.map(|p| p.daily)))
        .child(period(
            "주간",
            "weekly",
            0xa78bfa,
            progress.map(|p| p.weekly),
        ));
    let mut actions = div().flex().gap(px(6.)).items_center();
    if view.order_mode {
        for (up, label) in [(true, "↑"), (false, "↓")] {
            let edge = if up { index == 0 } else { index + 1 == count };
            let id = p.id.clone();
            actions = actions.child(
                button(
                    SharedString::from(format!("{}-{}", if up { "up" } else { "down" }, p.id)),
                    label,
                    false,
                )
                .when(split, |d| d.flex_1().justify_center())
                .when(edge || disabled, |d| d.opacity(0.4))
                .tip(if up {
                    "위로 이동"
                } else {
                    "아래로 이동"
                })
                .when(!edge, |d| {
                    d.key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.move_profile(&id, up, cx)))
                })
                .test_support(),
            );
        }
    } else {
        let (use_id, edit_id) = (p.id.clone(), p.id.clone());
        actions = actions
            .child(
                button(SharedString::from(format!("use-{}", p.id)), "사용", true)
                    .when(split, |d| d.flex_1().justify_center())
                    .when(disabled, |d| d.opacity(0.5))
                    .key_click()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.use_profile(use_id.clone(), window, cx)
                    }))
                    .test_support(),
            )
            .child(
                button(SharedString::from(format!("edit-{}", p.id)), "수정", false)
                    .when(split, |d| d.flex_1().justify_center())
                    .when(disabled, |d| d.opacity(0.5))
                    .key_click()
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.open_editor(Some(edit_id.clone()), window, cx)
                    }))
                    .test_support(),
            );
    }
    // 기존 `.profile-row-actions { grid-column:1/-1 }`·`.ui-button { flex:1 }`: 나란히 놓을 때는 이름 아래 한 줄을 채운다
    let (inline, below) = if split {
        (None, Some(actions.w_full()))
    } else {
        (Some(actions.flex_none()), None)
    };
    // 기존 `.profile-row`: 위 줄은 이름과 단추, 아래 줄은 일일·주간 숙제 현황
    let row = div()
        .id(SharedString::from(format!("profile-{}", p.id)))
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(if editing {
            rgb(tw::PURPLE_500)
        } else {
            alpha(tw::WHITE, 0.08)
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .when(view.order_mode && !disabled, |d| {
                    let picked = view.order_focus.as_deref() == Some(p.id.as_str());
                    let id = p.id.clone();
                    d.child(
                        // 기존 손잡이: 안내 "드래그 또는 ↑·↓ 방향키로 이동", 누르면 방향키로 옮길 프로필
                        div()
                            .id(SharedString::from(format!("handle-{}", p.id)))
                            .rounded(px(6.))
                            .when(picked, |d| d.border_1().border_color(rgb(tw::PURPLE_400)))
                            .child(drag_handle_with(
                                // 기존 `⠿` `.ui-button.profile-drag-handle` (너비 28, 뒤 규칙 `.ui-button`이
                                // 높이 32·글자 12px로 덮는다)
                                div()
                                    .id(SharedString::from(format!("drag-{}", p.id)))
                                    .w(px(28.))
                                    .flex_shrink_0()
                                    .min_h(px(32.))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(12.))
                                    .border_1()
                                    .border_color(alpha(tw::WHITE, 0.12))
                                    .bg(alpha(tw::WHITE, 0.03))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(rgb(tw::SLATE_300))
                                    .hover(|s| {
                                        s.bg(alpha(tw::WHITE, 0.08)).text_color(rgb(tw::SLATE_100))
                                    })
                                    .child("⠿"),
                                DragRow {
                                    group: PROFILE_ROWS.into(),
                                    id: p.id.clone().into(),
                                    label: model::display_name(p).to_string().into(),
                                },
                            ))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |this, _, window, cx| {
                                    this.pick_handle(&id, window, cx)
                                }),
                            )
                            .tip("드래그 또는 ↑·↓ 방향키로 이동")
                            .test_support(),
                    )
                })
                .child(identity)
                .children(inline),
        )
        .children(below)
        .child(homework);
    let (view, target) = (cx.entity(), p.id.clone());
    drop_row(row, PROFILE_ROWS, p.id.clone(), move |d, after, _, cx| {
        view.update(cx, |this, cx| this.drop_profile(&d.id, &target, after, cx));
    })
    .test_support()
}

fn editor(view: &ProfilesView, s: &ProfilesSnapshot, disabled: bool, cx: &mut Cx) -> Div {
    let new = view.editing.is_none();
    let label = |text: &'static str| {
        div()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .child(text)
    };
    let mut servers = Select::new("server")
        .placeholder("서버를 선택하세요")
        .track(&view.server_focus);
    for (code, id) in [(7, "server-7"), (16, "server-16")] {
        servers = servers.option(
            id,
            server_name(Some(code)),
            view.server == Some(code),
            cx.listener(move |this, _, _, cx| this.set_server(code, cx)),
        );
    }
    let mut form = card()
        .id("editor")
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(heading(
                    "user-round-pen",
                    if new {
                        "새 프로필"
                    } else {
                        "프로필 수정"
                    },
                ))
                .child(
                    button("editor-close", "편집 닫기", false)
                        .key_click()
                        .on_click(cx.listener(|this, _, window, cx| this.close_editor(window, cx)))
                        .test_support(),
                ),
        )
        .child(label("프로필 이름"))
        .child(Input::new(&view.name).no_menu())
        .child(note("구분하기 편한 이름을 자유롭게 정해 주세요."))
        .child(label("서버"))
        .child(servers)
        .child(note("환경설정의 내 서버와 같은 설정입니다."));
    if new {
        let mut copies = div().flex().flex_col().gap(px(4.)).child(
            button("copy-none", "기본 설정으로 시작", view.copy_from.is_none())
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.set_copy(None, cx)))
                .test_support(),
        );
        for p in &s.profiles {
            let id = p.id.clone();
            copies = copies.child(
                button(
                    SharedString::from(format!("copy-{}", p.id)),
                    model::profile_label(p),
                    view.copy_from.as_deref() == Some(p.id.as_str()),
                )
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set_copy(Some(id.clone()), cx)))
                .test_support(),
            );
        }
        form = form.child(label("설정 가져오기")).child(copies).child(note(
            "환경설정·계산기 입력·숙제 항목과 표시·정렬 설정을 가져옵니다. 숙제 완료 횟수와 기록은 새로 시작합니다.",
        ));
    }
    let form = form
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(
                    button("save-use", "저장하고 사용", true)
                        .when(disabled, |d| d.opacity(0.5))
                        .key_click()
                        .on_click(cx.listener(|this, _, window, cx| this.save(true, window, cx)))
                        .test_support(),
                )
                .child(
                    button("save", "저장", false)
                        .when(disabled, |d| d.opacity(0.5))
                        .key_click()
                        .on_click(cx.listener(|this, _, window, cx| this.save(false, window, cx)))
                        .test_support(),
                ),
        )
        .when(!new, |d| {
            d.child(
                button("delete", "프로필 삭제", false)
                    .text_color(rgb(tw::RED_400))
                    .when(disabled, |d| d.opacity(0.5))
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.ask_delete(cx)))
                    .test_support(),
            )
        });
    div().child(form.test_support())
}

fn pending_section(
    view: &ProfilesView,
    s: &ProfilesSnapshot,
    disabled: bool,
    narrow: bool,
    cx: &mut Cx,
) -> impl IntoElement {
    let pages = s.sessions.len().div_ceil(PAGE_SIZE).max(1);
    let start = view.page * PAGE_SIZE;
    let mut section = card()
        .id("pending-section")
        .child(heading("inbox", "미배정 플레이 기록"))
        .child(note(
            "프로필을 선택하지 않았던 기록입니다. 내용을 확인하고 배정할 프로필을 골라 배정하세요. 지난 HUD·알림은 다시 재생하지 않습니다.",
        ));
    if pages > 1 {
        section = section.child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    button("page-prev", "이전", false)
                        .when(view.page == 0, |d| d.opacity(0.4))
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.change_page(-1, cx)))
                        .test_support(),
                )
                .child(
                    div()
                        .id("page-label")
                        .text_size(px(12.))
                        .child(format!("{} / {pages}", view.page + 1))
                        .test_support(),
                )
                .child(
                    button("page-next", "다음", false)
                        .when(view.page + 1 >= pages, |d| d.opacity(0.4))
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.change_page(1, cx)))
                        .test_support(),
                ),
        );
    }
    for session in s.sessions.iter().skip(start).take(PAGE_SIZE) {
        section = section.child(pending_card(view, s, session, disabled, narrow, cx));
    }
    section.test_support()
}

fn matches(d: &PendingDetails, s: &PendingSession) -> bool {
    d.count == s.count
        && d.first_occurred_at == s.first_occurred_at
        && d.last_occurred_at == s.last_occurred_at
}

fn pending_card(
    view: &ProfilesView,
    s: &ProfilesSnapshot,
    session: &PendingSession,
    disabled: bool,
    narrow: bool,
    cx: &mut Cx,
) -> impl IntoElement {
    let local = recording::local();
    let sid = session.session_id.clone();
    let details = s
        .details
        .as_ref()
        .and_then(|d| d.get(&sid))
        .filter(|d| matches(d, session));
    let mut preview = div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .flex_1()
        .min_w_0()
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .child(format!(
                    "{} · 보관된 기록 {}건",
                    model::session_time(
                        session.first_occurred_at.as_f64().unwrap_or(0.0),
                        session.last_occurred_at.as_f64().unwrap_or(0.0),
                        local
                    ),
                    tw_core::diary_view::locale_number(session.count)
                )),
        )
        .child(
            div()
                .id(SharedString::from(format!("summary-{sid}")))
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_300))
                .child(match details {
                    Some(d) => model::category_summary(d),
                    None if s.details.is_none() => "기록 내용을 불러오지 못했습니다.".into(),
                    None => "기록 내용을 확인하는 중입니다…".into(),
                })
                .test_support(),
        );
    if let Some(d) = details {
        if d.orphaned_count > 0 {
            preview = preview.child(note(format!(
                "삭제된 프로필에 연결된 기록 {}건",
                d.orphaned_count
            )));
        }
        if d.unassignable_count > 0 {
            preview = preview.child(note(if d.unassignable_count == session.count {
                "필수 정보가 누락되어 배정할 수 없습니다. 무시하기로 대기 목록에서 정리할 수 있습니다."
            } else {
                "필수 정보가 누락된 기록은 배정 후에도 대기 목록에 남습니다."
            }));
        }
        let record_key = format!("record:{sid}");
        let open = view.expanded.contains(&record_key);
        preview = preview.child(disclosure(
            format!("record-{sid}"),
            "배정하면 기록되는 내용 보기".into(),
            open,
            record_key,
            cx,
        ));
        if open {
            let mut list = div()
                .id(SharedString::from(format!("record-list-{sid}")))
                .flex()
                .flex_col()
                .gap(px(3.))
                .pl(px(12.));
            for (b, text) in model::summary_lines(&d.record_summary, local) {
                list = list.child(line(b, text));
            }
            preview = preview.child(list.test_support());
        }
        if let Some(last) = d.samples.last() {
            preview = preview.child(line(Some(last.badge), last.text.clone()));
            if d.samples.len() > 1 {
                let key = format!("samples:{sid}");
                let open = view.expanded.contains(&key);
                preview = preview.child(disclosure(
                    format!("samples-{sid}"),
                    format!("최근 감지 내용 {}개 보기", d.samples.len()),
                    open,
                    key,
                    cx,
                ));
                if open {
                    let mut list = div()
                        .id(SharedString::from(format!("samples-list-{sid}")))
                        .flex()
                        .flex_col()
                        .gap(px(3.))
                        .pl(px(12.));
                    for item in &d.samples {
                        list = list.child(line(
                            Some(item.badge),
                            format!(
                                "{} · {}",
                                model::pending_time(item.occurred_at, true, local),
                                item.text
                            ),
                        ));
                    }
                    preview = preview.child(list.test_support());
                }
            }
        }
    }

    // 기존 `.pending-actions`: 세로로 쌓고 단추를 칸 너비에 맞춘다; 좁으면 가로로 줄바꿈하며 놓는다
    let mut actions = div().flex().gap(px(6.)).map(|d| {
        if narrow {
            d.flex_wrap().items_center()
        } else {
            d.flex_none().flex_col().items_stretch().max_w(px(220.))
        }
    });
    match details {
        Some(d) if d.orphaned_count > 0 => {
            let id = sid.clone();
            actions = actions.child(
                button(
                    SharedString::from(format!("release-{sid}")),
                    "미배정으로 이동",
                    false,
                )
                .when(disabled, |d| d.opacity(0.5))
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.start_release(id.clone(), cx)))
                .test_support(),
            );
        }
        _ if details.is_some_and(|d| d.unassignable_count == session.count) => {}
        _ => {
            let targets = model::assign_targets(s);
            let chosen = view.target_of(&sid);
            let mut picker = div().flex().flex_wrap().gap(px(4.)).justify_end();
            for p in targets {
                let (sid2, pid) = (sid.clone(), p.id.clone());
                picker = picker.child(
                    button(
                        SharedString::from(format!("target-{sid}-{}", p.id)),
                        model::profile_label(p),
                        chosen.as_deref() == Some(p.id.as_str()),
                    )
                    .text_size(px(12.))
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.set_target(sid2.clone(), pid.clone(), cx)
                    }))
                    .test_support(),
                );
            }
            let id = sid.clone();
            let ready = details.is_some() && chosen.is_some() && !disabled;
            actions = actions.child(picker).child(
                button(SharedString::from(format!("assign-{sid}")), "배정", true)
                    .when(!ready, |d| d.opacity(0.5))
                    .when(ready, |d| {
                        d.key_click().on_click(
                            cx.listener(move |this, _, _, cx| this.start_assign(id.clone(), cx)),
                        )
                    })
                    .test_support(),
            );
        }
    }
    let id = sid.clone();
    actions = actions.child(
        button(
            SharedString::from(format!("ignore-{sid}")),
            "무시하기",
            false,
        )
        .when(disabled || details.is_none(), |d| d.opacity(0.5))
        .when(details.is_some(), |d| {
            d.key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.start_ignore(id.clone(), cx)))
        })
        .test_support(),
    );
    if details.is_none() && s.details.is_none() {
        actions = actions.child(
            button(
                SharedString::from(format!("retry-{sid}")),
                "다시 확인",
                false,
            )
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.refresh(cx)))
            .test_support(),
        );
    }
    div()
        .id(SharedString::from(format!("pending-{sid}")))
        .flex()
        .map(|d| {
            if narrow {
                d.flex_col()
            } else {
                d.items_start()
            }
        })
        .gap(px(12.))
        .p(px(10.))
        .rounded(px(10.))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(preview.when(!narrow, |d| d.flex_1()).min_w_0())
        .child(actions)
        .test_support()
}

fn disclosure(id: String, label: String, open: bool, key: String, cx: &mut Cx) -> impl IntoElement {
    div()
        .id(SharedString::from(id))
        .flex()
        .items_center()
        .gap(px(4.))
        .text_size(px(12.))
        .text_color(rgb(tw::VIOLET_300))
        .cursor_pointer()
        .child(if open { "▾" } else { "▸" })
        .child(label)
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| this.toggle_expanded(key.clone(), cx)))
        .test_support()
}

fn confirm(dialog: Dialog, cx: &mut Cx) -> impl IntoElement {
    div()
        .id("dialog")
        .absolute()
        .inset_0()
        // 아래 화면으로 누르기가 새지 않게 막는다.
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(alpha(tw::BLACK, 0.8))
        .child(
            div()
                .w(px(420.))
                .p(px(22.))
                .rounded(px(14.))
                .bg(rgb(tw::SLATE_900))
                .border_1()
                .border_color(alpha(tw::VIOLET_500, 0.3))
                .flex()
                .flex_col()
                .gap(px(14.))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .child(dialog.title),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_300))
                        .children(dialog.body.lines().map(|l| div().child(l.to_string()))),
                )
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(8.))
                        .child(
                            button("dialog-cancel", "취소", false)
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| this.dialog_cancel(cx)))
                                .test_support(),
                        )
                        .child(
                            button("dialog-ok", dialog.accept, true)
                                .key_click()
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.dialog_ok(window, cx)),
                                )
                                .test_support(),
                        ),
                ),
        )
        .test_support()
}
