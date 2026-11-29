//! 기능 계약 — 보급품 탈환 암호 안내 (기존 `shared/supplyRecapture.ts`의 `SupplyRun`)
//!
//! - 입장(start)하면 30분 동안 유효한 한 판이 시작된다. 성공·실패(end)는 즉시 초기화한다.
//! - 유효한 판 안에서 암호(order)를 보면 색 순서를 10초 동안 보여 준다. 판 밖의 암호는 무시한다.
//! - 실시간 파서만 연결하며 과거 로그 분석으로 안내를 재생하지 않는다(앱이 지킨다).

pub const RUN_MS: i64 = 30 * 60_000;
pub const ORDER_MS: i64 = 10_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SupplyInstruction {
    Start,
    End,
    Order(Vec<String>),
}

#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct SupplyRun {
    pub expires_at: i64,
    pub order_expires_at: i64,
    pub colors: Vec<String>,
}

impl SupplyRun {
    /// 안내를 반영한다. 화면을 바꿔야 하면 true.
    pub fn observe(&mut self, instruction: &SupplyInstruction, now: i64) -> bool {
        match instruction {
            SupplyInstruction::Start => {
                *self = Self {
                    expires_at: now + RUN_MS,
                    ..Self::default()
                }
            }
            SupplyInstruction::End => *self = Self::default(),
            SupplyInstruction::Order(colors) => {
                if !(now < self.expires_at && self.expires_at - now <= RUN_MS) {
                    return false;
                }
                self.order_expires_at = now + ORDER_MS;
                self.colors = colors.clone();
            }
        }
        true
    }
}
