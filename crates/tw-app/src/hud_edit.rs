//! 게임 위 HUD 위치 편집 상태 (기존 `gameOverlayEditSession.ts`, `game-overlay/edit-mode.ts`,
//! `settings.html`의 `startHudEditMode`·`stopHudEditMode`·`resetHudPositionsToDefault`).
//!
//! 기능 계약
//! - 게임 위 HUD(고정 메모·오늘의 요약·경험치·어벤던로드·발굴지·버프)는 평소 늘 마우스가 통과한다.
//!   전역 클릭 투과(Ctrl+Shift+T)는 채팅 창·브라우저 오버레이만 바꾼다.
//! - 환경 설정 › HUD 위치의 "위치 설정 시작"으로만 옮길 수 있다. 게임 창이 없거나 전체 숨김이면 시작하지 않는다.
//! - 편집하는 동안 HUD를 모두 보이고(내용이 없으면 자리만), 끌어 옮긴다. "모서리 맞춤"(기본 켬)이면 맞춘다.
//! - 끄는 자리는 저장할 때까지 초안으로만 둔다. 편집 중 다른 곳(설정 공유 등)에서 저장한 자리가 바뀌어도 초안은 그대로다.
//! - 저장하면 초안을 남긴다. 저장하지 못하면 초안과 편집을 유지하고 알린다.
//! - 취소·설정 창 닫기·위치 초기화·게임 창 잃음은 초안을 버리고 지금 저장된 자리로 돌아간다.
//! - 알림 위치 편집과 함께 하지 않는다.

use std::collections::BTreeMap;
use std::time::Duration;

use gpui_kit::*;
use serde_json::Value;
use tw_core::RelativePosition;
use tw_core::app_behavior::FIXED_POSITIONS_KEY;
use tw_core::game_mode::WindowMode;

use crate::app_settings::AppSettings;
use crate::device_settings::DeviceSettings;
use crate::feature::FeatureId;
use crate::features::{
    abandoned_hud, buff_hud, digsite_hud, pinned_note, today_summary, xp_widget,
};
use crate::game_model::GameModelHandle;
use tw_core::GameEvent;

/// 게임을 켜지 않았을 때 (기존 안내 글)
pub const NOT_RUNNING: &str = "테일즈위버가 실행 중일 때만 게임 오버레이 위치를 설정할 수 있습니다. 게임을 먼저 실행해 주세요.";
/// 도구 줄 처음 글
pub const START_TEXT: &str = "이동할 HUD를 선택하세요";

/// 편집하는 HUD와 이름표 (기존 `HUD_ITEMS` 순서)
pub const HUDS: [(FeatureId, &str); 6] = [
    (pinned_note::HUD_ID, "📝 고정 메모"),
    (today_summary::ID, "📋 오늘의 요약 HUD"),
    (xp_widget::ID, "📈 경험치 HUD"),
    (abandoned_hud::ID, "💎 어벤던로드 HUD"),
    (digsite_hud::ID, "⛏️ 발굴지 현황 HUD"),
    (buff_hud::ID, "🧪 버프 HUD"),
];

/// HUD 창 안에서 실제 HUD 카드가 그려진 자리 (창 기준 논리 픽셀).
/// HUD 창은 내용보다 크므로, 편집 테두리는 창이 아니라 이 자리에 두른다 (기존 `.hud-draggable`).
#[derive(Default)]
struct CardBounds(std::collections::HashMap<FeatureId, Bounds<Pixels>>);

impl Global for CardBounds {}

