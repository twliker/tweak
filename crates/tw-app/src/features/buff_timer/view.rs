//! 버프 타이머 창 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::NoMenu as _;
use crate::widgets::TipExt as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use crate::window_look::LetterSpacing as _;
use gpui_kit::component::Sizable as _;
use gpui_kit::component::input::Input;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::buff_display::{BuffCategory, list_time};
use tw_core::trackers::buff_timer::BuffState;

use super::{BuffTimerView, TRACKED, tracked_image, warn_label};
use crate::features::buff_hud::{self, buff_image};
use crate::features::field_rows as rows;
use crate::recording::{self, BuffCommand};
use crate::theme::{alpha, tw};
use crate::widgets::{FocusLook, FocusLookExt as _, colored_switch, icon, note_focus};
use crate::window_frame::{WindowHeader, framed, header_button, window_header};
use crate::window_look::HOVER_CURSOR;

type Cx<'a> = Context<'a, BuffTimerView>;

/// 이 창의 바탕·글자 색 (기존 `:root`)
const TEXT: u32 = 0xede9fe;
const SURFACE2: u32 = 0x1f1c38;
const MUTED: u32 = 0xa89fc5;
const ACCENT: u32 = tw::ORANGE_400;

fn surface() -> Div {
    div()
        .rounded(px(8.))
        .bg(rgb(0x1f1c38))
        .border_1()
        .border_color(alpha(ACCENT, 0.1))
}

fn header(view: &BuffTimerView, cx: &mut Cx) -> WindowHeader {
    window_header(
        "timer",
        tw::ORANGE_500,
        tw::ORANGE_400,
        "버프 타이머 알림 설정",
    )
    .action(
        crate::widgets::tip(
            header_button("overlay-settings", "layers", 16., tw::ORANGE_400),
            "게임 오버레이 위치 및 표시 설정으로 이동",
        )
        .key_click()
        .on_click(|_, _, cx| {
            crate::features::settings::open_hud_position("display:game-overlay", cx)
        })
        .test_support(),
    )
    .action(
        div()
            .flex()
            .items_center()
            .gap(px(14.))
            .mr(px(8.))
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
            .text_color(rgb(tw::SLATE_400))
            .child(div().tracking_wider().child("전체 사용"))
            .child(rows::toggle(&view.fields, "buffTimerEnabled", ACCENT, cx)),
    )
}

fn notice_bar() -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(8.))
        .px(px(16.))
        .py(px(8.))
        .bg(alpha(tw::ORANGE_500, 0.1))
        .border_b_1()
        .border_color(alpha(tw::ORANGE_500, 0.2))
        .text_size(px(12.))
        .text_color(rgb(tw::ORANGE_200))
        .child(icon("info", 14., tw::ORANGE_300))
        .child("게임 내 채팅 로그 파일에서 아이템 사용 내역을 읽어오므로, 게임 내 설정 > 게임 > 채팅 로그 기능이 켜져 있어야 동작합니다.")
}

fn panel_title(text: &'static str) -> Div {
    div()
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(alpha(ACCENT, 0.7))
        .tracking_widest()
        .child(text)
}

fn picture(image: &str, size: f32, letter: impl FnOnce() -> Div) -> Div {
    let frame = div().size(px(size)).flex_none();
    match buff_image(image) {
        Some(path) => frame.child(
            img(path)
                .size_full()
                .aspect_square()
                .object_fit(ObjectFit::Contain),
        ),
        None => frame.child(letter()),
    }
}

