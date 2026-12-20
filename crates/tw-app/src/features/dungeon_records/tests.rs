//! 던전 클리어 기록 창 GPUI 테스트 (엔진 없이 메모리 기록, 이 PC 설정은 임시 폴더).

use gpui_kit::test::TestWindowExt as _;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, SharedString, TestAppContext};
use serde_json::json;
use tw_core::dungeon_timer::Record;
use tw_core::launcher::MenuAction;

use super::{DungeonRecordsView, ID};
use crate::alert_toast::ToastBoard;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureRegistry;
use crate::features;
use crate::launcher_board::{Target, menu_target};
use crate::recording::{self, now_ms};
use crate::window_registry::WindowRegistry;

const MIN: i64 = 60_000;

fn rec(dungeon: &str, ended_ms: i64, duration_ms: i64) -> Record {
    Record {
        dungeon: dungeon.into(),
        ended_ms,
        duration_ms,
        splits: Vec::new(),
    }
}

/// 시험마다 다른 빈 폴더 (끝나면 지운다)
struct Dir(std::path::PathBuf);

impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn setup(cx: &mut TestAppContext, records: Vec<Record>) -> Dir {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let path = std::env::temp_dir().join(format!(
        "tweak-dungeon-records-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&path);
    std::fs::create_dir_all(&path).unwrap();
    let data = path.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        WindowRegistry::init(cx);
        DeviceSettings::init(&data, cx);
        ToastBoard::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        crate::dungeon_timer::save(&records, cx);
    });
    Dir(path)
}

fn open(cx: &mut TestAppContext) -> (AnyWindowHandle, Entity<DungeonRecordsView>) {
    cx.update(|cx| WindowRegistry::open(ID, cx)).unwrap();
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find_map(|h| {
            let root = h.downcast::<gpui_kit::base::Root>()?;
            root.update(cx, |root, _, _| {
                root.view().clone().downcast::<DungeonRecordsView>().ok()
            })
            .ok()
            .flatten()
            .map(|v| (h, v))
        })
        .expect("던전 기록 창")
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) {
    let id = SharedString::from(id.to_string());
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
        window.render_frame(cx);
    })
    .unwrap();
}

fn has(cx: &mut TestAppContext, h: AnyWindowHandle, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

#[gpui_kit::test]
fn menu_opens_records_with_filter_and_stats(cx: &mut TestAppContext) {
    assert_eq!(
        menu_target(MenuAction::ToggleDungeonRecords),
        Target::Feature(ID)
    );
    let now = now_ms();
    let _dir = setup(
        cx,
        vec![
            rec("apetiria", now - 3 * MIN, 12 * MIN),
            rec("apetiria", now - 2 * MIN, 10 * MIN),
            rec("shinjo", now - MIN, 15 * MIN),
        ],
    );
    let (h, v) = open(cx);
    assert!(has(cx, h, "stats-apetiria") && has(cx, h, "stats-shinjo"));
    assert!(has(cx, h, &format!("record-shinjo-{}", now - MIN)));
    assert!(!has(cx, h, "records-empty"));

    click(cx, h, "filter-apetiria");
    assert_eq!(cx.update(|cx| v.read(cx).filter), Some("apetiria"));
    assert!(has(cx, h, "stats-apetiria") && !has(cx, h, "stats-shinjo"));
    assert!(!has(cx, h, &format!("record-shinjo-{}", now - MIN)));
    click(cx, h, "filter-all");
    assert_eq!(cx.update(|cx| v.read(cx).filter), None);
}

#[gpui_kit::test]
fn delete_asks_first_and_new_runs_show_up(cx: &mut TestAppContext) {
    let now = now_ms();
    let _dir = setup(cx, vec![rec("joy", now - MIN, 5 * MIN)]);
    let (h, v) = open(cx);
    let row = format!("record-joy-{}", now - MIN);
    click(cx, h, &format!("{row}-delete"));
    assert!(has(cx, h, "delete-confirm"), "바로 지우지 않고 묻는다");
    click(cx, h, "delete-cancel");
    assert!(has(cx, h, &row) && !has(cx, h, "delete-confirm"));

    // 고른 던전의 기록을 다 지우면 전체로 돌아가고 빈 안내를 보인다
    click(cx, h, "filter-joy");
    click(cx, h, &format!("{row}-delete"));
    click(cx, h, "delete-confirm");
    assert!(cx.update(crate::dungeon_timer::load).is_empty());
    assert_eq!(cx.update(|cx| v.read(cx).filter), None);
    assert!(has(cx, h, "records-empty"));
    assert!(!has(cx, h, "records-disabled"));

    // 재는 중인 판과 새로 끝난 판은 1초 갱신으로 보인다
    let at = now_ms();
    cx.update(|cx| crate::dungeon_timer::feed(&["sorrow.start".to_string()], at - 30_000, cx));
    cx.update(|cx| v.update(cx, |v, cx| v.tick(cx)));
    assert!(has(cx, h, "running"));
    cx.update(|cx| crate::dungeon_timer::feed(&["sorrow.end".to_string()], at, cx));
    cx.update(|cx| v.update(cx, |v, cx| v.tick(cx)));
    assert!(!has(cx, h, "running"));
    assert!(has(cx, h, &format!("record-sorrow-{at}")));
}

#[gpui_kit::test]
fn empty_state_mentions_the_switch_when_off(cx: &mut TestAppContext) {
    let _dir = setup(cx, Vec::new());
    cx.update(|cx| {
        DeviceSettings::set(cx, crate::dungeon_timer::ENABLED_KEY, Some(json!(false))).unwrap()
    });
    let (h, _) = open(cx);
    assert!(has(cx, h, "records-empty") && has(cx, h, "records-disabled"));
}
