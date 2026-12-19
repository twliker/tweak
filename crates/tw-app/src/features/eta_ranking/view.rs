//! 에타 랭킹 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone, WithScrollbar};
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::eta_ranking::{self as core, Entry, List, Medal};

use super::EtaRankingView;
use crate::theme::{alpha, tw};
use crate::widgets::icon;
use crate::window_frame::{WindowHeader, header_button, sub_text, window_header};

type Cx<'a> = Context<'a, EtaRankingView>;

const BACKGROUND: u32 = 0x0f121e;

fn medal_color(m: Medal) -> u32 {
    match m {
        Medal::Gold => tw::YELLOW_400,
        Medal::Silver => tw::SLATE_300,
        Medal::Bronze => tw::ORANGE_400,
        Medal::Plain => tw::SLATE_500,
    }
}

fn header(view: &EtaRankingView, cx: &mut Cx) -> WindowHeader {
    window_header("trophy", tw::YELLOW_500, tw::YELLOW_400, "에타 랭킹 조회")
        .sub_element(
            sub_text(view.board.update.clone())
                .id("last-update")
                .test_support(),
        )
        .action(
            crate::widgets::tip(
                header_button("refresh-eta-cache", "database", 16., tw::SLATE_400),
                "채팅의 에타 배지 데이터 갱신",
            )
            .when(view.cache_busy, |d| d.opacity(0.5))
            .key_click()
            .on_click(cx.listener(|this, _, _, cx| this.refresh_cache(cx)))
            .test_support(),
        )
        .action(
            crate::widgets::tip(
                header_button(
                    "refresh",
                    // 기존 새로고침 단추는 그림이 바뀌지 않는다 (도는 그림은 검색 단추에).
                    "refresh-cw",
                    16.,
                    tw::SLATE_400,
                ),
                "새로고침",
            )
            .when(view.board.loading, |d| d.opacity(0.5))
            .key_click()
            .on_click(cx.listener(|this, _, window, cx| this.refresh(window, cx)))
            .test_support(),
        )
}

fn servers(view: &EtaRankingView, cx: &mut Cx) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(12.))
        .px(px(16.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .mr(px(8.))
                .child("서버"),
        )
        .children(core::SERVERS.iter().map(|&(code, name)| {
            let on = view.board.server == code;
            let group = SharedString::from(format!("server-{code}"));
            div()
                .id(group.clone())
                .group(group.clone())
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .key_click()
                .on_click(
                    cx.listener(move |this, _, window, cx| this.choose_server(code, window, cx)),
                )
                .child(
                    div()
                        .size(px(14.))
                        .rounded_full()
                        .border_1()
                        .border_color(rgb(if on { tw::AMBER_500 } else { tw::SLATE_500 }))
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| {
                            d.child(div().size(px(7.)).rounded_full().bg(rgb(tw::AMBER_500)))
                        }),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        // 기존: 늘 slate-300, 올리면 흰색
                        .text_color(rgb(tw::SLATE_300))
                        .group_hover(group, |s| s.text_color(rgb(tw::WHITE)))
                        .child(name),
                )
                .test_support()
        }))
}

fn search_bar(view: &EtaRankingView, cx: &mut Cx) -> Div {
    let button = div()
        .id("search-btn")
        .w(px(64.))
        .py(px(8.))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        // 기존 `bg-amber-600 hover:bg-yellow-500 font-black`
        .bg(rgb(0xd97706))
        .shadow(crate::theme::shadow(crate::theme::Shadow::Lg))
        .text_size(px(12.))
        .font_weight(FontWeight::BLACK)
        .text_color(rgb(tw::WHITE))
        .cursor_pointer()
        .hover(|s| s.bg(rgb(0xeab308)))
        .key_click()
        .on_click(cx.listener(|this, _, window, cx| this.search(window, cx)))
        // 기존 `fetchRanking`: 조회 중에는 글 대신 도는 loader-2
        .map(|d| {
            if view.board.loading {
                d.child(crate::widgets::spin_icon(
                    "search-spin",
                    "loader-circle",
                    16.,
                    tw::WHITE,
                ))
            } else {
                d.child("검색")
            }
        })
        .test_support();
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .p(px(6.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        // 기존 `focus-within:border-yellow-500/50`
        .border_color(if crate::widgets::has_focus(&view.search, cx) {
            alpha(tw::YELLOW_500, 0.5)
        } else {
            alpha(tw::WHITE, 0.05)
        })
        .child(div().pl(px(8.)).child(icon("search", 15., tw::SLATE_400)))
        .child(
            div()
                .flex_1()
                .child(Input::new(&view.search).no_menu().appearance(false).px_0()),
        )
        .child(button)
}

fn safety(compact: bool, cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_col()
        .gap(px(4.))
        .mt(px(4.))
        // 기존 `.eta-safety-note`: p-3, 좁으면 10px
        .p(px(if compact { 10. } else { 12. }))
        .rounded(px(12.))
        .bg(alpha(tw::RED_500, 0.1))
        .border_1()
        .border_color(alpha(tw::RED_500, 0.2))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::RED_400))
                .child(icon("triangle-alert", 15., tw::RED_400))
                .child("사기 거래 주의!"),
        )
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_300))
                .child("에타 레벨이 높다고 무조건 신뢰할 수는 없지만, 사기꾼을 거르는 최소한의 지표가 될 수 있습니다.")
                .child("아래 글을 참고하여 안전하게 거래하세요."),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(6.))
                .mt(px(6.))
                .children(core::SAFETY_LINKS.iter().enumerate().map(|(i, &(label, url))| {
                    div()
                        .id(SharedString::from(format!("safety-link-{i}")))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::YELLOW_400))
                        .cursor_pointer()
                        .hover(|s| s.text_color(rgb(tw::PINK_300)).underline())
                        .key_click().on_click(cx.listener(move |this, _, _, cx| this.open_link(url, cx)))
                        .child(icon("external-link", 12., tw::YELLOW_400))
                        .child(label)
                        .test_support()
                })),
        )
}

