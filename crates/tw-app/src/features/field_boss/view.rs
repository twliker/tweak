//! 필드보스 알림 설정 그리기.

use gpui_kit::component::slider::Slider;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use tw_core::field_boss::{BOSSES, OFFSETS, TimeTag, entry_minutes, times_of};

use super::FieldBossView;
use crate::features::word_alarm::sound_name;
use crate::recording::RecordingModel;
use crate::theme::{alpha, tw};
use crate::widgets::{icon, switch};

type Cx<'a> = Context<'a, FieldBossView>;

fn header(cx: &mut Cx) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(10.))
        .px(px(16.))
        .py(px(12.))
        .border_b_1()
        .border_color(alpha(tw::WHITE, 0.06))
        .child(
            div()
                .p(px(6.))
                .rounded(px(8.))
                .bg(alpha(tw::RED_500, 0.1))
                .border_1()
                .border_color(alpha(tw::RED_500, 0.2))
                .child(icon("alarm-clock", 18., tw::RED_400)),
        )
        .child(
            div()
                .flex()
                .flex_col()
                .child(
                    div()
                        .text_size(px(15.))
                        .font_weight(FontWeight::BLACK)
                        .child("필드보스 알림 설정"),
                )
                .child(
                    div()
                        .text_size(px(11.))
                        .text_color(rgb(tw::SLATE_500))
                        .child("Boss Settings"),
                ),
        )
        .child(div().flex_1())
        .child(
            div()
                .id("close")
                .p(px(5.))
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(alpha(tw::WHITE, 0.08)))
                .on_click(cx.listener(|_, _, window, _| window.remove_window()))
                .child(icon("x", 18., tw::SLATE_400))
                .test_support(),
        )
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
                .text_size(px(11.))
                .font_weight(FontWeight::BOLD)
                .text_color(rgb(if on { tw::SLATE_200 } else { tw::SLATE_400 }))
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
                    switch("boss-enabled".into(), view.settings.enabled, can_edit)
                        .on_click(cx.listener(|this, _, _, cx| this.toggle_enabled(cx)))
                        .test_support(),
                )
                .child(
                    div()
                        .text_size(px(12.))
                        .font_weight(FontWeight::BLACK)
                        .text_color(rgb(tw::SLATE_300))
                        .child("필드보스 알림 활성화"),
                ),
        )
        .child(offsets)
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(12.))
                .child(icon("volume-2", 14., tw::RED_400))
                .child(div().flex_1().child(Slider::new(&view.volume_slider)))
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
        .child(
            div()
                .text_size(px(10.))
                .text_color(rgb(tw::SLATE_500))
                .child("음량은 모든 프로필에 공통입니다. 게임 종료 중 알림은 공통 설정에서 관리합니다."),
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
    let mut chips = div().flex().flex_wrap().gap(px(4.));
    for (i, p) in profiles.iter().enumerate() {
        let ok = crate::diary_target::can_record(p);
        let on = target.as_deref() == Some(p.id.as_str());
        let id = p.id.clone();
        chips = chips.child(
            div()
                .id(("target", i))
                .px(px(8.))
                .py(px(3.))
                .rounded(px(8.))
                .border_1()
                .text_size(px(11.))
                .when(on, |d| {
                    d.bg(alpha(tw::BLUE_500, 0.2))
                        .border_color(alpha(tw::BLUE_400, 0.5))
                        .text_color(rgb(tw::BLUE_400))
                })
                .when(!on, |d| {
                    d.border_color(alpha(tw::WHITE, 0.1))
                        .text_color(rgb(tw::SLATE_400))
                })
                .when(!ok, |d| d.opacity(0.4))
                .when(ok, |d| {
                    d.cursor_pointer().on_click(
                        cx.listener(move |this, _, _, cx| this.choose_target(id.clone(), cx)),
                    )
                })
                .child(crate::diary_target::profile_label(&p.id, cx))
                .test_support(),
        );
    }
    Some(
        div()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .text_size(px(10.))
                    .text_color(rgb(tw::SLATE_500))
                    .child(if target.is_none() {
                        "기록할 프로필을 선택하세요."
                    } else {
                        "처치를 기록할 프로필"
                    }),
            )
            .child(chips),
    )
}

