//! 기존 TW-Overlay 데이터 가져오기 흐름 (마법사가 하는 일, 규칙은 `docs/stage-3.md`).
//!
//! 기능 계약
//! - 준비: 기존 앱이 실행 중이면 멈춘다. 원본 DB를 사본으로 떠서(원본은 열지 않음) 지문을 재고 TWeak 저장소로 열어 검증하고 요약한다.
//!   같은 원본을 이미 가져왔으면 아무것도 하지 않는다. 그 밖에는 원본 전체를 백업 ZIP(`backups/twOverlay-<시각>.zip`)으로 남긴다.
//! - 적용은 TWeak을 다시 시작할 때 기록 엔진이 DB를 열기 전에 한다(실행 중에는 DB 파일을 바꿀 수 없다).
//!   준비한 내용을 `import-staging/pending.json`에 적어 두고, 시작할 때 설치 → 기기 설정·사운드·폰트 → 화면 저장 값 → 단축키 순으로 적용한다.
//!   TWeak에 다른 데이터가 있으면 사용자가 바꾸기를 확인했어야 하고, 바꾸기 전에 TWeak 데이터를 백업한다.
//! - 적용 결과(가져온 것·가져오지 못한 것)는 `import-result.json`에 남겨 마법사가 보여 준다. 성공하든 실패하든 대기 표시는 지운다(시작할 때마다 다시 하지 않게).
//! - 화면 저장 값은 사용자가 고른 기존 앱 백업 ZIP, 없으면 3.4.3 내보내기에서 온다. 이미 가져온 뒤에는 백업 ZIP의
//!   화면 저장 값만 따로 채울 수 있다([`merge_renderer`]): TWeak에 없는 키만 넣고 이미 쓰던 값은 바꾸지 않는다.
//! - 정리 도우미는 가져오기에 성공한 뒤에만 계획을 만든다. 실행은 사용자 확인 뒤 한다.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};
use tw_core::local_time::{LocalOffset, to_local};
use tw_core::{HotkeyAction, KeyChord};
use tw_import::backup::{BackupReport, backup_folder};
use tw_import::cleanup::{CleanupPlan, SystemProbe, plan_cleanup};
use tw_import::install::{
    Decision, ImportSummary, Installed, decide, fingerprint, install, read_device_id, summarize,
};
use tw_import::renderer::{import_renderer, read_backup_zip};
use tw_import::report::ImportReport;
use tw_import::settings::{apply_hotkeys, import_settings, preserved_config};
use tw_import::snapshot::{Snapshot, snapshot_database};
use tw_import::sources::{LegacySource, SourceKind, inspect};
use tw_import::{ImportError, ProcessProbe, old_app_running};

use crate::tool_store::ToolStore;

pub const STAGING: &str = "import-staging";
const PENDING: &str = "pending.json";
pub const RESULT: &str = "import-result.json";

/// 가져올 DB를 TWeak 저장소로 열어 보는 검증 (프로필 수).
pub type Validate = fn(&Path, &str) -> Result<usize, String>;

/// 준비한 가져오기.
#[derive(Clone, Debug, PartialEq)]
pub struct Prepared {
    pub source: LegacySource,
    pub snapshot: Snapshot,
    pub fingerprint: String,
    pub device: Option<String>,
    pub summary: ImportSummary,
    pub decision: Decision,
    /// 원본 백업 (이미 가져온 원본이면 만들지 않는다)
    pub backup: BackupReport,
}

/// 적용 결과.
#[derive(Clone, Debug, PartialEq)]
pub struct Applied {
    pub imported: Vec<String>,
    pub not_imported: Vec<String>,
    /// 바꿀 단축키 표 (가져온 설정이 있을 때)
    pub hotkeys: Option<Vec<(HotkeyAction, KeyChord)>>,
}

/// 마법사가 보일 지난 결과.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultView {
    pub kind: SourceKind,
    pub dir: PathBuf,
    pub success: bool,
    pub imported: Vec<String>,
    pub not_imported: Vec<String>,
    pub seen: bool,
}

pub fn kind_label(kind: SourceKind) -> &'static str {
    match kind {
        SourceKind::Installer => "GitHub 설치본",
        SourceKind::Store => "Microsoft Store 설치본",
    }
}

