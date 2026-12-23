//! 게임 위 기믹 알림 화면 (기존 `game-overlay.html`의 `#ethos-arrow-container`·`#abyss-apostle-alert`·
//! `#wave-warning-alert`·`#lokagos-alert`·`#lokagos-border-flash`·`#special-monster-alert`·
//! `#golgotha-special-monster-alert`·`#quest-alert`·`#pitta-alert`·`#essence-alert`).
//!
//! 기능 계약
//! - 게임 창 전체를 덮는 투명 창이다. 마우스는 늘 통과한다. 보일 알림이 있을 때만 창이 있다.
//! - 에토스: 게임 가운데에서 피할 방향으로 `표시 거리`만큼 떨어진 화살표(설정 색·크기, 0.6초 맥박)와
//!   위쪽에 "⚡ [암호] 12시 (북쪽)" 글(설정에서 끌 수 있음)을 5초 보인다.
//! - 제2사도: 빨간 "공격 반사 패턴! 경고!"·"보스 공격 중단 (남은 초)" → 끝나면 초록 "공격 반사 패턴 종료!"·"공격 가능".
//! - 로카고스: 게임 창 테두리를 구역 색(피할 구역이면 빨강)으로 깜빡이고, 안전 구역 또는 피할 구역과
//!   나머지 안전 구역 3곳을 보인다.
//! - 웨이브·출현·완료·팔색조·정수 카드는 기존 문구 그대로, 나타났다가 끝에 사라진다.
//! - 상태는 [`tw_core::mechanic_alert::MechanicBoard`], 소리는 [`crate::mechanic_alert`].

use crate::window_look::LetterSpacing as _;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::mechanic_alert::{
    Alert, AlertKind, ApostlePhase, EthosStyle, Guess, Shown, Zone, apostle_phase, ethos_direction,
};
use tw_core::notification_layout::Group;
use tw_core::trackers::xp_session::QuestType;

use super::abandoned_hud::rgba;
use super::alert_card::{self as card, Shell};
use crate::assets::asset_file;
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::field_board::CenterAlert;
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::{RecordingModel, now_ms};

pub const ID: FeatureId = FeatureId("mechanic-alert");
/// 에토스 화살표 묶음의 크기
const ETHOS_BOX: f32 = 260.;
/// 카드가 가만히 있는 동안 다시 그리는 간격
const STILL_FRAME: std::time::Duration = std::time::Duration::from_millis(33);

pub struct MechanicAlert;

impl Feature for MechanicAlert {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "게임 진행 알림"
    }
    fn show_in_dock(&self) -> bool {
        false
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let spec = OverlaySpec {
            feature: ID,
            width: 960.,
            height: 720.,
            placement: OverlayPlacement::Cover,
            click: ClickMode::Always,
        };
        overlay::open_smooth(spec, cx, |_, cx| cx.new(MechanicAlertView::new))
    }
}

pub struct MechanicAlertView {
    model: Entity<RecordingModel>,
    /// 카드가 가만히 있는 동안 다음에 다시 그릴 차례
    next: Option<Task<()>>,
    _observe: Subscription,
}

impl MechanicAlertView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
            next: None,
            _observe: observe,
        }
    }
}

fn shadow_text(size: f32, color: u32, weight: FontWeight, text: impl Into<SharedString>) -> Div {
    div()
        .text_size(px(size))
        .font_weight(weight)
        .text_color(rgb(color))
        .child(text.into())
}

/// 출현 카드 (기존 `.special-monster-alert-overlay`: 골고다도 같은 금색 카드).
fn monster_card(
    id: &'static str,
    crown: &'static str,
    title: &'static str,
    sub: &'static str,
    (opacity, k): (f32, f32),
) -> Stateful<Div> {
    card::shell(
        id,
        Shell {
            from: (0x391907, 0.97),
            to: (0x190a03, 0.97),
            border: (0xfbbf24, 0.8),
            border_width: 1.5,
            radius: 24.,
            padding: (28., 52., 24.),
            gap: 8.,
        },
        k,
        vec![
            card::glow(0xfbbf24, 0.45, 36.),
            card::glow(0xef4444, 0.2, 80.),
            card::drop(24., 64., 0.9),
        ],
    )
    .opacity(opacity)
    .child(card::icon("skull", 34. * k, 0xfbbf24))
    .child(card::crown(crown, k))
    .child(card::line(24. * k, FontWeight::BLACK, rgb(0xfff7d6), title))
    .child(card::line(13.6 * k, FontWeight::BOLD, rgb(0xfcd34d), sub))
}