fn row(i: usize, e: &Entry) -> Stateful<Div> {
    div()
        .id(SharedString::from(format!("rank-row-{i}")))
        .flex()
        .items_center()
        .gap(px(8.))
        .px(px(12.))
        .py(px(10.))
        .rounded(px(10.))
        .bg(alpha(tw::WHITE, 0.03))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .w(px(40.))
                .flex_none()
                .flex()
                .justify_center()
                .text_size(px(14.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(medal_color(core::medal(e.rank))))
                .child(e.rank.to_string()),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .child(
                    div()
                        .truncate()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(e.nickname.clone()),
                )
                .child(
                    div()
                        .truncate()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .child(e.character),
                ),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .items_end()
                .child(
                    div()
                        .flex()
                        .gap(px(4.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .child(div().text_color(rgb(tw::SLATE_500)).child("Lv."))
                        .child(
                            div()
                                .text_color(rgb(tw::YELLOW_400))
                                .child(core::number_text(e.level)),
                        ),
                )
                .child(
                    div()
                        .mt(px(2.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_500))
                        .child(core::point_text(e.point)),
                ),
        )
}

fn results(view: &EtaRankingView) -> WithScrollbar<Stateful<Div>> {
    let search = view.board.title == core::TITLE_SEARCH;
    let body: AnyElement = match (&view.board.list, view.board.list.message()) {
        (List::Rows(entries), _) => div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .children(
                entries
                    .iter()
                    .enumerate()
                    .map(|(i, e)| row(i, e).test_support()),
            )
            .into_any_element(),
        (list, Some(text)) => div()
            .id("ranking-message")
            .py(px(if matches!(list, List::Empty) {
                40.
            } else {
                24.
            }))
            .flex()
            .justify_center()
            .text_size(px(14.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(if matches!(list, List::Failed) {
                tw::RED_300
            } else {
                tw::SLATE_300
            }))
            .child(text)
            .test_support()
            .into_any_element(),
        (_, None) => div().into_any_element(),
    };
    div()
        .id("ranking-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::PANEL)
        .pr(px(4.))
        .child(
            div()
                .id("result-title")
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(4.))
                .mb(px(12.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_500))
                .child(icon(
                    if search { "search" } else { "users" },
                    13.,
                    tw::SLATE_500,
                ))
                .child(view.board.title)
                .test_support(),
        )
        .child(body)
}

pub fn render(view: &EtaRankingView, compact: bool, cx: &mut Cx) -> impl IntoElement + use<> {
    div()
        .track_focus(&view.focus)
        .size_full()
        .flex()
        .flex_col()
        .bg(rgb(BACKGROUND))
        .text_color(rgb(tw::SLATE_200))
        .child(header(view, cx))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                // 기존 `.eta-content p-6 gap-5`, 좁거나 낮으면 16px·14px
                .gap(px(if compact { 14. } else { 20. }))
                .p(px(if compact { 16. } else { 24. }))
                .child(servers(view, cx))
                .child(search_bar(view, cx))
                .child(safety(compact, cx))
                .when(view.board.stale, |d| {
                    d.child(
                        div()
                            .id("stale-note")
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::AMBER_300))
                            .child(core::STALE_NOTE)
                            .test_support(),
                    )
                })
                .children(view.cache_result.map(|(text, error)| {
                    div()
                        .id("eta-cache-result")
                        .text_size(px(12.))
                        .text_color(rgb(if error { tw::RED_300 } else { tw::EMERALD_400 }))
                        .child(text)
                        .test_support()
                }))
                .children(view.message.clone().map(|m| {
                    div()
                        .id("link-message")
                        .text_size(px(12.))
                        .text_color(rgb(tw::RED_300))
                        .child(m)
                        .test_support()
                }))
                .child(results(view)),
        )
}
