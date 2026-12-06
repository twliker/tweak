//! 루미나의 회랑 지도 그림 읽기 (기존 `renderer/lumina-corridor.ts`의 그림 분석).
//!
//! 기능 계약
//! - 밝고 무채색인 픽셀로 네모 테두리(노드)를 찾고, 간격 후보마다 10×5 격자를 맞춰 가장 잘 맞는 격자로 노드 자리를 정한다.
//!   맞춘 노드가 20개 이상이면 그 노드 자리와 직선 맞춤(행·열 번호 → 좌표)으로 나머지를 채우고, 아니면 기본 격자(114, 121, 간격 50)를 쓴다.
//! - 두 노드 사이 띠에서 어둡고 무채색인 픽셀 비율로 점선 연결(가로·세로·대각선)을 정한다.
//! - 노드 가운데 마름모 영역을 미션 그림(밝은 것·흐린 것)과 색 차이로 비교해 가장 가까운 미션을 고른다(±1픽셀 흔들어 본다).
//! - 숫자 규칙은 기존과 같다(`Math.round`·`Math.hypot`·정렬 순서 포함).

use std::collections::HashMap;

use super::js_round;
use super::lumina::{COLS, Connections, Edge, MISSIONS, ROWS};

/// RGBA 8비트 그림
#[derive(Clone, Debug)]
pub struct Rgba {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl Rgba {
    fn rgb(&self, x: usize, y: usize) -> (f64, f64, f64) {
        let o = (y * self.width + x) * 4;
        (
            self.data[o] as f64,
            self.data[o + 1] as f64,
            self.data[o + 2] as f64,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

/// V8 `Math.hypot` (두 값)
pub fn js_hypot(a: f64, b: f64) -> f64 {
    let (a, b) = (a.abs(), b.abs());
    if a.is_infinite() || b.is_infinite() {
        return f64::INFINITY;
    }
    if a.is_nan() || b.is_nan() {
        return f64::NAN;
    }
    let max = a.max(b);
    if max == 0.0 {
        return 0.0;
    }
    let mut sum = 0.0;
    let mut compensation = 0.0;
    for v in [a, b] {
        let n = v / max;
        let summand = n * n - compensation;
        let preliminary = sum + summand;
        compensation = (preliminary - sum) - summand;
        sum = preliminary;
    }
    sum.sqrt() * max
}

fn stats(r: f64, g: f64, b: f64) -> (f64, f64) {
    let luma = r * 0.299 + g * 0.587 + b * 0.114;
    let chroma = r.max(g).max(b) - r.min(g).min(b);
    (luma, chroma)
}

#[derive(Clone, Copy, Debug)]
struct Component {
    x: f64,
    y: f64,
    size: f64,
    count: f64,
    quality: f64,
}

fn components(img: &Rgba) -> Vec<Component> {
    let (w, h) = (img.width, img.height);
    let len = w * h;
    let mask: Vec<bool> = (0..len)
        .map(|i| {
            let (r, g, b) = img.rgb(i % w, i / w);
            let (luma, chroma) = stats(r, g, b);
            luma >= 175.0 && chroma <= 34.0
        })
        .collect();
    let mut visited = vec![false; len];
    let mut queue = vec![0usize; len];
    let wi = w as i64;
    let neighbors = [-wi - 1, -wi, -wi + 1, -1, 1, wi - 1, wi, wi + 1];
    let mut out = Vec::new();
    for start in 0..len {
        if !mask[start] || visited[start] {
            continue;
        }
        let (mut head, mut tail, mut count) = (0, 0, 0usize);
        let (mut min_x, mut min_y, mut max_x, mut max_y) = (w, h, 0, 0);
        queue[tail] = start;
        tail += 1;
        visited[start] = true;
        while head < tail {
            let cur = queue[head];
            head += 1;
            let (x, y) = (cur % w, cur / w);
            count += 1;
            min_x = min_x.min(x);
            max_x = max_x.max(x);
            min_y = min_y.min(y);
            max_y = max_y.max(y);
            for d in neighbors {
                let next = cur as i64 + d;
                if next < 0 || next >= len as i64 {
                    continue;
                }
                let next = next as usize;
                if visited[next] || !mask[next] {
                    continue;
                }
                let (nx, ny) = (next % w, next / w);
                if nx.abs_diff(x) > 1 || ny.abs_diff(y) > 1 {
                    continue;
                }
                visited[next] = true;
                queue[tail] = next;
                tail += 1;
            }
        }
        let cw = (max_x - min_x + 1) as f64;
        let ch = (max_y - min_y + 1) as f64;
        let aspect = cw / ch;
        let count = count as f64;
        let density = count / (2.0 * (cw + ch)).max(1.0);
        if (13.0..=74.0).contains(&cw)
            && (13.0..=74.0).contains(&ch)
            && (0.68..=1.46).contains(&aspect)
            && count >= 24.0
            && count <= cw * ch * 0.82
            && density >= 0.34
        {
            out.push(Component {
                x: (min_x + max_x) as f64 / 2.0,
                y: (min_y + max_y) as f64 / 2.0,
                size: (cw + ch) / 2.0,
                count,
                quality: (density / 1.7).clamp(0.0, 1.0),
            });
        }
    }
    // 겹치는 것은 큰 것만
    let mut sorted = out;
    sorted.sort_by(|a, b| {
        (b.count * b.quality)
            .partial_cmp(&(a.count * a.quality))
            .unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut kept: Vec<Component> = Vec::new();
    for c in sorted {
        let dup = kept
            .iter()
            .any(|o| js_hypot(c.x - o.x, c.y - o.y) < c.size.min(o.size) * 0.3);
        if !dup {
            kept.push(c);
        }
    }
    kept
}

fn linear_fit(samples: &[(f64, f64)]) -> (f64, f64) {
    if samples.is_empty() {
        return (0.0, 0.0);
    }
    let (mut si, mut sv, mut sii, mut sp) = (0.0, 0.0, 0.0, 0.0);
    for &(i, v) in samples {
        si += i;
        sv += v;
        sii += i * i;
        sp += i * v;
    }
    let n = samples.len() as f64;
    let den = n * sii - si * si;
    if den.abs() < 0.0001 {
        return (sv / n, 0.0);
    }
    let slope = (n * sp - si * sv) / den;
    ((sv - slope * si) / n, slope)
}

/// 노드 자리 [단계][칸] (`detectGrid`)
pub fn detect_grid(img: &Rgba) -> [[Point; COLS]; ROWS] {
    let comps = components(img);
    const CELL: f64 = 10.0;
    let mut cells: HashMap<(i64, i64), Vec<usize>> = HashMap::new();
    for (i, p) in comps.iter().enumerate() {
        let key = ((p.x / CELL).floor() as i64, (p.y / CELL).floor() as i64);
        cells.entry(key).or_default().push(i);
    }
    let find_near = |x: f64, y: f64, tol: f64, size: f64| -> Option<usize> {
        let range = (tol / CELL).ceil() as i64;
        let (bx, by) = ((x / CELL).floor() as i64, (y / CELL).floor() as i64);
        let mut best = None;
        let mut best_d = f64::INFINITY;
        for oy in -range..=range {
            for ox in -range..=range {
                let Some(bucket) = cells.get(&(bx + ox, by + oy)) else {
                    continue;
                };
                for &i in bucket {
                    let pt = &comps[i];
                    if size != 0.0 && (pt.size < size * 0.58 || pt.size > size * 1.62) {
                        continue;
                    }
                    let d = js_hypot(pt.x - x, pt.y - y);
                    if d <= tol && d < best_d {
                        best = Some(i);
                        best_d = d;
                    }
                }
            }
        }
        best
    };

    // (점수, [(단계, 칸, 노드)], 간격)
    type Candidate = (f64, Vec<(usize, usize, usize)>, f64);
    let mut best: Option<Candidate> = None;
    for origin in &comps {
        let mut spacings: Vec<f64> = Vec::new();
        let add = |v: f64, list: &mut Vec<f64>| {
            let v = js_round(v * 4.0) / 4.0;
            if !list.contains(&v) {
                list.push(v);
            }
        };
        for k in [1.06, 1.14, 1.22, 1.3] {
            add(origin.size * k, &mut spacings);
        }
        for other in &comps {
            let dx = other.x - origin.x;
            if dx < origin.size * 0.82 || dx > origin.size * 1.52 {
                continue;
            }
            if (other.y - origin.y).abs() > origin.size * 0.24 {
                continue;
            }
            add(dx, &mut spacings);
        }
        for spacing in spacings {
            if !(16.0..=88.0).contains(&spacing) {
                continue;
            }
            let tol = (spacing * 0.16).max(3.2);
            let mut matches = Vec::new();
            for row in 0..ROWS {
                for col in 0..COLS {
                    if let Some(i) = find_near(
                        origin.x + col as f64 * spacing,
                        origin.y + row as f64 * spacing,
                        tol,
                        origin.size,
                    ) {
                        matches.push((row, col, i));
                    }
                }
            }
            let mut rows_seen = [false; ROWS];
            let mut cols_seen = [false; COLS];
            for &(r, c, _) in &matches {
                rows_seen[r] = true;
                cols_seen[c] = true;
            }
            let rc = rows_seen.iter().filter(|b| **b).count() as f64;
            let cc = cols_seen.iter().filter(|b| **b).count() as f64;
            let score = matches.len() as f64 + rc * 1.6 + cc * 1.3;
            if best.as_ref().is_none_or(|(s, _, _)| score > *s) {
                best = Some((score, matches, spacing));
            }
        }
    }

    let (mut start_x, mut start_y, mut step_x, mut step_y) = (114.0, 121.0, 50.0, 50.0);
    let mut matched: HashMap<(usize, usize), Point> = HashMap::new();
    if let Some((_, matches, spacing)) = best.filter(|(_, m, _)| m.len() >= 20) {
        let xs: Vec<(f64, f64)> = matches
            .iter()
            .map(|&(_, c, i)| (c as f64, comps[i].x))
            .collect();
        let ys: Vec<(f64, f64)> = matches
            .iter()
            .map(|&(r, _, i)| (r as f64, comps[i].y))
            .collect();
        let (ix, sx) = linear_fit(&xs);
        let (iy, sy) = linear_fit(&ys);
        // `slope || spacing`
        step_x = if sx == 0.0 || sx.is_nan() {
            spacing
        } else {
            sx
        };
        step_y = if sy == 0.0 || sy.is_nan() {
            spacing
        } else {
            sy
        };
        start_x = ix;
        start_y = iy;
        for (r, c, i) in matches {
            matched.insert(
                (r, c),
                Point {
                    x: comps[i].x,
                    y: comps[i].y,
                },
            );
        }
    }
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            matched.get(&(r, c)).copied().unwrap_or(Point {
                x: js_round(start_x + c as f64 * step_x),
                y: js_round(start_y + r as f64 * step_y),
            })
        })
    })
}

fn band(
    line: &impl Fn(f64, f64) -> bool,
    a: Point,
    b: Point,
    from: f64,
    to: f64,
    half: f64,
) -> (usize, f64) {
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let len = js_hypot(dx, dy);
    let (nx, ny) = if len != 0.0 {
        (-dy / len, dx / len)
    } else {
        (0.0, 0.0)
    };
    let samples = (len * (to - from)).ceil().max(3.0) as i64;
    let radius = js_round(half).max(1.0) as i64;
    let (mut dark, mut total) = (0usize, 0usize);
    for index in 0..=samples {
        let t = from + (to - from) * index as f64 / samples as f64;
        let (x, y) = (a.x + dx * t, a.y + dy * t);
        for offset in -radius..=radius {
            total += 1;
            let o = offset as f64;
            if line(x + nx * o, y + ny * o) {
                dark += 1;
            }
        }
    }
    let density = if total > 0 {
        dark as f64 / total as f64
    } else {
        0.0
    };
    (dark, density)
}

/// 점선 연결 (`detectConnections`, 간격은 기존처럼 50으로 본다)
pub fn detect_connections(img: &Rgba, p: &[[Point; COLS]; ROWS]) -> Connections {
    let line = |x: f64, y: f64| {
        let (px, py) = (js_round(x), js_round(y));
        if px < 0.0 || py < 0.0 || px >= img.width as f64 || py >= img.height as f64 {
            return false;
        }
        let (r, g, b) = img.rgb(px as usize, py as usize);
        let (luma, chroma) = stats(r, g, b);
        luma < 182.0 && chroma < 54.0
    };
    const SPACING: f64 = 50.0;
    let mut c = Connections::default();
    for r in 0..ROWS {
        for col in 0..COLS - 1 {
            let (dark, density) =
                band(&line, p[r][col], p[r][col + 1], 0.43, 0.57, SPACING * 0.055);
            c.horizontal[r][col] = dark >= 1 && density >= 0.045;
        }
    }
    let min_diag = js_round(SPACING * 0.13).max(2.0) as usize;
    for r in 0..ROWS - 1 {
        for col in 0..COLS {
            if col < COLS - 1 {
                let (dark, density) = band(
                    &line,
                    p[r][col],
                    p[r + 1][col + 1],
                    0.26,
                    0.74,
                    SPACING * 0.04,
                );
                c.down_right[r][col] = dark >= min_diag && density >= 0.05;
            }
            if col > 0 {
                let (dark, density) = band(
                    &line,
                    p[r][col],
                    p[r + 1][col - 1],
                    0.26,
                    0.74,
                    SPACING * 0.04,
                );
                c.down_left[r][col] = dark >= min_diag && density >= 0.05;
            }
        }
    }
    for r in 0..ROWS - 1 {
        for col in 0..COLS {
            let (dark, density) =
                band(&line, p[r][col], p[r + 1][col], 0.43, 0.57, SPACING * 0.055);
            c.vertical[r][col] = dark >= 1 && density >= 0.045;
        }
    }
    c
}

/// 미션 그림 (밝은 것, 흐린 것). [`MISSIONS`] 순서.
pub struct Templates {
    pub bright: Vec<Option<Rgba>>,
    pub dimmed: Vec<Option<Rgba>>,
}

fn template_diff(img: &Rgba, pt: Point, t: &Rgba, step: f64, radius: i64) -> f64 {
    let (tw, th) = (t.width as i64, t.height as i64);
    let (tcx, tcy) = (tw / 2, th / 2);
    let (sx, sy) = (tw as f64 / step, th as f64 / step);
    let mut best = f64::INFINITY;
    for oy in -1..=1i64 {
        for ox in -1..=1i64 {
            let (mut total, mut weights) = (0.0, 0.0);
            for dy in -radius..=radius {
                for dx in -radius..=radius {
                    let dist = dx.abs() + dy.abs();
                    if dist > radius {
                        continue;
                    }
                    let nx = js_round(pt.x + ox as f64 + dx as f64);
                    let ny = js_round(pt.y + oy as f64 + dy as f64);
                    if nx < 0.0 || nx >= img.width as f64 || ny < 0.0 || ny >= img.height as f64 {
                        continue;
                    }
                    let tx = tcx + js_round(dx as f64 * sx) as i64;
                    let ty = tcy + js_round(dy as f64 * sy) as i64;
                    if tx < 0 || tx >= tw || ty < 0 || ty >= th {
                        continue;
                    }
                    let (tr, tg, tb) = t.rgb(tx as usize, ty as usize);
                    let (cr, cg, cb) = img.rgb(nx as usize, ny as usize);
                    let (dr, dg, db) = (cr - tr, cg - tg, cb - tb);
                    let drb = ((cr - cb) - (tr - tb)) * 0.4;
                    let dgb = ((cg - cb) - (tg - tb)) * 0.5;
                    let diff = (dr * dr + dg * dg + db * db + drb * drb + dgb * dgb).sqrt();
                    let w_dist = 1.0 - (dist as f64 / radius as f64) * 0.5;
                    let t_chroma = tr.max(tg).max(tb) - tr.min(tg).min(tb);
                    let w_chroma = 1.0 + (t_chroma / 255.0) * 2.0;
                    let weight = w_dist * w_chroma;
                    total += diff * weight;
                    weights += weight;
                }
            }
            let avg = if weights != 0.0 {
                total / weights
            } else {
                f64::INFINITY
            };
            if avg < best {
                best = avg;
            }
        }
    }
    best
}

/// 칸마다 가장 가까운 미션 번호 (`matchMissions`, 고를 수 없으면 `None`)
pub fn match_missions(
    img: &Rgba,
    p: &[[Point; COLS]; ROWS],
    templates: &Templates,
) -> [[Option<usize>; COLS]; ROWS] {
    let step_x = (p[0][COLS - 1].x - p[0][0].x) / (COLS - 1) as f64;
    let step_y = (p[ROWS - 1][0].y - p[0][0].y) / (ROWS - 1) as f64;
    let step = ((step_x + step_y) / 2.0).clamp(20.0, 80.0);
    let radius = js_round(7.0 * (step / 44.0)).clamp(5.0, 10.0) as i64;
    std::array::from_fn(|r| {
        std::array::from_fn(|c| {
            let mut best = None;
            let mut best_diff = f64::INFINITY;
            for i in 0..MISSIONS.len() {
                let Some(t) = &templates.bright[i] else {
                    continue;
                };
                let mut diff = template_diff(img, p[r][c], t, step, radius);
                if let Some(d) = &templates.dimmed[i] {
                    let dd = template_diff(img, p[r][c], d, step, radius);
                    if dd < diff {
                        diff = dd;
                    }
                }
                if diff < best_diff {
                    best_diff = diff;
                    best = Some(i);
                }
            }
            best
        })
    })
}

/// 그림 좌표에서 누른 연결선 (기존 화면의 선 굵기 16, 노드 원 반지름 16을 따른다)
pub fn edge_at(p: &[[Point; COLS]; ROWS], x: f64, y: f64) -> Option<Edge> {
    const NODE_R: f64 = 16.0;
    const HALF: f64 = 8.0;
    if p.iter()
        .flatten()
        .any(|n| js_hypot(n.x - x, n.y - y) <= NODE_R)
    {
        return None;
    }
    let mut best = None;
    let mut best_d = HALF;
    for e in Edge::all() {
        let ((r1, c1), (r2, c2)) = e.ends();
        let (a, b) = (p[r1][c1], p[r2][c2]);
        let (dx, dy) = (b.x - a.x, b.y - a.y);
        let len2 = dx * dx + dy * dy;
        let t = if len2 == 0.0 {
            0.0
        } else {
            (((x - a.x) * dx + (y - a.y) * dy) / len2).clamp(0.0, 1.0)
        };
        let d = js_hypot(a.x + dx * t - x, a.y + dy * t - y);
        if d <= best_d {
            best_d = d;
            best = Some(e);
        }
    }
    best
}

/// 그림 하나를 읽은 결과
#[derive(Clone, Debug)]
pub struct Reading {
    pub points: [[Point; COLS]; ROWS],
    pub connections: Connections,
    pub missions: [[Option<usize>; COLS]; ROWS],
}

pub fn read(img: &Rgba, templates: &Templates) -> Reading {
    let points = detect_grid(img);
    Reading {
        connections: detect_connections(img, &points),
        missions: match_missions(img, &points, templates),
        points,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hypot_matches_v8_simple_values() {
        assert_eq!(js_hypot(3.0, 4.0), 5.0);
        assert_eq!(js_hypot(0.0, 0.0), 0.0);
        assert_eq!(js_hypot(-5.0, 12.0), 13.0);
    }

    #[test]
    fn blank_image_uses_default_grid() {
        let img = Rgba {
            width: 400,
            height: 640,
            data: vec![0; 400 * 640 * 4],
        };
        let p = detect_grid(&img);
        assert_eq!(p[0][0], Point { x: 114.0, y: 121.0 });
        assert_eq!(p[9][4], Point { x: 314.0, y: 571.0 });
        let none = Templates {
            bright: vec![None; 12],
            dimmed: vec![None; 12],
        };
        let r = read(&img, &none);
        assert!(r.missions.iter().flatten().all(Option::is_none));
        assert_eq!(edge_at(&p, 139.0, 121.0), Some(Edge::Horizontal(0, 0)));
        assert_eq!(edge_at(&p, 114.0, 121.0), None, "노드 위");
        assert_eq!(edge_at(&p, 114.0, 146.0), Some(Edge::Vertical(0, 0)));
        assert_eq!(edge_at(&p, 20.0, 20.0), None);
        // 검은 그림은 모든 띠가 "어두운 선"이다
        assert!(r.connections.horizontal.iter().flatten().all(|b| *b));
    }
}
