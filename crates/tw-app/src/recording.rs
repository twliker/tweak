//! 기록 엔진: 프로필 저장소, 기록 경로, 실시간 채팅 로그 감시, HUD 추적기를 앱에 조립한다.
//!
//! 기능 계약
//! - 저장소는 `%APPDATA%\TWeak\app-data.db`다. 없으면 새 사용자 저장소를 만든다(기존 앱 첫 실행과 같은 내용).
//!   데이터 가져오기(3단계)로 기존 데이터를 넣었으면 그것을 그대로 연다.
//! - 앱을 켤 때마다 프로필 선택 대기로 시작한다(기존 앱과 같다). 게임이 켜지면 선택 창을 연다.
//! - 1초마다: 게임 상태 전달, 채팅 로그 주기 확인과 감시 타이머, 기록 다시 시도, HUD 틱. 1분마다 HUD 상태를 저장한다.
//! - 저장소·엔진은 앱이 끝날 때까지 산다(`'static`). 화면은 [`RecordingModel`]만 구독하고, 동작은 [`with_engine`]으로 한다.
//! - 버프 경고는 프로필의 버프 알림 설정에 따라 화면 알림·알람 이력·소리로 낸다([`crate::buff_board`]).
//! - 저장하는 시각은 인터넷 시각으로 보정한다([`crate::internet_time`]). 확인하지 못했으면 PC 시계다.
//! - 채팅 로그 폴더를 지켜보다가 로그 파일이 바뀌면 바로 읽는다([`LogWatch`], 기존 `watchLogDirectory`). 1초 확인은 놓친 알림을 메운다.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use gpui_kit::*;
use serde_json::Value;
use tw_core::chat::line::parse_date_header;
use tw_core::chat::{ChatEvent, ChatEventKind};
use tw_core::chat_feed::{normal_chat_channel, replay_today, shout_timestamp_sec};
use tw_core::local_time::{LocalOffset, to_local};
use tw_core::shout_keywords;
use tw_core::trackers::buff_timer::BuffSettings;
use tw_core::trackers::efficiency::EfficiencyWarning;
use tw_core::trackers::xp_session::{QuestType, XpEffect, XpSettings, XpStats};
use tw_core::word_alarm::{self, WordAlarmSettings};
use tw_store::checklist::validate_default_items;
use tw_store::diary::{AlarmMeta, ContextLine, DiaryDb};
use tw_store::hud::{
    Hud, HudEnv, HudEvent, HudProgress, HudRuntime, HudSettings, HudSink, parse_buffs,
};
use tw_store::live_chat::{ChatLogHost, LiveChat};
use tw_store::profile_recording::{ProfileConsumers, ProfileRecording, RecordingUi};
use tw_store::profiles::device_selection::{DEVICE_SELECTION_FILE, DeviceSelectionFile, device_id};
use tw_store::profiles::lifecycle::GameState;
use tw_store::profiles::parser_events::ParsedEventReplay;
use tw_store::profiles::service::{ProfileConfiguration, SelectionPatch};
use tw_store::profiles::{
    ProfileDefaults, ProfileOptions, ProfileStore, RandomIds, create_new_store,
    parse_profile_defaults,
};
use tw_store::recording::{ChecklistSession, DiaryRecorder, RecordNotifier};
use tw_store::today_summary::load_today_summary;

use crate::alert_sound::{self, DEFAULT_SOUND};
use crate::buff_board::{BuffAlertSettings, BuffBoard, warning_actions};
use crate::chat_board::ChatBoard;
use crate::device_settings::DeviceSettings;
use crate::field_board::{FieldBoard, FieldSettings, TEN_TOAST, ten_log_message, ten_sound};
use crate::game_model::GameModel;
use crate::today_board::{TodayBoard, TodayMode};
use tw_core::alert_toast::Request as ToastRequest;
use tw_core::mechanic_alert::{Alert, AlertKind, sound_choice};
use tw_core::trackers::abandoned::AbandonedEffect;

/// 버프 알림음 음량 (기존 `buffTimerVolume` 기본값)
const BUFF_SOUND_VOLUME: u8 = 70;
const SHOW_BUFF_HUD_KEY: &str = "showBuffHud";
const BUFFS_JSON: &str = include_str!("../../../assets/data/buffs.json");
const CONTENTS_JSON: &str = include_str!("../../../assets/data/contents.json");
const CONTENTS_META_JSON: &str = include_str!("../../../assets/data/contents.meta.json");
const PROFILE_DEFAULTS_JSON: &str = include_str!("../../../assets/data/profile-defaults.json");
pub(crate) const DEFAULT_CHAT_LOG_DIR: &str = r"C:\Nexon\TalesWeaver\ChatLog";
const CHECKPOINT: Duration = Duration::from_secs(60);
const GAME_STATE_REPEAT: Duration = Duration::from_secs(5);
const LIVE_RETRY: Duration = Duration::from_secs(1);
/// 기존 `RESET_TIMER_MIN_DELAY_MS`·`RESET_TIMER_MAX_DELAY_MS`
const RESET_CHECK_MIN_MS: f64 = 250.;
const RESET_CHECK_MAX_MS: f64 = 60_000.;

/// 다음 숙제 초기화 확인까지 기다릴 시간 (기존 `scheduleNextResetCheck`의 `delay`).
/// `next`: 가장 가까운 초기화 시각, 없으면 최대 간격으로 다시 본다(숙제가 바뀌어도 늦지 않게).
fn reset_check_wait(next: Option<f64>, now: f64) -> Duration {
    let ms = next.map_or(RESET_CHECK_MAX_MS, |at| {
        (at - now + 50.).clamp(RESET_CHECK_MIN_MS, RESET_CHECK_MAX_MS)
    });
    Duration::from_millis(ms as u64)
}

static LOCAL: tw_win32::SystemLocalOffset = tw_win32::SystemLocalOffset;

/// PC 지역 시각.
pub fn local() -> &'static dyn tw_core::local_time::LocalOffset {
    &LOCAL
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

/// 화면에 보이는 프로필 하나.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfileRow {
    pub id: String,
    pub name: String,
    /// 7: 하이아칸, 16: 네냐플
    pub server: Option<i64>,
}

pub fn server_name(server: Option<i64>) -> &'static str {
    match server {
        Some(7) => "하이아칸",
        Some(16) => "네냐플",
        _ => "서버 선택 필요",
    }
}

/// 화면이 구독하는 기록 상태.
#[derive(Default)]
pub struct RecordingModel {
    pub profiles: Vec<ProfileRow>,
    pub active: Option<String>,
    pub selection_required: bool,
    pub chat_log_dir: Option<PathBuf>,
    pub live_file: Option<String>,
    pub last_event: Option<String>,
    pub error: Option<String>,
    pub xp: Option<XpStats>,
    /// 엔진을 만들지 못했을 때의 사유
    pub unavailable: Option<String>,
    /// 마지막 경험치 감소 알림과 받은 시각 (게임 위에 12초 보인다)
    pub efficiency_alert: Option<(EfficiencyWarning, Instant)>,
    /// 게임 위 기믹 알림 (에토스·제2사도·로카고스·웨이브·출현·완료·정수 카드)
    pub mechanic: tw_core::mechanic_alert::MechanicBoard,
    /// 진행 중인 도전과제
    pub quest: Option<QuestView>,
    /// 버프 타이머 HUD·알림
    pub buffs: BuffBoard,
    /// 어벤던로드·발굴지·보급품
    pub field: FieldBoard,
    /// 오늘 요약
    pub today: TodayBoard,
    /// 일지에 새 기록이 생길 때마다 늘어난다 (모험 일지 창이 다시 읽는다. 기존 `diary-updated`)
    pub diary_revision: u64,
    /// 외치기를 기록할 때마다 늘어난다 (외치기 히스토리 창이 다시 읽는다)
    pub shout_revision: u64,
    /// 지정 단어 알림 이력이 바뀔 때마다 늘어난다 (지정 단어 알림 창이 다시 읽는다)
    pub word_alarm_revision: u64,
    /// 알람 이력이 늘 때마다 늘어난다 (알람 이력 창이 다시 읽는다)
    pub alarm_revision: u64,
    /// 지금 프로필의 고정 메모 본문 (`pinnedNoteText`)
    pub pinned_note: String,
    /// 지금 보일 보스 입장 마감 안내와 그 계산 시각
    pub boss_entry: Vec<tw_core::boss_entry::EntryWindow>,
    pub boss_entry_at: i64,
}

/// 진행 중인 도전과제.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct QuestView {
    pub quest: QuestType,
    pub start_time: i64,
    pub current_kills: i64,
}

/// 게임 위 경험치 감소 알림을 보이는 시간 (기존 `alertUntil`).
pub const EFFICIENCY_ALERT_VISIBLE: Duration = Duration::from_secs(12);

impl RecordingModel {
    /// 추적기가 낸 일을 화면 상태에 반영한다.
    pub fn apply(&mut self, event: HudEvent) {
        match event {
            HudEvent::Xp(XpEffect::EfficiencyAlert(w)) => {
                self.efficiency_alert = Some((w, Instant::now()))
            }
            HudEvent::Xp(XpEffect::QuestStarted {
                quest, start_time, ..
            }) => {
                self.quest = Some(QuestView {
                    quest,
                    start_time,
                    current_kills: 0,
                })
            }
            HudEvent::Xp(XpEffect::QuestProgress { current_kills }) => {
                if let Some(q) = &mut self.quest {
                    q.current_kills = current_kills;
                }
            }
            HudEvent::Xp(XpEffect::QuestComplete { .. } | XpEffect::QuestCancelled) => {
                self.quest = None
            }
            HudEvent::Buffs(states) => self.buffs.set_states(states, Instant::now()),
            HudEvent::Abandoned(effect) => {
                self.field.apply_abandoned(effect, Instant::now());
            }
            HudEvent::Digsite(board) => self.field.digsite = board,
            HudEvent::Supply(run) => self.field.supply = run,
            _ => {}
        }
    }

    /// 지금 보여야 하는 경험치 감소 알림.
    pub fn visible_efficiency_alert(&self) -> Option<&EfficiencyWarning> {
        self.efficiency_alert
            .as_ref()
            .filter(|(_, at)| at.elapsed() < EFFICIENCY_ALERT_VISIBLE)
            .map(|(w, _)| w)
    }
}

pub struct RecordingModelHandle(pub Entity<RecordingModel>);
impl Global for RecordingModelHandle {}

impl RecordingModel {
    pub fn global(cx: &App) -> Entity<RecordingModel> {
        cx.global::<RecordingModelHandle>().0.clone()
    }

    pub fn active_name(&self) -> Option<&str> {
        let id = self.active.as_deref()?;
        self.profiles
            .iter()
            .find(|p| p.id == id)
            .map(|p| p.name.as_str())
    }
}

/// 화면 쪽 요청 (엔진 안에서 쌓고 틱에서 처리한다).
#[derive(Default)]
struct UiQueue {
    open_selection: Cell<bool>,
    changed: Cell<bool>,
    hud: RefCell<Vec<HudEvent>>,
    last_event: RefCell<Option<String>>,
    /// 기록 소비자가 낸 기믹 알림 (팔색조 언덕 SS 5회차)
    alerts: RefCell<Vec<Alert>>,
    /// 데스크톱으로 알릴 등록 아이템 획득 (750ms 동안 같은 아이템을 묶는다)
    loot: RefCell<tw_core::loot_notice::LootNotices>,
    /// 묶지 않고 바로 띄울 획득 문구
    loot_now: RefCell<Vec<String>>,
    /// 채팅 창에 넘길 파서 이벤트와 같은 원본 줄의 첫 알림인지
    chat: RefCell<Vec<(ChatEvent, bool)>>,
    /// 시작 때 채팅 이력을 채울 오늘 로그
    replay: RefCell<Option<Vec<String>>>,
    chat_cleared: Cell<bool>,
    /// 일지에 남는 일이 있었다 (오늘 요약을 다시 읽는다)
    diary_dirty: Cell<bool>,
    /// 외치기를 새로 기록했다 (외치기 히스토리 창이 다시 읽는다)
    shouts_dirty: Cell<bool>,
    /// 채팅 창에 보이지 않는 줄만 왔다 (숨긴 경험치 줄 등)
    chat_quiet: Cell<bool>,
    /// 로그를 읽어 경험치·어벤던로드 수치만 바뀌었다
    numbers_dirty: Cell<bool>,
    /// 위 네 가지는 알리면 열린 HUD가 모두 다시 그려지므로 1초 확인 때 한 번에 알린다. 그 차례가 됐는지.
    slow_due: Cell<bool>,
}

