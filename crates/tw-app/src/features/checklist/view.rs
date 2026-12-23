//! 숙제 체크리스트 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{self, ScrollbarExt as _, Tone, WithScrollbar};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::model::{self, ItemView, SectionKind};
use super::{ChecklistView, Confirm};
use crate::features::launcher_view::{cloud_look, item_button};
use crate::features::pictures;
use crate::icons::icon_path;
use crate::recording::{RecordingModel, server_name};
use crate::theme::{alpha, tw};
use crate::widgets::{
    DragRow, FocusLook, FocusLookExt as _, Select, TipExt as _, check_mark, dark_input,
    drag_handle_styled, drop_row, input_height,
};
use crate::window_frame::{sub_text, window_header};

fn icon(name: &str, size: f32, color: u32) -> Svg {
    svg()
        .path(icon_path(name))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

fn tip(el: Stateful<Div>, text: impl Into<SharedString>) -> Stateful<Div> {
    let text: SharedString = text.into();
    el.tooltip(move |window, cx| {
        gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
    })
}

/// 기존 `@media (max-width: 450px)`·`(max-width: 330px)`: 좁을수록 표시줄을 줄인다 (0·1·2).
fn squeeze(window: &Window) -> u8 {
    let w = f32::from(window.viewport_size().width);
    if w <= 330. {
        2
    } else if w <= 450. {
        1
    } else {
        0
    }
}

/// `.win-controls .win-btn` 너비 (평소 30, 450px 이하 28, 330px 이하 24)
fn button_width(squeeze: u8) -> f32 {
    match squeeze {
        0 => 30.,
        1 => 28.,
        _ => 24.,
    }
}

fn head_button(
    width: f32,
    id: &'static str,
    icon_name: &'static str,
    title: impl Into<SharedString>,
    accent: bool,
) -> Stateful<Div> {
    // 기존 `.win-btn:hover`: 흰 .05 바탕 + 그림 흰색, `.btn-mgmt-accent:hover`: 보라 .25 + 테두리 #c084fc
    let group = SharedString::from(format!("head-{id}"));
    tip(
        div()
            .id(id)
            .group(group.clone())
            .h(px(30.))
            .w(px(width))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(8.))
            .cursor_pointer()
            .when(accent, |d| {
                d.bg(alpha(tw::PURPLE_500, 0.15))
                    .border_1()
                    .border_color(alpha(tw::PURPLE_500, 0.3))
            })
            .when(accent, |d| {
                d.hover(|s| {
                    s.bg(alpha(tw::PURPLE_500, 0.25))
                        .border_color(rgb(0xc084fc))
                })
            })
            .when(!accent, |d| d.hover(|s| s.bg(alpha(tw::WHITE, 0.05))))
            .child(
                icon(
                    icon_name,
                    16.,
                    if accent {
                        tw::PURPLE_400
                    } else {
                        tw::SLATE_400
                    },
                )
                .group_hover(group, |s| s.text_color(rgb(tw::WHITE))),
            ),
        title,
    )
}

fn small_icon_button(
    id: SharedString,
    icon_name: &'static str,
    hover: u32,
    title: &'static str,
) -> Stateful<Div> {
    tip(
        div()
            .id(id)
            .p(px(3.))
            .rounded(px(4.))
            .cursor_pointer()
            .hover(move |s| s.bg(alpha(hover, 0.15)))
            .child(icon(icon_name, 14., tw::SLATE_400)),
        title,
    )
}

/// 기존 배지: 바탕 `base`/20·테두리 `base`/30, 글은 `color` (CUSTOM sky-500·sky-400, SEMI amber-500·amber-300,
/// AUTO violet-500·violet-400).
fn badge(text: &'static str, base: u32, color: u32) -> Div {
    div()
        .px(px(4.))
        .py(px(1.))
        .rounded(px(3.))
        .flex_none()
        .bg(alpha(base, 0.2))
        .border_1()
        .border_color(alpha(base, 0.3))
        // `text-[8px]`는 style.css 최소 12px 규칙으로 12px
        .text_size(px(12.))
        // `leading-none`
        .line_height(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(text)
}

/// 기존 `.contents-checker-tooltip.theme-semi|auto`: 자동 완료 안내 풍선 (SEMI 호박색, AUTO 보라).
struct AutoTip {
    text: SharedString,
    semi: bool,
}

impl Render for AutoTip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let (border, color) = if self.semi {
            (alpha(tw::AMBER_500, 0.5), 0xfef3c7)
        } else {
            (alpha(tw::PURPLE_500, 0.5), 0xf3e8ff)
        };
        div()
            .max_w(px(280.))
            .px(px(10.))
            .py(px(6.))
            .rounded(px(8.))
            .bg(alpha(0x0f172a, 0.98))
            .border_1()
            .border_color(border)
            .shadow(vec![BoxShadow {
                color: alpha(tw::BLACK, 0.6).into(),
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
                inset: false,
            }])
            .text_size(px(11.))
            .font_weight(FontWeight::SEMIBOLD)
            .line_height(relative(1.4))
            .text_color(rgb(color))
            .child(self.text.clone())
    }
}

fn auto_tip(el: Stateful<Div>, text: String, semi: bool) -> Stateful<Div> {
    let text = SharedString::from(text);
    el.cursor(crate::window_look::HELP_CURSOR)
        .tooltip(move |_, cx| {
            cx.new(|_| AutoTip {
                text: text.clone(),
                semi,
            })
            .into()
        })
}

