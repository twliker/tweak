//! 골든 테스트: 플레이 프로필 저장소와 동기화 전송 대기 기록. 기존 TS `ApplicationData`를 실제 SQLite로 돌린 결과
//! (`fixtures/profile_golden.json`, 시작 DB `fixtures/profile_start.db`, `tools/golden/gen-profile-golden.js`)와
//! 반환값, 매 단계 표 20개의 지문(저장 형식과 값을 이은 SHA-256), 400단계마다 표 전체를 비교한다.
//! ID와 시각을 같은 순서로 주므로 동기화 기록의 JSON까지 바이트 단위로 같아야 한다.

mod profile_support;

use profile_support::*;
use serde_json::{Map, Value, json};
use tw_store::profiles::{
    ProfileStore,
    keys::{PROFILE_SETTING_KEYS, SHARED_SETTING_KEYS},
};

#[test]
fn profile_store_matches_typescript() {
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/profile_golden.json")).expect("golden JSON");
    let tables = golden["tables"].as_array().unwrap().clone();
    let h = Harness::new(
        &golden,
        concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/tests/fixtures/profile_start.db"
        ),
    );
    let store = ProfileStore::open(&h.db, &h.options).unwrap();
    let conn = h.db.connection();
    check_full(conn, &tables, &golden["initial"], "다시 연 상태");

    let steps = golden["steps"].as_array().unwrap();
    for (n, step) in steps.iter().enumerate() {
        h.set_time(step);
        let a = step["op"]["args"].as_array().unwrap();
        let s = |i: usize| a[i].as_str().unwrap_or("");
        let fun = step["op"]["fn"].as_str().unwrap();
        let unit = |r: tw_store::profiles::Result<()>| r.map(|_| Value::Null);
        let result: tw_store::profiles::Result<Value> = match fun {
            "list" => store.list(a[0].as_bool().unwrap()).map(|l| json!(l.iter().map(profile_json).collect::<Vec<_>>())),
            "setProfileOrder" => unit(store.set_profile_order(
                &a[0].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>(),
            )),
            "lastUsedProfileSetting" => store.last_used_profile_setting(s(0), opt_str(&a[1])),
            "runtimeState" => store.runtime_state(s(0)),
            "saveRuntimeState" => unit(store.save_runtime_state(s(0), &a[1])),
            "toolValues" => store
                .tool_values(s(0))
                .map(|v| Value::Object(v.into_iter().map(|(k, v)| (k, json!(v))).collect())),
            "homework" => store.homework(s(0)).map(Value::Array),
            "project" => store.projection(s(0)).map(|p| {
                let values: Map<String, Value> = p
                    .values
                    .iter()
                    .filter(|(k, _)| PROFILE_SETTING_KEYS.contains(&k.as_str()) || SHARED_SETTING_KEYS.contains(&k.as_str()))
                    .map(|(k, v)| (k.clone(), v.clone()))
                    .collect();
                json!({ "values": values, "homework": p.homework, "pendingHomeworks": p.pending_homeworks,
                    "lastContentsResetCheck": p.last_contents_reset_check })
            }),
            "ensureDefaultHomework" => store.ensure_default_homework().map(|n| json!(n)),
            "ensureEmptyProfile" => unit(store.ensure_empty_profile()),
            "setting" => store.setting(s(0), s(1)),
            other => local_op(&store, other, a).unwrap_or_else(|| panic!("{other}")),
        };
        let result = result.unwrap_or_else(|_| json!({"error": true}));
        let ctx = || format!("단계 {n} {}", step["op"]);
        assert_eq!(
            normalize(&result),
            normalize(&step["result"]),
            "반환값: {}",
            ctx()
        );
        assert_eq!(
            h.counter.get(),
            step["uuid"].as_u64().unwrap(),
            "ID 쓴 횟수: {}",
            ctx()
        );
        if let Some(full) = step.get("tables") {
            check_full(conn, &tables, full, &ctx());
        }
        check_digests(conn, &tables, &step["digests"], &ctx());
    }
    println!("{}단계 비교", steps.len());
}
