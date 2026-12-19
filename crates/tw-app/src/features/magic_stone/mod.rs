//! 마정석 계산기 창 (기존 `magic-stone-calculator.html`, 계산은 [`tw_core::tools::magic_stone`]).
//!
//! 기능 계약
//! - 금화 주머니 직접 입력과 마정석 네 등급의 개수로 총 금화 주머니·최종 시드를 보인다(주머니 하나 50만 시드).
//!   입력값은 저장하지 않는다(기존과 같다).
//! - 어벤던로드 세션: 지금 세션의 마을별 입장 횟수·누 조우·입장료·등급별 순 획득, 총계(누 조우, 등급별 획득·뺏김,
//!   입장료(미귀속 포함), 최종수익)를 기록 엔진 상태로 바로 고쳐 보인다. 마을 기록이 없으면 "세션 데이터 없음"과 함께 총계를 숨긴다.
//!   누 전체 알림은 마지막 공지 뒤 지난 시간을 1초마다 고친다.
//! - "입력란 자동 채우기"는 등급별 (획득−뺏김, 0 미만이면 0)을 칸에 넣는다(0이면 빈 칸).
//! - 머리 줄의 켜기 칸은 어벤던로드 HUD 사용(`abandonedEnabled`)을, 자동 숨김(5·10·15·20분)은 `abandonedAutoHideMinutes`를
//!   지금 프로필 설정으로 저장한다. "즉시 표시"·"즉시 숨김"은 HUD를 바로 보이거나 숨긴다(숨기면 이번 게임 동안 자동으로 다시 보이지 않는다).
//!   "현황 초기화"는 확인을 받은 뒤 세션 통계를 비우고 HUD 상태를 저장한다. 설정 단추는 설정 창을 연다.
//! - "일지에 수익 기록": 총 주머니가 1 이상이면 "💰 마정석 교환: <주머니>개 (<시드>)"와 금액(주머니×50만)을 계산(calc) 기록으로
//!   지금 시각에 저장한다. 프로필 기능을 쓰면 저장할 프로필을 고른다(이름·서버가 정해진 프로필만). 저장되면 "기록 완료!"를 2초 보이고
//!   계산기 효과음(`item_get.wav`)을 울린다. 실패하면 "기록 실패 · 다시 시도"로 바뀌고 입력은 그대로 둔다. 저장 중 다시 누르면 무시한다.
//! - HUD 위치는 왼쪽·아래에서 떨어진 거리로 고치고 바로 옮긴다. 설정 단추는 게임 오버레이 표시 설정으로 간다.

mod view;

#[cfg(test)]
mod tests;

use std::rc::Rc;
use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde_json::{Value, json};
use tw_core::local_time::{LocalOffset, to_local};
use tw_core::tools::magic_stone::{self as core, Totals};
use tw_store::diary::ActivityKind;

use crate::abandoned_control::{self, AbandonedControl};
use crate::feature::{Feature, FeatureId};
use crate::recording::{RecordingModel, now_ms};
use crate::settings_source;

pub const ID: FeatureId = FeatureId("magic-stone-calculator");

/// 자동 숨김 고르기 (분)
pub const AUTO_HIDE_CHOICES: [i64; 4] = [5, 10, 15, 20];
/// 기존 기본값 (`abandonedAutoHideMinutes`)
const AUTO_HIDE_DEFAULT: i64 = 10;
const SAVE_SOUND: &str = "item_get.wav";
const DONE_FOR: Duration = Duration::from_secs(2);

pub struct MagicStoneCalculator;

