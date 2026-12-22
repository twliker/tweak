//! 모든 창에 똑같이 들어가는 겉모양: 글꼴·숫자 폭·줄 간격·커서 (기존 `style.css`의 `body`와 커서 규칙).
//!
//! - 글꼴은 `Inter`(앱에 넣어 둔 굵기별 고정 글꼴, `tools/make_inter_static.py`) → `Noto Sans KR` → 맑은 고딕 순서다. 한글 글꼴은 이 컴퓨터에 있는 것을 쓴다.
//! - 새 창은 [`WindowLook`]이 gpui-kit 창 뿌리에 끼어들어 스스로 적용되므로, 창마다 따로 부르지 않는다.

use std::borrow::Cow;

use gpui_kit::base::{Root, RootPlugin};
use gpui_kit::*;

use crate::assets::{asset_file, assets_dir};

pub const FONT_FAMILY: &str = "TWeak Inter";
/// 기존 앱이 받아 쓰는 굵기 (400·600·700). `Medium`은 모양이 보통 굵기와 같고 굵기 값만 500이다:
/// 기존 앱처럼 500을 영문은 보통 굵기로, 한글은 Noto Sans KR 500으로 그리게 한다.
const FONT_FILES: [&str; 4] = [
    "TWeakInter-Regular.ttf",
    "TWeakInter-Medium.ttf",
    "TWeakInter-SemiBold.ttf",
    "TWeakInter-Bold.ttf",
];
const KOREAN_FONTS: [&str; 2] = ["Noto Sans KR", "Malgun Gothic"];

/// 체크 칸·접는 줄에 쓰는 커서. 그림은 [`tw_win32::use_cursor_images`]가 바꾼다.
pub const HOVER_CURSOR: CursorStyle = CursorStyle::Crosshair;
/// 끌어서 옮기는 곳
pub const GRAB_CURSOR: CursorStyle = CursorStyle::ResizeRow;
/// 설명이 뜨는 곳의 물음표 커서 (기존 `.cursor-help`·`.help-cursor`). 그림은 [`tw_win32::use_cursor_images`]가 바꾼다.
pub const HELP_CURSOR: CursorStyle = CursorStyle::ResizeUpRightDownLeft;
/// 칼 모양 커서 (기존 `.cursor-custom-sword`: 필드보스 처치 기록 칸). 그림은 [`tw_win32::use_cursor_images`]가 바꾼다.
pub const SWORD_CURSOR: CursorStyle = CursorStyle::ResizeColumn;

struct WindowLook {
    cursor_ready: bool,
}

impl RootPlugin for WindowLook {
    fn prepare(&mut self, window: &mut Window, _cx: &mut Context<Self>) {
        if self.cursor_ready {
            return;
        }
        self.cursor_ready = true;
        if let Some(hwnd) = crate::platform::raw_hwnd(window) {
            tw_win32::use_cursor_images(hwnd, &assets_dir().join("cursors"));
        }
    }

    fn style(&self, surface: &mut Stateful<Div>, _window: &mut Window, _cx: &mut App) {
        let text = &mut surface.style().text;
        text.font_family = Some(FONT_FAMILY.into());
        text.font_fallbacks = Some(korean_fonts());
        text.font_features = Some(tabular_numbers());
        text.line_height = Some(relative(1.5));
    }
}

impl Render for WindowLook {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        Empty
    }
}

pub fn korean_fonts() -> FontFallbacks {
    FontFallbacks::from_fonts(KOREAN_FONTS.iter().map(|f| f.to_string()).collect())
}

/// 자간 (CSS `letter-spacing`). GPUI에 없는 기능이라 `vendor/gpui-pre-windows`가 알아듣는 글꼴 기능 값으로 넘긴다.
/// 기존 앱에서 글자를 벌린 곳에만 쓴다.
pub trait LetterSpacing: Styled + Sized {
    /// 글자마다 뒤에 `em`(글자 크기의 배수)만큼 띄운다.
    fn letter_spacing(mut self, em: f32) -> Self {
        self.style().text.font_features = Some(FontFeatures(std::sync::Arc::new(vec![
            ("tnum".into(), 1),
            ("TWls".into(), (em * 1000.).round() as u32),
        ])));
        self
    }
    /// Tailwind `tracking-wide`
    fn tracking_wide(self) -> Self {
        self.letter_spacing(0.025)
    }
    /// Tailwind `tracking-wider`
    fn tracking_wider(self) -> Self {
        self.letter_spacing(0.05)
    }
    /// Tailwind `tracking-widest`
    fn tracking_widest(self) -> Self {
        self.letter_spacing(0.1)
    }
}

impl<T: Styled> LetterSpacing for T {}

/// `font-variant-numeric: tabular-nums`
fn tabular_numbers() -> FontFeatures {
    FontFeatures(std::sync::Arc::new(vec![("tnum".into(), 1)]))
}

/// 창을 열기 전에 한 번 부른다.
pub fn init(cx: &mut App) {
    let fonts: Vec<_> = FONT_FILES
        .iter()
        .filter_map(|name| match asset_file(&format!("fonts/{name}")) {
            Some(file) => std::fs::read(file).ok().map(Cow::Owned),
            None => {
                eprintln!("[글꼴] fonts/{name}이 없습니다");
                None
            }
        })
        .collect();
    if let Err(e) = cx.text_system().add_fonts(fonts) {
        eprintln!("[글꼴] 글꼴을 등록하지 못했습니다: {e:#}");
    }
    Root::register_plugin(cx, |_, _| WindowLook {
        cursor_ready: false,
    });
}

#[cfg(test)]
mod cursor_tests {
    /// 좌우 크기 커서는 칼 그림으로 바뀐다. 필드보스 처치 기록 칸(`SWORD_CURSOR`) 말고는 쓰지 않는다.
    #[test]
    fn sword_cursor_is_only_used_through_its_name() {
        fn walk(dir: &std::path::Path, found: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap().flatten() {
                let path = entry.path();
                if path.is_dir() {
                    walk(&path, found);
                } else if path.extension().is_some_and(|e| e == "rs") {
                    let text = std::fs::read_to_string(&path).unwrap();
                    for (i, line) in text.lines().enumerate() {
                        let code = line.split("//").next().unwrap_or("");
                        if code.contains(".cursor_col_resize()")
                            || code.contains(".cursor_ew_resize()")
                            || (code.contains("CursorStyle::ResizeColumn")
                                && !code.contains("SWORD_CURSOR"))
                            || code.contains("CursorStyle::ResizeLeftRight")
                        {
                            found.push(format!("{}:{}", path.display(), i + 1));
                        }
                    }
                }
            }
        }
        let mut found = Vec::new();
        walk(
            &std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"),
            &mut found,
        );
        found.retain(|f| !f.contains("window_look.rs"));
        assert!(found.is_empty(), "칼 커서가 나오는 곳: {found:?}");
    }
}
