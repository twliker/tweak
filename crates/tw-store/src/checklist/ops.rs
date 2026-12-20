//! 체크리스트 동작 (기존 contentsChecker.ts의 `toggleItem`·`updateItemCount`·`queuePendingHomework` 등).
//!
//! 동작마다 한 묶음이다. 일지 쓰기가 실패하면 상태와 최근 감지 표시를 동작 전으로 되돌리고 오류를 돌려준다.
//! 최근 감지 표시 바꾸기는 기존처럼 동작이 끝난 뒤 반영한다(기록 효과 지연).

use std::collections::HashSet;

use serde_json::{Map, Value, json};
use tw_core::local_time::to_local;

use super::model::{
    calculate_diary_homework_stats, category_name, ce, completed_state, cs, get,
    is_pending_homework_expired, item_id, max_count, merge_pending_homework_event, num,
    pending_candidate_ids, reset_cycle_key, reset_expired_homework_items,
    resolve_pending_homework_count, rule, rule_type, should_auto_assign_single_candidate,
    should_reset, stamp_progress, state_count, state_of, truthy,
};
use super::{
    Character, Checklist, ChecklistEnv, ChecklistError, Completion, DEFAULT_CHAR_NAME,
    DetectedHomework, DetectedSummary, MAIN_CHAR_ID, Result, obj_set,
};
use crate::js;

const MAX_PENDING_HOMEWORK_ITEMS: usize = 256;

/// 편집 값 (이름, 분류, 초기화 규칙, 최대 횟수).
#[derive(Clone, Debug, PartialEq)]
pub struct EditValues {
    pub name: String,
    pub category: String,
    pub rule: Value,
    pub max_count: f64,
}

/// 지난 주기 숙제 기록 (일지의 주기 장부에 넣는다).
#[derive(Clone, Debug, PartialEq)]
pub struct LateProgress {
    pub item_id: String,
    pub source_key: String,
    pub count: f64,
    pub is_increment: bool,
    pub occurred_at: f64,
    pub cycle_start: f64,
    pub cycle_end: f64,
    pub max_count: f64,
    pub name: String,
    pub category: Value,
    pub kind: String,
}

enum Effect {
    Detected(DetectedHomework),
}

fn state_bool(state: Option<&Value>, k: &str) -> Option<bool> {
    state.and_then(|s| get(s, k)).and_then(Value::as_bool)
}

fn js_text(v: Option<&Value>) -> String {
    match v {
        Some(Value::String(s)) => s.clone(),
        Some(other) => js::stringify(other),
        None => "undefined".into(),
    }
}

impl Checklist {
    /// 동작 하나를 묶음으로 실행한다.
    fn transact<T>(
        &mut self,
        env: &mut ChecklistEnv,
        f: impl FnOnce(&mut Self, &mut ChecklistEnv, &mut Vec<Effect>) -> Result<T>,
    ) -> Result<T> {
        let before = (self.state.clone(), self.latest_detected.clone());
        let mut effects = Vec::new();
        match f(self, env, &mut effects) {
            Ok(v) => {
                for Effect::Detected(d) in effects {
                    if self
                        .latest_detected
                        .as_ref()
                        .is_none_or(|l| l.timestamp <= d.timestamp)
                    {
                        self.latest_detected = Some(d);
                    }
                }
                Ok(v)
            }
            Err(e) => {
                (self.state, self.latest_detected) = before;
                Err(e)
            }
        }
    }

    fn presets_or_main(&self) -> Vec<Character> {
        if self.state.presets.is_empty() {
            vec![Character {
                id: MAIN_CHAR_ID.into(),
                name: DEFAULT_CHAR_NAME.into(),
            }]
        } else {
            self.state.presets.clone()
        }
    }

    fn date_key(env: &ChecklistEnv, at: f64) -> String {
        to_local(env.local, at as i64).date_key()
    }

    fn sync_diary_stats(&self, env: &mut ChecklistEnv, items: &[Value]) -> Result<()> {
        let stats = calculate_diary_homework_stats(items, &self.presets_or_main());
        let date = Self::date_key(env, env.clock.wall());
        if env.diary.update_homework_stats(&date, &stats) {
            Ok(())
        } else {
            Err(ChecklistError::DiaryWrite)
        }
    }

    /// 완료·해제를 일지에 남기고 주기 장부 기준값을 갱신한다 (기존 `syncHomeworkDiary`, 프로필 모드).
    fn sync_homework_diary(
        &self,
        env: &mut ChecklistEnv,
        item: &Value,
        character: &str,
        state: &Value,
        previous_completed: Option<bool>,
        previous_completed_at: Option<f64>,
    ) -> Result<()> {
        let now = env.clock.now();
        let completed = truthy(get(state, "isCompleted"));
        let recorded = if completed {
            num(state, "lastCompletedAt")
        } else {
            previous_completed_at
        }
        .filter(|t| *t != 0.0 && !t.is_nan())
        .unwrap_or(now);
        let date = Self::date_key(env, recorded);
        let name = self
            .state
            .presets
            .iter()
            .find(|p| p.id == character)
            .map(|p| p.name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| "알수없음".into());
        let id = item_id(item);
        let content_id = format!("{id}_{character}");
        let content_name = format!("[{name}] {}", js_text(get(item, "name")));
        let should_add = completed && previous_completed.is_none_or(|p| !p);
        let should_remove = !completed && previous_completed.is_none_or(|p| p);
        let r = rule(item);
        let completion = |at: f64| Completion {
            item_id: id.clone(),
            completed_at: at,
            cycle_start: cs(&r, at),
        };
        let progress_at = get(state, "lastCompletedAt")
            .filter(|v| !v.is_null())
            .map_or(now, |v| v.as_f64().unwrap_or(f64::NAN));
        env.diary.snapshot_homework_cycle_base(
            &id,
            cs(&r, progress_at),
            state_count(Some(state), max_count(item)),
        );
        let category = js_text(get(item, "category"));
        let ok = if should_add {
            env.diary.record_homework_completion(
                &date,
                &completion(recorded),
                &content_name,
                &category,
                &rule_type(item),
            )
        } else if should_remove {
            let cancelled = now.max(previous_completed_at.unwrap_or(0.0));
            match previous_completed_at.filter(|t| *t != 0.0 && !t.is_nan()) {
                Some(at) => env
                    .diary
                    .cancel_homework_completion(&completion(at), cancelled),
                None => env.diary.remove_homework_log(&date, &content_id),
            }
        } else {
            true
        };
        if ok {
            Ok(())
        } else {
            Err(ChecklistError::DiaryWrite)
        }
    }