/// 접힌 제목줄 (기존 `body.contents-collapsed`): 평소 제목줄에서 진행률·단추를 숨기고
/// "숙제 목록 펼치기" 화살표와 닫기만 남긴다. 제목 쪽에 마우스를 올리면 펼치고,
/// 단추 위에서는 펼치지 않는다 (닫기를 누르기 전에 펼쳐지지 않게).
pub fn collapsed(
    view: &mut ChecklistView,
    window: &mut Window,
    cx: &mut Context<ChecklistView>,
) -> AnyElement {
    let squeeze = squeeze(window);
    let btn_w = button_width(squeeze);
    let controls = div()
        .id("collapsed-controls")
        .flex()
        .items_center()
        .on_mouse_move(|_, _, cx| cx.stop_propagation())
        .child(
            head_button(
                btn_w,
                "checklist-expand",
                "chevron-down",
                "숙제 목록 펼치기",
                false,
            )
            .key_click()
            .on_click(cx.listener(|this, _, window, cx| this.expand(window, cx)))
            .test_support(),
        );
    let mut header = window_header(
        "square-check",
        tw::VIOLET_500,
        tw::VIOLET_400,
        "숙제 체크리스트",
    )
    .action(controls)
    .squeeze(squeeze);
    if view.edit_mode {
        header = header.badge(mode_badge());
    }
    div()
        .id("checklist-collapsed")
        .size_full()
        .bg(rgb(tw::SLATE_900))
        .on_mouse_move(cx.listener(|this, _, window, cx| this.expand(window, cx)))
        .child(header)
        .test_support()
        .into_any_element()
}

/// 관리 모드 표시 (`#mode-badge.manage-tag`: amber-500 바탕, 흰 8px 900, 1×4 여백, 왼쪽 6)
fn mode_badge() -> impl IntoElement {
    div()
        .id("mode-badge")
        .flex_none()
        .ml(px(6.))
        .px(px(4.))
        .py(px(1.))
        .rounded(px(4.))
        .bg(rgb(tw::AMBER_500))
        .text_size(px(8.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::WHITE))
        .whitespace_nowrap()
        .child("관리 모드")
        .test_support()
}

