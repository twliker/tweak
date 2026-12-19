//! 닉네임 정보·메모 창 (기존 `renderer/nickname-notes.ts`의 메모 대화상자와 메모 목록, 규칙은 [`tw_core::nickname_notes`]).
//!
//! 기능 계약
//! - 채팅 창 닉네임을 우클릭하거나 닉네임 옆 메모 배지를 누르면 그 닉네임의 정보·메모 편집을 연다(닉네임은 고칠 수 없다).
//! - 채팅 창 제목줄 "메모" 단추는 지금 서버의 메모 목록을 연다("하이아칸 · N개", 닉네임 순). 항목을 누르면 편집,
//!   "메모 추가"는 닉네임을 직접 적는 편집을 연다. 목록이 비면 안내 글.
//! - 편집: 서버 이름, 닉네임, 저장해 둔 에타 자료의 캐릭터·레벨과 기준일(오늘 자료가 아니면 "이전 자료"), 메모(200자).
//!   저장(Enter)·삭제(빈 메모로 저장)·취소(Esc). 저장에 실패하면 이유를 보이고 편집을 둔다.
//!   목록에서 연 편집은 끝나면 목록으로 돌아가고, 채팅에서 연 편집은 창을 닫는다.
//! - 메모는 지금 프로필의 공통 설정(`nicknameNotes`)에 저장하고, 저장한 목록은 채팅 창에 바로 보인다.
//!   프로필을 고르기 전에는 저장하지 않는다.

mod view;

#[cfg(test)]
mod tests;

use gpui_kit::component::input::{InputEvent, InputState, TextareaState};
use gpui_kit::*;
use tw_core::nickname_notes::{self as rules, NicknameNote};

use crate::feature::{Feature, FeatureId};
use crate::settings_source;
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("nickname-notes");
pub const NEED_PROFILE: &str = "메모를 저장할 프로필을 먼저 선택해 주세요.";
pub const SAVE_FAILED: &str = "저장하지 못했습니다. 다시 시도하세요.";

pub struct NicknameNotesFeature;

impl Feature for NicknameNotesFeature {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "닉네임 메모"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(320.), px(160.)),
                size: size(px(420.), px(660.)),
            })),
            titlebar: crate::window_frame::titlebar("닉네임 메모"),
            ..Default::default()
        };
        let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| NicknameNotesView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 창에 보낼 요청
#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    List,
    /// 닉네임 편집 (`None`이면 닉네임을 적는 새 메모)
    Edit(Option<String>),
}

#[derive(Default)]
pub struct NoteDesk {
    pending: Option<Request>,
}

struct NoteDeskHandle(Entity<NoteDesk>);

impl Global for NoteDeskHandle {}

fn desk(cx: &mut App) -> Entity<NoteDesk> {
    if let Some(h) = cx.try_global::<NoteDeskHandle>() {
        return h.0.clone();
    }
    let entity = cx.new(|_| NoteDesk::default());
    cx.set_global(NoteDeskHandle(entity.clone()));
    entity
}

fn send(request: Request, cx: &mut App) {
    desk(cx).update(cx, |d, cx| {
        d.pending = Some(request);
        cx.notify();
    });
    if let Err(e) = WindowRegistry::open(ID, cx) {
        eprintln!("[메모] 닉네임 메모 창을 열지 못했습니다: {e}");
    }
}

/// 채팅 닉네임의 정보·메모 편집을 연다.
pub fn open_note(nickname: &str, cx: &mut App) {
    send(Request::Edit(Some(nickname.trim().to_string())), cx);
}

/// 메모 목록을 연다.
pub fn open_list(cx: &mut App) {
    send(Request::List, cx);
}

/// 지금 프로필의 메모와 내 서버 (기록 엔진이 프로필 설정을 읽을 때마다 [`sync`]로 맞춘다)
pub struct NoteBook {
    pub server: u32,
    pub notes: Vec<NicknameNote>,
}

struct NoteBookHandle(Entity<NoteBook>);

impl Global for NoteBookHandle {}

