//! 스크롤 막대 (기존 `style.css`의 `::-webkit-scrollbar`).
//!
//! 기존 창은 모두 브라우저 스크롤 막대를 보였다: 공통 4px 슬레이트(`#334155`), 사이드바 3px 보라,
//! 채팅 10px 초록. GPUI는 스크롤 칸에 막대를 그리지 않으므로 여기서 같은 모양으로 얹는다.
//! 넘치지 않는 칸에는 막대가 나타나지 않는다(기존과 같음).
//!
//! - 스크롤 위치를 이미 [`ScrollHandle`]로 다루는 칸: `.track_scroll(&h)` 다음에 `.scrollbar_for(&h, Tone::PANEL)`
//! - 그 밖의 칸: `.overflow_y_scroll()` 다음에 `.scrollbar_y(Tone::PANEL)` (막대용 위치를 창이 기억한다)
//!
//! 막대는 그릴 때 마지막 자식으로 붙어 내용 위에 그려진다.

use std::panic::Location;

use gpui_kit::component::scroll::{Scrollbar, ScrollbarAxis, ScrollbarHandle, ScrollbarMode};
use gpui_kit::*;

/// 막대 모양 (기존 창별 `::-webkit-scrollbar` 규칙)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tone {
    width: f32,
    /// (색, 불투명도)
    track: (u32, f32),
    thumb: (u32, f32),
    thumb_hover: (u32, f32),
    /// 손잡이와 칸 가장자리 사이 (기존 손잡이 `border: 2px solid`가 만든 틈)
    inset: f32,
}

impl Tone {
    /// 흰 손잡이, 바탕 투명 (`.custom-scroll` 대부분)
    const fn white(width: f32, alpha: f32, hover: f32) -> Self {
        Self {
            width,
            track: (0, 0.),
            thumb: (0xffffff, alpha),
            thumb_hover: (0xffffff, hover),
            inset: 0.,
        }
    }

    /// 공통 `style.css`: 4px, 손잡이 `#334155`
    pub const PANEL: Self = Self {
        width: 4.,
        track: (0, 0.),
        thumb: (0x334155, 1.),
        thumb_hover: (0x334155, 1.),
        inset: 0.,
    };
    /// `.sidebar-scroll-area`: 3px 보라 .2 → .6
    pub const SIDEBAR: Self = Self {
        width: 3.,
        track: (0, 0.),
        thumb: (0xa855f7, 0.2),
        thumb_hover: (0xa855f7, 0.6),
        inset: 0.,
    };
    /// 채팅 `.chat-scroll-area`: 10px, 바탕 검정 .25, 초록 .3(테두리 2px) → .55
    pub const CHAT: Self = Self {
        width: 10.,
        track: (0, 0.25),
        thumb: (0x34d399, 0.3),
        thumb_hover: (0x34d399, 0.55),
        inset: 2.,
    };
    /// 숙제 체크리스트: 12px, 바탕 검정 .3, 보라 `#a78bfa` .4(테두리 2px) → .6
    pub const CHECKLIST: Self = Self {
        width: 12.,
        track: (0, 0.3),
        thumb: (0xa78bfa, 0.4),
        thumb_hover: (0xa78bfa, 0.6),
        inset: 2.,
    };
    /// 모험 일지: 6px 흰 .08 → .16
    pub const DIARY: Self = Self::white(6., 0.08, 0.16);
    /// 약어 사전·장비 사전·루미나: 5px 흰 .1 → .2
    pub const WHITE_5: Self = Self::white(5., 0.1, 0.2);
    /// 버프 도감·스톱워치: 6px 흰 .1 → .2
    pub const WHITE_6: Self = Self::white(6., 0.1, 0.2);
    /// 집중 채팅: 7px 흰 .1 → .2
    pub const FOCUSED_CHAT: Self = Self::white(7., 0.1, 0.2);
    /// 계수 계산기·논문 코어: 4px 흰 .08
    pub const FAINT_4: Self = Self::white(4., 0.08, 0.08);
    /// 경험치 상세·사기꾼 탐지 본문: 4px 흰 .1
    pub const WHITE_4: Self = Self::white(4., 0.1, 0.1);
    /// 사기꾼 탐지 대화 흐름 `.stream-box`: 3px 흰 .12
    pub const STREAM: Self = Self::white(3., 0.12, 0.12);
    /// 업데이트 안내 `.notice-content`: 6px 흰 .12 → .25
    pub const NOTICE: Self = Self::white(6., 0.12, 0.25);
    /// 시에나 오라: 3px 흰 .1 → 보라 .4
    pub const SIENA: Self = Self {
        width: 3.,
        track: (0, 0.),
        thumb: (0xffffff, 0.1),
        thumb_hover: (0xa855f7, 0.4),
        inset: 0.,
    };
    /// 장비 시뮬레이터: 6px, 바탕 검정 .1, 흰 .15 → .25
    pub const EQUIP_SIM: Self = Self {
        width: 6.,
        track: (0, 0.1),
        thumb: (0xffffff, 0.15),
        thumb_hover: (0xffffff, 0.25),
        inset: 0.,
    };
    /// 진화 계산기: 7px, 바탕 `#0f172a` .52, 손잡이 `#334155`
    pub const EVOLUTION: Self = Self {
        width: 7.,
        track: (0x0f172a, 0.52),
        thumb: (0x334155, 1.),
        thumb_hover: (0x334155, 1.),
        inset: 0.,
    };
    /// 사냥 경험치 계산기: 6px, 손잡이 `#94a3b8` .18
    pub const HUNTING: Self = Self {
        width: 6.,
        track: (0, 0.),
        thumb: (0x94a3b8, 0.18),
        thumb_hover: (0x94a3b8, 0.18),
        inset: 0.,
    };
    /// 사용 안내: 5px 보라 .25 → .45
    pub const GUIDE: Self = Self {
        width: 5.,
        track: (0, 0.),
        thumb: (0xa855f7, 0.25),
        thumb_hover: (0xa855f7, 0.45),
        inset: 0.,
    };
}