struct Ui(Rc<UiQueue>);
impl RecordingUi for Ui {
    fn changed(&self) {
        self.0.changed.set(true);
    }
    fn open_selection(&self) {
        self.0.open_selection.set(true);
    }
    fn log(&self, message: &str) {
        eprintln!("{message}");
    }
}

struct Sink(Rc<UiQueue>);
impl HudSink for Sink {
    fn emit(&self, event: HudEvent) {
        self.0.hud.borrow_mut().push(event);
    }
}

struct Notifier(Rc<UiQueue>);
impl RecordNotifier for Notifier {
    fn loot(&self, message: &str, item: &str, count: f64) {
        if let Some(text) = self
            .0
            .loot
            .borrow_mut()
            .push(message, item, count, now_ms())
        {
            self.0.loot_now.borrow_mut().push(text);
        }
    }
    fn pitta(&self) {
        self.0.alerts.borrow_mut().push(Alert::Pitta);
    }
}

/// 추적기 설정과 시계. 설정은 지금 프로필의 저장 값에서 읽어 둔다.
struct Env {
    settings: RefCell<HudSettings>,
}
impl HudEnv for Env {
    fn now(&self) -> i64 {
        now_ms()
    }
    fn corrected_now(&self) -> i64 {
        crate::internet_time::clock().0.now().utc_ms
    }
    fn to_corrected(&self, local_ms: i64) -> i64 {
        crate::internet_time::clock().0.to_corrected(local_ms)
    }
    fn settings(&self) -> HudSettings {
        self.settings.borrow().clone()
    }
}

fn mechanic_off(values: &serde_json::Map<String, Value>) -> Vec<AlertKind> {
    AlertKind::ALL
        .into_iter()
        .filter(|k| !k.enabled(values))
        .collect()
}

/// 지금 프로필에서 이 기믹 알림이 켜져 있는지 (엔진이 없으면 켬).
pub fn mechanic_enabled(kind: AlertKind, cx: &mut App) -> bool {
    let handle = cx.global::<EngineHandle>();
    let Ok(guard) = handle.0.try_borrow() else {
        return true;
    };
    guard
        .as_ref()
        .is_none_or(|e| !e.mechanic_off.contains(&kind))
}

/// 알람 이력에 남긴다 (기존 `sendPlaySound`의 `addAlarmLog`).
pub fn add_alarm_log(kind: &str, title: &str, message: &str, cx: &mut App) {
    let handle = cx.global::<EngineHandle>();
    if let Ok(guard) = handle.0.try_borrow()
        && let Some(engine) = guard.as_ref()
    {
        engine.add_alarm(kind, title, message, &AlarmMeta::default(), now_ms());
    }
}

fn hud_settings(values: &serde_json::Map<String, Value>) -> HudSettings {
    let b = |k: &str| values.get(k).and_then(Value::as_bool);
    let n = |k: &str| values.get(k).and_then(Value::as_f64);
    HudSettings {
        xp_auto_start: b("xpAutoStart") == Some(true),
        xp: XpSettings {
            auto_pause_enabled: b("xpAutoPauseEnabled") != Some(false),
            auto_pause_seconds: n("xpAutoPauseSeconds"),
            efficiency_enabled: b("xpEfficiencyAlertEnabled") != Some(false),
            drop_percent: n("xpEfficiencyDropPercent"),
            min_amount: n("xpEfficiencyMinAmount"),
            essence_alert_enabled: b("essenceAlertEnabled") != Some(false),
        },
        abandoned_enabled: b("abandonedEnabled"),
        abandoned_auto_hide_minutes: n("abandonedAutoHideMinutes").map(|m| m as i64),
        buffs: BuffSettings {
            enabled: b("buffTimerEnabled") != Some(false),
            per_buff: values
                .get("buffTimerBuffs")
                .and_then(Value::as_object)
                .map(|m| {
                    m.iter()
                        .filter_map(|(k, v)| Some((k.clone(), v.as_bool()?)))
                        .collect()
                })
                .unwrap_or_default(),
        },
        buff_warn_seconds: values
            .get("buffTimerWarnSeconds")
            .and_then(Value::as_array)
            .map(|l| l.iter().filter_map(Value::as_i64).collect()),
    }
}

/// 채팅 로그 폴더 감시 (기존 `watchLogDirectory`). 감시 스레드는 표시만 남기고 감시 루프를 깨운다.
#[derive(Default)]
struct LogWatch {
    watch: RefCell<Option<tw_win32::DirWatch>>,
    signal: Arc<LogSignal>,
}

#[derive(Default)]
struct LogSignal {
    changed: AtomicBool,
    lost: AtomicBool,
}

/// `TWChatLog_2026_12_24.html`
fn is_chat_log_name(name: &str) -> bool {
    let name = name.to_lowercase();
    let Some(date) = name
        .strip_prefix("twchatlog_")
        .and_then(|n| n.strip_suffix(".html"))
    else {
        return false;
    };
    date.len() == 10
        && date.bytes().enumerate().all(|(i, b)| {
            if i == 4 || i == 7 {
                b == b'_'
            } else {
                b.is_ascii_digit()
            }
        })
}

impl LogWatch {
    fn set(&self, dir: Option<&Path>) -> bool {
        self.watch.take();
        self.signal.changed.store(false, Ordering::Relaxed);
        self.signal.lost.store(false, Ordering::Relaxed);
        let Some(dir) = dir else { return false };
        let signal = self.signal.clone();
        let watch = tw_win32::DirWatch::start(dir, is_chat_log_name, move |change| {
            match change {
                tw_win32::DirChange::Changed => signal.changed.store(true, Ordering::Relaxed),
                tw_win32::DirChange::Lost => signal.lost.store(true, Ordering::Relaxed),
            }
            crate::platform::wake();
        });
        let started = watch.is_some();
        self.watch.replace(watch);
        started
    }
}

/// 채팅 로그 폴더·게임 프로세스 확인.
struct Host {
    /// 지금 읽는 채팅 로그 폴더 ([`apply_chat_log_dir`]가 바꾼다)
    dir: Rc<RefCell<Option<PathBuf>>>,
    /// 이 PC 설정 폴더 (자동 삭제 일수를 그때그때 읽는다)
    data_dir: PathBuf,
    started: Instant,
    game_pid: Rc<Cell<Option<u32>>>,
    last_event: Rc<UiQueue>,
    log_watch: Rc<LogWatch>,
}
impl ChatLogHost for Host {
    fn watch_directory(&self, directory: Option<&Path>) -> bool {
        self.log_watch.set(directory)
    }
    fn chat_log_dir(&self) -> Option<PathBuf> {
        self.dir.borrow().clone()
    }
    /// 앱을 켤 때와 날짜가 바뀔 때 부른다. 그때의 설정을 읽는다.
    fn auto_delete_days(&self) -> i64 {
        let config = tw_store::device_config::DeviceConfig::open(&self.data_dir);
        auto_delete_days(config.get("chatLogPath"), config.get(AUTO_DELETE_KEY))
    }
    fn chat_event(&self, event: &ChatEvent, first: bool) {
        let ui = &self.last_event;
        *ui.last_event.borrow_mut() = Some(format!("{} {}", event.timestamp, event.kind.name()));
        match &event.kind {
            ChatEventKind::NormalChat { .. }
            | ChatEventKind::TradeShout { .. }
            | ChatEventKind::RewardChat { .. } => {}
            _ => ui.diary_dirty.set(true),
        }
        ui.chat.borrow_mut().push((event.clone(), first));
    }
    fn replay_history(&self, lines: &[String]) {
        *self.last_event.replay.borrow_mut() = Some(lines.to_vec());
    }
    fn history_cleared(&self) {
        self.last_event.chat_cleared.set(true);
        self.last_event.replay.borrow_mut().take();
    }
    fn monotonic_ms(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }
    fn is_game_process_current(&self, pid: u32) -> Option<bool> {
        Some(self.game_pid.get() == Some(pid))
    }
    fn log(&self, message: &str) {
        eprintln!("{message}");
    }
}

/// DB의 일관된 사본을 만든다 (백업용, `VACUUM INTO`). 기록 엔진이 없으면 `Ok(false)`.
pub fn snapshot_db(target: &Path, cx: &mut App) -> Result<bool, String> {
    with_engine(cx, |e| {
        if let Err(err) = e.rec.checkpoint() {
            eprintln!("[BACKUP] HUD 상태 저장 실패: {err}");
        }
        e.db.connection()
            .execute("VACUUM INTO ?1", [target.to_string_lossy().into_owned()])
            .map(|_| true)
            .map_err(|err| format!("DB 사본을 만들지 못했습니다: {err}"))
    })
    .unwrap_or(Ok(false))
}

/// 오래된 채팅 로그 자동 삭제 일수 설정 키 (기본 0: 지우지 않음).
pub const AUTO_DELETE_KEY: &str = "chatLogAutoDeleteDays";

/// 오래된 채팅 로그를 지울 일수 (기존 `cleanupOldLogs`). 기존처럼 채팅 로그 폴더를 직접 정했을 때만 지운다
/// (기본 설치 위치를 읽는 동안은 지우지 않는다). 0이면 지우지 않고, 3650일을 넘지 않는다.
pub fn auto_delete_days(path: Option<&Value>, days: Option<&Value>) -> i64 {
    let configured = path
        .and_then(Value::as_str)
        .is_some_and(|p| !p.trim().is_empty());
    if !configured {
        return 0;
    }
    days.and_then(Value::as_f64)
        .filter(|d| d.is_finite())
        .map_or(0, |d| (d.trunc() as i64).clamp(0, 3650))
}

/// 채팅 로그 폴더: 기기 설정의 `chatLogPath`, 없으면 기본 설치 위치. 바꾸면 [`apply_chat_log_dir`]로 바로 적용한다.
fn chat_log_dir(data_dir: &Path) -> Option<PathBuf> {
    let config = tw_store::device_config::DeviceConfig::open(data_dir);
    let chosen = config
        .get("chatLogPath")
        .and_then(Value::as_str)
        .map(|p| PathBuf::from(p.trim()))
        .filter(|p| !p.as_os_str().is_empty());
    chosen.or_else(|| Some(PathBuf::from(DEFAULT_CHAT_LOG_DIR)).filter(|p| p.is_dir()))
}

pub struct Engine {
    /// 데이터 폴더와 지금 읽는 채팅 로그 폴더
    log_dir: (PathBuf, Rc<RefCell<Option<PathBuf>>>),
    /// 이번 주기에 알람 이력을 남겼는지 ([`publish_alarm_changes`]가 창에 알린다)
    alarm_added: Cell<bool>,
    pub rec: ProfileRecording<'static>,
    checklist: Rc<ChecklistSession<'static>>,
    pub live: Rc<LiveChat<'static>>,
    /// 로그 폴더 감시가 남긴 표시 ([`LogWatch`])
    log_signal: Arc<LogSignal>,
    pub hud: Rc<Hud>,
    pub store: &'static ProfileStore<'static>,
    pub(crate) db: &'static DiaryDb,
    env: Rc<Env>,
    buff_alerts: BuffAlertSettings,
    field_settings: FieldSettings,
    word_settings: WordAlarmSettings,
    /// Discord 웹훅 감지 조건
    discord_rules: Vec<tw_core::discord::Rule>,
    /// 외치기 알림 키워드
    shout_keywords: Vec<String>,
    custom_alerts: Vec<tw_core::custom_alert::CustomAlert>,
    /// 사용자 지정 알림의 분 검사 (마지막 분, 울린 알림)
    custom_runner: RefCell<tw_core::custom_alert::Runner>,
    boss_settings: tw_core::field_boss::FieldBossSettings,
    boss_runner: RefCell<tw_core::field_boss::Runner>,
    /// 지금 프로필의 고정 메모 본문
    pinned_note: String,
    nickname_notes: Vec<tw_core::nickname_notes::NicknameNote>,
    user_server: u32,
    /// 지금 프로필에서 끈 기믹 알림
    mechanic_off: Vec<AlertKind>,
    /// 파멸의 기원 참여 로그로 숨긴 입장 회차 (앱을 다시 켜면 잊는다)
    boss_dismissed: RefCell<tw_core::boss_entry::Dismissed>,
    /// 지정 단어 감지 (최근 5분 대화, 이어 모으는 알림)
    word: RefCell<word_alarm::Watcher>,
    /// 마지막으로 본 게임 프로세스 (새 게임 세션 판단)
    session_pid: Option<u32>,
    defaults: serde_json::Map<String, Value>,
    ui: Rc<UiQueue>,
    game_pid: Rc<Cell<Option<u32>>>,
    active: Rc<RefCell<Option<String>>>,
    settings_for: Option<String>,
    last_game: Option<(GameState, Option<u32>, Instant)>,
    timers_seen: HashMap<&'static str, Instant>,
    retry_since: Option<Instant>,
    next_checkpoint: Instant,
    /// 다음 숙제 초기화 확인 (기존 `scheduleNextResetCheck`의 예약)
    next_reset_check: Instant,
}

