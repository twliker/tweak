//! 사냥터 동선 시뮬레이터의 순수 규칙 (기존 `hunting-path-simulator.html` 화면 스크립트).
//!
//! 기능 계약
//! - 사냥터마다 지도 그림과 좌표 변환 값(S·Ox·Oy·fX·fY·축 바꿈)이 있다. 게임 좌표 ↔ 지도 픽셀은 기존 `gameToPixel`·`pixelToGame`과 같다
//!   (픽셀 → 게임은 JS `Math.round`).
//! - 경로는 점 목록이다. 점마다 그 점에서 다음 점으로 가는 선의 색을 따로 가질 수 있다(없으면 기본 선 색).
//! - 편집(오버레이가 아닐 때):
//!   - 빈 곳(또는 점) Ctrl+클릭: 끝에 점을 더한다.
//!   - 선 Ctrl+클릭: 그 선 사이에 점을 넣고 앞 선의 색을 이어받는다. 마지막 점 → 첫 점(시작-끝 연결) 선이면 끝에 더한다(색 없음).
//!   - 점 끌기: 놓을 때 저장한다. 점 우클릭: 지운다. 선 우클릭: 선 색 팝업(고르면 그 선 색을 바꾸고 저장).
//!   - 왼쪽 누름이 점 끌기·선 Ctrl+클릭으로 끝나지 않으면 선 색 팝업을 닫는다(기존 창 전체 mousedown 처리).
//!   - 동선 초기화(확인 뒤)는 지금 사냥터의 점을 모두 지우고 저장한다.
//! - 기본 선 색·진행 방향 표시·시작-끝 연결은 바꿀 때마다 저장 값(`hps-*`)에 쓴다.
//! - 오버레이 모드: 맨 위·마우스 통과를 켜고, 저장한 배율(0.2~1, 없거나 잘못되면 0.7)과 지도 불투명도(0~1, 없거나 잘못되면 0.2)를 쓴다.
//!   오버레이에서 바꾼 배율·불투명도만 저장한다. 창은 지도 크기(최소 400×300)가 된다.
//!   편집 복귀는 배율 100%·불투명도 80%·창 860×800으로 돌아간다.
//! - 그리기 장면([`Simulator::scene`])은 기존 SVG와 같은 선·점·글·화살표 정의를 만든다. 점 색은 기존 CSS가 실제로 보인 색
//!   ([`node_fill`])이다(중간 점의 `fill` 속성은 CSS `.node` 규칙에 가려 보이지 않았다).

use crate::tools::{js_number_string, js_round};
use crate::xp_display::js_to_fixed;

pub const MAP_WIDTH: f64 = 828.0;
pub const MAP_HEIGHT: f64 = 496.0;
/// 편집 창 크기
pub const EDIT_SIZE: (f64, f64) = (860.0, 800.0);
/// 창 최소 크기 (기존 창 크기 정책)
pub const MIN_SIZE: (f64, f64) = (400.0, 300.0);
pub const STROKE_WIDTH: f64 = 3.0;
pub const ARROW_MARKER_SIZE: f64 = 4.3;
pub const DEFAULT_COLOR: &str = "#34d399";
/// 선 색 단추 (색, 이름)
pub const PRESETS: [(&str, &str); 5] = [
    ("#34d399", "초록"),
    ("#f87171", "빨강"),
    ("#60a5fa", "파랑"),
    ("#facc15", "노랑"),
    ("#c084fc", "보라"),
];
pub const EDIT_SCALE: f64 = 1.0;
pub const EDIT_OPACITY: f64 = 0.8;
pub const OVERLAY_SCALE: f64 = 0.7;
pub const OVERLAY_OPACITY: f64 = 0.2;
pub const CLEAR_CONFIRM: &str = "현재 사냥터의 모든 동선을 초기화하시겠습니까?";

