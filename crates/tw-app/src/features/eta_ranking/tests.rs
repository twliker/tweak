//! 에타 랭킹 창 UI 테스트 (가짜 자료 받기·저장, 가짜 링크 열기).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, SharedString, TestAppContext};
use tw_core::tools::eta_ranking::{self as core, Entry, List, Snapshot};

use super::{EtaData, EtaDataHandle, EtaRankingView, WebData, load};
use crate::feature::{Feature as _, FeatureRegistry};
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::links::LinkOpenerHandle;

const TODAY: &str = "2026-12-08";

fn json(date: &str, rows: &[(u32, i64, &str, u32, u32)]) -> String {
    let rows: Vec<String> = rows
        .iter()
        .map(|(s, c, n, l, e)| {
            format!(
                r#"{{"ServerCode":{s},"CharacterCode":{c},"UserId":"{n}","Level":{l},"Essence":{e}}}"#
            )
        })
        .collect();
    format!(
        r#"{{"CollectDate":"{date}","Rankings":[{}]}}"#,
        rows.join(",")
    )
}

fn fresh_json() -> String {
    json(
        "2026-12-08 08:17:18",
        &[
            (7, 18, "9범", 100, 46058),
            (7, 1, "백원만", 100, 12221),
            (7, 0, "트윅트윅", 95, 10),
            (7, 0, "트윅", 90, 500),
            (16, 4, "할리퀸", 100, 2218),
        ],
    )
}

fn old_json() -> String {
    json("2026-12-07 08:18:34", &[(7, 2, "어제", 50, 1)])
}

/// 정해 둔 받기 결과를 차례로 돌리고(다 쓰면 실패), 저장한 글을 기억한다.
#[derive(Default)]
struct Fake {
    stored: Mutex<Option<String>>,
    downloads: Mutex<Vec<Result<String, String>>>,
    calls: Mutex<usize>,
    save_fails: bool,
}

impl EtaData for Fake {
    fn today(&self) -> String {
        TODAY.into()
    }
    fn cached(&self) -> Option<Snapshot> {
        let text = self.stored.lock().unwrap().clone()?;
        tw_store::eta_ranking::parse(&text).ok()
    }
    fn download(&self) -> Result<String, String> {
        *self.calls.lock().unwrap() += 1;
        let mut queue = self.downloads.lock().unwrap();
        if queue.is_empty() {
            Err("연결 끊김".into())
        } else {
            queue.remove(0)
        }
    }
    fn save(&self, text: &str) -> Result<(), String> {
        if self.save_fails {
            return Err("디스크 가득".into());
        }
        *self.stored.lock().unwrap() = Some(text.to_string());
        Ok(())
    }
}

fn fake(stored: Option<String>, downloads: Vec<Result<String, String>>) -> Fake {
    Fake {
        stored: Mutex::new(stored),
        downloads: Mutex::new(downloads),
        ..Default::default()
    }
}

fn calls(f: &Fake) -> usize {
    *f.calls.lock().unwrap()
}

// ---------- 자료 마련 ----------

#[test]
fn uses_todays_cache_without_download() {
    let f = fake(Some(fresh_json()), vec![]);
    let loaded = load(&f, false);
    assert!(loaded.error.is_none());
    assert_eq!(loaded.snapshot.unwrap().records.len(), 5);
    assert_eq!(calls(&f), 0);
}

#[test]
fn downloads_when_cache_is_old_and_saves() {
    let f = fake(Some(old_json()), vec![Ok(fresh_json())]);
    let loaded = load(&f, false);
    assert!(loaded.error.is_none());
    assert_eq!(
        loaded.snapshot.unwrap().collect_date.as_deref(),
        Some("2026-12-08 08:17:18")
    );
    assert_eq!(calls(&f), 1);
    assert_eq!(
        f.stored.lock().unwrap().as_deref(),
        Some(fresh_json().as_str())
    );
}

