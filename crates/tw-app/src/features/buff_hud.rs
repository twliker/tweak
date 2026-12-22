//! 게임 위 버프 타이머 HUD (기존 `game-overlay.html`의 `#buff-hud`).
//!
//! 기능 계약
//! - 활성 버프마다 36×36 뱃지: 버프 그림(없으면 분류 글자 E·R·S·D·U), 아래쪽 남은 시간(`m:ss`·`Ns`),
//!   둘레 링(남은 비율, 12시 방향에서 시계 방향). 남은 시간이 짧은 순서다.
//! - 단계 색: 보통은 보라, 사용자 경고 시간 이내(warn1)는 노랑, 5초 이내(warn2)는 빨강으로 테두리가 맥박친다.
//!   임박 경고를 받으면 뱃지가 0.32초 동안 깜빡인다.
//! - 새 뱃지는 0.35초 동안 아래에서 올라오며 커지고, 끝난 뱃지는 0.28초 동안 위로 사라진다.
//! - 위쪽에 단축키 안내(C+S+B 숨기기, C+S+E 모두 지우기).
//! - 버프가 있고 숨기지 않았을 때만 창이 있다(빈 창이 게임 클릭을 막지 않게). 기본 위치는 게임 창 왼쪽 아래에서
//!   오른쪽으로 350(기존 `buffTimerHudPos`). 버프가 보일 때 끌어 옮길 수 있다.
//! - 이름 풍선 도움말은 창이 작아 잘리므로 버프 타이머 창 목록으로 대신한다.

use std::f32::consts::PI;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::Instant;

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::buff_display::{BuffCategory, badge_time, flash_opacity, ring_fraction};
use tw_core::motion::fraction;
use tw_core::trackers::buff_timer::{BuffPhase, BuffState};
use tw_core::{GameCorner, RelativePosition};

use super::alert_card as card;
use crate::assets::asset_file;
use crate::buff_board::{BADGE_LEAVE, Pose};
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::RecordingModel;

pub const ID: FeatureId = FeatureId("buff-hud");
const WIDTH: f32 = 340.;
/// 단축키 안내와 뱃지 두 줄. 줄이 더 늘면 창을 위로 키운다 ([`extra_height`]).
const HEIGHT: f32 = 124.;
const ROWS: usize = 2;
const GAP: f32 = 10.;
const BADGE: f32 = 36.;
/// 링까지 포함한 칸 (기존 inset -3px)
const CELL: f32 = 42.;
const RING_R: f32 = 18.;

/// 게임 창 기준 처음 자리
pub const DEFAULT_POSITION: RelativePosition =
    RelativePosition::new(GameCorner::BottomLeft, 350, -(HEIGHT as i32));

pub struct BuffHud;

impl Feature for BuffHud {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "버프 타이머 HUD"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: ID,
            width: WIDTH,
            height: HEIGHT,
            placement: OverlayPlacement::Movable(DEFAULT_POSITION),
            click: ClickMode::Hud,
        };
        overlay::open(spec, cx, |_, cx| cx.new(BuffHudView::new))
    }
}

/// `assets/img/buffs/…` 그림의 실제 경로. 없으면 분류 글자로 대신한다.
pub fn buff_image(image: &str) -> Option<PathBuf> {
    asset_file(image)
}

pub struct BuffHudView {
    model: Entity<RecordingModel>,
    _observe: Subscription,
    _settings: Subscription,
    _hotkeys: Subscription,
    /// 위치 편집을 켜고 끄면 임시 뱃지를 보이고 지운다.
    _edit: Subscription,
    /// 버프가 있는 동안 남은 시간을 1초마다 다시 그린다.
    _tick: Task<()>,
}

/// 뱃지 `count`개를 보일 때 창을 위로 더 키울 높이.
fn extra_height(count: usize) -> f32 {
    let per_row = ((WIDTH + GAP) / (CELL + GAP)) as usize;
    count.div_ceil(per_row).saturating_sub(ROWS) as f32 * (CELL + GAP)
}

/// 지금 버프 수에 맞춰 창 높이를 정한다.
fn fit_height(model: &Entity<RecordingModel>, cx: &mut App) {
    let buffs = &model.read(cx).buffs;
    let extra = extra_height(buffs.states.len() + buffs.leaving.len());
    overlay::set_growth(ID, extra, cx);
}

