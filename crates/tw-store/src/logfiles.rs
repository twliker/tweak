//! 채팅 로그 파일의 정체와 표본 (기존 `logFileIdentity.ts`, `chatLogNormalizer.ts`의 인코딩 판정).
//!
//! - 내용 키 = sha256(로그 날짜, `\0`, 첫 시각 표시 줄의 원본 byte). 경로와 무관해 다른 폴더의 복사본도 같은 파일이다.
//!   첫 64KB 안에 시각 표시 줄이 없으면 없음. 함께 앞부분 표본(최대 4KB 길이와 해시)을 준다.
//! - 구간 끝 표본 = 끝 바로 앞 64byte의 sha256 앞 16자리. 파일이 그 위치보다 짧으면 없음.
//!   "짧아짐(내용이 바뀜)"과 "열지 못함(잠깐 잠금)"을 구분하는 판도 있다.
//! - 인코딩: BOM, `<meta charset>`, 그다음 EUC-KR과 UTF-8로 풀어 시각 표시·날짜 머리글이 많고 깨진 글자가 적은 쪽.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;
use std::sync::LazyLock;

use encoding_rs::{EUC_KR, Encoding, UTF_8};
use regex::Regex;
use sha2::{Digest, Sha256};

const CONTENT_KEY_PROBE_BYTES: u64 = 64 * 1024;
const PREFIX_PROBE_BYTES: usize = 4096;

static TIMESTAMP: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\[\s*[0-9]{1,2}\s*시\s*[0-9]{1,2}\s*분\s*[0-9]{1,2}\s*초\s*\]").unwrap()
});
static SCORE_TIME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"[0-9]+\s*시\s*[0-9]+\s*분\s*[0-9]+\s*초").unwrap());
static SCORE_DATE: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"Date\s*:\s*[0-9]+년\s*[0-9]+월\s*[0-9]+일").unwrap());
static META_CHARSET: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)<meta[^>]+charset\s*=\s*["']?([^\s"'/>]+)"#).unwrap());

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// 채팅 로그 인코딩.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ChatLogEncoding {
    #[default]
    Utf8,
    EucKr,
}

impl ChatLogEncoding {
    fn encoding(self) -> &'static Encoding {
        match self {
            ChatLogEncoding::Utf8 => UTF_8,
            ChatLogEncoding::EucKr => EUC_KR,
        }
    }

    /// 기존 `iconv.decode`: 잘못된 byte는 U+FFFD로 바꾸고, 결과 맨 앞의 BOM(U+FEFF)은 뺀다.
    pub fn decode(self, bytes: &[u8]) -> String {
        let text = self.encoding().decode_without_bom_handling(bytes).0;
        match text.strip_prefix('\u{feff}') {
            Some(rest) => rest.to_string(),
            None => text.into_owned(),
        }
    }
}

fn decoding_score(value: &str) -> i64 {
    let replacement = value.matches('\u{FFFD}').count() as i64 * 20;
    let timestamps = SCORE_TIME.find_iter(value).count().min(20) as i64 * 5;
    let date = if SCORE_DATE.is_match(value) { 30 } else { 0 };
    timestamps + date - replacement
}

fn encoding_probe(buffer: &[u8]) -> Vec<u8> {
    let segment = 32 * 1024;
    if buffer.len() <= segment * 3 {
        return buffer.to_vec();
    }
    let middle = (buffer.len() - segment) / 2;
    let mut out = Vec::with_capacity(segment * 3 + 2);
    out.extend_from_slice(&buffer[..segment]);
    out.push(b'\n');
    out.extend_from_slice(&buffer[middle..(middle + segment).min(buffer.len())]);
    out.push(b'\n');
    out.extend_from_slice(&buffer[buffer.len() - segment..]);
    out
}

/// 확실하지 않으면 `None` (기존 `probeChatLogEncoding`).
pub fn probe_encoding(buffer: &[u8]) -> Option<ChatLogEncoding> {
    if buffer.starts_with(&[0xef, 0xbb, 0xbf]) {
        return Some(ChatLogEncoding::Utf8);
    }
    let header: String = buffer[..buffer.len().min(64 * 1024)]
        .iter()
        .map(|&b| b as char)
        .collect();
    if let Some(c) = META_CHARSET.captures(&header) {
        let declared = c[1].to_lowercase();
        if declared == "utf-8" || declared == "utf8" {
            return Some(ChatLogEncoding::Utf8);
        }
        if ["euc-kr", "cp949", "ks_c_5601-1987"].contains(&declared.as_str()) {
            return Some(ChatLogEncoding::EucKr);
        }
    }
    let probe = encoding_probe(buffer);
    let euc = decoding_score(&ChatLogEncoding::EucKr.decode(&probe));
    let utf8 = decoding_score(&ChatLogEncoding::Utf8.decode(&probe));
    if utf8 == euc {
        None
    } else if utf8 > euc {
        Some(ChatLogEncoding::Utf8)
    } else {
        Some(ChatLogEncoding::EucKr)
    }
}

/// 확실하지 않으면 EUC-KR (기존 `detectChatLogEncoding`).
pub fn detect_encoding(buffer: &[u8]) -> ChatLogEncoding {
    probe_encoding(buffer).unwrap_or(ChatLogEncoding::EucKr)
}

