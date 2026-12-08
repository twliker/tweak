//! 외부 사이트 도구 (기존 `embeddedWebTool.ts`, `uniform-color.html`·`sword-enhance.html`, 창 크기는 `managedWindowSizing.ts`).
//!
//! 기능 계약
//! - 창 위 머리(56)와 아래 출처 줄(28) 사이를 사이트가 채운다. 창 크기가 바뀌면 사이트 영역도 따라간다.
//! - 처음 창 크기는 기본 크기를 작업 영역(여백 40을 뺀 크기)에 맞춰 줄이고, 최소 크기는 기본 크기와 400×300 중 작은 쪽이다.
//! - 사이트 안에서 Esc를 누르고 사이트가 막지 않았으면 창을 닫는다. 도구마다 정한 CSS를 사이트에 넣는다.

/// 머리 높이
pub const HEADER: f64 = 56.;
/// 아래 출처 줄 높이
pub const FOOTER: f64 = 28.;
const WORK_AREA_MARGIN: f64 = 40.;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WebTool {
    /// 기능 id (기존 창 키)
    pub id: &'static str,
    pub title: &'static str,
    pub subtitle: &'static str,
    /// Lucide 아이콘
    pub icon: &'static str,
    pub url: &'static str,
    pub width: f64,
    pub height: f64,
    /// 아래 출처 줄 글
    pub credit: &'static str,
    pub css: Option<&'static str>,
}

/// 제복 색상 시뮬레이터 (비설화님)
pub const UNIFORM_COLOR: WebTool = WebTool {
    id: "uniformColor",
    title: "제복 색상 시뮬레이터",
    subtitle: "twsnowflower simulator",
    icon: "palette",
    url: "https://twsnowflower.github.io/uniform_color/spin.html",
    width: 360.,
    height: 800.,
    credit: "비설화님의 제복 시뮬레이터를 사전 동의 하에 연동하였습니다.",
    css: Some(
        "html { overflow-y: auto !important; } body { overflow: visible !important; margin-top: -79px !important; margin-left: 0px !important; background: #0f121e !important; }",
    ),
};

/// 검 강화하기 (twliker님)
pub const SWORD_ENHANCE: WebTool = WebTool {
    id: "swordEnhance",
    title: "검 강화하기",
    subtitle: "twliker game",
    icon: "sword",
    url: "https://twliker.github.io/tw-sword-enhance/",
    width: 1300.,
    height: 850.,
    credit: "twliker님의 검 강화하기 게임을 연동하였습니다.",
    css: None,
};

pub const TOOLS: [&WebTool; 2] = [&UNIFORM_COLOR, &SWORD_ENHANCE];

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// 창 안 크기 → 사이트 영역 (`calculateEmbeddedWebToolBounds`)
pub fn content_bounds(width: f64, height: f64) -> Rect {
    Rect {
        x: 0.,
        y: HEADER,
        width,
        height: height - HEADER - FOOTER,
    }
}

/// 처음 창 크기와 최소 크기
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sizing {
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
}

fn clamp(value: f64, minimum: f64, maximum: f64) -> f64 {
    minimum.min(maximum).max(value.min(maximum))
}

/// 저장한 크기가 없는 일반 보조 창의 크기 (`resolveManagedWindowSizing`)
pub fn sizing(tool: &WebTool, work_width: f64, work_height: f64) -> Sizing {
    let max_w = (work_width.floor() - WORK_AREA_MARGIN).max(1.);
    let max_h = (work_height.floor() - WORK_AREA_MARGIN).max(1.);
    let want_min_w = tool.width.min(400.);
    let want_min_h = tool.height.min(300.);
    Sizing {
        width: clamp(tool.width, want_min_w, max_w),
        height: clamp(tool.height, want_min_h, max_h),
        min_width: want_min_w.min(max_w),
        min_height: want_min_h.min(max_h),
    }
}

/// 사이트 문서마다 먼저 돌리는 스크립트 (Esc 전달, CSS 넣기). 창 닫기 알림은 `escape` 글이다.
pub fn page_script(tool: &WebTool) -> String {
    let css = match tool.css {
        Some(c) => js_string(c),
        None => "null".into(),
    };
    include_str!("web_tool_page.js").replace("__TWEAK_CSS__", &css)
}

/// JS 글 표기 (`JSON.stringify`와 같은 꼴, 줄 구분 문자도 감싼다)
fn js_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{2028}' || c == '\u{2029}' => {
                out.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// 사이트가 보낸 알림이 창 닫기인지
pub fn is_escape(message: &str) -> bool {
    message == "escape"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounds_leave_header_and_footer() {
        assert_eq!(
            content_bounds(360., 800.),
            Rect {
                x: 0.,
                y: 56.,
                width: 360.,
                height: 716.
            }
        );
    }

    #[test]
    fn sizes_fit_work_area() {
        let s = sizing(&SWORD_ENHANCE, 1280., 720.);
        assert_eq!(
            (s.width, s.height, s.min_width, s.min_height),
            (1240., 680., 400., 300.)
        );
        let s = sizing(&UNIFORM_COLOR, 1920., 1040.);
        assert_eq!(
            (s.width, s.height, s.min_width, s.min_height),
            (360., 800., 360., 300.)
        );
    }

    #[test]
    fn script_carries_css() {
        let s = page_script(&UNIFORM_COLOR);
        assert!(s.contains(r#"const css = "html { overflow-y: auto !important; }"#));
        assert!(page_script(&SWORD_ENHANCE).contains("const css = null;"));
        assert!(is_escape("escape") && !is_escape("other"));
        let want = format!("{}{}", r#""a\"b\\c\nd\u0001"#, r#"\u2028""#);
        assert_eq!(js_string("a\"b\\c\nd\u{1}\u{2028}"), want);
    }
}
