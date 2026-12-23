//! 콘텐츠별 필요 명중 (설계 `docs/talesdb-features.md` 3-1).
//!
//! 기능 계약
//! - 자료(`assets/data/hit_grounds.json`)는 묶음별, 묶음 안에서는 필요 명중이 낮은 순이다. 확인되지 않은 줄에는 `verify`를 적는다.
//! - 판정: 최솟값보다 낮으면 부족, 최댓값 이상이면 충분, 그 사이면 최댓값까지 남은 양을 알린다.

use serde_json::Value;

const JSON: &str = include_str!("../../../../assets/data/hit_grounds.json");

#[derive(Clone, Debug, PartialEq)]
pub struct HitGround {
    pub group: String,
    pub name: String,
    pub min: u32,
    pub max: u32,
    /// 다른 자료와 값이 달라 게임에서 확인해야 한다
    pub verify: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Judge {
    /// 최솟값까지 모자란 양
    Short(u32),
    /// 최댓값까지 남은 양
    Near(u32),
    Enough,
}

impl HitGround {
    pub fn judge(&self, hit: u32) -> Judge {
        if hit >= self.max {
            Judge::Enough
        } else if hit < self.min {
            Judge::Short(self.min - hit)
        } else {
            Judge::Near(self.max - hit)
        }
    }

    /// `1,350~1,400`, 같으면 `1,700`
    pub fn range_text(&self) -> String {
        let n = |v: u32| super::locale(f64::from(v));
        if self.min == self.max {
            n(self.min)
        } else {
            format!("{}~{}", n(self.min), n(self.max))
        }
    }
}

impl Judge {
    pub fn text(self) -> String {
        match self {
            Judge::Short(n) => format!("{} 부족", super::locale(f64::from(n))),
            Judge::Near(n) => format!("{} 더 있으면 충분", super::locale(f64::from(n))),
            Judge::Enough => "충분".into(),
        }
    }
}

pub fn grounds() -> Vec<HitGround> {
    let list: Vec<Value> = serde_json::from_str(JSON).expect("hit_grounds.json");
    let text = |v: &Value, k: &str| v[k].as_str().expect("글 칸").to_string();
    let number = |v: &Value, k: &str| v[k].as_u64().expect("숫자 칸") as u32;
    list.iter()
        .map(|v| HitGround {
            group: text(v, "group"),
            name: text(v, "name"),
            min: number(v, "min"),
            max: number(v, "max"),
            verify: v["verify"].as_bool().unwrap_or(false),
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn judges_at_the_edges() {
        let g = HitGround {
            group: String::new(),
            name: String::new(),
            min: 2300,
            max: 2350,
            verify: false,
        };
        assert_eq!(g.judge(2299), Judge::Short(1));
        assert_eq!(g.judge(2300), Judge::Near(50));
        assert_eq!(g.judge(2349).text(), "1 더 있으면 충분");
        assert_eq!(g.judge(2350), Judge::Enough);
        assert_eq!(g.judge(0).text(), "2,300 부족");
        assert_eq!(g.range_text(), "2,300~2,350");
        let one = HitGround { min: 2350, ..g };
        assert_eq!(one.judge(2349), Judge::Short(1));
        assert_eq!(one.range_text(), "2,350");
    }

    #[test]
    fn data_is_grouped_and_sorted() {
        let all = grounds();
        assert_eq!(all.len(), 35);
        let mut seen: Vec<&str> = Vec::new();
        for (i, g) in all.iter().enumerate() {
            assert!(g.min > 0 && g.min <= g.max, "{}", g.name);
            if i > 0 && all[i - 1].group == g.group {
                assert!(all[i - 1].min <= g.min, "{}", g.name);
            } else {
                assert!(
                    !seen.contains(&g.group.as_str()),
                    "{} 묶음이 갈라짐",
                    g.group
                );
                seen.push(&g.group);
            }
        }
        let verify: Vec<_> = all.iter().filter(|g| g.verify).map(|g| &g.name).collect();
        assert_eq!(verify, ["시오칸하임 오딘"]);
    }
}
