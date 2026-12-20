//! 디자인 토큰 (기존 TW-Overlay `.agents/DESIGN_TOKENS.md`).
//!
//! - gpui-kit 컴포넌트(버튼, 입력창, 목록 등)의 색은 `assets/themes/tweak.json` 테마가 정한다.
//! - 테마 JSON에 없는 TWeak 전용 토큰(게임 위 반투명 유리 배경, 기능별 강조색)만 여기 둔다.
//! - 화면에서는 임의 색을 쓰지 않고 테마나 이 모듈의 값만 쓴다.

use gpui_kit::component::theme::{Theme, ThemeMode, ThemeRegistry};
use gpui_kit::*;

const THEME_JSON: &str = include_str!("../assets/themes/tweak.json");
const THEME_NAME: &str = "TWeak Dark";

/// 도구 창 바탕 `.panel-glass` (`--bg-panel`)
pub const PANEL: u32 = 0x12121c;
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

/// 색에 투명도를 준다.
pub fn alpha(hex: u32, a: f32) -> Rgba {
    let mut c = rgb(hex);
    c.a = a;
    c
}

/// 기존 화면이 쓰던 Tailwind 색 (모험 일지·숙제 체크리스트 등 큰 창).
pub mod tw {
    pub const VIOLET_300: u32 = 0xc4b5fd;
    pub const VIOLET_400: u32 = 0xa78bfa;
    pub const VIOLET_500: u32 = 0x8b5cf6;
    pub const VIOLET_600: u32 = 0x7c3aed;
    pub const SKY_400: u32 = 0x38bdf8;
    pub const SKY_300: u32 = 0x7dd3fc;
    pub const SKY_200: u32 = 0xbae6fd;
    pub const BLUE_600: u32 = 0x2563eb;
    pub const SLATE_100: u32 = 0xf1f5f9;
    pub const SLATE_200: u32 = 0xe2e8f0;
    pub const SLATE_300: u32 = 0xcbd5e1;
    pub const SLATE_400: u32 = 0x94a3b8;
    pub const SLATE_500: u32 = 0x64748b;
    pub const SLATE_600: u32 = 0x475569;
    pub const SLATE_700: u32 = 0x334155;
    pub const SLATE_800: u32 = 0x1e293b;
    pub const SLATE_900: u32 = 0x0f172a;
    pub const SLATE_950: u32 = 0x020617;
    pub const TEAL_300: u32 = 0x5eead4;
    pub const TEAL_400: u32 = 0x2dd4bf;
    pub const TEAL_500: u32 = 0x14b8a6;
    pub const TEAL_700: u32 = 0x0f766e;
    pub const TEAL_900: u32 = 0x134e4a;
    pub const AMBER_200: u32 = 0xfde68a;
    pub const AMBER_300: u32 = 0xfcd34d;
    pub const AMBER_400: u32 = 0xfbbf24;
    pub const AMBER_500: u32 = 0xf59e0b;
    pub const ORANGE_200: u32 = 0xfed7aa;
    pub const ORANGE_300: u32 = 0xfdba74;
    pub const ORANGE_400: u32 = 0xfb923c;
    pub const ORANGE_500: u32 = 0xf97316;
    pub const LIME_200: u32 = 0xd9f99d;
    pub const LIME_400: u32 = 0xa3e635;
    pub const LIME_500: u32 = 0x84cc16;
    pub const LIME_600: u32 = 0x65a30d;
    pub const SKY_500: u32 = 0x0ea5e9;
    pub const YELLOW_500: u32 = 0xeab308;
    pub const PURPLE_100: u32 = 0xf3e8ff;
    pub const PURPLE_200: u32 = 0xe9d5ff;
    pub const ROSE_500: u32 = 0xf43f5e;
    pub const ORANGE_700: u32 = 0xc2410c;
    pub const PURPLE_300: u32 = 0xd8b4fe;
    pub const PURPLE_400: u32 = 0xc084fc;
    pub const PURPLE_500: u32 = 0xa855f7;
    pub const PURPLE_600: u32 = 0x9333ea;
    pub const PURPLE_900: u32 = 0x581c87;
    pub const INDIGO_200: u32 = 0xc7d2fe;
    pub const INDIGO_300: u32 = 0xa5b4fc;
    pub const INDIGO_400: u32 = 0x818cf8;
    pub const INDIGO_500: u32 = 0x6366f1;
    pub const INDIGO_600: u32 = 0x4f46e5;
    pub const ROSE_200: u32 = 0xfecdd3;
    pub const ROSE_300: u32 = 0xfda4af;
    pub const ROSE_600: u32 = 0xe11d48;
    pub const RED_300: u32 = 0xfca5a5;
    pub const RED_400: u32 = 0xf87171;
    pub const RED_500: u32 = 0xef4444;
    pub const BLUE_300: u32 = 0x93c5fd;
    pub const BLUE_400: u32 = 0x60a5fa;
    pub const BLUE_500: u32 = 0x3b82f6;
    pub const EMERALD_400: u32 = 0x34d399;
    pub const EMERALD_100: u32 = 0xd1fae5;
    pub const EMERALD_300: u32 = 0x6ee7b7;
    pub const EMERALD_500: u32 = 0x10b981;
    pub const EMERALD_600: u32 = 0x059669;
    pub const GREEN_500: u32 = 0x22c55e;
    pub const FUCHSIA_400: u32 = 0xe879f9;
    pub const CYAN_300: u32 = 0x67e8f9;
    pub const CYAN_400: u32 = 0x22d3ee;
    pub const CYAN_500: u32 = 0x06b6d4;
    pub const CYAN_600: u32 = 0x0891b2;
    pub const YELLOW_400: u32 = 0xfacc15;
    pub const PINK_300: u32 = 0xf9a8d4;
    pub const PINK_400: u32 = 0xf472b6;
    pub const PINK_500: u32 = 0xec4899;
    pub const ROSE_400: u32 = 0xfb7185;
    pub const WHITE: u32 = 0xffffff;
    pub const BLACK: u32 = 0x000000;
    /// 모험 일지 바탕 `#0f172a`, 상세 판 `#131b2f`, 달력 `#0b0f19`
    pub const DIARY_PANEL: u32 = 0x131b2f;
    pub const DIARY_DEEP: u32 = 0x0b0f19;
    pub const DIARY_HEADER: u32 = 0x111827;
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

/// Tailwind v3 `shadow-*` 크기
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shadow {
    Sm,
    Md,
    Lg,
    Xl,
    Xxl,
    Inner,
}

/// Tailwind v3 `shadow-*` 그림자 (검정, 기본 투명도).
pub fn shadow(size: Shadow) -> Vec<gpui_kit::BoxShadow> {
    let a = match size {
        Shadow::Sm | Shadow::Inner => 0.05,
        Shadow::Xxl => 0.25,
        _ => 0.1,
    };
    tinted_shadow(size, 0x000000, a)
}

/// CSS `box-shadow: 0 y blur spread rgba(color, a)` 한 겹 (`inset`이면 안쪽).
pub fn css_shadow(y: f32, blur: f32, spread: f32, color: u32, a: f32) -> gpui_kit::BoxShadow {
    gpui_kit::BoxShadow {
        color: alpha(color, a).into(),
        offset: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(y)),
        blur_radius: gpui_kit::px(blur),
        spread_radius: gpui_kit::px(spread),
        inset: false,
    }
}

