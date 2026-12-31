//! The heart of the fourth stage. An energy core feeds on four crystals. Each
//! stands under a barrier on its own satellite, and they circle around the
//! room. The room's script says what happens when. How long it takes, how fast
//! things fly and how much they hurt are the numbers of the engine.
use super::{
    stage::{ABSENT, Piece},
    vm::Globals,
};
use glam::{Quat, Vec2, Vec3, Vec3Swizzles};

pub const CRYSTALS: usize = 4;
const LIVES: [u16; CRYSTALS] = [80, 80, 80, 350];
const ALL_LIVES: u16 = 3 * 80 + 350;
// Degrees in a tick, and how a satellite goes away.
const ORBIT: f32 = 3. / 60.;
const LEAVING: u32 = 240;
const LIFTS: f32 = 3. / 3600.;
// A barrier takes this long to rise or to fall.
const BARRIER: u32 = 90;
pub const DOME: f32 = 3.7;
const DOME_TALL: f32 = 7.;

// What the script reads and writes.
const SOULS: i32 = 250;
const RIDERS: i32 = 256;
const INTERVAL: i32 = 260;

// Modes of the core, the crystals and the souls.
const DONE: i32 = 2;
const HUNT: i32 = 6;
const HUNTED: i32 = 7;
const TO_FIRST: i32 = 8;
const TO_LAST: i32 = 11;
const FEEDS: i32 = 12;
const PATROL: i32 = 13;
const CLOSE: i32 = 6;
const OPEN: i32 = 7;
const CHARGE: i32 = 8;
const RISE_UP: i32 = 7;
const NONE: i32 = -1;
const GROWS: i32 = 6;
const ATTACKS: i32 = 7;
const FADES: i32 = 10;
const WAITS: i32 = 11;
const FLIES: i32 = 12;
const ARRIVED: i32 = 13;
const SCATTERS: i32 = 14;

/// How something flies: metres and degrees in seconds.
struct Drive {
    thrust: f32,
    brake: f32,
    slowest: f32,
    fastest: f32,
    bend: f32,
}
const HUNTER: Drive = Drive { thrust: 7., brake: 5., slowest: 2., fastest: 10., bend: 180. };
const SOUL: Drive = Drive { thrust: 15., brake: 10., slowest: 6., fastest: 12., bend: 240. };

#[derive(Clone, Copy)]
struct Flight {
    pos: Vec3,
    way: Vec3,
    speed: f32,
}
impl Flight {
    fn new(pos: Vec3) -> Self {
        Self { pos, way: Vec3::Y, speed: 0. }
    }
    /// One tick towards a place. `stop`: it wants to stay there.
    fn go(&mut self, to: Vec3, d: &Drive, stop: bool) -> f32 {
        let want = (to - self.pos).normalize_or(self.way);
        let angle = self.way.angle_between(want);
        let axis = self.way.cross(want).normalize_or(Vec3::X);
        // Something slow turns on the spot.
        let most = if self.speed <= d.slowest { f32::MAX } else { (d.bend / 60.).to_radians() };
        self.way = (Quat::from_axis_angle(axis, angle.min(most)) * self.way).normalize_or(want);
        let push = if angle < std::f32::consts::FRAC_PI_4 { d.thrust } else { -d.brake };
        self.speed = (self.speed + push / 60.).clamp(d.slowest, d.fastest);
        let left = self.pos.distance(to);
        let speed = if stop { self.speed.min(left * 4.) } else { self.speed };
        self.pos += self.way * speed / 60.;
        self.pos.distance(to)
    }
    fn on(&mut self) {
        self.pos += self.way * self.speed / 60.;
    }
}

struct Soul {
    fly: Flight,
    mode: i32,
    age: u32,
    // The crystal it came from, and its corner there.
    home: usize,
    // It met somebody or a wall.
    spent: bool,
}

pub struct Reactor {
    core: usize,
    crystals: [usize; CRYSTALS],
    // The satellite of every crystal: object, angle and distance.
    satellites: [(usize, f32, f32); CRYSTALS],
    /// How far each barrier is up, from 0 to 1.
    pub shields: [f32; CRYSTALS],
    pub lives: [u16; CRYSTALS],
    souls: Vec<Soul>,
    fly: Flight,
    corner: usize,
    passed: bool,
    // The beam and the core hurt once in a while, not in every tick.
    burnt: u32,
    rest: u32,
    fresh: bool,
}