/// 완료 카드 (기존 `.quest-alert-overlay`: 도전과제 완료·심연의 보물창고 완료).
fn quest_card(
    icon_name: &'static str,
    title: String,
    badge: String,
    (opacity, k): (f32, f32),
) -> Stateful<Div> {
    card::shell(
        "mech-quest",
        Shell {
            from: (0x180e26, 0.97),
            to: (0x0e071a, 0.97),
            border: (0xa855f7, 0.65),
            border_width: 1.5,
            radius: 24.,
            padding: (28., 52., 24.),
            gap: 8.,
        },
        k,
        vec![
            card::inner_ring(0xa855f7, 0.12),
            card::glow(0xa855f7, 0.4, 36.),
            card::glow(0xa855f7, 0.14, 80.),
            card::drop(24., 64., 0.9),
        ],
    )
    .opacity(opacity)
    .child(
        card::icon_box(icon_name, 30., 0xc084fc, 20., 0., k)
            .border_color(rgba(0xa855f7, 0.35))
            .bg(rgba(0xa855f7, 0.1)),
    )
    .child(card::crown("✦ 도전과제 목표 달성 ✦", k))
    .child(card::line(24. * k, FontWeight::BLACK, rgb(0xffffff), title))
    .child(
        div()
            .px(px(12. * k))
            .py(px(3. * k))
            .rounded(px(999.))
            .bg(rgba(0xa855f7, 0.15))
            .border_1()
            .border_color(rgba(0xa855f7, 0.3))
            .child(card::line(13.6 * k, FontWeight::BOLD, rgb(0xc084fc), badge)),
    )
}

/// 팔색조 언덕 카드 (기존 `.pitta-alert-overlay`).
fn pitta_card((opacity, k): (f32, f32)) -> Stateful<Div> {
    card::shell(
        "mech-pitta",
        Shell {
            from: (0x0e1404, 0.97),
            to: (0x08140a, 0.97),
            border: (0x4ade80, 0.65),
            border_width: 1.5,
            radius: 24.,
            padding: (28., 52., 24.),
            gap: 8.,
        },
        k,
        vec![
            card::inner_ring(0x4ade80, 0.12),
            card::glow(0x4ade80, 0.4, 36.),
            card::glow(0x4ade80, 0.14, 80.),
            card::drop(24., 64., 0.9),
        ],
    )
    .opacity(opacity)
    .child(card::icon_box("bird", 34., 0x4ade80, 18., 4., k))
    .child(card::crown("✦ 효율 플레이 완료 ✦", k))
    .child(
        card::line(38. * k, FontWeight::BLACK, rgb(0xf0fdf4), "팔색조 언덕")
            .letter_spacing(2. / 38.)
            .line_height(relative(1.)),
    )
    .child(card::mono_badge(0x4ade80, "SS 등급 보상 5회 획득", k))
}

/// 경험의 정수 카드 (기존 `.essence-alert-overlay`).
fn essence_card(opacity: f32) -> Stateful<Div> {
    let picture = asset_file("img/경험의정수.png").map(|p| {
        img(p)
            .size(px(40.))
            .aspect_square()
            .object_fit(ObjectFit::Contain)
    });
    card::shell(
        "mech-essence",
        Shell {
            from: (0x0a0303, 0.86),
            to: (0x0a0303, 0.86),
            border: (0xef4444, 0.65),
            border_width: 2.,
            radius: 18.,
            padding: (28., 44., 28.),
            gap: 14.,
        },
        1.,
        vec![
            card::glow(0xef4444, 0.4, 48.),
            card::glow(0xef4444, 0.15, 96.),
        ],
    )
    .opacity(opacity)
    .child(
        div()
            .flex()
            .items_center()
            .gap(px(12.))
            .child(card::icon("triangle-alert", 40., 0xef4444))
            .when_some(picture, |d, p| d.child(p)),
    )
    .child(
        card::line(
            32.,
            FontWeight::BLACK,
            rgb(0xfca5a5),
            "경험의 정수 버프 확인!",
        )
        .letter_spacing(1. / 32.),
    )
    .child(
        div()
            .px(px(22.))
            .py(px(6.))
            .rounded(px(20.))
            .bg(rgba(0xef4444, 0.18))
            .border_1()
            .border_color(rgba(0xef4444, 0.55))
            .child(card::line(
                14.,
                FontWeight::BOLD,
                rgb(0xfecaca),
                "경험치 100억 달성 — 자동 교환 버프가 꺼져 있을 수 있습니다",
            )),
    )
}

/// 기존 정수 알림의 깜빡임 (`essence-alert-anim` 8초: 나타남 → 0.35초 주기 8회 깜빡임 → 유지 → 사라짐).
fn essence_opacity(shown: &Shown, now: i64) -> f32 {
    const KEYS: [(f32, f32); 17] = [
        (0., 0.),
        (4., 1.),
        (8., 1.),
        (12., 0.05),
        (16.5, 1.),
        (21., 0.05),
        (25.5, 1.),
        (30., 0.05),
        (34.5, 1.),
        (39., 0.05),
        (43.5, 1.),
        (48., 0.05),
        (52.5, 1.),
        (57., 0.05),
        (61.5, 1.),
        (78., 1.),
        (100., 0.),
    ];
    let total = (shown.until - shown.at).max(1) as f32;
    let p = ((now - shown.at) as f32 / total).clamp(0., 1.) * 100.;
    KEYS.windows(2).find(|w| p <= w[1].0).map_or(0., |w| {
        let t = (p - w[0].0) / (w[1].0 - w[0].0);
        w[0].1 + (w[1].1 - w[0].1) * t
    })
}

