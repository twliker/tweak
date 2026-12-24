//! 자동 업데이트 규칙 (기존 `updater.ts`·electron-updater 동작).
//!
//! - 새 버전은 릴리스 목록에서 고른다. 초안은 빼고, 시험판(beta·alpha·rc·preview)은 지금 쓰는 버전이 시험판일 때만 고른다.
//! - 릴리스 이름·설명에 `[Mandatory Update]`(대소문자·공백 무시)가 있으면 필수 업데이트다. 지금 버전보다 새 것 중 가장 새
//!   필수 릴리스를 찾는다(시험판을 쓰는 중이면 필수로 보지 않는다).
//! - 자동 업데이트를 켰으면 최신 버전을 바로 받는다. 껐어도 필수 업데이트가 있으면 그 필수 버전을 받는다.
//!   둘 다 아니면 알리기만 한다. 시험판을 쓰는 중에 새 시험판이 나오면 알리기만 한다.
//! - 릴리스 설명은 지금 버전과 받을 버전 사이의 것을 새 것부터 `v버전` 제목과 함께 이어 붙인다.

use std::cmp::Ordering;

use serde_json::Value;

/// 이 PC 설정 키 (기본 켬)
pub const AUTO_UPDATE_KEY: &str = "autoUpdateEnabled";
/// 릴리스 설명 사이 구분선 (기존과 같다)
pub const NOTES_SEPARATOR: &str = "\n\n────────────────────\n\n";

pub fn auto_update_enabled(value: Option<&Value>) -> bool {
    value != Some(&Value::Bool(false))
}

/// `1.2.3`, `v1.2.3-beta.1` 같은 버전
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub major: u64,
    pub minor: u64,
    pub patch: u64,
    pub pre: Vec<String>,
}

impl Version {
    pub fn parse(text: &str) -> Option<Self> {
        let text = text.trim();
        let text = text.strip_prefix(['v', 'V']).unwrap_or(text);
        let text = text.split('+').next()?;
        let (core, pre) = match text.split_once('-') {
            Some((c, p)) => (c, p.split('.').map(str::to_string).collect()),
            None => (text, Vec::new()),
        };
        let mut nums = core.split('.').map(|n| n.parse::<u64>().ok());
        let v = Version {
            major: nums.next()??,
            minor: nums.next()??,
            patch: nums.next()??,
            pre,
        };
        if nums.next().is_some() || v.pre.iter().any(String::is_empty) {
            return None;
        }
        Some(v)
    }
}

impl Ord for Version {
    fn cmp(&self, other: &Self) -> Ordering {
        (self.major, self.minor, self.patch)
            .cmp(&(other.major, other.minor, other.patch))
            .then_with(|| match (self.pre.is_empty(), other.pre.is_empty()) {
                (true, true) => Ordering::Equal,
                (true, false) => Ordering::Greater,
                (false, true) => Ordering::Less,
                (false, false) => {
                    for (a, b) in self.pre.iter().zip(&other.pre) {
                        let o = match (a.parse::<u64>(), b.parse::<u64>()) {
                            (Ok(x), Ok(y)) => x.cmp(&y),
                            (Ok(_), Err(_)) => Ordering::Less,
                            (Err(_), Ok(_)) => Ordering::Greater,
                            (Err(_), Err(_)) => a.cmp(b),
                        };
                        if o != Ordering::Equal {
                            return o;
                        }
                    }
                    self.pre.len().cmp(&other.pre.len())
                }
            })
    }
}

