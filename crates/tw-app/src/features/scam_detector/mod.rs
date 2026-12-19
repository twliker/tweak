//! 사기꾼 탐지 창 (기존 `scam-detector.html`, 규칙은 [`tw_core::scam`], 감시는 [`crate::scam_board`]).
//!
//! 기능 계약
//! - 탐지 제어: "1:1 대화 실시간 탐지"(`scamDetectorEnabled`)와 "AI 대화 위험도 분석"(`scamLlmDisabled`의 반대) 켜기·끄기(이 PC 설정).
//!   AI가 꺼져 있거나 설치되지 않았으면 "대화 기록·에타 레벨 조회만 동작" 안내 띠를 보인다.
//! - 활성 세션: `N / 5 · 대기 M`, 세션마다 파일 이름·판정·상태(분석 중 / 새 메시지 대기 중 / 신규 N개 · N초 후 분석)·메시지 수,
//!   즉시 분석(▶)·닫기(×), 대화 로그 펼치기(상대의 에타 레벨 배지, 전각 콜론 닉네임은 "사칭주의").
//! - 최근 분석 결과(20개, 지우기), AI 모델(상태, "모델 다운로드"와 진행률, 설치된 llama-server 종류와 그래픽카드별 "교체", 서버 상태·PID·"서버 종료"), 설정(MsgerLog 폴더 입력·선택, 알람 사운드 고르기·미리듣기),
//!   테스트 케이스(개발 빌드에서만, 기존과 같다), 참고용 경고.

mod view;

#[cfg(test)]
mod tests;

use std::collections::HashSet;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::*;
use serde_json::Value;
use tw_core::scam::{ENABLED_KEY, LLM_DISABLED_KEY, MSGER_PATH_KEY, SOUND_KEY};

use crate::device_settings::DeviceSettings;
use crate::feature::{Feature, FeatureId};
use crate::features::word_alarm::{SoundItem, sound_list};
use crate::scam_ai::{self, ScamAi};
use crate::scam_board::{self, ScamBoard};

pub const ID: FeatureId = FeatureId("scam-detector");

pub struct ScamDetector;

impl Feature for ScamDetector {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "사기꾼 탐지"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(360.), px(60.)),
                size: size(px(480.), px(780.)),
            })),
            titlebar: crate::window_frame::titlebar("사기꾼 탐지"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| ScamDetectorView::new(window, cx))
        })?;
        Ok(handle)
    }
}

pub struct ScamDetectorView {
    /// 접어 둔 안내 (권장 사양, 로그 기록 방법)
    folded: HashSet<&'static str>,
    pub folder_input: Entity<InputState>,
    /// 대화 로그를 펼친 세션
    pub expanded: HashSet<String>,
    /// 세션별 판정 글 상자 스크롤 (받는 동안 맨 아래를 따라간다)
    pub stream_scroll: std::cell::RefCell<std::collections::HashMap<String, ScrollHandle>>,
    pub sounds: Vec<SoundItem>,
    /// 교체할 그래픽카드 (`nvidia`·`amd`·`intel`·`none`)
    pub gpu_choice: &'static str,
    pub message: Option<SharedString>,
    /// 테스트 주입 결과 (기존 `#test-result`: 글, 색)
    pub test_result: Option<(SharedString, u32)>,
    pub focus: FocusHandle,
    _subscriptions: Vec<Subscription>,
}

