//! The rules of a Tekken Force stage of Tekken 4, apart from the fighting.
//! The script of the disc places soldiers, items and the boss, moves doors
//! and sets the clock. Ported from the Tekken 4 game of ok_tekken_pak_builder,
//! which was compared with the original. Lengths are millimetres.
use glam::{Vec2, Vec3};
use serde::Deserialize;
use std::collections::{BTreeSet, VecDeque};
use std::sync::Arc;

pub const RECORDS: usize = 12;
const ITEMS: usize = 10;
const CROWD: f32 = 800.;
const TIME_CAP: u32 = 5999;
const PICKUP: f32 = 476_100.;
const FREED: u16 = 180;
const ARRIVED: f32 = 1500.;
const STALLED: u32 = 480;
// Longer than any door needs to shut.
const WATCHED: u16 = 150;
// Stage two opens with soldiers that leap from a helicopter. They leave
// with the scene.
const LANDING: (usize, u32) = (13, 241);

#[derive(Debug, Default, Deserialize)]
pub struct Stage {
    pub arena: usize,
    pub areas: Vec<Area>,
    pub points: Vec<Point>,
    pub start: Vec<List>,
    pub triggers: Vec<List>,
    pub objects: Vec<Object>,
}
#[derive(Debug, Default, Deserialize)]
pub struct Area {
    pub id: u32,
    pub at: [f32; 3],
    pub half: [f32; 3],
    pub angle: f32,
}
impl Area {
    fn holds(&self, p: Vec3) -> bool {
        let d = Vec2::new(p.x - self.at[0], p.z - self.at[2]);
        let (s, c) = self.angle.sin_cos();
        // Turned this way the areas of stage two follow each other along its
        // path. The other way the first two overlap and the first soldier
        // leaves as soon as it comes.
        (d.x * c + d.y * s).abs() <= self.half[0] && (d.y * c - d.x * s).abs() <= self.half[2]
    }
}
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct Point {
    pub id: u16,
    pub at: [f32; 3],
    // One turn is 65536.
    pub facing: u16,
}
#[derive(Debug, Default, Deserialize)]
pub struct List {
    pub area: u16,
    pub subs: Vec<Sub>,
}
// The events run when every condition holds, TIMES times. Zero means always.
#[derive(Debug, Default, Deserialize)]
pub struct Sub {
    pub times: u16,
    pub when: Vec<[u16; 5]>,
    pub events: Vec<Event>,
}
#[derive(Clone, Debug, Default, Deserialize)]
pub struct Event {
    pub kind: u16,
    pub point: u16,
    pub w: [u16; 12],
}
#[derive(Debug, Default, Deserialize)]
pub struct Object {
    pub id: i16,
    #[cfg(test)]
    pub at: [f32; 3],
    pub quads: Vec<usize>,
    pub nodes: Vec<u32>,
    pub open: Option<Motion>,
    pub close: Option<Motion>,
    pub pivot: [f32; 3],
}
#[derive(Clone, Copy, Debug, Default, Deserialize)]
pub struct Motion {
    #[serde(rename = "move")]
    pub shift: [f32; 3],
    pub turn: [f32; 3],
    pub frames: i16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Swing {
    Opening,
    Closing,
    Open,
    Shut,
}
#[derive(Clone, Copy, Debug)]
pub struct Door {
    pub swing: Swing,
    left: i16,
    pub shift: Vec3,
    pub turn: f32,
}

// A soldier of the script. The fight owns its body.
#[derive(Clone, Debug)]
pub struct Enemy {
    pub event: Event,
    pub placed: bool,
    pub dead: bool,
    since: u16,
    score: u16,
    counter: u16,
}
impl Enemy {
    fn id(&self) -> u16 {
        self.event.w[2]
    }
}

// Kinds 0 to 2 restore life, 3 charges the next blows and 4 is a bonus.
#[derive(Clone, Copy, Debug)]
pub struct Item {
    pub kind: u16,
    pub amount: u16,
    pub at: Vec3,
    speed: Vec3,
    left: u16,
    pub age: u16,
}
impl Item {
    pub fn stop(&mut self, at: Vec3) {
        (self.at.x, self.at.z) = (at.x, at.z);
        (self.speed.x, self.speed.z) = (0., 0.);
    }
    pub fn half(&self) -> f32 {
        [150., 200., 300., 250., 150.].get(usize::from(self.kind)).copied().unwrap_or(0.)
    }
}

// What the fight tells about one body after its tick.
#[derive(Clone, Copy, Debug, Default)]
pub struct Seen {
    pub at: Vec3,
    pub hp: i32,
    // Hit without a guard on this tick.
    pub struck: bool,
}
#[derive(Clone, Debug, Default)]
pub struct Field {
    pub players: Vec<Seen>,
    pub soldiers: [Seen; RECORDS],
    pub boss: Seen,
}

// What the fight has to do.
#[derive(Clone, Debug)]
pub enum Act {
    Start(Point),
    Place { slot: usize, at: Point, hp: u16, model: u16, level: u16 },
    Boss(Point),
    Fell(usize),
    Remove(usize),
    Heal { seat: usize, amount: u16 },
    Charge(usize),
    Burst(i16),
    Rebuild(i16),
    Bonus(u16),
    Sound(u16),
    Door,
}

// How the players get on towards the point they are shown.
struct Way {
    past: Vec3,
    closest: f32,
    idle: u32,
    barred: Option<Vec3>,
}

pub struct Rules {
    pub stage: Arc<Stage>,
    runs: [Vec<Vec<u16>>; 2],
    pub flags: [u16; 5],
    pub enemies: [Option<Enemy>; RECORDS],
    free: VecDeque<usize>,
    active: Vec<usize>,
    pub items: Vec<Item>,
    pub doors: Vec<Door>,
    closing: Vec<(i16, u16, Vec3)>,
    // Doors that have just shut open again for a player they lock out.
    watched: Vec<(i16, u16, Vec3)>,
    locked: BTreeSet<i16>,
    // Broken once. The script can put a barrier back up behind the players,
    // where it stays for good.
    broken: BTreeSet<i16>,
    gone: BTreeSet<i16>,
    pub kills: u32,
    since_kill: u32,
    // Triggers whose soldier fell while the first player was out of their area.
    owed: BTreeSet<(usize, usize)>,
    pub frames: u32,
    pub timer: u32,
    pub score: u32,
    // The point the camera turns to.
    pub look: Vec3,
    way: Way,
    fell: Vec3,
    // The players and the CPU wait. Below zero they wait until the script
    // lets them go.
    pub hold: i32,
    pub cpu_hold: i32,
    pub landing: bool,
    pub boss: bool,
    boss_age: u16,
    boss_down: u16,
    pub fog: bool,
    pub over: Option<bool>,
    /// The walls of every door while it is shut.
    pub gates: Vec<Vec<[Vec2; 2]>>,
    dice: u32,
}

fn compare(op: u16, v: u32, w: u32) -> bool {
    match op {
        0 => v == w,
        1 | 3 => v >= w,
        2 | 4 => v < w,
        5 => v != w,
        _ => false,
    }
}

pub fn crosses(a: Vec2, b: Vec2, [c, d]: [Vec2; 2]) -> bool {
    let side = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p);
    side(a, b, c) * side(a, b, d) < 0. && side(c, d, a) * side(c, d, b) < 0.
}

