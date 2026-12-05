//! 모험 일지 창 UI 테스트 (메모리 일지 저장소, 프로필 기능 없음).

use std::rc::Rc;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{
    AppContext as _, Bounds, Entity, Point, TestAppContext, WindowBounds, WindowHandle,
    WindowOptions, px, size,
};
use tw_core::diary_view::{CalendarCell, LootPeriod, TimelineEntry};
use tw_core::local_time::days_from_civil;
use tw_store::diary::{ActivityKind, DiaryDb, ProfileFilter};

use super::{Detail, DiaryView, Selection, Tab, kst};
use crate::diary_source::{DiarySourceHandle, StoreDiary};
use crate::recording::{self, RecordingModel};

/// 2026-12-05 12:00 (한국)
fn now() -> i64 {
    days_from_civil(2026, 12, 5) * 86_400_000 + 3 * 3_600_000
}

fn setup(cx: &mut TestAppContext) -> &'static DiaryDb {
    let db: &'static DiaryDb = Box::leak(Box::new(DiaryDb::create_in_memory().unwrap()));
    db.add_activity_log(
        "2026-12-05",
        "09:10",
        ActivityKind::Boss,
        "[보스] 테스트 보스 처치",
        0,
    )
    .unwrap();
    db.add_activity_log(
        "2026-12-03",
        "21:00",
        ActivityKind::Calc,
        "[자동] 판매 (+1,000 시드)",
        1000,
    )
    .unwrap();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        cx.set_global(DiarySourceHandle(Rc::new(StoreDiary {
            db,
            store: None,
            now_ms: now,
        })));
    });
    db
}

fn open(cx: &mut TestAppContext) -> (WindowHandle<DiaryView>, Entity<DiaryView>) {
    open_sized(cx, 920.)
}

fn open_sized(
    cx: &mut TestAppContext,
    height: f32,
) -> (WindowHandle<DiaryView>, Entity<DiaryView>) {
    let handle = cx.update(|cx| {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: Point::default(),
                size: size(px(1400.), px(height)),
            })),
            ..Default::default()
        };
        cx.open_window(options, |window, cx| {
            cx.new(|cx| DiaryView::with_clock(window, cx, kst(), now()))
        })
        .unwrap()
    });
    let view = handle.update(cx, |_, _, cx| cx.entity()).unwrap();
    (handle, view)
}

#[gpui_kit::test]
fn opens_on_today_with_calendar_and_timeline(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find("day-2026-12-05").is_some());
        assert!(window.try_find(("week", 1usize)).is_some());
        assert!(window.try_find("detail-title").is_some());
        assert!(window.try_find("timeline").is_some());
        // 프로필 기능이 없으면 조회 범위 줄은 없다.
        assert!(window.try_find(("scope", 0usize)).is_none());
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.month, (2026, 12));
        assert_eq!(v.selection, Selection::Day("2026-12-05".into()));
        assert!(matches!(&v.detail, Some(Detail::Day { date, .. }) if date == "2026-12-05"));
        assert_eq!(v.timeline.len(), 1);
        assert!(v.read_errors.is_empty());
        let weeks = v
            .cells
            .iter()
            .filter(|c| matches!(c, CalendarCell::Week(_)))
            .count();
        assert!(weeks >= 5);
    });
}

#[gpui_kit::test]
fn selects_other_days_and_weeks(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("day-2026-12-03", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.selection, Selection::Day("2026-12-03".into()));
        assert!(matches!(v.timeline.first(), Some(TimelineEntry::Auto(_))));
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("week", 1usize), cx);
        window.render_frame(cx);
        // 주간 상세에서는 직접 기록 칸이 없다.
        assert!(window.try_find("loot-add").is_none());
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert!(matches!(&v.selection, Selection::Week { row: 1, dates, .. } if dates.len() == 7));
        assert!(
            matches!(&v.detail, Some(Detail::Week { title, .. }) if title.starts_with("1주차"))
        );
        assert_eq!(v.timeline.len(), 2);
    });
}

#[gpui_kit::test]
fn month_navigation(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("month-next", cx);
        window.render_frame(cx);
        assert!(window.try_find("day-2027-01-15").is_some());
        window.click("month-prev", cx);
        window.click("month-prev", cx);
        window.render_frame(cx);
        assert!(window.try_find("day-2026-11-15").is_some());
    })
    .unwrap();
    view.read_with(cx, |v, _| assert_eq!(v.month, (2026, 11)));
}