pub fn render(
    view: &mut ChecklistView,
    window: &mut Window,
    cx: &mut Context<ChecklistView>,
) -> AnyElement {
    let (done, total, pct) = model::progress(&view.items);
    let squeeze = squeeze(window);
    let btn_w = button_width(squeeze);
    let subtitle = if view.source.is_none() {
        let reason = RecordingModel::global(cx)
            .read(cx)
            .unavailable
            .clone()
            .unwrap_or_else(|| "기록 엔진이 준비되지 않았습니다.".into());
        format!("숙제를 읽을 수 없습니다: {reason}")
    } else if view.profile.is_none() {
        "숙제 프로필을 먼저 선택해 주세요.".into()
    } else {
        format!("숙제 진행: {pct}% ({done}/{total})")
    };
    let raise = crate::game_raise::is_on(super::ID, cx);
    let actions = div()
        .flex()
        .items_center()
        .gap(px(2.))
        .children(crate::cloud_sync::indicator(true, cx).map(|p| {
            let look = cloud_look("checklist-cloud-sync-status", &p);
            tip(item_button(&look, 28., 16.), look.label)
                .key_click()
                .on_click(|_, _, cx| crate::features::settings::open_cloud_sync(cx))
                .test_support()
        }))
        .child(
            head_button(
                btn_w,
                "btn-raise",
                crate::game_raise::icon(raise),
                crate::game_raise::tip(raise),
                false,
            )
            .when(!raise, |d| d.opacity(0.5))
            .key_click()
            .on_click(cx.listener(|_, _, _, cx| {
                crate::game_raise::toggle(super::ID, cx);
                cx.notify();
            }))
            .test_support(),
        )
        .child(
            head_button(btn_w, "btn-sound", "volume-2", "소리 설정", false)
                .key_click()
                .on_click(|_, _, cx| crate::features::settings::open_sounds(cx))
                .test_support(),
        )
        .child(
            head_button(btn_w, "btn-help", "circle-help", "사용 가이드", false)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| {
                    this.help_open = true;
                    cx.notify();
                }))
                .test_support(),
        )
        .child(
            head_button(btn_w, "btn-profiles", "users", "프로필 관리", true)
                .key_click()
                .on_click(cx.listener(|_, _, _, cx| {
                    crate::commands::run(
                        crate::commands::Command::ToggleFeature(crate::features::profiles::ID),
                        cx,
                    );
                }))
                .test_support(),
        )
        .child(
            head_button(btn_w, "btn-reset", "refresh-cw", "전체 상태 동기화", false)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| {
                    if this.profile.is_some() {
                        this.confirm = Some(Confirm::Reset);
                        cx.notify();
                    }
                }))
                .test_support(),
        )
        .child(
            head_button(
                btn_w,
                "btn-edit",
                if view.edit_mode { "check" } else { "settings" },
                "환경설정",
                false,
            )
            .key_click()
            .on_click(cx.listener(|this, _, window, cx| this.toggle_edit_mode(window, cx)))
            .test_support(),
        );
    let mut header = window_header(
        "square-check",
        tw::VIOLET_500,
        tw::VIOLET_400,
        "숙제 체크리스트",
    )
    .sub_element(sub_text(subtitle).id("progress-text").test_support())
    .action(actions)
    .squeeze(squeeze);
    if view.edit_mode {
        header = header.badge(mode_badge());
    }
    let bar = div().h(px(3.)).w_full().bg(alpha(tw::WHITE, 0.05)).child(
        div()
            .h_full()
            .w(relative(pct as f32 / 100.))
            .bg(rgb(tw::VIOLET_500)),
    );

    let context = view.profile.as_ref().map(|id| {
        let (name, server) = {
            let m = RecordingModel::global(cx).read(cx);
            m.profiles
                .iter()
                .find(|p| &p.id == id)
                .map(|p| {
                    (
                        if p.name.trim().is_empty() {
                            "기본 프로필".to_string()
                        } else {
                            p.name.clone()
                        },
                        match p.server {
                            Some(7) | Some(16) => server_name(p.server),
                            _ => "서버 선택 필요",
                        },
                    )
                })
                .unwrap_or(("기본 프로필".into(), "서버 선택 필요"))
        };
        div()
            .flex()
            .items_center()
            // 기존 `px-6 py-2 gap-3`, 글은 `text-sm`
            .gap(px(12.))
            .px(px(24.))
            .py(px(8.))
            .border_b_1()
            .border_color(alpha(tw::WHITE, 0.1))
            .text_size(px(14.))
            .child(
                div()
                    .id("profile-target")
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .text_ellipsis()
                    .whitespace_nowrap()
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_200))
                    .child(format!("숙제 프로필: {name} · {server}"))
                    .test_support(),
            )
            .when_some(view.status.clone(), |d, (text, ok)| {
                d.child(
                    div()
                        .id("profile-status")
                        .max_w(px(200.))
                        // 기존 `#checklist-profile-status`: 보통 `text-slate-200`,
                        // 성공(`data-save-state="success"`)이면 #86efac 굵게
                        .text_color(rgb(if ok { 0x86efac } else { tw::SLATE_200 }))
                        .when(ok, |d| d.font_weight(FontWeight::EXTRA_BOLD))
                        .child(text)
                        .test_support(),
                )
            })
            .when(view.failed.is_some(), |d| {
                d.child(
                    div()
                        .id("profile-retry")
                        .px(px(8.))
                        .py(px(2.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.2))
                        .cursor_pointer()
                        .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                        .child("다시 확인")
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.retry(cx)))
                        .test_support(),
                )
            })
    });

    let search = div()
        .px(px(24.))
        .py(px(16.))
        .bg(alpha(tw::SLATE_900, 0.5))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            dark_input(&view.query, 38.)
                .font_weight(FontWeight::SEMIBOLD)
                .prefix(icon("search", 16., tw::SLATE_400)),
        );
    let columns = view
        .profile
        .as_ref()
        .filter(|_| view.load_error.is_none())
        .map(|id| {
            // 표 머리를 막대 자리만큼 좁혀 칸과 맞춘다 (기존은 머리줄이 스크롤 칸 안에 있었다).
            let gutter = scrollbar::gutter(&view.matrix_scroll, Tone::CHECKLIST);
            column_header(profile_name(id, cx), pct).pr(gutter)
        });

    let mut body = div()
        .id("matrix")
        .track_scroll(&view.matrix_scroll)
        .scrollbar_for(&view.matrix_scroll, Tone::CHECKLIST)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .bg(alpha(tw::BLACK, 0.1))
        .flex()
        .flex_col();
    if let Some(e) = &view.load_error {
        body = body.child(
            div()
                .p(px(16.))
                .text_size(px(12.))
                .text_color(rgb(tw::RED_400))
                .child(format!("숙제를 불러오지 못했습니다: {e}")),
        );
    }
    // 프로필을 고르기 전이면 볼 숙제가 없다. 빈 창 대신 무엇을 할지 알린다.
    if view.source.is_some() && view.profile.is_none() && view.load_error.is_none() {
        body = body.child(
            div()
                .id("need-profile")
                .flex_1()
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(12.))
                .p(px(24.))
                .text_center()
                .child(icon("users", 32., tw::SLATE_500))
                .child(
                    div()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .child("숙제를 볼 프로필을 선택해 주세요"),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_400))
                        .child("숙제 체크는 프로필마다 따로 기록합니다."),
                )
                .child(crate::widgets::choose_profile_button())
                .test_support(),
        );
    }
    let query = view.query_text(cx);
    for section in model::sections(&view.items, &query, view.edit_mode) {
        body = section_rows(body, view, &section, query.trim().is_empty(), cx);
    }

    let root = div()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(tw::SLATE_900))
        .text_color(rgb(tw::SLATE_200))
        .when(!crate::chat_log_status::is_ok(cx), |d| {
            d.child(crate::chat_log_status::banner())
        })
        .child(header)
        .child(bar)
        .children(context)
        .children(super::seed::total(view))
        .child(search)
        .children(columns)
        .child(body.test_support())
        .when(view.edit_mode && view.profile.is_some(), |d| {
            // 기존 `.add-form-container.show`: 아래에서 0.25초 동안 올라온다 (`slideUp`, 감속).
            d.child(
                div()
                    .flex_none()
                    .relative()
                    .child(add_form(view, window, cx))
                    .with_animation(
                        "add-form-slide",
                        Animation::new(std::time::Duration::from_millis(250)),
                        // 테스트는 시간이 흐르지 않으므로 처음부터 제자리에 둔다.
                        |el, t| {
                            let t = if cfg!(test) { 1. } else { t };
                            el.top(px(320. * (1. - t).powi(3)))
                        },
                    ),
            )
        });
    div()
        .size_full()
        .relative()
        .child(root)
        .when(view.help_open, |d| d.child(help(cx)))
        .when_some(view.confirm.clone(), |d, c| d.child(confirm(c, cx)))
        .into_any_element()
}

/// 캐릭터 열의 폭 (제목과 체크 칸이 같은 자리에 온다)
const COLUMN: f32 = 72.;

fn profile_name(id: &str, cx: &App) -> String {
    RecordingModel::global(cx)
        .read(cx)
        .profiles
        .iter()
        .find(|p| p.id == id)
        .map(|p| p.name.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| "기본 프로필".into())
}

