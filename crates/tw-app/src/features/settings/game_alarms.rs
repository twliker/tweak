//! 환경 설정 › 알림 › 게임 진행 (기존 `#sub-tab-gimmick`·`#challenge-tracker-card`).
//!
//! - "보급품 발판 안내": 켜기와 발판 순서 예시.
//! - "인게임 기믹 및 시스템 알림": 보스 기믹·콘텐츠 알림·기타 게임 진행 알림 묶음을 접고 펼친다. 항목은 기존 순서다.
//! - "도전과제 완료 알림 설정": 완료 알림 자리(게임 창 왼쪽 아래 기준 Left·Bottom)와 "위치 즉시 확인"(대장간 시험 표시),
//!   채팅 인식 문구 가이드(복사 단추).

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_kit::*;
use tw_core::RelativePosition;
use tw_core::today_display::POSITION_LIMIT;
use tw_core::trackers::xp_session::QuestType;

use crate::app_settings::AppSettings;
use crate::features::quest_hud::{DEFAULT_POSITION, HEIGHT, ID};
use crate::recording::{QuestView, RecordingModel};
use crate::theme::{alpha, tw};
use crate::widgets::{button, heading, icon, note};

pub const SUPPLY_SECTION: &str = "보급품 발판 안내";
pub const GIMMICK_SECTION: &str = "인게임 기믹 및 시스템 알림";
pub const QUEST_SECTION: &str = "도전과제 완료 알림 설정";

/// 기믹 카드의 묶음: 이름, 설명, 항목 키 (기존 순서)
pub const GROUPS: [(&str, &str, &[&str]); 3] = [
    (
        "보스 기믹",
        "",
        &[
            "ethosAlertEnabled",
            "ethosAlertSound",
            "ethosAlertVolume",
            "ethosAlertColor",
            "ethosAlertSize",
            "ethosAlertRadius",
            "ethosAlertShowText",
            "abyssApostleAlertEnabled",
            "abyssApostleStartSound",
            "abyssApostleEndSound",
            "abyssApostleVolume",
            "lokagosAlertEnabled",
            "lokagosAlertSound",
            "lokagosAlertVolume",
            "architectLaserAlertEnabled",
            "architectLaserAlertSound",
            "architectLaserAlertVolume",
            "architectMoveAlertEnabled",
            "architectMoveAlertSound",
            "architectMoveAlertVolume",
            "goetiaAlertEnabled",
            "goetiaAlertSound",
            "goetiaAlertVolume",
        ],
    ),
    (
        "콘텐츠 알림",
        "",
        &[
            "waveMonsterWarningEnabled",
            "waveMonsterWarningSound",
            "waveMonsterWarningVolume",
            "questCompleteAlertEnabled",
            "questCompleteAlertSound",
            "questCompleteAlertVolume",
            "abyssTreasureAlertEnabled",
            "abyssTreasureAlertSound",
            "abyssTreasureAlertVolume",
            "specialMonsterAlertEnabled",
            "specialMonsterAlertSound",
            "specialMonsterAlertVolume",
            "golgothaAlertEnabled",
            "golgothaAlertSound",
            "golgothaAlertVolume",
            "abandonedAlertEnabled",
            "abandonedAlertSound",
            "abandonedAlertVolume",
        ],
    ),
    (
        "기타 게임 진행 알림",
        "별도 알림음 없이 게임 화면에 표시되는 진행·완료 카드를 관리합니다.",
        &[
            "pittaHillAlertEnabled",
            "numberGuessHelperEnabled",
            "dungeonTimerEnabled",
        ],
    ),
];

/// 도전과제 채팅 인식 문구와 목표 (기존 가이드)
pub const QUEST_PHRASES: [(&str, &str); 3] = [
    ("[twOverlay] 대장간 도전과제 시작", "1500마리"),
    ("[twOverlay] 골고다 도전과제 시작", "1000마리"),
    ("[twOverlay] 공허 도전과제 시작", "800마리"),
];

