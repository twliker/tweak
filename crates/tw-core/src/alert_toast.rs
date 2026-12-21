//! 기능 계약 — 알림 토스트 (기존 `index.html`의 `createToast`, `game-overlay.html`의 `createDockToast`,
//! `ui-utils.ts`의 `getBossToastPresentation`·`mergeRepeatedToast`, `boss-diary-toast.ts`)
//!
//! - 알림음을 내는 모든 알림(필드보스·사용자 지정·지정 단어·버프 경고·어벤던로드 10회, 들어 보기 포함)이 토스트를 하나 띄운다.
//! - 실제 보스(시각표의 6종)이고 사용자 지정 알림이 아니면 보스 토스트다: 해골 아이콘, `[HH:MM] 이름`과 "N분 전",
//!   사이드바 쪽에서는 "일지 기록" 단추. 아니면 종 아이콘과 문구만 보인다.
//! - 같은 알림(이름·사용자 지정 여부·출현 시각·시점이 같음)이 떠 있는 동안 다시 오면 새로 띄우지 않고 "같은 알림 N회"를 센다.
//! - 보스 토스트는 출현 알림이면 60초, N분 전 알림이면 30초, 나머지는 5초 뒤 닫힌다. 일지에 기록하는 중이면 5초씩 미룬다.
//! - Google 로그인이 끊기면 "Google 로그인이 필요합니다"를 30초 띄운다. 사이드바 쪽에서는 "동기화 설정 열기" 단추가 있다.
//! - 일지 기록은 `[이름] HH:MM 스폰 처치 완료`를 출현 시각(없으면 지금 시각)으로 남긴다. 이미 있으면 "이미 기록됨!".
//!   기록하면 1초, 이미 있으면 1.5초 뒤 닫힌다. 실패하면 "기록 실패 · 다시 시도"와 안내를 보인다.
//! - 사기 판정 카드(기존 `scam-alert` → `getScamToastPresentation`): 방패 아이콘과 "🚨 사기 위험 감지!"/
//!   "⚠️ 사기 의심 감지", 판정 이유 첫 줄(없으면 탐지 유형), 참고용 안내. 30초 뒤 닫히고 같은 카드끼리 합치지 않는다.

use crate::field_boss::kill_content;

/// 실제 필드보스 (기존 `REAL_BOSSES`)
pub const REAL_BOSSES: [&str; 6] = [
    "골론",
    "파멸의 기원",
    "스페르첸드",
    "골모답",
    "아칸",
    "혼란한 대지",
];

/// 사이드 모드일 때 토스트를 게임 화면에 띄울지 (기기 설정)
pub const ON_OVERLAY_KEY: &str = "showSidebarToastOnOverlay";

pub const LOGIN_TITLE: &str = "Google 로그인이 필요합니다";
pub const LOGIN_TEXT: &str = "다시 로그인하면 멈춘 동기화를 이어서 진행합니다.";
pub const LOGIN_BUTTON: &str = "동기화 설정 열기";
const LOGIN_MS: i64 = 30_000;
pub const MISSED_LOGS_TITLE: &str = "읽지 않은 채팅 로그가 있습니다";
pub const MISSED_LOGS_BUTTON: &str = "과거 로그 복원 열기";
const NOTICE_MS: i64 = 30_000;
/// TWeak 추가: 프로필을 고르지 않고 선택 창을 닫았을 때
pub const NO_PROFILE_TITLE: &str = "프로필 없이 계속합니다";
pub const NO_PROFILE_TEXT: &str =
    "이번 접속 기록은 모아 두었다가, 프로필을 고르면 그 프로필에 넣습니다.";
pub const NO_PROFILE_BUTTON: &str = "프로필 선택";
const NO_PROFILE_MS: i64 = 10_000;

/// 단추 하나로 설정을 여는 안내 카드
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Notice {
    /// Google에 다시 로그인하라는 안내
    GoogleLogin,
    /// TWeak이 꺼져 있던 날의 채팅 로그를 아직 읽지 않았다는 안내
    MissedLogs { days: u32 },
    /// 프로필을 고르지 않고 선택 창을 닫았다는 안내 (TWeak 추가)
    NoProfile,
}