/// 표 머리: 왼쪽 격자 아이콘, 오른쪽 캐릭터 이름과 진행률
fn column_header(name: String, pct: i64) -> Div {
    div()
        .flex()
        .flex_none()
        .h(px(52.))
        .bg(rgb(tw::SLATE_800))
        .border_b_2()
        .border_color(alpha(tw::VIOLET_400, 0.3))
        .child(
            div()
                .flex_1()
                .flex()
                .items_center()
                .justify_center()
                .border_r_1()
                .border_color(alpha(tw::WHITE, 0.1))
                .child(icon("layout-grid", 16., tw::SLATE_400)),
        )
        .child(
            div()
                .w(px(COLUMN))
                .flex()
                .flex_col()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .max_w(px(64.))
                        .overflow_hidden()
                        .text_ellipsis()
                        .whitespace_nowrap()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::VIOLET_400))
                        .child(name),
                )
                .child(
                    div()
                        .text_size(px(10.))
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(tw::SLATE_400))
                        .child(format!("{pct}%")),
                ),
        )
}

fn section_rows(
    mut body: WithScrollbar<Stateful<Div>>,
    view: &ChecklistView,
    section: &model::Section,
    no_search: bool,
    cx: &mut Context<ChecklistView>,
) -> WithScrollbar<Stateful<Div>> {
    let kind = section.kind;
    let collapsed = view.collapsed_sections.contains(&kind);
    let (color, edge) = match kind {
        SectionKind::Daily => (tw::BLUE_400, tw::BLUE_500),
        SectionKind::Weekly => (tw::PURPLE_400, tw::PURPLE_500),
        SectionKind::Completed => (tw::EMERALD_500, tw::EMERALD_500),
    };
    body = body.child(
        div()
            .id(SharedString::from(format!("section-{kind:?}")))
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(39.))
            .flex_none()
            .pr(px(14.))
            .bg(alpha(tw::SLATE_900, 0.95))
            .border_b_1()
            .border_color(alpha(tw::WHITE, 0.1))
            .text_size(px(11.))
            .font_weight(FontWeight::BLACK)
            .text_color(rgb(color))
            .cursor_pointer()
            .child(div().w(px(4.)).h_full().mr(px(6.)).bg(rgb(edge)))
            .child(icon(kind.icon(), 16., color))
            .child(
                // 기존 `.section-row` 자간 1.5px
                div().flex_1().letter_spacing(1.5 / 11.).child(kind.title()),
            )
            .child(icon(
                if collapsed {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                16.,
                color,
            ))
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| {
                this.toggle_section(kind);
                cx.notify();
            }))
            .test_support(),
    );
    if collapsed {
        return body;
    }
    let ordered = view.edit_mode && no_search && kind != SectionKind::Completed;
    for (category, items) in &section.categories {
        let key = format!("{}-{category}", kind.title());
        let cat_collapsed = view.collapsed_categories.contains(&key);
        let toggle_key = key.clone();
        let mut row = div()
            .id(SharedString::from(format!("cat-{key}")))
            .flex()
            .items_center()
            .gap(px(6.))
            .pl(px(32.))
            .pr(px(14.))
            .py(px(8.))
            .bg(alpha(tw::SLATE_800, 0.6))
            .border_b_1()
            .border_color(alpha(tw::WHITE, 0.05))
            .text_size(px(10.))
            .font_weight(FontWeight::EXTRA_BOLD)
            .text_color(rgb(tw::SLATE_400))
            .cursor_pointer()
            .hover(|s| {
                s.bg(alpha(tw::VIOLET_400, 0.1))
                    .text_color(rgb(tw::SLATE_100))
            })
            .child(icon(
                if cat_collapsed {
                    "chevron-right"
                } else {
                    "chevron-down"
                },
                14.,
                tw::SLATE_500,
            ))
            .child(
                div()
                    .flex_1()
                    .child(format!("{category} ({})", items.len())),
            );
        if ordered {
            let group = format!("category-{}", kind.reset_type());
            row = row.child(
                div()
                    .id(SharedString::from(format!("cat-handle-{key}")))
                    .child(drag_handle_styled(
                        SharedString::from(format!("cat-drag-{key}")),
                        DragRow {
                            group: group.clone().into(),
                            id: category.clone().into(),
                            label: category.clone().into(),
                        },
                        16.,
                        Some(0xc4b5fd),
                    ))
                    .tip("드래그하여 카테고리 순서 변경"),
            );
            let (view, target) = (cx.entity(), category.clone());
            row = drop_row(row, group, category.clone(), move |d, after, _, cx| {
                view.update(cx, |this, cx| {
                    this.reorder_category(kind, &d.id, &target, after, cx)
                });
            });
        }
        body = body.child(
            row.key_click()
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.toggle_category(toggle_key.clone());
                    cx.notify();
                }))
                .test_support(),
        );
        if !cat_collapsed {
            for item in items {
                body = body.child(item_row(
                    view,
                    item,
                    ordered.then(|| format!("item-{}", kind.reset_type()).into()),
                    cx,
                ));
            }
        }
    }
    body
}

/// 줄 크기를 재서 표 가운데로 옮긴다 (기존 `revealProfileChecklistItem`: 위 맞춤 뒤 남는 높이의 절반만큼 내림).
fn reveal_marker(
    handle: ScrollHandle,
    pending: std::rc::Rc<std::cell::RefCell<Option<String>>>,
) -> impl IntoElement {
    canvas(
        move |row, window, _| {
            if pending.borrow_mut().take().is_none() {
                return;
            }
            let area = handle.bounds();
            let offset = handle.offset();
            let content_top = f32::from(row.top() - area.top() - offset.y);
            let scroll = tw_core::docs::center_scroll(
                content_top,
                f32::from(row.size.height),
                f32::from(area.size.height),
                f32::from(handle.max_offset().y),
            );
            handle.set_offset(point(offset.x, px(-scroll)));
            window.refresh();
        },
        |_, _, _, _| {},
    )
    .absolute()
    .inset_0()
}

