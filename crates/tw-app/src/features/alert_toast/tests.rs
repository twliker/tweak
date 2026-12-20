//! 알림 토스트 GPUI 테스트 (가짜 일지, 임시 기기 설정, 고정 시계. 소리 출력은 설치하지 않는다).

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, ElementId, TestAppContext};
use serde_json::json;
use tw_core::alert_toast::{
    DUPLICATE_LABEL, FAILED_HINT, ON_OVERLAY_KEY, Record, Request, SAVED_LABEL,
};
use tw_core::launcher::LauncherMode;
use tw_core::local_time::FixedOffset;
use tw_store::diary::{
    ActivityKind, ActivityLog, DiaryData, DiaryEntry, LootHistoryRow, MonthlyStatistics,
    MonthlySummary, ProfileFilter,
};

use super::{OVERLAY_ID, SIDE_ID, Spot, spot};
use crate::alert_toast::{self, ToastBoard};
use crate::device_settings::DeviceSettings;
use crate::diary_source::{DiarySource, DiarySourceHandle};
use crate::feature::{FeatureId, FeatureRegistry};
use crate::features;
use crate::game_model::GameModel;
use crate::launcher_board::LauncherBoard;
use crate::recording::{self, ProfileRow, RecordingModel};
use crate::window_registry::WindowRegistry;

static NEXT: AtomicUsize = AtomicUsize::new(0);

/// 2026-12-09 14:35 (UTC 기준 시계, 지역 시각 차이 0)
const NOW: i64 = 1_796_774_400_000 / 86_400_000 * 86_400_000 + (14 * 60 + 35) * 60_000;
const UNUSED: &str = "이 테스트에서 쓰지 않음";

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// (날짜, 시각, 종류, 내용, 프로필)
type Added = (String, String, ActivityKind, String, Option<String>);

#[derive(Default)]
struct Diary {
    profiles: bool,
    logs: RefCell<Vec<ActivityLog>>,
    added: RefCell<Vec<Added>>,
}

fn log(content: &str) -> ActivityLog {
    ActivityLog {
        id: 7,
        date: "2026-12-09".into(),
        kind: "boss".into(),
        content: content.into(),
        time: "12:00:00".into(),
        amount: 0,
        source: "manual".into(),
        profile_id: None,
        record_uuid: None,
        record_device_id: None,
        record_session_id: None,
        source_file_id: None,
        source_offset: None,
        legacy_review: false,
        legacy_gold_review: false,
    }
}

impl DiarySource for Diary {
    fn profiles_enabled(&self) -> bool {
        self.profiles
    }
    fn month(
        &self,
        _: &str,
        _: &ProfileFilter,
    ) -> Result<(Vec<DiaryEntry>, MonthlySummary), String> {
        Err(UNUSED.into())
    }
    fn day(&self, _: &str, _: &ProfileFilter) -> Result<DiaryData, String> {
        Ok(DiaryData {
            diary: DiaryEntry::default(),
            homework_logs: Vec::new(),
            activity_logs: self.logs.borrow().clone(),
        })
    }
    fn statistics(&self, _: &str, _: &ProfileFilter) -> Result<MonthlyStatistics, String> {
        Err(UNUSED.into())
    }
    fn revenue(&self, _: &str, _: &ProfileFilter) -> Result<Vec<(String, i64)>, String> {
        Err(UNUSED.into())
    }
    fn loot_history(
        &self,
        _: &str,
        _: &str,
        _: &ProfileFilter,
    ) -> Result<Vec<LootHistoryRow>, String> {
        Err(UNUSED.into())
    }
    /// 같은 내용이 있으면 저장하지 않는다 (기존 DB의 중복 검사처럼).
    fn add_activity(
        &self,
        date: &str,
        time: &str,
        kind: ActivityKind,
        content: &str,
        _: i64,
        profile: Option<&str>,
    ) -> Result<i64, String> {
        if self.logs.borrow().iter().any(|l| l.content == content) {
            return Err("저장하지 못했습니다.".into());
        }
        self.added.borrow_mut().push((
            date.into(),
            time.into(),
            kind,
            content.into(),
            profile.map(String::from),
        ));
        self.logs.borrow_mut().push(log(content));
        Ok(100 + self.added.borrow().len() as i64)
    }
    fn remove_activity(&self, _: i64) -> Result<bool, String> {
        Err(UNUSED.into())
    }
}

struct Setup {
    diary: Rc<Diary>,
    clock: Rc<Cell<i64>>,
    _dir: Dir,
}

