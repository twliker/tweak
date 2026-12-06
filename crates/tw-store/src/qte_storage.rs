//! QTE 챌린지 개인 기록 (도구 저장소 `tw-overlay:qte-challenge:v1`, 기존 localStorage와 같은 글).
//!
//! 읽지 못하는 글은 기본값, 칸이 망가졌으면 그 칸만 기본값([`tw_core::tools::qte::Records::sanitize`]).

use serde_json::Value;
use tw_core::tools::qte::{RawField, Records};

pub use tw_core::tools::qte::STORAGE_KEY;

/// 저장 글 → 기록
pub fn load(text: Option<&str>) -> Records {
    let Some(text) = text else {
        return Records::default();
    };
    let Ok(v) = serde_json::from_str::<Value>(text) else {
        return Records::default();
    };
    // 객체가 아니면(배열·숫자 등) 모든 칸이 없는 것으로 본다
    let obj = v.as_object();
    Records::sanitize(|k| match obj.and_then(|o| o.get(k)) {
        Some(Value::Number(n)) => n.as_f64().map(RawField::Number).unwrap_or(RawField::Other),
        Some(Value::Bool(b)) => RawField::Bool(*b),
        _ => RawField::Other,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loads_and_repairs() {
        let r = load(Some(
            r#"{"bestScore":1234.9,"bestCombo":12,"bestStage":"x","totalAttempts":-3,"soundEnabled":false}"#,
        ));
        assert_eq!(r.best_score, 1234.0);
        assert_eq!(r.best_combo, 12.0);
        assert_eq!(r.best_stage, 0.0);
        assert_eq!(r.total_attempts, 0.0);
        assert!(!r.sound_enabled);
        assert_eq!(load(Some(&r.to_json())), r);
        assert_eq!(load(Some("{bad")), Records::default());
        assert_eq!(load(Some("[1,2]")), Records::default());
        assert_eq!(load(None), Records::default());
    }
}