/// 숙제 줄 배경에 희미하게 깔리는 콘텐츠 그림. 왼쪽으로 갈수록 사라져 이름을 가리지 않는다.
fn backdrop(id: &str) -> Option<Div> {
    let rel = pictures::homework(id)?;
    // 작은 아이콘은 늘리면 뭉개지므로 줄 높이에 맞춰 통째로 보인다
    let wide = rel.starts_with("contents/") || rel.starts_with("field-map/");
    let picture = if wide {
        pictures::picture(rel, 108., 50.)?.object_fit(ObjectFit::Cover)
    } else {
        pictures::picture(rel, 36., 36.)?
    };
    Some(
        div()
            .absolute()
            .top_0()
            .bottom_0()
            .right(px(if wide { 8. } else { 24. }))
            .flex()
            .items_center()
            .child(div().opacity(0.4).child(picture))
            .when(wide, |d| {
                d.child(div().absolute().inset_0().bg(linear_gradient(
                    90.,
                    linear_color_stop(alpha(tw::SLATE_900, 0.98), 0.),
                    linear_color_stop(alpha(tw::SLATE_900, 0.), 0.7),
                )))
            }),
    )
}

fn item_row(
    view: &ChecklistView,
    item: &ItemView,
    group: Option<SharedString>,
    cx: &mut Context<ChecklistView>,
) -> impl IntoElement {
    let id = item.id.clone();
    let mut title = div().flex().items_center().gap(px(4.)).min_w_0().child(
        div()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            // 기존 `text-xs`: 12px / 줄 높이 16
            .text_size(px(12.))
            .line_height(px(16.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_100))
            .child(item.name.clone())
            .map(|name| match &item.auto {
                // 기존: 자동 완료 숙제는 이름에 "이름 • 안내" 풍선(테마색)
                Some((label, help)) => auto_tip(
                    name.id(SharedString::from(format!("auto-name-{id}"))),
                    format!("{} • {help}", item.name),
                    *label == "SEMI",
                )
                .into_any_element(),
                None => name.into_any_element(),
            }),
    );
    if item.custom {
        title = title.child(badge("CUSTOM", tw::SKY_500, tw::SKY_400));
    }
    if let Some((label, help)) = &item.auto {
        let semi = *label == "SEMI";
        let (base, color) = if semi {
            (tw::AMBER_500, tw::AMBER_300)
        } else {
            (tw::VIOLET_500, tw::VIOLET_400)
        };
        title = title.child(auto_tip(
            badge(label, base, color).id(SharedString::from(format!("auto-badge-{id}"))),
            help.clone(),
            semi,
        ));
    }
    let info = tip(
        div()
            .id(SharedString::from(format!("item-{id}")))
            .flex()
            .flex_col()
            .flex_1()
            .min_w_0()
            .child(title)
            .child(
                // 기존 `text-[9px] text-slate-500 font-medium`(최소 12px 규칙으로 12px)
                // 줄 높이는 기존 화면에서 잰 17px
                div()
                    .text_size(px(12.))
                    .line_height(px(17.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(rgb(tw::SLATE_500))
                    .flex()
                    .gap(px(8.))
                    .child(div().flex_none().child(item.reset_info()))
                    .children(super::seed::line(view, &item.id, cx)),
            ),
        item.tooltip(),
    )
    .test_support();
    let mut actions = div().flex().items_center().gap(px(2.));
    if view.edit_mode {
        if let Some(group) = &group {
            actions = actions.child(
                div()
                    .id(SharedString::from(format!("handle-{}", item.id)))
                    .child(drag_handle_styled(
                        SharedString::from(format!("drag-{}", item.id)),
                        DragRow {
                            group: group.clone(),
                            id: item.id.clone().into(),
                            label: item.name.clone().into(),
                        },
                        16.,
                        Some(0xc4b5fd),
                    ))
                    .tip("드래그하여 숙제 순서 변경"),
            );
        }
        let eye_id = id.clone();
        actions = actions.child(
            small_icon_button(
                SharedString::from(format!("eye-{}", item.id)),
                if item.visible { "eye" } else { "eye-off" },
                tw::VIOLET_400,
                if item.visible {
                    "숨기기"
                } else {
                    "보이기"
                },
            )
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.toggle_visibility(&eye_id, cx)))
            .test_support(),
        );
        if item.custom {
            let edit_id = id.clone();
            let remove_id = id.clone();
            actions =
                actions
                    .child(
                        small_icon_button(
                            SharedString::from(format!("edit-{}", item.id)),
                            "pencil",
                            tw::VIOLET_400,
                            "수정",
                        )
                        .key_click()
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.start_edit(&edit_id, window, cx)
                        }))
                        .test_support(),
                    )
                    .child(
                        small_icon_button(
                            SharedString::from(format!("remove-{}", item.id)),
                            "trash-2",
                            tw::RED_400,
                            "삭제",
                        )
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.confirm = Some(Confirm::Remove(remove_id.clone()));
                            cx.notify();
                        }))
                        .test_support(),
                    );
        }
    }
    let reveal = view.reveal_row.borrow().as_deref() == Some(item.id.as_str());
    let flash = view
        .flash
        .as_ref()
        .filter(|(id, _)| *id == item.id)
        .map(|(_, turn)| *turn);
    let row = div()
        .id(SharedString::from(format!("row-{}", item.id)))
        .relative()
        .flex()
        .flex_none()
        .min_h(px(51.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .when(!item.visible, |d| d.opacity(0.4))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .gap(px(10.))
                .px(px(12.))
                .py(px(8.))
                .bg(alpha(tw::SLATE_900, 0.98))
                .border_r_1()
                .border_color(alpha(tw::WHITE, 0.1))
                .relative()
                .overflow_hidden()
                .children(backdrop(&item.id))
                .child(info)
                .child(actions),
        )
        .child(
            div()
                .w(px(COLUMN))
                .flex()
                .items_center()
                .justify_center()
                .child(check_cell(item, cx)),
        )
        .when_some(flash, |d, turn| {
            // 기존 `row.animate`: 보라(167,139,250) .45 → 0, 2초
            d.child(div().absolute().inset_0().with_animation(
                (SharedString::from(format!("flash-{}", item.id)), turn),
                Animation::new(std::time::Duration::from_millis(2000)),
                |el, t| el.bg(alpha(tw::VIOLET_400, 0.45 * (1. - t))),
            ))
        })
        .when(reveal, |d| {
            d.child(reveal_marker(
                view.matrix_scroll.clone(),
                view.reveal_row.clone(),
            ))
        });
    match group {
        Some(group) => {
            let (view, target) = (cx.entity(), item.id.clone());
            drop_row(row, group, item.id.clone(), move |d, after, _, cx| {
                view.update(cx, |this, cx| this.reorder_item(&d.id, &target, after, cx));
            })
        }
        None => row,
    }
    .test_support()
}

