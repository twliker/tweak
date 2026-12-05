//! 오늘 요약 HUD 골든: 기존 `buildTodaySummary`와 today-summary.js 그리기 결과(tools/golden/gen-today-summary-golden.js)와 같은지.

use serde_json::Value;
use tw_core::loot_record::group_thousands;
use tw_core::today_display::{
    Row, compact_text, date_label, detected_count, elso_text, format_seed, homework_progress,
    homework_rows, homework_title, loot_rows,
};
use tw_store::checklist::DetectedSummary;
use tw_store::diary::ActivityLog;
use tw_store::today_summary::build_today_summary;

fn golden() -> Value {
    serde_json::from_str(include_str!("fixtures/today_summary_golden.json")).unwrap()
}

fn activity(v: &Value) -> ActivityLog {
    ActivityLog {
        id: 0,
        date: String::new(),
        kind: v["type"].as_str().unwrap().into(),
        content: v["content"].as_str().unwrap().into(),
        time: String::new(),
        amount: v["amount"].as_i64().unwrap(),
        source: String::new(),
        profile_id: None,
        record_uuid: None,
        record_device_id: None,
        record_session_id: None,
        source_file_id: None,
        source_offset: None,
        legacy_review: v["legacy_review"].as_i64() == Some(1),
        legacy_gold_review: v["legacy_gold_review"].as_i64() == Some(1),
    }
}

fn rows_json(rows: &[Row]) -> Vec<Vec<String>> {
    rows.iter()
        .map(|r| match r {
            Row::Pair(a, b) => vec![a.clone(), b.clone()],
            Row::Note(n) => vec![n.clone()],
        })
        .collect()
}

fn strings(v: &Value) -> Vec<Vec<String>> {
    v.as_array()
        .unwrap()
        .iter()
        .map(|r| {
            r.as_array()
                .unwrap()
                .iter()
                .map(|s| s.as_str().unwrap().to_string())
                .collect()
        })
        .collect()
}

#[test]
fn summary_and_screen_match_legacy() {
    let g = golden();
    let mut checked = 0;
    for (i, case) in g["cases"].as_array().unwrap().iter().enumerate() {
        let input = &case["input"];
        let logs: Vec<ActivityLog> = input["activityLogs"]
            .as_array()
            .unwrap()
            .iter()
            .map(activity)
            .collect();
        let items = input["items"].as_array().unwrap().clone();
        let detected = input["detected"].as_object().map(|d| DetectedSummary {
            name: d["name"].as_str().unwrap().into(),
            current_count: d["currentCount"].as_f64().unwrap(),
            max_count: d["maxCount"].as_f64().unwrap(),
        });
        let s = build_today_summary(
            &logs,
            &items,
            (
                input["characterId"].as_str().unwrap(),
                input["characterName"].as_str().unwrap(),
            ),
            input["date"].as_str().unwrap(),
            detected,
        );
        let want = &case["summary"];
        assert_eq!(
            s.total_seed,
            want["totalSeed"].as_i64().unwrap(),
            "{i} seed"
        );
        assert_eq!(
            s.total_elso,
            want["totalElso"].as_i64().unwrap(),
            "{i} elso"
        );
        assert_eq!(
            s.total_essence,
            want["totalEssence"].as_i64().unwrap(),
            "{i} essence"
        );
        assert_eq!(
            s.boss_kills,
            want["bossKills"].as_i64().unwrap(),
            "{i} boss"
        );
        assert_eq!(
            s.total_loot_count,
            want["totalLootCount"].as_i64().unwrap(),
            "{i} loot"
        );
        let loot: Vec<(String, i64)> = want["lootItems"]
            .as_array()
            .unwrap()
            .iter()
            .map(|l| {
                (
                    l["name"].as_str().unwrap().into(),
                    l["count"].as_i64().unwrap(),
                )
            })
            .collect();
        let got: Vec<(String, i64)> = s
            .loot_items
            .iter()
            .map(|l| (l.name.clone(), l.count))
            .collect();
        assert_eq!(got, loot, "{i} loot items");
        let hw = &want["homework"];
        assert_eq!(
            s.homework.completed_count as u64,
            hw["completedCount"].as_u64().unwrap(),
            "{i}"
        );
        assert_eq!(
            s.homework.total_count as u64,
            hw["totalCount"].as_u64().unwrap(),
            "{i}"
        );
        let remaining: Vec<(String, f64, f64)> = hw["remainingItems"]
            .as_array()
            .unwrap()
            .iter()
            .map(|r| {
                (
                    r["name"].as_str().unwrap().into(),
                    r["currentCount"].as_f64().unwrap(),
                    r["maxCount"].as_f64().unwrap(),
                )
            })
            .collect();
        let got: Vec<(String, f64, f64)> = s
            .homework
            .remaining_items
            .iter()
            .map(|r| (r.name.clone(), r.current_count, r.max_count))
            .collect();
        assert_eq!(got, remaining, "{i} homework");

        // 화면 글자
        let screen = &case["screen"];
        let text = |k: &str| screen[k].as_str().unwrap().to_string();
        assert_eq!(date_label(&s.date), text("date"), "{i}");
        assert_eq!(format_seed(s.total_seed as f64), text("seed"), "{i}");
        assert_eq!(elso_text(s.total_elso), text("elso"), "{i}");
        assert_eq!(
            format!("{}종", s.loot_items.len()),
            text("lootTotal"),
            "{i}"
        );
        assert_eq!(
            format!("{}개", group_thousands(s.total_loot_count)),
            text("lootMeta"),
            "{i}"
        );
        assert_eq!(
            format!("{}회", group_thousands(s.boss_kills)),
            text("bosses"),
            "{i}"
        );
        assert_eq!(
            compact_text(
                s.total_seed,
                s.total_elso,
                s.total_essence,
                s.homework.remaining_count
            ),
            text("compact"),
            "{i}"
        );
        assert_eq!(
            rows_json(&loot_rows(&got_loot(&s))),
            strings(&screen["loot"]),
            "{i} loot rows"
        );
        assert_eq!(
            homework_title(&s.homework.character_name),
            text("homeworkTitle")
        );
        assert_eq!(
            homework_progress(
                s.homework.completed_count,
                s.homework.total_count,
                s.homework.remaining_count
            ),
            text("homeworkProgress")
        );
        assert_eq!(
            rows_json(&homework_rows(
                s.homework.total_count,
                s.homework.remaining_count,
                &got
            )),
            strings(&screen["homework"]),
            "{i} homework rows"
        );
        assert_eq!(
            s.detected_homework.is_none(),
            screen["detectedHidden"].as_bool().unwrap()
        );
        if let Some(d) = &s.detected_homework {
            assert_eq!(d.name, text("detectedName"));
            assert_eq!(
                detected_count(d.current_count, d.max_count),
                text("detectedCount")
            );
        }
        checked += 1;
    }
    assert_eq!(checked, 300);
}

fn got_loot(s: &tw_store::today_summary::TodaySummary) -> Vec<(String, i64)> {
    s.loot_items
        .iter()
        .map(|l| (l.name.clone(), l.count))
        .collect()
}

#[test]
fn seed_format_matches_legacy() {
    for pair in golden()["formatSeed"].as_array().unwrap() {
        let v = match &pair[0] {
            Value::String(s) if s == "NaN" => f64::NAN,
            Value::String(_) => f64::INFINITY,
            n => n.as_f64().unwrap(),
        };
        assert_eq!(format_seed(v), pair[1].as_str().unwrap(), "{v}");
    }
}
