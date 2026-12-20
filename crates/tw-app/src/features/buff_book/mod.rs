//! 버프 백과 & 계산기 창 (기존 `buffs.html`, 규칙은 [`tw_core::tools::buff_book`], 화면 상태와 저장 값은 [`tw_store::buff_book`]).
//!
//! 기능 계약
//! - 왼쪽: 공식 안내 단추(브라우저로 공지 열기), 검색 칸(이름·효과, 창을 열면 바로 입력), 분류 단추 6개, "선택만",
//!   표시 개수, 버프 카드(그림·이름·효과·지속 시간, 누르면 설명과 분류·같은 종류 안내가 펼쳐진다, 추가·교체·선택됨 단추),
//!   아래 합산 효과(선택한 버프 효과를 줄별 색으로 더해 보인다).
//! - 같은 종류(그룹) 버프를 고르면 기존 것을 자동으로 바꾼다. 고른 조합은 바뀔 때마다 지금 프로필 도구 값에 저장한다.
//! - 오른쪽: 선택 개수·전체 해제(확인), 지금 프리셋 이름표, 빈 프리셋 만들기·선택된 버프로 프리셋 만들기,
//!   프리셋 카드(새 프리셋 초안·직접 선택·기본 도핑 세트·사용자 프리셋, 사용자 프리셋은 수정·삭제(확인)),
//!   아래 편집 칸(이름, 취소·저장, 이름 칸에서 Enter도 저장).
//! - 저장 값은 지금 플레이 프로필의 도구 값([`crate::profile_tools`])이다. 프로필이 바뀌면 그 프로필의 조합을 다시 읽고,
//!   편집 중이면 저장을 막고 취소할 때 최신 값을 읽는다(기존 다른 창 변경 처리와 같다).
//! - 저장이 실패하면 창 안에 글을 띄우고 지금 상태로 다시 그린다.
//! - Esc는 창을 닫는다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde_json::Value;
use tw_store::buff_book::{self as st, Book, BookStore, CardKind, CreationMode};

use crate::feature::{Feature, FeatureId};
use crate::profile_tools::{self, ProfileTools};
use crate::recording::{RecordingModel, now_ms};

pub const ID: FeatureId = FeatureId("buffs");

const BUFFS_JSON: &str = include_str!("../../../../../assets/data/buffs.json");

pub struct BuffBook;

impl Feature for BuffBook {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "버프 백과 & 계산기"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(140.), px(80.)),
                size: size(px(1080.), px(740.)),
            })),
            titlebar: crate::window_frame::titlebar("버프 백과 & 계산기"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| BuffBookView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 프로필 도구 값을 버프 백과 저장소로 쓴다.
struct ToolsStore<'a> {
    tools: &'a dyn ProfileTools,
    cx: &'a mut App,
}

impl BookStore for ToolsStore<'_> {
    fn get(&mut self, key: &str) -> Option<String> {
        self.tools.get(key, self.cx)
    }
    fn has_profile(&mut self) -> bool {
        self.tools.profile(self.cx).is_some()
    }
    fn set(&mut self, key: &str, value: &str) -> Result<(), String> {
        self.tools
            .apply(&[(key.to_string(), Some(value.to_string()))], self.cx)
    }
}

/// 창 안 확인·알림 (기존 `confirm`·`alert`)
#[derive(Clone, Debug, PartialEq)]
pub enum Modal {
    /// "현재 조합을 모두 해제할까요?"
    Clear,
    /// 프리셋 삭제 확인 (id, 이름)
    Delete(Value, String),
    Alert(String),
}

impl Modal {
    pub fn text(&self) -> String {
        match self {
            Modal::Clear => "현재 조합을 모두 해제할까요?".into(),
            Modal::Delete(_, name) => format!("'{name}' 프리셋을 삭제할까요?"),
            Modal::Alert(m) => m.clone(),
        }
    }
}

