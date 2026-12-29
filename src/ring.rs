//! The fight rules know a level ring with straight walls around it. The
//! arenas of Tekken 4 have pillars, corners, steps and open sides. Find the
//! largest such ring on the ground where the fighters start.
use crate::book::Wall;
use anyhow::{Context, Result};
use glam::Vec2;
use serde_json::Value;

// The farthest wall from the middle of the ring.
const REACH: f32 = 10.;
// The ground is read on squares of this size.
const STEP: f32 = 0.2;
const SPAN: f32 = 14.;
const SIDE: usize = (2. * SPAN / STEP) as usize;
// Lower steps are part of the floor.
const LEDGE: f32 = 0.07;
// Four fighters start this far from the middle, 0.28 m thick.
const STARTS: [Vec2; 4] = [Vec2::new(-1.2, -0.8), Vec2::new(1.2, -0.8), Vec2::new(-1.2, 0.8), Vec2::new(1.2, 0.8)];
const PAIR: [Vec2; 2] = [Vec2::new(-1.02, 0.), Vec2::new(1.02, 0.)];
const ROOM: f32 = 0.45;

pub struct Ground {
    pub height: f32,
    pub walls: Vec<Wall>,
    pub solid: Vec<[f32; 4]>,
}

type Line = [Vec2; 2];

pub fn find(scene: &Value) -> Result<Ground> {
    let number = |v: &Value| v.as_f64().unwrap_or_default() as f32;
    let solid: Vec<[f32; 4]> =
        scene["t4_walls"].as_array().into_iter().flatten().map(|w| [0, 1, 2, 3].map(|k| number(&w[k]))).collect();
    let mut floor = vec![];
    for f in scene["t4_floor"].as_array().into_iter().flatten() {
        let n = [0, 1, 2].map(|k| number(&f["n"][k]));
        let corners: Vec<[f32; 3]> =
            f["v"].as_array().into_iter().flatten().map(|v| [0, 1, 2].map(|k| number(&v[k]))).collect();
        floor.push((n, corners));
    }
    let heights = heights(&floor);
    let height = heights[SIDE / 2 * SIDE + SIDE / 2].unwrap_or_default();
    let mut lines: Vec<Line> = solid.iter().map(|w| [Vec2::new(w[0], w[1]), Vec2::new(w[2], w[3])]).collect();
    if !floor.is_empty() {
        lines.extend(ledges(&heights, height).into_iter().map(|p| [p, p]));
    }
    let ring = largest(&lines).context("no room for a fight")?;
    // Real walls on the ring's edge answer a hit. Keep only those in reach.
    let solid = solid
        .into_iter()
        .filter(|w| {
            let line = [Vec2::new(w[0], w[1]), Vec2::new(w[2], w[3])];
            nearest(Vec2::ZERO, line).length() < REACH * 1.8
        })
        .collect();
    let edges = ring.iter().zip(ring.iter().cycle().skip(1));
    let walls = edges.map(|(&a, &b)| Wall { a: a.into(), b: b.into(), normal: inward(a, b).into() }).collect();
    Ok(Ground { height, walls, solid })
}

// The rings here run so that the left side of each edge is inside.
fn inward(a: Vec2, b: Vec2) -> Vec2 {
    (b - a).perp().normalize_or_zero()
}

fn cell(k: usize) -> Vec2 {
    Vec2::new((k / SIDE) as f32 + 0.5, (k % SIDE) as f32 + 0.5) * STEP - Vec2::splat(SPAN)
}

