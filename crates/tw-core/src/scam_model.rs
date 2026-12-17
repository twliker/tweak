//! 기능 계약 — 사기꾼 탐지 AI 모델·llama-server 준비 규칙 (기존 `scam/modelManager.ts`, `scam/serverManager.ts`)
//!
//! - 모델(Gemma 4 E2B Q4_K_M GGUF)과 llama.cpp 공식 배포 ZIP은 정해 둔 주소·크기·SHA-256과 맞을 때만 쓴다.
//!   받기는 허용한 호스트(GitHub·Hugging Face)의 `https`만, 넘어가기는 5번까지 따른다.
//! - GPU 이름으로 llama-server 종류를 고른다: NVIDIA → CUDA 12.4, AMD·Intel → Vulkan, 없으면 CPU.
//!   사용자가 고른 종류로 다시 설치할 수 있다. 설치한 종류는 이 PC 설정 `scamGpuVariant`(기본 Vulkan)에 남긴다.
//! - 설치 폴더(`bin`)에는 ZIP에서 꺼낸 `.exe`·`.dll`만 두고, 파일마다 크기·SHA-256을 적은 설치 목록(manifest)으로 확인한다.
//!   새 설치는 따로 만든 폴더에서 확인한 뒤 바꿔 넣고, 바꾸는 중 꺼지면 다음 실행에서 설치 기록(journal)으로 마치거나 되돌린다.
//! - 모델 확인은 크기·수정 시각이 같으면 지난 확인 결과(stamp)를 쓴다(3GB를 매번 다시 해시하지 않는다).
//! - 서버는 이 PC(`127.0.0.1:18765`)에서만 듣는다. 응답은 SSE로 받아 글자를 이어 붙인다.

use std::path::Path;

use serde_json::{Value, json};

pub const GPU_VARIANT_KEY: &str = "scamGpuVariant";
pub const DEFAULT_VARIANT: &str = "vulkan";
pub const MODEL_FILE_NAME: &str = "gemma-4-E2B-it-Q4_K_M.gguf";
pub const SERVER_EXE: &str = "llama-server.exe";
pub const MANIFEST_FILE: &str = "server-install.manifest.json";
pub const JOURNAL_FILE: &str = "bin-install-journal.json";
pub const STAMP_FILE: &str = "model-verification.json";
pub const STAGING_PREFIX: &str = "bin-install-";
pub const PREVIOUS_PREFIX: &str = "bin-previous-";
pub const PORT: u16 = 18765;
pub const HEALTH_TIMEOUT_MS: i64 = 60_000;
pub const HEALTH_POLL_MS: u64 = 1_000;
pub const LLM_TIMEOUT_MS: u32 = 120_000;
pub const DOWNLOAD_TIMEOUT_MS: u32 = 120_000;
pub const MAX_REDIRECTS: usize = 5;
pub const USER_AGENT: &str = "TWeak";
/// 압축을 푼 파일 수·크기 한도
pub const MAX_EXTRACT_ENTRIES: usize = 20_000;
pub const MAX_EXTRACT_BYTES: u64 = 4 * 1024 * 1024 * 1024;
pub const ALLOWED_HOSTS: [&str; 6] = [
    "github.com",
    "objects.githubusercontent.com",
    "release-assets.githubusercontent.com",
    "huggingface.co",
    "cdn-lfs.huggingface.co",
    "cas-bridge.xethub.hf.co",
];
/// 고를 수 있는 그래픽카드 (값, 이름)
pub const GPU_CHOICES: [(&str, &str); 4] = [
    ("nvidia", "NVIDIA (CUDA 자동 감지)"),
    ("amd", "AMD GPU (Vulkan)"),
    ("intel", "Intel GPU (Vulkan)"),
    ("none", "GPU 없음 (CPU 전용)"),
];

/// 받을 파일 하나
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Asset {
    pub url: String,
    pub file_name: String,
    pub sha256: String,
    pub size: u64,
}

const LLAMA_BASE: &str = "https://github.com/ggml-org/llama.cpp/releases/download/b8969";

