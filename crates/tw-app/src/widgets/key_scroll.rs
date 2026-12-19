//! 키보드로 넘기는 스크롤 영역 (기존 `tabindex="0"`인 목록·미리보기).
//!
//! 브라우저는 초점을 받은 스크롤 영역을 ↑↓(한 줄)·PageUp/PageDown(한 화면)·Home/End로 넘긴다.
//! 같은 동작을 [`KeyScroll::key_scroll`]로 붙인다. 초점 핸들은 `tab_stop(true)`로 만들어야
//! Tab으로 들어온다.

use gpui_kit::*;

use crate::theme::{alpha, tw};

/// ↑↓ 한 번에 넘기는 거리 (브라우저 기본 한 줄 스크롤과 비슷하게)
pub const LINE: f32 = 40.;
/// PageUp/PageDown: 보이는 높이에서 조금 겹치게 남긴다 (브라우저 기본 87.5%)
pub const PAGE: f32 = 0.875;

/// 지금 위치(`offset.y`, 내리면 음수)·끝(`max`, 양수)·보이는 높이에서 키에 맞는 새 위치.
/// 다루지 않는 키면 `None`.
pub fn target(key: &str, offset: f32, max: f32, height: f32) -> Option<f32> {
    let next = match key {
        "up" => offset + LINE,
        "down" => offset - LINE,
        "pageup" => offset + height * PAGE,
        "pagedown" => offset - height * PAGE,
        "home" => 0.,
        "end" => -max,
        _ => return None,
    };
    Some(next.clamp(-max.max(0.), 0.))
}

pub trait KeyScroll: Sized {
    /// 초점을 받아 키로 넘긴다. 초점 테두리는 Tab으로 왔을 때만 그린다.
    fn key_scroll(self, focus: &FocusHandle, scroll: &ScrollHandle) -> Self;
}

impl KeyScroll for Stateful<Div> {
    fn key_scroll(self, focus: &FocusHandle, scroll: &ScrollHandle) -> Self {
        let handle = scroll.clone();
        self.track_focus(focus)
            .track_scroll(scroll)
            .focus_visible(|s| s.shadow(super::key_click::ring_of(alpha(tw::SKY_400, 0.9))))
            .on_key_down(move |e: &KeyDownEvent, window, cx| {
                let m = &e.keystroke.modifiers;
                if m.control || m.alt || m.shift || m.platform {
                    return;
                }
                let offset = handle.offset();
                let Some(y) = target(
                    e.keystroke.key.as_str(),
                    f32::from(offset.y),
                    f32::from(handle.max_offset().y),
                    f32::from(handle.bounds().size.height),
                ) else {
                    return;
                };
                handle.set_offset(point(offset.x, px(y)));
                cx.stop_propagation();
                window.refresh();
            })
    }
}

#[cfg(test)]
mod tests {
    use super::{KeyScroll, target};
    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{
        AppContext, Context, FocusHandle, InteractiveElement, IntoElement, Keystroke,
        ParentElement, Render, ScrollHandle, StatefulInteractiveElement, Styled, TestAppContext,
        Window, WindowOptions, div, px,
    };

    #[test]
    fn keys_move_within_the_ends() {
        // 300 넘길 수 있고 100이 보이는 영역, 맨 위
        assert_eq!(target("down", 0., 300., 100.), Some(-40.));
        assert_eq!(target("up", 0., 300., 100.), Some(0.));
        assert_eq!(target("pagedown", -40., 300., 100.), Some(-127.5));
        assert_eq!(target("end", 0., 300., 100.), Some(-300.));
        assert_eq!(target("pagedown", -290., 300., 100.), Some(-300.));
        assert_eq!(target("home", -200., 300., 100.), Some(0.));
        assert_eq!(target("pageup", -50., 300., 100.), Some(0.));
        // 넘길 것이 없으면 그대로
        assert_eq!(target("down", 0., 0., 100.), Some(0.));
        assert_eq!(target("a", 0., 300., 100.), None);
    }

    struct Sample {
        focus: FocusHandle,
        scroll: ScrollHandle,
    }

    impl Render for Sample {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(
                div()
                    .id("area")
                    .h(px(100.))
                    .overflow_y_scroll()
                    .key_scroll(&self.focus, &self.scroll)
                    .child(div().h(px(400.))),
            )
        }
    }

    #[gpui_kit::test]
    fn tab_reaches_the_area_and_keys_scroll_it(cx: &mut TestAppContext) {
        cx.update(|cx| {
            gpui_kit::init(cx);
            crate::focus_keys::init(cx);
        });
        let (h, view) = cx.update(|cx| {
            let mut view = None;
            let (h, _) = gpui_kit::open_window(WindowOptions::default(), cx, |_, cx| {
                let v = cx.new(|cx| Sample {
                    focus: cx.focus_handle().tab_stop(true),
                    scroll: ScrollHandle::new(),
                });
                view = Some(v.clone());
                v
            })
            .unwrap();
            (h, view.unwrap())
        });
        let offset =
            |cx: &mut TestAppContext| view.read_with(cx, |v, _| f32::from(v.scroll.offset().y));
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            for key in ["tab", "down", "down"] {
                window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
                window.render_frame(cx);
            }
        })
        .unwrap();
        assert_eq!(offset(cx), -80.);
        cx.update_window(h, |_, window, cx| {
            window.dispatch_keystroke(Keystroke::parse("end").unwrap(), cx);
            window.render_frame(cx);
        })
        .unwrap();
        assert_eq!(offset(cx), -300.);
    }
}
