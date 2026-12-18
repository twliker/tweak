//! 강조 표시 (규칙은 [`tw_core::highlight`]). 창마다 가리킬 칸 하나를 [`Flash`]로 깜빡인다.

use std::cell::Cell;
use std::time::Instant;

use gpui_kit::{Styled, Window};

use crate::theme::alpha;

#[derive(Default)]
pub struct Flash(Cell<Option<Instant>>);

impl Flash {
    pub fn start(&self) {
        self.0.set(Some(Instant::now()));
    }

    /// 깜빡이는 중인지
    pub fn active(&self) -> bool {
        self.0.get().is_some()
    }

    /// 지금 켜져 있는지. 깜빡이는 동안은 다음 프레임을 부탁하고, 끝나면 잊는다.
    pub fn lit(&self, window: &mut Window) -> bool {
        let Some(started) = self.0.get() else {
            return false;
        };
        match tw_core::highlight::lit(started.elapsed().as_millis() as i64) {
            Some(on) => {
                window.request_animation_frame();
                on
            }
            None => {
                self.0.set(None);
                false
            }
        }
    }
}

/// 설정 창의 강조 길이 (기존 `pulse-highlight 1.5s ease-in-out 3`)
const PULSE_CYCLE_MS: f32 = 1500.;
const PULSE_CYCLES: f32 = 3.;

impl Flash {
    /// 설정 창 강조: 한 번(1.5초) 안의 진행(0~1). 끝났으면 `None`이고 잊는다.
    pub fn pulse(&self, window: &mut Window) -> Option<f32> {
        let started = self.0.get()?;
        let ms = started.elapsed().as_secs_f32() * 1000.;
        if ms >= PULSE_CYCLE_MS * PULSE_CYCLES {
            self.0.set(None);
            return None;
        }
        window.request_animation_frame();
        Some((ms % PULSE_CYCLE_MS) / PULSE_CYCLE_MS)
    }
}

/// 기존 `@keyframes pulse-highlight`: 0% 보라 .4 테두리·.08 바탕 → 50% #c084fc·.22·0 0 25px .6 빛
/// → 100% 흰 .05 테두리·투명. 단계 사이는 ease-in-out.
pub fn pulse_paint<E: Styled>(el: E, phase: Option<f32>) -> E {
    let Some(p) = phase else {
        return el;
    };
    let ease = |x: f32| x * x * (3. - 2. * x);
    let mix = |a: (u32, f32), b: (u32, f32), k: f32| -> gpui_kit::Hsla {
        let (ca, cb) = (gpui_kit::rgb(a.0), gpui_kit::rgb(b.0));
        gpui_kit::Rgba {
            r: ca.r + (cb.r - ca.r) * k,
            g: ca.g + (cb.g - ca.g) * k,
            b: ca.b + (cb.b - ca.b) * k,
            a: a.1 + (b.1 - a.1) * k,
        }
        .into()
    };
    let (border, bg, glow) = if p < 0.5 {
        let k = ease(p / 0.5);
        (
            mix((0xa855f7, 0.4), (0xc084fc, 1.), k),
            mix((0xa855f7, 0.08), (0xa855f7, 0.22), k),
            (25. * k, 0.6 * k),
        )
    } else {
        let k = ease((p - 0.5) / 0.5);
        (
            mix((0xc084fc, 1.), (0xffffff, 0.05), k),
            mix((0xa855f7, 0.22), (0xa855f7, 0.), k),
            (25. * (1. - k), 0.6 * (1. - k)),
        )
    };
    el.border_color(border)
        .bg(bg)
        .shadow(vec![gpui_kit::BoxShadow {
            color: alpha(0xa855f7, glow.1).into(),
            offset: gpui_kit::point(gpui_kit::px(0.), gpui_kit::px(0.)),
            blur_radius: gpui_kit::px(glow.0),
            spread_radius: gpui_kit::px(0.),
            inset: false,
        }])
}

/// 켜져 있으면 테두리와 바탕을 그 색으로 칠한다.
pub fn paint<E: Styled>(el: E, lit: bool, color: u32) -> E {
    if lit {
        el.border_color(alpha(color, 0.8)).bg(alpha(color, 0.1))
    } else {
        el
    }
}