fn kind_key(kind: SourceKind) -> &'static str {
    match kind {
        SourceKind::Installer => "installer",
        SourceKind::Store => "store",
    }
}

fn parse_kind(text: &str) -> Option<SourceKind> {
    match text {
        "installer" => Some(SourceKind::Installer),
        "store" => Some(SourceKind::Store),
        _ => None,
    }
}

fn err(e: impl std::fmt::Display) -> String {
    e.to_string()
}

fn backup_name(local: &dyn LocalOffset, now_ms: i64) -> String {
    let t = to_local(local, now_ms);
    format!(
        "twOverlay-{:04}{:02}{:02}-{:02}{:02}{:02}.zip",
        t.year, t.month, t.day, t.hour, t.minute, t.second
    )
}

/// 원본을 확인하고 사본·검증·요약·백업을 만든다.
pub fn prepare(
    source: &LegacySource,
    data_dir: &Path,
    probe: &dyn ProcessProbe,
    validate: Validate,
    local: &dyn LocalOffset,
    now_ms: i64,
) -> Result<Prepared, String> {
    if old_app_running(probe) {
        return Err(ImportError::OldAppRunning.to_string());
    }
    if !source.has_database {
        return Err(ImportError::NoDatabase.to_string());
    }
    let staging = data_dir.join(STAGING);
    if staging.exists() {
        fs::remove_dir_all(&staging).map_err(err)?;
    }
    let snapshot = snapshot_database(source, &staging.join("snapshot"), probe).map_err(err)?;
    let fingerprint = fingerprint(&snapshot.database).map_err(err)?;
    let device = read_device_id(&source.dir).map_err(err)?;
    validate(
        &snapshot.database,
        device.as_deref().unwrap_or("import-check"),
    )
    .map_err(|e| format!("가져올 데이터를 TWeak에서 열지 못했습니다: {e}"))?;
    let summary = summarize(&snapshot.database).map_err(err)?;
    let decision = decide(data_dir, &fingerprint).map_err(err)?;
    let backup = if decision == Decision::AlreadyImported {
        BackupReport::default()
    } else {
        let dir = data_dir.join("backups");
        fs::create_dir_all(&dir).map_err(err)?;
        backup_folder(&source.dir, &dir.join(backup_name(local, now_ms)), local).map_err(err)?
    };
    Ok(Prepared {
        source: source.clone(),
        snapshot,
        fingerprint,
        device,
        summary,
        decision,
        backup,
    })
}

/// 백업 ZIP에서 읽은 화면 저장 값 (키, 값).
pub type RendererValues = Vec<(String, String)>;

/// 고른 기존 앱 백업 ZIP의 화면 저장 값을 읽고 검사한다.
pub fn read_renderer_zip(zip: &Path) -> Result<RendererValues, String> {
    Ok(read_backup_zip(zip)
        .map_err(err)?
        .into_iter()
        .filter_map(|(k, v)| Some((k, v.as_str()?.to_string())))
        .collect())
}

/// 서로 가리키는 키 묶음 (고른 프리셋 번호와 프리셋 목록처럼). 하나라도 쓰고 있으면 묶음째 그대로 둔다.
const LINKED_KEYS: [&[&str]; 2] = [
    &[
        "buff_presets",
        "buff_current_selection",
        "buff_active_preset_id",
    ],
    &[
        "tw-coefficient-calculator-profiles-v1",
        "tw-coefficient-calculator-profiles-v1_last",
    ],
];

fn in_use(key: &str, existing: &[String]) -> bool {
    match LINKED_KEYS.iter().find(|g| g.contains(&key)) {
        Some(group) => existing.iter().any(|k| group.contains(&k.as_str())),
        None => existing.iter().any(|k| k == key),
    }
}

/// 도구 저장소에 없는 키만 한 번에 채운다. (넣은 수, 그대로 둔 수)
pub fn merge_renderer(
    values: RendererValues,
    store: &dyn ToolStore,
) -> Result<(usize, usize), String> {
    let total = values.len();
    let existing = store.keys();
    let changes: Vec<(String, Option<String>)> = values
        .into_iter()
        .filter(|(k, _)| !in_use(k, &existing))
        .map(|(k, v)| (k, Some(v)))
        .collect();
    if !changes.is_empty() {
        store.apply(&changes)?;
    }
    Ok((changes.len(), total - changes.len()))
}

