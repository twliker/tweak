//! 원본 폴더 백업 ZIP.
//!
//! - 원본 폴더 전체를 담는다. 다시 만들 수 있는 Chromium 캐시 폴더와 실행 중에만 쓰는 파일은 뺀다.
//! - 이름은 UTF-8(`/` 구분)이고 Deflate로 압축한다. ZIP64는 쓰지 않는다(파일 하나 4GiB, 항목 65,535개까지).
//! - 읽지 못한 파일(다른 프로그램이 잠금 등)은 빼고 목록으로 돌려준다. 부르는 쪽이 계속할지 정한다.
//! - 다 쓴 뒤에 임시 이름에서 바꾼다. 중간에 실패하면 ZIP을 남기지 않는다.

use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use flate2::Compression;
use flate2::write::DeflateEncoder;
use tw_core::local_time::{LocalOffset, to_local};

use crate::{ImportError, Result};

/// 빼는 최상위 폴더 (Chromium이 다시 만든다, 대소문자 무시).
const SKIP_DIRS: &[&str] = &[
    "Cache",
    "Code Cache",
    "GPUCache",
    "GPUPersistentCache",
    "DawnGraphiteCache",
    "DawnWebGPUCache",
    "GraphiteDawnCache",
    "GrShaderCache",
    "ShaderCache",
    "Crashpad",
];
/// 빼는 최상위 파일 (실행 중에만 쓰는 표시 파일, 맞춤법 사전).
const SKIP_FILES: &[&str] = &["lockfile", "DevToolsActivePort", "SingletonLock"];
const SKIP_SUFFIXES: &[&str] = &[".bdic"];
const MAX_ENTRIES: usize = 65_535;
const MAX_SIZE: u64 = u32::MAX as u64;

/// 만든 백업.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BackupReport {
    pub path: PathBuf,
    pub files: usize,
    pub bytes: u64,
    /// 읽지 못한 파일 (ZIP 안 경로, 사유)
    pub unreadable: Vec<(String, String)>,
}

fn skipped(rel: &[String], is_dir: bool) -> bool {
    let [top] = rel else { return false };
    let eq = |list: &[&str]| list.iter().any(|s| s.eq_ignore_ascii_case(top));
    if is_dir {
        eq(SKIP_DIRS)
    } else {
        eq(SKIP_FILES)
            || SKIP_SUFFIXES
                .iter()
                .any(|s| top.to_ascii_lowercase().ends_with(s))
    }
}

struct Entry {
    name: String,
    crc: u32,
    compressed: u32,
    size: u32,
    offset: u32,
    time: u16,
    date: u16,
    dir: bool,
}

pub(crate) fn dos_time(
    modified: Option<std::time::SystemTime>,
    local: &dyn LocalOffset,
) -> (u16, u16) {
    let ms = modified
        .and_then(|m| m.duration_since(UNIX_EPOCH).ok())
        .map_or(0, |d| d.as_millis() as i64);
    let t = to_local(local, ms);
    if t.year < 1980 {
        return (0, (1 << 5) | 1);
    }
    let time = (t.hour << 11) | (t.minute << 5) | (t.second / 2);
    let date = ((t.year - 1980) << 9) | (t.month << 5) | t.day;
    (time as u16, date as u16)
}

pub(crate) struct Writer<W: Write> {
    out: W,
    written: u64,
    entries: Vec<Entry>,
}

impl<W: Write> Writer<W> {
    pub(crate) fn new(out: W) -> Self {
        Self {
            out,
            written: 0,
            entries: Vec::new(),
        }
    }

    fn put(&mut self, bytes: &[u8]) -> Result<()> {
        self.out.write_all(bytes)?;
        self.written += bytes.len() as u64;
        Ok(())
    }

    fn offset(&self) -> Result<u32> {
        u32::try_from(self.written)
            .map_err(|_| ImportError::TooLarge("백업이 4GiB를 넘습니다.".into()))
    }

