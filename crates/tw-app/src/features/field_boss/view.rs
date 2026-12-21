//! 필드보스 알림 설정 그리기.

use crate::widgets::KeyClick as _;
use crate::widgets::TipExt as _;
use crate::widgets::scrollbar::{ScrollbarExt as _, Tone};
use gpui_kit::component::slider::Slider;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::field_boss::{BOSSES, OFFSETS, TimeTag, entry_minutes, times_of};

use super::FieldBossView;
use crate::features::word_alarm::sound_select;
use crate::recording::RecordingModel;
use crate::theme::{alpha, tw};
use crate::widgets::{colored_switch, icon};
use crate::window_frame::{WindowHeader, window_header};

type Cx<'a> = Context<'a, FieldBossView>;

fn header() -> WindowHeader {
    window_header(
        "alarm-clock",
        tw::RED_500,
        tw::RED_400,
        "필드보스 알림 설정",
    )
    .sub("Boss Settings")
}

fn global(view: &FieldBossView, cx: &mut Cx) -> Stateful<Div> {
    let can_edit = view.profile.is_some();
    let offsets = div()
        .flex()
        .justify_between()
        .px(px(16.))
        .py(px(10.))
        .rounded(px(12.))
        .bg(alpha(tw::BLACK, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .children(OFFSETS.iter().map(|&o| {
            let on = view.settings.offsets.contains(&o);
            div()
                .id(("offset", o as usize))
                .flex()
                .items_center()
                .gap(px(6.))
                .cursor_pointer()
                .text_size(px(12.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(if on { tw::SLATE_200 } else { tw::SLATE_400 }))
                .key_click()
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_offset(o, cx)))
                .child(
                    div()
                        .size(px(14.))
                        .rounded(px(3.))
                        .border_1()
                        .flex()
                        .items_center()
                        .justify_center()
                        .when(on, |d| {
                            d.bg(rgb(tw::RED_500))
                                .border_color(rgb(tw::RED_500))
                                .child(icon("check", 11., tw::WHITE))
                        })
                        .when(!on, |d| d.border_color(alpha(tw::WHITE, 0.3))),
                )
                .child(tw_core::custom_alert::offset_label(o))
                .test_support()
        }));
    div()
        .id("global-boss-settings")
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .rounded(px(16.))
        .bg(alpha(tw::BLACK, 0.2))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    colored_switch(
                        "boss-enabled".into(),
                        view.settings.enabled,
                        can_edit,
                        tw::RED_500,
                    )
                    .key_click()
                    .on_click(cx.listener(|this, _, _, cx| this.toggle_enabled(cx)))
                    .test_support(),
                )
                // 기존 `<label class="group">`: 글자를 눌러도 켜고 끄며, 올리면 흰색
                .child(
                    div()
                        .id("boss-enabled-label")
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_300))
                        .when(can_edit, |d| {
                            d.cursor_pointer()
                                .hover(|s| s.text_color(rgb(tw::WHITE)))
                                .key_click()
                                .on_click(cx.listener(|this, _, _, cx| this.toggle_enabled(cx)))
                        })
                        .child("필드보스 알림 활성화"),
                )
                .child(div().flex_1())
                .child(
                    div()
                        .id("boss-policy-link")
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_400))
                        .hover(|s| s.text_color(rgb(tw::RED_300)))
                        .tooltip(|window, cx| {
                            gpui_kit::component::tooltip::Tooltip::new(
                                "모든 알림에 공통으로 적용되는 수신 정책을 엽니다",
                            )
                            .build(window, cx)
                        })
                        .child(icon("external-link", 14., tw::SLATE_400))
                        .child(div().min_w_0().truncate().child("게임 종료 중 알림 설정"))
                        .key_click()
                        .on_click(cx.listener(|_, _, _, cx| {
                            crate::features::settings::open_section(
                                "공통 알림 정책 및 소리",
                                "alarm-policy",
                                cx,
                            )
                        }))
                        .test_support(),
                ),
        )
        .child(offsets)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(icon("volume-2", 14., tw::RED_400))
                .child(
                    div().flex_1().child(
                        Slider::new(&view.volume_slider)
                            .bg(rgb(tw::SLATE_600))
                            .text_color(rgb(tw::RED_500)),
                    ),
                )
                .child(
                    div()
                        .id("boss-volume")
                        .w(px(40.))
                        .text_right()
                        .text_size(px(12.))
                        .text_color(rgb(tw::RED_400))
                        .child(format!("{}%", view.volume))
                        .test_support(),
                ),
        )
}