impl Engine {
    /// 지금 프로필의 숙제 세션 (기록 소비자와 같은 것)
    /// 과거 로그 동기화가 함께 쓰는 프로필 서비스·실시간 감시·체크리스트.
    pub fn history_parts(
        &mut self,
    ) -> (
        &mut tw_store::profiles::service::ProfileService<'static>,
        &LiveChat<'static>,
        &ChecklistSession<'static>,
    ) {
        (&mut self.rec.service, &self.live, &self.checklist)
    }

    pub fn checklist(&self) -> &ChecklistSession<'static> {
        &self.checklist
    }

    /// 지금 쓰는 프로필 (선택 대기 중이면 `None`)
    pub fn active_profile(&self) -> Option<String> {
        // 틱에서 갱신하는 `active`를 기다리지 않고 설정에서 바로 읽는다. 화면의 `RecordingModel::active`와 늘 같아야 한다.
        let selection = self.rec.service.config().selection();
        selection
            .active_profile_id
            .filter(|_| selection.selection_required != Some(true))
    }

    /// 기존 `checkReset` 예약: 앱을 켜 둔 채 일일·주간 초기화 시각을 지나면 지난 주기 숙제를 비운다.
    /// 숙제가 바뀌었으면 true. 다음 확인은 가장 가까운 초기화 시각 + 50ms (0.25초~60초 사이).
    fn homework_reset_check(&mut self) -> Result<bool, String> {
        let mut wait = reset_check_wait(None, 0.);
        let result = match self.active_profile() {
            None => Ok(false),
            Some(id) => {
                let checklist = self.checklist.clone();
                let done = self.store.transaction(|| {
                    checklist.edit(&id, |c, env| {
                        let changed = c.check_reset(env)?;
                        let now = env.clock.now();
                        let next =
                            tw_store::checklist::get_next_homework_reset_at(&c.state.items, now);
                        Ok((changed, reset_check_wait(next, now)))
                    })
                });
                match done {
                    Ok(((changed, next_wait), effects)) => {
                        tw_store::profiles::service::run_effects(effects);
                        wait = next_wait;
                        Ok(changed)
                    }
                    Err(e) => {
                        checklist.refresh();
                        Err(e.to_string())
                    }
                }
            }
        };
        self.next_reset_check = Instant::now() + wait;
        result
    }

    /// 프로필의 추적기·알림 설정을 읽어 바로 쓴다 (프로필이 바뀌었거나 설정 창에서 값을 바꿨을 때).
    pub fn apply_profile_settings(&mut self, active: Option<String>) {
        let values = active
            .as_deref()
            .and_then(|id| self.store.projection(id).ok())
            .map_or_else(|| self.defaults.clone(), |p| p.values);
        self.settings_for = active;
        *self.env.settings.borrow_mut() = hud_settings(&values);
        self.buff_alerts = BuffAlertSettings::from_values(&values);
        self.field_settings = FieldSettings::from_values(&values);
        self.word_settings = crate::features::word_alarm::settings_from(&values);
        self.discord_rules = tw_core::discord::rules_from(&values);
        self.shout_keywords = shout_keywords::keywords(values.get(shout_keywords::KEY));
        self.custom_alerts = crate::features::custom_alert::alerts_from(&values);
        self.boss_settings = crate::features::field_boss::settings_from(&values);
        self.pinned_note = pinned_note_from(&values);
        (self.nickname_notes, self.user_server) = notes_from(&values);
        self.mechanic_off = mechanic_off(&values);
    }
}

fn notes_from(
    values: &serde_json::Map<String, Value>,
) -> (Vec<tw_core::nickname_notes::NicknameNote>, u32) {
    let server = if values.get("userServer").and_then(Value::as_u64) == Some(16) {
        16
    } else {
        7
    };
    (
        tw_core::nickname_notes::parse(values.get(tw_core::nickname_notes::KEY)),
        server,
    )
}

fn pinned_note_from(values: &serde_json::Map<String, Value>) -> String {
    values
        .get(tw_core::pinned_note::TEXT_KEY)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_string()
}

impl Engine {
    /// 절전에서 돌아왔으면 그 사이 지난 버프 경고를 "절전 중 놓친 알람"으로만 남긴다 (틱보다 먼저).
    fn recover_buff_sleep(&self) {
        use tw_core::trackers::buff_timer::MISSED_TITLE;
        self.hud.update(|t, env| {
            let now = env.now();
            let mut record = |w: &tw_core::trackers::buff_timer::MissedWarning| {
                let meta = AlarmMeta {
                    scheduled_at: Some(w.scheduled_at),
                    recorded_at: Some(now),
                    delivery_status: Some(tw_core::alarm_history::MISSED_STATUS.into()),
                    dedupe_key: Some(w.dedupe_key.clone()),
                };
                let ok = self
                    .db
                    .add_alarm_log("buff", MISSED_TITLE, &w.log_message(), &meta, now);
                if ok {
                    self.alarm_added.set(true);
                }
                ok
            };
            t.recover_sleep(now, &mut record);
            ((), Vec::new())
        });
    }

    /// 알람 이력 한 건 (`addAlarmLog`). 남기면 알람 이력 창이 다시 읽도록 표시한다.
    fn add_alarm(&self, kind: &str, title: &str, message: &str, meta: &AlarmMeta, now: i64) {
        if self.db.add_alarm_log(kind, title, message, meta, now) {
            self.alarm_added.set(true);
        }
    }
}

/// 주기마다: 엔진이 알람 이력을 남겼으면 `alarm_revision`을 올린다.
pub fn publish_alarm_changes(cx: &mut App) {
    let added = cx
        .try_global::<EngineHandle>()
        .and_then(|h| {
            h.0.try_borrow()
                .ok()
                .map(|g| g.as_ref().is_some_and(|e| e.alarm_added.replace(false)))
        })
        .unwrap_or(false);
    if added {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.alarm_revision += 1;
            cx.notify();
        });
    }
}

pub struct EngineHandle(RefCell<Option<Engine>>);
impl Global for EngineHandle {}

fn leak<T>(value: T) -> &'static T {
    Box::leak(Box::new(value))
}

/// 기본 숙제·설정.
fn profile_defaults() -> Result<ProfileDefaults, String> {
    let items: Value = serde_json::from_str(CONTENTS_JSON).map_err(|e| e.to_string())?;
    let meta: Value = serde_json::from_str(CONTENTS_META_JSON).map_err(|e| e.to_string())?;
    let homework = validate_default_items(&items, &meta).map_err(|e| e.0)?;
    let values = parse_profile_defaults(PROFILE_DEFAULTS_JSON).map_err(|e| e.to_string())?;
    Ok(ProfileDefaults { values, homework })
}

/// 가져올 DB를 TWeak 저장소로 열어 본다 (가져오기 검증). 프로필 수.
pub fn validate_store(path: &Path, device: &str) -> Result<usize, String> {
    let db = DiaryDb::open_existing(path).map_err(|e| e.to_string())?;
    let options = ProfileOptions {
        device_id: device.to_string(),
        defaults: profile_defaults()?,
        clock: Box::new(crate::internet_time::clock().clone()),
        ids: Box::new(RandomIds),
    };
    let store = ProfileStore::open(&db, &options).map_err(|e| e.to_string())?;
    Ok(store.list(false).map_err(|e| e.to_string())?.len())
}

/// 새 사용자의 첫 프로필에 득템 키워드 기본 목록을 넣는다 (기존 앱은 첫 실행 안내를 마칠 때 넣는다).
/// 가져온 데이터와 이미 쓰던 저장소는 건드리지 않는다.
fn seed_default_loot(store: &ProfileStore<'_>) -> Result<(), String> {
    use tw_core::loot_keywords::KEY;
    let defaults = serde_json::json!(crate::loot_items::default_names());
    store
        .seed_setting(KEY, &defaults)
        .map_err(|e| e.to_string())
}

fn build(data_dir: &Path) -> Result<Engine, String> {
    let device = device_id(data_dir).map_err(|e| e.to_string())?;
    let defaults = profile_defaults()?;
    let path = data_dir.join("app-data.db");
    let is_new = !path.exists();
    let db = if !is_new {
        DiaryDb::open_existing(&path).map_err(|e| e.to_string())?
    } else {
        std::fs::create_dir_all(data_dir).map_err(|e| e.to_string())?;
        create_new_store(&path, &defaults, now_ms()).map_err(|e| e.to_string())?
    };
    let db: &'static DiaryDb = leak(db);
    let options: &'static ProfileOptions = leak(ProfileOptions {
        device_id: device,
        defaults,
        clock: Box::new(crate::internet_time::clock().clone()),
        ids: Box::new(RandomIds),
    });
    let store: &'static ProfileStore<'static> =
        leak(ProfileStore::open(db, options).map_err(|e| e.to_string())?);
    if is_new && let Err(e) = seed_default_loot(store) {
        eprintln!("[설정] 득템 키워드 기본값을 저장하지 못했습니다: {e}");
    }
    let local: &'static dyn LocalOffset = &LOCAL;
    let checklist = Rc::new(ChecklistSession::new(store, local));
    let checklist_for_summary = checklist.clone();
    let mut selection = DeviceSelectionFile::open(data_dir.join(DEVICE_SELECTION_FILE), {
        let c = checklist.clone();
        Box::new(move || c.refresh())
    });
    // 앱을 켤 때마다 선택 대기로 시작한다 (기존 앱과 같다).
    selection.save_selection(&SelectionPatch {
        selection_required: Some(Some(true)),
        ..Default::default()
    });
    let ui = Rc::new(UiQueue::default());
    let env = Rc::new(Env {
        settings: RefCell::new(hud_settings(&options.defaults.values)),
    });
    let (defs, triggers) = parse_buffs(BUFFS_JSON).map_err(|e| e.to_string())?;
    let hud = Hud::start(defs, env.clone(), Rc::new(Sink(ui.clone())), Rc::new(LOCAL));
    let active: Rc<RefCell<Option<String>>> = Rc::default();
    let recorder = DiaryRecorder::new(
        store,
        checklist.clone(),
        Rc::new(Notifier(ui.clone())),
        local,
        {
            let a = active.clone();
            Box::new(move || a.borrow().clone())
        },
    );
    let consumers = Rc::new(ProfileConsumers::new(
        store,
        recorder,
        HudProgress(hud.clone()),
    ));
    let runtime = Rc::new(HudRuntime::new(
        store,
        checklist,
        hud.clone(),
        triggers.clone(),
        local,
    ));
    let rec = ProfileRecording::new(
        store,
        Box::new(selection),
        consumers.clone(),
        runtime,
        Rc::new(Ui(ui.clone())),
        local,
    );
    let game_pid: Rc<Cell<Option<u32>>> = Rc::default();
    let log_dir = Rc::new(RefCell::new(chat_log_dir(data_dir)));
    let log_watch = Rc::new(LogWatch::default());
    let live = LiveChat::new(
        store,
        consumers,
        triggers,
        Rc::new(Host {
            dir: log_dir.clone(),
            data_dir: data_dir.to_path_buf(),
            started: Instant::now(),
            game_pid: game_pid.clone(),
            last_event: ui.clone(),
            log_watch: log_watch.clone(),
        }),
        Rc::new(tw_win32::Win32FileIdentity),
        local,
        rec.process_cell(),
    );
    rec.set_input(Some(live.clone()));
    let mut engine = Engine {
        log_dir: (data_dir.to_path_buf(), log_dir),
        log_signal: log_watch.signal.clone(),
        rec,
        checklist: checklist_for_summary,
        live,
        hud,
        store,
        db,
        env,
        buff_alerts: BuffAlertSettings::from_values(&options.defaults.values),
        field_settings: FieldSettings::from_values(&options.defaults.values),
        word_settings: crate::features::word_alarm::settings_from(&options.defaults.values),
        discord_rules: tw_core::discord::rules_from(&options.defaults.values),
        shout_keywords: shout_keywords::keywords(options.defaults.values.get(shout_keywords::KEY)),
        word: RefCell::default(),
        custom_alerts: crate::features::custom_alert::alerts_from(&options.defaults.values),
        custom_runner: RefCell::default(),
        alarm_added: Cell::new(false),
        boss_settings: crate::features::field_boss::settings_from(&options.defaults.values),
        boss_runner: RefCell::default(),
        boss_dismissed: RefCell::default(),
        pinned_note: pinned_note_from(&options.defaults.values),
        nickname_notes: notes_from(&options.defaults.values).0,
        user_server: notes_from(&options.defaults.values).1,
        mechanic_off: mechanic_off(&options.defaults.values),
        session_pid: None,
        defaults: options.defaults.values.clone(),
        ui,
        game_pid,
        active,
        settings_for: None,
        last_game: None,
        timers_seen: HashMap::new(),
        retry_since: None,
        next_checkpoint: Instant::now() + CHECKPOINT,
        next_reset_check: Instant::now(),
    };
    let Engine { rec, live, .. } = &mut engine;
    if let Err(e) = live.with_env(&mut rec.service, |m, env, ids| m.start(env, ids, true)) {
        eprintln!("[기록] 채팅 로그 감시를 시작하지 못했습니다: {e}");
    }
    Ok(engine)
}