impl Tone {
    /// 막대 너비
    pub fn width(self) -> Pixels {
        px(self.width)
    }
}

/// 막대가 차지한 너비 (넘치지 않으면 0). 스크롤 칸 밖의 머리줄을 칸 내용과 맞출 때 쓴다.
pub fn gutter(handle: &ScrollHandle, tone: Tone) -> Pixels {
    if handle.max_offset().y > px(0.5) {
        px(tone.width)
    } else {
        px(0.)
    }
}

fn rgba((hex, a): (u32, f32)) -> Rgba {
    let mut c = gpui_kit::rgb(hex);
    c.a = a;
    c
}

/// 보이는 줄만 그리는 목록([`super::virtual_rows`])의 막대. 목록 바로 뒤의 형제로 둔다.
pub fn list_bar(id: &'static str, list: &ListState, tone: Tone) -> Div {
    bar_with_id(ElementId::Name(id.into()), list, tone)
}

fn bar_with_id<H: ScrollbarHandle + Clone>(id: ElementId, handle: &H, tone: Tone) -> Div {
    let thumb_w = px(tone.width - tone.inset * 2.);
    let (thumb, hover) = (rgba(tone.thumb), rgba(tone.thumb_hover));
    let track = move |s: gpui_kit::component::scroll::ScrollbarTrackStyle| {
        s.bg(rgba(tone.track).into()).width(px(tone.width))
    };
    // 크기 없는 자리에 두고 막대는 스크롤 칸의 보이는 영역(`handle`)에 그린다.
    // 칸을 덮거나 `top_0`으로 안쪽 여백 밖에 두면 그만큼 스크롤 길이가 늘어나므로,
    // 위치를 정하지 않아 내용 칸 안(제자리)에 놓는다.
    div().absolute().size_0().child(
        Scrollbar::new(handle)
            .id(id)
            .axis(ScrollbarAxis::Vertical)
            .mode(ScrollbarMode::Always)
            .styles(|s| {
                let thumb_style = |t: gpui_kit::component::scroll::ScrollbarThumbStyle, c: Rgba| {
                    t.bg(c)
                        .width(thumb_w)
                        .inset(px(tone.inset))
                        .radius(px(10.))
                        .min_length(px(20.))
                };
                s.track(track)
                    .track_hover(track)
                    .track_active(track)
                    .thumb(|t| thumb_style(t, thumb))
                    .thumb_hover(|t| thumb_style(t, hover))
                    .thumb_active(|t| thumb_style(t, hover))
            }),
    )
}

/// 막대를 단 스크롤 칸 ([`ScrollbarExt::scrollbar_y`]·[`ScrollbarExt::scrollbar_for`]).
///
/// 안쪽 칸을 그대로 대신하는 요소라 뒤에 `.child`·`.test_support()` 등을 이어 쓸 수 있다.
/// 그릴 때(레이아웃 요청) 막대를 마지막 자식으로 붙인다.
pub struct WithScrollbar<E> {
    key: &'static Location<'static>,
    element: Option<E>,
    tone: Tone,
    handle: Option<ScrollHandle>,
    shown: bool,
    attached: bool,
    /// 이번 그림에서 막대 자리를 비웠는지 (막대를 보일 때만)
    reserved: Option<bool>,
}

