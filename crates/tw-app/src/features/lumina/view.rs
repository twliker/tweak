//! 루미나의 회랑 길잡이 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use std::collections::HashMap;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::lumina::{self as core, Difficulty, Edge, Mode, REWARD_CUTS, Route, Tag};
use tw_core::tools::{js_number_string, locale};

use super::LuminaView;
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::{TipExt as _, icon, note};
use crate::window_frame::{
    CloseLook, WindowHeader, framed, header_badge, header_button, window_header,
};

/// 기존 `font-mono` (윈도 Chromium의 ui-monospace)
const MONO: &str = "Consolas";

type Cx<'a> = Context<'a, LuminaView>;

/// 그림을 보일 최대 크기 (기존 `max-w-full`·`max-h-[82vh]`, 850×750 창의 왼쪽 칸)
const MAX_W: f32 = 423.;
const MAX_H: f32 = 615.;
/// 노드 원 반지름 (그림 좌표)
const NODE_R: f32 = 16.;

fn sid(prefix: &str, id: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

/// 기존 `.chip-btn` (선택지 묶음 안의 한 칸)
fn chip(id: SharedString, label: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .min_w_0()
        .flex()
        .items_center()
        .justify_center()
        .gap(px(4.))
        .py(px(4.))
        .rounded(px(8.))
        .border_1()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(active, |d| {
            d.bg(alpha(tw::SKY_400, 0.15))
                .border_color(alpha(tw::SKY_400, 0.35))
                .text_color(rgb(tw::SKY_400))
        })
        .when(!active, |d| {
            d.bg(alpha(tw::SLATE_900, 0.5))
                .border_color(alpha(tw::WHITE, 0.06))
                .text_color(rgb(tw::SLATE_400))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)).text_color(rgb(tw::SLATE_100)))
        })
        .child(label.into())
}

/// 선택지 칸을 담는 어두운 묶음 (`bg-slate-950/80 p-0.5 rounded-xl border-white/5`)
fn chip_group(gap: f32) -> Div {
    div()
        .flex()
        .gap(px(gap))
        .p(px(2.))
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_950, 0.8))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
}

/// 선택지 묶음 위의 이름 (10px 굵은 회색)
fn option_label(text: &'static str) -> Div {
    div()
        .px(px(2.))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_400))
        .child(text)
}

fn tag_badge(tag: Tag) -> Div {
    let (bg, fg) = match tag {
        Tag::Recommended => (tw::EMERALD_500, tw::EMERALD_300),
        Tag::NotRecommended => (tw::ROSE_500, tw::ROSE_300),
        Tag::Normal => (tw::SKY_500, tw::SKY_300),
    };
    div()
        .flex_none()
        .px(px(6.))
        .py(px(2.))
        .rounded(px(4.))
        .border_1()
        .border_color(alpha(bg, 0.3))
        .bg(alpha(bg, 0.2))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(fg))
        .child(tag.label())
}

/// 머리의 작은 단추 (`px-2 py-1 rounded-lg bg-slate-800/80 border-white/10 text-[11px] font-bold`)
fn head_button(id: &'static str, label: &'static str, lead: Option<&'static str>) -> Stateful<Div> {
    let color = if lead.is_some() {
        tw::SLATE_200
    } else {
        tw::SLATE_300
    };
    div()
        .id(id)
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(if lead.is_some() { 10. } else { 8. }))
        .py(px(4.))
        .rounded(px(8.))
        .bg(alpha(tw::SLATE_800, 0.8))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .cursor_pointer()
        .hover(|s| s.bg(alpha(tw::SLATE_700, 0.8)))
        .when_some(lead, |d, name| d.child(icon(name, 12., color)))
        .child(label)
}

