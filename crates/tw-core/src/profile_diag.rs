//! 프로필 기록 진단 줄 `[PROFILE_DIAG]` (기존 `profileDiagnostics.ts`). 배포판 `debug.log`에도 남는다.
//!
//! 계약:
//! - 선택은 됐는데 일지·HUD가 오류 없이 멈추는 경우(대기로 빠짐, 로그 읽기 보류, 처리 구간으로 거름)를
//!   `debug.log`만으로 가려내려고 남긴다. 같은 key의 상태가 바뀔 때만 남긴다.
//! - key마다 최소 간격(기본 60초) 안의 변화는 세어 두고, 간격이 지난 뒤 그때 상태가 마지막으로 남긴 상태와 다르면
//!   그 상태를 남긴다 (멈춘 상태가 간격에 막혀 영영 안 남는 일이 없게). 간격 0이면 바로 남긴다.
//! - 드문 사건(선택 대기·선택 실패)은 상태와 무관하게 남긴다.

use std::collections::HashMap;
use std::sync::Mutex;

pub const DEFAULT_INTERVAL_MS: i64 = 60_000;

/// 진단용 짧은 id (앞 8글자, 없으면 `-`)
pub fn short_id(id: Option<&str>) -> String {
    match id {
        Some(id) if !id.is_empty() => id.chars().take(8).collect(),
        _ => "-".into(),
    }
}

#[derive(Debug, Clone)]
struct Entry {
    logged: String,
    logged_at: i64,
    current: String,
    detail: Option<String>,
    suppressed: u32,
    /// 미뤄 둔 확인 시각
    due: Option<i64>,
}

/// key별 상태 기억
#[derive(Debug, Default)]
pub struct Diag {
    entries: HashMap<String, Entry>,
}

fn line(key: &str, e: &Entry) -> String {
    let mut s = format!("[PROFILE_DIAG] {key}={}", e.current);
    if let Some(d) = e.detail.as_deref().filter(|d| !d.is_empty()) {
        s.push(' ');
        s.push_str(d);
    }
    if e.suppressed > 0 {
        s.push_str(&format!(" (그 사이 {}회 변화)", e.suppressed));
    }
    s
}

impl Diag {
    fn write(key: &str, e: &mut Entry, now: i64) -> String {
        let out = line(key, e);
        e.logged = e.current.clone();
        e.logged_at = now;
        e.suppressed = 0;
        out
    }

    /// key의 상태가 바뀌었으면 남길 줄
    pub fn transition(
        &mut self,
        key: &str,
        state: &str,
        detail: Option<String>,
        interval_ms: i64,
        now: i64,
    ) -> Option<String> {
        let Some(e) = self.entries.get_mut(key) else {
            let mut e = Entry {
                logged: state.into(),
                logged_at: now,
                current: state.into(),
                detail,
                suppressed: 0,
                due: None,
            };
            let out = Self::write(key, &mut e, now);
            self.entries.insert(key.into(), e);
            return Some(out);
        };
        if e.current == state {
            return None;
        }
        e.current = state.into();
        e.detail = detail;
        if now - e.logged_at >= interval_ms && e.due.is_none() {
            return Some(Self::write(key, e, now));
        }
        e.suppressed += 1;
        if e.due.is_none() {
            e.due = Some((e.logged_at + interval_ms).max(now));
        }
        None
    }

    /// 미뤄 둔 확인 시각이 지난 key들의 줄
    pub fn due(&mut self, now: i64) -> Vec<String> {
        let mut keys: Vec<&String> = self
            .entries
            .iter()
            .filter(|(_, e)| e.due.is_some_and(|d| d <= now))
            .map(|(k, _)| k)
            .collect();
        keys.sort();
        let keys: Vec<String> = keys.into_iter().cloned().collect();
        let mut out = Vec::new();
        for key in keys {
            let e = self.entries.get_mut(&key).expect("key");
            e.due = None;
            if e.current != e.logged {
                out.push(Self::write(&key, e, now));
            } else {
                e.suppressed = 0;
            }
        }
        out
    }
}

static GLOBAL: Mutex<Option<Diag>> = Mutex::new(None);

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

fn with(f: impl FnOnce(&mut Diag, i64) -> Vec<String>) {
    let lines = {
        let Ok(mut g) = GLOBAL.lock() else {
            return;
        };
        let now = now_ms();
        let d = g.get_or_insert_with(Diag::default);
        let mut lines = d.due(now);
        lines.extend(f(d, now));
        lines
    };
    for l in lines {
        eprintln!("{l}");
    }
}

/// 상태가 바뀌면 남긴다 (기존 `diagTransition`, 간격 기본 60초)
pub fn transition(key: &str, state: &str, detail: Option<String>) {
    transition_every(key, state, detail, DEFAULT_INTERVAL_MS);
}

/// 간격을 정해 남긴다 (0이면 바뀔 때마다)
pub fn transition_every(key: &str, state: &str, detail: Option<String>, interval_ms: i64) {
    with(|d, now| {
        d.transition(key, state, detail, interval_ms, now)
            .into_iter()
            .collect()
    });
}

/// 드문 사건을 남긴다 (기존 `diagEvent`)
pub fn event(key: &str, detail: &str) {
    with(|_, _| vec![format!("[PROFILE_DIAG] {key} {detail}")]);
}

/// 미뤄 둔 상태를 남긴다. 앱이 주기적으로 부른다.
pub fn flush() {
    with(|_, _| Vec::new());
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn logs_changes_and_holds_quick_flips() {
        let mut d = Diag::default();
        assert_eq!(
            d.transition("log-tail", "watching", Some("a.log".into()), 60_000, 0),
            Some("[PROFILE_DIAG] log-tail=watching a.log".into())
        );
        assert_eq!(d.transition("log-tail", "watching", None, 60_000, 10), None);
        // 간격 안의 변화는 세어 두고
        assert_eq!(
            d.transition("log-tail", "reconnecting", None, 60_000, 1_000),
            None
        );
        assert_eq!(
            d.transition("log-tail", "watching", None, 60_000, 2_000),
            None
        );
        assert_eq!(
            d.transition("log-tail", "reconnecting", None, 60_000, 3_000),
            None
        );
        assert!(d.due(59_999).is_empty());
        // 간격이 지나면 그때 상태를 남긴다
        assert_eq!(
            d.due(60_000),
            vec!["[PROFILE_DIAG] log-tail=reconnecting (그 사이 3회 변화)".to_string()]
        );
        // 되돌아왔으면 남기지 않는다
        assert_eq!(
            d.transition("log-tail", "watching", None, 60_000, 61_000),
            None
        );
        assert_eq!(
            d.transition("log-tail", "reconnecting", None, 60_000, 62_000),
            None
        );
        assert!(d.due(120_000).is_empty());
        // 간격 0은 바로
        assert!(d.transition("xp-session", "active", None, 0, 0).is_some());
        assert_eq!(
            d.transition("xp-session", "stopped", None, 0, 1),
            Some("[PROFILE_DIAG] xp-session=stopped".into())
        );
    }

    #[test]
    fn short_ids() {
        assert_eq!(short_id(Some("1234567890")), "12345678");
        assert_eq!(short_id(None), "-");
        assert_eq!(short_id(Some("")), "-");
    }
}
