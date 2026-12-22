//! 장비 사전 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use std::ops::Range;

use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::equipment_dic::{self as core, DetailBody, Item, NO_STATS, Pane};

use super::EquipmentDicView;
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::{FocusAccent as _, FocusLookExt as _};
use crate::widgets::{dark_input, icon};
use crate::window_frame::{WindowHeader, window_header};

type Cx<'a> = Context<'a, EquipmentDicView>;

/// 목록 줄 높이
const ROW_HEIGHT: f32 = 70.;

fn sid(prefix: &str, id: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

/// 그림 파일의 원래 크기 (한 번 읽은 것은 기억한다)
fn natural_size(path: &std::path::Path) -> Option<(f32, f32)> {
    thread_local! {
        static SIZES: std::cell::RefCell<std::collections::HashMap<std::path::PathBuf, Option<(f32, f32)>>> =
            Default::default();
    }
    SIZES.with_borrow_mut(|m| {
        *m.entry(path.to_path_buf()).or_insert_with(|| {
            // 확장자와 실제 형식이 다른 파일이 있어 내용으로 형식을 고른다.
            image::ImageReader::open(path)
                .ok()
                .and_then(|r| r.with_guessed_format().ok())
                .and_then(|r| r.into_dimensions().ok())
                .map(|(w, h)| (w as f32, h as f32))
        })
    })
}

/// 기존 `max-w-[N%] max-h-[N%] object-contain`: 칸의 일정 비율 안에 맞추되 원래 크기보다 키우지 않는다.
fn fitted(path: &std::path::Path, limit: f32) -> (f32, f32) {
    match natural_size(path) {
        Some((w, h)) if w > 0. && h > 0. => {
            let scale = (limit / w).min(limit / h).min(1.);
            (w * scale, h * scale)
        }
        _ => (limit, limit),
    }
}

fn picture(image: &str, size: f32, fallback: &str) -> AnyElement {
    let file = (!image.is_empty())
        .then(|| asset_file(&format!("img/equipment/{image}")))
        .flatten();
    // 상세의 큰 칸은 80%, 목록·비교 칸은 85%
    let ratio = if size >= 90. { 0.8 } else { 0.85 };
    let inner = match file {
        Some(path) => {
            let (w, h) = fitted(&path, size * ratio);
            img(path)
                .w(px(w))
                .h(px(h))
                .aspect_ratio(w / h)
                .object_fit(ObjectFit::Contain)
                .into_any_element()
        }
        None => icon(fallback, size * 0.4, tw::SLATE_500).into_any_element(),
    };
    let big = size >= 90.;
    div()
        .size(px(size))
        .flex_none()
        .rounded(px(if big { 12. } else { 8. }))
        .bg(alpha(tw::BLACK, if big { 0.3 } else { 0.4 }))
        .border_1()
        .border_color(alpha(tw::WHITE, if big { 0.1 } else { 0.05 }))
        .flex()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .child(inner)
        .into_any_element()
}

/// 상세 칸 오른쪽 단추 (기존 `bg-X-600/20 hover:bg-X-600/35 text-X-400 hover:text-X-300 border-X-500/20 hover:border-X-500/40`)
fn detail_action(
    id: &'static str,
    icon_name: &str,
    label: &str,
    [c600, c500, c400, c300]: [u32; 4],
) -> Stateful<Div> {
    div()
        .id(id)
        .group(id)
        .w_full()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(6.))
        .px(px(16.))
        .py(px(10.))
        .rounded(px(12.))
        .border_1()
        .border_color(alpha(c500, 0.2))
        .bg(alpha(c600, 0.2))
        .text_size(px(12.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(c400))
        .cursor_pointer()
        .hover(move |s| {
            s.bg(alpha(c600, 0.35))
                .border_color(alpha(c500, 0.4))
                .text_color(rgb(c300))
        })
        .child(icon(icon_name, 16., c400).group_hover(id, move |s| s.text_color(rgb(c300))))
        .child(label.to_string())
}

const PINK: [u32; 4] = [0xdb2777, 0xec4899, 0xf472b6, 0xf9a8d4];
const LIME: [u32; 4] = [0x65a30d, 0x84cc16, 0xa3e635, 0xbef264];
const INDIGO: [u32; 4] = [0x4f46e5, 0x6366f1, 0x818cf8, 0xa5b4fc];

/// 옅은 흰 바탕 단추 (`bg-white/5 hover:bg-white/10`)
fn plain_button(id: &'static str) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .bg(alpha(tw::WHITE, 0.05))
        .hover(|s| s.bg(alpha(tw::WHITE, 0.1)))
        .text_size(px(12.))
        .cursor_pointer()
}

/// 비교함 빼기 (기존 `.btn-remove-compare`: `text-slate-500 hover:text-red-400`)
fn remove_button(id: SharedString) -> Stateful<Div> {
    let group = SharedString::from(format!("{id}-x"));
    div()
        .id(id)
        .group(group.clone())
        .p(px(2.))
        .rounded(px(4.))
        .cursor_pointer()
        .child(icon("x", 12., tw::SLATE_500).group_hover(group, |s| s.text_color(rgb(tw::RED_400))))
}

fn header() -> WindowHeader {
    window_header("shield", tw::PINK_500, tw::PINK_400, "장비 사전").sub("Equipment Dictionary")
}

// ---------- 왼쪽 ----------

fn group_chips(view: &EquipmentDicView, cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_wrap()
        .gap(px(6.))
        .children(core::GROUPS.iter().enumerate().map(|(n, &g)| {
            let active = view.dict.group == g;
            div()
                .id(sid("group", n))
                // 기존 `.cat-chip`: 6×12, 둥글기 8, 11px 700, 흰 .03 바탕·.06 테두리·muted 글.
                // 고르면 #db2777 바탕·#fbcfe8 테두리·흰 글·그림자.
                .px(px(12.))
                .py(px(6.))
                .rounded(px(8.))
                .border_1()
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .when(active, |d| {
                    d.bg(rgb(0xdb2777))
                        .border_color(rgb(0xfbcfe8))
                        .text_color(rgb(tw::WHITE))
                        .shadow(vec![BoxShadow {
                            color: alpha(0xdb2777, 0.2).into(),
                            offset: point(px(0.), px(4.)),
                            blur_radius: px(12.),
                            spread_radius: px(0.),
                            inset: false,
                        }])
                })
                .when(!active, |d| {
                    d.bg(alpha(tw::WHITE, 0.03))
                        .border_color(alpha(tw::WHITE, 0.06))
                        .text_color(rgb(tw::SLATE_400))
                        .hover(|s| {
                            s.bg(alpha(tw::PINK_400, 0.08))
                                .text_color(rgb(tw::WHITE))
                                .border_color(alpha(tw::PINK_400, 0.2))
                        })
                })
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set_group(g, cx)))
                .child(g)
                .test_support()
                .into_any_element()
        }))
}