fn check_box(id: SharedString, checked: bool) -> Stateful<Div> {
    div()
        .id(id)
        .size(px(26.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .border_2()
        .cursor(crate::window_look::HOVER_CURSOR) // 원본 `.check-box`: 호버 커서
        .when(checked, |d| {
            d.bg(rgb(tw::EMERALD_500))
                .border_color(rgb(tw::EMERALD_500))
                .shadow(vec![BoxShadow {
                    color: alpha(tw::EMERALD_500, 0.4).into(),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(12.),
                    spread_radius: px(0.),
                    inset: false,
                }])
        })
        .when(!checked, |d| {
            d.bg(alpha(tw::BLACK, 0.2))
                .border_color(alpha(tw::WHITE, 0.15))
        })
        .when(checked, |d| d.child(icon("check", 16., tw::WHITE)))
}

fn check_cell(item: &ItemView, cx: &mut Context<ChecklistView>) -> AnyElement {
    let id = item.id.clone();
    if item.max > 1 {
        let color = if item.count == item.max {
            tw::EMERALD_400
        } else if item.count > 0 {
            tw::VIOLET_400
        } else {
            tw::SLATE_400
        };
        let (plus, minus, done) = (id.clone(), id.clone(), id.clone());
        return div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(
                tip(
                    div()
                        .id(SharedString::from(format!("count-{id}")))
                        .h(px(26.))
                        .min_w(px(26.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .border_2()
                        .border_color(alpha(color, 0.4))
                        .bg(alpha(tw::BLACK, 0.2))
                        .text_size(px(9.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(color))
                        .when(item.count == 0, |d| d.opacity(0.6))
                        .cursor_pointer()
                        .child(format!("{}/{}", item.count, item.max))
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.step(&plus, 1, cx)))
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(move |this, _, _, cx| this.step(&minus, -1, cx)),
                        ),
                    "좌클릭: +1 | 우클릭: -1",
                )
                .test_support(),
            )
            .child(
                tip(
                    check_box(SharedString::from(format!("done-{id}")), item.completed),
                    "즉시 완료 토글",
                )
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.toggle(&done, cx)))
                .test_support(),
            )
            .into_any_element();
    }
    check_box(SharedString::from(format!("check-{id}")), item.completed)
        .key_click()
        .on_click(cx.listener(move |this, _, _, cx| this.toggle(&id, cx)))
        .test_support()
        .into_any_element()
}

fn chip(id: impl Into<ElementId>, label: String, on: bool) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(8.))
        .py(px(4.))
        .rounded(px(6.))
        .border_1()
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(on, |d| {
            d.bg(alpha(tw::VIOLET_500, 0.2))
                .border_color(alpha(tw::VIOLET_500, 0.5))
                .text_color(rgb(tw::VIOLET_300))
        })
        .when(!on, |d| {
            d.border_color(alpha(tw::WHITE, 0.1))
                .text_color(rgb(tw::SLATE_400))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.05)))
        })
        .child(label)
}

/// 기존 `.form-input`: 검정 .4 바탕, 흰 .1 테두리, 둥글기 10, 13px 600, 높이 42.
/// `:focus`면 #a78bfa 테두리, 검정 .5 바탕, 보라 .2 띠 2px.
fn form_input(state: &Entity<InputState>, cx: &App) -> Input {
    input_height(
        Input::new(state)
            .no_menu()
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .rounded(px(10.))
            .bg(alpha(tw::BLACK, 0.4))
            .border_color(alpha(tw::WHITE, 0.1))
            .text_color(rgb(tw::WHITE))
            .focus_look(
                state,
                FocusLook::border(rgb(0xa78bfa))
                    .bg(alpha(tw::BLACK, 0.5))
                    .ring(2., alpha(0xa78bfa, 0.2)),
                cx,
            ),
        42.,
    )
}