fn tracked_list(view: &BuffTimerView, cx: &mut Cx) -> impl IntoElement + use<> {
    let enabled = view.fields.profile_id().is_some();
    div()
        .id("buff-list")
        .flex_grow(1.)
        .flex_basis(relative(0.))
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .scrollbar_y(Tone::PANEL)
        .p(px(14.))
        .border_r_1()
        .border_color(alpha(ACCENT, 0.1))
        .flex()
        .flex_col()
        .gap(px(4.))
        .child(panel_title("감지 버프 목록").mb(px(6.)))
        .children(TRACKED.iter().map(|&(id, name, time, file)| {
            let on = view.buff_on(id);
            surface()
                .flex_none()
                .flex()
                .items_center()
                .gap(px(8.))
                .px(px(10.))
                .py(px(7.))
                // 기존 `.buff-item:hover`
                .hover(|s| s.bg(alpha(ACCENT, 0.15)).border_color(alpha(ACCENT, 0.4)))
                .when(!on, |d| d.opacity(0.4))
                .child(picture(&tracked_image(file), 20., div))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_size(px(12.))
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(rgb(TEXT))
                                .child(name),
                        )
                        .child(
                            div()
                                .mt(px(1.))
                                .text_size(px(10.))
                                .text_color(rgb(MUTED))
                                .child(time),
                        ),
                )
                .child(
                    colored_switch(
                        SharedString::from(format!("track-{id}")),
                        on,
                        enabled,
                        ACCENT,
                    )
                    .key_click()
                    .on_click(cx.listener(move |v, _, _, cx| v.toggle_buff(id, cx)))
                    .test_support(),
                )
        }))
}

fn small_button(id: &'static str, label: &'static str, primary: bool) -> Stateful<Div> {
    small_button_with(id, None, label, primary)
}

fn small_button_with(
    id: &'static str,
    lead: Option<&'static str>,
    label: &'static str,
    primary: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .gap(px(3.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(6.))
        .text_size(px(12.))
        .font_weight(FontWeight::SEMIBOLD)
        .cursor(HOVER_CURSOR)
        .map(|d| {
            if primary {
                d.bg(linear_gradient(
                    135.,
                    linear_color_stop(rgb(tw::ORANGE_500), 0.),
                    linear_color_stop(rgb(tw::ORANGE_400), 1.),
                ))
                .text_color(rgb(tw::WHITE))
                // 기존 `.btn-primary` `0 2px 8px` 주황 .25
                .shadow(vec![crate::theme::css_shadow(
                    2.,
                    8.,
                    0.,
                    tw::ORANGE_400,
                    0.25,
                )])
                .hover(|s| {
                    s.bg(linear_gradient(
                        135.,
                        linear_color_stop(rgb(0xea580c), 0.),
                        linear_color_stop(rgb(tw::ORANGE_500), 1.),
                    ))
                })
            } else {
                d.border_1()
                    .border_color(alpha(ACCENT, 0.1))
                    .text_color(rgb(MUTED))
                    .hover(|s| s.bg(rgb(0x1f1c38)).text_color(rgb(TEXT)))
            }
        })
        .when_some(lead, |d, name| {
            d.child(crate::widgets::icon(name, 12., MUTED))
        })
        .child(label)
}

fn warn_section(view: &BuffTimerView, cx: &mut Cx) -> Div {
    let chip = || {
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .px(px(8.))
            .py(px(4.))
            .rounded_full()
            .text_size(px(12.))
            .font_weight(FontWeight::BOLD)
    };
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(section_label(
            "clock-alert",
            "경고 시점 (만료 N초 전)",
            ACCENT,
        ))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(5.))
                .items_center()
                .children(view.warns().into_iter().map(|sec| {
                    chip()
                        .bg(rgb(0x1f1c38))
                        .border_1()
                        .border_color(alpha(ACCENT, 0.1))
                        .hover(|s| s.border_color(alpha(tw::RED_500, 0.4)))
                        .text_color(rgb(TEXT))
                        .child(warn_label(sec))
                        .child(
                            div()
                                .id(("warn-remove", sec as usize))
                                .group("warn-remove")
                                .opacity(0.6)
                                .hover(|s| s.opacity(1.))
                                .cursor(HOVER_CURSOR)
                                .key_click()
                                .on_click(cx.listener(move |v, _, _, cx| v.remove_warn(sec, cx)))
                                .child(
                                    icon("x", 10., MUTED).group_hover("warn-remove", |s| {
                                        s.text_color(rgb(tw::RED_500))
                                    }),
                                )
                                .test_support(),
                        )
                }))
                .child(
                    chip()
                        .rounded(px(4.))
                        .bg(alpha(tw::RED_500, 0.2))
                        .border_1()
                        .border_color(alpha(tw::RED_500, 0.3))
                        .text_color(rgb(tw::RED_300))
                        .child("5초 전 (고정)"),
                )
                .child(
                    chip()
                        .id("warn-add")
                        .border_1()
                        .border_dashed()
                        .border_color(alpha(ACCENT, 0.4))
                        .text_color(rgb(ACCENT))
                        .cursor(HOVER_CURSOR)
                        .hover(|s| s.bg(alpha(ACCENT, 0.15)))
                        .key_click()
                        .on_click(cx.listener(|v, _, window, cx| v.set_adding(true, window, cx)))
                        .child(icon("plus", 11., ACCENT))
                        .child("추가")
                        .test_support(),
                ),
        )
        .when(view.adding, |d| {
            d.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        div()
                            .id("warn-input")
                            .w(px(70.))
                            // 기존 `.add-input-row input` (+ `:focus` 주황 테두리·띠 2px)
                            .child(
                                Input::new(&view.warn_input)
                                    .no_menu()
                                    .small()
                                    .text_size(px(12.))
                                    .rounded(px(6.))
                                    .bg(rgb(SURFACE2))
                                    .border_color(alpha(ACCENT, 0.1))
                                    .text_color(rgb(TEXT))
                                    .focus_look(
                                        &view.warn_input,
                                        FocusLook::border(rgb(ACCENT))
                                            .ring(2., alpha(ACCENT, 0.25)),
                                        cx,
                                    ),
                            )
                            .test_support(),
                    )
                    .child(
                        small_button("warn-confirm", "추가", true)
                            .key_click()
                            .on_click(cx.listener(|v, _, window, cx| v.confirm_warn(window, cx)))
                            .test_support(),
                    )
                    .child(
                        small_button("warn-cancel", "취소", false)
                            .key_click()
                            .on_click(
                                cx.listener(|v, _, window, cx| v.set_adding(false, window, cx)),
                            )
                            .test_support(),
                    ),
            )
        })
}