fn sub_dropdown(view: &EquipmentDicView, cx: &mut Cx) -> Option<Div> {
    let subs = view.dict.sub_options();
    if subs.is_empty() {
        return None;
    }
    let trigger = div()
        .id("sub-trigger")
        .flex()
        .items_center()
        .justify_between()
        .px(px(10.))
        .py(px(6.))
        .rounded(px(8.))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .bg(alpha(tw::BLACK, 0.25))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .hover(|s| s.border_color(alpha(tw::PINK_500, 0.4)))
        .key_click()
        .on_click(cx.listener(|this, _, window, cx| this.toggle_dropdown(window, cx)))
        .child(view.dict.sub.clone())
        .child(icon("chevron-down", 14., tw::SLATE_400))
        .test_support();
    let mut d = div()
        .flex()
        .flex_col()
        .gap(px(5.))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(tw::SLATE_500))
                .tracking_wider()
                .child("세부 카테고리 필터"),
        )
        .child(trigger);
    if view.dict.dropdown_open {
        let options = std::iter::once(core::ALL.to_string())
            .chain(subs)
            .enumerate()
            .filter(|(_, o)| core::sub_option_visible(o, &view.dict.sub_query))
            .map(|(n, o)| {
                let active = o == view.dict.sub;
                let pick = o.clone();
                div()
                    .id(sid("sub-opt", n))
                    // 기존 `.sub-opt-item`: 7×10, 11px 600, muted 글. 고르면 pink-400 .15 바탕·#fbcfe8 글.
                    .px(px(10.))
                    .py(px(7.))
                    .rounded(px(6.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .when(active, |d| {
                        d.bg(alpha(tw::PINK_400, 0.15)).text_color(rgb(0xfbcfe8))
                    })
                    .when(!active, |d| {
                        d.text_color(rgb(tw::SLATE_400))
                            .hover(|s| s.bg(alpha(tw::WHITE, 0.05)).text_color(rgb(0xe2e8f0)))
                    })
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.pick_sub(&pick, cx)))
                    .child(o)
                    .test_support()
                    .into_any_element()
            });
        d = d.child(
            div()
                .id("sub-layer")
                .p(px(6.))
                .rounded(px(8.))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.12))
                .bg(rgb(tw::SLATE_900))
                .flex()
                .flex_col()
                .gap(px(4.))
                .on_mouse_down_out(cx.listener(|this, _, _, cx| this.close_dropdown(cx)))
                .child(Input::new(&view.sub_search).no_menu().focus_accent(
                    &view.sub_search,
                    rgb(tw::PINK_500),
                    cx,
                ))
                .child(
                    div()
                        .id("sub-options")
                        .max_h(px(220.))
                        .overflow_y_scroll()
                        .scrollbar_y(Tone::WHITE_5)
                        .flex()
                        .flex_col()
                        .children(options),
                )
                .test_support(),
        );
    }
    Some(d)
}

