//! Dock (기존 `dock.html`): 실행 방식이 `dock`·`dock-top`일 때 게임 창 아래·위 가운데에 붙는 실행 창.
//!
//! 기능 계약
//! - 세 줄: ① Dock 숨기기·분류(숙제 제외)·숙제 바로가기 ② 사용자 사이트 ③ 시스템 메뉴·환경 설정·앱 종료.
//!   빈 줄은 빠진다. 칸에 마우스를 올리면 떠오르고 그 위에 이름 안내가 보인다.
//! - 분류 칸에 마우스를 올리면 분류 메뉴 창이 칸 위(위쪽 Dock이면 아래)에 열린다.
//! - 열린 창·켜진 기능은 칸 아래 점으로 보인다. Ctrl+Shift+D로 숨기기·보이기.
//! - Dock은 눌러야 하므로 클릭 투과를 따르지 않는다. `WS_EX_NOACTIVATE`라서 눌러도 게임 포커스를 뺏지 않는다.

use crate::widgets::KeyClick as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HudAnchor;
use tw_core::launcher::{LauncherItem, LauncherMode};

use super::launcher_view::{
    DOCK_GAP, DOCK_ITEM, DOCK_MARGIN, DOCK_PAD_X, DOCK_PAD_Y, activate, dock_button, dock_rows,
    dock_size, hover_item, item_look, rgba,
};
use crate::feature::{Feature, FeatureId};
use crate::game_model::GameModel;
use crate::launcher_board::LauncherBoard;
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("dock");

pub struct Dock;

impl Feature for Dock {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "Dock"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let board = LauncherBoard::global(cx).read(cx).clone();
        let (width, height) = dock_size(&dock_rows(&board));
        let spec = OverlaySpec {
            feature: ID,
            width,
            height,
            placement: OverlayPlacement::Pinned(HudAnchor::CenterShift {
                top: board.mode() == LauncherMode::DockTop,
                shift_x: 0,
                margin_y: DOCK_MARGIN,
            }),
            click: ClickMode::Never,
        };
        overlay::open(spec, cx, |_, cx| cx.new(DockView::new))
    }
}

pub struct DockView {
    board: Entity<LauncherBoard>,
    _subscriptions: [Subscription; 4],
}

impl DockView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let board = LauncherBoard::global(cx);
        let game = GameModel::global(cx);
        let subscriptions = [
            cx.observe(&board, |_, _, cx| cx.notify()),
            cx.observe(&game, |_, _, cx| cx.notify()),
            // 창이 열리고 닫힐 때 칸 강조를 다시 그린다.
            cx.observe_global::<WindowRegistry>(|_, cx| cx.notify()),
            // 프로필을 골라야 하는지 (프로필 단추의 노란 점)
            cx.observe(&crate::recording::RecordingModel::global(cx), |_, _, cx| {
                cx.notify()
            }),
        ];
        Self {
            board,
            _subscriptions: subscriptions,
        }
    }

    fn item(
        &self,
        index: usize,
        item: &LauncherItem,
        board: &LauncherBoard,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut look = item_look(item, board, cx);
        // TWeak 추가: 사이드바처럼 프로필을 골라야 하면 노란 점과 안내 문구를 보인다 (배지는 사이드바만).
        let waiting = look.key == "profiles-btn" && {
            let m = crate::recording::RecordingModel::global(cx).read(cx);
            let p = super::profile_badge::sidebar_profile(
                &m.profiles,
                m.active.as_deref(),
                m.selection_required,
            );
            if p.waiting {
                look.label = p.label;
            }
            p.waiting
        };
        let entity = self.board.clone();
        let hover = hover_item(item, index, look.label.clone(), self.board.clone());
        let item = item.clone();
        dock_button(&look)
            .when(waiting, |el| {
                el.child(
                    super::profile_badge::waiting_dot(DOCK_ITEM)
                        .id("dock-profile-waiting")
                        .test_support(),
                )
            })
            .on_hover(hover)
            .key_click()
            .on_click(move |_, _, cx| activate(&item, entity.clone(), cx))
            .test_support()
            .into_any_element()
    }
}

impl Render for DockView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let board = self.board.read(cx).clone();
        let rows = dock_rows(&board);
        let mut column = div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .px(px(DOCK_PAD_X))
            .py(px(DOCK_PAD_Y))
            .rounded(px(20.))
            .bg(rgba(0x0f121e, 0.85))
            .border_1()
            .border_color(rgba(0xffffff, 0.08));
        let mut index = 0;
        for (r, row) in rows.iter().enumerate() {
            if r > 0 {
                column = column.child(
                    div()
                        .w(relative(0.95))
                        .h(px(1.))
                        .my(px(6.))
                        .flex_none()
                        .bg(rgba(0xffffff, 0.08)),
                );
            }
            let items: Vec<AnyElement> = row
                .iter()
                .enumerate()
                .map(|(i, item)| self.item(index + i, item, &board, cx))
                .collect();
            index += row.len();
            column = column.child(
                div()
                    .h(px(DOCK_ITEM))
                    .flex_none()
                    .flex()
                    .justify_center()
                    .gap(px(DOCK_GAP))
                    .children(items),
            );
        }
        column
    }
}
