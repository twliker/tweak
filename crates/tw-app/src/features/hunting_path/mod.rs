//! 사냥터 동선 시뮬레이션 (기존 `hunting-path-simulator.html`, 규칙은 [`tw_core::tools::hunting_path`]).
//!
//! 기능 계약
//! - 편집 창(860×800): 머리에 사냥터 탭, 가운데 지도(828×496, 지도 불투명도 80%) 위에 경로 선·화살표·번호 점,
//!   아래 선 색(단추 5개·색 고르기)·진행 방향 표시·시작-끝 연결·오버레이 모드 단추, 단축키 안내와 동선 초기화(확인).
//!   - 빈 곳·점 Ctrl+클릭: 끝에 점 추가 / 선 Ctrl+클릭: 사이에 점 넣기 / 점 끌기: 옮기기(놓을 때 저장)
//!   - 점 우클릭: 지우기 / 선 우클릭: 그 자리에 선 색 팝업(단추 5개·색 고르기). 팝업 밖을 누르면 닫힌다.
//!   - 점·선 위에 마우스를 올리면 기존처럼 점은 흰색으로 커지고 선은 옅게 강조된다.
//! - 경로는 바뀔 때마다 사냥터별로 로컬 DB(`hunting_paths`)에 저장한다. 선 색·방향·연결·오버레이 배율·불투명도는 도구 저장 값(`hps-*`)이다.
//! - 오버레이 모드: 편집 창 자리에 투명한 맨 위 창을 띄워 지도(저장한 불투명도)와 경로 선만 보인다(점은 숨긴다).
//!   창은 지도 크기(최소 400×300)이고, 오른쪽 위 "오버레이 제어" 패널(머리 끌어 창 옮기기·편집 복귀·맵 크기 20~100%·지도 불투명도 0~100%)만 누를 수 있고
//!   나머지는 마우스가 게임으로 지나간다. 편집 복귀는 그 자리에 편집 창을 다시 연다.
//! - Esc는 편집 창을 닫는다. 메뉴로 다시 누르면 지금 열린 창(편집·오버레이)을 닫는다.
//! - DB와 오버레이 창 조작은 [`PathSource`]·[`OverlayPlatform`]으로 바꿀 수 있다(테스트는 가짜).

mod editor;
#[cfg(debug_assertions)]
pub use editor::EditorView;
mod map;
mod overlay;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::*;
use tw_core::tools::hunting_path::{Effect, Ground, PathPoint, Simulator};
use tw_store::diary::DiaryDb;

use crate::feature::{Feature, FeatureId};
use crate::tool_store;
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("hunting-path");
pub const TITLE: &str = "사냥터 동선 시뮬레이션";

pub struct HuntingPath;

impl Feature for HuntingPath {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        TITLE
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let sim = load(cx);
        editor::open(sim, None, cx)
    }
}

/// 사냥터와 경로 저장소
pub trait PathSource {
    fn grounds(&self) -> Vec<Ground>;
    fn path(&self, ground: &str) -> Vec<PathPoint>;
    fn save(&self, ground: &str, points: &[PathPoint]);
}

pub struct PathSourceHandle(pub Rc<dyn PathSource>);

impl Global for PathSourceHandle {}

/// 로컬 DB의 사냥터·경로
pub struct StorePaths {
    pub db: &'static DiaryDb,
}

impl PathSource for StorePaths {
    fn grounds(&self) -> Vec<Ground> {
        self.db
            .hunting_grounds()
            .into_iter()
            .map(|(id, name, image, _zoom, s, ox, oy, fx, fy, swap)| Ground {
                id,
                name,
                image,
                s,
                ox,
                oy,
                fx,
                fy,
                swap: swap != 0,
            })
            .collect()
    }
    fn path(&self, ground: &str) -> Vec<PathPoint> {
        self.db
            .hunting_path(ground)
            .into_iter()
            .map(|(x, y, c)| PathPoint::new(x as f64, y as f64, c))
            .collect()
    }
    fn save(&self, ground: &str, points: &[PathPoint]) {
        let rows: Vec<(i64, i64, Option<String>)> = points
            .iter()
            .map(|p| (p.x as i64, p.y as i64, p.color.clone()))
            .collect();
        self.db.save_hunting_path(ground, &rows);
    }
}

fn source(cx: &App) -> Option<Rc<dyn PathSource>> {
    cx.try_global::<PathSourceHandle>().map(|h| h.0.clone())
}

/// 저장소에서 사냥터·경로와 저장 값을 읽어 시뮬레이터를 연다.
pub fn load(cx: &App) -> Simulator {
    let (grounds, paths) = match source(cx) {
        Some(s) => {
            let grounds = s.grounds();
            let paths = grounds.iter().map(|g| s.path(&g.id)).collect();
            (grounds, paths)
        }
        None => (Vec::new(), Vec::new()),
    };
    let store = tool_store::store(cx);
    let mut sim = Simulator::open(grounds, paths, &|k| store.get(k));
    sim.take_effects();
    sim
}

/// 저장 값 읽기 (오버레이 배율·불투명도)
pub fn stored(cx: &App) -> impl Fn(&str) -> Option<String> + use<> {
    let store = tool_store::store(cx);
    move |k| store.get(k)
}