impl Feature for MagicStoneCalculator {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "마정석 계산기"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(220.), px(110.)),
                size: size(px(400.), px(800.)),
            })),
            titlebar: crate::window_frame::titlebar("마정석 계산기"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| MagicStoneView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 일지 기록 단추 상태
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SaveState {
    Idle,
    Pending,
    Done,
    Failed,
}

struct PcLocal;
impl LocalOffset for PcLocal {
    fn offset_minutes(&self, utc_ms: i64) -> i32 {
        tw_win32::SystemLocalOffset.offset_minutes(utc_ms)
    }
}

pub struct MagicStoneView {
    control: Rc<dyn AbandonedControl>,
    local: Rc<dyn LocalOffset>,
    model: Entity<RecordingModel>,
    /// 직접 입력, 하급, 중급, 상급, 최상급
    pub counts: [Entity<InputState>; 5],
    /// 오버레이 위치 칸 (Left·Bottom). "적용"을 눌러야 저장한다 (기존 `applyArPos`).
    pub pos_left: Entity<InputState>,
    pub pos_bottom: Entity<InputState>,
    pub auto_hide: i64,
    pub confirm_reset: bool,
    /// 직접 고른 일지 저장 프로필 (없으면 지금 프로필)
    pub target_pick: crate::diary_target::Pick,
    pub save_state: SaveState,
    pub message: Option<String>,
    done_task: Option<Task<()>>,
    _observe: Subscription,
    _tick: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl MagicStoneView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`·창의 Esc 처리
        crate::esc_close::bind(window, cx, |v, _, cx| {
            v.confirm_reset.then(|| v.cancel_reset(cx)).is_some()
        });
        Self::with_local(window, cx, Rc::new(PcLocal))
    }

    /// 시간대를 받아 만든다 (테스트).
    pub fn with_local(
        window: &mut Window,
        cx: &mut Context<Self>,
        local: Rc<dyn LocalOffset>,
    ) -> Self {
        // 기존 주머니·마정석 개수 `min=0`, HUD 위치 `min=-3000 max=3000`
        let counts = std::array::from_fn(|_| {
            crate::widgets::number_keys::numeric(
                cx.new(|cx| InputState::new(window, cx).placeholder("0")),
                crate::widgets::number_keys::Range::at_least(0.),
                cx,
            )
        });
        let (left, bottom) =
            crate::settings_share::hud_position(crate::features::abandoned_hud::ID, cx);
        let pos_left = crate::widgets::number_keys::numeric(
            cx.new(|cx| InputState::new(window, cx).default_value(left.to_string())),
            crate::widgets::number_keys::Range::between(-3000., 3000.),
            cx,
        );
        let pos_bottom = crate::widgets::number_keys::numeric(
            cx.new(|cx| InputState::new(window, cx).default_value(bottom.to_string())),
            crate::widgets::number_keys::Range::between(-3000., 3000.),
            cx,
        );
        let mut subscriptions: Vec<Subscription> = counts
            .iter()
            .map(|s| {
                cx.subscribe(s, |this, _, e: &InputEvent, cx| {
                    if matches!(e, InputEvent::Change) {
                        // 기존 `draftScope`(#stone-list): 쓰기 시작한 때의 프로필에 고정한다
                        this.target_pick.hold(crate::diary_target::target(None, cx));
                        cx.notify();
                    }
                })
            })
            .collect();
        subscriptions.push(crate::profile_applied::watch(
            window,
            cx,
            |this, _, _, cx| {
                this.auto_hide = Self::saved_auto_hide(cx);
                cx.notify();
            },
        ));
        let model = RecordingModel::global(cx);
        let observe = cx.observe(&model, |_, _, cx| cx.notify());
        let auto_hide = Self::saved_auto_hide(cx);
        Self {
            control: abandoned_control::control(cx),
            local,
            model,
            counts,
            pos_left,
            pos_bottom,
            auto_hide,
            confirm_reset: false,
            target_pick: Default::default(),
            save_state: SaveState::Idle,
            message: None,
            done_task: None,
            _observe: observe,
            _tick: crate::features::abandoned_hud::every_second(cx),
            _subscriptions: subscriptions,
        }
    }

    fn saved_auto_hide(cx: &mut App) -> i64 {
        settings_source::source(cx)
            .and_then(|s| s.current(cx).ok().flatten())
            .and_then(|p| {
                p.values
                    .get("abandonedAutoHideMinutes")
                    .and_then(Value::as_i64)
            })
            .unwrap_or(AUTO_HIDE_DEFAULT)
    }

    pub fn state(&self, cx: &App) -> tw_core::trackers::abandoned::AbandonedState {
        self.model.read(cx).field.abandoned.clone()
    }

    pub fn totals(&self, cx: &App) -> Totals {
        let v: Vec<f64> = self
            .counts
            .iter()
            .map(|s| core::count(&s.read(cx).value()))
            .collect();
        Totals::from_counts(v[0], [v[1], v[2], v[3], v[4]])
    }

    /// 프로필 설정 한 값을 저장한다.
    fn save_setting(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        let result = (|| {
            let source = settings_source::source(cx).ok_or("설정 저장소가 준비되지 않았습니다.")?;
            let profile = source
                .current(cx)?
                .ok_or("프로필을 고른 뒤 바꿀 수 있습니다.")?;
            source.save(&profile.id, key, Some(value), cx)
        })();
        self.message = result.err();
        cx.notify();
    }

    /// 위치 칸의 값을 저장한다. 숫자로 읽지 못하면 0 (기존 `parseInt(...) || 0`).
    pub fn apply_position(&mut self, cx: &mut Context<Self>) {
        let left = leading_int(&self.pos_left.read(cx).value());
        let bottom = leading_int(&self.pos_bottom.read(cx).value());
        crate::settings_share::set_hud_position(
            crate::features::abandoned_hud::ID,
            (left, bottom),
            cx,
        );
        cx.notify();
    }

    pub fn toggle_overlay(&mut self, cx: &mut Context<Self>) {
        let next = !self.state(cx).is_enabled;
        self.save_setting("abandonedEnabled", json!(next), cx);
    }

    pub fn set_auto_hide(&mut self, minutes: i64, cx: &mut Context<Self>) {
        self.save_setting("abandonedAutoHideMinutes", json!(minutes), cx);
        if self.message.is_none() {
            self.auto_hide = minutes;
        }
    }

    pub fn force_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        let control = self.control.clone();
        self.message = control.force_visible(visible, cx).err();
        cx.notify();
    }

    pub fn ask_reset(&mut self, cx: &mut Context<Self>) {
        self.confirm_reset = true;
        cx.notify();
    }

    pub fn cancel_reset(&mut self, cx: &mut Context<Self>) {
        self.confirm_reset = false;
        cx.notify();
    }

    pub fn reset(&mut self, cx: &mut Context<Self>) {
        self.confirm_reset = false;
        let control = self.control.clone();
        self.message = control.reset(cx).err();
        cx.notify();
    }

    pub fn fill_from_session(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // 기존 `holdDraft`: 입력 없이 초안을 채워도 지금 대상을 고정한다
        self.target_pick.hold(crate::diary_target::target(None, cx));
        let values = core::fill_from_session(&self.state(cx));
        for (state, value) in self.counts[1..].iter().zip(values) {
            state.update(cx, |s, cx| s.set_value(value, window, cx));
        }
        cx.notify();
    }

    /// 일지 저장 대상 (프로필 기능을 쓰지 않으면 `None`).
    pub fn target(&self, cx: &App) -> Option<String> {
        self.target_pick
            .value(crate::diary_target::target(None, cx))
    }

    pub fn choose_target(&mut self, id: String, cx: &mut Context<Self>) {
        self.target_pick.choose(id);
        cx.notify();
    }

    pub fn save_to_diary(&mut self, cx: &mut Context<Self>) {
        if matches!(self.save_state, SaveState::Pending | SaveState::Done) {
            return;
        }
        let Some((content, amount)) = self.totals(cx).diary_entry() else {
            return;
        };
        self.save_state = SaveState::Pending;
        let result = (|| {
            let source =
                crate::diary_source::source(cx).ok_or("일지 저장소가 준비되지 않았습니다.")?;
            let profile = if source.profiles_enabled() {
                Some(self.target(cx).ok_or("기록할 프로필을 선택하세요.")?)
            } else {
                None
            };
            let at = to_local(self.local.as_ref(), now_ms());
            let id = source.add_activity(
                &at.date_key(),
                &at.time_text(),
                ActivityKind::Calc,
                &content,
                amount,
                profile.as_deref(),
            )?;
            if id <= 0 {
                return Err("일지에 저장하지 못했습니다.".to_string());
            }
            Ok(())
        })();
        match result {
            Ok(()) => {
                self.save_state = SaveState::Done;
                self.target_pick.saved(false);
                self.message = None;
                RecordingModel::global(cx).update(cx, |m, cx| {
                    m.diary_revision += 1;
                    cx.notify();
                });
                crate::alert_sound::play_feedback(
                    SAVE_SOUND,
                    crate::alert_sound::feedback_volume(
                        tw_core::sound_settings::VOLUME_CALCULATORS_KEY,
                        cx,
                    ),
                    cx,
                );
                self.done_task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(DONE_FOR).await;
                    let _ = this.update(cx, |this, cx| {
                        this.save_state = SaveState::Idle;
                        cx.notify();
                    });
                }));
            }
            Err(e) => {
                self.save_state = SaveState::Failed;
                self.message = Some(e);
            }
        }
        cx.notify();
    }

    pub fn open_settings(&self, cx: &mut Context<Self>) {
        crate::features::settings::open_hud_position("display:game-overlay", cx);
    }
}

impl Render for MagicStoneView {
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

impl MagicStoneView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        view::render(self, window, cx)
    }
}

/// 앞쪽 정수만 읽는다 (`parseInt`). 없으면 0.
pub fn leading_int(text: &str) -> i32 {
    let t = text.trim();
    let (sign, digits) = match t.strip_prefix('-') {
        Some(rest) => (-1, rest),
        None => (1, t.strip_prefix('+').unwrap_or(t)),
    };
    let end = digits
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(digits.len());
    digits[..end]
        .parse::<i64>()
        .map(|n| (sign * n).clamp(i32::MIN as i64, i32::MAX as i64) as i32)
        .unwrap_or(0)
}