pub const KEY_COLOR: &str = "hps-path-color";
pub const KEY_ARROWS: &str = "hps-arrows-enabled";
pub const KEY_LOOP: &str = "hps-loop-enabled";
pub const KEY_SCALE: &str = "hps-overlay-scale";
pub const KEY_OPACITY: &str = "hps-overlay-opacity";

/// 사냥터 (DB `hunting_grounds`)
#[derive(Clone, Debug, PartialEq)]
pub struct Ground {
    pub id: String,
    pub name: String,
    pub image: String,
    pub s: f64,
    pub ox: f64,
    pub oy: f64,
    pub fx: f64,
    pub fy: f64,
    pub swap: bool,
}

/// 경로 점 (게임 좌표, 다음 선의 색)
#[derive(Clone, Debug, PartialEq)]
pub struct PathPoint {
    pub x: f64,
    pub y: f64,
    pub color: Option<String>,
}

impl PathPoint {
    pub fn new(x: f64, y: f64, color: Option<String>) -> Self {
        Self { x, y, color }
    }
}

/// 게임 좌표 → 지도 픽셀
pub fn game_to_pixel(g: &Ground, scale: f64, gx: f64, gy: f64) -> (f64, f64) {
    let mut x = gx * g.fx;
    let mut y = gy * g.fy;
    if g.swap {
        std::mem::swap(&mut x, &mut y);
    }
    let px = ((x - y) * g.s + g.ox) * scale;
    let py = ((x + y) * (g.s / 2.0) + g.oy) * scale;
    (px, py)
}

/// 지도 픽셀 → 게임 좌표 (반올림)
pub fn pixel_to_game(g: &Ground, scale: f64, px: f64, py: f64) -> (f64, f64) {
    let sx = px / scale;
    let sy = py / scale;
    let x = (sx - g.ox) / (2.0 * g.s) + (sy - g.oy) / g.s;
    let y = (sy - g.oy) / g.s - (sx - g.ox) / (2.0 * g.s);
    let (gx, gy) = if g.swap {
        (y / g.fx, x / g.fy)
    } else {
        (x / g.fx, y / g.fy)
    };
    (js_round(gx), js_round(gy))
}

/// JS `parseFloat` (앞 공백 뒤 숫자로 읽을 수 있는 데까지, 없으면 NaN)
pub fn js_parse_float(text: &str) -> f64 {
    let t = text.trim_start_matches(|c: char| c.is_whitespace() || c == '\u{feff}');
    let b = t.as_bytes();
    let mut i = 0;
    if i < b.len() && (b[i] == b'+' || b[i] == b'-') {
        i += 1;
    }
    if t[i..].starts_with("Infinity") {
        return if b.first() == Some(&b'-') {
            f64::NEG_INFINITY
        } else {
            f64::INFINITY
        };
    }
    let digits_start = i;
    while i < b.len() && b[i].is_ascii_digit() {
        i += 1;
    }
    let mut end = i;
    let mut any = i > digits_start;
    if i < b.len() && b[i] == b'.' {
        let mut j = i + 1;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > i + 1 || any {
            any = any || j > i + 1;
            end = j;
        }
        i = j;
    }
    if !any {
        return f64::NAN;
    }
    if i == end && i < b.len() && (b[i] == b'e' || b[i] == b'E') {
        let mut j = i + 1;
        if j < b.len() && (b[j] == b'+' || b[j] == b'-') {
            j += 1;
        }
        let k = j;
        while j < b.len() && b[j].is_ascii_digit() {
            j += 1;
        }
        if j > k {
            end = j;
        }
    }
    t[..end].parse().unwrap_or(f64::NAN)
}

/// 저장한 오버레이 배율 (0.2~1, 아니면 0.7)
pub fn stored_scale(value: Option<&str>) -> f64 {
    let v = value.map_or(f64::NAN, js_parse_float);
    if v.is_finite() && (0.2..=1.0).contains(&v) {
        v
    } else {
        OVERLAY_SCALE
    }
}

