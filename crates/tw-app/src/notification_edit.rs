//! 게임 화면 알림 위치와 편집 상태 (규칙은 [`tw_core::notification_layout`], 편집 화면은
//! [`crate::features::notification_edit`], 설정 카드는 [`crate::features::settings`]).
//!
//! 기능 계약
//! - 게임 창이 있을 때만 편집을 시작한다. 편집 중에는 저장하기 전까지 실제 알림 자리를 바꾸지 않는다.
//! - 취소·Esc, 환경 설정 창 닫기, 게임 종료는 편집을 버린다.
//! - 저장에 실패하면 편집을 끝내지 않고 옮긴 자리를 그대로 둔다.
//! - "기본 위치로 초기화"는 편집 화면에서는 저장할 때, 설정 카드에서는 바로 반영한다.

use std::time::Duration;

use gpui_kit::{
    App, AppContext as _, Context, Entity, Global, SharedString, Styled, Subscription, Task,
};
use tw_core::GameEvent;
use tw_core::notification_layout::{
    Align, Axis, Dragged, Group, KEY, Positions, Spot, drag, place,
};

use crate::device_settings::DeviceSettings;
use crate::game_model::GameModelHandle;

pub const NOT_RUNNING: &str =
    "테일즈위버가 실행 중일 때만 알림 위치를 설정할 수 있습니다. 게임을 먼저 실행해 주세요.";
const START_TEXT: &str = "이동할 알림 영역을 드래그하세요";
const RESET_TEXT: &str = "모든 알림을 기본 위치로 초기화했습니다";
const SAVE_FAILED: &str = "저장하지 못했습니다. 위치를 유지했습니다. 다시 저장해 주세요.";

/// 저장한 알림 위치
pub fn positions(cx: &App) -> Positions {
    Positions::parse(DeviceSettings::get(cx, KEY).as_ref())
}

/// 이 묶음의 알림을 맞출 자리. 기본 위치면 `None`.
pub fn axes(group: Group, view: (f32, f32), cx: &App) -> Option<(Axis, Axis)> {
    place(group, positions(cx).get(group), view)
}

/// 창 안에서 알림을 붙일 쪽 (가로, 세로). 기본 위치면 `None`.
pub fn aligned(group: Group, cx: &App) -> Option<(Align, Align)> {
    axes(group, (0., 0.), cx).map(|(x, y)| (x.align, y.align))
}

/// 세로로 쌓는 상자 안에서 알림을 그쪽에 붙인다.
pub fn align<E: Styled>(el: E, (x, y): (Align, Align)) -> E {
    let el = match x {
        Align::Start => el.items_start(),
        Align::Center => el.items_center(),
        Align::End => el.items_end(),
    };
    match y {
        Align::Start => el.justify_start(),
        Align::Center => el.justify_center(),
        Align::End => el.justify_end(),
    }
}

/// 편집 중인 값
#[derive(Clone)]
pub struct Edit {
    pub positions: Positions,
    /// 모서리 맞춤
    pub snap: bool,
    pub selection: SharedString,
    pub error: Option<SharedString>,
    /// 끄는 중인 카드와 맞춘 선
    pub dragging: Option<(Group, Dragged)>,
}

/// 설정 카드의 상태 글
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Status {
    #[default]
    Idle,
    Saved,
    Reset,
}

#[derive(Default)]
pub struct EditBoard {
    pub edit: Option<Edit>,
    pub status: Status,
    /// 설정 카드에 보일 실패 글
    pub error: Option<SharedString>,
    status_timer: Option<Task<()>>,
    _game: Option<Subscription>,
}

struct EditBoardHandle(Entity<EditBoard>);

impl Global for EditBoardHandle {}

type Cx<'a> = Context<'a, EditBoard>;

