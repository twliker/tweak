//! QTE 챌린지 창 UI 테스트 (가짜 시계로 라운드를 진행한다. 테스트에는 소리 출력이 없어 울리지 않는다).

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Point, SharedString, TestAppContext, WindowBounds,
    WindowHandle, WindowOptions, px, size,
};
use tw_core::tools::qte::{self as core, Hit, Mode, Phase, START_DELAY_MS, STORAGE_KEY, Sound};
use tw_core::tools::siena::{Lcg, Random};

use super::QteView;
use crate::tool_store::{MemoryToolStore, ToolStore, ToolStoreHandle};

fn setup(cx: &mut TestAppContext, saved: Option<&str>) -> Rc<MemoryToolStore> {
    let store = Rc::new(MemoryToolStore::default());
    if let Some(v) = saved {
        store
            .values
            .borrow_mut()
            .insert(STORAGE_KEY.to_string(), v.to_string());
    }
    let handle = store.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(ToolStoreHandle(handle));
    });
    store
}

fn open(cx: &mut TestAppContext, seed: u64) -> (WindowHandle<QteView>, Entity<QteView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1100.), px(1400.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| cx.new(|cx| QteView::new(window, cx)))
            .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    view.update(cx, |v, _| v.rng = Lcg(seed));
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<QteView>, ids: &[&str]) {
    cx.update_window(handle.into(), |_, window, cx| {
        for id in ids {
            window.render_frame(cx);
            crate::widgets::testing::click(window, SharedString::from(id.to_string()), cx);
        }
        window.render_frame(cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn visible(cx: &mut TestAppContext, handle: WindowHandle<QteView>, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        crate::widgets::testing::exists(window, id)
    })
    .unwrap()
}

fn wait(cx: &mut TestAppContext, ms: f64) {
    cx.executor()
        .advance_clock(Duration::from_secs_f64(ms / 1000.0));
    cx.run_until_parked();
}

fn phase(cx: &mut TestAppContext, view: &Entity<QteView>) -> Phase {
    view.read_with(cx, |v, _| v.game.phase)
}

fn saved(store: &MemoryToolStore) -> String {
    store.get(STORAGE_KEY).unwrap_or_default()
}

#[gpui_kit::test]
fn opens_with_saved_records(cx: &mut TestAppContext) {
    setup(
        cx,
        Some(
            r#"{"bestScore":12345,"bestCombo":11,"bestStage":5,"totalAttempts":80,"totalSuccess":60,"totalGreat":51,"soundEnabled":false}"#,
        ),
    );
    let (handle, view) = open(cx, 1);
    for id in [
        "practice-tab",
        "challenge-tab",
        "sound-toggle",
        "score-value",
        "life-value",
        "fever-rounds",
        "qte-stage",
        "round-caption",
        "speed-1700",
        "speed-900",
        "start-button",
        "recent-history",
        "best-score",
        "great-rate",
        "achievement-3",
        "mode-description",
    ] {
        assert!(visible(cx, handle, id), "{id}");
    }
    assert!(!visible(cx, handle, "stop-button"));
    // 처음에는 판정 글자("시작 대기")를 띄우지 않는다.
    assert!(!visible(cx, handle, "round-overlay"));
    view.read_with(cx, |v, _| {
        assert_eq!(
            v.game.records.texts(),
            ["12,345", "11", "5", "85%"].map(String::from)
        );
        assert_eq!(v.game.records.achievements(), [true; 4]);
        assert!(!v.game.records.sound_enabled);
        assert_eq!(v.game.hud().life, "∞");
        assert_eq!(v.game.overlay.0, "시작 대기");
    });
}

#[gpui_kit::test]
fn practice_rounds_follow_the_clock(cx: &mut TestAppContext) {
    let store = setup(cx, None);
    let (handle, view) = open(cx, 5);
    click(cx, handle, &["speed-900", "start-button"]);
    assert!(visible(cx, handle, "stop-button"));
    view.read_with(cx, |v, _| {
        assert_eq!(v.game.phase, Phase::Ready);
        assert_eq!(v.game.overlay.0, "READY");
        assert_eq!(v.game.practice_speed, 900.0);
        assert!(!v.game.speed_enabled());
    });

    // 0.65초 뒤 첫 라운드 (같은 난수로 만든 구간)
    wait(cx, START_DELAY_MS);
    assert_eq!(phase(cx, &view), Phase::Active);
    let mut rng = Lcg(5);
    let want = core::create_round(
        [rng.next_f64(), rng.next_f64(), rng.next_f64()],
        &core::practice_difficulty(900.0),
    );
    let round = view.read_with(cx, |v, _| v.game.round.unwrap());
    assert_eq!(round, want);

    // 노란색 가운데에서 누르면 대성공
    let center = (round.yellow_start + round.yellow_sweep / 2.0) / 360.0 * round.duration_ms;
    wait(cx, center);
    view.read_with(cx, |v, cx| {
        assert!((v.needle(cx) - (center / round.duration_ms * 360.0)).abs() < 0.01);
    });
    click(cx, handle, &["qte-stage"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.game.phase, Phase::Result);
        assert_eq!(v.game.history, vec![Hit::Great]);
        assert_eq!(v.game.caption.1, "판정 영역의 정중앙입니다. +300점");
        assert_eq!(v.game.hud().score, "300");
        assert_eq!(v.last_sound, Some(Sound::Hit(Hit::Great)));
    });
    // 연습은 기록을 저장하지 않는다
    assert_eq!(saved(&store), "");

    // 0.72초 뒤 준비, 0.52초 뒤 다음 라운드, 한 바퀴가 지나면 실패
    wait(cx, 720.0);
    assert_eq!(phase(cx, &view), Phase::Ready);
    wait(cx, 520.0);
    assert_eq!(phase(cx, &view), Phase::Active);
    wait(cx, 950.0);
    view.read_with(cx, |v, _| {
        assert_eq!(v.game.phase, Phase::Result);
        assert_eq!(v.game.caption.1, "한 바퀴 동안 클릭하지 못했습니다.");
        assert_eq!(v.game.history, vec![Hit::Great, Hit::Fail]);
        assert_eq!(v.game.needle, 360.0);
        assert_eq!(v.game.hud().combo, "0");
    });

    // 중지하면 예약도 멈춘다
    click(cx, handle, &["stop-button"]);
    wait(cx, 3000.0);
    view.read_with(cx, |v, _| {
        assert_eq!(v.game.phase, Phase::Idle);
        assert_eq!(v.game.overlay.0, "시작 대기");
        assert!(v.game.speed_enabled());
    });
}

#[gpui_kit::test]
fn challenge_ends_and_saves_records(cx: &mut TestAppContext) {
    let store = setup(cx, None);
    let (handle, view) = open(cx, 9);
    click(cx, handle, &["challenge-tab"]);
    assert!(!visible(cx, handle, "speed-1200"));
    click(cx, handle, &["start-button"]);
    wait(cx, START_DELAY_MS);
    for i in 0..3 {
        assert_eq!(phase(cx, &view), Phase::Active, "{i}");
        // 바퀴 끝 근처(영역 밖)에서 누르면 실패
        let d = view.read_with(cx, |v, _| v.game.round.unwrap().duration_ms);
        wait(cx, d - 1.0);
        click(cx, handle, &["qte-stage"]);
        assert_eq!(phase(cx, &view), Phase::Result);
        if i < 2 {
            wait(cx, 720.0 + 520.0);
        }
    }
    view.read_with(cx, |v, _| assert_eq!(v.game.hud().life, "0"));
    wait(cx, 1050.0);
    view.read_with(cx, |v, _| {
        assert_eq!(v.game.phase, Phase::GameOver);
        assert_eq!(v.game.overlay.0, "GAME OVER");
        assert_eq!(v.game.caption.0, "0점 · STAGE 1");
        assert_eq!(v.game.caption.1, "최대 콤보 0 · 누적 성공률 0%");
    });
    assert!(visible(cx, handle, "start-button"));
    assert_eq!(
        saved(&store),
        r#"{"bestScore":0,"bestCombo":0,"bestStage":1,"totalAttempts":3,"totalSuccess":0,"totalGreat":0,"soundEnabled":true}"#
    );
}

#[gpui_kit::test]
fn mode_switch_stops_and_sound_is_saved(cx: &mut TestAppContext) {
    let store = setup(cx, None);
    let (handle, view) = open(cx, 3);
    click(cx, handle, &["start-button"]);
    wait(cx, START_DELAY_MS);
    click(cx, handle, &["challenge-tab"]);
    wait(cx, 3000.0);
    view.read_with(cx, |v, _| {
        assert_eq!(v.game.mode, Mode::Challenge);
        assert_eq!(v.game.phase, Phase::Idle);
        assert_eq!(v.game.overlay.0, "도전 대기");
        assert_eq!(v.game.start_label(), "챌린지 시작");
        assert_eq!(v.game.guide().0, "챌린지 규칙");
    });

    click(cx, handle, &["sound-toggle"]);
    assert!(saved(&store).ends_with(r#""soundEnabled":false}"#));
    view.read_with(cx, |v, _| assert_eq!(v.last_sound, None));
    click(cx, handle, &["sound-toggle"]);
    assert!(saved(&store).ends_with(r#""soundEnabled":true}"#));
    view.read_with(cx, |v, _| assert_eq!(v.last_sound, Some(Sound::On)));

    // 저장이 실패해도 게임은 계속하고 알린다
    *store.fail.borrow_mut() = true;
    click(cx, handle, &["sound-toggle"]);
    assert!(visible(cx, handle, "save-error"));
}
