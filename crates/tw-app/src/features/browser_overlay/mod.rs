//! 브라우저 오버레이 (기존 `overlay.html`·`createOverlayWindow`·`setOverlayVisible`, 규칙은 [`tw_core::browser_overlay`]).
//!
//! 기능 계약
//! - 게임 창 왼쪽 위에 붙는 웹 페이지 창. 위쪽 도구 막대(제목·닫기, 주소·이동·불투명도·상태)는 마우스가 창 안에 있고
//!   클릭 투과가 아닐 때 보이고, 나가면 300ms 뒤 숨어 페이지가 창 전체를 쓴다.
//! - 제목 줄을 끌어 옮긴다(놓으면 맞추고 게임 기준으로 저장). 전역 클릭 투과(Ctrl+Shift+T)를 따른다.
//! - 메뉴 "브라우저 오버레이"는 열고 닫고, "홈"은 홈 주소로 연다. 사이드바 사이트 중 외부 브라우저가 아닌 것은 여기서 연다.
//! - 페이지가 새 창을 열려고 하면 같은 창에서 연다. 바뀐 주소는 기기 설정 `url`에 저장한다.
//! - 열림 여부를 `overlayVisible`에 저장해 다음 실행 때 다시 연다(앱 종료로 닫힌 것은 열림으로 둔다).
//! - 페이지 붙이기는 [`BrowserHost`]로 바꿀 수 있다(테스트는 가짜, 실제는 [`WryBrowser`]).

mod view;
mod wry_host;

#[cfg(test)]
mod tests;

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::slider::{SliderEvent, SliderState, SliderValue};
use gpui_kit::*;
use serde_json::{Value, json};
use tw_core::browser_overlay::{
    self as core, BrowserConfig, DEFAULT_POSITION, RawConfig, Toolbar, keys,
};
use tw_core::tools::web_tool::Rect;
use tw_win32::OverlayWindow;

pub use wry_host::WryBrowser;

use crate::commands::QuitRequested;
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::game_model::GameModelHandle;
use crate::overlay::{ClickMode, OverlayPlacement, OverlaySpec};
use crate::platform::raw_hwnd;
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("browser-overlay");

/// 페이지 사건·도구 막대를 살피는 간격
pub const POLL: Duration = Duration::from_millis(50);

pub struct BrowserOverlay;

impl Feature for BrowserOverlay {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "브라우저 오버레이"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let target = cx.try_global::<PendingTarget>().and_then(|p| p.0.clone());
        cx.set_global(PendingTarget(None));
        open(target, cx)
    }
}

/// 다음에 열 때 처음 보일 주소 (메뉴 "홈"·사이트)
struct PendingTarget(Option<String>);
impl Global for PendingTarget {}

/// 열린 화면
struct BrowserViewHandle(WeakEntity<BrowserView>);
impl Global for BrowserViewHandle {}

/// 페이지가 알려 온 일 (페이지 쪽 콜백이 쌓고 화면이 [`POLL`]마다 꺼낸다)
#[derive(Debug, Default, PartialEq)]
pub struct PageEvents {
    /// 바뀐 주소
    pub url: Option<String>,
    /// 불러오는 중인가
    pub loading: Option<bool>,
    /// 새 창으로 열려던 주소
    pub open: Vec<String>,
}

pub type SharedEvents = Rc<RefCell<PageEvents>>;

/// 붙인 페이지
pub trait BrowserPage {
    fn set_bounds(&self, bounds: Rect) -> Result<(), String>;
    fn load_url(&self, url: &str) -> Result<(), String>;
    /// 페이지가 쥔 키보드 포커스를 창(주소 칸)으로 돌려받는다.
    fn focus_window(&self) -> Result<(), String>;
}

/// 창에 페이지를 붙이는 길
pub trait BrowserHost {
    fn attach(
        &self,
        parent: Option<isize>,
        url: &str,
        bounds: Rect,
        events: SharedEvents,
    ) -> Result<Box<dyn BrowserPage>, String>;
}

/// 페이지 붙이는 길 (없으면 [`WryBrowser`])
pub struct BrowserHostHandle(pub Rc<dyn BrowserHost>);
impl Global for BrowserHostHandle {}

fn host(cx: &App) -> Rc<dyn BrowserHost> {
    cx.try_global::<BrowserHostHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Rc::new(WryBrowser))
}

/// 기기 설정에서 읽은 지금 설정
pub fn config(cx: &App) -> BrowserConfig {
    let v = DeviceSettings::values(cx);
    let num = |k: &str| v.get(k).and_then(Value::as_f64);
    let text = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
    BrowserConfig::from_raw(&RawConfig {
        width: num(keys::WIDTH),
        height: num(keys::HEIGHT),
        opacity: num(keys::OPACITY),
        url: text(keys::URL),
        home_url: text(keys::HOME_URL),
        visible: v.get(keys::VISIBLE).and_then(Value::as_bool),
    })
}

/// 기기 설정에 저장 (설정을 열지 못한 화면 테스트에서는 저장하지 않는다)
fn save(cx: &mut App, key: &str, value: Value) {
    if cx.has_global::<DeviceSettings>()
        && let Err(e) = DeviceSettings::set(cx, key, Some(value))
    {
        eprintln!("[브라우저] {key} 저장 실패: {e}");
    }
}

