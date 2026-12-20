//! 시간이 흐르는 글자(경과·남은 시간, 시각에 따라 바뀌는 표시)를 보이는 동안만 1초마다 다시 그리게 한다.
//!
//! 기록 모델은 값이 바뀔 때만 알리므로, 현재 시각으로 글자를 만드는 화면은 이 시계로 스스로 다시 그린다.
//! 보일 것이 없으면 다시 그리지 않는다(가만히 있을 때 창을 그리는 데 CPU를 쓰지 않게).

use std::time::Duration;

use gpui_kit::{App, Context, Task};

/// `ticking`이 참인 동안 1초마다 화면 `V`를 다시 그린다. 창이 닫히면 끝난다.
pub fn every_second_while<V: 'static>(
    cx: &mut Context<V>,
    ticking: impl Fn(&V, &App) -> bool + 'static,
) -> Task<()> {
    cx.spawn(async move |this, cx| {
        loop {
            cx.background_executor().timer(Duration::from_secs(1)).await;
            let alive = this.update(cx, |view, cx| {
                if ticking(view, cx) {
                    cx.notify();
                }
            });
            if alive.is_err() {
                break;
            }
        }
    })
}
