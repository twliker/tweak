//! 거래 게시판 감시 실행 (규칙은 [`tw_core::trade`], 요청은 [`crate::board_fetch`]).
//!
//! - 앱이 켜지면 바로 한 번, 그 뒤 5분(+연속 실패 늦춤)마다 키워드를 하나씩(사이에 쉬며) 검색한다.
//!   키워드가 없거나 알림이 꺼져 있으면 요청하지 않는다. 검색은 한 번에 하나만 돈다.
//! - 검색 중에 서버·키워드·알림이 바뀌면 그 회차 결과는 버린다(기존과 같음).
//! - 새 글이 있거나 처음 기준을 잡았으면 목록을 다시 받는다(창이 열려 있을 때만 보인다). 창의 새로고침은 검색을 마친 뒤 목록을 한 번 받는다.
//! - 목록 응답은 요청할 때의 서버와 가장 늦게 시작한 요청일 때만 쓴다. 서버를 바꾸면 목록·기준·검색 상태를 비운다.
//!   기준 번호는 게시판마다 다르므로, 프로필 전환·Google 동기화로 서버가 바뀌었을 때도 검색·목록 요청 전에 비운다
//!   ([`follow_server`]). 검색 중에 비웠으면 같은 서버로 되돌아와도 그 회차 결과를 버린다.
//! - 연결 상태는 알림 검색의 성공 여부를 따른다.

use std::time::Duration;

use gpui_kit::{App, AppContext as _, AsyncApp, Entity, Global, Task};
use serde_json::Value;
use tw_core::trade::{
    self, HEADERS, LAST_SEEN_KEY, STATE_KEY, SearchState, TradePost, TradeSettings,
};
use tw_core::web_monitor;

use crate::board_fetch::{get_text, pause};
use crate::device_settings::DeviceSettings;

pub struct TradeBoard {
    /// 창에 보일 최신 글
    pub posts: Vec<TradePost>,
    pub connected: bool,
    pub errors: u32,
    pub searching: bool,
    pub loading: bool,
    /// 창이 닫혀 있는 동안 새 글을 알렸나 (런처 칩의 빨간 점, 기존 `trade-new-activity`)
    pub unseen: bool,
    /// 공용 기준 번호
    pub last_seen: i64,
    /// 키워드별 검색 상태 (처음엔 이 PC 설정에서)
    pub state: Option<SearchState>,
    /// 목록 요청 차례 (서버를 바꾸거나 새로 요청하면 올린다)
    list_request: u64,
    /// 서버를 바꿔 기준을 비운 횟수
    revision: u64,
}

pub struct TradeBoardHandle(pub Entity<TradeBoard>);
impl Global for TradeBoardHandle {}

impl TradeBoard {
    pub fn try_global(cx: &App) -> Option<Entity<TradeBoard>> {
        cx.try_global::<TradeBoardHandle>().map(|h| h.0.clone())
    }
}

/// 저장된 기준을 읽어 감시판을 만든다. `run`이면 확인 고리를 돌린다(테스트는 끈다).
pub fn init(run: bool, cx: &mut App) {
    let device = DeviceSettings::values(cx);
    let board = cx.new(|_| TradeBoard {
        posts: Vec::new(),
        connected: true,
        errors: 0,
        searching: false,
        loading: false,
        unseen: false,
        last_seen: device
            .get(LAST_SEEN_KEY)
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0),
        state: device.get(STATE_KEY).and_then(SearchState::from_value),
        list_request: 0,
        revision: 0,
    });
    cx.set_global(TradeBoardHandle(board));
    if run {
        cx.spawn(async move |cx| {
            loop {
                let s = cx.update(settings);
                if s.notify && !s.keywords.is_empty() {
                    let changed = search(cx).await;
                    if changed {
                        refresh_list(cx, true).await;
                    }
                }
                let errors =
                    cx.update(|cx| TradeBoard::try_global(cx).map_or(0, |b| b.read(cx).errors));
                let wait = web_monitor::CHECK_INTERVAL_MS + web_monitor::backoff_ms(errors);
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
            }
        })
        .detach();
    }
}

