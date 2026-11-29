//! 게임 위에 붙는 오버레이 창을 여는 공통 함수.
//!
//! 기능은 내용 View만 만들고, 위치 계산·숨김·클릭 투과·z-order 등록은 여기서 한다.
//! - 게임 창이 있을 때만 보인다(최소화·종료 때 숨김).
//! - 위치는 `tw_core::place_hud`로 게임 창 기준 모서리에 붙인다.

use gpui_kit::*;
use tw_core::{GameEvent, GameWindow, HudAnchor, Size, place_hud};
use tw_win32::OverlayWindow;

use crate::feature::FeatureId;
use crate::game_model::GameModel;
use crate::platform;
use crate::window_registry::{OverlayEntry, WindowRegistry};

/// 오버레이 창 설정. 크기는 논리 픽셀이다.
#[derive(Clone, Copy)]
pub struct OverlaySpec {
    pub feature: FeatureId,
    pub width: f32,
    pub height: f32,
    pub anchor: HudAnchor,
    /// 전역 클릭 투과(Ctrl+Shift+T)를 따를지
    pub follows_click_through: bool,
}

pub fn open<V: Render>(
    spec: OverlaySpec,
    cx: &mut App,
    build: impl FnOnce(&mut Window, &mut App) -> Entity<V>,
) -> Result<AnyWindowHandle> {
    // GPUI에는 창 위치를 바꾸는 API가 없어서 위치는 Win32로 옮긴다. 크기는 GPUI가 처음 받은
    // 값으로 화면을 배치하므로 처음부터 정확한 크기로, 화면 안쪽 좌표에 만든다.
    // 화면 밖(-32000)을 주면 GPUI가 기본 크기(1536×1095)로 바꿔 버려서, 가운데 정렬한
    // Dock 버튼이 보이는 영역 밖에 그려졌다(2단계 실기에서 발견).
    // 숨긴 채로 만들면 첫 화면이 그려지지 않으므로 보이는 상태로 만들고 바로 옮기거나 숨긴다.
    let origin = GameModel::global(cx)
        .read(cx)
        .game
        .map(|game| {
            let target = place_hud(
                game.bounds,
                Size::new(spec.width as i32, spec.height as i32),
                spec.anchor,
            );
            point(px(target.x as f32), px(target.y as f32))
        })
        .unwrap_or(point(px(0.), px(0.)));
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin,
            size: size(px(spec.width), px(spec.height)),
        })),
        titlebar: None,
        focus: false,
        show: true,
        kind: WindowKind::PopUp,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..Default::default()
    };
    let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
        let overlay = platform::raw_hwnd(window).map(OverlayWindow::from_raw);
        let model = GameModel::global(cx);
        if let Some(overlay) = overlay {
            overlay.prepare();
            let click_through = spec.follows_click_through && model.read(cx).click_through;
            overlay.set_click_through(click_through);
            cx.update_global::<WindowRegistry, _>(|reg, _| {
                reg.register_overlay(OverlayEntry {
                    feature: spec.feature,
                    window: overlay,
                    follows_click_through: spec.follows_click_through,
                })
            });
        }
        let content = build(window, cx);
        let scale = window.scale_factor();
        cx.new(|cx| OverlayFrame::new(spec, overlay, scale, content, model, cx))
    })?;
    Ok(handle)
}

struct OverlayFrame<V> {
    spec: OverlaySpec,
    overlay: Option<OverlayWindow>,
    scale: f32,
    content: Entity<V>,
    /// Win32로 보이게 했는지. GPUI는 이 상태를 모른다.
    visible: bool,
    /// 마지막으로 옮긴 위치 (같은 위치면 다시 옮기지 않음)
    placed: Option<tw_core::Rect>,
    _game: Subscription,
}

impl<V: Render> OverlayFrame<V> {
    fn new(
        spec: OverlaySpec,
        overlay: Option<OverlayWindow>,
        scale: f32,
        content: Entity<V>,
        model: Entity<GameModel>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.subscribe(&model, |this, _, event: &GameEvent, _| match *event {
            GameEvent::Found(g) | GameEvent::Moved(g) | GameEvent::Restored(g) => this.follow(g),
            GameEvent::Minimized(_) | GameEvent::Lost => this.hide(),
        });
        let mut frame = Self {
            spec,
            overlay,
            scale,
            content,
            visible: true,
            placed: None,
            _game: subscription,
        };
        match model.read(cx).game {
            Some(game) if !game.minimized => frame.follow(game),
            _ => frame.hide(),
        }
        frame
    }

    fn follow(&mut self, game: GameWindow) {
        let Some(overlay) = self.overlay else {
            return;
        };
        let size = Size::new(
            (self.spec.width * self.scale).round() as i32,
            (self.spec.height * self.scale).round() as i32,
        );
        let target = place_hud(game.bounds, size, self.spec.anchor);
        let moved = self.placed != Some(target);
        if moved {
            overlay.set_bounds(target);
            self.placed = Some(target);
        }
        if !self.visible {
            overlay.set_visible(true);
            self.visible = true;
        }
    }

    fn hide(&mut self) {
        if let Some(overlay) = self.overlay {
            overlay.set_visible(false);
        }
        self.visible = false;
    }
}

impl<V: Render> Render for OverlayFrame<V> {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.content.clone())
    }
}
