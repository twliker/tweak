//! ZIP에서 파일 하나 읽기 (기존 앱 백업 ZIP의 화면 저장 값용).
//!
//! 중앙 디렉터리로 찾고 저장(0)·Deflate(8)만 읽는다. CRC가 맞아야 한다. ZIP64·암호는 읽지 않는다.

use std::fs;
use std::io::Read;
use std::path::Path;

use flate2::read::DeflateDecoder;

use crate::{ImportError, Result};

const MAX_ENTRY: usize = 64 * 1024 * 1024;

fn bad(m: &str) -> ImportError {
    ImportError::Corrupt(format!("백업 ZIP을 읽지 못했습니다: {m}"))
}

/// `zip`의 `name` 항목 내용. 없으면 `None`.
pub fn read_entry(zip: &Path, name: &str) -> Result<Option<Vec<u8>>> {
    let b = fs::read(zip)?;
    let mut found = None;
    visit(&b, MAX_ENTRY, &mut |entry_name, read| {
        if entry_name == name {
            found = Some(read()?);
            return Ok(false);
        }
        Ok(true)
    })?;
    Ok(found)
}

/// 항목 하나를 읽는 함수 (CRC 확인까지 한다).
pub type ReadEntry<'a> = &'a mut dyn FnMut() -> Result<Vec<u8>>;

/// 모든 항목을 차례로 본다. `f`가 `false`를 돌려주면 멈춘다. 항목 하나는 `max_entry` 바이트까지 읽는다.
/// 디렉터리 항목(`/`로 끝남)도 그대로 넘긴다.
pub fn visit(
    b: &[u8],
    max_entry: usize,
    f: &mut dyn FnMut(&str, ReadEntry) -> Result<bool>,
) -> Result<()> {
    let u16_at = |i: usize| -> Result<usize> {
        Ok(u16::from_le_bytes(
            b.get(i..i + 2)
                .ok_or_else(|| bad("짧은 파일"))?
                .try_into()
                .unwrap(),
        ) as usize)
    };
    let u32_at = |i: usize| -> Result<u32> {
        Ok(u32::from_le_bytes(
            b.get(i..i + 4)
                .ok_or_else(|| bad("짧은 파일"))?
                .try_into()
                .unwrap(),
        ))
    };
    if b.len() < 22 {
        return Err(bad("짧은 파일"));
    }
    let lowest = b.len().saturating_sub(22 + 65_535);
    let end = (lowest..=b.len() - 22)
        .rev()
        .find(|&i| b[i..i + 4] == [0x50, 0x4b, 0x05, 0x06])
        .ok_or_else(|| bad("끝 표시가 없음"))?;
    let count = u16_at(end + 10)?;
    let mut p = u32_at(end + 16)? as usize;
    for _ in 0..count {
        if u32_at(p)? != 0x0201_4b50 {
            return Err(bad("목록이 손상됨"));
        }
        let flags = u16_at(p + 8)?;
        let method = u16_at(p + 10)?;
        let crc = u32_at(p + 16)?;
        let csize = u32_at(p + 20)? as usize;
        let size = u32_at(p + 24)? as usize;
        let (nlen, xlen, clen) = (u16_at(p + 28)?, u16_at(p + 30)?, u16_at(p + 32)?);
        let offset = u32_at(p + 42)? as usize;
        let entry_name = b.get(p + 46..p + 46 + nlen).ok_or_else(|| bad("이름"))?;
        let entry_name = std::str::from_utf8(entry_name).map_err(|_| bad("이름이 UTF-8이 아님"))?;
        p += 46 + nlen + xlen + clen;
        let mut read = || -> Result<Vec<u8>> {
            if flags & 1 != 0 {
                return Err(bad("암호가 걸린 항목"));
            }
            if size > max_entry {
                return Err(bad("항목이 너무 큼"));
            }
            let data_at = offset + 30 + u16_at(offset + 26)? + u16_at(offset + 28)?;
            let raw = b
                .get(data_at..data_at + csize)
                .ok_or_else(|| bad("내용이 잘림"))?;
            let data = match method {
                0 => raw.to_vec(),
                8 => {
                    let mut d = Vec::with_capacity(size);
                    DeflateDecoder::new(raw)
                        .take(max_entry as u64 + 1)
                        .read_to_end(&mut d)
                        .map_err(|_| bad("압축을 풀지 못함"))?;
                    d
                }
                _ => return Err(bad("지원하지 않는 압축 방식")),
            };
            if data.len() != size || crc32fast::hash(&data) != crc {
                return Err(bad("내용 검사 실패"));
            }
            Ok(data)
        };
        if !f(entry_name, &mut read)? {
            break;
        }
    }
    Ok(())
}