/// CSS `box-shadow: inset x y blur spread rgba(color, a)` 한 겹.
pub fn css_inset(
    x: f32,
    y: f32,
    blur: f32,
    spread: f32,
    color: u32,
    a: f32,
) -> gpui_kit::BoxShadow {
    gpui_kit::BoxShadow {
        color: alpha(color, a).into(),
        offset: gpui_kit::point(gpui_kit::px(x), gpui_kit::px(y)),
        blur_radius: gpui_kit::px(blur),
        spread_radius: gpui_kit::px(spread),
        inset: true,
    }
}

/// 색을 넣은 `shadow-* shadow-{color}/{a}` (Tailwind는 모든 겹의 색을 그 색으로 바꾼다).
pub fn tinted_shadow(size: Shadow, color: u32, a: f32) -> Vec<gpui_kit::BoxShadow> {
    use gpui_kit::{BoxShadow, point, px};
    let layer = |y: f32, blur: f32, spread: f32, inset: bool| BoxShadow {
        color: alpha(color, a).into(),
        offset: point(px(0.), px(y)),
        blur_radius: px(blur),
        spread_radius: px(spread),
        inset,
    };
    match size {
        Shadow::Sm => vec![layer(1., 2., 0., false)],
        Shadow::Md => vec![layer(4., 6., -1., false), layer(2., 4., -2., false)],
        Shadow::Lg => vec![layer(10., 15., -3., false), layer(4., 6., -4., false)],
        Shadow::Xl => vec![layer(20., 25., -5., false), layer(8., 10., -6., false)],
        Shadow::Xxl => vec![layer(25., 50., -12., false)],
        Shadow::Inner => vec![layer(2., 4., 0., true)],
    }
}
