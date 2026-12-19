//! 루미나의 회랑 길잡이 창 (기존 `lumina-corridor.html`, 그림 읽기는 [`tw_core::tools::lumina_vision`],
//! 경로 탐색은 [`tw_core::tools::lumina`]).
//!
//! 기능 계약
//! - 회랑 지도 스크린샷을 붙여넣기(Ctrl+V 또는 단추), 파일 선택, 끌어 놓기, 샘플 1·2로 받는다(PNG·JPG·BMP).
//!   받으면 노드 자리·점선 연결·미션을 읽고 경로를 찾아 그림 위에 보인다. 읽는 동안에는 "분석 중"을 보인다.
//! - 난이도(일반·어려움·지옥)·편성 인원(1~4명)·탐색 모드(고득점·최다 노드·최단 쾌속)를 바꾸면 바로 다시 찾는다.
//!   모드를 바꾸면 1순위 경로를 고른다. 순위 단추(경로가 둘 이상일 때)로 다른 경로를 본다.
//! - 그림 위 연결선을 누르면 그 선을 켜고 끈다(잘못 읽은 선 바로잡기). 노드에 마우스를 올리면 단계·방문 순서·미션·
//!   기본 점수·공략 팁·추천 등급을 보인다.
//! - 요약: 예상 점수·클리어 노드·예상 시간, 보상 게이지(7,250점 기준), 달성 보상·인장, 다음 목표까지 점수, 단계별 목록
//!   (미션·추천 등급·연속 페널티·노드 점수). 경로가 없으면 "도달 가능한 10단계 경로가 없습니다."를 보인다.
//! - "초기화"는 그림을 비우고 처음 화면으로 돌아간다. 입력은 저장하지 않는다(기존과 같다).

mod view;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use gpui_kit::*;
use tw_core::tools::lumina::{self as core, Difficulty, Edge, Mode, Route};
use tw_core::tools::lumina_vision::{self as vision, Reading, Rgba, Templates};

use crate::assets::asset_file;
use crate::feature::{Feature, FeatureId};

pub const ID: FeatureId = FeatureId("lumina-corridor");

pub struct LuminaCorridor;

impl Feature for LuminaCorridor {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "루미나의 회랑 길잡이"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(180.), px(90.)),
                size: size(px(850.), px(750.)),
            })),
            titlebar: crate::window_frame::titlebar("루미나의 회랑 길잡이"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| LuminaView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 받은 그림과 읽은 결과
pub struct Loaded {
    pub width: f32,
    pub height: f32,
    pub render: Arc<RenderImage>,
    pub reading: Reading,
}

/// 미션 그림 (한 번만 읽는다)
fn templates() -> &'static Templates {
    static T: OnceLock<Templates> = OnceLock::new();
    T.get_or_init(|| {
        let load = |dir: &str| {
            core::MISSIONS
                .iter()
                .map(|m| {
                    let path = asset_file(&format!("lumina/icons/{dir}{}", m.icon))?;
                    decode(&std::fs::read(path).ok()?)
                        .ok()
                        .map(|(rgba, _)| rgba)
                })
                .collect()
        };
        Templates {
            bright: load(""),
            dimmed: load("dimmed/"),
        }
    })
}

/// 그림 글 → (분석용 RGBA, 보일 그림). 투명도는 무시한다(캡처 도구의 BMP는 투명도가 0인 경우가 있다).
pub fn decode(bytes: &[u8]) -> std::result::Result<(Rgba, Arc<RenderImage>), String> {
    let img = image::load_from_memory(bytes)
        .map_err(|e| format!("그림을 읽지 못했습니다: {e}"))?
        .into_rgba8();
    let (width, height) = (img.width() as usize, img.height() as usize);
    let mut data = img.into_raw();
    for px in data.as_chunks_mut::<4>().0 {
        px[3] = 255;
    }
    let mut bgra = data.clone();
    for px in bgra.as_chunks_mut::<4>().0 {
        px.swap(0, 2);
    }
    let frame = image::RgbaImage::from_raw(width as u32, height as u32, bgra)
        .map(image::Frame::new)
        .ok_or("그림 크기가 맞지 않습니다.")?;
    Ok((
        Rgba {
            width,
            height,
            data,
        },
        Arc::new(RenderImage::new(vec![frame])),
    ))
}

fn analyze(bytes: Vec<u8>) -> std::result::Result<Loaded, String> {
    let (rgba, render) = decode(&bytes)?;
    if rgba.width < 50 || rgba.height < 50 {
        return Err("그림이 너무 작습니다.".into());
    }
    let reading = vision::read(&rgba, templates());
    Ok(Loaded {
        width: rgba.width as f32,
        height: rgba.height as f32,
        render,
        reading,
    })
}

pub struct LuminaView {
    pub focus: FocusHandle,
    pub loaded: Option<Loaded>,
    pub busy: bool,
    pub difficulty: Difficulty,
    pub party: u8,
    pub mode: Mode,
    pub routes: Vec<Route>,
    pub selected: usize,
    /// 마우스를 올린 노드 (단계, 칸)
    pub hover: Option<(usize, usize)>,
    /// 경로 목록에서 마우스를 올린 칸 (기존: 목록 항목 호버 시 지도 원을 하늘색으로 강조)
    pub list_hover: Option<(usize, usize)>,
    pub message: Option<String>,
    /// 그림 상자의 화면 위치 (누른 곳을 그림 좌표로 바꿀 때)
    pub map_origin: std::rc::Rc<std::cell::Cell<Option<Point<Pixels>>>>,
    task: Option<Task<()>>,
}

