//! 골든 테스트: 숙제 체크리스트. 기존 TS `contentsChecker.ts`를 프로필 모드로 돌린 결과(`fixtures/checklist_golden.json`,
//! `tools/golden/gen-checklist-golden.js`)와 반환값, 모험일지 호출 순서·인자, 최근 감지 표시, 매 단계 상태 JSON 본문의
//! SHA-256(키 순서까지 같아야 한다)을 비교한다. 시작은 구버전 설정을 배포 기본 목록(`assets/data/contents.json`)과 병합한다.

use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tw_core::local_time::FixedOffset;
use tw_store::checklist::{
    Character, Checklist, ChecklistClock, ChecklistDiary, ChecklistEnv, ChecklistError,
    ChecklistState, Completion, DiaryHomeworkStats, EditValues, LateProgress, load_default_items,
    merge_with_defaults,
};
use tw_store::js_stringify;

struct Clock {
    wall: f64,
    offset: f64,
}
impl ChecklistClock for Clock {
    fn now(&self) -> f64 {
        self.wall + self.offset
    }
    fn to_corrected(&self, local: f64) -> f64 {
        if local.is_finite() {
            local + self.offset
        } else {
            local
        }
    }
    fn wall(&self) -> f64 {
        self.wall
    }
}

#[derive(Default)]
struct Recorder {
    calls: Vec<Value>,
}

fn completion(c: &Completion) -> Value {
    json!({"itemId": c.item_id, "completedAt": c.completed_at, "cycleStart": c.cycle_start})
}

impl ChecklistDiary for Recorder {
    fn snapshot_homework_cycle_base(
        &mut self,
        item_id: &str,
        cycle_start: f64,
        count: f64,
    ) -> bool {
        self.calls.push(json!([
            "snapshotHomeworkCycleBase",
            item_id,
            cycle_start,
            count
        ]));
        true
    }
    fn record_homework_completion(
        &mut self,
        date: &str,
        c: &Completion,
        name: &str,
        category: &str,
        kind: &str,
    ) -> bool {
        self.calls.push(json!([
            "recordHomeworkCompletion",
            date,
            completion(c),
            name,
            category,
            kind
        ]));
        true
    }
    fn cancel_homework_completion(&mut self, c: &Completion, cancelled_at: f64) -> bool {
        self.calls.push(json!([
            "cancelHomeworkCompletion",
            completion(c),
            cancelled_at
        ]));
        true
    }
    fn remove_homework_log(&mut self, date: &str, content_id: &str) -> bool {
        self.calls
            .push(json!(["removeHomeworkLog", date, content_id]));
        true
    }
    fn update_homework_stats(&mut self, date: &str, s: &DiaryHomeworkStats) -> bool {
        self.calls.push(json!([
            "updateHomeworkStats",
            date,
            s.daily_done,
            s.daily_total,
            s.weekly_done,
            s.weekly_total
        ]));
        true
    }
    fn is_homework_replay_excluded(
        &mut self,
        profile_id: &str,
        item_id: &str,
        timestamp: f64,
    ) -> bool {
        self.calls.push(json!([
            "isHomeworkReplayExcluded",
            profile_id,
            item_id,
            timestamp
        ]));
        item_id.ends_with("-x") || timestamp % 7.0 == 0.0
    }
    fn record_late_homework_progress(&mut self, i: &LateProgress) -> Result<bool, String> {
        self.calls.push(json!(["recordLateHomeworkProgress", {
            "itemId": i.item_id, "sourceKey": i.source_key, "count": i.count, "isIncrement": i.is_increment, "occurredAt": i.occurred_at,
            "cycleStart": i.cycle_start, "cycleEnd": i.cycle_end, "maxCount": i.max_count, "name": i.name, "category": i.category, "type": i.kind,
        }]));
        Ok(i.count >= i.max_count || i.source_key.ends_with('9'))
    }
}

fn normalize(v: &Value) -> Value {
    match v {
        Value::Number(n) => json!(n.as_f64().unwrap()),
        Value::Object(m) => {
            Value::Object(m.iter().map(|(k, v)| (k.clone(), normalize(v))).collect())
        }
        Value::Array(a) => Value::Array(a.iter().map(normalize).collect()),
        other => other.clone(),
    }
}

fn state_json(c: &Checklist) -> Value {
    let s = &c.state;
    json!({
        "contentsCheckerItems": c.items_json(),
        "characterPresets": s.presets.iter().map(|p| json!({"id": p.id, "name": p.name})).collect::<Vec<_>>(),
        "selectedCharacterId": s.selected,
        "pendingHomeworks": c.pending_json(),
        "lastContentsResetCheck": s.last_reset_check,
        "contentsAutoAssignSingleCandidate": s.auto_assign_single,
    })
}