#[test]
fn falls_back_to_old_cache_on_failure() {
    let f = fake(Some(old_json()), vec![Ok("<html>".into())]);
    let loaded = load(&f, false);
    assert_eq!(loaded.snapshot.unwrap().records[0].nickname, "어제");
    assert!(
        loaded
            .error
            .unwrap()
            .contains("랭킹 자료를 읽지 못했습니다")
    );
    // 잘못된 글은 저장하지 않는다
    assert_eq!(
        f.stored.lock().unwrap().as_deref(),
        Some(old_json().as_str())
    );
}

#[test]
fn force_always_downloads() {
    let f = fake(Some(fresh_json()), vec![]);
    let loaded = load(&f, true);
    assert_eq!(calls(&f), 1);
    assert!(loaded.snapshot.is_none());
    assert_eq!(loaded.error.as_deref(), Some("연결 끊김"));
}

#[test]
fn save_failure_still_shows_download() {
    let f = Fake {
        save_fails: true,
        ..fake(None, vec![Ok(fresh_json())])
    };
    let loaded = load(&f, false);
    assert!(loaded.error.is_none());
    assert!(loaded.snapshot.is_some());
}

#[test]
fn web_data_uses_cache_file() {
    let dir = std::env::temp_dir().join(format!("tweak-eta-app-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let web = Arc::new(crate::web::fake::FakeWeb::default());
    web.reply("", 503, "");
    let data = WebData::new(Some(&dir), web.clone());
    assert!(data.cached().is_none());
    data.save(&fresh_json()).unwrap();
    assert_eq!(data.cached().unwrap().records.len(), 5);
    assert_eq!(data.today().len(), 10);
    std::fs::remove_dir_all(&dir).unwrap();
    // 데이터 폴더가 없으면 저장하지 않는다
    let none = WebData::new(None, web.clone());
    none.save("x").unwrap();
    assert!(none.cached().is_none());
    // 받기는 웹 요청 포트로 나간다
    assert_eq!(none.download(), Err("HTTP error! status: 503".into()));
    assert_eq!(web.sent().len(), 1);
    assert_eq!(web.sent()[0].method, "GET");
}

// ---------- 창 ----------

struct Setup {
    fake: Arc<Fake>,
    links: Rc<RefCell<Vec<String>>>,
}

fn setup(cx: &mut TestAppContext, f: Fake, link_fails: bool) -> Setup {
    let fake = Arc::new(f);
    let links = Rc::new(RefCell::new(Vec::new()));
    let data: Arc<dyn EtaData> = fake.clone();
    let seen = links.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(EtaDataHandle(data));
        cx.set_global(LinkOpenerHandle(Rc::new(move |url: &str| {
            seen.borrow_mut().push(url.to_string());
            if link_fails {
                Err("브라우저 없음".into())
            } else {
                Ok(())
            }
        })));
    });
    Setup { fake, links }
}

/// 창을 연다 (자료 마련은 아직 끝나지 않은 상태).
fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<EtaRankingView>) {
    let handle = cx.update(|cx| super::EtaRanking.open(cx)).unwrap();
    let root = handle.downcast::<gpui_kit::base::Root>().unwrap();
    let view = root
        .update(cx, |root, _, _| {
            root.view().clone().downcast::<EtaRankingView>().unwrap()
        })
        .unwrap();
    render(cx, handle);
    (handle, view)
}

fn render(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn click(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.render_frame(cx);
    })
    .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn emit(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    state: &Entity<InputState>,
    text: Option<&str>,
    event: InputEvent,
) {
    let text = text.map(str::to_string);
    cx.update_window(handle, |_, window, cx| {
        state.update(cx, |s, cx| {
            if let Some(t) = text {
                s.set_value(t, window, cx);
            }
            cx.emit(event);
        });
        window.render_frame(cx);
    })
    .unwrap();
}

fn type_into(
    cx: &mut TestAppContext,
    handle: AnyWindowHandle,
    view: &Entity<EtaRankingView>,
    text: &str,
) {
    let state = view.read_with(cx, |v, _| v.search.clone());
    emit(cx, handle, &state, Some(text), InputEvent::Change);
}

fn input_text(cx: &mut TestAppContext, view: &Entity<EtaRankingView>) -> String {
    view.read_with(cx, |v, cx| v.search.read(cx).value().to_string())
}

