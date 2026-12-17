//! 채팅 에타 배지에 쓰는 랭킹 자료 (기존 `etaCacheManager`의 채팅 조회).
//!
//! 기능 계약
//! - 앱을 켜면 데이터 폴더에 저장해 둔 랭킹 자료를 읽고, 오늘(PC 날짜) 것이 아니면 새로 받아 저장한다
//!   (에타 랭킹 조회 창과 같은 자료·같은 [`crate::features::eta_ranking::EtaData`]).
//! - 매일 낮 12시가 지나면 한 번 새로 받는다(12시 넘어 켰으면 다음 날 12시부터). 받지 못하면 있던 자료를 그대로 쓴다.
//! - 채팅 보낸 사람이 내 서버(`userServer`) 자료에 앞뒤 공백을 뺀 똑같은 닉네임으로 있으면 그 레벨을 준다.

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::*;
use tw_core::tools::eta_ranking::{self as core, Index};

/// 낮 12시 갱신을 확인하는 간격
const NOON_CHECK: Duration = Duration::from_secs(60);

#[derive(Default)]
pub struct EtaLevels {
    pub index: Option<Arc<Index>>,
    /// 자료가 오늘 것인지
    pub fresh: bool,
    loading: bool,
    /// 낮 12시에 마지막으로 받은 날짜
    last_noon: Option<String>,
}

struct EtaLevelsHandle(Entity<EtaLevels>);

impl Global for EtaLevelsHandle {}

impl EtaLevels {
    pub fn init(cx: &mut App) {
        let entity = cx.new(|_| EtaLevels::default());
        cx.set_global(EtaLevelsHandle(entity));
    }

    pub fn global(cx: &App) -> Option<Entity<EtaLevels>> {
        cx.try_global::<EtaLevelsHandle>().map(|h| h.0.clone())
    }

    /// 받은 자료를 둔다.
    pub fn set(&mut self, index: Index, fresh: bool) {
        self.index = Some(Arc::new(index));
        self.fresh = fresh;
    }
}

/// 지금 자료
pub fn index(cx: &App) -> Option<Arc<Index>> {
    EtaLevels::global(cx)?.read(cx).index.clone()
}