impl Notice {
    pub fn text(self) -> String {
        match self {
            Notice::GoogleLogin => LOGIN_TEXT.into(),
            Notice::NoProfile => NO_PROFILE_TEXT.into(),
            Notice::MissedLogs { days } => format!(
                "TWeak이 꺼져 있던 {days}일의 채팅 로그를 아직 읽지 않았습니다. 과거 로그를 복원하면 숙제와 모험일지에 반영됩니다."
            ),
        }
    }

    pub fn button(self) -> &'static str {
        match self {
            Notice::GoogleLogin => LOGIN_BUTTON,
            Notice::MissedLogs { .. } => MISSED_LOGS_BUTTON,
            Notice::NoProfile => NO_PROFILE_BUTTON,
        }
    }

    fn duration_ms(self) -> i64 {
        match self {
            Notice::GoogleLogin => LOGIN_MS,
            Notice::MissedLogs { .. } => NOTICE_MS,
            Notice::NoProfile => NO_PROFILE_MS,
        }
    }
}

pub const CUSTOM_MS: i64 = 5_000;
pub const BOSS_SPAWN_MS: i64 = 60_000;
pub const BOSS_BEFORE_MS: i64 = 30_000;
/// 사용 중이면 닫기를 미루는 간격
pub const RETRY_MS: i64 = 5_000;
pub const SAVED_CLOSE_MS: i64 = 1_000;
pub const DUPLICATE_CLOSE_MS: i64 = 1_500;
/// 한 번에 보일 최대 개수 (넘치면 오래된 것부터 닫는다)
pub const MAX_TOASTS: usize = 6;

pub const RECORD_LABEL: &str = "일지 기록";
pub const SAVING_LABEL: &str = "기록 중...";
pub const SAVED_LABEL: &str = "기록 완료!";
pub const DUPLICATE_LABEL: &str = "이미 기록됨!";
pub const FAILED_LABEL: &str = "기록 실패 · 다시 시도";
pub const FAILED_HINT: &str = "저장하지 못했습니다. 대상 프로필을 확인하고 다시 시도해 주세요.";
/// 들어 보기 토스트 문구 (보스 들어 보기는 보스 이름)
pub const PREVIEW_LABEL: &str = "미리보기";

pub const SCAM_TITLE: &str = "🚨 사기 위험 감지!";
pub const SUSPICIOUS_TITLE: &str = "⚠️ 사기 의심 감지";
pub const SCAM_DISCLAIMER: &str =
    "※ AI 판정은 참고용. 100% 안전 보장 불가. 에타 레벨·교환창 아이템을 직접 확인하세요.";
const SCAM_MS: i64 = 30_000;

/// 사기 판정 카드 내용
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ScamCard {
    /// 위험(빨강)인지, 의심(노랑)인지
    pub danger: bool,
    /// 판정 이유 첫 줄 (없으면 탐지 유형, 그것도 없으면 빈 글)
    pub reason: String,
}

/// 토스트를 띄울 알림
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Request {
    pub label: String,
    /// 사용자 지정 알림처럼 보스 이름이 아닌 문구
    pub custom: bool,
    /// 출현 시각 `HH:MM`
    pub spawn_time: Option<String>,
    /// 몇 분 전 알림인지
    pub offset: Option<i64>,
    /// 알릴 때 이미 일지에 처치 기록이 있었는지
    pub already_recorded: bool,
    /// 단추가 있는 안내 카드 (Google 다시 로그인, 읽지 않은 로그)
    pub notice: Option<Notice>,
    /// 사기 판정 카드
    pub scam: Option<ScamCard>,
}

