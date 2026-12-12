//! 루미나의 회랑 길잡이 창 그리기.

use std::collections::HashMap;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::lumina::{self as core, Difficulty, Edge, Mode, REWARD_CUTS, Route, Tag};
use tw_core::tools::{js_number_string, locale};

use super::LuminaView;
use crate::assets::asset_file;
use crate::theme::{alpha, tw};
use crate::widgets::{button, card, icon, note};
use crate::window_frame::{WindowHeader, framed, header_badge, header_button, window_header};

type Cx<'a> = Context<'a, LuminaView>;

/// 그림을 보일 최대 크기
const MAX_W: f32 = 500.;
const MAX_H: f32 = 680.;
/// 노드 원 반지름 (그림 좌표)
const NODE_R: f32 = 16.;

fn sid(prefix: &str, id: impl std::fmt::Display) -> SharedString {
    SharedString::from(format!("{prefix}-{id}"))
}

fn chip(id: SharedString, label: impl Into<SharedString>, active: bool) -> Stateful<Div> {
    div()
        .id(id)
        .flex_1()
        .flex()
        .justify_center()
        .px(px(8.))
        .py(px(5.))
        .rounded(px(7.))
        .border_1()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .cursor_pointer()
        .when(active, |d| {
            d.bg(alpha(tw::SKY_400, 0.18))
                .border_color(alpha(tw::SKY_400, 0.5))
                .text_color(rgb(tw::SKY_400))
        })
        .when(!active, |d| {
            d.border_color(alpha(tw::WHITE, 0.08))
                .text_color(rgb(tw::SLATE_400))
                .hover(|s| s.bg(alpha(tw::WHITE, 0.06)))
        })
        .child(label.into())
}

fn tag_badge(tag: Tag) -> Div {
    let color = match tag {
        Tag::Recommended => tw::EMERALD_400,
        Tag::NotRecommended => tw::ROSE_300,
        Tag::Normal => tw::SKY_400,
    };
    div()
        .px(px(5.))
        .rounded(px(4.))
        .border_1()
        .border_color(alpha(color, 0.3))
        .bg(alpha(color, 0.15))
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(color))
        .child(tag.label())
}

fn header(cx: &mut Cx) -> WindowHeader {
    let btn = |id: &'static str, label: &'static str, primary: bool| button(id, label, primary);
    window_header("compass", tw::SKY_500, tw::SKY_400, "루미나의 회랑 길잡이")
        .badge(header_badge(
            "auto-badge",
            "자동 분석",
            tw::SKY_500,
            tw::SKY_400,
        ))
        .sub("Ctrl+V 로 스크린샷 붙여넣기")
        .action(
            btn("paste", "붙여넣기", true)
                .on_click(cx.listener(|this, _, _, cx| this.paste(cx)))
                .test_support(),
        )
        .action(
            btn("pick-file", "파일 선택", false)
                .on_click(cx.listener(|this, _, _, cx| this.pick_file(cx)))
                .test_support(),
        )
        .action(
            btn("sample-1", "샘플 1", false)
                .on_click(cx.listener(|this, _, _, cx| this.load_sample(1, cx)))
                .test_support(),
        )
        .action(
            btn("sample-2", "샘플 2", false)
                .on_click(cx.listener(|this, _, _, cx| this.load_sample(2, cx)))
                .test_support(),
        )
        .action(
            btn("reset", "초기화", false)
                .on_click(cx.listener(|this, _, _, cx| this.reset(cx)))
                .test_support(),
        )
        .action(
            header_button("minimize", "minus", 14., tw::SLATE_400)
                .on_click(|_, window, _| window.minimize_window())
                .test_support(),
        )
}