pub fn book(cx: &mut App) -> Entity<NoteBook> {
    if let Some(h) = cx.try_global::<NoteBookHandle>() {
        return h.0.clone();
    }
    let entity = cx.new(|_| NoteBook {
        server: 7,
        notes: Vec::new(),
    });
    cx.set_global(NoteBookHandle(entity.clone()));
    entity
}

/// 메모·서버가 바뀌었으면 알린다.
pub fn sync(server: u32, notes: Vec<NicknameNote>, cx: &mut App) {
    let book = book(cx);
    let changed = {
        let b = book.read(cx);
        b.server != server || b.notes != notes
    };
    if changed {
        book.update(cx, |b, cx| {
            b.server = server;
            b.notes = notes;
            cx.notify();
        });
    }
}

/// 지금 서버와 메모 목록
pub fn notes(cx: &mut App) -> (u32, Vec<NicknameNote>) {
    let book = book(cx);
    let b = book.read(cx);
    (b.server, b.notes.clone())
}

/// 채팅 닉네임 옆 배지 자료 (그릴 때 한 번 모은다)
pub struct Badges {
    server: u32,
    notes: Vec<NicknameNote>,
    index: Option<std::sync::Arc<tw_core::tools::eta_ranking::Index>>,
}

impl Badges {
    pub fn gather(cx: &mut App) -> Self {
        let (server, notes) = notes(cx);
        Self {
            server,
            notes,
            index: crate::eta_levels::index(cx),
        }
    }

    /// 보낸 사람의 에타 레벨
    pub fn level(&self, sender: &str) -> Option<f64> {
        self.index
            .as_ref()?
            .find(self.server, sender)
            .map(|e| e.level)
    }

    /// 보낸 사람의 메모 전문
    pub fn note(&self, sender: &str) -> Option<&str> {
        rules::find(&self.notes, self.server, sender).map(|n| n.note.as_str())
    }
}

/// 메모 하나를 저장한다(빈 메모면 지운다). 최신 프로필 값에 합쳐 저장하고 채팅 창에 바로 알린다.
pub fn save_note(server: u32, nickname: &str, note: &str, cx: &mut App) -> Result<(), String> {
    let source = settings_source::source(cx).ok_or(NEED_PROFILE)?;
    let profile = source.current(cx)?.ok_or(NEED_PROFILE)?;
    let current = rules::parse(profile.values.get(rules::KEY));
    let next = rules::update(&current, server, nickname, note).ok_or(rules::SAVE_ERROR)?;
    source
        .save(&profile.id, rules::KEY, Some(rules::to_value(&next)), cx)
        .map_err(|e| {
            eprintln!("[메모] 저장 실패: {e}");
            SAVE_FAILED.to_string()
        })?;
    sync(server_of(cx), next, cx);
    Ok(())
}

fn server_of(cx: &mut App) -> u32 {
    book(cx).read(cx).server
}

#[derive(Clone, Debug, PartialEq)]
pub enum Mode {
    List,
    Edit {
        /// 채팅에서 연 닉네임 (고칠 수 없다)
        fixed: Option<String>,
        from_list: bool,
    },
}

