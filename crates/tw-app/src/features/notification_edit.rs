//! 알림 위치 편집 화면 (기존 `game-overlay/notification-layout.ts`의 편집 모드, 상태는 [`crate::notification_edit`]).
//!
//! 기능 계약
//! - 편집하는 동안 게임 창 전체를 어둡게 덮고 다른 오버레이보다 위에 뜬다. 위 가운데 도구 줄과 알림 네 묶음의 카드가 있다.
//! - 카드를 끌면 가장자리 12 안에서 움직이고 "모서리 맞춤"(기본 켬)이면 맞춘 선을 보인다.
//! - 카드마다 지금 자리와 "↺ 기본 위치" 단추가 있다. Esc는 취소다.

use crate::widgets::KeyClick as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::notification_layout::{EDIT_CARD, Group, edit_card};

use super::abandoned_hud::rgba;
use crate::feature::{Feature, FeatureId};
use crate::notification_edit::{Edit, EditBoard};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::theme::tw;
use crate::widgets::{TipExt as _, button, check_mark};

/// 브라우저 기본 체크 칸 색
const CHECKBOX: u32 = 0x0075ff;
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("notification-edit");

pub struct NotificationEdit;

impl Feature for NotificationEdit {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "알림 위치 설정"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: ID,
            width: 960.,
            height: 720.,
            placement: OverlayPlacement::Cover,
            click: ClickMode::Never,
        };
        let handle = overlay::open(spec, cx, |window, cx| {
            let view = cx.new(NotificationEditView::new);
            // Esc를 받으려면 앞에 있어야 한다.
            let focus = view.read(cx).focus.clone();
            window.focus(&focus, cx);
            window.activate_window();
            view
        })?;
        cx.global_mut::<WindowRegistry>().raise_overlay(ID);
        crate::zorder_windows::request();
        Ok(handle)
    }
}

pub struct NotificationEditView {
    board: Entity<EditBoard>,
    focus: FocusHandle,
    /// 끄는 카드와, 카드 왼쪽 위에서 누른 곳까지
    grab: Option<(Group, Point<Pixels>)>,
    _observe: Subscription,
}

type Cx<'a> = Context<'a, NotificationEditView>;

impl NotificationEditView {
    pub fn new(cx: &mut Cx) -> Self {
        let board = EditBoard::global(cx);
        Self {
            _observe: cx.observe(&board, |_, _, cx| cx.notify()),
            board,
            focus: cx.focus_handle(),
            grab: None,
        }
    }

    fn act(&self, work: impl FnOnce(&mut EditBoard, &mut Context<EditBoard>), cx: &mut Cx) {
        self.board.update(cx, work);
    }

    fn moved(&mut self, e: &MouseMoveEvent, window: &mut Window, cx: &mut Cx) {
        let Some((group, from)) = self.grab else {
            return;
        };
        if e.pressed_button != Some(MouseButton::Left) {
            self.dropped(cx);
            return;
        }
        let at = e.position - from;
        let to = (
            f32::from(at.x).round() as i32,
            f32::from(at.y).round() as i32,
        );
        let view = view_size(window);
        self.act(|b, cx| b.drag(group, to, view, cx), cx);
    }

    fn dropped(&mut self, cx: &mut Cx) {
        if self.grab.take().is_some() {
            self.act(|b, cx| b.drop_card(cx), cx);
        }
    }
}

/// 카드를 끄는 동안 커서가 게임 창 밖으로 나가도 따라가도록 창 전체의 마우스를 듣는다.
fn pointer(view: Entity<NotificationEditView>) -> impl IntoElement {
    canvas(
        |_, _, _| (),
        move |_, _, window, _| {
            let on_move = view.clone();
            window.on_mouse_event(move |e: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    on_move.update(cx, |v, cx| v.moved(e, window, cx));
                }
            });
            window.on_mouse_event(move |e: &MouseUpEvent, phase, _, cx| {
                if phase == DispatchPhase::Bubble && e.button == MouseButton::Left {
                    view.update(cx, |v, cx| v.dropped(cx));
                }
            });
        },
    )
    .absolute()
    .size_full()
}