impl ScamDetectorView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let chosen = DeviceSettings::get(cx, MSGER_PATH_KEY)
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        let folder_input = cx.new(|cx| {
            let mut s = InputState::new(window, cx).placeholder("자동 탐색 중...");
            s.set_value(chosen, window, cx);
            s
        });
        let mut subscriptions = vec![cx.subscribe_in(
            &folder_input,
            window,
            |this, state, e: &InputEvent, _, cx| {
                if let InputEvent::Blur | InputEvent::PressEnter { .. } = e {
                    let text = state.read(cx).value().trim().to_string();
                    this.save_folder(text, cx);
                }
            },
        )];
        if let Some(board) = ScamBoard::try_global(cx) {
            subscriptions.push(cx.observe(&board, |_, _, cx| cx.notify()));
        }
        if let Some(ai) = ScamAi::try_global(cx) {
            subscriptions.push(cx.observe(&ai, |_, _, cx| cx.notify()));
        }
        let focus = cx.focus_handle();
        focus.focus(window, cx);
        Self {
            folded: HashSet::new(),
            folder_input,
            expanded: HashSet::new(),
            stream_scroll: Default::default(),
            sounds: sound_list(&DeviceSettings::values(cx)),
            gpu_choice: "nvidia",
            message: None,
            test_result: None,
            focus,
            _subscriptions: subscriptions,
        }
    }

    fn set(&mut self, key: &str, value: Option<Value>, cx: &mut Context<Self>) -> bool {
        let result = DeviceSettings::set(cx, key, value);
        self.message = result.as_ref().err().map(|e| e.clone().into());
        cx.notify();
        result.is_ok()
    }

    pub fn toggle_enabled(&mut self, cx: &mut Context<Self>) {
        let next = !scam_board::enabled(cx);
        if self.set(ENABLED_KEY, Some(Value::Bool(next)), cx) {
            scam_board::tick_at(crate::recording::now_ms(), cx);
        }
    }

    pub fn start_download(&mut self, cx: &mut Context<Self>) {
        scam_ai::start_download(cx);
    }

    pub fn replace_binary(&mut self, cx: &mut Context<Self>) {
        scam_ai::redownload_binary(self.gpu_choice, cx);
    }

    pub fn stop_server(&mut self, cx: &mut Context<Self>) {
        scam_ai::stop_server(cx);
    }

    pub fn toggle_llm(&mut self, cx: &mut Context<Self>) {
        let disabled =
            DeviceSettings::get(cx, LLM_DISABLED_KEY).and_then(|v| v.as_bool()) == Some(true);
        self.set(LLM_DISABLED_KEY, Some(Value::Bool(!disabled)), cx);
    }

    pub fn save_folder(&mut self, text: String, cx: &mut Context<Self>) {
        let current = DeviceSettings::get(cx, MSGER_PATH_KEY)
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_default();
        if text == current {
            return;
        }
        let value = (!text.is_empty()).then(|| Value::from(text));
        if self.set(MSGER_PATH_KEY, value, cx) {
            scam_board::folder_changed(cx);
        }
    }

    pub fn pick_folder(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("테일즈위버 MsgerLog 폴더 선택".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(p) = paths.first()
            {
                let path = p.to_string_lossy().into_owned();
                let _ = this.update_in(cx, |this, window, cx| this.folder_chosen(path, window, cx));
            }
        })
        .detach();
    }

    pub fn folder_chosen(&mut self, path: String, window: &mut Window, cx: &mut Context<Self>) {
        self.folder_input
            .update(cx, |s, cx| s.set_value(path.clone(), window, cx));
        self.save_folder(path, cx);
    }

    pub fn toggle_session(&mut self, path: &str, cx: &mut Context<Self>) {
        if !self.expanded.remove(path) {
            self.expanded.insert(path.to_string());
        }
        cx.notify();
    }

    pub fn analyze_now(&mut self, path: &str, cx: &mut Context<Self>) {
        scam_board::analyze(path, false, crate::recording::now_ms(), cx);
    }

    pub fn close_session(&mut self, path: &str, cx: &mut Context<Self>) {
        self.expanded.remove(path);
        scam_board::close_session(path, crate::recording::now_ms(), cx);
    }

    pub fn clear_results(&mut self, cx: &mut Context<Self>) {
        scam_board::clear_results(cx);
    }

    pub fn choose_sound(&mut self, file: String, cx: &mut Context<Self>) {
        self.set(SOUND_KEY, Some(Value::from(file)), cx);
    }

    pub fn preview_sound(&mut self, cx: &mut Context<Self>) {
        let sound = scam_board::alert_sound(cx);
        crate::alert_sound::play_feedback(&sound, tw_core::scam::ALERT_VOLUME, cx);
    }

    pub fn toggle_fold(&mut self, id: &'static str, cx: &mut Context<Self>) {
        if !self.folded.remove(id) {
            self.folded.insert(id);
        }
        cx.notify();
    }

    /// 기존 `injectTest`: 결과를 테스트 칸 아래에 초록·빨강 글로 남긴다.
    pub fn inject_test(&mut self, scenario: &str, cx: &mut Context<Self>) {
        let label = test_label(scenario);
        self.test_result = Some(
            match scam_board::inject_test(scenario, crate::recording::now_ms(), cx) {
                Ok(()) => (
                    format!("✅ [{label}] 주입 완료. 세션 목록에서 AI 추론을 확인하세요.").into(),
                    0x4ade80,
                ),
                Err(e) => (format!("❌ 실패: {e}").into(), 0xf87171),
            },
        );
        cx.notify();
    }
}

/// 기존 `injectTest`의 `labels`
pub fn test_label(scenario: &str) -> &'static str {
    match scenario {
        "scam_keyword" => "가중치/별전 사기",
        "scam_duo" => "2인 1조 사칭",
        "scam_seed" => "추가 시드 유도",
        "scam_impersonation" => "특수문자 사칭",
        "suspicious" => "의심 행동",
        _ => "정상 거래",
    }
}

impl Render for ScamDetectorView {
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

impl ScamDetectorView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