/// 기존 머리: 샘플 1·샘플 2·초기화, 가는 칸막이, 최소화 (붙여넣기·파일 선택은 머리에 없다)
fn header(cx: &mut Cx) -> WindowHeader {
    // 기존 `header.h-12`: 높이 48
    window_header("compass", tw::SKY_500, tw::SKY_400, "루미나의 회랑 길잡이")
        .height(48.)
        .close_look(CloseLook::Compact)
        .badge(header_badge(
            "auto-badge",
            "자동 분석",
            tw::SKY_500,
            tw::SKY_400,
        ))
        // 이 창 머리 글은 대문자로 바꾸지 않은 보통 굵기 (`text-[10px] text-slate-400`)
        .sub_element(
            div()
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child("Ctrl+V 로 스크린샷 붙여넣기"),
        )
        .action(
            head_button("sample-1", "샘플 1", None)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.load_sample(1, cx)))
                .test_support(),
        )
        .action(
            head_button("sample-2", "샘플 2", None)
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.load_sample(2, cx)))
                .test_support(),
        )
        .action(
            head_button("reset", "초기화", Some("refresh-cw"))
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new("새 이미지 등록").build(window, cx)
                })
                .key_click()
                .on_click(cx.listener(|this, _, _, cx| this.reset(cx)))
                .test_support(),
        )
        .action(
            div()
                .w(px(1.))
                .h(px(14.))
                .mx(px(2.))
                .bg(alpha(tw::WHITE, 0.1)),
        )
        .action(
            // 기존 `w-7 h-7 rounded-lg hover:bg-white/5 hover:text-white`
            header_button("minimize", "minus", 14., tw::SLATE_400)
                .size(px(28.))
                .key_click()
                .on_click(|_, window, _| window.minimize_window())
                .test_support(),
        )
}

/// 강조 글(하늘색 굵게)을 섞은 한 줄
fn rich_line(parts: &[(&'static str, bool)]) -> Div {
    div()
        .flex()
        .flex_wrap()
        .justify_center()
        .children(parts.iter().map(|&(text, strong)| {
            div()
                .when(strong, |d| {
                    d.font_weight(FontWeight::BOLD).text_color(rgb(tw::SKY_300))
                })
                .child(text)
        }))
}

/// 기존 `#dropZone`: 점선 유리 카드, 64px 아이콘 칸, 안내 두 줄, 파일 선택·샘플 단추
fn drop_zone(busy: bool, cx: &mut Cx) -> impl IntoElement + use<> {
    let sample = |id: &'static str, label: &'static str| {
        div()
            .id(id)
            .px(px(12.))
            .py(px(8.))
            .rounded(px(12.))
            .bg(rgb(tw::SLATE_900))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.1))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_300))
            .cursor_pointer()
            .hover(|s| s.border_color(alpha(tw::WHITE, 0.2)))
            .child(label)
    };
    div()
        .id("drop-zone")
        .w_full()
        .max_w(px(512.))
        .p(px(32.))
        .flex()
        .flex_col()
        .items_center()
        .rounded(px(14.))
        .bg(alpha(tw::SLATE_900, 0.7))
        .border_2()
        .border_dashed()
        .border_color(alpha(tw::SLATE_700, 0.8))
        .hover(|s| s.border_color(alpha(tw::SKY_500, 0.5)))
        .child(
            div()
                .size(px(64.))
                .mb(px(16.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(16.))
                .bg(alpha(tw::SKY_500, 0.1))
                .border_1()
                .border_color(alpha(tw::SKY_500, 0.2))
                .shadow(crate::theme::tinted_shadow(
                    crate::theme::Shadow::Lg,
                    tw::SKY_500,
                    0.05,
                ))
                .child(icon(
                    if busy { "loader" } else { "image-plus" },
                    32.,
                    tw::SKY_400,
                )),
        )
        .child(
            div()
                .mb(px(4.))
                .text_size(px(16.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_100))
                .child(if busy {
                    "분석 중…"
                } else {
                    "스크린샷을 붙여넣으세요"
                }),
        )
        .child(
            div()
                .mb(px(24.))
                .flex()
                .flex_col()
                .items_center()
                .gap(px(2.))
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child(rich_line(&[
                    ("게임 화면에서 ", false),
                    ("Win + Shift + S", true),
                    (" 로 회랑 창을 캡처한 뒤", false),
                ]))
                .child(rich_line(&[
                    ("이 창에서 ", false),
                    ("Ctrl + V", true),
                    (" 를 누르면 자동으로 분석됩니다.", false),
                ])),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(
                    div()
                        .id("pick-file")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .px(px(16.))
                        .py(px(8.))
                        .rounded(px(12.))
                        .bg(rgb(tw::SKY_500))
                        .shadow(crate::theme::tinted_shadow(
                            crate::theme::Shadow::Lg,
                            tw::SKY_500,
                            0.2,
                        ))
                        .hover(|s| s.bg(rgb(tw::SKY_400)))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_950))
                        .cursor_pointer()
                        .child(icon("folder-open", 14., tw::SLATE_950))
                        .child("파일 선택")
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.pick_file(cx)))
                        .test_support(),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(
                            sample("drop-sample-1", "샘플 1")
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| this.load_sample(1, cx)))
                                .test_support(),
                        )
                        .child(
                            sample("drop-sample-2", "샘플 2")
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| this.load_sample(2, cx)))
                                .test_support(),
                        ),
                ),
        )
        .test_support()
}

