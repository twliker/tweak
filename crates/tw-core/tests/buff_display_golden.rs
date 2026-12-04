//! 골든 테스트: 버프 타이머 표시 함수. 기존 화면·모듈 파일의 원문을 그대로 실행한 결과
//! (`fixtures/buff_display_golden.json`, `tools/golden/gen-buff-display-golden.js`)와 비교한다.

use serde_json::Value;
use tw_core::buff_display::*;
use tw_core::trackers::buff_timer::BuffPhase;

#[test]
fn buff_texts_match_typescript() {
    let g: Value = serde_json::from_str(include_str!("fixtures/buff_display_golden.json")).unwrap();
    for t in g["times"].as_array().unwrap() {
        let ms = t[0].as_i64().unwrap();
        assert_eq!(badge_time(ms), t[1].as_str().unwrap(), "뱃지 {ms}");
        assert_eq!(list_time(ms), t[2].as_str().unwrap(), "목록 {ms}");
    }
    for c in g["cats"].as_array().unwrap() {
        let id = c[0].as_str().unwrap();
        assert_eq!(
            BuffCategory::of(id).label(),
            c[1].as_str().unwrap(),
            "분류 {id}"
        );
    }
    for w in g["warns"].as_array().unwrap() {
        let sec = w[0].as_i64().unwrap();
        let phase = if sec <= 5 {
            BuffPhase::Warn2
        } else {
            BuffPhase::Warn1
        };
        assert_eq!(phase.key(), w[1].as_str().unwrap(), "단계 {sec}");
        assert_eq!(
            warning_text("경험의 심장", sec, phase),
            w[2].as_str().unwrap(),
            "문구 {sec}"
        );
    }
}
