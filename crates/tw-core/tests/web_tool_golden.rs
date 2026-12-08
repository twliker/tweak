//! 외부 사이트 도구 골든: 기존 dist 모듈을 돌린 결과(`tools/golden/gen-web-tool-golden.js`)와 비교한다.

use serde_json::Value;
use tw_core::tools::web_tool::{self as core, FOOTER, HEADER, TOOLS, WebTool};

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/web_tool_golden.json")).unwrap()
}

fn tool(id: &str) -> &'static WebTool {
    TOOLS.iter().copied().find(|t| t.id == id).unwrap()
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap()
}

#[test]
fn tools_match_original_windows() {
    let g = golden();
    let tools = g["tools"].as_array().unwrap();
    assert_eq!(tools.len(), TOOLS.len());
    for t in tools {
        let ours = tool(t["id"].as_str().unwrap());
        assert_eq!(ours.width, f(&t["width"]));
        assert_eq!(ours.height, f(&t["height"]));
        assert_eq!(ours.url, t["url"]);
        assert_eq!(ours.css, t["css"].as_str());
        assert_eq!(HEADER, f(&t["header"]));
        assert_eq!(FOOTER, f(&t["footer"]));
        assert_eq!(t["follow"], true);
        assert_eq!(ours.title, t["title"]);
        assert_eq!(ours.subtitle, t["subtitle"]);
        assert_eq!(ours.icon, t["icon"]);
        assert_eq!(ours.credit, t["credit"]);
    }
}

#[test]
fn bounds_match() {
    for c in golden()["bounds"].as_array().unwrap() {
        let r = core::content_bounds(f(&c[0]), f(&c[1]));
        let want = &c[2];
        assert_eq!(
            (r.x, r.y, r.width, r.height),
            (
                f(&want["x"]),
                f(&want["y"]),
                f(&want["width"]),
                f(&want["height"])
            ),
            "{c}"
        );
    }
}

#[test]
fn sizing_matches() {
    for c in golden()["sizing"].as_array().unwrap() {
        let s = core::sizing(tool(c[0].as_str().unwrap()), f(&c[1]), f(&c[2]));
        let w = &c[3];
        assert_eq!(
            (s.width, s.height, s.min_width, s.min_height),
            (f(&w[0]), f(&w[1]), f(&w[2]), f(&w[3])),
            "{c}"
        );
        assert_eq!(w[4], true, "도구 창은 크기를 바꿀 수 있다");
    }
}

#[test]
fn page_script_matches_generated() {
    // 골든을 만들 때 기존 preload와 이 스크립트의 Esc 전달을 16가지 입력으로 비교했다.
    let g = golden();
    let escape = g["escape"].as_array().unwrap();
    assert_eq!(escape.len(), 16);
    let sent: Vec<_> = escape.iter().filter(|c| c[3] == 1).collect();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0][0], "Escape");
    // 스타일은 문서를 읽는 중이면 DOMContentLoaded 때, 아니면 바로 넣는다.
    for c in g["css"].as_array().unwrap() {
        let t = tool(c[0].as_str().unwrap());
        let want: Vec<&str> = t.css.into_iter().collect();
        let now: Vec<&str> = c[2]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        let after: Vec<&str> = c[3]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap())
            .collect();
        if c[1] == "loading" {
            assert!(now.is_empty());
        } else {
            assert_eq!(now, want);
        }
        assert_eq!(after, want);
        assert!(core::page_script(t).contains("window.ipc.postMessage('escape')"));
    }
}