/// 점선 (그림 좌표 3 켜고 3 끄기)
fn dashed(path: &mut PathBuilder, a: Point<Pixels>, b: Point<Pixels>, dash: f32) {
    let (dx, dy) = (f32::from(b.x - a.x), f32::from(b.y - a.y));
    let len = (dx * dx + dy * dy).sqrt();
    if len == 0. {
        return;
    }
    let mut t = 0.;
    while t < len {
        let e = (t + dash).min(len);
        path.move_to(point(a.x + px(dx * t / len), a.y + px(dy * t / len)));
        path.line_to(point(a.x + px(dx * e / len), a.y + px(dy * e / len)));
        t += dash * 2.;
    }
}

fn map(view: &LuminaView, cx: &mut Cx) -> Option<impl IntoElement + use<>> {
    let loaded = view.loaded.as_ref()?;
    // 기존 그림은 원래 크기보다 키우지 않는다 (`object-contain`).
    let scale = (MAX_W / loaded.width).min(MAX_H / loaded.height).min(1.);
    let (w, h) = (loaded.width * scale, loaded.height * scale);
    let points = loaded.reading.points;
    let route = view.route();
    let path: Vec<(usize, usize)> = route.map(|r| r.path.clone()).unwrap_or_default();
    let on_path: Vec<Edge> = path
        .windows(2)
        .filter_map(|p| Edge::between(p[0], p[1]))
        .collect();
    let lines: Vec<(Edge, bool)> = Edge::all()
        .into_iter()
        .map(|e| (e, on_path.contains(&e)))
        .filter(|(e, p)| *p || loaded.reading.connections.get(*e))
        .collect();
    let to_px = move |(r, c): (usize, usize), origin: Point<Pixels>| {
        let p = points[r][c];
        point(
            origin.x + px(p.x as f32 * scale),
            origin.y + px(p.y as f32 * scale),
        )
    };
    let overlay = canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let mut normal = PathBuilder::stroke(px(2. * scale));
            let mut active = PathBuilder::stroke(px(4. * scale));
            for (e, on) in &lines {
                let (a, b) = e.ends();
                let (a, b) = (to_px(a, bounds.origin), to_px(b, bounds.origin));
                if *on {
                    active.move_to(a);
                    active.line_to(b);
                } else {
                    dashed(&mut normal, a, b, 3. * scale);
                }
            }
            if let Ok(p) = normal.build() {
                window.paint_path(p, alpha(0x94a3b8, 0.4));
            }
            if let Ok(p) = active.build() {
                window.paint_path(p, rgb(tw::SKY_400));
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size_full();

    let order: HashMap<(usize, usize), usize> =
        path.iter().enumerate().map(|(i, p)| (*p, i + 1)).collect();
    let mut nodes = Vec::new();
    let r_px = NODE_R * scale;
    for (r, row) in points.iter().enumerate() {
        for (c, p) in row.iter().enumerate() {
            let step = order.get(&(r, c)).copied();
            let hovered = view.hover == Some((r, c));
            let listed = view.list_hover == Some((r, c));
            nodes.push(
                div()
                    .id(sid("node", format!("{r}-{c}")))
                    .absolute()
                    .left(px(p.x as f32 * scale - r_px))
                    .top(px(p.y as f32 * scale - r_px))
                    .size(px(r_px * 2.))
                    .rounded_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .when_some(step, |d, n| {
                        d.border_2()
                            .border_color(rgb(tw::SKY_400))
                            .bg(alpha(0x0f172a, if hovered { 0.15 } else { 0.45 }))
                            // 기존 목록 호버: fill rgba(56,189,248,.4)·stroke-width 4
                            .when(listed, |d| d.border_4().bg(alpha(tw::SKY_400, 0.4)))
                            .text_size(px(12. * scale.max(0.8)))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(0xf0f9ff))
                            .child(n.to_string())
                    })
                    .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                        this.set_hover(on.then_some((r, c)), cx)
                    }))
                    .test_support(),
            );
        }
    }
    let tooltip = view.hover.map(|(r, c)| node_tooltip(view, r, c, scale));
    Some(
        div()
            .id("map")
            .relative()
            .flex_none()
            .w(px(w))
            .h(px(h))
            .cursor_pointer()
            .child(
                // GPUI는 둥근 틀로 그림을 잘라 주지 않으므로 그림 모서리를 직접 깎는다 (틀 16 - 테두리 1).
                img(ImageSource::Render(loaded.render.clone()))
                    .size_full()
                    .aspect_ratio(w / h)
                    .rounded(px(15.)),
            )
            .child(overlay)
            .children(nodes)
            .children(tooltip)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |this, e: &MouseDownEvent, _, cx| {
                    if let Some(origin) = this.map_origin.get() {
                        let x = f32::from(e.position.x - origin.x) / scale;
                        let y = f32::from(e.position.y - origin.y) / scale;
                        this.click_image(x as f64, y as f64, cx);
                    }
                }),
            )
            .child({
                let cell = view.map_origin.clone();
                canvas(
                    move |bounds, _, _| cell.set(Some(bounds.origin)),
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full()
            })
            .test_support(),
    )
}