impl Rules {
    pub fn new(stage: Arc<Stage>, dice: u32, field: &Field, acts: &mut Vec<Act>) -> Self {
        let runs = [&stage.start, &stage.triggers].map(|lists| {
            let times = |s: &Sub| if s.times == 0 { u16::MAX } else { s.times };
            lists.iter().map(|l| l.subs.iter().map(times).collect()).collect()
        });
        let door = Door { swing: Swing::Shut, left: 0, shift: Vec3::ZERO, turn: 0. };
        // A barrier that the script frees stands firm until then.
        let events = stage.start.iter().chain(&stage.triggers).flat_map(|l| &l.subs).flat_map(|s| &s.events);
        let locked = events.filter(|e| e.kind == 12).map(|e| e.w[0] as i16).collect();
        let mut r = Self {
            runs,
            flags: [0; 5],
            enemies: Default::default(),
            free: (0..RECORDS).collect(),
            active: vec![],
            items: vec![],
            doors: vec![door; stage.objects.len()],
            closing: vec![],
            watched: vec![],
            locked,
            broken: BTreeSet::new(),
            gone: BTreeSet::new(),
            kills: 0,
            since_kill: 0,
            owed: BTreeSet::new(),
            frames: 0,
            timer: 0,
            score: 0,
            look: Vec3::ZERO,
            way: Way { past: Vec3::ZERO, closest: f32::MAX, idle: 0, barred: None },
            fell: Vec3::ZERO,
            hold: 0,
            cpu_hold: 0,
            landing: stage.arena == LANDING.0,
            boss: false,
            boss_age: 0,
            boss_down: 0,
            fog: true,
            over: None,
            gates: vec![],
            dice,
            stage,
        };
        r.script(0, field, acts);
        r
    }