/// 웨이브·제2사도 띠 (기존 `.wave-warning-alert-overlay`·`.abyss-apostle-alert-overlay`).
fn banner(
    id: &'static str,
    (from, to): (u32, u32),
    border: u32,
    glow: u32,
    (opacity, k): (f32, f32),
) -> Stateful<Div> {
    card::shell(
        id,
        Shell {
            from: (from, 0.95),
            to: (to, 0.95),
            border: (border, 0.85),
            border_width: 2.,
            radius: 20.,
            padding: (24., 48., 24.),
            gap: 12.,
        },
        k,
        vec![card::glow(glow, 0.5, 50.), card::drop(16., 48., 0.8)],
    )
    .opacity(opacity)
}

/// 숫자 맞추기 도우미 카드 (TWeak 추가): 남은 범위와 다음에 넣을 숫자, 맞히면 정답
fn guess_card(g: &Guess) -> impl IntoElement {
    let (color, label, value) = match g.solved {
        Some(n) => (0x34d399, "정답", n),
        None => (0xfbbf24, "다음 숫자", g.next()),
    };
    let range = if g.solved.is_some() {
        format!("숫자 맞추기 · {}번 만에", g.tries)
    } else {
        format!("숫자 맞추기 · {} ~ {}", g.low, g.high)
    };
    div()
        .id("mech-number-guess")
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.))
        .px(px(22.))
        .py(px(10.))
        .rounded(px(16.))
        .bg(rgba(0x0b1220, 0.92))
        .border_2()
        .border_color(rgba(color, 0.55))
        .shadow(vec![card::drop(12., 32., 0.6)])
        .child(
            div()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgba(0xe2e8f0, 0.85))
                .child(range),
        )
        .child(
            div()
                .flex()
                .items_baseline()
                .gap(px(8.))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(color))
                        .child(label),
                )
                .child(
                    div()
                        .id("mech-number-guess-value")
                        .text_size(px(30.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(color))
                        .child(value.to_string())
                        .test_support(),
                ),
        )
        .test_support()
}

/// 보스 패턴 배너 (TWeak 추가): 어두운 바탕에 패턴 색 테두리와 큰 제목
fn pattern_banner(
    id: &'static str,
    color: u32,
    title: &'static str,
    sub: &'static str,
    pose: (f32, f32),
) -> Stateful<Div> {
    banner(id, (0x14070a, 0x07030a), color, color, pose)
        .child(
            card::line(34. * pose.1, FontWeight::BLACK, rgb(color), title)
                .line_height(relative(1.2)),
        )
        .child(card::line(
            14. * pose.1,
            FontWeight::BOLD,
            rgba(0xf1f5f9, 0.85),
            sub,
        ))
}

fn quest_icon(q: QuestType) -> &'static str {
    match q {
        QuestType::Forge => "hammer",
        QuestType::Golgotha => "shield",
        QuestType::Void => "orbit",
    }
}

fn thousands(n: i64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(c);
    }
    out
}

fn card(shown: &Shown, now: i64) -> Option<AnyElement> {
    Some(card_body(shown, now)?.test_support().into_any_element())
}

fn card_body(shown: &Shown, now: i64) -> Option<Stateful<Div>> {
    Some(match &shown.alert {
        // 숫자 맞추기는 가운데 알림이 아니다 ([`guess_card`])
        Alert::NumberGuess(_) => return None,
        Alert::SpecialMonster => monster_card(
            "mech-special",
            "✦ 공허의 영역 ✦",
            "특별 몬스터 출현!",
            "맵 어딘가에 특별 몬스터가 나타났습니다.",
            shown.pop(now),
        ),
        Alert::Golgotha => monster_card(
            "mech-golgotha",
            "✦ 골고다의 협곡 ✦",
            "강력한 적 출현!",
            "맵 어딘가에 강력한 적이 나타났습니다.",
            shown.pop(now),
        ),
        Alert::AbyssTreasure => quest_card(
            "gem",
            "심연의 보물창고 완료".into(),
            "3분 후 보물창고 밖으로 이동합니다".into(),
            shown.pop(now),
        ),
        Alert::Quest(q) => quest_card(
            quest_icon(*q),
            format!("{} 도전과제 완료", q.name()),
            format!("몬스터 {}마리 처치 완료", thousands(q.target())),
            shown.pop(now),
        ),
        Alert::Pitta => pitta_card(shown.pop(now)),
        Alert::Essence => essence_card(essence_opacity(shown, now)),
        Alert::ArchitectLaser => pattern_banner(
            "mech-architect-laser",
            0xf97316,
            "레이저 발사!",
            "설계자 정면을 비워 두세요.",
            shown.banner(now),
        ),
        Alert::ArchitectMove => pattern_banner(
            "mech-architect-move",
            0x8b5cf6,
            "자리 이동!",
            "설계자가 순간 이동합니다. 발밑 장판을 피하세요.",
            shown.banner(now),
        ),
        Alert::Goetia => pattern_banner(
            "mech-goetia",
            0xef4444,
            "화염 공격!",
            "고이티아 정면에서 벗어나세요.",
            shown.banner(now),
        ),
        Alert::Wave => {
            let pose = shown.banner(now);
            banner("mech-wave", (0x140514, 0x0a020a), 0xd946ef, 0xd946ef, pose)
                .child(
                    card::line(
                        34. * pose.1,
                        FontWeight::BLACK,
                        rgb(0xe879f9),
                        "몬스터 처치 대기!",
                    )
                    .letter_spacing(1. / 34.)
                    .line_height(relative(1.2)),
                )
                .child(card::line(
                    14. * pose.1,
                    FontWeight::BOLD,
                    rgba(0xfdf4ff, 0.85),
                    "잔존 몬스터를 퇴치해야 다음 웨이브로 진행됩니다.",
                ))
        }
        Alert::AbyssApostle { ends_at } => {
            let (colors, color, title, sub) = match apostle_phase(*ends_at, now) {
                ApostlePhase::Warn(left) => (
                    (0x1e0505, 0x0f0202),
                    0xef4444,
                    "공격 반사 패턴! 경고!",
                    format!("보스 공격 중단 ({left:.1}초)"),
                ),
                ApostlePhase::Safe => (
                    (0x051905, 0x020c02),
                    0x22c55e,
                    "공격 반사 패턴 종료!",
                    "공격 가능".to_string(),
                ),
            };
            let pose = shown.banner(now);
            banner("mech-apostle", colors, color, color, pose)
                .child(
                    card::line(34. * pose.1, FontWeight::BLACK, rgb(color), title)
                        .line_height(relative(1.2)),
                )
                .child(card::line(
                    14. * pose.1,
                    FontWeight::BOLD,
                    rgba(0xe2e8f0, 0.85),
                    sub,
                ))
        }
        Alert::Lokagos { exclude, zone } => lokagos_card(*exclude, *zone, shown.banner(now)),
        Alert::Ethos { .. } => return None,
    })
}