pub struct NicknameNotesView {
    pub mode: Mode,
    /// 편집을 연 때의 서버
    pub server: u32,
    pub nickname: Entity<InputState>,
    pub note: Entity<TextareaState>,
    pub error: Option<SharedString>,
    focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl NicknameNotesView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let nickname = cx.new(|cx| InputState::new(window, cx).placeholder("닉네임"));
        // 기존 `textarea rows=3`: Enter는 줄바꿈, 저장은 닉네임 칸 Enter나 저장 단추
        let note =
            cx.new(|cx| TextareaState::new(window, cx).placeholder("거래했던 분, 클럽원 부캐 등"));
        let desk = desk(cx);
        let book = book(cx);
        let subscriptions = vec![
            // 기존 `maxlength` 닉네임 40, 메모 200
            crate::widgets::limit::max_length(&nickname, 40, window, cx),
            crate::widgets::limit::max_length_area(&note, 200, window, cx),
            cx.subscribe_in(
                &nickname,
                window,
                |this, _, e: &InputEvent, window, cx| match e {
                    InputEvent::Change => {
                        this.error = None;
                        cx.notify();
                    }
                    InputEvent::PressEnter { .. } => this.save(window, cx),
                    _ => {}
                },
            ),
            cx.observe_in(&desk, window, |this, desk, window, cx| {
                if let Some(r) = desk.update(cx, |d, _| d.pending.take()) {
                    this.apply(r, window, cx);
                }
            }),
            cx.observe(&book, |_, _, cx| cx.notify()),
        ];
        let mut view = Self {
            mode: Mode::List,
            server: server_of(cx),
            nickname,
            note,
            error: None,
            focus: cx.focus_handle(),
            _subscriptions: subscriptions,
        };
        let first = desk.update(cx, |d, _| d.pending.take());
        view.apply(first.unwrap_or(Request::List), window, cx);
        // 개발용 화면 확인: `TWEAK_DIALOG=edit`면 첫 메모 편집을 연 채로 시작한다.
        if cfg!(debug_assertions) && std::env::var("TWEAK_DIALOG").as_deref() == Ok("edit") {
            let (server, all) = notes(cx);
            let first = rules::for_server(&all, server)
                .into_iter()
                .next()
                .map(|n| n.nickname);
            view.edit(first, true, window, cx);
        }
        view
    }

    pub fn apply(&mut self, request: Request, window: &mut Window, cx: &mut Context<Self>) {
        match request {
            Request::List => {
                self.mode = Mode::List;
                self.error = None;
                self.server = server_of(cx);
                self.focus.focus(window, cx);
                cx.notify();
            }
            Request::Edit(nickname) => self.edit(nickname, false, window, cx),
        }
    }

    /// 편집을 연다.
    pub fn edit(
        &mut self,
        nickname: Option<String>,
        from_list: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (server, notes) = notes(cx);
        self.server = server;
        let text = nickname
            .as_deref()
            .and_then(|n| rules::find(&notes, server, n))
            .map(|n| n.note.clone())
            .unwrap_or_default();
        let name = nickname.clone().unwrap_or_default();
        self.nickname
            .update(cx, |s, cx| s.set_value(name, window, cx));
        self.note.update(cx, |s, cx| s.set_value(text, window, cx));
        let fixed = nickname.filter(|n| !n.is_empty());
        if fixed.is_some() {
            self.note.update(cx, |s, cx| s.focus(window, cx));
        } else {
            self.nickname.update(cx, |s, cx| s.focus(window, cx));
        }
        self.mode = Mode::Edit { fixed, from_list };
        self.error = None;
        cx.notify();
    }

    /// 편집 중인 닉네임
    pub fn current_nickname(&self, cx: &App) -> String {
        match &self.mode {
            Mode::Edit {
                fixed: Some(name), ..
            } => name.clone(),
            _ => self.nickname.read(cx).value().to_string(),
        }
    }

    fn finish(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.mode {
            Mode::Edit {
                from_list: true, ..
            } => {
                self.mode = Mode::List;
                self.error = None;
                self.focus.focus(window, cx);
                cx.notify();
            }
            _ => window.remove_window(),
        }
    }

    fn store(&mut self, text: String, window: &mut Window, cx: &mut Context<Self>) {
        let nickname = self.current_nickname(cx);
        match save_note(self.server, &nickname, &text, cx) {
            Ok(()) => self.finish(window, cx),
            Err(e) => {
                self.error = Some(e.into());
                cx.notify();
            }
        }
    }

    pub fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !matches!(self.mode, Mode::Edit { .. }) {
            return;
        }
        let text = self.note.read(cx).value().to_string();
        self.store(text, window, cx);
    }

    pub fn remove(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.current_nickname(cx).trim().is_empty() {
            return;
        }
        self.store(String::new(), window, cx);
    }

    pub fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        match self.mode {
            Mode::List => window.remove_window(),
            _ => self.finish(window, cx),
        }
    }
}
