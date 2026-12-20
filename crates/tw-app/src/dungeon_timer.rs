//! 던전 클리어 시간 알림 (TWeak 추가, 판정은 [`tw_core::dungeon_timer`]).
//!
//! 기능 계약
//! - 실시간으로 새로 들어온 줄의 `DUNGEON_TIMER` 표시만 받는다(시작 때 다시 읽는 줄은 세지 않는다).
//! - 판이 끝나면 기록을 저장소(`app_meta`의 [`RECORDS_KEY`])에 더하고, 이번 판·지난 판·최고·최근 평균·구간을
//!   토스트와 알람 이력으로 알린다.
//! - 이 PC 설정 [`ENABLED_KEY`]로 끈다(기본 켬). 끄면 재지도, 남기지도 않는다.
//! - 기록 창([`crate::features::dungeon_records`])은 [`load`]·[`remove`]·[`revision`]·[`running`]으로 읽고 지운다.

use gpui_kit::App;
use serde_json::Value;
use tw_core::dungeon_timer::{
    Finished, Record, Tracker, notice, push_record, records_from_json, records_to_json, summary,
};

use crate::device_settings::DeviceSettings;

/// 켜기·끄기 (이 PC 설정)
pub const ENABLED_KEY: &str = "dungeonTimerEnabled";
/// 기록을 남기는 열쇠
pub const RECORDS_KEY: &str = "dungeon-timer:records";

#[derive(Default)]
struct Timer(Tracker);
impl gpui_kit::Global for Timer {}

/// 기록 재기를 켰는지 (이 PC 설정, 기본 켬)
pub fn enabled(cx: &App) -> bool {
    DeviceSettings::values(cx)
        .get(ENABLED_KEY)
        .and_then(Value::as_bool)
        != Some(false)
}

/// 한 줄의 표시를 받는다. 판이 끝났으면 기록하고 알린다.
pub fn feed(marks: &[String], at_ms: i64, cx: &mut App) {
    if !enabled(cx) {
        return;
    }
    let ids: Vec<&str> = marks.iter().map(String::as_str).collect();
    let finished = cx.default_global::<Timer>().0.feed(&ids, at_ms);
    if let Some(finished) = finished {
        finish(&finished, cx);
    }
}

/// 저장소의 기록. 엔진이 없으면(테스트) 메모리에 둔 기록.
pub fn load(cx: &mut App) -> Vec<Record> {
    crate::recording::with_engine(cx, |e| {
        e.store
            .app_meta(RECORDS_KEY)
            .ok()
            .flatten()
            .map(|t| records_from_json(&t))
            .unwrap_or_default()
    })
    .unwrap_or_else(|| cx.default_global::<Memory>().0.clone())
}

/// 기록을 저장하고 기록 창이 다시 읽게 번호를 올린다.
pub fn save(records: &[Record], cx: &mut App) {
    let saved = crate::recording::with_engine(cx, |e| {
        if let Err(err) = e.store.set_app_meta(RECORDS_KEY, &records_to_json(records)) {
            eprintln!("[던전 시간] 기록을 저장하지 못했습니다: {err}");
        }
    });
    if saved.is_none() {
        cx.default_global::<Memory>().0 = records.to_vec();
    }
    cx.default_global::<Revision>().0 += 1;
}

/// 기록을 하나 지운다 (기록 창의 지우기).
pub fn remove(dungeon: &str, ended_ms: i64, cx: &mut App) {
    let mut records = load(cx);
    if tw_core::dungeon_timer::remove_record(&mut records, dungeon, ended_ms) {
        save(&records, cx);
    }
}

/// 기록이 바뀐 번호 (기록 창이 보고 다시 읽는다)
pub fn revision(cx: &mut App) -> u64 {
    cx.default_global::<Revision>().0
}

/// 재는 중인 던전 열쇠와 시작 시각 (로그 시각, ms)
pub fn running(cx: &mut App) -> Option<(&'static str, i64)> {
    cx.default_global::<Timer>().0.running()
}

#[derive(Default)]
struct Memory(Vec<Record>);
impl gpui_kit::Global for Memory {}

#[derive(Default)]
struct Revision(u64);
impl gpui_kit::Global for Revision {}

fn finish(finished: &Finished, cx: &mut App) {
    let record = Record::from_finished(finished);
    let mut records = load(cx);
    push_record(&mut records, record.clone());
    save(&records, cx);
    let (title, body) = notice(finished, &summary(&records, finished.dungeon, &record));
    crate::recording::add_alarm_log("custom", &title, &body, cx);
    crate::alert_toast::show(
        tw_core::alert_toast::Request::message(format!("{title}\n{body}")),
        cx,
    );
}