/// 지금 완료 알림 자리 (Left, Bottom)
fn position(cx: &App) -> [i32; 2] {
    let p = AppSettings::try_get(cx)
        .and_then(|s| s.positions.get(ID.0).copied())
        .unwrap_or(DEFAULT_POSITION);
    [p.offset_x, -p.offset_y - HEIGHT as i32]
}

pub struct QuestPositionEditor {
    pub inputs: [Entity<InputState>; 2],
    /// "위치 즉시 확인"을 눌렀다 (단추가 "반영 완료"로 바뀐다)
    pub applied: bool,
    _subscriptions: Vec<Subscription>,
}

type Cx<'a> = Context<'a, QuestPositionEditor>;

impl QuestPositionEditor {
    pub fn new(window: &mut Window, cx: &mut Cx) -> Self {
        let now = position(cx);
        // 기존 `#forge-hud-pos-left·bottom min=-2000 max=2000 step=5`
        let inputs = now.map(|v| {
            let state = cx.new(|cx| {
                let mut s = InputState::new(window, cx);
                s.set_value(v.to_string(), window, cx);
                s
            });
            crate::widgets::number_keys::numeric(
                state,
                crate::widgets::number_keys::Range::new(Some(-2000.), Some(2000.), 5.),
                cx,
            )
        });
        let mut subscriptions = Vec::new();
        if cx.has_global::<AppSettings>() {
            subscriptions.push(cx.observe_global_in::<AppSettings>(window, Self::show_position));
        }
        for input in &inputs {
            subscriptions.push(
                cx.subscribe_in(input, window, |this, _, e, window, cx| match e {
                    InputEvent::Change => this.typed(cx),
                    InputEvent::Blur => this.show_position(window, cx),
                    _ => {}
                }),
            );
        }
        Self {
            inputs,
            applied: false,
            _subscriptions: subscriptions,
        }
    }

    fn show_position(&mut self, window: &mut Window, cx: &mut Cx) {
        for (input, v) in self.inputs.iter().zip(position(cx)) {
            let focused = input.focus_handle(cx).is_focused(window);
            if !focused && input.read(cx).value() != v.to_string().as_str() {
                input.update(cx, |s, cx| s.set_value(v.to_string(), window, cx));
            }
        }
    }

    fn typed(&mut self, cx: &mut Cx) {
        let mut next = position(cx);
        for (input, v) in self.inputs.iter().zip(&mut next) {
            if let Ok(n) = input.read(cx).value().trim().parse::<i32>() {
                *v = n.clamp(-POSITION_LIMIT, POSITION_LIMIT);
            }
        }
        if next != position(cx) {
            self.move_to(next, cx);
        }
    }

    /// 완료 알림 자리를 옮긴다.
    pub fn move_to(&mut self, [left, bottom]: [i32; 2], cx: &mut Cx) {
        if !cx.has_global::<AppSettings>() {
            return;
        }
        crate::overlay::forget_fixed_position(cx, ID.0);
        AppSettings::update(cx, |s| {
            s.positions.insert(
                ID.0.to_string(),
                RelativePosition::new(DEFAULT_POSITION.corner, left, -(bottom + HEIGHT as i32)),
            );
        });
        cx.notify();
    }

    /// "위치 즉시 확인 (대장간 테스트 시작)" (기존 `applyQuestHudPositionOnly`): 적은 자리를 반영하고
    /// 대장간 도전과제를 시험으로 띄워 보인다.
    pub fn apply_and_test(&mut self, cx: &mut Cx) {
        self.typed(cx);
        if let Some(model) = cx.try_global::<crate::recording::RecordingModelHandle>() {
            let model = model.0.clone();
            model.update(cx, |m: &mut RecordingModel, cx| {
                m.quest = Some(QuestView {
                    quest: QuestType::Forge,
                    start_time: crate::recording::now_ms(),
                    current_kills: 0,
                });
                cx.notify();
            });
        }
        self.applied = true;
        cx.notify();
    }
}