impl Reactor {
    /// Nothing in a room without the core. `number`: of an object in the layout.
    pub fn new(pieces: &[Piece], number: impl Fn(&Piece, u16) -> Option<f32>) -> Option<Self> {
        let find = |end: &str| pieces.iter().position(|p| p.name.contains("BossStage04") && p.name.ends_with(end));
        let core = find("Core_p00_000000")?;
        let crystals =
            [find("Cry_p00_000000")?, find("Cry_p00_000001")?, find("Cry_p00_000002")?, find("Cry_p01_000000")?];
        let ring = |end| {
            let i = find(end)?;
            Some((i, number(&pieces[i], 0x112)?, number(&pieces[i], 0x114)?))
        };
        // In the order in which the script counts them.
        let satellites =
            [ring("Sat_p00_000003")?, ring("Sat_p00_000000")?, ring("Sat_p00_000002")?, ring("Sat_p00_000001")?];
        let fly = Flight::new(pieces[core].at);
        let souls = (0..CRYSTALS).map(|_| Soul { fly, mode: NONE, age: 0, home: 0, spent: false }).collect();
        Some(Self {
            core,
            crystals,
            satellites,
            shields: [1.; CRYSTALS],
            lives: LIVES,
            souls,
            fly,
            corner: 0,
            passed: false,
            burnt: 0,
            rest: 0,
            fresh: true,
        })
    }

