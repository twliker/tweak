//! 기능 계약 — 브라우저 오버레이 (기존 `overlay.html`·`windowManager.ts createOverlayWindow`·`OverlayToolbarController`)
//!
//! - 게임 위에 웹 페이지 하나를 띄운다. 크기는 기기 설정 `width`·`height`(기본 800×600, 400×300보다 작게 만들지 않음),
//!   불투명도는 `opacity`(0.2~1.0, 기본 1.0)를 따른다.
//! - 처음 여는 주소는 메뉴가 넘긴 주소 → 마지막으로 본 주소(`url`) → 홈 주소(`homeUrl`, 기본 YouTube) 순이다.
//!   페이지가 바뀔 때마다 `url`을 저장한다. 열려 있는지는 `overlayVisible`로 저장해 다음 실행 때 다시 연다.
//! - 주소 칸은 앞뒤 공백을 지우고 `http://`·`https://`로 시작하지 않으면 `https://`를 붙인다. 주인(host)이 없거나
//!   4096자를 넘는 주소는 열지 않는다.
//! - 위쪽 70px 도구 막대(제목·닫기, 주소·이동·불투명도·상태 표시)는 마우스가 창 안에 있고 클릭 투과가 아닐 때 보인다.
//!   창을 벗어나면 300ms 뒤 숨기고 페이지가 창 전체를 쓴다.
//! - 상태 표시는 클릭 투과면 `PASS`, 아니면 `NORMAL`이다.
//! - 위치는 게임 창 왼쪽 위 기준이고 기본 오프셋은 (10, 10)이다.
//! - 회귀: 이 파일의 테스트.

use crate::position::{GameCorner, RelativePosition};
use crate::tools::web_tool::Rect;

/// 기기 설정 키 (기존 `config.json`과 같다)
pub mod keys {
    pub const WIDTH: &str = "width";
    pub const HEIGHT: &str = "height";
    pub const OPACITY: &str = "opacity";
    pub const URL: &str = "url";
    pub const HOME_URL: &str = "homeUrl";
    pub const VISIBLE: &str = "overlayVisible";
}

pub const DEFAULT_URL: &str = "https://www.youtube.com";
pub const DEFAULT_WIDTH: f64 = 800.;
pub const DEFAULT_HEIGHT: f64 = 600.;
pub const MIN_WIDTH: f64 = 400.;
pub const MIN_HEIGHT: f64 = 300.;
pub const MAX_SIZE: f64 = 16_384.;
pub const MIN_OPACITY: f64 = 0.2;
pub const MAX_OPACITY: f64 = 1.0;
pub const OPACITY_STEP: f64 = 0.05;
/// 도구 막대 높이 (제목 30 + 주소 줄 40)
pub const TOOLBAR_HEIGHT: f64 = 70.;
/// 마우스가 나간 뒤 도구 막대를 숨기기까지
pub const TOOLBAR_HIDE_MS: u64 = 300;
pub const MAX_URL_LEN: usize = 4_096;

/// 기본 위치: 게임 창 왼쪽 위에서 (10, 10)
pub const DEFAULT_POSITION: RelativePosition = RelativePosition::new(GameCorner::TopLeft, 10, 10);

/// 저장값 그대로 (없거나 모양이 틀린 값은 `None`)
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RawConfig {
    pub width: Option<f64>,
    pub height: Option<f64>,
    pub opacity: Option<f64>,
    pub url: Option<String>,
    pub home_url: Option<String>,
    pub visible: Option<bool>,
}

/// 기본값과 범위를 적용한 설정
#[derive(Clone, Debug, PartialEq)]
pub struct BrowserConfig {
    pub width: f64,
    pub height: f64,
    pub opacity: f64,
    /// 마지막으로 본 주소 (없으면 빈 글)
    pub url: String,
    pub home_url: String,
    pub visible: bool,
}

fn size(v: Option<f64>, default: f64, min: f64) -> f64 {
    match v {
        Some(v) if v.is_finite() => v.round().clamp(min, MAX_SIZE),
        _ => default,
    }
}

impl BrowserConfig {
    pub fn from_raw(raw: &RawConfig) -> Self {
        let text = |v: &Option<String>| v.as_deref().map(str::trim).unwrap_or("").to_string();
        let home = text(&raw.home_url);
        Self {
            width: size(raw.width, DEFAULT_WIDTH, MIN_WIDTH),
            height: size(raw.height, DEFAULT_HEIGHT, MIN_HEIGHT),
            opacity: clamp_opacity(raw.opacity.unwrap_or(MAX_OPACITY)),
            url: text(&raw.url),
            home_url: if home.is_empty() {
                DEFAULT_URL.to_string()
            } else {
                home
            },
            visible: raw.visible.unwrap_or(false),
        }
    }

    /// 처음 열 주소: 넘겨받은 주소 → 마지막 주소 → 홈 주소
    pub fn start_url(&self, target: Option<&str>) -> String {
        [target, Some(self.url.as_str())]
            .into_iter()
            .flatten()
            .find_map(fix_url)
            .or_else(|| fix_url(&self.home_url))
            .unwrap_or_else(|| DEFAULT_URL.to_string())
    }
}

/// 범위 밖·숫자 아님이면 가까운 값 (숫자 아님은 1.0)
pub fn clamp_opacity(v: f64) -> f64 {
    if v.is_finite() {
        v.clamp(MIN_OPACITY, MAX_OPACITY)
    } else {
        MAX_OPACITY
    }
}

/// 주소 칸 글을 열 수 있는 주소로 (`fixUrl` + `navigate` 검사)
pub fn fix_url(input: &str) -> Option<String> {
    let t = input.trim();
    if t.is_empty() || t.len() > MAX_URL_LEN {
        return None;
    }
    let lower = t.to_ascii_lowercase();
    let url = if lower.starts_with("http://") || lower.starts_with("https://") {
        t.to_string()
    } else {
        format!("https://{t}")
    };
    is_web_url(&url).then_some(url)
}

