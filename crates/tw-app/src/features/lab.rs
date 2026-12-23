//! 스파이크 확인 창: 한글 IME 입력, 차트, WebView2 창 열기.

use crate::widgets::NoMenu as _;
use gpui_kit::component::button::{Button, ButtonVariants};
use gpui_kit::component::chart::BarChart;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::*;

use crate::commands::{self, Command};
use crate::feature::{Feature, FeatureId};
use crate::{features, theme};

pub const ID: FeatureId = FeatureId("spike-lab");

pub struct Lab;

impl Feature for Lab {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "확인 창"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        open(cx)
    }
}

fn open(cx: &mut App) -> Result<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds {
            origin: point(px(120.), px(200.)),
            size: size(px(820.), px(620.)),
        })),
        titlebar: Some(TitlebarOptions {
            title: Some("TWeak 스파이크 확인".into()),
            ..Default::default()
        }),
        window_min_size: Some(size(px(800.), px(600.))),
        ..Default::default()
    };
    let (handle, _) = gpui_kit::open_window(options, cx, |window, cx| {
        cx.new(|cx| LabView::new(window, cx))
    })?;
    Ok(handle)
}

struct DailyRevenue {
    day: &'static str,
    seed: f64,
}

const SAMPLE: [DailyRevenue; 7] = [
    DailyRevenue {
        day: "11/23",
        seed: 1.2,
    },
    DailyRevenue {
        day: "11/24",
        seed: 0.8,
    },
    DailyRevenue {
        day: "11/25",
        seed: 2.4,
    },
    DailyRevenue {
        day: "11/26",
        seed: 1.6,
    },
    DailyRevenue {
        day: "11/27",
        seed: 3.1,
    },
    DailyRevenue {
        day: "11/28",
        seed: 2.2,
    },
    DailyRevenue {
        day: "11/29",
        seed: 2.9,
    },
];

struct LabView {
    input: Entity<InputState>,
}

impl LabView {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("한글로 입력해 보세요 (예: 어밴던로드 10회)")
        });
        Self { input }
    }
}

impl Render for LabView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let typed = self.input.read(cx).value();
        let chars = typed.chars().count();

        div()
            .size_full()
            .flex()
            .flex_col()
            .gap_4()
            .p_6()
            .bg(theme::panel_glass())
            .text_color(theme::text_primary())
            .child(section_title("1. 한글 IME 입력"))
            .child(Input::new(&self.input).no_menu())
            .child(
                div()
                    .text_sm()
                    .text_color(theme::text_secondary())
                    .child(format!("입력 값: \"{typed}\" ({chars}자)")),
            )
            .child(section_title("2. 차트 · 최근 7일 SEED 수익 (샘플)"))
            .child(
                div().h(px(220.)).child(
                    BarChart::new(SAMPLE.iter())
                        .band(|d: &&DailyRevenue| d.day)
                        .value(|d: &&DailyRevenue| d.seed)
                        .fill(|_: &&DailyRevenue, _, _, _| theme::revenue())
                        .label(|d: &&DailyRevenue| format!("{:.1}억", d.seed)),
                ),
            )
            .child(section_title("3. WebView2 창"))
            .child(
                div().flex().gap_2().child(
                    Button::new("open-webview")
                        .primary()
                        .label("WebView2 창 열기")
                        .on_click(|_, _, cx| {
                            commands::run(Command::OpenFeature(features::webview::ID), cx)
                        }),
                ),
            )
    }
}

fn section_title(text: &'static str) -> impl IntoElement {
    div()
        .text_base()
        .font_weight(FontWeight::BOLD)
        .text_color(theme::brand())
        .child(text)
}
