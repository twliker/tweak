//! 기능 계약 — 일일·주간 숙제 체크리스트 (기존 TW-Overlay `modules/contentsChecker.ts`, 프로필 모드)
//!
//! - 완료·제외 상태는 항목의 `completedState[캐릭터 ID]`에 둔다. 프로필 모드에서 캐릭터는 지금 프로필 하나다.
//! - 초기화는 날짜가 아니라 항목별 초기화 규칙의 주기 시작으로 판정한다. 앱이 꺼져 있었어도 다음 검사에서 한 번 초기화한다.
//!   주기 만료는 과거 완료 일지를 취소하거나 오늘 완료로 다시 기록하지 않는다.
//! - 완료·해제는 일지에 기록·취소하고, 주기 장부 기준값과 일지 통계를 함께 갱신한다. 횟수·완료가 그대로인 입력은 아무것도 바꾸지 않는다.
//! - 정렬은 일일끼리, 주간끼리만. 같은 주기 안에서는 분류 이동과 순서 변경을 허용한다.
//! - 자동 감지 기록은 같은 원본 ID를 한 번만 반영하고, 참여 캐릭터가 여럿이면 보류 대기열에 둔다.
//! - 지금은 보정 시계(인터넷 기준)로 판정한다. 채팅 로그 시각(PC 시계)은 같은 보정 시간축으로 옮긴다([`ChecklistClock`]).
//! - 항목은 기존 앱과 같은 JSON(키 순서 포함)으로 다룬다. JS에서 `undefined`가 된 키는 자리를 지키므로 그 자리도 흉내 낸다.
//! - 화면 갱신·다음 초기화 예약·일지 쓰기 재시도는 부르는 쪽 몫이다. 일지 쓰기 실패는 오류로 돌려준다.
//! - 회귀: `tests/checklist_golden.rs` (기존 contentsChecker.ts를 같은 입력으로 돌린 결과와 비교).

mod defaults;
pub(crate) mod model;
mod ops;

use serde_json::{Map, Value};
use tw_core::local_time::LocalOffset;

pub use defaults::{
    DefaultsError, load_default_items, merge_with_defaults, validate_default_items,
};
/// JS `undefined` 자리를 뺀 값 (`JSON.stringify`와 같은 결과).
pub(crate) use model::materialize;
pub use model::{
    DiaryHomeworkStats, ResetEntry, calculate_diary_homework_stats, get_next_homework_reset_at,
    is_pending_homework_expired, merge_homework_completed_state, merge_pending_homework_event,
    pending_candidate_ids, reset_expired_homework_items, resolve_pending_homework_count,
    should_auto_assign_single_candidate,
};
pub use ops::{EditValues, LateProgress};

pub const MAIN_CHAR_ID: &str = "char-main";
pub const DEFAULT_CHAR_NAME: &str = "본캐";

/// 캐릭터 (프로필 모드에서는 지금 프로필).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Character {
    pub id: String,
    pub name: String,
}

/// 체크리스트 원본 (기존 설정의 `contentsCheckerItems`·`characterPresets`·`selectedCharacterId`·`pendingHomeworks`·
/// `lastContentsResetCheck`·`contentsAutoAssignSingleCandidate`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ChecklistState {
    pub items: Vec<Value>,
    pub presets: Vec<Character>,
    pub selected: Option<String>,
    pub pending: Vec<Value>,
    pub last_reset_check: Option<Value>,
    pub auto_assign_single: Option<bool>,
}

/// 오늘 요약에 보일 최근 자동 감지 숙제 (메모리에만 둔다).
#[derive(Clone, Debug, PartialEq)]
pub struct DetectedHomework {
    pub id: String,
    pub count: f64,
    pub timestamp: f64,
}

/// 오늘 요약 한 줄.
#[derive(Clone, Debug, PartialEq)]
pub struct DetectedSummary {
    pub name: String,
    pub current_count: f64,
    pub max_count: f64,
}

