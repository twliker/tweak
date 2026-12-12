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

use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::mechanic_alert::{
    Alert, AlertKind, ApostlePhase, EthosStyle, Shown, Zone, apostle_phase, ethos_direction,
};
use tw_core::notification_layout::Group;
use tw_core::trackers::xp_session::QuestType;

use super::abandoned_hud::rgba;
use crate::assets::asset_file;
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::overlay::{self, ClickMode, OverlayPlacement, OverlaySpec};
use crate::recording::{RecordingModel, now_ms};
use crate::widgets::icon;

pub const ID: FeatureId = FeatureId("mechanic-alert");
/// 에토스 화살표 묶음의 크기
const ETHOS_BOX: f32 = 260.;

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
        overlay::open(spec, cx, |_, cx| cx.new(MechanicAlertView::new))
    }
}

pub struct MechanicAlertView {
    model: Entity<RecordingModel>,
    _observe: Subscription,
}

impl MechanicAlertView {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        Self {
            model,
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

/// 출현·완료 카드 (기존 `special-monster-alert-overlay`·`quest-alert-overlay`·`pitta-alert-overlay`).
fn pop_card(
    id: &'static str,
    shown: &Shown,
    now: i64,
    accent: u32,
    head: AnyElement,
    (crown, title, badge): (&str, String, String),
) -> Stateful<Div> {
    let (opacity, scale) = shown.pop(now);
    div()
        .id(id)
        .w(px(340. * scale))
        .px_4()
        .py_3()
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .rounded(px(18.))
        .bg(rgba(0x0b0a14, 0.93))
        .border_2()
        .border_color(rgba(accent, 0.75))
        .opacity(opacity)
        .child(head)
        .child(shadow_text(
            12.,
            accent,
            FontWeight::BOLD,
            crown.to_string(),
        ))
        .child(shadow_text(
            26. * scale,
            0xffffff,
            FontWeight::EXTRA_BOLD,
            title,
        ))
        .child(
            div()
                .px_3()
                .py(px(2.))
                .rounded(px(999.))
                .bg(rgba(accent, 0.2))
                .child(shadow_text(12., 0xf1f5f9, FontWeight::BOLD, badge)),
        )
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
    let head = |name: &str, color: u32| icon(name, 36., color).into_any_element();
    Some(match &shown.alert {
        Alert::SpecialMonster => pop_card(
            "mech-special",
            shown,
            now,
            0xa855f7,
            head("skull", 0xc084fc),
            (
                "✦ 공허의 영역 ✦",
                "특별 몬스터 출현!".into(),
                "맵 어딘가에 특별 몬스터가 나타났습니다.".into(),
            ),
        ),
        Alert::Golgotha => pop_card(
            "mech-golgotha",
            shown,
            now,
            0xef4444,
            head("skull", 0xf87171),
            (
                "✦ 골고다의 협곡 ✦",
                "강력한 적 출현!".into(),
                "맵 어딘가에 강력한 적이 나타났습니다.".into(),
            ),
        ),
        Alert::AbyssTreasure => pop_card(
            "mech-treasure",
            shown,
            now,
            0xfbbf24,
            head("gem", 0xfcd34d),
            (
                "✦ 도전과제 목표 달성 ✦",
                "심연의 보물창고 완료".into(),
                "3분 후 보물창고 밖으로 이동합니다".into(),
            ),
        ),
        Alert::Quest(q) => pop_card(
            "mech-quest",
            shown,
            now,
            0xfbbf24,
            head(quest_icon(*q), 0xfcd34d),
            (
                "✦ 도전과제 목표 달성 ✦",
                format!("{} 도전과제 완료", q.name()),
                format!("몬스터 {}마리 처치 완료", thousands(q.target())),
            ),
        ),
        Alert::Pitta => pop_card(
            "mech-pitta",
            shown,
            now,
            0x34d399,
            head("bird", 0x6ee7b7),
            (
                "✦ 효율 플레이 완료 ✦",
                "팔색조 언덕".into(),
                "SS 등급 보상 5회 획득".into(),
            ),
        ),
        Alert::Essence => {
            let picture = asset_file("img/경험의정수.png").map(|p| {
                img(p)
                    .size(px(40.))
                    .object_fit(ObjectFit::Contain)
                    .into_any_element()
            });
            let head = div()
                .flex()
                .items_center()
                .gap_3()
                .child(icon("triangle-alert", 40., 0xef4444))
                .when_some(picture, |d, p| d.child(p))
                .into_any_element();
            pop_card(
                "mech-essence",
                shown,
                now,
                0xef4444,
                head,
                (
                    "",
                    "경험의 정수 버프 확인!".into(),
                    "경험치 100억 달성 — 자동 교환 버프가 꺼져 있을 수 있습니다".into(),
                ),
            )
        }
        Alert::Wave => {
            let pose = shown.banner(now);
            banner("mech-wave", 0xd946ef, pose)
                .child(shadow_text(
                    34. * pose.1,
                    0xe879f9,
                    FontWeight::BLACK,
                    "몬스터 처치 대기!",
                ))
                .child(shadow_text(
                    14. * pose.1,
                    0xfdf4ff,
                    FontWeight::BOLD,
                    "잔존 몬스터를 퇴치해야 다음 웨이브로 진행됩니다.",
                ))
        }
        Alert::AbyssApostle { ends_at } => {
            let (border, title, sub, color) = match apostle_phase(*ends_at, now) {
                ApostlePhase::Warn(left) => (
                    0xef4444,
                    "공격 반사 패턴! 경고!",
                    format!("보스 공격 중단 ({left:.1}초)"),
                    0xef4444,
                ),
                ApostlePhase::Safe => (
                    0x22c55e,
                    "공격 반사 패턴 종료!",
                    "공격 가능".to_string(),
                    0x22c55e,
                ),
            };
            let pose = shown.banner(now);
            banner("mech-apostle", border, pose)
                .child(shadow_text(34. * pose.1, color, FontWeight::BLACK, title))
                .child(shadow_text(14. * pose.1, 0xe2e8f0, FontWeight::BOLD, sub))
        }
        Alert::Lokagos { exclude, zone } => lokagos_card(*exclude, *zone, shown.banner(now)),
        Alert::Ethos { .. } => return None,
    })
}

fn banner(id: &'static str, border: u32, (opacity, scale): (f32, f32)) -> Stateful<Div> {
    div()
        .id(id)
        .px(px(28. * scale))
        .py(px(14. * scale))
        .flex()
        .flex_col()
        .items_center()
        .gap_1()
        .rounded(px(20.))
        .bg(rgba(0x14050f, 0.95))
        .border_2()
        .border_color(rgba(border, 0.85))
        .opacity(opacity)
}

fn zone_badge(zone: Zone, size: f32, banned: bool) -> Div {
    div()
        .size(px(size))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(size / 2.))
        .border(px(if size > 40. { 3. } else { 2. }))
        .border_color(rgb(zone.rgb()))
        .bg(rgba(zone.rgb(), 0.15))
        .child(shadow_text(
            size * 0.5,
            0xffffff,
            FontWeight::BLACK,
            zone.letter(),
        ))
        .when(banned, |d| {
            d.child(div().absolute().child(icon("ban", size, 0xef4444)))
        })
}

fn lokagos_card(exclude: bool, zone: Zone, (opacity, scale): (f32, f32)) -> Stateful<Div> {
    let border = if exclude { zone.rgb() } else { 0xff3232 };
    let body = if exclude {
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(shadow_text(
                26. * scale,
                zone.rgb(),
                FontWeight::BLACK,
                format!("{}으로 이동!", zone.color_name()),
            ))
            .child(shadow_text(
                14. * scale,
                0xf1f5f9,
                FontWeight::BOLD,
                format!("안전 구역: {} ({})", zone.name(), zone.color_name()),
            ))
    } else {
        div()
            .flex()
            .flex_col()
            .items_center()
            .gap_1()
            .child(
                div()
                    .text_size(px(26. * scale))
                    .font_weight(FontWeight::BLACK)
                    .text_color(rgb(0xef4444))
                    .line_through()
                    .child(format!("{} 피하세요!", zone.color_name())),
            )
            .child(shadow_text(
                13. * scale,
                0xf1f5f9,
                FontWeight::BOLD,
                "안전 구역 (아래 3곳 중 하나로 이동):",
            ))
            .child(
                div().flex().gap_2().children(
                    Zone::ALL
                        .into_iter()
                        .filter(|z| *z != zone)
                        .map(|z| zone_badge(z, 30. * scale, false)),
                ),
            )
    };
    div()
        .id("mech-lokagos")
        .px_5()
        .py_3()
        .flex()
        .items_center()
        .gap_4()
        .rounded(px(20.))
        .bg(rgba(0x0a0a14, 0.94))
        .border_2()
        .border_color(rgba(border, 0.75))
        .opacity(opacity)
        .child(zone_badge(zone, 64. * scale, !exclude))
        .child(body)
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
                        .border_1()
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
        if !board.shown.is_empty() {
            // 나타나고 사라지는 동안·남은 초·맥박을 매 프레임 다시 그린다.
            window.request_animation_frame();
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
            div()
                .id("mech-lokagos-flash")
                .absolute()
                .inset_0()
                .border(px(10.))
                .border_color(rgba(border, (0.45 + 0.45 * k) * s.banner(now).0))
                .test_support()
        });
        let cards = board.shown.iter().filter_map(|s| card(s, now));
        let arrow = board.get(AlertKind::Ethos).and_then(|s| match &s.alert {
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
        assert!(has(cx, h, "mech-wave"));

        // 제2사도: 반사가 끝나면 종료 알림음 (반사를 7초 전에 감지한 것으로 둔다)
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
        for id in ["mech-essence", "mech-quest", "mech-pitta"] {
            assert!(has(cx, h, id), "{id}");
        }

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