impl LuminaView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`·창의 Esc 처리
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        // 개발용 화면 확인: `TWEAK_DIALOG=sample1`이면 샘플 1을 읽은 채로 시작한다.
        if cfg!(debug_assertions) && std::env::var("TWEAK_DIALOG").as_deref() == Ok("sample1") {
            cx.defer_in(window, |this, _, cx| this.load_sample(1, cx));
        }
        Self {
            focus,
            loaded: None,
            busy: false,
            difficulty: Difficulty::Normal,
            party: 1,
            mode: Mode::HighScore,
            routes: Vec::new(),
            selected: 0,
            hover: None,
            list_hover: None,
            message: None,
            map_origin: Default::default(),
            task: None,
        }
    }

    pub fn route(&self) -> Option<&Route> {
        self.routes.get(self.selected)
    }

    fn recompute(&mut self, cx: &mut Context<Self>) {
        self.routes = match &self.loaded {
            Some(l) => core::find_routes(
                &l.reading.connections,
                &l.reading.missions,
                self.mode,
                self.difficulty,
                self.party,
                3,
            ),
            None => Vec::new(),
        };
        if self.selected >= self.routes.len() {
            self.selected = 0;
        }
        cx.notify();
    }

    /// 그림 글을 읽는다 (분석은 뒤에서).
    pub fn load_bytes(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        self.busy = true;
        self.message = None;
        cx.notify();
        let job = cx.background_spawn(async move { analyze(bytes) });
        self.task = Some(cx.spawn(async move |this, cx| {
            let result = job.await;
            let _ = this.update(cx, |this, cx| {
                this.busy = false;
                match result {
                    Ok(loaded) => {
                        this.loaded = Some(loaded);
                        this.selected = 0;
                        this.hover = None;
                    }
                    Err(e) => this.message = Some(e),
                }
                this.recompute(cx);
            });
        }));
    }

    pub fn load_path(&mut self, path: &Path, cx: &mut Context<Self>) {
        match std::fs::read(path) {
            Ok(bytes) => self.load_bytes(bytes, cx),
            Err(e) => {
                self.message = Some(format!("파일을 읽지 못했습니다: {e}"));
                cx.notify();
            }
        }
    }

    pub fn load_sample(&mut self, n: u8, cx: &mut Context<Self>) {
        match asset_file(&format!("lumina/path{n}.png")) {
            Some(p) => self.load_path(&p, cx),
            None => {
                self.message = Some("샘플 그림을 찾지 못했습니다.".into());
                cx.notify();
            }
        }
    }

    /// 클립보드의 그림(또는 그림 파일)을 읽는다.
    pub fn paste(&mut self, cx: &mut Context<Self>) {
        let item = cx.read_from_clipboard();
        let entries = item.map(|i| i.into_entries().collect::<Vec<_>>());
        for entry in entries.into_iter().flatten() {
            match entry {
                ClipboardEntry::Image(img) => {
                    self.load_bytes(img.bytes, cx);
                    return;
                }
                ClipboardEntry::ExternalPaths(paths) => {
                    if let Some(p) = paths.paths().first() {
                        self.load_path(&p.clone(), cx);
                        return;
                    }
                }
                ClipboardEntry::String(_) => {}
            }
        }
        self.message =
            Some("클립보드에 그림이 없습니다. 회랑 창을 캡처한 뒤 붙여넣어 주세요.".into());
        cx.notify();
    }

    pub fn drop_paths(&mut self, paths: &[PathBuf], cx: &mut Context<Self>) {
        if let Some(p) = paths.first() {
            self.load_path(p, cx);
        }
    }

    pub fn pick_file(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("회랑 스크린샷 고르기".into()),
        });
        self.task = Some(cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await {
                let _ = this.update(cx, |this, cx| this.drop_paths(&paths, cx));
            }
        }));
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.loaded = None;
        self.routes.clear();
        self.selected = 0;
        self.hover = None;
        self.message = None;
        cx.notify();
    }

    pub fn set_difficulty(&mut self, d: Difficulty, cx: &mut Context<Self>) {
        self.difficulty = d;
        self.recompute(cx);
    }

    pub fn set_party(&mut self, n: u8, cx: &mut Context<Self>) {
        self.party = n;
        self.recompute(cx);
    }

    pub fn set_mode(&mut self, m: Mode, cx: &mut Context<Self>) {
        self.mode = m;
        self.selected = 0;
        self.recompute(cx);
    }

    pub fn select_route(&mut self, i: usize, cx: &mut Context<Self>) {
        if i < self.routes.len() {
            self.selected = i;
            cx.notify();
        }
    }

    pub fn toggle_edge(&mut self, e: Edge, cx: &mut Context<Self>) {
        if let Some(l) = &mut self.loaded {
            l.reading.connections.toggle(e);
            self.recompute(cx);
        }
    }

    /// 그림 좌표로 누른 곳의 연결선을 켜고 끈다.
    pub fn click_image(&mut self, x: f64, y: f64, cx: &mut Context<Self>) {
        let edge = self
            .loaded
            .as_ref()
            .and_then(|l| vision::edge_at(&l.reading.points, x, y));
        if let Some(e) = edge {
            self.toggle_edge(e, cx);
        }
    }

    pub fn set_list_hover(&mut self, node: Option<(usize, usize)>, cx: &mut Context<Self>) {
        if self.list_hover != node {
            self.list_hover = node;
            cx.notify();
        }
    }

    pub fn set_hover(&mut self, node: Option<(usize, usize)>, cx: &mut Context<Self>) {
        if self.hover != node {
            self.hover = node;
            cx.notify();
        }
    }
}

impl Focusable for LuminaView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for LuminaView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 기존 `installManagedWindowResizeHandle`: 모든 도구 창의 오른쪽 아래 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

impl LuminaView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