impl Request {
    /// 사용자 지정·지정 단어·버프 경고 같은 문구 알림
    pub fn message(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            custom: true,
            ..Default::default()
        }
    }

    /// 사기 판정 카드 (`getScamToastPresentation`)
    pub fn scam(danger: bool, reason: &str, detected_types: &str) -> Self {
        let first = reason.split('\n').next().unwrap_or("").trim();
        let reason = if first.is_empty() {
            detected_types.to_string()
        } else {
            first.to_string()
        };
        Self {
            label: if danger { SCAM_TITLE } else { SUSPICIOUS_TITLE }.to_string(),
            custom: true,
            scam: Some(ScamCard { danger, reason }),
            ..Default::default()
        }
    }

    /// Google에 다시 로그인하라는 안내
    pub fn google_login() -> Self {
        Self {
            notice: Some(Notice::GoogleLogin),
            ..Self::message(LOGIN_TITLE)
        }
    }

    /// TWeak이 꺼져 있던 날의 로그를 복원하라는 안내
    pub fn missed_logs(days: u32) -> Self {
        Self {
            notice: Some(Notice::MissedLogs { days }),
            ..Self::message(MISSED_LOGS_TITLE)
        }
    }

    /// 프로필을 고르지 않고 선택 창을 닫았다는 안내
    pub fn no_profile() -> Self {
        Self {
            notice: Some(Notice::NoProfile),
            ..Self::message(NO_PROFILE_TITLE)
        }
    }

    /// 필드보스 출현 알림
    pub fn boss(name: &str, time: &str, offset: i64, already_recorded: bool) -> Self {
        Self {
            label: name.into(),
            custom: false,
            spawn_time: Some(time.into()),
            offset: Some(offset),
            already_recorded,
            notice: None,
            scam: None,
        }
    }

    /// 들어 보기 (보스 이름이면 보스 토스트로 보인다)
    pub fn preview(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            ..Default::default()
        }
    }

    pub fn is_real_boss(&self) -> bool {
        !self.custom && REAL_BOSSES.contains(&self.label.as_str())
    }

    fn valid_spawn_time(&self) -> Option<&str> {
        self.spawn_time
            .as_deref()
            .filter(|t| !t.is_empty() && *t != "undefined" && *t != "null")
    }

    /// 같은 알림인지 가리는 열쇠
    pub fn repeat_key(&self) -> (String, bool, String, Option<i64>) {
        (
            self.label.clone(),
            self.custom,
            self.spawn_time.clone().unwrap_or_default(),
            self.offset,
        )
    }

    /// 자동으로 닫힐 때까지 (밀리초)
    pub fn duration_ms(&self) -> i64 {
        if let Some(notice) = self.notice {
            notice.duration_ms()
        } else if self.scam.is_some() {
            SCAM_MS
        } else if !self.is_real_boss() {
            CUSTOM_MS
        } else if self.offset.unwrap_or(0) == 0 {
            BOSS_SPAWN_MS
        } else {
            BOSS_BEFORE_MS
        }
    }

    /// 보이는 이름과 "N분 전"
    pub fn title(&self) -> (String, Option<String>) {
        match (self.is_real_boss(), self.valid_spawn_time()) {
            (true, Some(time)) => {
                let before = self.offset.filter(|o| *o > 0).map(|o| format!("{o}분 전"));
                (format!("[{time}] {}", self.label), before)
            }
            _ => (self.label.clone(), None),
        }
    }

    /// 일지에 남길 (시각 `HH:MM:SS`, 내용). `now_hms`는 지금 시각 `HH:MM:SS`.
    pub fn diary_entry(&self, now_hms: &str) -> (String, String) {
        match self.valid_spawn_time() {
            Some(t) => (format!("{t}:00"), kill_content(&self.label, t)),
            None => (
                now_hms.to_string(),
                kill_content(&self.label, &now_hms[..5]),
            ),
        }
    }
}

/// 일지 기록 단추 상태
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Record {
    Ready,
    Saving,
    Saved,
    Duplicate,
    Failed,
}

