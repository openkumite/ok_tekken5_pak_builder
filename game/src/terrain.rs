//! The ground of a Tekken Force stage: floors of several heights, walls
//! that a body slides along, doors that move and barriers that break.
use crate::{
    book::{Ground, Wall},
    force::{Rules, Stage, crosses},
};
use glam::{Vec2, Vec3};
use std::collections::VecDeque;

pub const RADIUS: f32 = 0.3;
const CELL: f32 = 2.;
// A shorter step than the radius cannot pass a wall.
const STRIDE: f32 = 0.12;
// Doors that rise or sink by more than this leave the way free.
const CLEAR: f32 = 1.9;
// The soldiers find their way over squares of this size.
const SQUARE: f32 = 0.5;
const SIDES: [(i32, i32); 4] = [(1, 0), (0, 1), (-1, 0), (0, -1)];
const FAR: u16 = u16::MAX;

pub struct Terrain {
    walls: Vec<Option<[Vec2; 2]>>,
    // Number of the floor triangles over each cell.
    cells: Vec<Vec<u16>>,
    corner: Vec2,
    across: usize,
    floor: Vec<[Vec3; 3]>,
    // For each square whether its four sides are open, once somebody asked.
    sides: Vec<Option<u8>>,
    squares: [i32; 2],
    // Steps from each square to the nearest player.
    steps: Vec<u16>,
}

fn ends(w: &Wall) -> [Vec2; 2] {
    [w.a.into(), w.b.into()]
}
fn nearest(p: Vec2, [a, b]: [Vec2; 2]) -> Vec2 {
    let along = b - a;
    a + along * ((p - a).dot(along) / along.length_squared().max(1e-9)).clamp(0., 1.)
}
// The height of a triangle over the point.
fn over([a, b, c]: &[Vec3; 3], p: Vec2) -> Option<f32> {
    let flat = |v: &Vec3| Vec2::new(v.x, v.z);
    let (u, v, w) = (flat(b) - flat(a), flat(c) - flat(a), p - flat(a));
    let d = u.perp_dot(v);
    if d.abs() < 1e-9 {
        return None;
    }
    let (s, t) = (w.perp_dot(v) / d, u.perp_dot(w) / d);
    (s >= -1e-3 && t >= -1e-3 && s + t <= 1.002).then_some(a.y + (b.y - a.y) * s + (c.y - a.y) * t)
}

impl Terrain {
    pub fn new(g: &Ground) -> Self {
        let floor: Vec<[Vec3; 3]> = g.floor.iter().map(|t| t.map(Vec3::from)).collect();
        let points = || floor.iter().flatten().map(|v| Vec2::new(v.x, v.z));
        let corner = points().fold(Vec2::INFINITY, Vec2::min).min(Vec2::splat(1e6)).max(Vec2::splat(-1e6));
        let size = (points().fold(Vec2::NEG_INFINITY, Vec2::max) - corner).clamp(Vec2::ZERO, Vec2::splat(600.));
        let [across, down] = (size / CELL).to_array().map(|v| v as usize + 1);
        let mut cells = vec![vec![]; across * down];
        for (i, t) in floor.iter().enumerate() {
            let flat = t.map(|v| (Vec2::new(v.x, v.z) - corner) / CELL);
            let lo = flat[0].min(flat[1]).min(flat[2]).max(Vec2::ZERO);
            let hi = flat[0].max(flat[1]).max(flat[2]);
            for y in lo.y as usize..=(hi.y as usize).min(down - 1) {
                for x in lo.x as usize..=(hi.x as usize).min(across - 1) {
                    cells[y * across + x].push(i as u16);
                }
            }
        }
        let squares = [size.x, size.y].map(|v| (v / SQUARE) as i32 + 1);
        let count = (squares[0] * squares[1]) as usize;
        Self {
            walls: g.walls.iter().map(|w| Some(ends(w))).collect(),
            cells,
            corner,
            across,
            floor,
            sides: vec![None; count],
            squares,
            steps: vec![FAR; count],
        }
    }

    /// Put every wall where its door is now, and take away what is broken.
    pub fn follow(&mut self, g: &Ground, stage: &Stage, rules: &Rules) {
        let before = self.walls.clone();
        for b in &g.barriers {
            for &q in &b.walls {
                let q = usize::from(q);
                self.walls[q] = rules.stands(b.id).then(|| ends(&g.walls[q]));
            }
        }
        // Some barriers are doors as well. The door knows where they are.
        for (o, d) in stage.objects.iter().zip(&rules.doors) {
            let gone = !rules.stands(o.id) || d.shift.y.abs() > CLEAR * 1000.;
            for &q in &o.quads {
                let Some(w) = g.walls.get(q) else { continue };
                self.walls[q] = (!gone).then(|| ends(w).map(|p| swing(p, o.pivot.into(), d.shift, d.turn)));
            }
        }
        if self.walls != before {
            self.sides.fill(None);
        }
    }

    #[cfg(test)]
    pub fn open(&mut self, walls: &[u16]) {
        for &w in walls {
            self.walls[usize::from(w)] = None;
        }
    }