impl BuffHudView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        fit_height(&model, cx);
        let observe = cx.observe(&model, |_, model, cx| {
            fit_height(&model, cx);
            cx.notify();
        });
        let board = crate::hud_edit::HudBoard::global(cx);
        let edit = cx.observe(&board, |_, _, cx| cx.notify());
        let tick = crate::second_tick::every_second_while(cx, |v: &Self, cx| {
            !v.model.read(cx).buffs.states.is_empty()
        });
        Self {
            _edit: edit,
            _tick: tick,
            model,
            _observe: observe,
            _settings: cx
                .observe_global::<crate::device_settings::DeviceSettings>(|_, cx| cx.notify()),
            _hotkeys: crate::widgets::watch_hotkeys(cx),
        }
    }
}

fn rgba(hex: u32, a: f32) -> Rgba {
    let mut c = gpui_kit::rgb(hex);
    c.a = a;
    c
}

/// 단계별 링·글자·테두리·물들임 색 (기존 CSS `phase-*`).
struct PhaseColors {
    ring: Rgba,
    time: Rgba,
    border: Rgba,
    tint: Option<Rgba>,
    /// 기존 `.phase-*`의 box-shadow (안쪽 1px 테두리 빛, 바깥 빛, 아래 그림자)
    shadows: Vec<BoxShadow>,
}

fn phase_colors(phase: BuffPhase, pulse: f32) -> PhaseColors {
    match phase {
        BuffPhase::Normal => PhaseColors {
            ring: rgba(0xa855f7, 0.75),
            time: rgba(0xe2e8f0, 1.),
            border: rgba(0xffffff, 0.08),
            tint: None,
            shadows: vec![card::inner_ring(0xa855f7, 0.15), card::drop(4., 12., 0.35)],
        },
        BuffPhase::Warn1 => PhaseColors {
            ring: rgba(0xeab308, 0.9),
            time: rgba(0xfbbf24, 1.),
            border: rgba(0xeab308, 0.65),
            tint: Some(rgba(0xeab308, 0.07)),
            shadows: vec![
                card::inner_ring(0xeab308, 0.15),
                card::glow(0xeab308, 0.25, 14.),
                card::drop(4., 12., 0.35),
            ],
        },
        BuffPhase::Warn2 => PhaseColors {
            ring: rgba(0xef4444, 1.),
            time: rgba(0xf87171, 1.),
            // 기존 badge-danger-pulse: 테두리 0.55 ↔ 1.0 (0.65초)
            border: rgba(0xef4444, 0.55 + 0.45 * pulse),
            tint: Some(rgba(0xef4444, 0.1)),
            // badge-danger-pulse: 안쪽 .2↔.3, 바깥 빛 8px .35 ↔ 22px .75
            shadows: vec![
                card::inner_ring(0xef4444, 0.2 + 0.1 * pulse),
                card::glow(0xef4444, 0.35 + 0.4 * pulse, 8. + 14. * pulse),
            ],
        },
    }
}

/// 0.65초 주기 0→1→0 (앱 시작부터 잰다).
fn pulse(now: Instant) -> f32 {
    static ORIGIN: OnceLock<Instant> = OnceLock::new();
    let origin = *ORIGIN.get_or_init(Instant::now);
    let t = now.saturating_duration_since(origin).as_secs_f32() / 0.65;
    0.5 - 0.5 * (t * 2. * PI).cos()
}

/// 원 둘레 점들 (12시에서 시계 방향으로 `fraction`만큼).
fn arc_points(center: Point<Pixels>, r: f32, fraction: f32) -> Vec<Point<Pixels>> {
    let steps = ((48. * fraction).ceil() as usize).max(1);
    (0..=steps)
        .map(|i| {
            let a = -PI / 2. + 2. * PI * fraction * i as f32 / steps as f32;
            point(center.x + px(r * a.cos()), center.y + px(r * a.sin()))
        })
        .collect()
}