/// 다음 시작 때 적용하도록 적어 둔다. 바꾸기는 `confirmed`가 있어야 한다.
/// `renderer_zip`은 화면 저장 값을 가져올 기존 앱 백업 ZIP이다.
pub fn queue(
    p: &Prepared,
    data_dir: &Path,
    confirmed: bool,
    renderer_zip: Option<&Path>,
) -> Result<(), String> {
    if matches!(p.decision, Decision::Replace { .. }) && !confirmed {
        return Err(ImportError::NeedsConfirmation.to_string());
    }
    let pending = json!({
        "version": 1,
        "kind": kind_key(p.source.kind),
        "dir": p.source.dir.to_string_lossy(),
        "snapshot": {
            "database": p.snapshot.database.to_string_lossy(),
            "schemaVersion": p.snapshot.schema_version,
            "migration": p.snapshot.migration,
            "bytes": p.snapshot.bytes,
        },
        "fingerprint": p.fingerprint,
        "deviceId": p.device,
        "confirmed": confirmed,
        "rendererZip": renderer_zip.map(|z| z.to_string_lossy()),
        "backup": {
            "path": p.backup.path.to_string_lossy(),
            "files": p.backup.files,
            "bytes": p.backup.bytes,
            "unreadable": p.backup.unreadable,
        },
    });
    let path = data_dir.join(STAGING).join(PENDING);
    fs::write(&path, pending.to_string()).map_err(err)
}

/// 적용을 기다리는지.
pub fn has_pending(data_dir: &Path) -> bool {
    data_dir.join(STAGING).join(PENDING).is_file()
}

/// 준비를 버린다 (사본 폴더를 지운다).
pub fn discard(data_dir: &Path) {
    let _ = fs::remove_dir_all(data_dir.join(STAGING));
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

struct Pending {
    source: LegacySource,
    snapshot: Snapshot,
    fingerprint: String,
    device: Option<String>,
    confirmed: bool,
    renderer_zip: Option<PathBuf>,
    backup: BackupReport,
}

fn read_pending(v: &Value) -> Result<Pending, String> {
    let bad = || "가져오기 준비 정보를 읽지 못했습니다. 다시 가져와 주세요.".to_string();
    let kind = text(v, "kind")
        .and_then(|k| parse_kind(&k))
        .ok_or_else(bad)?;
    let dir = PathBuf::from(text(v, "dir").ok_or_else(bad)?);
    let source = inspect(kind, &dir).ok_or_else(|| {
        format!(
            "TW-Overlay 데이터 폴더를 찾지 못했습니다: {}",
            dir.display()
        )
    })?;
    let s = v.get("snapshot").ok_or_else(bad)?;
    let snapshot = Snapshot {
        database: PathBuf::from(text(s, "database").ok_or_else(bad)?),
        schema_version: s.get("schemaVersion").and_then(Value::as_i64).unwrap_or(0),
        migration: text(s, "migration").unwrap_or_default(),
        bytes: s.get("bytes").and_then(Value::as_u64).unwrap_or(0),
    };
    if !snapshot.database.is_file() {
        return Err(bad());
    }
    let b = v.get("backup").cloned().unwrap_or(Value::Null);
    let backup = BackupReport {
        path: PathBuf::from(text(&b, "path").unwrap_or_default()),
        files: b.get("files").and_then(Value::as_u64).unwrap_or(0) as usize,
        bytes: b.get("bytes").and_then(Value::as_u64).unwrap_or(0),
        unreadable: b
            .get("unreadable")
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|p| {
                        Some((
                            p.get(0)?.as_str()?.to_string(),
                            p.get(1)?.as_str()?.to_string(),
                        ))
                    })
                    .collect()
            })
            .unwrap_or_default(),
    };
    Ok(Pending {
        source,
        snapshot,
        fingerprint: text(v, "fingerprint").ok_or_else(bad)?,
        device: text(v, "deviceId"),
        confirmed: v.get("confirmed").and_then(Value::as_bool).unwrap_or(false),
        renderer_zip: text(v, "rendererZip").map(PathBuf::from),
        backup,
    })
}

