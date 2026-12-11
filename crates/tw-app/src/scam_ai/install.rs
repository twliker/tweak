//! AI 모델·llama-server 받기·확인·설치 (규칙은 [`tw_core::scam_model`]). 모두 끝날 때까지 멈추므로 뒤 스레드에서 부른다.
//!
//! - 받기: 허용 호스트의 `https`만, 넘어가기 5번까지. `.part`에 쓰며 SHA-256을 세고, 크기·해시가 맞으면 디스크에 쓴 뒤 이름을 바꾼다.
//! - 서버 설치: ZIP을 받아 따로 만든 폴더(`bin-install-*`)에 풀고, 파일 수·크기 한도와 바로가기(링크) 없음을 확인한 뒤
//!   `.exe`·`.dll`만 골라 설치 목록을 쓴다. 설치 기록을 남기고 `bin`을 바꿔 넣는다(전 것은 `bin-previous-*`).
//! - 시작할 때 [`recover`]가 남은 설치 기록으로 바꿔 넣기를 마치거나 되돌린다.

use std::fs::{self, File};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use serde_json::Value;
use sha2::{Digest, Sha256};
use tw_core::scam_model::{
    self, Asset, Catalog, InstalledFile, JOURNAL_FILE, Journal, MANIFEST_FILE, MAX_EXTRACT_BYTES,
    MAX_EXTRACT_ENTRIES, MAX_REDIRECTS, PREVIOUS_PREFIX, SERVER_EXE, STAGING_PREFIX, STAMP_FILE,
};