/// 저장한 오버레이 지도 불투명도 (0~1, 아니면 0.2)
pub fn stored_opacity(value: Option<&str>) -> f64 {
    let v = value.map_or(f64::NAN, js_parse_float);
    if v.is_finite() && (0.0..=1.0).contains(&v) {
        v
    } else {
        OVERLAY_OPACITY
    }
}

/// 창 크기 요청 (기존 `syncWindowBounds`)
pub fn window_request(overlay: bool, scale: f64) -> (f64, f64) {
    if overlay {
        (
            js_round(MAP_WIDTH * scale).max(100.0),
            js_round(MAP_HEIGHT * scale).max(100.0),
        )
    } else {
        EDIT_SIZE
    }
}

/// 실제 창 크기 (요청을 최소 크기로 막는다)
pub fn window_size(overlay: bool, scale: f64) -> (f64, f64) {
    let (w, h) = window_request(overlay, scale);
    (w.max(MIN_SIZE.0), h.max(MIN_SIZE.1))
}

/// 퍼센트 글 (`Math.round(v * 100) + '%'`)
pub fn percent_text(v: f64) -> String {
    format!("{}%", js_number_string(js_round(v * 100.0)))
}

/// 색 글을 견줄 때 쓰는 소문자 (`bgToHex`·`toLowerCase`)
pub fn same_color(a: &str, b: &str) -> bool {
    a.eq_ignore_ascii_case(b)
}

/// 점 종류
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub struct NodeKind {
    pub start: bool,
    pub end: bool,
    pub active: bool,
}

impl NodeKind {
    /// 기존 SVG class 글
    pub fn class(&self) -> String {
        let mut c = String::from("node");
        if self.start {
            c.push_str(" start");
        }
        if self.end {
            c.push_str(" end");
        }
        if self.active {
            c.push_str(" active");
        }
        c
    }
}

pub const START_FILL: &str = "#facc15";
pub const END_FILL: &str = "#f87171";
pub const ACTIVE_FILL: &str = "#f87171";
pub const HOVER_FILL: &str = "#ffffff";

/// 점이 실제로 보이는 색 (기존 CSS: active > end > start > 선 기본 색, 마우스를 올리면 흰색)
pub fn node_fill(kind: NodeKind, hovered: bool, path_color: &str) -> &str {
    if kind.active {
        ACTIVE_FILL
    } else if hovered {
        HOVER_FILL
    } else if kind.end {
        END_FILL
    } else if kind.start {
        START_FILL
    } else {
        path_color
    }
}

/// 점 반지름 (기본 8, 마우스를 올리면 11, 끄는 중 11.5)
pub fn node_radius(kind: NodeKind, hovered: bool) -> f64 {
    if kind.active {
        11.5
    } else if hovered {
        11.0
    } else {
        8.0
    }
}

/// 화살표 정의 (기존 `<marker>`)
#[derive(Clone, Debug, PartialEq)]
pub struct Marker {
    pub color: String,
    pub id: String,
    pub ref_x: String,
    pub size: String,
}

/// 선
#[derive(Clone, Debug, PartialEq)]
pub struct Line {
    pub from: (f64, f64),
    pub to: (f64, f64),
    pub color: String,
    /// 픽셀 두께
    pub width: f64,
    /// 기존 `stroke-width` 글
    pub width_text: String,
    /// 화살표 정의 id (`marker-end`)
    pub arrow: Option<String>,
}

/// 점
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    pub at: (f64, f64),
    pub kind: NodeKind,
    /// 기존 `fill` 속성 (중간 점만)
    pub fill_attr: Option<String>,
    pub label: String,
}

/// 그리기 장면
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Scene {
    pub markers: Vec<Marker>,
    pub lines: Vec<Line>,
    pub nodes: Vec<Node>,
}

