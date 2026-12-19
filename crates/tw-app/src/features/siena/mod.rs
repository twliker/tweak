//! 시에나의 기운 강화 시뮬레이터 창 (기존 `siena-aura.html`, 계산은 [`tw_core::tools::siena`]).
//!
//! 기능 계약
//! - 탭(증폭·능력치·추가 옵션·통계), 즉시 설정(3·7·10단계, 비용 없음), 초기화, 부위(무기·손목 / 방어구, 바꾸면 초기화).
//! - 왼쪽: 현재 단계, 부여된 능력치 10칸(눌러서 잠금, 최대 단계-1개), 추가 옵션 3칸(3·7·10단계에 열림, 눌러서 고르기).
//! - 가운데: 탭별 동작(증폭 시도·자동 강화 목표, 능력치 재설정·자동 목표, 환류의 서/정환의 서 재설정·자동 목표),
//!   재화 고르기(SEED·ELSO, 통계 탭에서는 숨김), 지금 동작 한 번의 비용, 탭별 누적 비용(추옵은 칸별 비용과
//!   정환의 서 칸별·환류의 서 일괄 비용 초기화).
//! - 오른쪽: 실시간 기록(같은 글이 이어지면 횟수, 최근 200줄), 탭별 기댓값.
//! - 자동은 10ms마다 한 번씩 진행하고, 진행 중에는 다른 동작을 막는다. 자동 단추를 다시 누르면 멈춘다.
//! - 값은 저장하지 않는다(기존과 같다).

mod view;

#[cfg(test)]
mod tests;

use std::time::Duration;

use gpui_kit::*;
use tw_core::tools::siena::{Auto, Currency, EquipType, ExtraKind, Grade, Lcg, Sim, Tab};

use crate::feature::{Feature, FeatureId};

pub const ID: FeatureId = FeatureId("siena-aura");

pub struct SienaAura;

impl Feature for SienaAura {
    fn id(&self) -> FeatureId {
        ID
    }
    fn title(&self) -> &'static str {
        "시에나의 기운 시뮬레이터"
    }
    fn open(&self, cx: &mut App) -> Result<AnyWindowHandle> {
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds {
                origin: point(px(120.), px(60.)),
                size: size(px(1230.), px(930.)),
            })),
            titlebar: crate::window_frame::titlebar("시에나의 기운 시뮬레이터"),
            ..Default::default()
        };
        let (handle, _) = crate::tool_window::open(ID, options, cx, |window, cx| {
            cx.new(|cx| SienaView::new(window, cx))
        })?;
        Ok(handle)
    }
}

/// 기록 시각 (PC 지역 시각 `HH:MM:SS`)
fn now_text() -> String {
    let ms = crate::recording::now_ms();
    let local = tw_core::local_time::to_local(&tw_win32::SystemLocalOffset, ms);
    local.time_text()
}

fn seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(1)
}

pub struct SienaView {
    pub sim: Sim,
    pub rng: Lcg,
    /// 마지막 증폭 결과 (단계 상자 색)
    pub last_amplify: Option<bool>,
    /// 자동 한 걸음 사이 시간
    pub auto_interval: Duration,
    auto_task: Option<Task<()>>,
}

