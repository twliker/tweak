//! 도구 창 크기·위치 규칙 (기존 `managedWindowSizing.ts`·`windowPlacement.ts`).
//!
//! 기능 계약
//! - 크기는 논리 픽셀로 저장한다. 대부분은 `managedWindowSizes`에 창 이름별로, 몇 창은 자기 설정 두 칸에 둔다.
//! - 저장한 값이 없거나 0이면 처음 크기를 쓴다. 최소 크기와 작업 영역(여백 40)을 벗어나지 않게 맞춘다.

use serde_json::{Map, Value, json};

use crate::geometry::{Rect, Size};

pub const SIZES_KEY: &str = "managedWindowSizes";
const WORK_AREA_MARGIN: f64 = 40.;

/// 크기를 두는 곳
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SizeStore {
    /// `managedWindowSizes`의 창 이름
    Map(&'static str),
    /// 이 창만 쓰는 설정 두 칸
    Fields(&'static str, &'static str),
    /// 설정 두 칸에서 읽기만 한다 (창이 스스로 저장한다)
    ReadOnly(&'static str, &'static str),
    /// 크기를 바꿀 수 없는 창
    Fixed,
}

/// 저장한 크기. 한쪽만 있으면 나머지는 `None`이다.
pub fn stored(values: &Map<String, Value>, store: SizeStore) -> (Option<f64>, Option<f64>) {
    let read = |v: Option<&Value>| {
        v.and_then(Value::as_f64)
            .filter(|n| n.is_finite() && *n > 0.)
    };
    match store {
        SizeStore::Map(name) => {
            let size = values.get(SIZES_KEY).and_then(|v| v.get(name));
            (
                read(size.and_then(|v| v.get("width"))),
                read(size.and_then(|v| v.get("height"))),
            )
        }
        SizeStore::Fields(w, h) | SizeStore::ReadOnly(w, h) => {
            (read(values.get(w)), read(values.get(h)))
        }
        SizeStore::Fixed => (None, None),
    }
}

/// 이 크기를 저장하려면 바꿀 설정 (키, 값).
pub fn patch(
    values: &Map<String, Value>,
    store: SizeStore,
    (w, h): (f64, f64),
) -> Vec<(&'static str, Value)> {
    let (w, h) = (w.round() as i64, h.round() as i64);
    match store {
        SizeStore::Map(name) => {
            let mut map = values
                .get(SIZES_KEY)
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            map.insert(name.into(), json!({"width": w, "height": h}));
            vec![(SIZES_KEY, Value::Object(map))]
        }
        SizeStore::Fields(wk, hk) => vec![(wk, json!(w)), (hk, json!(h))],
        SizeStore::ReadOnly(..) | SizeStore::Fixed => Vec::new(),
    }
}

/// 따로 정하지 않은 창의 최소 크기
pub fn default_min((w, h): (f64, f64)) -> (f64, f64) {
    (w.min(400.), h.min(300.))
}

/// 최소 크기와 작업 영역에 맞춘 크기. 화면이 최소 크기보다 작으면 화면에 맞춘다.
pub fn fit(size: (f64, f64), min: (f64, f64), work: (f64, f64)) -> (f64, f64) {
    let one = |v: f64, min: f64, work: f64| {
        let max = (work.floor() - WORK_AREA_MARGIN).max(1.);
        v.min(max).max(min.min(max))
    };
    (one(size.0, min.0, work.0), one(size.1, min.1, work.1))
}

/// `over` 가운데에 놓되 작업 영역 안에 둔다.
pub fn center_over(size: Size, over: Rect, work: Rect) -> (i32, i32) {
    let one = |at: i32, len: i32, size: i32, min: i32, span: i32| {
        (at + (len - size) / 2).clamp(min, min + (span - size).max(0))
    };
    (
        one(over.x, over.width, size.width, work.x, work.width),
        one(over.y, over.height, size.height, work.y, work.height),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sizes_are_kept_per_window() {
        let mut values = Map::new();
        let diary = SizeStore::Map("diary");
        assert_eq!(stored(&values, diary), (None, None));
        for (store, size) in [
            (diary, (1000.4, 700.)),
            (SizeStore::Map("trade"), (450., 600.)),
            (SizeStore::Fields("w", "h"), (520., 560.)),
            (SizeStore::ReadOnly("a", "b"), (1., 1.)),
        ] {
            for (k, v) in patch(&values, store, size) {
                values.insert(k.into(), v);
            }
        }
        assert_eq!(stored(&values, diary), (Some(1000.), Some(700.)));
        assert_eq!(
            stored(&values, SizeStore::Fields("w", "h")),
            (Some(520.), Some(560.))
        );
        assert!(!values.contains_key("a"));
        values.insert("w".into(), json!(0));
        assert_eq!(stored(&values, SizeStore::Fields("w", "h")).0, None);
    }

    #[test]
    fn fits_the_work_area() {
        let work = (1920., 1040.);
        assert_eq!(fit((3000., 100.), (400., 300.), work), (1880., 300.));
        assert_eq!(fit((900., 900.), (800., 600.), (640., 480.)), (600., 440.));
        let area = Rect::new(0, 0, 1920, 1040);
        let size = Size::new(800, 600);
        assert_eq!(
            center_over(size, Rect::new(1600, 800, 1280, 720), area),
            (1120, 440)
        );
        assert_eq!(center_over(size, area, area), (560, 220));
    }
}