fn drop_zone(busy: bool) -> impl IntoElement + use<> {
    div()
        .id("drop-zone")
        .size_full()
        .min_h(px(420.))
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap(px(8.))
        .rounded(px(12.))
        .border_2()
        .border_dashed()
        .border_color(alpha(tw::SKY_400, 0.3))
        .child(icon(if busy { "loader" } else { "image" }, 32., tw::SKY_400))
        .child(
            div()
                .text_size(px(15.))
                .font_weight(FontWeight::BOLD)
                .child(if busy {
                    "분석 중…"
                } else {
                    "스크린샷을 붙여넣으세요"
                }),
        )
        .when(!busy, |d| {
            d.child(note(
                "게임 화면에서 Win + Shift + S 로 회랑 창을 캡처한 뒤 이 창에서 Ctrl + V 를 누르면 자동으로 분석됩니다.",
            ))
            .child(note("그림 파일을 끌어 놓거나 \"파일 선택\"으로 골라도 됩니다."))
        })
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
    let scale = (MAX_W / loaded.width).min(MAX_H / loaded.height).min(1.6);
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
            .child(img(ImageSource::Render(loaded.render.clone())).size_full())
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
                    |d, path| d.child(img(path).size(px(28.))),
                )
                .child(
                    div()
                        .font_weight(FontWeight::BOLD)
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

fn options(view: &LuminaView, cx: &mut Cx) -> Div {
    let mut diffs = div().flex().gap(px(4.));
    for d in Difficulty::ALL {
        diffs = diffs.child(
            chip(sid("diff", d.key()), d.label(), view.difficulty == d)
                .on_click(cx.listener(move |this, _, _, cx| this.set_difficulty(d, cx)))
                .test_support(),
        );
    }
    let mut party = div().flex().gap(px(4.));
    for n in 1..=4u8 {
        party = party.child(
            chip(sid("party", n), format!("{n}명"), view.party == n)
                .on_click(cx.listener(move |this, _, _, cx| this.set_party(n, cx)))
                .test_support(),
        );
    }
    let mut modes = div().flex().gap(px(4.));
    for m in Mode::ALL {
        modes = modes.child(
            chip(sid("mode", m.key()), m.label(), view.mode == m)
                .on_click(cx.listener(move |this, _, _, cx| this.set_mode(m, cx)))
                .test_support(),
        );
    }
    card()
        .gap(px(8.))
        .child(note("난이도"))
        .child(diffs)
        .child(note("편성 인원"))
        .child(party)
        .child(note("탐색 모드"))
        .child(modes)
}

fn stat(id: &'static str, label: &'static str, value: String, color: u32) -> Div {
    div()
        .flex_1()
        .flex()
        .flex_col()
        .gap(px(2.))
        .child(note(label))
        .child(
            div()
                .id(id)
                .text_size(px(16.))
                .font_weight(FontWeight::BOLD)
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
    let mut tabs = div().flex().gap(px(4.));
    if view.routes.len() > 1 {
        for i in 0..view.routes.len() {
            let label = if i == 0 {
                "1순위 (최적)".to_string()
            } else {
                format!("{}순위", i + 1)
            };
            tabs = tabs.child(
                chip(sid("route", i), label, view.selected == i)
                    .on_click(cx.listener(move |this, _, _, cx| this.select_route(i, cx)))
                    .test_support(),
            );
        }
    }
    let pct = route.map_or(0., |r| core::reward_percent(r.score));
    let reward = if view.loaded.is_none() {
        let mut cuts = div().flex().flex_col().gap(px(2.));
        for cut in &REWARD_CUTS[..4] {
            cuts = cuts.child(note(format!(
                "• {}점+ ({}): {}개",
                locale(cut.min_score as f64),
                cut.rank.replace(".0%", "%"),
                locale(cut.seals as f64)
            )));
        }
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(note("스크린샷을 업로드하면 보상 기준이 계산됩니다."))
            .child(cuts)
    } else {
        let (badge, seal, status) = reward_texts(route);
        div()
            .flex()
            .flex_col()
            .gap(px(5.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .when(!badge.is_empty(), |d| {
                        let color = if route.is_some_and(|r| r.achieved.is_some()) {
                            tw::AMBER_300
                        } else {
                            tw::SLATE_400
                        };
                        d.child(
                            div()
                                .id("reward-badge")
                                .px(px(6.))
                                .rounded(px(4.))
                                .bg(alpha(color, 0.18))
                                .text_size(px(12.))
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(color))
                                .child(badge)
                                .test_support(),
                        )
                    })
                    .child(note(seal)),
            )
            .child(
                div()
                    .h(px(6.))
                    .rounded(px(3.))
                    .bg(alpha(tw::WHITE, 0.06))
                    .child(
                        div()
                            .h_full()
                            .rounded(px(3.))
                            .w(relative((pct / 100.) as f32))
                            .bg(rgb(tw::AMBER_400)),
                    ),
            )
            .child(
                div()
                    .id("reward-status")
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_300))
                    .child(status)
                    .test_support(),
            )
    };
    card()
        .gap(px(8.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .child("추천 최적 경로"),
        )
        .child(tabs)
        .child(
            div()
                .flex()
                .gap(px(8.))
                .child(stat("total-score", "예상 점수", score, tw::SKY_400))
                .child(stat("total-nodes", "클리어 노드", nodes, tw::SLATE_100))
                .child(stat("total-time", "예상 시간", time, tw::SLATE_100)),
        )
        .child(note("순위별 인장 보상 컷"))
        .child(reward)
}

fn steps(view: &LuminaView) -> Div {
    let mut list = div().flex().flex_col().gap(px(4.));
    match (view.loaded.as_ref(), view.route()) {
        (Some(loaded), Some(route)) => {
            for (i, (&(r, c), s)) in route.path.iter().zip(&route.steps).enumerate() {
                let id = loaded.reading.missions[r][c];
                let mission = id.map(|m| &core::MISSIONS[m]);
                list = list.child(
                    div()
                        .id(sid("step", i))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .p(px(6.))
                        .rounded(px(8.))
                        .bg(alpha(tw::SLATE_900, 0.6))
                        .border_1()
                        .border_color(alpha(tw::WHITE, 0.05))
                        .text_size(px(12.))
                        .child(
                            div()
                                .size(px(20.))
                                .flex_none()
                                .rounded_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .bg(alpha(tw::SKY_400, 0.2))
                                .text_color(rgb(tw::SKY_400))
                                .font_weight(FontWeight::BOLD)
                                .text_size(px(12.))
                                .child((i + 1).to_string()),
                        )
                        .child(
                            div()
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
                                    .px(px(5.))
                                    .rounded(px(4.))
                                    .bg(alpha(tw::AMBER_500, 0.2))
                                    .text_size(px(12.))
                                    .font_weight(FontWeight::BOLD)
                                    .text_color(rgb(tw::AMBER_300))
                                    .child(format!(
                                        "연속 페널티 (-{}점)",
                                        js_number_string(s.penalty)
                                    )),
                            )
                        })
                        .child(div().flex_1())
                        .child(
                            div()
                                .font_weight(FontWeight::BOLD)
                                .text_color(rgb(tw::SLATE_300))
                                .child(format!("+{}점", locale(s.score))),
                        )
                        .test_support(),
                );
            }
        }
        _ => {
            list = list.child(
                div()
                    .id("no-route")
                    .py(px(12.))
                    .flex()
                    .justify_center()
                    .child(note("경로 없음"))
                    .test_support(),
            );
        }
    }
    card()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .child("진행 순서 및 노드 목록"),
        )
        .child(note("1단계 → 10단계"))
        .child(list)
}