fn node_tooltip(view: &LuminaView, r: usize, c: usize, scale: f32) -> impl IntoElement + use<> {
    let loaded = view.loaded.as_ref().unwrap();
    let p = loaded.reading.points[r][c];
    let id = loaded.reading.missions[r][c];
    let mission = id.map(|i| &core::MISSIONS[i]);
    let step = view
        .route()
        .and_then(|rt| rt.path.iter().position(|n| *n == (r, c)))
        .map(|i| i + 1);
    let score = core::node_score(r, id, view.difficulty);
    let left = (p.x as f32 * scale + 20.)
        .min(loaded.width * scale - 250.)
        .max(4.);
    let top = (p.y as f32 * scale - 20.).max(4.);
    div()
        .id("node-tooltip")
        .absolute()
        .left(px(left))
        .top(px(top))
        .w(px(246.))
        .p(px(10.))
        .rounded(px(10.))
        .bg(rgb(tw::DIARY_HEADER))
        .border_1()
        .border_color(alpha(tw::SKY_400, 0.3))
        .flex()
        .flex_col()
        .gap(px(4.))
        .text_size(px(12.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .child(div().font_weight(FontWeight::BOLD).child(format!(
                    "{}단계 (노드 {})",
                    r + 1,
                    c + 1
                )))
                .child(div().flex_1())
                .child(note(match step {
                    Some(n) => format!("방문 순서: {n}번째"),
                    None => "미경유 노드".into(),
                })),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .when_some(
                    mission.and_then(|m| asset_file(&format!("lumina/icons/{}", m.icon))),
                    |d, path| d.child(img(path).size(px(28.)).aspect_square()),
                )
                .child(
                    // 기존 `#tooltipMission`: font-black text-sm truncate
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_100))
                        .child(mission.map_or("미확인 미션", |m| m.name)),
                )
                .when_some(mission, |d, m| d.child(tag_badge(m.tag))),
        )
        .child(note(format!("기본 점수: {}점", locale(score))))
        .child(
            div()
                .text_color(rgb(tw::SLATE_300))
                .child(mission.map_or("일반 미션", |m| m.guide)),
        )
        .test_support()
}

/// 기존 분석 설정 줄: 난이도·편성 인원을 나란히, 그 아래 탐색 모드
fn options(view: &LuminaView, cx: &mut Cx) -> Div {
    let mut diffs = chip_group(2.);
    for d in Difficulty::ALL {
        diffs = diffs.child(
            chip(sid("diff", d.key()), d.label(), view.difficulty == d)
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set_difficulty(d, cx)))
                .test_support(),
        );
    }
    let mut party = chip_group(2.);
    for n in 1..=4u8 {
        party = party.child(
            chip(sid("party", n), format!("{n}명"), view.party == n)
                // 기존 title: 인원 보너스
                .tip(match n {
                    1 => "1명 (+0%)",
                    2 => "2명 (+4%)",
                    3 => "3명 (+7%)",
                    _ => "4명 (+10%)",
                })
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set_party(n, cx)))
                .test_support(),
        );
    }
    let mut modes = chip_group(4.);
    for (m, (name, color)) in Mode::ALL.into_iter().zip([
        ("trophy", tw::AMBER_400),
        ("layers", tw::SKY_400),
        ("zap", tw::EMERALD_400),
    ]) {
        // 기존 칸은 아이콘이 글자 앞에 온다.
        modes = modes.child(
            div()
                .id(sid("mode", m.key()))
                .flex_1()
                .min_w_0()
                .flex()
                .items_center()
                .justify_center()
                .gap(px(4.))
                .py(px(4.))
                .rounded(px(8.))
                .border_1()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .cursor_pointer()
                .map(|d| {
                    if view.mode == m {
                        d.bg(alpha(tw::SKY_400, 0.15))
                            .border_color(alpha(tw::SKY_400, 0.35))
                            .text_color(rgb(tw::SKY_400))
                    } else {
                        d.bg(alpha(tw::SLATE_900, 0.5))
                            .border_color(alpha(tw::WHITE, 0.06))
                            .text_color(rgb(tw::SLATE_400))
                            .hover(|s| s.bg(alpha(tw::WHITE, 0.06)).text_color(rgb(tw::SLATE_100)))
                    }
                })
                .child(icon(name, 12., color))
                .child(m.label())
                // 기존 title (고득점은 "고득점 루트")
                .tip(match m {
                    Mode::HighScore => "고득점 루트",
                    _ => m.label(),
                })
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.set_mode(m, cx)))
                .test_support(),
        );
    }
    let column = |label: &'static str, group: Div| {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(option_label(label))
            .child(group)
    };
    div()
        .flex_none()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .bg(alpha(tw::SLATE_950, 0.4))
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(column("난이도", diffs))
                .child(column("편성 인원", party)),
        )
        .child(column("탐색 모드", modes))
}