impl Record {
    pub fn label(self) -> &'static str {
        match self {
            Record::Ready => RECORD_LABEL,
            Record::Saving => SAVING_LABEL,
            Record::Saved => SAVED_LABEL,
            Record::Duplicate => DUPLICATE_LABEL,
            Record::Failed => FAILED_LABEL,
        }
    }

    /// 누를 수 있는지
    pub fn enabled(self) -> bool {
        matches!(self, Record::Ready | Record::Failed)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub id: u64,
    pub request: Request,
    pub count: u32,
    pub expires_at: i64,
    pub record: Record,
    /// 기록한 프로필 안내나 실패 안내
    pub note: Option<String>,
    /// 이 토스트에서 직접 고른 기록 프로필. 없으면 일지 기록 대상(지금 프로필)
    pub target: Option<String>,
    /// 닫기 시작한 시각. [`LEAVE_MS`] 동안 사라진 뒤 지운다.
    pub leaving: Option<i64>,
}

/// 닫힐 때 사라지는 시간 (기존 `.boss-toast`의 0.3초)
pub const LEAVE_MS: i64 = 300;

impl Toast {
    /// 사라진 정도 (0 다 보임 ~ 1 사라짐)
    pub fn left(&self, now: i64) -> f32 {
        self.leaving.map_or(0., |at| {
            crate::motion::STANDARD.at((now - at) as f32 / LEAVE_MS as f32)
        })
    }

    pub fn repeat_text(&self) -> Option<String> {
        (self.count > 1).then(|| format!("같은 알림 {}회", self.count))
    }
}

/// 떠 있는 토스트
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Toasts {
    pub items: Vec<Toast>,
    next_id: u64,
}