/// 기존 버프 타이머 `.section-label`: 11px 600, 창 색, 85% 불투명, 아래 8
fn section_label(name: &str, text: &'static str, color: u32) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .text_size(px(11.))
        .font_weight(FontWeight::SEMIBOLD)
        .text_color(rgb(color))
        .opacity(0.85)
        .child(icon(name, 12., color))
        .child(text)
}

fn alert_row(label: &'static str, help: &'static str, control: impl IntoElement) -> Div {
    surface()
        .flex()
        .items_center()
        .justify_between()
        .gap(px(8.))
        .px(px(10.))
        .py(px(8.))
        .text_size(px(12.))
        .child(
            div()
                .min_w_0()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(rgb(TEXT))
                        .child(label),
                )
                // 기존 `.alert-row-sub`: 10px, 위 1
                .child(
                    div()
                        .mt(px(1.))
                        .text_size(px(10.))
                        .text_color(rgb(MUTED))
                        .child(help),
                ),
        )
        .child(control)
}

fn settings(view: &BuffTimerView, lit: bool, cx: &mut Cx) -> impl IntoElement + use<> {
    let f = &view.fields;
    let audio = f.is_on("buffTimerAudioAlert", cx);
    let shown = !view.model.read(cx).buffs.hidden;
    let section = || div().flex_none().flex().flex_col().gap(px(8.));
    let audio_section = section()
        .child(section_label("volume-2", "청각 알림", ACCENT))
        .child(alert_row(
            "알림음 재생",
            "경고 시점 도달 시 사운드 재생",
            rows::toggle(f, "buffTimerAudioAlert", ACCENT, cx),
        ))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(12.))
                .rounded(px(8.))
                .bg(alpha(tw::WHITE, 0.05))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .when(!audio, |d| d.opacity(0.4))
                .child(rows::sound(
                    f,
                    "buffTimerSound",
                    "buffTimerVolume",
                    (ACCENT, 0xea580c),
                    "버프 타이머 테스트",
                    cx,
                ))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(10.))
                        .child(icon("volume-1", 13., tw::SLATE_400))
                        .child(rows::volume(f, "buffTimerVolume", 180., cx)),
                ),
        );
    div()
        .id("buff-settings")
        .track_scroll(&view.scroll)
        .scrollbar_for(&view.scroll, Tone::PANEL)
        .flex_grow(1.1)
        .flex_basis(relative(0.))
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .p(px(14.))
        .border_r_1()
        .border_color(alpha(ACCENT, 0.1))
        .flex()
        .flex_col()
        .gap(px(18.))
        .child(warn_section(view, cx).flex_none())
        .child(crate::highlight::paint(audio_section, lit, tw::ORANGE_500))
        .child(
            section()
                .child(section_label("eye", "시각 알림", ACCENT))
                .child(alert_row(
                    "임박 경고 (시스템 고정)",
                    "종료 5초 전 빨간색 카드 & 시스템 알림음",
                    div()
                        .flex_none()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::RED_500))
                        .child("항상 적용"),
                ))
                .child(alert_row(
                    "시각 애니메이션",
                    "임박 경고 시 카드가 깜빡이는(Pulse) 효과 사용",
                    rows::toggle(f, "buffTimerVisualAlert", ACCENT, cx),
                ))
                .child(alert_row(
                    "화면 중앙 대형 알림",
                    "종료 5초 전 화면 중앙에 2.3초간 대형 경고 카드 노출",
                    rows::toggle(f, "buffTimerCenterAlert", ACCENT, cx),
                )),
        )
        .child(
            section()
                .child(section_label("monitor", "인게임 오버레이 설정", ACCENT))
                .child(alert_row(
                    "인게임 HUD 표시",
                    "게임 화면 내에 버프 타이머 위젯 표시",
                    colored_switch("show-hud".into(), shown, true, ACCENT)
                        .key_click()
                        .on_click(cx.listener(move |_, _, _, cx| {
                            recording::set_buff_hud(!shown, cx);
                        }))
                        .test_support(),
                )),
        )
        .child(
            section()
                .child(section_label("move", "HUD 위치 (화면 좌하단 기준)", ACCENT))
                .child(rows::position(buff_hud::ID, cx))
                .child(
                    div()
                        .id("apply-pos")
                        .mt(px(8.))
                        .w_full()
                        .py(px(5.))
                        .flex()
                        .justify_center()
                        .items_center()
                        .gap(px(3.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(alpha(ACCENT, 0.3))
                        .bg(alpha(ACCENT, 0.15))
                        .hover(|s| s.bg(alpha(ACCENT, 0.25)))
                        .cursor_pointer()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(ACCENT))
                        .child(
                            svg()
                                .path(crate::icons::icon_path("check"))
                                .size(px(11.))
                                .text_color(rgb(ACCENT)),
                        )
                        .child("위치 즉시 적용")
                        .key_click()
                        .on_click(|_, _, cx| rows::reapply_position(buff_hud::ID, cx))
                        .test_support(),
                )
                .child(
                    // 기존 인라인 `font-size:10px` (클래스가 아니라 12px 규칙과 무관)
                    div()
                        .mt(px(5.))
                        .text_size(px(10.))
                        .italic()
                        .text_color(rgb(MUTED))
                        .child("* 화면 왼쪽·아래쪽으로부터의 거리입니다."),
                ),
        )
}