    pub(crate) fn add(
        &mut self,
        name: String,
        data: Option<&[u8]>,
        time: (u16, u16),
    ) -> Result<()> {
        if self.entries.len() >= MAX_ENTRIES {
            return Err(ImportError::TooLarge("파일이 너무 많습니다.".into()));
        }
        let (compressed, crc, size) = match data {
            Some(d) => {
                let mut enc = DeflateEncoder::new(Vec::new(), Compression::default());
                enc.write_all(d)?;
                (enc.finish()?, crc32fast::hash(d), d.len() as u64)
            }
            None => (Vec::new(), 0, 0),
        };
        if size > MAX_SIZE || compressed.len() as u64 > MAX_SIZE {
            return Err(ImportError::TooLarge(format!(
                "{name}이(가) 4GiB를 넘습니다."
            )));
        }
        let entry = Entry {
            name,
            crc,
            compressed: compressed.len() as u32,
            size: size as u32,
            offset: self.offset()?,
            time: time.0,
            date: time.1,
            dir: data.is_none(),
        };
        let method: u16 = if entry.dir { 0 } else { 8 };
        let mut h = Vec::with_capacity(30 + entry.name.len());
        h.extend(0x0403_4b50u32.to_le_bytes());
        h.extend(20u16.to_le_bytes());
        h.extend(0x0800u16.to_le_bytes()); // 이름이 UTF-8
        h.extend(method.to_le_bytes());
        h.extend(entry.time.to_le_bytes());
        h.extend(entry.date.to_le_bytes());
        h.extend(entry.crc.to_le_bytes());
        h.extend(entry.compressed.to_le_bytes());
        h.extend(entry.size.to_le_bytes());
        h.extend((entry.name.len() as u16).to_le_bytes());
        h.extend(0u16.to_le_bytes());
        h.extend(entry.name.as_bytes());
        self.put(&h)?;
        self.put(&compressed)?;
        self.entries.push(entry);
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<W> {
        let start = self.offset()?;
        let entries = std::mem::take(&mut self.entries);
        for e in &entries {
            let method: u16 = if e.dir { 0 } else { 8 };
            let mut c = Vec::with_capacity(46 + e.name.len());
            c.extend(0x0201_4b50u32.to_le_bytes());
            c.extend(20u16.to_le_bytes());
            c.extend(20u16.to_le_bytes());
            c.extend(0x0800u16.to_le_bytes());
            c.extend(method.to_le_bytes());
            c.extend(e.time.to_le_bytes());
            c.extend(e.date.to_le_bytes());
            c.extend(e.crc.to_le_bytes());
            c.extend(e.compressed.to_le_bytes());
            c.extend(e.size.to_le_bytes());
            c.extend((e.name.len() as u16).to_le_bytes());
            c.extend([0u8; 8]); // extra, comment, disk, internal attr
            c.extend(if e.dir { 0x10u32 } else { 0 }.to_le_bytes());
            c.extend(e.offset.to_le_bytes());
            c.extend(e.name.as_bytes());
            self.put(&c)?;
        }
        let size = self.offset()? - start;
        let mut end = Vec::with_capacity(22);
        end.extend(0x0605_4b50u32.to_le_bytes());
        end.extend([0u8; 4]);
        end.extend((entries.len() as u16).to_le_bytes());
        end.extend((entries.len() as u16).to_le_bytes());
        end.extend(size.to_le_bytes());
        end.extend(start.to_le_bytes());
        end.extend(0u16.to_le_bytes());
        self.put(&end)?;
        Ok(self.out)
    }
}

fn walk(
    dir: &Path,
    rel: &mut Vec<String>,
    zip: &mut Writer<BufWriter<File>>,
    report: &mut BackupReport,
    local: &dyn LocalOffset,
) -> Result<()> {
    let mut list: Vec<_> = fs::read_dir(dir)?.filter_map(|e| e.ok()).collect();
    list.sort_by_key(|e| e.file_name());
    for item in list {
        let name = item.file_name().to_string_lossy().into_owned();
        rel.push(name);
        let path = item.path();
        let kind = item.file_type()?;
        let zip_name = rel.join("/");
        if kind.is_dir() {
            if !skipped(rel, true) {
                let time = dos_time(item.metadata().ok().and_then(|m| m.modified().ok()), local);
                zip.add(format!("{zip_name}/"), None, time)?;
                walk(&path, rel, zip, report, local)?;
            }
        } else if kind.is_file() && !skipped(rel, false) {
            let read = File::open(&path).and_then(|mut f| {
                let mut buf = Vec::new();
                f.read_to_end(&mut buf)?;
                Ok((buf, f.metadata()?.modified().ok()))
            });
            match read {
                Ok((data, modified)) => {
                    report.bytes += data.len() as u64;
                    report.files += 1;
                    zip.add(zip_name, Some(&data), dos_time(modified, local))?;
                }
                Err(e) => report.unreadable.push((zip_name, e.to_string())),
            }
        }
        rel.pop();
    }
    Ok(())
}

/// `source` 폴더를 `target` ZIP으로 백업한다. `target`이 이미 있으면 덮어쓰지 않고 실패한다.
pub fn backup_folder(
    source: &Path,
    target: &Path,
    local: &dyn LocalOffset,
) -> Result<BackupReport> {
    if target.exists() {
        return Err(ImportError::Io(std::io::Error::new(
            std::io::ErrorKind::AlreadyExists,
            format!("{}이(가) 이미 있습니다.", target.display()),
        )));
    }
    if let Some(parent) = target.parent() {
        fs::create_dir_all(parent)?;
    }
    let partial = target.with_extension("zip.partial");
    let mut report = BackupReport {
        path: target.to_path_buf(),
        ..Default::default()
    };
    let result = (|| -> Result<()> {
        let mut zip = Writer {
            out: BufWriter::new(File::create(&partial)?),
            written: 0,
            entries: Vec::new(),
        };
        walk(source, &mut Vec::new(), &mut zip, &mut report, local)?;
        let mut out = zip.finish()?;
        out.flush()?;
        out.into_inner()
            .map_err(|e| ImportError::Io(e.into_error()))?
            .sync_all()?;
        fs::rename(&partial, target)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result.map(|_| report)
}