/// 큰 구역 배지 (기존 `.lokagos-badge-main` 72px 원, 피할 구역은 `.lokagos-badge-ban` 빨간 금지 고리).
fn zone_badge(zone: Zone, k: f32, banned: bool) -> Div {
    let size = 72. * k;
    div()
        .relative()
        .mb(px(4. * k))
        .flex()
        .items_center()
        .justify_center()
        .child(
            div()
                .size(px(size))
                .flex()
                .items_center()
                .justify_center()
                .rounded_full()
                .border(px(3.))
                .border_color(rgb(zone.rgb()))
                .bg(rgba(zone.rgb(), 0.15))
                .shadow(vec![card::glow(zone.rgb(), 0.4, 20.)])
                .child(card::line(
                    36. * k,
                    FontWeight::BLACK,
                    rgb(0xffffff),
                    zone.letter(),
                )),
        )
        .when(banned, |d| {
            d.child(div().absolute().child(card::icon("ban", 82. * k, 0xef4444)))
        })
}

/// 안전 구역 작은 배지 (기존 `.lokagos-badge-mini` 32px 원).
fn mini_badge(zone: Zone, k: f32) -> Div {
    div()
        .size(px(32. * k))
        .flex()
        .items_center()
        .justify_center()
        .rounded_full()
        .border_2()
        .border_color(rgb(zone.rgb()))
        .bg(rgba(zone.rgb(), 0.2))
        .shadow(vec![card::glow(zone.rgb(), 0.4, 8.)])
        .child(card::line(
            14. * k,
            FontWeight::BLACK,
            rgb(0xffffff),
            zone.letter(),
        ))
}

/// 로카고스 카드 (기존 `.lokagos-alert-overlay`: 배지 위, 제목·설명 아래).
fn lokagos_card(exclude: bool, zone: Zone, (opacity, k): (f32, f32)) -> Stateful<Div> {
    let neon = if exclude { zone.rgb() } else { 0xff3232 };
    let content = if exclude {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6. * k))
            .child(
                div()
                    .flex()
                    .letter_spacing(1. / 38.)
                    .text_size(px(38. * k))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(0xffffff))
                    .line_height(relative(1.1))
                    .child(div().text_color(rgb(zone.rgb())).child(zone.color_name()))
                    .child("으로 이동!"),
            )
            .child(
                div()
                    .flex()
                    .text_size(px(16. * k))
                    .font_weight(FontWeight::EXTRA_BOLD)
                    .text_color(rgba(0xf1f5f9, 0.9))
                    .child("안전 구역: ")
                    .child(
                        div()
                            .font_weight(FontWeight::BLACK)
                            .text_color(rgb(zone.rgb()))
                            .child(format!("{} ({})", zone.name(), zone.color_name())),
                    ),
            )
    } else {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap(px(6. * k))
            .child(
                div()
                    .letter_spacing(1. / 38.)
                    .text_size(px(38. * k))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(0xef4444))
                    .line_height(relative(1.1))
                    .line_through()
                    .child(format!("{} 피하세요!", zone.color_name())),
            )
            .child(card::line(
                16. * k,
                FontWeight::BOLD,
                rgba(0xf1f5f9, 0.9),
                "안전 구역 (아래 3곳 중 하나로 이동):",
            ))
            .child(
                div().mt(px(6. * k)).flex().gap(px(12. * k)).children(
                    Zone::ALL
                        .into_iter()
                        .filter(|z| *z != zone)
                        .map(|z| mini_badge(z, k)),
                ),
            )
    };
    card::shell(
        "mech-lokagos",
        Shell {
            from: (0x0f0a19, 0.96),
            to: (0x05020a, 0.96),
            border: (neon, 1.),
            border_width: 2.,
            radius: 24.,
            padding: (32., 56., 32.),
            gap: 16.,
        },
        k,
        vec![card::glow(neon, 0.3, 40.), card::drop(16., 48., 0.9)],
    )
    .opacity(opacity)
    .child(zone_badge(zone, k, !exclude))
    .child(content)
}