fn active_row(s: &BuffState, cx: &mut Cx) -> impl IntoElement + use<> {
    let id = s.buff_id.clone();
    let color = BuffCategory::of(&s.buff_id).color();
    let letter = s.name.chars().next().unwrap_or('?').to_string();
    surface()
        .id(SharedString::from(format!("buff-{}", s.buff_id)))
        .flex_none()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(12.))
        .py(px(8.))
        .text_size(px(12.))
        .hover(|d| {
            d.bg(alpha(tw::RED_500, 0.03))
                .border_color(alpha(tw::RED_500, 0.15))
        })
        .child(picture(&s.image, 24., || {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(color))
                .child(letter)
        }))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(
                    div()
                        .truncate()
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(TEXT))
                        .child(s.name.clone()),
                )
                .child(
                    div()
                        .font_weight(FontWeight::EXTRA_BOLD)
                        .text_color(rgb(ACCENT))
                        .child(list_time(s.remaining_ms)),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!("remove-{}", s.buff_id)))
                .group("buff-remove")
                .tip("버프 제거")
                .size(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor(HOVER_CURSOR)
                .hover(|d| d.bg(alpha(tw::RED_500, 0.12)))
                .key_click()
                .on_click(
                    cx.listener(move |v, _, _, cx| v.run(BuffCommand::Deactivate(id.clone()), cx)),
                )
                .child(
                    icon("trash-2", 14., MUTED)
                        .group_hover("buff-remove", |s| s.text_color(rgb(tw::RED_500))),
                )
                .test_support(),
        )
        .test_support()
}