impl SienaView {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        // 기존 `bindEscapeClose`·창의 Esc 처리
        crate::esc_close::bind(window, cx, crate::esc_close::nothing);
        // 개발용 화면 확인: `TWEAK_DIALOG=stats|extra|summary`면 그 탭으로 시작한다.
        if cfg!(debug_assertions) {
            let tab = match std::env::var("TWEAK_DIALOG").as_deref() {
                Ok("stats") => Some(Tab::Stats),
                Ok("extra") => Some(Tab::Extra),
                Ok("summary") => Some(Tab::Summary),
                _ => None,
            };
            if let Some(t) = tab {
                cx.defer_in(window, move |this, _, cx| this.set_tab(t, cx));
            }
        }
        let mut sim = Sim::new();
        sim.clock = now_text;
        Self {
            sim,
            rng: Lcg(seed()),
            last_amplify: None,
            auto_interval: Duration::from_millis(10),
            auto_task: None,
        }
    }

    pub fn running(&self) -> bool {
        self.sim.running().is_some()
    }

    fn edit(&mut self, cx: &mut Context<Self>, f: impl FnOnce(&mut Sim, &mut Lcg)) {
        f(&mut self.sim, &mut self.rng);
        cx.notify();
    }

    pub fn set_tab(&mut self, t: Tab, cx: &mut Context<Self>) {
        self.edit(cx, |s, _| s.set_tab(t));
    }
    pub fn set_equip(&mut self, e: EquipType, cx: &mut Context<Self>) {
        if !self.running() {
            self.last_amplify = None;
        }
        self.edit(cx, |s, _| s.set_equip(e));
    }
    pub fn set_currency(&mut self, c: Currency, cx: &mut Context<Self>) {
        self.edit(cx, |s, _| s.set_currency(c));
    }
    pub fn set_instant_rank(&mut self, n: usize, cx: &mut Context<Self>) {
        self.edit(cx, |s, _| s.set_instant_rank(n));
    }
    pub fn instant_set(&mut self, cx: &mut Context<Self>) {
        self.edit(cx, |s, r| s.instant_set_rank(r));
    }
    pub fn reset(&mut self, cx: &mut Context<Self>) {
        if !self.running() {
            self.last_amplify = None;
        }
        self.edit(cx, |s, _| s.reset());
    }
    pub fn set_target_rank(&mut self, n: usize, cx: &mut Context<Self>) {
        self.edit(cx, |s, _| s.set_target_rank(n));
    }
    pub fn amplify(&mut self, cx: &mut Context<Self>) {
        if let Some(ok) = self.sim.amplify(&mut self.rng) {
            self.last_amplify = Some(ok);
        }
        cx.notify();
    }
    pub fn reset_stats(&mut self, cx: &mut Context<Self>) {
        self.edit(cx, |s, r| s.reset_stats(r));
    }
    pub fn toggle_lock(&mut self, i: usize, cx: &mut Context<Self>) {
        self.edit(cx, |s, _| s.toggle_lock(i));
    }
    pub fn set_stat_target(&mut self, name: &str, grade: Grade, cx: &mut Context<Self>) {
        self.edit(cx, |s, _| s.set_stat_target(name, grade));
    }
    pub fn set_extra_kind(&mut self, k: ExtraKind, cx: &mut Context<Self>) {
        self.edit(cx, |s, _| s.set_extra_kind(k));
    }
    pub fn select_extra(&mut self, i: usize, cx: &mut Context<Self>) {
        self.edit(cx, |s, _| s.select_extra(i));
    }
    pub fn reset_extra(&mut self, cx: &mut Context<Self>) {
        self.edit(cx, |s, r| s.reset_extra(r));
    }
    pub fn set_extra_target(&mut self, group: &str, grade: Grade, cx: &mut Context<Self>) {
        self.edit(cx, |s, _| s.set_extra_target(group, grade));
    }
    pub fn reset_slot_cost(&mut self, i: usize, cx: &mut Context<Self>) {
        self.edit(cx, |s, _| s.reset_slot_single_cost(i));
    }
    pub fn reset_all_cost(&mut self, cx: &mut Context<Self>) {
        self.edit(cx, |s, _| s.reset_all_cost());
    }

    /// 자동 단추: 진행 중이면 멈추고, 아니면 시작한다.
    pub fn auto(&mut self, kind: Auto, cx: &mut Context<Self>) {
        if !self.sim.start_auto(kind) {
            cx.notify();
            return;
        }
        let interval = self.auto_interval;
        cx.notify();
        self.auto_task = Some(cx.spawn(async move |this, cx| {
            loop {
                let more = this
                    .update(cx, |this, cx| {
                        let more = this.sim.auto_step(&mut this.rng);
                        cx.notify();
                        more
                    })
                    .unwrap_or(false);
                if !more {
                    break;
                }
                cx.background_executor().timer(interval).await;
            }
        }));
    }
}

impl Render for SienaView {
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

impl SienaView {
    fn render_body(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        view::render(self, window, cx)
    }
}