impl Toasts {
    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }

    pub fn get(&self, id: u64) -> Option<&Toast> {
        self.items
            .iter()
            .find(|t| t.id == id && t.leaving.is_none())
    }

    pub fn get_mut(&mut self, id: u64) -> Option<&mut Toast> {
        self.items
            .iter_mut()
            .find(|t| t.id == id && t.leaving.is_none())
    }

    /// 새 알림. 같은 알림이 떠 있으면 횟수만 늘리고 그 토스트 번호를 돌려준다.
    pub fn push(&mut self, request: Request, now: i64) -> u64 {
        let key = request.repeat_key();
        // 사기 판정 카드는 따로 띄운다 (기존 `onScamAlert`는 합치지 않는다).
        if let Some(t) = self.items.iter_mut().find(|t| {
            request.scam.is_none() && t.leaving.is_none() && t.request.repeat_key() == key
        }) {
            t.count += 1;
            return t.id;
        }
        self.next_id += 1;
        let record = if request.already_recorded {
            Record::Duplicate
        } else {
            Record::Ready
        };
        self.items.push(Toast {
            id: self.next_id,
            expires_at: now + request.duration_ms(),
            request,
            count: 1,
            record,
            note: None,
            target: None,
            leaving: None,
        });
        if self.items.len() > MAX_TOASTS {
            let over = self.items.len() - MAX_TOASTS;
            self.items.drain(..over);
        }
        self.next_id
    }

    /// 닫기 시작한다. 이미 닫는 중이면 `false`.
    pub fn close(&mut self, id: u64, now: i64) -> bool {
        match self.get_mut(id) {
            Some(t) => {
                t.leaving = Some(now);
                true
            }
            None => false,
        }
    }

    /// 시간이 다 된 토스트를 닫기 시작하고 다 사라진 것은 지운다. 기록 중인 것은 5초 미룬다. 바뀌었는지 돌려준다.
    pub fn expire(&mut self, now: i64) -> bool {
        let before = self.items.len();
        let mut changed = false;
        for t in &mut self.items {
            if t.leaving.is_some() || t.expires_at > now {
                continue;
            }
            if t.record == Record::Saving {
                t.expires_at = now + RETRY_MS;
            } else {
                t.leaving = Some(now);
                changed = true;
            }
        }
        self.items
            .retain(|t| t.leaving.is_none_or(|at| now < at + LEAVE_MS));
        changed || before != self.items.len()
    }

    /// 다음에 닫힐 시각
    pub fn next_expiry(&self) -> Option<i64> {
        self.items
            .iter()
            .map(|t| t.leaving.map_or(t.expires_at, |at| at + LEAVE_MS))
            .min()
    }

    /// 기록할 프로필을 고른다. 기록 중이 아니면 "일지 기록"을 다시 누를 수 있게 한다
    /// (기존 `bindBossDiaryToast`의 `onChange: reset`).
    pub fn choose_target(&mut self, id: u64, profile: String) {
        let Some(t) = self.get_mut(id) else {
            return;
        };
        t.target = Some(profile);
        if t.record != Record::Saving {
            t.record = Record::Ready;
            t.note = None;
        }
    }

    /// 기록 시작. 누를 수 있는 보스 토스트일 때만 요청을 돌려준다.
    pub fn begin_record(&mut self, id: u64) -> Option<Request> {
        let t = self.get_mut(id)?;
        if !t.request.is_real_boss() || !t.record.enabled() {
            return None;
        }
        t.record = Record::Saving;
        t.note = None;
        Some(t.request.clone())
    }

    /// 기록 결과. `Ok(true)` 새로 기록, `Ok(false)` 이미 있음, `Err` 실패.
    /// 기록했거나 이미 있으면 잠시 뒤 닫히게 한다.
    pub fn finish_record(
        &mut self,
        id: u64,
        result: Result<bool, ()>,
        note: Option<String>,
        now: i64,
    ) {
        let Some(t) = self.get_mut(id) else {
            return;
        };
        match result {
            Ok(added) => {
                t.record = if added {
                    Record::Saved
                } else {
                    Record::Duplicate
                };
                t.note = note;
                t.expires_at = now
                    + if added {
                        SAVED_CLOSE_MS
                    } else {
                        DUPLICATE_CLOSE_MS
                    };
            }
            Err(()) => {
                t.record = Record::Failed;
                t.note = Some(FAILED_HINT.into());
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 프로필을 고르면 이미 기록됨·실패였어도 다시 누를 수 있다. 기록 중에는 그대로.
    #[test]
    fn choosing_target_resets_record() {
        let mut toasts = Toasts::default();
        let id = toasts.push(Request::boss("골론", "12:00", 0, true), 0);
        assert_eq!(toasts.get(id).unwrap().record, Record::Duplicate);
        toasts.choose_target(id, "b".into());
        let t = toasts.get(id).unwrap();
        assert_eq!((t.record, t.target.as_deref()), (Record::Ready, Some("b")));
        toasts.begin_record(id).unwrap();
        toasts.choose_target(id, "c".into());
        assert_eq!(toasts.get(id).unwrap().record, Record::Saving);
    }

    #[test]
    fn presentation_and_timing() {
        let spawn = Request::boss("골론", "12:00", 0, false);
        assert!(spawn.is_real_boss());
        assert_eq!(spawn.title(), ("[12:00] 골론".into(), None));
        assert_eq!(spawn.duration_ms(), 60_000);
        let before = Request::boss("아칸", "21:30", 5, false);
        assert_eq!(
            before.title(),
            ("[21:30] 아칸".into(), Some("5분 전".into()))
        );
        assert_eq!(before.duration_ms(), 30_000);
        // 사용자 지정 알림은 보스 이름이어도 문구 토스트
        let custom = Request::message("골론");
        assert!(!custom.is_real_boss());
        assert_eq!(custom.title(), ("골론".into(), None));
        assert_eq!(custom.duration_ms(), 5_000);
        assert_eq!(Request::google_login().duration_ms(), 30_000);
        assert_eq!(Request::missed_logs(2).duration_ms(), 30_000);
        assert!(
            Request::missed_logs(2)
                .notice
                .unwrap()
                .text()
                .contains("2일")
        );
        // 보스 들어 보기: 보스 토스트지만 시각이 없다
        let preview = Request::preview("혼란한 대지");
        assert!(preview.is_real_boss());
        assert_eq!(preview.title(), ("혼란한 대지".into(), None));
        assert_eq!(preview.duration_ms(), 60_000);
        assert!(!Request::preview(PREVIEW_LABEL).is_real_boss());
        // 일지 기록 내용
        assert_eq!(
            spawn.diary_entry("12:03:10"),
            ("12:00:00".into(), "[골론] 12:00 스폰 처치 완료".into())
        );
        assert_eq!(
            preview.diary_entry("09:05:07"),
            (
                "09:05:07".into(),
                "[혼란한 대지] 09:05 스폰 처치 완료".into()
            )
        );
    }

    #[test]
    fn scam_card_uses_first_reason_line_and_never_merges() {
        let r = Request::scam(true, "  교환 유도\n둘째 줄", "사칭");
        assert_eq!(r.label, SCAM_TITLE);
        assert_eq!(
            r.scam,
            Some(ScamCard {
                danger: true,
                reason: "교환 유도".into()
            })
        );
        assert_eq!(r.duration_ms(), 30_000);
        let r2 = Request::scam(false, "", "선입금 요구");
        assert_eq!(r2.label, SUSPICIOUS_TITLE);
        assert_eq!(r2.scam.as_ref().unwrap().reason, "선입금 요구");
        let mut list = Toasts::default();
        let a = list.push(r.clone(), 0);
        let b = list.push(r, 0);
        assert_ne!(a, b);
    }

    #[test]
    fn merges_expires_and_records() {
        let mut t = Toasts::default();
        let a = t.push(Request::message("물약"), 0);
        assert_eq!(t.push(Request::message("물약"), 1_000), a);
        assert_eq!(
            t.get(a).unwrap().repeat_text().as_deref(),
            Some("같은 알림 2회")
        );
        // 합쳐도 닫힐 시각은 처음 그대로
        assert_eq!(t.get(a).unwrap().expires_at, 5_000);
        let b = t.push(Request::boss("골론", "12:00", 5, false), 1_000);
        // 시점이 다르면 다른 알림
        let c = t.push(Request::boss("골론", "12:00", 0, true), 1_000);
        assert_ne!(b, c);
        assert_eq!(t.get(c).unwrap().record, Record::Duplicate);
        assert!(t.begin_record(c).is_none());
        assert!(t.begin_record(a).is_none());
        assert_eq!(t.next_expiry(), Some(5_000));
        assert!(t.expire(5_000));
        assert!(t.get(a).is_none());
        // 0.3초 동안 사라진 뒤 지운다. 그사이 같은 알림은 새로 띄운다
        assert_eq!((t.items.len(), t.items[0].left(5_000)), (3, 0.));
        assert!(t.items[0].left(5_150) > 0.5);
        assert!(!t.expire(5_299));
        assert!(t.expire(5_300));
        assert_eq!(t.items.len(), 2);

        // 기록 중이면 미루고, 끝나면 1초 뒤 닫힌다
        assert_eq!(t.begin_record(b).unwrap().label, "골론");
        assert!(t.begin_record(b).is_none());
        assert!(!t.expire(31_000));
        assert_eq!(t.get(b).unwrap().expires_at, 36_000);
        t.finish_record(
            b,
            Ok(true),
            Some("본캐 · 하이아칸에 기록되어 있습니다.".into()),
            32_000,
        );
        assert_eq!(t.get(b).unwrap().record.label(), SAVED_LABEL);
        assert_eq!(t.get(b).unwrap().expires_at, 33_000);
        // 실패하면 다시 누를 수 있다
        let d = t.push(Request::boss("아칸", "21:30", 0, false), 32_000);
        t.begin_record(d);
        t.finish_record(d, Err(()), None, 32_500);
        let failed = t.get(d).unwrap();
        assert_eq!(failed.record.label(), FAILED_LABEL);
        assert_eq!(failed.note.as_deref(), Some(FAILED_HINT));
        assert!(failed.record.enabled());
        t.begin_record(d);
        t.finish_record(d, Ok(false), None, 33_000);
        assert_eq!(t.get(d).unwrap().record.label(), DUPLICATE_LABEL);
        assert_eq!(t.get(d).unwrap().expires_at, 34_500);
        assert!(t.close(d, 33_000));
        assert!(!t.close(d, 33_000));

        // 너무 많으면 오래된 것부터 닫는다
        let mut many = Toasts::default();
        for i in 0..8 {
            many.push(Request::message(format!("알림 {i}")), 0);
        }
        assert_eq!(many.items.len(), MAX_TOASTS);
        assert_eq!(many.items[0].request.label, "알림 2");
    }
}