fn llama(file: &str, sha256: &str, size: u64) -> Asset {
    Asset {
        url: format!("{LLAMA_BASE}/{file}"),
        file_name: file.into(),
        sha256: sha256.into(),
        size,
    }
}

/// 받을 파일 목록 (테스트는 작은 가짜 목록을 쓴다)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    pub model: Asset,
    /// (종류, ZIP들)
    pub variants: Vec<(String, Vec<Asset>)>,
}

impl Catalog {
    /// 공식 목록 (기존과 같은 b8969 배포·모델)
    pub fn official() -> Self {
        Self {
            model: Asset {
                url: format!(
                    "https://huggingface.co/unsloth/gemma-4-E2B-it-GGUF/resolve/main/{MODEL_FILE_NAME}?download=true"
                ),
                file_name: MODEL_FILE_NAME.into(),
                sha256: "740185b21d22ceb83a11c3aa62ad5842ef32c70f6096d756bbee85a1e4ec34b8".into(),
                size: 3_106_738_272,
            },
            variants: vec![
                (
                    "cuda-13.1".into(),
                    vec![
                        llama(
                            "llama-b8969-bin-win-cuda-13.1-x64.zip",
                            "b346f07c2b46df1ce600f33d631f22bafca773ad1f9098836a8e65e652c3b12d",
                            134_984_815,
                        ),
                        llama(
                            "cudart-llama-bin-win-cuda-13.1-x64.zip",
                            "f96935e7e385e3b2d0189239077c10fe8fd7e95690fea4afec455b1b6c7e3f18",
                            402_582_216,
                        ),
                    ],
                ),
                (
                    "cuda-12.4".into(),
                    vec![
                        llama(
                            "llama-b8969-bin-win-cuda-12.4-x64.zip",
                            "6dc6a422121fdea08a096d43a9323f817bb6234d9f92ba93d8e137b525760d91",
                            214_546_901,
                        ),
                        llama(
                            "cudart-llama-bin-win-cuda-12.4-x64.zip",
                            "8c79a9b226de4b3cacfd1f83d24f962d0773be79f1e7b75c6af4ded7e32ae1d6",
                            391_443_627,
                        ),
                    ],
                ),
                (
                    "vulkan".into(),
                    vec![llama(
                        "llama-b8969-bin-win-vulkan-x64.zip",
                        "dc696e0808a5f6c5593acefeb384b6b90098124c7b696ebcc4527b8b598db059",
                        34_055_381,
                    )],
                ),
                (
                    "cpu".into(),
                    vec![llama(
                        "llama-b8969-bin-win-cpu-x64.zip",
                        "c2b9a2d7f21fe57d6691b3dcc66d24b2762f74676ed37a0814ab7a810f54cb8f",
                        15_918_693,
                    )],
                ),
            ],
        }
    }

    pub fn assets(&self, variant: &str) -> Option<&[Asset]> {
        self.variants
            .iter()
            .find(|(v, _)| v == variant)
            .map(|(_, a)| a.as_slice())
    }
}

pub fn variant_label(variant: &str) -> &str {
    match variant {
        "cuda-13.1" => "⚡ NVIDIA CUDA 13.x",
        "cuda-12.4" => "⚡ NVIDIA CUDA 12.x",
        "vulkan" => "⚡ Vulkan GPU",
        "cpu" => "🖥 CPU 전용",
        other => other,
    }
}

/// 찾은 그래픽카드
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gpu {
    pub name: String,
    pub variant: &'static str,
}

/// 그래픽카드 이름들로 종류를 고른다 (기존 `detectGpu`: NVIDIA → AMD → Intel 순)
pub fn detect_variant(names: &[String]) -> Gpu {
    let names: Vec<&str> = names
        .iter()
        .map(|n| n.trim())
        .filter(|n| !n.is_empty() && *n != "Name")
        .collect();
    let find = |words: &[&str]| {
        names
            .iter()
            .find(|n| words.iter().any(|w| n.to_lowercase().contains(w)))
            .map(|n| n.to_string())
    };
    if let Some(name) = find(&["nvidia"]) {
        Gpu {
            name,
            variant: "cuda-12.4",
        }
    } else if let Some(name) = find(&["amd", "radeon"]) {
        Gpu {
            name,
            variant: "vulkan",
        }
    } else if let Some(name) = find(&["intel"]) {
        Gpu {
            name,
            variant: "vulkan",
        }
    } else {
        Gpu {
            name: "GPU 없음".into(),
            variant: "cpu",
        }
    }
}

