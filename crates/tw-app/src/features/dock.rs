//! 하단 Dock: 등록된 기능을 버튼으로 보여 주는 런처. Ctrl+Shift+D로 보이기·숨기기.
//!
//! Dock은 눌러야 하므로 클릭 투과를 따르지 않는다. 대신 `WS_EX_NOACTIVATE`라서 눌러도
//! 게임 포커스를 뺏지 않는다.

use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::*;
use tw_core::HudAnchor;

use crate::commands::{self, Command};
use crate::feature::{Feature, FeatureId, FeatureRegistry};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::theme;
use crate::window_registry::WindowRegistry;

pub const ID: FeatureId = FeatureId("dock");

const BUTTON_WIDTH: f32 = 120.;
const PADDING: f32 = 12.;

pub struct Dock;

impl Feature for Dock {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "Dock"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let entries: Vec<(FeatureId, &'static str)> = cx
            .global::<FeatureRegistry>()
            .iter()
            .filter(|f| f.show_in_dock())
            .map(|f| (f.id(), f.title()))
            .collect();
        let width = PADDING * 2. + entries.len() as f32 * (BUTTON_WIDTH + 8.);
        let spec = OverlaySpec {
            feature: ID,
            width,
            height: 56.,
            placement: OverlayPlacement::Pinned(HudAnchor::BottomCenter { margin_y: 16 }),
            click: ClickMode::Never,
        };
        overlay::open(spec, cx, |_, cx| {
            cx.new(|cx| DockView {
                entries,
                // 창이 열리고 닫힐 때 버튼 강조를 다시 그린다.
                _windows: cx.observe_global::<WindowRegistry>(|_, cx| cx.notify()),
            })
        })
    }
}

struct DockView {
    entries: Vec<(FeatureId, &'static str)>,
    _windows: Subscription,
}

impl Render for DockView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let registry = cx.global::<WindowRegistry>();
        let buttons: Vec<_> = self
            .entries
            .iter()
            .map(|&(id, title)| {
                let button = Button::new(id.0).label(title).w(px(BUTTON_WIDTH));
                let button = if registry.is_open(id) {
                    button.primary()
                } else {
                    button
                };
                button.on_click(move |_, _, cx| commands::run(Command::ToggleFeature(id), cx))
            })
            .collect();

        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .gap_2()
            .px(px(PADDING))
            .rounded_xl()
            .bg(theme::hud_glass())
            .border_1()
            .border_color(theme::border_subtle())
            .children(buttons)
    }
}
