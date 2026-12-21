//! 갤러리 모니터 창 (기존 `gallery.html`·`monitor-preferences`, 규칙은 [`tw_core::gallery`], 감시는 [`crate::gallery_board`]).
//!
//! 기능 계약
//! - 머리: 키워드 표시(`전체 알림`/`키워드 N`), 키워드 설정 열기, 알림 켜기·끄기(종 모양), 새로고침, 닫기. 연결 상태(Connected/Disconnected).
//! - 안내 띠: 키워드가 없으면 "모든 새 글 알림을 수신 중입니다"와 "키워드 추가", 있으면 "N개의 키워드를 감시 중입니다"·키워드 목록과 "설정 변경".
//! - 키워드 설정 대화상자([`super::monitor_prefs`]): 넣고 Enter·추가, 칩으로 빼기, 저장하면 프로필 공통 설정(`galleryKeywords`)에
//!   연 뒤 더하고 뺀 것만 적용한다. 닫기·Esc는 초안을 버린다.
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
use tw_core::gallery::{self, KEYWORDS_KEY, NOTIFY_KEY};

use crate::feature::{Feature, FeatureId};
use crate::gallery_board::{self, GalleryBoard};
use crate::settings_source::{self, SettingsSource};
use crate::widgets::NO_PROFILE;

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
                size: size(px(450.), px(600.)),
            })),
            titlebar: crate::window_frame::titlebar("갤러리 모니터"),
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
    /// 키워드 설정 대화상자
    pub prefs: super::monitor_prefs::PrefsDialog,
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
        // 기존 `bindEscapeClose`: 열린 목록·창 안 물음을 먼저 닫고, 없으면 창을 닫는다
        crate::esc_close::bind(window, cx, |v: &mut Self, _, cx| {
            if !v.prefs.is_open() {
                return false;
            }
            v.prefs.close();
            cx.notify();
            true
        });
        let watch_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("글 번호 또는 URL 입력..."));
        let keyword_input = cx.new(|cx| InputState::new(window, cx).placeholder("키워드 입력"));
        let mut subscriptions = vec![
            // 기존 알림 키워드 칸 `maxlength="500"`
            crate::widgets::limit::max_length(&keyword_input, 500, window, cx),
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
                        super::monitor_prefs::add_from_input(this, window, cx);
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
        subscriptions.extend(crate::profile_applied::watch_switch(
            cx,
            |v: &Self| v.profile.clone(),
            |v, cx| {
                v.prefs.close();
                v.load(cx);
            },
        ));
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        let mut view = Self {
            profile: None,
            notify: false,
            keywords: Vec::new(),
            prefs: Default::default(),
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
        // 개발용 화면 확인: `TWEAK_DIALOG=prefs`면 설정 대화상자를 연 채로 시작한다.
        if cfg!(debug_assertions) && std::env::var("TWEAK_DIALOG").as_deref() == Ok("prefs") {
            view.open_prefs(window, cx);
        }
        gallery_board::check(cx).detach();
        view
    }

    pub fn load(&mut self, cx: &mut Context<Self>) {
        match self.source.clone().map(|s| s.current(cx)) {
            Some(Ok(Some(p))) => {
                (self.notify, self.keywords) = gallery::settings_from(&p.values);
                self.profile = Some(p.id);
                // 고르기 전의 안내는 지운다. 저장 실패 같은 다른 알림은 둔다.
                self.message.take_if(|m| *m == NO_PROFILE);
            }
            Some(Err(e)) => self.message = Some(e.into()),
            _ => {
                self.profile = None;
                self.message = Some(NO_PROFILE.into());
            }
        }
    }

    fn save(&mut self, key: &str, value: Value, cx: &mut Context<Self>) -> bool {
        let result = match (self.source.clone(), self.profile.clone()) {
            (Some(source), Some(id)) => source.save(&id, key, Some(value), cx),
            _ => Err(NO_PROFILE.into()),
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

    /// 키워드 설정 대화상자를 연다.
    pub fn open_prefs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load(cx);
        self.prefs.open(self.keywords.clone(), None);
        if self.profile.is_none() {
            self.prefs.status = self.message.clone();
        }
        // 기존: 대화상자를 열면 키워드 칸에 초점 (`input.focus()`)
        self.keyword_input.update(cx, |s, cx| s.focus(window, cx));
        cx.notify();
    }

    pub fn add_watch(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.adding {
            return;
        }
        let text = self.watch_input.read(cx).value().to_string();
        let no = match gallery::watch_target(&text) {
            Ok(no) => no,
            Err(message) => {
                self.message = Some(message.into());
                cx.notify();
                return;
            }
        };
        self.adding = true;
        self.message = None;
        cx.notify();
        let job = gallery_board::add_watch(no, cx);
        cx.spawn_in(window, async move |this, cx| {
            job.await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.adding = false;
                // 기존 `finally { input.focus() }`: 이어서 다른 글을 넣을 수 있게 칸으로 돌아간다.
                this.watch_input.update(cx, |s, cx| {
                    s.set_value("", window, cx);
                    s.focus(window, cx);
                });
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

impl super::monitor_prefs::PrefsHost for GalleryView {
    fn prefs(&mut self) -> &mut super::monitor_prefs::PrefsDialog {
        &mut self.prefs
    }
    fn keyword_input(&self) -> Entity<InputState> {
        self.keyword_input.clone()
    }
    fn save_prefs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        use tw_core::monitor_prefs::{SAVE_FAILED, merge_keywords};
        super::monitor_prefs::add_from_input(self, window, cx);
        let Some(change) = self.prefs.draft.as_ref().map(|d| d.change()) else {
            return;
        };
        if change.is_empty() {
            self.prefs.close();
            cx.notify();
            return;
        }
        // 그사이 다른 곳에서 바뀐 목록에 적용한다.
        self.load(cx);
        let list = merge_keywords(&self.keywords, &change);
        if self.save(KEYWORDS_KEY, Value::from(list), cx) {
            self.prefs.close();
        } else {
            self.prefs.status = Some(self.message.clone().unwrap_or(SAVE_FAILED.into()));
        }
        cx.notify();
    }
}

impl Render for GalleryView {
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

impl GalleryView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
