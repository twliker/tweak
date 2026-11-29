//! 디자인 토큰 (기존 TW-Overlay `.agents/DESIGN_TOKENS.md`).
//!
//! - gpui-kit 컴포넌트(버튼, 입력창, 목록 등)의 색은 `assets/themes/tweak.json` 테마가 정한다.
//! - 테마 JSON에 없는 TWeak 전용 토큰(게임 위 반투명 유리 배경, 기능별 강조색)만 여기 둔다.
//! - 화면에서는 임의 색을 쓰지 않고 테마나 이 모듈의 값만 쓴다.

use gpui_kit::component::theme::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::*;

const THEME_JSON: &str = include_str!("../assets/themes/tweak.json");
const THEME_NAME: &str = "TWeak Dark";

/// Panel Glass `rgba(15, 18, 30, 0.96)`
pub fn panel_glass() -> Rgba {
    rgba(0x0f121ef5)
}
/// HUD는 게임을 덜 가리도록 조금 더 투명하게 쓴다.
pub fn hud_glass() -> Rgba {
    rgba(0x0f121ed0)
}
/// Borders (Subtle) `rgba(255, 255, 255, 0.08)`
pub fn border_subtle() -> Rgba {
    rgba(0xffffff14)
}
/// Card Background `rgba(255, 255, 255, 0.03)`
pub fn card() -> Rgba {
    rgba(0xffffff08)
}
pub fn text_primary() -> Rgba {
    rgb(0xffffff)
}
/// slate-300
pub fn text_secondary() -> Rgba {
    rgb(0xcbd5e1)
}
/// Brand purple-500
pub fn brand() -> Rgba {
    rgb(0xa855f7)
}
/// Success green-500
pub fn success() -> Rgba {
    rgb(0x22c55e)
}
/// Danger red-500
pub fn danger() -> Rgba {
    rgb(0xef4444)
}
/// 마정석 계산기 / 수익 orange
pub fn revenue() -> Rgba {
    rgb(0xf97316)
}

/// TWeak 테마를 등록하고 다크 모드로 적용한다. 테마를 읽지 못하면 gpui-kit 기본 다크 테마로 둔다.
pub fn apply(cx: &mut App) {
    let registry = ThemeRegistry::global_mut(cx);
    let loaded = registry
        .load_themes_from_str(THEME_JSON)
        .ok()
        .and_then(|_| registry.themes().get(THEME_NAME).cloned());
    match loaded {
        Some(config) => {
            let theme = Theme::global_mut(cx);
            theme.dark_theme = config;
        }
        None => eprintln!("[theme] {THEME_NAME} 테마를 읽지 못해 기본 테마를 씁니다"),
    }
    Theme::change(ThemeMode::Dark, None, cx);
}

#[cfg(test)]
mod tests {
    // `use super::*`는 gpui_kit의 `test` 모듈까지 가져와 기본 `#[test]`를 가린다.
    use super::{THEME_JSON, THEME_NAME};

    #[test]
    fn theme_json_parses_and_has_tweak_dark() {
        let value: serde_json::Value = serde_json::from_str(THEME_JSON).expect("JSON");
        let names: Vec<_> = value["themes"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(names, vec![THEME_NAME]);
    }
}
