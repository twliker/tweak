//! 동기화 모델 (기존 `profileSyncModel.ts`의 `ProfileSyncModel`): 이 기기 다시 기록(rebase), 전송 묶음과 크기 계획,
//! 전송 확인, 다른 PC 묶음 병합, 필드별 선택(view), 확인할 변경(reviews)·직접 고르기(resolve), 원본에 반영(apply),
//! 원격 가져오기 준비.
//!
//! - 후보가 여러 개면 인터넷 시각이 오차 범위를 넘어 확실히 늦은 값만 자동으로 고른다. 아니면 확인할 변경으로 남긴다.
//!   삭제는 하나라도 있으면 삭제, 프로필 생성 시각은 가장 이른 값, v3.2.2 PC별 설정은 이어 붙여 정한다.
//! - 숙제 진행은 지금 주기에 살아 있는 기록만 후보다(규칙이 바뀐 뒤의 이전 주기·만료된 기록 제외). 목표를 넘은 횟수는
//!   목표로 맞춰 다시 보낸다.
//! - 지금 플레이 중인 프로필의 이름·서버·삭제, 대기 기록이 남은 프로필의 삭제, 설정 창 프로필의 삭제는 자동으로 반영하지 않는다.
//! - 반영은 원본 DB만 바꾼다. 화면·기록 재생·HUD 갱신은 부르는 쪽이 한다.

use std::collections::{HashMap, HashSet};

use rusqlite::{OptionalExtension, params};
use serde_json::{Map, Value, json};

use super::capture::{
    Cell, Snapshot, causal_heads, comparable, has_progress_edit, is_progress_key, is_rule_key,
    js_max, key, merge_cells, opt_equal, parse_key, part, progress_cell, snapshot_for_storage,
    truthy,
};
use super::keys::{
    MAX_PROFILE_TOOL_VALUE_LENGTH, PROFILE_SETTING_KEYS, cycle_end, cycle_start, is_profile_server,
    is_syncable_tool_value,
};
use super::validate::{self, CellStatus, MAX_CELLS, MAX_FILE_BYTES};
use super::{ClockStamp, ProfileError, ProfileStore, Result};
use crate::js;

/// 앱이 첫 프로필에 넣은 초기값 (`app_meta`)
const SEEDED_SETTINGS: &str = "seeded_profile_settings";
const DAY_MS: f64 = 86_400_000.0;
const LEGACY_SYNC_ID_PREFIX: &str = "legacy-character-";
const LEGACY_MEMO_SEPARATOR: &str = "\n---\n";

/// 확인할 변경 하나.
#[derive(Clone, Debug, PartialEq)]
pub struct SyncReview {
    pub key: String,
    pub label: String,
    pub current: Value,
    /// `conflict`, `playing-profile`, `pending-records`, `settings-profile`
    pub reason: &'static str,
    pub candidates: Vec<ReviewCandidate>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReviewCandidate {
    pub id: String,
    pub device: String,
    pub changed_at: Value,
    pub value: Value,
}

/// 전송 계획.
#[derive(Clone, Debug)]
pub struct UploadPlan {
    pub envelope: Value,
    /// 기존 `uploadSizing` (JSON 키 순서 유지)
    pub sizing: Value,
    pub held: Vec<String>,
}

/// 반영·확인에 쓰는 바깥 정보.
pub struct SyncContext<'f> {
    /// 설정 창이 보고 있는 프로필 (삭제를 자동 반영하지 않는다)
    pub settings_profile: Option<String>,
    /// 원격 프로필을 받을 때 다시 써도 되는 빈 기본 프로필인지
    pub can_reuse_placeholder: &'f dyn Fn(&str) -> bool,
}

pub(crate) struct View {
    pub snapshot: Snapshot,
    pub values: Vec<(String, Vec<Cell>)>,
    pub progress: HashMap<String, Vec<Cell>>,
    /// 진행 키에서 고른 후보 (원본 셀)
    pub selected_progress: HashMap<String, Cell>,
    pub now: f64,
    pub rule_cutoffs: HashMap<String, f64>,
    pub next_projection_at: Option<f64>,
}

fn bytes(v: &Value) -> usize {
    js::stringify(v).len()
}

fn is_deletion_key(p: &[String]) -> bool {
    part(p, 0) == "profile" && part(p, 2) == "deleted"
        || part(p, 0) == "homework" && part(p, 3) == "deleted"
}

fn is_profile_created_key(p: &[String]) -> bool {
    part(p, 0) == "profile" && part(p, 2) == "created"
}

fn is_legacy_device_local(p: &[String]) -> bool {
    part(p, 0) == "setting"
        && p.len() == 3
        && ["pinnedNoteText", "digsiteHudEnabled"].contains(&part(p, 2))
}

fn cs(rule: &Value, at: f64) -> f64 {
    cycle_start(rule, at).unwrap_or(f64::NAN)
}

fn ce(rule: &Value, at: f64) -> f64 {
    cycle_end(rule, at).unwrap_or(f64::NAN)
}

fn js_min(a: f64, b: f64) -> f64 {
    if a.is_nan() || b.is_nan() {
        f64::NAN
    } else {
        a.min(b)
    }
}

fn clock_number(c: &Cell, k: &str) -> Option<f64> {
    c.clock
        .get(k)
        .filter(|v| !v.is_null())
        .and_then(Value::as_f64)
}

/// 인터넷 시각이 확실히 늦은 값 (기존 `selectSyncWinner`).
fn select_winner<'c>(
    values: &'c [Cell],
    comparable: &dyn Fn(&Cell, &Cell) -> bool,
) -> Option<&'c Cell> {
    let first = values.first()?;
    if values.iter().all(|v| comparable(v, first)) {
        return Some(first);
    }
    let utc = |c: &Cell| {
        c.clock
            .get("utcMs")
            .and_then(Value::as_f64)
            .unwrap_or(f64::NAN)
    };
    let unc = |c: &Cell| {
        c.clock
            .get("uncertaintyMs")
            .and_then(Value::as_f64)
            .unwrap_or(f64::INFINITY)
    };
    let internet = |c: &Cell| c.clock.get("source").and_then(Value::as_str) == Some("internet");
    values.iter().find(|v| {
        internet(v)
            && values
                .iter()
                .all(|o| comparable(v, o) || internet(o) && utc(v) - unc(v) > utc(o) + unc(o))
    })
}

fn same_value(a: &Cell, b: &Cell) -> bool {
    js::equal(&a.value, &b.value)
}

/// JS `x || 0` (없거나 거짓이면 0).
fn or_zero(v: Option<&Value>) -> f64 {
    match v.filter(|x| truthy(Some(x))) {
        Some(x) => number_value(Some(x)),
        None => 0.0,
    }
}

fn number_value(v: Option<&Value>) -> f64 {
    match v {
        Some(Value::Number(n)) => n.as_f64().unwrap_or(f64::NAN),
        Some(Value::String(s)) => {
            let t = s.trim();
            if t.is_empty() {
                0.0
            } else {
                t.parse().unwrap_or(f64::NAN)
            }
        }
        Some(Value::Bool(b)) => f64::from(*b),
        Some(Value::Null) => 0.0,
        _ => f64::NAN,
    }
}

/// 가장 이른 생성 시각 (기존 `selectEarliestCreated`).
fn select_earliest_created(values: &[Cell]) -> Option<&Cell> {
    let mut best: Option<&Cell> = None;
    for v in values {
        let better = match best {
            None => true,
            Some(b) => {
                let (x, y) = (number_value(Some(&v.value)), number_value(Some(&b.value)));
                x < y || x == y && v.device < b.device
            }
        };
        if better {
            best = Some(v);
        }
    }
    best
}

/// v3.2.2 PC별 설정의 이전 값끼리는 확인 없이 정한다 (기존 `selectLegacyDeviceLocalSetting`).
fn select_legacy_device_local(k: &str, heads: &[Cell]) -> Option<Cell> {
    let p = parse_key(k);
    if !is_legacy_device_local(&p)
        || heads.len() < 2
        || heads
            .iter()
            .any(|h| h.clock.get("legacyMigration") != Some(&Value::Bool(true)))
        || heads.iter().all(|h| js::equal(&h.value, &heads[0].value))
    {
        return None;
    }
    let mut ordered: Vec<&Cell> = heads.iter().collect();
    ordered.sort_by(|a, b| {
        crate::diary::locale_cmp(&a.device, &b.device).then(
            a.sequence
                .partial_cmp(&b.sequence)
                .unwrap_or(std::cmp::Ordering::Equal),
        )
    });
    let mut out = ordered[0].clone();
    if part(&p, 2) == "digsiteHudEnabled" {
        out.value = Value::Bool(ordered.iter().any(|h| h.value == Value::Bool(true)));
        return Some(out);
    }
    let mut texts: Vec<&str> = Vec::new();
    for h in &ordered {
        if let Value::String(s) = &h.value
            && !js::trim(s).is_empty()
            && !texts.iter().any(|t| js::trim(t) == js::trim(s))
        {
            texts.push(s);
        }
    }
    let value = Value::from(texts.join(LEGACY_MEMO_SEPARATOR));
    if validate::valid_portable_setting(part(&p, 2), &value) {
        out.value = value;
        Some(out)
    } else {
        None
    }
}

/// (횟수, 완료) (기존 `effectiveProgress`).
fn effective_progress(progress: &Value, max: f64) -> (f64, bool) {
    let state = progress.get("state");
    let current = state
        .and_then(|s| s.get("currentCount"))
        .filter(|v| !v.is_null());
    let completed = state
        .and_then(|s| s.get("isCompleted"))
        .is_some_and(|v| truthy(Some(v)));
    let count = match current {
        Some(c) => number_value(Some(c)),
        None => {
            if completed {
                max
            } else {
                0.0
            }
        }
    };
    (js_min(max, count), count >= max)
}

fn progress_comparable(max: f64) -> impl Fn(&Cell, &Cell) -> bool {
    move |a, b| effective_progress(&a.value, max) == effective_progress(&b.value, max)
}

fn max_count(snapshot: &Snapshot, p: &[String]) -> f64 {
    let n = number_value(snapshot.get(&key(&[part(p, 0), part(p, 1), part(p, 2), "maxCount"])));
    if n.is_nan() || n == 0.0 { 1.0 } else { n }
}