/// 메모 창에 보일 (캐릭터, 레벨), 자료 기준일, 오늘 자료인지
pub fn info(
    server: u32,
    nickname: &str,
    cx: &App,
) -> (Option<(&'static str, f64)>, Option<String>, bool) {
    let Some(levels) = EtaLevels::global(cx) else {
        return (None, None, false);
    };
    let l = levels.read(cx);
    let Some(index) = &l.index else {
        return (None, None, false);
    };
    (
        index.find(server, nickname).map(|e| (e.character, e.level)),
        index.collect_date.clone(),
        l.fresh,
    )
}

/// 자료를 마련한다. `force`면 저장해 둔 자료가 오늘 것이어도 새로 받는다.
pub fn load(force: bool, cx: &mut App) {
    load_then(force, cx, |_, _| {});
}

/// [`load`]를 하고 받았는지를 알린다 (기존 에타 랭킹 창의 "채팅의 에타 배지 데이터 갱신" = `fetchRemoteData(true)`).
/// 이미 받는 중이면 아무것도 하지 않고 `false`를 돌려준다.
pub fn load_then(force: bool, cx: &mut App, done: impl FnOnce(bool, &mut App) + 'static) -> bool {
    let Some(levels) = EtaLevels::global(cx) else {
        return false;
    };
    if levels.read(cx).loading {
        return false;
    }
    levels.update(cx, |l, _| l.loading = true);
    let data = crate::features::eta_ranking::data(cx);
    let task = cx.background_spawn(async move {
        let loaded = crate::features::eta_ranking::load(&*data, force);
        (loaded, data.today())
    });
    cx.spawn(async move |cx| {
        let (loaded, today) = task.await;
        cx.update(|cx| {
            levels.update(cx, |l, cx| {
                l.loading = false;
                if let Some(snapshot) = loaded.snapshot {
                    let fresh = core::is_fresh(snapshot.collect_date.as_deref(), &today);
                    l.set(Index::new(snapshot), fresh);
                    cx.notify();
                }
                if let Some(e) = &loaded.error {
                    eprintln!("[ETA] 랭킹 자료를 받지 못했습니다: {e}");
                }
            });
            done(loaded.error.is_none(), cx);
        });
    })
    .detach();
    true
}

/// 앱 시작: 자료를 읽고 낮 12시 갱신을 건다.
pub fn start(cx: &mut App) {
    EtaLevels::init(cx);
    // 실행 확인(스모크)에서는 받지 않는다.
    if std::env::var("TWEAK_DISABLE_ETA_FETCH").as_deref() == Ok("1") {
        return;
    }
    load(false, cx);
    // 원본은 켤 때 다음 낮 12시에 갱신을 건다. 12시가 지난 뒤 켰으면 오늘은 다시 받지 않는다.
    let now = local_now();
    if now.hour >= 12
        && let Some(levels) = EtaLevels::global(cx)
    {
        levels.update(cx, |l, _| l.last_noon = Some(now.date_key()));
    }
    cx.spawn(async move |cx| {
        loop {
            cx.background_executor().timer(NOON_CHECK).await;
            cx.update(|cx| {
                let Some(levels) = EtaLevels::global(cx) else {
                    return;
                };
                let now = local_now();
                if core::noon_due(&now, levels.read(cx).last_noon.as_deref()) {
                    levels.update(cx, |l, _| l.last_noon = Some(now.date_key()));
                    load(true, cx);
                }
            });
        }
    })
    .detach();
}

#[cfg(windows)]
fn local_now() -> tw_core::local_time::LocalDateTime {
    tw_core::local_time::to_local(&tw_win32::SystemLocalOffset, crate::recording::now_ms())
}

#[cfg(not(windows))]
fn local_now() -> tw_core::local_time::LocalDateTime {
    tw_core::local_time::to_local(
        &tw_core::local_time::FixedOffset::KST,
        crate::recording::now_ms(),
    )
}

#[cfg(test)]
mod tests {
    use super::{EtaLevels, index, info, load, load_then};
    use crate::features::eta_ranking::{EtaData, EtaDataHandle};
    use gpui_kit::TestAppContext;
    use std::sync::{Arc, Mutex};
    use tw_core::tools::eta_ranking::{Record, Snapshot};

    struct Fake {
        cached: Option<Snapshot>,
        download: Mutex<Vec<Result<String, String>>>,
    }

    impl EtaData for Fake {
        fn today(&self) -> String {
            "2026-12-12".into()
        }
        fn cached(&self) -> Option<Snapshot> {
            self.cached.clone()
        }
        fn download(&self) -> Result<String, String> {
            self.download
                .lock()
                .unwrap()
                .pop()
                .unwrap_or(Err("없음".into()))
        }
        fn save(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    fn snapshot(date: &str, level: f64) -> Snapshot {
        Snapshot {
            collect_date: Some(date.into()),
            records: vec![Record {
                server: 7,
                character_code: Some(1),
                nickname: "앨리스".into(),
                level,
                essence: 0.0,
            }],
        }
    }

    #[gpui_kit::test]
    fn loads_cache_then_falls_back_when_download_fails(cx: &mut TestAppContext) {
        cx.update(|cx| {
            EtaLevels::init(cx);
            cx.set_global(EtaDataHandle(Arc::new(Fake {
                cached: Some(snapshot("2026-12-01 08:00:00", 42.0)),
                download: Mutex::new(vec![Err("끊김".into())]),
            })));
            load(false, cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            // 오늘 자료가 아니고 받지 못해서 저장해 둔 자료를 쓴다.
            let index = index(cx).unwrap();
            assert_eq!(index.find(7, "앨리스").map(|e| e.level), Some(42.0));
            assert!(index.find(16, "앨리스").is_none());
            let (rank, date, fresh) = info(7, "앨리스", cx);
            assert_eq!(rank, Some(("보리스", 42.0)));
            assert_eq!(date.as_deref(), Some("2026-12-01 08:00:00"));
            assert!(!fresh);
        });
    }

    #[gpui_kit::test]
    fn forced_refresh_reports_result_and_ignores_second_click(cx: &mut TestAppContext) {
        let results = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        cx.update(|cx| {
            EtaLevels::init(cx);
            // 오늘 자료가 있어도 새로 받으려 하고, 받지 못하면 실패를 알린다.
            cx.set_global(EtaDataHandle(Arc::new(Fake {
                cached: Some(snapshot("2026-12-12 08:00:00", 77.0)),
                download: Mutex::new(vec![Err("끊김".into())]),
            })));
            let r = results.clone();
            assert!(load_then(true, cx, move |ok, _| r.borrow_mut().push(ok)));
            // 받는 중에 또 누르면 시작하지 않는다.
            assert!(!load_then(true, cx, |_, _| panic!(
                "두 번째는 시작하지 않는다"
            )));
        });
        cx.run_until_parked();
        assert_eq!(*results.borrow(), vec![false]);
    }

    #[gpui_kit::test]
    fn uses_fresh_cache_without_download(cx: &mut TestAppContext) {
        cx.update(|cx| {
            EtaLevels::init(cx);
            cx.set_global(EtaDataHandle(Arc::new(Fake {
                cached: Some(snapshot("2026-12-12 08:00:00", 77.0)),
                download: Mutex::new(Vec::new()),
            })));
            load(false, cx);
        });
        cx.run_until_parked();
        cx.update(|cx| {
            assert_eq!(
                index(cx).unwrap().find(7, " 앨리스").map(|e| e.level),
                Some(77.0)
            );
            assert!(info(7, "x", cx).2);
        });
    }
}