fn ring(fraction: f32, color: Rgba, scale: f32) -> impl IntoElement {
    canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let center = bounds.center();
            let mut track = PathBuilder::stroke(px(2.));
            let full = arc_points(center, RING_R * scale, 1.);
            track.move_to(full[0]);
            for p in &full[1..] {
                track.line_to(*p);
            }
            if let Ok(path) = track.build() {
                window.paint_path(path, rgba(0xffffff, 0.06));
            }
            if fraction > 0. {
                let pts = arc_points(center, RING_R * scale, fraction);
                let mut fill = PathBuilder::stroke(px(2.));
                fill.move_to(pts[0]);
                for p in &pts[1..] {
                    fill.line_to(*p);
                }
                if let Ok(path) = fill.build() {
                    window.paint_path(path, color);
                }
            }
        },
    )
    .absolute()
    .top_0()
    .left_0()
    .size(px(CELL * scale))
}

/// 뱃지 하나. 자리는 그대로 두고 그 안에서 `pose`대로 밀리고 작아진다.
fn badge(state: &BuffState, opacity: f32, pulse: f32, pose: Pose) -> Div {
    badge_with(state, category_icon(state), true, opacity, pulse, pose)
}

/// 그림이 있으면 그림, 없으면 분류 글자.
fn category_icon(state: &BuffState) -> Div {
    let category = BuffCategory::of(&state.buff_id);
    match buff_image(&state.image) {
        Some(path) => div().absolute().inset_0().child(
            img(path)
                .size_full()
                .aspect_square()
                .object_fit(ObjectFit::Cover),
        ),
        None => div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            // 기존 `.buff-badge-icon.cat-*`: 500 계열 .22 바탕, 400 계열 글, 12px 900
            .bg(rgba(category.fill(), 0.22))
            .text_color(rgba(category.color(), 1.))
            .text_size(px(12.))
            .font_weight(FontWeight::BLACK)
            .child(category.label()),
    }
}

/// 위치 편집 중 버프가 없을 때 보이는 임시 뱃지 두 개 (기존 `ensureDummyContent`: 링 없음).
fn edit_samples(pulse: f32) -> Vec<Div> {
    [
        (BuffPhase::Normal, 600_000, 0x22c55e, "sparkles", 0xd8b4fe),
        (BuffPhase::Warn1, 45_000, 0x3b82f6, "zap", 0x93c5fd),
    ]
    .into_iter()
    .map(|(phase, remaining_ms, bg, name, color)| {
        let state = BuffState {
            buff_id: String::new(),
            name: String::new(),
            image: String::new(),
            duration_ms: 0,
            remaining_ms,
            used_by: String::new(),
            phase,
        };
        let icon = div()
            .absolute()
            .inset_0()
            .flex()
            .items_center()
            .justify_center()
            .bg(rgba(bg, 0.22))
            .child(crate::widgets::icon(name, 16., color));
        badge_with(&state, icon, false, 1., pulse, Pose::REST)
    })
    .collect()
}

fn badge_with(
    state: &BuffState,
    icon: Div,
    with_ring: bool,
    opacity: f32,
    pulse: f32,
    pose: Pose,
) -> Div {
    let scale = pose.scale;
    let colors = phase_colors(state.phase, pulse);
    let inset = CELL * (1. - scale) / 2.;
    let body = div()
        .absolute()
        .left(px(inset))
        .top(px(inset + pose.y))
        .size(px(CELL * scale))
        .opacity(opacity * pose.opacity)
        .child(
            div()
                .absolute()
                .top(px(3. * scale))
                .left(px(3. * scale))
                .size(px(BADGE * scale))
                .rounded(px(9.))
                .overflow_hidden()
                .border_1()
                .border_color(colors.border)
                .shadow(colors.shadows.clone())
                .bg(rgba(0x0f121e, 0.92))
                .child(icon)
                .when_some(colors.tint, |el, tint| {
                    el.child(div().absolute().inset_0().bg(tint))
                })
                .child(
                    div()
                        .absolute()
                        .bottom_0()
                        .left_0()
                        .right_0()
                        .h(px(BADGE / 2. * scale))
                        .flex()
                        .items_end()
                        .justify_center()
                        .pb(px(3.))
                        .bg(linear_gradient(
                            180.,
                            linear_color_stop(rgba(0x05050f, 0.), 0.),
                            linear_color_stop(rgba(0x05050f, 0.85), 1.),
                        ))
                        .child(
                            div()
                                .text_size(px(9. * scale))
                                .line_height(px(9. * scale))
                                .font_weight(FontWeight::BLACK)
                                .text_color(colors.time)
                                .child(badge_time(state.remaining_ms)),
                        ),
                ),
        )
        .when(with_ring, |d| {
            d.child(ring(
                ring_fraction(state.remaining_ms, state.duration_ms),
                colors.ring,
                scale,
            ))
        });
    div().relative().size(px(CELL)).flex_shrink_0().child(body)
}