/// HUD 카드를 감싸 그 자리를 남긴다. 자리가 바뀌면 창을 다시 그린다.
pub fn card(feature: FeatureId, content: impl IntoElement) -> Div {
    div().relative().child(content).child(
        canvas(
            move |bounds, window, cx| {
                let map = &mut cx.default_global::<CardBounds>().0;
                if map.get(&feature) != Some(&bounds) {
                    map.insert(feature, bounds);
                    window.refresh();
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .inset_0(),
    )
}

/// 마지막으로 그린 HUD 카드 자리. 크기가 없으면 `None`.
pub fn card_bounds(feature: FeatureId, cx: &App) -> Option<Bounds<Pixels>> {
    cx.try_global::<CardBounds>()?
        .0
        .get(&feature)
        .copied()
        .filter(|b| b.size.width > px(0.) && b.size.height > px(0.))
}

/// HUD 이름표
pub fn label(feature: FeatureId) -> &'static str {
    HUDS.iter()
        .find(|(id, _)| *id == feature)
        .map_or("HUD", |(_, l)| l)
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Saved,
    /// 기본 위치로 초기화됨 (기존 배지, 3초)
    Reset,
}

/// 편집 시작 때 자리 (취소하면 되돌린다)
#[derive(Clone, Default)]
struct Snapshot {
    windowed: BTreeMap<String, RelativePosition>,
    fullscreen: BTreeMap<String, RelativePosition>,
    fixed: BTreeMap<String, Value>,
}

impl Snapshot {
    fn of(&self, mode: WindowMode) -> &BTreeMap<String, RelativePosition> {
        match mode {
            WindowMode::Windowed => &self.windowed,
            _ => &self.fullscreen,
        }
    }
    fn of_mut(&mut self, mode: WindowMode) -> &mut BTreeMap<String, RelativePosition> {
        match mode {
            WindowMode::Windowed => &mut self.windowed,
            _ => &mut self.fullscreen,
        }
    }
}

/// 저장하지 못했을 때 (기존 `#hud-edit-error`)
pub const SAVE_FAILED: &str = "저장하지 못했습니다. 위치를 유지했습니다. 다시 저장해 주세요.";

/// 설정 카드에 보이는 저장 실패 글
const CARD_SAVE_FAILED: &str = "저장하지 못했습니다. 편집 중인 위치를 유지합니다.";

/// 끄는 동안 맞춘 기준선 (세로 x, 가로 y). 게임 왼쪽 위 기준 물리 픽셀.
pub type Guides = Option<(Option<i32>, Option<i32>)>;

pub struct Edit {
    pub snap: bool,
    /// 도구 줄 왼쪽 글 (고른 HUD 이름)
    pub selection: SharedString,
    /// 끄는 중인 HUD
    pub dragging: Option<FeatureId>,
    /// 끄는 동안 맞춘 기준선 (게임 왼쪽 위 기준 물리 픽셀, 기존 `.hud-snap-guide`)
    pub guides: Guides,
    /// 저장하지 못한 까닭 (도구 줄에 보인다)
    pub error: Option<SharedString>,
    /// 저장하기 전의 자리
    draft: Snapshot,
}

#[derive(Default)]
pub struct HudBoard {
    pub edit: Option<Edit>,
    pub status: Status,
    /// 설정 카드에 보일 실패 글
    pub error: Option<SharedString>,
    status_timer: Option<Task<()>>,
    _game: Option<Subscription>,
}

struct HudBoardHandle(Entity<HudBoard>);

impl Global for HudBoardHandle {}

type Cx<'a> = Context<'a, HudBoard>;

fn snapshot(cx: &App) -> Snapshot {
    let mut s = Snapshot::default();
    if let Some(settings) = AppSettings::try_get(cx) {
        for (id, _) in HUDS {
            if let Some(p) = settings.positions.get(id.0) {
                s.windowed.insert(id.0.into(), *p);
            }
            if let Some(p) = settings.fullscreen_positions.get(id.0) {
                s.fullscreen.insert(id.0.into(), *p);
            }
        }
    }
    if let Some(map) =
        DeviceSettings::get(cx, FIXED_POSITIONS_KEY).and_then(|v| v.as_object().cloned())
    {
        for (id, _) in HUDS {
            if let Some(v) = map.get(id.0) {
                s.fixed.insert(id.0.into(), v.clone());
            }
        }
    }
    s
}

/// HUD 자리를 `snapshot`대로 저장한다 (없는 자리는 지워 기본 위치로).
fn store(snapshot: &Snapshot, cx: &mut App) -> Result<(), String> {
    let now = self::snapshot(cx);
    if AppSettings::try_get(cx).is_some()
        && (now.windowed != snapshot.windowed || now.fullscreen != snapshot.fullscreen)
    {
        let s = snapshot.clone();
        AppSettings::update(cx, move |settings| {
            for (id, _) in HUDS {
                match s.windowed.get(id.0) {
                    Some(p) => settings.positions.insert(id.0.into(), *p),
                    None => settings.positions.remove(id.0),
                };
                match s.fullscreen.get(id.0) {
                    Some(p) => settings.fullscreen_positions.insert(id.0.into(), *p),
                    None => settings.fullscreen_positions.remove(id.0),
                };
            }
        });
        if let Some(e) = AppSettings::last_save_error(cx) {
            return Err(e.to_string());
        }
    }
    let mut map = DeviceSettings::get(cx, FIXED_POSITIONS_KEY)
        .and_then(|v| v.as_object().cloned())
        .unwrap_or_default();
    let before = map.clone();
    for (id, _) in HUDS {
        match snapshot.fixed.get(id.0) {
            Some(v) => map.insert(id.0.into(), v.clone()),
            None => map.remove(id.0),
        };
    }
    if map != before {
        let value = (!map.is_empty()).then_some(Value::Object(map));
        DeviceSettings::set(cx, FIXED_POSITIONS_KEY, value)?;
    }
    Ok(())
}

fn is_hud(feature: &str) -> bool {
    HUDS.iter().any(|(id, _)| id.0 == feature)
}

/// 편집 중인 HUD의 초안에서 읽는다. 편집 중이 아니거나 편집하지 않는 창이면 `None`.
fn read_draft<T>(cx: &App, feature: &str, read: impl FnOnce(&Snapshot) -> T) -> Option<T> {
    if !is_hud(feature) {
        return None;
    }
    let board = &cx.try_global::<HudBoardHandle>()?.0;
    board.read(cx).edit.as_ref().map(|e| read(&e.draft))
}

/// 편집 중인 HUD면 초안에 쓰고 true.
fn write_draft(cx: &mut App, feature: &str, write: impl FnOnce(&mut Snapshot)) -> bool {
    if !is_hud(feature) || !editing(cx) {
        return false;
    }
    HudBoard::global(cx).update(cx, |b, _| {
        if let Some(e) = &mut b.edit {
            write(&mut e.draft);
        }
    });
    true
}

/// 초안의 게임 기준 자리 (`Some(None)`은 기본 위치)
pub fn draft_position(
    cx: &App,
    feature: &str,
    mode: WindowMode,
) -> Option<Option<RelativePosition>> {
    read_draft(cx, feature, |s| s.of(mode).get(feature).copied())
}

pub fn set_draft_position(
    cx: &mut App,
    feature: &str,
    mode: WindowMode,
    at: RelativePosition,
) -> bool {
    write_draft(cx, feature, |s| {
        s.of_mut(mode).insert(feature.to_string(), at);
    })
}

/// 초안의 화면 자리 (게임창 따라가기를 끈 동안)
pub fn draft_fixed(cx: &App, feature: &str) -> Option<Option<Value>> {
    read_draft(cx, feature, |s| s.fixed.get(feature).cloned())
}

pub fn set_draft_fixed(cx: &mut App, feature: &str, at: Value) -> bool {
    write_draft(cx, feature, |s| {
        s.fixed.insert(feature.to_string(), at);
    })
}

impl HudBoard {
    pub fn global(cx: &mut App) -> Entity<Self> {
        if let Some(h) = cx.try_global::<HudBoardHandle>() {
            return h.0.clone();
        }
        let board = cx.new(|cx: &mut Cx| {
            let model = cx.try_global::<GameModelHandle>().map(|h| h.0.clone());
            Self {
                _game: model.map(|m| {
                    cx.subscribe(&m, |this: &mut Self, _, e: &GameEvent, cx| {
                        if matches!(e, GameEvent::Lost) {
                            this.cancel(cx);
                        }
                    })
                }),
                ..Default::default()
            }
        });
        cx.set_global(HudBoardHandle(board.clone()));
        // 감시 루프가 창 열고 닫기를 바로 맞추게 깨운다.
        cx.observe(&board, |_, _| crate::platform::wake()).detach();
        board
    }

    /// 편집을 시작한다. 게임 창이 없거나 전체 숨김이면 까닭을 남기고 시작하지 않는다.
    pub fn start(&mut self, cx: &mut Cx) {
        if self.edit.is_some() {
            return;
        }
        let running = cx
            .try_global::<GameModelHandle>()
            .is_some_and(|h| h.0.read(cx).game.is_some());
        self.show(Status::Idle, cx);
        if !running || crate::all_windows::hidden(cx) {
            self.error = Some(NOT_RUNNING.into());
            return;
        }
        // 알림 위치 편집과 함께 하지 않는다 (기존 `cancelNotificationEdit`).
        crate::notification_edit::cancel(cx);
        self.edit = Some(Edit {
            snap: true,
            selection: START_TEXT.into(),
            dragging: None,
            guides: None,
            error: None,
            draft: snapshot(cx),
        });
        crate::zorder_windows::request();
        cx.notify();
    }

    fn show(&mut self, status: Status, cx: &mut Cx) {
        self.status = status;
        self.error = None;
        self.status_timer = (status != Status::Idle).then(|| {
            cx.spawn(async move |this, cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(3_000))
                    .await;
                let _ = this.update(cx, |this, cx| {
                    this.status = Status::Idle;
                    cx.notify();
                });
            })
        });
        cx.notify();
    }

    pub fn toggle_snap(&mut self, cx: &mut Cx) {
        if let Some(e) = &mut self.edit {
            e.snap = !e.snap;
            cx.notify();
        }
    }

    /// HUD를 누르기 시작했다.
    pub fn grab(&mut self, feature: FeatureId, cx: &mut Cx) {
        if let Some(e) = &mut self.edit {
            e.selection = label(feature).into();
            e.dragging = Some(feature);
            cx.notify();
        }
    }

    /// 끄는 동안 맞춘 기준선을 바꾼다 (바뀔 때만 다시 그린다).
    pub fn set_guides(&mut self, guides: Guides, cx: &mut Cx) {
        if let Some(e) = &mut self.edit
            && e.guides != guides
        {
            e.guides = guides;
            cx.notify();
        }
    }

    /// HUD를 놓았다. 안내선도 지운다.
    pub fn release(&mut self, cx: &mut Cx) {
        if let Some(e) = &mut self.edit {
            let dropped = e.dragging.take().is_some();
            let cleared = e.guides.take().is_some();
            if dropped || cleared {
                cx.notify();
            }
        }
    }

    /// 초안을 저장하고 끝낸다. 저장하지 못하면 초안을 둔 채 편집을 이어 간다.
    pub fn save(&mut self, cx: &mut Cx) {
        self.release(cx);
        let Some(draft) = self.edit.as_ref().map(|e| e.draft.clone()) else {
            return;
        };
        let before = snapshot(cx);
        if let Err(e) = store(&draft, cx) {
            eprintln!("[HUD 위치] {e}");
            // 저장하지 못한 자리를 이번 실행의 값으로도 남기지 않는다 (취소하면 저장된 자리로 돌아간다).
            let _ = store(&before, cx);
            if let Some(edit) = &mut self.edit {
                edit.error = Some(SAVE_FAILED.into());
            }
            self.error = Some(CARD_SAVE_FAILED.into());
            cx.notify();
            return;
        }
        self.edit = None;
        self.show(Status::Saved, cx);
        crate::zorder_windows::request();
    }

    /// 초안을 버리고 끝낸다. HUD는 지금 저장된 자리로 돌아간다.
    pub fn cancel(&mut self, cx: &mut Cx) {
        if self.edit.take().is_some() {
            self.show(Status::Idle, cx);
            crate::zorder_windows::request();
        }
    }

    /// HUD 자리를 기본 위치로 되돌린다. 편집 중이면 먼저 취소한다 (기존 `reset-game-overlay-positions`).
    pub fn reset_saved(&mut self, cx: &mut Cx) {
        self.cancel(cx);
        if let Err(e) = store(&Snapshot::default(), cx) {
            eprintln!("[HUD 위치] {e}");
        }
        // 도전과제 HUD는 옮기지 않지만 초기화에는 들어간다 (기존 `forgeQuestHudPos`).
        if AppSettings::try_get(cx).is_some() {
            let quest = crate::features::quest_hud::ID.0;
            AppSettings::update(cx, |s| {
                s.positions.remove(quest);
                s.fullscreen_positions.remove(quest);
            });
        }
        self.show(Status::Reset, cx);
    }
}

