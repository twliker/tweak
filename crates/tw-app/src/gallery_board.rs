//! 갤러리 감시 실행 (규칙은 [`tw_core::gallery`], 요청은 [`crate::web`]).
//!
//! - 앱이 켜지면 바로 한 번, 그 뒤 5분(+연속 실패 늦춤)마다 확인한다. 프로필의 갤러리 알림이 꺼져 있으면 요청하지 않는다.
//! - 한 번 확인: 목록 → (쉬기) → 감시 글 댓글 수(글마다 쉬기). 목록을 받지 못하면 연결 끊김으로 표시하고 댓글은 건너뛴다.
//!   확인이 겹치지 않게 한 번에 하나만 돈다. 창의 새로고침은 알림이 꺼져 있어도 확인한다(알림은 켜져 있을 때만 띄운다).
//! - 새 글·새 댓글이 생겼는데 갤러리 창이 닫혀 있으면 실행 창 "갤러리 모니터" 메뉴에 빨간 점을 띄우고, 창을 열면 지운다.
//! - 기준 번호·감시 글은 바뀔 때마다 이 PC 설정에 저장한다.

use std::time::Duration;

use gpui_kit::{App, AppContext as _, AsyncApp, Entity, Global, Task};
use serde_json::Value;
use tw_core::gallery::{
    self, COMMENT_URL, LAST_SEEN_KEY, LIST_LIMIT, LIST_URL, Monitor, Notice, PAGE_HEADERS, Post,
    WATCHED_KEY, Watched,
};
use tw_core::web_monitor;

use crate::device_settings::DeviceSettings;

pub struct GalleryBoard {
    pub monitor: Monitor,
    /// 창에 보일 최신 글
    pub posts: Vec<Post>,
    pub connected: bool,
    /// 연속 실패 횟수
    pub errors: u32,
    /// 메뉴의 새 활동 표시
    pub unseen: bool,
    pub checking: bool,
}

pub struct GalleryBoardHandle(pub Entity<GalleryBoard>);
impl Global for GalleryBoardHandle {}

/// 요청 사이 쉬는 시간 (테스트는 0)
pub struct GalleryPace(pub u64, pub u64);
impl Global for GalleryPace {}

impl GalleryBoard {
    pub fn try_global(cx: &App) -> Option<Entity<GalleryBoard>> {
        cx.try_global::<GalleryBoardHandle>().map(|h| h.0.clone())
    }
}

/// 저장된 기준을 읽어 감시판을 만든다. `run`이면 확인 고리를 돌린다(테스트는 끈다).
pub fn init(run: bool, cx: &mut App) {
    let monitor = Monitor::from_values(&DeviceSettings::values(cx));
    let board = cx.new(|_| GalleryBoard {
        monitor,
        posts: Vec::new(),
        connected: true,
        errors: 0,
        unseen: false,
        checking: false,
    });
    cx.set_global(GalleryBoardHandle(board));
    if run {
        cx.spawn(async move |cx| {
            loop {
                if cx.update(settings).0 {
                    run_check(cx).await;
                }
                let errors =
                    cx.update(|cx| GalleryBoard::try_global(cx).map_or(0, |b| b.read(cx).errors));
                let wait = web_monitor::CHECK_INTERVAL_MS + web_monitor::backoff_ms(errors);
                cx.background_executor()
                    .timer(Duration::from_millis(wait))
                    .await;
            }
        })
        .detach();
    }
}

/// 지금 프로필의 갤러리 알림 켜기와 키워드 (프로필이 없으면 꺼짐)
pub fn settings(cx: &mut App) -> (bool, Vec<String>) {
    match crate::settings_source::source(cx).map(|s| s.current(cx)) {
        Some(Ok(Some(p))) => gallery::settings_from(&p.values),
        _ => (false, Vec::new()),
    }
}

/// 지금 확인한다 (창의 새로고침).
pub fn check(cx: &mut App) -> Task<()> {
    cx.spawn(async move |cx| run_check(cx).await)
}

async fn pause(cx: &AsyncApp) {
    let (min, max) = cx.update(|cx| {
        cx.try_global::<GalleryPace>().map_or(
            (web_monitor::MIN_DELAY_MS, web_monitor::MAX_DELAY_MS),
            |p| (p.0, p.1),
        )
    });
    let ms = web_monitor::delay_ms(min, max, crate::recording::now_ms() as u64);
    if ms > 0 {
        cx.background_executor()
            .timer(Duration::from_millis(ms))
            .await;
    }
}

async fn get(cx: &AsyncApp, url: String) -> Result<String, String> {
    let web = cx.update(|cx| crate::web::web(cx));
    cx.background_spawn(async move {
        let res = web.get(&url, &PAGE_HEADERS)?;
        if res.status != 200 {
            return Err(format!("HTTP {}", res.status));
        }
        Ok(String::from_utf8_lossy(&res.body).into_owned())
    })
    .await
}

async fn comment_count(cx: &AsyncApp, no: i64, esno: String) -> Result<i64, String> {
    let web = cx.update(|cx| crate::web::web(cx));
    cx.background_spawn(async move {
        let headers = gallery::comment_headers(no);
        let headers: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
        let res = web.post(
            COMMENT_URL,
            &headers,
            gallery::comment_body(no, &esno).as_bytes(),
        )?;
        if res.status != 200 {
            return Err(format!("HTTP {}", res.status));
        }
        gallery::parse_comment_count(&String::from_utf8_lossy(&res.body))
    })
    .await
}

fn save(key: &str, value: Value, cx: &mut App) {
    if let Err(e) = DeviceSettings::set(cx, key, Some(value)) {
        eprintln!("[GALLERY] 설정 저장 실패: {e}");
    }
}

