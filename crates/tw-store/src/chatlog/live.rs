//! 실시간 읽기 (기존 `chatLogManager.ts`의 `watchLog` 안 `parse`·`bufferPartial`·`finishRow`·`readNow`).

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use tw_core::files::FileIdentity;

use super::LogBoundary;
use super::reader::{CHAT_LOG_HEADER_BYTES, is_latin1_js_space, sample_boundary};
use crate::logfiles::{ChatLogEncoding, probe_encoding};

const CHUNK_BYTES: u64 = 256 * 1024;
const READ_SLICE: Duration = Duration::from_millis(12);
const READ_MAX_LINES: usize = 32;
const READ_MAX_BYTES: u64 = 1024 * 1024;
const MAX_ROW_BYTES: u64 = 1024 * 1024;

/// 읽기 한 번의 지점 (감시 북마크용).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ReadPoint<'a> {
    /// 마지막 완전한 줄의 끝
    pub completed: u64,
    pub identity: &'a str,
    pub unassigned_until: u64,
    pub encoding_confirmed: bool,
    /// 나눠 읽어서 남은 것이 있다
    pub yielded: bool,
}

/// 읽은 줄을 받는 쪽 (정규화·파서·프로필 기록·감시 북마크).
pub trait LiveLineSink {
    /// 파일을 열기 전 (밀린 정규화 줄을 먼저 처리한다).
    fn start(&mut self) -> io::Result<()> {
        Ok(())
    }
    /// 디코딩한 물리 줄 (끝의 `\r` 하나는 뺀다)과 원본 위치 `[start, end)`(개행 포함).
    /// 실패하면 이 줄 앞에서 읽기를 멈춘다(다음 읽기가 이 줄부터 다시 읽는다).
    fn line(&mut self, line: &str, start: u64, end: u64, unassigned: bool) -> io::Result<()>;
    /// 물리 줄 하나를 마친 뒤 (건너뛴 줄 포함). 여기서 실패하면 읽기를 멈춘다(위치는 이미 그 줄 뒤다).
    fn row_done(&mut self) -> io::Result<()> {
        Ok(())
    }
    /// 파일이 바뀌어 처음부터 다시 읽는다. 정규화 대기와 이전 내용 기준의 읽은 범위를 버린다.
    fn replaced(&mut self) {}
    /// 파일 확인 뒤, 줄을 읽기 전.
    fn begin(&mut self, _file: &mut File, _point: &ReadPoint) -> io::Result<()> {
        Ok(())
    }
    /// 읽기를 마친 뒤 (경계를 정한 다음).
    fn finish(&mut self, _file: &mut File, _point: &ReadPoint) -> io::Result<()> {
        Ok(())
    }
}

/// 이 크기까지만 읽는다 (과거 로그 동기화 인계). 그 사이 파일이 바뀌었으면 오류.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadLimit {
    pub size: u64,
    pub identity: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LiveReadOptions {
    /// 개행 없이 `</br>`로 끝난 마지막 줄도 닫힌 줄로 본다
    pub flush_closed: bool,
    /// 끝나지 않은 줄을 미배정 구간으로 둔다
    pub protect_incomplete: bool,
    /// 줄 수·byte·시간 조각으로 나눠 읽는다
    pub bounded: bool,
    pub limit: Option<ReadLimit>,
    /// 이번에 읽는 줄은 소유자를 확정할 수 없다 (게임 프로세스 확인 전, 세션 경계)
    pub unassigned: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LiveReadOutcome {
    /// 마지막 완전한 줄 뒤의 경계 (감시 북마크)
    pub checkpoint: LogBoundary,
    pub start: u64,
    pub end: u64,
    /// 나눠 읽어서 남은 것이 있다 (곧 이어 읽는다)
    pub yielded: bool,
    /// 파일이 바뀌어 처음부터 다시 읽었다
    pub replaced: bool,
}

/// 크기와 정체만 보려고 연다. 내용을 읽으려고 열면 파일이 바뀔 때마다 백신이 검사해 약 5ms가 걸린다.
pub(crate) fn open_attributes(path: &Path) -> io::Result<File> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_READ_ATTRIBUTES: u32 = 0x80;
        std::fs::OpenOptions::new()
            .access_mode(FILE_READ_ATTRIBUTES)
            .open(path)
    }
    #[cfg(not(windows))]
    File::open(path)
}

/// 다음 읽기에 다시 쓰려고 열어 둔 파일과 그 정체. 복사한 읽기 상태는 새로 연다.
#[derive(Debug, Default)]
struct KeptFile(Option<(File, String)>);

impl Clone for KeptFile {
    fn clone(&self) -> Self {
        Self(None)
    }
}