    fn random(&mut self) -> f32 {
        self.dice = self.dice.wrapping_mul(1_103_515_245).wrapping_add(12345);
        (self.dice >> 16) as f32 / 65536.
    }
    // The first player standing leads the camera and the triggers.
    pub fn lead(field: &Field) -> usize {
        field.players.iter().position(|p| p.hp > 0).unwrap_or(0)
    }
    fn point(&self, id: u16) -> Option<Point> {
        self.stage.points.iter().find(|p| p.id == id).copied()
    }
    pub fn living(&self) -> usize {
        self.enemies.iter().flatten().filter(|e| e.placed && !e.dead).count()
    }
    // A barrier breaks after the script has unlocked it.
    pub fn breakable(&self, id: i16) -> bool {
        !self.locked.contains(&id) && !self.broken.contains(&id)
    }
    pub fn lock(&mut self, ids: impl Iterator<Item = i16>) {
        self.locked.extend(ids);
    }
    pub fn broke(&mut self, id: i16) {
        self.broken.insert(id);
        self.gone.insert(id);
    }
    pub fn stands(&self, id: i16) -> bool {
        // The motions of the USA disc's doors are not known. Such a door is
        // simply away while it is open.
        let away = |(o, d): (&Object, &Door)| o.id == id && o.open.is_none() && d.swing == Swing::Open;
        !self.gone.contains(&id) && !self.stage.objects.iter().zip(&self.doors).any(away)
    }

    // START skips the helicopter.
    pub fn land(&mut self, acts: &mut Vec<Act>) {
        if !std::mem::take(&mut self.landing) {
            return;
        }
        acts.extend((0..RECORDS).filter(|&k| self.enemies[k].is_some()).map(Act::Remove));
        self.enemies = Default::default();
        self.free = (0..RECORDS).collect();
        self.active.clear();
        (self.hold, self.frames, self.since_kill) = (130, 0, 0);
    }

    pub fn tick(&mut self, field: &Field, acts: &mut Vec<Act>) {
        if self.landing {
            self.records(field, acts);
            self.frames += 1;
            if self.frames >= LANDING.1 {
                self.land(acts);
            }
            return;
        }
        self.records(field, acts);
        if self.over.is_none() {
            self.script(1, field, acts);
            self.guide(field);
        }
        self.boss_age = self.boss_age.saturating_add(1);
        self.pick_up(field, acts);
        self.swing(field, acts);
        if self.over.is_none() && self.hold == 0 {
            self.timer = self.timer.saturating_sub(1);
        }
        self.hold -= i32::from(self.hold > 0);
        self.cpu_hold -= i32::from(self.cpu_hold > 0);
        self.frames += 1;
        self.since_kill += 1;
        // The body comes one tick after the event.
        if self.boss && self.boss_age > 1 && field.boss.hp <= 0 {
            self.boss_down = self.boss_down.saturating_add(1);
        }
        if self.over.is_some() {
            return;
        }
        if self.timer == 0 || field.players.iter().all(|p| p.hp <= 0) {
            self.over = Some(false);
        } else if self.boss_down > 0 {
            self.over = Some(true);
            self.fell_all(None, acts);
        }
    }

    fn records(&mut self, field: &Field, acts: &mut Vec<Act>) {
        for k in 0..RECORDS {
            let Some(e) = &mut self.enemies[k] else { continue };
            e.counter = e.counter.saturating_add(1);
            if !e.placed {
                if e.counter >= e.event.w[10] {
                    self.place(k, field, acts);
                }
                continue;
            }
            e.since = e.since.saturating_add(1);
            let (hp, struck) = (field.soldiers[k].hp, field.soldiers[k].struck);
            if e.dead {
                if e.since > FREED {
                    self.release(k, acts);
                }
                continue;
            }
            if struck {
                self.score += 10;
            }
            if hp <= 0 {
                (e.dead, e.since) = (true, 0);
                let bonus = e.event.w[11];
                self.score += u32::from(e.score);
                self.kills += 1;
                self.since_kill = 0;
                self.fell = field.soldiers[k].at;
                if bonus > 0 {
                    self.timer = (self.timer + u32::from(bonus) * 60).min(TIME_CAP);
                    acts.push(Act::Bonus(bonus));
                }
            } else if e.event.w[7] == 1 && e.score > (e.event.w[6] / 10).max(1) {
                e.score -= 1;
            }
        }
        if self.boss && field.boss.struck {
            self.score += 10;
        }
        self.score = self.score.min(999_999);
    }