fn edit_values(v: &Value) -> EditValues {
    EditValues {
        name: v[0].as_str().unwrap().into(),
        category: v[1].as_str().unwrap().into(),
        rule: v[2].clone(),
        max_count: v[3].as_f64().unwrap(),
    }
}

fn opt_f(v: &Value) -> Option<f64> {
    v.as_f64()
}

/// TWeak에서 더한 기본 숙제 ID
const TWEAK_ONLY: [&str; 2] = ["daily-joy-afterimage", "weekly-emotion-isolation"];

/// 게임 표기로 바로잡은 이름을 기존 앱 이름으로 되돌린다.
fn legacy_name(mut d: Value) -> Value {
    let name = d["name"].as_str().unwrap();
    let name = name
        .replace("어밴던로드", "어벤던로드")
        .replace("시오칸하임", "시오칸 하임");
    d["name"] = name.into();
    d
}

#[test]
fn checklist_matches_typescript() {
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/checklist_golden.json")).expect("golden JSON");
    let defaults = load_default_items(std::path::Path::new(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../assets/data"
    )))
    .unwrap()
    .into_iter()
    // 기존 앱에 없고 TWeak에서 더한 항목은 기존 결과와 비교할 수 없어 뺀다.
    .filter(|d| !TWEAK_ONLY.contains(&d["id"].as_str().unwrap_or("")))
    .map(legacy_name)
    .collect::<Vec<_>>();
    let legacy = &golden["legacy"];
    let mut checklist = Checklist::new(ChecklistState {
        items: legacy["contentsCheckerItems"].as_array().unwrap().clone(),
        presets: legacy["characterPresets"]
            .as_array()
            .unwrap()
            .iter()
            .map(|p| Character {
                id: p["id"].as_str().unwrap().into(),
                name: p["name"].as_str().unwrap().into(),
            })
            .collect(),
        selected: legacy["selectedCharacterId"].as_str().map(String::from),
        pending: legacy["pendingHomeworks"]
            .as_array()
            .cloned()
            .unwrap_or_default(),
        last_reset_check: None,
        auto_assign_single: legacy["contentsAutoAssignSingleCandidate"].as_bool(),
    });
    let local = FixedOffset::KST;
    let steps = golden["steps"].as_array().unwrap();
    for (n, step) in steps.iter().enumerate() {
        let clock = Clock {
            wall: step["now"].as_f64().unwrap(),
            offset: step["offset"].as_f64().unwrap(),
        };
        let mut diary = Recorder::default();
        let new_id_value = step["newId"].as_str().map(String::from);
        let mut new_id = |_: &str| new_id_value.clone().expect("새 ID");
        let mut env = ChecklistEnv {
            clock: &clock,
            local: &local,
            diary: &mut diary,
            profile_id: Some("p1".into()),
            new_id: &mut new_id,
        };
        let a = step["op"]["args"].as_array().unwrap();
        let s = |i: usize| a.get(i).and_then(Value::as_str);
        let f = |i: usize| a.get(i).and_then(Value::as_f64);
        let fun = step["op"]["fn"].as_str().unwrap();
        let unit = |r: tw_store::checklist::Result<()>| r.map(|_| Value::Null);
        let result: tw_store::checklist::Result<Value> = match fun {
            "init" => {
                merge_with_defaults(&mut checklist.state, &defaults, clock.wall);
                checklist.check_reset(&mut env).map(|_| Value::Bool(true))
            }
            "toggleItem" => unit(checklist.toggle_item(&mut env, s(0).unwrap(), s(1))),
            "toggleExcludeItem" => {
                unit(checklist.toggle_exclude_item(&mut env, s(0).unwrap(), s(1).unwrap()))
            }
            "updateItemCount" => unit(checklist.update_item_count(
                &mut env,
                s(0).unwrap(),
                s(1).unwrap(),
                f(2).unwrap(),
                a.get(3).and_then(opt_f),
            )),
            "incrementItemCount" => unit(checklist.increment_item_count(
                &mut env,
                s(0).unwrap(),
                s(1).unwrap(),
                f(2).unwrap(),
            )),
            "mergeHomeworkCountFromSync" => checklist
                .merge_homework_count_from_sync(
                    &mut env,
                    s(0).unwrap(),
                    f(1).unwrap(),
                    s(2),
                    a.get(3).and_then(opt_f),
                )
                .map(Value::Bool),
            "queuePendingHomework" => checklist
                .queue_pending_homework(
                    &mut env,
                    s(0).unwrap(),
                    f(1).unwrap(),
                    a[2].as_bool().unwrap(),
                    s(3),
                    f(4).unwrap(),
                )
                .map(|m| m.map_or(Value::Null, Value::from)),
            "applyPendingHomeworks" => {
                unit(checklist.apply_pending_homeworks(&mut env, s(0).unwrap()))
            }
            "clearPendingHomeworks" => {
                checklist.clear_pending_homeworks();
                Ok(Value::Null)
            }
            "setAutoAssignSingleCandidate" => {
                checklist.set_auto_assign_single_candidate(a[0].as_bool().unwrap());
                Ok(Value::Null)
            }
            "toggleVisibility" => unit(checklist.toggle_visibility(&mut env, s(0).unwrap())),
            "editItem" => unit(checklist.edit_item(
                &mut env,
                s(0).unwrap(),
                &edit_values(&a[1]),
                &edit_values(&a[2]),
            )),
            "updateItem" => unit(checklist.update_item(
                &mut env,
                s(0).unwrap(),
                s(1).unwrap(),
                s(2).unwrap(),
                &a[3],
                a.get(4).and_then(opt_f),
            )),
            "updateCategory" => {
                checklist.update_category(s(0).unwrap(), s(1).unwrap());
                Ok(Value::Null)
            }
            "updateName" => {
                checklist.update_name(s(0).unwrap(), s(1).unwrap());
                Ok(Value::Null)
            }
            "addCustomItem" => checklist
                .add_custom_item(
                    &mut env,
                    s(0).unwrap(),
                    s(1).unwrap(),
                    &a[2],
                    a.get(3).and_then(opt_f),
                    s(4),
                )
                .map(|_| Value::Null),
            "removeItem" => unit(checklist.remove_item(&mut env, s(0).unwrap())),
            "moveItem" => {
                checklist.move_item(s(0).unwrap(), s(1) == Some("up"));
                Ok(Value::Null)
            }
            "reorderItem" => {
                checklist.reorder_item(s(0).unwrap(), s(1).unwrap(), s(2) == Some("after"));
                Ok(Value::Null)
            }
            "moveCategory" => {
                checklist.move_category(s(0).unwrap(), s(1).unwrap(), s(2) == Some("up"));
                Ok(Value::Null)
            }
            "reorderCategory" => {
                checklist.reorder_category(
                    s(0).unwrap(),
                    s(1).unwrap(),
                    s(2).unwrap(),
                    s(3) == Some("after"),
                );
                Ok(Value::Null)
            }
            "checkReset" => checklist.check_reset(&mut env).map(Value::Bool),
            "addCharacter" => unit(checklist.add_character(&mut env, s(0).unwrap())),
            "removeCharacter" => unit(checklist.remove_character(&mut env, s(0).unwrap())),
            "renameCharacter" => {
                checklist.rename_character(s(0).unwrap(), s(1).unwrap());
                Ok(Value::Null)
            }
            "selectCharacter" => {
                checklist.select_character(s(0).unwrap());
                Ok(Value::Null)
            }
            other => panic!("{other}"),
        };
        let result = result.unwrap_or_else(|e| match e {
            ChecklistError::EditConflict { message, current, fields } => json!({"error": message,
                "conflict": {"current": [current.name, current.category, current.rule, current.max_count], "fields": fields}}),
            other => json!({"error": other.to_string()}),
        });
        let ctx = || {
            format!(
                "단계 {n} {fun} {}",
                serde_json::to_string(&step["op"]["args"]).unwrap()
            )
        };
        let summary = checklist.latest_detected_summary(&env, clock.wall).map_or(
            Value::Null,
            |d| json!({"name": d.name, "currentCount": d.current_count, "maxCount": d.max_count}),
        );
        drop(env);
        assert_eq!(
            normalize(&result),
            normalize(&step["result"]),
            "반환값: {}",
            ctx()
        );
        assert_eq!(
            normalize(&Value::Array(diary.calls.clone())),
            normalize(&step["calls"]),
            "일지 호출: {}",
            ctx()
        );
        let detected = checklist.latest_detected.as_ref().map_or(
            Value::Null,
            |d| json!({"id": d.id, "count": d.count, "timestamp": d.timestamp}),
        );
        assert_eq!(
            normalize(&detected),
            normalize(&step["detected"]),
            "최근 감지: {}",
            ctx()
        );
        assert_eq!(
            normalize(&summary),
            normalize(&step["summary"]),
            "오늘 요약: {}",
            ctx()
        );
        let state = state_json(&checklist);
        if let Some(full) = step.get("state") {
            assert_eq!(normalize(&state), normalize(full), "상태: {}", ctx());
        }
        let text = js_stringify(&state);
        let sha: String = Sha256::digest(text.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(
            sha,
            step["stateSha"].as_str().unwrap(),
            "상태 JSON 본문(키 순서 포함): {}\n{text}",
            ctx()
        );
    }
    println!("{}단계 비교", steps.len());
}
