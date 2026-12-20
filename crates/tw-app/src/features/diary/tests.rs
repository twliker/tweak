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
            // 기존: 글 없이 이름 칸에 붉은 테두리
            assert_eq!(v.ring, Some(super::RecordField::LootName));
            assert_eq!(v.status, None);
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
        window.click("seed-mode", cx);
        window.render_frame(cx);
        window.click("seed-expense", cx);
        window.render_frame(cx);
        window.click("seed-add", cx);
        window.render_frame(cx);
        // 기존: 저장하면 단추가 1초 "추가됨!"
        view.read_with(cx, |v, _| assert!(v.seed_added));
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

/// 한 날짜의 "더보기"는 같은 주(날짜·주간 칸)를 함께 펼쳐 높이를 맞추고, 다른 주는 그대로 둔다
/// (기존 `calendar-cell-expansion`, `check-diary-calendar-behavior`).
#[gpui_kit::test]
fn more_expands_the_whole_week_row(cx: &mut TestAppContext) {
    let db = setup(cx);
    for name in [
        "붉은 보석",
        "푸른 보석",
        "노란 보석",
        "초록 보석",
        "검은 보석",
    ] {
        db.add_manual_activity_log(
            "2026-12-02",
            "10:00",
            ActivityKind::Loot,
            &format!("[득템] {name} 1개"),
            1,
        )
        .unwrap();
    }
    let (handle, view) = open_sized(cx, 2400.);
    let height = |window: &gpui_kit::Window, id: gpui_kit::ElementId| {
        f32::from(window.find(id).bounds().size.height)
    };
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert_eq!(height(window, "day-2026-12-02".into()), 120.);
        window.click("more-2026-12-02", cx);
        window.render_frame(cx);
        let open = height(window, "day-2026-12-02".into());
        assert!(open > 120., "{open}");
        // 같은 주의 다른 날짜와 주간 칸도 같은 높이
        assert_eq!(height(window, "day-2026-12-04".into()), open);
        let week = view
            .read(cx)
            .cells
            .iter()
            .find_map(|c| match c {
                CalendarCell::Week(w) if w.dates.iter().any(|d| d == "2026-12-02") => Some(w.row),
                _ => None,
            })
            .unwrap();
        assert_eq!(height(window, ("week", week).into()), open);
        // 다른 주는 그대로
        assert_eq!(height(window, "day-2026-12-16".into()), 120.);
        // 접으면 그 주 전체가 접힌다
        window.click("more-2026-12-02", cx);
        window.render_frame(cx);
        assert_eq!(height(window, "day-2026-12-02".into()), 120.);
        assert_eq!(height(window, "day-2026-12-04".into()), 120.);
        assert!(view.read(cx).open_cells.is_empty());
    })
    .unwrap();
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

fn set_date(
    handle: WindowHandle<DiaryView>,
    cx: &mut TestAppContext,
    pick: impl Fn(&DiaryView) -> Entity<gpui_kit::component::date_picker::DatePickerState>,
    text: &str,
) {
    handle
        .update(cx, |view, window, cx| {
            crate::widgets::date_time::set_date_text(&pick(view), text, window, cx);
        })
        .unwrap();
}