/// 한 파일의 실시간 읽기 상태.
#[derive(Clone, Debug)]
pub struct LiveLogReader {
    path: PathBuf,
    kept: KeptFile,
    position: u64,
    completed: u64,
    boundary: Option<LogBoundary>,
    last_checkpoint: Option<LogBoundary>,
    partial: Option<Vec<u8>>,
    unassigned_until: u64,
    encoding_confirmed: bool,
    encoding_header: Option<Vec<u8>>,
    encoding_header_length: u64,
    flush_closed_line: bool,
    /// 지금 디코딩 인코딩 (파일이 바뀌면 EUC-KR로 돌아간다)
    pub encoding: ChatLogEncoding,
    /// 과거 복원 파서처럼 바뀐 파일을 다시 읽으면 안 되는 경우
    pub fail_on_replace: bool,
    /// 나눠 읽기의 시간 조각 (없으면 줄 수·byte로만 나눈다)
    pub slice: Option<Duration>,
}

impl LiveLogReader {
    /// `start_offset`부터 읽는다. `previous`(저장한 북마크)가 있으면 그 경계가 그대로인지 확인한다.
    pub fn new(
        path: &Path,
        start_offset: u64,
        flush_closed_line: bool,
        previous: Option<LogBoundary>,
        encoding: ChatLogEncoding,
    ) -> Self {
        LiveLogReader {
            path: path.to_path_buf(),
            kept: KeptFile::default(),
            position: start_offset,
            completed: start_offset,
            unassigned_until: previous
                .as_ref()
                .and_then(|b| b.unassigned_until)
                .unwrap_or(0),
            encoding_confirmed: previous
                .as_ref()
                .and_then(|b| b.encoding_confirmed)
                .unwrap_or(start_offset > 0),
            boundary: previous.clone(),
            last_checkpoint: previous,
            partial: None,
            encoding_header: None,
            encoding_header_length: 0,
            flush_closed_line,
            encoding,
            fail_on_replace: false,
            slice: Some(READ_SLICE),
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// 마지막 완전한 줄 뒤의 경계.
    pub fn checkpoint(&self) -> Option<&LogBoundary> {
        self.last_checkpoint.as_ref()
    }

    /// 다음에 읽을 위치와 마지막 완전한 줄의 끝.
    pub fn position(&self) -> (u64, u64) {
        (self.position, self.completed)
    }

    /// 마지막으로 읽은 위치의 경계 (다시 연결할 때 확인한다).
    pub fn boundary(&self) -> Option<&LogBoundary> {
        self.boundary.as_ref()
    }

    pub fn encoding_confirmed(&self) -> bool {
        self.encoding_confirmed
    }

    /// 끝나지 않은 줄을 미배정 구간으로 둔다 (기존 `protectPartial`).
    pub fn protect_partial(&mut self) {
        if self.position == self.completed {
            return;
        }
        self.unassigned_until = self.unassigned_until.max(self.position);
        for b in [&mut self.boundary, &mut self.last_checkpoint]
            .into_iter()
            .flatten()
        {
            b.unassigned_until = Some(self.unassigned_until);
        }
    }

    fn parse(
        &mut self,
        bytes: &[u8],
        start: u64,
        end: u64,
        sink: &mut dyn LiveLineSink,
    ) -> io::Result<()> {
        if !self.encoding_confirmed {
            // 빈 파일과 ASCII 머리글이 게임의 첫 한글 줄보다 먼저 올 수 있다.
            if start == self.encoding_header_length && start < CHAT_LOG_HEADER_BYTES {
                let header = self
                    .encoding_header
                    .get_or_insert_with(|| vec![0; CHAT_LOG_HEADER_BYTES as usize]);
                let copied = bytes.len().min(header.len() - start as usize);
                header[start as usize..start as usize + copied].copy_from_slice(&bytes[..copied]);
                self.encoding_header_length = start + copied as u64;
                if self.encoding_header_length < CHAT_LOG_HEADER_BYTES {
                    header[self.encoding_header_length as usize] = b'\n';
                    self.encoding_header_length += 1;
                }
            }
            let declares = start < CHAT_LOG_HEADER_BYTES
                && bytes.windows(7).any(|w| w.eq_ignore_ascii_case(b"charset"));
            let from_header = match (&self.encoding_header, declares) {
                (Some(h), true) => probe_encoding(&h[..self.encoding_header_length as usize]),
                _ => None,
            };
            let detected = from_header.or_else(|| {
                (bytes.iter().any(|b| *b > 127) || declares)
                    .then(|| probe_encoding(bytes))
                    .flatten()
            });
            if let Some(e) = detected {
                self.encoding = e;
                self.encoding_confirmed = true;
                self.encoding_header = None;
            }
        }
        let text = self.encoding.decode(bytes);
        let line = text.strip_suffix('\r').unwrap_or(&text);
        sink.line(line, start, end, start < self.unassigned_until)
    }

    fn buffer_partial(&mut self, bytes: &[u8]) {
        let used = (self.position - self.completed) as usize;
        let size = used + bytes.len();
        if size as u64 > MAX_ROW_BYTES {
            self.partial = None;
            return;
        }
        let partial = self.partial.get_or_insert_with(Vec::new);
        partial.truncate(used);
        partial.resize(used, 0);
        partial.extend_from_slice(bytes);
    }

    fn finish_row(
        &mut self,
        bytes: &[u8],
        end: u64,
        sink: &mut dyn LiveLineSink,
    ) -> io::Result<()> {
        let size = self.position - self.completed + bytes.len() as u64;
        if size <= MAX_ROW_BYTES {
            if self.partial.is_some() {
                self.buffer_partial(bytes);
            }
            let partial = self.partial.take();
            let start = self.completed;
            let parsed = match &partial {
                Some(p) => self.parse(&p[..size as usize], start, end, sink),
                None => self.parse(bytes, start, end, sink),
            };
            if let Err(e) = parsed {
                self.partial = partial;
                return Err(e);
            }
        }
        // 1MiB를 넘는 비정상 줄은 건너뛴다 (위치는 유지한다).
        self.partial = None;
        self.position = end;
        self.completed = end;
        sink.row_done()
    }

    fn boundary_at(&self, file: &mut File, offset: u64, identity: &str) -> io::Result<LogBoundary> {
        Ok(LogBoundary {
            offset,
            identity: identity.to_string(),
            bytes: sample_boundary(file, offset)?,
            unassigned_until: Some(self.unassigned_until),
            encoding_confirmed: Some(self.encoding_confirmed),
        })
    }

    /// 지금 그 경로에 있는 파일. 지난번에 연 것과 같은 파일이면 다시 열지 않는다.
    fn open(&mut self, identity_source: &dyn FileIdentity) -> io::Result<(File, String)> {
        if let Some((file, identity)) = self.kept.0.take()
            && identity_source.identity(&open_attributes(&self.path)?)? == identity
        {
            return Ok((file, identity));
        }
        let file = File::open(&self.path)?;
        let identity = identity_source.identity(&file)?;
        Ok((file, identity))
    }

    /// 열어 둔 파일을 닫는다 (한동안 새 줄이 없을 때).
    pub fn release_file(&mut self) {
        self.kept.0 = None;
    }

    /// 덧붙은 내용을 읽는다 (기존 `readNow`).
    pub fn read(
        &mut self,
        identity_source: &dyn FileIdentity,
        options: &LiveReadOptions,
        sink: &mut dyn LiveLineSink,
    ) -> io::Result<LiveReadOutcome> {
        sink.start()?;
        let (mut file, identity) = self.open(identity_source)?;
        let size = file.metadata()?.len();
        if let Some(limit) = &options.limit
            && (identity != limit.identity
                || size < limit.size
                || sample_boundary(&mut file, limit.size)? != limit.bytes)
        {
            return Err(io::Error::other(
                "처리 중 채팅 로그 파일이 바뀌었습니다. 다시 시도해 주세요.",
            ));
        }
        let end = options.limit.as_ref().map_or(size, |l| l.size);
        // 파일이 이미 다시 커졌어도 이전 읽기 경계의 원문이나 파일 정체가 바뀌면 새로 읽는다.
        let changed = match &self.boundary {
            Some(b) => {
                b.identity != identity
                    || b.offset > size
                    || sample_boundary(&mut file, b.offset)? != b.bytes
            }
            None => false,
        };
        let mut replaced = false;
        if self.position > size || changed {
            if self.fail_on_replace {
                return Err(io::Error::other(
                    "The source of the live log checkpoint has changed",
                ));
            }
            self.position = 0;
            self.completed = 0;
            self.partial = None;
            self.unassigned_until = 0;
            self.encoding = ChatLogEncoding::EucKr;
            self.encoding_confirmed = false;
            self.encoding_header = None;
            self.encoding_header_length = 0;
            replaced = true;
            sink.replaced();
        }
        sink.begin(
            &mut file,
            &ReadPoint {
                completed: self.completed,
                identity: &identity,
                unassigned_until: self.unassigned_until,
                encoding_confirmed: self.encoding_confirmed,
                yielded: false,
            },
        )?;
        if options.unassigned {
            self.unassigned_until = self.unassigned_until.max(end);
        }
        let start = self.position;
        let deadline = options
            .bounded
            .then(|| self.slice.map(|s| Instant::now() + s))
            .flatten();
        let past_deadline = || deadline.is_some_and(|d| Instant::now() >= d);
        let slice_end = if options.bounded {
            end.min(start + READ_MAX_BYTES)
        } else {
            end
        };
        let mut lines_read = 0usize;
        let mut yielded = false;
        'blocks: while self.position < slice_end {
            let chunk_start = self.position;
            let want = CHUNK_BYTES.min(slice_end - self.position) as usize;
            let mut chunk = vec![0; want];
            file.seek(SeekFrom::Start(chunk_start))?;
            let length = file.read(&mut chunk)?;
            if length == 0 {
                break;
            }
            let data = &chunk[..length];
            let mut line_start = 0usize;
            while let Some(i) = data[line_start..].iter().position(|b| *b == b'\n') {
                let index = line_start + i;
                self.finish_row(
                    &data[line_start..index],
                    chunk_start + index as u64 + 1,
                    sink,
                )?;
                line_start = index + 1;
                if options.bounded {
                    lines_read += 1;
                    if lines_read >= READ_MAX_LINES || (lines_read >= 4 && past_deadline()) {
                        yielded = self.position < end;
                        break 'blocks;
                    }
                }
            }
            // 다음 개행까지 위치는 유지하되 비정상 줄은 메모리에 쌓지 않는다.
            if line_start < length {
                self.buffer_partial(&data[line_start..]);
            }
            self.position = chunk_start + length as u64;
            if options.bounded && past_deadline() {
                yielded = self.position < end;
                break;
            }
        }
        yielded |= slice_end < end && self.position == slice_end;
        if !yielded
            && (self.flush_closed_line || options.flush_closed)
            && let Some(partial) = &self.partial
        {
            let row = &partial[..((self.position - self.completed) as usize).min(partial.len())];
            if ends_with_closed_row(&self.encoding.decode(row)) {
                let position = self.position;
                self.finish_row(&[], position, sink)?;
            }
        }
        if !yielded && options.protect_incomplete && self.position > self.completed {
            self.unassigned_until = self.unassigned_until.max(self.position);
        }
        if self.completed >= self.unassigned_until {
            self.unassigned_until = 0;
        }
        if !yielded {
            self.flush_closed_line = false;
        }
        self.boundary = Some(self.boundary_at(&mut file, self.position, &identity)?);
        let checkpoint = self.boundary_at(&mut file, self.completed, &identity)?;
        self.last_checkpoint = Some(checkpoint.clone());
        sink.finish(
            &mut file,
            &ReadPoint {
                completed: self.completed,
                identity: &identity,
                unassigned_until: self.unassigned_until,
                encoding_confirmed: self.encoding_confirmed,
                yielded,
            },
        )?;
        self.kept.0 = Some((file, identity));
        Ok(LiveReadOutcome {
            checkpoint,
            start,
            end: self.position,
            yielded,
            replaced,
        })
    }

    /// 나눠 읽기가 끝날 때까지 이 크기까지 읽는다 (기존 `readTo`).
    /// `unassigned`는 첫 읽기에만 적용한다 (기존 `_unassignedReadPending`은 한 번 읽으면 풀린다).
    pub fn read_to(
        &mut self,
        identity_source: &dyn FileIdentity,
        limit: ReadLimit,
        protect_incomplete: bool,
        unassigned: bool,
        sink: &mut dyn LiveLineSink,
    ) -> io::Result<()> {
        let mut options = LiveReadOptions {
            flush_closed: true,
            protect_incomplete,
            bounded: true,
            limit: Some(limit),
            unassigned,
        };
        while self.read(identity_source, &options, sink)?.yielded {
            options.unassigned = false;
        }
        Ok(())
    }
}

/// 디코딩한 줄이 `</br>` 뒤 공백으로 끝나는지 (`/<\/br>\s*$/i`).
fn ends_with_closed_row(text: &str) -> bool {
    let trimmed = text.trim_end_matches(|c: char| {
        (c.is_ascii() && is_latin1_js_space(c as u8))
            || matches!(
                c,
                '\u{a0}' | '\u{1680}' | '\u{2000}'
                    ..='\u{200a}'
                        | '\u{2028}'
                        | '\u{2029}'
                        | '\u{202f}'
                        | '\u{205f}'
                        | '\u{3000}'
                        | '\u{feff}'
            )
    });
    trimmed.len() >= 5
        && trimmed
            .get(trimmed.len() - 5..)
            .is_some_and(|t| t.eq_ignore_ascii_case("</br>"))
}