fn write_result(
    data_dir: &Path,
    kind: Option<SourceKind>,
    dir: &str,
    success: bool,
    imported: &[String],
    not_imported: &[String],
) {
    let value = json!({
        "version": 1,
        "kind": kind.map(kind_key),
        "dir": dir,
        "success": success,
        "imported": imported,
        "notImported": not_imported,
        "seen": false,
    });
    if let Err(e) = fs::write(data_dir.join(RESULT), value.to_string()) {
        eprintln!("[가져오기] 결과를 저장하지 못했습니다: {e}");
    }
}

fn apply(
    p: &Pending,
    data_dir: &Path,
    bindings: &[(HotkeyAction, KeyChord)],
    now_ms: i64,
) -> Result<Applied, String> {
    let installed = install(
        &p.source,
        &p.snapshot,
        &p.fingerprint,
        p.device.as_deref(),
        data_dir,
        p.confirmed,
        now_ms,
    )
    .map_err(err)?;
    let summary = summarize(&data_dir.join("app-data.db")).unwrap_or_default();
    let mut report = ImportReport {
        installed: installed.clone(),
        summary,
        backup: p.backup.clone(),
        settings: None,
        renderer: None,
        hotkey_notes: Vec::new(),
    };
    let mut extra = Vec::new();
    let mut hotkeys = None;
    if let Installed::Done { backup } = &installed {
        match import_settings(&p.source.dir, data_dir, backup.as_deref()) {
            Ok(r) => report.settings = Some(r),
            Err(e) => extra.push(format!("기기 설정: {e}")),
        }
        match import_renderer(&p.source.dir, data_dir, p.renderer_zip.as_deref()) {
            Ok(r) => report.renderer = r,
            Err(e) => extra.push(format!("도구 화면 저장 값: {e}")),
        }
        if let Some(config) = preserved_config(data_dir) {
            let (next, notes) = apply_hotkeys(bindings, &config);
            report.hotkey_notes = notes;
            if next != bindings {
                hotkeys = Some(next);
            }
        }
    }
    let mut not_imported = report.not_imported_lines();
    not_imported.extend(extra);
    Ok(Applied {
        imported: report.imported_lines(),
        not_imported,
        hotkeys,
    })
}

/// 시작할 때 준비한 가져오기를 적용한다. 기다리는 것이 없으면 `None`.
pub fn apply_pending(
    data_dir: &Path,
    bindings: &[(HotkeyAction, KeyChord)],
    now_ms: i64,
) -> Option<Result<Applied, String>> {
    let path = data_dir.join(STAGING).join(PENDING);
    let raw = fs::read_to_string(&path).ok()?;
    let value: Value = serde_json::from_str(&raw).unwrap_or(Value::Null);
    let kind = text(&value, "kind").and_then(|k| parse_kind(&k));
    let dir = text(&value, "dir").unwrap_or_default();
    let result = read_pending(&value).and_then(|p| apply(&p, data_dir, bindings, now_ms));
    match &result {
        Ok(a) => {
            // 기기 설정·도구 저장소는 새로 가져온 기존 값에서 다시 고른다.
            tw_store::device_config::forget(data_dir);
            tw_store::tool_storage::forget(data_dir);
            write_result(data_dir, kind, &dir, true, &a.imported, &a.not_imported)
        }
        Err(e) => write_result(
            data_dir,
            kind,
            &dir,
            false,
            &[],
            &[format!("가져오지 못했습니다: {e}")],
        ),
    }
    discard(data_dir);
    Some(result)
}