    fn release(&mut self, k: usize, acts: &mut Vec<Act>) {
        self.enemies[k] = None;
        self.active.retain(|&a| a != k);
        self.free.push_back(k);
        acts.push(Act::Remove(k));
    }

    /// What the script still waits for where the first player stands.
    #[cfg(test)]
    pub fn waits(&self, field: &Field) -> String {
        let lead = field.players.get(Self::lead(field)).map_or(Vec3::ZERO, |p| p.at);
        let mut text =
            format!("look {} hold {} broken {:?} locked {:?}\n", self.look, self.hold, self.broken, self.locked);
        for (list, runs) in self.stage.triggers.iter().zip(&self.runs[1]) {
            let areas: Vec<_> = self.stage.areas.iter().filter(|a| a.id == u32::from(list.area)).collect();
            let here = areas.iter().any(|a| a.holds(lead));
            for (sub, _) in
                list.subs.iter().zip(runs).filter(|(s, n)| **n > 0 && (here || s.when.iter().all(|c| c[0] != 3)))
            {
                let does: Vec<_> = sub.events.iter().map(|e| (e.kind, e.point, e.w[0])).collect();
                text += &format!(
                    "  area {} here {here} {:?} when {:?} does {does:?}\n",
                    list.area,
                    areas.first().map(|a| (a.at, a.half, a.angle)),
                    sub.when
                );
            }
        }
        text
    }

    // A soldier waits while somebody stands on its point.
    fn place(&mut self, k: usize, field: &Field, acts: &mut Vec<Act>) {
        let Some(at) = self.enemies[k].as_ref().and_then(|e| self.point(e.event.point)) else { return };
        let near = |p: Vec3| Vec2::new(p.x - at.at[0], p.z - at.at[2]).length_squared() < CROWD * CROWD;
        let soldier = |j: usize| j != k && self.enemies[j].as_ref().is_some_and(|e| e.placed && !e.dead);
        if field.players.iter().any(|p| p.hp > 0 && near(p.at))
            || (0..RECORDS).any(|j| soldier(j) && near(field.soldiers[j].at))
        {
            return;
        }
        let Some(e) = &mut self.enemies[k] else { return };
        (e.placed, e.since, e.score) = (true, 0, e.event.w[6]);
        let w = e.event.w;
        acts.push(Act::Place { slot: k, at, hp: w[5], model: w[3], level: w[9] });
    }

    fn fell_all(&mut self, id: Option<u16>, acts: &mut Vec<Act>) {
        for (k, e) in self.enemies.iter_mut().enumerate() {
            if let Some(e) = e.as_mut().filter(|e| e.placed && !e.dead && id.is_none_or(|id| e.id() == id)) {
                e.score = 0;
                e.event.w[11] = 0;
                acts.push(Act::Fell(k));
            }
        }
    }

    fn script(&mut self, which: usize, field: &Field, acts: &mut Vec<Act>) {
        let stage = self.stage.clone();
        let lists = if which == 0 { &stage.start } else { &stage.triggers };
        let lead = field.players.get(Self::lead(field)).map_or(Vec3::ZERO, |p| p.at);
        for (i, list) in lists.iter().enumerate() {
            let inside = which == 0 || stage.areas.iter().any(|a| a.id == u32::from(list.area) && a.holds(lead));
            for (j, sub) in list.subs.iter().enumerate() {
                let runs = self.runs[which][i][j];
                // The disc forgets a soldier that falls just outside, and the
                // way on stays shut.
                let felled = sub.when.iter().any(|c| c[..2] == [3, 0]);
                // Whoever was driven back and stands where the last one led is
                // shown the way again.
                let there = Vec2::new(self.look.x - lead.x, self.look.z - lead.z).length() < ARRIVED;
                if runs == 0 && inside && there && sub.when.is_empty() {
                    for e in sub.events.iter().filter(|e| e.kind == 1) {
                        self.event(e, field, acts);
                    }
                }
                if runs == 0 || !inside && (runs == u16::MAX || !felled) {
                    continue;
                }
                let due = which == 1 && inside && self.owed.remove(&(i, j));
                if !due && !sub.when.iter().all(|c| self.condition(c, field)) {
                    continue;
                }
                if !inside {
                    self.owed.insert((i, j));
                    continue;
                }
                if runs != u16::MAX {
                    self.runs[which][i][j] -= 1;
                }
                for e in &sub.events {
                    self.event(e, field, acts);
                }
            }
        }
    }