/// 기존 브라우저 막대처럼 넘칠 때 막대 너비만큼 내용 칸을 좁힌다 (오른쪽 여백에 더함).
fn reserve_width(style: &mut StyleRefinement, width: Pixels) {
    style.padding.right = match style.padding.right {
        None => Some(width.into()),
        Some(DefiniteLength::Absolute(AbsoluteLength::Pixels(p))) => Some((p + width).into()),
        // rem·비율 여백은 그대로 둔다 (쓰는 칸이 없다)
        other => other,
    };
}

impl<E> WithScrollbar<E> {
    fn inner(&mut self) -> &mut E {
        self.element.as_mut().expect("스크롤 칸")
    }

    /// 막대를 보일지 (기존 채팅은 마우스 투과 중 막대를 숨긴다)
    pub fn scrollbar_shown(mut self, shown: bool) -> Self {
        self.shown = shown;
        self
    }
}

pub trait ScrollbarExt: StatefulInteractiveElement + ParentElement + Element + Sized {
    /// 이 스크롤 칸에 세로 막대를 단다. 같은 자리에서 여러 칸을 만들면 칸의 `id`로 구별한다.
    #[track_caller]
    fn scrollbar_y(self, tone: Tone) -> WithScrollbar<Self> {
        WithScrollbar {
            key: Location::caller(),
            element: Some(self),
            tone,
            handle: None,
            shown: true,
            attached: false,
            reserved: None,
        }
    }

    /// 이미 `track_scroll(handle)`한 칸에 세로 막대를 단다.
    #[track_caller]
    fn scrollbar_for(self, handle: &ScrollHandle, tone: Tone) -> WithScrollbar<Self> {
        WithScrollbar {
            key: Location::caller(),
            element: Some(self),
            tone,
            handle: Some(handle.clone()),
            shown: true,
            attached: false,
            reserved: None,
        }
    }
}

impl<E: StatefulInteractiveElement + ParentElement + Element> ScrollbarExt for E {}

impl<E: StatefulInteractiveElement + ParentElement + Element> WithScrollbar<E> {
    /// 스크롤 위치를 잇고 막대를 마지막 자식으로 붙인다 (한 번만).
    fn attach(&mut self, window: &mut Window, cx: &mut App) {
        if self.attached {
            return;
        }
        self.attached = true;
        let Some(mut element) = self.element.take() else {
            return;
        };
        let own = element.interactivity().element_id.clone();
        let key: SharedString = format!("scrollbar:{}:{own:?}", self.key).into();
        let handle = match self.handle.clone() {
            Some(handle) => handle,
            None => {
                let handle = window
                    .use_keyed_state(ElementId::Name(key.clone()), cx, |_, _| {
                        ScrollHandle::default()
                    })
                    .read(cx)
                    .clone();
                element = element.track_scroll(&handle);
                self.handle = Some(handle.clone());
                handle
            }
        };
        if self.shown {
            // 지난 그림에서 넘쳤으면 막대 자리를 비운다 (넘침이 바뀌면 [`Element::prepaint`]가 다시 그린다).
            let overflowing = handle.max_offset().y > px(0.5);
            if overflowing {
                reserve_width(&mut element.interactivity().base_style, px(self.tone.width));
            }
            self.reserved = Some(overflowing);
            element = element.child(bar_with_id(
                ElementId::Name(format!("{key}:bar").into()),
                &handle,
                self.tone,
            ));
        }
        self.element = Some(element);
    }
}

impl<E: StatefulInteractiveElement + ParentElement + Element> Element for WithScrollbar<E> {
    type RequestLayoutState = E::RequestLayoutState;
    type PrepaintState = E::PrepaintState;

    fn id(&self) -> Option<ElementId> {
        self.element.as_ref().and_then(|e| e.id())
    }

    fn source_location(&self) -> Option<&'static Location<'static>> {
        self.element.as_ref().and_then(|e| e.source_location())
    }

    fn a11y_role(&self) -> Option<gpui_kit::accesskit::Role> {
        self.element.as_ref().and_then(|e| e.a11y_role())
    }

    fn write_a11y_info(&self, node: &mut gpui_kit::accesskit::Node) {
        if let Some(e) = &self.element {
            e.write_a11y_info(node);
        }
    }

    fn a11y_synthetic_children(
        &mut self,
        prepaint: &mut Self::PrepaintState,
        builder: &mut A11ySubtreeBuilder,
    ) {
        self.inner().a11y_synthetic_children(prepaint, builder);
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Self::RequestLayoutState) {
        self.attach(window, cx);
        self.inner().request_layout(id, inspector_id, window, cx)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        state: &mut Self::RequestLayoutState,
        window: &mut Window,
        cx: &mut App,
    ) -> Self::PrepaintState {
        let out = self
            .inner()
            .prepaint(id, inspector_id, bounds, state, window, cx);
        if let (Some(reserved), Some(handle)) = (self.reserved, &self.handle)
            && reserved != (handle.max_offset().y > px(0.5))
        {
            window.refresh();
        }
        out
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        inspector_id: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        request_layout: &mut Self::RequestLayoutState,
        prepaint: &mut Self::PrepaintState,
        window: &mut Window,
        cx: &mut App,
    ) {
        self.inner().paint(
            id,
            inspector_id,
            bounds,
            request_layout,
            prepaint,
            window,
            cx,
        );
    }
}