/// 앱 시작 때 한 번 부른다. 엔진을 만들지 못해도 앱은 계속 켜지고, 사유는 [`RecordingModel::unavailable`]에 남는다.
pub fn init(data_dir: &Path, cx: &mut App) {
    ChatBoard::init(cx);
    let model = cx.new(|_| RecordingModel {
        chat_log_dir: chat_log_dir(data_dir),
        selection_required: true,
        ..Default::default()
    });
    cx.set_global(RecordingModelHandle(model.clone()));
    let engine = match build(data_dir) {
        Ok(e) => {
            cx.set_global(crate::diary_source::DiarySourceHandle(Rc::new(
                crate::diary_source::StoreDiary {
                    db: e.db,
                    store: Some(e.store),
                    now_ms,
                },
            )));
            cx.set_global(crate::features::word_alarm::WordAlarmSourceHandle(Rc::new(
                crate::features::word_alarm::StoreWordAlarms { db: e.db },
            )));
            cx.set_global(crate::features::alarm_history::AlarmHistorySourceHandle(
                Rc::new(crate::features::alarm_history::StoreAlarmHistory { db: e.db }),
            ));
            cx.set_global(crate::features::stopwatch::StopwatchSourceHandle(Rc::new(
                crate::features::stopwatch::StoreStopwatch {
                    db: e.db,
                    store: e.store,
                },
            )));
            cx.set_global(crate::features::shout_history::ShoutSourceHandle(Rc::new(
                crate::features::shout_history::StoreShouts { db: e.db },
            )));
            cx.set_global(crate::features::hunting_path::PathSourceHandle(Rc::new(
                crate::features::hunting_path::StorePaths { db: e.db },
            )));
            cx.set_global(crate::checklist_source::ChecklistSourceHandle(Rc::new(
                crate::checklist_source::EngineChecklist,
            )));
            cx.set_global(crate::profiles_source::ProfilesSourceHandle(Rc::new(
                crate::profiles_source::EngineProfiles,
            )));
            cx.set_global(crate::settings_source::SettingsSourceHandle(Rc::new(
                crate::settings_source::EngineSettings,
            )));
            cx.set_global(crate::profile_tools::ProfileToolsHandle(Rc::new(
                crate::profile_tools::EngineTools,
            )));
            Some(e)
        }
        Err(e) => {
            eprintln!("[기록] 기록 엔진을 준비하지 못했습니다: {e}");
            model.update(cx, |m, cx| {
                m.unavailable = Some(e);
                cx.notify();
            });
            None
        }
    };
    cx.set_global(EngineHandle(RefCell::new(engine)));
    watch_today_mode(cx);
    restore_buff_hud(cx);
    refresh_model(cx);
}

/// 엔진 없이 화면 상태만 둔다 (화면 테스트용).
#[cfg(test)]
mod auto_delete_tests {
    use serde_json::json;

    #[test]
    fn deletes_only_with_configured_folder() {
        let f = super::auto_delete_days;
        assert_eq!(f(Some(&json!("D:/logs")), Some(&json!(30))), 30);
        assert_eq!(f(None, Some(&json!(30))), 0);
        assert_eq!(f(Some(&json!("  ")), Some(&json!(30))), 0);
        assert_eq!(f(Some(&json!("D:/logs")), None), 0);
        assert_eq!(f(Some(&json!("D:/logs")), Some(&json!(9999))), 3650);
        assert_eq!(f(Some(&json!("D:/logs")), Some(&json!(-3))), 0);
        assert_eq!(f(Some(&json!("D:/logs")), Some(&json!(7.9))), 7);
    }
}

#[cfg(test)]
pub fn init_without_engine(cx: &mut App) {
    ChatBoard::init(cx);
    let model = cx.new(|_| RecordingModel {
        selection_required: true,
        ..Default::default()
    });
    cx.set_global(RecordingModelHandle(model));
    cx.set_global(EngineHandle(RefCell::new(None)));
}

/// 테스트에서 쓸 오늘 로그 줄 (엔진 대신)
#[cfg(test)]
pub struct FakeTodayLines(pub Vec<String>);
#[cfg(test)]
impl Global for FakeTodayLines {}

/// 로그 감시가 읽어 둔 오늘 로그 줄로 `f`를 부른다 (채팅 검색·이전 이력). 엔진이 없으면 빈 목록.
pub fn with_today_lines<T>(cx: &mut App, f: impl FnOnce(&[String]) -> T) -> T {
    #[cfg(test)]
    if let Some(fake) = cx.try_global::<FakeTodayLines>() {
        return f(&fake.0);
    }
    let mut f = Some(f);
    let done = with_engine(cx, |e| {
        let m = e.live.manager.try_borrow().ok()?;
        Some((f.take()?)(m.pipe.today_lines()))
    })
    .flatten();
    match done {
        Some(v) => v,
        None => (f.take().expect("한 번만 부른다"))(&[]),
    }
}

/// 지금 기록 세션 (엔진이 없으면 `None`)
pub fn current_session_id(cx: &mut App) -> Option<String> {
    if !cx.has_global::<EngineHandle>() {
        return None;
    }
    with_engine(cx, |e| e.rec.service.current_session_id().map(String::from)).flatten()
}

/// 저장한 채팅 로그 폴더를 바로 읽는다 (기존 설정 저장 직후 `applyConfiguredPath`·"인식 시작").
/// 이전 파일의 완성 줄을 확정하고 새 폴더의 오늘 로그를 감시한다. 엔진이 없으면 아무것도 하지 않는다.
pub fn apply_chat_log_dir(cx: &mut App) {
    if !cx.has_global::<EngineHandle>() {
        return;
    }
    let dir = with_engine(cx, |engine| {
        let dir = chat_log_dir(&engine.log_dir.0);
        *engine.log_dir.1.borrow_mut() = dir.clone();
        let Engine { rec, live, .. } = engine;
        live.with_env(&mut rec.service, |m, env, ids| {
            m.apply_configured_path(env, ids)
        });
        dir
    });
    if let Some(dir) = dir
        && let Some(model) = cx.try_global::<RecordingModelHandle>().map(|h| h.0.clone())
    {
        model.update(cx, |m, cx| {
            m.chat_log_dir = dir;
            cx.notify();
        });
    }
}

/// 엔진으로 동작을 한다. 엔진이 없거나 다른 동작 중이면 `None`.
/// 마지막으로 쓴 프로필 (다시 골라야 하는 중에도 그대로다. 기존 `activePlayProfileId`).
/// 엔진이 없거나 바쁘면 `None`.
pub fn last_profile(cx: &App) -> Option<String> {
    let handle = cx.try_global::<EngineHandle>()?;
    let engine = handle.0.try_borrow().ok()?;
    engine
        .as_ref()?
        .rec
        .service
        .config()
        .selection()
        .active_profile_id
        .filter(|id| !id.is_empty())
}

pub fn with_engine<T>(cx: &mut App, f: impl FnOnce(&mut Engine) -> T) -> Option<T> {
    let result = {
        let handle = cx.global::<EngineHandle>();
        let mut engine = handle.0.try_borrow_mut().ok()?;
        engine.as_mut().map(f)
    };
    refresh_model(cx);
    result
}

/// 지금 읽는 채팅 로그 폴더. 엔진이 없거나 폴더를 정하지 않았으면 `None`.
/// 지금 프로필의 내 서버 (`userServer`)
pub fn user_server(cx: &App) -> Option<u32> {
    read_engine(cx, |e| e.user_server)
}

pub fn current_log_dir(cx: &App) -> Option<PathBuf> {
    read_engine(cx, |e| e.log_dir.1.borrow().clone()).flatten()
}

/// 엔진을 읽기만 한다 (화면을 다시 그리게 하지 않는다). 엔진이 없거나 다른 동작 중이면 `None`.
pub fn read_engine<T>(cx: &App, f: impl FnOnce(&Engine) -> T) -> Option<T> {
    let engine = cx.try_global::<EngineHandle>()?.0.try_borrow().ok()?;
    engine.as_ref().map(f)
}

/// 기록 모델을 엔진 값으로 다시 채우고 알린다. 엔진을 직접 바꾼 뒤에 부른다(화면이 엔진을 다시 읽게).
fn refresh_model(cx: &mut App) {
    refresh_model_with(cx, true);
}