pub fn render(view: &mut LuminaView, _window: &mut Window, cx: &mut Cx) -> impl IntoElement {
    let viewer = match map(view, cx) {
        Some(m) => div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6.))
            .child(m)
            .when(view.busy, |d| d.child(note("분석 중…")))
            .child(note(
                "선을 누르면 연결을 켜고 끕니다. 노드에 마우스를 올리면 미션을 봅니다.",
            ))
            .into_any_element(),
        None => drop_zone(view.busy).into_any_element(),
    };
    let side = div()
        .w(px(330.))
        .flex_none()
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(options(view, cx))
        .child(summary(view, cx))
        .child(steps(view))
        .child(note(
            "클리어 팁: 일반 기준 15초마다 1점씩 차감되므로 보스/기믹 미션을 빠르게 클리어할수록 최종 점수가 높아집니다.",
        ));
    let body = div()
        .id("lumina")
        .track_focus(&view.focus)
        .size_full()
        .bg(crate::theme::panel_glass())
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
        .child(
            div()
                .id("lumina-main")
                .size_full()
                .overflow_y_scroll()
                .flex()
                .flex_col()
                .gap(px(10.))
                .p(px(14.))
                .when_some(view.message.clone(), |d, text| {
                    d.child(
                        div()
                            .id("message")
                            .text_size(px(12.))
                            .text_color(rgb(tw::RED_400))
                            .child(text)
                            .test_support(),
                    )
                })
                .child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(12.))
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .flex()
                                .justify_center()
                                .child(viewer),
                        )
                        .child(side),
                ),
        );
    framed(header(cx), body)
}