fn list_row(view: &EquipmentDicView, index: usize, cx: &mut Cx) -> AnyElement {
    let item = &view.dict.items[index];
    let active = view.dict.selected == Some(index);
    let card = div()
        .id(sid("item", index))
        .group("item-card")
        .h(px(ROW_HEIGHT - 8.))
        .w_full()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(10.))
        .rounded(px(12.))
        .border_1()
        .cursor_pointer()
        .when(active, |d| {
            d.bg(alpha(tw::PINK_400, 0.12))
                .border_color(alpha(tw::PINK_400, 0.4))
                // 기존 `.item-card.active` 안쪽 분홍빛 .1
                .shadow(vec![crate::theme::css_inset(
                    0.,
                    0.,
                    10.,
                    0.,
                    tw::PINK_400,
                    0.1,
                )])
        })
        .when(!active, |d| {
            d.bg(alpha(tw::SLATE_800, 0.3))
                .border_color(alpha(tw::WHITE, 0.05))
                .hover(|s| {
                    s.bg(alpha(tw::SLATE_800, 0.45))
                        .border_color(alpha(tw::PINK_400, 0.2))
                })
        })
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| this.select(index, cx)))
        .child(picture(
            &item.image,
            40.,
            if item.is_ability() { "zap" } else { "shield" },
        ))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .group_hover("item-card", |s| s.text_color(rgb(tw::WHITE)))
                        .truncate()
                        .child(item.name.clone()),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .truncate()
                        .tracking_wider()
                        .child(item.category.clone()),
                ),
        )
        .child(
            div()
                .flex_none()
                .px(px(6.))
                .py(px(2.))
                .rounded(px(4.))
                .bg(alpha(tw::WHITE, 0.05))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child(item.group.clone()),
        )
        .test_support();
    div()
        .h(px(ROW_HEIGHT))
        .w_full()
        .child(card)
        .into_any_element()
}