fn add_form(
    view: &ChecklistView,
    _window: &mut Window,
    cx: &mut Context<ChecklistView>,
) -> impl IntoElement {
    let editing = view.editing.is_some();
    let view_entity = cx.entity();
    let mut hour = Select::new("hour").width(96.).color(tw::VIOLET_400); // 원본 `.form-input:focus` #a78bfa
    for h in 0..24_i64 {
        let target = view_entity.clone();
        hour = hour.option(
            ("hour", h as usize),
            format!("{h:02}:00"),
            view.hour == h,
            move |_, _, cx| {
                target.update(cx, |this, cx| {
                    this.hour = h;
                    cx.notify();
                })
            },
        );
    }
    let mut kind = Select::new("reset-type").color(tw::VIOLET_400);
    for (id, label, weekly) in [
        ("type-daily", "매일 초기화", false),
        ("type-weekly", "매주 초기화", true),
    ] {
        let target = view_entity.clone();
        kind = kind.option(id, label, view.weekly == weekly, move |_, _, cx| {
            target.update(cx, |this, cx| {
                this.weekly = weekly;
                cx.notify();
            })
        });
    }
    let mut day = Select::new("reset-day").color(tw::VIOLET_400);
    for (n, label) in [
        (1, "월요일 (기본)"),
        (2, "화요일"),
        (3, "수요일"),
        (4, "목요일 (청소)"),
        (5, "금요일"),
        (6, "토요일"),
        (0, "일요일"),
    ] {
        let target = view_entity.clone();
        day = day.option(
            ("day", n as usize),
            label,
            view.day == n,
            move |_, _, cx| {
                target.update(cx, |this, cx| {
                    this.day = n;
                    cx.notify();
                })
            },
        );
    }
    let auto_collapse = super::auto_collapse_enabled(cx);
    div()
        .id("add-form")
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(12.))
        .p(px(20.))
        .border_t_1()
        .border_color(alpha(tw::VIOLET_400, 0.3))
        .bg(alpha(tw::SLATE_900, 0.98))
        // 기존 `.add-form-container` `0 -10px 25px` 검정 .5
        .shadow(vec![crate::theme::css_shadow(-10., 25., 0., 0, 0.5)])
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .child(
                    div()
                        .id("btn-auto-collapse")
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .cursor_pointer()
                        .text_size(px(14.))
                        .child(check_mark(auto_collapse, 16., tw::VIOLET_500))
                        .child("조작하지 않을 때 자동 접기")
                        .key_click().on_click(cx.listener(|this, _, _, cx| this.toggle_auto_collapse(cx)))
                        .test_support(),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_300))
                        .child("창 밖으로 마우스를 옮긴 뒤 15초가 지나면 제목줄로 접습니다. 제목에 마우스를 올리거나 펼치기 버튼을 누르면 다시 펼쳐집니다."),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::VIOLET_400))
                .child(div().tracking_widest().child(if editing {
                    "숙제 정보 수정"
                } else {
                    "새로운 숙제 추가"
                }))
                .when(!editing, |d| {
                    d.child(
                        div()
                            .id("form-close")
                            .cursor_pointer()
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_500))
                            .hover(|s| s.text_color(rgb(tw::WHITE)))
                            .child("취소")
                            .key_click().on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_edit_mode(window, cx)
                            }))
                            .test_support(),
                    )
                }),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(div().flex_1().child(form_input(&view.name, cx)))
                .child(div().flex_1().child(form_input(&view.category, cx))),
        )
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(div().flex_1().child(kind))
                .child(hour),
        )
        .when(view.weekly, |d| {
            d.child(day).child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(4.))
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_400))
                            .child("주간 수행 횟수:"),
                    )
                    .child(div().w(px(80.)).child(form_input(&view.max_count, cx))),
            )
        })
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(
                    div()
                        .id("add-submit")
                        .flex_1()
                        .py(px(14.))
                        .rounded(px(12.))
                        // 기존 `text-xs font-black shadow-lg`
                        .shadow_lg()
                        .text_center()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::WHITE))
                        .bg(rgb(if editing {
                            tw::BLUE_600
                        } else {
                            tw::VIOLET_600
                        }))
                        .cursor_pointer()
                        .hover(move |s| {
                            s.bg(rgb(if editing {
                                tw::BLUE_500
                            } else {
                                tw::VIOLET_500
                            }))
                        })
                        .child(if editing {
                            "수정 완료"
                        } else {
                            "목록에 추가하기"
                        })
                        .key_click().on_click(cx.listener(|this, _, window, cx| this.submit(window, cx)))
                        .test_support(),
                )
                .when(editing, |d| {
                    d.child(
                        div()
                            .id("edit-cancel")
                            .px(px(12.))
                            .py(px(8.))
                            .rounded(px(10.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .bg(rgb(tw::SLATE_800))
                            .cursor_pointer()
                            .child("취소")
                            .key_click().on_click(cx.listener(|this, _, window, cx| {
                                this.reset_form(window, cx);
                                this.notice = None;
                                cx.notify();
                            }))
                            .test_support(),
                    )
                }),
        )
        .when_some(view.notice.clone(), |d, n| {
            d.child(
                div()
                    .id("form-notice")
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(10.))
                    .border_1()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .when(n.success, |d| {
                        d.bg(alpha(tw::GREEN_500, 0.15))
                            .border_color(alpha(tw::GREEN_500, 0.4))
                    })
                    .when(!n.success, |d| {
                        d.bg(alpha(tw::AMBER_500, 0.15))
                            .border_color(alpha(tw::AMBER_500, 0.4))
                    })
                    .child(format!(
                        "{}  {}",
                        if n.success { "✓" } else { "⚠" },
                        n.message
                    ))
                    .test_support(),
            )
        })
        .when(view.conflict.is_some(), |d| {
            d.child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        chip("conflict-latest", "최신 값 사용".into(), false)
                            .key_click().on_click(cx.listener(|this, _, window, cx| {
                                this.resolve_conflict(true, window, cx)
                            }))
                            .test_support(),
                    )
                    .child(
                        chip("conflict-mine", "내 입력으로 저장".into(), false)
                            .key_click().on_click(cx.listener(|this, _, window, cx| {
                                this.resolve_conflict(false, window, cx)
                            }))
                            .test_support(),
                    ),
            )
        })
        .test_support()
}

