//! 게임 화면 알림 네 묶음의 자리 (기존 `shared/notificationLayout.ts`, `game-overlay/notification-layout.ts`).
//!
//! 기능 계약
//! - `notificationPositions`는 네 묶음 값을 모두 가진다. 값은 기본(`"default"`), 아홉 구역(`"top-left"` 등),
//!   게임 창 안 자리(`{left, top}`, 논리 픽셀) 중 하나다. 모양이 다르면 모두 기본으로 본다.
//! - 게임 창 안 자리는 240×64 카드의 왼쪽 위다. 묶음마다 그 카드의 가운데나 왼쪽 위에 실제 알림을 맞춘다.
//! - 구역은 가장자리에서 12 떨어진다.
//! - 편집 카드(300×64)는 가장자리 12 안에서만 움직이고, "모서리 맞춤"이면 가장자리와 다른 카드에 맞춘다.

use serde_json::{Map, Value, json};

use crate::geometry::{Rect, Size};
use crate::snap::{SNAP_DISTANCE, snap};

pub const KEY: &str = "notificationPositions";
pub const EDIT_CARD: Size = Size::new(300, 64);
const MARGIN: i32 = 12;
/// 저장한 자리를 실제 알림에 맞출 때 기준 카드
const POINT_CARD: (f32, f32) = (240., 64.);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Group {
    /// 기믹·퀘스트·정수·발판처럼 화면 가운데 뜨는 알림
    Center,
    Buff,
    Hunting,
    Toast,
}

impl Group {
    pub const ALL: [Group; 4] = [Group::Center, Group::Buff, Group::Hunting, Group::Toast];

    pub fn key(self) -> &'static str {
        match self {
            Group::Center => "center",
            Group::Buff => "buff",
            Group::Hunting => "hunting",
            Group::Toast => "toast",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Group::Center => "게임 진행 알림",
            Group::Buff => "버프 만료 알림",
            Group::Hunting => "입장·사냥 안내",
            Group::Toast => "독 알림",
        }
    }
}

/// 한 방향에서 맞추는 쪽
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Align {
    #[default]
    Start,
    Center,
    End,
}

/// 한 방향의 자리: 알림의 `align` 쪽을 `at`(논리 픽셀)에 맞춘다.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Axis {
    pub align: Align,
    pub at: f32,
}

