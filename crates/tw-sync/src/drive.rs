//! Google Drive 전송 (기존 `profileSyncDrive.ts`).
//!
//! - 앱 전용 숨김 폴더(`appDataFolder`)에서 `twProfileSync=1` 표시가 있는 파일만 본다. 기존 앱과 같은 형식이라 함께 쓸 수 있다.
//! - 이 PC의 파일만 쓴다. 새 파일은 미리 받은 ID로 만들어 응답을 잃어도 두 번 만들지 않고, 기존 파일은 읽은 버전과 ETag가 같을 때만 바꾼다.
//! - 본문이 4KiB를 넘으면 gzip으로 보낸다. 받은 파일은 크기와 형식을 검사하고, 틀리면 그 파일만 보류한다.
//! - 막히는 함수라 백그라운드 스레드에서 부른다. [`GoogleDrive::cancel`] 뒤에는 남은 요청을 보내지 않는다.

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::{Read, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Instant;

use flate2::Compression;
use flate2::read::MultiGzDecoder;
use flate2::write::GzEncoder;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tw_store::profiles::validate::{MAX_DECODED_BYTES, MAX_FILE_BYTES, validate_envelope};
use tw_store::profiles::{parse_sync_json, sync_json};

use crate::SyncError;
use crate::auth::{GoogleAuth, TemporaryFailure};
use crate::clock::TimeSample;
use crate::http::{Http, Request, Response, encode, parse_http_date, query};

const API: &str = "https://www.googleapis.com/drive";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive";
const FIELDS: &str = "id,name,version,md5Checksum,size,trashed,appProperties";
const UPLOADED_FIELDS: &str = "version,md5Checksum";
const MAX_FILES: usize = 1000;
const COMPRESS_OVER: usize = 4096;
const TOO_LARGE: &str = "동기화 파일의 허용 크기를 초과했습니다.";

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DriveFile {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub md5_checksum: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub size: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub trashed: Option<bool>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub app_properties: BTreeMap<String, String>,
}

impl DriveFile {
    pub fn device(&self) -> Option<&str> {
        self.app_properties.get("device").map(String::as_str)
    }

    /// 내용까지 같은 판인지 (판을 모르면 다르다고 본다)
    pub fn same_revision(&self, other: &DriveFile) -> bool {
        self.version.as_deref().is_some_and(|v| !v.is_empty())
            && self.version == other.version
            && self.md5_checksum == other.md5_checksum
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Scan {
    pub files: Vec<DriveFile>,
    pub removed: Vec<String>,
    pub cursor: String,
    /// 변경분이 아니라 전체 목록이다
    pub full: bool,
}

/// 올린 판
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Uploaded {
    pub version: Option<String>,
    pub md5_checksum: Option<String>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Metrics {
    pub requests: u64,
    pub uploaded_bytes: u64,
    pub downloaded_bytes: u64,
}

/// 접근 토큰 공급자
pub trait TokenSource: Send + Sync {
    fn token(&self) -> Result<Option<String>, TemporaryFailure>;
    fn renew(&self, rejected: &str) -> Result<Option<String>, TemporaryFailure>;
    fn invalidate(&self);
}

impl TokenSource for GoogleAuth {
    fn token(&self) -> Result<Option<String>, TemporaryFailure> {
        self.access_token()
    }
    fn renew(&self, rejected: &str) -> Result<Option<String>, TemporaryFailure> {
        self.renew_after_unauthorized(rejected)
    }
    fn invalidate(&self) {
        self.logout();
    }
}

pub type TimeObserver = Box<dyn Fn(TimeSample) + Send + Sync>;

pub struct GoogleDrive {
    http: Arc<dyn Http>,
    tokens: Arc<dyn TokenSource>,
    observe_time: TimeObserver,
    now: Box<dyn Fn() -> i64 + Send + Sync>,
    epoch: AtomicU64,
    requests: AtomicU64,
    uploaded: AtomicU64,
    downloaded: AtomicU64,
}

/// 보낼 본문과 조건을 갖춘 전송. [`GoogleDrive::send_upload`]로 보낸다.
pub struct PreparedUpload {
    request: Request,
    payload: usize,
    epoch: u64,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileList {
    next_page_token: Option<String>,
    files: Option<Vec<DriveFile>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangeList {
    next_page_token: Option<String>,
    new_start_page_token: Option<String>,
    changes: Option<Vec<Change>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Change {
    file_id: String,
    #[serde(default)]
    removed: bool,
    file: Option<DriveFile>,
}

impl GoogleDrive {
    pub fn new(
        http: Arc<dyn Http>,
        tokens: Arc<dyn TokenSource>,
        now: impl Fn() -> i64 + Send + Sync + 'static,
        observe_time: TimeObserver,
    ) -> Self {
        GoogleDrive {
            http,
            tokens,
            observe_time,
            now: Box::new(now),
            epoch: AtomicU64::new(0),
            requests: AtomicU64::new(0),
            uploaded: AtomicU64::new(0),
            downloaded: AtomicU64::new(0),
        }
    }

    /// 진행 중인 작업의 남은 요청을 보내지 않게 한다.
    pub fn cancel(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
    }

    /// 지금 세대. 취소하면 바뀐다. 백그라운드로 넘기기 전에 읽어 함께 넘긴다.
    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::SeqCst)
    }

    pub fn metrics(&self) -> Metrics {
        Metrics {
            requests: self.requests.load(Ordering::Relaxed),
            uploaded_bytes: self.uploaded.load(Ordering::Relaxed),
            downloaded_bytes: self.downloaded.load(Ordering::Relaxed),
        }
    }

    fn execute(&self, epoch: u64, request: &Request, token: &str) -> Result<Response, SyncError> {
        if self.epoch() != epoch {
            return Err(SyncError::cancelled());
        }
        self.requests.fetch_add(1, Ordering::Relaxed);
        let mut request = request.clone();
        request
            .headers
            .push(("Authorization".into(), format!("Bearer {token}")));
        let start = Instant::now();
        let response = self.http.send(&request).map_err(|_| SyncError::offline())?;
        let elapsed = start.elapsed().as_secs_f64() * 1000.0;
        // 캐시에서 온 응답의 시각은 쓰지 않는다.
        let fresh = response
            .header("Age")
            .is_none_or(|a| a.trim().parse::<f64>().is_ok_and(|n| n == 0.0));
        if self.epoch() == epoch
            && fresh
            && let Some(date) = response.header("Date").and_then(parse_http_date)
        {
            (self.observe_time)(TimeSample {
                utc_ms: date as f64 + 500.0 + elapsed / 2.0,
                uncertainty_ms: 500.0 + elapsed / 2.0,
            });
        }
        Ok(response)
    }

    fn request(&self, epoch: u64, request: Request) -> Result<Response, SyncError> {
        let offline = |_: TemporaryFailure| SyncError::offline();
        let Some(token) = self.tokens.token().map_err(offline)? else {
            return Err(SyncError::drive("Google에 다시 로그인해 주세요.", 401));
        };
        let mut response = self.execute(epoch, &request, &token)?;
        if response.status == 401 {
            let Some(token) = self.tokens.renew(&token).map_err(offline)? else {
                self.tokens.invalidate();
                return Err(SyncError::drive(
                    "Google 인증이 만료되었습니다. 다시 로그인해 주세요.",
                    401,
                ));
            };
            response = self.execute(epoch, &request, &token)?;
            if response.status == 401 {
                self.tokens.invalidate();
            }
        }
        if response.ok() {
            return Ok(response);
        }
        let message = match response.status {
            401 => "Google에 다시 로그인해 주세요.".to_string(),
            403 | 429 => {
                "Google 요청 한도 또는 저장공간을 확인해 주세요. 로컬 변경은 보존됩니다.".into()
            }
            412 => "이 PC의 원격 파일이 변경되었습니다. 다시 확인한 뒤 동기화합니다.".into(),
            status => format!("Google 동기화 요청 실패 (HTTP {status})"),
        };
        Err(SyncError::Drive {
            message,
            status: response.status,
            retry_after_ms: self.retry_after(&response),
        })
    }

    /// 서버가 지시한 대기 (초 또는 날짜). 읽을 수 없으면 0.
    fn retry_after(&self, response: &Response) -> f64 {
        response
            .header("Retry-After")
            .map(str::trim)
            .and_then(|text| {
                if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) {
                    text.parse::<f64>().ok().map(|s| s * 1000.0)
                } else {
                    parse_http_date(text).map(|at| (at - (self.now)()) as f64)
                }
            })
            .filter(|ms| ms.is_finite())
            .map_or(0.0, |ms| ms.max(0.0))
    }

    fn get(&self, epoch: u64, url: String) -> Result<Response, SyncError> {
        self.request(
            epoch,
            Request {
                method: "GET",
                url,
                limit: MAX_FILE_BYTES,
                ..Default::default()
            },
        )
    }

    fn bytes(&self, response: Response) -> Result<Vec<u8>, SyncError> {
        let declared = response
            .header("Content-Length")
            .and_then(|t| t.trim().parse::<f64>().ok());
        if declared.is_some_and(|n| n > MAX_FILE_BYTES as f64) {
            return Err(SyncError::InvalidFile(TOO_LARGE.into()));
        }
        if response.overflow {
            return Err(SyncError::InvalidFile(
                "동기화 응답의 허용 크기를 초과했습니다.".into(),
            ));
        }
        self.downloaded
            .fetch_add(response.body.len() as u64, Ordering::Relaxed);
        Ok(response.body)
    }

    fn json<T: DeserializeOwned>(&self, response: Response) -> Result<T, SyncError> {
        serde_json::from_slice(&self.bytes(response)?)
            .map_err(|_| SyncError::msg("Google 응답을 읽지 못했습니다."))
    }

    /// 전체 목록(`cursor`가 없을 때) 또는 그 뒤의 변경. 기준이 만료됐으면 전체를 다시 읽는다.
    pub fn scan(&self, epoch: u64, cursor: Option<&str>) -> Result<Scan, SyncError> {
        let Some(cursor) = cursor.filter(|c| !c.is_empty()) else {
            return self.scan_all(epoch);
        };
        let mut files: Vec<DriveFile> = Vec::new();
        let mut removed = BTreeSet::new();
        let mut seen = HashSet::new();
        let mut page = cursor.to_string();
        let fields =
            format!("nextPageToken,newStartPageToken,changes(fileId,removed,file({FIELDS}))");
        loop {
            let url = format!(
                "{API}/v3/changes?{}",
                query(&[
                    ("pageToken", &page),
                    ("spaces", "appDataFolder"),
                    ("includeRemoved", "true"),
                    ("pageSize", "1000"),
                    ("fields", &fields),
                ])
            );
            let response = match self.get(epoch, url) {
                Err(SyncError::Drive { status: 410, .. }) => return self.scan_all(epoch),
                other => other?,
            };
            let result: ChangeList = self.json(response)?;
            let Some(changes) = result.changes else {
                return Err(SyncError::msg("Google 변경 목록이 올바르지 않습니다."));
            };
            for change in changes {
                let trashed = change
                    .file
                    .as_ref()
                    .is_some_and(|f| f.trashed == Some(true));
                if change.removed || trashed {
                    files.retain(|f| f.id != change.file_id);
                    removed.insert(change.file_id);
                } else if let Some(file) = change.file.filter(is_ours) {
                    removed.remove(&change.file_id);
                    files.retain(|f| f.id != change.file_id);
                    files.push(file);
                }
            }
            if let Some(next) = result.next_page_token.filter(|t| !t.is_empty()) {
                if !seen.insert(next.clone()) {
                    return Err(SyncError::msg("Google 변경 목록의 페이지가 반복됩니다."));
                }
                page = next;
                continue;
            }
            let Some(cursor) = result.new_start_page_token.filter(|t| !t.is_empty()) else {
                return Err(SyncError::msg("Google 변경 확인 기준이 비어 있습니다."));
            };
            return Ok(Scan {
                files,
                removed: removed.into_iter().collect(),
                cursor,
                full: false,
            });
        }
    }

    fn scan_all(&self, epoch: u64) -> Result<Scan, SyncError> {
        // 목록을 읽는 동안의 변경을 놓치지 않게 기준을 먼저 받는다.
        let start: Value = self.json(self.get(
            epoch,
            format!("{API}/v3/changes/startPageToken?fields=startPageToken"),
        )?)?;
        let fields = format!("nextPageToken,files({FIELDS})");
        let mut files = Vec::new();
        let mut seen = HashSet::new();
        let mut page: Option<String> = None;
        loop {
            let mut params = vec![
                ("spaces", "appDataFolder"),
                (
                    "q",
                    "trashed=false and appProperties has { key='twProfileSync' and value='1' }",
                ),
                ("fields", &fields),
                ("pageSize", "1000"),
            ];
            if let Some(p) = &page {
                params.push(("pageToken", p));
            }
            let result: FileList =
                self.json(self.get(epoch, format!("{API}/v3/files?{}", query(&params)))?)?;
            let Some(list) = result.files else {
                return Err(SyncError::msg("Google 파일 목록이 올바르지 않습니다."));
            };
            files.extend(
                list.into_iter()
                    .filter(|f| f.trashed != Some(true) && is_ours(f)),
            );
            page = result.next_page_token.filter(|t| !t.is_empty());
            if page.as_ref().is_some_and(|p| !seen.insert(p.clone())) {
                return Err(SyncError::msg("Google 파일 목록의 페이지가 반복됩니다."));
            }
            if files.len() > MAX_FILES {
                return Err(SyncError::msg(
                    "동기화 기기 파일이 너무 많습니다. 기존 데이터는 보존됩니다.",
                ));
            }
            if page.is_none() {
                break;
            }
        }
        let cursor = start["startPageToken"]
            .as_str()
            .filter(|t| !t.is_empty())
            .ok_or_else(|| SyncError::msg("Google 변경 확인 기준을 받지 못했습니다."))?;
        Ok(Scan {
            files,
            removed: Vec::new(),
            cursor: cursor.into(),
            full: true,
        })
    }

    /// 파일 본문을 받아 검사한다.
    pub fn download(&self, epoch: u64, file: &DriveFile) -> Result<Value, SyncError> {
        let too_large = file
            .size
            .as_deref()
            .and_then(|s| s.parse::<f64>().ok())
            .is_some_and(|n| n > MAX_FILE_BYTES as f64);
        if too_large {
            return Err(SyncError::InvalidFile(TOO_LARGE.into()));
        }
        let bytes = self.bytes(self.get(
            epoch,
            format!("{API}/v3/files/{}?alt=media", encode(&file.id)),
        )?)?;
        let value = decode(bytes).ok_or_else(|| {
            SyncError::InvalidFile(
                "동기화 파일이 손상되었거나 압축을 푼 크기가 허용 범위를 초과했습니다.".into(),
            )
        })?;
        validate_envelope(&value).map_err(SyncError::InvalidFile)?;
        if file.device() != value.get("device").and_then(Value::as_str) {
            return Err(SyncError::InvalidFile(
                "동기화 파일의 기기 정보가 일치하지 않습니다.".into(),
            ));
        }
        Ok(value)
    }

    /// 새 파일에 쓸 ID를 미리 받는다.
    pub fn allocate(&self, epoch: u64) -> Result<String, SyncError> {
        let result: Value = self.json(self.get(
            epoch,
            format!("{API}/v3/files/generateIds?count=1&space=appDataFolder&type=files"),
        )?)?;
        result["ids"][0]
            .as_str()
            .filter(|id| {
                (1..=200).contains(&id.len())
                    && id
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
            })
            .map(String::from)
            .ok_or_else(|| SyncError::msg("Google 파일 식별자를 받지 못했습니다."))
    }

    /// 보낼 준비: 본문을 만들고, 있던 파일이면 읽은 판과 같은지 확인한다. 아직 쓰지 않는다.
    pub fn prepare_upload(
        &self,
        epoch: u64,
        id: &str,
        envelope: &Value,
        existing: bool,
        expected_version: Option<&str>,
    ) -> Result<PreparedUpload, SyncError> {
        validate_envelope(envelope).map_err(SyncError::Message)?;
        let text = sync_json(envelope).into_bytes();
        let compressed = text.len() > COMPRESS_OVER;
        let payload = if compressed {
            let mut gz = GzEncoder::new(Vec::new(), Compression::default());
            gz.write_all(&text)
                .and_then(|_| gz.finish())
                .map_err(|e| SyncError::msg(e.to_string()))?
        } else {
            text
        };
        if payload.len() > MAX_FILE_BYTES {
            return Err(SyncError::msg(
                "압축한 동기화 파일이 전송 한도를 초과했습니다. 로컬 데이터는 보존됩니다.",
            ));
        }
        let content_type = if compressed {
            "application/gzip"
        } else {
            "application/json"
        };
        let size = payload.len();
        let request = if existing {
            self.update_request(epoch, id, content_type, payload, expected_version)?
        } else {
            let device = envelope["device"].as_str().unwrap_or_default();
            create_request(id, device, content_type, &payload)?
        };
        Ok(PreparedUpload {
            request,
            payload: size,
            epoch,
        })
    }

    fn update_request(
        &self,
        epoch: u64,
        id: &str,
        content_type: &str,
        payload: Vec<u8>,
        expected_version: Option<&str>,
    ) -> Result<Request, SyncError> {
        let escaped = encode(id);
        let meta: Value = self.json(self.get(
            epoch,
            format!("{API}/v2/files/{escaped}?fields=etag,version"),
        )?)?;
        let etag = meta["etag"]
            .as_str()
            .filter(|e| !e.is_empty())
            .ok_or_else(|| {
                SyncError::msg("원격 파일 버전을 확인하지 못해 업로드하지 않았습니다.")
            })?;
        // 본문을 읽은 판과 지금 받은 ETag가 같은 버전이어야 한다.
        if expected_version.is_none_or(|v| v.is_empty() || meta["version"].as_str() != Some(v)) {
            return Err(SyncError::drive(
                "원격 파일이 변경되어 다시 확인합니다. 로컬 변경은 보존됩니다.",
                412,
            ));
        }
        Ok(Request {
            method: "PUT",
            url: format!("{UPLOAD}/v2/files/{escaped}?uploadType=media&fields={UPLOADED_FIELDS}"),
            headers: vec![
                ("Content-Type".into(), content_type.into()),
                ("If-Match".into(), etag.into()),
            ],
            body: Some(payload),
            limit: 64 * 1024,
        })
    }

    /// 준비한 본문을 보낸다. 보낸 뒤의 응답을 읽지 못해도 실패로 보지 않는다(다음 확인에서 다시 받는다).
    pub fn send_upload(&self, upload: PreparedUpload) -> Result<Uploaded, SyncError> {
        let response = self.request(upload.epoch, upload.request)?;
        self.uploaded
            .fetch_add(upload.payload as u64, Ordering::Relaxed);
        let meta: Value = self.json(response).unwrap_or(Value::Null);
        let text = |k: &str| {
            meta[k]
                .as_str()
                .filter(|t| t.len() <= 200)
                .map(String::from)
        };
        Ok(Uploaded {
            version: text("version"),
            md5_checksum: text("md5Checksum"),
        })
    }
}

/// 새 파일 요청 (`multipart/related`)
fn create_request(
    id: &str,
    device: &str,
    content_type: &str,
    payload: &[u8],
) -> Result<Request, SyncError> {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).map_err(|e| SyncError::msg(e.to_string()))?;
    let hex: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
    let boundary = format!("tw-profile-{hex}");
    let metadata = json!({
        "id": id,
        "name": file_name(device),
        "mimeType": content_type,
        "parents": ["appDataFolder"],
        "appProperties": {"twProfileSync": "1", "device": device},
    });
    let mut body = format!(
        "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{metadata}\r\n--{boundary}\r\nContent-Type: {content_type}\r\n\r\n"
    )
    .into_bytes();
    body.extend_from_slice(payload);
    body.extend_from_slice(format!("\r\n--{boundary}--").as_bytes());
    Ok(Request {
        method: "POST",
        url: format!("{UPLOAD}/v3/files?uploadType=multipart&fields=id,{UPLOADED_FIELDS}"),
        headers: vec![(
            "Content-Type".into(),
            format!("multipart/related; boundary={boundary}"),
        )],
        body: Some(body),
        limit: 64 * 1024,
    })
}

fn is_ours(file: &DriveFile) -> bool {
    file.app_properties
        .get("twProfileSync")
        .is_some_and(|v| v == "1")
}

/// 기기 파일 이름 (기존 앱과 같다)
pub fn file_name(device: &str) -> String {
    format!("tw_overlay_profiles_{device}.json")
}

fn decode(bytes: Vec<u8>) -> Option<Value> {
    let plain = if bytes.starts_with(&[0x1f, 0x8b]) {
        let mut out = Vec::new();
        MultiGzDecoder::new(&bytes[..])
            .take(MAX_DECODED_BYTES as u64 + 1)
            .read_to_end(&mut out)
            .ok()?;
        (out.len() <= MAX_DECODED_BYTES).then_some(out)?
    } else {
        bytes
    };
    parse_sync_json(&String::from_utf8_lossy(&plain)).ok()
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use super::*;
    use crate::auth::testing::Script;
    use crate::http::query_value;

    type TokenResult = Result<Option<String>, TemporaryFailure>;

    struct Tokens {
        first: TokenResult,
        renewed: TokenResult,
        invalidations: AtomicU64,
    }

    impl Tokens {
        fn new(first: TokenResult, renewed: TokenResult) -> Self {
            Tokens {
                first,
                renewed,
                invalidations: AtomicU64::new(0),
            }
        }
    }

    impl TokenSource for Tokens {
        fn token(&self) -> TokenResult {
            self.first.clone()
        }
        fn renew(&self, _: &str) -> TokenResult {
            self.renewed.clone()
        }
        fn invalidate(&self) {
            self.invalidations.fetch_add(1, Ordering::Relaxed);
        }
    }

    struct Setup {
        http: Arc<Script>,
        tokens: Arc<Tokens>,
        samples: Arc<Mutex<Vec<TimeSample>>>,
        drive: GoogleDrive,
    }

    fn setup_with(tokens: Tokens) -> Setup {
        let http = Arc::new(Script::default());
        let tokens = Arc::new(tokens);
        let samples: Arc<Mutex<Vec<TimeSample>>> = Arc::default();
        let s = samples.clone();
        Setup {
            drive: GoogleDrive::new(
                http.clone(),
                tokens.clone(),
                || 0,
                Box::new(move |t| s.lock().unwrap().push(t)),
            ),
            http,
            tokens,
            samples,
        }
    }

    fn setup() -> Setup {
        setup_with(Tokens::new(
            Ok(Some("test-access".into())),
            Ok(Some("test-renewed".into())),
        ))
    }

    fn file(id: &str, device: &str) -> Value {
        json!({"id": id, "name": file_name(device), "version": "1",
            "appProperties": {"twProfileSync": "1", "device": device}})
    }

    fn drive_file(id: &str, device: &str) -> DriveFile {
        serde_json::from_value(file(id, device)).unwrap()
    }

    fn cell(value: Value) -> Value {
        json!({"device": "PC-A", "sequence": 1, "context": {},
            "clock": {"utcMs": 1, "source": "unverified", "uncertaintyMs": null}, "value": value})
    }

    fn envelope() -> Value {
        json!({"format": "tw-overlay-profiles", "version": 1, "device": "PC-A", "sequence": 1,
            "cells": {"[\"profile\",\"uuid-a\",\"name\"]": cell(json!("테스트"))}})
    }

    fn status(e: SyncError) -> u16 {
        match e {
            SyncError::Drive { status, .. } => status,
            other => panic!("{other:?}"),
        }
    }

    fn param(url: &str, name: &str) -> Option<String> {
        query_value(url.split_once('?')?.1, name)
    }

    #[test]
    fn reads_every_page_of_our_files() {
        let s = setup();
        s.http.push(200, r#"{"startPageToken":"start"}"#);
        s.http.push(
            200,
            json!({"nextPageToken": "p2", "files": [file("one", "PC-A"), {"id": "legacy", "name": "tw_overlay_settings.json"}]}).to_string(),
        );
        s.http
            .push(200, json!({"files": [file("two", "PC-B")]}).to_string());
        let scan = s.drive.scan(0, None).unwrap();
        assert!(scan.full);
        assert_eq!(scan.cursor, "start");
        let ids: Vec<_> = scan.files.iter().map(|f| f.id.as_str()).collect();
        assert_eq!(ids, ["one", "two"]);
        let sent = s.http.sent.lock().unwrap().clone();
        assert_eq!(
            param(&sent[1].url, "spaces").as_deref(),
            Some("appDataFolder")
        );
        assert!(param(&sent[1].url, "q").unwrap().contains("twProfileSync"));
        assert_eq!(param(&sent[2].url, "pageToken").as_deref(), Some("p2"));
    }

    #[test]
    fn follows_changes_and_restarts_when_expired() {
        let s = setup();
        s.http.push(
            200,
            json!({"nextPageToken": "c2", "changes": [{"fileId": "one", "file": file("one", "PC-A")}]}).to_string(),
        );
        s.http.push(
            200,
            json!({"newStartPageToken": "end", "changes": [{"fileId": "gone", "removed": true}, {"fileId": "legacy", "file": {"id": "legacy"}}]}).to_string(),
        );
        let scan = s.drive.scan(0, Some("start")).unwrap();
        assert_eq!((scan.cursor.as_str(), scan.full), ("end", false));
        assert_eq!(scan.removed, ["gone"]);
        assert_eq!(scan.files.len(), 1);
        let trashed = |id: &str| {
            let mut f = file(id, "PC-A");
            f["trashed"] = json!(true);
            f
        };
        let changes = json!({"newStartPageToken": "next", "changes": [
            {"fileId": "trashed", "file": file("trashed", "PC-A")},
            {"fileId": "trashed", "file": trashed("trashed")},
            {"fileId": "restored", "file": trashed("restored")},
            {"fileId": "restored", "file": file("restored", "PC-A")},
        ]});
        s.http.push(200, changes.to_string());
        let scan = s.drive.scan(0, Some("end")).unwrap();
        assert_eq!(scan.removed, ["trashed"]);
        assert_eq!(scan.files[0].id, "restored");
        s.http.push(410, "");
        s.http.push(200, r#"{"startPageToken":"reset"}"#);
        s.http.push(200, r#"{"files":[]}"#);
        let scan = s.drive.scan(0, Some("expired")).unwrap();
        assert!(scan.full && scan.cursor == "reset");
        for _ in 0..2 {
            s.http.push(200, r#"{"nextPageToken":"loop","changes":[]}"#);
        }
        let e = s.drive.scan(0, Some("start")).unwrap_err();
        assert!(e.to_string().contains("반복"));
    }

    #[test]
    fn downloads_only_valid_files() {
        let s = setup();
        let f = drive_file("one", "PC-A");
        s.http.push(200, envelope().to_string());
        assert_eq!(s.drive.download(0, &f).unwrap(), envelope());
        let invalid = |f: &DriveFile| match s.drive.download(0, f) {
            Err(SyncError::InvalidFile(m)) => m,
            other => panic!("{other:?}"),
        };
        s.http.push(200, envelope().to_string());
        assert!(invalid(&drive_file("other", "PC-B")).contains("일치"));
        s.http
            .push_with(200, "{}", &[("content-length", "17825792")]);
        assert!(invalid(&f).contains("크기"));
        let mut big = f.clone();
        big.size = Some("17825792".into());
        let before = s.http.count();
        assert!(invalid(&big).contains("크기"));
        assert_eq!(s.http.count(), before);
        s.http.push(200, "{broken");
        assert!(invalid(&f).contains("손상"));
        // 모르는 키는 파일을 막지 않고, 아는 키의 잘못된 값은 그 파일을 보류한다.
        let mut future = envelope();
        future["cells"]["[\"homework\",\"uuid-a\",\"task\",\"futureField\"]"] = cell(json!([1]));
        s.http.push(200, future.to_string());
        assert_eq!(s.drive.download(0, &f).unwrap(), future);
        let mut bad = envelope();
        bad["cells"]["[\"setting\",\"uuid-a\",\"userServer\"]"] = cell(json!("not-a-server"));
        s.http.push(200, bad.to_string());
        invalid(&f);
        // 풀면 한도를 넘는 압축
        let mut gz = GzEncoder::new(Vec::new(), Compression::best());
        gz.write_all(&vec![b'x'; MAX_DECODED_BYTES + 1]).unwrap();
        s.http.push(200, gz.finish().unwrap());
        assert!(invalid(&f).contains("허용 범위"));
    }

    #[test]
    fn creates_with_a_fixed_id_and_updates_only_the_version_it_read() {
        let s = setup();
        s.http.push(200, r#"{"ids":["new-id"]}"#);
        assert_eq!(s.drive.allocate(0).unwrap(), "new-id");
        let up = s
            .drive
            .prepare_upload(0, "new-id", &envelope(), false, None)
            .unwrap();
        let before = s.http.count();
        s.http.push(
            200,
            r#"{"id":"new-id","version":"7","md5Checksum":"md5-7"}"#,
        );
        let done = s.drive.send_upload(up).unwrap();
        assert_eq!(s.http.count(), before + 1);
        assert_eq!(done.version.as_deref(), Some("7"));
        assert_eq!(done.md5_checksum.as_deref(), Some("md5-7"));
        let create = s.http.last();
        let body = String::from_utf8(create.body.unwrap()).unwrap();
        assert_eq!(create.method, "POST");
        assert!(body.contains(r#""id":"new-id""#));
        assert!(body.contains(r#""parents":["appDataFolder"]"#));

        s.http.push(200, r#"{"etag":"\"v1\"","version":"1"}"#);
        let up = s
            .drive
            .prepare_upload(0, "new-id", &envelope(), true, Some("1"))
            .unwrap();
        s.http.push(200, "보낸 뒤의 깨진 응답");
        assert_eq!(s.drive.send_upload(up).unwrap(), Uploaded::default());
        let put = s.http.last();
        assert_eq!(put.method, "PUT");
        assert!(put.headers.contains(&("If-Match".into(), "\"v1\"".into())));

        // 읽은 뒤 다른 판이 올라왔으면 쓰지 않는다
        let before = s.http.count();
        s.http.push(200, r#"{"etag":"\"v2\"","version":"2"}"#);
        let e = s
            .drive
            .prepare_upload(0, "new-id", &envelope(), true, Some("1"))
            .err()
            .unwrap();
        assert_eq!((status(e), s.http.count()), (412, before + 1));
    }

    #[test]
    fn large_bodies_are_compressed_and_read_back() {
        let s = setup();
        let mut large = envelope();
        large["cells"]["[\"tool\",\"uuid-a\",\"buff_presets\"]"] =
            cell(json!("압축할 내용".repeat(5000)));
        s.http.push(200, r#"{"etag":"e","version":"1"}"#);
        let up = s
            .drive
            .prepare_upload(0, "id", &large, true, Some("1"))
            .unwrap();
        s.http.push(200, "{}");
        s.drive.send_upload(up).unwrap();
        let put = s.http.last();
        let gzip = ("Content-Type".to_string(), "application/gzip".to_string());
        assert!(put.headers.contains(&gzip));
        let body = put.body.unwrap();
        assert!(body.len() < large.to_string().len() / 4);
        s.http.push(200, body);
        let back = s.drive.download(0, &drive_file("id", "PC-A")).unwrap();
        assert_eq!(back, large);
        let m = s.drive.metrics();
        assert!(m.requests == 3 && m.uploaded_bytes > 0 && m.downloaded_bytes > 0);
    }

    #[test]
    fn classifies_failures() {
        let s = setup();
        s.http.push(401, "");
        s.http.push(200, r#"{"ids":["x"]}"#);
        assert!(s.drive.allocate(0).is_ok());
        let bearer = (
            "Authorization".to_string(),
            "Bearer test-renewed".to_string(),
        );
        assert!(s.http.last().headers.contains(&bearer));
        s.http.push(401, "");
        s.http.push(401, "");
        assert_eq!(status(s.drive.allocate(0).unwrap_err()), 401);
        assert_eq!(s.tokens.invalidations.load(Ordering::Relaxed), 1);
        let huge = "9".repeat(400);
        for code in [403, 429] {
            for (header, wait) in [
                ("60", 60_000.0),
                ("Thu, 01 Jan 1970 00:00:05 GMT", 5000.0),
                ("invalid", 0.0),
                (huge.as_str(), 0.0),
            ] {
                s.http.push_with(code, "", &[("Retry-After", header)]);
                match s.drive.allocate(0).unwrap_err() {
                    SyncError::Drive {
                        status,
                        retry_after_ms,
                        ..
                    } => assert_eq!((status, retry_after_ms), (code, wait)),
                    other => panic!("{other:?}"),
                }
            }
        }
        // 연결 실패
        assert!(matches!(s.drive.scan(0, None), Err(SyncError::Network(_))));
        // 토큰을 새로 고치지 못한 일시 장애는 로그아웃하지 않는다
        for tokens in [
            Tokens::new(Err(TemporaryFailure), Ok(None)),
            Tokens::new(Ok(Some("a".into())), Err(TemporaryFailure)),
        ] {
            let s = setup_with(tokens);
            s.http.push(401, "");
            assert!(matches!(s.drive.allocate(0), Err(SyncError::Network(_))));
            assert_eq!(s.tokens.invalidations.load(Ordering::Relaxed), 0);
        }
        let s = setup_with(Tokens::new(Ok(Some("a".into())), Ok(None)));
        s.http.push(401, "");
        assert_eq!(status(s.drive.allocate(0).unwrap_err()), 401);
        assert_eq!(s.tokens.invalidations.load(Ordering::Relaxed), 1);
    }

    #[test]
    fn observes_time_and_stops_after_cancel() {
        let s = setup();
        let date = ("Date", "Wed, 04 Nov 2026 00:00:00 GMT");
        s.http.push_with(200, r#"{"ids":["x"]}"#, &[date]);
        s.drive.allocate(0).unwrap();
        let sample = s.samples.lock().unwrap()[0];
        assert!(sample.uncertainty_ms >= 500.0 && sample.utc_ms >= 1_793_750_400_500.0);
        s.http
            .push_with(200, r#"{"ids":["x"]}"#, &[date, ("Age", "100")]);
        s.drive.allocate(0).unwrap();
        assert_eq!(
            s.samples.lock().unwrap().len(),
            1,
            "캐시된 응답은 쓰지 않는다"
        );
        let up = s
            .drive
            .prepare_upload(0, "x", &envelope(), false, None)
            .unwrap();
        s.drive.cancel();
        let before = s.http.count();
        assert!(s.drive.send_upload(up).is_err());
        assert!(s.drive.scan(0, None).is_err());
        assert_eq!(s.http.count(), before, "취소한 뒤에는 보내지 않는다");
    }
}