#[gpui_kit::test]
fn adds_and_deletes_manual_records(cx: &mut TestAppContext) {
    let db = setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        // 빈 이름은 저장하지 않는다.
        window.click("loot-add", cx);
        view.update(cx, |v, cx| {
            assert_eq!(v.status.as_deref(), Some("아이템 이름을 입력하세요."));
            v.loot_name
                .update(cx, |s, cx| s.set_value("붉은 보석", window, cx));
            v.loot_count
                .update(cx, |s, cx| s.set_value("3", window, cx));
        });
        window.click("loot-add", cx);
        view.update(cx, |v, cx| {
            assert_eq!(v.status.as_deref(), Some("저장했습니다."));
            assert_eq!(v.loot_name.read(cx).value().to_string(), "");
            assert_eq!(v.loot_count.read(cx).value().to_string(), "1");
            v.seed_amount
                .update(cx, |s, cx| s.set_value("15000", window, cx));
        });
        window.click("seed-expense", cx);
        window.render_frame(cx);
        window.click("seed-add", cx);
        window.render_frame(cx);
    })
    .unwrap();
    let data = db
        .diary_by_date("2026-12-05", None, &ProfileFilter::All)
        .unwrap();
    let contents: Vec<_> = data
        .activity_logs
        .iter()
        .map(|a| (a.content.clone(), a.amount))
        .collect();
    assert!(
        contents.contains(&("[득템] 붉은 보석 3개".to_string(), 3)),
        "{contents:?}"
    );
    assert!(
        contents.contains(&("💰 지출: 지출 (-1만 시드)".to_string(), -15000)),
        "{contents:?}"
    );
    let manual_id = data
        .activity_logs
        .iter()
        .find(|a| a.content.starts_with("[득템]"))
        .map(|a| a.id)
        .unwrap();
    view.read_with(cx, |v, _| assert_eq!(v.timeline.len(), 3));

    // 직접 넣은 기록만 지울 수 있다.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click(("delete", manual_id as usize), cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| assert_eq!(v.timeline.len(), 2));
}

#[gpui_kit::test]
fn stats_and_loot_tabs(cx: &mut TestAppContext) {
    let db = setup(cx);
    db.add_manual_activity_log(
        "2026-12-02",
        "10:00",
        ActivityKind::Loot,
        "[득템] 붉은 보석 2개",
        2,
    )
    .unwrap();
    // 통계 화면 전체가 보이도록 높은 창
    let (handle, view) = open_sized(cx, 2400.);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("tab-stats", cx);
        window.render_frame(cx);
        assert!(window.try_find("stats-grade").is_some());
        assert!(window.try_find("stats-total-seed").is_some());
        assert!(window.try_find("revenue-chart").is_some());
        window.click("seed-group-2026-12-03", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.tab, Tab::Stats);
        let (stats, revenue) = v.stats.as_ref().unwrap();
        assert_eq!(stats.total_bosses, 1);
        assert!(!revenue.is_empty());
        assert!(v.open_seed_groups.contains("2026-12-03"));
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("tab-loot", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        let (start, end, label, result) = v.loot.as_ref().unwrap();
        // 오늘(토)이 든 주: 11-30 ~ 12-06
        assert_eq!((start.as_str(), end.as_str()), ("2026-11-30", "2026-12-06"));
        assert_eq!(label, "11.30 - 12.06");
        let history = result.as_ref().unwrap();
        assert_eq!(history.total, 2);
        assert_eq!(history.summary.len(), 1);
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("loot-prev", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        let history = v.loot.as_ref().unwrap().3.as_ref().unwrap();
        assert_eq!(history.total, 0);
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("loot-month", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.loot_period, LootPeriod::Month);
        assert_eq!(v.loot.as_ref().unwrap().2, "2026. 11");
    });
}

#[gpui_kit::test]
fn reloads_when_new_records_arrive(cx: &mut TestAppContext) {
    let db = setup(cx);
    let (_handle, view) = open(cx);
    view.read_with(cx, |v, _| assert_eq!(v.timeline.len(), 1));
    db.add_activity_log(
        "2026-12-05",
        "11:00",
        ActivityKind::Boss,
        "[보스] 다른 보스 처치",
        0,
    )
    .unwrap();
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.diary_revision += 1;
            cx.notify();
        })
    });
    cx.run_until_parked();
    view.read_with(cx, |v, _| assert_eq!(v.timeline.len(), 2));
}

#[gpui_kit::test]
fn without_engine_shows_reason(cx: &mut TestAppContext) {
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
    });
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
        .unwrap();
    view.read_with(cx, |v, _| {
        assert!(v.source.is_none());
        assert!(v.detail.is_none());
    });
}
