//! 가져오기 결과 요약 (화면에 보일 문장).
//!
//! 가져온 것(프로필 수·일지 기간·설정·사운드·화면 저장 값)과 가져오지 못한 것(사유와 할 일)을 나눠 보인다.

use crate::backup::BackupReport;
use crate::install::{ImportSummary, Installed};
use crate::renderer::{RendererFrom, RendererImport};
use crate::settings::{HotkeyNote, SettingsReport};

/// 결과 줄의 머리글 (마법사가 줄을 가려 볼 때도 쓴다)
pub const GOOGLE_LINE: &str = "Google Drive 연결";
pub const TOOL_LINE: &str = "도구 화면 저장 값";

/// 한 번의 가져오기 결과.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImportReport {
    pub installed: Installed,
    pub summary: ImportSummary,
    pub backup: BackupReport,
    pub settings: Option<SettingsReport>,
    pub renderer: Option<RendererImport>,
    pub hotkey_notes: Vec<HotkeyNote>,
}

impl ImportReport {
    /// 가져온 것.
    pub fn imported_lines(&self) -> Vec<String> {
        if self.installed == Installed::Unchanged {
            return vec!["이미 가져온 데이터와 같아 바꾸지 않았습니다.".into()];
        }
        let s = &self.summary;
        let mut out = vec![format!("프로필 {}개", s.profiles.len())];
        match (&s.diary_first, &s.diary_last) {
            (Some(first), Some(last)) => out.push(format!(
                "모험 일지 {}일 ({first} ~ {last}), 활동 기록 {}건",
                s.diary_days, s.activities
            )),
            _ => out.push("모험 일지 없음".into()),
        }
        if s.pending_sessions > 0 {
            out.push(format!(
                "아직 배정하지 않은 플레이 기록 {}개 (프로필 화면에서 배정)",
                s.pending_sessions
            ));
        }
        if let Some(st) = &self.settings {
            out.push(format!("설정 파일 {}개", st.preserved.len()));
            if st.sounds + st.fonts > 0 {
                out.push(format!(
                    "사용자 사운드 {}개, 폰트 {}개",
                    st.sounds, st.fonts
                ));
            }
        }
        if let Some(r) = &self.renderer {
            let from = match &r.from {
                RendererFrom::Migration { .. } => "TW-Overlay 3.4.3이 내보낸 파일",
                RendererFrom::BackupZip(_) => "고른 백업 파일",
            };
            out.push(format!("도구 화면 저장 값 {}개 ({from})", r.keys));
        }
        out.push(format!("원본 백업: {}", self.backup.path.display()));
        out
    }

    /// 가져오지 못한 것과 할 일.
    pub fn not_imported_lines(&self) -> Vec<String> {
        let mut out = vec![format!("{GOOGLE_LINE}: TWeak에서 다시 로그인해 주세요.")];
        if self.installed == Installed::Unchanged {
            return out;
        }
        if self.renderer.is_none() {
            out.push(
                format!("{TOOL_LINE}(계산기 설정 등): TW-Overlay 3.4.3을 한 번 실행한 뒤 다시 가져오거나, 기존 앱의 백업 파일을 골라 주세요."),
            );
        }
        if let Some(st) = &self.settings {
            for (name, reason) in &st.unreadable {
                out.push(format!("설정 파일 {name}: {reason}"));
            }
        }
        for n in &self.hotkey_notes {
            out.push(format!(
                "단축키 \"{}\"({}): {}",
                n.action.label(),
                n.legacy,
                n.reason
            ));
        }
        if !self.backup.unreadable.is_empty() {
            out.push(format!(
                "원본 백업에 담지 못한 파일 {}개 (다른 프로그램이 사용 중)",
                self.backup.unreadable.len()
            ));
        }
        out
    }
}
