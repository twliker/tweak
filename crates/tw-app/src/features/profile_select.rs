//! 프로필 선택 창 (최소): 게임이 켜지면 기록할 프로필을 고른다.
//!
//! 기능 계약
//! - 게임 세션마다 한 번 열린다(기록 경로가 요청할 때). 고르면 그 세션의 기록과 선택 전 대기 기록이 그 프로필에 들어간다.
//! - 이름이나 서버가 없는 프로필(새 사용자의 기본 프로필 등)은 이름과 서버를 정해 저장한 뒤 고른다.
//! - 프로필 추가·삭제·순서 바꾸기는 프로필 화면(7묶음)에서 한다.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use tw_core::profile_switch::Change;

use crate::feature::{Feature, FeatureId};
use crate::profile_switch;
use crate::recording::{self, ProfileRow, RecordingModel, server_name};
use crate::theme;
use crate::theme::tw;
use crate::window_frame::{framed, window_header};

pub const ID: FeatureId = FeatureId("profile-select");

pub struct ProfileSelect;

impl Feature for ProfileSelect {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "프로필 선택"
    }
    fn show_in_dock(&self) -> bool {
        true
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(220.), px(200.)),
                size: size(px(460.), px(420.)),
            })),
            titlebar: crate::window_frame::titlebar("TWeak 프로필 선택"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| ProfileSelectView::new(window, cx))
        })?;
        Ok(handle)
    }
}

struct Editing {
    id: String,
    name: Entity<InputState>,
    server: Option<i64>,
}

pub struct ProfileSelectView {
    model: Entity<RecordingModel>,
    editing: Option<Editing>,
    message: Option<(SharedString, bool)>,
    _observe: Subscription,
}

impl ProfileSelectView {
    fn new(_: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
            editing: None,
            message: None,
            _observe: observe,
        }
    }

    /// 다른 창에 저장 안 한 입력이 있으면 먼저 확인하고 고른다.
    fn select(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        let change = Change::To(id.clone());
        if !profile_switch::needs_asking(&change, cx) {
            self.select_now(id, window, cx);
            return;
        }
        let (view, handle) = (cx.weak_entity(), window.window_handle());
        profile_switch::request(
            change,
            move |cx| {
                handle
                    .update(cx, |_, window, cx| {
                        view.update(cx, |v, cx| v.select_now(id, window, cx))
                    })
                    .is_ok_and(|r| r.unwrap_or(false))
            },
            cx,
        );
    }

    fn select_now(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let result = recording::with_engine(cx, |e| e.rec.select(&id));
        self.message = Some(match result {
            Some(Ok(r)) if r.success => {
                window.remove_window();
                return true;
            }
            Some(Ok(r)) => (r.error.unwrap_or_default().into(), true),
            Some(Err(e)) => (e.to_string().into(), true),
            None => ("기록 엔진이 준비되지 않았습니다.".into(), true),
        });
        cx.notify();
        false
    }

    fn start_edit(&mut self, row: &ProfileRow, window: &mut Window, cx: &mut Context<Self>) {
        let name = row.name.clone();
        let input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("캐릭터 이름")
                .default_value(name)
        });
        self.editing = Some(Editing {
            id: row.id.clone(),
            name: input,
            server: row.server,
        });
        cx.notify();
    }

    fn save_and_select(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(edit) = &self.editing else { return };
        let (id, name, server) = (
            edit.id.clone(),
            edit.name.read(cx).value().to_string(),
            edit.server,
        );
        let Some(server) = server else {
            self.message = Some(("서버를 골라 주세요.".into(), true));
            cx.notify();
            return;
        };
        let result = recording::with_engine(cx, |e| {
            e.rec.service.update(&id, Some(name.trim()), Some(server))
        });
        match result {
            Some(Ok(r)) if r.success => {
                self.editing = None;
                self.select(id, window, cx);
            }
            Some(Ok(r)) => {
                self.message = Some((r.error.unwrap_or_default().into(), true));
                cx.notify();
            }
            Some(Err(e)) => {
                self.message = Some((e.to_string().into(), true));
                cx.notify();
            }
            None => {}
        }
    }
}

impl ProfileSelectView {
    fn content(&mut self, _: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let m = self.model.read(cx);
        let profiles = m.profiles.clone();
        let unavailable = m.unavailable.clone();
        let editing_id = self.editing.as_ref().map(|e| e.id.clone());
        let mut list = div().flex().flex_col().gap_2();
        for (i, row) in profiles.into_iter().enumerate() {
            let complete = !row.name.trim().is_empty() && row.server.is_some();
            let label = if row.name.trim().is_empty() {
                "(이름 없음)".to_string()
            } else {
                row.name.clone()
            };
            let id = row.id.clone();
            let edit_row = row.clone();
            list = list.child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .p_2()
                    .rounded_md()
                    .border_1()
                    .border_color(theme::border_subtle())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(div().text_sm().font_weight(FontWeight::BOLD).child(label))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(theme::text_secondary())
                                    .child(server_name(row.server)),
                            ),
                    )
                    .child(if complete {
                        Button::new(("select", i))
                            .primary()
                            .label("선택")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.select(id.clone(), window, cx)
                            }))
                            .into_any_element()
                    } else {
                        Button::new(("edit", i))
                            .label("이름·서버 정하기")
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.start_edit(&edit_row, window, cx)
                            }))
                            .into_any_element()
                    }),
            );
        }
        let editor = self.editing.as_ref().map(|edit| {
            let server = edit.server;
            div()
                .flex()
                .flex_col()
                .gap_2()
                .p_2()
                .rounded_md()
                .bg(theme::hud_glass())
                .child(
                    div()
                        .text_sm()
                        .child("이름과 서버를 정하면 이 프로필로 기록합니다."),
                )
                .child(Input::new(&edit.name))
                .child(
                    div()
                        .flex()
                        .gap_2()
                        .children([(7i64, "하이아칸"), (16, "네냐플")].map(|(value, name)| {
                            let chosen = server == Some(value);
                            Button::new(("server", value as usize))
                                .label(name)
                                .when(chosen, |b| b.primary())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    if let Some(e) = &mut this.editing {
                                        e.server = Some(value);
                                    }
                                    cx.notify();
                                }))
                        })),
                )
                .child(
                    Button::new("save")
                        .primary()
                        .label("저장하고 선택")
                        .on_click(
                            cx.listener(|this, _, window, cx| this.save_and_select(window, cx)),
                        ),
                )
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_4()
            .bg(theme::card())
            .text_color(theme::text_primary())
            .child(
                div()
                    .text_base()
                    .font_weight(FontWeight::BOLD)
                    .child("기록할 프로필을 고르세요"),
            )
            .child(
                div()
                    .text_xs()
                    .text_color(theme::text_secondary())
                    .child("고르기 전에 읽은 게임 기록은 고른 프로필에 들어갑니다."),
            )
            .when_some(unavailable, |el, reason| {
                el.child(div().text_sm().text_color(theme::danger()).child(reason))
            })
            .child(list)
            .when(editing_id.is_some(), |el| el.children(editor))
            .when_some(self.message.clone(), |el, (text, error)| {
                el.child(
                    div()
                        .text_sm()
                        .text_color(if error {
                            theme::danger()
                        } else {
                            theme::success()
                        })
                        .child(text),
                )
            })
            .into_any_element()
    }
}

impl Render for ProfileSelectView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body = self.content(window, cx);
        framed(
            window_header("users-round", tw::VIOLET_500, tw::VIOLET_400, "프로필 선택"),
            body,
        )
    }
}