/// 기록할 프로필 고르기 (프로필 기능을 쓸 때만)
fn record_target(view: &FieldBossView, cx: &mut Cx) -> Option<Div> {
    let enabled = crate::diary_source::source(cx).is_some_and(|s| s.profiles_enabled());
    if !enabled {
        return None;
    }
    let target = view.target(cx);
    let profiles = RecordingModel::global(cx).read(cx).profiles.clone();
    // 기존 `diary-profile-target diary-profile-compact`: 작은 카드 안에 제목과 고르기 칸
    let mut select = crate::widgets::Select::new("target-select")
        .height(30.)
        .color(tw::BLUE_500)
        .placeholder("프로필 선택");
    for (i, p) in profiles.iter().enumerate() {
        if !crate::diary_target::can_record(p) {
            continue;
        }
        let id = p.id.clone();
        select = select.option(
            ("target", i),
            crate::diary_target::profile_label(&p.id, cx),
            target.as_deref() == Some(p.id.as_str()),
            cx.listener(move |this, _, _, cx| this.choose_target(id.clone(), cx)),
        );
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .p(px(8.))
            .rounded(px(10.))
            .bg(alpha(tw::SLATE_900, 0.6))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.08))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(rgb(tw::SLATE_300))
                    .child("새 수동 기록을 저장할 프로필"),
            )
            .child(div().text_size(px(12.)).child(select)),
    )
}

fn guide(view: &FieldBossView, cx: &mut Cx) -> Div {
    // 기존 순서: 기록 프로필 고르기 칸(`#boss-record-profile`) → 안내 띠
    let banner = div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .px(px(16.))
        .py(px(12.))
        .rounded(px(16.))
        .bg(alpha(tw::SLATE_900, 0.6))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .child(
                    div()
                        .size(px(32.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(8.))
                        .bg(alpha(tw::BLUE_500, 0.1))
                        .border_1()
                        .border_color(alpha(tw::BLUE_500, 0.2))
                        .child(icon("info", 16., tw::BLUE_400)),
                )
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_400))
                        .child(
                            div()
                                .flex()
                                .child("지나간 보스 시간을 클릭하면\u{a0}")
                                .child(div().text_color(rgb(tw::BLUE_300)).child("모험일지"))
                                .child("에 자동으로 기록됩니다."),
                        )
                        .child(
                            div()
                                .text_color(rgb(tw::SLATE_500))
                                .child("기록된 시간은 녹색 체크(✓)로 표시됩니다."),
                        ),
                ),
        );
    div()
        .flex()
        .flex_col()
        .gap(px(8.))
        .children(record_target(view, cx))
        .child(banner)
        .when_some(view.record_message.clone(), |d, m| {
            d.child(
                div()
                    .id("record-message")
                    .text_size(px(12.))
                    .text_color(rgb(tw::AMBER_300))
                    .child(m)
                    .test_support(),
            )
        })
}