impl Scene {
    pub fn marker(&self, id: &str) -> Option<&Marker> {
        self.markers.iter().find(|m| m.id == id)
    }
}

/// 화살표 세 꼭짓점 (선 끝 `to`에 붙는다). 기존 SVG 표시: viewBox 0~10, `markerUnits=strokeWidth`, 방향은 선을 따른다.
pub fn arrow_points(line: &Line, marker: &Marker) -> [(f64, f64); 3] {
    let size: f64 = marker.size.parse().unwrap_or(0.0);
    let ref_x: f64 = marker.ref_x.parse().unwrap_or(0.0);
    let unit = size * line.width / 10.0;
    let (dx, dy) = (line.to.0 - line.from.0, line.to.1 - line.from.1);
    let angle = dy.atan2(dx);
    let (sin, cos) = angle.sin_cos();
    let place = |vx: f64, vy: f64| {
        let lx = (vx - ref_x) * unit;
        let ly = (vy - 5.0) * unit;
        (
            line.to.0 + lx * cos - ly * sin,
            line.to.1 + lx * sin + ly * cos,
        )
    };
    [place(0.0, 1.5), place(8.0, 5.0), place(0.0, 8.5)]
}

/// 지도 위 누른 곳
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Target {
    Node(usize),
    Segment(usize),
    Map,
    /// 지도 밖 (창 다른 곳)
    Outside,
    /// 선 색 팝업 안
    Popup,
}

/// 점 누름 영역 반지름
pub const NODE_HIT_RADIUS: f64 = 15.0;
/// 선 누름 영역 반 두께
pub const LINE_HIT_HALF: f64 = 7.5;

/// 장면에서 지도 픽셀 위치에 맨 위로 그려진 누름 영역 (기존 SVG 순서: 선 영역들 위에 점 영역들, 뒤에 그린 것이 위).
/// 오버레이에서는 점을 숨겨 점 영역이 없다.
pub fn hit_test(scene: &Scene, overlay: bool, x: f64, y: f64) -> Target {
    if !overlay {
        for (i, n) in scene.nodes.iter().enumerate().rev() {
            if (x - n.at.0).hypot(y - n.at.1) <= NODE_HIT_RADIUS {
                return Target::Node(i);
            }
        }
    }
    for (i, l) in scene.lines.iter().enumerate().rev() {
        let (dx, dy) = (l.to.0 - l.from.0, l.to.1 - l.from.1);
        let len2 = dx * dx + dy * dy;
        if len2 == 0.0 {
            continue;
        }
        let t = ((x - l.from.0) * dx + (y - l.from.1) * dy) / len2;
        if !(0.0..=1.0).contains(&t) {
            continue;
        }
        let (cx, cy) = (l.from.0 + t * dx, l.from.1 + t * dy);
        if (x - cx).hypot(y - cy) <= LINE_HIT_HALF {
            return Target::Segment(i);
        }
    }
    Target::Map
}

/// 마우스 단추
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// 바깥에 맡기는 일
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// 사냥터 경로 저장
    Save(String, Vec<PathPoint>),
    /// 창 크기 요청 (기존 `setWindowSize`)
    WindowSize(f64, f64),
    AlwaysOnTop(bool),
    /// 마우스 통과
    IgnoreMouse(bool),
    /// 저장 값 쓰기
    Store(&'static str, String),
}

/// 시뮬레이터 상태
#[derive(Clone, Debug, PartialEq)]
pub struct Simulator {
    pub grounds: Vec<Ground>,
    pub paths: Vec<Vec<PathPoint>>,
    pub current: Option<usize>,
    pub color: String,
    pub arrows: bool,
    pub looped: bool,
    pub scale: f64,
    pub opacity: f64,
    pub overlay: bool,
    pub dragging: Option<usize>,
    drag_offset: (f64, f64),
    /// 선 색 팝업이 가리키는 선
    pub popup: Option<usize>,
    /// 팝업 색 고르기 칸 값
    pub picker: String,
    effects: Vec<Effect>,
}