/// 체크리스트 시각.
pub trait ChecklistClock {
    /// 보정 시계의 지금 (ms)
    fn now(&self) -> f64;
    /// PC 시계로 적힌 로그 시각을 보정 시간축으로 옮긴다.
    fn to_corrected(&self, local_ms: f64) -> f64;
    /// PC 시계 (`Date.now`)
    fn wall(&self) -> f64;
}

/// 숙제 완료 하나의 정체.
#[derive(Clone, Debug, PartialEq)]
pub struct Completion {
    pub item_id: String,
    pub completed_at: f64,
    pub cycle_start: f64,
}

/// 체크리스트가 쓰는 모험일지 기능 (프로필 모드). 실제 구현은 `DiaryDb`.
pub trait ChecklistDiary {
    fn snapshot_homework_cycle_base(&mut self, item_id: &str, cycle_start: f64, count: f64)
    -> bool;
    fn record_homework_completion(
        &mut self,
        date: &str,
        completion: &Completion,
        name: &str,
        category: &str,
        kind: &str,
    ) -> bool;
    fn cancel_homework_completion(&mut self, completion: &Completion, cancelled_at: f64) -> bool;
    fn remove_homework_log(&mut self, date: &str, content_id: &str) -> bool;
    fn update_homework_stats(&mut self, date: &str, stats: &DiaryHomeworkStats) -> bool;
    fn is_homework_replay_excluded(
        &mut self,
        profile_id: &str,
        item_id: &str,
        timestamp: f64,
    ) -> bool;
    fn record_late_homework_progress(
        &mut self,
        input: &LateProgress,
    ) -> std::result::Result<bool, String>;
}

/// 체크리스트 동작에 필요한 바깥 기능.
pub struct ChecklistEnv<'e> {
    pub clock: &'e dyn ChecklistClock,
    pub local: &'e dyn LocalOffset,
    pub diary: &'e mut dyn ChecklistDiary,
    /// 새 기록이 귀속될 프로필 (대기 재생 제외 판정용)
    pub profile_id: Option<String>,
    /// 새 캐릭터·사용자 숙제 ID (요청 ID가 없을 때)
    pub new_id: &'e mut dyn FnMut(&str) -> String,
}

#[derive(Debug, Clone, PartialEq)]
pub enum ChecklistError {
    /// 일지에 기록하지 못함 (함께 되돌린다)
    DiaryWrite,
    /// 숙제가 삭제됨
    ItemRemoved,
    /// 편집을 연 뒤 다른 곳에서 바뀜
    EditConflict {
        message: String,
        current: Box<EditValues>,
        fields: Vec<usize>,
    },
    /// 지난 주기 기록을 장부에 넣지 못함
    LateProgress(String),
}

impl std::fmt::Display for ChecklistError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ChecklistError::DiaryWrite => f.write_str("숙제 일지 기록을 저장하지 못했습니다."),
            ChecklistError::ItemRemoved => {
                f.write_str("이 숙제가 삭제되었습니다. 입력을 확인해 주세요.")
            }
            ChecklistError::EditConflict { message, .. } => f.write_str(message),
            ChecklistError::LateProgress(m) => f.write_str(m),
        }
    }
}

impl std::error::Error for ChecklistError {}

pub type Result<T> = std::result::Result<T, ChecklistError>;

/// 체크리스트. 원본과 메모리 상태(최근 감지)를 들고 있다.
#[derive(Clone, Debug, Default)]
pub struct Checklist {
    pub state: ChecklistState,
    pub latest_detected: Option<DetectedHomework>,
}

impl Checklist {
    pub fn new(state: ChecklistState) -> Self {
        Checklist {
            state,
            latest_detected: None,
        }
    }

    /// 저장할 항목 JSON (JS `undefined` 자리는 뺀다).
    pub fn items_json(&self) -> Vec<Value> {
        self.state.items.iter().map(model::materialize).collect()
    }

    pub fn pending_json(&self) -> Vec<Value> {
        self.state.pending.iter().map(model::materialize).collect()
    }
}

/// JS 객체 대입처럼 자리를 지키며 넣는다.
pub(crate) fn obj_set(m: &mut Map<String, Value>, k: &str, v: Value) {
    crate::js::set(m, k, v);
}
