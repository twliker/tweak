//! HUD 위치 편집 화면 (기존 `game-overlay/edit-mode.ts`의 `#hud-edit-toolbar`와 `body.hud-edit-mode` 어둡게 덮기).
//! 상태는 [`crate::hud_edit`]가 맡는다.
//!
//! 기능 계약
//! - 편집하는 동안 게임 창 전체를 옅게 어둡게 덮는다(마우스는 통과). HUD는 그 위에 보인다.
//! - 게임 창 위 가운데(위에서 12)에 도구 줄: 고른 HUD 이름, "모서리 맞춤"(기본 켬), 저장, 취소.

use crate::widgets::KeyClick as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::HudAnchor;

use super::abandoned_hud::rgba;
use crate::feature::{Feature, FeatureId};
use crate::hud_edit::HudBoard;
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::theme::tw;
use crate::widgets::{button, check_mark};

/// 브라우저 기본 체크 칸 색
const CHECKBOX: u32 = 0x0075ff;

pub const BAR_ID: FeatureId = FeatureId("hud-edit-bar");
pub const SHADE_ID: FeatureId = FeatureId("hud-edit-shade");

const BAR_WIDTH: f32 = 560.;
const BAR_HEIGHT: f32 = 72.;

pub struct HudEditBar;

impl Feature for HudEditBar {
    fn id(&self) -> FeatureId {
        BAR_ID
    }
    fn title(&self) -> &'static str {
        "HUD 위치 설정"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: BAR_ID,
            width: BAR_WIDTH,
            height: BAR_HEIGHT,
            placement: OverlayPlacement::Pinned(HudAnchor::CenterShift {
                top: true,
                shift_x: 0,
                margin_y: 0,
            }),
            click: ClickMode::Never,
        };
        let handle = overlay::open(spec, cx, |_, cx| cx.new(HudEditBarView::new))?;
        crate::zorder_windows::request();
        Ok(handle)
    }
}

pub struct HudEditShade;

impl Feature for HudEditShade {
    fn id(&self) -> FeatureId {
        SHADE_ID
    }
    fn title(&self) -> &'static str {
        "HUD 위치 설정 배경"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: SHADE_ID,
            width: 960.,
            height: 720.,
            placement: OverlayPlacement::Cover,
            click: ClickMode::Always,
        };
        let handle = overlay::open(spec, cx, |_, cx| cx.new(HudEditShadeView::new))?;
        // 어둡게 덮는 창은 HUD 아래에 둔다.
        cx.global_mut::<crate::window_registry::WindowRegistry>()
            .lower_overlay(SHADE_ID);
        crate::zorder_windows::request();
        Ok(handle)
    }
}

/// HUD 아래를 어둡게 덮고, 끄는 동안 맞춘 기준선을 하늘색 줄로 보인다 (기존 `.hud-snap-guide`).
pub struct HudEditShadeView {
    board: Entity<HudBoard>,
    _board: Subscription,
}

impl HudEditShadeView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let board = HudBoard::global(cx);
        let sub = cx.observe(&board, |_, _, cx| cx.notify());
        Self { board, _board: sub }
    }
}

impl Render for HudEditShadeView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let scale = window.scale_factor();
        let guides = self
            .board
            .read(cx)
            .edit
            .as_ref()
            .and_then(|e| e.guides)
            .unwrap_or_default();
        let line = || div().absolute().bg(rgb(0x38bdf8));
        div()
            .id("hud-edit-shade")
            .size_full()
            .relative()
            .bg(rgba(0x0f172a, 0.45))
            .when_some(guides.0, |d, x| {
                d.child(
                    line()
                        .id("hud-snap-guide-x")
                        .left(px(x as f32 / scale))
                        .top_0()
                        .bottom_0()
                        .w(px(1.)),
                )
            })
            .when_some(guides.1, |d, y| {
                d.child(
                    line()
                        .id("hud-snap-guide-y")
                        .top(px(y as f32 / scale))
                        .left_0()
                        .right_0()
                        .h(px(1.)),
                )
            })
    }
}

pub struct HudEditBarView {
    board: Entity<HudBoard>,
    _observe: Subscription,
}

type Cx<'a> = Context<'a, HudEditBarView>;

impl HudEditBarView {
    pub fn new(cx: &mut Cx) -> Self {
        let board = HudBoard::global(cx);
        Self {
            _observe: cx.observe(&board, |_, _, cx| cx.notify()),
            board,
        }
    }

    fn act(&self, work: impl FnOnce(&mut HudBoard, &mut Context<HudBoard>), cx: &mut Cx) {
        self.board.update(cx, work);
    }
}

impl Render for HudEditBarView {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let edit = self
            .board
            .read(cx)
            .edit
            .as_ref()
            .map(|e| (e.selection.clone(), e.snap, e.error.clone()));
        let root = div().size_full().flex().justify_center().pt(px(12.));
        let Some((selection, snap, error)) = edit else {
            return root;
        };
        root.child(
            div()
                .id("hud-edit-toolbar")
                .h_full()
                .max_h(px(BAR_HEIGHT - 16.))
                .px(px(16.))
                .py(px(12.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(px(12.))
                .bg(rgba(0x0f121e, 0.96))
                .border_1()
                .border_color(rgba(0xffffff, 0.12))
                .shadow(vec![BoxShadow {
                    color: rgba(0x000000, 0.53).into(),
                    offset: point(px(0.), px(4.)),
                    blur_radius: px(16.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .text_size(px(12.))
                .text_color(rgb(tw::WHITE))
                .child(
                    div()
                        .id("hud-edit-selection")
                        .whitespace_nowrap()
                        .child(selection)
                        .test_support(),
                )
                // 기존 `<input type="checkbox">` 모서리 맞춤
                .child(
                    div()
                        .id("hud-edit-snap")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .child(check_mark(snap, 13., CHECKBOX))
                        .child("모서리 맞춤")
                        .key_click()
                        .on_click(
                            cx.listener(|this, _, _, cx| this.act(|b, cx| b.toggle_snap(cx), cx)),
                        )
                        .test_support(),
                )
                .child(
                    button("hud-edit-save", "저장", true)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.act(|b, cx| b.save(cx), cx)))
                        .test_support(),
                )
                .child(
                    button("hud-edit-cancel", "취소", false)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.act(|b, cx| b.cancel(cx), cx)))
                        .test_support(),
                )
                .children(error.map(|e| {
                    div()
                        .id("hud-edit-error")
                        .max_w(px(190.))
                        .text_color(rgb(tw::RED_400))
                        .line_height(px(16.))
                        .child(e)
                        .test_support()
                })),
        )
    }
}
