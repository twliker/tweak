//! 에타 랭킹 창 UI 테스트 (가짜 랭킹 받기·링크 열기).

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, SharedString, TestAppContext};
use tw_core::tools::eta_ranking::{self as core, Entry, List, Outcome, Params, Ranking};

use super::{EtaRankingView, LinkOpenerHandle, RankingSource, RankingSourceHandle};
use crate::feature::{Feature as _, FeatureRegistry};
use crate::features;
use crate::launcher_board::{Target, menu_target};

/// 부른 조회 값을 적고, 정해 둔 결과를 차례로 돌린다 (다 쓰면 기본 결과).
#[derive(Default)]
struct Fake {
    calls: Mutex<Vec<Params>>,
    outcomes: Mutex<Vec<Outcome>>,
}

fn ranking(update: &str, names: &[&str]) -> Ranking {
    Ranking {
        last_update: update.into(),
        entries: names
            .iter()
            .enumerate()
            .map(|(i, n)| Entry {
                rank: (i + 1) as f64,
                character: format!("{n}캐릭"),
                nickname: (*n).into(),
                level: 300.0 - i as f64,
                point: 1_234_567.0,
            })
            .collect(),
    }
}

impl RankingSource for Fake {
    fn fetch(&self, params: &Params) -> Outcome {
        self.calls.lock().unwrap().push(params.clone());
        let mut queue = self.outcomes.lock().unwrap();
        if queue.is_empty() {
            Ok(Some(ranking("2026.12.08 09:00", &["가", "나", "다", "라"])))
        } else {
            queue.remove(0)
        }
    }
}

struct Setup {
    fake: Arc<Fake>,
    links: Rc<RefCell<Vec<String>>>,
}

fn setup(cx: &mut TestAppContext, outcomes: Vec<Outcome>, link_fails: bool) -> Setup {
    let fake = Arc::new(Fake {
        outcomes: Mutex::new(outcomes),
        ..Default::default()
    });
    let links = Rc::new(RefCell::new(Vec::new()));
    let source: Arc<dyn RankingSource> = fake.clone();
    let seen = links.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(RankingSourceHandle(source));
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

/// 창을 연다 (받기는 아직 끝나지 않은 상태).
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

fn params(server: u32, search: &str) -> Params {
    Params {
        sc: f64::from(server),
        cc: 99.0,
        page: 1.0,
        search: search.into(),
    }
}

#[gpui_kit::test]
fn opens_with_top_ranking_of_default_server(cx: &mut TestAppContext) {
    let s = setup(cx, vec![], false);
    let (handle, view) = open(cx);
    // 받는 중
    view.read_with(cx, |v, _| {
        assert!(v.board.loading);
        assert_eq!(v.board.update, core::LOADING_UPDATE);
        assert_eq!(v.board.list, List::Loading);
    });
    assert!(visible(cx, handle, "ranking-message"));
    cx.run_until_parked();
    assert_eq!(*s.fake.calls.lock().unwrap(), vec![params(7, "")]);
    view.read_with(cx, |v, _| {
        assert!(!v.board.loading);
        assert_eq!(v.board.update, "2026.12.08 09:00");
        assert_eq!(v.board.title, core::TITLE_TOP);
        assert!(matches!(&v.board.list, List::Rows(r) if r.len() == 4));
    });
    for i in 0..4 {
        assert!(visible(cx, handle, &format!("rank-row-{i}")));
    }
    assert!(!visible(cx, handle, "ranking-message"));
}

#[gpui_kit::test]
fn search_trims_keyword_by_button_and_enter(cx: &mut TestAppContext) {
    let s = setup(
        cx,
        vec![
            Ok(Some(ranking("a", &["가"]))),
            Ok(Some(ranking("b", &["트윅"]))),
            Ok(Some(ranking("", &[]))),
        ],
        false,
    );
    let (handle, view) = open(cx);
    cx.run_until_parked();

    type_into(cx, handle, &view, "  트윅 ");
    click(cx, handle, "search-btn");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.board.title, core::TITLE_SEARCH);
        assert_eq!(v.board.update, "b");
    });
    // 검색해도 칸 글은 그대로
    assert_eq!(input_text(cx, &view), "  트윅 ");

    // Enter로 검색, 결과가 비었다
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
    cx.run_until_parked();
    assert_eq!(
        *s.fake.calls.lock().unwrap(),
        vec![params(7, ""), params(7, "트윅"), params(7, "없는이름")]
    );
    view.read_with(cx, |v, _| {
        assert_eq!(v.board.list, List::Empty);
        assert_eq!(v.board.update, core::NO_UPDATE);
        assert_eq!(v.board.title, core::TITLE_SEARCH);
    });
    assert!(visible(cx, handle, "ranking-message"));
}