/// `force`가 아니면 모델 값이 그대로일 때 알리지 않는다 (1초마다 도는 확인이 창을 다시 그리지 않게).
fn refresh_model_with(cx: &mut App, force: bool) {
    let snapshot = {
        let handle = cx.global::<EngineHandle>();
        let Ok(mut engine) = handle.0.try_borrow_mut() else {
            return;
        };
        let Some(engine) = engine.as_mut() else {
            return;
        };
        let list_span = crate::perf::span("rec.refresh_model.store.list");
        let profiles = engine
            .store
            .list(false)
            .map(|list| {
                list.into_iter()
                    .map(|p| ProfileRow {
                        id: p.id,
                        name: p.name,
                        server: p.user_server.as_i64(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        drop(list_span);
        let selection = engine.rec.service.config().selection();
        let live_file = engine.live.manager.try_borrow().ok().and_then(|m| {
            m.current_file().map(|p| {
                p.file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned()
            })
        });
        let xp = engine.hud.update(|t, env| (t.xp_stats(env), Vec::new()));
        (
            profiles,
            selection
                .active_profile_id
                .filter(|_| selection.selection_required != Some(true)),
            selection.selection_required != Some(false),
            live_file,
            engine.ui.last_event.borrow().clone(),
            xp,
        )
    };
    let model = RecordingModel::global(cx);
    model.update(cx, |m, cx| {
        let next = (
            snapshot.0,
            snapshot.1,
            snapshot.2,
            snapshot.3,
            snapshot.4,
            Some(snapshot.5),
        );
        // 같은 값이면 알리지 않는다: 알리면 이 모델을 보는 창이 모두 다시 그려진다(1초마다).
        let same = next.0 == m.profiles
            && next.1 == m.active
            && next.2 == m.selection_required
            && next.3 == m.live_file
            && next.4 == m.last_event
            && next.5 == m.xp;
        if same && !force {
            return;
        }
        (
            m.profiles,
            m.active,
            m.selection_required,
            m.live_file,
            m.last_event,
            m.xp,
        ) = next;
        cx.notify();
    });
}

fn game_state(cx: &App) -> (GameState, Option<u32>) {
    match GameModel::global(cx).read(cx).game {
        Some(g) if g.minimized => (GameState::Minimized, Some(g.pid)),
        Some(g) => (GameState::Running, Some(g.pid)),
        None => (GameState::NotRunning, None),
    }
}

/// 감시 관리 타이머 하나가 울릴 때가 됐는지 (처음 본 시각부터 간격이 지났는지).
fn due(
    seen: &mut HashMap<&'static str, Instant>,
    name: &'static str,
    interval: Option<u64>,
) -> bool {
    let Some(ms) = interval else {
        seen.remove(name);
        return false;
    };
    let since = *seen.entry(name).or_insert_with(Instant::now);
    if since.elapsed() >= Duration::from_millis(ms) {
        seen.remove(name);
        return true;
    }
    false
}

/// 플랫폼 pump가 매 프레임 부른다. `poll`이면 1초 처리도 한다. 선택 창을 열어야 하면 true.
pub fn tick(poll: bool, cx: &mut App) -> bool {
    let (state, pid) = game_state(cx);
    let open_selection;
    let hud_events;
    let mut wake_after = None;
    let mut warnings = Vec::new();
    let mut sounds: Vec<String> = Vec::new();
    let mut ten_regions: Vec<String> = Vec::new();
    let mut mechanic: Vec<Alert> = Vec::new();
    let mut efficiency: Vec<i64> = Vec::new();
    let device = crate::device_settings::DeviceSettings::values(cx);
    let field_settings;
    let pinned_note;
    let notes;
    let mut errors: Vec<String> = Vec::new();
    let mut homework_reset = false;
    let mut log_read = false;
    let (changed, signalled) = {
        let handle = cx.global::<EngineHandle>();
        let Ok(mut guard) = handle.0.try_borrow_mut() else {
            return false;
        };
        let Some(engine) = guard.as_mut() else {
            return false;
        };
        let Engine {
            rec,
            live,
            log_signal,
            timers_seen,
            ..
        } = engine;
        if live.manager.borrow().continuation_pending() {
            log_read = true;
            live.with_env(&mut rec.service, |m, env, ids| m.on_continuation(env, ids));
        }
        if log_signal.lost.swap(false, Ordering::Relaxed) {
            live.manager.borrow_mut().on_directory_error();
        }
        if log_signal.changed.swap(false, Ordering::Relaxed) {
            let _t = crate::perf::span("rec.on_directory_event");
            log_read = true;
            live.with_env(&mut rec.service, |m, env, ids| {
                if let Err(e) = m.on_directory_event(env, ids) {
                    errors.push(format!("채팅 로그: {e}"));
                }
            });
            // 새 줄이 오면 이어질 줄 기다리기를 처음부터 다시 센다 (기존 타이머도 줄마다 다시 건다).
            timers_seen.remove("normalizer");
        }
        if poll {
            engine.game_pid.set(pid);
            // 새 게임 프로세스: 어벤던로드 숨김 의도를 풀고 발굴지 현황을 비운다 (기존 `isNewGameSession`).
            if pid.is_some() && pid != engine.session_pid {
                engine.session_pid = pid;
                engine.hud.update(|t, env| ((), t.begin_game_session(env)));
            }
            let repeat = engine.last_game.is_none_or(|(s, p, at)| {
                s != state || p != pid || at.elapsed() >= GAME_STATE_REPEAT
            });
            if repeat {
                let _t = crate::perf::span("rec.on_game_state");
                engine.last_game = Some((state, pid, Instant::now()));
                if let Err(e) = engine.rec.on_game_state(state, pid) {
                    errors.push(format!("게임 상태: {e}"));
                }
            }
            let Engine {
                rec,
                live,
                timers_seen,
                ..
            } = engine;
            let timers = live.manager.borrow().timers();
            live.with_env(&mut rec.service, |m, env, ids| {
                let mut push = |r: std::io::Result<()>| {
                    if let Err(e) = r {
                        errors.push(format!("채팅 로그: {e}"));
                    }
                };
                let s = crate::perf::span("rec.on_poll");
                push(m.on_poll(env, ids));
                drop(s);
                if due(timers_seen, "persist", timers.persist_retry) {
                    m.pipe.on_retry_timer(env);
                }
                if due(timers_seen, "tail", timers.tail_retry) {
                    push(m.on_tail_retry(env, ids));
                }
                if due(timers_seen, "daily", timers.daily) {
                    push(m.on_daily_timer(env, ids));
                }
                if due(timers_seen, "startup", timers.startup_retry) {
                    push(m.on_startup_retry(env, ids));
                }
                if due(timers_seen, "path", timers.path_switch) {
                    m.apply_configured_path(env, ids);
                }
                if due(timers_seen, "watch", timers.watch) {
                    push(m.check_file_change(env, ids));
                }
            });
            if engine.rec.service.live_retry_pending() {
                let since = *engine.retry_since.get_or_insert_with(Instant::now);
                if since.elapsed() >= LIVE_RETRY {
                    engine.retry_since = None;
                    let consumers = engine.rec.consumers.clone();
                    let mut replay = ParsedEventReplay {
                        consumers: &*consumers,
                        local: &LOCAL,
                    };
                    engine.rec.service.run_live_retry(&mut replay);
                }
            } else {
                engine.retry_since = None;
            }
            // 프로필이 바뀌면 그 프로필의 추적기 설정을 읽는다.
            let active = engine.active_profile();
            *engine.active.borrow_mut() = active.clone();
            if engine.settings_for != active {
                // 새 프로필의 숙제 초기화 시각으로 다시 잡는다
                engine.next_reset_check = Instant::now();
                engine.apply_profile_settings(active);
            }
            engine.recover_buff_sleep();
            let s = crate::perf::span("rec.hud.tick");
            engine.hud.tick();
            drop(s);
            // 간격에 막혀 미뤄 둔 진단 상태를 남긴다 (기존 `diagTransition`의 예약)
            tw_core::profile_diag::flush();
            if Instant::now() >= engine.next_reset_check {
                let _t = crate::perf::span("rec.homework_reset_check");
                match engine.homework_reset_check() {
                    Ok(changed) => homework_reset |= changed,
                    Err(e) => errors.push(format!("숙제 초기화: {e}")),
                }
            }
            if Instant::now() >= engine.next_checkpoint {
                engine.next_checkpoint = Instant::now() + CHECKPOINT;
                if let Err(e) = engine.rec.checkpoint() {
                    errors.push(format!("HUD 저장: {e}"));
                }
            }
        }
        let Engine {
            rec,
            live,
            timers_seen,
            ..
        } = engine;
        // 이어질 줄을 기다리던 마지막 줄: 1초 확인을 기다리지 않고 제때 처리한다.
        let normalizer = live.manager.borrow().timers().normalizer;
        let waiting = timers_seen.contains_key("normalizer");
        if due(timers_seen, "normalizer", normalizer) {
            log_read = true;
            live.with_env(&mut rec.service, |m, env, _| {
                m.pipe.on_normalizer_timer(env)
            });
        } else if !waiting {
            wake_after = normalizer;
        }
        // 나눠 읽어 남은 줄은 1초를 기다리지 않고 다음 차례에 이어 읽는다.
        if live.manager.borrow().continuation_pending() {
            crate::platform::wake();
        }
        open_selection = engine.ui.open_selection.replace(false);
        hud_events = std::mem::take(&mut *engine.ui.hud.borrow_mut());
        mechanic.append(&mut engine.ui.alerts.borrow_mut());
        // 경험의 정수·도전과제 완료 카드와 효율 하락 알림음 (기존 `xpTracker`의 `_fireEssenceAlert`·`quest-complete`·`xp-efficiency-alert`)
        for event in &hud_events {
            match event {
                HudEvent::Xp(XpEffect::EssenceAlert) => mechanic.push(Alert::Essence),
                HudEvent::Xp(XpEffect::QuestComplete { quest })
                    if !engine.mechanic_off.contains(&AlertKind::Quest) =>
                {
                    mechanic.push(Alert::Quest(*quest))
                }
                HudEvent::Xp(XpEffect::EfficiencyAlert(w)) => efficiency.push(w.drop_percent),
                _ => {}
            }
        }
        // 버프 경고: 소리 알림이면 알람 이력에 남기고 소리를 울린다 (기존 `_triggerWarning`).
        for event in &hud_events {
            if let HudEvent::BuffWarning(w) = event {
                let actions = warning_actions(w, engine.buff_alerts);
                if let Some(text) = &actions.sound {
                    engine.add_alarm(
                        "buff",
                        "버프 타이머 알림",
                        text,
                        &AlarmMeta::default(),
                        now_ms(),
                    );
                    sounds.push(text.clone());
                }
                warnings.push((w.clone(), actions));
            }
            // 어벤던로드 10회: 알림이 켜져 있으면 알람 이력에 남기고 소리를 울린다 (기존 `sendPlaySound`의 커스텀 알림).
            if let HudEvent::Abandoned(AbandonedEffect::TenReached { region, .. }) = event
                && engine.field_settings.abandoned_alert
            {
                // 알림음이 `none`이면 소리와 알람 이력을 생략한다 (데스크톱 알림·카드는 보인다).
                if ten_sound(&device).is_some() {
                    engine.add_alarm(
                        "custom",
                        "커스텀 알림",
                        &ten_log_message(region),
                        &AlarmMeta::default(),
                        now_ms(),
                    );
                }
                ten_regions.push(region.clone());
            }
        }
        field_settings = engine.field_settings;
        pinned_note = engine.pinned_note.clone();
        notes = (engine.nickname_notes.clone(), engine.user_server);
        // 기록 서비스가 바뀌었다고 알렸거나 HUD 일이 있으면 화면을 늘 다시 읽게 한다.
        // 로그에서 온 경험치·어벤던로드 수치는 줄마다 오므로 1초 확인 때 함께 보인다 (사용자가 누른 것은 바로).
        let only_numbers = log_read
            && hud_events.iter().all(|e| {
                matches!(
                    e,
                    HudEvent::XpChanged | HudEvent::Abandoned(AbandonedEffect::Update(_))
                )
            });
        if only_numbers && !hud_events.is_empty() {
            engine.ui.numbers_dirty.set(true);
        }
        engine.ui.slow_due.set(engine.ui.slow_due.get() || poll);
        let signalled = engine.ui.changed.replace(false)
            || !(only_numbers || hud_events.is_empty())
            || (poll && engine.ui.numbers_dirty.replace(false));
        (poll || signalled, signalled)
    };
    if let Some(ms) = wake_after {
        cx.spawn(async move |cx| {
            // 때가 되기 전에 깨지 않게 조금 더 둔다.
            cx.background_executor()
                .timer(Duration::from_millis(ms + 5))
                .await;
            crate::platform::wake();
        })
        .detach();
    }
    let buff_sound = sound_choice(
        &device,
        "buffTimerSound",
        "buffTimerVolume",
        DEFAULT_SOUND,
        BUFF_SOUND_VOLUME,
    );
    for text in sounds {
        if let Some((file, volume)) = &buff_sound {
            alert_sound::play(file, *volume, cx);
        }
        crate::alert_toast::show(ToastRequest::message(text), cx);
    }
    for region in &ten_regions {
        // 기존 `showAbandonedAlert`: 화면 가운데 호박색 빛이 0.9초 번쩍인다.
        crate::effect_stage::trigger(tw_core::effects::EffectKind::AmberFlash, cx);
        // 데스크톱 알림 다음에 소리 (기존 순서).
        let (title, body) = crate::notify::abandoned_ten(region);
        crate::notify::show(title, &body, cx);
        if let Some((file, volume)) = ten_sound(&device) {
            alert_sound::play(&file, volume, cx);
            crate::alert_toast::show(ToastRequest::message(TEN_TOAST), cx);
        }
    }
    for alert in mechanic {
        crate::mechanic_alert::fire(alert, None, "", cx);
    }
    for drop in efficiency {
        crate::mechanic_alert::efficiency(drop, cx);
    }
    for e in &errors {
        eprintln!("[기록] {e}");
    }
    let model = RecordingModel::global(cx);
    if model.read(cx).pinned_note != pinned_note {
        model.update(cx, |m, cx| {
            m.pinned_note = pinned_note;
            cx.notify();
        });
    }
    crate::features::nickname_notes::sync(notes.1, notes.0, cx);
    if homework_reset {
        // 숙제창·오늘 요약·일지가 다시 읽는다 (기존 `refreshUI`)
        crate::checklist_source::notify_changed(cx);
    }
    if model.read(cx).field.settings != field_settings {
        model.update(cx, |m, cx| {
            m.field.settings = field_settings;
            cx.notify();
        });
    }
    if !hud_events.is_empty() {
        model.update(cx, |m, _| {
            for event in hud_events {
                m.apply(event);
            }
            let at = Instant::now();
            for (w, actions) in &warnings {
                m.buffs.show_warning(w, actions, at);
            }
        });
    }
    if changed {
        let s = crate::perf::span("rec.refresh_model(+notify)");
        // 1초 확인만이면 바뀐 값이 있을 때만, 엔진이 알린 변화나 HUD 일이 있으면 늘 알린다.
        refresh_model_with(cx, !(poll && !signalled));
        drop(s);
        if let Some(e) = errors.pop() {
            RecordingModel::global(cx).update(cx, |m, cx| {
                m.error = Some(e);
                cx.notify();
            });
        }
    }
    open_selection
}

/// 매 프레임: 채팅 창에 줄을 넘기고 외치기를 기록한다 (기존 `TRADE_SHOUT`의 `addShoutLog`, 시작 때 `replayTodayLog`).
pub fn chat_tick(cx: &mut App) {
    let mut mechanic: Vec<(Alert, i64, String)> = Vec::new();
    let mut dungeon_marks: Vec<(Vec<String>, i64)> = Vec::new();
    let mut desktop: Vec<(String, String)> = Vec::new();
    let (events, replay, cleared, dirty, shouts, quiet, word_hits, word_changed, discord_hits) = {
        let handle = cx.global::<EngineHandle>();
        let Ok(guard) = handle.0.try_borrow() else {
            return;
        };
        let Some(engine) = guard.as_ref() else {
            return;
        };
        let ui = &engine.ui;
        let events = std::mem::take(&mut *ui.chat.borrow_mut());
        let lines = ui.replay.borrow_mut().take();
        let cleared = ui.chat_cleared.replace(false);
        let slow = ui.slow_due.replace(false);
        let dirty = slow && ui.diary_dirty.replace(false);
        let now = now_ms();
        let (word_hits, word_changed) = watch_words(engine, &events, now);
        let discord_hits = watch_discord(&engine.discord_rules, &events);
        let mut loot = ui.loot_now.take();
        loot.extend(ui.loot.borrow_mut().due(now));
        desktop.extend(
            loot.into_iter()
                .map(|message| (tw_core::loot_notice::TITLE.to_string(), message)),
        );
        desktop.extend(watch_shouts(&engine.shout_keywords, &events));
        for (event, first) in &events {
            // 기믹 알림: 같은 원본 줄은 한 번만, 지금 프로필에서 켠 것만 (기존 `onMechanicAlert`).
            if *first
                && let ChatEventKind::Content(e) = &event.kind
                && let Some(alert) = Alert::from_content(e)
                && !engine.mechanic_off.contains(&alert.kind())
                && let Some(sec) = shout_timestamp_sec(&LOCAL, &event.date, &event.timestamp)
            {
                mechanic.push((alert, sec * 1000, e.message.clone()));
            }
            // 던전 클리어 시간 (TWeak 추가): 새 줄의 시작·구간·끝 표시
            if *first
                && let ChatEventKind::Content(e) = &event.kind
                && e.name == "DUNGEON_TIMER"
                && let Some(tw_core::chat::content::Field::TextList(marks)) = e.field("marks")
                && let Some(sec) = shout_timestamp_sec(&LOCAL, &event.date, &event.timestamp)
            {
                dungeon_marks.push((marks.clone(), sec * 1000));
            }
            // 파멸의 기원 참여 로그: 이번 회차 입장 안내를 숨긴다 (기존 `dismissOriginOfDoomEntry`).
            if let ChatEventKind::Content(e) = &event.kind
                && e.name == "ORIGIN_OF_DOOM_ACTIVITY"
            {
                engine.boss_dismissed.borrow_mut().origin_activity(
                    &event.date,
                    &event.timestamp,
                    now,
                    &LOCAL,
                );
            }
            if let ChatEventKind::TradeShout {
                sender,
                message,
                kind,
            } = &event.kind
            {
                let at = shout_timestamp_sec(&LOCAL, &event.date, &event.timestamp);
                engine
                    .db
                    .add_shout_log(sender, message, at, Some(kind.key()), now);
                ui.shouts_dirty.set(true);
            }
        }
        let replay = lines.map(|lines| {
            let items = replay_today(&lines);
            let date = lines
                .iter()
                .take(20)
                .find_map(|l| parse_date_header(l))
                .unwrap_or_else(|| to_local(&LOCAL, now).date_key());
            for (tab, item) in &items {
                if *tab == "Shout" {
                    let at = shout_timestamp_sec(&LOCAL, &date, &item.timestamp);
                    let kind = item.shout_kind.map(|k| k.key());
                    engine
                        .db
                        .add_shout_log(&item.sender, &item.message, at, kind, now);
                    ui.shouts_dirty.set(true);
                }
            }
            items
        });
        let shouts = slow && ui.shouts_dirty.replace(false);
        let quiet = slow && ui.chat_quiet.replace(false);
        (
            events,
            replay,
            cleared,
            dirty,
            shouts,
            quiet,
            word_hits,
            word_changed,
            discord_hits,
        )
    };
    for (alert, log_ms, message) in mechanic {
        crate::mechanic_alert::fire(alert, Some(log_ms), &message, cx);
    }
    for (marks, at_ms) in &dungeon_marks {
        crate::dungeon_timer::feed(marks, *at_ms, cx);
    }
    for (title, body) in &desktop {
        crate::notify::show(title, body, cx);
    }
    for (sender, message, keyword) in &discord_hits {
        crate::discord::send_word(sender, message, keyword, cx);
    }
    if !word_hits.is_empty() {
        let (file, volume) = crate::features::word_alarm::sound_from(
            &crate::device_settings::DeviceSettings::values(cx),
        );
        for hit in &word_hits {
            // 데스크톱 알림 다음에 소리 (기존 순서). `none`이면 소리 없이 알람 이력만 남는다.
            let (title, body) = word_alarm::notification(&hit.sender, &hit.message);
            crate::notify::show(&title, &body, cx);
            if file != word_alarm::NO_SOUND {
                alert_sound::play(&file, volume, cx);
            }
            // 소리가 `none`이어도 토스트는 띄운다 (기존 `allowNone`).
            crate::alert_toast::show(ToastRequest::message(word_alarm::TOAST_LABEL), cx);
        }
    }
    if word_changed {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.word_alarm_revision += 1;
            cx.notify();
        });
    }
    if shouts {
        // 외치기 히스토리 창이 다시 읽는다 (기존 `shout-history-updated`).
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.shout_revision += 1;
            cx.notify();
        });
    }
    if dirty {
        RecordingModel::global(cx).update(cx, |m, cx| {
            m.today.dirty = true;
            m.diary_revision += 1;
            cx.notify();
        });
    }
    if events.is_empty() && replay.is_none() && !cleared && !quiet {
        return;
    }
    let now = now_ms();
    let dropped = with_engine(cx, |e| {
        let m = e.live.manager.try_borrow().ok()?;
        Some(m.pipe.take_today_dropped())
    })
    .flatten()
    .unwrap_or(0);
    let restarted = cleared || replay.is_some();
    let mut hidden_only = false;
    ChatBoard::global(cx).update(cx, |b, cx| {
        b.shift_lines(dropped);
        if cleared {
            b.clear_history();
        }
        if let Some(items) = replay {
            b.replay(items, now);
        }
        for (event, first) in &events {
            b.publish(event, *first, now);
        }
        let shown = b.take_shown();
        if restarted || shown || quiet {
            cx.notify();
        }
        hidden_only = !shown && !events.is_empty();
    });
    if hidden_only {
        with_engine(cx, |e| e.ui.chat_quiet.set(true));
    }
    // 날짜 변경·로그 재연결: 검색 중인 창은 새 로그에서 다시 찾는다 (기존 `onChatHistoryCleared`).
    if restarted {
        for window in crate::chat_board::ChatWindow::ALL {
            crate::chat_board::search_again(window, cx);
        }
    }
}

/// 1초쯤마다: 분이 바뀌면 사용자 지정 알림을 검사한다 (기존 `customNotifier`의 `checkAlerts`·`recordMissedAlerts`).
/// 울릴 알림은 알람 이력 "커스텀 알림"에 남기고, 게임이 최소화돼 있거나(꺼져 있으면 "게임 종료 시에도 알림"일 때)
/// 데스크톱 알림을 띄운 뒤 소리를 울린다. 앱이 멈춰 있던 동안 지나간 분은 "절전 중 놓친 알람"으로만 남긴다.
pub fn custom_alert_tick(cx: &mut App) {
    use tw_core::custom_alert::{ALARM_TITLE, MISSED_TITLE, NOTIFY_TITLE};
    let fire = {
        let handle = cx.global::<EngineHandle>();
        let Ok(guard) = handle.0.try_borrow() else {
            return;
        };
        let Some(engine) = guard.as_ref() else {
            return;
        };
        let now = now_ms();
        let check = engine
            .custom_runner
            .borrow_mut()
            .check(&engine.custom_alerts, now, &LOCAL);
        for m in &check.missed {
            let meta = AlarmMeta {
                scheduled_at: Some(m.scheduled_ms),
                recorded_at: Some(now),
                delivery_status: Some("missed-sleep".into()),
                dedupe_key: Some(m.dedupe_key()),
            };
            engine.add_alarm("custom", MISSED_TITLE, &m.log_message(), &meta, now);
        }
        for due in &check.fire {
            engine.add_alarm(
                "custom",
                ALARM_TITLE,
                &due.message,
                &AlarmMeta::default(),
                now,
            );
        }
        check.fire
    };
    if fire.is_empty() {
        return;
    }
    let desktop = desktop_alert_allowed(cx);
    for due in fire {
        if desktop {
            crate::notify::show(NOTIFY_TITLE, &due.message, cx);
        }
        alert_sound::play(&due.sound, due.volume, cx);
        crate::alert_toast::show(ToastRequest::message(due.message), cx);
    }
}

/// 알림을 데스크톱 알림으로도 띄울지: 게임이 최소화돼 있거나, 꺼져 있고 "게임 종료 시에도 알림"이 켜져 있을 때.
fn desktop_alert_allowed(cx: &App) -> bool {
    let game = cx
        .try_global::<crate::game_model::GameModelHandle>()
        .and_then(|h| h.0.read(cx).game);
    match game {
        Some(g) => g.minimized,
        None => cx
            .try_global::<alert_sound::AlertSound>()
            .is_some_and(|s| s.settings.notify_when_game_closed),
    }
}

/// 1초쯤마다: 보스 입장 마감 안내를 다시 셈한다 (기존 `publishEntryWindows`와 1초 갱신).
/// 보일 안내가 있거나 바뀌었을 때만 화면에 알린다.
pub fn boss_entry_tick(cx: &mut App) {
    let windows = {
        let handle = cx.global::<EngineHandle>();
        let Ok(guard) = handle.0.try_borrow() else {
            return;
        };
        let Some(engine) = guard.as_ref() else {
            return;
        };
        let now = now_ms();
        let mut dismissed = engine.boss_dismissed.borrow_mut();
        dismissed.prune(now);
        (
            tw_core::boss_entry::active(&engine.boss_settings, &dismissed, now, &LOCAL),
            now,
        )
    };
    set_boss_entry(windows.0, windows.1, cx);
}

/// 입장 마감 안내를 화면 상태에 둔다.
pub fn set_boss_entry(windows: Vec<tw_core::boss_entry::EntryWindow>, now: i64, cx: &mut App) {
    RecordingModel::global(cx).update(cx, |m, cx| {
        if windows.is_empty() && m.boss_entry.is_empty() {
            return;
        }
        m.boss_entry = windows;
        m.boss_entry_at = now;
        cx.notify();
    });
}

/// 1초쯤마다: 분이 바뀌면 필드보스 출현 알림을 검사한다 (기존 `bossNotifier`의 `checkBossTime`·`recordMissedBossAlerts`).
/// 울릴 알림은 알람 이력 "필드보스 출현 알림"에 남기고, 데스크톱 알림 조건이면 알림을 띄운 뒤
/// 보스의 소리를 필드보스 음량(기기 설정)으로 울린다. 앱이 멈춰 있던 동안 지나간 분은 "절전 중 놓친 알람"으로만 남긴다.
pub fn field_boss_tick(cx: &mut App) {
    use tw_core::field_boss::{ALARM_TITLE, MISSED_TITLE, NOTIFY_TITLE};
    let fire = {
        let handle = cx.global::<EngineHandle>();
        let Ok(guard) = handle.0.try_borrow() else {
            return;
        };
        let Some(engine) = guard.as_ref() else {
            return;
        };
        let now = now_ms();
        let check = engine
            .boss_runner
            .borrow_mut()
            .check(&engine.boss_settings, now, &LOCAL);
        for (due, at) in &check.missed {
            let meta = AlarmMeta {
                scheduled_at: Some(*at),
                recorded_at: Some(now),
                delivery_status: Some("missed-sleep".into()),
                dedupe_key: Some(due.dedupe_key()),
            };
            engine.add_alarm("boss", MISSED_TITLE, &due.missed_message(), &meta, now);
        }
        let today = to_local(&LOCAL, now).date_key();
        for due in &check.fire {
            engine.add_alarm(
                "boss",
                ALARM_TITLE,
                &due.log_message(),
                &AlarmMeta::default(),
                now,
            );
        }
        check
            .fire
            .into_iter()
            .map(|due| {
                let content = tw_core::field_boss::kill_content(&due.name, &due.time);
                let recorded = engine
                    .db
                    .is_activity_logged(&today, &content)
                    .unwrap_or(false);
                (due, recorded)
            })
            .collect::<Vec<_>>()
    };
    if fire.is_empty() {
        return;
    }
    let desktop = desktop_alert_allowed(cx);
    let volume = crate::features::field_boss::volume_from(
        &crate::device_settings::DeviceSettings::values(cx),
    );
    for (due, recorded) in fire {
        if desktop {
            crate::notify::show(NOTIFY_TITLE, &due.notification(), cx);
        }
        alert_sound::play(&due.sound, volume, cx);
        crate::alert_toast::show(
            ToastRequest::boss(&due.name, &due.time, due.offset, recorded),
            cx,
        );
    }
}

/// 실시간 외치기에서 등록 키워드가 든 줄의 데스크톱 알림 (제목, 본문). 한 줄에 한 번.
pub(crate) fn watch_shouts(
    keywords: &[String],
    events: &[(ChatEvent, bool)],
) -> Vec<(String, String)> {
    events
        .iter()
        .filter(|(_, first)| *first)
        .filter_map(|(event, _)| match &event.kind {
            ChatEventKind::TradeShout {
                sender,
                message,
                kind,
            } if shout_keywords::matches(keywords, *kind, message) => {
                Some((shout_keywords::title(sender), message.clone()))
            }
            _ => None,
        })
        .collect()
}

/// 실시간 대화에서 Discord 감지 조건에 맞는 줄 (발신자, 내용, 단어). 한 줄에 한 번 (기존 `NORMAL_CHAT`·`TRADE_SHOUT`의 디스코드 처리).
pub(crate) fn watch_discord(
    rules: &[tw_core::discord::Rule],
    events: &[(ChatEvent, bool)],
) -> Vec<(String, String, String)> {
    use tw_core::discord::{Source, matched};
    if rules.is_empty() {
        return Vec::new();
    }
    events
        .iter()
        .filter(|(_, first)| *first)
        .filter_map(|(event, _)| {
            let (source, sender, message) = match &event.kind {
                ChatEventKind::NormalChat {
                    sender,
                    message,
                    color,
                } => (
                    Source::Normal(normal_chat_channel(sender, color)),
                    sender,
                    message,
                ),
                ChatEventKind::TradeShout {
                    sender,
                    message,
                    kind,
                } if *kind != tw_core::chat::ShoutKind::Notice => (Source::Shout, sender, message),
                _ => return None,
            };
            let keyword = matched(rules, source, sender, message)?;
            Some((sender.clone(), message.clone(), keyword.to_string()))
        })
        .collect()
}

/// 실시간 일반 대화에서 지정 단어를 찾아 이력·전후 대화·알람 이력을 남긴다 (기존 `NORMAL_CHAT`의 지정 단어 처리).
/// 알릴 감지와 이력이 바뀌었는지를 돌려준다.
fn watch_words(
    engine: &Engine,
    events: &[(ChatEvent, bool)],
    now: i64,
) -> (Vec<word_alarm::Hit>, bool) {
    let mut hits = Vec::new();
    let mut changed = false;
    for (event, first) in events {
        let ChatEventKind::NormalChat {
            sender,
            message,
            color,
        } = &event.kind
        else {
            continue;
        };
        if !first {
            continue;
        }
        let channel = normal_chat_channel(sender, color);
        let step = engine.word.borrow_mut().chat(
            &engine.word_settings,
            channel,
            sender,
            message,
            color,
            now,
        );
        for id in &step.follow {
            changed |= engine
                .db
                .add_word_alarm_context_line(*id, now, sender, message, color);
        }
        let Some(hit) = step.hit else {
            continue;
        };
        let context: Vec<ContextLine> = hit
            .context
            .iter()
            .map(|l| ContextLine {
                timestamp_ms: l.at_ms,
                sender: l.sender.clone(),
                message: l.message.clone(),
                color: l.color.clone(),
            })
            .collect();
        let id = engine.db.add_word_alarm_history(
            &hit.keyword,
            &hit.sender,
            &hit.message,
            &context,
            now,
        );
        if hit.track {
            engine.word.borrow_mut().track(id, now);
        }
        engine.add_alarm(
            "word",
            word_alarm::ALARM_TITLE,
            &word_alarm::log_message(&hit.keyword, &hit.sender, &hit.message),
            &AlarmMeta::default(),
            now,
        );
        changed = true;
        hits.push(hit);
    }
    (hits, changed)
}

/// 매 1초: 오늘 요약을 다시 읽어야 하면 읽는다 (기존 `today-summary-get`).
pub fn today_tick(cx: &mut App) {
    let model = RecordingModel::global(cx);
    let (active, needs) = {
        let m = model.read(cx);
        let active = m.active.clone().filter(|_| !m.selection_required);
        let needs = m.today.needs_refresh(active.as_deref(), Instant::now());
        (active, needs)
    };
    if !needs {
        return;
    }
    let summary = active.as_deref().and_then(|profile| {
        let handle = cx.global::<EngineHandle>();
        let guard = handle.0.try_borrow().ok()?;
        let engine = guard.as_ref()?;
        let date = to_local(&LOCAL, now_ms()).date_key();
        match load_today_summary(engine.store, &engine.checklist, profile, &date) {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("[오늘 요약] 불러오지 못했습니다: {e}");
                None
            }
        }
    });
    model.update(cx, |m, cx| {
        m.today.set(active, summary, Instant::now());
        cx.notify();
    });
}

