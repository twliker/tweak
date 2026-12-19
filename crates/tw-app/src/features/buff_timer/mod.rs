//! 버프 타이머 창 (기존 `buff-timer.html`).
//!
//! 기능 계약
//! - 왼쪽: 감지할 버프 13종을 하나씩 켜고 끈다. 끈 버프는 흐리게 보인다.
//! - 가운데: 경고 시점(5초 초과, 1199초 이하, 5초 전은 고정), 알림음·음량, 깜빡임·가운데 큰 알림,
//!   게임 위 HUD 표시와 위치. 위쪽 "전체 사용"은 버프 타이머 전체를 켜고 끈다.
//! - 오른쪽: 지금 활성인 버프를 그림·이름·남은 시간(`N시간 M분`·`M분 S초`·`S초`)으로 보이고, 하나씩 지우거나 모두 지운다.
//! - "테스트 (미리보기)"는 감지 버프를 모두 적은 시간만큼 켜 본다. 켜 본 버프는 저장하지 않고 창을 닫으면 지운다.
//! - 고치는 즉시 저장한다. "저장"은 적어 두고 더하지 않은 경고 시점까지 저장한다.

mod view;

#[cfg(test)]
mod tests;

use gpui_kit::component::input::InputState;
use gpui_kit::*;
use serde_json::{Value, json};
use tw_core::buff_display::TRACKED;

use super::field_rows::{FeatureFields, FieldHost};
use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::highlight::Flash;
use crate::recording::{self, BuffCommand, RecordingModel};

pub const ID: FeatureId = FeatureId("buff-timer");
const BUFFS_KEY: &str = "buffTimerBuffs";
const WARN_KEY: &str = "buffTimerWarnSeconds";
/// 언제나 경고하는 시점 (초)
const FIXED_WARN: i64 = 5;
const MAX_TEST: i64 = 3_600;

pub struct BuffTimer;