/// 요약 칸 하나: 작은 아이콘 이름과 고정폭 굵은 값
fn stat(
    id: &'static str,
    lead: (&'static str, u32),
    label: &'static str,
    value: String,
    color: u32,
    size: f32,
) -> Div {
    div()
        .flex_1()
        .min_w_0()
        .p(px(8.))
        .rounded(px(12.))
        .bg(alpha(tw::SLATE_950, 0.6))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .mb(px(2.))
                .flex()
                .items_center()
                .gap(px(4.))
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(tw::SLATE_400))
                .child(icon(lead.0, 12., lead.1))
                .child(label),
        )
        .child(
            div()
                .id(id)
                .whitespace_nowrap()
                .font_family(MONO)
                .text_size(px(size))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(color))
                .child(value)
                .test_support(),
        )
}

/// (배지, 인장 글, 상태 글)
pub fn reward_texts(route: Option<&Route>) -> (String, String, String) {
    let Some(r) = route else {
        return (
            String::new(),
            String::new(),
            "도달 가능한 10단계 경로가 없습니다. (연결선 확인)".into(),
        );
    };
    match r.achieved {
        Some(cut) => (
            format!("{} 달성", cut.rank),
            format!("회랑의 인장 {}개 획득 가능", locale(cut.seals as f64)),
            match r.next {
                Some((next, need)) => format!(
                    "다음 목표 [{} / 인장 {}개]까지 +{}점 필요",
                    next.rank,
                    next.seals,
                    locale(need as f64)
                ),
                None => "최고 보상 컷 (상위 2.0%) 충족! 🏆".into(),
            },
        ),
        None => {
            let lowest = REWARD_CUTS[REWARD_CUTS.len() - 1];
            (
                "점수 부족".into(),
                "인장 보상 미달".into(),
                format!(
                    "최소 보상 [{} / 600점]까지 +{}점 필요",
                    lowest.rank,
                    locale((lowest.min_score - r.score) as f64)
                ),
            )
        }
    }
}

