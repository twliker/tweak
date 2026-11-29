//! 초기 읽기와 경계 (기존 `chatLogFileReader.ts`).

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;

use tw_core::chat::normalize_chat_log_lines;
use tw_core::files::FileIdentity;

use super::LogBoundary;
use crate::logfiles::{ChatLogEncoding, probe_encoding};

pub const MAX_FULL_CHAT_LOG_BYTES: u64 = 32 * 1024 * 1024;
pub const RECENT_CHAT_LOG_BYTES: u64 = 16 * 1024 * 1024;
pub const CHAT_LOG_HEADER_BYTES: u64 = 64 * 1024;
pub const MAX_RECENT_HISTORY_CHARS: usize = 16 * 1024 * 1024;
pub const TARGET_RECENT_HISTORY_CHARS: usize = 12 * 1024 * 1024;
const BOUNDARY_SCAN_BYTES: u64 = 64 * 1024;
const BOUNDARY_SAMPLE_BYTES: u64 = 256;

/// `start`부터 `length` byte (파일이 짧으면 있는 만큼).
pub(crate) fn read_range(file: &mut File, start: u64, length: u64) -> io::Result<Vec<u8>> {
    let mut buffer = vec![0; length as usize];
    file.seek(SeekFrom::Start(start))?;
    let mut total = 0;
    while total < buffer.len() {
        let n = file.read(&mut buffer[total..])?;
        if n == 0 {
            break;
        }
        total += n;
    }
    buffer.truncate(total);
    Ok(buffer)
}

/// 경계 바로 앞 최대 256byte (기존 `sampleChatLogBoundary`).
pub fn sample_boundary(file: &mut File, offset: u64) -> io::Result<Vec<u8>> {
    let start = offset.saturating_sub(BOUNDARY_SAMPLE_BYTES);
    read_range(file, start, offset - start)
}

/// JS `\s` 중 latin1 안의 글자.
pub(crate) fn is_latin1_js_space(b: u8) -> bool {
    matches!(b, 0x09..=0x0d | 0x20 | 0xa0)
}

/// `</br>` 뒤 공백만 남았는지 (latin1로 본 문자열에 `/<\/br>\s*$/i`).
fn ends_with_br(bytes: &[u8]) -> bool {
    let end = bytes
        .iter()
        .rposition(|b| !is_latin1_js_space(*b))
        .map_or(0, |i| i + 1);
    end >= 5 && bytes[end - 5..end].eq_ignore_ascii_case(b"</br>")
}

fn find_complete_offset(file: &mut File, bounded: u64) -> io::Result<u64> {
    let probe_start = bounded.saturating_sub(32);
    // 마지막 줄만 개행이 없는 파일도 포함한다. 앞 줄의 개행을 먼저 돌려주면 완전한 마지막 줄이 빠진다.
    if ends_with_br(&read_range(file, probe_start, bounded - probe_start)?) {
        return Ok(bounded);
    }
    let mut end = bounded;
    while end > 0 {
        let start = end.saturating_sub(BOUNDARY_SCAN_BYTES);
        let chunk = read_range(file, start, end - start)?;
        if let Some(i) = chunk.iter().rposition(|b| *b == b'\n') {
            return Ok(start + i as u64 + 1);
        }
        end = start;
    }
    Ok(0)
}

/// 이 크기 안에서 마지막으로 완전히 쓰인 물리 줄의 다음 위치 (기존 `findLastCompleteChatLogOffset`).
pub fn find_last_complete_offset(path: &Path, snapshot_size: Option<u64>) -> io::Result<u64> {
    let mut file = File::open(path)?;
    let size = file.metadata()?.len();
    find_complete_offset(&mut file, snapshot_size.unwrap_or(size).min(size))
}