fn view_size(window: &Window) -> (f32, f32) {
    let s = window.viewport_size();
    (f32::from(s.width), f32::from(s.height))
}

fn toolbar(edit: &Edit, cx: &mut Cx) -> impl IntoElement + use<> {
    div()
        .absolute()
        .top(px(16.))
        .left_0()
        .right_0()
        .flex()
        .justify_center()
        .child(
            div()
                .id("notif-edit-toolbar")
                .occlude()
                // 기존 `#notification-edit-toolbar`: 보라 테두리, 13px·600, 그림자
                .px(px(18.))
                .py(px(12.))
                .flex()
                .items_center()
                .gap(px(12.))
                .rounded(px(12.))
                .bg(rgba(0x0f172a, 0.92))
                .border_1()
                .border_color(rgba(0xa855f7, 0.4))
                .shadow(vec![BoxShadow {
                    color: rgba(0x000000, 0.5).into(),
                    offset: point(px(0.), px(8.)),
                    blur_radius: px(24.),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .text_size(px(13.))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(rgb(0xf8fafc))
                .child(
                    div()
                        .id("notif-edit-selection")
                        .child(edit.selection.clone())
                        .test_support(),
                )
                // 기존 `<input type="checkbox">` 모서리 맞춤
                .child(
                    div()
                        .id("notif-edit-snap")
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .child(check_mark(edit.snap, 13., CHECKBOX))
                        .child("모서리 맞춤")
                        .key_click()
                        .on_click(
                            cx.listener(|this, _, _, cx| this.act(|b, cx| b.toggle_snap(cx), cx)),
                        )
                        .test_support(),
                )
                .child(
                    button("notif-edit-reset", "기본 위치로 초기화", false)
                        .key_click()
                        .on_click(
                            cx.listener(|this, _, _, cx| this.act(|b, cx| b.reset_edit(cx), cx)),
                        )
                        .test_support(),
                )
                .child(
                    button("notif-edit-save", "저장", true)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.act(|b, cx| b.save(cx), cx)))
                        .test_support(),
                )
                .child(
                    button("notif-edit-cancel", "취소", false)
                        .key_click()
                        .on_click(cx.listener(|this, _, _, cx| this.act(|b, cx| b.cancel(cx), cx)))
                        .test_support(),
                )
                .when_some(edit.error.clone(), |d, e| {
                    d.child(
                        div()
                            .id("notif-edit-error")
                            .text_color(rgb(tw::RED_400))
                            .child(e)
                            .test_support(),
                    )
                })
                .test_support(),
        )
}

fn card(edit: &Edit, index: usize, view: (f32, f32), cx: &mut Cx) -> impl IntoElement + use<> {
    let group = Group::ALL[index];
    let spot = edit.positions.get(group);
    let (x, y) = edit_card(group, spot, view);
    let dragging = edit.dragging.is_some_and(|(g, _)| g == group);
    div()
        .id(("notif-edit-card", index))
        .absolute()
        .left(px(x as f32))
        .top(px(y as f32))
        .w(px(EDIT_CARD.width as f32))
        .h(px(EDIT_CARD.height as f32))
        // 기존 `.notification-edit-card`: 보라 점선, 잡으면 하늘색 테두리와 빛
        .px(px(16.))
        .py(px(10.))
        .flex()
        .flex_col()
        .justify_between()
        .rounded(px(12.))
        .bg(rgba(0x0f172a, 0.88))
        .border_2()
        .border_dashed()
        .border_color(if dragging {
            rgb(0x38bdf8)
        } else {
            rgba(0xa855f7, 0.8)
        })
        .shadow(vec![if dragging {
            BoxShadow {
                color: rgba(0x38bdf8, 0.6).into(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(30.),
                spread_radius: px(0.),
                inset: false,
            }
        } else {
            BoxShadow {
                color: rgba(0x000000, 0.4).into(),
                offset: point(px(0.), px(4.)),
                blur_radius: px(20.),
                spread_radius: px(0.),
                inset: false,
            }
        }])
        .cursor(crate::window_look::GRAB_CURSOR)
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, e: &MouseDownEvent, _, _| {
                let at = point(px(x as f32), px(y as f32));
                this.grab = Some((group, e.position - at));
            }),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .whitespace_nowrap()
                .text_size(px(13.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(0xf8fafc))
                .child(div().flex_none().child(format!("🔔 {}", group.label())))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .gap(px(6.))
                        // 기존 `.notification-edit-card-badge`: 보라 알약
                        .child(
                            div()
                                .id(("notif-edit-badge", index))
                                .flex_none()
                                .px(px(8.))
                                .py(px(2.))
                                .rounded_full()
                                .bg(rgba(0xa855f7, 0.25))
                                .border_1()
                                .border_color(rgba(0xa855f7, 0.4))
                                .text_size(px(11.))
                                .text_color(rgb(0xe9d5ff))
                                .child(spot.badge())
                                .test_support(),
                        )
                        // 기존 `.notification-edit-card-reset`: 회색 테두리 단추
                        .child(
                            div()
                                .id(("notif-edit-card-reset", index))
                                .flex_none()
                                .px(px(6.))
                                .py(px(2.))
                                .rounded(px(6.))
                                .bg(rgba(0xffffff, 0.1))
                                .border_1()
                                .border_color(rgba(0xffffff, 0.2))
                                .text_size(px(11.))
                                .text_color(rgb(tw::SLATE_400))
                                .cursor_pointer()
                                .hover(|s| {
                                    s.bg(rgba(0xffffff, 0.2))
                                        .text_color(rgb(0xf8fafc))
                                        .border_color(rgba(0xffffff, 0.4))
                                })
                                // 단추를 누를 때는 카드를 잡지 않는다.
                                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                                .key_click()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.act(|b, cx| b.reset_card(group, cx), cx)
                                }))
                                .child("↺ 기본 위치")
                                .tip("이 알림을 기본 위치로 되돌리기")
                                .test_support(),
                        ),
                ),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(rgb(tw::SLATE_400))
                .child("마우스로 드래그하여 원하는 위치에 놓으세요"),
        )
        .test_support()
}

