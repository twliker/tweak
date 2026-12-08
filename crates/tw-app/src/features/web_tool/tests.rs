//! 외부 사이트 도구 창 UI 테스트 (가짜 사이트 붙이기).

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;

use gpui_kit::test::TestWindowExt;
use gpui_kit::{AnyWindowHandle, AppContext as _, Entity, SharedString, TestAppContext};
use tw_core::tools::web_tool::{self as core, SWORD_ENHANCE, UNIFORM_COLOR, WebTool};

use super::{ESCAPE_POLL, EmbeddedSite, SiteHost, SiteHostHandle, WebToolView};
use crate::feature::{FeatureId, FeatureRegistry};
use crate::features;
use crate::launcher_board::{Target, menu_target};

#[derive(Default)]
struct Fake {
    fail: bool,
    attached: RefCell<Vec<(&'static str, core::Rect)>>,
    bounds: Rc<RefCell<Vec<core::Rect>>>,
    escape: RefCell<Option<Rc<Cell<bool>>>>,
}

struct FakeSite(Rc<RefCell<Vec<core::Rect>>>);

impl EmbeddedSite for FakeSite {
    fn set_bounds(&self, bounds: core::Rect) -> Result<(), String> {
        self.0.borrow_mut().push(bounds);
        Ok(())
    }
}

impl SiteHost for Fake {
    fn attach(
        &self,
        _parent: Option<isize>,
        tool: &'static WebTool,
        bounds: core::Rect,
        escape: Rc<Cell<bool>>,
    ) -> Result<Box<dyn EmbeddedSite>, String> {
        if self.fail {
            return Err("WebView2 없음".into());
        }
        self.attached.borrow_mut().push((tool.id, bounds));
        *self.escape.borrow_mut() = Some(escape);
        Ok(Box::new(FakeSite(self.bounds.clone())))
    }
}

fn setup(cx: &mut TestAppContext, fail: bool) -> Rc<Fake> {
    let fake = Rc::new(Fake {
        fail,
        ..Default::default()
    });
    let host: Rc<dyn SiteHost> = fake.clone();
    cx.update(|cx| {
        gpui_kit::init(cx);
        cx.set_global(SiteHostHandle(host));
    });
    fake
}

fn open(cx: &mut TestAppContext, tool: &'static WebTool) -> (AnyWindowHandle, Entity<WebToolView>) {
    let handle = cx.update(|cx| super::open(tool, cx)).unwrap();
    cx.run_until_parked();
    let root = handle.downcast::<gpui_kit::base::Root>().unwrap();
    let view = root
        .update(cx, |root, _, _| {
            root.view().clone().downcast::<WebToolView>().unwrap()
        })
        .unwrap();
    (handle, view)
}

fn render(cx: &mut TestAppContext, handle: AnyWindowHandle) {
    cx.update_window(handle, |_, window, cx| window.render_frame(cx))
        .unwrap();
}

fn visible(cx: &mut TestAppContext, handle: AnyWindowHandle, id: &str) -> bool {
    let id = SharedString::from(id.to_string());
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.try_find(id).is_some()
    })
    .unwrap()
}

#[gpui_kit::test]
fn attaches_site_inside_header_and_footer(cx: &mut TestAppContext) {
    let fake = setup(cx, false);
    let (handle, view) = open(cx, &UNIFORM_COLOR);
    let attached = fake.attached.borrow().clone();
    assert_eq!(attached.len(), 1);
    let (id, first) = attached[0];
    assert_eq!(id, "uniformColor");
    assert_eq!((first.x, first.y), (0., 56.));
    view.read_with(cx, |v, _| {
        assert!(v.site.is_some());
        assert!(v.status.is_none());
    });
    assert!(visible(cx, handle, "credit"));

    // 그릴 때 창 안 크기에 맞추고, 크기가 같으면 다시 맞추지 않는다
    render(cx, handle);
    render(cx, handle);
    let fitted = fake.bounds.borrow().clone();
    assert_eq!(fitted.len(), 1);
    let size = cx
        .update_window(handle, |_, window, _| window.viewport_size())
        .unwrap();
    let want = core::content_bounds(
        f64::from(f32::from(size.width)),
        f64::from(f32::from(size.height)),
    );
    assert_eq!(fitted[0], want);
}

#[gpui_kit::test]
fn site_escape_closes_window(cx: &mut TestAppContext) {
    let fake = setup(cx, false);
    let (_handle, _) = open(cx, &SWORD_ENHANCE);
    cx.executor().advance_clock(ESCAPE_POLL * 3);
    cx.run_until_parked();
    assert_eq!(cx.update(|cx| cx.windows().len()), 1);
    fake.escape.borrow().as_ref().unwrap().set(true);
    cx.executor()
        .advance_clock(ESCAPE_POLL + Duration::from_millis(10));
    cx.run_until_parked();
    assert!(cx.update(|cx| cx.windows().is_empty()));
}

#[gpui_kit::test]
fn window_escape_closes_window(cx: &mut TestAppContext) {
    setup(cx, false);
    let (handle, _) = open(cx, &UNIFORM_COLOR);
    cx.update_window(handle, |_, window, cx| {
        window.render_frame(cx);
        window.press("escape", cx);
    })
    .unwrap();
    cx.run_until_parked();
    assert!(cx.update(|cx| cx.windows().is_empty()));
    // 창이 닫히면 살피기도 끝난다
    cx.executor().advance_clock(ESCAPE_POLL * 5);
    cx.run_until_parked();
}

#[gpui_kit::test]
fn failure_shows_reason(cx: &mut TestAppContext) {
    let fake = setup(cx, true);
    let (handle, view) = open(cx, &SWORD_ENHANCE);
    view.read_with(cx, |v, _| {
        assert!(v.site.is_none());
        assert_eq!(
            v.status.as_deref(),
            Some("사이트를 열지 못했습니다: WebView2 없음")
        );
    });
    assert!(visible(cx, handle, "site"));
    assert!(fake.bounds.borrow().is_empty());
}

#[test]
fn menus_open_tools() {
    let mut registry = FeatureRegistry::default();
    features::register_all(&mut registry);
    for (action, tool) in [
        (
            tw_core::launcher::MenuAction::ToggleUniformColor,
            &UNIFORM_COLOR,
        ),
        (
            tw_core::launcher::MenuAction::ToggleSwordEnhance,
            &SWORD_ENHANCE,
        ),
    ] {
        assert_eq!(menu_target(action), Target::Feature(FeatureId(tool.id)));
        let f = registry.get(FeatureId(tool.id)).unwrap();
        assert_eq!(f.title(), tool.title);
    }
}
