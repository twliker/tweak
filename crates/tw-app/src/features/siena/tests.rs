//! 시에나의 기운 시뮬레이터 창 UI 테스트 (정한 난수로 핵심 계산과 같은지 본다).

use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Point, SharedString, TestAppContext, WindowBounds,
    WindowHandle, WindowOptions, px, size,
};
use tw_core::tools::siena::{Auto, Currency, EquipType, ExtraKind, Grade, Lcg, LogKind, Sim, Tab};

use super::SienaView;

fn open(cx: &mut TestAppContext, seed: u64) -> (WindowHandle<SienaView>, Entity<SienaView>) {
    cx.update(gpui_kit::init);
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1400.), px(2000.)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| SienaView::new(window, cx))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    view.update(cx, |v, _| {
        v.rng = Lcg(seed);
        v.sim.clock = String::new;
    });
    (handle, view)
}

fn click(cx: &mut TestAppContext, handle: WindowHandle<SienaView>, ids: &[&str]) {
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

fn visible(cx: &mut TestAppContext, handle: WindowHandle<SienaView>, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        crate::widgets::testing::exists(window, id)
    })
    .unwrap()
}

/// 상태 비교용 (기록 시각 빼고)
fn state(sim: &Sim) -> String {
    format!(
        "{} {:?} {:?} {:?} {:?}",
        sim.rank,
        sim.stats,
        sim.extras,
        sim.totals,
        sim.log
            .iter()
            .map(|e| (&e.message, e.kind, e.count))
            .collect::<Vec<_>>()
    )
}

#[gpui_kit::test]
fn opens_on_the_amplify_tab(cx: &mut TestAppContext) {
    let (handle, view) = open(cx, 1);
    for id in [
        "tab-amplify",
        "tab-summary",
        "instant-10",
        "instant-set",
        "reset-all",
        "equip-armor",
        "rank-box",
        "stat-0",
        "stat-9",
        "extra-2",
        "target-10",
        "btn-amplify",
        "btn-auto-amplify",
        "cur-seed",
        "cur-elso",
        "cost",
        "expect",
        "log-empty",
        "success-rate",
    ] {
        assert!(visible(cx, handle, id), "{id}");
    }
    view.read_with(cx, |v, _| {
        assert_eq!(v.sim.tab, Tab::Amplify);
        assert_eq!(v.sim.cost_panel().texts()[1], "1억 SEED");
        assert_eq!(v.sim.expectation().texts()[2], "405회");
    });
}

#[gpui_kit::test]
fn clicks_follow_the_core_simulation(cx: &mut TestAppContext) {
    let (handle, view) = open(cx, 42);
    let mut sim = Sim::new();
    let mut rng = Lcg(42);

    click(
        cx,
        handle,
        &[
            "btn-amplify",
            "btn-amplify",
            "btn-amplify",
            "cur-elso",
            "btn-amplify",
        ],
    );
    for _ in 0..3 {
        sim.amplify(&mut rng);
    }
    sim.set_currency(Currency::Elso);
    sim.amplify(&mut rng);
    view.read_with(cx, |v, _| assert_eq!(state(&v.sim), state(&sim)));
    assert!(!visible(cx, handle, "log-empty"));
    assert!(visible(cx, handle, "log-0"));

    // 즉시 설정 7단계, 잠금, 능력치 재설정
    click(
        cx,
        handle,
        &["instant-7", "instant-set", "tab-stats", "stat-1", "stat-3"],
    );
    sim.set_instant_rank(7);
    sim.instant_set_rank(&mut rng);
    sim.set_tab(Tab::Stats);
    sim.toggle_lock(1);
    sim.toggle_lock(3);
    click(
        cx,
        handle,
        &["stat-name-2", "stat-grade-중", "btn-reset-stats"],
    );
    sim.set_stat_target(EquipType::Weapon.pool()[2].name, Grade::Low);
    sim.set_stat_target(EquipType::Weapon.pool()[2].name, Grade::Mid);
    sim.reset_stats(&mut rng);
    view.read_with(cx, |v, _| {
        assert_eq!(state(&v.sim), state(&sim));
        assert!(v.sim.stats[1].locked && v.sim.stats[3].locked);
        assert_eq!(v.sim.header().lock, "2 / 6");
        assert_eq!(v.sim.expectation(), sim.expectation());
    });
    assert!(visible(cx, handle, "lock-count"));

    // 추가 옵션: 정환의 서로 둘째 칸, 칸 비용 초기화, 환류의 서
    click(
        cx,
        handle,
        &[
            "tab-extra",
            "kind-single",
            "extra-1",
            "btn-reset-extra",
            "btn-reset-extra",
        ],
    );
    sim.set_tab(Tab::Extra);
    sim.set_extra_kind(ExtraKind::Single);
    sim.select_extra(1);
    sim.reset_extra(&mut rng);
    sim.reset_extra(&mut rng);
    assert!(visible(cx, handle, "slot-box-1"));
    click(
        cx,
        handle,
        &[
            "slot-cost-1",
            "kind-all",
            "btn-reset-extra",
            "all-cost-reset",
        ],
    );
    sim.reset_slot_single_cost(1);
    sim.set_extra_kind(ExtraKind::All);
    sim.reset_extra(&mut rng);
    sim.reset_all_cost();
    view.read_with(cx, |v, _| {
        assert_eq!(state(&v.sim), state(&sim));
        assert_eq!(v.sim.totals.cnt_extra, 0.0, "비용 초기화로 횟수도 빠진다");
        assert_eq!(v.sim.cost_panel(), sim.cost_panel());
    });

    // 통계 탭에서는 재화 고르기를 숨긴다
    click(cx, handle, &["tab-summary"]);
    assert!(!visible(cx, handle, "cur-seed"));
    assert!(visible(cx, handle, "summary-total"));

    // 부위를 바꾸면 처음 상태로, 기록은 한 줄
    click(cx, handle, &["equip-armor"]);
    view.read_with(cx, |v, _| {
        assert_eq!(v.sim.rank, 0);
        assert_eq!(v.sim.equip, EquipType::Armor);
        assert_eq!(v.sim.log.len(), 1);
        assert_eq!(v.sim.log[0].message, "장비 부위 변경: [방어구]");
    });
    click(cx, handle, &["reset-all"]);
    assert!(visible(cx, handle, "log-empty"));
}