fn shortcut(action: tw_core::hotkey::HotkeyAction, cx: &App) -> Div {
    crate::widgets::hud_shortcut_for(action, cx)
}

impl Render for BuffHudView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let board = &self.model.read(cx).buffs;
        let now = Instant::now();
        let p = pulse(now);
        let animating =
            !(board.flashes.is_empty() && board.entering.is_empty() && board.leaving.is_empty())
                || board.states.iter().any(|s| s.phase == BuffPhase::Warn2);
        if animating {
            window.request_animation_frame();
        }
        let badges: Vec<Div> = board
            .states
            .iter()
            .map(|s| {
                let opacity = board
                    .flash_elapsed(&s.buff_id, now)
                    .map_or(1., |e| flash_opacity(e.as_millis()));
                let pose = board
                    .enter_fraction(&s.buff_id, now)
                    .map_or(Pose::REST, |p| Pose::entering(p, 0.75));
                badge(s, opacity, p, pose)
            })
            .collect();
        // 위치 편집 중 버프가 없으면 자리를 잡을 수 있게 임시 뱃지를 보인다.
        let badges =
            if badges.is_empty() && board.leaving.is_empty() && crate::hud_edit::editing(cx) {
                edit_samples(p)
            } else {
                badges
            };
        // 사라지는 뱃지는 남은 시간이 가장 짧던 것이므로 앞에 둔다.
        let leaving: Vec<Div> = board
            .leaving
            .iter()
            .map(|(s, at)| {
                badge(
                    s,
                    1.,
                    p,
                    Pose::badge_leaving(fraction(*at, now, BADGE_LEAVE)),
                )
            })
            .collect();
        // 기존 `.buff-hud`는 내용 폭만큼만 차지하고(왼쪽 정렬), 머리줄(`w-full justify-end`)은 그 폭의 오른쪽 끝에 붙는다.
        div()
            .size_full()
            .flex()
            .flex_col()
            .justify_end()
            .items_start()
            .child(crate::hud_edit::card(
                ID,
                div()
                    .max_w(px(340.))
                    .flex()
                    .flex_col()
                    .items_start()
                    .gap(px(4.))
                    // 단축키 안내를 끄면 머리줄을 통째로 숨긴다 (기존 `#buff-hud-header`).
                    .when(crate::app_behavior::hud_shortcuts_visible(cx), |d| {
                        d.child(
                            div()
                                .w_full()
                                .mb(px(2.))
                                .flex()
                                .items_center()
                                .justify_end()
                                .gap_1()
                                .child(shortcut(tw_core::hotkey::HotkeyAction::ToggleBuffHud, cx))
                                .child(shortcut(tw_core::hotkey::HotkeyAction::ClearAllBuffs, cx)),
                        )
                    })
                    .child(
                        div()
                            .flex()
                            .flex_row()
                            .flex_wrap()
                            .items_start()
                            .gap(px(GAP))
                            .children(leaving)
                            .children(badges),
                    ),
            ))
    }
}

#[cfg(test)]
mod tests {
    use gpui_kit::{point, px};

    use super::{arc_points, buff_image};

    #[test]
    fn arc_starts_at_noon_and_goes_clockwise() {
        let c = point(px(21.), px(21.));
        let pts = arc_points(c, 18., 0.25);
        let (first, last) = (pts[0], *pts.last().unwrap());
        assert!((f32::from(first.x) - 21.).abs() < 1e-3 && (f32::from(first.y) - 3.).abs() < 1e-3);
        // 4분의 1이면 3시 방향
        assert!((f32::from(last.x) - 39.).abs() < 1e-3 && (f32::from(last.y) - 21.).abs() < 1e-3);
    }

    #[test]
    fn images_resolve_from_assets() {
        assert!(buff_image("assets/img/buffs/경험의심장.png").is_some());
        assert!(buff_image("").is_none());
        assert!(buff_image("assets/img/buffs/없음.png").is_none());
    }
}