fn read_prefix(path: &Path, bytes: u64) -> Option<Vec<u8>> {
    let mut f = File::open(path).ok()?;
    let size = f.metadata().ok()?.len().min(bytes);
    let mut head = vec![0; size as usize];
    f.read_exact(&mut head).ok()?;
    Some(head)
}

/// 파일 정체 (기존 `computeLogIdentity`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogIdentity {
    pub content_key: String,
    pub probe_length: usize,
    pub probe_hash: String,
}

pub fn compute_identity(path: &Path, log_date: &str) -> Option<LogIdentity> {
    let head = read_prefix(path, CONTENT_KEY_PROBE_BYTES)?;
    let encoding = detect_encoding(&head);
    let mut from = 0;
    while let Some(i) = head[from..].iter().position(|&b| b == b'\n') {
        let index = from + i;
        let raw = &head[from..index];
        if TIMESTAMP.is_match(&encoding.decode(raw)) {
            let probe = &head[..head.len().min(PREFIX_PROBE_BYTES)];
            let mut key = Sha256::new();
            key.update(log_date.as_bytes());
            key.update([0u8]);
            key.update(raw);
            return Some(LogIdentity {
                content_key: hex(&key.finalize()),
                probe_length: probe.len(),
                probe_hash: hex(&Sha256::digest(probe)),
            });
        }
        from = index + 1;
    }
    None
}

/// 저장한 앞부분 표본과 같은지. 파일이 그보다 짧으면 다르다.
pub fn matches_prefix(path: &Path, probe_length: usize, probe_hash: &str) -> bool {
    read_prefix(path, probe_length as u64)
        .is_some_and(|head| head.len() == probe_length && hex(&Sha256::digest(&head)) == probe_hash)
}

pub fn file_size(path: &Path) -> Option<u64> {
    std::fs::metadata(path).ok().map(|m| m.len())
}

fn hash_end(f: &mut File, size: u64, end: u64) -> std::io::Result<Option<String>> {
    if size < end {
        return Ok(None);
    }
    let start = end.saturating_sub(64);
    let mut bytes = vec![0; (end - start) as usize];
    f.seek(SeekFrom::Start(start))?;
    f.read_exact(&mut bytes)?;
    Ok(Some(hex(&Sha256::digest(&bytes))[..16].to_string()))
}

/// 구간 끝 표본 (기존 `sampleLogEnd`). 짧거나 못 읽으면 `None`.
pub fn sample_end(path: &Path, end: u64) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    hash_end(&mut f, size, end).ok().flatten()
}

/// 기존 `readLogEndSample`: 열지 못함 `None`, 짧아짐 `Some(None)`.
pub fn read_end_sample(path: &Path, end: u64) -> Option<Option<String>> {
    let mut f = File::open(path).ok()?;
    let size = f.metadata().ok()?.len();
    hash_end(&mut f, size, end).ok()
}

/// 이미 열어 둔 파일에서 [`read_end_sample`].
pub fn read_open_end_sample(f: &mut File, end: u64) -> Option<Option<String>> {
    let size = f.metadata().ok()?.len();
    hash_end(f, size, end).ok()
}

/// 여러 구간을 한꺼번에 쓰는 동안 파일마다 한 번만 연다 (기존 `LogFileProbe`).
#[derive(Default)]
pub struct LogFileProbe {
    files: HashMap<String, (Option<File>, Option<u64>)>,
}

impl LogFileProbe {
    fn open(&mut self, path: &str) -> &mut (Option<File>, Option<u64>) {
        self.files
            .entry(path.to_string())
            .or_insert_with(|| match File::open(path) {
                Ok(f) => {
                    let size = f.metadata().ok().map(|m| m.len());
                    (Some(f), size)
                }
                Err(_) => (None, file_size(Path::new(path))),
            })
    }

    pub fn size(&mut self, path: &str) -> Option<u64> {
        self.open(path).1
    }

    pub fn sample_end(&mut self, path: &str, end: u64) -> Option<String> {
        let entry = self.open(path);
        let size = entry.1?;
        let f = entry.0.as_mut()?;
        hash_end(f, size, end).ok().flatten()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_and_samples() {
        let dir = std::env::temp_dir().join(format!("tw-logfiles-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let a = dir.join("a.html");
        let line = "[ 10시 05분 07초 ] 안녕\n";
        std::fs::write(&a, format!("<html><meta charset=\"utf-8\">\n{line}")).unwrap();
        let b = dir.join("b.html");
        // 첫 시각 줄은 같고 앞부분이 다르다 (같은 날짜 파일을 다시 씀).
        std::fs::write(
            &b,
            format!("<html><meta charset=\"utf-8\"><!-- 다시 씀 -->\n{line}"),
        )
        .unwrap();
        let ia = compute_identity(&a, "2026-11-20").unwrap();
        let ib = compute_identity(&b, "2026-11-20").unwrap();
        assert_eq!(ia.content_key, ib.content_key);
        assert!(!matches_prefix(&b, ia.probe_length, &ia.probe_hash));
        let size = file_size(&a).unwrap();
        assert!(sample_end(&a, size).is_some());
        assert_eq!(read_end_sample(&a, size + 1), Some(None));
        assert_eq!(read_end_sample(&dir.join("none"), 1), None);
        let _ = std::fs::remove_dir_all(dir);
    }
}
