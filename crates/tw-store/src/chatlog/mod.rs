//! 기능 계약 — 채팅 로그 파일 읽기 (기존 `modules/chatLogFileReader.ts`, `chatLogManager.ts`의 `watchLog` 읽기 부분)
//!
//! - 초기 읽기([`read_initial_snapshot`]): 정상 크기는 전부, 비정상으로 큰 파일은 날짜 머리글과 최근 구간만 읽는다.
//!   마지막으로 완전히 쓰인 물리 줄까지만 원본으로 삼고, 그 위치의 경계(파일 정체와 앞 256byte)를 함께 준다.
//! - 실시간 읽기([`LiveLogReader`]): 읽은 위치부터 덧붙은 byte를 물리 줄로 나눠 디코딩한 줄과 원본 byte 위치를 넘긴다.
//!   개행이 없는 구간에서도 나눠 읽고(줄 수·byte·시간 조각), 1MiB를 넘는 비정상 줄만 물리 개행까지 건너뛴다.
//!   인코딩이 확정되지 않았으면 머리글·한글 byte로 확정한다. 앞 경계의 파일 정체나 원문이 바뀌면 처음부터 다시 읽는다.
//! - 줄 처리와 감시 북마크는 `pipeline`, 감시 시작·재연결·날짜 교체·중단 복구·프로필 경계는 [`manager`]다.
//! - 파일 정체는 [`tw_core::files::FileIdentity`]로 받는다(기존 북마크와 같은 문자열).
//! - 회귀: `tests/chatlog_golden.rs` (기존 chatLogFileReader·watchLog를 같은 파일 작업으로 돌린 결과와 비교).

mod live;
pub mod manager;
mod pipeline;
mod reader;

pub use live::{
    LiveLineSink, LiveLogReader, LiveReadOptions, LiveReadOutcome, ReadLimit, ReadPoint,
};
pub use pipeline::{
    ChatLogWatch, HANDOFF_PREFIX, LineSource, LiveEnv, LivePipeline, LiveProcessed,
    WATCH_CHECKPOINT_PREFIX, WatchReadOptions, commit_input_boundary, handoff_json, log_file_date,
};
pub use reader::{
    CHAT_LOG_HEADER_BYTES, InitialReadOptions, InitialSnapshot, MAX_FULL_CHAT_LOG_BYTES,
    MAX_RECENT_HISTORY_CHARS, RECENT_CHAT_LOG_BYTES, TARGET_RECENT_HISTORY_CHARS, TrimmedLines,
    decode_chat_log_buffer, find_last_complete_offset, read_initial_snapshot, sample_boundary,
    trim_recent_lines,
};

/// 읽기 경계 (기존 `ChatLogReadBoundary`). 감시 북마크에 저장한다.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogBoundary {
    pub offset: u64,
    pub identity: String,
    /// 경계 바로 앞 최대 256byte
    pub bytes: Vec<u8>,
    /// 이 위치 앞의 줄은 소유자를 확정할 수 없다 (미배정으로 읽는다)
    pub unassigned_until: Option<u64>,
    pub encoding_confirmed: Option<bool>,
}