/// 오늘 요약 접힘 → 펼침 → 숨김 (Ctrl+Shift+Y).
pub fn cycle_today_summary(cx: &mut App) {
    let mode = RecordingModel::global(cx).read(cx).today.mode.next();
    for (key, on) in mode.settings() {
        let _ = DeviceSettings::set(cx, key, Some(on.into()));
    }
    set_today_mode(mode, cx);
}

fn set_today_mode(mode: TodayMode, cx: &mut App) {
    RecordingModel::global(cx).update(cx, |m, cx| {
        if m.today.set_mode(mode) {
            cx.notify();
        }
    });
}

/// 오늘 요약의 표시·접힘을 이 PC 설정에 맞추고, 설정이 바뀌면 따라간다.
pub fn watch_today_mode(cx: &mut App) {
    let apply = |cx: &mut App| {
        let mode = TodayMode::from_settings(&DeviceSettings::values(cx));
        set_today_mode(mode, cx);
    };
    apply(cx);
    cx.observe_global::<DeviceSettings>(apply).detach();
}

/// 채팅 메인 창 보이기·숨기기 (Ctrl+Shift+H). 끄면 보조 창도 닫고, 켜면 켜 두었던 보조 창도 연다.
pub fn toggle_chat_overlay(cx: &mut App) {
    // 전체 창을 숨긴 동안 누르면 켜고 끄지 않고 숨김만 푼다 (기존 `reopenUserHiddenWindow(chatOverlay)`).
    if crate::all_windows::hidden(cx) {
        crate::all_windows::reveal(cx);
        return;
    }
    ChatBoard::global(cx).update(cx, |b, cx| {
        b.toggle_main();
        cx.notify();
    });
}

