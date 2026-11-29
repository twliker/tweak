//! 골든 테스트: 동기화 모델. 기존 TS `ProfileSyncModel`을 두 PC(A, B)로 돌린 결과(`fixtures/sync_golden.json`,
//! 시작 DB `fixtures/sync_start.db`, `tools/golden/gen-sync-golden.js`)에서 PC B를 재생한다.
//! PC A가 보낸 묶음은 기대값 파일에서 그대로 받는다. 반환값, ID 쓴 횟수, 매 단계 표 19개의 지문을 비교한다.
//! PC B가 만든 전송 묶음은 JSON 본문의 SHA-256으로 비교한다(바이트 단위로 같아야 한다).

mod profile_support;

use std::collections::HashMap;

use profile_support::*;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tw_store::profiles::{ProfileStore, SyncContext, SyncReview};

fn sha(text: &str) -> String {
    Sha256::digest(text.as_bytes())
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn reviews_json(list: &[SyncReview]) -> Value {
    json!(list
        .iter()
        .map(|r| json!({
            "key": r.key, "label": r.label, "current": r.current, "reason": r.reason,
            "candidates": r.candidates.iter().map(|c| json!({"id": c.id, "device": c.device, "changedAt": c.changed_at, "value": c.value})).collect::<Vec<_>>(),
        }))
        .collect::<Vec<_>>())
}

#[test]
fn sync_model_matches_typescript() {
    let golden: Value =
        serde_json::from_str(include_str!("fixtures/sync_golden.json")).expect("golden JSON");
    let tables = golden["tables"].as_array().unwrap().clone();
    let pool = golden["envelopes"].as_array().unwrap().clone();
    let h = Harness::new(
        &golden,
        concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/sync_start.db"),
    );
    let store = ProfileStore::open(&h.db, &h.options).unwrap();
    store.bind_sync_device().unwrap();
    let conn = h.db.connection();
    check_full(conn, &tables, &golden["initial"], "다시 연 상태");

    let reuse = |id: &str| id == "pBlank";
    let ctx = SyncContext {
        settings_profile: Some("profile-default".into()),
        can_reuse_placeholder: &reuse,
    };
    // PC B가 만든 묶음 (본문 지문 → 묶음)
    let mut own: HashMap<String, Value> = HashMap::new();
    let resolve_env = |v: &Value, own: &HashMap<String, Value>| -> Option<Value> {
        if let Some(i) = v.get("$env").and_then(Value::as_u64) {
            return Some(pool[i as usize].clone());
        }
        v.get("$hash")
            .and_then(Value::as_str)
            .map(|h| own.get(h).cloned().expect("PC B 묶음을 먼저 만들어야 함"))
    };

    let steps = golden["steps"].as_array().unwrap();
    for (n, step) in steps.iter().enumerate() {
        h.set_time(step);
        let a = step["op"]["args"].as_array().unwrap();
        let fun = step["op"]["fn"].as_str().unwrap();
        let s = |i: usize| a[i].as_str();
        let unit = |r: tw_store::profiles::Result<()>| r.map(|_| Value::Null);
        let mut expected = step["result"].clone();
        let result: tw_store::profiles::Result<Value> = match fun {
            "merge" => unit(store.merge_envelope(&resolve_env(&a[0], &own).unwrap())),
            "reviews" => store
                .sync_reviews(s(0), a[1].as_bool().unwrap(), &ctx)
                .map(|r| reviews_json(&r)),
            "apply" => {
                let keys: Vec<String> = a[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|k| k.as_str().unwrap().to_string())
                    .collect();
                unit(store.sync_apply(
                    s(0),
                    &keys,
                    a[2].as_bool().unwrap(),
                    a[3].as_bool().unwrap(),
                    &ctx,
                ))
            }
            "resolve" => unit(store.sync_resolve(s(0).unwrap(), s(1).unwrap())),
            "planUpload" => {
                let prev = if a[0].is_null() {
                    None
                } else {
                    resolve_env(&a[0], &own)
                };
                store.plan_upload(prev.as_ref()).map(|plan| {
                    let text = tw_store_js_stringify(&plan.envelope);
                    let digest = sha(&text);
                    own.insert(digest.clone(), plan.envelope.clone());
                    json!({"envelope": {"$hash": digest}, "sizing": plan.sizing, "held": plan.held})
                })
            }
            "acknowledgeEnvelope" => {
                let env = resolve_env(&a[0], &own).unwrap();
                let sizing = if a[2].is_null() {
                    None
                } else {
                    Some(a[2].clone())
                };
                unit(store.acknowledge_envelope(&env, a[1].as_f64(), sizing.as_ref()))
            }
            "rebaseOwn" => unit(store.rebase_own(a[0].as_bool().unwrap(), a[1].as_bool().unwrap())),
            "writerRolledBack" => match resolve_env(&a[0], &own) {
                Some(env) => store.writer_rolled_back(&env).map(Value::Bool),
                None => Ok(Value::Bool(false)),
            },
            "prepareRemoteImport" => {
                let envs: Vec<Value> = a[0]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|e| resolve_env(e, &own).unwrap())
                    .collect();
                let active: Vec<String> = a[1]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|k| k.as_str().unwrap().to_string())
                    .collect();
                unit(store.prepare_remote_import(&envs, &active))
            }
            "pending" => store.sync_pending().map(|n| json!(n)),
            "deferredDeletionReady" => store.deferred_deletion_ready().map(Value::Bool),
            "legacyBoundary" => store.legacy_boundary().map(|n| json!(n)),
            other => local_op(&store, other, a).unwrap_or_else(|| panic!("{other}")),
        };
        if fun == "create" && expected.is_string() {
            expected = expected.clone();
        }
        let result = result.unwrap_or_else(|_| json!({"error": true}));
        let ctx_text = || {
            format!(
                "단계 {n} {fun} {}",
                serde_json::to_string(&step["op"]["args"])
                    .unwrap()
                    .chars()
                    .take(300)
                    .collect::<String>()
            )
        };
        assert_eq!(
            normalize(&result),
            normalize(&expected),
            "반환값: {}",
            ctx_text()
        );
        assert_eq!(
            h.counter.get(),
            step["uuid"].as_u64().unwrap(),
            "ID 쓴 횟수: {}",
            ctx_text()
        );
        if let Some(full) = step.get("tables") {
            check_full(conn, &tables, full, &ctx_text());
        }
        check_digests(conn, &tables, &step["digests"], &ctx_text());
    }
    println!("{}단계 비교", steps.len());
}

/// 기존 앱 `JSON.stringify`와 같은 표기 (지문 비교용). serde_json 표기 차이(정수형 실수)를 JS 표기로 맞춘다.
fn tw_store_js_stringify(v: &Value) -> String {
    fn write(out: &mut String, v: &Value) {
        match v {
            Value::Number(n) => {
                if let Some(i) = n.as_i64() {
                    out.push_str(&i.to_string());
                } else {
                    let f = n.as_f64().unwrap();
                    if f.fract() == 0.0 && f.abs() < 9.007e15 {
                        out.push_str(&(f as i64).to_string());
                    } else {
                        out.push_str(&format!("{f}"));
                    }
                }
            }
            Value::Array(a) => {
                out.push('[');
                for (i, x) in a.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    write(out, x);
                }
                out.push(']');
            }
            Value::Object(m) => {
                out.push('{');
                for (i, (k, x)) in m.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    out.push_str(&serde_json::to_string(k).unwrap());
                    out.push(':');
                    write(out, x);
                }
                out.push('}');
            }
            other => out.push_str(&serde_json::to_string(other).unwrap()),
        }
    }
    let mut out = String::new();
    write(&mut out, v);
    out
}