fn rows(cx: &mut TestAppContext, view: &Entity<EtaRankingView>) -> Vec<(usize, String)> {
    view.read_with(cx, |v, _| match &v.board.list {
        List::Rows(r) => r
            .iter()
            .map(|e: &Entry| (e.rank, e.nickname.clone()))
            .collect(),
        _ => vec![],
    })
}

fn ranked(list: &[(usize, &str)]) -> Vec<(usize, String)> {
    list.iter().map(|(r, n)| (*r, n.to_string())).collect()
}

#[gpui_kit::test]
fn opens_with_top_ranking_of_default_server(cx: &mut TestAppContext) {
    let s = setup(cx, fake(None, vec![Ok(fresh_json())]), false);
    let (handle, view) = open(cx);
    view.read_with(cx, |v, _| {
        assert!(v.board.loading);
        assert_eq!(v.board.update, core::LOADING_UPDATE);
        assert_eq!(v.board.list, List::Loading);
    });
    assert!(visible(cx, handle, "ranking-message"));
    cx.run_until_parked();
    assert_eq!(calls(&s.fake), 1);
    view.read_with(cx, |v, _| {
        assert!(!v.board.loading && !v.board.stale);
        assert_eq!(v.board.update, "기준 2026-12-08 08:17:18");
        assert_eq!(v.board.title, core::TITLE_TOP);
    });
    assert_eq!(
        rows(cx, &view),
        ranked(&[(1, "9범"), (2, "백원만"), (3, "트윅트윅"), (4, "트윅")])
    );
    for i in 0..4 {
        assert!(visible(cx, handle, &format!("rank-row-{i}")));
    }
    assert!(!visible(cx, handle, "ranking-message"));
    assert!(!visible(cx, handle, "stale-note"));
}

#[gpui_kit::test]
fn search_by_button_and_enter(cx: &mut TestAppContext) {
    setup(cx, fake(Some(fresh_json()), vec![]), false);
    let (handle, view) = open(cx);
    cx.run_until_parked();

    type_into(cx, handle, &view, "  트윅 ");
    click(cx, handle, "search-btn");
    view.read_with(cx, |v, _| assert_eq!(v.board.title, core::TITLE_SEARCH));
    assert_eq!(rows(cx, &view), ranked(&[(4, "트윅"), (3, "트윅트윅")]));
    // 검색해도 칸 글은 그대로
    assert_eq!(input_text(cx, &view), "  트윅 ");

    type_into(cx, handle, &view, "없는이름");
    let state = view.read_with(cx, |v, _| v.search.clone());
    emit(
        cx,
        handle,
        &state,
        None,
        InputEvent::PressEnter {
            secondary: false,
            shift: false,
        },
    );
    view.read_with(cx, |v, _| assert_eq!(v.board.list, List::Empty));
    assert!(visible(cx, handle, "ranking-message"));
}

#[gpui_kit::test]
fn server_switch_and_refresh_clear_search(cx: &mut TestAppContext) {
    let s = setup(cx, fake(Some(fresh_json()), vec![Ok(fresh_json())]), false);
    let (handle, view) = open(cx);
    cx.run_until_parked();
    assert_eq!(calls(&s.fake), 0);

    type_into(cx, handle, &view, "트윅");
    click(cx, handle, "search-btn");
    click(cx, handle, "server-16");
    assert_eq!(input_text(cx, &view), "");
    view.read_with(cx, |v, _| {
        assert_eq!(v.board.server, 16);
        assert_eq!(v.board.title, core::TITLE_TOP);
    });
    assert_eq!(rows(cx, &view), ranked(&[(1, "할리퀸")]));

    type_into(cx, handle, &view, "트윅");
    click(cx, handle, "refresh");
    assert_eq!(input_text(cx, &view), "");
    // 받는 동안에도 있던 자료를 보이고, 새로고침은 막는다
    view.read_with(cx, |v, _| assert!(v.board.loading));
    assert_eq!(rows(cx, &view), ranked(&[(1, "할리퀸")]));
    // 받는 동안 다른 곳에 초점이 가 있어도
    cx.update_window(handle.into(), |_, window, cx| {
        let other = view.read(cx).focus.clone();
        window.focus(&other, cx);
    })
    .unwrap();
    click(cx, handle, "refresh");
    cx.run_until_parked();
    assert_eq!(calls(&s.fake), 1);
    view.read_with(cx, |v, _| assert!(!v.board.loading && !v.board.stale));
    // 기존 `finally { input.focus() }`: 조회가 끝나면 검색 칸으로 돌아간다.
    cx.update_window(handle.into(), |_, window, cx| {
        let search = gpui_kit::Focusable::focus_handle(view.read(cx).search.read(cx), cx);
        assert!(search.is_focused(window));
    })
    .unwrap();
}