fn current(cx: &App) -> Option<Entity<BrowserView>> {
    if !cx.global::<WindowRegistry>().is_open(ID) {
        return None;
    }
    cx.try_global::<BrowserViewHandle>()
        .and_then(|h| h.0.upgrade())
}

/// 브라우저를 보이고 `target`이 있으면 그 주소로 간다 (기존 `setOverlayVisible(true, url)`).
pub fn show(target: Option<String>, cx: &mut App) {
    if let Some(view) = current(cx) {
        if let Some(url) = target {
            view.update(cx, |v, cx| v.navigate(&url, cx));
        }
        return;
    }
    cx.set_global(PendingTarget(target));
    if let Err(e) = WindowRegistry::open(ID, cx) {
        eprintln!("[브라우저] 열지 못함: {e:#}");
    }
}

/// 메뉴 "홈": 홈 주소로 연다.
pub fn go_home(cx: &mut App) {
    let home = config(cx).home_url;
    show(Some(home), cx);
}

/// 앱 시작: 지난번에 열어 둔 채 끝냈으면 다시 연다.
pub fn restore(cx: &mut App) {
    if config(cx).visible {
        show(None, cx);
    }
}

/// 창을 열고 페이지를 붙인다. 페이지는 App을 빌리지 않은 비동기 구간에서 붙인다([`crate::features::web_tool`]과 같다).
pub fn open(target: Option<String>, cx: &mut App) -> Result<AnyWindowHandle> {
    let cfg = config(cx);
    let url = cfg.start_url(target.as_deref());
    let spec = OverlaySpec {
        feature: ID,
        width: cfg.width as f32,
        height: cfg.height as f32,
        placement: OverlayPlacement::Movable(DEFAULT_POSITION),
        click: ClickMode::FollowsGlobal,
    };
    let mut parent = None;
    let mut built = None;
    let handle = crate::overlay::open(spec, cx, |window, cx| {
        parent = raw_hwnd(window);
        let overlay = parent.map(OverlayWindow::from_raw);
        if let Some(o) = overlay {
            // 주소 칸과 페이지에 글을 쓰려면 포커스를 받아야 한다.
            o.set_activatable(true);
            o.set_opacity(cfg.opacity);
        }
        let view = cx.new(|cx| BrowserView::new(cfg.clone(), url.clone(), overlay, window, cx));
        built = Some(view.clone());
        view
    })?;
    let Some(view) = built else {
        anyhow::bail!("브라우저 화면을 만들지 못했습니다");
    };
    cx.set_global(BrowserViewHandle(view.downgrade()));
    save(cx, keys::VISIBLE, json!(true));

    let host = host(cx);
    let events = view.read(cx).events.clone();
    let bounds = view.read(cx).content();
    cx.spawn(async move |cx| {
        // App을 빌리지 않은 구간
        let page = host.attach(parent, &url, bounds, events);
        view.update(cx, |v, cx| {
            match page {
                Ok(page) => {
                    v.page = Some(page);
                    v.status = None;
                    v.applied = None;
                }
                Err(e) => v.status = Some(format!("페이지를 열지 못했습니다: {e}").into()),
            }
            cx.notify();
        });
    })
    .detach();
    Ok(handle)
}