    /// 지금 주기로 정규화한 항목과 대상 캐릭터, 그 항목 위치 (기존 `getItemStateContext`).
    fn item_state_context(
        &self,
        env: &ChecklistEnv,
        id: &str,
        character: Option<&str>,
    ) -> Option<(Vec<Value>, String, usize)> {
        let (mut items, _) = reset_expired_homework_items(&self.state.items, env.clock.now());
        let target = character
            .filter(|c| !c.is_empty())
            .map(String::from)
            .or_else(|| self.state.selected.clone().filter(|s| !s.is_empty()))
            .unwrap_or_else(|| MAIN_CHAR_ID.into());
        let index = items.iter().position(|i| item_id(i) == id)?;
        let states = completed_state(&mut items[index]);
        if !states
            .get(&target)
            .is_some_and(|v| js::truthy(v) && !super::model::is_undef(v))
        {
            obj_set(states, &target, json!({"isCompleted": false}));
        }
        Some((items, target, index))
    }

    fn state_mut<'a>(
        items: &'a mut [Value],
        index: usize,
        character: &str,
    ) -> &'a mut Map<String, Value> {
        completed_state(&mut items[index])
            .get_mut(character)
            .unwrap()
            .as_object_mut()
            .unwrap()
    }

    fn remember_detected(
        &self,
        effects: &mut Vec<Effect>,
        id: &str,
        count: f64,
        timestamp: f64,
    ) -> bool {
        if let Some(l) = &self.latest_detected
            && (timestamp < l.timestamp
                || id == l.id && count == l.count && timestamp == l.timestamp)
        {
            return false;
        }
        effects.push(Effect::Detected(DetectedHomework {
            id: id.into(),
            count,
            timestamp,
        }));
        true
    }

    /// 지난 주기의 완료 상태를 초기화하고 일지 통계를 갱신한다 (기존 `checkReset`). 초기화한 것이 있으면 `true`.
    pub fn check_reset(&mut self, env: &mut ChecklistEnv) -> Result<bool> {
        self.transact(env, |s, env, _| s.check_reset_inner(env))
    }

    fn check_reset_inner(&mut self, env: &mut ChecklistEnv) -> Result<bool> {
        let now = env.clock.now();
        let last = self
            .state
            .last_reset_check
            .as_ref()
            .filter(|v| js::truthy(v))
            .is_some();
        let (items, entries) = reset_expired_homework_items(&self.state.items, now);
        let changed = !entries.is_empty();
        if changed || !last {
            self.state.items = items.clone();
            self.state.last_reset_check = Some(js::num(now));
            self.sync_diary_stats(env, &items)?;
        }
        Ok(changed)
    }

    /// 완료 토글.
    pub fn toggle_item(
        &mut self,
        env: &mut ChecklistEnv,
        id: &str,
        character: Option<&str>,
    ) -> Result<()> {
        self.transact(env, |s, env, _| {
            let Some((mut items, target, index)) = s.item_state_context(env, id, character) else {
                return Ok(());
            };
            let rule = rule(&items[index]);
            let max = max_count(&items[index]);
            let state = Self::state_mut(&mut items, index, &target);
            let sv = Value::Object(state.clone());
            if truthy(get(&sv, "isExcluded")) {
                return Ok(());
            }
            let previous_at = num(&sv, "lastCompletedAt");
            let done = !truthy(get(&sv, "isCompleted"));
            obj_set(state, "isCompleted", Value::Bool(done));
            obj_set(state, "currentCount", js::num(if done { max } else { 0.0 }));
            stamp_progress(state, &rule, env.clock.now());
            let state = Value::Object(state.clone());
            s.state.items = items.clone();
            s.sync_homework_diary(env, &items[index], &target, &state, None, previous_at)?;
            s.sync_diary_stats(env, &items)
        })
    }

    /// 캐릭터별 참여 제외(N/A) 토글.
    pub fn toggle_exclude_item(
        &mut self,
        env: &mut ChecklistEnv,
        id: &str,
        character: &str,
    ) -> Result<()> {
        self.transact(env, |s, env, _| {
            let (mut items, _) = reset_expired_homework_items(&s.state.items, env.clock.now());
            let Some(index) = items.iter().position(|i| item_id(i) == id) else {
                return Ok(());
            };
            let rule = rule(&items[index]);
            {
                let states = completed_state(&mut items[index]);
                if !states
                    .get(character)
                    .is_some_and(|v| js::truthy(v) && !super::model::is_undef(v))
                {
                    obj_set(states, character, json!({"isCompleted": false}));
                }
            }
            let state = Self::state_mut(&mut items, index, character);
            let sv = Value::Object(state.clone());
            let previous_at = num(&sv, "lastCompletedAt");
            let previous_completed = state_bool(Some(&sv), "isCompleted");
            let excluded = !truthy(get(&sv, "isExcluded"));
            obj_set(state, "isExcluded", Value::Bool(excluded));
            if excluded {
                if truthy(get(&sv, "isCompleted"))
                    || num(&sv, "currentCount").is_some_and(|c| c > 0.0)
                {
                    stamp_progress(state, &rule, env.clock.now());
                }
                obj_set(state, "isCompleted", Value::Bool(false));
                obj_set(state, "currentCount", Value::from(0));
                let state = Value::Object(state.clone());
                s.sync_homework_diary(
                    env,
                    &items[index],
                    character,
                    &state,
                    previous_completed,
                    previous_at,
                )?;
            }
            s.state.items = items.clone();
            s.sync_diary_stats(env, &items)
        })
    }

    /// 참여 제외(N/A)한 숙제를 숨김으로 바꾼다 (TWeak: 프로필로 나뉜 뒤 N/A 대신 숨김을 쓴다).
    /// 제외한 숙제는 이미 완료·횟수가 0이라 일지는 바꾸지 않는다. 바꾼 숙제 수를 돌려준다.
    pub fn hide_excluded_items(
        &mut self,
        env: &mut ChecklistEnv,
        character: &str,
    ) -> Result<usize> {
        self.transact(env, |s, env, _| {
            let mut changed = 0;
            for item in &mut s.state.items {
                let excluded = item
                    .get("completedState")
                    .and_then(|c| c.get(character))
                    .is_some_and(|st| truthy(get(st, "isExcluded")));
                if !excluded {
                    continue;
                }
                let o = item.as_object_mut().unwrap();
                obj_set(o, "isVisible", Value::Bool(false));
                if let Some(Value::Object(st)) = o
                    .get_mut("completedState")
                    .and_then(|c| c.get_mut(character))
                {
                    st.shift_remove("isExcluded");
                }
                changed += 1;
            }
            if changed > 0 {
                let items = s.state.items.clone();
                s.sync_diary_stats(env, &items)?;
            }
            Ok(changed)
        })
    }

    /// 캐릭터 추가 (바로 선택한다).
    pub fn add_character(&mut self, env: &mut ChecklistEnv, name: &str) -> Result<()> {
        self.transact(env, |s, env, _| {
            let id = (env.new_id)("char");
            s.state.presets.push(Character {
                id: id.clone(),
                name: name.into(),
            });
            s.state.selected = Some(id);
            let items = s.state.items.clone();
            s.sync_diary_stats(env, &items)
        })
    }

    pub fn remove_character(&mut self, env: &mut ChecklistEnv, id: &str) -> Result<()> {
        self.transact(env, |s, env, _| {
            if s.state.presets.len() <= 1 {
                return Ok(());
            }
            s.state.presets.retain(|p| p.id != id);
            if s.state.selected.as_deref() == Some(id) {
                s.state.selected = Some(s.state.presets[0].id.clone());
            }
            for item in &mut s.state.items {
                if let Some(Value::Object(states)) = item
                    .as_object_mut()
                    .and_then(|o| o.get_mut("completedState"))
                {
                    states.shift_remove(id);
                }
            }
            let items = s.state.items.clone();
            s.sync_diary_stats(env, &items)
        })
    }

    pub fn rename_character(&mut self, id: &str, name: &str) {
        if let Some(c) = self.state.presets.iter_mut().find(|p| p.id == id) {
            c.name = name.into();
        }
    }

    pub fn select_character(&mut self, id: &str) {
        self.state.selected = Some(id.into());
    }

    /// 숨김 토글 (없던 값은 보임으로 본다).
    pub fn toggle_visibility(&mut self, env: &mut ChecklistEnv, id: &str) -> Result<()> {
        self.transact(env, |s, env, _| {
            let Some(item) = s.state.items.iter_mut().find(|i| item_id(i) == id) else {
                return Ok(());
            };
            let hidden = get(item, "isVisible") == Some(&Value::Bool(false));
            obj_set(
                item.as_object_mut().unwrap(),
                "isVisible",
                Value::Bool(hidden),
            );
            let items = s.state.items.clone();
            s.sync_diary_stats(env, &items)
        })
    }

    /// 편집을 연 때의 값과 최신 값을 비교해 바꾼 값만 적용한다 (기존 `editItem`).
    pub fn edit_item(
        &mut self,
        env: &mut ChecklistEnv,
        id: &str,
        before: &EditValues,
        after: &EditValues,
    ) -> Result<()> {
        let Some(item) = self.state.items.iter().find(|i| item_id(i) == id).cloned() else {
            return Err(ChecklistError::ItemRemoved);
        };
        let old_rule = rule(&item);
        let weekly = get(&old_rule, "type").and_then(Value::as_str) == Some("weekly");
        let latest = EditValues {
            name: js_text(get(&item, "name")),
            category: js_text(get(&item, "category")),
            rule: old_rule.clone(),
            max_count: if weekly {
                num(&item, "maxCount").unwrap_or(1.0)
            } else {
                1.0
            },
        };
        let tuple = |v: &EditValues| -> [Value; 3] {
            let r = &v.rule;
            let kind = get(r, "type").cloned().unwrap_or(Value::Null);
            let hour = get(r, "hour")
                .filter(|h| !h.is_null())
                .cloned()
                .unwrap_or(Value::from(0));
            let day = if kind.as_str() == Some("weekly") {
                get(r, "dayOfWeek").cloned().unwrap_or(Value::Null)
            } else {
                Value::Null
            };
            [
                Value::from(v.name.clone()),
                Value::from(v.category.clone()),
                json!([kind, hour, day, js::num(v.max_count)]),
            ]
        };
        let (original, submitted, current) = (tuple(before), tuple(after), tuple(&latest));
        let labels = ["이름", "분류", "초기화 규칙과 최대 횟수"];
        let mut conflicts = Vec::new();
        let mut changed = [false; 3];
        for i in 0..3 {
            let (latest_t, next, orig) = (
                js::stringify(&current[i]),
                js::stringify(&submitted[i]),
                js::stringify(&original[i]),
            );
            if next == orig || next == latest_t {
                continue;
            }
            if latest_t != orig {
                conflicts.push(i);
            }
            changed[i] = true;
        }
        if !conflicts.is_empty() {
            let show = |v: &Value| match v {
                Value::Array(parts) => parts
                    .iter()
                    .map(|p| match p.as_str() {
                        Some("daily") => "일일".to_string(),
                        Some("weekly") => "주간".to_string(),
                        _ if p.is_null() => "해당 없음".to_string(),
                        _ => js_text(Some(p)),
                    })
                    .collect::<Vec<_>>()
                    .join(" / "),
                other => js_text(Some(other)),
            };
            let summary = conflicts
                .iter()
                .map(|&i| {
                    format!(
                        "{} (최신: {} · 내 입력: {})",
                        labels[i],
                        show(&current[i]),
                        show(&submitted[i])
                    )
                })
                .collect::<Vec<_>>()
                .join(", ");
            return Err(ChecklistError::EditConflict {
                message: format!("다른 곳에서 숙제를 수정했습니다. {summary}"),
                current: Box::new(latest),
                fields: conflicts,
            });
        }
        if !changed.iter().any(|c| *c) {
            return Ok(());
        }
        let name = if changed[0] {
            after.name.clone()
        } else {
            latest.name.clone()
        };
        let category = if changed[1] {
            after.category.clone()
        } else {
            latest.category.clone()
        };
        if changed[2] {
            return self.update_item(
                env,
                id,
                &name,
                &category,
                &after.rule,
                Some(after.max_count),
            );
        }
        // 이름과 분류만 바꾸면 초기화 계산이나 과거 완료 기록을 다시 쓰지 않는다.
        if let Some(edited) = self.state.items.iter_mut().find(|i| item_id(i) == id) {
            let o = edited.as_object_mut().unwrap();
            obj_set(o, "name", Value::from(name));
            obj_set(o, "category", Value::from(category));
        }
        Ok(())
    }

    /// 이름·분류·초기화 규칙·주간 최대 횟수 수정 (기존 `updateItem`).
    pub fn update_item(
        &mut self,
        env: &mut ChecklistEnv,
        id: &str,
        name: &str,
        category: &str,
        new_rule: &Value,
        max_count_arg: Option<f64>,
    ) -> Result<()> {
        self.transact(env, |s, env, _| {
            let previous_items = s.state.items.clone();
            let mut items = s.state.items.clone();
            let Some(index) = items.iter().position(|i| item_id(i) == id) else {
                return Ok(());
            };
            let now = env.clock.now();
            let (old_reset, old_entries) =
                reset_expired_homework_items(std::slice::from_ref(&items[index]), now);
            let old_rule = rule(&items[index]);
            let mut item = items[index].clone();
            obj_set(
                item.as_object_mut().unwrap(),
                "completedState",
                old_reset[0]
                    .get("completedState")
                    .cloned()
                    .unwrap_or(json!({})),
            );
            for state in completed_state(&mut item).values_mut() {
                let Value::Object(st) = state else { continue };
                let sv = Value::Object(st.clone());
                if truthy(get(&sv, "lastCompletedAt"))
                    && get(&sv, "progressExpiresAt").is_none_or(Value::is_null)
                {
                    let last = num(&sv, "lastCompletedAt").unwrap_or(f64::NAN);
                    obj_set(st, "progressExpiresAt", js::num(ce(&old_rule, last)));
                }
            }
            let previous_max = max_count(&item);
            {
                let o = item.as_object_mut().unwrap();
                obj_set(o, "name", Value::from(name));
                obj_set(o, "category", Value::from(category));
                obj_set(o, "resetRule", new_rule.clone());
            }
            let (new_reset, new_entries) =
                reset_expired_homework_items(std::slice::from_ref(&item), now);
            obj_set(
                item.as_object_mut().unwrap(),
                "completedState",
                new_reset[0]
                    .get("completedState")
                    .cloned()
                    .unwrap_or(json!({})),
            );
            let reset_characters: HashSet<String> = old_entries
                .iter()
                .chain(&new_entries)
                .map(|e| e.character_id.clone())
                .collect();
            let weekly = get(new_rule, "type").and_then(Value::as_str) == Some("weekly");
            let new_max = if weekly {
                max_count_arg.unwrap_or(1.0).trunc().max(1.0)
            } else {
                1.0
            };
            if weekly {
                obj_set(item.as_object_mut().unwrap(), "maxCount", js::num(new_max));
            } else {
                item.as_object_mut().unwrap().shift_remove("maxCount");
            }
            for state in completed_state(&mut item).values_mut() {
                let Value::Object(st) = state else { continue };
                let sv = Value::Object(st.clone());
                let excluded = truthy(get(&sv, "isExcluded"));
                let count = if excluded {
                    0.0
                } else {
                    new_max.min(state_count(Some(&sv), previous_max))
                };
                obj_set(st, "currentCount", js::num(count));
                obj_set(
                    st,
                    "isCompleted",
                    Value::Bool(!excluded && count == new_max),
                );
                if truthy(get(&sv, "lastCompletedAt"))
                    && let Some(pe) = get(&sv, "progressExpiresAt")
                {
                    let last = num(&sv, "lastCompletedAt").unwrap_or(f64::NAN);
                    let pe = if pe.is_null() {
                        0.0
                    } else {
                        pe.as_f64().unwrap_or(f64::NAN)
                    };
                    let end = ce(new_rule, last);
                    obj_set(
                        st,
                        "progressExpiresAt",
                        js::num(if pe.is_nan() || end.is_nan() {
                            f64::NAN
                        } else {
                            pe.min(end)
                        }),
                    );
                }
            }
            items[index] = item.clone();
            s.state.items = items;
            let previous_item = previous_items.iter().find(|i| item_id(i) == id);
            if let Some(Value::Object(states)) = get(&item, "completedState") {
                for (character, state) in states {
                    if reset_characters.contains(character) || super::model::is_undef(state) {
                        continue;
                    }
                    let previous = previous_item.and_then(|p| state_of(p, character));
                    s.sync_homework_diary(
                        env,
                        &item,
                        character,
                        state,
                        state_bool(previous, "isCompleted"),
                        previous.and_then(|p| num(p, "lastCompletedAt")),
                    )?;
                }
            }
            s.check_reset_inner(env)?;
            let items = s.state.items.clone();
            s.sync_diary_stats(env, &items)
        })
    }

    pub fn update_category(&mut self, id: &str, category: &str) {
        if let Some(item) = self.state.items.iter_mut().find(|i| item_id(i) == id) {
            obj_set(
                item.as_object_mut().unwrap(),
                "category",
                Value::from(category),
            );
        }
    }

    pub fn update_name(&mut self, id: &str, name: &str) {
        if let Some(item) = self.state.items.iter_mut().find(|i| item_id(i) == id) {
            obj_set(item.as_object_mut().unwrap(), "name", Value::from(name));
        }
    }

    /// 사용자 숙제 추가. 주간이고 최대 횟수를 주면 둔다.
    pub fn add_custom_item(
        &mut self,
        env: &mut ChecklistEnv,
        name: &str,
        category: &str,
        new_rule: &Value,
        max_count_arg: Option<f64>,
        request_item_id: Option<&str>,
    ) -> Result<String> {
        self.transact(env, |s, env, _| {
            let id = match request_item_id.filter(|r| !r.is_empty()) {
                Some(r) => r.to_string(),
                None => (env.new_id)("custom"),
            };
            let mut item = Map::new();
            item.insert("id".into(), Value::from(id.clone()));
            item.insert("name".into(), Value::from(name));
            item.insert("category".into(), Value::from(category));
            item.insert("isVisible".into(), Value::Bool(true));
            item.insert("isCustom".into(), Value::Bool(true));
            item.insert("resetRule".into(), new_rule.clone());
            item.insert("completedState".into(), json!({}));
            if get(new_rule, "type").and_then(Value::as_str) == Some("weekly")
                && let Some(m) = max_count_arg
            {
                item.insert("maxCount".into(), js::num(m));
            }
            s.state.items.push(Value::Object(item));
            let items = s.state.items.clone();
            s.sync_diary_stats(env, &items)?;
            Ok(id)
        })
    }

    pub fn remove_item(&mut self, env: &mut ChecklistEnv, id: &str) -> Result<()> {
        self.transact(env, |s, env, _| {
            s.state.items.retain(|i| item_id(i) != id);
            let items = s.state.items.clone();
            s.sync_diary_stats(env, &items)
        })
    }

    fn sibling_indices(items: &[Value], kind: &str, category: &str) -> Vec<usize> {
        items
            .iter()
            .enumerate()
            .filter(|(_, i)| rule_type(i) == kind && category_name(i) == category)
            .map(|(n, _)| n)
            .collect()
    }

    /// 같은 초기화 유형·분류 안에서 한 칸 옮긴다.
    pub fn move_item(&mut self, id: &str, up: bool) {
        let items = &mut self.state.items;
        let Some(index) = items.iter().position(|i| item_id(i) == id) else {
            return;
        };
        let siblings = Self::sibling_indices(
            items,
            &rule_type(&items[index]),
            &category_name(&items[index]),
        );
        let at =
            siblings.iter().position(|&i| i == index).unwrap() as isize + if up { -1 } else { 1 };
        if at < 0 || at as usize >= siblings.len() {
            return;
        }
        items.swap(index, siblings[at as usize]);
    }

    /// 끌어 놓기 정렬. 다른 초기화 유형 위에 놓으면 아무것도 하지 않는다.
    pub fn reorder_item(&mut self, source_id: &str, target_id: &str, after: bool) {
        if source_id == target_id {
            return;
        }
        let items = &mut self.state.items;
        let (Some(si), Some(ti)) = (
            items.iter().position(|i| item_id(i) == source_id),
            items.iter().position(|i| item_id(i) == target_id),
        ) else {
            return;
        };
        if rule_type(&items[si]) != rule_type(&items[ti]) {
            return;
        }
        if category_name(&items[si]) == category_name(&items[ti]) {
            let indices =
                Self::sibling_indices(items, &rule_type(&items[si]), &category_name(&items[si]));
            let mut siblings: Vec<Value> = indices.iter().map(|&i| items[i].clone()).collect();
            let s = siblings
                .iter()
                .position(|i| item_id(i) == source_id)
                .unwrap();
            let t = siblings
                .iter()
                .position(|i| item_id(i) == target_id)
                .unwrap();
            let moved = siblings.remove(s);
            let adjusted = t - usize::from(s < t);
            siblings.insert((adjusted + usize::from(after)).min(siblings.len()), moved);
            for (n, &i) in indices.iter().enumerate() {
                items[i] = siblings[n].clone();
            }
        } else {
            let category = items[ti]
                .get("category")
                .cloned()
                .unwrap_or_else(super::model::undef);
            obj_set(items[si].as_object_mut().unwrap(), "category", category);
            let moved = items.remove(si);
            match items.iter().position(|i| item_id(i) == target_id) {
                Some(t) => items.insert(t + usize::from(after), moved),
                None => items.push(moved),
            }
        }
    }

    fn reorder_categories(
        &mut self,
        kind: &str,
        mut arrange: impl FnMut(&mut Vec<String>) -> bool,
    ) {
        let items = &mut self.state.items;
        let indices: Vec<usize> = items
            .iter()
            .enumerate()
            .filter(|(_, i)| rule_type(i) == kind)
            .map(|(n, _)| n)
            .collect();
        let type_items: Vec<Value> = indices.iter().map(|&i| items[i].clone()).collect();
        let mut categories: Vec<String> = Vec::new();
        for i in &type_items {
            let c = category_name(i);
            if !categories.contains(&c) {
                categories.push(c);
            }
        }
        if !arrange(&mut categories) {
            return;
        }
        let reordered: Vec<Value> = categories
            .iter()
            .flat_map(|c| {
                type_items
                    .iter()
                    .filter(|i| category_name(i) == *c)
                    .cloned()
                    .collect::<Vec<_>>()
            })
            .collect();
        for (n, &i) in indices.iter().enumerate() {
            items[i] = reordered[n].clone();
        }
    }

    /// 같은 초기화 유형 안에서 분류 묶음을 한 칸 옮긴다.
    pub fn move_category(&mut self, kind: &str, category: &str, up: bool) {
        if kind != "daily" && kind != "weekly" {
            return;
        }
        self.reorder_categories(kind, |cats| {
            let Some(i) = cats.iter().position(|c| c == category) else {
                return false;
            };
            let dest = i as isize + if up { -1 } else { 1 };
            if dest < 0 || dest as usize >= cats.len() {
                return false;
            }
            cats.swap(i, dest as usize);
            true
        });
    }

    /// 같은 초기화 유형 안에서 분류 묶음을 놓은 자리로 옮긴다.
    pub fn reorder_category(&mut self, kind: &str, source: &str, target: &str, after: bool) {
        if kind != "daily" && kind != "weekly" || source == target {
            return;
        }
        self.reorder_categories(kind, |cats| {
            let (Some(s), Some(t)) = (
                cats.iter().position(|c| c == source),
                cats.iter().position(|c| c == target),
            ) else {
                return false;
            };
            let moved = cats.remove(s);
            let adjusted = t - usize::from(s < t);
            cats.insert((adjusted + usize::from(after)).min(cats.len()), moved);
            true
        });
    }

    /// 완료 횟수를 직접 바꾼다. 횟수·완료가 그대로면 아무것도 하지 않는다 (기존 `updateItemCount`).
    pub fn update_item_count(
        &mut self,
        env: &mut ChecklistEnv,
        id: &str,
        character: &str,
        count: f64,
        event_timestamp: Option<f64>,
    ) -> Result<()> {
        self.transact(env, |s, env, _| {
            s.update_item_count_inner(env, id, Some(character), count, event_timestamp)
        })
    }

    fn update_item_count_inner(
        &mut self,
        env: &mut ChecklistEnv,
        id: &str,
        character: Option<&str>,
        count: f64,
        event_timestamp: Option<f64>,
    ) -> Result<()> {
        let Some((mut items, target, index)) = self.item_state_context(env, id, character) else {
            return Ok(());
        };
        let rule = rule(&items[index]);
        let max = max_count(&items[index]);
        let state = Self::state_mut(&mut items, index, &target);
        let sv = Value::Object(state.clone());
        if truthy(get(&sv, "isExcluded")) {
            return Ok(());
        }
        let previous_completed = state_bool(Some(&sv), "isCompleted");
        let next = count.min(max).max(0.0);
        let next_completed = next == max;
        let current = match get(&sv, "currentCount").filter(|v| !v.is_null()) {
            Some(c) => c.as_f64(),
            None => Some(if truthy(get(&sv, "isCompleted")) {
                max
            } else {
                0.0
            }),
        };
        if current == Some(next) && previous_completed == Some(next_completed) {
            return Ok(());
        }
        let previous_at = num(&sv, "lastCompletedAt");
        obj_set(state, "currentCount", js::num(next));
        obj_set(state, "isCompleted", Value::Bool(next_completed));
        stamp_progress(
            state,
            &rule,
            event_timestamp.unwrap_or_else(|| env.clock.now()),
        );
        let state = Value::Object(state.clone());
        self.state.items = items.clone();
        self.sync_homework_diary(
            env,
            &items[index],
            &target,
            &state,
            previous_completed,
            previous_at,
        )?;
        self.sync_diary_stats(env, &items)
    }

    /// 과거 로그 동기화의 숙제 횟수를 더 클 때만 반영한다 (기존 `mergeHomeworkCountFromSync`).
    pub fn merge_homework_count_from_sync(
        &mut self,
        env: &mut ChecklistEnv,
        id: &str,
        detected: f64,
        character: Option<&str>,
        completed_at: Option<f64>,
    ) -> Result<bool> {
        self.transact(env, |s, env, _| {
            let target = character
                .filter(|c| !c.is_empty())
                .unwrap_or(MAIN_CHAR_ID)
                .to_string();
            let Some((mut items, _, index)) = s.item_state_context(env, id, Some(&target)) else {
                return Ok(false);
            };
            let rule = rule(&items[index]);
            let max = max_count(&items[index]);
            let hidden = get(&items[index], "isVisible") == Some(&Value::Bool(false));
            let state = Self::state_mut(&mut items, index, &target);
            let sv = Value::Object(state.clone());
            if truthy(get(&sv, "isExcluded")) || hidden {
                return Ok(false);
            }
            let current = num(&sv, "currentCount")
                .filter(|n| *n != 0.0 && !n.is_nan())
                .unwrap_or(0.0);
            let target_count = detected.min(max).max(0.0);
            if target_count <= current {
                return Ok(false);
            }
            let previous_completed = state_bool(Some(&sv), "isCompleted");
            obj_set(state, "currentCount", js::num(target_count));
            let done = target_count == max;
            obj_set(state, "isCompleted", Value::Bool(done));
            let at = if done { completed_at } else { None }.unwrap_or_else(|| env.clock.now());
            stamp_progress(state, &rule, at);
            let state = Value::Object(state.clone());
            s.state.items = items.clone();
            s.sync_homework_diary(
                env,
                &items[index],
                &target,
                &state,
                previous_completed,
                None,
            )?;
            s.sync_diary_stats(env, &items)?;
            Ok(true)
        })
    }

    /// 외부 연동의 횟수 증감 (기존 `incrementItemCount`).
    pub fn increment_item_count(
        &mut self,
        env: &mut ChecklistEnv,
        id: &str,
        character: &str,
        amount: f64,
    ) -> Result<()> {
        self.transact(env, |s, env, _| {
            let (items, _) = reset_expired_homework_items(&s.state.items, env.clock.now());
            let target = Some(character)
                .filter(|c| !c.is_empty())
                .map(String::from)
                .or_else(|| s.state.selected.clone().filter(|c| !c.is_empty()))
                .unwrap_or_else(|| MAIN_CHAR_ID.into());
            let Some(item) = items.iter().find(|i| item_id(i) == id) else {
                return Ok(());
            };
            let current = state_of(item, &target)
                .and_then(|st| num(st, "currentCount"))
                .filter(|n| *n != 0.0 && !n.is_nan())
                .unwrap_or(0.0);
            s.update_item_count_inner(env, id, Some(&target), current + amount, None)
        })
    }

    /// 채팅 감지를 반영하거나 보류한다. 반영하지 않은 사유를 돌려준다 (기존 `queuePendingHomework`).
    pub fn queue_pending_homework(
        &mut self,
        env: &mut ChecklistEnv,
        id: &str,
        count: f64,
        is_increment: bool,
        source_event_id: Option<&str>,
        logged_at: f64,
    ) -> Result<Option<String>> {
        self.transact(env, |s, env, effects| {
            let event_ts = env.clock.to_corrected(logged_at);
            let presets = s.state.presets.clone();
            let now = env.clock.now();
            let (items, _) = reset_expired_homework_items(&s.state.items, now);
            let target = items.iter().find(|i| item_id(i) == id).cloned();
            if let Some(p) = env.profile_id.clone()
                && env.diary.is_homework_replay_excluded(&p, id, event_ts)
            {
                return Ok(Some("이 프로필에서 완료를 취소한 숙제 주기의 기록이라 반영하지 않았습니다. 필요 없는 기록이면 무시하기로 정리해 주세요.".into()));
            }
            let Some(target) = target.filter(|t| get(t, "isVisible") != Some(&Value::Bool(false))) else {
                let exists = items.iter().any(|i| item_id(i) == id);
                return Ok(Some(if exists { "숨김 처리된 숙제입니다." } else { "배정할 프로필에 해당 숙제가 없습니다." }.into()));
            };
            let r = rule(&target);
            let expired = should_reset(&r, event_ts, now);
            if expired && env.profile_id.is_none() {
                return Ok(Some("이미 종료된 숙제 주기의 기록입니다.".into()));
            }
            let active: Vec<Character> = presets
                .iter()
                .filter(|c| !state_of(&target, &c.id).is_some_and(|st| truthy(get(st, "isExcluded"))))
                .cloned()
                .collect();
            if active.is_empty() {
                return Ok(Some("선택한 프로필이 이 숙제에 참여하지 않습니다.".into()));
            }
            if expired {
                if active.len() != 1 {
                    return Ok(Some("이미 종료된 숙제 주기의 기록입니다.".into()));
                }
                let key = match source_event_id {
                    Some(k) => k.to_string(),
                    None => format!("{id}:{}:{}{}", js::number_text(logged_at), if is_increment { "+" } else { "=" }, js::number_text(count)),
                };
                let name = if active[0].name.is_empty() { "알수없음".to_string() } else { active[0].name.clone() };
                let input = LateProgress {
                    item_id: id.into(),
                    source_key: key,
                    count,
                    is_increment,
                    occurred_at: event_ts,
                    cycle_start: cs(&r, event_ts),
                    cycle_end: ce(&r, event_ts),
                    max_count: max_count(&target),
                    name: format!("[{name}] {}", js_text(get(&target, "name"))),
                    category: get(&target, "category").cloned().unwrap_or(Value::Null),
                    kind: rule_type(&target),
                };
                env.diary.record_late_homework_progress(&input).map_err(ChecklistError::LateProgress)?;
                return Ok(None);
            }
            if active.len() == 1 {
                let character = active[0].id.clone();
                let max = max_count(&target);
                let current_state = state_of(&target, &character).cloned();
                let current = state_count(current_state.as_ref(), max);
                let pending = json!({"id": id, "count": js::num(count), "isIncrement": is_increment, "timestamp": js::num(event_ts)});
                let next = resolve_pending_homework_count(current, &pending, max);
                let belongs = current_state
                    .as_ref()
                    .and_then(|st| get(st, "lastCompletedAt"))
                    .and_then(Value::as_f64)
                    .is_some_and(|last| !should_reset(&r, last, now));
                s.remember_detected(effects, id, next, event_ts);
                if next == current && state_bool(current_state.as_ref(), "isCompleted") == Some(next == max) && belongs {
                    return Ok(None);
                }
                let at = event_ts.is_finite().then_some(event_ts);
                s.update_item_count_inner(env, id, Some(&character), next, at)?;
                return Ok(None);
            }
            let cycle_key = reset_cycle_key(&r, event_ts);
            let mut pending: Vec<Value> = s
                .state
                .pending
                .iter()
                .filter(|p| {
                    let pid = get(p, "id").and_then(Value::as_str).unwrap_or("");
                    items.iter().find(|i| item_id(i) == pid).is_some_and(|item| !is_pending_homework_expired(p, &rule(item), event_ts))
                })
                .cloned()
                .collect();
            let merged = match pending.iter().position(|p| get(p, "id").and_then(Value::as_str) == Some(id)) {
                Some(i) => {
                    pending[i] = merge_pending_homework_event(Some(&pending[i]), id, count, is_increment, event_ts, source_event_id, Some(&cycle_key));
                    pending[i].clone()
                }
                None => {
                    let p = merge_pending_homework_event(None, id, count, is_increment, event_ts, source_event_id, Some(&cycle_key));
                    pending.push(p.clone());
                    p
                }
            };
            let limit = MAX_PENDING_HOMEWORK_ITEMS.max(items.len());
            let _ = merged;
            if let Some(d) = pending.iter().find(|p| get(p, "id").and_then(Value::as_str) == Some(id)).cloned() {
                s.remember_detected(effects, id, num(&d, "count").unwrap_or(f64::NAN), num(&d, "timestamp").unwrap_or(f64::NAN));
            }
            if pending.len() > limit {
                let ts = |p: &Value| num(p, "timestamp").unwrap_or(f64::NAN);
                pending.sort_by(|a, b| (ts(b) - ts(a)).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
                pending.truncate(limit);
                pending.sort_by(|a, b| (ts(a) - ts(b)).partial_cmp(&0.0).unwrap_or(std::cmp::Ordering::Equal));
            }
            let candidates = pending_candidate_ids(&presets, &items, &pending);
            s.state.pending = pending;
            if should_auto_assign_single_candidate(s.state.auto_assign_single, &candidates) {
                s.apply_pending_inner(env, &candidates[0])?;
            }
            Ok(None)
        })
    }

    pub fn set_auto_assign_single_candidate(&mut self, enabled: bool) {
        self.state.auto_assign_single = Some(enabled);
    }

    /// 보류 대기열을 이 캐릭터에 반영한다 (기존 `applyPendingHomeworks`).
    pub fn apply_pending_homeworks(
        &mut self,
        env: &mut ChecklistEnv,
        character: &str,
    ) -> Result<()> {
        self.transact(env, |s, env, _| s.apply_pending_inner(env, character))
    }

    fn apply_pending_inner(&mut self, env: &mut ChecklistEnv, character: &str) -> Result<()> {
        let pending = self.state.pending.clone();
        if pending.is_empty() {
            return Ok(());
        }
        let mut items = self.state.items.clone();
        let now = env.clock.now();
        let mut applied = HashSet::new();
        let mut expired = HashSet::new();
        for (n, p) in pending.iter().enumerate() {
            let pid = get(p, "id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let Some(index) = items.iter().position(|i| item_id(i) == pid) else {
                continue;
            };
            let r = rule(&items[index]);
            if is_pending_homework_expired(p, &r, now) {
                expired.insert(n);
                continue;
            }
            let max = max_count(&items[index]);
            {
                let states = completed_state(&mut items[index]);
                if !states
                    .get(character)
                    .is_some_and(|v| js::truthy(v) && !super::model::is_undef(v))
                {
                    obj_set(
                        states,
                        character,
                        json!({"isCompleted": false, "currentCount": 0}),
                    );
                }
            }
            let state = Self::state_mut(&mut items, index, character);
            let sv = Value::Object(state.clone());
            if truthy(get(&sv, "isExcluded")) {
                continue;
            }
            let current = state_count(Some(&sv), max);
            let previous_completed = state_bool(Some(&sv), "isCompleted");
            let previous_at = num(&sv, "lastCompletedAt");
            let next = resolve_pending_homework_count(current, p, max);
            if let Some(l) = self.latest_detected.as_mut()
                && l.id == pid
                && Some(l.timestamp) == num(p, "timestamp")
            {
                l.count = next;
            }
            applied.insert(n);
            if next == current && Some(next == max) == previous_completed {
                continue;
            }
            obj_set(state, "currentCount", js::num(next));
            obj_set(state, "isCompleted", Value::Bool(next == max));
            stamp_progress(state, &r, env.clock.now());
            let state = Value::Object(state.clone());
            let item = items[index].clone();
            self.sync_homework_diary(
                env,
                &item,
                character,
                &state,
                previous_completed,
                previous_at,
            )?;
        }
        let remaining: Vec<Value> = pending
            .iter()
            .enumerate()
            .filter(|(n, p)| {
                if applied.contains(n) || expired.contains(n) {
                    return false;
                }
                let pid = get(p, "id").and_then(Value::as_str).unwrap_or("");
                items
                    .iter()
                    .find(|i| item_id(i) == pid)
                    .is_some_and(|item| !is_pending_homework_expired(p, &rule(item), now))
            })
            .map(|(_, p)| p.clone())
            .collect();
        self.state.items = items.clone();
        self.state.pending = remaining;
        self.sync_diary_stats(env, &items)
    }

    /// 보류 대기열을 반영 없이 비운다.
    pub fn clear_pending_homeworks(&mut self) {
        if let Some(l) = &self.latest_detected
            && self
                .state
                .pending
                .iter()
                .any(|p| get(p, "id").and_then(Value::as_str) == Some(l.id.as_str()))
        {
            self.latest_detected = None;
        }
        self.state.pending.clear();
    }

    /// 오늘 요약의 최근 자동 감지 숙제 (기존 `getLatestDetectedHomework`). 날짜·주기가 지나거나 숨기면 없음.
    pub fn latest_detected_summary(&self, env: &ChecklistEnv, now: f64) -> Option<DetectedSummary> {
        let d = self.latest_detected.as_ref()?;
        if to_local(env.local, d.timestamp as i64).date_key()
            != to_local(env.local, now as i64).date_key()
        {
            return None;
        }
        let item = self.state.items.iter().find(|i| item_id(i) == d.id)?;
        if get(item, "isVisible") == Some(&Value::Bool(false))
            || should_reset(&rule(item), d.timestamp, now)
        {
            return None;
        }
        let max = max_count(item);
        Some(DetectedSummary {
            name: js_text(get(item, "name")),
            current_count: d.count.min(max).max(0.0),
            max_count: max,
        })
    }
}