/// `http`·`https` 주소이고 주인(host)이 있는가
pub fn is_web_url(url: &str) -> bool {
    let lower = url.to_ascii_lowercase();
    let rest = lower
        .strip_prefix("https://")
        .or_else(|| lower.strip_prefix("http://"));
    let Some(rest) = rest else {
        return false;
    };
    let host = rest.split(['/', '?', '#']).next().unwrap_or("");
    !host.is_empty() && !url.chars().any(char::is_whitespace)
}

/// 창 크기 → 페이지 영역 (도구 막대가 보이면 그 아래)
pub fn content_rect(width: f64, height: f64, toolbar: bool) -> Rect {
    let top = if toolbar { TOOLBAR_HEIGHT } else { 0. };
    Rect {
        x: 0.,
        y: top,
        width: width.max(0.),
        height: (height - top).max(0.),
    }
}

/// 상태 표시 글
pub fn status_label(click_through: bool) -> &'static str {
    if click_through { "PASS" } else { "NORMAL" }
}

/// 도구 막대 보이기·숨기기
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Toolbar {
    pub shown: bool,
    /// 마우스가 나간 시각 (숨기기 기다리는 중)
    left_at: Option<u64>,
}

impl Default for Toolbar {
    fn default() -> Self {
        Self {
            shown: true,
            left_at: None,
        }
    }
}

impl Toolbar {
    /// 마우스 위치를 반영한다. 보임 여부가 바뀌면 `true`.
    pub fn update(&mut self, inside: bool, click_through: bool, now_ms: u64) -> bool {
        if inside && !click_through {
            self.left_at = None;
            return !std::mem::replace(&mut self.shown, true);
        }
        if !self.shown {
            return false;
        }
        let left = *self.left_at.get_or_insert(now_ms);
        if now_ms.saturating_sub(left) >= TOOLBAR_HIDE_MS {
            self.shown = false;
            self.left_at = None;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_defaults_and_ranges() {
        let c = BrowserConfig::from_raw(&RawConfig::default());
        assert_eq!((c.width, c.height, c.opacity), (800., 600., 1.0));
        assert_eq!(c.home_url, DEFAULT_URL);
        assert!(c.url.is_empty() && !c.visible);

        let c = BrowserConfig::from_raw(&RawConfig {
            width: Some(100.),
            height: Some(99_999.),
            opacity: Some(0.05),
            url: Some("  https://a.example/x ".into()),
            home_url: Some("   ".into()),
            visible: Some(true),
        });
        assert_eq!((c.width, c.height, c.opacity), (400., 16_384., 0.2));
        assert_eq!(c.url, "https://a.example/x");
        assert_eq!(c.home_url, DEFAULT_URL);
        assert!(c.visible);
        assert_eq!(clamp_opacity(f64::NAN), 1.0);
        assert_eq!(clamp_opacity(0.55), 0.55);
    }

    #[test]
    fn fixes_and_checks_urls() {
        assert_eq!(fix_url(" naver.com "), Some("https://naver.com".into()));
        assert_eq!(fix_url("http://a.b/c"), Some("http://a.b/c".into()));
        assert_eq!(fix_url("HTTPS://A.B"), Some("HTTPS://A.B".into()));
        assert_eq!(fix_url(""), None);
        assert_eq!(fix_url("   "), None);
        assert_eq!(fix_url("https://"), None);
        assert_eq!(fix_url("a b.com"), None);
        assert_eq!(fix_url(&"a".repeat(MAX_URL_LEN + 1)), None);
        assert!(!is_web_url("javascript:alert(1)"));
        assert!(!is_web_url("file:///c:/x"));
        assert!(is_web_url("https://example.com?q=1"));
    }

    #[test]
    fn start_url_order() {
        let mut c = BrowserConfig::from_raw(&RawConfig::default());
        assert_eq!(c.start_url(None), DEFAULT_URL);
        c.url = "last.example".into();
        assert_eq!(c.start_url(None), "https://last.example");
        assert_eq!(c.start_url(Some("t.example")), "https://t.example");
        assert_eq!(c.start_url(Some("  ")), "https://last.example");
        c.url.clear();
        c.home_url = "home.example".into();
        assert_eq!(c.start_url(None), "https://home.example");
    }

    #[test]
    fn content_rect_under_toolbar() {
        assert_eq!(
            content_rect(800., 600., true),
            Rect {
                x: 0.,
                y: 70.,
                width: 800.,
                height: 530.
            }
        );
        assert_eq!(content_rect(800., 600., false).height, 600.);
        assert_eq!(content_rect(800., 50., true).height, 0.);
        assert_eq!(status_label(true), "PASS");
        assert_eq!(status_label(false), "NORMAL");
    }

    #[test]
    fn toolbar_hides_after_delay_and_not_in_pass_mode() {
        let mut t = Toolbar::default();
        assert!(t.shown);
        assert!(!t.update(false, false, 1_000));
        assert!(!t.update(false, false, 1_299));
        assert!(t.update(false, false, 1_300));
        assert!(!t.shown);
        // 클릭 투과 중에는 안에 있어도 보이지 않는다.
        assert!(!t.update(true, true, 1_400));
        assert!(t.update(true, false, 1_500));
        assert!(t.shown);
        // 잠깐 나갔다 돌아오면 숨기지 않는다.
        assert!(!t.update(false, false, 1_600));
        assert!(!t.update(true, false, 1_700));
        assert!(!t.update(false, false, 2_000));
        assert!(!t.update(false, false, 2_299));
        assert!(t.update(false, false, 2_300));
    }
}
