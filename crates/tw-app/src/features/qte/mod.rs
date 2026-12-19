//! QTE 챌린지 창 (기존 `qte-challenge.html`, 규칙은 [`tw_core::tools::qte`], 기록은 [`tw_store::qte_storage`]).
//!
//! 기능 계약
//! - 모드 두 가지: 실전 연습(목숨 없음, 회전 속도 느림 1.7초·실전 1.2초·빠름 0.9초)과 챌린지(목숨 3개, 10라운드마다
//!   빨라지고 좁아짐, 피버 게이지가 차면 5라운드 동안 점수 2배). 모드를 바꾸면 진행을 멈추고 최근 판정을 비운다.
//! - 시작하면 0.65초 뒤 첫 라운드. 라운드마다 파란색(성공)·노란색(대성공) 구간의 위치와 폭이 무작위로 바뀐다.
//!   바늘이 12시부터 한 바퀴 도는 동안 판을 좌클릭하면 판정하고, 한 바퀴가 끝나면 실패. 판정 0.72초 뒤 준비, 0.52초 뒤 다음 라운드.
//!   챌린지에서 마지막 목숨을 잃으면 1.05초 뒤 결과(점수·스테이지·최대 콤보·누적 성공률).
//! - 판정 글: 대성공·성공은 구간 가운데보다 몇 ms 빠르고 늦었는지와 얻은 점수, 실패는 이유. 최근 판정 10개.
//! - 개인 기록(최고 점수·최대 콤보·최고 스테이지·대성공률)과 도전과제 4개는 챌린지에서만 쌓이고 도구 저장소에 바로 저장한다
//!   (기존 localStorage 값을 가져오면 그대로 이어진다). 효과음 켜기·끄기도 기록에 함께 저장한다.
//! - 효과음은 기존 Web Audio 음을 같은 높이·길이로 만든 WAV(`assets/sound/qte_*.wav`)를 울린다. 전체 음소거면 울리지 않는다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui_kit::*;
use tw_core::tools::qte::{Game, Hit, Mode, Phase, STORAGE_KEY, Schedule, Sound};
use tw_core::tools::siena::{Lcg, Random};

use crate::feature::{Feature, FeatureId};
use crate::tool_store::{self, ToolStore};

pub const ID: FeatureId = FeatureId("qte-challenge");

/// 효과음 크기 (파일에 기존 음 크기를 그대로 담았다)
const SOUND_VOLUME: u8 = 100;
/// 바늘을 다시 그리는 간격
const FRAME: Duration = Duration::from_millis(16);

pub struct QteChallenge;

impl Feature for QteChallenge {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "QTE 챌린지"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(180.), px(80.)),
                size: size(px(980.), px(780.)),
            })),
            titlebar: crate::window_frame::titlebar("QTE 챌린지"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| QteView::new(window, cx))
        })?;
        Ok(handle)
    }
}

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
}

fn sound_file(s: Sound) -> &'static str {
    match s {
        Sound::Hit(Hit::Great) => "qte_great.wav",
        Sound::Hit(Hit::Success) => "qte_success.wav",
        Sound::Hit(Hit::Fail) => "qte_fail.wav",
        Sound::On => "qte_on.wav",
    }
}

pub struct QteView {
    store: Rc<dyn ToolStore>,
    pub game: Game,
    pub rng: Lcg,
    /// 지금 라운드를 시작한 때
    started: Option<Instant>,
    schedule_task: Option<Task<()>>,
    frame_task: Option<Task<()>>,
    /// 마지막으로 낸 효과음 (테스트)
    pub last_sound: Option<Sound>,
    /// 기록을 저장하지 못했을 때
    pub message: Option<String>,
    /// 마우스 그림의 왼쪽 단추를 누른 때 (기존 `.pressed`, 0.12초 동안 눌린 모양)
    pub pressed_at: Option<Instant>,
    /// 판정 글자를 한 번이라도 띄웠는지. 기존 첫 화면의 `round-overlay ready`는 `show`가 없어
    /// 시작·중지·모드 바꾸기 전까지 보이지 않는다.
    pub overlay_shown: bool,
}