// The floor nearest to height zero under the middle of each square.
fn heights(floor: &[([f32; 3], Vec<[f32; 3]>)]) -> Vec<Option<f32>> {
    let mut out: Vec<Option<f32>> = vec![None; SIDE * SIDE];
    for (n, corners) in floor {
        if n[1].abs() < 0.3 || corners.len() < 3 {
            continue;
        }
        let flat: Vec<Vec2> = corners.iter().map(|c| Vec2::new(c[0], c[2])).collect();
        let lo = flat.iter().fold(Vec2::INFINITY, |a, &b| a.min(b));
        let hi = flat.iter().fold(Vec2::NEG_INFINITY, |a, &b| a.max(b));
        let slot = |v: f32| ((v + SPAN) / STEP).clamp(0., SIDE as f32 - 1.) as usize;
        for i in slot(lo.x)..=slot(hi.x) {
            for j in slot(lo.y)..=slot(hi.y) {
                let k = i * SIDE + j;
                let p = cell(k);
                let mut signs = flat
                    .iter()
                    .zip(flat.iter().cycle().skip(1))
                    .map(|(&a, &b)| (b - a).perp_dot(p - a))
                    .filter(|c| c.abs() > 1e-9);
                let Some(first) = signs.next() else { continue };
                if signs.any(|c| (c > 0.) != (first > 0.)) {
                    continue;
                }
                let h = corners[0][1] - ((p.x - flat[0].x) * n[0] + (p.y - flat[0].y) * n[2]) / n[1];
                if out[k].is_none_or(|old| h.abs() < old.abs()) {
                    out[k] = Some(h);
                }
            }
        }
    }
    out
}

// Squares next to the level ground that are higher, lower or missing.
fn ledges(heights: &[Option<f32>], height: f32) -> Vec<Vec2> {
    let level = |i: usize, j: usize| heights[i * SIDE + j].is_some_and(|h| (h - height).abs() <= LEDGE);
    (0..SIDE * SIDE)
        .filter(|k| {
            let (i, j) = (k / SIDE, k % SIDE);
            let beside = [(i.wrapping_sub(1), j), (i + 1, j), (i, j.wrapping_sub(1)), (i, j + 1)];
            !level(i, j) && beside.iter().any(|&(i, j)| i < SIDE && j < SIDE && level(i, j))
        })
        .map(cell)
        .collect()
}

fn nearest(p: Vec2, [a, b]: Line) -> Vec2 {
    let along = b - a;
    let length = along.length_squared();
    if length < 1e-12 { a } else { a + along * ((p - a).dot(along) / length).clamp(0., 1.) }
}

fn area(ring: &[Vec2]) -> f32 {
    ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.perp_dot(*b)).sum::<f32>() / 2.
}

fn largest(lines: &[Line]) -> Option<Vec<Vec2>> {
    let try_all = |starts: &[Vec2]| {
        let mut best: Option<(f32, Vec<Vec2>)> = None;
        for k in 0..25 * 25 {
            let centre = Vec2::new((k / 25) as f32 - 12., (k % 25) as f32 - 12.) * 0.6;
            let ring = grow(centre, lines);
            let edges = || ring.iter().zip(ring.iter().cycle().skip(1));
            let inside = |p: &Vec2| edges().all(|(&a, &b)| (*p - a).dot(inward(a, b)) > ROOM);
            if ring.len() < 3 || !starts.iter().all(inside) {
                continue;
            }
            // Open ground gives rings of one size. Prefer the middle one.
            let score = area(&ring) - 8. * centre.length();
            if best.as_ref().is_none_or(|b| score > b.0) {
                best = Some((score, ring));
            }
        }
        best.map(|b| b.1)
    };
    try_all(&STARTS).or_else(|| try_all(&PAIR))
}

// Cut a round ring by the nearest obstacle until none is left inside.
fn grow(centre: Vec2, lines: &[Line]) -> Vec<Vec2> {
    let corner = |k: usize| centre + Vec2::from_angle((k as f32 + 0.5) * std::f32::consts::TAU / 16.) * REACH;
    let mut ring: Vec<Vec2> = (0..16).map(corner).collect();
    let mut left = lines.to_vec();
    loop {
        let point = left
            .iter()
            .map(|&l| nearest(centre, l))
            .min_by(|a, b| a.distance_squared(centre).total_cmp(&b.distance_squared(centre)));
        let Some(point) = point.filter(|p| p.distance(centre) <= REACH) else { return ring };
        // A middle this close to a wall is no use, and has no clear direction.
        if point.distance(centre) < ROOM {
            return vec![];
        }
        let out = (point - centre).normalize();
        let limit = out.dot(point);
        ring = clip(&ring, out, limit);
        left = left.into_iter().filter_map(|l| inside(l, out, limit)).collect();
    }
}