/// 받은 설정에 이 PC의 알림음을 다시 붙인다 (기존 `withLocalSounds`).
fn with_local_sounds(field: &str, value: &Value, prior: Option<&Value>) -> Value {
    if !truthy(Some(value)) || !["customAlerts", "fieldBossSettings"].contains(&field) {
        return value.clone();
    }
    let merge = |v: &Value, p: Option<&Value>| -> Value {
        let mut m = v.as_object().cloned().unwrap_or_default();
        let sound = p
            .and_then(|p| p.get("soundFile"))
            .filter(|s| truthy(Some(s)))
            .cloned()
            .unwrap_or(Value::from("orb.mp3"));
        js::set(&mut m, "soundFile", sound);
        if let Some(volume) = p.and_then(|p| p.get("volume")) {
            js::set(&mut m, "volume", volume.clone());
        }
        Value::Object(m)
    };
    match value {
        Value::Array(items) => Value::Array(
            items
                .iter()
                .map(|v| {
                    let found = prior.and_then(Value::as_array).and_then(|a| {
                        a.iter()
                            .find(|p| p.get("id").is_some() && opt_equal(p.get("id"), v.get("id")))
                    });
                    merge(v, found)
                })
                .collect(),
        ),
        Value::Object(m) => Value::Object(
            m.iter()
                .map(|(k, v)| (k.clone(), merge(v, prior.and_then(|p| p.get(k)))))
                .collect(),
        ),
        other => other.clone(),
    }
}

fn label_name(field: &str) -> Option<&'static str> {
    Some(match field {
        "name" => "이름",
        "userServer" => "서버",
        "deleted" => "삭제",
        "progress" => "숙제 진행",
        "excluded" => "숙제 참여 제외",
        "position" => "숙제 순서",
        "pinnedNoteText" => "메모",
        "buffTimerWarnSeconds" => "버프 경고 시점",
        "lootKeywords" => "득템 키워드",
        "customAlerts" => "사용자 지정 알림",
        "buffTimerEnabled" => "버프 감지",
        "buffTimerBuffs" => "감지할 버프",
        "buffTimerAudioAlert" => "버프 소리 알림",
        "buffTimerVisualAlert" => "버프 시각 알림",
        "buffTimerCenterAlert" => "버프 중앙 알림",
        "xpAutoStart" => "경험치 자동 시작",
        "xpAutoPauseEnabled" => "경험치 자동 일시정지",
        "xpAutoPauseSeconds" => "경험치 일시정지 대기",
        "xpEfficiencyAlertEnabled" => "경험치 효율 경고",
        "xpEfficiencyDropPercent" => "효율 하락 기준",
        "xpEfficiencyMinAmount" => "효율 경고 최소량",
        "ignoreNegativeXp" => "음수 경험치 제외",
        "huntingExpDopings" => "경험치 계산 도핑",
        "huntingExpGrounds" => "경험치 계산 사냥터",
        "huntingExpSelectedGroundId" => "선택한 사냥터",
        "huntingExpKillsPerHour" => "시간당 처치 수",
        "huntingExpHappyHour" => "해피아워",
        "huntingExpHappyHourDouble" => "해피아워 2배",
        "huntingExpPetSanctum" => "펫 스킬 경험의 성소",
        "huntingExpAddedDopings" => "새 기본 도핑 추가",
        "fieldBossNotifyEnabled" => "필드보스 알림",
        "fieldBossNotifyOffsets" => "필드보스 사전 알림",
        "fieldBossSettings" => "필드보스별 알림",
        "bossEntryCountdownBosses" => "보스 입장 안내",
        "abandonedEnabled" => "어밴던로드 감지",
        "abandonedAutoHideMinutes" => "어밴던로드 자동 숨김",
        "digsiteHudEnabled" => "발굴지 안내",
        "essenceAlertEnabled" => "경험의 정수 알림",
        "specialMonsterAlertEnabled" => "특수 몬스터 알림",
        "golgothaAlertEnabled" => "골고다 알림",
        "abandonedAlertEnabled" => "어밴던로드 알림",
        "pittaHillAlertEnabled" => "필멸의 땅 알림",
        "questCompleteAlertEnabled" => "도전과제 완료 알림",
        "abyssTreasureAlertEnabled" => "심연의 보물창고 알림",
        "waveMonsterWarningEnabled" => "몬스터 웨이브 안내",
        "ethosAlertEnabled" => "에토스 알림",
        "abyssApostleAlertEnabled" => "심연의 사도 알림",
        "lokagosAlertEnabled" => "로카고스 알림",
        "supplyHelperEnabled" => "보급품 안내",
        "tradeServer" => "거래 검색 서버",
        "tradeKeywords" => "거래 검색 키워드",
        "tradeNotify" => "거래 알림",
        "wordAlarmEnabled" => "지정 단어 알림",
        "wordAlarmKeywords" => "지정 단어",
        "wordAlarmHistoryEnabled" => "지정 단어 이력",
        "shoutKeywords" => "외치기 키워드",
        "galleryKeywords" => "갤러리 키워드",
        "galleryNotify" => "갤러리 알림",
        "nicknameNotes" => "닉네임 메모",
        "discordKeywords" => "디스코드 키워드",
        "discordRules" => "디스코드 알림 조건",
        "category" => "숙제 분류",
        "isVisible" => "숙제 표시",
        "isCustom" => "사용자 지정 숙제",
        "resetRule" => "초기화 주기",
        "maxCount" => "목표 횟수",
        "auto" => "자동 감지",
        "autoType" => "감지 방식",
        "autoDescription" => "자동 감지 설명",
        "buff_presets" => "도핑 프리셋",
        "buff_current_selection" => "선택한 도핑",
        "buff_active_preset_id" => "선택한 도핑 프리셋",
        "tw-coefficient-calculator-profiles-v1" => "계수 계산 프리셋",
        "tw-coefficient-calculator-profiles-v1_last" => "선택한 계산 프리셋",
        "tw-coefficient-calculator-settings-v7final" => "계수 계산 입력",
        "tw-coefficient-damage-v1" => "대미지 계산 설정",
        "tw-weekly-seed-v1" => "주간 시드 난이도",
        "tw-eta-calculator-v1" => "에타 계산기 입력",
        "tw-redistribution-v1" => "재분배 과정",
        _ => return None,
    })
}

/// JS `String(v)` (이름 표시용)
fn js_display(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(a) => a
            .iter()
            .map(|x| {
                if x.is_null() {
                    String::new()
                } else {
                    js_display(x)
                }
            })
            .collect::<Vec<_>>()
            .join(","),
        Value::Object(_) => "[object Object]".into(),
        other => js::stringify(other),
    }
}

fn label_of(k: &str, snapshot: &Snapshot) -> String {
    let p = parse_key(k);
    let name = snapshot
        .get(&key(&["profile", part(&p, 1), "name"]))
        .filter(|v| truthy(Some(v)))
        .map_or("프로필".to_string(), js_display);
    let last = p.last().map_or("", String::as_str);
    if part(&p, 0) == "shared" {
        return format!(
            "공통 설정 · {}",
            label_name(part(&p, 1)).unwrap_or("알림 설정")
        );
    }
    let homework = if part(&p, 0) == "homework" {
        let item = snapshot
            .get(&key(&["homework", part(&p, 1), part(&p, 2), "name"]))
            .filter(|v| truthy(Some(v)))
            .map_or("숙제".to_string(), js_display);
        format!("{item} · ")
    } else {
        String::new()
    };
    format!(
        "{name} · {homework}{}",
        label_name(last).unwrap_or("프로필 설정")
    )
}

fn cell_value(cells: &Map<String, Value>, k: &str) -> Option<Value> {
    cells.get(k).and_then(|c| c.get("value")).cloned()
}

/// 첫 연결 선택 화면에 보일 Google 프로필.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RemoteProfile {
    /// 원격 ID
    pub id: String,
    pub name: String,
    /// 7: 하이아칸, 16: 네냐플
    pub server: i64,
}

/// 받은 묶음만 병합해 프로필 목록을 만든다 (기존 `remotePreview`).
/// 순서가 불확실한 이름·서버는 임의로 정하지 않고 둘째 값(확인할 프로필 수)으로 센다.
pub fn remote_preview<'e>(
    envelopes: impl IntoIterator<Item = &'e Value>,
) -> Result<(Vec<RemoteProfile>, usize)> {
    #[derive(Default)]
    struct Identity {
        name: Vec<Cell>,
        server: Vec<Cell>,
        deleted: bool,
    }
    let mut identities: Vec<(String, Identity)> = Vec::new();
    let mut index: HashMap<String, usize> = HashMap::new();
    for envelope in envelopes {
        let Some(cells) = envelope.get("cells").and_then(Value::as_object) else {
            continue;
        };
        for (k, cell) in cells {
            let p = parse_key(k);
            let (kind, id, field) = (part(&p, 0), part(&p, 1), part(&p, 2));
            if !(kind == "profile" && matches!(field, "name" | "deleted")
                || kind == "setting" && field == "userServer")
            {
                continue;
            }
            let at = *index.entry(id.to_string()).or_insert_with(|| {
                identities.push((id.to_string(), Identity::default()));
                identities.len() - 1
            });
            let identity = &mut identities[at].1;
            match field {
                "deleted" => identity.deleted |= cell.get("value") == Some(&Value::Bool(true)),
                "name" => identity.name.push(Cell::from_json(cell)?),
                _ => identity.server.push(Cell::from_json(cell)?),
            }
        }
    }
    let winner = |cells: Vec<Cell>| -> Result<Value> {
        let heads = merge_cells(cells, &[])?;
        Ok(select_winner(&heads, &same_value).map_or(Value::Null, |c| c.value.clone()))
    };
    let mut profiles = Vec::new();
    let mut conflicts = 0;
    for (id, identity) in identities {
        if identity.deleted {
            continue;
        }
        let (name, server) = (winner(identity.name)?, winner(identity.server)?);
        match (
            name.as_str().filter(|n| !js::trim(n).is_empty()),
            server.as_i64(),
        ) {
            (Some(name), Some(number)) if is_profile_server(&server) => {
                profiles.push(RemoteProfile {
                    id,
                    name: name.to_string(),
                    server: number,
                })
            }
            _ => conflicts += 1,
        }
    }
    profiles.sort_by(|a, b| crate::diary::locale_cmp(&a.id, &b.id));
    Ok((profiles, conflicts))
}

/// 두 저장 값이 같은지 (객체 키 순서 무시, 기존 `isDeepStrictEqual`).
pub fn same_json(a: &Value, b: &Value) -> bool {
    js::equal(a, b)
}

/// 기존 앱 `JSON.stringify`와 같은 표기 (전송 본문).
pub fn sync_json(v: &Value) -> String {
    js::stringify(v)
}

/// 기존 앱 `JSON.parse`와 같은 읽기 (받은 본문).
pub fn parse_sync_json(text: &str) -> Result<Value> {
    Ok(js::parse(text)?)
}