impl EditBoard {
    pub fn global(cx: &mut App) -> Entity<Self> {
        if let Some(h) = cx.try_global::<EditBoardHandle>() {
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
        cx.set_global(EditBoardHandle(board.clone()));
        // 감시 루프가 창 열고 닫기를 바로 맞추게 깨운다.
        cx.observe(&board, |_, _| crate::platform::wake()).detach();
        board
    }

    /// 편집을 시작한다. 게임 창이 없으면 까닭을 남기고 시작하지 않는다.
    pub fn start(&mut self, cx: &mut Cx) {
        if self.edit.is_some() {
            return;
        }
        let running = cx
            .try_global::<GameModelHandle>()
            .is_some_and(|h| h.0.read(cx).game.is_some());
        self.show(Status::Idle, cx);
        // 기존 `set-notification-edit-mode`: 전체 창을 숨긴 동안은 시작하지 않는다.
        if !running || crate::all_windows::hidden(cx) {
            self.error = Some(NOT_RUNNING.into());
            return;
        }
        // HUD 위치 편집과 함께 하지 않는다.
        crate::hud_edit::cancel(cx);
        self.edit = Some(Edit {
            positions: positions(cx),
            snap: true,
            selection: START_TEXT.into(),
            error: None,
            dragging: None,
        });
    }

    fn show(&mut self, status: Status, cx: &mut Cx) {
        self.status = status;
        self.error = None;
        let time = match status {
            Status::Idle => None,
            Status::Saved => Some(Duration::from_millis(3_000)),
            Status::Reset => Some(Duration::from_millis(2_500)),
        };
        self.status_timer = time.map(|time| {
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(time).await;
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

    /// 카드를 `to`(왼쪽 위)로 끈다.
    pub fn drag(&mut self, group: Group, to: (i32, i32), view: (f32, f32), cx: &mut Cx) {
        let Some(e) = &mut self.edit else {
            return;
        };
        let peers: Vec<(i32, i32)> = Group::ALL
            .into_iter()
            .filter(|g| *g != group)
            .map(|g| tw_core::notification_layout::edit_card(g, e.positions.get(g), view))
            .collect();
        let at = drag(to, &peers, view, e.snap);
        e.positions.set(
            group,
            Spot::Point {
                left: f64::from(at.left),
                top: f64::from(at.top),
            },
        );
        e.selection = format!("🔔 {}", group.label()).into();
        e.dragging = Some((group, at));
        cx.notify();
    }

    pub fn drop_card(&mut self, cx: &mut Cx) {
        if let Some(e) = &mut self.edit
            && let Some((group, _)) = e.dragging.take()
        {
            e.selection = format!("🔔 {} 위치를 이동했습니다", group.label()).into();
            cx.notify();
        }
    }

    /// 카드 하나를 기본 위치로 되돌린다.
    pub fn reset_card(&mut self, group: Group, cx: &mut Cx) {
        if let Some(e) = &mut self.edit {
            e.positions.set(group, Spot::Default);
            e.selection = format!("🔔 {}을(를) 기본 위치로 되돌렸습니다", group.label()).into();
            cx.notify();
        }
    }

    /// 편집 화면의 초기화 (저장할 때 반영한다).
    pub fn reset_edit(&mut self, cx: &mut Cx) {
        if let Some(e) = &mut self.edit {
            e.positions = Positions::default();
            e.selection = RESET_TEXT.into();
            cx.notify();
        }
    }

    /// 설정 카드의 초기화 (바로 저장한다).
    pub fn reset_saved(&mut self, cx: &mut Cx) {
        self.reset_edit(cx);
        match DeviceSettings::set(cx, KEY, Some(Positions::default().to_json())) {
            Ok(()) => self.show(Status::Reset, cx),
            Err(e) => {
                self.error = Some(e.into());
                cx.notify();
            }
        }
    }

    pub fn save(&mut self, cx: &mut Cx) {
        self.drop_card(cx);
        let Some(edit) = &mut self.edit else {
            return;
        };
        let value = edit.positions.to_json();
        match DeviceSettings::set(cx, KEY, Some(value)) {
            Ok(()) => {
                self.edit = None;
                self.show(Status::Saved, cx);
            }
            Err(e) => {
                eprintln!("[알림 위치] {e}");
                edit.error = Some(SAVE_FAILED.into());
                cx.notify();
            }
        }
    }

    pub fn cancel(&mut self, cx: &mut Cx) {
        if self.edit.take().is_some() {
            self.show(Status::Idle, cx);
        }
    }
}

/// 편집 화면을 열어 둘지
pub fn wanted(cx: &App) -> bool {
    cx.try_global::<EditBoardHandle>()
        .is_some_and(|h| h.0.read(cx).edit.is_some())
}

/// 편집을 버린다 (설정 창을 닫을 때).
pub fn cancel(cx: &mut App) {
    if wanted(cx) {
        EditBoard::global(cx).update(cx, |b, cx| b.cancel(cx));
    }
}
