//! 게임 화면 고정 메모 (기존 `game-overlay.html`의 `#pinned-note-hud`).
//!
//! - 본문은 지금 프로필의 메모([`RecordingModel::pinned_note`]), 모양은 기기 설정([`super::Style`])을 따른다.
//! - 기본 위치는 게임 창 왼쪽 위에서 오른쪽 24, 아래 390(기존 위치). 클릭 투과를 끄면 끌어 옮길 수 있다.
//! - 배경을 끄면 제목 줄과 판 없이 글자만 보인다(HUD 위치 편집 중에는 제목 줄을 보인다).
//! - 본문이 창보다 길면 아래에 안내를 붙인다. HUD 위치 편집 중에는 본문을 스크롤해 끝까지 읽는다.

use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::pinned_note::{
    HUD_HEIGHT, HUD_WIDTH, color_value, display_text, overflow_hint, overflows,
};
use tw_core::{GameCorner, RelativePosition};

use super::Style;
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::RecordingModel;
use crate::theme::{alpha, tw};
use crate::widgets::icon;

pub const HUD_ID: FeatureId = FeatureId("pinned-note-hud");

/// 게임 창 기준 처음 자리
pub const DEFAULT_POSITION: RelativePosition = RelativePosition::new(GameCorner::TopLeft, 24, 390);

pub struct PinnedNoteHud;

impl Feature for PinnedNoteHud {
    fn id(&self) -> FeatureId {
        HUD_ID
    }
    fn title(&self) -> &'static str {
        "고정 메모 HUD"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: HUD_ID,
            width: HUD_WIDTH,
            height: HUD_HEIGHT,
            placement: OverlayPlacement::Movable(DEFAULT_POSITION),
            click: ClickMode::Hud,
        };
        overlay::open(spec, cx, |_, cx| cx.new(PinnedNoteHudView::new))
    }
}

pub struct PinnedNoteHudView {
    scroll: NoteScroll,
    _observe: Vec<Subscription>,
}

/// 본문 스크롤. 편집을 마쳐도 내려 둔 자리를 지키고(기존 CSS `overflow:hidden`은 scrollTop을 남긴다),
/// 글이 바뀌면 맨 위로 돌린다 (기존 `text.scrollTop = 0`).
#[derive(Default)]
pub struct NoteScroll {
    pub handle: ScrollHandle,
    shown: String,
}

impl NoteScroll {
    /// 그릴 글을 알린다. 바뀌었으면 맨 위로 돌린다.
    pub fn follow(&mut self, text: &str) {
        if text.trim() != self.shown {
            self.shown = text.trim().to_string();
            self.handle.set_offset(point(px(0.), px(0.)));
        }
    }
}

impl PinnedNoteHudView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let board = crate::hud_edit::HudBoard::global(cx);
        Self {
            scroll: NoteScroll::default(),
            _observe: vec![
                cx.observe(&model, |_, _, cx| cx.notify()),
                cx.observe(&board, |_, _, cx| cx.notify()),
                cx.observe_global::<DeviceSettings>(|_, cx| cx.notify()),
            ],
        }
    }
}

/// 메모 판 (편집 창 미리보기도 같은 모양을 쓴다)
pub fn card(
    text: &str,
    style: &Style,
    max_height: Option<f32>,
    editing: bool,
    scroll: &ScrollHandle,
) -> Stateful<Div> {
    let body = div()
        .id("note-text")
        .min_h_0()
        .text_size(px(f32::from(style.font)))
        .line_height(relative(1.5))
        .text_color(rgb(color_value(&style.color)))
        .whitespace_normal()
        .child(display_text(text))
        .test_support();
    let hint = (max_height.is_some() && overflows(text, style.font, style.background)).then(|| {
        div()
            .id("note-overflow")
            .mt(px(8.))
            .flex_none()
            .text_size(px(12.))
            .text_color(rgb(tw::SLATE_400))
            .children(
                overflow_hint(editing)
                    .lines()
                    .map(|l| div().child(l.to_string())),
            )
            .test_support()
    });
    div()
        .id("note-card")
        .w_full()
        .flex()
        .flex_col()
        .overflow_hidden()
        .when_some(max_height, |d, h| d.max_h(px(h)))
        .when(style.background, |d| {
            d.p(px(12.))
                .rounded(px(12.))
                .bg(alpha(0x0f121e, 0.82))
                .border_1()
                .border_color(alpha(tw::AMBER_400, 0.3))
        })
        .when(!style.background, |d| d.p(px(4.)))
        // 기존: 글자만 모드도 HUD 위치 편집 중에는 제목 줄을 보인다.
        .when(style.background || editing, |d| {
            d.child(
                div()
                    .id("note-heading")
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .mb(px(8.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::AMBER_400))
                    .child(icon("sticky-note", 14., tw::AMBER_400))
                    .child("고정 메모")
                    .test_support(),
            )
        })
        // 기존 `body.hud-edit-mode #pinned-note-content { overflow-y:auto }`
        .child(
            div()
                .id("note-body")
                .track_scroll(scroll)
                .flex_1()
                .min_h_0()
                .map(|d| {
                    if editing {
                        d.overflow_y_scroll()
                    } else {
                        d.overflow_hidden()
                    }
                })
                // 기존 편집 모드의 `overflow-y:auto`만 막대를 보인다.
                .scrollbar_for(scroll, Tone::PANEL)
                .scrollbar_shown(editing)
                .child(body),
        )
        .children(hint)
}

impl Render for PinnedNoteHudView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let text = RecordingModel::global(cx).read(cx).pinned_note.clone();
        self.scroll.follow(&text);
        let style = Style::read(cx);
        div()
            .id("pinned-note-hud")
            .size_full()
            .flex()
            .flex_col()
            .items_start()
            .child(crate::hud_edit::card(
                HUD_ID,
                card(
                    &text,
                    &style,
                    Some(HUD_HEIGHT),
                    crate::hud_edit::editing(cx),
                    &self.scroll.handle,
                ),
            ))
            .test_support()
    }
}