/// 기존 요약 카드: 제목과 보상 배지, 세 칸 요약, 대체 경로 탭
fn summary(view: &LuminaView, cx: &mut Cx) -> Div {
    let route = view.route();
    let (score, nodes, time) = match route {
        Some(r) => (
            format!("{}점", locale(r.score as f64)),
            format!("{}개", r.node_count()),
            core::clear_time_text(r.clear_sec),
        ),
        None => ("0점".into(), "0개".into(), "0분 0초".into()),
    };
    let (badge, _, _) = reward_texts(route);
    // 배지는 처음에 "-"(호박색), 달성하면 호박색, 모자라면 회색
    let (badge, achieved_style) = match (view.loaded.is_some(), badge.is_empty()) {
        (true, false) => (badge, route.is_some_and(|r| r.achieved.is_some())),
        _ => ("-".to_string(), true),
    };
    let badge_el = div()
        .id("reward-badge")
        .px(px(8.))
        .py(px(2.))
        .rounded(px(4.))
        .border_1()
        .text_size(px(if view.loaded.is_some() { 11. } else { 10. }))
        .font_weight(FontWeight::BOLD)
        .map(|d| {
            if achieved_style {
                d.bg(alpha(tw::AMBER_500, 0.2))
                    .border_color(alpha(tw::AMBER_500, 0.3))
                    .text_color(rgb(tw::AMBER_300))
            } else {
                d.bg(rgb(tw::SLATE_800))
                    .border_color(rgb(tw::SLATE_700))
                    .text_color(rgb(tw::SLATE_400))
            }
        })
        .child(badge)
        .test_support();
    let mut tabs = div().flex().items_center().gap(px(6.)).pt(px(4.)).w_full();
    if view.routes.len() > 1 {
        for i in 0..view.routes.len() {
            let label = if i == 0 {
                "1순위 (최적)".to_string()
            } else {
                format!("{}순위", i + 1)
            };
            let on = view.selected == i;
            tabs = tabs.child(
                div()
                    .id(sid("route", i))
                    .flex_1()
                    .flex()
                    .justify_center()
                    .py(px(6.))
                    .px(px(4.))
                    .rounded(px(8.))
                    .border_1()
                    .whitespace_nowrap()
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .cursor_pointer()
                    .map(|d| {
                        if on {
                            d.bg(alpha(tw::SKY_500, 0.2))
                                .border_color(alpha(tw::SKY_500, 0.4))
                                .text_color(rgb(tw::SKY_300))
                        } else {
                            d.bg(alpha(tw::SLATE_950, 0.6))
                                .border_color(alpha(tw::WHITE, 0.05))
                                .text_color(rgb(tw::SLATE_400))
                                .hover(|s| {
                                    s.bg(alpha(tw::SLATE_800, 0.4))
                                        .text_color(rgb(tw::SLATE_200))
                                })
                        }
                    })
                    .child(label)
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.select_route(i, cx)))
                    // 기존 title: "N순위: 점수점 / N개 노드 / 시간"
                    .tip({
                        let r = &view.routes[i];
                        format!(
                            "{}순위: {}점 / {}개 노드 / {}",
                            i + 1,
                            locale(r.score as f64),
                            r.node_count(),
                            core::clear_time_text(r.clear_sec)
                        )
                    })
                    .test_support(),
            );
        }
    }
    div()
        .flex_none()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_400))
                        .tracking_wider()
                        .child("추천 최적 경로"),
                )
                .child(badge_el),
        )
        .child(
            div()
                .flex()
                .gap(px(6.))
                .child(stat(
                    "total-score",
                    ("award", tw::AMBER_400),
                    "예상 점수",
                    score,
                    tw::AMBER_300,
                    16.,
                ))
                .child(stat(
                    "total-nodes",
                    ("map-pin", tw::SKY_400),
                    "클리어 노드",
                    nodes,
                    tw::SKY_300,
                    16.,
                ))
                .child(stat(
                    "total-time",
                    ("clock", tw::EMERALD_400),
                    "예상 시간",
                    time,
                    tw::EMERALD_300,
                    15.,
                )),
        )
        .child(tabs)
}

/// 기존 순위별 인장 보상 칸: 제목·인장 글, 막대, 상태 글, 네 컷 표
fn reward(view: &LuminaView) -> Div {
    let route = view.route();
    let pct = route.map_or(0., |r| core::reward_percent(r.score));
    let (seal, status) = if view.loaded.is_none() {
        (
            "-".to_string(),
            "스크린샷을 업로드하면 보상 기준이 계산됩니다.".to_string(),
        )
    } else {
        let (_, seal, status) = reward_texts(route);
        (if seal.is_empty() { "-".into() } else { seal }, status)
    };
    let mut cuts = div()
        .pt(px(8.))
        .border_t_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .flex()
        .flex_wrap()
        .gap_y(px(4.))
        .text_size(px(12.))
        .text_color(rgb(tw::SLATE_400));
    for cut in &REWARD_CUTS[..4] {
        cuts = cuts.child(div().w(relative(0.5)).child(format!(
            "• {}점+ ({}): {}개",
            locale(cut.min_score as f64),
            cut.rank.replace(".0%", "%"),
            locale(cut.seals as f64)
        )));
    }
    div()
        .flex_none()
        .p(px(12.))
        .flex()
        .flex_col()
        .gap(px(10.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .bg(alpha(tw::SLATE_950, 0.3))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_300))
                        .child(icon("gift", 14., tw::SKY_400))
                        .child("순위별 인장 보상 컷"),
                )
                .child(
                    div()
                        .id("reward-seal")
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::AMBER_400))
                        .child(seal)
                        .test_support(),
                ),
        )
        .child(
            div()
                .w_full()
                .h(px(10.))
                .p(px(2.))
                .rounded_full()
                .overflow_hidden()
                .bg(rgb(tw::SLATE_950))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    // 기존 `from-sky-500 via-amber-400 to-emerald-400`: 두 색씩 반으로 나눠 잇는다
                    div()
                        .h_full()
                        .rounded_full()
                        .overflow_hidden()
                        .flex()
                        .w(relative((pct / 100.) as f32))
                        .child(div().h_full().w(relative(0.5)).bg(linear_gradient(
                            90.,
                            linear_color_stop(rgb(tw::SKY_500), 0.),
                            linear_color_stop(rgb(tw::AMBER_400), 1.),
                        )))
                        .child(div().h_full().w(relative(0.5)).bg(linear_gradient(
                            90.,
                            linear_color_stop(rgb(tw::AMBER_400), 0.),
                            linear_color_stop(rgb(tw::EMERALD_400), 1.),
                        ))),
                ),
        )
        .child(
            div()
                .id("reward-status")
                .text_size(px(12.))
                .text_color(rgb(tw::SLATE_400))
                .child(status)
                .test_support(),
        )
        .child(cuts)
}