impl<E: Styled> Styled for WithScrollbar<E> {
    fn style(&mut self) -> &mut StyleRefinement {
        self.inner().style()
    }
}

impl<E: ParentElement> ParentElement for WithScrollbar<E> {
    fn extend(&mut self, elements: impl IntoIterator<Item = AnyElement>) {
        self.inner().extend(elements)
    }
}

impl<E: InteractiveElement> InteractiveElement for WithScrollbar<E> {
    fn interactivity(&mut self) -> &mut Interactivity {
        self.inner().interactivity()
    }
}

impl<E: StatefulInteractiveElement + ParentElement + Element> StatefulInteractiveElement
    for WithScrollbar<E>
{
}

#[cfg(test)]
mod tests {
    use gpui_kit::prelude::FluentBuilder as _;
    use gpui_kit::{
        AppContext as _, Context, InteractiveElement as _, IntoElement, ParentElement as _, Pixels,
        Render, ScrollHandle, StatefulInteractiveElement as _, Styled as _, TestAppContext, Window,
        WindowOptions, div, px, size,
    };

    use gpui_kit::test::TestWindowExt as _;

    use super::{ScrollbarExt as _, Tone};

    /// 0: 막대 없음, 1: 위치를 가진 칸에 막대
    struct Probe {
        mode: u8,
        rows: usize,
        handle: ScrollHandle,
    }

    impl Render for Probe {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let rows = (0..self.rows).map(|i| div().h(px(30.)).child(format!("줄 {i}")));
            let area = || {
                div()
                    .id("area")
                    .w(px(200.))
                    .h(px(100.))
                    .p(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .overflow_y_scroll()
            };
            div().size_full().map(|d| match self.mode {
                0 => d.child(area().track_scroll(&self.handle).children(rows)),
                _ => d.child(
                    area()
                        .track_scroll(&self.handle)
                        .scrollbar_for(&self.handle, Tone::PANEL)
                        .children(rows),
                ),
            })
        }
    }

    /// (스크롤 길이, 자식 수, 첫 줄 너비)
    fn measure(cx: &mut TestAppContext, mode: u8, rows: usize) -> (Pixels, usize, Pixels) {
        let handle = ScrollHandle::default();
        let h = cx.update(|cx| {
            gpui_kit::init(cx);
            let handle = handle.clone();
            gpui_kit::open_window(
                WindowOptions {
                    window_bounds: Some(gpui_kit::WindowBounds::Windowed(gpui_kit::Bounds {
                        origin: Default::default(),
                        size: size(px(300.), px(300.)),
                    })),
                    ..Default::default()
                },
                cx,
                move |_, cx| cx.new(|_| Probe { mode, rows, handle }),
            )
            .unwrap()
            .0
        });
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            window.render_frame(cx);
        })
        .unwrap();
        let width = handle.bounds_for_item(0).unwrap().size.width;
        (handle.max_offset().y, handle.children_count(), width)
    }

    /// 막대를 달아도 스크롤 길이는 그대로다 (안쪽 여백·간격이 있어도).
    #[gpui_kit::test]
    fn bar_keeps_scroll_length(cx: &mut TestAppContext) {
        let (plain, rows, _) = measure(cx, 0, 10);
        assert!(plain > px(0.), "넘치는 칸");
        let (with_bar, children, _) = measure(cx, 1, 10);
        assert_eq!(with_bar, plain);
        // 막대는 마지막 자식으로 붙는다
        assert_eq!(children, rows + 1);
    }

    /// 넘칠 때만 막대 너비만큼 내용이 좁아진다 (기존 브라우저 막대가 자리를 차지한 것과 같음).
    #[gpui_kit::test]
    fn bar_takes_room_only_when_overflowing(cx: &mut TestAppContext) {
        let (_, _, plain) = measure(cx, 0, 10);
        let (_, _, with_bar) = measure(cx, 1, 10);
        assert_eq!(with_bar, plain - px(4.));
        let (fits, _, short_plain) = measure(cx, 0, 1);
        assert_eq!(fits, px(0.));
        let (_, _, short_bar) = measure(cx, 1, 1);
        assert_eq!(short_bar, short_plain);
    }
}