fn clip(ring: &[Vec2], out: Vec2, limit: f32) -> Vec<Vec2> {
    let mut kept = vec![];
    for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
        let (from, to) = (out.dot(a) - limit, out.dot(b) - limit);
        if from <= 0. {
            kept.push(a);
        }
        if from.min(to) < -1e-4 && from.max(to) > 1e-4 {
            kept.push(a + (b - a) * (from / (from - to)));
        }
    }
    kept.dedup_by(|a, b| a.distance(*b) < 1e-3);
    kept
}

// The part of an obstacle on the near side of the new wall.
fn inside([a, b]: Line, out: Vec2, limit: f32) -> Option<Line> {
    let (from, to) = (out.dot(a) - limit, out.dot(b) - limit);
    let cross = || a + (b - a) * (from / (from - to));
    match (from > -1e-3, to > -1e-3) {
        (true, true) => None,
        (true, false) => Some([if from > 0. { cross() } else { a }, b]),
        (false, true) => Some([a, if to > 0. { cross() } else { b }]),
        (false, false) => Some([a, b]),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn square(size: f32, height: f32) -> Value {
        json!({"n": [0, 1, 0], "v": [[-size, height, -size], [size, height, -size], [size, height, size], [-size, height, size]]})
    }

    fn gaps(ground: &Ground, p: Vec2) -> impl Iterator<Item = f32> {
        ground.walls.iter().map(move |w| (p - Vec2::from(w.a)).dot(Vec2::from(w.normal)))
    }

    #[test]
    fn a_room_gives_its_four_walls() -> Result<()> {
        let walls = json!([[-4, -3, 4, -3, 0, 1], [4, -3, 4, 3, -1, 0], [4, 3, -4, 3, 0, -1], [-4, 3, -4, -3, 1, 0]]);
        let ground = find(&json!({"t4_walls": walls, "t4_floor": [square(20., 0.18)]}))?;
        assert!((ground.height - 0.18).abs() < 1e-5);
        assert_eq!(ground.walls.len(), 4);
        for p in [Vec2::new(3.9, 2.9), Vec2::new(-3.9, -2.9)] {
            assert!(gaps(&ground, p).all(|g| g > 0.05));
        }
        assert!(gaps(&ground, Vec2::new(4.1, 0.)).any(|g| g < 0.));
        Ok(())
    }

    #[test]
    fn pillars_and_steps_stay_outside_a_ring_around_the_start() -> Result<()> {
        let pillar = json!([[2.5, 1., 3., 1., 0, -1], [2.5, 1., 2.5, 1.5, -1, 0]]);
        let ground = find(&json!({"t4_walls": pillar, "t4_floor": [square(6., 0.)]}))?;
        assert!(PAIR.iter().all(|&p| gaps(&ground, p).all(|g| g > ROOM - 1e-3)));
        // Nothing of the pillar is inside, and the ring ends with the floor.
        for p in [Vec2::new(2.5, 1.), Vec2::new(3., 1.), Vec2::new(2.5, 1.5)] {
            assert!(gaps(&ground, p).any(|g| g <= 0.02));
        }
        assert!(ground.walls.iter().all(|w| w.a[0].abs() < 6.3 && w.a[1].abs() < 6.3));
        // An outer point is behind at least one edge of a convex ring.
        for w in &ground.walls {
            assert!(gaps(&ground, Vec2::from(w.a)).all(|g| g > -1e-2));
        }
        Ok(())
    }

    #[test]
    fn open_ground_keeps_the_start_in_the_middle() -> Result<()> {
        let ground = find(&json!({"t4_floor": [square(60., 0.)]}))?;
        assert_eq!(ground.walls.len(), 16);
        assert!(gaps(&ground, Vec2::ZERO).all(|g| g > 9.));
        assert!(ground.solid.is_empty());
        Ok(())
    }
}
