//! 모험 일지 창의 틀(머리줄·조회 범위·탭)과 공용 그리기 도구.

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::diary_view::safe_asset_path;

use super::{DiaryView, ReadPart, Scope, Tab, dialogs, log_tab, loot_tab, stats_tab};
use crate::assets::asset_file;
use crate::features::settings::Tab as SettingsTab;
use crate::icons::icon_path;
use crate::recording::RecordingModel;
use crate::theme::{alpha, tw};

pub fn icon(name: &str, size: f32, color: u32) -> Svg {
    svg()
        .path(icon_path(name))
        .size(px(size))
        .flex_none()
        .text_color(rgb(color))
}

/// 그림 (`assets/...`). 경로가 안전하지 않거나 파일이 없으면 `None`.
pub fn picture(path: &str, size: f32) -> Option<AnyElement> {
    let safe = safe_asset_path(path);
    let file = asset_file(&safe)?;
    Some(img(file).size(px(size)).flex_none().into_any_element())
}

/// 그림이 없으면 아이콘.
pub fn picture_or_icon(path: &str, size: f32, fallback: &str, color: u32) -> AnyElement {
    picture(path, size).unwrap_or_else(|| icon(fallback, size * 0.85, color).into_any_element())
}

/// 둥근 카드 판.
pub fn panel() -> Div {
    div()
        .rounded(px(16.))
        .border_1()
        .border_color(alpha(tw::SLATE_800, 1.0))
        .bg(alpha(tw::SLATE_800, 0.2))
        .p(px(20.))
}

pub fn heading(icon_name: &str, color: u32, text: &str) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .mb(px(12.))
        .text_size(px(13.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::SLATE_300))
        .child(icon(icon_name, 16., color))
        .child(text.to_string())
}

pub fn chip(
    id: impl Into<ElementId>,
    label: String,
    chosen: bool,
    disabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(10.))
        .py(px(4.))
        .rounded(px(8.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .border_1()
        .when(chosen, |d| {
            d.bg(alpha(tw::TEAL_500, 0.2))
                .border_color(alpha(tw::TEAL_500, 0.4))
                .text_color(rgb(tw::TEAL_300))
        })
        .when(!chosen, |d| {
            d.border_color(alpha(tw::SLATE_700, 0.6))
                .text_color(rgb(if disabled {
                    tw::SLATE_600
                } else {
                    tw::SLATE_400
                }))
        })
        .when(!disabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.bg(alpha(tw::SLATE_800, 0.8)))
        })
        .child(label)
}

fn scope_bar(view: &DiaryView, cx: &mut Context<DiaryView>) -> Option<AnyElement> {
    if !view.source.as_ref().is_some_and(|s| s.profiles_enabled()) {
        return None;
    }
    let model = RecordingModel::global(cx).read(cx);
    let active = model.active.clone().filter(|_| !model.selection_required);
    let mut options = vec![
        (Scope::All, "모든 프로필".to_string()),
        (Scope::Unassigned, "미배정 기록".to_string()),
    ];
    for p in &model.profiles {
        let mut label = DiaryView::profile_label(&p.id, cx);
        if active.as_deref() == Some(p.id.as_str()) {
            label.push_str(" · 현재 사용");
        }
        options.push((Scope::Profile(p.id.clone()), label));
    }
    let note = if view.scope == Scope::Unassigned {
        "조회 중: 미배정 기록. 아래 프로필 선택은 새 수동 기록의 저장 대상입니다."
    } else {
        "조회 범위와 새 수동 기록의 저장 대상은 별도로 선택합니다."
    };
    let chips = options.into_iter().enumerate().map(|(i, (scope, label))| {
        let chosen = view.scope == scope;
        chip(("scope", i), label, chosen, false)
            .on_click(cx.listener(move |this, _, _, cx| {
                this.set_scope(scope.clone(), cx);
                cx.notify();
            }))
            .test_support()
    });
    Some(
        div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap(px(6.))
            .px(px(20.))
            .py(px(8.))
            .border_b_1()
            .border_color(alpha(tw::SLATE_800, 1.0))
            .child(
                div()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_400))
                    .child("조회 범위"),
            )
            .children(chips)
            .child(
                div()
                    .text_size(px(11.))
                    .text_color(rgb(tw::SLATE_500))
                    .child(note),
            )
            .child(
                div()
                    .id("archives-open")
                    .px(px(10.))
                    .py(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(alpha(tw::SLATE_700, 0.6))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_400))
                    .cursor_pointer()
                    .hover(|s| s.bg(alpha(tw::SLATE_800, 0.8)))
                    .child("이전 프로필 정리")
                    .on_click(cx.listener(|this, _, _, cx| this.open_archives(cx)))
                    .test_support(),
            )
            .into_any_element(),
    )
}