    /// What is left of all crystals, from 0 to 1.
    pub fn life(&self) -> f32 {
        f32::from(self.lives.iter().sum::<u16>()) / f32::from(ALL_LIVES)
    }
    pub fn crystal(&self, piece: usize) -> Option<usize> {
        self.crystals.iter().position(|c| *c == piece)
    }
    pub fn open(&self, piece: usize) -> bool {
        self.crystal(piece).is_some_and(|k| self.shields[k] == 0. && self.lives[k] > 0)
    }
    /// The places of the souls, and how large each is, from 0 to 1.
    pub fn souls(&self) -> impl Iterator<Item = (Vec3, f32)> + '_ {
        self.souls.iter().filter(|s| s.mode != NONE).map(|s| {
            let size = match s.mode {
                GROWS => s.age as f32 / 120.,
                FADES => 1. - s.age as f32 / 20.,
                SCATTERS => 1. - s.age as f32 / 60.,
                _ => 1.,
            };
            (s.fly.pos, size.clamp(0., 1.))
        })
    }

    /// Damage to a crystal. True if it broke.
    pub fn wound(&mut self, piece: usize, damage: u16) -> bool {
        let Some(k) = self.crystal(piece).filter(|_| self.open(piece)) else { return false };
        self.lives[k] = self.lives[k].saturating_sub(damage);
        self.lives[k] == 0
    }
    /// A beam sweeps over a crystal for many ticks and burns it only now and then.
    pub fn burns(&mut self) -> bool {
        let ready = self.burnt == 0;
        if ready {
            self.burnt = 30;
        }
        ready
    }

    /// Nobody walks into a dome from outside. Whoever is in it can leave.
    pub fn push(&self, pieces: &[Piece], pos: &mut Vec3, radius: f32) {
        for (k, c) in self.crystals.iter().enumerate().filter(|(k, _)| self.shields[*k] >= 1.) {
            let at = pieces[*c].place();
            let d = (*pos - at).xz();
            let edge = DOME + radius;
            let near = d.length();
            if self.lives[k] > 0 && (-1.5..DOME_TALL).contains(&(pos.y - at.y)) && (DOME - 0.4..edge).contains(&near) {
                let out = d.normalize_or(Vec2::X) * (edge - near);
                *pos += Vec3::new(out.x, 0., out.y);
            }
        }
    }

    /// What touches somebody: the way it pushes and how much it hurts.
    pub fn touch(&mut self, pieces: &[Piece], feet: Vec3) -> Option<(Vec2, u16)> {
        let middle = feet + Vec3::Y;
        let from = |at: Vec3| (middle - at).xz().normalize_or(Vec2::X);
        let near = |at: Vec3, r: f32| {
            let low = at.y.clamp(feet.y + 0.3, feet.y + 1.5);
            at.distance(feet.with_y(low)) < r + 0.3
        };
        for s in self.souls.iter_mut().filter(|s| s.mode == ATTACKS && !s.spent) {
            if near(s.fly.pos, 0.5) {
                s.spent = true;
                return Some((from(s.fly.pos), 30));
            }
        }
        let core = &pieces[self.core];
        if self.rest == 0 && core.shown() && near(self.fly.pos, 1.) {
            self.rest = 30;
            return Some((from(self.fly.pos), 50));
        }
        None
    }

    /// One tick. `free`: is the way between two places open?
    pub fn tick(
        &mut self,
        pieces: &mut [Piece],
        globals: &mut Globals,
        near: &[Vec3],
        free: impl Fn(Vec3, Vec3) -> bool,
    ) {
        if std::mem::take(&mut self.fresh) {
            globals.extend((0..CRYSTALS as i32).map(|i| (SOULS + i, NONE)));
            globals.insert(INTERVAL, 30);
        }
        self.burnt = self.burnt.saturating_sub(1);
        self.rest = self.rest.saturating_sub(1);
        self.circle(pieces, globals, near);
        self.charge(pieces, globals);
        self.fly(pieces, near);
        self.drift(pieces, globals, near, free);
    }

    fn circle(&mut self, pieces: &mut [Piece], globals: &mut Globals, near: &[Vec3]) {
        for (k, (i, angle, far)) in self.satellites.iter_mut().enumerate() {
            *angle = (*angle + ORBIT) % 360.;
            let way = Vec2::from_angle(angle.to_radians());
            let p = &mut pieces[*i];
            let mut shift = Vec3::new(way.y * *far, 0., way.x * *far);
            if p.mode == RISE_UP {
                p.frame += 1;
                shift.y = 0.5 * LIFTS * (p.frame * p.frame) as f32;
                if p.frame >= LEAVING {
                    p.mode = ABSENT;
                }
            }
            p.carry(shift);
            let (at, shown) = (p.place(), p.shown());
            let on = shown && near.iter().any(|n| (n.y - at.y).abs() < 0.3 && n.xz().distance(at.xz()) < 4.4);
            globals.insert(RIDERS + k as i32, i32::from(on));
            pieces[self.crystals[k]].carry(shift);
        }
    }

    fn charge(&mut self, pieces: &mut [Piece], globals: &mut Globals) {
        for (k, c) in self.crystals.iter().enumerate() {
            let p = &mut pieces[*c];
            if !matches!(p.mode, CLOSE | OPEN | CHARGE) {
                continue;
            }
            p.frame += 1;
            let part = p.frame as f32 / BARRIER as f32;
            match p.mode {
                CLOSE => self.shields[k] = self.shields[k].max(part.min(1.)),
                OPEN => self.shields[k] = self.shields[k].min((1. - part).max(0.)),
                _ => {
                    let every = globals.get(&INTERVAL).map_or(30, |n| (*n).max(1)) as u32;
                    if p.frame.is_multiple_of(every) {
                        let n = (p.frame / every) as usize - 1;
                        if let Some(s) = self.souls.get_mut(n) {
                            *s = Soul { fly: Flight::new(p.place()), mode: GROWS, age: 0, home: k, spent: false };
                            globals.insert(SOULS + n as i32, GROWS);
                        }
                    }
                    if p.frame >= every * CRYSTALS as u32 {
                        p.mode = DONE;
                    }
                    continue;
                }
            }
            if p.frame >= BARRIER {
                p.mode = DONE;
            }
        }
    }

    fn fly(&mut self, pieces: &mut [Piece], near: &[Vec3]) {
        // The middle of the floor, under the ring of the satellites.
        let centre = pieces[self.crystals[0]].at - Vec3::Y * 6.;
        let above = |k: usize| pieces[self.crystals[k]].place() + Vec3::Y * 4.;
        let feeds = self.corner.min(CRYSTALS - 1);
        let mut mode = pieces[self.core].mode;
        let frame = pieces[self.core].frame;
        match mode {
            PATROL => {
                // From corner to corner of a star over the floor.
                let k = frame as usize % 5;
                let way = Vec2::from_angle([0., 0.4, 0.8, 0.2, 0.6][k] * std::f32::consts::TAU) * 4.;
                let to = centre + Vec3::new(way.x, if k.is_multiple_of(2) { 8. } else { 7. }, way.y);
                if self.fly.go(to, &HUNTER, false) < 1. {
                    pieces[self.core].frame += 1;
                }
            }
            HUNT => {
                if frame == 0 {
                    self.passed = false;
                }
                let gap = |p: &Vec3| p.distance_squared(self.fly.pos);
                match near.iter().min_by(|a, b| gap(a).total_cmp(&gap(b))) {
                    Some(p) if !self.passed => {
                        self.passed = self.fly.go(*p + Vec3::Y, &HUNTER, false) < 1.2 || frame > 300;
                        pieces[self.core].frame = if self.passed { 1000 } else { frame + 1 };
                    }
                    Some(_) if frame < 1040 => {
                        self.fly.way = (self.fly.way + Vec3::Y * 0.04).normalize_or(Vec3::Y);
                        self.fly.on();
                        pieces[self.core].frame = frame + 1;
                    }
                    _ => mode = HUNTED,
                }
            }
            TO_FIRST..=TO_LAST => {
                self.corner = (mode - TO_FIRST) as usize;
                if self.fly.go(above(self.corner), &HUNTER, true) <= 0.5 {
                    mode = FEEDS;
                }
            }
            FEEDS => self.fly.pos = self.fly.pos.lerp(above(feeds), 0.2),
            _ => {}
        }
        let p = &mut pieces[self.core];
        p.mode = mode;
        let shift = self.fly.pos - p.at;
        p.carry(shift);
    }

    fn drift(&mut self, pieces: &[Piece], globals: &mut Globals, near: &[Vec3], free: impl Fn(Vec3, Vec3) -> bool) {
        for (n, s) in self.souls.iter_mut().enumerate() {
            let key = SOULS + n as i32;
            let asked = globals.get(&key).copied().unwrap_or(NONE);
            if asked != s.mode {
                // There is nothing left to send away.
                s.mode = if s.mode == NONE && asked != GROWS { NONE } else { asked };
                s.age = 0;
            }
            s.age += 1;
            let way = Vec2::from_angle(n as f32 * std::f32::consts::FRAC_PI_2) * 3.;
            let corner = pieces[self.crystals[s.home]].place() + Vec3::new(way.x, 1., way.y);
            match s.mode {
                GROWS | WAITS => {
                    s.fly.pos = corner;
                    if s.mode == GROWS && s.age >= 120 {
                        s.mode = WAITS;
                    }
                }
                FLIES if s.fly.go(self.fly.pos, &SOUL, false) < 0.6 => s.mode = ARRIVED,
                ARRIVED => s.fly.pos = self.fly.pos,
                ATTACKS => {
                    let before = s.fly.pos;
                    let gap = |p: &Vec3| p.distance_squared(before);
                    match near.iter().min_by(|a, b| gap(a).total_cmp(&gap(b))) {
                        Some(p) => _ = s.fly.go(*p + Vec3::Y, &SOUL, false),
                        None => s.fly.on(),
                    }
                    if s.spent || s.age > 480 || s.age > 20 && !free(before, s.fly.pos) {
                        s.mode = FADES;
                        s.age = 0;
                    }
                }
                SCATTERS => {
                    let out = (s.fly.pos - self.fly.pos).with_y(0.).normalize_or(Vec3::new(way.x, 0., way.y) / 3.);
                    s.fly.pos += out * 0.1;
                    if s.age >= 60 {
                        s.mode = NONE;
                    }
                }
                FADES if s.age >= 20 => s.mode = NONE,
                _ => {}
            }
            globals.insert(key, s.mode);
        }
    }

    pub fn mark(&self) -> u32 {
        let souls = self.souls.iter().fold(self.fly.pos.x.to_bits(), |h, s| {
            h.rotate_left(5) ^ s.fly.pos.x.to_bits() ^ s.fly.pos.z.to_bits() ^ s.mode as u32
        });
        self.lives.iter().fold(souls, |h, l| h.rotate_left(7) ^ u32::from(*l))
    }
}
