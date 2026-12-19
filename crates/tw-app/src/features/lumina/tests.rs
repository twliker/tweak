//! 루미나의 회랑 길잡이 창 UI 테스트 (샘플 그림, 테스트 클립보드).

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext as _, Bounds, ClipboardItem, Entity, Image, ImageFormat, Point, SharedString,
    TestAppContext, WindowBounds, WindowHandle, WindowOptions, px, size,
};
use serde_json::Value;
use tw_core::tools::lumina::{Difficulty, Edge, Mode};

use super::LuminaView;
use super::view::reward_texts;
use crate::assets::asset_file;

fn golden() -> Value {
    serde_json::from_str(include_str!(
        "../../../../tw-core/tests/fixtures/lumina_golden.json"
    ))
    .unwrap()
}

/// 생성기가 같은 샘플(변형 없음)을 읽고 찾은 경로 점수
fn golden_scores(sample: &str, run: usize) -> Vec<i64> {
    let g = golden();
    let case = g["images"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["sample"] == sample && c["transform"]["name"] == "same")
        .unwrap()
        .clone();
    case["runs"][run]["routes"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["score"].as_i64().unwrap())
        .collect()
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<LuminaView>, Entity<LuminaView>) {
    cx.update(gpui_kit::init);
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1100.), px(3000.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| LuminaView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<LuminaView>, ids: &[&str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            window.click(SharedString::from(id.to_string()), cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn visible(cx: &mut TestAppContext, handle: WindowHandle<LuminaView>, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn scores(view: &Entity<LuminaView>, cx: &mut TestAppContext) -> Vec<i64> {
    view.read_with(cx, |v, _| v.routes.iter().map(|r| r.score).collect())
}

#[gpui_kit::test]
fn opens_with_drop_zone(cx: &mut TestAppContext) {
    let (handle, view) = open(cx);
    assert!(visible(cx, handle, "drop-zone"));
    assert!(!visible(cx, handle, "map"));
    assert!(
        !visible(cx, handle, "no-route"),
        "기존처럼 읽기 전엔 목록이 비어 있다"
    );
    for id in [
        "diff-hell",
        "party-4",
        "mode-fastClear",
        "sample-2",
        "pick-file",
        "drop-sample-1",
        "reward-badge",
        "reward-seal",
    ] {
        assert!(visible(cx, handle, id), "{id}");
    }
    view.read_with(cx, |v, _| {
        assert!(v.routes.is_empty());
        assert_eq!(v.difficulty, Difficulty::Normal);
    });
}

#[gpui_kit::test]
fn sample_is_read_and_routes_match_the_old_app(cx: &mut TestAppContext) {
    let (handle, view) = open(cx);
    click(cx, handle, &["sample-1"]);
    assert_eq!(scores(&view, cx), golden_scores("path1.png", 0));
    for id in [
        "map",
        "node-0-0",
        "node-9-4",
        "step-0",
        "route-2",
        "reward-status",
    ] {
        assert!(visible(cx, handle, id), "{id}");
    }
    assert!(!visible(cx, handle, "drop-zone"));

    // 지옥·4명·최다 노드, 어려움·2명·최단 쾌속 (생성기와 같은 순서로 바꾼다)
    click(cx, handle, &["diff-hell", "party-4", "mode-maxNodes"]);
    assert_eq!(scores(&view, cx), golden_scores("path1.png", 1));
    click(cx, handle, &["diff-hard", "party-2", "mode-fastClear"]);
    assert_eq!(scores(&view, cx), golden_scores("path1.png", 2));

    click(cx, handle, &["route-1"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.selected, 1);
        assert_eq!(v.mode, Mode::FastClear);
    });
    click(cx, handle, &["mode-highScore"]);
    view.read_with(cx, |v, _| assert_eq!(v.selected, 0, "모드를 바꾸면 1순위"));

    click(cx, handle, &["reset"]);
    assert!(visible(cx, handle, "drop-zone"));
    view.read_with(cx, |v, _| {
        assert!(v.loaded.is_none() && v.routes.is_empty())
    });
}

#[gpui_kit::test]
fn clicking_a_line_toggles_the_connection(cx: &mut TestAppContext) {
    let (handle, view) = open(cx);
    click(cx, handle, &["sample-2"]);
    // 1순위 경로의 첫 아래로 가는 선 가운데를 누른다
    let (edge, mid, before) = view.read_with(cx, |v, _| {
        let route = v.route().unwrap();
        let p = &v.loaded.as_ref().unwrap().reading.points;
        let edge = route
            .path
            .windows(2)
            .find_map(|w| Edge::between(w[0], w[1]).filter(|e| !matches!(e, Edge::Horizontal(..))))
            .unwrap();
        let ((r1, c1), (r2, c2)) = edge.ends();
        let mid = (
            (p[r1][c1].x + p[r2][c2].x) / 2.,
            (p[r1][c1].y + p[r2][c2].y) / 2.,
        );
        (edge, mid, route.path.clone())
    });
    view.update(cx, |v, cx| v.click_image(mid.0, mid.1, cx));
    view.read_with(cx, |v, _| {
        assert!(!v.loaded.as_ref().unwrap().reading.connections.get(edge));
        assert!(
            v.routes.iter().all(|r| r.path != before),
            "끊은 선을 지나는 경로는 없다"
        );
    });
    view.update(cx, |v, cx| v.click_image(mid.0, mid.1, cx));
    view.read_with(cx, |v, _| assert_eq!(v.route().unwrap().path, before));
    // 노드 위를 누르면 아무것도 바꾸지 않는다
    let node = view.read_with(cx, |v, _| v.loaded.as_ref().unwrap().reading.points[0][0]);
    view.update(cx, |v, cx| v.click_image(node.x, node.y, cx));
    view.read_with(cx, |v, _| assert_eq!(v.route().unwrap().path, before));
    let _ = handle;
}

#[gpui_kit::test]
fn paste_drop_and_bad_images(cx: &mut TestAppContext) {
    let (handle, view) = open(cx);
    // 글만 있으면 알린다
    cx.write_to_clipboard(ClipboardItem::new_string("hello".into()));
    // 기존처럼 단추 없이 Ctrl+V 로 붙인다
    view.update(cx, |v, cx| v.paste(cx));
    cx.run_until_parked();
    assert!(visible(cx, handle, "message"));

    let bytes = std::fs::read(asset_file("lumina/path2.png").unwrap()).unwrap();
    cx.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(
        ImageFormat::Png,
        bytes,
    )));
    view.update(cx, |v, cx| v.paste(cx));
    cx.run_until_parked();
    assert_eq!(scores(&view, cx), golden_scores("path2.png", 0));
    assert!(!visible(cx, handle, "message"));

    view.update(cx, |v, cx| v.load_bytes(b"not an image".to_vec(), cx));
    cx.run_until_parked();
    assert!(visible(cx, handle, "message"));
    view.read_with(cx, |v, _| assert!(v.loaded.is_some(), "앞 그림은 그대로"));

    let path = asset_file("lumina/path1.png").unwrap();
    view.update(cx, |v, cx| v.drop_paths(&[path], cx));
    cx.run_until_parked();
    assert_eq!(scores(&view, cx), golden_scores("path1.png", 0));

    // 노드 위에 마우스를 올리면 미션 설명
    view.update(cx, |v, cx| v.set_hover(Some((0, 0)), cx));
    assert!(visible(cx, handle, "node-tooltip"));
    view.update(cx, |v, cx| v.set_hover(None, cx));
    assert!(!visible(cx, handle, "node-tooltip"));

    // 경로 목록 항목에 마우스를 올리면 지도의 그 칸을 강조한다
    let first = view.read_with(cx, |v, _| v.route().map(|r| r.path[0]));
    assert!(first.is_some());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.hover("step-0", cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| assert_eq!(v.list_hover, first));
}

#[gpui_kit::test]
fn reward_texts_follow_the_old_wording(cx: &mut TestAppContext) {
    let (handle, view) = open(cx);
    click(cx, handle, &["sample-1"]);
    view.read_with(cx, |v, _| {
        let route = v.route().unwrap();
        let (badge, seal, status) = reward_texts(Some(route));
        assert_eq!(badge, "상위 70.0% 달성");
        assert_eq!(seal, "회랑의 인장 600개 획득 가능");
        assert_eq!(
            status,
            "다음 목표 [상위 35.0% / 인장 1000개]까지 +59점 필요"
        );
    });
    assert_eq!(
        reward_texts(None).2,
        "도달 가능한 10단계 경로가 없습니다. (연결선 확인)"
    );
}