impl PartialOrd for Version {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// 시험판 버전인지 (기존 `/beta|alpha|rc|preview/i`)
pub fn is_beta(version: &str) -> bool {
    let v = version.to_ascii_lowercase();
    ["beta", "alpha", "rc", "preview"]
        .iter()
        .any(|w| v.contains(w))
}

/// `[Mandatory Update]` 표시가 있는지 (기존 `/\[\s*mandatory\s+update\s*\]/i`)
pub fn has_mandatory_tag(text: &str) -> bool {
    let lower = text.to_lowercase();
    lower.match_indices('[').any(|(i, _)| {
        let rest = lower[i + 1..].trim_start();
        let Some(rest) = rest.strip_prefix("mandatory") else {
            return false;
        };
        if !rest.starts_with(char::is_whitespace) {
            return false;
        }
        let Some(rest) = rest.trim_start().strip_prefix("update") else {
            return false;
        };
        rest.trim_start().starts_with(']')
    })
}

/// 설치 파일
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Installer {
    pub name: String,
    pub url: String,
    pub size: u64,
    /// GitHub가 알려 준 SHA-256 (소문자 hex)
    pub sha256: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Release {
    pub version: String,
    pub tag: String,
    pub name: String,
    pub notes: String,
    pub prerelease: bool,
    pub draft: bool,
    pub installer: Option<Installer>,
}

impl Release {
    pub fn mandatory(&self) -> bool {
        has_mandatory_tag(&self.name) || has_mandatory_tag(&self.notes)
    }
}

/// 설치 파일 이름으로 맞는지 (`.exe`, 이름에 setup이 있으면 먼저)
fn pick_installer(assets: &[Value]) -> Option<Installer> {
    let parse = |a: &Value| -> Option<Installer> {
        let name = a["name"].as_str()?.to_string();
        if !name.to_ascii_lowercase().ends_with(".exe") {
            return None;
        }
        Some(Installer {
            url: a["browser_download_url"].as_str()?.to_string(),
            size: a["size"].as_u64()?,
            sha256: a["digest"]
                .as_str()
                .and_then(|d| d.strip_prefix("sha256:"))
                .filter(|h| h.len() == 64 && h.chars().all(|c| c.is_ascii_hexdigit()))
                .map(str::to_ascii_lowercase),
            name,
        })
    };
    let all: Vec<Installer> = assets.iter().filter_map(parse).collect();
    all.iter()
        .find(|i| i.name.to_ascii_lowercase().contains("setup"))
        .or(all.first())
        .cloned()
}

/// GitHub 릴리스 목록 응답(`GET /repos/{owner}/{repo}/releases`)을 읽는다.
pub fn parse_releases(body: &[u8]) -> Result<Vec<Release>, String> {
    let value: Value =
        serde_json::from_slice(body).map_err(|_| "업데이트 정보를 읽지 못했습니다.".to_string())?;
    let list = value
        .as_array()
        .ok_or_else(|| "업데이트 정보 형식이 올바르지 않습니다.".to_string())?;
    Ok(list
        .iter()
        .filter_map(|r| {
            let tag = r["tag_name"].as_str()?.to_string();
            Version::parse(&tag)?;
            Some(Release {
                version: tag.trim_start_matches(['v', 'V']).to_string(),
                name: r["name"].as_str().unwrap_or_default().to_string(),
                notes: r["body"].as_str().unwrap_or_default().to_string(),
                prerelease: r["prerelease"].as_bool().unwrap_or(false),
                draft: r["draft"].as_bool().unwrap_or(false),
                installer: pick_installer(r["assets"].as_array().map_or(&[][..], Vec::as_slice)),
                tag,
            })
        })
        .collect())
}

/// 받을 업데이트
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    /// 받을 릴리스
    pub release: Release,
    /// 가장 새 버전 (필수 버전을 받을 때는 받을 버전과 다를 수 있다)
    pub latest: String,
    pub mandatory: bool,
    /// 바로 받는지 (아니면 알리기만)
    pub auto_download: bool,
    pub notes: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    Latest,
    Available(Box<Offer>),
}

/// 지금 버전보다 새 릴리스 (새 것부터)
fn newer(current: &Version, current_beta: bool, releases: &[Release]) -> Vec<(Version, Release)> {
    let mut list: Vec<(Version, Release)> = releases
        .iter()
        .filter(|r| !r.draft && (!r.prerelease || current_beta))
        .filter_map(|r| Some((Version::parse(&r.version)?, r.clone())))
        .filter(|(v, _)| v > current)
        .collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list
}

/// 릴리스 설명을 이어 붙인다 (`v버전` 제목, 새 것부터)
pub fn format_notes(releases: &[Release]) -> String {
    releases
        .iter()
        .map(|r| {
            let note = r.notes.trim();
            if note.is_empty() {
                format!("v{}", r.version)
            } else {
                format!("v{}\n{note}", r.version)
            }
        })
        .collect::<Vec<_>>()
        .join(NOTES_SEPARATOR)
}

pub fn decide(current: &str, releases: &[Release], auto_enabled: bool) -> Decision {
    let Some(cur) = Version::parse(current) else {
        return Decision::Latest;
    };
    let current_beta = is_beta(current);
    let list = newer(&cur, current_beta, releases);
    let Some((_, latest)) = list.first() else {
        return Decision::Latest;
    };
    let mandatory = if current_beta {
        None
    } else {
        list.iter().find(|(_, r)| r.mandatory()).map(|(_, r)| r)
    };
    let (target, is_mandatory, auto_download) = if current_beta && is_beta(&latest.version) {
        (latest, false, false)
    } else if auto_enabled {
        (latest, mandatory.is_some(), true)
    } else if let Some(m) = mandatory {
        (m, true, true)
    } else {
        (latest, false, false)
    };
    let target_version = Version::parse(&target.version);
    let between: Vec<Release> = list
        .iter()
        .filter(|(v, _)| Some(v) <= target_version.as_ref())
        .map(|(_, r)| r.clone())
        .collect();
    Decision::Available(Box::new(Offer {
        release: target.clone(),
        latest: latest.version.clone(),
        mandatory: is_mandatory,
        auto_download,
        notes: format_notes(&between),
    }))
}

/// 업데이트를 받아도 되는 주소인지 (GitHub와 그 파일 저장소의 `https`만)
pub fn check_url(url: &str) -> Result<(), String> {
    const HOSTS: &[&str] = &[
        "api.github.com",
        "github.com",
        "objects.githubusercontent.com",
        "release-assets.githubusercontent.com",
    ];
    let rest = url
        .strip_prefix("https://")
        .ok_or("업데이트 주소가 올바르지 않습니다.")?;
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .to_ascii_lowercase();
    if host.contains('@') || host.contains(':') || !HOSTS.contains(&host.as_str()) {
        return Err(format!("허용되지 않은 업데이트 주소입니다: {host}"));
    }
    Ok(())
}

/// 릴리스 목록 주소 (`owner/repo`)
pub fn releases_url(repo: &str) -> Option<String> {
    let (owner, name) = repo.trim().split_once('/')?;
    let ok = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (ok(owner) && ok(name))
        .then(|| format!("https://api.github.com/repos/{owner}/{name}/releases?per_page=30"))
}

/// 켤 때 확인을 기다리는 시간 (기존 5초): 넘으면 앱을 시작한다.
pub const STARTUP_CHECK_TIMEOUT_MS: u64 = 5_000;
/// 시작 실패 뒤 확인을 기다리는 시간 (기존 `STARTUP_FAILURE_CHECK_TIMEOUT_MS`)
pub const STARTUP_FAILURE_CHECK_TIMEOUT_MS: u64 = 20_000;
/// 시작 실패 뒤 받기가 멈춰 있어도 되는 시간 (기존 `STARTUP_FAILURE_DOWNLOAD_STALL_MS`)
pub const STARTUP_FAILURE_DOWNLOAD_STALL_MS: u64 = 120_000;
/// 최신이거나 확인에 실패했을 때 앱을 시작하기 전 기다림 (기존 600ms)
pub const READY_DELAY_MS: u64 = 600;
/// 받은 뒤 설치를 시작하기 전 기다림 (기존 1.5초)
pub const INSTALL_DELAY_MS: u64 = 1_500;
/// Store 설치를 마치고 끝내기 전 기다림 (기존 500ms)
pub const STORE_QUIT_DELAY_MS: u64 = 500;

/// 새 버전 알림 (기존 Windows 알림 문구). Store는 버전을 모를 수 있다.
pub fn notification(version: Option<&str>) -> (&'static str, String) {
    (
        "TWeak 업데이트 알림",
        match version {
            Some(v) => format!("새로운 버전 v{v}이(가) 출시되었습니다."),
            None => "새로운 버전이 Microsoft Store에 출시되었습니다.".into(),
        },
    )
}

/// 시험판을 쓰는 중 새 시험판이면 알림 없이 표시만 한다 (기존 CASE 0).
pub fn silent_offer(current: &str, target: &str) -> bool {
    is_beta(current) && is_beta(target)
}

/// Store 업데이트를 켤 때 바로 설치할지 (기존 `resolveStoreUpdateStartupAction`).
/// Partner Center의 필수 지정은 자동 업데이트 설정보다 앞선다.
pub fn store_installs_now(mandatory: bool, auto_enabled: bool) -> bool {
    mandatory || auto_enabled
}

/// Windows 패키지의 네 자리 버전에서 표시용 마지막 `.0`만 뺀다 (기존 `normalizeStorePackageVersion`).
pub fn normalize_store_version(version: Option<&str>) -> Option<String> {
    let v = version?.trim();
    let v = v
        .strip_prefix('v')
        .or_else(|| v.strip_prefix('V'))
        .unwrap_or(v);
    if v.is_empty() {
        return None;
    }
    let parts: Vec<&str> = v.split('.').collect();
    let four = parts.len() == 4
        && parts
            .iter()
            .all(|p| !p.is_empty() && p.bytes().all(|b| b.is_ascii_digit()))
        && parts[3] == "0";
    Some(if four {
        v[..v.len() - 2].to_string()
    } else {
        v.to_string()
    })
}

/// 업데이트 창(기존 스플래시)에 보일 상태
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SplashStatus {
    Checking {
        store: bool,
    },
    Latest,
    /// 새 버전 발견, 받을 준비
    Found {
        version: Option<String>,
        mandatory: bool,
        store: bool,
    },
    Downloading {
        percent: u8,
        mandatory: bool,
    },
    /// 받았고 설치한다
    Ready,
    /// 필수 Store 업데이트를 설치하지 못했다 (다시 시도·Store 열기 단추)
    StoreActionRequired,
    /// 확인·받기에 실패했다 (앱을 시작한다)
    Error,
}

/// 업데이트 창 문구 (가운데 줄, 왼쪽 아래, 오른쪽 아래) (기존 `splash.html`)
pub fn splash_text(status: &SplashStatus) -> (String, &'static str, String) {
    match status {
        SplashStatus::Checking { store } => (
            "업데이트 확인 중...".into(),
            if *store {
                "Microsoft Store"
            } else {
                "Auto Updater"
            },
            "Checking".into(),
        ),
        SplashStatus::Latest => (
            "최신 버전입니다. 앱을 시작합니다".into(),
            "System Engine",
            "Ready".into(),
        ),
        SplashStatus::Found {
            version,
            mandatory,
            store,
        } => (
            // Store는 버전을 알려 주지 않고 바로 받기 시작한다. 진행률이 올 때까지 이 문구가 보인다.
            if *store {
                "Microsoft Store에서 다운로드 중...".into()
            } else {
                format!(
                    "새 버전 v{} 발견! 다운로드 준비 중...",
                    version.as_deref().unwrap_or("")
                )
            },
            if *mandatory {
                "Mandatory Update"
            } else if *store {
                "Microsoft Store"
            } else {
                "Auto Update"
            },
            "Updating".into(),
        ),
        SplashStatus::Downloading { percent, mandatory } => (
            format!("업데이트 다운로드 중... {percent}%"),
            if *mandatory {
                "Mandatory Update"
            } else {
                "Downloading"
            },
            format!("{percent}%"),
        ),
        SplashStatus::Ready => (
            "업데이트 설치 중... 잠시만 기다려주세요".into(),
            "Update Complete",
            "Restarting".into(),
        ),
        SplashStatus::StoreActionRequired => (
            "필수 업데이트를 설치해야 앱을 사용할 수 있습니다".into(),
            "Mandatory Update",
            "Action Required".into(),
        ),
        SplashStatus::Error => (
            "업데이트 확인 완료 — 앱을 시작합니다".into(),
            "System Engine",
            "Starting".into(),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn rel(v: &str, notes: &str) -> Release {
        Release {
            version: v.into(),
            tag: format!("v{v}"),
            name: format!("v{v}"),
            notes: notes.into(),
            prerelease: is_beta(v),
            draft: false,
            installer: None,
        }
    }

    #[test]
    fn store_policy_and_texts() {
        assert!(store_installs_now(true, false));
        assert!(store_installs_now(false, true));
        assert!(!store_installs_now(false, false));
        assert_eq!(
            normalize_store_version(Some("3.4.2.0")).as_deref(),
            Some("3.4.2")
        );
        assert_eq!(
            normalize_store_version(Some("v3.4.2.1")).as_deref(),
            Some("3.4.2.1")
        );
        assert_eq!(
            normalize_store_version(Some(" 1.0.0 ")).as_deref(),
            Some("1.0.0")
        );
        assert_eq!(normalize_store_version(Some("")), None);
        assert_eq!(normalize_store_version(None), None);
        assert!(silent_offer("1.0.0-beta.1", "1.0.0-beta.2"));
        assert!(!silent_offer("1.0.0-beta.1", "1.0.0"));
        assert!(!silent_offer("1.0.0", "1.0.1-beta.1"));
        assert_eq!(
            notification(Some("1.2.3")).1,
            "새로운 버전 v1.2.3이(가) 출시되었습니다."
        );
        assert_eq!(
            notification(None).1,
            "새로운 버전이 Microsoft Store에 출시되었습니다."
        );
        let t = |s| splash_text(&s);
        assert_eq!(
            t(SplashStatus::Checking { store: true }).1,
            "Microsoft Store"
        );
        assert_eq!(
            t(SplashStatus::Found {
                version: Some("1.0.1".into()),
                mandatory: false,
                store: false
            })
            .0,
            "새 버전 v1.0.1 발견! 다운로드 준비 중..."
        );
        assert_eq!(
            t(SplashStatus::Found {
                version: None,
                mandatory: false,
                store: true
            }),
            (
                "Microsoft Store에서 다운로드 중...".into(),
                "Microsoft Store",
                "Updating".into()
            )
        );
        assert_eq!(
            t(SplashStatus::Downloading {
                percent: 42,
                mandatory: true
            }),
            (
                "업데이트 다운로드 중... 42%".into(),
                "Mandatory Update",
                "42%".into()
            )
        );
        assert_eq!(t(SplashStatus::Ready).2, "Restarting");
        assert_eq!(
            t(SplashStatus::Error).0,
            "업데이트 확인 완료 — 앱을 시작합니다"
        );
    }

    #[test]
    fn versions_compare_like_semver() {
        let p = |s| Version::parse(s).unwrap();
        assert!(p("1.0.1") > p("1.0.0"));
        assert!(p("v1.10.0") > p("1.9.9"));
        assert!(p("1.0.0") > p("1.0.0-beta.2"));
        assert!(p("1.0.0-beta.10") > p("1.0.0-beta.2"));
        assert!(p("1.0.0-rc.1") > p("1.0.0-beta.9"));
        assert_eq!(p("1.2.3+build"), p("1.2.3"));
        for bad in ["1.2", "1.2.3.4", "x.1.2", "1.2.3-"] {
            assert!(Version::parse(bad).is_none(), "{bad}");
        }
        assert!(is_beta("1.0.0-Beta.1") && is_beta("2.0.0-rc.1") && !is_beta("1.0.0"));
    }

    #[test]
    fn mandatory_tag() {
        assert!(has_mandatory_tag("수정\n[Mandatory Update]"));
        assert!(has_mandatory_tag("[ mandatory   UPDATE ]"));
        assert!(!has_mandatory_tag("[MandatoryUpdate]"));
        assert!(!has_mandatory_tag("mandatory update"));
    }

    #[test]
    fn picks_latest_or_mandatory() {
        let list = vec![
            rel("1.0.6", "일반"),
            rel("1.0.5", "[Mandatory Update] 필수"),
            rel("1.0.4", "일반"),
            rel("1.0.3", "[Mandatory Update]"),
            rel("1.0.1", "옛것"),
        ];
        // 켬: 최신을 받고 필수 표시
        let Decision::Available(o) = decide("1.0.2", &list, true) else {
            panic!()
        };
        assert_eq!(
            (o.release.version.as_str(), o.mandatory, o.auto_download),
            ("1.0.6", true, true)
        );
        assert!(o.notes.starts_with("v1.0.6\n일반"));
        assert!(o.notes.ends_with("v1.0.3\n[Mandatory Update]"));
        assert!(!o.notes.contains("1.0.1"));
        // 끔: 가장 새 필수(1.0.5)를 받는다
        let Decision::Available(o) = decide("1.0.2", &list, false) else {
            panic!()
        };
        assert_eq!(
            (o.release.version.as_str(), o.latest.as_str()),
            ("1.0.5", "1.0.6")
        );
        assert!(o.mandatory && o.auto_download);
        assert!(!o.notes.contains("1.0.6"));
        // 끔·필수 없음: 알리기만
        let Decision::Available(o) = decide("1.0.5", &list, false) else {
            panic!()
        };
        assert_eq!(
            (o.release.version.as_str(), o.mandatory, o.auto_download),
            ("1.0.6", false, false)
        );
        assert_eq!(decide("1.0.6", &list, true), Decision::Latest);
        assert_eq!(decide("2.0.0", &list, true), Decision::Latest);
    }

    #[test]
    fn beta_rules() {
        let list = vec![rel("1.1.0-beta.2", "[Mandatory Update]"), rel("1.0.5", "")];
        // 정식판 사용자에게 시험판은 보이지 않는다
        let Decision::Available(o) = decide("1.0.0", &list, false) else {
            panic!()
        };
        assert_eq!(
            (o.release.version.as_str(), o.auto_download),
            ("1.0.5", false)
        );
        // 시험판 사용자: 새 시험판은 알리기만, 필수로 보지 않는다
        let Decision::Available(o) = decide("1.1.0-beta.1", &list, true) else {
            panic!()
        };
        assert_eq!(
            (o.release.version.as_str(), o.mandatory, o.auto_download),
            ("1.1.0-beta.2", false, false)
        );
        // 시험판 사용자에게 정식판이 나오면 보통대로
        let list = vec![rel("1.1.0", ""), rel("1.1.0-beta.2", "")];
        let Decision::Available(o) = decide("1.1.0-beta.1", &list, true) else {
            panic!()
        };
        assert_eq!(
            (o.release.version.as_str(), o.auto_download),
            ("1.1.0", true)
        );
    }

    #[test]
    fn parses_github_releases() {
        let body = json!([
            {"tag_name": "v1.2.0", "name": "1.2.0", "body": "설명", "draft": false, "prerelease": false,
             "assets": [
                {"name": "TWeak-1.2.0.zip", "browser_download_url": "https://github.com/a/b/z", "size": 1},
                {"name": "TWeak-Setup-1.2.0.exe", "browser_download_url": "https://github.com/a/b/s", "size": 10,
                 "digest": format!("sha256:{}", "AB".repeat(32))}
             ]},
            {"tag_name": "nightly", "assets": []},
            {"tag_name": "v1.1.0", "draft": true, "assets": []}
        ]);
        let list = parse_releases(body.to_string().as_bytes()).unwrap();
        assert_eq!(list.len(), 2);
        let i = list[0].installer.clone().unwrap();
        assert_eq!((i.name.as_str(), i.size), ("TWeak-Setup-1.2.0.exe", 10));
        assert_eq!(i.sha256.unwrap(), "ab".repeat(32));
        assert!(list[1].draft && list[1].installer.is_none());
        assert!(parse_releases(b"{}").is_err());
    }

    #[test]
    fn urls() {
        assert!(check_url("https://github.com/a/b/releases/download/v1/x.exe").is_ok());
        assert!(check_url("https://objects.githubusercontent.com/x").is_ok());
        assert!(check_url("http://github.com/x").is_err());
        assert!(check_url("https://evil.com/x").is_err());
        assert!(check_url("https://github.com@evil.com/x").is_err());
        assert_eq!(
            releases_url("twliker/tweak").unwrap(),
            "https://api.github.com/repos/twliker/tweak/releases?per_page=30"
        );
        assert!(releases_url("bad").is_none() && releases_url("a/b/c").is_none());
        assert!(auto_update_enabled(None) && !auto_update_enabled(Some(&json!(false))));
    }
}