fn left_pane(view: &EquipmentDicView, visible: Vec<usize>, cx: &mut Cx) -> Div {
    let count = visible.len();
    let list: AnyElement = if visible.is_empty() {
        div()
            .id("list-empty")
            .flex_1()
            .flex()
            .flex_col()
            .items_center()
            .pt(px(48.))
            .gap(px(8.))
            .child(icon("search-x", 30., tw::SLATE_600))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_600))
                    .tracking_widest()
                    .child("검색 결과 없음"),
            )
            .test_support()
            .into_any_element()
    } else {
        uniform_list(
            "item-list",
            count,
            cx.processor(move |this, range: Range<usize>, _, cx| {
                range
                    .map(|n| list_row(this, visible[n], cx))
                    .collect::<Vec<_>>()
            }),
        )
        .flex_1()
        .into_any_element()
    };
    div()
        .w(px(380.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(10.))
        .p(px(16.))
        .border_r_1()
        .border_color(alpha(tw::WHITE, 0.08))
        .child(
            // 기존 `.search-box-inner` (검정 .25, 흰 .05) → `:focus-within` 검정 .4, #f472b6, 분홍 .1 띠 3px
            dark_input(&view.search, 46.)
                .text_size(px(14.))
                .bg(alpha(tw::BLACK, 0.25))
                .border_color(alpha(tw::WHITE, 0.05))
                .prefix(icon(
                    "search",
                    16.,
                    if crate::widgets::has_focus(&view.search, cx) {
                        tw::PINK_400
                    } else {
                        tw::SLATE_500
                    },
                ))
                .focus_look(
                    &view.search,
                    crate::widgets::FocusLook::border(rgb(tw::PINK_400))
                        .bg(alpha(tw::BLACK, 0.4))
                        .ring(3., alpha(tw::PINK_400, 0.1)),
                    cx,
                ),
        )
        .child(group_chips(view, cx))
        .children(sub_dropdown(view, cx))
        .child(
            div()
                .flex()
                .justify_between()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_500))
                .tracking_wider()
                .child("아이템 목록")
                .child(
                    div()
                        .id("item-count")
                        .child(view.dict.count_text())
                        .test_support(),
                ),
        )
        .child(list)
}

// ---------- 오른쪽 ----------

fn compare_bar(view: &EquipmentDicView, cx: &mut Cx) -> Option<Div> {
    let basket = view.dict.basket_items();
    if basket.is_empty() {
        return None;
    }
    // 기존 `badge`: `flex items-center gap-1 bg-white/5 border border-white/10 rounded-lg px-2 py-0.5 text-[11px] font-bold text-slate-300`
    let badges = basket.iter().enumerate().map(|(n, item)| {
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .py(px(2.))
            .rounded(px(8.))
            .bg(alpha(tw::WHITE, 0.05))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.1))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_300))
            .child(div().max_w(px(80.)).truncate().child(item.name.clone()))
            .child(
                remove_button(sid("badge-remove", n))
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.remove_compare(n, cx)))
                    .test_support(),
            )
            .into_any_element()
    });
    // 기존 `#compare-bar`: `bg-pink-600/10 border border-pink-500/20 rounded-2xl p-4 mb-4 justify-between gap-3 text-xs`
    Some(
        div()
            .flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap(px(12.))
            .p(px(16.))
            .mb(px(4.))
            .rounded(px(16.))
            .bg(alpha(0xdb2777, 0.1))
            .border_1()
            .border_color(alpha(tw::PINK_500, 0.2))
            .text_size(px(12.))
            .child(
                div()
                    .flex()
                    .flex_1()
                    .min_w_0()
                    .items_center()
                    .gap(px(8.))
                    .overflow_hidden()
                    .text_color(rgb(tw::SLATE_300))
                    .child(icon("git-compare", 16., tw::PINK_400))
                    .child(
                        div()
                            .id("compare-count")
                            .flex()
                            .flex_none()
                            .font_weight(FontWeight::BOLD)
                            .child("비교함: ")
                            .child(
                                div()
                                    .text_color(rgb(tw::PINK_400))
                                    .child(basket.len().to_string()),
                            )
                            .child(format!("/{}", core::BASKET_MAX))
                            .test_support(),
                    )
                    .child(
                        div()
                            .ml(px(8.))
                            .py(px(2.))
                            .flex()
                            .gap(px(6.))
                            .min_w_0()
                            .overflow_hidden()
                            .children(badges),
                    ),
            )
            .child(
                div()
                    .flex()
                    .flex_none()
                    .gap(px(8.))
                    .child(
                        div()
                            .id("show-compare")
                            .px(px(14.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .bg(rgb(0xdb2777))
                            .hover(|s| s.bg(rgb(0xec4899)))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(tw::WHITE))
                            .cursor_pointer()
                            .child("비교표 보기")
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.show_compare(cx)))
                            .test_support(),
                    )
                    .child(
                        plain_button("clear-compare")
                            .px(px(8.))
                            .py(px(6.))
                            .rounded(px(8.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_400))
                            .child("비우기")
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| this.clear_basket(cx)))
                            .test_support(),
                    ),
            ),
    )
}