fn save_watched(cx: &mut App) {
    if let Some(board) = GalleryBoard::try_global(cx) {
        let value = board.read(cx).monitor.watched_value();
        save(WATCHED_KEY, value, cx);
    }
}

/// 새 활동: 창이 닫혀 있으면 메뉴에 점을 띄운다.
fn mark_unseen(cx: &mut App) {
    let open = cx
        .try_global::<crate::window_registry::WindowRegistry>()
        .is_some_and(|r| r.is_open(crate::features::gallery::ID));
    if !open && let Some(board) = GalleryBoard::try_global(cx) {
        board.update(cx, |b, cx| {
            b.unseen = true;
            cx.notify();
        });
    }
}

fn announce(notices: &[Notice], cx: &mut App) {
    if settings(cx).0 {
        for n in notices {
            crate::notify::show(&n.title, &n.body, cx);
        }
    }
}

async fn run_check(cx: &mut AsyncApp) {
    let Some(board) = cx.update(|cx| GalleryBoard::try_global(cx)) else {
        return;
    };
    let busy = cx.update(|cx| {
        board.update(cx, |b, cx| {
            let busy = b.checking;
            b.checking = true;
            cx.notify();
            busy
        })
    });
    if busy {
        return;
    }
    let list = get(cx, LIST_URL.into()).await;
    let ok = list.is_ok();
    match list {
        Ok(html) => cx.update(|cx| {
            let keywords = settings(cx).1;
            let out = board.update(cx, |b, cx| {
                let (posts, out) = b.monitor.on_list(&html, &keywords);
                if !posts.is_empty() {
                    b.posts = posts.into_iter().take(LIST_LIMIT).collect();
                }
                cx.notify();
                out
            });
            if out.last_seen_changed {
                let last = board.read(cx).monitor.last_seen;
                save(LAST_SEEN_KEY, Value::from(last), cx);
            }
            if out.new_posts > 0 {
                mark_unseen(cx);
            }
            announce(&out.notices, cx);
        }),
        Err(e) => eprintln!("[GALLERY] 목록 체크 실패: {e}"),
    }
    if ok {
        pause(cx).await;
        let checks = cx.update(|cx| board.update(cx, |b, _| b.monitor.next_comment_checks()));
        for no in checks {
            pause(cx).await;
            let Some(esno) = cx.update(|cx| board.read(cx).monitor.esno.clone()) else {
                break;
            };
            match comment_count(cx, no, esno).await {
                Ok(count) => cx.update(|cx| {
                    let notice = board.update(cx, |b, cx| {
                        cx.notify();
                        b.monitor.on_comment_count(no, count)
                    });
                    if let Some(n) = notice {
                        mark_unseen(cx);
                        announce(&[n], cx);
                    }
                }),
                Err(e) => eprintln!("[GALLERY] 댓글 체크 실패 #{no}: {e}"),
            }
        }
        cx.update(save_watched);
    }
    cx.update(|cx| {
        board.update(cx, |b, cx| {
            if ok {
                b.errors = 0;
            } else {
                b.errors += 1;
            }
            b.connected = ok;
            b.checking = false;
            cx.notify();
        })
    });
}

/// 글을 감시에 더한다 (기존 `addWatch`). 정보를 받지 못해도 `#번호`로 더한다.
pub fn add_watch(no: i64, cx: &mut App) -> Task<()> {
    cx.spawn(async move |cx| {
        let Some(board) = cx.update(|cx| GalleryBoard::try_global(cx)) else {
            return;
        };
        if cx.update(|cx| board.read(cx).monitor.watched.contains_key(&no)) {
            return;
        }
        let mut watched = Watched {
            title: format!("#{no}"),
            comment_count: -1,
            added_at: crate::recording::now_ms(),
        };
        match get(cx, gallery::view_url(no)).await {
            Ok(html) => {
                watched.title = gallery::view_title(&html, no);
                let esno = gallery::extract_esno(&html)
                    .or_else(|| cx.update(|cx| board.read(cx).monitor.esno.clone()));
                if let Some(esno) = esno {
                    cx.update(|cx| board.update(cx, |b, _| b.monitor.esno = Some(esno.clone())));
                    pause(cx).await;
                    match comment_count(cx, no, esno).await {
                        Ok(c) => watched.comment_count = c,
                        Err(e) => eprintln!("[GALLERY] 감시 추가 댓글 수 실패 #{no}: {e}"),
                    }
                } else {
                    watched.comment_count = 0;
                }
            }
            Err(e) => eprintln!("[GALLERY] 감시 추가 실패 #{no}: {e}"),
        }
        cx.update(|cx| {
            board.update(cx, |b, cx| {
                b.monitor.watched.insert(no, watched);
                cx.notify();
            });
            save_watched(cx);
        });
    })
}

pub fn remove_watch(no: i64, cx: &mut App) {
    if let Some(board) = GalleryBoard::try_global(cx) {
        board.update(cx, |b, cx| {
            b.monitor.watched.remove(&no);
            cx.notify();
        });
        save_watched(cx);
    }
}

/// 알림을 다시 켰을 때 기준을 다시 잡는다.
pub fn reset_baseline(cx: &mut App) {
    if let Some(board) = GalleryBoard::try_global(cx) {
        board.update(cx, |b, cx| {
            b.monitor.reset_baseline();
            cx.notify();
        });
        save(LAST_SEEN_KEY, Value::from(0), cx);
        save_watched(cx);
    }
}

/// 창을 열면 새 활동 표시를 지운다.
pub fn clear_unseen(cx: &mut App) {
    if let Some(board) = GalleryBoard::try_global(cx) {
        board.update(cx, |b, cx| {
            if b.unseen {
                b.unseen = false;
                cx.notify();
            }
        });
    }
}