#[gpui_kit::test]
fn exports_checked_range_to_html(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("export-open", cx);
        window.render_frame(cx);
        assert!(window.try_find("export-dialog").is_some());
        assert!(window.try_find("export-start").is_some());
    })
    .unwrap();
    view.read_with(cx, |v, cx| {
        let d = v.export.as_ref().unwrap();
        assert_eq!(
            crate::widgets::date_time::date_text(&d.start, cx),
            "2026-12-01"
        );
        assert_eq!(
            crate::widgets::date_time::date_text(&d.end, cx),
            "2026-12-05"
        );
        assert!(v.export_ready(cx).is_none());
    });

    cx.update_window(handle.into(), |_, window, cx| {
        window.click("export-preview", cx);
        window.render_frame(cx);
        assert!(window.try_find("export-status").is_some());
    })
    .unwrap();
    view.read_with(cx, |v, cx| {
        let (text, error) = v.export.as_ref().unwrap().status.clone().unwrap();
        assert!(!error);
        assert_eq!(
            text,
            "1건 · 총수익 1,000 SEED. 확인한 기록을 파일로 저장합니다."
        );
        assert!(v.export_ready(cx).is_some());
    });

    let root = std::env::temp_dir().join(format!("tweak-diary-export-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("일지");
    view.update(cx, |v, cx| v.save_export(&path, cx));
    let html = std::fs::read_to_string(root.join("일지.html")).unwrap();
    assert!(html.contains("[자동] 판매 (+1,000 시드)"));
    assert!(html.contains("<td>1,000 SEED</td>"));
    view.read_with(cx, |v, _| {
        let (text, error) = v.export.as_ref().unwrap().status.clone().unwrap();
        assert!(!error);
        assert!(text.starts_with("저장했습니다."));
    });

    // 기간을 바꾸면 다시 확인해야 저장할 수 있다.
    set_date(
        handle,
        cx,
        |v| v.export.as_ref().unwrap().end.clone(),
        "2026-12-02",
    );
    view.update(cx, |v, cx| {
        assert!(v.export_ready(cx).is_none());
        v.save_export(&root.join("또"), cx);
        assert_eq!(
            v.export.as_ref().unwrap().status.clone().unwrap(),
            ("먼저 기록을 확인해 주세요.".to_string(), true)
        );
        v.preview_export(cx);
        assert!(
            v.export
                .as_ref()
                .unwrap()
                .status
                .clone()
                .unwrap()
                .0
                .starts_with("0건 · 총수익 0 SEED")
        );
    });
    assert!(!root.join("또.html").exists());
    std::fs::remove_dir_all(&root).unwrap();

    // 잘못된 기간
    set_date(
        handle,
        cx,
        |v| v.export.as_ref().unwrap().start.clone(),
        "2026-12-09",
    );
    view.update(cx, |v, cx| {
        v.preview_export(cx);
        assert_eq!(
            v.export.as_ref().unwrap().status.clone().unwrap(),
            ("시작일과 종료일을 확인해 주세요.".to_string(), true)
        );
        assert!(v.export_ready(cx).is_none());
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("export-close", cx);
        window.render_frame(cx);
        assert!(window.try_find("export-dialog").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn archived_profile_records_move_to_unassigned(cx: &mut TestAppContext) {
    let db = setup(cx);
    db.connection()
        .execute_batch(
            "INSERT INTO play_profiles(id,name,created_at,deleted_at) VALUES ('gone','부캐',1,5);
             INSERT OR IGNORE INTO diaries(date) VALUES('2026-12-04');
             INSERT INTO activity_logs(date,type,content,time,amount,source,profile_id) VALUES
               ('2026-12-04','calc','부캐 판매','10:00:00',300,'manual','gone'),
               ('2026-12-04','calc','부캐 판매','11:00:00',200,'manual','gone');",
        )
        .unwrap();
    let (handle, view) = open(cx);
    view.update(cx, |v, cx| v.open_archives(cx));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        assert!(window.try_find(("archive-item", 0usize)).is_some());
        window.click(("archive-ignore", 0usize), cx);
        window.render_frame(cx);
        assert!(window.try_find("archive-cancel").is_some());
        window.click("archive-cancel", cx);
        window.render_frame(cx);
        assert!(window.try_find("archive-move").is_none());
        window.click(("archive-ignore", 0usize), cx);
        window.render_frame(cx);
        window.click("archive-move", cx);
        window.render_frame(cx);
        assert!(window.try_find("archives-empty").is_some());
        assert!(window.try_find("archives-status").is_some());
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.scope, super::Scope::Unassigned);
        assert_eq!(
            v.archives.as_ref().unwrap().status.as_deref(),
            Some("2건을 미배정 기록으로 옮겼습니다.")
        );
    });
    let unassigned = db.archived_profiles().unwrap();
    assert!(unassigned.is_empty());
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("archives-close", cx);
        window.render_frame(cx);
        assert!(window.try_find("archives-dialog").is_none());
    })
    .unwrap();
}

