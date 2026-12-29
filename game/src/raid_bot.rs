//! A simple player of Tekken Force for the tests.
use crate::{
    fight::{
        Action,
        raid::{BOSS, HEROES, Raid},
    },
    terrain::Terrain,
};
use glam::Vec2;
use kumite_sdk::button;
use std::collections::{HashMap, VecDeque};

const GUARD: u16 = button::SHOULDERS[3];

// Walk to the opponent and hit it with a few buttons in turn.
pub fn walker(r: &Raid, i: usize, t: u32, paths: &mut Option<Path>) -> u16 {
    let s = &r.seats[i];
    if !s.alive() {
        return 0;
    }
    let side = r.toward(i).dot(r.right);
    let fore = if side < 0. { button::LEFT } else { button::RIGHT };
    let foe = &r.seats[s.foe];
    let gap = foe.player.pos.distance(s.player.pos);
    // Guard some of the attacks that are on their way.
    let threat = |k: usize| {
        let e = &r.seats[k];
        matches!(e.player.action, Action::Attack(_)) && e.alive() && e.player.pos.distance(s.player.pos) < 1.8
    };
    let busy = matches!(s.player.action, Action::Attack(_));
    if !busy && !(t / 64).is_multiple_of(3) && (HEROES..=BOSS).any(threat) {
        return GUARD;
    }
    if s.foe <= BOSS && gap < 1.5 {
        let strike = [1u16, 4, 8, 2, 1 | button::DOWN, 8][(t / 24) as usize % 6];
        return if t % 24 < 3 { strike } else { 0 };
    }
    if s.foe <= BOSS {
        // Two taps start a run.
        return if t % 90 == 1 || t % 90 == 3 { 0 } else { fore };
    }
    // Along the way around the walls. What can break is beaten.
    let to = Vec2::new(r.rules.look.x, r.rules.look.z) * 0.001;
    let way = paths.get_or_insert_with(|| Path::new(r, to));
    if way.to != to || t.is_multiple_of(120) {
        *way = Path::new(r, to);
    }
    let dir = way.next(s.player.pos) - s.player.pos;
    let ahead = s.player.pos + dir.normalize_or(Vec2::X) * 0.9;
    if r.terrain.blocked(s.player.pos, ahead) {
        return if t % 30 < 3 {
            4
        } else if t % 30 > 26 {
            0
        } else {
            steer(r, dir)
        };
    }
    steer(r, dir)
}
fn steer(r: &Raid, dir: Vec2) -> u16 {
    let mut pad = 0;
    let (along, across) = (dir.dot(r.onward()), dir.dot(r.aside()));
    let size = dir.length() * 0.38;
    let ahead = r.onward().dot(r.right) > 0.;
    if along.abs() > size {
        pad |= if (along > 0.) == ahead { button::RIGHT } else { button::LEFT };
    }
    if across.abs() > size {
        pad |= if across > 0. { button::UP } else { button::DOWN };
    }
    pad
}

// Steps to a place over a grid of the floor.
pub struct Path {
    to: Vec2,
    pub steps: HashMap<(i32, i32), u32>,
}
const GRID: f32 = 0.4;
pub fn cell(p: Vec2) -> (i32, i32) {
    ((p.x / GRID).round() as i32, (p.y / GRID).round() as i32)
}
fn spot((x, y): (i32, i32)) -> Vec2 {
    Vec2::new(x as f32, y as f32) * GRID
}
impl Path {
    pub fn new(r: &Raid, to: Vec2) -> Self {
        let ground = &r.land.force.stages[r.stage];
        let mut t = Terrain::new(ground);
        t.follow(ground, &r.rules.stage, &r.rules);
        for b in ground.barriers.iter().filter(|b| r.rules.breakable(b.id)) {
            t.open(&b.walls);
        }
        let free = |c: (i32, i32)| t.height(spot(c)).is_some() && t.walk(spot(c), spot(c)).distance(spot(c)) < 0.02;
        let start = cell(to);
        // The target itself may be in a wall.
        let start = (-6..=6).flat_map(|x| (-6..=6).map(move |y| (start.0 + x, start.1 + y))).filter(|c| free(*c));
        let start = start.min_by(|a, b| spot(*a).distance(to).total_cmp(&spot(*b).distance(to)));
        let mut steps = HashMap::new();
        let mut queue = VecDeque::new();
        if let Some(c) = start {
            steps.insert(c, 0);
            queue.push_back(c);
        }
        while let Some(c) = queue.pop_front() {
            let n = steps[&c];
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let next = (c.0 + dx, c.1 + dy);
                if n < 4000 && !steps.contains_key(&next) && free(next) && !t.blocked(spot(c), spot(next)) {
                    steps.insert(next, n + 1);
                    queue.push_back(next);
                }
            }
        }
        Self { to, steps }
    }
    fn next(&self, p: Vec2) -> Vec2 {
        let mut at = cell(p);
        let near = |c: (i32, i32)| (-2..=2).flat_map(move |x| (-2..=2).map(move |y| (c.0 + x, c.1 + y)));
        for _ in 0..2 {
            let best = near(at).filter_map(|c| Some((*self.steps.get(&c)?, c))).min();
            at = best.map_or(at, |b| b.1);
        }
        if self.steps.contains_key(&at) { spot(at) } else { self.to }
    }
}