/// 디코딩 결과 (기존 `decodeChatLogBuffer`).
pub fn decode_chat_log_buffer(buffer: &[u8]) -> (String, ChatLogEncoding, bool, bool) {
    let detected = probe_encoding(buffer);
    let encoding = detected.unwrap_or(ChatLogEncoding::EucKr);
    let content = encoding.decode(buffer);
    let damaged = content.contains('\u{FFFD}');
    (content, encoding, detected.is_some(), damaged)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InitialReadOptions {
    pub max_full_read_bytes: u64,
    pub recent_read_bytes: u64,
    pub header_read_bytes: u64,
}

impl Default for InitialReadOptions {
    fn default() -> Self {
        InitialReadOptions {
            max_full_read_bytes: MAX_FULL_CHAT_LOG_BYTES,
            recent_read_bytes: RECENT_CHAT_LOG_BYTES,
            header_read_bytes: CHAT_LOG_HEADER_BYTES,
        }
    }
}

/// 시작 때 읽은 오늘 로그 (기존 `InitialChatLogSnapshot`).
#[derive(Clone, Debug, PartialEq)]
pub struct InitialSnapshot {
    pub lines: Vec<String>,
    pub encoding: ChatLogEncoding,
    pub damaged: bool,
    /// 최근 구간만 읽었는지
    pub limited: bool,
    pub file_size: u64,
    pub boundary: LogBoundary,
}

/// 정상 크기 로그는 전부 읽고, 비정상으로 큰 로그만 날짜 머리글과 최근 구간으로 줄인다 (기존 `readInitialChatLogSnapshot`).
pub fn read_initial_snapshot(
    path: &Path,
    identity: &dyn FileIdentity,
    options: InitialReadOptions,
) -> io::Result<InitialSnapshot> {
    let mut file = File::open(path)?;
    let file_size = file.metadata()?.len();
    let complete = find_complete_offset(&mut file, file_size)?;
    let mut boundary = LogBoundary {
        offset: complete,
        identity: identity.identity(&file)?,
        bytes: sample_boundary(&mut file, complete)?,
        unassigned_until: None,
        encoding_confirmed: None,
    };
    if file_size <= options.max_full_read_bytes {
        let (content, encoding, confirmed, damaged) =
            decode_chat_log_buffer(&read_range(&mut file, 0, complete)?);
        let (encoding, confirmed) = if complete == 0 {
            let head = read_range(&mut file, 0, options.header_read_bytes.min(file_size))?;
            let (_, e, c, _) = decode_chat_log_buffer(&head);
            (e, c)
        } else {
            (encoding, confirmed)
        };
        boundary.encoding_confirmed = Some(complete > 0 && confirmed);
        let lines: Vec<&str> = content.split('\n').collect();
        return Ok(InitialSnapshot {
            lines: normalize_chat_log_lines(&lines),
            encoding,
            damaged,
            limited: false,
            file_size,
            boundary,
        });
    }
    let prefix_length = options.header_read_bytes.min(complete);
    let recent_start = prefix_length.max(complete.saturating_sub(options.recent_read_bytes));
    let prefix = read_range(&mut file, 0, prefix_length)?;
    let recent = read_range(&mut file, recent_start, complete - recent_start)?;
    // ASCII뿐인 머리글만으로 인코딩을 단정하지 않도록 최근 표본도 함께 본다.
    let mut probe = prefix.clone();
    probe.push(b'\n');
    probe.extend_from_slice(&recent);
    let (_, encoding, confirmed, _) = decode_chat_log_buffer(&probe);
    boundary.encoding_confirmed = Some(confirmed);
    let prefix_text = encoding.decode(&prefix);
    let recent_text = encoding.decode(&recent);
    // 최근 표본은 글자나 HTML 줄 가운데서 시작할 수 있으므로 첫 불완전 줄을 버린다.
    let recent_text = match recent_text.find('\n') {
        Some(i) => &recent_text[i + 1..],
        None => "",
    };
    let mut prefix_lines: Vec<&str> = prefix_text.split('\n').collect();
    if prefix_length < complete {
        prefix_lines.pop();
    }
    let header_lines: Vec<String> = prefix_lines
        .into_iter()
        .take(25)
        .map(String::from)
        .collect();
    let recent_lines: Vec<&str> = recent_text.split('\n').collect();
    let damaged =
        header_lines.iter().any(|l| l.contains('\u{FFFD}')) || recent_text.contains('\u{FFFD}');
    let mut lines = header_lines;
    lines.extend(normalize_chat_log_lines(&recent_lines));
    Ok(InitialSnapshot {
        lines,
        encoding,
        damaged,
        limited: true,
        file_size,
        boundary,
    })
}

/// 이력 줄 다듬은 결과 (기존 `trimRecentChatLogLines`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrimmedLines {
    pub lines: Vec<String>,
    pub removed_count: usize,
    pub total_chars: usize,
}

/// JS 문자열 길이 (UTF-16 단위).
fn js_len(s: &str) -> usize {
    s.encode_utf16().count()
}

/// 글자 수 상한을 넘으면 앞에서부터 목표 아래로 줄인다 (글자 수는 JS 문자열 길이 + 줄바꿈 1).
pub fn trim_recent_lines(lines: &[String], max_chars: usize, target_chars: usize) -> TrimmedLines {
    let mut total: usize = lines.iter().map(|l| js_len(l) + 1).sum();
    if total <= max_chars {
        return TrimmedLines {
            lines: lines.to_vec(),
            removed_count: 0,
            total_chars: total,
        };
    }
    let target = max_chars.min(target_chars);
    let mut removed = 0;
    while removed < lines.len() && total > target {
        total -= js_len(&lines[removed]) + 1;
        removed += 1;
    }
    TrimmedLines {
        lines: lines[removed..].to_vec(),
        removed_count: removed,
        total_chars: total,
    }
}