impl Render for QuestPositionEditor {
    fn render(&mut self, _: &mut Window, cx: &mut Cx) -> impl IntoElement {
        let field = |label: &'static str, input: &Entity<InputState>| {
            div()
                .flex()
                .items_center()
                .gap(px(6.))
                .text_size(px(12.))
                .child(label)
                .child(div().w(px(90.)).child(Input::new(input).no_menu()))
                .child(div().text_color(rgb(tw::SLATE_500)).child("px"))
        };
        let phrases = QUEST_PHRASES.iter().enumerate().map(|(i, (text, goal))| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .p(px(8.))
                .rounded(px(8.))
                .bg(alpha(tw::BLACK, 0.3))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_200))
                        .child(*text),
                )
                .child(
                    div()
                        .px(px(6.))
                        .rounded(px(4.))
                        .bg(alpha(tw::EMERALD_500, 0.15))
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::EMERALD_400))
                        .child(*goal),
                )
                .child(crate::widgets::tip(
                    div()
                        .id(("quest-phrase-copy", i))
                        .p(px(4.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .hover(|s| s.bg(alpha(tw::WHITE, 0.1)))
                        .child(icon("copy", 14., tw::SLATE_400))
                        .key_click()
                        .on_click(move |_, _, cx| {
                            cx.write_to_clipboard(ClipboardItem::new_string(text.to_string()))
                        }),
                    "복사",
                ))
        });
        div()
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(heading(QUEST_SECTION))
            .child(
                div()
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_200))
                    .child("완료 알림 표시 위치 (game-overlay 기준)"),
            )
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .gap(px(12.))
                    .child(field("가로 좌표 (Left)", &self.inputs[0]))
                    .child(field("세로 좌표 (Bottom)", &self.inputs[1])),
            )
            .child(
                div().flex().child(
                    button(
                        "quest-position-test",
                        if self.applied {
                            "반영 완료"
                        } else {
                            "위치 즉시 확인 (대장간 테스트 시작)"
                        },
                        true,
                    )
                    .key_click().on_click(cx.listener(|this, _, _, cx| this.apply_and_test(cx)))
                    .test_support(),
                ),
            )
            .child(note(
                "* 게임 오버레이 내 도전과제 HUD가 노출될 좌측(Left) 및 하단(Bottom) 여백입니다.",
            ))
            .child(
                div()
                    .mt(px(8.))
                    .text_size(px(14.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(rgb(tw::SLATE_200))
                    .child("도전과제 채팅 인식 가이드"),
            )
            .child(note(
                "다음의 외치기 문구가 게임 화면의 채팅로그에 출력되면 도전과제 트래커가 자동으로 시작됩니다.",
            ))
            .children(phrases)
            .child(note(
                "* 퀘스트를 새로 받으면 기존 진행 상황은 덮어씌워지며 0마리부터 다시 시작합니다.",
            ))
    }
}

#[cfg(test)]
mod tests {
    use super::{DEFAULT_POSITION, GIMMICK_SECTION, GROUPS, HEIGHT};
    use crate::features::settings::schema;

    /// 기믹 카드는 그 묶음의 모든 항목을 한 번씩 보인다.
    #[test]
    fn groups_cover_every_gimmick_field() {
        let mut listed: Vec<&str> = GROUPS
            .iter()
            .flat_map(|(_, _, keys)| keys.iter().copied())
            .collect();
        let mut fields: Vec<&str> = schema::fields(GIMMICK_SECTION).map(|f| f.key).collect();
        listed.sort_unstable();
        fields.sort_unstable();
        assert_eq!(listed, fields);
    }

    #[test]
    fn default_position_is_left_50_bottom_215() {
        assert_eq!(
            [
                DEFAULT_POSITION.offset_x,
                -DEFAULT_POSITION.offset_y - HEIGHT as i32
            ],
            [50, 215]
        );
    }
}