fn active(view: &BuffTimerView, cx: &mut Cx) -> impl IntoElement + use<> {
    let states = view.model.read(cx).buffs.states.clone();
    let empty = states.is_empty();
    div()
        .id("active-list")
        .flex_grow(0.9)
        .flex_basis(relative(0.))
        .min_w_0()
        .h_full()
        .overflow_y_scroll()
        .scrollbar_y(Tone::PANEL)
        .p(px(14.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .mb(px(2.))
                .child(panel_title("현재 활성화된 버프"))
                .child(
                    small_button("clear-all", "전체 삭제", false)
                        .border_0()
                        .text_color(rgb(tw::WHITE))
                        .key_click()
                        .on_click(cx.listener(|v, _, _, cx| v.run(BuffCommand::ClearAll, cx)))
                        .test_support(),
                ),
        )
        .when(empty, |d| {
            d.child(
                div()
                    .flex()
                    .flex_col()
                    .items_center()
                    .py(px(48.))
                    .gap(px(8.))
                    .text_size(px(12.))
                    .font_weight(FontWeight::SEMIBOLD)
                    .text_color(rgb(tw::SLATE_500))
                    .child(icon("info", 24., tw::SLATE_500))
                    .child("현재 활성화된 버프가 없습니다."),
            )
        })
        .children(states.iter().map(|s| active_row(s, cx)).collect::<Vec<_>>())
}

fn footer(view: &BuffTimerView, cx: &mut Cx) -> Div {
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap(px(6.))
        .px(px(14.))
        .py(px(10.))
        .border_t_1()
        .border_color(alpha(ACCENT, 0.15))
        .bg(rgb(0x17152b))
        // 기존 `.footer` `0 -1px 0` 주황 .08
        .shadow(vec![crate::theme::css_shadow(
            -1.,
            0.,
            0.,
            tw::ORANGE_400,
            0.08,
        )])
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(tw::SLATE_500))
        .child("테스트 시간")
        .child(
            div()
                .w(px(70.))
                // 기존 인라인 style: surface2 바탕, 주황 .1 테두리, 둥글기 4, 11px 700 가운데, 초점 모양 없음
                .child(
                    Input::new(&view.test_input)
                        .no_menu()
                        .small()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .rounded(px(4.))
                        .bg(rgb(SURFACE2))
                        .border_color(alpha(ACCENT, 0.1))
                        .text_color(rgb(TEXT))
                        .focus_bordered(false),
                ),
        )
        .child("초")
        .child(div().flex_1())
        .children(rows::message(view.fields.message.clone()))
        .children(view.notice.clone().map(|n| {
            div()
                .id("notice")
                .text_color(rgb(tw::EMERALD_400))
                .child(n)
                .test_support()
        }))
        .child(
            // 기존 단추 앞의 12px 플라스크 아이콘
            small_button_with("test", Some("flask-conical"), "테스트 (미리보기)", false)
                .tooltip(|window, cx| {
                    gpui_kit::component::tooltip::Tooltip::new(
                        "입력한 시간만큼 남은 테스트 버프를 표시합니다",
                    )
                    .build(window, cx)
                })
                .key_click()
                .on_click(cx.listener(|v, _, _, cx| v.test(cx)))
                .test_support(),
        )
        .child(
            small_button("save", "저장", true)
                .key_click()
                .on_click(cx.listener(|v, _, window, cx| v.save(window, cx)))
                .test_support(),
        )
}

pub fn render(
    view: &mut BuffTimerView,
    window: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    note_focus(window, cx);
    let lit = view.flash.lit(window);
    let body = div()
        .id("buff-timer")
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::panel_glass())
        .when(!view.log_ok, |d| d.child(crate::chat_log_status::banner()))
        .child(notice_bar())
        .children(view.fields.profile_notice(cx))
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .bg(alpha(tw::BLACK, 0.2))
                .child(tracked_list(view, cx))
                .child(settings(view, lit, cx))
                .child(active(view, cx)),
        )
        .child(footer(view, cx));
    let head = div()
        .flex_none()
        .child(header(view, cx))
        .children(crate::widgets::profile_context(
            cx,
            None,
            Some("알림음·음량·HUD 표시와 위치는 모든 프로필에 공통입니다."),
            None,
        ));
    framed(head, body)
}