use super::AiHost;
use crate::web::Web;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn hash_file(path: &Path) -> Result<String, String> {
    let mut file = File::open(path).map_err(|e| e.to_string())?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    loop {
        let n = std::io::Read::read(&mut file, &mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(hex(&hasher.finalize()))
}

fn mtime_ms(path: &Path) -> Option<i64> {
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    Some(
        modified
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_millis() as i64,
    )
}

fn write_json_atomic(path: &Path, value: &Value) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let temp = path.with_extension("json.tmp");
    let mut file = File::create(&temp).map_err(|e| e.to_string())?;
    file.write_all(
        serde_json::to_string_pretty(value)
            .unwrap_or_default()
            .as_bytes(),
    )
    .and_then(|_| file.sync_all())
    .map_err(|e| e.to_string())?;
    drop(file);
    fs::rename(&temp, path).map_err(|e| e.to_string())
}

fn read_json(path: &Path) -> Option<Value> {
    let meta = fs::metadata(path).ok()?;
    if !meta.is_file() || meta.len() > 1024 * 1024 {
        return None;
    }
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}

/// 데이터 폴더 안 AI 파일 자리
#[derive(Clone, Debug)]
pub struct AiFiles {
    pub data_dir: PathBuf,
    pub catalog: Catalog,
}

impl AiFiles {
    pub fn model_path(&self) -> PathBuf {
        self.data_dir
            .join("models")
            .join(&self.catalog.model.file_name)
    }

    pub fn bin_dir(&self) -> PathBuf {
        self.data_dir.join("bin")
    }

    pub fn server_exe(&self) -> PathBuf {
        self.bin_dir().join(SERVER_EXE)
    }

    /// 모델 파일 크기가 맞나 (해시는 [`Self::verify_model`])
    pub fn model_plausible(&self) -> bool {
        fs::metadata(self.model_path())
            .is_ok_and(|m| m.is_file() && m.len() == self.catalog.model.size)
    }

    pub fn server_present(&self) -> bool {
        self.server_exe().is_file()
    }

    fn manifest(&self, variant: &str) -> Result<Vec<InstalledFile>, String> {
        let value = read_json(&self.bin_dir().join(MANIFEST_FILE))
            .ok_or("llama-server 설치 manifest가 유효하지 않습니다.")?;
        scam_model::parse_manifest(&value, variant, &self.catalog)
    }

    /// 설치 목록이 맞고 파일 크기가 모두 같나
    pub fn server_ready(&self, variant: &str) -> bool {
        self.manifest(variant).is_ok_and(|files| {
            files.iter().all(|f| {
                fs::metadata(self.bin_dir().join(&f.name))
                    .is_ok_and(|m| m.is_file() && m.len() == f.size)
            })
        })
    }

    /// 설치한 파일의 해시까지 확인한다 (서버를 처음 띄우기 전).
    pub fn verify_server(&self, variant: &str) -> Result<(), String> {
        for f in self.manifest(variant)? {
            let path = self.bin_dir().join(&f.name);
            let size = fs::metadata(&path).map(|m| m.len()).unwrap_or(u64::MAX);
            if size != f.size || hash_file(&path)? != f.sha256 {
                return Err(format!("llama-server 파일 무결성 검증 실패: {}", f.name));
            }
        }
        Ok(())
    }

    /// 크기·수정 시각이 지난 확인과 같으면 넘어가고, 아니면 다시 해시해 확인 기록을 남긴다.
    pub fn verify_model(&self) -> Result<(), String> {
        let path = self.model_path();
        if !self.model_plausible() {
            return Err("AI 모델 파일 크기가 공식 manifest와 다릅니다.".into());
        }
        let mtime = mtime_ms(&path).unwrap_or_default();
        let stamp = path.with_file_name(STAMP_FILE);
        if read_json(&stamp)
            .is_some_and(|v| scam_model::stamp_matches(&v, &self.catalog.model, mtime))
        {
            return Ok(());
        }
        if hash_file(&path)? != self.catalog.model.sha256 {
            return Err("AI 모델 파일 무결성 검증 실패".into());
        }
        write_json_atomic(&stamp, &scam_model::stamp_value(&self.catalog.model, mtime))
    }
}

/// 받은 바이트를 알린다 (이번 파일에서 새로 받은 양)
pub type OnBytes<'a> = &'a mut dyn FnMut(u64);

/// 파일 하나를 받아 크기·해시를 확인하고 `dest`에 둔다.
pub fn download(
    web: &dyn Web,
    asset: &Asset,
    dest: &Path,
    on_bytes: OnBytes,
) -> Result<(), String> {
    if let Some(dir) = dest.parent() {
        fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let part = dest.with_file_name(format!("{}.part", asset.file_name));
    let result = download_to(web, asset, &part, on_bytes);
    match result {
        Ok(()) => fs::rename(&part, dest).map_err(|e| e.to_string()),
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

fn download_to(web: &dyn Web, asset: &Asset, part: &Path, on_bytes: OnBytes) -> Result<(), String> {
    let mut url = asset.url.clone();
    for _ in 0..=MAX_REDIRECTS {
        scam_model::check_download_url(&url)?;
        let mut file = File::create(part).map_err(|e| e.to_string())?;
        let mut hasher = Sha256::new();
        let mut received = 0u64;
        let mut error: Option<String> = None;
        let head = web.stream(
            "GET",
            &url,
            &[("User-Agent", scam_model::USER_AGENT)],
            None,
            scam_model::DOWNLOAD_TIMEOUT_MS,
            &mut |chunk| {
                received += chunk.len() as u64;
                if received > asset.size {
                    error = Some(format!(
                        "다운로드 크기가 예상보다 큽니다: {}",
                        asset.file_name
                    ));
                    return false;
                }
                if let Err(e) = file.write_all(chunk) {
                    error = Some(e.to_string());
                    return false;
                }
                hasher.update(chunk);
                on_bytes(chunk.len() as u64);
                true
            },
        )?;
        if let Some(e) = error {
            return Err(e);
        }
        if (300..400).contains(&head.status) {
            let location = head
                .location
                .ok_or_else(|| format!("다운로드 주소 이동 정보가 없습니다 ({})", head.status))?;
            url = scam_model::resolve_location(&url, &location);
            continue;
        }
        if !(200..300).contains(&head.status) {
            return Err(format!("다운로드 실패: HTTP {}", head.status));
        }
        if head.content_length.is_some_and(|l| l != asset.size)
            || received != asset.size
            || hex(&hasher.finalize()) != asset.sha256
        {
            return Err(format!(
                "다운로드 파일 무결성 검증 실패: {}",
                asset.file_name
            ));
        }
        return file.sync_all().map_err(|e| e.to_string());
    }
    Err("다운로드 주소 이동이 너무 많습니다.".into())
}

/// 압축을 푼 폴더를 살펴 설치할 `.exe`·`.dll`을 고른다 (나중 ZIP의 같은 이름이 앞 것을 덮는다).
fn collect_binaries(root: &Path) -> Result<Vec<PathBuf>, String> {
    let mut entries = 0usize;
    let mut bytes = 0u64;
    let mut found: Vec<PathBuf> = Vec::new();
    let mut stack = vec![root.to_path_buf()];
    while let Some(dir) = stack.pop() {
        let mut list: Vec<_> = fs::read_dir(&dir)
            .map_err(|e| e.to_string())?
            .filter_map(Result::ok)
            .collect();
        list.sort_by_key(|e| e.file_name());
        for entry in list {
            entries += 1;
            if entries > MAX_EXTRACT_ENTRIES {
                return Err("공식 ZIP 항목 수가 너무 많습니다.".into());
            }
            let meta = fs::symlink_metadata(entry.path()).map_err(|e| e.to_string())?;
            if meta.file_type().is_symlink() {
                return Err("공식 ZIP에 링크가 들어 있습니다.".into());
            }
            if meta.is_dir() {
                stack.push(entry.path());
                continue;
            }
            bytes += meta.len();
            if bytes > MAX_EXTRACT_BYTES {
                return Err("공식 ZIP을 푼 크기가 너무 큽니다.".into());
            }
            let name = entry.file_name().to_string_lossy().into_owned();
            if scam_model::is_safe_binary_name(&name) {
                found.retain(|p| {
                    !p.file_name()
                        .is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case(&name))
                });
                found.push(entry.path());
            }
        }
    }
    Ok(found)
}

/// 이 종류의 llama-server를 받아 설치한다. `stamp`는 임시 폴더 이름에 붙인다.
pub fn install_server(
    web: &dyn Web,
    host: &dyn AiHost,
    files: &AiFiles,
    variant: &str,
    previous_variant: Option<&str>,
    stamp: i64,
    on_bytes: OnBytes,
) -> Result<(), String> {
    let assets = files
        .catalog
        .assets(variant)
        .ok_or_else(|| format!("지원하지 않는 llama-server 변형입니다: {variant}"))?
        .to_vec();
    let data = &files.data_dir;
    let staging = data.join(format!("{STAGING_PREFIX}{stamp}"));
    let result = (|| {
        let _ = fs::remove_dir_all(&staging);
        let extract = staging.join(".extract");
        fs::create_dir_all(&extract).map_err(|e| e.to_string())?;
        for (i, asset) in assets.iter().enumerate() {
            let zip = staging.join(&asset.file_name);
            download(web, asset, &zip, on_bytes)?;
            let dest = extract.join(i.to_string());
            fs::create_dir_all(&dest).map_err(|e| e.to_string())?;
            host.extract_zip(&zip, &dest)?;
            let _ = fs::remove_file(&zip);
        }
        let mut installed = Vec::new();
        for path in collect_binaries(&extract)? {
            let name = path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .into_owned();
            let target = staging.join(&name);
            fs::rename(&path, &target).map_err(|e| e.to_string())?;
            installed.push(InstalledFile {
                size: fs::metadata(&target).map_err(|e| e.to_string())?.len(),
                sha256: hash_file(&target)?,
                name,
            });
        }
        fs::remove_dir_all(&extract).map_err(|e| e.to_string())?;
        let manifest =
            scam_model::manifest_value(variant, &stamp.to_string(), &assets, &installed)?;
        write_json_atomic(&staging.join(MANIFEST_FILE), &manifest)
    })();
    if let Err(e) = result {
        let _ = fs::remove_dir_all(&staging);
        return Err(e);
    }
    swap(files, variant, previous_variant, &staging, stamp)
}

/// 설치 기록을 남기고 `bin`을 바꿔 넣는다.
fn swap(
    files: &AiFiles,
    variant: &str,
    previous_variant: Option<&str>,
    staging: &Path,
    stamp: i64,
) -> Result<(), String> {
    let bin = files.bin_dir();
    let previous = files.data_dir.join(format!("{PREVIOUS_PREFIX}{stamp}"));
    let journal = Journal {
        variant: variant.into(),
        had_previous: bin.exists(),
        previous_variant: previous_variant.map(str::to_string),
        staging_dir: staging.to_string_lossy().into_owned(),
        previous_dir: previous.to_string_lossy().into_owned(),
        target_dir: bin.to_string_lossy().into_owned(),
    };
    let journal_path = files.data_dir.join(JOURNAL_FILE);
    write_json_atomic(&journal_path, &journal.to_value())?;
    if journal.had_previous {
        fs::rename(&bin, &previous)
            .map_err(|e| format!("기존 llama-server를 옮기지 못했습니다: {e}"))?;
    }
    if let Err(e) = fs::rename(staging, &bin) {
        if journal.had_previous {
            let _ = fs::rename(&previous, &bin);
        }
        let _ = fs::remove_file(&journal_path);
        let _ = fs::remove_dir_all(staging);
        return Err(format!("새 llama-server를 넣지 못했습니다: {e}"));
    }
    let _ = fs::remove_file(&journal_path);
    let _ = fs::remove_dir_all(&previous);
    Ok(())
}

/// 남은 설치 기록으로 바꿔 넣기를 마치거나 되돌린다. 남은 임시 폴더도 지운다.
/// 설치된 종류가 기록으로 정해지면 돌려준다.
pub fn recover(files: &AiFiles) -> Option<String> {
    let journal_path = files.data_dir.join(JOURNAL_FILE);
    let mut installed = None;
    if let Some(value) = read_json(&journal_path) {
        match Journal::parse(&value, &files.data_dir, &files.catalog) {
            Ok(j) => {
                let bin = files.bin_dir();
                if files.manifest(&j.variant).is_ok() {
                    installed = Some(j.variant.clone());
                } else if Path::new(&j.previous_dir).is_dir() {
                    let _ = fs::remove_dir_all(&bin);
                    if fs::rename(&j.previous_dir, &bin).is_ok() {
                        installed = j.previous_variant.clone();
                    }
                }
            }
            Err(e) => eprintln!("[SCAM] 설치 기록을 버립니다: {e}"),
        }
    }
    let _ = fs::remove_file(&journal_path);
    if let Ok(list) = fs::read_dir(&files.data_dir) {
        for entry in list.filter_map(Result::ok) {
            let name = entry.file_name().to_string_lossy().into_owned();
            if (name.starts_with(STAGING_PREFIX) || name.starts_with(PREVIOUS_PREFIX))
                && entry.path().is_dir()
            {
                let _ = fs::remove_dir_all(entry.path());
            }
        }
    }
    installed
}

/// 모델을 받아 확인 기록까지 남긴다.
pub fn install_model(web: &dyn Web, files: &AiFiles, on_bytes: OnBytes) -> Result<(), String> {
    download(web, &files.catalog.model, &files.model_path(), on_bytes)?;
    files.verify_model()
}