#[gpui_kit::test]
fn loot_summary_height_drags_and_saves(cx: &mut TestAppContext) {
    use crate::tool_store::{MemoryToolStore, ToolStoreHandle};
    use tw_core::diary_view::loot_split;
    setup(cx);
    let tools = Rc::new(MemoryToolStore::default());
    tools
        .values
        .borrow_mut()
        .insert(loot_split::KEY.into(), "180".into());
    cx.update(|cx| cx.set_global(ToolStoreHandle(tools.clone())));
    let (handle, view) = open(cx);
    view.read_with(cx, |v, _| assert_eq!(v.loot_split.height, 180.));
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("tab-loot", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        let pane = window.find("loot-summary-pane").bounds();
        assert_eq!(f32::from(pane.size.height), 180.);
        let r = window.find("loot-pane-resizer").bounds();
        let from = r.center();
        window.drag(from, gpui_kit::point(from.x, from.y + px(60.)), cx);
        window.render_frame(cx);
        let pane = window.find("loot-summary-pane").bounds();
        assert_eq!(f32::from(pane.size.height), 240.);
    })
    .unwrap();
    assert_eq!(
        tools
            .values
            .borrow()
            .get(loot_split::KEY)
            .map(String::as_str),
        Some("240")
    );
    // 아래 칸 최소 높이를 넘겨 끌 수 없다.
    cx.update_window(handle.into(), |_, window, cx| {
        let from = window.find("loot-pane-resizer").bounds().center();
        window.drag(from, gpui_kit::point(from.x, from.y + px(2000.)), cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        let container = v.loot_split.container.get();
        assert!(container > 0.);
        assert_eq!(
            v.loot_split.height,
            (container - 20. - loot_split::MIN_DAILY).floor()
        );
    });
    // 구분선에 초점을 두고 Home을 누르면 최소 높이.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("loot-pane-resizer", cx);
        window.press("home", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.loot_split.height, loot_split::MIN_SUMMARY)
    });
    // 기존 `tabindex="0"`: 마우스 없이 Tab으로 구분선에 온다.
    cx.update(crate::focus_keys::init);
    cx.update_window(handle.into(), |_, window, cx| {
        window.blur(cx);
        window.render_frame(cx);
        let mut reached = false;
        for _ in 0..200 {
            window.press("tab", cx);
            window.render_frame(cx);
            if view.read(cx).loot_split.focus.is_focused(window) {
                reached = true;
                break;
            }
        }
        assert!(reached, "Tab으로 구분선에 오지 못했다");
    })
    .unwrap();
    assert_eq!(
        tools
            .values
            .borrow()
            .get(loot_split::KEY)
            .map(String::as_str),
        Some("92")
    );
}

/// TWeak에서 더함: 달력과 상세 칸 경계를 끌어 상세 칸 너비를 바꾸고 이 PC에 기억한다.
#[gpui_kit::test]
fn detail_width_drags_and_saves(cx: &mut TestAppContext) {
    use crate::tool_store::{MemoryToolStore, ToolStoreHandle};
    use tw_core::diary_view::detail_split;
    setup(cx);
    let tools = Rc::new(MemoryToolStore::default());
    tools
        .values
        .borrow_mut()
        .insert(detail_split::KEY.into(), "420".into());
    cx.update(|cx| cx.set_global(ToolStoreHandle(tools.clone())));
    let (handle, view) = open(cx);
    view.read_with(cx, |v, _| assert_eq!(v.detail_split.width, 420.));
    let saved = |tools: &Rc<MemoryToolStore>| tools.values.borrow().get(detail_split::KEY).cloned();
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.render_frame(cx);
        let before = window.find("diary-detail-resizer").bounds();
        // 왼쪽으로 60 끌면 상세 칸이 60 넓어지고 경계도 따라온다.
        let from = before.center();
        window.drag(from, gpui_kit::point(from.x - px(60.), from.y), cx);
        window.render_frame(cx);
        let after = window.find("diary-detail-resizer").bounds();
        assert_eq!(f32::from(before.origin.x - after.origin.x), 60.);
    })
    .unwrap();
    view.read_with(cx, |v, _| assert_eq!(v.detail_split.width, 480.));
    assert_eq!(saved(&tools).as_deref(), Some("480"));
    // 달력 최소 너비를 넘겨 끌 수 없다.
    cx.update_window(handle.into(), |_, window, cx| {
        let from = window.find("diary-detail-resizer").bounds().center();
        window.drag(from, gpui_kit::point(from.x - px(3000.), from.y), cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        let container = v.detail_split.container.get();
        assert!(container > 0.);
        assert_eq!(
            v.detail_split.width,
            detail_split::MIN_DETAIL.max((container - 8. - detail_split::MIN_CALENDAR).floor())
        );
    });
    // 초점을 두고 Home은 최소, 두 번 누르면 원래 너비.
    cx.update_window(handle.into(), |_, window, cx| {
        window.click("diary-detail-resizer", cx);
        window.press("home", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.detail_split.width, detail_split::MIN_DETAIL)
    });
    cx.update_window(handle.into(), |_, window, cx| {
        window.double_click("diary-detail-resizer", cx);
        window.render_frame(cx);
    })
    .unwrap();
    view.read_with(cx, |v, _| {
        assert_eq!(v.detail_split.width, detail_split::DEFAULT)
    });
    assert_eq!(saved(&tools).as_deref(), Some("400"));
}

