//! 갤러리 모니터 창 (기존 `gallery.html`·`monitor-preferences`, 규칙은 [`tw_core::gallery`], 감시는 [`crate::gallery_board`]).
//!
//! 기능 계약
//! - 머리: 키워드 표시(`전체 알림`/`키워드 N`), 키워드 설정 열기, 알림 켜기·끄기(종 모양), 새로고침, 닫기. 연결 상태(Connected/Disconnected).
//! - 안내 띠: 키워드가 없으면 "모든 새 글 알림을 수신 중입니다"와 "키워드 추가", 있으면 "N개의 키워드를 감시 중입니다"·키워드 목록과 "설정 변경".
//! - 키워드 설정 칸: 넣고 Enter·추가, 칩의 ×로 빼기. 바뀔 때마다 프로필 공통 설정(`galleryKeywords`)에 바로 저장한다.
//! - 감시 글: 번호나 주소를 넣고 Enter·추가(숫자가 없으면 안내), 줄을 누르면 글을 브라우저로 열고 휴지통으로 뺀다. 댓글 수를 모르면 `?`.
//! - 최신 글 20개: 번호·제목·댓글 수, 누르면 브라우저로 연다.
//! - 창을 열면 바로 확인하고(기존 `refreshGallery`) 메뉴의 새 활동 점을 지운다. 켜기·키워드는 프로필을 고른 뒤 바꿀 수 있다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde_json::Value;
use tw_core::gallery::{self, BAD_INPUT, KEYWORDS_KEY, NOTIFY_KEY};

use crate::feature::{Feature, FeatureId};
use crate::gallery_board::{self, GalleryBoard};
use crate::settings_source::{self, SettingsSource};

pub const ID: FeatureId = FeatureId("gallery");

pub struct Gallery;

impl Feature for Gallery {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "갤러리 모니터"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(300.), px(80.)),
                size: size(px(420.), px(720.)),
            })),
            titlebar: Some(TitlebarOptions {
                title: Some("갤러리 모니터".into()),
                ..Default::default()
            }),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| GalleryView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct GalleryView {
    pub profile: Option<String>,
    pub notify: bool,
    pub keywords: Vec<String>,
    /// 키워드 설정 칸을 펼쳤는가
    pub editing: bool,
    pub watch_input: Entity<InputState>,
    pub keyword_input: Entity<InputState>,
    pub adding: bool,
    pub message: Option<SharedString>,
    source: Option<Rc<dyn SettingsSource>>,
    pub focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl GalleryView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let watch_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("글 번호 또는 URL 입력..."));
        let keyword_input = cx.new(|cx| InputState::new(window, cx).placeholder("키워드 입력"));
        let mut subscriptions = vec![
            cx.subscribe_in(
                &watch_input,
                window,
                |this, _, e: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = e {
                        this.add_watch(window, cx);
                    }
                },
            ),
            cx.subscribe_in(
                &keyword_input,
                window,
                |this, _, e: &InputEvent, window, cx| {
                    if let InputEvent::PressEnter { .. } = e {
                        this.add_keyword(window, cx);
                    }
                },
            ),
        ];
        if let Some(board) = GalleryBoard::try_global(cx) {
            subscriptions.push(cx.observe(&board, |_, _, cx| cx.notify()));
        }
        subscriptions.push(crate::profile_applied::watch(
            window,
            cx,
            |this, _, _, cx| {
                this.load(cx);
                cx.notify();
            },
        ));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            profile: None,
            notify: false,
            keywords: Vec::new(),
            editing: false,
            watch_input,
            keyword_input,
            adding: false,
            message: None,
            source: settings_source::source(cx),
            focus,
            _subscriptions: subscriptions,
        };
        view.load(cx);
        gallery_board::clear_unseen(cx);
        gallery_board::check(cx).detach();
        view
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        match self.source.clone().map(|s| s.current(cx)) {
            Some(Ok(Some(p))) => {
                (self.notify, self.keywords) = gallery::settings_from(&p.values);
                self.profile = Some(p.id);
            }
            Some(Err(e)) => self.message = Some(e.into()),
            _ => {
                self.profile = None;
                self.message = Some("프로필을 고른 뒤 알림 설정을 바꿀 수 있습니다.".into());
            }
        }
    }

    fn save(&mut self, key: &str, value: Value, cx: &mut Context<Self>) -> bool {
        let result = match (self.source.clone(), self.profile.clone()) {
            (Some(source), Some(id)) => source.save(&id, key, Some(value), cx),
            _ => Err("프로필을 고른 뒤 알림 설정을 바꿀 수 있습니다.".into()),
        };
        let ok = result.is_ok();
        self.message = result.err().map(Into::into);
        self.load(cx);
        cx.notify();
        ok
    }

    /// 알림 켜기·끄기 (켜면 지금을 기준점으로 다시 잡는다)
    pub fn toggle_notify(&mut self, cx: &mut Context<Self>) {
        let next = !self.notify;
        if self.save(NOTIFY_KEY, Value::Bool(next), cx) && next {
            gallery_board::reset_baseline(cx);
        }
    }

    pub fn refresh(&mut self, cx: &mut Context<Self>) {
        gallery_board::check(cx).detach();
    }

    pub fn toggle_editing(&mut self, cx: &mut Context<Self>) {
        self.editing = !self.editing;
        cx.notify();
    }

    pub fn add_keyword(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let text = self.keyword_input.read(cx).value().to_string();
        let mut list = self.keywords.clone();
        if tw_core::word_alarm::add_keyword(&mut list, &text)
            && self.save(KEYWORDS_KEY, Value::from(list), cx)
        {
            self.keyword_input
                .update(cx, |s, cx| s.set_value("", window, cx));
        }
    }

    pub fn remove_keyword(&mut self, index: usize, cx: &mut Context<Self>) {
        let mut list = self.keywords.clone();
        if index < list.len() {
            list.remove(index);
            self.save(KEYWORDS_KEY, Value::from(list), cx);
        }
    }

    pub fn add_watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.adding {
            return;
        }
        let text = self.watch_input.read(cx).value().to_string();
        let Some(no) = gallery::post_no_from_input(&text) else {
            self.message = Some(BAD_INPUT.into());
            cx.notify();
            return;
        };
        self.adding = true;
        self.message = None;
        cx.notify();
        let job = gallery_board::add_watch(no, cx);
        cx.spawn_in(window, async move |this, cx| {
            job.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.adding = false;
                this.watch_input
                    .update(cx, |s, cx| s.set_value("", window, cx));
                cx.notify();
            });
        })
        .detach();
    }

    pub fn remove_watch(&mut self, no: i64, cx: &mut Context<Self>) {
        gallery_board::remove_watch(no, cx);
    }

    pub fn open_post(&mut self, no: i64, cx: &mut Context<Self>) {
        self.message = crate::links::open_link(&gallery::view_url(no), cx)
            .err()
            .map(|e| format!("글을 열지 못했습니다. {e}").into());
        cx.notify();
    }
}

impl Render for GalleryView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