#[gpui_kit::test]
fn lock_limit_is_reported(cx: &mut TestAppContext) {
    let (handle, view) = open(cx, 3);
    click(cx, handle, &["btn-amplify", "stat-0", "stat-0"]);
    view.read_with(cx, |v, _| {
        assert!(!v.sim.stats[0].locked);
        assert_eq!(v.sim.log[0].kind, LogKind::Error);
        assert_eq!(v.sim.log[0].count, 2);
    });
}

#[gpui_kit::test]
fn auto_runs_until_the_target_and_matches_the_core(cx: &mut TestAppContext) {
    let (handle, view) = open(cx, 77);
    view.update(cx, |v, _| v.auto_interval = Duration::ZERO);
    click(cx, handle, &["target-6", "btn-auto-amplify"]);
    let mut sim = Sim::new();
    let mut rng = Lcg(77);
    sim.set_target_rank(6);
    assert!(sim.start_auto(Auto::Amplify));
    while sim.auto_step(&mut rng) {}
    view.read_with(cx, |v, _| {
        assert!(!v.running());
        assert_eq!(v.sim.rank, 6);
        assert_eq!(state(&v.sim), state(&sim));
    });

    click(
        cx,
        handle,
        &["tab-extra", "extra-name-5", "btn-auto-reset-extra"],
    );
    sim.set_tab(Tab::Extra);
    sim.set_extra_target("HP", Grade::Low);
    assert!(sim.start_auto(Auto::Extra));
    while sim.auto_step(&mut rng) {}
    view.read_with(cx, |v, _| {
        assert!(!v.running());
        assert_eq!(state(&v.sim), state(&sim));
        assert!(
            v.sim.log[0]
                .message
                .starts_with("목표 추가 옵션 획득: [HP 증가")
        );
    });
}

#[gpui_kit::test]
fn auto_can_be_stopped_and_blocks_other_actions(cx: &mut TestAppContext) {
    let (handle, view) = open(cx, 9);
    click(
        cx,
        handle,
        &["instant-3", "instant-set", "target-10", "btn-auto-amplify"],
    );
    view.read_with(cx, |v, _| assert!(v.running()));
    let before = view.read_with(cx, |v, _| v.sim.totals.cnt_amplify);
    // 진행 중에는 다른 동작이 막힌다
    click(
        cx,
        handle,
        &[
            "btn-amplify",
            "reset-all",
            "tab-stats",
            "equip-armor",
            "cur-elso",
        ],
    );
    view.read_with(cx, |v, _| {
        assert_eq!(v.sim.tab, Tab::Amplify);
        assert_eq!(v.sim.equip, EquipType::Weapon);
        assert_eq!(v.sim.currency, Currency::Seed);
        assert_eq!(v.sim.totals.cnt_amplify, before);
    });
    // 같은 단추를 다시 누르면 다음 걸음에서 멈춘다
    click(cx, handle, &["btn-auto-amplify"]);
    cx.executor().advance_clock(Duration::from_millis(20));
    cx.run_until_parked();
    view.read_with(cx, |v, _| {
        assert!(!v.running());
        assert!(v.sim.rank < 10);
    });
    click(cx, handle, &["tab-stats"]);
    view.read_with(cx, |v, _| assert_eq!(v.sim.tab, Tab::Stats));
}

/// 기존 `.animate-success`·`.animate-fail`: 성공하면 단계 상자가 빛나고, 실패하면 흔들린다. 어느 쪽이든 상자는 그대로 보인다.
#[gpui_kit::test]
fn rank_box_animates_on_success_and_failure(cx: &mut TestAppContext) {
    let (handle, view) = open(cx, 1);
    for result in [Some(true), Some(false), None] {
        view.update(cx, |v, cx| {
            v.last_amplify = result;
            cx.notify();
        });
        assert!(visible(cx, handle, "rank-box"), "{result:?}");
    }
}
