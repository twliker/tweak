//! 재분배 시뮬레이터 창 (설계 `docs/talesdb-features.md` 3-7, 계산은 [`tw_core::tools::redistribution`]). TW-Overlay에는 없다.
//!
//! 기능 계약
//! - 캐릭터와 타입을 고르고, 계열을 골라 레벨을 올리고, 받은 포인트로 스탯을 올려 본다.
//!   스탯마다 지금 비용과 비용이 오르는 값을 보인다.
//! - 되돌리기는 마지막 일부터 하나씩(캐릭터를 바꾸거나 처음부터 다시 한 것도) 되돌린다. 과정은 글로 복사할 수 있다.
//! - 한 일과 고른 값은 바로 프로필 도구 저장소([`crate::profile_tools`])의 [`KEY`]에 저장하고, 다시 열면 이어 한다.
//!   프로필을 바꾸거나 다른 PC의 값을 받으면 다시 읽는다.

mod view;

#[cfg(test)]
mod tests;

use gpui_kit::component::input::InputState;
use gpui_kit::*;
use serde_json::{Value, json};
use tw_core::tools::redistribution::{MAX_LEVEL, PERCENTS, Run, State};

use crate::feature::{Feature, FeatureId};
use crate::profile_tools;
use crate::recording::RecordingModel;
use crate::widgets::number_keys::{Range, numeric};

pub const ID: FeatureId = FeatureId("redistribution");
pub const KEY: &str = "tw-redistribution-v1";
const TITLE: &str = "재분배 시뮬레이터";
/// 되돌릴 수 있는 횟수
const MAX_HISTORY: usize = 200;

pub struct Redistribution;