fn meta_cell(n: usize, label: &str, value: String) -> AnyElement {
    div()
        .id(sid("meta", n))
        .flex_1()
        .min_w(px(120.))
        .p(px(16.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.2))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .flex()
        .flex_col()
        .items_center()
        .gap(px(3.))
        // 기존 `text-[9px] font-extrabold uppercase tracking-wider`
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::EXTRA_BOLD)
                .text_color(rgb(tw::SLATE_500))
                .tracking_wider()
                .child(label.to_uppercase()),
        )
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .child(value),
        )
        .test_support()
        .into_any_element()
}

/// 기존 표 머리 (`bg-white/5 text-xs text-slate-400 font-black`, 칸 `py-3 px-5`)
fn table_head(cells: [&'static str; 3], label_w: f32) -> Div {
    let mut row = div()
        .flex()
        .bg(alpha(tw::WHITE, 0.05))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.05));
    for (i, text) in cells.into_iter().enumerate() {
        row = row.child(
            div()
                .when(i == 0, |d| d.w(px(label_w)).flex_none())
                .when(i > 0, |d| d.flex_1().flex().justify_center())
                .px(px(20.))
                .py(px(12.))
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_400))
                .tracking_wider()
                .child(text),
        );
    }
    row
}

fn table_row(cells: Vec<(String, u32)>, label_w: f32, highlight: bool) -> Div {
    let mut row = div()
        .flex()
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .when(highlight, |d| d.bg(alpha(tw::BLUE_500, 0.05)));
    for (i, (text, color)) in cells.into_iter().enumerate() {
        row = row.child(
            div()
                .when(i == 0, |d| d.w(px(label_w)).flex_none())
                .when(i > 0, |d| d.flex_1().flex().justify_center())
                .px(px(12.))
                .py(px(8.))
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(text),
        );
    }
    row
}

fn ability_box(
    label: &'static str,
    value: String,
    label_color: u32,
    color: u32,
    purple: bool,
) -> Div {
    div()
        .p(px(16.))
        .rounded(px(12.))
        .border_1()
        .when(purple, |d| {
            d.bg(alpha(tw::PURPLE_500, 0.05))
                .border_color(alpha(tw::PURPLE_500, 0.1))
        })
        .when(!purple, |d| {
            d.bg(alpha(tw::BLACK, 0.25))
                .border_color(alpha(tw::WHITE, 0.05))
        })
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(label_color))
                .tracking_widest()
                .child(label),
        )
        .child(
            div()
                .text_size(px(13.))
                .font_weight(if purple {
                    FontWeight::BOLD
                } else {
                    FontWeight::MEDIUM
                })
                .text_color(rgb(color))
                .whitespace_normal()
                .child(value),
        )
}

fn stats_block(item: &Item) -> Div {
    let body = match item.detail() {
        DetailBody::Ability {
            slots,
            main,
            effects,
        } => div()
            .id("ability")
            .flex()
            .flex_col()
            .gap(px(16.))
            // 기존 `#ability-stats-container`: 슬롯 수·기본 효과·추가 효과 상자
            .child(ability_box(
                "슬롯 수 (Slots)",
                slots,
                tw::PURPLE_400,
                tw::SLATE_200,
                true,
            ))
            .child(ability_box(
                "기본 효과",
                main,
                tw::SLATE_400,
                tw::SLATE_200,
                false,
            ))
            .child(ability_box(
                "추가 효과 / 설명",
                effects,
                tw::SLATE_400,
                tw::SLATE_300,
                false,
            ))
            .test_support()
            .into_any_element(),
        DetailBody::Stats(rows) if rows.is_empty() => div()
            .id("no-stats")
            .py(px(20.))
            .flex()
            .justify_center()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_500))
            .child(NO_STATS)
            .test_support()
            .into_any_element(),
        DetailBody::Stats(rows) => div()
            .flex()
            .flex_col()
            .child(table_head(
                ["능력치", "기본 범위 (최소 - 최대)", "보정/맥스 한계치"],
                170.,
            ))
            .children(rows.into_iter().enumerate().map(|(n, r)| {
                let (label, value) = if r.special {
                    (tw::BLUE_400, tw::BLUE_400)
                } else {
                    (tw::SLATE_400, tw::SLATE_300)
                };
                div()
                    .id(sid("stat-row", n))
                    .hover(|s| s.bg(alpha(tw::WHITE, 0.02)))
                    .child(table_row(
                        vec![(r.label, label), (r.base, value), (r.max, tw::EMERALD_400)],
                        170.,
                        r.special,
                    ))
                    .test_support()
                    .into_any_element()
            }))
            .into_any_element(),
    };
    div()
        .flex()
        .flex_col()
        .gap(px(16.))
        .p(px(24.))
        .rounded(px(16.))
        .bg(alpha(tw::BLACK, 0.2))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .child(icon("sliders-horizontal", 14., tw::PINK_400))
                .child("능력치 상세"),
        )
        .child(
            div()
                .rounded(px(10.))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.08))
                .overflow_hidden()
                .child(body),
        )
}

