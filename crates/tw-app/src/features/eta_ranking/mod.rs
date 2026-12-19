//! 에타 랭킹 조회 창 (기존 `eta-ranking.html`, 규칙은 [`tw_core::tools::eta_ranking`], 자료 읽기·저장은 [`tw_store::eta_ranking`]).
//!
//! 기능 계약
//! - 자료는 하루 한 번 모은 랭킹 JSON(기존 채팅 에타 배지와 같은 자료)이다. 넥슨 랭킹 페이지를 읽지 않는다.
//! - 창을 열면 데이터 폴더에 저장해 둔 자료가 오늘(PC 날짜) 것이면 그대로 쓰고, 아니면 새로 받아 저장한다.
//!   받지 못하면 저장해 둔 자료를 보이며 그 사실을 알린다. 둘 다 없으면 "조회 실패"와 안내 글.
//! - 머리: 트로피, "에타 랭킹 조회", 기준 시각(수집 시각), 새로고침(늘 새로 받는다, 검색 칸을 비운다), 닫기.
//! - 서버 고르기(하이아칸·네냐플)는 바로 그 서버의 최상위 100명을 보인다(검색 칸을 비운다).
//! - 검색 칸에서 Enter나 검색 단추: 앞뒤 공백을 뺀 글이 닉네임에 들어 있는 사람(똑같은 닉네임이 맨 위, 나머지는 등수 순).
//! - 결과: 1~3등은 금·은·동 색, 닉네임·캐릭터, "Lv." 레벨, 정수. 비면 "검색 결과가 없습니다.".
//! - 받는 동안 새로고침은 막는다. 자료가 있으면 받는 동안에도 서버·검색을 쓸 수 있다.
//! - 사기 거래 주의 글의 링크 두 개는 브라우저로 연다. Esc는 창을 닫는다.
//! - 자료 받기·저장은 [`EtaData`]로 바꿀 수 있다(테스트는 가짜, 실제는 [`WebData`] = [`crate::web`] + 데이터 폴더 파일).

mod view;

#[cfg(test)]
mod tests;

use std::path::Path;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use tw_core::tools::eta_ranking::{self as core, Board, Loaded, Snapshot};
use tw_store::eta_ranking::{self as store, CacheFile};

use crate::feature::{Feature, FeatureId};
use crate::links::open_link;

pub const ID: FeatureId = FeatureId("eta-ranking");

pub struct EtaRanking;

impl Feature for EtaRanking {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "에타 랭킹 조회"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(180.), px(90.)),
                size: size(px(680.), px(720.)),
            })),
            titlebar: crate::window_frame::titlebar("에타 랭킹 조회"),
            window_min_size: Some(size(px(520.), px(560.))),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| EtaRankingView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 랭킹 자료 받기·저장. 뒤 스레드에서 부른다.
pub trait EtaData: Send + Sync {
    /// PC 날짜 `YYYY-MM-DD`
    fn today(&self) -> String;
    /// 저장해 둔 자료
    fn cached(&self) -> Option<Snapshot>;
    /// 자료 글을 받는다.
    fn download(&self) -> Result<String, String>;
    /// 받은 글을 저장한다.
    fn save(&self, text: &str) -> Result<(), String>;
}

/// 보일 자료를 마련한다. `force`가 아니면 오늘 저장한 자료를 그대로 쓰고, 받기에 실패하면 저장해 둔 자료를 돌린다.
/// `force`(새로고침)에서 실패하면 자료 없이 이유만 돌린다(화면은 있던 자료를 둔다).
pub fn load(data: &dyn EtaData, force: bool) -> Loaded {
    let cached = if force { None } else { data.cached() };
    if let Some(s) = &cached
        && core::is_fresh(s.collect_date.as_deref(), &data.today())
    {
        return Loaded {
            snapshot: cached,
            error: None,
        };
    }
    match data
        .download()
        .and_then(|text| store::parse(&text).map(|s| (text, s)))
    {
        Ok((text, snapshot)) => {
            // 저장하지 못해도 받은 자료는 보인다(다음에 다시 받는다).
            let _ = data.save(&text);
            Loaded {
                snapshot: Some(snapshot),
                error: None,
            }
        }
        Err(e) => Loaded {
            snapshot: cached,
            error: Some(e),
        },
    }
}

/// 실제 받기(WinHTTP)와 데이터 폴더 파일
pub struct WebData {
    cache: Option<CacheFile>,
    web: Arc<dyn crate::web::Web>,
}

impl WebData {
    pub fn new(data_dir: Option<&Path>, web: Arc<dyn crate::web::Web>) -> Self {
        Self {
            cache: data_dir.map(CacheFile::new),
            web,
        }
    }
}

impl EtaData for WebData {
    fn today(&self) -> String {
        today()
    }
    fn cached(&self) -> Option<Snapshot> {
        self.cache.as_ref()?.load()
    }
    fn download(&self) -> Result<String, String> {
        let res = self.web.get(core::DATA_URL, &core::DATA_HEADERS)?;
        if !res.ok() {
            return Err(format!("HTTP error! status: {}", res.status));
        }
        String::from_utf8(res.body).map_err(|e| format!("랭킹 자료 글이 잘못됐습니다: {e}"))
    }
    fn save(&self, text: &str) -> Result<(), String> {
        match &self.cache {
            Some(c) => c.save(text),
            None => Ok(()),
        }
    }
}