/// 기존 `w-20 text-xs`: 자동 수익 묶음의 "시작~끝" 시각이 한 줄에 들어간다 (40px 칸에서 세 줄로 접혔다).
#[gpui_kit::test]
fn auto_group_time_range_stays_on_one_line(cx: &mut TestAppContext) {
    setup(cx);
    let (handle, _view) = open(cx);
    cx.update_window(handle.into(), |_, window, cx| {
        window.render_frame(cx);
        window.click("day-2026-12-03", cx);
        window.render_frame(cx);
        window.render_frame(cx);
        let time = window.find(("timeline-group-time", 0usize)).bounds();
        assert_eq!(f32::from(time.size.width), 80.);
        assert!(
            f32::from(time.size.height) < 20.,
            "시각이 여러 줄로 접혔다: {}",
            f32::from(time.size.height)
        );
    })
    .unwrap();
}

#[test]
fn timeline_grows_only_near_the_end() {
    use super::should_grow;
    assert!(!should_grow(80, 200, 1000., 0.), "맨 위");
    assert!(should_grow(80, 200, 1000., -860.), "아래까지 140 남음");
    assert!(!should_grow(200, 200, 1000., -1000.), "다 보임");
    assert!(!should_grow(80, 200, 0., 0.), "스크롤할 수 없음");
}

/// 직접 기록을 쓰기 시작하면 그때의 프로필에 고정한다. 쓰는 중에 다른 창에서 프로필을 바꿔도 옮겨 가지 않고,
/// 초안을 쓰기 전에는 지금 프로필을 따른다 (기존 `diaryProfiles.target`의 `draftScope`).
#[gpui_kit::test]
fn draft_keeps_profile_it_started_with(cx: &mut TestAppContext) {
    setup(cx);
    let switch = |cx: &mut TestAppContext, id: &str| {
        let id = id.to_string();
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, cx| {
                m.active = Some(id);
                m.selection_required = false;
                cx.notify();
            })
        });
    };
    switch(cx, "a");
    let (handle, view) = open(cx);
    let target = |cx: &mut TestAppContext| view.read_with(cx, |v, cx| v.target(cx));
    switch(cx, "b");
    assert_eq!(target(cx).as_deref(), Some("b"), "초안 전에는 지금 프로필");
    handle
        .update(cx, |v, window, cx| {
            v.loot_name.update(cx, |s, cx| {
                s.focus(window, cx);
            });
        })
        .unwrap();
    cx.update_window(handle.into(), |_, window, cx| window.input("엘소", cx))
        .unwrap();
    cx.run_until_parked();
    switch(cx, "c");
    assert_eq!(target(cx).as_deref(), Some("b"), "쓰기 시작한 프로필");
}

/// 기존 숫자 칸 ↑↓ 범위 (`#loot-count`·`#manual-seed-amount min=1`)
#[gpui_kit::test]
fn number_fields_step_like_the_original(cx: &mut TestAppContext) {
    setup(cx);
    let (_, view) = open(cx);
    view.read_with(cx, |v, cx| {
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.loot_count, cx),
            Some(crate::widgets::number_keys::Range::new(Some(1.), None, 1.0))
        );
        assert_eq!(
            crate::widgets::number_keys::range_of(&v.seed_amount, cx),
            Some(crate::widgets::number_keys::Range::new(Some(1.), None, 1.0))
        );
    });
}