impl Feature for Redistribution {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        TITLE
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(180.), px(100.)),
                size: size(px(900.), px(720.)),
            })),
            titlebar: crate::window_frame::titlebar(TITLE),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| RedistributionView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct RedistributionView {
    run: Run,
    /// `run`을 돌린 결과와 한 일 (그릴 때마다 다시 돌리지 않는다)
    state: State,
    lines: Vec<SharedString>,
    history: Vec<Run>,
    percent: u32,
    random: bool,
    /// 레벨을 올릴 계열
    series: usize,
    level: Entity<InputState>,
    profile: Option<String>,
    copied: bool,
    message: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl RedistributionView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        let level = cx.new(|cx| InputState::new(window, cx).placeholder("310"));
        let level = numeric(level, Range::between(2., MAX_LEVEL as f64), cx);
        let model = RecordingModel::global(cx);
        let subscriptions = vec![
            cx.observe(&model, |this, model, cx| {
                if model.read(cx).active != this.profile {
                    this.reload(cx);
                }
            }),
            crate::profile_applied::watch(window, cx, |this, applied, _, cx| {
                if applied.tools_changed {
                    this.reload(cx);
                }
            }),
        ];
        let run = Run::default();
        let mut view = Self {
            state: run.state(),
            run,
            lines: Vec::new(),
            history: Vec::new(),
            percent: PERCENTS[0].0,
            random: false,
            series: 0,
            level,
            profile: None,
            copied: false,
            message: None,
            _subscriptions: subscriptions,
        };
        view.reload(cx);
        view
    }

    fn reload(&mut self, cx: &mut Context<Self>) {
        self.profile = RecordingModel::global(cx).read(cx).active.clone();
        let saved: Value = profile_tools::tools(cx)
            .get(KEY, cx)
            .and_then(|raw| serde_json::from_str(&raw).ok())
            .unwrap_or_default();
        self.run = Run::parse(&saved["run"]).unwrap_or_default();
        self.percent = PERCENTS
            .iter()
            .map(|(p, _)| *p)
            .find(|p| saved["percent"] == *p)
            .unwrap_or(PERCENTS[0].0);
        self.random = saved["random"] == true;
        self.series = self
            .run
            .character()
            .series
            .iter()
            .position(|s| saved["series"] == s.name)
            .unwrap_or(0);
        self.history.clear();
        self.message = None;
        self.refresh();
        cx.notify();
    }

    fn refresh(&mut self) {
        self.state = self.run.state();
        self.lines = self.run.lines().into_iter().map(Into::into).collect();
        self.copied = false;
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        let value = json!({
            "run": self.run.value(),
            "percent": self.percent,
            "random": self.random,
            "series": self.run.character().series[self.series].name,
        });
        self.message = profile_tools::tools(cx)
            .apply(&[(KEY.to_string(), Some(value.to_string()))], cx)
            .err();
        cx.notify();
    }

    /// `before`를 되돌릴 자리로 남기고 바뀐 것을 저장한다.
    fn commit(&mut self, before: Run, cx: &mut Context<Self>) {
        if before == self.run {
            return;
        }
        self.history.push(before);
        if self.history.len() > MAX_HISTORY {
            self.history.remove(0);
        }
        self.refresh();
        self.save(cx);
    }

    /// 다른 캐릭터·타입으로 처음부터 시작한다.
    fn start(&mut self, character: usize, kind: usize, cx: &mut Context<Self>) {
        if character != self.run.character {
            self.series = 0;
        }
        let new = Run {
            character,
            kind,
            steps: Vec::new(),
        };
        let before = std::mem::replace(&mut self.run, new);
        self.commit(before, cx);
    }

    fn restart(&mut self, cx: &mut Context<Self>) {
        self.start(self.run.character, self.run.kind, cx);
    }

    fn undo(&mut self, cx: &mut Context<Self>) {
        match self.history.pop() {
            Some(run) => {
                if run.character != self.run.character {
                    self.series = 0;
                }
                self.run = run;
            }
            // 창을 다시 연 뒤에는 저장된 일을 뒤에서부터 지운다
            None if self.run.steps.pop().is_none() => return,
            None => {}
        }
        self.refresh();
        self.save(cx);
    }

    fn can_undo(&self) -> bool {
        !self.history.is_empty() || !self.run.steps.is_empty()
    }

    fn set_percent(&mut self, percent: u32, cx: &mut Context<Self>) {
        self.percent = percent;
        self.save(cx);
    }

    fn set_random(&mut self, random: bool, cx: &mut Context<Self>) {
        self.random = random;
        self.save(cx);
    }

    fn set_series(&mut self, series: usize, cx: &mut Context<Self>) {
        self.series = series;
        self.save(cx);
    }

    fn level_up(&mut self, count: u32, cx: &mut Context<Self>) {
        let before = self.run.clone();
        let percent = self.percent;
        let mut roll = || getrandom::u32().unwrap_or(0) % 100 < percent;
        let roll = self.random.then_some(&mut roll as &mut dyn FnMut() -> bool);
        self.run.level_up(self.series, percent, count, roll);
        self.commit(before, cx);
    }

    /// 적은 레벨까지 올린다. 비었으면 310까지.
    fn level_to(&mut self, cx: &mut Context<Self>) {
        let text = self.level.read(cx).value().trim().to_string();
        let target = if text.is_empty() {
            Some(MAX_LEVEL)
        } else {
            text.parse().ok().filter(|n| *n <= MAX_LEVEL)
        };
        match target {
            Some(n) if n > self.state.level => self.level_up(n - self.state.level, cx),
            _ => {
                self.message = Some(format!(
                    "레벨은 지금({})보다 높게, {MAX_LEVEL}까지 적어 주세요.",
                    self.state.level
                ));
                cx.notify();
            }
        }
    }

    fn buy(&mut self, stat: usize, count: u32, cx: &mut Context<Self>) {
        let before = self.run.clone();
        self.run.buy(stat, count);
        self.commit(before, cx);
    }

    fn copy(&mut self, cx: &mut Context<Self>) {
        let mut text = format!("{} {}", self.run.character().name, self.run.kind().name);
        for line in &self.lines {
            text.push('\n');
            text.push_str(line);
        }
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        self.copied = true;
        cx.notify();
    }
}

impl Render for RedistributionView {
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