    pub fn height(&self, p: Vec2) -> Option<f32> {
        let at = (p - self.corner) / CELL;
        if at.x < 0. || at.y < 0. || at.x as usize >= self.across {
            return None;
        }
        let list = self.cells.get(at.y as usize * self.across + at.x as usize)?;
        list.iter().filter_map(|&i| over(&self.floor[usize::from(i)], p)).max_by(f32::total_cmp)
    }

    // The place outside all walls next to P.
    fn free(&self, mut p: Vec2) -> Vec2 {
        for _ in 0..4 {
            let mut moved = false;
            for w in self.walls.iter().flatten() {
                let d = p - nearest(p, *w);
                let gap = d.length();
                if gap < RADIUS - 1e-4 && gap > 1e-6 {
                    p += d * ((RADIUS - gap) / gap);
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        p
    }

    /// Where a body gets on its way from one point to another.
    pub fn walk(&self, from: Vec2, to: Vec2) -> Vec2 {
        let way = to - from;
        let n = (way.length() / STRIDE).ceil().clamp(1., 200.);
        let mut p = from;
        for _ in 0..n as usize {
            let next = self.free(p + way / n);
            // Between two walls that meet, neither side is free.
            let through = self.walls.iter().flatten().any(|w| crosses(p, next, *w));
            // The edge of the world.
            if through || self.height(next).is_none() && self.height(p).is_some() {
                break;
            }
            p = next;
        }
        p
    }

    fn square(&self, p: Vec2) -> (i32, i32) {
        let v = (p - self.corner) / SQUARE;
        (v.x.floor() as i32, v.y.floor() as i32)
    }
    fn middle(&self, (x, y): (i32, i32)) -> Vec2 {
        self.corner + (Vec2::new(x as f32, y as f32) + 0.5) * SQUARE
    }
    fn index(&self, (x, y): (i32, i32)) -> Option<usize> {
        let inside = x >= 0 && y >= 0 && x < self.squares[0] && y < self.squares[1];
        inside.then(|| (y * self.squares[0] + x) as usize)
    }
    fn roomy(&self, p: Vec2) -> bool {
        let clear = |w: &[Vec2; 2]| nearest(p, *w).distance_squared(p) >= (RADIUS * RADIUS) * 0.9;
        self.height(p).is_some() && self.walls.iter().flatten().all(clear)
    }
    fn open_sides(&mut self, at: (i32, i32), i: usize) -> u8 {
        if let Some(known) = self.sides[i] {
            return known;
        }
        let p = self.middle(at);
        let mut open = 0;
        for (k, (x, y)) in SIDES.into_iter().enumerate() {
            let q = self.middle((at.0 + x, at.1 + y));
            if self.roomy(q) && !self.blocked(p, q) {
                open |= 1 << k;
            }
        }
        self.sides[i] = Some(open);
        open
    }

    /// Measure the way from everywhere within REACH steps to these places.
    pub fn survey(&mut self, places: impl Iterator<Item = Vec2>, reach: u16) {
        self.steps.fill(FAR);
        let mut queue = VecDeque::new();
        for p in places {
            let at = self.square(p);
            // The middle of the square may be too close to a wall.
            let around = (-1..=1).flat_map(|x| (-1..=1).map(move |y| (at.0 + x, at.1 + y)));
            for c in around {
                if let Some(i) = self.index(c)
                    && self.steps[i] != 0
                    && self.roomy(self.middle(c))
                    && !self.blocked(p, self.middle(c))
                {
                    self.steps[i] = 0;
                    queue.push_back(c);
                }
            }
        }
        while let Some(at) = queue.pop_front() {
            let Some(i) = self.index(at) else { continue };
            let n = self.steps[i];
            if n >= reach {
                continue;
            }
            let open = self.open_sides(at, i);
            for (k, (x, y)) in SIDES.into_iter().enumerate() {
                let next = (at.0 + x, at.1 + y);
                if open & 1 << k != 0
                    && let Some(j) = self.index(next)
                    && self.steps[j] == FAR
                {
                    self.steps[j] = n + 1;
                    queue.push_back(next);
                }
            }
        }
    }

    /// A place a few steps closer to the players, by the last survey.
    pub fn lead(&self, p: Vec2) -> Option<Vec2> {
        let mut at = self.square(p);
        let mut found = None;
        for _ in 0..4 {
            let around = (-1..=1).flat_map(|x| (-1..=1).map(move |y| (at.0 + x, at.1 + y)));
            let best = around.filter_map(|c| Some((self.steps[self.index(c)?], c)));
            let best = best.filter(|b| b.0 != FAR && !self.blocked(p, self.middle(b.1))).min();
            let Some((_, c)) = best else { break };
            if found == Some(c) {
                break;
            }
            (at, found) = (c, Some(c));
        }
        found.map(|c| self.middle(c))
    }

    /// The closest place from which the last survey reached a player.
    pub fn inside(&self, p: Vec2) -> Option<Vec2> {
        let all = (0..self.squares[1]).flat_map(|y| (0..self.squares[0]).map(move |x| (x, y)));
        let known = all.filter(|c| self.index(*c).is_some_and(|i| self.steps[i] != FAR)).map(|c| self.middle(c));
        known.min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))
    }

    /// The wall next to the body and the direction away from it.
    pub fn touching(&self, p: Vec2) -> Option<(Vec2, Vec2)> {
        let near = self.walls.iter().flatten().map(|w| nearest(p, *w));
        let at = near.min_by(|a, b| a.distance_squared(p).total_cmp(&b.distance_squared(p)))?;
        (at.distance(p) <= RADIUS + 0.03).then(|| (at, (p - at).normalize_or(Vec2::X)))
    }

    /// Whether a wall stands between two points.
    pub fn blocked(&self, a: Vec2, b: Vec2) -> bool {
        self.walls.iter().flatten().any(|w| crosses(a, b, *w))
    }

    /// How far the way from here in this direction is free.
    pub fn exit(&self, p: Vec2, ray: Vec2) -> f32 {
        let hit = |[a, b]: &[Vec2; 2]| {
            let side = ray.perp_dot(*b - *a);
            let along = (*a - p).perp_dot(*b - *a) / side;
            let across = (*a - p).perp_dot(ray) / side;
            (side.abs() > 1e-6 && along > 0. && (0. ..=1.).contains(&across)).then_some(along)
        };
        self.walls.iter().flatten().filter_map(hit).fold(f32::INFINITY, f32::min)
    }

    /// How far this point is from the walls with these numbers.
    pub fn distance(&self, p: Vec2, walls: &[u16]) -> f32 {
        let gap = |&q: &u16| Some(nearest(p, (*self.walls.get(usize::from(q))?)?).distance(p));
        walls.iter().filter_map(gap).fold(f32::INFINITY, f32::min)
    }
}

/// A point of a door in metres. The script counts in millimetres.
pub fn swing(p: Vec2, pivot: Vec3, shift: Vec3, turn: f32) -> Vec2 {
    let v = Vec3::new(p.x, 0., p.y) * 1000. + shift - pivot;
    let v = (glam::Mat3::from_rotation_y(turn) * v + pivot) * 0.001;
    Vec2::new(v.x, v.z)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn room() -> Terrain {
        let wall = |a: [f32; 2], b: [f32; 2]| Wall { a, b, normal: [0., 1.] };
        let flat = |y: f32, x: f32| [[x, y, -9.], [x + 9., y, -9.], [x, y, 27.]];
        Terrain::new(&Ground {
            walls: vec![wall([-5., 0.], [5., 0.]), wall([0., 0.], [0., -4.])],
            floor: vec![
                flat(1., -1.),
                [[-9., 0., -9.], [9., 0., -9.], [9., 0., 9.]],
                [[-9., 0., -9.], [9., 0., 9.], [-9., 0., 9.]],
            ],
            barriers: vec![],
        })
    }

    #[test]
    fn nobody_passes_a_wall_at_any_speed() {
        let t = room();
        for speed in [0.02, 0.3, 2., 30.] {
            for k in 0..24 {
                let mut p = Vec2::new(-3. + 0.25 * k as f32, 1.);
                for _ in 0..100 {
                    p = t.walk(p, p - Vec2::Y * speed);
                }
                assert!((p.y - RADIUS).abs() < 0.01, "{speed} {p}");
            }
        }
    }

    #[test]
    fn a_body_slides_along_a_wall_and_stops_in_a_corner() {
        let t = room();
        let mut p = Vec2::new(-4., 0.5);
        for _ in 0..60 {
            p = t.walk(p, p + Vec2::new(0.05, -0.05));
        }
        assert!(p.x > -1.2 && (p.y - RADIUS).abs() < 0.01, "{p}");
        let mut p = Vec2::new(-2., -2.);
        for _ in 0..200 {
            p = t.walk(p, p + Vec2::new(0.05, 0.05));
        }
        assert!((p + Vec2::splat(RADIUS)).length() < 0.02, "{p}");
    }

    #[test]
    fn the_highest_floor_counts() {
        let t = room();
        assert_eq!(t.height(Vec2::new(-4., -4.)), Some(0.));
        assert_eq!(t.height(Vec2::new(0.5, -4.)), Some(1.));
        assert_eq!(t.height(Vec2::new(50., 0.)), None);
    }

    #[test]
    fn soldiers_find_the_way_around_a_wall() {
        let mut t = room();
        let goal = Vec2::new(0., 2.);
        t.survey([goal].into_iter(), 60);
        // Behind the long wall, in the corner of the short one.
        let mut p = Vec2::new(-0.5, -0.5);
        let mut n = 0;
        while p.distance(goal) > 0.8 && n < 1000 {
            let to = t.lead(p).unwrap();
            p = t.walk(p, p + (to - p).clamp_length_max(0.05));
            n += 1;
        }
        assert!(n < 400, "{p} after {n}");
    }

    #[test]
    fn a_door_turns_around_its_pivot() {
        let p = swing(Vec2::new(2., 1.), Vec3::new(1000., 0., 1000.), Vec3::ZERO, std::f32::consts::FRAC_PI_2);
        assert!(p.distance(Vec2::new(1., 0.)) < 1e-5, "{p}");
    }
}