impl Axis {
    /// 길이 `len`인 상자를 놓을 시작점
    pub fn start(self, len: f32) -> f32 {
        match self.align {
            Align::Start => self.at,
            Align::Center => self.at - len / 2.,
            Align::End => self.at - len,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Spot {
    #[default]
    Default,
    /// 아홉 구역 (가로, 세로)
    Anchor(Align, Align),
    Point {
        left: f64,
        top: f64,
    },
}

const COLUMNS: [(&str, &str, Align); 3] = [
    ("left", "왼쪽", Align::Start),
    ("center", "가운데", Align::Center),
    ("right", "오른쪽", Align::End),
];
const ROWS: [(&str, &str, Align); 3] = [
    ("top", "상단", Align::Start),
    ("middle", "중앙", Align::Center),
    ("bottom", "하단", Align::End),
];

impl Spot {
    fn parse(value: &Value) -> Option<Self> {
        match value {
            Value::String(s) if s == "default" => Some(Self::Default),
            Value::String(s) => {
                let (row, column) = s.split_once('-')?;
                let x = COLUMNS.iter().find(|c| c.0 == column)?.2;
                let y = ROWS.iter().find(|r| r.0 == row)?.2;
                Some(Self::Anchor(x, y))
            }
            Value::Object(p) => {
                let read = |k| p.get(k).and_then(Value::as_f64).filter(|v| v.is_finite());
                Some(Self::Point {
                    left: read("left")?,
                    top: read("top")?,
                })
            }
            _ => None,
        }
    }

    fn to_json(self) -> Value {
        match self {
            Self::Default => json!("default"),
            Self::Anchor(x, y) => {
                let column = COLUMNS.iter().find(|c| c.2 == x).map_or("", |c| c.0);
                let row = ROWS.iter().find(|r| r.2 == y).map_or("", |r| r.0);
                json!(format!("{row}-{column}"))
            }
            Self::Point { left, top } => json!({"left": left, "top": top}),
        }
    }

    /// 편집 카드에 보이는 자리 글
    pub fn badge(self) -> String {
        match self {
            Self::Default => "📍 기본 위치".into(),
            Self::Anchor(Align::Center, Align::Center) => "📍 정가운데".into(),
            Self::Anchor(x, y) => {
                let column = COLUMNS.iter().find(|c| c.2 == x).map_or("", |c| c.1);
                let row = ROWS.iter().find(|r| r.2 == y).map_or("", |r| r.1);
                format!("📍 {row} {column}")
            }
            Self::Point { left, top } => {
                format!("📍 X: {}, Y: {}", left.round(), top.round())
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Positions([Spot; 4]);

impl Positions {
    pub fn parse(value: Option<&Value>) -> Self {
        Self::read(value).unwrap_or_default()
    }

    fn read(value: Option<&Value>) -> Option<Self> {
        let map = value?.as_object().filter(|m| m.len() == 4)?;
        let mut spots = [Spot::Default; 4];
        for (spot, group) in spots.iter_mut().zip(Group::ALL) {
            *spot = Spot::parse(map.get(group.key())?)?;
        }
        Some(Self(spots))
    }

    pub fn to_json(self) -> Value {
        let map: Map<String, Value> = Group::ALL
            .into_iter()
            .map(|g| (g.key().to_string(), self.get(g).to_json()))
            .collect();
        Value::Object(map)
    }

    pub fn get(self, group: Group) -> Spot {
        self.0[group as usize]
    }

    pub fn set(&mut self, group: Group, spot: Spot) {
        self.0[group as usize] = spot;
    }
}

/// 실제 알림을 맞출 자리 (가로, 세로). 기본이면 `None`이고 알림마다 원래 자리를 쓴다.
pub fn place(group: Group, spot: Spot, view: (f32, f32)) -> Option<(Axis, Axis)> {
    match spot {
        Spot::Default => None,
        Spot::Anchor(x, y) => {
            let axis = |align, len: f32| Axis {
                align,
                at: match align {
                    Align::Start => MARGIN as f32,
                    Align::Center => len / 2.,
                    Align::End => len - MARGIN as f32,
                },
            };
            Some((axis(x, view.0), axis(y, view.1)))
        }
        Spot::Point { left, top } => {
            let axis = |centered: bool, at: f64, card: f32| {
                let at = at as f32;
                if centered {
                    Axis {
                        align: Align::Center,
                        at: at + card / 2.,
                    }
                } else {
                    Axis {
                        align: Align::Start,
                        at,
                    }
                }
            };
            let wide = matches!(group, Group::Center | Group::Buff);
            let tall = matches!(group, Group::Center | Group::Toast);
            Some((
                axis(wide, left, POINT_CARD.0),
                axis(tall, top, POINT_CARD.1),
            ))
        }
    }
}

/// 편집 카드의 왼쪽 위
pub fn edit_card(group: Group, spot: Spot, view: (f32, f32)) -> (i32, i32) {
    let (w, h) = view;
    let (cw, ch) = (EDIT_CARD.width as f32, EDIT_CARD.height as f32);
    let (x, y) = match (spot, place(group, spot, view)) {
        (Spot::Point { left, top }, _) => (left as f32, top as f32),
        (_, Some((x, y))) => (x.start(cw), y.start(ch)),
        _ => match group {
            Group::Center => (w / 2. - cw / 2., h * 0.42 - ch / 2.),
            Group::Buff => (w / 2. - cw / 2., h * 0.28 - ch / 2.),
            Group::Hunting => ((w - cw - 24.).max(MARGIN as f32), 90.),
            Group::Toast => ((w - cw - 31.).max(MARGIN as f32), h * 0.666 - ch / 2.),
        },
    };
    (x.round() as i32, y.round() as i32)
}

/// 편집 카드를 끈 자리와 맞춘 기준선 (세로선 x, 가로선 y)
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dragged {
    pub left: i32,
    pub top: i32,
    pub guide_x: Option<i32>,
    pub guide_y: Option<i32>,
}

/// 편집 카드를 `to`로 끈다. `peers`는 다른 편집 카드의 왼쪽 위다.
pub fn drag(to: (i32, i32), peers: &[(i32, i32)], view: (f32, f32), align: bool) -> Dragged {
    let card = |(x, y): (i32, i32)| Rect::new(x, y, EDIT_CARD.width, EDIT_CARD.height);
    let area = Rect::new(
        MARGIN,
        MARGIN,
        (view.0 as i32 - MARGIN * 2).max(EDIT_CARD.width),
        (view.1 as i32 - MARGIN * 2).max(EDIT_CARD.height),
    );
    let left = to.0.clamp(area.x, area.right() - EDIT_CARD.width);
    let top = to.1.clamp(area.y, area.bottom() - EDIT_CARD.height);
    if !align {
        return Dragged {
            left,
            top,
            guide_x: None,
            guide_y: None,
        };
    }
    let peers: Vec<Rect> = peers.iter().copied().map(card).collect();
    let s = snap(card((left, top)), &peers, area, SNAP_DISTANCE);
    Dragged {
        left: s.x,
        top: s.y,
        guide_x: s.guide_x,
        guide_y: s.guide_y,
    }
}

/// 같은 자리에 겹친 게임 진행 알림 중 보일 하나 (기존 `notification-priority.ts`).
/// `(열쇠, 차례, 나타난 시각)` 중 차례가 높은 것, 같으면 나중에 나타난 것. 가려진 알림은 숨기기만 하고
/// 시간·소리·기록은 그대로 진행한다(대기열에 쌓거나 나중에 다시 보이지 않는다).
pub fn center_winner<K: Copy>(candidates: &[(K, u8, i64)]) -> Option<K> {
    candidates
        .iter()
        .enumerate()
        .max_by_key(|(i, (_, priority, since))| (*priority, *since, *i))
        .map(|(_, (key, _, _))| *key)
}

#[cfg(test)]
mod tests {
    use super::*;

    const VIEW: (f32, f32) = (1280., 720.);

    #[test]
    fn reads_only_the_full_shape() {
        let value = json!({
            "center": "default",
            "buff": "top-center",
            "hunting": {"left": 30, "top": 40.5},
            "toast": "bottom-right",
        });
        let p = Positions::parse(Some(&value));
        assert_eq!(
            p.get(Group::Buff),
            Spot::Anchor(Align::Center, Align::Start)
        );
        assert_eq!(
            p.get(Group::Hunting),
            Spot::Point {
                left: 30.,
                top: 40.5
            }
        );
        assert_eq!(Positions::parse(Some(&p.to_json())), p);
        for bad in [
            json!({"center": "default"}),
            json!({"center": "default", "buff": "top", "hunting": "default", "toast": "default"}),
            json!({"center": "default", "buff": {"left": 1}, "hunting": "default", "toast": "default"}),
            json!("default"),
        ] {
            assert_eq!(Positions::parse(Some(&bad)), Positions::default());
        }
        assert_eq!(Positions::parse(None), Positions::default());
    }

    #[test]
    fn places_each_group() {
        let point = Spot::Point {
            left: 100.,
            top: 50.,
        };
        let starts = |g| {
            let (x, y) = place(g, point, VIEW).unwrap();
            (x.start(0.), y.start(0.))
        };
        assert_eq!(starts(Group::Center), (220., 82.));
        assert_eq!(starts(Group::Buff), (220., 50.));
        assert_eq!(starts(Group::Hunting), (100., 50.));
        assert_eq!(starts(Group::Toast), (100., 82.));
        assert_eq!(place(Group::Toast, Spot::Default, VIEW), None);
        // 구역은 알림 크기와 관계없이 가장자리에서 12
        let (x, y) = place(Group::Toast, Spot::Anchor(Align::End, Align::Start), VIEW).unwrap();
        assert_eq!((x.start(340.), y.start(100.)), (928., 12.));
    }

    #[test]
    fn edit_cards_and_badges() {
        let at = |g| edit_card(g, Spot::Default, VIEW);
        assert_eq!(at(Group::Center), (490, 270));
        assert_eq!(at(Group::Buff), (490, 170));
        assert_eq!(at(Group::Hunting), (956, 90));
        assert_eq!(at(Group::Toast), (949, 448));
        assert_eq!(
            edit_card(Group::Buff, Spot::Anchor(Align::Start, Align::Center), VIEW),
            (12, 328)
        );
        assert_eq!(Spot::Default.badge(), "📍 기본 위치");
        assert_eq!(
            Spot::Anchor(Align::Start, Align::End).badge(),
            "📍 하단 왼쪽"
        );
        assert_eq!(
            Spot::Anchor(Align::Center, Align::Center).badge(),
            "📍 정가운데"
        );
        assert_eq!(
            Spot::Point {
                left: 10.4,
                top: 20.
            }
            .badge(),
            "📍 X: 10, Y: 20"
        );
    }

    #[test]
    fn dragging_stays_inside_and_aligns() {
        let free = drag((-50, 5_000), &[], VIEW, false);
        assert_eq!((free.left, free.top), (12, 644));
        assert_eq!((free.guide_x, free.guide_y), (None, None));
        // 다른 카드의 왼쪽 변에 맞춘다.
        let near = drag((505, 240), &[(500, 170)], VIEW, true);
        assert_eq!((near.left, near.guide_x), (500, Some(500)));
        assert_eq!(drag((505, 240), &[(500, 170)], VIEW, false).left, 505);
        // 게임 창이 카드보다 작아도 멈추지 않는다.
        assert_eq!(drag((500, 500), &[], (100., 50.), true).left, 12);
    }

    #[test]
    fn center_winner_prefers_priority_then_newest() {
        assert_eq!(center_winner::<u8>(&[]), None);
        assert_eq!(
            center_winner(&[(1, 1, 500), (2, 3, 100), (3, 2, 900)]),
            Some(2)
        );
        assert_eq!(center_winner(&[(1, 3, 100), (2, 3, 200)]), Some(2));
        assert_eq!(center_winner(&[(1, 1, 100), (2, 1, 100)]), Some(2));
    }
}