fn modal(content: Div) -> Div {
    modal_sized(content, 340., 24., 0.8)
}

/// 기존 모달 카드 (`bg-slate-900 border-violet-500/30 rounded-2xl shadow-2xl`, 폭·여백·뒤 어둡기는 창마다 다름)
fn modal_sized(content: Div, width: f32, pad: f32, dim: f32) -> Div {
    div()
        .absolute()
        .inset_0()
        // 아래 화면으로 누르기가 새지 않게 막는다.
        .occlude()
        .flex()
        .items_center()
        .justify_center()
        .bg(alpha(tw::BLACK, dim))
        .child(
            content
                .w(px(width))
                .p(px(pad))
                .rounded(px(16.))
                .bg(rgb(tw::SLATE_900))
                .border_1()
                .border_color(alpha(tw::VIOLET_500, 0.3))
                .shadow(crate::theme::shadow(crate::theme::Shadow::Xxl)),
        )
}

fn confirm(c: Confirm, cx: &mut Context<ChecklistView>) -> impl IntoElement {
    let text = match c {
        Confirm::Remove(_) => "이 숙제를 삭제할까요?",
        Confirm::Reset => "현재 프로필의 숙제 초기화 시간을 다시 확인할까요?",
    };
    modal(
        div()
            .flex()
            .flex_col()
            .gap(px(20.))
            .child(
                div()
                    .text_size(px(13.))
                    .font_weight(FontWeight::BOLD)
                    .child(text),
            )
            .child(
                div()
                    .flex()
                    .gap(px(8.))
                    .child(
                        chip("confirm-cancel", "취소".into(), false)
                            .flex_1()
                            .text_center()
                            .key_click()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.confirm = None;
                                cx.notify();
                            }))
                            .test_support(),
                    )
                    .child(
                        chip("confirm-ok", "확인".into(), true)
                            .flex_1()
                            .text_center()
                            .key_click()
                            .on_click(
                                cx.listener(|this, _, window, cx| this.confirm_ok(window, cx)),
                            )
                            .test_support(),
                    ),
            ),
    )
}

fn help(cx: &mut Context<ChecklistView>) -> impl IntoElement {
    // 기존 `.guide-card`: 색 상자 안 아이콘과 제목·설명
    let card = |glyph: &'static str, title: &'static str, body: &'static str, color: u32| {
        div()
            .flex()
            .items_start()
            .gap(px(12.))
            .child(
                div()
                    .size(px(32.))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(8.))
                    .bg(alpha(color, 0.2))
                    .child(icon(glyph, 16., color)),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(
                        div()
                            .mb(px(4.))
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_100))
                            .child(title),
                    )
                    .child(
                        // 기존 `text-[11px] leading-relaxed`(최소 12px 규칙으로 12px)
                        div()
                            .text_size(px(12.))
                            .line_height(relative(1.625))
                            .text_color(rgb(tw::SLATE_400))
                            .child(body),
                    ),
            )
    };
    let close = |this: &mut ChecklistView, cx: &mut Context<ChecklistView>| {
        this.help_open = false;
        cx.notify();
    };
    // 기존 `#help-modal`: 폭 420, 여백 28, 뒤 검정 .85
    modal_sized(
        div()
            .flex()
            .flex_col()
            .gap(px(16.))
            .child(
                div()
                    .flex()
                    .justify_between()
                    .items_center()
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .child(icon("circle-help", 20., tw::VIOLET_400))
                            .child(
                                div()
                                    // 기존 `text-sm font-black text-white uppercase`
                                    .text_size(px(14.))
                                    .font_weight(FontWeight::BLACK)
                                    .text_color(rgb(tw::WHITE))
                                    .tracking_widest().child("체크리스트 활용 가이드"),
                            ),
                    )
                    .child(
                        div()
                            .id("help-close")
                            .cursor_pointer()
                            .child(icon("x", 18., tw::SLATE_500))
                            .key_click().on_click(cx.listener(move |this, _, _, cx| close(this, cx)))
                            .test_support(),
                    ),
            )
            .child(card(
                "layout-grid",
                "프로필별 숙제",
                "현재 프로필의 숙제와 완료·제외 상태를 표시합니다. 다른 프로필의 숙제는 프로필 관리에서 전환해 확인하세요.",
                tw::BLUE_400,
            ))
            .child(card(
                "users",
                "프로필 관리",
                "상단 보라색 버튼에서 프로필을 추가하거나 선택할 수 있습니다. 프로필 이름은 자유롭게 정합니다.",
                tw::PURPLE_400,
            ))
            .child(card(
                "circle-check",
                "지능형 완료 정렬",
                "현재 프로필이 수행을 끝낸 숙제는 완료됨 섹션으로 이동합니다.",
                0x4ade80,
            ))
            .child(
                div()
                    .id("help-ok")
                    .w_full()
                    .mt(px(8.))
                    .py(px(12.))
                    .rounded(px(12.))
                    .bg(rgb(tw::SLATE_800))
                    .hover(|s| s.bg(rgb(tw::SLATE_700)))
                    .cursor_pointer()
                    .flex()
                    .justify_center()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::WHITE))
                    .child("확인했습니다")
                    .key_click().on_click(cx.listener(move |this, _, _, cx| close(this, cx)))
                    .test_support(),
            ),
        420.,
        28.,
        0.85,
    )
}