/// 사용자가 누르는 경험치 측정 동작.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum XpCommand {
    /// 측정 중이거나 자동 휴식이면 멈추고, 아니면 시작한다 (기존 `toggleSession`)
    Toggle,
    Reset,
    /// 누적 기록은 두고 사냥 기준만 다시 잰다
    ResetBaseline,
}

/// 경험치 측정 동작. 프로필을 고른 뒤에만 할 수 있고(기존 `canControlProfileXp`), 한 뒤 HUD 상태를 저장한다
/// (기존 `checkpointManualProgress`). 측정 중인지 돌려준다.
pub fn xp_command(command: XpCommand, cx: &mut App) -> Result<bool, String> {
    let model = RecordingModel::global(cx);
    let m = model.read(cx);
    if m.selection_required || m.active.is_none() {
        return Err("측정할 프로필을 먼저 선택해 주세요.".into());
    }
    let result = with_engine(cx, |engine| {
        let now = now_ms();
        let active = engine.hud.update(|t, env| {
            let mut effects = Vec::new();
            match command {
                XpCommand::Toggle => {
                    if t.xp.is_active() || t.xp.is_auto_paused() {
                        t.xp.stop_session(now);
                    } else {
                        t.xp.start_session(now);
                    }
                }
                XpCommand::Reset => effects = t.xp.reset(now),
                XpCommand::ResetBaseline => t.xp.reset_efficiency_baseline(),
            }
            let _ = env;
            let mut events: Vec<HudEvent> = effects.into_iter().map(HudEvent::Xp).collect();
            events.push(HudEvent::XpChanged);
            (t.xp.is_active(), events)
        });
        if let Err(e) = engine.rec.checkpoint() {
            eprintln!("[기록] 수동 진행 상태 저장 실패: {e}");
        }
        active
    });
    result.ok_or_else(|| "기록 엔진이 준비되지 않았습니다.".to_string())
}

/// 버프 지우기 동작.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuffCommand {
    /// 모든 버프 (Ctrl+Shift+E, 기존 `clearAllBuffs`)
    ClearAll,
    /// 버프 하나 (버프 타이머 창의 지우기 단추, 기존 `deactivateBuff`)
    Deactivate(String),
    /// 감지하는 버프를 모두 이만큼(ms) 켜 본다
    Test(i64),
    /// 켜 본 버프만
    ClearTest,
}

/// 버프를 지운다. 바뀐 목록은 다음 프레임에 화면에 반영된다.
pub fn buff_command(command: BuffCommand, cx: &mut App) -> Result<(), String> {
    with_engine(cx, |engine| {
        engine.hud.update(|t, env| {
            let events = match &command {
                BuffCommand::ClearAll => t.clear_all_buffs(env),
                BuffCommand::Deactivate(id) => t.deactivate_buff(id, env),
                BuffCommand::Test(ms) => t.test_buffs(*ms, env),
                BuffCommand::ClearTest => t.clear_test_buffs(env),
            };
            ((), events)
        })
    })
    .ok_or_else(|| "기록 엔진이 준비되지 않았습니다.".to_string())
}