/// 시뮬레이터가 맡긴 일을 한다. 창 크기 요청이 있으면 마지막 것을 돌려준다
/// (맨 위·마우스 통과는 편집 창·오버레이 창을 갈아타는 것으로 대신한다).
pub fn run_effects(sim: &mut Simulator, cx: &mut App) -> Result<Option<(f64, f64)>, String> {
    let mut size = None;
    let mut error = None;
    for e in sim.take_effects() {
        match e {
            Effect::Save(ground, points) => {
                if let Some(s) = source(cx) {
                    s.save(&ground, &points);
                }
            }
            Effect::Store(key, value) => {
                if let Err(e) = tool_store::store(cx).apply(&[(key.to_string(), Some(value))]) {
                    error = Some(e);
                }
            }
            Effect::WindowSize(w, h) => size = Some((w, h)),
            Effect::AlwaysOnTop(_) | Effect::IgnoreMouse(_) => {}
        }
    }
    match error {
        Some(e) => Err(format!("설정을 저장하지 못했습니다. {e}")),
        None => Ok(size),
    }
}

/// 오버레이 창을 여는 쪽에서 쓰는 창 바꾸기: 새 창을 기능 창으로 달고 이전 창을 닫는다.
fn swap_window(new: AnyWindowHandle, old: &mut Window, cx: &mut App) {
    WindowRegistry::replace(ID, new, cx);
    old.remove_window();
}

/// 오버레이 창 조작 (Win32). 테스트는 가짜를 넣는다.
pub trait OverlayPlatform {
    /// 테두리 없는 레이어 창으로 만들고 마우스 통과를 켠다.
    fn prepare(&self, hwnd: Option<isize>);
    fn set_click_through(&self, hwnd: Option<isize>, on: bool);
    /// 창 영역 (물리 픽셀: x, y, 너비, 높이)
    fn bounds(&self, hwnd: Option<isize>) -> Option<(i32, i32, i32, i32)>;
    fn move_to(&self, hwnd: Option<isize>, x: i32, y: i32);
    /// 위치와 크기를 한 번에 (물리 픽셀)
    fn place(&self, hwnd: Option<isize>, x: i32, y: i32, w: i32, h: i32);
    /// 커서 화면 위치 (물리 픽셀)
    fn cursor(&self) -> Option<(i32, i32)>;
    fn left_down(&self) -> bool;
}

pub struct OverlayPlatformHandle(pub Rc<dyn OverlayPlatform>);

impl Global for OverlayPlatformHandle {}

fn platform(cx: &App) -> Rc<dyn OverlayPlatform> {
    cx.try_global::<OverlayPlatformHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(Win32Overlay))
}

/// 실제 Win32 오버레이 조작
pub struct Win32Overlay;

#[cfg(windows)]
impl OverlayPlatform for Win32Overlay {
    fn prepare(&self, hwnd: Option<isize>) {
        if let Some(h) = hwnd {
            let w = tw_win32::OverlayWindow::from_raw(h);
            w.prepare();
            w.set_click_through(true);
        }
    }
    fn set_click_through(&self, hwnd: Option<isize>, on: bool) {
        if let Some(h) = hwnd {
            tw_win32::OverlayWindow::from_raw(h).set_click_through(on);
        }
        // 기존 `set-always-on-top`: 오버레이 모드도 맨 위에 고정하지 않고 묶음 순서로 맞춘다.
        crate::zorder_windows::request();
    }
    fn bounds(&self, hwnd: Option<isize>) -> Option<(i32, i32, i32, i32)> {
        let r = tw_win32::OverlayWindow::from_raw(hwnd?).bounds()?;
        Some((r.x, r.y, r.width, r.height))
    }
    fn move_to(&self, hwnd: Option<isize>, x: i32, y: i32) {
        if let Some(h) = hwnd {
            let w = tw_win32::OverlayWindow::from_raw(h);
            if let Some(r) = w.bounds() {
                w.set_bounds(tw_core::Rect::new(x, y, r.width, r.height));
            }
        }
    }
    fn place(&self, hwnd: Option<isize>, x: i32, y: i32, w: i32, h: i32) {
        if let Some(h_) = hwnd {
            tw_win32::OverlayWindow::from_raw(h_).set_bounds(tw_core::Rect::new(x, y, w, h));
        }
    }
    fn cursor(&self) -> Option<(i32, i32)> {
        tw_win32::cursor_position()
    }
    fn left_down(&self) -> bool {
        tw_win32::left_button_down()
    }
}

#[cfg(not(windows))]
impl OverlayPlatform for Win32Overlay {
    fn prepare(&self, _: Option<isize>) {}
    fn set_click_through(&self, _: Option<isize>, _: bool) {}
    fn bounds(&self, _: Option<isize>) -> Option<(i32, i32, i32, i32)> {
        None
    }
    fn move_to(&self, _: Option<isize>, _: i32, _: i32) {}
    fn place(&self, _: Option<isize>, _: i32, _: i32, _: i32, _: i32) {}
    fn cursor(&self) -> Option<(i32, i32)> {
        None
    }
    fn left_down(&self) -> bool {
        false
    }
}

/// `#rrggbb`·`#rgb` → 색 (그 밖은 `None`)
pub fn parse_color(text: &str) -> Option<Rgba> {
    let hex = text.strip_prefix('#')?;
    let full = match hex.len() {
        6 => hex.to_string(),
        3 => hex.chars().flat_map(|c| [c, c]).collect(),
        _ => return None,
    };
    u32::from_str_radix(&full, 16).ok().map(rgb)
}

/// 색 고르기에서 받은 색 → `#rrggbb`
pub fn hex_color(color: Hsla) -> String {
    let c = color.to_rgb();
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{:02x}{:02x}{:02x}", byte(c.r), byte(c.g), byte(c.b))
}