    // Some places keep showing a branch that has been shut off. Whoever gets
    // no closer to it, with nobody left to fight, is led back.
    fn guide(&mut self, field: &Field) {
        let lead = field.players.get(Self::lead(field)).map_or(Vec3::ZERO, |p| p.at);
        let gap = Vec2::new(self.look.x - lead.x, self.look.z - lead.z).length();
        let w = &mut self.way;
        if gap < w.closest - 200. || self.enemies.iter().flatten().any(|e| !e.dead) {
            (w.closest, w.idle) = (gap, 0);
        } else {
            w.idle += 1;
        }
        if w.idle > STALLED && w.past != self.look {
            let past = w.past;
            *w = Way { past: self.look, closest: f32::MAX, idle: 0, barred: Some(self.look) };
            self.look = past;
        }
    }

    fn condition(&mut self, &[kind, a, b, c, d]: &[u16; 5], field: &Field) -> bool {
        match kind {
            1 => self.living() <= usize::from(a) && self.since_kill >= u32::from(b),
            2 => compare(a, self.kills, b.into()),
            3 => {
                let Some(k) = self.enemies.iter().position(|e| e.as_ref().is_some_and(|e| e.id() == b)) else {
                    return false;
                };
                let Some(e) = &self.enemies[k] else { return false };
                let ok = match a {
                    0 => e.dead && e.since < 2 && e.score != 0,
                    1 => e.placed && field.soldiers[k].struck,
                    2 => e.placed,
                    _ => false,
                };
                if ok && a == 1 {
                    self.fell = field.soldiers[k].at;
                }
                ok && compare(d, e.counter.into(), c.into())
            }
            4 => compare(a, self.timer, b.into()),
            5 => self.broken.contains(&(c as i16)),
            6 => compare(b, self.flags[usize::from(a) % 5].into(), c.into()),
            7 => {
                let ok = self.boss
                    && match a {
                        0 => field.boss.hp <= 0 && self.boss_down < 2,
                        1 => field.boss.struck,
                        2 => true,
                        _ => false,
                    };
                if ok && a < 2 {
                    self.fell = field.boss.at;
                }
                ok && compare(d, self.boss_age.into(), c.into())
            }
            _ => false,
        }
    }

    fn event(&mut self, e: &Event, field: &Field, acts: &mut Vec<Act>) {
        let point = self.point(e.point);
        let id = e.w[0] as i16;
        let wait = |n: u16| if n == 0 { -1 } else { i32::from(n) };
        match e.kind {
            1 => {
                let to = point.map_or(self.look, |p| p.at.into());
                if to != self.look && self.way.barred != Some(to) {
                    self.way = Way { past: self.look, closest: f32::MAX, idle: 0, barred: None };
                    self.look = to;
                }
            }
            2 => {
                if self.free.is_empty() {
                    let dead = |k: &usize| self.enemies[*k].as_ref().is_some_and(|e| e.placed && e.dead);
                    if let Some(k) = self.active.iter().copied().find(dead) {
                        self.release(k, acts);
                    }
                }
                if point.is_some()
                    && let Some(k) = self.free.pop_front()
                {
                    self.active.insert(0, k);
                    self.enemies[k] =
                        Some(Enemy { event: e.clone(), placed: false, dead: false, since: 0, score: 0, counter: 0 });
                    if e.w[10] == 0 {
                        self.place(k, field, acts);
                    }
                }
            }
            3 => {
                if let Some(p) = point {
                    (self.boss, self.boss_age) = (true, 0);
                    acts.push(Act::Boss(p));
                }
            }
            4 => self.drop(e, point, field, acts),
            5 | 6 => match (e.kind, e.w[1]) {
                (6, n) => {
                    let lead = field.players.get(Self::lead(field)).map_or(Vec3::ZERO, |p| p.at);
                    let close = (id, n + 1, lead);
                    if !self.closing.iter().any(|c| c.0 == id) {
                        self.closing.push(close);
                    }
                }
                _ => self.push(id, true, acts),
            },
            9 => acts.extend(point.map(Act::Start)),
            10 => {
                let time = u32::from(e.w[0]) * 60;
                let more = e.w[1] == 1;
                self.timer = (if more { self.timer + time } else { time }).min(TIME_CAP);
                if more {
                    acts.push(Act::Bonus(e.w[0]));
                }
            }
            11 => {
                self.broke(id);
                acts.push(Act::Burst(id));
            }
            12 => drop(self.locked.remove(&id)),
            13 => {
                let newest = self.active.first().copied();
                if let Some(k) = newest.filter(|&k| self.enemies[k].as_ref().is_some_and(|e| !e.dead)) {
                    self.release(k, acts);
                    self.free.rotate_right(1);
                }
            }
            14 => self.fog = false,
            15 => self.fell_all(Some(e.w[0]), acts),
            16 => self.flags[usize::from(e.w[0]) % 5] = e.w[1],
            17 => self.cpu_hold = wait(e.w[0]),
            18 => self.cpu_hold = 0,
            19 => self.fell_all(None, acts),
            20 => drop(self.locked.insert(id)),
            22 => self.hold = wait(e.w[0]),
            23 => self.hold = 0,
            24 => {
                self.gone.remove(&id);
                acts.push(Act::Rebuild(id));
            }
            _ => {}
        }
    }