/// 버프 HUD 숨기기·보이기 (Ctrl+Shift+B). 켜짐·꺼짐 안내를 띄운다.
pub fn toggle_buff_hud(cx: &mut App) {
    RecordingModel::global(cx).update(cx, |m, cx| {
        m.buffs.toggle_hidden(Instant::now());
        cx.notify();
    });
    let shown = !RecordingModel::global(cx).read(cx).buffs.hidden;
    save_buff_hud(shown, cx);
}

/// 버프 타이머 창에서 HUD를 켜고 끈다 (안내 없이).
pub fn set_buff_hud(shown: bool, cx: &mut App) {
    RecordingModel::global(cx).update(cx, |m, cx| {
        m.buffs.hidden = !shown;
        cx.notify();
    });
    save_buff_hud(shown, cx);
}

/// 다음에 켤 때도 그대로 (기존 `showBuffHud`).
fn save_buff_hud(shown: bool, cx: &mut App) {
    if cx.has_global::<DeviceSettings>()
        && let Err(e) = DeviceSettings::set(cx, SHOW_BUFF_HUD_KEY, Some(Value::Bool(shown)))
    {
        eprintln!("[버프] HUD 표시 설정 저장 실패: {e}");
    }
}

/// 저장해 둔 버프 HUD 표시 여부를 되살린다 (없으면 보인다).
pub fn restore_buff_hud(cx: &mut App) {
    let hidden = cx.has_global::<DeviceSettings>()
        && DeviceSettings::get(cx, SHOW_BUFF_HUD_KEY) == Some(Value::Bool(false));
    RecordingModel::global(cx).update(cx, |m, _| m.buffs.hidden = hidden);
}

/// 매 프레임: 다 보인 버프·어벤던로드 알림과 닉네임 복사 안내를 지운다.
pub fn prune_notices(cx: &mut App) {
    ChatBoard::global(cx).update(cx, |b, cx| {
        if b.prune(Instant::now()) {
            cx.notify();
        }
    });
    let model = RecordingModel::global(cx);
    let now = Instant::now();
    model.update(cx, |m, cx| {
        let buffs = m.buffs.prune(now);
        let field = m.field.prune(now);
        if buffs | field | m.mechanic.prune(now_ms()) {
            cx.notify();
        }
    });
}

/// 어벤던로드 HUD 보이기·숨기기 (Ctrl+Shift+A). 한 뒤 HUD 상태를 저장한다 (기존 `checkpointManualProgress`).
pub fn toggle_abandoned_hud(cx: &mut App) -> Result<(), String> {
    with_engine(cx, |engine| {
        engine.hud.update(|t, env| ((), t.toggle_abandoned(env)));
        if let Err(e) = engine.rec.checkpoint() {
            eprintln!("[기록] 수동 진행 상태 저장 실패: {e}");
        }
    })
    .ok_or_else(|| "기록 엔진이 준비되지 않았습니다.".to_string())
}

/// 어벤던로드 HUD 바로 보이기·숨기기 (기존 `abandoned-force-visible`·`abandoned-hide-now`).
pub fn force_abandoned(visible: bool, cx: &mut App) -> Result<(), String> {
    with_engine(cx, |engine| {
        engine
            .hud
            .update(|t, env| ((), t.force_abandoned(visible, env)));
    })
    .ok_or_else(|| "기록 엔진이 준비되지 않았습니다.".to_string())
}

/// 어벤던로드 현황 초기화. 한 뒤 HUD 상태를 저장한다 (기존 `abandoned-reset`의 `checkpointManualProgress`).
pub fn reset_abandoned(cx: &mut App) -> Result<(), String> {
    with_engine(cx, |engine| {
        engine.hud.update(|t, env| ((), t.reset_abandoned(env)));
        if let Err(e) = engine.rec.checkpoint() {
            eprintln!("[기록] 수동 진행 상태 저장 실패: {e}");
        }
    })
    .ok_or_else(|| "기록 엔진이 준비되지 않았습니다.".to_string())
}

/// 앱 종료 전: HUD 상태를 저장하고 감시를 멈춘다.
pub fn shutdown(cx: &mut App) {
    with_engine(cx, |engine| {
        let Engine { rec, live, .. } = engine;
        let _ = live.with_env(&mut rec.service, |m, env, ids| m.stop(env, ids, true, true));
        if let Err(e) = rec.dispose() {
            eprintln!("[기록] 종료 전 HUD 상태를 저장하지 못했습니다: {e}");
        }
    });
}

#[cfg(test)]
mod notify_tests {
    use super::{
        ChatEvent, ChatEventKind, ProfileOptions, ProfileStore, RandomIds, create_new_store,
        profile_defaults, seed_default_loot, watch_shouts,
    };
    use tw_core::chat::ShoutKind;

    fn shout(message: &str, kind: ShoutKind, first: bool) -> (ChatEvent, bool) {
        let event = ChatEvent {
            kind: ChatEventKind::TradeShout {
                sender: "상인".into(),
                message: message.into(),
                kind,
            },
            timestamp: "12:00:00".into(),
            date: "2026-12-12".into(),
        };
        (event, first)
    }

    #[test]
    fn reset_check_waits_like_the_original_timer() {
        use super::reset_check_wait;
        let ms = |d: std::time::Duration| d.as_millis();
        // 초기화 시각 + 50ms
        assert_eq!(ms(reset_check_wait(Some(10_000.), 0.)), 10_050);
        // 0.25초보다 짧게, 60초보다 길게 기다리지 않는다
        assert_eq!(ms(reset_check_wait(Some(0.), 100.)), 250);
        assert_eq!(ms(reset_check_wait(Some(3_600_000.), 0.)), 60_000);
        // 초기화 규칙이 없어도 60초마다 다시 본다
        assert_eq!(ms(reset_check_wait(None, 0.)), 60_000);
    }

    #[test]
    fn shout_keywords_notify_once_and_skip_notices() {
        let events = [
            shout("코어 급처", ShoutKind::Free, true),
            shout("코어 급처", ShoutKind::Free, false),
            shout("급처 공지", ShoutKind::Notice, true),
            shout("팝니다", ShoutKind::Paid, true),
        ];
        assert_eq!(
            watch_shouts(&["급처".into()], &events),
            [("외치기 알림: [상인]".to_string(), "코어 급처".to_string())]
        );
        assert!(watch_shouts(&[], &events).is_empty());
    }

    #[test]
    fn new_store_starts_with_default_loot() {
        let dir = std::env::temp_dir().join(format!("tweak-seed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let defaults = profile_defaults().unwrap();
        let db = create_new_store(&dir.join("app-data.db"), &defaults, 1).unwrap();
        let options = ProfileOptions {
            device_id: "test".into(),
            defaults,
            clock: Box::new(crate::internet_time::clock().clone()),
            ids: Box::new(RandomIds),
        };
        let store = ProfileStore::open(&db, &options).unwrap();
        let registered = || {
            let id = store.list(false).unwrap()[0].id.clone();
            let values = store.projection(&id).unwrap().values;
            tw_core::loot_keywords::registered(values.get("lootKeywords"))
        };
        assert!(registered().is_empty());
        seed_default_loot(&store).unwrap();
        assert_eq!(registered(), crate::loot_items::default_names());
        // 처음 넣은 값은 빈 프로필로 본다. 사용자가 바꾸면 아니다.
        let id = store.list(false).unwrap()[0].id.clone();
        assert!(store.is_pristine_placeholder(&id).unwrap());
        store
            .save_setting(&id, "lootKeywords", Some(&serde_json::json!(["직접 넣음"])))
            .unwrap();
        assert!(!store.is_pristine_placeholder(&id).unwrap());
        drop(store);
        drop(db);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// 아무 일도 없는 1초 확인은 화면을 다시 그리게 하지 않는다 (가만히 있을 때 CPU를 아끼려고).
#[cfg(test)]
mod idle_refresh_tests {
    use std::cell::Cell;
    use std::rc::Rc;

    use gpui_kit::TestAppContext;
    use serde_json::json;

    use crate::app_settings::AppSettings;
    use crate::app_settings::memory::MemorySettings;
    use crate::device_settings::DeviceSettings;

    #[gpui_kit::test]
    fn quiet_poll_does_not_notify_but_engine_changes_do(cx: &mut TestAppContext) {
        let dir = std::env::temp_dir().join(format!(
            "tw-idle-refresh-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(dir.join("chat")).unwrap();
        let notified = Rc::new(Cell::new(0));
        let count = notified.clone();
        cx.update(|cx| {
            gpui_kit::init(cx);
            AppSettings::init(Box::new(MemorySettings::default()), cx);
            DeviceSettings::init(&dir, cx);
            let chat = json!(dir.join("chat").to_string_lossy());
            DeviceSettings::set(cx, "chatLogPath", Some(chat)).unwrap();
            crate::game_model::GameModel::init(cx);
            super::init(&dir, cx);
            // 시작 때 쌓인 일을 먼저 비운다.
            super::tick(true, cx);
            super::tick(true, cx);
            let model = super::RecordingModel::global(cx);
            cx.observe(&model, move |_, _| count.set(count.get() + 1))
                .detach();
        });
        cx.run_until_parked();
        for _ in 0..3 {
            cx.update(|cx| super::tick(true, cx));
        }
        cx.run_until_parked();
        assert_eq!(notified.get(), 0, "바뀐 것 없는 1초 확인이 알렸다");
        // 엔진을 직접 바꾸면 늘 알린다.
        cx.update(|cx| super::with_engine(cx, |_| ()));
        cx.run_until_parked();
        assert!(notified.get() > 0);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod log_watch_tests {
    use super::is_chat_log_name;

    #[test]
    fn only_daily_chat_logs_are_watched() {
        for name in ["TWChatLog_2026_12_24.html", "twchatlog_2026_01_02.HTML"] {
            assert!(is_chat_log_name(name), "{name}");
        }
        for name in [
            "TWChatLog_2026_12_24.html.bak",
            "TWChatLog_2026-12-24.html",
            "TWChatLog_2026_12_4.html",
            "MsgerLog_2026_12_24.html",
            "",
        ] {
            assert!(!is_chat_log_name(name), "{name}");
        }
    }

    /// 로그를 열어 둔 채 이어 읽어도 이름 바꾸기·지우기를 막지 않고, 같은 자리에 새로 생긴 파일을 알아본다.
    #[test]
    fn a_kept_log_file_is_noticed_when_replaced() {
        use tw_store::chatlog::{LiveLineSink, LiveLogReader, LiveReadOptions};
        #[derive(Default)]
        struct Lines(Vec<String>, usize);
        impl LiveLineSink for Lines {
            fn line(&mut self, l: &str, _: u64, _: u64, _: bool) -> std::io::Result<()> {
                self.0.push(l.into());
                Ok(())
            }
            fn replaced(&mut self) {
                self.1 += 1;
            }
        }
        let dir = std::env::temp_dir().join(format!("tw-kept-log-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("log.html");
        let mut sink = Lines::default();
        std::fs::write(&path, "a1\n").unwrap();
        let mut reader = LiveLogReader::new(
            &path,
            0,
            false,
            None,
            tw_store::logfiles::ChatLogEncoding::EucKr,
        );
        let ids = tw_win32::Win32FileIdentity;
        let mut read = |sink: &mut Lines| {
            reader
                .read(&ids, &LiveReadOptions::default(), sink)
                .map(|r| r.replaced)
        };
        assert!(!read(&mut sink).unwrap());
        std::fs::write(&path, "a1\na2\n").unwrap();
        assert!(!read(&mut sink).unwrap());
        // 앞부분까지 같은 새 파일이어도 정체가 다르면 처음부터 읽는다
        std::fs::rename(&path, dir.join("old.html")).unwrap();
        assert!(read(&mut sink).is_err());
        std::fs::write(&path, "a1\na2\nb3\n").unwrap();
        assert!(read(&mut sink).unwrap());
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, "c\n").unwrap();
        assert!(read(&mut sink).unwrap());
        assert_eq!(sink.0, ["a1", "a2", "a1", "a2", "b3", "c"]);
        assert_eq!(sink.1, 2);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