fn setup(cx: &mut TestAppContext, profiles: bool) -> Setup {
    let dir = std::env::temp_dir().join(format!(
        "tweak-alert-toast-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ));
    let _ = std::fs::remove_dir_all(&dir); // 지난 실행이 남긴 폴더를 지운다 (같은 프로세스 번호 재사용 대비)
    std::fs::create_dir_all(&dir).unwrap();
    let diary = Rc::new(Diary {
        profiles,
        ..Default::default()
    });
    let clock = Rc::new(Cell::new(NOW));
    let (d, c, data) = (diary.clone(), clock.clone(), dir.clone());
    cx.update(|cx| {
        gpui_kit::init(cx);
        recording::init_without_engine(cx);
        GameModel::init(cx);
        WindowRegistry::init(cx);
        DeviceSettings::init(&data, cx);
        LauncherBoard::init(cx);
        let mut registry = FeatureRegistry::default();
        features::register_all(&mut registry);
        cx.set_global(registry);
        cx.set_global(DiarySourceHandle(d));
        ToastBoard::global(cx).update(cx, |b, _| {
            b.clock = Rc::new(move || c.get());
            b.local = Rc::new(FixedOffset(0));
        });
    });
    Setup {
        diary,
        clock,
        _dir: Dir(dir),
    }
}

fn sync(cx: &mut TestAppContext) {
    cx.update(features::sync_overlays);
    cx.run_until_parked();
}

fn is_open(cx: &mut TestAppContext, id: FeatureId) -> bool {
    cx.update(|cx| cx.global::<WindowRegistry>().is_open(id))
}

fn show(cx: &mut TestAppContext, request: Request) -> usize {
    cx.update(|cx| alert_toast::show(request, cx))
        .expect("토스트") as usize
}

/// 열린 토스트 창 (사이드바 쪽·게임 화면 쪽 중 열린 것 하나)
fn window(cx: &mut TestAppContext) -> AnyWindowHandle {
    let windows = cx.update(|cx| cx.windows());
    windows
        .into_iter()
        .find(|h| has(cx, *h, "alert-toasts"))
        .expect("토스트 창")
}

fn has(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) -> bool {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

fn click(cx: &mut TestAppContext, h: AnyWindowHandle, id: impl Into<ElementId>) {
    let id = id.into();
    cx.update_window(h, |_, window, cx| {
        window.render_frame(cx);
        window.click(id, cx);
    })
    .unwrap();
    cx.run_until_parked();
}

fn record_state(cx: &mut TestAppContext, id: usize) -> Option<(Record, Option<String>, i64)> {
    cx.update(|cx| {
        ToastBoard::global(cx)
            .read(cx)
            .toasts
            .get(id as u64)
            .map(|t| (t.record, t.note.clone(), t.expires_at))
    })
}

fn revision(cx: &mut TestAppContext) -> u64 {
    cx.update(|cx| RecordingModel::global(cx).read(cx).diary_revision)
}

#[gpui_kit::test]
fn side_toasts_merge_close_and_expire(cx: &mut TestAppContext) {
    let s = setup(cx, false);
    assert_eq!(cx.update(|cx| spot(cx)), Spot::Side { left: false });
    sync(cx);
    assert!(!is_open(cx, SIDE_ID));
    let a = show(cx, Request::message("[경고] 물약 30초 남음"));
    assert_eq!(show(cx, Request::message("[경고] 물약 30초 남음")), a);
    sync(cx);
    assert!(is_open(cx, SIDE_ID));
    assert!(!is_open(cx, OVERLAY_ID));
    let h = window(cx);
    assert!(has(cx, h, ("toast-name", a)));
    assert!(has(cx, h, ("toast-repeat", a)));
    // 문구 알림에는 일지 기록 단추가 없다
    assert!(!has(cx, h, ("toast-record", a)));
    click(cx, h, ("toast-close", a));
    // 0.3초 동안 누를 수 없는 채로 사라진 뒤 닫힌다
    assert!(has(cx, h, ("toast-name", a)));
    assert!(!has(cx, h, ("toast-close", a)));
    s.clock.set(NOW + 300);
    cx.update(alert_toast::tick);
    sync(cx);
    assert!(!is_open(cx, SIDE_ID));
    s.clock.set(NOW);

    // 5초가 지나면 닫힌다
    show(cx, Request::message("커스텀"));
    s.clock.set(NOW + 4_999);
    cx.update(alert_toast::tick);
    assert!(cx.update(|cx| alert_toast::any(cx)));
    s.clock.set(NOW + 5_000);
    cx.update(alert_toast::tick);
    assert!(cx.update(|cx| alert_toast::any(cx)));
    s.clock.set(NOW + 5_300);
    cx.update(alert_toast::tick);
    assert!(!cx.update(|cx| alert_toast::any(cx)));
    sync(cx);
    assert!(!is_open(cx, SIDE_ID));
}

#[gpui_kit::test]
fn scam_card_shows_reason_and_closes(cx: &mut TestAppContext) {
    let _s = setup(cx, false);
    let a = show(cx, Request::scam(true, "선입금 요구\n둘째 줄", ""));
    // 같은 판정 카드도 합치지 않는다
    let b = show(cx, Request::scam(true, "선입금 요구", ""));
    assert_ne!(a, b);
    sync(cx);
    let h = window(cx);
    assert!(has(cx, h, ("toast-scam-reason", a)));
    assert!(!has(cx, h, ("toast-record", a)));
    click(cx, h, ("toast-close", a));
    assert!(!has(cx, h, ("toast-close", a)));
}

#[gpui_kit::test]
fn overlay_spot_is_read_only(cx: &mut TestAppContext) {
    // 임시 폴더가 테스트 끝까지 살아 있어야 한다 (바로 버리면 지운 뒤 다시 써서 남는다).
    let _s = setup(cx, false);
    let set = |cx: &mut TestAppContext, key: &str, v: serde_json::Value| {
        cx.update(|cx| DeviceSettings::set(cx, key, Some(v)))
            .unwrap();
        cx.run_until_parked();
    };
    set(cx, "sidebarPosition", json!("left"));
    assert_eq!(cx.update(|cx| spot(cx)), Spot::Side { left: true });
    set(cx, ON_OVERLAY_KEY, json!(true));
    assert_eq!(cx.update(|cx| spot(cx)), Spot::Overlay);
    set(cx, ON_OVERLAY_KEY, json!(false));
    set(cx, "sidebarPosition", json!("dock"));
    assert_eq!(
        cx.update(|cx| LauncherBoard::global(cx).read(cx).mode()),
        LauncherMode::DockBottom
    );
    assert_eq!(cx.update(|cx| spot(cx)), Spot::Overlay);

    let boss = show(cx, Request::boss("골론", "12:00", 0, false));
    sync(cx);
    assert!(is_open(cx, OVERLAY_ID));
    assert!(!is_open(cx, SIDE_ID));
    let h = window(cx);
    assert!(has(cx, h, ("toast-name", boss)));
    // 게임 화면 쪽은 닫기·일지 기록 단추가 없다
    assert!(!has(cx, h, ("toast-close", boss)));
    assert!(!has(cx, h, ("toast-record", boss)));
}

#[gpui_kit::test]
fn boss_toast_records_kill(cx: &mut TestAppContext) {
    let s = setup(cx, false);
    let boss = show(cx, Request::boss("골론", "12:00", 0, false));
    let before = show(cx, Request::boss("아칸", "14:30", 5, false));
    let done = show(cx, Request::boss("스페르첸드", "13:00", 0, true));
    sync(cx);
    let h = window(cx);
    assert!(has(cx, h, ("toast-record", boss)));
    // 이미 기록된 보스는 누를 수 없다
    assert_eq!(record_state(cx, done).unwrap().0, Record::Duplicate);
    click(cx, h, ("toast-record", done));
    assert!(s.diary.added.borrow().is_empty());

    click(cx, h, ("toast-record", boss));
    assert_eq!(
        s.diary.added.borrow().as_slice(),
        &[(
            "2026-12-09".into(),
            "12:00:00".into(),
            ActivityKind::Boss,
            "[골론] 12:00 스폰 처치 완료".into(),
            None
        )]
    );
    let (state, note, expires) = record_state(cx, boss).unwrap();
    assert_eq!(state.label(), SAVED_LABEL);
    assert_eq!(note, None);
    assert_eq!(expires, NOW + 1_000);
    assert_eq!(revision(cx), 1);

    // 같은 내용이 이미 있으면 "이미 기록됨!"
    s.diary
        .logs
        .borrow_mut()
        .push(log("[아칸] 14:30 스폰 처치 완료"));
    click(cx, h, ("toast-record", before));
    let (state, _, expires) = record_state(cx, before).unwrap();
    assert_eq!(state.label(), DUPLICATE_LABEL);
    assert_eq!(expires, NOW + 1_500);
    assert_eq!(s.diary.added.borrow().len(), 1);
    assert_eq!(revision(cx), 1);
}

#[gpui_kit::test]
fn boss_toast_records_to_profile(cx: &mut TestAppContext) {
    let s = setup(cx, true);
    let boss = show(cx, Request::boss("아칸", "14:30", 0, false));
    sync(cx);
    let h = window(cx);
    // 프로필을 고르기 전에는 실패 안내, 다시 누를 수 있다
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.active = None;
            cx.notify();
        })
    });
    click(cx, h, ("toast-record", boss));
    let (state, note, _) = record_state(cx, boss).unwrap();
    assert_eq!(state, Record::Failed);
    assert_eq!(note.as_deref(), Some(FAILED_HINT));
    assert!(has(cx, h, ("toast-note", boss)));
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.profiles = vec![ProfileRow {
                id: "p1".into(),
                name: "본캐".into(),
                server: Some(7),
            }];
            m.active = Some("p1".into());
            m.selection_required = false;
            cx.notify();
        })
    });
    click(cx, h, ("toast-record", boss));
    assert_eq!(s.diary.added.borrow()[0].4.as_deref(), Some("p1"));
    let (state, note, _) = record_state(cx, boss).unwrap();
    assert_eq!(state, Record::Saved);
    assert_eq!(
        note.as_deref(),
        Some("본캐 · 하이아칸에 기록되어 있습니다.")
    );
}