impl Feature for BuffTimer {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "버프 타이머"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(220.), px(80.)),
                size: size(px(900.), px(850.)),
            })),
            titlebar: crate::window_frame::titlebar("버프 타이머"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| BuffTimerView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct BuffTimerView {
    model: Entity<RecordingModel>,
    fields: FeatureFields,
    /// 경고 시점을 더하는 칸을 폈는가
    adding: bool,
    warn_input: Entity<InputState>,
    test_input: Entity<InputState>,
    notice: Option<SharedString>,
    flash: Flash,
    scroll: ScrollHandle,
    log_ok: bool,
    _subscriptions: Vec<Subscription>,
}

impl FieldHost for BuffTimerView {
    fn fields(&mut self) -> &mut FeatureFields {
        &mut self.fields
    }
}

impl BuffTimerView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose` (초점이 없어도 닫는다)
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let model = RecordingModel::global(cx);
        let subscriptions = vec![
            cx.observe(&model, |this: &mut Self, model, cx| {
                if model.read(cx).active.as_deref() != this.fields.profile_id() {
                    this.fields.reload(cx);
                }
                cx.notify();
            }),
            cx.observe_global::<DeviceSettings>(|_, cx| cx.notify()),
            crate::profile_applied::watch(window, cx, |this: &mut Self, _, _, cx| {
                this.fields.reload(cx);
                cx.notify();
            }),
            cx.on_release(|_, cx| {
                let _ = recording::buff_command(BuffCommand::ClearTest, cx);
            }),
        ];
        Self {
            model,
            fields: FeatureFields::new(cx),
            adding: false,
            // 기존 `min=1 max=1199`·`min=1 max=3600` 숫자 칸
            warn_input: crate::widgets::number_keys::numeric(
                cx.new(|cx| InputState::new(window, cx).placeholder("초")),
                crate::widgets::number_keys::Range::between(1., 1199.),
                cx,
            ),
            test_input: crate::widgets::number_keys::numeric(
                cx.new(|cx| InputState::new(window, cx).default_value("1200")),
                crate::widgets::number_keys::Range::between(1., 3600.),
                cx,
            ),
            notice: None,
            flash: Flash::default(),
            scroll: ScrollHandle::new(),
            log_ok: crate::chat_log_status::is_ok(cx),
            _subscriptions: subscriptions,
        }
    }

    fn run(&mut self, command: BuffCommand, cx: &mut Context<Self>) {
        self.fields.message = recording::buff_command(command, cx).err().map(Into::into);
        self.notice = None;
        cx.notify();
    }

    /// 청각 알림 칸으로 옮겨 깜빡인다 (기존 `highlight-alarm-settings`).
    pub fn highlight(&mut self, cx: &mut Context<Self>) {
        self.scroll.scroll_to_item(1);
        self.flash.start();
        cx.notify();
    }

    fn buff_on(&self, id: &str) -> bool {
        self.fields
            .raw(BUFFS_KEY)
            .and_then(|m| m.get(id))
            .and_then(Value::as_bool)
            != Some(false)
    }

    fn toggle_buff(&mut self, id: &str, cx: &mut Context<Self>) {
        let next = !self.buff_on(id);
        let mut map = self
            .fields
            .raw(BUFFS_KEY)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        map.insert(id.into(), Value::Bool(next));
        self.fields.set(BUFFS_KEY, Value::Object(map), cx);
        cx.notify();
    }

    /// 사용자 경고 시점 (긴 것부터)
    fn warns(&self) -> Vec<i64> {
        let mut list: Vec<i64> = match self.fields.raw(WARN_KEY).and_then(Value::as_array) {
            Some(l) => l.iter().filter_map(Value::as_i64).collect(),
            None => vec![60],
        };
        list.retain(|s| *s > FIXED_WARN);
        list.sort_unstable_by(|a, b| b.cmp(a));
        list
    }

    fn remove_warn(&mut self, sec: i64, cx: &mut Context<Self>) {
        let list: Vec<i64> = self.warns().into_iter().filter(|s| *s != sec).collect();
        self.fields.set(WARN_KEY, json!(list), cx);
        cx.notify();
    }

    fn set_adding(&mut self, adding: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.adding = adding;
        self.fields.message = None;
        self.warn_input.update(cx, |s, cx| {
            s.set_value("", window, cx);
            if adding {
                s.focus(window, cx);
            }
        });
        cx.notify();
    }

    /// 적은 경고 시점 (5초보다 큰 정수만)
    fn typed_warn(&self, cx: &App) -> Option<i64> {
        let text = self.warn_input.read(cx).value().trim().to_string();
        text.parse::<i64>().ok().filter(|s| *s > FIXED_WARN)
    }

    /// "추가" (기존 `confirm-add-warn`): 맞는 값이면 더하고, 아니면 말없이 칸을 닫는다.
    pub(super) fn confirm_warn(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.typed_warn(cx).is_some() {
            self.add_warn(window, cx);
        } else {
            self.set_adding(false, window, cx);
        }
    }

    /// 적은 경고 시점을 더한다. 잘못 적었으면 칸을 그대로 두고 알린다 (기존 `saveBuffPage`).
    fn add_warn(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(sec) = self.typed_warn(cx) else {
            self.fields.message = Some("경고 시점은 5초보다 큰 정수로 입력해 주세요.".into());
            cx.notify();
            return false;
        };
        let mut list = self.warns();
        if !list.contains(&sec) {
            list.push(sec);
            if !self.fields.set(WARN_KEY, json!(list), cx) {
                cx.notify();
                return false;
            }
        }
        self.set_adding(false, window, cx);
        true
    }

    fn save(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.notice = None;
        let pending = self.adding && !self.warn_input.read(cx).value().trim().is_empty();
        if !pending || self.add_warn(window, cx) {
            self.fields.message = None;
            self.notice = Some("저장했습니다.".into());
        }
        cx.notify();
    }

    fn test(&mut self, cx: &mut Context<Self>) {
        let sec = self.test_input.read(cx).value().trim().parse::<i64>();
        let sec = sec.unwrap_or(1_200).clamp(1, MAX_TEST);
        self.run(BuffCommand::Test(sec * 1_000), cx);
    }
}

/// 감지 버프의 그림 경로
fn tracked_image(file: &str) -> String {
    format!("assets/img/buffs/{file}.png")
}

fn warn_label(sec: i64) -> String {
    if sec >= 60 {
        format!("{}분 전", sec / 60)
    } else {
        format!("{sec}초 전")
    }
}

impl Render for BuffTimerView {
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

impl BuffTimerView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
