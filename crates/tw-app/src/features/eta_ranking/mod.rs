//! 에타 랭킹 조회 창 (기존 `eta-ranking.html`과 `getEtaRanking` IPC, 규칙은 [`tw_core::tools::eta_ranking`]).
//!
//! 기능 계약
//! - 창을 열면 지금 서버(처음 하이아칸)의 최상위 랭킹을 바로 조회한다.
//! - 머리: 트로피, "에타 랭킹 조회", 갱신 시각(조회 중… / 받은 시각 / 갱신 시각 정보 없음 / 조회 실패), 새로고침, 닫기.
//!   새로고침은 검색 칸을 비우고 최상위 랭킹을 다시 조회한다.
//! - 서버 고르기(하이아칸·네냐플)는 고르는 즉시 최상위 랭킹을 조회한다.
//! - 검색 칸에서 Enter나 검색 단추를 누르면 앞뒤 공백을 뺀 캐릭터명으로 검색한다(빈 칸이면 최상위 랭킹).
//! - 조회 중에는 서버·검색 칸·검색 단추를 막고 목록 자리에 "데이터 조회 중…"을 보인다. 끝나면 검색 칸에 다시 입력한다.
//! - 결과: 1~3등은 금·은·동 색, 닉네임·캐릭터, "Lv." 레벨, 정수. 비면 "검색 결과가 없습니다.", 실패면 안내 글.
//! - 사기 거래 주의 글의 링크 두 개는 브라우저로 연다.
//! - 늦게 온 앞 조회 결과는 버린다(마지막 조회만 보인다). Esc는 창을 닫는다.
//! - 받기는 [`RankingSource`]로 바꿀 수 있다(테스트는 가짜, 실제는 [`WebSource`] = WinHTTP).
//! - 기존의 "채팅 에타 배지 데이터 갱신" 단추는 TWeak에 채팅 에타 배지가 없어 두지 않는다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use tw_core::tools::eta_ranking::{self as core, Board, Outcome, Params};

use crate::feature::{Feature, FeatureId};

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
            titlebar: Some(TitlebarOptions {
                title: Some("에타 랭킹 조회".into()),
                ..Default::default()
            }),
            window_min_size: Some(size(px(520.), px(560.))),
            ..Default::default()
        };
        let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| EtaRankingView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 랭킹 받는 길. 뒤 스레드에서 부른다.
pub trait RankingSource: Send + Sync {
    fn fetch(&self, params: &Params) -> Outcome;
}

/// 넥슨 에타 랭킹 페이지를 받아 읽는다 (기존 `net.fetch` + `parseEtaRankingHtml`).
pub struct WebSource;

impl RankingSource for WebSource {
    fn fetch(&self, params: &Params) -> Outcome {
        if !core::valid(params) {
            return Ok(None);
        }
        get(&core::url(params))
    }
}

#[cfg(windows)]
fn get(url: &str) -> Outcome {
    let res = tw_win32::http_get(url, &core::HEADERS)?;
    if !(200..300).contains(&res.status) {
        return Err(core::status_error(res.status, &res.status_text));
    }
    Ok(Some(core::parse(&String::from_utf8_lossy(&res.body))))
}

#[cfg(not(windows))]
fn get(_: &str) -> Outcome {
    Err("이 운영체제에서는 받을 수 없습니다".into())
}

/// 랭킹 받는 길 (없으면 [`WebSource`])
pub struct RankingSourceHandle(pub Arc<dyn RankingSource>);

impl Global for RankingSourceHandle {}

fn source(cx: &App) -> Arc<dyn RankingSource> {
    cx.try_global::<RankingSourceHandle>()
        .map(|h| h.0.clone())
        .unwrap_or_else(|| Arc::new(WebSource))
}

/// 링크 열기
pub type OpenLink = Rc<dyn Fn(&str) -> Result<(), String>>;

/// 링크를 여는 길 (없으면 기본 브라우저)
pub struct LinkOpenerHandle(pub OpenLink);

impl Global for LinkOpenerHandle {}

fn open_link(url: &str, cx: &App) -> Result<(), String> {
    match cx.try_global::<LinkOpenerHandle>() {
        Some(h) => (h.0)(url),
        None => system_open(url),
    }
}

#[cfg(windows)]
fn system_open(url: &str) -> Result<(), String> {
    tw_win32::open_url(url)
}

#[cfg(not(windows))]
fn system_open(_: &str) -> Result<(), String> {
    Err("이 운영체제에서는 열 수 없습니다".into())
}

pub struct EtaRankingView {
    pub board: Board,
    pub search: Entity<InputState>,
    /// 링크를 열지 못한 이유
    pub message: Option<SharedString>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl EtaRankingView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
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
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        view.search.update(cx, |s, cx| s.focus(window, cx));
        view.refresh(window, cx);
        view
    }

    /// 검색 칸을 비우고 최상위 랭킹을 조회한다 (새로고침·창 열기).
    pub fn refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let request = self.board.begin(false);
        self.clear_input(window, cx);
        self.run(request, window, cx);
    }

    /// 검색 칸 글로 조회한다. 조회 중이면 무시한다(기존은 칸과 단추가 막힌다).
    pub fn search(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.loading {
            return;
        }
        let request = self.board.begin(true);
        self.run(request, window, cx);
    }

    /// 서버를 바꾼다. 조회 중이거나 이미 고른 서버면 무시한다.
    pub fn choose_server(&mut self, server: u32, window: &mut Window, cx: &mut Context<Self>) {
        if self.board.loading || self.board.server == server {
            return;
        }
        let request = self.board.set_server(server);
        self.clear_input(window, cx);
        self.run(request, window, cx);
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

    /// 뒤 스레드에서 받고, 마지막 조회면 보인다.
    fn run(&mut self, (request, params): (u64, Params), window: &Window, cx: &mut Context<Self>) {
        cx.notify();
        let source = source(cx);
        let job = cx.background_spawn(async move { source.fetch(&params) });
        cx.spawn_in(window, async move |this, cx| {
            let outcome = job.await;
            let _ = this.update_in(cx, |this, window, cx| {
                if this.board.finish(request, outcome) {
                    this.search.update(cx, |s, cx| s.focus(window, cx));
                    cx.notify();
                }
            });
        })
        .detach();
    }
}

impl Render for EtaRankingView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, cx)
    }
}