fn guide(view: &FieldBossView, cx: &mut Cx) -> Div {
    div()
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
                .child(icon("info", 16., tw::BLUE_400))
                .child(
                    div()
                        .flex()
                        .flex_col()
                        .text_size(px(11.))
                        .font_weight(FontWeight::BOLD)
                        .text_color(rgb(tw::SLATE_400))
                        .child("지나간 보스 시간을 클릭하면 모험일지에 자동으로 기록됩니다.")
                        .child(
                            div()
                                .text_color(rgb(tw::SLATE_500))
                                .child("기록된 시간은 녹색 체크(✓)로 표시됩니다."),
                        ),
                ),
        )
        .children(record_target(view, cx))
        .when_some(view.record_message.clone(), |d, m| {
            d.child(
                div()
                    .id("record-message")
                    .text_size(px(11.))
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
    let (icon_name, icon_color, text_color, bg, border) = match tag {
        TimeTag::Killed { .. } => (
            "check",
            tw::EMERALD_400,
            tw::EMERALD_400,
            alpha(tw::EMERALD_400, 0.1),
            alpha(tw::EMERALD_400, 0.3),
        ),
        TimeTag::Past => (
            "swords",
            tw::SLATE_400,
            tw::SLATE_300,
            alpha(tw::WHITE, 0.05),
            alpha(tw::WHITE, 0.1),
        ),
        TimeTag::Future => (
            "clock",
            tw::SLATE_600,
            tw::SLATE_600,
            alpha(tw::WHITE, 0.02),
            alpha(tw::WHITE, 0.05),
        ),
    };
    let enabled = tag.clickable() && !view.saving;
    div()
        .id(("time", index * 10 + j))
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(8.))
        .py(px(3.))
        .rounded(px(8.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_size(px(11.))
        .font_weight(FontWeight::BOLD)
        .text_color(rgb(text_color))
        .tooltip(move |window, cx| {
            gpui_kit::component::tooltip::Tooltip::new(tag.tooltip()).build(window, cx)
        })
        .when(enabled, |d| {
            d.cursor_pointer()
                .hover(|s| s.border_color(alpha(tw::RED_400, 0.5)))
                .on_click(cx.listener(move |this, _, _, cx| this.record_kill(name, time, cx)))
        })
        .child(icon(icon_name, 12., icon_color))
        .child(time)
        .test_support()
}

fn sound_picker(index: usize, name: &'static str, view: &FieldBossView, cx: &mut Cx) -> Div {
    let current = view.settings.boss(name).sound;
    let open = view.sound_menu.as_deref() == Some(name);
    let sounds = view.sounds.clone();
    let label = sound_name(&sounds, &current);
    div()
        .relative()
        .flex_1()
        .min_w_0()
        .child(
            div()
                .id(("sound-select", index))
                .h(px(38.))
                .px(px(12.))
                .flex()
                .items_center()
                .justify_between()
                .rounded(px(12.))
                .bg(alpha(tw::BLACK, 0.4))
                .border_1()
                .border_color(alpha(tw::WHITE, 0.05))
                .cursor_pointer()
                .text_size(px(11.))
                .font_weight(FontWeight::BLACK)
                .text_color(rgb(tw::SLATE_300))
                .on_click(cx.listener(move |this, _, _, cx| this.toggle_sound_menu(name, cx)))
                .child(div().truncate().child(label))
                .child(icon("chevron-down", 14., tw::SLATE_400))
                .test_support(),
        )
        .when(open, |d| {
            let options = div()
                .id("sound-options")
                .occlude()
                .absolute()
                .top(px(42.))
                .left_0()
                .w(px(240.))
                .max_h(px(240.))
                .overflow_y_scroll()
                .p(px(4.))
                .rounded(px(12.))
                .bg(rgb(0x111421))
                .border_1()
                .border_color(alpha(tw::RED_500, 0.35))
                .shadow_lg()
                .children(sounds.into_iter().enumerate().map(|(i, s)| {
                    let on = s.file == current;
                    let file = s.file.clone();
                    div()
                        .id(("sound", i))
                        .px(px(10.))
                        .py(px(7.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .text_size(px(12.))
                        .when(on, |d| d.bg(alpha(tw::RED_500, 0.5)))
                        .when(!on, |d| d.hover(|s| s.bg(alpha(tw::RED_500, 0.18))))
                        .on_click(cx.listener(move |this, _, _, cx| this.choose_sound(&file, cx)))
                        .child(s.name)
                        .test_support()
                }))
                .test_support();
            d.child(deferred(options).with_priority(1))
        })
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
        div()
            .flex()
            .items_center()
            .justify_between()
            .px(px(12.))
            .py(px(8.))
            .rounded(px(12.))
            .bg(alpha(tw::BLACK, 0.25))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .text_size(px(12.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(rgb(tw::SLATE_200))
                            .child("입장 마감까지 HUD 표시"),
                    )
                    .child(
                        div()
                            .text_size(px(10.))
                            .text_color(rgb(tw::SLATE_500))
                            .child(format!("등장 후 {minutes}분 · 마지막 1분 강조")),
                    ),
            )
            .child(
                switch(format!("entry-{index}").into(), on, can_edit)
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
        .bg(alpha(tw::SLATE_800, 0.4))
        .border_1()
        .border_color(alpha(tw::WHITE, 0.06))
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
                                        .font_weight(FontWeight::BLACK)
                                        .text_color(rgb(tw::SLATE_100))
                                        .child(name),
                                ),
                        )
                        .child(div().flex().flex_wrap().gap(px(6.)).children(tags)),
                )
                .child(
                    switch(
                        format!("boss-toggle-{index}").into(),
                        boss.enabled,
                        can_edit,
                    )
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
                        .size(px(38.))
                        .flex_none()
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(12.))
                        .bg(alpha(tw::RED_500, 0.2))
                        .border_1()
                        .border_color(alpha(tw::RED_500, 0.4))
                        .cursor_pointer()
                        .hover(|s| s.bg(alpha(tw::RED_500, 0.35)))
                        .on_click(cx.listener(move |this, _, _, cx| this.preview(name, cx)))
                        .child(icon("play", 16., tw::RED_400))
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
        .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
            if e.keystroke.key != "escape" {
                return;
            }
            if this.sound_menu.is_some() {
                this.sound_menu = None;
                cx.notify();
                cx.stop_propagation();
            } else {
                window.remove_window();
            }
        }))
        .child(header(cx))
        .child(
            div()
                .id("main-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .p(px(20.))
                .flex()
                .flex_col()
                .gap(px(16.))
                .when_some(message, |d, m| {
                    d.child(
                        div()
                            .id("boss-message")
                            .px(px(12.))
                            .py(px(8.))
                            .rounded(px(10.))
                            .bg(alpha(tw::AMBER_400, 0.1))
                            .text_size(px(12.))
                            .text_color(rgb(tw::AMBER_300))
                            .child(m)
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
