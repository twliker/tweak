//! 지도와 경로 그리기 (편집 창·오버레이 창이 함께 쓴다).

use std::cell::Cell;
use std::rc::Rc;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::tools::hunting_path::{
    MAP_HEIGHT, MAP_WIDTH, Scene, Simulator, Target, arrow_points, node_fill, node_radius,
};

use super::parse_color;
use crate::assets::asset_file;
use crate::theme::{alpha, tw};

/// 그린 지도 영역 (창 안 논리 픽셀). 마우스 위치를 지도 기준으로 바꿀 때 쓴다.
pub type MapBounds = Rc<Cell<Option<Bounds<Pixels>>>>;

fn color_of(text: &str, fallback: &str) -> Rgba {
    parse_color(text)
        .or_else(|| parse_color(fallback))
        .unwrap_or(rgb(tw::EMERALD_400))
}

fn pt(origin: Point<Pixels>, p: (f64, f64)) -> Point<Pixels> {
    point(origin.x + px(p.0 as f32), origin.y + px(p.1 as f32))
}

/// 선·화살표 (그리고 마우스를 올린 선의 옅은 강조)
fn paint_lines(
    scene: &Scene,
    hover: Option<Target>,
    path_color: &str,
    bounds: Bounds<Pixels>,
    window: &mut Window,
) {
    let o = bounds.origin;
    if let Some(Target::Segment(i)) = hover
        && let Some(l) = scene.lines.get(i)
    {
        let mut b = PathBuilder::stroke(px(15.));
        b.move_to(pt(o, l.from));
        b.line_to(pt(o, l.to));
        if let Ok(path) = b.build() {
            window.paint_path(path, alpha_rgba(color_of(path_color, path_color), 0.15));
        }
    }
    for l in &scene.lines {
        let color = color_of(&l.color, path_color);
        let mut b = PathBuilder::stroke(px(l.width as f32));
        b.move_to(pt(o, l.from));
        b.line_to(pt(o, l.to));
        if let Ok(path) = b.build() {
            window.paint_path(path, color);
        }
        if let Some(marker) = l.arrow.as_deref().and_then(|id| scene.marker(id)) {
            let [a, tip, c] = arrow_points(l, marker);
            let mut b = PathBuilder::fill();
            b.move_to(pt(o, a));
            b.line_to(pt(o, tip));
            b.line_to(pt(o, c));
            b.close();
            if let Ok(path) = b.build() {
                window.paint_path(path, color_of(&marker.color, path_color));
            }
        }
    }
}

fn alpha_rgba(c: Rgba, a: f32) -> Rgba {
    Rgba { a: c.a * a, ..c }
}

/// 지도 그림·선·(편집이면) 점. 크기는 828×496 × 배율.
pub fn map_layer(
    sim: &Simulator,
    hover: Option<Target>,
    show_nodes: bool,
    bounds_cell: MapBounds,
) -> AnyElement {
    let scene = sim.scene();
    let width = (MAP_WIDTH * sim.scale) as f32;
    let height = (MAP_HEIGHT * sim.scale) as f32;
    let image = sim.ground().and_then(|g| asset_file(&g.image));
    let path_color = sim.color.clone();
    let lines = scene.clone();
    let nodes = if show_nodes {
        scene
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let hovered = hover == Some(Target::Node(i));
                let r = node_radius(n.kind, hovered) as f32;
                let fill = node_fill(n.kind, hovered, &path_color);
                let (border, border_w) = if n.kind.active || hovered {
                    (tw::WHITE, if n.kind.active { 1.5 } else { 2.5 })
                } else {
                    (tw::BLACK, 1.5)
                };
                div()
                    .id(SharedString::from(format!("node-{i}")))
                    .absolute()
                    .left(px(n.at.0 as f32 - r))
                    .top(px(n.at.1 as f32 - r))
                    .size(px(r * 2.))
                    .rounded_full()
                    .bg(color_of(fill, &path_color))
                    .border(px(border_w))
                    .border_color(rgb(border))
                    .flex()
                    .items_center()
                    .justify_center()
                    // 기존 `.node-text`: 9px 900, #0f172a
                    .text_size(px(9.))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(tw::SLATE_900))
                    .child(n.label.clone())
                    .test_support()
                    .into_any_element()
            })
            .collect::<Vec<_>>()
    } else {
        Vec::new()
    };
    div()
        .id("map")
        .relative()
        .flex_none()
        .w(px(width))
        .h(px(height))
        .overflow_hidden()
        .children(image.map(|p| {
            img(p)
                .absolute()
                .top_0()
                .left_0()
                .w(px(width))
                .h(px(height))
                .aspect_ratio(width / height)
                .object_fit(ObjectFit::Fill)
                .opacity(sim.opacity as f32)
        }))
        .child(
            canvas(
                move |bounds, _, _| {
                    bounds_cell.set(Some(bounds));
                    bounds
                },
                move |_, bounds, window, _| paint_lines(&lines, hover, &path_color, bounds, window),
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .children(nodes)
        .test_support()
        .into_any_element()
}

/// 지도 상자 바깥 테두리 (편집 창의 어두운 캔버스 영역)
pub fn canvas_frame(inner: impl IntoElement, overlay: bool) -> Div {
    div()
        .flex_none()
        .when(!overlay, |d| {
            d.p(px(8.))
                .rounded(px(16.))
                .bg(rgb(0x070913))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.08))
                // 기존 `.canvas-area` `0 15px 30px` 검정 .4
                .shadow(vec![crate::theme::css_shadow(15., 30., 0., 0, 0.4)])
        })
        .child(inner)
}