/// 지금 프로필의 거래 설정 (프로필이 없으면 기본: 하이아칸, 키워드 없음)
pub fn settings(cx: &mut App) -> TradeSettings {
    match crate::settings_source::source(cx).map(|s| s.current(cx)) {
        Some(Ok(Some(p))) => TradeSettings::from_values(&p.values),
        _ => TradeSettings::from_values(&Default::default()),
    }
}

fn window_open(cx: &App) -> bool {
    cx.try_global::<crate::window_registry::WindowRegistry>()
        .is_some_and(|r| r.is_open(crate::features::trade::ID))
}

fn save(key: &str, value: Value, cx: &mut App) {
    if let Err(e) = DeviceSettings::set(cx, key, Some(value)) {
        eprintln!("[TRADE] 설정 저장 실패: {e}");
    }
}

/// 키워드 검색 한 회차 (기존 `performKeywordSearch`). 목록을 다시 받을 만한지 돌려준다.
async fn search(cx: &mut AsyncApp) -> bool {
    let Some(board) = cx.update(|cx| TradeBoard::try_global(cx)) else {
        return false;
    };
    cx.update(follow_server);
    let start = cx.update(settings);
    if start.keywords.is_empty() {
        return false;
    }
    let busy = cx.update(|cx| {
        board.update(cx, |b, cx| {
            let busy = b.searching;
            b.searching = true;
            cx.notify();
            busy
        })
    });
    if busy {
        return false;
    }
    let (state, last_seen, revision) = cx.update(|cx| {
        let b = board.read(cx);
        (
            SearchState::create(
                b.state.as_ref(),
                &start.server,
                &start.keywords,
                b.last_seen,
            ),
            b.last_seen,
            b.revision,
        )
    });
    let mut results = Vec::new();
    for keyword in &start.keywords {
        pause(cx).await;
        let url = trade::search_url(start.fldid(), keyword);
        let result = get_text(cx, url, &HEADERS)
            .await
            .map(|html| trade::parse_post_list(&html, start.fldid(), true));
        if let Err(e) = &result {
            eprintln!("[TRADE] '{keyword}' 검색 실패: {e}");
        }
        results.push((keyword.clone(), result));
    }
    cx.update(|cx| {
        let now = settings(cx);
        let stale = now.server != start.server
            || now.keywords != start.keywords
            || !now.notify
            || board.read(cx).revision != revision;
        let out = (!stale).then(|| trade::run_cycle(&state, last_seen, &results));
        board.update(cx, |b, cx| {
            b.searching = false;
            let ok = out.as_ref().is_some_and(|o| o.success);
            if ok {
                b.errors = 0;
            } else {
                b.errors += 1;
            }
            b.connected = ok;
            cx.notify();
        });
        let Some(out) = out else {
            return false;
        };
        // 저장된 값과 다를 때만 쓴다 (기존 `performKeywordSearch`).
        let stored = DeviceSettings::values(cx);
        let next_state = out.state.to_value();
        board.update(cx, |b, _| {
            b.last_seen = out.last_seen;
            b.state = Some(out.state.clone());
        });
        if stored.get(LAST_SEEN_KEY).and_then(Value::as_i64) != Some(out.last_seen)
            || stored.get(STATE_KEY) != Some(&next_state)
        {
            save(LAST_SEEN_KEY, Value::from(out.last_seen), cx);
            save(STATE_KEY, next_state, cx);
        }
        if !out.notices.is_empty() && !window_open(cx) {
            board.update(cx, |b, cx| {
                b.unseen = true;
                cx.notify();
            });
        }
        for n in &out.notices {
            crate::notify::show_link(&n.title, &n.body, n.url.as_deref(), cx);
        }
        out.list_changed
    })
}