/// 토스트 안에서 기록할 프로필을 고르면 그 프로필에 남긴다. 기록할 프로필이 없으면 "프로필 관리"를 보인다.
#[gpui_kit::test]
fn boss_toast_picks_profile(cx: &mut TestAppContext) {
    let s = setup(cx, true);
    let boss = show(cx, Request::boss("아칸", "14:30", 0, false));
    sync(cx);
    let h = window(cx);
    assert!(has(cx, h, ("toast-target-card", boss)));
    assert!(has(cx, h, ("toast-profiles", boss)), "기록할 프로필이 없다");
    cx.update(|cx| {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.profiles = vec![
                ProfileRow {
                    id: "p1".into(),
                    name: "본캐".into(),
                    server: Some(7),
                },
                ProfileRow {
                    id: "p2".into(),
                    name: "부캐".into(),
                    server: Some(16),
                },
            ];
            m.active = Some("p1".into());
            m.selection_required = false;
            cx.notify();
        })
    });
    assert!(!has(cx, h, ("toast-profiles", boss)));
    click(cx, h, ("toast-target", boss));
    click(cx, h, ("toast-target-option", 1usize));
    click(cx, h, ("toast-record", boss));
    assert_eq!(s.diary.added.borrow()[0].4.as_deref(), Some("p2"));
    let (state, note, _) = record_state(cx, boss).unwrap();
    assert_eq!(state, Record::Saved);
    assert!(note.unwrap().starts_with("부캐 · 네냐플"));
}