pub struct BrowserView {
    pub config: BrowserConfig,
    pub page: Option<Box<dyn BrowserPage>>,
    /// 붙이는 중·실패 글
    pub status: Option<SharedString>,
    pub events: SharedEvents,
    pub toolbar: Toolbar,
    pub click_through: bool,
    pub loading: bool,
    /// 지금 페이지 주소
    pub url: String,
    pub address: Entity<InputState>,
    pub opacity: Entity<SliderState>,
    overlay: Option<OverlayWindow>,
    /// 주소 칸을 지금 주소로 바꿔야 함 (창이 있는 그리기 때 바꾼다)
    pending_address: bool,
    /// 마지막으로 맞춘 페이지 영역
    applied: Option<Rect>,
    _poll: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl BrowserView {
    fn new(
        config: BrowserConfig,
        url: String,
        overlay: Option<OverlayWindow>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let address = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("주소 입력 또는 검색...");
            s.set_value(url.clone(), window, cx);
            s
        });
        let opacity = cx.new(|_| {
            SliderState::new()
                .min(core::MIN_OPACITY as f32)
                .max(core::MAX_OPACITY as f32)
                .step(core::OPACITY_STEP as f32)
                .default_value(config.opacity as f32)
        });
        let click_through = cx
            .try_global::<GameModelHandle>()
            .is_some_and(|h| h.0.read(cx).click_through);
        let subscriptions = vec![
            cx.subscribe_in(&address, window, |this, _, e: &InputEvent, _, cx| {
                if let InputEvent::PressEnter { .. } = e {
                    this.go(cx);
                }
            }),
            cx.subscribe(&opacity, |this, _, e: &SliderEvent, cx| {
                if let SliderEvent::Change(SliderValue::Single(v)) = e {
                    let v = (f64::from(*v) * 100.).round() / 100.;
                    this.set_opacity(v, cx);
                }
            }),
            // 앱 종료가 아니라 사용자가 닫았으면 다음 실행 때 열지 않는다.
            cx.on_release(|_, cx| {
                if !cx.has_global::<QuitRequested>() {
                    save(cx, keys::VISIBLE, json!(false));
                }
            }),
        ];
        let poll = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(POLL).await;
                if this.update(cx, |v, cx| v.tick(cx)).is_err() {
                    break;
                }
            }
        });
        Self {
            config,
            page: None,
            status: Some("페이지를 불러오는 중".into()),
            events: SharedEvents::default(),
            toolbar: Toolbar::default(),
            click_through,
            loading: true,
            url,
            address,
            opacity,
            overlay,
            pending_address: false,
            applied: None,
            _poll: poll,
            _subscriptions: subscriptions,
        }
    }

    /// 지금 페이지 영역 (창 안 논리 픽셀)
    pub fn content(&self) -> Rect {
        core::content_rect(self.config.width, self.config.height, self.toolbar.shown)
    }

    /// 페이지 영역을 도구 막대에 맞춘다 (바뀐 때만).
    fn fit(&mut self) {
        let r = self.content();
        if self.applied == Some(r) {
            return;
        }
        if let Some(page) = &self.page
            && page.set_bounds(r).is_ok()
        {
            self.applied = Some(r);
        }
    }

    /// 도구 막대를 누르면 키보드 포커스를 페이지에서 가져온다. GPUI는 이미 활성인 창 안을 누를 때 포커스를
    /// 옮기지 않아서, 그냥 두면 주소 칸에 초점이 보여도 글자가 페이지로 간다.
    fn take_keyboard(&self) {
        if let Some(page) = &self.page
            && let Err(e) = page.focus_window()
        {
            eprintln!("[브라우저] 키보드 포커스를 돌려받지 못함: {e}");
        }
    }

    /// 주소로 간다 (주소 칸·메뉴·새 창 요청). 열 수 없는 주소는 무시한다.
    pub fn navigate(&mut self, input: &str, cx: &mut Context<Self>) {
        let Some(url) = core::fix_url(input) else {
            return;
        };
        if let Some(page) = &self.page
            && let Err(e) = page.load_url(&url)
        {
            self.status = Some(format!("페이지를 열지 못했습니다: {e}").into());
        }
        self.url = url;
        self.pending_address = true;
        cx.notify();
    }

    /// 주소 칸의 글로 간다 (Enter·이동 단추).
    pub fn go(&mut self, cx: &mut Context<Self>) {
        let text = self.address.read(cx).value().to_string();
        self.navigate(&text, cx);
    }

    pub fn set_opacity(&mut self, value: f64, cx: &mut Context<Self>) {
        let v = core::clamp_opacity(value);
        self.config.opacity = v;
        if let Some(o) = self.overlay {
            o.set_opacity(v);
        }
        save(cx, keys::OPACITY, json!(v));
        cx.notify();
    }

    /// 페이지 사건을 반영하고 커서로 도구 막대를 정한다.
    fn tick(&mut self, cx: &mut Context<Self>) {
        self.drain_events(cx);
        let click_through = cx
            .try_global::<GameModelHandle>()
            .is_some_and(|h| h.0.read(cx).click_through);
        let inside =
            self.overlay
                .is_some_and(|o| match (o.bounds(), tw_win32::cursor_position()) {
                    (Some(b), Some((x, y))) => {
                        x >= b.x && x < b.x + b.width && y >= b.y && y < b.y + b.height
                    }
                    _ => false,
                });
        let now = crate::recording::now_ms().max(0) as u64;
        self.pointer(inside, click_through, now, cx);
    }

    /// 커서가 창 안에 있는지와 클릭 투과를 반영한다.
    pub fn pointer(
        &mut self,
        inside: bool,
        click_through: bool,
        now_ms: u64,
        cx: &mut Context<Self>,
    ) {
        let changed = self.toolbar.update(inside, click_through, now_ms);
        if changed || click_through != self.click_through {
            self.click_through = click_through;
            cx.notify();
        }
    }

    /// 쌓인 페이지 사건을 꺼내 반영한다.
    pub fn drain_events(&mut self, cx: &mut Context<Self>) {
        let PageEvents { url, loading, open } = std::mem::take(&mut *self.events.borrow_mut());
        let mut changed = false;
        if let Some(url) = url
            && url != self.url
        {
            self.url = url.clone();
            save(cx, keys::URL, json!(url));
            self.pending_address = true;
            changed = true;
        }
        if let Some(l) = loading
            && l != self.loading
        {
            self.loading = l;
            changed = true;
        }
        for url in open {
            self.navigate(&url, cx);
        }
        if changed {
            cx.notify();
        }
    }
}

impl Render for BrowserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        self.fit();
        if std::mem::take(&mut self.pending_address) {
            let url = self.url.clone();
            self.address
                .update(cx, |s, cx| s.set_value(url, window, cx));
        }
        view::render(self, cx)
    }
}
