//! 실행 창·숙제 창에 보일 동기화 표시 (기존 `cloudSyncPresentation.ts`).

use tw_sync::coordinator::{Connection, Details};

/// 동기화 상태
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Status {
    /// 읽지 못했으면 `None`
    pub details: Option<Details>,
    pub linked: bool,
    pub email: String,
    /// 동기화를 쓰고 있었는데 로그인이 끊겼다
    pub reauth: bool,
    pub auto: bool,
    pub syncing: bool,
    pub uploading: bool,
    pub error: Option<String>,
    pub retries: u32,
    /// 이름이 있는 이 PC의 프로필 수 (첫 연결 선택에서)
    pub local_profiles: usize,
}

impl Status {
    pub fn connection(&self) -> Connection {
        self.details.as_ref().map_or_else(
            || {
                if self.linked {
                    Connection::Checking
                } else {
                    Connection::Disconnected
                }
            },
            |d| d.connection,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Normal,
    Checking,
    Uploading,
    Error,
}

impl Tone {
    pub fn color(self) -> u32 {
        match self {
            Tone::Normal => 0x34d399,
            Tone::Checking => 0xfbbf24,
            Tone::Uploading => 0x60a5fa,
            Tone::Error => 0xfb7185,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Presentation {
    pub tone: Tone,
    /// Lucide 아이콘 이름. `None`이면 초록 점만 보인다.
    pub icon: Option<&'static str>,
    pub label: String,
}

/// 보일 표시. 연결하지 않았으면 `None`.
pub fn presentation(s: &Status, checklist: bool) -> Option<Presentation> {
    let show = |tone, icon, label: &str| {
        Some(Presentation {
            tone,
            icon,
            label: label.into(),
        })
    };
    if s.reauth {
        return show(
            Tone::Error,
            Some("circle-alert"),
            "Google 인증 만료 · 다시 로그인 필요",
        );
    }
    if !s.linked {
        return None;
    }
    let details = s.details.as_ref();
    if s.connection() == Connection::Choice {
        return show(
            Tone::Error,
            Some("circle-alert"),
            "Google 첫 연결 · 데이터 선택 필요",
        );
    }
    if details.is_some_and(|d| !d.reviews.is_empty()) {
        return show(
            Tone::Error,
            Some("circle-alert"),
            "Google 동기화 · 확인할 변경 있음",
        );
    }
    if s.connection() == Connection::Disconnected {
        return show(Tone::Normal, None, "Google 동기화 꺼짐 · 이 PC에 저장 중");
    }
    if s.syncing {
        return if s.uploading {
            show(Tone::Uploading, Some("cloud-upload"), "클라우드에 저장 중")
        } else {
            show(Tone::Checking, Some("refresh-cw"), "클라우드 변경 확인 중")
        };
    }
    if s.error.is_some() || s.retries > 0 {
        return show(
            Tone::Error,
            Some("circle-alert"),
            if checklist {
                "숙제 체크리스트 동기화 오류 · 설정에서 확인"
            } else {
                "클라우드 동기화 오류 · 설정에서 확인"
            },
        );
    }
    if details.is_some_and(|d| d.remote_deferred.is_some()) {
        return show(
            Tone::Checking,
            Some("cloud-download"),
            "편집 중 · 동기화 반영은 편집 후 진행",
        );
    }
    if details.is_some_and(|d| d.pending > 0) {
        return show(
            Tone::Checking,
            Some("cloud-upload"),
            "이 PC 저장 완료 · Google 전송 대기",
        );
    }
    show(
        Tone::Normal,
        None,
        if s.auto {
            "Google Drive 자동 동기화 정상"
        } else {
            "Google Drive 연결됨 · 자동 동기화 꺼짐"
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_the_priority() {
        let ready = Details {
            connection: Connection::Ready,
            ..Default::default()
        };
        let mut s = Status {
            auto: true,
            ..Default::default()
        };
        let label = |s: &Status| presentation(s, false).map(|p| (p.tone, p.label));
        assert_eq!(label(&s), None);
        s.linked = true;
        s.details = Some(ready.clone());
        assert_eq!(
            label(&s),
            Some((Tone::Normal, "Google Drive 자동 동기화 정상".into()))
        );
        s.details = Some(Details {
            pending: 2,
            ..ready.clone()
        });
        assert_eq!(label(&s).unwrap().0, Tone::Checking);
        s.error = Some("x".into());
        assert!(
            presentation(&s, true)
                .unwrap()
                .label
                .starts_with("숙제 체크리스트")
        );
        s.syncing = true;
        s.uploading = true;
        assert_eq!(label(&s).unwrap().1, "클라우드에 저장 중");
        s.details = Some(Details {
            connection: Connection::Choice,
            ..ready
        });
        assert_eq!(label(&s).unwrap().0, Tone::Error);
        s.linked = false;
        s.reauth = true;
        assert!(label(&s).unwrap().1.contains("다시 로그인"));
    }
}