fn time_tag(
    index: usize,
    j: usize,
    name: &'static str,
    time: &'static str,
    view: &FieldBossView,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let tag = view.tag(name, time);
    // 기존 `.time-tag.killed / .past / .future`
    let (icon_name, icon_color, text_color, bg, border) = match tag {
        TimeTag::Killed { .. } => (
            "check",
            alpha(tw::EMERALD_400, 1.),
            0x34d399,
            alpha(0x10b981, 0.2),
            alpha(0x10b981, 0.5),
        ),
        TimeTag::Past => (
            "swords",
            alpha(tw::SLATE_400, 1.),
            tw::SLATE_300,
            alpha(0x475569, 0.2),
            alpha(0x475569, 0.3),
        ),
        TimeTag::Future => (
            "clock",
            alpha(0xf87171, 0.3),
            0xf87171,
            alpha(0xef4444, 0.15),
            alpha(0xef4444, 0.3),
        ),
    };
    let killed = matches!(tag, TimeTag::Killed { .. });
    let enabled = tag.clickable() && !view.saving;
    div()
        .id(("time", index * 10 + j))
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(10.))
        .py(px(4.))
        .rounded(px(10.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .when(killed, |d| {
            d.shadow(vec![BoxShadow {
                color: alpha(0x10b981, 0.2).into(),
                offset: point(px(0.), px(0.)),
                blur_radius: px(10.),
                spread_radius: px(0.),
                inset: false,
            }])
        })
        .text_size(px(11.))
        .font_weight(FontWeight::EXTRA_BOLD)
        .text_color(rgb(text_color))
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tag.tooltip()).build(window, cx)
        })
        .when(enabled, |d| {
            // 지난 시각(기록하기)은 칼 커서, 기록 취소는 손가락 (기존 `past cursor-custom-sword`)
            d.map(|d| match tag {
                TimeTag::Past => d.cursor(crate::window_look::SWORD_CURSOR),
                _ => d.cursor_pointer(),
            })
            // 기존 `.time-tag:hover` `0 4px 8px` 검정 .3 (2px 들림은 빼고)
            .hover(|s| {
                s.border_color(alpha(tw::RED_400, 0.5))
                    .shadow(vec![crate::theme::css_shadow(4., 8., 0., 0, 0.3)])
            })
            .key_click()
            .on_click(cx.listener(move |this, _, _, cx| this.record_kill(name, time, cx)))
        })
        .child(
            svg()
                .path(crate::icons::icon_path(icon_name))
                .size(px(12.))
                .flex_none()
                .text_color(icon_color),
        )
        .child(time)
        .test_support()
}

fn sound_picker(index: usize, name: &'static str, view: &FieldBossView, cx: &mut Cx) -> Div {
    let this = cx.weak_entity();
    div().flex_1().min_w_0().child(
        sound_select(
            ("sound-select", index),
            &view.sounds,
            &view.settings.boss(name).sound,
            tw::RED_500,
            move |file, _, cx| {
                let _ = this.update(cx, |v, cx| v.choose_sound(name, file, cx));
            },
        )
        .height(38.),
    )
}