/// 편집 중인지
pub fn editing(cx: &App) -> bool {
    cx.try_global::<HudBoardHandle>()
        .is_some_and(|h| h.0.read(cx).edit.is_some())
}

/// 편집 중이면 "모서리 맞춤"을 따른다
pub fn snap(cx: &App) -> Option<bool> {
    cx.try_global::<HudBoardHandle>()
        .and_then(|h| h.0.read(cx).edit.as_ref().map(|e| e.snap))
}

/// 편집 중 끄는 HUD
pub fn dragging(cx: &App) -> Option<FeatureId> {
    cx.try_global::<HudBoardHandle>()
        .and_then(|h| h.0.read(cx).edit.as_ref().and_then(|e| e.dragging))
}

/// 편집을 버린다 (설정 창을 닫을 때, 알림 위치 편집을 시작할 때).
pub fn cancel(cx: &mut App) {
    if editing(cx) {
        HudBoard::global(cx).update(cx, |b, cx| b.cancel(cx));
    }
}

#[cfg(test)]
mod card_tests {
    use gpui_kit::test::TestWindowExt as _;
    use gpui_kit::{
        AppContext as _, Bounds, Context, IntoElement, ParentElement as _, Render, Styled as _,
        TestAppContext, Window, WindowBounds, WindowOptions, div, point, px, size,
    };

    use super::{card, card_bounds};
    use crate::feature::FeatureId;

    const ID: FeatureId = FeatureId("card-test");

    struct Hud;
    impl Render for Hud {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            // HUD 창처럼 창 전체에 깔고 카드는 왼쪽 아래에 붙인다.
            div()
                .size_full()
                .flex()
                .flex_col()
                .justify_end()
                .items_start()
                .child(card(ID, div().w(px(120.)).h(px(40.))))
        }
    }

    /// 편집 테두리는 창이 아니라 카드 크기·자리를 따른다 (기존 `.hud-draggable`).
    #[gpui_kit::test]
    fn card_bounds_follow_content(cx: &mut TestAppContext) {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(0.), px(0.)),
                size: size(px(400.), px(300.)),
            })),
            ..Default::default()
        };
        let handle = cx
            .update(|cx| cx.open_window(options, |_, cx| cx.new(|_| Hud)))
            .unwrap();
        cx.update_window(handle.into(), |_, window, cx| window.render_frame(cx))
            .unwrap();
        let b = cx.update(|cx| card_bounds(ID, cx)).expect("카드 자리");
        assert_eq!(b.size, size(px(120.), px(40.)));
        assert_eq!(b.origin, point(px(0.), px(260.)));
    }
}