#[cfg(windows)]
fn today() -> String {
    tw_core::local_time::to_local(&tw_win32::SystemLocalOffset, crate::recording::now_ms())
        .date_key()
}

#[cfg(not(windows))]
fn today() -> String {
    tw_core::local_time::to_local(
        &tw_core::local_time::FixedOffset::KST,
        crate::recording::now_ms(),
    )
    .date_key()
}

/// 랭킹 자료 받기·저장 (없으면 저장하지 않는 [`WebData`])
pub struct EtaDataHandle(pub Arc<dyn EtaData>);

impl Global for EtaDataHandle {}

/// 데이터 폴더에 저장하는 실제 받기를 쓴다.
pub fn init(data_dir: &Path, cx: &mut App) {
    let web = crate::web::web(cx);
    cx.set_global(EtaDataHandle(Arc::new(WebData::new(Some(data_dir), web))));
}

pub(crate) fn data(cx: &App) -> Arc<dyn EtaData> {
    cx.try_global::<EtaDataHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Arc::new(WebData::new(None, crate::web::web(cx))))
}

pub const CACHE_DONE: &str = "채팅에 사용하는 에타 배지 데이터를 갱신했습니다.";
pub const CACHE_FAILED: &str = "에타 배지 데이터를 갱신하지 못했습니다.";

pub struct EtaRankingView {
    pub board: Board,
    pub search: Entity<InputState>,
    /// 링크를 열지 못한 이유
    pub message: Option<SharedString>,
    /// 채팅 에타 배지 자료를 받는 중
    pub cache_busy: bool,
    /// 채팅 에타 배지 자료 갱신 결과 (성공이면 `false`)
    pub cache_result: Option<(&'static str, bool)>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EtaRankingView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`: 열린 목록·창 안 물음을 먼저 닫고, 없으면 창을 닫는다
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("캐릭터명 검색..."));
        let subscriptions = vec![cx.subscribe_in(
            &search,
            window,
            |this, state, e: &InputEvent, window, cx| match e {
                InputEvent::Change => this.board.input = state.read(cx).value().to_string(),
                InputEvent::PressEnter { .. } => this.search(window, cx),
                _ => {}
            },
        )];
        let mut view = Self {
            board: Board::default(),
            search,
            message: None,
            cache_busy: false,
            cache_result: None,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        view.search.update(cx, |s, cx| s.focus(window, cx));
        if view.board.begin_load() {
            view.run(false, window, cx);
        }
        view
    }

    /// 검색 칸을 비우고 최상위 목록으로 돌아간 뒤 새로 받는다. 받는 중이면 무시한다.
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.refresh() {
            self.clear_input(window, cx);
            self.run(true, window, cx);
        }
    }

    /// 채팅에 쓰는 에타 배지 자료를 새로 받는다 (기존 `refreshEtaCache`).
    pub fn refresh_cache(&mut self, cx: &mut Context<Self>) {
        if self.cache_busy {
            return;
        }
        let this = cx.entity().downgrade();
        let started = crate::eta_levels::load_then(true, cx, move |ok, cx| {
            let _ = this.update(cx, |v, cx| {
                v.cache_busy = false;
                v.cache_result = Some(if ok {
                    (CACHE_DONE, false)
                } else {
                    (CACHE_FAILED, true)
                });
                cx.notify();
            });
        });
        if started {
            self.cache_busy = true;
            self.cache_result = None;
        } else {
            self.cache_result = Some((CACHE_FAILED, true));
        }
        cx.notify();
    }

    /// 검색 칸 글로 찾는다.
    pub fn search(&mut self, _window: &mut Window, cx: &mut Context<Self>) {
        self.board.search();
        cx.notify();
    }

    /// 서버를 바꾼다 (같은 서버면 무시).
    pub fn choose_server(&mut self, server: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.set_server(server) {
            self.clear_input(window, cx);
            cx.notify();
        }
    }

    pub fn open_link(&mut self, url: &str, cx: &mut Context<Self>) {
        self.message = open_link(url, cx)
            .err()
            .map(|e| format!("링크를 열지 못했습니다. {e}").into());
        cx.notify();
    }

    fn clear_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.search.update(cx, |s, cx| s.set_value("", window, cx));
    }

    /// 뒤 스레드에서 자료를 마련하고 보인다.
    fn run(&mut self, force: bool, window: &Window, cx: &mut Context<Self>) {
        cx.notify();
        let data = data(cx);
        let job = cx.background_spawn(async move { load(data.as_ref(), force) });
        cx.spawn_in(window, async move |this, cx| {
            let loaded = job.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.board.finish_load(loaded);
                // 기존 `finally { input.focus() }`: 조회가 끝나면 검색 칸으로 돌아간다.
                this.search.update(cx, |s, cx| s.focus(window, cx));
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for EtaRankingView {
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

impl EtaRankingView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        let size = window.viewport_size();
        // 기존 `@media (max-width: 600px), (max-height: 640px)`
        let compact = f32::from(size.width) <= 600. || f32::from(size.height) <= 640.;
        view::render(self, compact, cx)
    }
}