impl Render for NotificationEditView {
    fn render(&mut self, window: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let view = view_size(window);
        let root = div()
            .id("notification-edit")
            .track_focus(&self.focus)
            .size_full()
            .relative()
            .on_key_down(cx.listener(|this, e: &KeyDownEvent, _, cx| {
                if e.keystroke.key == "escape" {
                    this.grab = None;
                    this.act(|b, cx| b.cancel(cx), cx);
                }
            }))
            .child(pointer(cx.entity()));
        // 편집을 끝내면 다음 프레임에 창이 닫힌다.
        let Some(edit) = self.board.read(cx).edit.clone() else {
            return root.into_any_element();
        };
        let guides = edit.dragging.map(|(_, d)| (d.guide_x, d.guide_y));
        let line = || div().absolute().bg(rgb(0x38bdf8));
        let mut parts: Vec<AnyElement> = Vec::new();
        if let Some((x, y)) = guides {
            parts.extend(x.map(|x| {
                line()
                    .left(px(x as f32))
                    .top_0()
                    .bottom_0()
                    .w(px(1.))
                    .into_any_element()
            }));
            parts.extend(y.map(|y| {
                line()
                    .top(px(y as f32))
                    .left_0()
                    .right_0()
                    .h(px(1.))
                    .into_any_element()
            }));
        }
        for i in 0..Group::ALL.len() {
            parts.push(card(&edit, i, view, cx).into_any_element());
        }
        parts.push(toolbar(&edit, cx).into_any_element());
        root.bg(rgba(0x0f172a, 0.45))
            .children(parts)
            .into_any_element()
    }
}