/// 기존 공략 팁 카드
fn tip() -> Div {
    let lead = "클리어 팁:";
    let text = format!(
        "{lead} 일반 기준 15초마다 1점씩 차감되므로 보스/기믹 미션을 빠르게 클리어할수록 최종 점수가 높아집니다."
    );
    div()
        .flex_none()
        .mx(px(12.))
        .my(px(8.))
        .p(px(12.))
        .rounded(px(12.))
        .bg(alpha(tw::SKY_500, 0.1))
        .border_1()
        .border_color(alpha(tw::SKY_500, 0.2))
        .flex()
        .items_start()
        .gap(px(8.))
        .text_size(px(12.))
        .text_color(rgb(tw::SKY_300))
        .child(div().mt(px(2.)).child(icon("lightbulb", 16., tw::SKY_400)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(StyledText::new(text).with_highlights([(
                    0..lead.len(),
                    HighlightStyle {
                        color: Some(rgb(tw::SKY_200).into()),
                        font_weight: Some(FontWeight::BLACK),
                        ..Default::default()
                    },
                )])),
        )
}

/// 기존 진행 순서 목록 (남은 높이를 채우고 안에서 굴린다)
fn steps(view: &LuminaView, cx: &mut Cx) -> Div {
    let mut list = div()
        .id("step-list")
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .scrollbar_y(Tone::WHITE_5)
        .flex()
        .flex_col()
        .gap(px(6.))
        .pr(px(4.));
    match (view.loaded.as_ref(), view.route()) {
        (Some(loaded), Some(route)) => {
            for (i, (&(r, c), s)) in route.path.iter().zip(&route.steps).enumerate() {
                let id = loaded.reading.missions[r][c];
                let mission = id.map(|m| &core::MISSIONS[m]);
                list = list.child(
                    div()
                        .id(sid("step", i))
                        .flex_none()
                        .on_hover(cx.listener(move |this, on: &bool, _, cx| {
                            if *on {
                                this.set_list_hover(Some((r, c)), cx);
                            } else if this.list_hover == Some((r, c)) {
                                this.set_list_hover(None, cx);
                            }
                        }))
                        .flex()
                        .items_center()
                        .justify_between()
                        .p(px(8.))
                        .rounded(px(8.))
                        .bg(alpha(tw::SLATE_900, 0.6))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.05))
                        .hover(|s| {
                            s.border_color(alpha(tw::SKY_500, 0.4))
                                .bg(alpha(tw::SLATE_800, 0.6))
                        })
                        .text_size(px(12.))
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .flex_wrap()
                                .gap(px(8.))
                                .min_w_0()
                                .child(
                                    div()
                                        .size(px(20.))
                                        .flex_none()
                                        .rounded_full()
                                        .flex()
                                        .items_center()
                                        .justify_center()
                                        .bg(alpha(tw::SKY_500, 0.2))
                                        .border_1()
                                        .border_color(alpha(tw::SKY_500, 0.3))
                                        .text_color(rgb(tw::SKY_400))
                                        .font_weight(FontWeight::BLACK)
                                        .text_size(px(12.))
                                        .child((i + 1).to_string()),
                                )
                                .child(
                                    div()
                                        .min_w_0()
                                        .truncate()
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_200))
                                        .child(match mission {
                                            Some(m) => m.name.to_string(),
                                            None => format!("{}단계 노드", r + 1),
                                        }),
                                )
                                .when_some(mission, |d, m| d.child(tag_badge(m.tag)))
                                .when(s.penalty > 0., |d| {
                                    d.child(
                                        div()
                                            .flex_none()
                                            .px(px(6.))
                                            .py(px(2.))
                                            .rounded(px(4.))
                                            .bg(alpha(tw::AMBER_500, 0.2))
                                            .border_1()
                                            .border_color(alpha(tw::AMBER_500, 0.4))
                                            .text_size(px(12.))
                                            .font_weight(FontWeight::BLACK)
                                            .text_color(rgb(tw::AMBER_300))
                                            .child(format!(
                                                "연속 페널티 (-{}점)",
                                                js_number_string(s.penalty)
                                            )),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex_none()
                                .ml(px(8.))
                                .font_family(MONO)
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(12.))
                                .text_color(rgb(tw::SLATE_300))
                                .child(format!("+{}점", locale(s.score))),
                        )
                        .test_support(),
                );
            }
        }
        // 기존 목록은 그림을 읽기 전엔 비어 있고, 읽었는데 길이 없을 때만 "경로 없음"
        (Some(_), None) => {
            list = list.child(
                div()
                    .id("no-route")
                    .py(px(16.))
                    .flex()
                    .justify_center()
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_500))
                    .child("경로 없음")
                    .test_support(),
            );
        }
        (None, _) => {}
    }
    div()
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .p(px(16.))
        .pt(px(8.))
        .child(
            div()
                .mb(px(8.))
                .flex()
                .items_center()
                .justify_between()
                .text_size(px(12.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_400))
                .child("진행 순서 및 노드 목록")
                .child(
                    div()
                        .text_size(px(12.))
                        .text_color(rgb(tw::SLATE_500))
                        .child("1단계 → 10단계"),
                ),
        )
        .child(list)
}