/// 에토스 화살표와 안내 글. `(cx_, cy_)`는 화살표가 도는 가운데, `width`는 창 너비다.
fn ethos(
    password: &str,
    style: EthosStyle,
    (cx_, cy_): (f32, f32),
    width: f32,
    now: i64,
    at: i64,
) -> Option<Div> {
    let dir = ethos_direction(password)?;
    let rad = (dir.degrees as f32).to_radians();
    let (x, y) = (
        cx_ + rad.sin() * style.radius,
        cy_ - rad.cos() * style.radius,
    );
    // 0.6초마다 0.96 ↔ 1.08 (기존 `ethos-pulse-arrow`)
    let t = ((now - at).rem_euclid(1_200)) as f32 / 600.;
    let k = if t <= 1. { t } else { 2. - t };
    let size = style.size * (0.96 + 0.12 * k);
    let arrow = svg()
        .path(crate::icons::icon_path("arrow-up"))
        .size(px(size))
        .text_color(rgb(style.color))
        .with_transformation(Transformation::rotate(radians(rad)));
    let mut layer = div().absolute().inset_0().child(
        div()
            .id("mech-ethos")
            .absolute()
            .left(px(x - size / 2.))
            .top(px(y - size / 2.))
            .child(arrow)
            .test_support(),
    );
    if style.show_text {
        let top = cy_ - style.radius - style.size / 2. - 52.;
        layer = layer.child(
            div()
                .absolute()
                .left(px(cx_ - width / 2.))
                .w(px(width))
                .top(px(top.max(8.)))
                .flex()
                .justify_center()
                .child(
                    div()
                        .id("mech-ethos-text")
                        .px_4()
                        .py(px(6.))
                        .rounded(px(14.))
                        .bg(rgba(0x0f172a, 0.92))
                        .border(px(1.5))
                        .border_color(rgba(0xffffff, 0.2))
                        .flex()
                        .gap_2()
                        .child(shadow_text(
                            17.,
                            style.color,
                            FontWeight::BLACK,
                            format!("⚡ [{password}]"),
                        ))
                        .child(shadow_text(
                            17.,
                            0xffffff,
                            FontWeight::BLACK,
                            format!("{} ({})", dir.clock, dir.name),
                        ))
                        .test_support(),
                ),
        );
    }
    Some(layer)
}