/// 사용자가 고른 그래픽카드의 종류 (기존 `buildGpuResultForUserChoice`)
pub fn variant_for_choice(choice: &str) -> Option<&'static str> {
    match choice {
        "nvidia" => Some("cuda-12.4"),
        "amd" | "intel" => Some("vulkan"),
        "none" => Some("cpu"),
        _ => None,
    }
}

/// 받아도 되는 주소인가 (`https`·허용 호스트)
pub fn check_download_url(url: &str) -> Result<(), String> {
    let rest = url
        .strip_prefix("https://")
        .ok_or("다운로드 URL이 올바르지 않습니다.")?;
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .rsplit('@')
        .next()
        .unwrap_or_default();
    let host = host.split(':').next().unwrap_or_default().to_lowercase();
    if ALLOWED_HOSTS.contains(&host.as_str()) {
        Ok(())
    } else {
        Err(format!("허용되지 않은 다운로드 호스트입니다: {host}"))
    }
}

/// 넘어가기 주소를 절대 주소로
pub fn resolve_location(base: &str, location: &str) -> String {
    let location = location.trim();
    if location.contains("://") {
        return location.into();
    }
    let (scheme, rest) = base.split_once("://").unwrap_or(("https", base));
    let host = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if location.starts_with("//") {
        format!("{scheme}:{location}")
    } else if location.starts_with('/') {
        format!("{scheme}://{host}{location}")
    } else {
        let dir = base.rsplit_once('/').map_or(base, |(d, _)| d);
        format!("{dir}/{location}")
    }
}

/// 받는 중 진행률 (0~100)
pub fn progress(received: u64, total: u64) -> u8 {
    if total == 0 {
        return 0;
    }
    ((received.saturating_mul(100) + total / 2) / total).min(100) as u8
}

/// 설치 폴더에 둘 수 있는 파일 이름 (`.exe`·`.dll`, 경로 없음)
pub fn is_safe_binary_name(name: &str) -> bool {
    let lower = name.to_lowercase();
    !name.is_empty()
        && name.len() <= 255
        && !name.contains(['/', '\\', ':'])
        && name != "."
        && name != ".."
        && (lower.ends_with(".exe") || lower.ends_with(".dll"))
}

fn is_hex64(s: &str) -> bool {
    s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit())
}

/// 설치한 파일 하나
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InstalledFile {
    pub name: String,
    pub size: u64,
    pub sha256: String,
}

/// 설치 목록 값 (`files`는 이름순으로 정렬한다). llama-server.exe가 없으면 오류.
pub fn manifest_value(
    variant: &str,
    created_at: &str,
    assets: &[Asset],
    files: &[InstalledFile],
) -> Result<Value, String> {
    if !files
        .iter()
        .any(|f| f.name.eq_ignore_ascii_case(SERVER_EXE))
    {
        return Err("공식 ZIP에 llama-server.exe가 없습니다.".into());
    }
    let mut files = files.to_vec();
    files.sort_by(|a, b| a.name.cmp(&b.name));
    Ok(json!({
        "formatVersion": 1,
        "variant": variant,
        "createdAt": created_at,
        "assets": assets.iter().map(|a| json!({"fileName": a.file_name, "size": a.size, "sha256": a.sha256})).collect::<Vec<_>>(),
        "files": files.iter().map(|f| json!({"name": f.name, "size": f.size, "sha256": f.sha256})).collect::<Vec<_>>(),
    }))
}