    // An item lies on its point or flies from the last fallen soldier.
    fn drop(&mut self, e: &Event, point: Option<Point>, field: &Field, acts: &mut Vec<Act>) {
        let thrown = e.w[2] != 0;
        let Some(at) = (if thrown { Some(self.fell) } else { point.map(|p| p.at.into()) }) else { return };
        if self.items.len() >= ITEMS {
            return;
        }
        match e.w[3] {
            1 => acts.push(Act::Sound(0x111)),
            2 => acts.push(Act::Sound(0x110)),
            _ => {}
        }
        let mut item = Item { kind: e.w[3], amount: e.w[4], at, speed: Vec3::ZERO, left: e.w[5], age: 0 };
        if thrown {
            item.at.y -= item.half();
            let r = Vec3::new(self.random(), self.random(), self.random());
            item.speed = if e.w[6] == 1 {
                Vec3::new((r.x - 0.5) * 200., r.y * 100., (r.z - 0.5) * 200.)
            } else {
                let to = field.players.get(Self::lead(field)).map_or(at, |p| p.at) - at;
                let to = Vec2::new(to.x, to.z).normalize_or_zero();
                Vec3::new(to.x * (r.x * 75. + 25.), r.y * 100., to.y * (r.z * 75. + 25.))
            };
        }
        self.items.push(item);
    }

    fn pick_up(&mut self, field: &Field, acts: &mut Vec<Act>) {
        for mut item in std::mem::take(&mut self.items) {
            if item.at.y < 0. {
                item.at.y = 0.;
                item.speed.y = if item.speed.y > -19.6 { 0. } else { item.speed.y.abs() * 0.7 };
            } else if item.speed != Vec3::ZERO || item.at.y > 0. {
                item.speed.y -= 6.533_333;
            }
            item.speed.x *= 0.95;
            item.speed.z *= 0.95;
            item.at += item.speed;
            let near =
                |p: &Seen| p.hp > 0 && Vec2::new(item.at.x - p.at.x, item.at.z - p.at.z).length_squared() <= PICKUP;
            if let Some(seat) = field.players.iter().position(near) {
                acts.push(Act::Sound([0xa7, 0xa7, 0xd3, 0xa6, 0x115][usize::from(item.kind).min(4)]));
                if item.kind < 3 {
                    self.score = (self.score + u32::from(item.amount)).min(999_999);
                    acts.push(Act::Heal { seat, amount: item.amount });
                } else if item.kind == 3 {
                    acts.push(Act::Charge(seat));
                }
                continue;
            }
            item.age = item.age.wrapping_add(1);
            // Items without a limit stay for good.
            if item.left == 1 {
                continue;
            }
            item.left = item.left.saturating_sub(1);
            self.items.push(item);
        }
    }

    fn push(&mut self, id: i16, open: bool, acts: &mut Vec<Act>) {
        let Some(k) = self.stage.objects.iter().position(|o| o.id == id) else { return };
        let o = &self.stage.objects[k];
        let (rest, back, to, motion) = if open {
            (Swing::Shut, Swing::Closing, Swing::Opening, o.open)
        } else {
            (Swing::Open, Swing::Opening, Swing::Closing, o.close)
        };
        let frames = motion.map_or(0, |m| m.frames);
        let d = &mut self.doors[k];
        if d.swing == rest || d.swing == back {
            // Halfway it returns as far as it came.
            let left = if d.swing == back { frames - d.left } else { frames };
            (d.swing, d.left) = (to, left);
            if left == 0 {
                d.swing = if open { Swing::Open } else { Swing::Shut };
            }
            // Nothing is heard while the stage appears.
            if self.frames >= 3 {
                acts.push(Act::Door);
            }
        }
    }