pub struct BuffBookView {
    tools: Rc<dyn ProfileTools>,
    pub book: Book,
    pub search: Entity<InputState>,
    pub name: Entity<InputState>,
    pub modal: Option<Modal>,
    /// 조합을 읽은 플레이 프로필
    profile: Option<String>,
    focus: FocusHandle,
    _observe: Subscription,
    _subscriptions: Vec<Subscription>,
}

impl BuffBookView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`: 열린 목록·창 안 물음을 먼저 닫고, 없으면 창을 닫는다
        crate::esc_close::bind(window, cx, |v: &mut Self, _, cx| {
            if v.modal.is_none() {
                return false;
            }
            v.cancel_modal(cx);
            true
        });
        let search = cx.new(|cx| InputState::new(window, cx).placeholder("이름이나 효과로 검색"));
        let name = cx.new(|cx| InputState::new(window, cx).placeholder("새 프리셋 이름"));
        let subscriptions = vec![
            cx.subscribe_in(
                &search,
                window,
                |this, state, e: &InputEvent, window, cx| {
                    if matches!(e, InputEvent::Change) {
                        let q = state.read(cx).value().to_string();
                        this.run(window, cx, |b, s| {
                            b.set_query(&q, s);
                            Ok(())
                        });
                    }
                },
            ),
            cx.subscribe_in(
                &name,
                window,
                |this, state, e: &InputEvent, window, cx| match e {
                    InputEvent::Change => this.book.name = state.read(cx).value().to_string(),
                    InputEvent::PressEnter { .. } => this.save(window, cx),
                    _ => {}
                },
            ),
            crate::profile_applied::watch(window, cx, |this, applied, window, cx| {
                if applied.tools_changed {
                    this.run(window, cx, |b, s| {
                        b.external_change(s);
                        Ok(())
                    });
                }
            }),
        ];
        crate::tool_drafts::watch(
            ID,
            "버프 백과",
            "버프 백과의 프리셋을 저장하거나 편집을 취소한 뒤 프로필을 전환해 주세요.",
            |v: &Self| v.modal.is_some() || v.book.has_active_mode(),
            cx,
        );
        let model = RecordingModel::global(cx);
        let observe = cx.observe_in(&model, window, |this, model, window, cx| {
            let active = model.read(cx).active.clone();
            if active != this.profile {
                this.profile = active;
                this.run(window, cx, |b, s| {
                    b.external_change(s);
                    Ok(())
                });
            }
        });
        let tools = profile_tools::tools(cx);
        let book = {
            let mut store = ToolsStore {
                tools: tools.as_ref(),
                cx,
            };
            Book::open(st::load_buffs(BUFFS_JSON), &mut store)
        };
        // 기존처럼 검색 칸에 초점을 주지 않는다(초점 테두리 없음). Esc는 창 초점으로 받는다.
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        let mut view = Self {
            profile: RecordingModel::global(cx).read(cx).active.clone(),
            tools,
            book,
            search,
            name,
            modal: None,
            focus,
            _observe: observe,
            _subscriptions: subscriptions,
        };
        view.sync_name(window, cx);
        view
    }

    /// 화면 상태를 바꾸는 일을 한다. 막히면 알림을, 저장이 실패하면 글을 띄우고 다시 그린다.
    fn run(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut Book, &mut dyn BookStore) -> Result<(), String>,
    ) {
        let tools = self.tools.clone();
        let result = {
            let mut store = ToolsStore {
                tools: tools.as_ref(),
                cx,
            };
            let r = f(&mut self.book, &mut store);
            match r {
                Err(e) if e != st::RECEIVED_MESSAGE && e != st::EMPTY_MESSAGE => {
                    self.book.rerender(&mut store);
                    Err(format!("저장하지 못했습니다. {e}"))
                }
                other => other,
            }
        };
        if let Err(e) = result {
            self.modal = Some(Modal::Alert(e));
        }
        self.sync_name(window, cx);
        cx.notify();
    }

    /// 이름 칸을 화면 상태와 맞춘다 (편집을 시작·끝내면 이름이 바뀐다).
    fn sync_name(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let want = self.book.name.clone();
        if self.name.read(cx).value() != want.as_str() {
            self.name.update(cx, |s, cx| s.set_value(want, window, cx));
        }
    }

    pub fn set_category(&mut self, c: &'static str, window: &mut Window, cx: &mut Context<Self>) {
        self.run(window, cx, |b, s| {
            b.set_category(c, s);
            Ok(())
        });
    }

    pub fn toggle_selected_only(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run(window, cx, |b, s| {
            b.toggle_selected_only(s);
            Ok(())
        });
    }

    pub fn inspect(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.run(window, cx, |b, s| {
            b.inspect(&id, s);
            Ok(())
        });
    }

    pub fn toggle(&mut self, id: String, window: &mut Window, cx: &mut Context<Self>) {
        self.run(window, cx, |b, s| b.toggle_selection(&id, s));
    }

    pub fn begin_creation(
        &mut self,
        mode: CreationMode,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.run(window, cx, |b, s| {
            b.begin_creation(mode, s);
            Ok(())
        });
        // 기존 `nameInput.focus(); nameInput.select()`: 이미 만드는 중이면 적던 이름을 골라 둔다.
        self.name.update(cx, |s, cx| s.focus(window, cx));
        window.dispatch_action(Box::new(gpui_kit::component::input::SelectAll), cx);
    }

    pub fn begin_editing(&mut self, id: Value, window: &mut Window, cx: &mut Context<Self>) {
        self.run(window, cx, |b, s| {
            b.begin_editing(&id, s);
            Ok(())
        });
        self.name.update(cx, |s, cx| s.focus(window, cx));
    }

    pub fn cancel_editing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run(window, cx, |b, s| {
            b.cancel_editing(s);
            Ok(())
        });
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.run(window, cx, |b, s| b.save_preset(|| now_ms() as f64, s));
    }

    /// 프리셋 카드 본문을 눌렀을 때
    pub fn apply_card(&mut self, kind: CardKind, window: &mut Window, cx: &mut Context<Self>) {
        match kind {
            CardKind::Draft => self.name.update(cx, |s, cx| s.focus(window, cx)),
            CardKind::Direct => self.run(window, cx, |b, s| b.use_direct(s)),
            CardKind::Standard => self.run(window, cx, |b, s| b.select_preset(None, s)),
            CardKind::User(id) => self.run(window, cx, |b, s| b.select_preset(Some(&id), s)),
        }
    }

    pub fn ask_clear(&mut self, cx: &mut Context<Self>) {
        if !self.book.selected.is_empty() {
            self.modal = Some(Modal::Clear);
            cx.notify();
        }
    }

    pub fn ask_delete(&mut self, id: Value, cx: &mut Context<Self>) {
        let tools = self.tools.clone();
        let name = {
            let mut store = ToolsStore {
                tools: tools.as_ref(),
                cx,
            };
            self.book.delete_target(&id, &mut store)
        };
        if let Some(name) = name {
            self.modal = Some(Modal::Delete(id, name));
            cx.notify();
        }
    }

    pub fn confirm_modal(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.modal.take() {
            Some(Modal::Clear) => self.run(window, cx, |b, s| b.deselect(s)),
            Some(Modal::Delete(id, _)) => self.run(window, cx, |b, s| b.delete_preset(&id, s)),
            _ => cx.notify(),
        }
    }

    pub fn cancel_modal(&mut self, cx: &mut Context<Self>) {
        self.modal = None;
        cx.notify();
    }

    pub fn open_official(&mut self, cx: &mut Context<Self>) {
        if tw_win32::open_url(tw_core::tools::buff_book::OFFICIAL_URL).is_err() {
            self.modal = Some(Modal::Alert("공식 안내를 열지 못했습니다.".into()));
            cx.notify();
        }
    }
}

impl Render for BuffBookView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 기존 `installManagedWindowResizeHandle`: 모든 도구 창의 오른쪽 아래 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

impl BuffBookView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        view::render(self, window, cx)
    }
}