impl QteView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`·창의 Esc 처리
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let store = tool_store::store(cx);
        let records = tw_store::qte_storage::load(store.get(STORAGE_KEY).as_deref());
        Self {
            store,
            game: Game::new(records),
            rng: Lcg(seed()),
            started: None,
            overlay_shown: false,
            schedule_task: None,
            frame_task: None,
            last_sound: None,
            message: None,
            pressed_at: None,
        }
    }

    fn now(cx: &App) -> Instant {
        cx.background_executor().now()
    }

    /// 지금 라운드 시작부터 지난 ms
    pub fn elapsed_ms(&self, cx: &App) -> f64 {
        self.started
            .map(|s| Self::now(cx).saturating_duration_since(s).as_secs_f64() * 1000.0)
            .unwrap_or(0.0)
    }

    pub fn needle(&self, cx: &App) -> f64 {
        self.game.needle_at(self.elapsed_ms(cx))
    }

    fn apply_effects(&mut self, cx: &mut Context<Self>) {
        let fx = self.game.take_effects();
        if fx.save {
            let json = self.game.records.to_json();
            self.message = self
                .store
                .apply(&[(STORAGE_KEY.to_string(), Some(json))])
                .err()
                .map(|_| "기록을 저장하지 못했습니다. 게임은 계속할 수 있습니다.".to_string());
        }
        for s in fx.sounds {
            self.last_sound = Some(s);
            crate::alert_sound::play_feedback(sound_file(s), SOUND_VOLUME, cx);
        }
        cx.notify();
    }

    fn cancel(&mut self) {
        self.schedule_task = None;
        self.frame_task = None;
        self.started = None;
    }

    /// 예약된 다음 단계를 건다.
    fn schedule(&mut self, s: Schedule, cx: &mut Context<Self>) {
        let (ms, step): (f64, fn(&mut QteView, &mut Context<QteView>)) = match s {
            Schedule::None => return,
            Schedule::Begin(ms) => (ms, |this, cx| this.begin(cx)),
            Schedule::Prepare(ms) => (ms, |this, cx| {
                let next = this.game.prepare();
                this.apply_effects(cx);
                this.schedule(next, cx);
            }),
            Schedule::End(ms) => (ms, |this, cx| {
                this.game.end_challenge();
                this.apply_effects(cx);
            }),
        };
        let delay = Duration::from_secs_f64(ms / 1000.0);
        self.schedule_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            this.update(cx, |this, cx| {
                this.schedule_task = None;
                step(this, cx);
            })
            .ok();
        }));
    }

    fn begin(&mut self, cx: &mut Context<Self>) {
        let rnd = [
            self.rng.next_f64(),
            self.rng.next_f64(),
            self.rng.next_f64(),
        ];
        self.game.begin(rnd);
        self.apply_effects(cx);
        if self.game.phase != Phase::Active {
            return;
        }
        self.started = Some(Self::now(cx));
        let duration = self.game.round.map(|r| r.duration_ms).unwrap_or(0.0);
        self.frame_task = Some(cx.spawn(async move |this, cx| {
            loop {
                let remaining = this
                    .update(cx, |this, cx| duration - this.elapsed_ms(cx))
                    .unwrap_or(0.0);
                let wait = if remaining <= 0.0 {
                    Duration::ZERO
                } else {
                    FRAME.min(Duration::from_secs_f64(remaining / 1000.0))
                };
                cx.background_executor().timer(wait).await;
                let more = this
                    .update(cx, |this, cx| {
                        if this.game.phase != Phase::Active {
                            return false;
                        }
                        if this.elapsed_ms(cx) >= duration {
                            this.frame_task = None;
                            let next = this.game.timeout();
                            this.apply_effects(cx);
                            this.schedule(next, cx);
                            return false;
                        }
                        cx.notify();
                        true
                    })
                    .unwrap_or(false);
                if !more {
                    break;
                }
            }
        }));
    }

    /// 판 좌클릭
    pub fn press(&mut self, cx: &mut Context<Self>) {
        if self.game.phase != Phase::Active {
            return;
        }
        self.pressed_at = Some(Instant::now());
        let next = self.game.press(self.elapsed_ms(cx));
        if next != Schedule::None {
            self.frame_task = None;
            self.apply_effects(cx);
            self.schedule(next, cx);
        }
    }

    pub fn start(&mut self, cx: &mut Context<Self>) {
        self.cancel();
        self.overlay_shown = true;
        let next = self.game.start();
        self.apply_effects(cx);
        self.schedule(next, cx);
    }

    pub fn stop(&mut self, cx: &mut Context<Self>) {
        self.cancel();
        self.overlay_shown = true;
        self.game.stop(true);
        self.apply_effects(cx);
    }

    pub fn switch_mode(&mut self, m: Mode, cx: &mut Context<Self>) {
        if self.game.mode != m {
            self.cancel();
            self.overlay_shown = true;
        }
        self.game.switch_mode(m);
        self.apply_effects(cx);
    }

    pub fn set_speed(&mut self, ms: f64, cx: &mut Context<Self>) {
        self.game.set_practice_speed(ms);
        cx.notify();
    }

    pub fn toggle_sound(&mut self, cx: &mut Context<Self>) {
        self.game.toggle_sound();
        self.apply_effects(cx);
    }
}

impl Render for QteView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        // 기존 `installManagedWindowResizeHandle`: 모든 도구 창의 오른쪽 아래 손잡이
        let body = self.render_body(window, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}

impl QteView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
