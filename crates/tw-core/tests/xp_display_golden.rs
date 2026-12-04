//! 골든 테스트: 경험치 화면 표시 함수. 기존 화면 파일의 함수 원문을 그대로 실행한 결과
//! (`fixtures/xp_display_golden.json`, `tools/golden/gen-xp-display-golden.js`)와 비교한다.

use serde_json::Value;
use tw_core::trackers::efficiency::{EfficiencyState, EfficiencyStatus, EfficiencyWarning};
use tw_core::trackers::xp_session::PauseReason;
use tw_core::xp_display::*;

#[test]
fn formatters_match_typescript() {
    let g: Value = serde_json::from_str(include_str!("fixtures/xp_display_golden.json")).unwrap();
    for s in g["steps"].as_array().unwrap() {
        let n = s["n"].as_f64().unwrap();
        assert_eq!(compact_xp(n), s["widget"].as_str().unwrap(), "위젯 {n}");
        assert_eq!(unit_xp_text(n), s["detail"].as_str().unwrap(), "상세 {n}");
        assert_eq!(
            js_locale_number(n),
            s["locale"].as_str().unwrap(),
            "쉼표 {n}"
        );
        if let Some(f) = s["fixed2"].as_str() {
            assert_eq!(js_to_fixed(n, 2), f, "toFixed {n}");
        }
        if let Some(t) = s["tick"].as_str() {
            assert_eq!(chart_tick(n), t, "눈금 {n}");
        }
    }
    for c in g["elapsed"].as_array().unwrap() {
        assert_eq!(elapsed_text(c[0].as_i64().unwrap()), c[1].as_str().unwrap());
    }
}

#[test]
fn labels_and_essence() {
    use EfficiencyStatus::*;
    assert_eq!(
        widget_activity_label(true, None, Some(Warming)),
        "측정 중 · 사냥 기준 준비"
    );
    assert_eq!(
        widget_activity_label(false, Some(PauseReason::Idle), None),
        "자동 휴식 · 획득 시 재개"
    );
    assert_eq!(
        widget_activity_label(false, Some(PauseReason::Manual), None),
        "수동 정지"
    );
    assert_eq!(
        detail_activity_label(false, Some(PauseReason::Manual)),
        "측정 대기"
    );
    assert_eq!(
        session_button_label(false, Some(PauseReason::Idle)),
        "자동 재개 끄기"
    );
    assert_eq!(essence_per_hour(1_250_000_000), "7.50개");
    assert_eq!(essence_eta(9_000_000_000, 300_000_000), "4분 남음");
    assert_eq!(essence_eta(10_000_000_000, 1), "교환 확인 필요");
    assert_eq!(essence_eta(0, 0), "--분 남음");
    assert_eq!(essence_progress(2_500_000_000), 25.0);
    assert_eq!(xp_per_kill(1001, 10), 100);
    assert_eq!(xp_per_kill(5, 0), 0);
    let low = EfficiencyState {
        status: Low,
        average: 2_500_000,
        sample_count: 40,
        warmup_seconds: 0,
        warning: Some(EfficiencyWarning {
            at: 0,
            average: 2_500_000,
            current: 1_234_567.5,
            drop_percent: 51,
        }),
    };
    assert_eq!(
        efficiency_comparison(&low),
        "최근 평균 2,500,000 / 현재 1,234,567.5 · 51% 감소"
    );
    let warming = EfficiencyState {
        status: Warming,
        sample_count: 12,
        warmup_seconds: 41,
        ..low
    };
    assert_eq!(
        efficiency_comparison(&warming),
        "최소 1분·30회 필요 · 현재 12회 · 준비 시간 41초 남음"
    );
    assert_eq!(efficiency_status_label(Ready), "획득량 확인 중");
    assert_eq!(
        efficiency_alert_comparison(2_000_000, 900_000.0, 55),
        "평균 2,000,000 → 현재 900,000 (55% 감소)"
    );
    let chart = chart_values(&[5, 6]);
    assert_eq!((chart.len(), chart[27], chart[29]), (30, 0, 6));
    assert_eq!(chart_values(&(0..40).collect::<Vec<i64>>())[0], 10);
}
