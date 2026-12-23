//! 에타 계산기 창 (설계 `docs/talesdb-features.md` 3-5, 계산은 [`tw_core::tools::eta_calc`]). TW-Overlay에는 없다.
//!
//! 기능 계약
//! - 현재·목표 레벨(1~100), 재료를 얻는 곳, 가진 재료를 적으면 필요한 경험치·시드·재료와 걸리는 날을 보인다.
//! - 값을 바꾸면 바로 프로필 도구 저장소([`crate::profile_tools`])의 [`KEY`]에 저장한다. 처음 값과 같으면 지운다.
//!   프로필을 바꾸거나 다른 PC의 값을 받으면 다시 읽는다.
//! - 레벨 칸이 비었거나 범위를 벗어나면 알리고, 그 값은 저장하지 않는다.

mod view;

#[cfg(test)]
mod tests;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use tw_core::tools::eta_calc::{Form, MATERIALS, MAX_LEVEL, MAX_OWNED, Plan, plan};

use crate::feature::{Feature, FeatureId};
use crate::profile_tools;
use crate::recording::RecordingModel;
use crate::widgets::number_keys::{Range, numeric};

pub const ID: FeatureId = FeatureId("eta-calculator");
pub const KEY: &str = "tw-eta-calculator-v1";
const TITLE: &str = "에타 계산기";

pub struct EtaCalculator;

impl Feature for EtaCalculator {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        TITLE
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(180.), px(110.)),
                size: size(px(660.), px(740.)),
            })),
            titlebar: crate::window_frame::titlebar(TITLE),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| EtaCalcView::new(window, cx))
        })?;
        Ok(handle)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Field {
    From,
    To,
    Owned(usize),
}

pub struct EtaCalcView {
    form: Form,
    /// 읽은 프로필
    profile: Option<String>,
    from: Entity<InputState>,
    to: Entity<InputState>,
    /// [`MATERIALS`] 차례
    owned: Vec<Entity<InputState>>,
    message: Option<String>,
    _subscriptions: Vec<Subscription>,
}

/// 레벨 칸의 글 (1~100이 아니면 `None`)
fn level(text: &str) -> Option<u64> {
    text.trim()
        .parse()
        .ok()
        .filter(|n| (1..=MAX_LEVEL).contains(n))
}

impl EtaCalcView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let mut subscriptions = Vec::new();
        let mut input = |field: Field, range: Range, cx: &mut Context<Self>| {
            let state = cx.new(|cx| InputState::new(window, cx).placeholder("0"));
            let state = numeric(state, range, cx);
            subscriptions.push(cx.subscribe(&state, move |this, s, e: &InputEvent, cx| {
                if matches!(e, InputEvent::Change) {
                    let text = s.read(cx).value().to_string();
                    this.edited(field, &text, cx);
                }
            }));
            state
        };
        let levels = Range::between(1., MAX_LEVEL as f64);
        let from = input(Field::From, levels, cx);
        let to = input(Field::To, levels, cx);
        let owned = (0..MATERIALS.len())
            .map(|i| input(Field::Owned(i), Range::between(0., MAX_OWNED as f64), cx))
            .collect();
        let model = RecordingModel::global(cx);
        subscriptions.push(cx.observe_in(&model, window, |this, model, window, cx| {
            if model.read(cx).active != this.profile {
                this.reload(window, cx);
            }
        }));
        subscriptions.push(crate::profile_applied::watch(
            window,
            cx,
            |this, applied, window, cx| {
                if applied.tools_changed {
                    this.reload(window, cx);
                }
            },
        ));
        let mut view = Self {
            form: Form::default(),
            profile: None,
            from,
            to,
            owned,
            message: None,
            _subscriptions: subscriptions,
        };
        view.reload(window, cx);
        view
    }

    fn reload(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.profile = RecordingModel::global(cx).read(cx).active.clone();
        self.form = profile_tools::tools(cx)
            .get(KEY, cx)
            .map(|raw| Form::parse(&raw))
            .unwrap_or_default();
        self.message = None;
        let mut set = |state: &Entity<InputState>, text: String, cx: &mut Context<Self>| {
            state.update(cx, |s, cx| s.set_value(text, window, cx));
        };
        set(&self.from, self.form.from.to_string(), cx);
        set(&self.to, self.form.to.to_string(), cx);
        for (state, n) in self.owned.iter().zip(self.form.owned) {
            let text = if n > 0 { n.to_string() } else { String::new() };
            set(state, text, cx);
        }
        cx.notify();
    }

    fn edited(&mut self, field: Field, text: &str, cx: &mut Context<Self>) {
        match field {
            Field::From => match level(text) {
                Some(n) => self.form.from = n,
                None => return cx.notify(),
            },
            Field::To => match level(text) {
                Some(n) => self.form.to = n,
                None => return cx.notify(),
            },
            Field::Owned(i) => {
                self.form.owned[i] = text.trim().parse().unwrap_or(0).min(MAX_OWNED);
            }
        }
        self.save(cx);
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        self.message = profile_tools::tools(cx)
            .apply(&[(KEY.to_string(), self.form.text())], cx)
            .err();
        cx.notify();
    }

    fn set_target(&mut self, to: u64, window: &mut Window, cx: &mut Context<Self>) {
        self.to
            .update(cx, |s, cx| s.set_value(to.to_string(), window, cx));
        self.form.to = to;
        self.save(cx);
    }

    fn toggle_source(&mut self, i: usize, cx: &mut Context<Self>) {
        self.form.sources[i] = !self.form.sources[i];
        self.save(cx);
    }

    /// 지금 적힌 레벨로 낸 계획, 또는 고칠 점
    fn plan(&self, cx: &App) -> Result<Plan, &'static str> {
        let valid = |s: &Entity<InputState>| level(&s.read(cx).value()).is_some();
        if !valid(&self.from) || !valid(&self.to) {
            return Err("레벨은 1부터 100까지 적어 주세요.");
        }
        plan(&self.form).ok_or("목표 레벨을 현재 레벨보다 높게 적어 주세요.")
    }
}

impl Render for EtaCalcView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        crate::widgets::note_focus(window, cx);
        let body = view::render(self, cx).into_any_element();
        div()
            .size_full()
            .relative()
            .child(body)
            .children(crate::resize_grip::tool_grip(window, cx))
    }
}