/// 지난 가져오기 결과.
pub fn load_result(data_dir: &Path) -> Option<ResultView> {
    let v: Value = serde_json::from_str(&fs::read_to_string(data_dir.join(RESULT)).ok()?).ok()?;
    let lines = |key: &str| -> Vec<String> {
        v.get(key)
            .and_then(Value::as_array)
            .map(|a| {
                a.iter()
                    .filter_map(|s| s.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default()
    };
    Some(ResultView {
        kind: text(&v, "kind")
            .and_then(|k| parse_kind(&k))
            .unwrap_or(SourceKind::Installer),
        dir: PathBuf::from(text(&v, "dir").unwrap_or_default()),
        success: v.get("success").and_then(Value::as_bool).unwrap_or(false),
        imported: lines("imported"),
        not_imported: lines("notImported"),
        seen: v.get("seen").and_then(Value::as_bool).unwrap_or(true),
    })
}

/// 결과를 본 것으로 적는다 (다음 시작 때 마법사를 저절로 열지 않는다).
pub fn mark_seen(data_dir: &Path) {
    let path = data_dir.join(RESULT);
    let Some(mut v) = fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        return;
    };
    v["seen"] = json!(true);
    let _ = fs::write(path, v.to_string());
}

/// 가져온 원본의 정리 계획.
pub fn cleanup(
    result: &ResultView,
    data_dir: &Path,
    probe: &dyn SystemProbe,
) -> Result<CleanupPlan, String> {
    let source = inspect(result.kind, &result.dir).unwrap_or(LegacySource {
        kind: result.kind,
        dir: result.dir.clone(),
        has_database: false,
        database_bytes: 0,
        has_config: false,
        last_modified: None,
    });
    plan_cleanup(&source, data_dir, probe).map_err(err)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use tw_core::local_time::FixedOffset;

    const START_DB: &str = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../tw-store/tests/fixtures/recording_start.db"
    );

    pub(crate) struct Temp(pub PathBuf);
    impl Temp {
        pub fn new(name: &str) -> Self {
            let nanos = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let dir = std::env::temp_dir().join(format!(
                "tw-app-import-{name}-{}-{nanos}",
                std::process::id()
            ));
            fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// 화면 대조용: `TWEAK_MOCK_SRC`(기존 앱 데이터 사본 폴더)를 `TWEAK_MOCK_DST`(TWeak 데이터 폴더)로 가져온다.
    /// 실제 사용자 폴더는 건드리지 않게 둘 다 직접 지정해야 하며, 평소 테스트에서는 돌지 않는다.
    #[test]
    #[ignore]
    fn import_mock_data_for_screen_comparison() {
        let (Ok(src), Ok(dst)) = (
            std::env::var("TWEAK_MOCK_SRC"),
            std::env::var("TWEAK_MOCK_DST"),
        ) else {
            return;
        };
        let source = inspect(SourceKind::Installer, Path::new(&src)).expect("원본 사본 폴더");
        let data = PathBuf::from(dst);
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_millis() as i64;
        let p = prepare(
            &source,
            &data,
            &Idle(false),
            crate::recording::validate_store,
            &FixedOffset::KST,
            now,
        )
        .unwrap();
        queue(&p, &data, true, None).unwrap();
        let applied = apply_pending(&data, &tw_core::default_bindings(), now)
            .unwrap()
            .unwrap();
        println!("imported: {:?}", applied.imported);
        println!("not imported: {:?}", applied.not_imported);
    }

    pub(crate) struct Idle(pub bool);
    impl ProcessProbe for Idle {
        fn running(&self) -> Option<Vec<String>> {
            Some(if self.0 {
                vec!["twOverlay.exe".into()]
            } else {
                Vec::new()
            })
        }
    }

    pub(crate) fn legacy(t: &Temp) -> LegacySource {
        let dir = t.0.join("twOverlay");
        fs::create_dir_all(&dir).unwrap();
        fs::copy(START_DB, dir.join("app-data.db")).unwrap();
        fs::write(
            dir.join("device-state.json"),
            r#"{"version":1,"deviceId":"dev-old-pc"}"#,
        )
        .unwrap();
        fs::write(
            dir.join("config.json"),
            r#"{"shortcuts":{"toggleDock":"CommandOrControl+Shift+K"},"userServer":7}"#,
        )
        .unwrap();
        inspect(SourceKind::Installer, &dir).unwrap()
    }

    const NOW: i64 = 1_796_439_600_000;

    #[test]
    fn prepares_queues_and_applies_on_start() {
        let t = Temp::new("flow");
        let source = legacy(&t);
        let data = t.0.join("TWeak");
        let local = FixedOffset::KST;

        let e = prepare(
            &source,
            &data,
            &Idle(true),
            crate::recording::validate_store,
            &local,
            NOW,
        )
        .unwrap_err();
        assert_eq!(e, ImportError::OldAppRunning.to_string());

        let p = prepare(
            &source,
            &data,
            &Idle(false),
            crate::recording::validate_store,
            &local,
            NOW,
        )
        .unwrap();
        assert_eq!(p.decision, Decision::Fresh);
        assert_eq!(p.device.as_deref(), Some("dev-old-pc"));
        assert!(!p.summary.profiles.is_empty());
        assert_eq!(
            p.backup.path,
            data.join("backups").join("twOverlay-20261205-120000.zip")
        );
        assert!(p.backup.path.is_file());
        assert!(!has_pending(&data));
        queue(&p, &data, false, None).unwrap();
        assert!(has_pending(&data));

        fs::write(data.join("device-config.json"), r#"{"masterMute":true}"#).unwrap();
        fs::write(data.join("tool-storage.json"), "{}").unwrap();
        let bindings = tw_core::default_bindings();
        let applied = apply_pending(&data, &bindings, NOW).unwrap().unwrap();
        assert!(applied.imported[0].starts_with("프로필 "));
        // 기기 설정은 새로 가져온 설정에서 다시 고른다.
        assert!(!data.join("device-config.json").exists());
        assert!(!data.join("tool-storage.json").exists());
        assert!(
            applied
                .not_imported
                .iter()
                .any(|l| l.starts_with("Google Drive 연결"))
        );
        // 기존 단축키를 TWeak 표에 반영한다.
        let next = applied.hotkeys.unwrap();
        assert_ne!(next, bindings);
        assert!(data.join("app-data.db").is_file());
        assert!(!data.join(STAGING).exists());
        assert!(apply_pending(&data, &bindings, NOW).is_none());

        let result = load_result(&data).unwrap();
        assert!(result.success && !result.seen);
        assert_eq!(result.dir, source.dir);
        mark_seen(&data);
        assert!(load_result(&data).unwrap().seen);

        // 같은 원본은 이미 가져옴이고 백업을 만들지 않는다.
        let again = prepare(
            &source,
            &data,
            &Idle(false),
            crate::recording::validate_store,
            &local,
            NOW + 1000,
        )
        .unwrap();
        assert_eq!(again.decision, Decision::AlreadyImported);
        assert_eq!(again.backup, BackupReport::default());
        discard(&data);
        assert!(!has_pending(&data));
    }

    /// 기존 앱 "백업 만들기"와 같은 모양(맨 위에 `renderer-storage.json`)의 ZIP
    pub(crate) fn renderer_zip(t: &Temp, name: &str, values: Option<Value>) -> PathBuf {
        let dir = t.0.join(format!("{name}-src"));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("config.json"), "{}").unwrap();
        if let Some(values) = values {
            fs::write(
                dir.join("renderer-storage.json"),
                json!({"schemaVersion": 1, "values": values}).to_string(),
            )
            .unwrap();
        }
        let zip = t.0.join(format!("{name}.zip"));
        backup_folder(&dir, &zip, &FixedOffset::KST).unwrap();
        zip
    }

    #[test]
    fn chosen_backup_zip_beats_migration_and_seeds_tools() {
        let t = Temp::new("zip");
        let source = legacy(&t);
        let migration = source.dir.join("migration");
        fs::create_dir_all(&migration).unwrap();
        fs::write(
            migration.join("renderer-storage.json"),
            r#"{"schemaVersion":1,"values":{"tc_qty":"1"}}"#,
        )
        .unwrap();
        let data = t.0.join("TWeak");
        let zip = renderer_zip(
            &t,
            "good",
            Some(json!({"tc_qty": "7", "evo_price_a": "30"})),
        );
        let before = fs::read(&zip).unwrap();
        let p = prepare(
            &source,
            &data,
            &Idle(false),
            crate::recording::validate_store,
            &FixedOffset::KST,
            NOW,
        )
        .unwrap();
        queue(&p, &data, false, Some(&zip)).unwrap();
        let a = apply_pending(&data, &tw_core::default_bindings(), NOW)
            .unwrap()
            .unwrap();
        assert!(
            a.imported
                .contains(&"도구 화면 저장 값 2개 (고른 백업 파일)".to_string())
        );
        assert!(!a.not_imported.iter().any(|l| l.contains("화면 저장 값")));
        let tools = tw_store::tool_storage::ToolStorage::open(&data);
        assert_eq!(tools.get("tc_qty"), Some("7"));
        assert_eq!(tools.get("evo_price_a"), Some("30"));
        assert_eq!(fs::read(&zip).unwrap(), before, "백업 파일은 읽기만 한다");
    }

    #[test]
    fn merging_fills_only_missing_tool_values() {
        use crate::tool_store::MemoryToolStore;
        let t = Temp::new("merge");
        let zip = renderer_zip(
            &t,
            "good",
            Some(json!({"tc_qty": "7", "evo_price_a": "30"})),
        );
        let store = MemoryToolStore::default();
        store
            .values
            .borrow_mut()
            .insert("tc_qty".into(), "99".into());
        let values = read_renderer_zip(&zip).unwrap();
        // 저장하지 못하면 아무것도 바꾸지 않는다.
        *store.fail.borrow_mut() = true;
        assert!(merge_renderer(values.clone(), &store).is_err());
        assert_eq!(store.keys(), ["tc_qty"]);
        *store.fail.borrow_mut() = false;
        assert_eq!(merge_renderer(values.clone(), &store).unwrap(), (1, 1));
        assert_eq!(store.get("tc_qty").as_deref(), Some("99"));
        assert_eq!(store.get("evo_price_a").as_deref(), Some("30"));
        assert_eq!(merge_renderer(values, &store).unwrap(), (0, 2));

        // 쓰던 프리셋이 있으면 백업의 "지금 프리셋"만 따로 넣지 않는다.
        let store = MemoryToolStore::default();
        store
            .values
            .borrow_mut()
            .insert("buff_presets".into(), "[]".into());
        let linked = vec![
            ("buff_presets".to_string(), "[1]".to_string()),
            ("buff_active_preset_id".to_string(), "1".to_string()),
            ("tc_to".to_string(), "5".to_string()),
        ];
        assert_eq!(merge_renderer(linked, &store).unwrap(), (1, 2));
        assert_eq!(store.get("buff_active_preset_id"), None);

        let none = renderer_zip(&t, "none", None);
        assert!(
            read_renderer_zip(&none)
                .unwrap_err()
                .contains("화면 저장 값이 없습니다")
        );
        let odd = renderer_zip(&t, "odd", Some(json!({"token": "x"})));
        assert!(
            read_renderer_zip(&odd)
                .unwrap_err()
                .contains("지원하지 않는")
        );
        fs::write(t.0.join("bad.zip"), b"not a zip").unwrap();
        assert!(read_renderer_zip(&t.0.join("bad.zip")).is_err());
    }

    #[test]
    fn replacing_needs_confirmation_and_failure_is_reported() {
        let t = Temp::new("replace");
        let source = legacy(&t);
        let data = t.0.join("TWeak");
        fs::create_dir_all(&data).unwrap();
        // TWeak에 이미 다른 데이터가 있다.
        fs::copy(START_DB, data.join("app-data.db")).unwrap();
        let mut p = prepare(
            &source,
            &data,
            &Idle(false),
            crate::recording::validate_store,
            &FixedOffset::KST,
            NOW,
        )
        .unwrap();
        assert!(matches!(p.decision, Decision::Replace { .. }));
        assert_eq!(
            queue(&p, &data, false, None).unwrap_err(),
            ImportError::NeedsConfirmation.to_string()
        );
        // 적용 전에 사본이 사라지면 실패를 남기고 대기를 지운다.
        p.snapshot.database = data.join(STAGING).join("없음.db");
        queue(&p, &data, true, None).unwrap();
        let e = apply_pending(&data, &tw_core::default_bindings(), NOW)
            .unwrap()
            .unwrap_err();
        assert!(e.contains("다시 가져와 주세요"));
        let result = load_result(&data).unwrap();
        assert!(!result.success);
        assert!(result.not_imported[0].starts_with("가져오지 못했습니다"));
        assert!(!has_pending(&data));
    }
}