fn detail(item: &Item, cx: &mut Cx) -> impl IntoElement + use<> {
    let badge = |text: &str, color: u32| {
        div()
            .px(px(7.))
            .py(px(2.))
            .rounded(px(5.))
            .bg(alpha(color, 0.12))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(color))
            .child(text.to_string())
    };
    let mut buttons = div().flex().flex_col().flex_none().gap(px(8.)).child(
        detail_action("add-compare", "git-compare", "비교 추가", PINK)
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.add_to_compare(cx)))
            .test_support(),
    );
    if item.shows_evolution() {
        buttons = buttons.child(
            detail_action("calc-evolution", "trending-up", "진화 비용 계산", LIME)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.send_to_evolution(cx)))
                .test_support(),
        );
    }
    if item.shows_coefficient() {
        buttons = buttons.child(
            detail_action("send-coefficient", "calculator", "계수 계산기 입력", INDIGO)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.send_to_coefficient(cx)))
                .test_support(),
        );
    }
    let meta = item.meta();
    div()
        .id("detail")
        .flex()
        .flex_col()
        .gap(px(24.))
        .child(
            div()
                .flex()
                .gap(px(20.))
                .items_center()
                .p(px(24.))
                .rounded(px(16.))
                .bg(alpha(tw::WHITE, 0.06))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.06))
                .child(picture(&item.image, 96., "shield"))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(5.))
                        .child(
                            div()
                                .flex()
                                .gap(px(5.))
                                .child(badge(&item.category, tw::PINK_400).tracking_wide())
                                .child(badge(&item.group, tw::SLATE_400)),
                        )
                        .child(
                            div()
                                .id("detail-name")
                                .text_size(px(24.))
                                .font_weight(FontWeight::BOLD)
                                .child(item.name.clone())
                                .test_support(),
                        )
                        .children(item.sub_category_text().map(|t| {
                            div()
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_400))
                                .child(t)
                        })),
                )
                .child(buttons),
        )
        .child(
            div().flex().flex_wrap().gap(px(16.)).children(
                core::META_LABELS
                    .iter()
                    .zip(meta)
                    .enumerate()
                    .map(|(n, (label, value))| meta_cell(n, label, value)),
            ),
        )
        .child(stats_block(item))
        .test_support()
}

