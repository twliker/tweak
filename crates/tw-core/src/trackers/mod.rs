//! 채팅 이벤트를 받아 상태를 계산하는 추적기의 순수한 핵심.
//!
//! 기존 TW-Overlay 추적기에서 Electron 창 메시지·설정 읽기·타이머·기록 재생을 뺀 상태 계산만 옮긴다.
//! 현재 시각과 설정 값은 바깥에서 받는다. 만료는 시각 필드로만 들고 있고, 예약·화면 갱신은 앱이 한다.

pub mod abandoned;
pub mod buff_timer;
pub mod digsite;
pub mod efficiency;
pub mod essence;
pub mod reset_cycle;
pub mod supply;
pub mod xp_session;