/// 최신 글 목록 (기존 `refreshPostList`). `only_when_open`이면 창이 열려 있을 때만 바꾼다.
async fn refresh_list(cx: &mut AsyncApp, only_when_open: bool) {
    let Some(board) = cx.update(|cx| TradeBoard::try_global(cx)) else {
        return;
    };
    cx.update(follow_server);
    let server = cx.update(settings).server;
    let request = cx.update(|cx| {
        board.update(cx, |b, cx| {
            b.list_request += 1;
            b.loading = true;
            cx.notify();
            b.list_request
        })
    });
    let result = get_text(cx, trade::list_url(&server), &HEADERS).await;
    cx.update(|cx| {
        let current = settings(cx).server == server;
        let show = !only_when_open || window_open(cx);
        board.update(cx, |b, cx| {
            if b.list_request != request {
                return;
            }
            b.loading = false;
            match result {
                Ok(html) if current && show => {
                    b.posts = trade::parse_post_list(&html, &server, false)
                }
                Ok(_) => {}
                Err(e) => eprintln!("[TRADE] UI 목록 체크 실패: {e}"),
            }
            cx.notify();
        });
    });
}

/// 창의 새로고침 (기존 `forceCheck`): 켜져 있고 키워드가 있으면 검색을 마친 뒤 목록을 한 번 받는다.
pub fn force_check(cx: &mut App) -> Task<()> {
    cx.spawn(async move |cx| {
        let s = cx.update(settings);
        if s.notify && !s.keywords.is_empty() {
            search(cx).await;
        }
        refresh_list(cx, false).await;
    })
}

/// 서버를 바꾼 뒤 (기존 `setServer`): 목록·기준·검색 상태를 비우고 새 서버 목록을 받는다.
pub fn server_changed(cx: &mut App) -> Task<()> {
    let s = settings(cx);
    reset(&s, cx);
    cx.spawn(async move |cx| refresh_list(cx, true).await)
}

/// 다른 곳(프로필 전환·Google 동기화)에서 서버가 바뀌었으면 [`server_changed`]처럼 비우고 새 목록을 받는다.
/// 지금 기준이 어느 서버 것인지는 검색 상태가 안다. 프로필을 고르기 전에는 그대로 둔다.
pub fn follow_server(cx: &mut App) {
    if !matches!(
        crate::settings_source::source(cx).map(|s| s.current(cx)),
        Some(Ok(Some(_)))
    ) {
        return;
    }
    let s = settings(cx);
    let Some(board) = TradeBoard::try_global(cx) else {
        return;
    };
    let known = board.read(cx).state.as_ref().map(|st| st.server.clone());
    match known {
        Some(server) if server != s.server => {
            reset(&s, cx);
            cx.spawn(async move |cx| refresh_list(cx, true).await)
                .detach();
        }
        Some(_) => {}
        // 저장된 상태가 없으면 지금 서버의 기준으로 본다.
        None => board.update(cx, |b, _| {
            b.state = Some(SearchState::create(
                None,
                &s.server,
                &s.keywords,
                b.last_seen,
            ))
        }),
    }
}

/// 목록·기준·검색 상태를 비운다.
fn reset(s: &TradeSettings, cx: &mut App) {
    if let Some(board) = TradeBoard::try_global(cx) {
        let state = SearchState::create(None, &s.server, &s.keywords, 0);
        board.update(cx, |b, cx| {
            b.posts.clear();
            b.last_seen = 0;
            b.state = Some(state.clone());
            b.list_request += 1;
            b.revision += 1;
            cx.notify();
        });
        save(LAST_SEEN_KEY, Value::from(0), cx);
        save(STATE_KEY, state.to_value(), cx);
    }
}

/// 창을 열면 새 활동 점을 지운다.
pub fn clear_unseen(cx: &mut App) {
    if let Some(board) = TradeBoard::try_global(cx) {
        board.update(cx, |b, cx| {
            b.unseen = false;
            cx.notify();
        });
    }
}