#[gpui_kit::test]
fn login_toast_opens_the_cloud_settings(cx: &mut TestAppContext) {
    let _s = setup(cx, false);
    let id = show(cx, Request::google_login());
    sync(cx);
    let h = window(cx);
    assert!(!has(cx, h, ("toast-record", id)));
    click(cx, h, ("toast-login", id));
    assert!(is_open(cx, features::settings::ID));
    assert!(!has(cx, h, ("toast-login", id)));
}

#[gpui_kit::test]
fn missed_logs_toast_opens_the_log_restore_page(cx: &mut TestAppContext) {
    let _s = setup(cx, false);
    let id = show(cx, Request::missed_logs(3));
    sync(cx);
    let h = window(cx);
    assert!(!has(cx, h, ("toast-record", id)));
    assert!(!has(cx, h, ("toast-login", id)));
    click(cx, h, ("toast-missed-logs", id));
    assert!(is_open(cx, features::settings::ID));
    assert!(!has(cx, h, ("toast-missed-logs", id)));
    let page = std::rc::Rc::new(std::cell::Cell::new(""));
    let seen = page.clone();
    cx.update(|cx| {
        crate::window_registry::WindowRegistry::open_with::<features::settings::SettingsView>(
            features::settings::ID,
            cx,
            move |v, _, _| seen.set(v.place.1.id),
        )
    })
    .unwrap();
    assert_eq!(page.get(), "log-restore");
}

/// 긴 문구도 카드(300) 안에서 줄을 바꿔 오른쪽으로 넘치지 않는다.
#[gpui_kit::test]
fn long_message_wraps_inside_card(cx: &mut TestAppContext) {
    let _s = setup(cx, false);
    let a = show(
        cx,
        Request::message(
            "어비스 심층Ⅱ 클리어 0:20\n지난 판 0:17 · 최고 0:15 · 최근 7일 평균 0:17 (3판) · 아주 긴 덧붙임 문구",
        ),
    );
    sync(cx);
    let h = window(cx);
    let (card, text) = cx
        .update_window(h, |_, window, cx| {
            window.render_frame(cx);
            (
                window.find(("toast", a)).bounds(),
                window.find(("toast-name", a)).bounds(),
            )
        })
        .unwrap();
    assert!(text.right() <= card.right(), "{text:?} / {card:?}");
    // 넘치지 않고 여러 줄이 된다.
    assert!(text.size.height > gpui_kit::px(40.), "{text:?}");
}