fn tab_button(
    tab: Tab,
    current: Tab,
    icon_name: &str,
    title: &str,
    cx: &mut Context<DiaryView>,
) -> impl IntoElement {
    let on = tab == current;
    let id = match tab {
        Tab::Log => "tab-log",
        Tab::Stats => "tab-stats",
        Tab::Loot => "tab-loot",
    };
    div()
        .id(id)
        .size(px(40.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(12.))
        .cursor_pointer()
        .border_1()
        .when(on, |d| {
            d.bg(alpha(tw::TEAL_500, 0.2))
                .border_color(alpha(tw::TEAL_500, 0.3))
        })
        .when(!on, |d| {
            d.border_color(alpha(tw::SLATE_800, 0.0))
                .hover(|s| s.bg(alpha(tw::SLATE_800, 1.0)))
        })
        .child(icon(
            icon_name,
            20.,
            if on { tw::TEAL_400 } else { tw::SLATE_500 },
        ))
        .on_click(cx.listener(move |this, _, _, cx| {
            this.set_tab(tab);
            cx.notify();
        }))
        .tooltip_text(title.to_string())
        .test_support()
}

trait TooltipText {
    fn tooltip_text(self, text: String) -> Self;
}
impl TooltipText for Stateful<Div> {
    fn tooltip_text(self, text: String) -> Self {
        self.tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(text.clone()).build(window, cx)
        })
    }
}

pub fn with_tooltip(el: Stateful<Div>, text: String) -> Stateful<Div> {
    el.tooltip_text(text)
}

pub fn render_root(
    view: &mut DiaryView,
    window: &mut Window,
    cx: &mut Context<DiaryView>,
) -> AnyElement {
    let header = div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(20.))
        .py(px(12.))
        .border_b_1()
        .border_color(alpha(tw::SLATE_800, 1.0))
        .child(
            div()
                .size(px(36.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(10.))
                .bg(alpha(tw::TEAL_500, 0.1))
                .border_1()
                .border_color(alpha(tw::TEAL_500, 0.2))
                .child(icon("book-heart", 20., tw::TEAL_400)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BLACK)
                        .child("모험 일지"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child("Adventure Log"),
                ),
        )
        .child(div().flex_1())
        .child(dialogs::export_button(cx))
        .child(
            div()
                .id("loot-settings")
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(tw::SLATE_800)))
                .child(icon("settings", 18., tw::SLATE_400))
                .on_click(cx.listener(|_, _, _, cx| {
                    open_settings_section(
                        SettingsTab::ChatLog,
                        crate::features::settings::LOOT_SECTION,
                        cx,
                    )
                }))
                .tooltip_text("득템 설정".into())
                .test_support(),
        )
        .child(
            div()
                .id("data-settings")
                .size(px(32.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(8.))
                .cursor_pointer()
                .hover(|s| s.bg(rgb(tw::SLATE_800)))
                .child(icon("database", 18., tw::SLATE_400))
                .on_click(cx.listener(|_, _, _, cx| {
                    open_settings_section(SettingsTab::Data, "모험 일지 데이터 보관", cx)
                }))
                .tooltip_text("모험일지 보관 설정".into())
                .test_support(),
        );
    let error = (!view.read_errors.is_empty()).then(|| {
        div()
            .px(px(20.))
            .py(px(8.))
            .text_size(px(12.))
            .text_color(rgb(tw::RED_400))
            .child(
                "기록을 불러오지 못했습니다. 조회 범위와 저장 상태를 확인한 뒤 다시 시도해 주세요.",
            )
    });
    let unavailable = view.source.is_none().then(|| {
        let reason = RecordingModel::global(cx)
            .read(cx)
            .unavailable
            .clone()
            .unwrap_or_else(|| "기록 엔진이 준비되지 않았습니다.".into());
        div()
            .px(px(20.))
            .py(px(8.))
            .text_size(px(12.))
            .text_color(rgb(tw::RED_400))
            .child(format!("일지를 읽을 수 없습니다: {reason}"))
    });
    let rail = div()
        .w(px(56.))
        .flex_none()
        .flex()
        .flex_col()
        .items_center()
        .py(px(16.))
        .gap(px(16.))
        .border_r_1()
        .border_color(alpha(tw::SLATE_800, 1.0))
        .bg(alpha(tw::SLATE_900, 0.8))
        .child(tab_button(
            Tab::Log,
            view.tab,
            "calendar-days",
            "활동 기록",
            cx,
        ))
        .child(tab_button(
            Tab::Stats,
            view.tab,
            "chart-column",
            "통계 리포트",
            cx,
        ))
        .child(tab_button(Tab::Loot, view.tab, "sparkles", "득템 기록", cx));
    let body = match view.tab {
        Tab::Log => log_tab::render(view, window, cx),
        Tab::Stats => stats_tab::render(view, window, cx),
        Tab::Loot => loot_tab::render(view, window, cx),
    };
    let _ = ReadPart::Month;
    let export = dialogs::render_export(view, cx);
    let archives = dialogs::render_archives(view, cx);
    div()
        .relative()
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(tw::SLATE_900))
        .text_color(rgb(tw::SLATE_200))
        .child(header)
        .children(scope_bar(view, cx))
        .children(unavailable)
        .children(error)
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .overflow_hidden()
                .child(rail)
                .child(div().flex_1().min_w_0().h_full().child(body)),
        )
        .children(export)
        .children(archives)
        .into_any_element()
}

/// 설정 창의 그 묶음으로 간다 (기존 `openDataSettingsDirect`·`openLootSettingsDirect`).
fn open_settings_section(tab: SettingsTab, section: &'static str, cx: &mut App) {
    use crate::features::settings::{self, Jump, SettingsView};
    let result = crate::window_registry::WindowRegistry::open_with::<SettingsView>(
        settings::ID,
        cx,
        |v, _, cx| v.jump(Jump::Section(tab, section), cx),
    );
    if let Err(e) = result {
        eprintln!("[모험 일지] 설정 창을 열지 못했습니다: {e}");
    }
}