pub fn render(view: &mut LuminaView, _window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let viewer = match map(view, cx) {
        Some(m) => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .child(
                div()
                    .rounded(px(16.))
                    .overflow_hidden()
                    .border_1()
                    .border_color(alpha(tw::WHITE, 0.1))
                    .bg(alpha(tw::SLATE_950, 0.8))
                    .shadow_2xl()
                    .child(m),
            )
            .when(view.busy, |d| d.child(note("분석 중…")))
            .into_any_element(),
        None => drop_zone(view.busy, cx).into_any_element(),
    };
    // 기존 왼쪽 칸: 짙은 바탕 가운데에 드롭존 또는 그림
    let left = div()
        .id("lumina-viewer")
        .relative()
        .flex_1()
        .min_w_0()
        .h_full()
        .p(px(16.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .overflow_hidden()
        .bg(alpha(tw::SLATE_950, 0.4))
        .child(viewer)
        .when_some(view.message.clone(), |d, text| {
            d.child(
                div()
                    .id("message")
                    .absolute()
                    .top(px(12.))
                    .left(px(16.))
                    .right(px(16.))
                    .px(px(12.))
                    .py(px(8.))
                    .rounded(px(10.))
                    .bg(alpha(tw::RED_500, 0.12))
                    .border_1()
                    .border_color(alpha(tw::RED_500, 0.3))
                    .text_size(px(12.))
                    .text_color(rgb(tw::RED_400))
                    .child(text)
                    .test_support(),
            )
        });
    // 기존 오른쪽 395px 칸
    let side = div()
        .w(px(395.))
        .flex_none()
        .h_full()
        .min_h_0()
        .flex()
        .flex_col()
        .bg(alpha(tw::SLATE_900, 0.5))
        .border_l_1()
        .border_color(alpha(tw::WHITE, 0.1))
        .child(options(view, cx))
        .child(summary(view, cx))
        .child(reward(view))
        .child(tip())
        .child(steps(view, cx));
    let body = div()
        .id("lumina")
        .track_focus(&view.focus)
        .size_full()
        .flex()
        .bg(rgb(0x090d16))
        .text_color(crate::theme::text_primary())
        .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
            let k = &e.keystroke;
            if k.key == "v" && (k.modifiers.control || k.modifiers.platform) {
                this.paste(cx);
            }
        }))
        .on_drop(
            cx.listener(|this, paths: &ExternalPaths, _, cx| this.drop_paths(paths.paths(), cx)),
        )
        .drag_over::<ExternalPaths>(|s, _, _, _| s.bg(alpha(tw::SKY_400, 0.06)))
        .child(left)
        .child(side);
    framed(header(cx), body)
}