fn boss_card(
    index: usize,
    name: &'static str,
    view: &FieldBossView,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let boss = view.settings.boss(name);
    let can_edit = view.profile.is_some();
    let times = times_of(name);
    let entry = entry_minutes(name).map(|minutes| {
        let on = view.settings.entry.iter().any(|n| n == name);
        // 기존 `.ui-toggle-row.ui-inset`: 여백 16, 흰 .08 테두리, 검정 .4 바탕, 간격 16
        div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(16.))
            .p(px(16.))
            .rounded(px(12.))
            .border_1()
            .border_color(alpha(tw::WHITE, 0.08))
            .bg(alpha(tw::BLACK, 0.4))
            .child(
                div()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(14.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_200))
                            .child("입장 마감까지 HUD 표시"),
                    )
                    .child(
                        // `.ui-description`: 12px, slate-300, 줄 높이 1.65
                        div()
                            .text_size(px(12.))
                            .line_height(relative(1.65))
                            .text_color(rgb(tw::SLATE_300))
                            .child(format!("등장 후 {minutes}분 · 마지막 1분 강조")),
                    ),
            )
            .child(
                colored_switch(format!("entry-{index}").into(), on, can_edit, tw::RED_400)
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_entry(name, cx)))
                    .test_support(),
            )
    });
    let tags: Vec<_> = times
        .iter()
        .enumerate()
        .map(|(j, t)| time_tag(index, j, name, t, view, cx))
        .collect();
    div()
        .id(("boss", index))
        .flex()
        .flex_col()
        .gap(px(12.))
        .p(px(16.))
        .rounded(px(16.))
        // 기존 `.boss-item`: rgba(30,35,60,.4) + 흰 .05 테두리, 올리면 빨강 .08 / .4
        .bg(alpha(0x1e233c, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.05))
        .hover(|s| {
            s.bg(alpha(tw::RED_500, 0.08))
                .border_color(alpha(tw::RED_500, 0.4))
                .shadow(vec![BoxShadow {
                    color: alpha(tw::BLACK, 0.2).into(),
                    offset: point(px(0.), px(4.)),
                    blur_radius: px(12.),
                    spread_radius: px(0.),
                    inset: false,
                }])
        })
        .when(!boss.enabled, |d| d.opacity(0.6))
        .child(
            div()
                .flex()
                .justify_between()
                .items_start()
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(10.))
                        .flex_1()
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(8.))
                                .child(icon("skull", 14., tw::RED_400))
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .font_weight(FontWeight::BOLD)
                                        .text_color(rgb(tw::SLATE_100))
                                        .child(name),
                                ),
                        )
                        .child(div().flex().flex_wrap().gap(px(6.)).children(tags)),
                )
                .child(
                    colored_switch(
                        format!("boss-toggle-{index}").into(),
                        boss.enabled,
                        can_edit,
                        tw::RED_500,
                    )
                    .key_click()
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_boss(name, cx)))
                    .test_support(),
                ),
        )
        .children(entry)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(10.))
                .pt(px(8.))
                .border_t_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .child(sound_picker(index, name, view, cx))
                .child(
                    div()
                        .id(("preview", index))
                        .group("boss-preview")
                        .tip("미리듣기")
                        // 기존 `w-10 h-10 ... shadow-lg`
                        .size(px(40.))
                        .shadow(crate::theme::shadow(crate::theme::Shadow::Lg))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.))
                        .bg(alpha(tw::RED_500, 0.2))
                        .border_1()
                        .border_color(alpha(tw::RED_500, 0.4))
                        .cursor_pointer()
                        // 기존 `hover:bg-red-600 hover:text-white`
                        .hover(|s| s.bg(rgb(0xdc2626)))
                        .key_click()
                        .on_click(cx.listener(move |this, _, _, cx| this.preview(name, cx)))
                        .child(
                            icon("play", 16., tw::RED_400)
                                .group_hover("boss-preview", |s| s.text_color(rgb(tw::WHITE))),
                        )
                        .test_support(),
                ),
        )
        .test_support()
}

pub fn render(
    view: &mut FieldBossView,
    window: &mut Window,
    cx: &mut Cx,
) -> impl IntoElement + use<> {
    let lit = view.flash.lit(window);
    let cards: Vec<_> = BOSSES
        .iter()
        .enumerate()
        .map(|(i, name)| boss_card(i, name, view, cx))
        .collect();
    let message = view.message.clone();
    div()
        .id("field-boss")
        .track_focus(&view.focus)
        .size_full()
        .flex()
        .flex_col()
        .bg(crate::theme::panel_glass())
        .text_color(rgb(tw::SLATE_200))
        .capture_key_down(cx.listener(|_, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key != "escape" {
                return;
            }
            if crate::widgets::close_select(window, cx) {
                cx.stop_propagation();
                return;
            }
            window.remove_window();
        }))
        .child(header())
        .children(crate::widgets::profile_context(
            cx,
            None,
            Some("전체 알림 음량은 모든 프로필에 공통입니다."),
            None,
        ))
        .child(
            div()
                .id("main-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .scrollbar_y(Tone::PANEL)
                .p(px(24.))
                .flex()
                .flex_col()
                .gap(px(20.))
                .when_some(message, |d, m| {
                    d.child(
                        crate::widgets::profile_message(
                            div()
                                .id("boss-message")
                                .px(px(12.))
                                .py(px(8.))
                                .rounded(px(10.))
                                .bg(alpha(tw::AMBER_400, 0.1))
                                .text_size(px(12.))
                                .text_color(rgb(tw::AMBER_300)),
                            m,
                            cx,
                        )
                        .test_support(),
                    )
                })
                .child(crate::highlight::paint(global(view, cx), lit, tw::RED_500))
                .child(guide(view, cx))
                .children(cards)
                .test_support(),
        )
        .test_support()
}