impl Render for MechanicAlertView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let board = self.model.read(cx).mechanic.clone();
        let now = now_ms();
        // 같은 자리에 겹치면 차례가 높고 나중 것 하나만 보인다 (필드 가운데 알림과 함께 고른다).
        let winner = {
            let m = self.model.read(cx);
            crate::field_board::center_winner(&m.mechanic, &m.field, now, std::time::Instant::now())
        };
        let shows = |kind: AlertKind| winner == Some(CenterAlert::Mechanic(kind));
        self.next = None;
        if board.shown.iter().any(|s| s.moving(now)) {
            // 나타나고 사라지는 동안과 맥박은 매 프레임 다시 그린다.
            window.request_animation_frame();
        } else if !board.shown.is_empty() {
            // 가만히 있는 동안은 남은 초와 사라질 때만 보면 되므로 천천히 그린다.
            self.next = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(STILL_FRAME).await;
                let _ = this.update(cx, |_, cx| cx.notify());
            }));
        }
        let s = window.viewport_size();
        let view = (f32::from(s.width), f32::from(s.height));
        let axes = crate::notification_edit::axes(Group::Center, view, cx);
        // 화살표 묶음(260×260)의 가운데
        let center = axes.map_or((view.0 / 2., view.1 / 2.), |(x, y)| {
            let half = ETHOS_BOX / 2.;
            (x.start(ETHOS_BOX) + half, y.start(ETHOS_BOX) + half)
        });
        let style = EthosStyle::from_values(&DeviceSettings::values(cx));
        let flash = board.get(AlertKind::Lokagos).map(|s| {
            let border = match s.alert {
                Alert::Lokagos {
                    exclude: true,
                    zone,
                } => zone.rgb(),
                _ => 0xff3232,
            };
            // 1.2초마다 밝아졌다 어두워진다 (기존 `lokagos-border-pulse`)
            let t = ((now - s.at).rem_euclid(2_400)) as f32 / 1_200.;
            let k = if t <= 1. { t } else { 2. - t };
            // 기존: 안쪽 빛 번짐이 30px ↔ 80px로 오간다.
            div()
                .id("mech-lokagos-flash")
                .absolute()
                .inset_0()
                .opacity(s.banner(now).0)
                .shadow(vec![BoxShadow {
                    color: rgba(border, 1.).into(),
                    offset: point(px(0.), px(0.)),
                    blur_radius: px(30. + 50. * k),
                    spread_radius: px(0.),
                    inset: true,
                }])
                .test_support()
        });
        let cards = board
            .shown
            .iter()
            .filter(|s| shows(s.alert.kind()))
            .filter_map(|s| card(s, now));
        let arrow = board
            .get(AlertKind::Ethos)
            .filter(|_| shows(AlertKind::Ethos))
            .and_then(|s| match &s.alert {
                Alert::Ethos { password } => ethos(password, style, center, view.0, now, s.at)
                    .map(|layer| layer.opacity(s.banner(now).0)),
                _ => None,
            });
        div()
            .size_full()
            .relative()
            .when_some(flash, |d, f| d.child(f))
            .child(
                div()
                    .absolute()
                    .flex()
                    .flex_col()
                    .map(|el| match axes {
                        None => el.left_0().right_0().top(relative(0.26)).items_center(),
                        // 창만 한 상자를 옮겨, 카드 크기와 관계없이 정한 자리에 맞춘다.
                        Some((x, y)) => crate::notification_edit::align(el, (x.align, y.align))
                            .left(px(x.start(view.0)))
                            .top(px(y.start(view.1)))
                            .w(px(view.0))
                            .h(px(view.1)),
                    })
                    .gap_3()
                    .children(cards),
            )
            .when_some(arrow, |d, a| d.child(a))
            .when_some(board.guess.filter(|g| g.until > now), |d, g| {
                d.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(relative(0.1))
                        .flex()
                        .justify_center()
                        .child(guess_card(&g)),
                )
            })
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;
    use std::path::{Path, PathBuf};
    use std::rc::Rc;
    use std::sync::atomic::{AtomicUsize, Ordering};

    use gpui_kit::test::TestWindowExt;
    use gpui_kit::{AnyWindowHandle, AppContext as _, TestAppContext, WindowOptions};
    use serde_json::{Value, json};
    use tw_core::mechanic_alert::{Alert, AlertKind, Zone};
    use tw_core::trackers::xp_session::QuestType;

    use super::{ID, MechanicAlertView};
    use crate::alert_sound::{AlertSound, SoundOutput};
    use crate::alert_toast::ToastBoard;
    use crate::device_settings::DeviceSettings;
    use crate::feature::FeatureRegistry;
    use crate::features;
    use crate::launcher_board::LauncherBoard;
    use crate::mechanic_alert as fire;
    use crate::recording::{self, RecordingModel, now_ms};
    use crate::window_registry::WindowRegistry;

    static NEXT: AtomicUsize = AtomicUsize::new(0);

    struct Dir(PathBuf);
    impl Drop for Dir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[derive(Clone, Default)]
    struct Sounds(Rc<RefCell<Vec<(String, u8)>>>);
    impl SoundOutput for Sounds {
        fn play(&self, path: &Path, volume: u8) -> Result<(), String> {
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            self.0.borrow_mut().push((name, volume));
            Ok(())
        }
        fn playing(&self) -> bool {
            false
        }
        fn play_effect(&self, path: &Path, volume: u8) -> Result<(), String> {
            self.play(path, volume)
        }
    }
    /// 차례를 기다리는 소리를 모두 울리고 꺼낸다.
    fn played(cx: &mut TestAppContext, sounds: &Sounds) -> Vec<(String, u8)> {
        let now = now_ms();
        cx.update_global::<AlertSound, _>(|a, _| {
            for i in 0..20 {
                a.pump(now + i * 5_000);
            }
        });
        std::mem::take(&mut *sounds.0.borrow_mut())
    }

    fn setup(cx: &mut TestAppContext) -> (Sounds, Dir) {
        let dir = std::env::temp_dir().join(format!(
            "tweak-mechanic-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let _ = std::fs::remove_dir_all(&dir); // 지난 실행이 남긴 폴더를 지운다 (같은 프로세스 번호 재사용 대비)
        std::fs::create_dir_all(&dir).unwrap();
        let sounds = Sounds::default();
        let (data, s) = (dir.clone(), sounds.clone());
        cx.update(|cx| {
            gpui_kit::init(cx);
            recording::init_without_engine(cx);
            crate::game_model::GameModel::init(cx);
            WindowRegistry::init(cx);
            DeviceSettings::init(&data, cx);
            LauncherBoard::init(cx);
            let mut registry = FeatureRegistry::default();
            features::register_all(&mut registry);
            cx.set_global(registry);
            cx.set_global(AlertSound::new(
                Box::new(s),
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../../assets"),
                &data,
            ));
            ToastBoard::init(cx);
        });
        // 게임 없이도 알림음을 울린다 (이 PC 설정이 알림 소리에 반영된다).
        cx.update(|cx| DeviceSettings::set(cx, "notifyWhenGameClosed", Some(json!(true))).unwrap());
        (sounds, Dir(dir))
    }

    fn view(cx: &mut TestAppContext) -> AnyWindowHandle {
        cx.update(|cx| {
            cx.open_window(WindowOptions::default(), |_, cx| {
                cx.new(MechanicAlertView::new)
            })
            .unwrap()
            .into()
        })
    }

    fn has(cx: &mut TestAppContext, h: AnyWindowHandle, id: &'static str) -> bool {
        cx.update_window(h, |_, window, cx| {
            window.render_frame(cx);
            window.try_find(id).is_some()
        })
        .unwrap()
    }

    fn set(cx: &mut TestAppContext, key: &str, value: Value) {
        cx.update(|cx| DeviceSettings::set(cx, key, Some(value)).unwrap());
    }

    fn toasts(cx: &mut TestAppContext) -> Vec<String> {
        cx.update(|cx| {
            ToastBoard::global(cx)
                .read(cx)
                .toasts
                .items
                .iter()
                .map(|t| t.request.label.clone())
                .collect()
        })
    }

    fn sync(cx: &mut TestAppContext) -> bool {
        cx.update(features::sync_overlays);
        cx.run_until_parked();
        cx.update(|cx| cx.global::<WindowRegistry>().is_open(ID))
    }

    #[gpui_kit::test]
    fn boss_pattern_alerts_follow_the_pc_switch(cx: &mut TestAppContext) {
        let (sounds, _dir) = setup(cx);
        let h = view(cx);
        let now = now_ms();
        cx.update(|cx| fire::fire(Alert::ArchitectLaser, Some(now), "", cx));
        assert_eq!(
            played(cx, &sounds).len(),
            1,
            "음성 파일이 없어도 소리는 난다"
        );
        assert_eq!(toasts(cx), ["설계자 레이저 패턴"]);
        assert!(sync(cx) && has(cx, h, "mech-architect-laser"));

        // 이 PC 설정에서 끄면 소리도 카드도 없다.
        set(cx, "goetiaAlertEnabled", json!(false));
        cx.update(|cx| fire::fire(Alert::Goetia, Some(now_ms()), "", cx));
        assert!(played(cx, &sounds).is_empty());
        assert!(!has(cx, h, "mech-goetia"));
    }

    #[gpui_kit::test]
    fn dungeon_timer_toasts_on_clear_and_follows_the_pc_switch(cx: &mut TestAppContext) {
        let (_sounds, _dir) = setup(cx);
        let marks = |ids: &[&str]| ids.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        cx.update(|cx| {
            crate::dungeon_timer::feed(&marks(&["apetiria.start"]), 0, cx);
            crate::dungeon_timer::feed(&marks(&["apetiria.end"]), 754_000, cx);
        });
        assert_eq!(
            toasts(cx),
            ["아페티리아 클리어 12:34\n최고 12:34\n최근 7일 평균 12:34 (1판)"]
        );

        set(cx, crate::dungeon_timer::ENABLED_KEY, json!(false));
        cx.update(|cx| {
            crate::dungeon_timer::feed(&marks(&["lokagos.start"]), 1_000_000, cx);
            crate::dungeon_timer::feed(&marks(&["eclipse.end"]), 1_100_000, cx);
        });
        assert_eq!(toasts(cx).len(), 1, "끄면 재지 않는다");
    }

    #[gpui_kit::test]
    fn number_guess_card_follows_hints(cx: &mut TestAppContext) {
        use tw_core::mechanic_alert::GuessStep;
        let (sounds, _dir) = setup(cx);
        let h = view(cx);
        let step = |cx: &mut TestAppContext, s: GuessStep| {
            cx.update(|cx| fire::fire(Alert::NumberGuess(s), Some(now_ms()), "", cx));
        };
        step(cx, GuessStep::Start { low: 1, high: 50 });
        assert!(sync(cx), "카드가 보이게 창을 연다");
        assert!(has(cx, h, "mech-number-guess"));
        step(cx, GuessStep::Down(25));
        let g = cx.update(|cx| RecordingModel::global(cx).read(cx).mechanic.guess.unwrap());
        assert_eq!((g.low, g.high, g.next()), (1, 24, 12));
        assert!(
            played(cx, &sounds).is_empty() && toasts(cx).is_empty(),
            "소리·토스트 없음"
        );

        // 이 PC 설정에서 끄면 새 미션을 따라가지 않는다.
        step(cx, GuessStep::End);
        set(cx, "numberGuessHelperEnabled", json!(false));
        step(cx, GuessStep::Start { low: 1, high: 50 });
        assert!(cx.update(|cx| RecordingModel::global(cx).read(cx).mechanic.guess.is_none()));
    }

    #[gpui_kit::test]
    fn gimmick_alerts_show_and_sound(cx: &mut TestAppContext) {
        let (sounds, _dir) = setup(cx);
        let h = view(cx);
        assert!(!sync(cx), "알림이 없으면 창이 없다");

        // 로카고스: 피할 구역은 빨간 테두리와 나머지 안전 구역, 소리·토스트
        let now = now_ms();
        let lok = Alert::Lokagos {
            exclude: false,
            zone: Zone::Delta,
        };
        cx.update(|cx| fire::fire(lok.clone(), Some(now - 20_000), "", cx));
        assert!(played(cx, &sounds).is_empty(), "지난 줄은 알리지 않는다");
        cx.update(|cx| fire::fire(lok, Some(now - 1_000), "", cx));
        assert_eq!(played(cx, &sounds), [("로카고스_기믹_알림.mp3".into(), 40)]);
        assert_eq!(toasts(cx), ["이클립스 로카고스 기믹 알림"]);
        assert!(sync(cx));
        assert!(has(cx, h, "mech-lokagos") && has(cx, h, "mech-lokagos-flash"));

        // 에토스: 화살표와 안내 글. 알림음 `none`이면 소리 없이 화면만.
        set(cx, "ethosAlertSound", json!("none"));
        let ethos = Alert::Ethos {
            password: "갈퀴".into(),
        };
        cx.update(|cx| fire::fire(ethos, Some(now_ms()), "", cx));
        assert!(played(cx, &sounds).is_empty());
        assert!(has(cx, h, "mech-ethos") && has(cx, h, "mech-ethos-text"));
        set(cx, "ethosAlertShowText", json!(false));
        assert!(has(cx, h, "mech-ethos") && !has(cx, h, "mech-ethos-text"));

        // 웨이브·제2사도: 설정한 알림음과 음량
        set(cx, "waveMonsterWarningSound", json!("orb.mp3"));
        set(cx, "waveMonsterWarningVolume", json!(70));
        cx.update(|cx| fire::fire(Alert::Wave, Some(now_ms()), "몬스터가 남아", cx));
        assert_eq!(played(cx, &sounds), [("orb.mp3".into(), 70)]);
        // 같은 자리에 겹치면 행동 기믹(로카고스·에토스)이 시간 안내(웨이브)보다 먼저 보인다.
        assert!(!has(cx, h, "mech-wave") && has(cx, h, "mech-ethos"));

        // 제2사도: 반사가 끝나면 종료 알림음 (반사를 7초 전에 감지한 것으로 둔다)
        // 앞 알림(더 나중에 나타난 에토스)이 가리지 않게 먼저 지운다.
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, _| m.mechanic.shown.clear());
        });
        let t = now_ms();
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, _| {
                assert!(m.mechanic.fire(
                    Alert::AbyssApostle { ends_at: 0 },
                    Some(t - 8_000),
                    t - 7_000
                ));
            });
            fire::tick(cx);
        });
        assert_eq!(
            played(cx, &sounds),
            [("제2사도_반사_패턴_종료.mp3".into(), 40)]
        );
        assert!(has(cx, h, "mech-apostle"), "종료 안내 2초");
        cx.update(fire::tick);
        assert!(played(cx, &sounds).is_empty(), "종료음은 한 번");

        // 기록 추적기 알림: 정수·도전과제·팔색조 카드, 효율 하락은 소리만
        // 같은 파일을 잇달아 울리지 않는 규칙이 있어 알림마다 다른 소리를 고른다.
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, _| {
                for s in &mut m.mechanic.shown {
                    s.until = now_ms() - 1_000;
                }
            });
            recording::prune_notices(cx);
        });
        set(cx, "essenceAlertSound", json!("m3.mp3"));
        set(cx, "questCompleteAlertSound", json!("item_get.wav"));
        set(cx, "xpEfficiencyAlertSound", json!("voice_wow.wav"));
        cx.update(|cx| {
            fire::fire(Alert::Essence, None, "", cx);
            fire::fire(Alert::Quest(QuestType::Golgotha), None, "", cx);
            fire::fire(Alert::Pitta, None, "", cx);
            fire::efficiency(30, cx);
        });
        assert_eq!(
            played(cx, &sounds),
            [
                ("m3.mp3".into(), 40),
                ("item_get.wav".into(), 40),
                ("voice_wow.wav".into(), 40)
            ],
            "팔색조는 카드만"
        );
        assert!(toasts(cx).contains(&"경험치 30% 감소 · 버프·도핑 확인".to_string()));
        // 같은 차례끼리 겹치면 나중 것 하나만 보인다 (가려진 것은 시간만 흐른다).
        assert!(has(cx, h, "mech-pitta"));
        assert!(!has(cx, h, "mech-essence") && !has(cx, h, "mech-quest"));
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, _| {
                m.mechanic
                    .shown
                    .retain(|s| s.alert.kind() != AlertKind::Pitta);
            });
        });
        assert!(has(cx, h, "mech-quest"), "팔색조가 사라지면 그다음 나중 것");

        // 다 보이면 지우고 창을 닫는다.
        cx.update(|cx| {
            RecordingModel::global(cx).update(cx, |m, _| {
                for s in &mut m.mechanic.shown {
                    // 사라지는 0.3초까지 지난 때
                    s.until = now_ms() - 1_000;
                }
            });
            recording::prune_notices(cx);
        });
        assert!(!has(cx, h, "mech-quest"));
        assert!(!sync(cx));

        // 설정 창 미리보기는 확인 없이 에토스 화살표를 보인다.
        cx.update(fire::preview_ethos);
        assert!(has(cx, h, "mech-ethos"));
        let kind = cx.update(|cx| {
            RecordingModel::global(cx)
                .read(cx)
                .mechanic
                .shown
                .iter()
                .map(|s| s.alert.kind())
                .collect::<Vec<_>>()
        });
        assert_eq!(kind, [AlertKind::Ethos]);
    }
}
