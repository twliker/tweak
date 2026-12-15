//! 갤러리·거래 게시판의 알림 설정 대화상자 (기존 `monitor-preferences.ts`·`save-monitor-preferences`).
//!
//! 기능 계약
//! - 대화상자를 열 때 저장된 키워드(거래는 서버도)를 초안으로 복사한다. 더하기·빼기는 초안만 바꾼다.
//! - 저장하면 입력 칸에 남은 글자도 키워드로 더한 뒤, 연 뒤 더한 것과 뺀 것만 **지금 저장된 목록**에 적용한다
//!   (다른 곳에서 그사이 바꾼 키워드를 덮지 않는다). 바뀐 것이 없으면 저장하지 않고 닫는다.
//! - 서버를 바꿨는데 지금 저장된 서버가 연 때의 서버도, 고른 서버도 아니면 저장하지 않는다(`server-changed`).

use crate::word_alarm::add_keyword;

/// 다른 곳에서 서버를 바꿨을 때의 안내 (기존 문구)
pub const SERVER_CHANGED: &str =
    "다른 곳에서 서버를 변경했습니다. 창을 다시 열어 최신 설정을 확인해 주세요.";
/// 저장에 실패했을 때의 안내 (기존 문구)
pub const SAVE_FAILED: &str = "저장하지 못했습니다. 입력을 유지했습니다.";

/// 대화상자 초안
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrefsDraft {
    pub keywords: Vec<String>,
    baseline: Vec<String>,
    /// 거래 게시판만: 고른 서버
    pub server: Option<String>,
    baseline_server: Option<String>,
}

/// 저장할 변경
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PrefsChange {
    pub added: Vec<String>,
    pub removed: Vec<String>,
    /// (연 때 서버, 고른 서버)
    pub server: Option<(String, String)>,
}

impl PrefsChange {
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.server.is_none()
    }
}

impl PrefsDraft {
    pub fn new(keywords: Vec<String>, server: Option<String>) -> Self {
        Self {
            baseline: keywords.clone(),
            keywords,
            baseline_server: server.clone(),
            server,
        }
    }

    /// 키워드 하나를 더한다 (앞뒤 공백을 빼고, 같은 것은 한 번만).
    pub fn add(&mut self, text: &str) -> bool {
        add_keyword(&mut self.keywords, text)
    }

    pub fn remove(&mut self, index: usize) {
        if index < self.keywords.len() {
            self.keywords.remove(index);
        }
    }

    /// 연 뒤 바뀐 것
    pub fn change(&self) -> PrefsChange {
        PrefsChange {
            added: self
                .keywords
                .iter()
                .filter(|k| !self.baseline.contains(k))
                .cloned()
                .collect(),
            removed: self
                .baseline
                .iter()
                .filter(|k| !self.keywords.contains(k))
                .cloned()
                .collect(),
            server: match (&self.baseline_server, &self.server) {
                (Some(old), Some(new)) if old != new => Some((old.clone(), new.clone())),
                _ => None,
            },
        }
    }
}

/// 지금 저장된 키워드에 변경을 적용한다 (뺀 것을 지우고, 더한 것을 겹치지 않게 뒤에 붙인다).
pub fn merge_keywords(latest: &[String], change: &PrefsChange) -> Vec<String> {
    let mut out: Vec<String> = latest
        .iter()
        .filter(|k| !change.removed.contains(k))
        .cloned()
        .collect();
    for k in &change.added {
        if !out.contains(k) {
            out.push(k.clone());
        }
    }
    out
}

/// 서버를 바꿔도 되는가: 지금 저장된 서버가 연 때의 서버나 고른 서버여야 한다.
pub fn server_change_ok(current: &str, change: &(String, String)) -> bool {
    current == change.0 || current == change.1
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn draft_tracks_only_its_own_changes() {
        let mut d = PrefsDraft::new(v(&["a", "b"]), None);
        assert!(d.change().is_empty());
        assert!(d.add("  c "));
        assert!(!d.add("c"));
        d.remove(0);
        let c = d.change();
        assert_eq!(c.added, v(&["c"]));
        assert_eq!(c.removed, v(&["a"]));
        // 그사이 다른 곳에서 "x"를 더해도 지키고, 뺀 "a"만 지운다.
        assert_eq!(
            merge_keywords(&v(&["a", "b", "x"]), &c),
            v(&["b", "x", "c"])
        );
    }

    #[test]
    fn add_then_remove_is_no_change() {
        let mut d = PrefsDraft::new(v(&["a"]), Some("RyXp".into()));
        d.add("b");
        d.remove(1);
        assert!(d.change().is_empty());
    }

    #[test]
    fn server_change_needs_known_current_server() {
        let mut d = PrefsDraft::new(Vec::new(), Some("RyXp".into()));
        d.server = Some("Siwv".into());
        let c = d.change().server.unwrap();
        assert_eq!(c, ("RyXp".to_string(), "Siwv".to_string()));
        assert!(server_change_ok("RyXp", &c));
        assert!(server_change_ok("Siwv", &c));
        assert!(!server_change_ok("Other", &c));
    }
}