/// 설치 목록 읽기 (기존 `readServerManifest`): 종류·공식 자산이 맞고 파일 정보가 올바른가
pub fn parse_manifest(
    value: &Value,
    variant: &str,
    catalog: &Catalog,
) -> Result<Vec<InstalledFile>, String> {
    let bad = || "llama-server 설치 manifest 형식이 올바르지 않습니다.".to_string();
    if value.get("formatVersion").and_then(Value::as_i64) != Some(1)
        || value.get("variant").and_then(Value::as_str) != Some(variant)
    {
        return Err(bad());
    }
    let expected = catalog
        .assets(variant)
        .ok_or_else(|| format!("지원하지 않는 llama-server 변형입니다: {variant}"))?;
    let assets = value
        .get("assets")
        .and_then(Value::as_array)
        .ok_or_else(bad)?;
    let same = assets.len() == expected.len()
        && assets.iter().zip(expected).all(|(a, e)| {
            a.get("fileName").and_then(Value::as_str) == Some(e.file_name.as_str())
                && a.get("size").and_then(Value::as_u64) == Some(e.size)
                && a.get("sha256").and_then(Value::as_str) == Some(e.sha256.as_str())
        });
    if !same {
        return Err("llama-server 설치 manifest의 공식 자산 정보가 일치하지 않습니다.".into());
    }
    let mut names = std::collections::BTreeSet::new();
    let files = value
        .get("files")
        .and_then(Value::as_array)
        .ok_or_else(bad)?
        .iter()
        .map(|f| {
            let name = f.get("name")?.as_str()?;
            let size = f.get("size")?.as_u64()?;
            let sha256 = f.get("sha256")?.as_str()?;
            (is_safe_binary_name(name) && is_hex64(sha256) && names.insert(name.to_lowercase()))
                .then(|| InstalledFile {
                    name: name.into(),
                    size,
                    sha256: sha256.to_lowercase(),
                })
        })
        .collect::<Option<Vec<_>>>()
        .ok_or("llama-server 설치 manifest의 파일 정보가 올바르지 않습니다.")?;
    if !names.contains(SERVER_EXE) {
        return Err("설치 manifest에 llama-server.exe가 없습니다.".into());
    }
    Ok(files)
}

/// 설치 기록 (바꿔 넣는 중 꺼졌을 때 되살리기)
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Journal {
    pub variant: String,
    pub had_previous: bool,
    pub previous_variant: Option<String>,
    pub staging_dir: String,
    pub previous_dir: String,
    pub target_dir: String,
}

fn direct_child_with_prefix(root: &Path, candidate: &str, prefix: &str) -> bool {
    let c = Path::new(candidate);
    c.parent() == Some(root)
        && c.file_name()
            .and_then(|n| n.to_str())
            .is_some_and(|n| n.starts_with(prefix) && n.len() > prefix.len())
}

impl Journal {
    pub fn to_value(&self) -> Value {
        let mut v = json!({
            "formatVersion": 1,
            "variant": self.variant,
            "hadPrevious": self.had_previous,
            "stagingDir": self.staging_dir,
            "previousDir": self.previous_dir,
            "targetDir": self.target_dir,
        });
        if let Some(p) = &self.previous_variant {
            v["previousVariant"] = json!(p);
        }
        v
    }

    /// 기록 읽기: 경로가 데이터 폴더 바로 아래의 정해진 이름인지 확인한다 (기존 `readServerInstallJournal`).
    pub fn parse(value: &Value, data_dir: &Path, catalog: &Catalog) -> Result<Self, String> {
        let bad = || "AI 바이너리 설치 journal 경로가 올바르지 않습니다.".to_string();
        let s = |k: &str| value.get(k).and_then(Value::as_str).map(str::to_string);
        let variant = s("variant")
            .filter(|v| catalog.assets(v).is_some())
            .ok_or_else(bad)?;
        let previous_variant = match value.get("previousVariant") {
            None | Some(Value::Null) => None,
            Some(v) => Some(
                v.as_str()
                    .filter(|v| catalog.assets(v).is_some())
                    .ok_or_else(bad)?
                    .to_string(),
            ),
        };
        let j = Self {
            variant,
            had_previous: value
                .get("hadPrevious")
                .and_then(Value::as_bool)
                .ok_or_else(bad)?,
            previous_variant,
            staging_dir: s("stagingDir").ok_or_else(bad)?,
            previous_dir: s("previousDir").ok_or_else(bad)?,
            target_dir: s("targetDir").ok_or_else(bad)?,
        };
        if value.get("formatVersion").and_then(Value::as_i64) != Some(1)
            || Path::new(&j.target_dir) != data_dir.join("bin")
            || !direct_child_with_prefix(data_dir, &j.staging_dir, STAGING_PREFIX)
            || !direct_child_with_prefix(data_dir, &j.previous_dir, PREVIOUS_PREFIX)
        {
            return Err(bad());
        }
        Ok(j)
    }
}