#[gpui_kit::test]
fn server_switch_and_refresh_clear_search(cx: &mut TestAppContext) {
    let s = setup(cx, vec![], false);
    let (handle, view) = open(cx);
    cx.run_until_parked();

    type_into(cx, handle, &view, "트윅");
    click(cx, handle, "server-16");
    assert_eq!(input_text(cx, &view), "");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.board.server, 16);
        assert_eq!(v.board.title, core::TITLE_TOP);
    });

    // 이미 고른 서버는 다시 조회하지 않는다
    click(cx, handle, "server-16");
    cx.run_until_parked();

    type_into(cx, handle, &view, "트윅");
    click(cx, handle, "refresh");
    assert_eq!(input_text(cx, &view), "");
    cx.run_until_parked();
    assert_eq!(
        *s.fake.calls.lock().unwrap(),
        vec![params(7, ""), params(16, ""), params(16, "")]
    );
}

#[gpui_kit::test]
fn loading_blocks_server_and_search(cx: &mut TestAppContext) {
    let s = setup(cx, vec![], false);
    let (handle, view) = open(cx);
    // 첫 조회가 끝나기 전
    click(cx, handle, "server-16");
    type_into(cx, handle, &view, "트윅");
    click(cx, handle, "search-btn");
    view.read_with(cx, |v, _| {
        assert_eq!(v.board.server, 7);
        assert_eq!(v.board.title, core::TITLE_TOP);
    });
    cx.run_until_parked();
    assert_eq!(*s.fake.calls.lock().unwrap(), vec![params(7, "")]);
}

#[gpui_kit::test]
fn failures_show_message(cx: &mut TestAppContext) {
    setup(
        cx,
        vec![
            Err(core::status_error(503, "Service Unavailable")),
            Ok(None),
        ],
        false,
    );
    let (handle, view) = open(cx);
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.board.update, core::FAILED_UPDATE);
        assert_eq!(v.board.list, List::Failed);
    });
    assert!(visible(cx, handle, "ranking-message"));

    // 기존 IPC가 빈 결과를 돌린 경우도 실패
    click(cx, handle, "refresh");
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert_eq!(v.board.update, core::FAILED_UPDATE);
        assert_eq!(v.board.list, List::Failed);
        assert!(!v.board.loading);
    });
}

#[gpui_kit::test]
fn refresh_while_loading_keeps_only_latest(cx: &mut TestAppContext) {
    let s = setup(
        cx,
        vec![
            Ok(Some(ranking("first", &["가"]))),
            Ok(Some(ranking("second", &["나", "다"]))),
        ],
        false,
    );
    let (handle, view) = open(cx);
    click(cx, handle, "refresh");
    cx.run_until_parked();
    assert_eq!(s.fake.calls.lock().unwrap().len(), 2);
    view.read_with(cx, |v, _| {
        assert_eq!(v.board.update, "second");
        assert!(matches!(&v.board.list, List::Rows(r) if r.len() == 2));
    });
}

#[gpui_kit::test]
fn safety_links_open_in_browser(cx: &mut TestAppContext) {
    let s = setup(cx, vec![], false);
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
    setup(cx, vec![], true);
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
    setup(cx, vec![], false);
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
    setup(cx, vec![], false);
    assert_eq!(
        menu_target(tw_core::launcher::MenuAction::ToggleEtaRanking),
        Target::Feature(super::ID)
    );
    let mut registry = FeatureRegistry::default();
    features::register_all(&mut registry);
    assert!(registry.get(super::ID).is_some());
}