impl Simulator {
    /// 창을 연다 (기존 `onload`). `stored`는 저장 값 읽기.
    pub fn open(
        grounds: Vec<Ground>,
        paths: Vec<Vec<PathPoint>>,
        stored: &dyn Fn(&str) -> Option<String>,
    ) -> Self {
        let color = stored(KEY_COLOR)
            .filter(|c| !c.is_empty())
            .unwrap_or_else(|| DEFAULT_COLOR.into());
        let mut paths = paths;
        paths.resize(grounds.len(), Vec::new());
        let mut sim = Self {
            current: (!grounds.is_empty()).then_some(0),
            grounds,
            paths,
            color,
            arrows: stored(KEY_ARROWS).as_deref() == Some("true"),
            looped: stored(KEY_LOOP).as_deref() == Some("true"),
            scale: EDIT_SCALE,
            opacity: EDIT_OPACITY,
            overlay: false,
            dragging: None,
            drag_offset: (0.0, 0.0),
            popup: None,
            picker: String::new(),
            effects: Vec::new(),
        };
        sim.set_scale(EDIT_SCALE);
        sim.set_opacity(EDIT_OPACITY);
        sim
    }

    /// 쌓인 일을 꺼낸다.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    pub fn ground(&self) -> Option<&Ground> {
        self.current.map(|i| &self.grounds[i])
    }

    pub fn points(&self) -> &[PathPoint] {
        self.current.map_or(&[], |i| self.paths[i].as_slice())
    }

    fn save(&mut self) {
        if let Some(i) = self.current {
            self.effects.push(Effect::Save(
                self.grounds[i].id.clone(),
                self.paths[i].clone(),
            ));
        }
    }

    fn to_game(&self, x: f64, y: f64) -> (f64, f64) {
        let g = self.ground().expect("사냥터");
        pixel_to_game(g, self.scale, x, y)
    }

    pub fn to_pixel(&self, p: &PathPoint) -> (f64, f64) {
        match self.ground() {
            Some(g) => game_to_pixel(g, self.scale, p.x, p.y),
            None => (0.0, 0.0),
        }
    }

    /// 지도 위(또는 창 다른 곳) 누름. `x`·`y`는 지도 왼쪽 위 기준 픽셀.
    pub fn mouse_down(&mut self, target: Target, x: f64, y: f64, button: Button, ctrl: bool) {
        let left = button == Button::Left;
        let mut stopped = false;
        match target {
            Target::Node(i) if left && !ctrl && i < self.points().len() => {
                stopped = true;
                let pix = self.to_pixel(&self.points()[i]);
                self.dragging = Some(i);
                self.drag_offset = (x - pix.0, y - pix.1);
            }
            Target::Segment(i) if left && ctrl && self.current.is_some() => {
                stopped = true;
                let (gx, gy) = self.to_game(x, y);
                let c = self.current.unwrap_or_default();
                let points = &mut self.paths[c];
                if i + 1 == points.len() {
                    points.push(PathPoint::new(gx, gy, None));
                } else if i < points.len() {
                    let color = points[i].color.clone();
                    points.insert(i + 1, PathPoint::new(gx, gy, color));
                }
                self.save();
            }
            _ => {}
        }
        if stopped {
            return;
        }
        if matches!(target, Target::Node(_) | Target::Segment(_) | Target::Map)
            && left
            && ctrl
            && let Some(c) = self.current
        {
            let (gx, gy) = self.to_game(x, y);
            self.paths[c].push(PathPoint::new(gx, gy, None));
            self.save();
        }
        if target != Target::Popup {
            self.popup = None;
        }
    }

    /// 우클릭 메뉴 (점은 지우고, 선은 색 팝업)
    pub fn context_menu(&mut self, target: Target) {
        match target {
            Target::Node(i) => self.delete_node(i),
            Target::Segment(i) => {
                self.popup = Some(i);
                if let Some(p) = self.points().get(i) {
                    self.picker = p.color.clone().unwrap_or_else(|| self.color.clone());
                }
            }
            _ => {}
        }
    }

    fn delete_node(&mut self, index: usize) {
        let Some(c) = self.current else { return };
        if index >= self.paths[c].len() {
            return;
        }
        self.paths[c].remove(index);
        if self.dragging == Some(index) {
            self.dragging = None;
        }
        self.save();
    }

    /// 마우스 움직임 (끄는 중이면 점을 옮긴다)
    pub fn mouse_move(&mut self, x: f64, y: f64) {
        let (Some(i), Some(c)) = (self.dragging, self.current) else {
            return;
        };
        let (gx, gy) = self.to_game(x - self.drag_offset.0, y - self.drag_offset.1);
        let color = self.paths[c].get(i).and_then(|p| p.color.clone());
        if i < self.paths[c].len() {
            self.paths[c][i] = PathPoint::new(gx, gy, color);
        }
    }

    /// 마우스 뗌 (끄는 중이었으면 저장)
    pub fn mouse_up(&mut self) {
        if self.dragging.take().is_some() {
            self.save();
        }
    }

    /// 팝업에서 선 색을 고른다. `close`면 팝업을 닫고, 아니면 팝업 색 칸만 바꾼다.
    pub fn popup_color(&mut self, color: &str, close: bool) {
        let Some(i) = self.popup else { return };
        if let Some(c) = self.current
            && i < self.paths[c].len()
        {
            self.paths[c][i].color = Some(color.to_string());
            self.save();
        }
        if close {
            self.popup = None;
        } else {
            self.picker = color.to_string();
        }
    }

    pub fn close_popup(&mut self) {
        self.popup = None;
    }

    /// 기본 선 색
    pub fn set_color(&mut self, color: &str) {
        self.color = color.to_string();
        self.effects
            .push(Effect::Store(KEY_COLOR, color.to_string()));
    }

    pub fn set_arrows(&mut self, on: bool) {
        self.arrows = on;
        self.effects.push(Effect::Store(KEY_ARROWS, on.to_string()));
    }

    pub fn set_loop(&mut self, on: bool) {
        self.looped = on;
        self.effects.push(Effect::Store(KEY_LOOP, on.to_string()));
    }

    pub fn switch_ground(&mut self, index: usize) {
        if self.current == Some(index) || index >= self.grounds.len() {
            return;
        }
        self.current = Some(index);
        self.dragging = None;
    }

    /// 동선 초기화 (확인한 뒤)
    pub fn clear(&mut self) {
        let Some(c) = self.current else { return };
        self.paths[c].clear();
        self.dragging = None;
        self.save();
    }

    /// 배율 (오버레이면 저장)
    pub fn set_scale(&mut self, scale: f64) {
        self.scale = scale;
        if self.overlay {
            self.effects
                .push(Effect::Store(KEY_SCALE, js_number_string(scale)));
        }
        let (w, h) = window_request(self.overlay, scale);
        self.effects.push(Effect::WindowSize(w, h));
    }

    /// 지도 불투명도 (오버레이면 저장)
    pub fn set_opacity(&mut self, opacity: f64) {
        self.opacity = opacity;
        if self.overlay {
            self.effects
                .push(Effect::Store(KEY_OPACITY, js_number_string(opacity)));
        }
    }

    pub fn enable_overlay(&mut self, stored: &dyn Fn(&str) -> Option<String>) {
        self.overlay = true;
        let scale = stored_scale(stored(KEY_SCALE).as_deref());
        let opacity = stored_opacity(stored(KEY_OPACITY).as_deref());
        self.effects.push(Effect::AlwaysOnTop(true));
        self.effects.push(Effect::IgnoreMouse(true));
        self.set_scale(scale);
        self.set_opacity(opacity);
    }

    pub fn disable_overlay(&mut self) {
        self.overlay = false;
        self.effects.push(Effect::AlwaysOnTop(false));
        self.effects.push(Effect::IgnoreMouse(false));
        self.set_scale(EDIT_SCALE);
        self.set_opacity(EDIT_OPACITY);
    }

    /// 그리기 장면
    pub fn scene(&self) -> Scene {
        let mut scene = Scene::default();
        let Some(g) = self.ground() else {
            return scene;
        };
        let points = self.points();
        let mut colors: Vec<String> = vec![self.color.clone()];
        for p in points {
            if let Some(c) = &p.color
                && !colors.contains(c)
            {
                colors.push(c.clone());
            }
        }
        let ref_x = js_to_fixed(if self.overlay { 10.0 } else { 22.0 } * self.scale, 2);
        let size = js_to_fixed(ARROW_MARKER_SIZE * self.scale, 2);
        scene.markers = colors
            .into_iter()
            .map(|color| Marker {
                id: format!("arrow-{}", color.replacen('#', "", 1)),
                color,
                ref_x: ref_x.clone(),
                size: size.clone(),
            })
            .collect();
        let pixel = |p: &PathPoint| game_to_pixel(g, self.scale, p.x, p.y);
        let seg_color = |p: &PathPoint| {
            p.color
                .clone()
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| self.color.clone())
        };
        let n = points.len();
        if n > 1 {
            let count = if self.looped { n } else { n - 1 };
            let width = STROKE_WIDTH * self.scale;
            for i in 0..count {
                let color = seg_color(&points[i]);
                scene.lines.push(Line {
                    from: pixel(&points[i]),
                    to: pixel(&points[(i + 1) % n]),
                    arrow: self
                        .arrows
                        .then(|| format!("arrow-{}", color.replacen('#', "", 1))),
                    color,
                    width,
                    width_text: format!("{}px", js_number_string(width)),
                });
            }
        }
        for (i, p) in points.iter().enumerate() {
            let kind = NodeKind {
                start: i == 0,
                end: i + 1 == n,
                active: self.dragging == Some(i),
            };
            let middle = i != 0 && i + 1 != n && self.dragging != Some(i);
            scene.nodes.push(Node {
                at: pixel(p),
                kind,
                fill_attr: middle.then(|| seg_color(p)),
                label: (i + 1).to_string(),
            });
        }
        scene
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ground(swap: bool) -> Ground {
        Ground {
            id: "forge".into(),
            name: "대장간".into(),
            image: "a.png".into(),
            s: 1.0,
            ox: -340.0,
            oy: 300.0,
            fx: -1.0,
            fy: 1.0,
            swap,
        }
    }

    #[test]
    fn converts_both_ways() {
        let g = ground(true);
        let (px, py) = game_to_pixel(&g, 1.0, 144.0, -13.0);
        assert_eq!((px, py), (-209.0, 221.5));
        assert_eq!(pixel_to_game(&g, 1.0, px, py), (144.0, -13.0));
        let g = ground(false);
        for (x, y) in [(0.0, 0.0), (10.0, -20.0), (-55.0, 99.0)] {
            let (px, py) = game_to_pixel(&g, 0.7, x, y);
            assert_eq!(pixel_to_game(&g, 0.7, px, py), (x, y));
        }
    }

    #[test]
    fn parses_floats_like_js() {
        assert_eq!(js_parse_float("0.33xyz"), 0.33);
        assert_eq!(js_parse_float(" 1"), 1.0);
        assert_eq!(js_parse_float(".5"), 0.5);
        assert_eq!(js_parse_float("5."), 5.0);
        assert_eq!(js_parse_float("1e-1x"), 0.1);
        assert_eq!(js_parse_float("1e"), 1.0);
        assert!(js_parse_float("abc").is_nan());
        assert!(js_parse_float("").is_nan());
        assert!(js_parse_float(".").is_nan());
        assert_eq!(js_parse_float("-0.1"), -0.1);
        assert_eq!(stored_scale(Some("0.19")), OVERLAY_SCALE);
        assert_eq!(stored_scale(Some("0.33xyz")), 0.33);
        assert_eq!(stored_scale(None), OVERLAY_SCALE);
        assert_eq!(stored_opacity(Some("0")), 0.0);
        assert_eq!(stored_opacity(Some("-0.1")), OVERLAY_OPACITY);
    }

    #[test]
    fn window_sizes() {
        assert_eq!(window_size(false, 0.3), EDIT_SIZE);
        assert_eq!(window_size(true, 1.0), (828.0, 496.0));
        assert_eq!(window_size(true, 0.7), (580.0, 347.0));
        assert_eq!(window_size(true, 0.2), (400.0, 300.0));
        assert_eq!(window_request(true, 0.2), (166.0, 100.0));
        assert_eq!(percent_text(0.7), "70%");
        assert_eq!(percent_text(0.0), "0%");
    }

    #[test]
    fn hit_testing_prefers_nodes_then_last_line() {
        let sim = Simulator::open(
            vec![ground(false)],
            vec![vec![
                PathPoint::new(0.0, 0.0, None),
                PathPoint::new(100.0, 0.0, None),
                PathPoint::new(100.0, 100.0, None),
            ]],
            &|_| None,
        );
        let scene = sim.scene();
        let (a, b) = (scene.nodes[0].at, scene.nodes[1].at);
        let len = (b.0 - a.0).hypot(b.1 - a.1);
        let near = (
            a.0 + (b.0 - a.0) * 10.0 / len,
            a.1 + (b.1 - a.1) * 10.0 / len,
        );
        assert_eq!(hit_test(&scene, false, near.0, near.1), Target::Node(0));
        assert_eq!(hit_test(&scene, true, near.0, near.1), Target::Segment(0));
        let l = &scene.lines[1];
        let mid = ((l.from.0 + l.to.0) / 2.0, (l.from.1 + l.to.1) / 2.0);
        assert_eq!(
            hit_test(&scene, false, mid.0, mid.1 + 5.0),
            Target::Segment(1)
        );
        assert_eq!(hit_test(&scene, false, mid.0 + 400.0, mid.1), Target::Map);
    }

    #[test]
    fn node_colors_follow_css() {
        let mid = NodeKind::default();
        let both = NodeKind {
            start: true,
            end: true,
            active: false,
        };
        assert_eq!(node_fill(mid, false, "#123456"), "#123456");
        assert_eq!(node_fill(mid, true, "#123456"), HOVER_FILL);
        assert_eq!(node_fill(both, false, "#123456"), END_FILL);
        let active = NodeKind {
            active: true,
            ..mid
        };
        assert_eq!(node_fill(active, true, "#123456"), ACTIVE_FILL);
        assert_eq!(node_radius(active, false), 11.5);
        assert_eq!(both.class(), "node start end");
    }

    #[test]
    fn arrow_sits_before_line_end() {
        let line = Line {
            from: (0.0, 0.0),
            to: (100.0, 0.0),
            color: "#fff".into(),
            width: 3.0,
            width_text: "3px".into(),
            arrow: None,
        };
        let marker = Marker {
            color: "#fff".into(),
            id: "arrow-fff".into(),
            ref_x: "22.00".into(),
            size: "4.30".into(),
        };
        let [a, tip, c] = arrow_points(&line, &marker);
        let unit = 4.3 * 3.0 / 10.0;
        assert!((tip.0 - (100.0 - 14.0 * unit)).abs() < 1e-9);
        assert!((a.0 - (100.0 - 22.0 * unit)).abs() < 1e-9);
        assert!((a.1 + 3.5 * unit).abs() < 1e-9 && (c.1 - 3.5 * unit).abs() < 1e-9);
    }
}