    // On the disc a door locks out a player who turned back. Here it waits
    // until everybody is on the side of the one who set it off.
    fn parts(&self, &(id, _, from): &(i16, u16, Vec3), field: &Field) -> bool {
        let Some(gate) = self.stage.objects.iter().position(|o| o.id == id).and_then(|k| self.gates.get(k)) else {
            return false;
        };
        let flat = |v: Vec3| Vec2::new(v.x, v.z);
        let up = || field.players.iter().filter(|p| p.hp > 0);
        // The two leaves of a double door are one way.
        let meets = |g: &&Vec<[Vec2; 2]>| {
            let ends = |g: &[[Vec2; 2]]| g.iter().flatten().copied().collect::<Vec<_>>();
            let own = ends(gate);
            ends(g).iter().any(|a| own.iter().any(|b| a.distance(*b) < 400.))
        };
        let mut way = self.gates.iter().filter(meets).flatten();
        way.any(|w| up().any(|p| crosses(flat(from), flat(p.at), *w)))
    }

    fn swing(&mut self, field: &Field, acts: &mut Vec<Act>) {
        self.closing.iter_mut().for_each(|c| c.1 = c.1.saturating_sub(1).max(1));
        let swing = |r: &Self, id: i16| Some(r.doors[r.stage.objects.iter().position(|o| o.id == id)?].swing);
        let ready =
            |c: &&(i16, u16, Vec3)| c.1 <= 1 && !self.parts(c, field) && swing(self, c.0) != Some(Swing::Opening);
        let due: Vec<_> = self.closing.iter().filter(ready).copied().collect();
        self.closing.retain(|c| !due.contains(c));
        for (id, _, from) in due {
            if swing(self, id) == Some(Swing::Open) {
                self.push(id, false, acts);
                self.watched.push((id, WATCHED, from));
            }
        }
        for (id, left, from) in std::mem::take(&mut self.watched) {
            if self.parts(&(id, 0, from), field) {
                self.push(id, true, acts);
                self.closing.retain(|c| c.0 != id);
                self.closing.push((id, 1, from));
            } else if left > 0 {
                self.watched.push((id, left - 1, from));
            }
        }
        for (o, d) in self.stage.objects.iter().zip(&mut self.doors) {
            let (motion, end) = match d.swing {
                Swing::Opening => (o.open, Swing::Open),
                Swing::Closing => (o.close, Swing::Shut),
                _ => continue,
            };
            let Some(m) = motion.filter(|_| d.left > 0) else { continue };
            d.shift += Vec3::from(m.shift) / f32::from(m.frames);
            d.turn += m.turn[1] / f32::from(m.frames);
            d.left -= 1;
            if d.left == 0 {
                d.swing = end;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::Result;

    #[test]
    fn a_door_without_a_motion_is_away_while_open() {
        let motion = Motion { shift: [0., 3000., 0.], turn: [0.; 3], frames: 2 };
        let door = |id, motion| Object { id, open: motion, close: motion, ..Object::default() };
        let stage = Stage { objects: vec![door(1, None), door(2, Some(motion))], ..Stage::default() };
        let (field, mut acts) = (Field::default(), vec![]);
        let mut r = Rules::new(Arc::new(stage), 1, &field, &mut acts);
        for id in [1, 2] {
            assert!(r.stands(id));
            r.push(id, true, &mut acts);
        }
        r.swing(&field, &mut acts);
        r.swing(&field, &mut acts);
        assert!(!r.stands(1));
        // This one has moved and keeps its walls.
        assert!(r.stands(2) && r.doors[1].swing == Swing::Open);
        r.push(1, false, &mut acts);
        assert!(r.stands(1));
    }

    // OK_T4_FORCE holds the stage files of a converted Tekken 4 disc.
    // A walker fells the soldiers one after another at close range, then
    // goes on to where the camera looks.
    #[test]
    fn every_stage_of_the_disc_leads_to_its_boss() -> Result<()> {
        let Some(dir) = std::env::var_os("OK_T4_FORCE").map(std::path::PathBuf::from) else { return Ok(()) };
        for arena in 12..16 {
            let text = std::fs::read(dir.join(format!("stage_{arena}.json")))?;
            let stage: Arc<Stage> = Arc::new(serde_json::from_slice(&text)?);
            let mut acts = vec![];
            let mut field = Field { players: vec![Seen { hp: 100, ..Seen::default() }], ..Field::default() };
            let mut r = Rules::new(stage, 1, &field, &mut acts);
            let (mut placed, mut healed, mut doors, mut most) = (0, 0, 0, 0);
            let mut age = [0u32; RECORDS];
            let mut boss = 0;
            let events = r.stage.start.iter().chain(&r.stage.triggers).flat_map(|l| &l.subs).flat_map(|s| &s.events);
            let named =
                |kind| events.clone().filter(move |e| e.kind == kind).map(|e| e.w[0] as i16).collect::<Vec<_>>();
            // The USA disc's doors have no motions, only events that open them.
            let (freed, doorway) = (named(12), named(5));
            while r.over.is_none() && r.frames < 60 * 60 * 20 {
                for act in acts.drain(..) {
                    match act {
                        Act::Start(p) => field.players[0].at = p.at.into(),
                        Act::Place { slot, at, hp, .. } => {
                            field.soldiers[slot] = Seen { at: at.at.into(), hp: hp.into(), struck: false };
                            age[slot] = 0;
                            placed += 1;
                        }
                        Act::Fell(k) => field.soldiers[k].hp = 0,
                        Act::Boss(p) => field.boss = Seen { at: p.at.into(), hp: 100, struck: false },
                        Act::Heal { .. } => healed += 1,
                        Act::Door => doors += 1,
                        _ => {}
                    }
                }
                most = most.max(r.living());
                let me = field.players[0].at;
                let up = |k: &usize| r.enemies[*k].as_ref().is_some_and(|e| e.placed && !e.dead);
                let far = |k: usize| Vec2::new(field.soldiers[k].at.x - me.x, field.soldiers[k].at.z - me.z).length();
                let prey = (0..RECORDS).filter(up).min_by(|&a, &b| far(a).total_cmp(&far(b)));
                let prey = prey.filter(|_| !r.landing);
                let close = prey.is_some_and(|k| far(k) < 1200.);
                for (k, seen) in field.soldiers.iter_mut().enumerate() {
                    seen.struck = false;
                    if prey == Some(k) && close {
                        age[k] += 1;
                        seen.struck = age[k] == 10;
                        if age[k] > 20 {
                            seen.hp = 0;
                        }
                    }
                }
                if r.boss {
                    boss += 1;
                    if boss > 400 {
                        field.boss.hp = 0;
                    }
                }
                if r.hold == 0 && !r.landing {
                    let p = &mut field.players[0].at;
                    let to = prey.map_or(r.look, |k| field.soldiers[k].at) - *p;
                    let to = Vec2::new(to.x, to.z).clamp_length_max(if close { 0. } else { 60. });
                    // A shut door ahead stops the walk.
                    let shut = r.stage.objects.iter().zip(&r.doors).any(|(o, d)| {
                        let v = Vec2::new(o.at[0] - p.x, o.at[2] - p.z);
                        let door = o.open.is_some() || doorway.contains(&o.id);
                        (door || freed.contains(&o.id) && r.stands(o.id))
                            && (!door || d.swing != Swing::Open)
                            && v.length() < 1800.
                            && v.dot(to) > 0.5 * v.length() * to.length()
                    });
                    let to = if shut && prey.is_none() { Vec2::ZERO } else { to };
                    *p += Vec3::new(to.x, 0., to.y);
                }
                let barriers = freed.clone();
                for id in barriers.into_iter().filter(|&id| r.breakable(id)).collect::<Vec<_>>() {
                    r.broke(id);
                }
                r.tick(&field, &mut acts);
            }
            println!(
                "stage {}: over {:?} boss {} after {} s, {placed} placed, {} felled, {most} at once, {healed} healed, {doors} doors, clock {}, score {}, at {:?} look {:?} flags {:?} living {}",
                arena - 11,
                r.over,
                r.boss,
                r.frames / 60,
                r.kills,
                r.timer,
                r.score,
                field.players[0].at,
                r.look,
                r.flags,
                r.living()
            );
            assert_eq!(r.over, Some(true), "stage {}", arena - 11);
        }
        Ok(())
    }
}