impl ProfileStore<'_> {
    // ---- 동기화 스케줄러가 쓰는 통로 ----

    /// 동기화 메타 값 (없으면 `None`, 저장한 `null`은 `Some(Null)`).
    pub fn sync_meta(&self, k: &str) -> Result<Option<Value>> {
        self.meta(k)
    }

    pub fn set_sync_meta(&self, k: &str, v: &Value) -> Result<()> {
        self.set_meta(k, v)
    }

    /// 원격 프로필 ID에 이어진 이 PC의 프로필.
    pub fn local_profile_of(&self, remote: &str) -> Result<Option<String>> {
        self.local_sync_profile_id(remote)
    }

    /// 지금 동기화 시각.
    pub fn sync_now(&self) -> ClockStamp {
        self.options.clock.stamp()
    }

    /// 저장할 대기 기록이 남은 프로필 (지우지 않은 것만).
    pub fn profiles_with_pending(&self) -> Result<Vec<String>> {
        let mut stmt = self.conn().prepare(
            "SELECT DISTINCT p.id FROM play_profiles p JOIN pending_profile_events e ON e.assigned_profile_id=p.id
             WHERE p.deleted_at IS NULL AND e.resolved_at IS NULL",
        )?;
        Ok(stmt
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// 실제 사용자 데이터가 없는 기본 슬롯인지 (기존 `isPristineProfilePlaceholder`). Google 가져오기에서 이 슬롯만 재사용한다.
    /// 앱이 처음 넣은 값([`Self::seed_setting`])은 사용자가 바꾼 것으로 치지 않는다.
    pub fn is_pristine_placeholder(&self, id: &str) -> Result<bool> {
        let Some(profile) = self.list(false)?.into_iter().find(|p| p.id == id) else {
            return Ok(false);
        };
        if !profile.name.is_empty()
            || !profile.user_server.is_null()
            || profile.last_used_at.is_some()
            || self.has_pending_for_profile(id)?
            || js::truthy(&self.runtime_state(id)?)
            || !self.tool_values(id)?.is_empty()
        {
            return Ok(false);
        }
        let projected = self.projection(id)?;
        if projected
            .pending_homeworks
            .as_array()
            .is_some_and(|a| !a.is_empty())
        {
            return Ok(false);
        }
        let seeded: Map<String, Value> = self
            .app_meta(SEEDED_SETTINGS)?
            .and_then(|t| serde_json::from_str(&t).ok())
            .unwrap_or_default();
        for k in PROFILE_SETTING_KEYS {
            if k == "userServer" {
                continue;
            }
            if let (Some(a), Some(b)) = (projected.values.get(k), seeded.get(k))
                && js::equal(a, b)
            {
                continue;
            }
            match (projected.values.get(k), self.options.defaults.values.get(k)) {
                (None, None) => {}
                (Some(a), Some(b)) if js::equal(a, b) => {}
                _ => return Ok(false),
            }
        }
        let defaults: Vec<Value> = self
            .options
            .defaults
            .homework
            .iter()
            .map(|item| {
                // 저장한 줄과 같게 JS `undefined` 자리를 뺀다.
                let mut m = crate::checklist::materialize(item)
                    .as_object()
                    .cloned()
                    .unwrap_or_default();
                m.shift_remove("completedState");
                m.insert("completedState".into(), json!({ id: {} }));
                Value::Object(m)
            })
            .collect();
        Ok(js::equal(
            &Value::Array(projected.homework),
            &Value::Array(defaults),
        ))
    }

    /// 새 저장소의 빈 프로필에 앱이 정한 초기값을 넣는다. 넣은 값은 빈 프로필 판정에서 기본값으로 본다.
    pub fn seed_setting(&self, k: &str, value: &Value) -> Result<()> {
        for profile in self.list(false)? {
            self.save_setting(&profile.id, k, Some(value))?;
        }
        self.set_app_meta(SEEDED_SETTINGS, &json!({ k: value }).to_string())
    }

    fn meta_or(&self, k: &str, fallback: Value) -> Result<Value> {
        Ok(self.meta(k)?.unwrap_or(fallback))
    }

    fn vector(&self) -> Result<Map<String, Value>> {
        Ok(match self.meta("vector")? {
            Some(Value::Object(m)) => m,
            _ => Map::new(),
        })
    }

    /// 이 기기의 동기화 작성자 ID (다시 기록하면 바뀐다).
    pub fn sync_device(&self) -> Result<String> {
        let physical = &self.options.device_id;
        Ok(self
            .meta(&format!("writer:{physical}"))?
            .and_then(|v| v.as_str().map(String::from))
            .unwrap_or_else(|| physical.clone()))
    }

    /// 보내지 않은 변경 수.
    pub fn sync_pending(&self) -> Result<f64> {
        let device = self.sync_device()?;
        let vector = self.vector()?;
        let seq = vector
            .get(&device)
            .and_then(Value::as_f64)
            .filter(|n| *n != 0.0)
            .unwrap_or(0.0);
        let acked = number_value(Some(&self.meta_or("acked", Value::from(0))?));
        Ok((seq - acked).max(0.0))
    }

    /// 한도를 넘은 도구 값 개수 (전송에서 뺀다).
    pub fn oversized_tool_count(&self) -> Result<usize> {
        let mut stmt = self.conn().prepare(
            "SELECT t.value FROM profile_tools t JOIN play_profiles p ON p.id=t.profile_id
             WHERE p.deleted_at IS NULL AND length(CAST(t.value AS BLOB))>?",
        )?;
        let rows: Vec<String> = stmt
            .query_map([MAX_PROFILE_TOOL_VALUE_LENGTH as i64], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(rows.iter().filter(|v| !is_syncable_tool_value(v)).count())
    }

    /// 이 기기의 전송 묶음 (기존 `envelope`).
    pub fn sync_envelope(&self) -> Result<Value> {
        let rows: Vec<(String, String)> = {
            let mut stmt = self
                .conn()
                .prepare("SELECT key,value FROM profile_sync_own ORDER BY key")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        let device = self.sync_device()?;
        let sequence = self
            .vector()?
            .get(&device)
            .filter(|v| truthy(Some(v)))
            .cloned()
            .unwrap_or(Value::from(0));
        let mut cells = Map::new();
        for (k, v) in rows {
            js::set(&mut cells, k, js::parse(&v)?);
        }
        Ok(
            json!({"format": "tw-overlay-profiles", "version": 1, "device": device, "sequence": sequence, "cells": cells}),
        )
    }

    /// 다른 PC가 받은 이 기기 묶음이 이 기기 기록보다 앞서 있는지 (되돌린 복원본 감지).
    pub fn writer_rolled_back(&self, envelope: &Value) -> Result<bool> {
        let physical = &self.options.device_id;
        let device = envelope.get("device").and_then(Value::as_str).unwrap_or("");
        if device != physical && !device.starts_with(&format!("{physical}:")) {
            return Ok(false);
        }
        let seq = number_value(envelope.get("sequence"));
        let known = or_zero(self.vector()?.get(device));
        if seq > known {
            return Ok(true);
        }
        let own = self.sync_envelope()?;
        if own.get("device").and_then(Value::as_str) != Some(device) {
            return Ok(false);
        }
        let empty = Map::new();
        let own_cells = own
            .get("cells")
            .and_then(Value::as_object)
            .unwrap_or(&empty);
        Ok(envelope
            .get("cells")
            .and_then(Value::as_object)
            .is_some_and(|cells| {
                cells.iter().any(|(k, v)| {
                    own_cells.get(k).is_some_and(|o| {
                        opt_equal(o.get("sequence"), v.get("sequence")) && !js::equal(o, v)
                    })
                })
            }))
    }

    fn describe_deferred(&self, full: &Value, keys: &[String]) -> Result<Map<String, Value>> {
        let cells = full
            .get("cells")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut labels = Vec::new();
        for k in keys.iter().take(5) {
            let name_key = key(&["profile", part(&parse_key(k), 1), "name"]);
            let mut snap = Snapshot::new();
            if let Some(v) = cell_value(&cells, &name_key) {
                snap.insert(name_key, v);
            }
            labels.push(Value::from(label_of(k, &snap)));
        }
        let mut m = Map::new();
        m.insert("deferredTools".into(), Value::from(keys.len()));
        if !labels.is_empty() {
            m.insert("deferredLabels".into(), Value::Array(labels));
        }
        Ok(m)
    }

    /// 전송 계획: 검증을 통과하지 못한 이 PC의 셀은 이번 파일에서만 빼고, 크기 한도 안에서 일반 변경을 먼저 넣는다.
    pub fn plan_upload(&self, previous: Option<&Value>) -> Result<UploadPlan> {
        let own = self.sync_envelope()?;
        let device = own["device"].as_str().unwrap_or("").to_string();
        let sequence = number_value(own.get("sequence"));
        let own_cells = own["cells"].as_object().cloned().unwrap_or_default();
        let prior: Map<String, Value> = match previous {
            Some(p) if p.get("device").and_then(Value::as_str) == Some(device.as_str()) => p
                .get("cells")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default(),
            _ => Map::new(),
        };
        let mut held: Vec<String> = own_cells
            .iter()
            .filter(|(k, c)| {
                validate::validate_cell(k, c, &device, sequence) == CellStatus::Invalid
            })
            .map(|(k, _)| k.clone())
            .collect();
        held.sort_by(|a, b| a.encode_utf16().cmp(b.encode_utf16()));
        let mut full = own.clone();
        if !held.is_empty() {
            let cells = full["cells"].as_object_mut().unwrap();
            for k in &held {
                cells.shift_remove(k);
                if let Some(p) = prior.get(k)
                    && validate::validate_cell(k, p, &device, sequence) != CellStatus::Invalid
                {
                    cells.insert(k.clone(), p.clone());
                }
            }
        }
        let mut held_sizing = Map::new();
        if !held.is_empty() {
            held_sizing.insert("heldCells".into(), Value::from(held.len()));
            let labels: Vec<Value> = held
                .iter()
                .take(5)
                .map(|k| {
                    let name_key = key(&["profile", part(&parse_key(k), 1), "name"]);
                    let mut snap = Snapshot::new();
                    if let Some(v) = cell_value(&own_cells, &name_key) {
                        snap.insert(name_key, v);
                    }
                    Value::from(label_of(k, &snap))
                })
                .collect();
            held_sizing.insert("heldLabels".into(), Value::Array(labels));
        }
        let full_bytes = bytes(&full);
        let full_cells = full["cells"].as_object().cloned().unwrap_or_default();
        let profile_deleted = |cells: &Map<String, Value>, profile: &str| {
            cell_value(cells, &key(&["profile", profile, "deleted"])) == Some(Value::Bool(true))
        };
        let retains_published_tool = |k: &str| {
            let p = parse_key(k);
            part(&p, 0) == "tool" && !profile_deleted(&full_cells, part(&p, 1))
        };
        let published_missing = prior
            .keys()
            .any(|k| retains_published_tool(k) && !full_cells.contains_key(k));
        if !published_missing && full_bytes <= MAX_FILE_BYTES && full_cells.len() <= MAX_CELLS {
            let mut sizing = Map::new();
            sizing.insert("fullBytes".into(), Value::from(full_bytes));
            sizing.insert("uploadBytes".into(), Value::from(full_bytes));
            sizing.insert("deferredTools".into(), Value::from(0));
            sizing.extend(held_sizing);
            return Ok(UploadPlan {
                envelope: full,
                sizing: Value::Object(sizing),
                held,
            });
        }
        let entries: Vec<(String, Value)> = full_cells
            .iter()
            .filter(|(k, _)| {
                let p = parse_key(k);
                let (scope, profile, item, field) =
                    (part(&p, 0), part(&p, 1), part(&p, 2), part(&p, 3));
                if scope == "shared" {
                    return true;
                }
                if profile_deleted(&full_cells, profile) {
                    return scope == "profile" && item == "deleted";
                }
                scope != "homework"
                    || field == "deleted"
                    || cell_value(&full_cells, &key(&["homework", profile, item, "deleted"]))
                        != Some(Value::Bool(true))
            })
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();
        let is_tool = |k: &str| part(&parse_key(k), 0) == "tool";
        let value_null = |c: &Value| c.get("value").is_none_or(Value::is_null);
        let required: Vec<&(String, Value)> = entries
            .iter()
            .filter(|(k, c)| !is_tool(k) || value_null(c))
            .collect();
        let tools: Vec<&(String, Value)> = entries
            .iter()
            .filter(|(k, c)| is_tool(k) && !value_null(c))
            .collect();
        let mut cells = Map::new();
        for (k, c) in &required {
            cells.insert(k.clone(), c.clone());
        }
        for (k, c) in &prior {
            if retains_published_tool(k) && !cells.contains_key(k) {
                cells.insert(k.clone(), c.clone());
            }
        }
        let mut envelope = full.clone();
        envelope["cells"] = Value::Object(cells);
        let mut upload_bytes = bytes(&envelope) as i64;
        let mut count = envelope["cells"].as_object().unwrap().len();
        let budget = (MAX_FILE_BYTES as i64).max(upload_bytes);
        let mut deferred: Vec<String> = Vec::new();
        let published: Vec<&&(String, Value)> = tools
            .iter()
            .filter(|(k, _)| prior.contains_key(k))
            .collect();
        let reductions: Vec<&&(String, Value)> = published
            .iter()
            .copied()
            .filter(|(k, c)| bytes(c) <= bytes(&prior[k]))
            .collect();
        let reduced: HashSet<&String> = reductions.iter().map(|(k, _)| k).collect();
        let order: Vec<&&(String, Value)> = reductions
            .iter()
            .copied()
            .chain(
                published
                    .iter()
                    .copied()
                    .filter(|(k, _)| !reduced.contains(k)),
            )
            .chain(tools.iter().filter(|(k, _)| !prior.contains_key(k)))
            .collect();
        for (k, cell) in order.into_iter().map(|e| (&e.0, &e.1)) {
            let cells = envelope["cells"].as_object_mut().unwrap();
            let existing = cells.get(k).cloned();
            let add = match &existing {
                Some(e) => bytes(cell) as i64 - bytes(e) as i64,
                None => {
                    (bytes(&Value::from(k.clone())) + 1 + bytes(cell) + usize::from(count > 0))
                        as i64
                }
            };
            if upload_bytes + add > budget || existing.is_none() && count >= MAX_CELLS {
                deferred.push(k.clone());
                continue;
            }
            cells.insert(k.clone(), cell.clone());
            upload_bytes += add;
            if existing.is_none() {
                count += 1;
            }
        }
        let mut sizing = Map::new();
        sizing.insert("fullBytes".into(), Value::from(full_bytes));
        sizing.insert("uploadBytes".into(), Value::from(upload_bytes));
        sizing.extend(self.describe_deferred(&full, &deferred)?);
        sizing.extend(held_sizing);
        Ok(UploadPlan {
            envelope,
            sizing: Value::Object(sizing),
            held,
        })
    }

    /// 전송 확인. 실제로 받은 도구 값만 완료로 본다.
    pub fn acknowledge_envelope(
        &self,
        envelope: &Value,
        legacy_boundary: Option<f64>,
        sizing: Option<&Value>,
    ) -> Result<()> {
        let seq = number_value(envelope.get("sequence"));
        if seq < number_value(Some(&self.meta_or("acked", Value::from(0))?)) {
            return Ok(());
        }
        let sizing = match sizing {
            Some(s) => s.clone(),
            None => {
                let full = self.sync_envelope()?;
                let empty = Map::new();
                let sent = envelope
                    .get("cells")
                    .and_then(Value::as_object)
                    .unwrap_or(&empty);
                let keys: Vec<String> = full["cells"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .filter(|(k, c)| {
                        let cs = number_value(c.get("sequence"));
                        let sent_seq = sent
                            .get(*k)
                            .and_then(|s| s.get("sequence"))
                            .map_or(-1.0, |s| number_value(Some(s)));
                        part(&parse_key(k), 0) == "tool"
                            && !c.get("value").is_none_or(Value::is_null)
                            && cs <= seq
                            && cs != sent_seq
                    })
                    .map(|(k, _)| k.clone())
                    .collect();
                let mut m = Map::new();
                m.insert("fullBytes".into(), Value::from(bytes(&full)));
                m.insert("uploadBytes".into(), Value::from(bytes(envelope)));
                m.extend(self.describe_deferred(&full, &keys)?);
                Value::Object(m)
            }
        };
        self.set_meta("uploadSizing", &sizing)?;
        let deferred = sizing.get("deferredTools").is_some_and(|v| truthy(Some(v)));
        self.acknowledge(seq, if deferred { None } else { legacy_boundary })
    }

    /// 이 PC 변경 이력의 전송 확인 경계.
    pub fn legacy_boundary(&self) -> Result<f64> {
        let n: Option<f64> = self.conn().query_row(
            "SELECT MAX(sequence) n FROM profile_change_log WHERE device_id=?",
            [&self.options.device_id],
            |r| r.get(0),
        )?;
        Ok(n.unwrap_or(0.0))
    }

    pub fn acknowledge(&self, sequence: f64, legacy_boundary: Option<f64>) -> Result<()> {
        let acked = number_value(Some(&self.meta_or("acked", Value::from(0))?));
        self.set_meta("acked", &js::num(js_max(sequence, acked)))?;
        if self.sync_pending()? == 0.0 {
            self.set_meta("pendingSince", &Value::Null)?;
            self.set_meta("lastChangeAt", &Value::Null)?;
        }
        if self.sync_pending()? == 0.0 {
            for category in ["Automatic", "User"] {
                self.set_meta(&format!("pending{category}Since"), &Value::Null)?;
                self.set_meta(&format!("last{category}ChangeAt"), &Value::Null)?;
            }
        }
        if let Some(b) = legacy_boundary {
            self.conn()
                .prepare_cached("DELETE FROM profile_change_log WHERE device_id=? AND sequence<=?")?
                .execute(params![self.options.device_id, b])?;
        }
        Ok(())
    }

    /// 다른 PC 묶음을 병합 원본에 넣는다. 형식이 틀리면 통째로 보류한다.
    pub fn merge_envelope(&self, envelope: &Value) -> Result<()> {
        validate::validate_envelope(envelope).map_err(ProfileError::InvalidEnvelope)?;
        self.db.savepoint_with(|| -> Result<()> {
            let device = envelope["device"].as_str().unwrap().to_string();
            let mut vector = self.vector()?;
            let known: HashMap<String, String> = {
                let mut stmt = self.conn().prepare(
                    "SELECT s.key,s.value FROM profile_sync_sources s JOIN profile_sync_cells c ON c.key=s.key WHERE s.device=?",
                )?;
                stmt.query_map([&device], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?
            };
            for (k, c) in envelope["cells"].as_object().unwrap() {
                let value = c.get("value").cloned().unwrap_or(Value::Null);
                if validate::cell_status(k, &value) == CellStatus::Unknown {
                    continue;
                }
                if known.get(k).map(String::as_str) != Some(js::stringify(c).as_str()) {
                    self.record_sync_source(k, &Cell::from_json(c)?)?;
                }
                if value == Value::Bool(true) && is_deletion_key(&parse_key(k)) {
                    self.conn().prepare_cached("INSERT OR IGNORE INTO profile_sync_tombstones VALUES(?)")?.execute([k])?;
                }
            }
            let seq = number_value(envelope.get("sequence"));
            let prev = or_zero(vector.get(&device));
            js::set(&mut vector, device, js::num(js_max(prev, seq)));
            self.set_meta("vector", &Value::Object(vector))
        })
    }

    /// 필드별 후보 (기존 `values`).
    pub(crate) fn sync_values(&self) -> Result<Vec<(String, Vec<Cell>)>> {
        let rows: Vec<(String, String)> = {
            let mut stmt = self
                .conn()
                .prepare("SELECT key,heads FROM profile_sync_cells ORDER BY key")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        rows.into_iter()
            .map(|(k, heads)| {
                let cells = match js::parse(&heads)? {
                    Value::Array(a) => a.iter().map(Cell::from_json).collect::<Result<Vec<_>>>()?,
                    _ => return Err(ProfileError::CorruptSync),
                };
                Ok((k, cells))
            })
            .collect()
    }

    fn local_progress_expiry(&self, profile: &str, item: &str) -> Result<Option<f64>> {
        let v: Option<Option<f64>> = self
            .conn()
            .prepare_cached(
                "SELECT expires_at FROM profile_homework_progress WHERE profile_id=? AND item_id=?",
            )?
            .query_row([profile, item], |r| r.get(0))
            .optional()?;
        Ok(v.flatten())
    }

    fn rows_values(&self, sql: &str, args: &[&str]) -> Result<Vec<Cell>> {
        let mut stmt = self.conn().prepare_cached(sql)?;
        let rows: Vec<String> = stmt
            .query_map(rusqlite::params_from_iter(args), |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        rows.iter()
            .map(|t| Cell::from_json(&js::parse(t)?))
            .collect()
    }

    /// 지금 주기에 살아 있는 숙제 진행 후보 (기존 `activeProgress`).
    fn active_progress(
        &self,
        k: &str,
        heads: &[Cell],
        rule: &Value,
        now: f64,
        cutoff: f64,
    ) -> Result<Vec<Cell>> {
        let p = parse_key(k);
        let rule_key = key(&[part(&p, 0), part(&p, 1), part(&p, 2), "resetRule"]);
        let rows = self.rows_values(
            "SELECT value FROM profile_sync_sources WHERE key=? UNION ALL SELECT value FROM profile_sync_progress_evidence WHERE key=?",
            &[k, k],
        )?;
        let candidates = comparable(
            &p,
            if rows.is_empty() {
                heads.to_vec()
            } else {
                rows
            },
        );
        let definitions = if candidates
            .iter()
            .any(|c| c.clock.get("homeworkExpiresAt").is_none())
        {
            self.rows_values(
                "SELECT value FROM profile_sync_sources WHERE key=?",
                &[&rule_key],
            )?
        } else {
            Vec::new()
        };
        let mut projected: HashMap<String, Value> = HashMap::new();
        let mut active = Vec::new();
        for cell in candidates {
            let progress = &cell.value;
            let state = progress.get("state");
            let cycle = number_value(progress.get("cycle"));
            let last = state.and_then(|s| s.get("lastCompletedAt"));
            let at = if truthy(last) {
                number_value(last)
            } else {
                cycle
            };
            let origin = definitions
                .iter()
                .find(|v| {
                    v.device == cell.device
                        && v.sequence <= cell.sequence
                        && truthy(Some(&v.value))
                        && cs(&v.value, at) == cycle
                })
                .map(|v| v.value.clone());
            let origin_type = origin
                .as_ref()
                .and_then(|o| o.get("type"))
                .filter(|t| !t.is_null())
                .cloned();
            let kind = match origin_type {
                Some(t) => t,
                None => {
                    if cs(rule, at) == cycle {
                        rule.get("type").cloned().unwrap_or(Value::Null)
                    } else {
                        Value::from("daily")
                    }
                }
            };
            let days = if at - cycle >= DAY_MS || kind == "weekly" {
                7.0
            } else {
                1.0
            };
            let original =
                clock_number(&cell, "homeworkExpiresAt").unwrap_or(cycle + days * DAY_MS);
            let expires_at = js_min(original, ce(rule, at));
            if at < cutoff || now >= expires_at || at >= ce(rule, now) {
                continue;
            }
            let mut value = progress.as_object().cloned().unwrap_or_default();
            js::set(&mut value, "cycle", js::num(cs(rule, at)));
            js::set(&mut value, "expiresAt", js::num(expires_at));
            projected.insert(cell.id(), Value::Object(value));
            active.push(cell);
        }
        Ok(causal_heads(active, &p, true)?
            .into_iter()
            .map(|mut c| {
                c.value = projected[&c.id()].clone();
                c
            })
            .collect())
    }

    /// 필드별로 고른 값 (기존 `view`).
    pub(crate) fn sync_view(&self) -> Result<View> {
        let mut snapshot = self.read_materialized(None)?;
        let values = self.sync_values()?;
        let now = self.options.clock.stamp().utc_ms as f64;
        let mut next_projection = f64::INFINITY;
        let mut rule_cutoffs = HashMap::new();
        for (k, heads) in &values {
            let p = parse_key(k);
            if is_progress_key(&p) {
                continue;
            }
            let deletion =
                is_deletion_key(&p) && heads.iter().any(|v| v.value == Value::Bool(true));
            let selected: Option<Value> = if deletion {
                Some(Value::Bool(true))
            } else if is_profile_created_key(&p) {
                select_earliest_created(heads).map(|c| c.value.clone())
            } else {
                select_legacy_device_local(k, heads)
                    .map(|c| c.value)
                    .or_else(|| select_winner(heads, &same_value).map(|c| c.value.clone()))
            };
            if let Some(v) = selected {
                if is_rule_key(&p) {
                    let cutoff = heads
                        .iter()
                        .filter(|h| js::equal(&h.value, &v))
                        .map(|h| clock_number(h, "homeworkCutoffAt").unwrap_or(0.0))
                        .fold(0.0, js_max);
                    rule_cutoffs.insert(k.clone(), cutoff);
                }
                js::set(&mut snapshot, k.clone(), v);
            }
        }
        let tombstones: Vec<String> = {
            let mut stmt = self
                .conn()
                .prepare("SELECT key FROM profile_sync_tombstones")?;
            stmt.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        for k in tombstones {
            js::set(&mut snapshot, k, Value::Bool(true));
        }
        let mut progress = HashMap::new();
        let mut selected_progress = HashMap::new();
        for (k, heads) in &values {
            let p = parse_key(k);
            if !is_progress_key(&p) {
                continue;
            }
            let rule_key = key(&[part(&p, 0), part(&p, 1), part(&p, 2), "resetRule"]);
            let Some(rule) = snapshot.get(&rule_key).filter(|r| truthy(Some(r))).cloned() else {
                continue;
            };
            next_projection = js_min(next_projection, ce(&rule, now));
            let max = max_count(&snapshot, &p);
            let candidates = self.active_progress(
                k,
                heads,
                &rule,
                now,
                rule_cutoffs.get(&rule_key).copied().unwrap_or(0.0),
            )?;
            for c in &candidates {
                let e = c
                    .value
                    .get("expiresAt")
                    .filter(|v| !v.is_null())
                    .and_then(Value::as_f64)
                    .unwrap_or(f64::INFINITY);
                next_projection = js_min(next_projection, e);
            }
            let selected = select_winner(&candidates, &progress_comparable(max)).cloned();
            if selected.is_some() || candidates.is_empty() {
                js::set(
                    &mut snapshot,
                    k.clone(),
                    selected.as_ref().map_or(Value::Null, |c| c.value.clone()),
                );
            }
            if let Some(s) = selected {
                selected_progress.insert(k.clone(), s);
            }
            progress.insert(k.clone(), candidates);
        }
        Ok(View {
            snapshot,
            values,
            progress,
            selected_progress,
            now,
            rule_cutoffs,
            next_projection_at: next_projection.is_finite().then_some(next_projection),
        })
    }

    fn has_pending_deletion(&self, local: Option<&str>) -> Result<bool> {
        let Some(local) = local else { return Ok(false) };
        Ok(self
            .conn()
            .prepare_cached(
                "SELECT 1 FROM pending_profile_events e JOIN play_profiles p ON p.id=e.assigned_profile_id
                 WHERE e.assigned_profile_id=? AND e.resolved_at IS NULL AND p.deleted_at IS NULL LIMIT 1",
            )?
            .query_row([local], |_| Ok(()))
            .optional()?
            .is_some())
    }

    /// 대기 기록 때문에 미룬 프로필 삭제를 이제 반영할 수 있는지.
    pub fn deferred_deletion_ready(&self) -> Result<bool> {
        let pending = self.meta_or("pendingProfileDeletions", Value::Array(vec![]))?;
        for local in pending.as_array().cloned().unwrap_or_default() {
            if !self.has_pending_deletion(local.as_str())? {
                return Ok(true);
            }
        }
        Ok(false)
    }

    fn meta_string_list(&self, k: &str) -> Result<Vec<String>> {
        Ok(match self.meta(k)? {
            Some(Value::Array(a)) => a
                .into_iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            _ => Vec::new(),
        })
    }

    /// 확인할 변경 (기존 `reviews`).
    pub fn sync_reviews(
        &self,
        active_local: Option<&str>,
        protect_settings: bool,
        ctx: &SyncContext,
    ) -> Result<Vec<SyncReview>> {
        let view = self.sync_view()?;
        self.reviews_for(active_local, &view, protect_settings, ctx)
    }

    pub(crate) fn reviews_for(
        &self,
        active_local: Option<&str>,
        view: &View,
        protect_settings: bool,
        ctx: &SyncContext,
    ) -> Result<Vec<SyncReview>> {
        let current = self.read_materialized(None)?;
        let local_ids: HashMap<String, String> = {
            let mut stmt = self
                .conn()
                .prepare("SELECT remote_id,local_id FROM profile_sync_ids")?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        let mut protected: HashSet<String> = self
            .meta_string_list("identityReviews")?
            .into_iter()
            .collect();
        if let Some(a) = active_local {
            protected.insert(a.to_string());
        }
        let settings_id = if protect_settings {
            ctx.settings_profile.clone()
        } else {
            None
        };
        let mut settings_deletions: HashSet<String> = if protect_settings {
            self.meta_string_list("settingsProfileDeletionReviews")?
                .into_iter()
                .collect()
        } else {
            HashSet::new()
        };
        if let Some(s) = settings_id {
            settings_deletions.insert(s);
        }
        let snapshot = &view.snapshot;
        let mut result = Vec::new();
        for (k, heads) in &view.values {
            let p = parse_key(k);
            let is_deletion = is_deletion_key(&p);
            let candidates = view.progress.get(k).unwrap_or(heads);
            if candidates.is_empty() {
                continue;
            }
            let progress_key = is_progress_key(&p);
            let max = if progress_key {
                max_count(snapshot, &p)
            } else {
                1.0
            };
            let snap_true = snapshot.get(k) == Some(&Value::Bool(true));
            let selected: Option<Value> = if is_deletion && snap_true {
                candidates
                    .iter()
                    .find(|h| h.value == Value::Bool(true))
                    .map(|c| c.value.clone())
            } else if progress_key {
                select_winner(candidates, &progress_comparable(max)).map(|c| c.value.clone())
            } else if is_profile_created_key(&p) {
                select_earliest_created(candidates).map(|c| c.value.clone())
            } else {
                select_legacy_device_local(k, candidates)
                    .map(|c| c.value)
                    .or_else(|| select_winner(candidates, &same_value).map(|c| c.value.clone()))
            };
            let profile_deleted = snapshot.get(&key(&["profile", part(&p, 1), "deleted"]))
                == Some(&Value::Bool(true));
            if profile_deleted && !(part(&p, 0) == "profile" && part(&p, 2) == "deleted") {
                continue;
            }
            if part(&p, 0) == "homework"
                && snapshot.get(&key(&["homework", part(&p, 1), part(&p, 2), "deleted"]))
                    == Some(&Value::Bool(true))
            {
                continue;
            }
            let local = if part(&p, 0) == "shared" {
                None
            } else {
                local_ids.get(part(&p, 1)).cloned()
            };
            let profile_deletion =
                part(&p, 0) == "profile" && part(&p, 2) == "deleted" && snap_true;
            let pending_deletion =
                profile_deletion && self.has_pending_deletion(local.as_deref())?;
            let settings_deletion = local
                .as_ref()
                .is_some_and(|l| settings_deletions.contains(l))
                && profile_deletion;
            let protected_field = protected.contains(local.as_deref().unwrap_or(""))
                && (part(&p, 0) == "profile" && ["name", "deleted"].contains(&part(&p, 2))
                    || part(&p, 0) == "setting" && part(&p, 2) == "userServer");
            let differs = |v: &Value| !opt_equal(Some(v), current.get(k));
            let flagged = pending_deletion
                || selected.is_none()
                || (protected_field || settings_deletion) && selected.as_ref().is_some_and(differs);
            if flagged {
                let reason = if pending_deletion {
                    "pending-records"
                } else if protected_field {
                    "playing-profile"
                } else if settings_deletion {
                    "settings-profile"
                } else {
                    "conflict"
                };
                result.push(SyncReview {
                    key: k.clone(),
                    label: label_of(k, snapshot),
                    current: current.get(k).cloned().unwrap_or(Value::Null),
                    reason,
                    candidates: candidates
                        .iter()
                        .filter(|v| !is_deletion || !snap_true || v.value == Value::Bool(true))
                        .map(|v| ReviewCandidate {
                            id: v.id(),
                            device: v.device.clone(),
                            changed_at: v.clock.get("utcMs").cloned().unwrap_or(Value::Null),
                            value: v.value.clone(),
                        })
                        .collect(),
                });
            }
        }
        Ok(result)
    }

    /// 화면에 보일 변경 이름.
    pub fn sync_label(&self, k: &str) -> Result<String> {
        Ok(label_of(k, &self.sync_view()?.snapshot))
    }

    fn cache_import_sounds(&self, local: &str) -> Result<()> {
        let rows: Vec<(String, String)> = {
            let mut stmt = self.conn().prepare_cached(
                "SELECT key,value FROM profile_settings WHERE profile_id=? AND key IN ('customAlerts','fieldBossSettings')",
            )?;
            stmt.query_map([local], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        if !rows.is_empty() {
            let mut m = Map::new();
            for (k, v) in rows {
                m.insert(k, js::parse(&v)?);
            }
            self.set_meta(&format!("importSounds:{local}"), &Value::Object(m))?;
        }
        Ok(())
    }

    /// 원격 데이터로 바꾸기 전 준비: 원격에 없는 이 PC 프로필은 보관(삭제 표시)하고, 남는 프로필의 설정·숙제·도구와
    /// 동기화 원본을 비운다 (기존 `prepareRemoteImport`).
    pub fn prepare_remote_import(
        &self,
        envelopes: &[Value],
        active_remote_ids: &[String],
    ) -> Result<()> {
        let incoming: HashSet<String> = envelopes
            .iter()
            .filter_map(|e| e.get("cells").and_then(Value::as_object))
            .flat_map(|c| c.keys())
            .map(|k| parse_key(k))
            .filter(|p| part(p, 0) == "profile")
            .map(|p| part(&p, 1).to_string())
            .collect();
        let mut excluded: Vec<String> = self.meta_string_list("excludedProfiles")?;
        let mut seen = HashSet::new();
        excluded.retain(|e| seen.insert(e.clone()));
        for rid in active_remote_ids {
            if let Some(local) = self.local_sync_profile_id(rid)?
                && incoming.contains(rid)
                && excluded.contains(&local)
                && self
                    .conn()
                    .execute("UPDATE play_profiles SET deleted_at=NULL WHERE id=? AND deleted_at IS NOT NULL", [&local])?
                    > 0
            {
                excluded.retain(|e| *e != local);
            }
        }
        let ids: Vec<String> = {
            let mut stmt = self
                .conn()
                .prepare("SELECT id FROM play_profiles WHERE name<>'' AND deleted_at IS NULL")?;
            stmt.query_map([], |r| r.get(0))?
                .collect::<rusqlite::Result<_>>()?
        };
        let mut archived = Vec::new();
        for id in &ids {
            if !incoming.contains(&self.remote_id(id)?) {
                archived.push(id.clone());
            }
        }
        for id in &archived {
            self.conn().execute(
                "UPDATE play_profiles SET deleted_at=? WHERE id=?",
                params![self.options.clock.now_ms(), id],
            )?;
        }
        for id in ids.iter().filter(|i| !archived.contains(i)) {
            self.cache_import_sounds(id)?;
            self.conn()
                .execute("DELETE FROM profile_homework WHERE profile_id=?", [id])?;
            self.conn()
                .execute("DELETE FROM profile_settings WHERE profile_id=?", [id])?;
            let tools: Vec<(String, String)> = {
                let mut stmt = self
                    .conn()
                    .prepare("SELECT key,value FROM profile_tools WHERE profile_id=?")?;
                stmt.query_map([id], |r| Ok((r.get(0)?, r.get(1)?)))?
                    .collect::<rusqlite::Result<_>>()?
            };
            for (k, v) in tools {
                if is_syncable_tool_value(&v) {
                    self.conn().execute(
                        "DELETE FROM profile_tools WHERE profile_id=? AND key=?",
                        [id, &k],
                    )?;
                }
            }
        }
        let mut next = excluded;
        for a in archived {
            if !next.contains(&a) {
                next.push(a);
            }
        }
        self.set_meta(
            "excludedProfiles",
            &Value::Array(next.into_iter().map(Value::from).collect()),
        )?;
        let shared: Vec<&str> = super::keys::SHARED_SETTING_KEYS
            .iter()
            .copied()
            .filter(|k| *k != "nicknameNotes")
            .collect();
        self.conn().execute(
            &format!(
                "DELETE FROM shared_settings WHERE key IN ({})",
                vec!["?"; shared.len()].join(",")
            ),
            rusqlite::params_from_iter(shared),
        )?;
        self.conn().execute_batch(
            "DELETE FROM profile_sync_own; DELETE FROM profile_sync_cells; DELETE FROM profile_sync_sources; DELETE FROM profile_sync_progress_evidence;",
        )?;
        self.write_materialized(&Snapshot::new(), None)?;
        self.set_meta("acked", &Value::from(0))?;
        self.set_meta("ownFile", &Value::Null)?;
        self.set_meta("ownPublished", &Value::Bool(false))
    }

    /// 이 기기의 동기화 원본을 새 작성자 ID로 다시 기록한다 (기존 `rebaseOwn`).
    /// `preserve_local`이면 지금 원본을 원래 시각·인과로 다시 보낸다. `isolate_account`면 다른 계정의 원격 기록을 비운다.
    pub fn rebase_own(&self, preserve_local: bool, isolate_account: bool) -> Result<()> {
        let before: HashMap<String, Vec<Cell>> = if preserve_local {
            self.sync_values()?.into_iter().collect()
        } else {
            HashMap::new()
        };
        let mut snapshot = if preserve_local {
            self.portable_snapshot(None)?
        } else {
            Snapshot::new()
        };
        let physical = self.options.device_id.clone();
        let short: String = physical
            .encode_utf16()
            .take(150)
            .map(|u| char::from_u32(u32::from(u)).unwrap_or('\u{fffd}'))
            .collect();
        let next_device = format!("{short}:{}", self.options.ids.new_uuid());
        if isolate_account {
            let live: HashSet<String> = {
                let mut stmt = self.conn().prepare(
                    "SELECT i.remote_id FROM profile_sync_ids i JOIN play_profiles p ON p.id=i.local_id WHERE p.deleted_at IS NULL",
                )?;
                stmt.query_map([], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            };
            let keys: Vec<String> = snapshot.keys().cloned().collect();
            for k in keys {
                let p = parse_key(&k);
                let scope = part(&p, 0);
                if scope != "shared" && !live.contains(part(&p, 1))
                    || scope == "homework"
                        && part(&p, 3) == "deleted"
                        && snapshot.get(&k) == Some(&Value::Bool(true))
                {
                    snapshot.shift_remove(&k);
                }
            }
            let archived: Vec<String> = {
                let mut stmt = self
                    .conn()
                    .prepare("SELECT id FROM play_profiles WHERE deleted_at IS NOT NULL")?;
                stmt.query_map([], |r| r.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            };
            let by_import: HashSet<String> = self
                .meta_string_list("excludedProfiles")?
                .into_iter()
                .collect();
            let mut foreign = self.meta_string_list("foreignDeletedProfileIds")?;
            let mut seen: HashSet<String> = HashSet::new();
            foreign.retain(|f| seen.insert(f.clone()));
            for a in archived.into_iter().filter(|a| !by_import.contains(a)) {
                if seen.insert(a.clone()) {
                    foreign.push(a);
                }
            }
            self.set_meta(
                "foreignDeletedProfileIds",
                &Value::Array(foreign.into_iter().map(Value::from).collect()),
            )?;
            self.conn().execute_batch(
                "DELETE FROM profile_sync_cells;DELETE FROM profile_sync_sources;DELETE FROM profile_sync_progress_evidence;DELETE FROM profile_sync_tombstones;",
            )?;
            for k in [
                "identityReviews",
                "pendingProfileDeletions",
                "nextHomeworkProjectionAt",
                "homeworkProjectedAt",
            ] {
                self.conn()
                    .execute("DELETE FROM profile_sync_meta WHERE key=?", [k])?;
            }
            self.write_materialized(&snapshot_for_storage(&snapshot), None)?;
            self.set_meta("vector", &json!({}))?;
        }
        self.set_meta(
            &format!("writer:{physical}"),
            &Value::from(next_device.clone()),
        )?;
        self.conn().execute("DELETE FROM profile_sync_own", [])?;
        self.set_meta("uploadSizing", &Value::Null)?;
        self.set_meta("ownFile", &Value::Null)?;
        self.set_meta("ownPublished", &Value::Bool(false))?;
        self.set_meta("acked", &Value::from(0))?;
        if !preserve_local {
            return Ok(());
        }
        let mut vector = self.vector()?;
        let stamp = self.options.clock.stamp();
        for (k, value) in &snapshot {
            let p = parse_key(k);
            let (wire, _) = progress_cell(&p, value.clone(), stamp.to_map());
            let heads = before.get(k).cloned().unwrap_or_default();
            let original = heads.iter().find(|v| js::equal(&v.value, &wire));
            let merged = if original.is_none() && !isolate_account {
                select_legacy_device_local(k, &heads)
                    .filter(|s| js::equal(&s.value, &wire))
                    .map(|_| {
                        let mut all = Map::new();
                        for h in &heads {
                            // 기존처럼 이 후보의 context를 펼치기 전 값과 비교한다.
                            let prev = all
                                .get(&h.device)
                                .and_then(Value::as_f64)
                                .filter(|x| *x != 0.0)
                                .unwrap_or(0.0);
                            for (d, n) in &h.context {
                                js::set(&mut all, d.clone(), n.clone());
                            }
                            js::set(
                                &mut all,
                                h.device.clone(),
                                js::num(js_max(prev, h.sequence)),
                            );
                        }
                        all
                    })
            } else {
                None
            };
            let context = match (&merged, original) {
                (Some(m), _) => m.clone(),
                (None, Some(o)) if !isolate_account => {
                    let mut c = o.context.clone();
                    js::set(&mut c, o.device.clone(), js::num(o.sequence));
                    c
                }
                _ => Map::new(),
            };
            let restored_clock = match original {
                Some(o) => o.clock.clone(),
                None => {
                    let mut m = Map::new();
                    m.insert("utcMs".into(), Value::from(stamp.utc_ms));
                    m.insert("source".into(), Value::from("unverified"));
                    m.insert("uncertaintyMs".into(), Value::Null);
                    m
                }
            };
            let clock = if merged.is_some() {
                let mut c = restored_clock;
                js::set(&mut c, "legacyMigration", Value::Bool(true));
                c
            } else {
                restored_clock
            };
            let (value, clock) = progress_cell(&p, value.clone(), clock);
            let cell = Cell {
                device: next_device.clone(),
                sequence: 1.0,
                context,
                value,
                clock,
            };
            self.record_sync_source(k, &cell)?;
            self.conn()
                .prepare_cached("INSERT INTO profile_sync_own VALUES(?,?)")?
                .execute([k, &js::stringify(&cell.to_json())])?;
        }
        js::set(
            &mut vector,
            next_device,
            Value::from(if snapshot.is_empty() { 0 } else { 1 }),
        );
        self.set_meta("vector", &Value::Object(vector))?;
        let now = Value::from(self.options.clock.now_ms());
        self.set_meta("pendingSince", &now)?;
        self.set_meta("lastChangeAt", &now)
    }

    /// 확인할 변경에서 후보 하나(`local`은 이 PC 값)를 고른다 (기존 `resolve`).
    pub fn sync_resolve(&self, k: &str, candidate: &str) -> Result<()> {
        let view = self.sync_view()?;
        let p = parse_key(k);
        let heads = view
            .progress
            .get(k)
            .cloned()
            .or_else(|| {
                view.values
                    .iter()
                    .find(|(key, _)| key == k)
                    .map(|(_, h)| h.clone())
            })
            .filter(|h| !h.is_empty())
            .ok_or(ProfileError::ReviewChanged)?;
        let current = self.read_materialized(None)?;
        let mut chosen = if candidate == "local" {
            current.get(k).cloned().unwrap_or(Value::Null)
        } else {
            heads
                .iter()
                .find(|v| v.id() == candidate)
                .map(|v| v.value.clone())
                .ok_or(ProfileError::CandidateMissing)?
        };
        if is_progress_key(&p) {
            let rule = view
                .snapshot
                .get(&key(&[part(&p, 0), part(&p, 1), part(&p, 2), "resetRule"]))
                .filter(|r| truthy(Some(r)))
                .cloned()
                .ok_or(ProfileError::HomeworkRuleMissing)?;
            let now = view.now;
            let state = chosen.get("state").cloned();
            let at = state
                .as_ref()
                .and_then(|s| s.get("lastCompletedAt"))
                .cloned();
            let local = self.local_sync_profile_id(part(&p, 1))?;
            let local_expiry = match &local {
                Some(l) => self.local_progress_expiry(l, part(&p, 2))?,
                None => None,
            };
            let stale = candidate == "local"
                && (!truthy(at.as_ref())
                    || number_value(at.as_ref()) < cs(&rule, now)
                    || local_expiry.unwrap_or(f64::INFINITY) <= now);
            if stale || !has_progress_edit(state.as_ref()) {
                chosen = json!({
                    "cycle": js::num(cs(&rule, now)),
                    "state": {"currentCount": 0, "isCompleted": false, "lastCompletedAt": js::num(now)},
                    "expiresAt": js::num(ce(&rule, now)),
                });
            } else if candidate == "local"
                && let Some(e) = local_expiry
            {
                let mut m = chosen.as_object().cloned().unwrap_or_default();
                js::set(&mut m, "expiresAt", js::num(e));
                chosen = Value::Object(m);
            }
        }
        if is_deletion_key(&p)
            && heads.iter().any(|v| v.value == Value::Bool(true))
            && chosen != Value::Bool(true)
        {
            return Err(ProfileError::DeletedCannotRestore);
        }
        self.write_value(k, &chosen, None)
    }

    fn write_value(&self, k: &str, chosen: &Value, normalizing: Option<&Cell>) -> Result<()> {
        self.db.savepoint_with(|| -> Result<()> {
            let device = self.sync_device()?;
            let mut vector = self.vector()?;
            let sequence = or_zero(vector.get(&device)) + 1.0;
            let sequence = if sequence.is_nan() { 1.0 } else { sequence };
            let mut context = match normalizing {
                Some(n) => {
                    let mut c = n.context.clone();
                    js::set(&mut c, n.device.clone(), js::num(n.sequence));
                    c
                }
                None => self.field_context(k, &device, sequence)?,
            };
            if sequence > 1.0 {
                js::set(&mut context, device.clone(), js::num(sequence - 1.0));
            } else {
                context.shift_remove(&device);
            }
            let clock = match normalizing {
                Some(n) => n.clock.clone(),
                None => {
                    let materialized = self.read_materialized(None)?;
                    self.rule_clock(
                        k,
                        materialized.get(k),
                        chosen,
                        self.options.clock.stamp().to_map(),
                    )?
                }
            };
            let (value, clock) = progress_cell(&parse_key(k), chosen.clone(), clock);
            let cell = Cell {
                device: device.clone(),
                sequence,
                context,
                value,
                clock,
            };
            self.record_sync_source(k, &cell)?;
            self.conn()
                .prepare_cached("INSERT OR REPLACE INTO profile_sync_own VALUES(?,?)")?
                .execute([k, &js::stringify(&cell.to_json())])?;
            js::set(&mut vector, device, js::num(sequence));
            self.set_meta("vector", &Value::Object(vector))?;
            let now = Value::from(self.options.clock.now_ms());
            let since = self.meta("pendingSince")?.unwrap_or(now.clone());
            self.set_meta(
                "pendingSince",
                if truthy(Some(&since)) { &since } else { &now },
            )?;
            self.set_meta("lastChangeAt", &now)?;
            let category = if normalizing.is_some() {
                "Automatic"
            } else {
                "User"
            };
            let k_since = format!("pending{category}Since");
            let s = self.meta(&k_since)?.unwrap_or(Value::from(0));
            self.set_meta(&k_since, if truthy(Some(&s)) { &s } else { &now })?;
            self.set_meta(&format!("last{category}ChangeAt"), &now)
        })
    }

    fn unmapped_legacy_profile(&self, remote: &str) -> Result<Option<String>> {
        if !remote.starts_with(LEGACY_SYNC_ID_PREFIX) {
            return Ok(None);
        }
        let rows: Vec<(String, String)> = {
            let mut stmt = self.conn().prepare(
                "SELECT l.character_id,l.profile_id FROM legacy_character_profiles l JOIN play_profiles p ON p.id=l.profile_id
                 WHERE p.deleted_at IS NULL AND NOT EXISTS(SELECT 1 FROM profile_sync_ids m WHERE m.local_id=l.profile_id)",
            )?;
            stmt.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))?
                .collect::<rusqlite::Result<_>>()?
        };
        for (_, profile) in rows {
            if self.legacy_sync_id(&profile)?.as_deref() == Some(remote) {
                return Ok(Some(profile));
            }
        }
        Ok(None)
    }

    fn set_local_list(
        &self,
        k: &str,
        reviews: &[SyncReview],
        reason: &str,
        unique: bool,
    ) -> Result<()> {
        let mut out: Vec<Value> = Vec::new();
        for r in reviews.iter().filter(|r| r.reason == reason) {
            let local = self.local_sync_profile_id(part(&parse_key(&r.key), 1))?;
            match local {
                Some(l) => {
                    let v = Value::from(l);
                    if !unique || !out.contains(&v) {
                        out.push(v);
                    }
                }
                None if reason == "pending-records" => out.push(Value::Null),
                None => {}
            }
        }
        self.set_meta(k, &Value::Array(out))
    }

    /// 고른 값을 원본에 반영한다. 확인할 변경은 `accepted_keys`에 든 것만 반영한다 (기존 `apply`).
    pub fn sync_apply(
        &self,
        active_local: Option<&str>,
        accepted_keys: &[String],
        protect_settings: bool,
        reuse_placeholder: bool,
        ctx: &SyncContext,
    ) -> Result<()> {
        self.db.savepoint_with(|| -> Result<()> {
            let view = self.sync_view()?;
            let reviews = self.reviews_for(active_local, &view, protect_settings, ctx)?;
            self.set_local_list("identityReviews", &reviews, "playing-profile", true)?;
            self.set_local_list("pendingProfileDeletions", &reviews, "pending-records", false)?;
            let blocked: Vec<String> = reviews
                .iter()
                .filter(|r| r.reason == "pending-records" || !accepted_keys.contains(&r.key))
                .map(|r| r.key.clone())
                .collect();
            let current = self.read_materialized(None)?;
            let mut next = view.snapshot.clone();
            for k in &blocked {
                js::set(&mut next, k.clone(), current.get(k).cloned().unwrap_or(Value::Null));
            }
            let blocked_set: HashSet<&String> = blocked.iter().collect();
            let mut ids: Vec<String> = Vec::new();
            let mut profile_fields: HashMap<String, Vec<(Vec<String>, Value)>> = HashMap::new();
            let mut shared_fields: Vec<(String, Value)> = Vec::new();
            for (k, value) in &next {
                let p = parse_key(k);
                let rid = part(&p, 1).to_string();
                match part(&p, 0) {
                    "profile" => {
                        if !ids.contains(&rid) {
                            ids.push(rid);
                        }
                    }
                    "shared" => shared_fields.push((rid, value.clone())),
                    _ => profile_fields.entry(rid).or_default().push((p, value.clone())),
                }
            }
            let blocked_items: HashSet<(String, String)> = blocked
                .iter()
                .map(|k| parse_key(k))
                .filter(|p| part(p, 0) == "homework")
                .map(|p| (part(&p, 1).to_string(), part(&p, 2).to_string()))
                .collect();
            let mut placeholders: Vec<String> = if reuse_placeholder {
                let mut stmt = self.conn().prepare(
                    "SELECT p.id FROM play_profiles p WHERE p.deleted_at IS NULL AND p.name='' AND NOT EXISTS(SELECT 1 FROM profile_sync_ids m WHERE m.local_id=p.id)",
                )?;
                let rows: Vec<String> = stmt.query_map([], |r| r.get(0))?.collect::<rusqlite::Result<_>>()?;
                rows.into_iter().filter(|id| (ctx.can_reuse_placeholder)(id)).collect()
            } else {
                Vec::new()
            };
            let now_ms = self.options.clock.now_ms();
            for rid in &ids {
                let name = next.get(&key(&["profile", rid, "name"])).cloned().unwrap_or(Value::Null);
                let server = next.get(&key(&["setting", rid, "userServer"])).cloned().unwrap_or(Value::Null);
                let deleted = next.get(&key(&["profile", rid, "deleted"])) == Some(&Value::Bool(true));
                let created_value = next.get(&key(&["profile", rid, "created"])).cloned();
                let mut local = self.local_sync_profile_id(rid)?;
                if local.is_none() {
                    local = self.unmapped_legacy_profile(rid)?;
                    if let Some(l) = &local {
                        self.conn().execute("INSERT INTO profile_sync_ids VALUES(?,?)", [l, rid])?;
                    }
                }
                let local = match local {
                    Some(l) => l,
                    None => {
                        let Some(n) = name.as_str().filter(|n| !js::trim(n).is_empty()) else { continue };
                        if !is_profile_server(&server) {
                            continue;
                        }
                        let blank = if deleted || placeholders.is_empty() { None } else { Some(placeholders.remove(0)) };
                        let local = blank.clone().unwrap_or_else(|| rid.clone());
                        let created = number_value(created_value.as_ref());
                        let created = if created.is_nan() || created == 0.0 { now_ms as f64 } else { created };
                        let created = crate::profiles::store_sql_number(created);
                        if blank.is_none() {
                            self.conn()
                                .execute("INSERT INTO play_profiles(id,name,created_at) VALUES(?,?,?)", params![local, n, created])?;
                        } else {
                            self.conn()
                                .execute("UPDATE play_profiles SET name=?,created_at=? WHERE id=?", params![n, created, local])?;
                        }
                        self.conn().execute("INSERT INTO profile_sync_ids VALUES(?,?)", [&local, rid])?;
                        if blank.is_some() {
                            self.cache_import_sounds(&local)?;
                            self.conn().execute("DELETE FROM profile_settings WHERE profile_id=?", [&local])?;
                            self.conn().execute("DELETE FROM profile_homework WHERE profile_id=?", [&local])?;
                        }
                        local
                    }
                };
                let deleted_at: Option<i64> = self
                    .conn()
                    .query_row("SELECT deleted_at FROM play_profiles WHERE id=?", [&local], |r| r.get(0))?;
                if deleted_at.is_some() {
                    continue;
                }
                if deleted {
                    self.conn().execute("UPDATE play_profiles SET deleted_at=? WHERE id=?", params![now_ms, local])?;
                    self.conn().execute("DELETE FROM profile_homework WHERE profile_id=?", [&local])?;
                    continue;
                }
                if let Some(n) = name.as_str() {
                    self.conn().execute("UPDATE play_profiles SET name=? WHERE id=? AND name IS NOT ?", params![n, local, n])?;
                }
                if let Some(c) = created_value.as_ref().and_then(|c| c.as_f64()).filter(|c| c.fract() == 0.0 && *c > 0.0 && *c <= 9_007_199_254_740_991.0) {
                    let c = c as i64;
                    self.conn()
                        .execute("UPDATE play_profiles SET created_at=? WHERE id=? AND created_at IS NOT ?", params![c, local, c])?;
                }
                let saved = |table: &str| -> Result<HashMap<String, String>> {
                    let mut stmt = self.conn().prepare(&format!("SELECT key,value FROM {table} WHERE profile_id=?"))?;
                    Ok(stmt.query_map([&local], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<rusqlite::Result<_>>()?)
                };
                let saved_settings = saved("profile_settings")?;
                let saved_tools = saved("profile_tools")?;
                let import_sounds = self.meta_or(&format!("importSounds:{local}"), json!({}))?;
                let mut items: Vec<(String, Map<String, Value>)> = Vec::new();
                for (parts, value) in profile_fields.get(rid).cloned().unwrap_or_default() {
                    let scope = part(&parts, 0);
                    if scope == "setting" || scope == "tool" {
                        let tool = scope == "tool";
                        let field = part(&parts, 2).to_string();
                        let previous = if tool { saved_tools.get(&field) } else { saved_settings.get(&field) };
                        if tool && previous.is_some_and(|p| !is_syncable_tool_value(p)) {
                            continue;
                        }
                        let table = if tool { "profile_tools" } else { "profile_settings" };
                        if value.is_null() {
                            if previous.is_some() {
                                self.conn().execute(&format!("DELETE FROM {table} WHERE profile_id=? AND key=?"), [&local, &field])?;
                            }
                        } else {
                            let encoded = if tool {
                                match &value {
                                    Value::String(s) => s.clone(),
                                    other => js::stringify(other),
                                }
                            } else {
                                let prior = match previous {
                                    Some(t) => Some(js::parse(t)?),
                                    None => import_sounds.get(&field).cloned(),
                                };
                                js::stringify(&with_local_sounds(&field, &value, prior.as_ref()))
                            };
                            if previous != Some(&encoded) {
                                self.conn()
                                    .execute(&format!("INSERT OR REPLACE INTO {table} VALUES(?,?,?)"), [&local, &field, &encoded])?;
                            }
                        }
                    }
                    if scope == "homework" {
                        let item = part(&parts, 2).to_string();
                        let i = match items.iter().position(|(id, _)| *id == item) {
                            Some(i) => i,
                            None => {
                                items.push((item, Map::new()));
                                items.len() - 1
                            }
                        };
                        js::set(&mut items[i].1, part(&parts, 3), value);
                    }
                }
                for (item_id, mut item) in items {
                    if item.get("deleted") == Some(&Value::Bool(true)) {
                        self.conn().execute("DELETE FROM profile_homework WHERE profile_id=? AND item_id=?", [&local, &item_id])?;
                        self.conn().execute("INSERT OR IGNORE INTO profile_homework_deleted_items VALUES(?,?)", [&local, &item_id])?;
                        continue;
                    }
                    let progress = item.shift_remove("progress");
                    let excluded = item.shift_remove("excluded") == Some(Value::Bool(true));
                    let position = item.shift_remove("position");
                    item.shift_remove("deleted");
                    let mut definition = Map::new();
                    definition.insert("id".into(), Value::from(item_id.clone()));
                    for (f, v) in &item {
                        if !v.is_null() {
                            js::set(&mut definition, f.clone(), v.clone());
                        }
                    }
                    if !truthy(item.get("name")) || !truthy(item.get("resetRule")) {
                        continue;
                    }
                    let rule = item["resetRule"].clone();
                    let progress_key = key(&["homework", rid, &item_id, "progress"]);
                    let saved = progress.filter(|p| truthy(Some(p)));
                    let at = saved.as_ref().map_or(0.0, |s| {
                        let last = s.get("state").and_then(|st| st.get("lastCompletedAt"));
                        if truthy(last) {
                            number_value(last)
                        } else {
                            let c = s.get("cycle");
                            if truthy(c) { number_value(c) } else { 0.0 }
                        }
                    });
                    let expires_at = match &saved {
                        Some(s) => {
                            let own = s.get("expiresAt").filter(|v| !v.is_null()).and_then(Value::as_f64);
                            let e = match own {
                                Some(e) => e,
                                None => self.local_progress_expiry(&local, &item_id)?.unwrap_or(f64::INFINITY),
                            };
                            js_min(e, ce(&rule, at))
                        }
                        None => 0.0,
                    };
                    let cutoff = view
                        .rule_cutoffs
                        .get(&key(&["homework", rid, &item_id, "resetRule"]))
                        .copied()
                        .unwrap_or(0.0);
                    let active = saved.is_some() && at >= cutoff && expires_at > view.now && at < ce(&rule, view.now);
                    let mut state = json!({"currentCount": 0, "isCompleted": false, "isExcluded": excluded});
                    if active {
                        let saved = saved.as_ref().unwrap();
                        let max = {
                            let n = number_value(item.get("maxCount"));
                            if n.is_nan() || n == 0.0 { 1.0 } else { n }
                        };
                        let (count, completed) = effective_progress(saved, max);
                        // 반영한 값이 고른 후보 그대로일 때만 그 셀을 근거로 다시 보낸다.
                        let source = if blocked_set.contains(&progress_key) { None } else { view.selected_progress.get(&progress_key) };
                        let mut normalized = saved.get("state").and_then(Value::as_object).cloned().unwrap_or_default();
                        let original_count = normalized.get("currentCount").filter(|v| !v.is_null()).cloned();
                        js::set(&mut normalized, "currentCount", js::num(count));
                        js::set(&mut normalized, "isCompleted", Value::Bool(completed));
                        let unresolved = blocked_items.contains(&(rid.clone(), item_id.clone()));
                        if !unresolved
                            && let Some(src) = source
                            && original_count.is_some_and(|c| number_value(Some(&c)) > max)
                        {
                            let value = json!({"cycle": saved.get("cycle").cloned().unwrap_or(Value::Null),
                                "state": normalized, "expiresAt": js::num(expires_at)});
                            self.write_value(&progress_key, &value, Some(src))?;
                        }
                        let mut s = normalized;
                        js::set(&mut s, "isExcluded", Value::Bool(excluded));
                        state = Value::Object(s);
                    }
                    let pos = number_value(position.as_ref());
                    let pos = if pos.is_nan() { 0.0 } else { pos };
                    self.conn().execute(
                        "INSERT INTO profile_homework VALUES(?,?,?,?,?) ON CONFLICT(profile_id,item_id) DO UPDATE
                         SET definition=excluded.definition,state=excluded.state,position=excluded.position
                         WHERE definition IS NOT excluded.definition OR state IS NOT excluded.state OR position IS NOT excluded.position",
                        params![
                            local,
                            item_id,
                            js::stringify(&Value::Object(definition)),
                            js::stringify(&state),
                            crate::profiles::store_sql_number(pos)
                        ],
                    )?;
                    if active {
                        let last = saved.as_ref().unwrap().get("state").and_then(|s| s.get("lastCompletedAt")).cloned();
                        if let Some(at) = last {
                            self.conn().execute(
                                "INSERT OR REPLACE INTO profile_homework_expiry VALUES(?,?,?,?)",
                                params![
                                    local,
                                    item_id,
                                    crate::profiles::store_sql_json(&at),
                                    crate::profiles::store_sql_number(expires_at)
                                ],
                            )?;
                        }
                    }
                }
                self.conn().execute("DELETE FROM profile_sync_meta WHERE key=?", [format!("importSounds:{local}")])?;
            }
            for (field, value) in shared_fields {
                if value.is_null() {
                    self.conn().execute("DELETE FROM shared_settings WHERE key=?", [&field])?;
                } else {
                    self.conn().execute(
                        "INSERT INTO shared_settings VALUES(?,?) ON CONFLICT(key) DO UPDATE SET value=excluded.value WHERE value IS NOT excluded.value",
                        [&field, &js::stringify(&value)],
                    )?;
                }
            }
            let snapshot = self.portable_snapshot(None)?;
            self.write_materialized(&snapshot_for_storage(&snapshot), None)?;
            self.set_meta("homeworkProjectedAt", &js::num(view.now))?;
            self.set_meta("nextHomeworkProjectionAt", &view.next_projection_at.map_or(Value::Null, js::num))?;
            let remaining = self.sync_reviews(active_local, protect_settings, ctx)?;
            self.set_local_list("identityReviews", &remaining, "playing-profile", true)?;
            self.set_local_list("settingsProfileDeletionReviews", &remaining, "settings-profile", false)
        })
    }
}