#[gpui_kit::test]
fn shows_old_cache_when_download_fails(cx: &mut TestAppContext) {
    setup(cx, fake(Some(old_json()), vec![]), false);
    let (handle, view) = open(cx);
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(v.board.stale);
        assert_eq!(v.board.update, "기준 2026-12-07 08:18:34");
    });
    assert_eq!(rows(cx, &view), ranked(&[(1, "어제")]));
    assert!(visible(cx, handle, "stale-note"));
}

#[gpui_kit::test]
fn failure_without_cache_shows_message(cx: &mut TestAppContext) {
    setup(cx, fake(None, vec![]), false);
    let (handle, view) = open(cx);
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.board.update, core::FAILED_UPDATE);
        assert_eq!(v.board.list, List::Failed);
        assert!(!v.board.loading && !v.board.stale);
    });
    assert!(visible(cx, handle, "ranking-message"));
    assert!(!visible(cx, handle, "stale-note"));
}

#[gpui_kit::test]
fn refresh_failure_keeps_rows(cx: &mut TestAppContext) {
    setup(cx, fake(Some(fresh_json()), vec![]), false);
    let (handle, view) = open(cx);
    cx.run_until_parked();
    click(cx, handle, "refresh");
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert!(v.board.stale));
    assert_eq!(rows(cx, &view).len(), 4);
    assert!(visible(cx, handle, "stale-note"));
}

#[gpui_kit::test]
fn safety_links_open_in_browser(cx: &mut TestAppContext) {
    let s = setup(cx, fake(Some(fresh_json()), vec![]), false);
    let (handle, _view) = open(cx);
    cx.run_until_parked();
    click(cx, handle, "safety-link-0");
    click(cx, handle, "safety-link-1");
    assert_eq!(
        *s.links.borrow(),
        vec![core::SAFETY_LINKS[0].1, core::SAFETY_LINKS[1].1]
    );
    assert!(!visible(cx, handle, "link-message"));
}

#[gpui_kit::test]
fn link_failure_shows_message(cx: &mut TestAppContext) {
    setup(cx, fake(Some(fresh_json()), vec![]), true);
    let (handle, view) = open(cx);
    cx.run_until_parked();
    click(cx, handle, "safety-link-1");
    assert!(visible(cx, handle, "link-message"));
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.message.as_deref(),
            Some("링크를 열지 못했습니다. 브라우저 없음")
        );
    });
}

#[gpui_kit::test]
fn escape_and_close_button_close_window(cx: &mut TestAppContext) {
    setup(cx, fake(Some(fresh_json()), vec![]), false);
    let (handle, _) = open(cx);
    cx.run_until_parked();
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| cx.windows().is_empty()));

    let (handle, _) = open(cx);
    cx.run_until_parked();
    click(cx, handle, "close");
    cx.run_until_parked();
    assert!(cx.update(|cx| cx.windows().is_empty()));
}

#[gpui_kit::test]
fn menu_opens_eta_ranking(cx: &mut TestAppContext) {
    setup(cx, fake(None, vec![]), false);
    assert_eq!(
        menu_target(tw_core::launcher::MenuAction::ToggleEtaRanking),
        Target::Feature(super::ID)
    );
    let mut registry = FeatureRegistry::default();
    features::register_all(&mut registry);
    assert!(registry.get(super::ID).is_some());
}