fn compare_view(view: &EquipmentDicView, cx: &mut Cx) -> impl IntoElement + use<> {
    let basket = view.dict.basket_items();
    let table = view.dict.compare();
    let head = div()
        .flex()
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .child(
            div()
                .w(px(130.))
                .flex_none()
                .px(px(12.))
                .py(px(10.))
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_400))
                .tracking_wider()
                .child("비교 항목"),
        )
        .children(basket.iter().enumerate().map(|(n, item)| {
            div()
                .flex_1()
                .relative()
                .flex()
                .flex_col()
                .items_center()
                .gap(px(6.))
                .py(px(10.))
                .border_l_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    div().absolute().top(px(4.)).right(px(4.)).child(
                        remove_button(sid("head-remove", n))
                            .key_click()
                            .on_click(cx.listener(move |this, _, _, cx| this.remove_compare(n, cx)))
                            .test_support(),
                    ),
                )
                .child(picture(&item.image, 46., "shield"))
                .child(
                    div()
                        .max_w(px(110.))
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .child(item.name.clone()),
                )
                .into_any_element()
        }));
    let stat_rows = table
        .stats
        .into_iter()
        .enumerate()
        .map(|(r, (label, cells))| {
            let mut row = div()
                .flex()
                .border_b_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    div()
                        .w(px(130.))
                        .flex_none()
                        .px(px(12.))
                        .py(px(8.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_400))
                        .child(label),
                );
            for (c, cell) in cells.into_iter().enumerate() {
                row = row.child(
                    div()
                        .id(sid(&format!("cmp-{r}"), c))
                        .flex_1()
                        .flex()
                        .flex_col()
                        .items_center()
                        .py(px(8.))
                        .border_l_1()
                        .border_color(alpha(tw::WHITE, 0.05))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .when(cell.winner, |d| {
                            d.bg(alpha(tw::BLUE_500, 0.1))
                                .text_color(rgb(tw::YELLOW_400))
                                .font_weight(FontWeight::BOLD)
                        })
                        .when(!cell.winner, |d| d.text_color(rgb(tw::SLATE_300)))
                        .child(cell.base)
                        .children(cell.limit.map(|l| {
                            div()
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::EMERALD_400))
                                .child(format!("(맥스 {l})"))
                        }))
                        .test_support()
                        .into_any_element(),
                );
            }
            row.into_any_element()
        });
    let meta_rows = table.meta.into_iter().map(|(label, cells)| {
        let mut v = vec![(label.to_string(), tw::SLATE_500)];
        v.extend(cells.into_iter().map(|c| (c, tw::SLATE_400)));
        table_row(v, 130., false)
            .bg(alpha(tw::SLATE_900, 0.2))
            .into_any_element()
    });
    div()
        .id("compare-table")
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        // 기존 `h2.text-lg font-black text-slate-100 gap-2`, 그림 20
                        .gap(px(8.))
                        .text_size(px(18.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_100))
                        .child(icon("git-compare", 20., tw::PINK_400))
                        .child("장비 능력치 비교표"),
                )
                .child(
                    plain_button("close-compare")
                        .gap(px(6.))
                        .px(px(16.))
                        .py(px(8.))
                        .rounded(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_300))
                        .child(icon("arrow-left", 16., tw::SLATE_300))
                        .child("상세 보기로 돌아가기")
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.close_compare(cx)))
                        .test_support(),
                ),
        )
        .child(
            div()
                .rounded(px(10.))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.08))
                .overflow_hidden()
                .child(head)
                .children(stat_rows)
                .children(meta_rows),
        )
        .test_support()
}

fn empty_state() -> impl IntoElement + use<> {
    div()
        .id("empty-state")
        .flex_1()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(10.))
        .pt(px(120.))
        .child(icon("info", 34., tw::SLATE_600))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_600))
                .child("왼쪽 목록에서 장비를 고르면 자세한 정보를 보여 드립니다."),
        )
        .test_support()
}

fn message(text: SharedString, cx: &mut Cx) -> impl IntoElement + use<> {
    div()
        .id("message")
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .py(px(8.))
        .rounded(px(10.))
        .bg(alpha(tw::AMBER_500, 0.12))
        .border_1()
        .border_color(alpha(tw::AMBER_500, 0.4))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::AMBER_300))
        .child(icon("triangle-alert", 14., tw::AMBER_400))
        .child(div().flex_1().child(text))
        .child(
            remove_button("message-close".into())
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.dismiss_message(cx)))
                .test_support(),
        )
        .test_support()
}

pub fn render(
    view: &mut EquipmentDicView,
    _window: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let visible = view.dict.visible();
    let left = left_pane(view, visible, cx);
    let body: AnyElement = match view.dict.pane() {
        Pane::Empty => empty_state().into_any_element(),
        Pane::Detail => match view.dict.selected_item() {
            Some(item) => detail(&item.clone(), cx).into_any_element(),
            None => empty_state().into_any_element(),
        },
        Pane::Compare => compare_view(view, cx).into_any_element(),
    };
    let right = div()
        .id("detail-pane")
        .flex_1()
        .min_w_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::WHITE_5)
        .p(px(32.))
        .flex()
        .flex_col()
        .gap(px(12.))
        .children(view.message.clone().map(|m| message(m, cx)))
        .children(compare_bar(view, cx))
        .child(body);
    div()
        .track_focus(&view.focus)
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .child(header())
        .child(div().flex_1().min_h_0().flex().child(left).child(right))
}