/// 모델 확인 기록
pub fn stamp_value(model: &Asset, mtime_ms: i64) -> Value {
    json!({
        "formatVersion": 1,
        "fileName": model.file_name,
        "size": model.size,
        "sha256": model.sha256,
        "mtimeMs": mtime_ms,
    })
}

/// 지난 확인 결과가 지금 파일과 맞는가
pub fn stamp_matches(value: &Value, model: &Asset, mtime_ms: i64) -> bool {
    value == &stamp_value(model, mtime_ms)
}

/// llama-server 실행 인자
pub fn server_args(model_path: &str, gpu_layers: u32) -> Vec<String> {
    [
        "--model",
        model_path,
        "--port",
        &PORT.to_string(),
        "--host",
        "127.0.0.1",
        "--ctx-size",
        "4096",
        "--n-gpu-layers",
        &gpu_layers.to_string(),
        "--threads",
        "4",
        "--log-disable",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect()
}

pub fn health_url() -> String {
    format!("http://127.0.0.1:{PORT}/health")
}

pub fn chat_url() -> String {
    format!("http://127.0.0.1:{PORT}/v1/chat/completions")
}

/// 판정 요청 본문 (기존 `callLlm`)
pub fn chat_body(system: &str, user: &str) -> String {
    json!({
        "model": "gemma4",
        "messages": [
            {"role": "system", "content": system},
            {"role": "user", "content": user},
        ],
        "max_tokens": 2048,
        "temperature": 0.1,
        "stream": true,
    })
    .to_string()
}

/// SSE 응답에서 글자 조각을 꺼낸다 (줄이 조각 사이에 끊겨도 잇는다)
#[derive(Default)]
pub struct SseParser {
    buf: Vec<u8>,
}

impl SseParser {
    pub fn push(&mut self, chunk: &[u8]) -> Vec<String> {
        self.buf.extend_from_slice(chunk);
        let mut tokens = Vec::new();
        while let Some(i) = self.buf.iter().position(|b| *b == b'\n') {
            let line: Vec<u8> = self.buf.drain(..=i).collect();
            let line = String::from_utf8_lossy(&line);
            let Some(data) = line.trim_end().strip_prefix("data: ") else {
                continue;
            };
            let data = data.trim();
            if data == "[DONE]" {
                continue;
            }
            if let Some(t) = serde_json::from_str::<Value>(data)
                .ok()
                .and_then(|v| {
                    v["choices"][0]["delta"]["content"]
                        .as_str()
                        .map(str::to_string)
                })
                .filter(|t| !t.is_empty())
            {
                tokens.push(t);
            }
        }
        tokens
    }
}

/// 모델 상태 글 (기존 `loadModelStatus`)
pub fn status_text(
    downloading: Option<u8>,
    model_ready: bool,
    server_ready: bool,
    server_present: bool,
) -> String {
    if let Some(p) = downloading {
        format!("다운로드 중... {p}%")
    } else if model_ready && server_ready {
        "✅ 모델 및 llama-server 준비 완료".into()
    } else if server_present && !server_ready {
        "⬇️ llama-server 안전 재설치 필요".into()
    } else if !server_ready {
        "⬇️ 모델 및 llama-server 다운로드 필요".into()
    } else {
        "⬇️ AI 모델 다운로드 필요".into()
    }
}

#[cfg(test)]
mod tests;
