//! The upper floor of Laboratory A, area 1. Coordinates in the EVB and
//! room meshes are millimetres. Movement here is in metres per 60 Hz tick.
use crate::{Page, Session, audio};
use glam::Vec2;
use kumite_sdk::{self as sdk, Input, Key, button};

#[derive(serde::Deserialize)]
pub struct Assets {
    #[serde(default)]
    pub stages: Vec<tour::Stage>,
    pub hud: Vec<Hud>,
    pub room: crate::script::Asset,
    pub jin: crate::script::Asset,
    pub soldier: crate::script::Asset,
}

pub const FLOOR: f32 = 8.;
pub const LIFE: u8 = 100;
pub const GUARD_LIFE: u8 = 48;
const OBJECTS: [(&str, Vec2); 3] = [
    ("gim_lab_boxA_col_p00_000131", Vec2::new(105., 17.)),
    ("gim_lab_boxA_col_p00_000130", Vec2::new(105., 11.)),
    (DOOR_NAME, Vec2::new(112., 30.5)),
];
const DOOR: usize = 2;
mod crew;
mod moves;
mod tour;
use crate::fight::Impact;
pub use crew::{Crew, overhead};
use moves::Strike;
pub use tour::Tour;

#[derive(serde::Deserialize)]
pub struct Hud {
    pub file: String,
    pub slot: u32,
}

pub const DOOR_NAME: &str = "gim_lab_doorA_col_p00_000125";
// Every seat but the first wears another shade.
pub const TINTS: [Option<[f32; 3]>; 4] =
    [None, Some([0.78, 0.92, 1.35]), Some([0.8, 1.12, 0.78]), Some([1.22, 1.08, 0.72])];
const PUNCH: u16 = 1;
const GUARD: u16 = 2;
const KICK: u16 = 4;
const JUMP: u16 = 8;
const LOCK: u16 = button::TAG | button::SHOULDERS[2];
const CHANGE: u16 = button::SHOULDERS[1] | button::SHOULDERS[3] | button::TARGET;
// Marks the bodies of the current contact until its length is known.
const HELD: u8 = u8::MAX;
const START_RUN: u32 = 36;
const FLIGHT: u8 = 48;
const BOOM: f32 = 4.6;
// One picture for several players needs more room.
const WIDE_BOOM: f32 = 6.4;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Play,
    Paused,
    Defeat,
    Clear,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Action {
    Stand,
    StartRun,
    Run,
    Walk,
    Back,
    Left,
    Right,
    Guard,
    Block,
    Jump,
    Land,
    Hurt,
    BodyHit,
    Down,
    Rise,
    Strike(Strike),
}

pub struct Body {
    pub pos: Vec2,
    pub facing: Vec2,
    pub hp: u8,
    action: Action,
    pub frame: u32,
    air: u8,
    velocity: Vec2,
    push: Vec2,
    contacted: bool,
    // Ticks this body holds still after a hit in a group.
    halt: u8,
}

impl Body {
    fn new(pos: Vec2, facing: Vec2, hp: u8) -> Self {
        Self {
            pos,
            facing,
            hp,
            action: Action::Stand,
            frame: 0,
            air: 0,
            velocity: Vec2::ZERO,
            push: Vec2::ZERO,
            contacted: false,
            halt: 0,
        }
    }
    fn set(&mut self, a: Action) {
        if a != self.action {
            self.frame = 0;
            self.action = a;
            self.contacted = false;
        }
    }
    fn fallen(&self) -> bool {
        matches!(self.action, Action::Down | Action::Rise)
    }
    fn free(&self) -> bool {
        matches!(
            self.action,
            Action::Run
                | Action::StartRun
                | Action::Walk
                | Action::Back
                | Action::Left
                | Action::Right
                | Action::Stand
                | Action::Guard
                | Action::Jump
        )
    }
    fn advance(&mut self, pass: [bool; 3]) {
        self.frame = self.frame.wrapping_add(1);
        if self.push.length_squared() > 0.000001 {
            slide(self, self.push, pass);
            self.push *= 0.89;
        }
        if self.air > 0 {
            self.air -= 1;
            if self.air == 0 {
                self.set(Action::Land);
                self.velocity = Vec2::ZERO;
                return;
            }
        }
        match self.action {
            Action::StartRun if self.frame >= START_RUN => self.set(Action::Run),
            Action::Strike(s) if self.frame >= s.data().end => {
                self.set(if self.air > 0 { Action::Jump } else { Action::Stand })
            }
            Action::Down if self.hp > 0 && self.frame >= 50 => self.set(Action::Rise),
            Action::Rise if self.frame >= 48 => self.set(Action::Stand),
            Action::Block if self.frame >= 12 => self.set(Action::Guard),
            Action::Land if self.frame >= 8 => self.set(Action::Stand),
            Action::Hurt | Action::BodyHit if self.frame >= 22 => self.set(Action::Stand),
            _ => {}
        }
    }
    pub fn height(&self) -> f32 {
        if self.air == 0 {
            return 0.;
        }
        // Vertical displacement in naco_jump11, through first floor contact.
        // Air strikes use their own torso pose but follow the same flight.
        let f = f32::from(FLIGHT - self.air);
        let t = ((f - 8.) / 40.).clamp(0., 1.);
        4. * 2.62 * t * (1. - t)
    }
    pub fn motion(&self, hero: bool) -> (&'static str, u32, bool) {
        use Action::*;
        let clip = match self.action {
            Stand if hero => "amjz_kamae",
            Stand => "nken_kamae02",
            StartRun => "naco_run00",
            Run => "naco_run01",
            Walk => "naco_walk02",
            Back => "naco_walkb",
            Left => "naco_wkleft_4",
            Right => "naco_wkright_4",
            Hurt => "Tco_y_kao100",
            BodyHit => "Tco_y_hara",
            Down if self.frame < 50 => "dwfkao00",
            Rise => "naco_Uaohs",
            Down => "noco_ao",
            Guard => "naco_gurd",
            Block => "naco_gurd2hm",
            Jump => return ("naco_jump11", u32::from(FLIGHT - self.air), false),
            Land => "naco_chaku",
            Strike(s) => s.data().clip,
        };
        (clip, self.frame, matches!(self.action, Stand | Run | Guard | Walk | Back | Left | Right))
    }
    fn hit(&mut self, s: Strike, dir: Vec2) {
        self.hp = self.hp.saturating_sub(s.data().damage);
        self.air = 0;
        self.velocity = Vec2::ZERO;
        let knockdown = self.hp == 0 || matches!(s, Strike::P4 | Strike::K4 | Strike::Mid | Strike::Slide);
        self.set(if knockdown {
            Action::Down
        } else if s.kick() {
            Action::BodyHit
        } else {
            Action::Hurt
        });
        self.push = dir
            * if knockdown {
                0.33
            } else if s.kick() {
                0.058
            } else {
                0.031
            };
        self.frame = 0;
    }
    fn move_attack(&mut self, s: Strike, pass: [bool; 3]) -> bool {
        let m = s.data();
        slide(self, self.facing * m.travel(self.frame), pass);
        if self.frame + 3 == m.contact {
            audio::play(35, if s.kick() { 31 } else { 30 }, 0.23, None);
        }
        !self.contacted && (m.contact.saturating_sub(1)..=m.contact + 3).contains(&self.frame)
    }
}

/// One Jin with his own camera and lock-on. Alone, or one of a group.
pub struct Hero {
    pub jin: Body,
    pub seat: usize,
    pub crew: Crew,
    pub camera: Vec2,
    heading: Vec2,
    shoulder: f32,
    camera_rise: f32,
    previous: u16,
    pending: Option<(bool, u8)>,
    pub locked: Option<usize>,
    pub hits: u8,
    combo_time: u8,
    // The guards around him take turns.
    next_guard: usize,
    wait: u8,
    // How far a partner has helped him up, and how long he is out of sight.
    help: u8,
    astray: u8,
}

impl Hero {
    fn new(seat: usize, crew: Crew) -> Self {
        // Player entry. The others start behind and beside him.
        let start = [(120., 16.), (122., 14.), (122., 17.), (124., 15.5)][seat];
        Self {
            jin: Body::new(start.into(), -Vec2::X, LIFE),
            seat,
            crew,
            camera: -Vec2::X,
            heading: -Vec2::X,
            shoulder: 0.,
            camera_rise: 0.,
            previous: 0,
            pending: None,
            locked: None,
            hits: 0,
            combo_time: 0,
            next_guard: 0,
            wait: 0,
            help: 0,
            astray: 0,
        }
    }

    fn eye(&self, room: &Room, boom: f32) -> Vec2 {
        // Stop before the first wall, even when the far end of the
        // camera ray would fall inside another walkable strip.
        let mut distance = 0.;
        let mut direction = self.camera;
        // Against the side of the passage let the boom slide inwards
        // rather than snapping up to an overhead camera at lock-on.
        let p = self.jin.pos;
        if p.x < 108. && p.y >= 40. && self.camera.x.abs() > 0.4 {
            let desired_z = (p.y - self.camera.y * boom + self.shoulder).clamp(40.55, 43.45);
            let z = (p.y - desired_z) / boom;
            direction = Vec2::new((1. - z * z).sqrt().copysign(self.camera.x), z);
        }
        for _ in 0..(boom * 10.) as usize {
            if !allowed(self.jin.pos - direction * (distance + 0.1), room.pass, 0.17) {
                let mut step = 0.05;
                for _ in 0..5 {
                    if allowed(self.jin.pos - direction * (distance + step), room.pass, 0.17) {
                        distance += step;
                    }
                    step *= 0.5;
                }
                break;
            }
            distance += 0.1;
        }
        self.jin.pos - direction * distance
    }

    // The target overlay uses the very same lens as the 3D pass.
    fn lens(&self, room: &Room, boom: f32) -> ([f32; 3], [f32; 3], f32) {
        let eye = self.eye(room, boom);
        let d = eye.distance(self.jin.pos);
        let t = (1. - d / boom).clamp(0., 1.);
        let close = t * t * (3. - 2. * t);
        let rise = self.camera_rise;
        // Look over the partners who follow the leader.
        let above = if boom > BOOM { 1.25 * (1. - close) } else { 0. };
        let aim = self.jin.pos + self.camera * (1.25 - 1.04 * close);
        let from = [eye.x, FLOOR + 2.16 + 2.95 * close + rise + above, eye.y];
        let to = [aim.x, FLOOR + 1.48 - 0.66 * close + rise, aim.y];
        (from, to, 2. * (0.75 * 31_f32.to_radians().tan()).atan())
    }

    fn direction(&mut self, room: &Room, pad: u16, shared: Option<Vec2>) -> Vec2 {
        let axes = button::UP | button::DOWN | button::LEFT | button::RIGHT;
        let held = |k| f32::from(u8::from(pad & k != 0));
        let forward = held(button::UP) - held(button::DOWN);
        let side = held(button::RIGHT) - held(button::LEFT);
        // Keep the direction of a held stick in world space as the
        // camera swings round. A fresh deflection uses the new camera.
        if let (Some(i), None) = (self.locked, shared) {
            self.heading = (room.soldiers[i].pos - self.jin.pos).normalize_or(self.camera);
        } else if (pad ^ self.previous) & (axes | LOCK) != 0 {
            self.heading = shared.unwrap_or(self.camera);
        }
        (self.heading * forward + self.heading.perp() * side).normalize_or_zero()
    }

    fn target(&mut self, room: &Room, pad: u16, press: u16) {
        if pad & LOCK == 0 || self.jin.hp == 0 || !room.pass[DOOR] || self.jin.pos.y < 39. {
            self.locked = None;
            return;
        }
        let visible = |i: usize| {
            let e = &room.soldiers[i];
            e.hp > 0 && !e.fallen() && e.pos.distance(self.jin.pos) < 9.
        };
        let current = self.locked.filter(|&i| visible(i));
        let count = room.soldiers.len();
        let next = current.and_then(|i| (1..count).map(|k| (i + k) % count).find(|&k| visible(k)));
        if press & CHANGE != 0 && next.is_some() {
            self.locked = next;
        } else {
            self.locked = current.or_else(|| {
                (0..count).filter(|&i| visible(i)).min_by(|&i, &j| {
                    let gap = |k: usize| room.soldiers[k].pos.distance_squared(self.jin.pos);
                    gap(i).total_cmp(&gap(j))
                })
            });
        }
    }

    fn steer(&mut self, room: &Room, dir: Vec2) {
        self.camera_rise += (self.jin.height() * 0.61 - self.camera_rise) * 0.14;
        // Keep the target visible past Jin's shoulder. Keep the chosen
        // side until release, even when a sidestep crosses the centre.
        let offset = if self.locked.is_some() {
            if self.shoulder.abs() < 0.08 {
                1.62_f32.copysign(42. - self.jin.pos.y)
            } else {
                1.62_f32.copysign(self.shoulder)
            }
        } else {
            0.
        };
        self.shoulder += (offset - self.shoulder) * 0.13;
        let want = if let Some(i) = self.locked {
            let d = (room.soldiers[i].pos - self.jin.pos).normalize_or(self.camera);
            // In close quarters let the fighters cross in the frame.
            // Only reverse the chase camera after a clear side change.
            if d.x.abs() < 0.55 && self.camera.x.abs() > 0.5 {
                Vec2::new(0.85_f32.copysign(self.camera.x), d.y * 0.5).normalize()
            } else {
                d
            }
        } else if dir != Vec2::ZERO && dir.dot(self.camera) > -0.65 {
            dir
        } else {
            return;
        };
        let rate = if self.locked.is_some() { 0.085 } else { 0.045 };
        self.camera = turn(self.camera, want, rate);
    }

    fn strike(&mut self, room: &Room, s: Strike) {
        let jin = &mut self.jin;
        if let Some(d) = room
            .soldiers
            .iter()
            .enumerate()
            .filter(|(i, e)| e.hp > 0 && !e.fallen() && self.locked.is_none_or(|k| *i == k))
            .map(|(_, e)| e.pos - jin.pos)
            .filter(|d| d.length() < 2.6 && d.normalize_or_zero().dot(jin.facing) > 0.52)
            .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()))
        {
            jin.facing = d.normalize_or(jin.facing);
        }
        jin.set(Action::Strike(s));
        self.pending = None;
    }

    fn attack(&mut self, room: &mut Room, s: Strike) {
        if !self.jin.move_attack(s, room.pass) {
            return;
        }
        let jin = &self.jin;
        let reach = if s.kick() { 1.58 } else { 1.35 };
        let height = jin.height()
            + match s {
                Strike::Slide => 0.48,
                Strike::AirK => 0.62,
                _ if s.kick() => 1.12,
                _ => 1.36,
            };
        let tip = jin.pos + jin.facing * (reach - 0.42);
        // Check the limb against each panel's nearest point, including
        // glancing contact near an edge, not just the centre of a crate.
        for (i, (_, center)) in OBJECTS.iter().enumerate() {
            if room.pass[i] || i == DOOR && room.lift.is_some() || i != DOOR && height > 2.1 {
                continue;
            }
            let extent = if i == DOOR { Vec2::new(2., 0.2) } else { Vec2::splat(1.2) };
            let point = tip.clamp(*center - extent, *center + extent);
            let d = point - jin.pos;
            if point.distance(tip) < 0.48 && d.dot(jin.facing) > 0. {
                if i == DOOR {
                    room.lift = Some(0);
                } else {
                    room.pass[i] = true;
                    room.score += 100;
                }
                self.jin.contacted = true;
                self.jin.halt = room.contact(point, height, false, s.kick());
                return;
            }
        }
        if height > 1.95 {
            return;
        }
        let mut hit = None;
        for (i, e) in room.soldiers.iter_mut().enumerate() {
            let d = e.pos - jin.pos;
            let along = d.dot(jin.facing);
            let across = d.dot(jin.facing.perp()).abs();
            if e.hp == 0 || e.fallen() || along < 0.25 || along > reach || across > if s.kick() { 0.76 } else { 0.54 } {
                continue;
            }
            e.hit(s, jin.facing);
            e.halt = HELD;
            if e.hp == 0 {
                room.score += 500;
            }
            if e.fallen() && self.locked == Some(i) {
                self.locked = None;
            }
            self.hits = self.hits.saturating_add(1);
            self.combo_time = 66;
            hit = Some(e.pos - jin.facing * 0.3);
        }
        if let Some(p) = hit {
            self.jin.contacted = true;
            self.jin.halt = room.contact(p, height, false, s.kick());
            for e in room.soldiers.iter_mut().filter(|e| e.halt == HELD) {
                e.halt = self.jin.halt;
            }
        }
    }
    fn control(&mut self, room: &mut Room, pad: u16, press: u16, dir: Vec2) {
        use Action::*;
        let can_turn = self.jin.free() || matches!(self.jin.action, Strike(s) if self.jin.frame+3<s.data().contact);
        if can_turn {
            if let Some(i) = self.locked {
                let d = room.soldiers[i].pos - self.jin.pos;
                self.jin.facing = turn(self.jin.facing, d.normalize_or(self.jin.facing), 0.33);
            } else if dir != Vec2::ZERO && self.jin.free() {
                self.jin.facing = turn(self.jin.facing, dir, 0.35);
            }
        }
        if self.jin.free() {
            if press & JUMP != 0 && self.jin.air == 0 {
                self.jin.air = FLIGHT;
                self.jin.velocity = dir * 0.087;
                self.jin.set(Jump);
            }
            if let Some((kick, _)) = self.pending {
                let attack = match (kick, self.jin.air > 0) {
                    (true, true) => moves::Strike::AirK,
                    (false, true) => moves::Strike::AirP,
                    (true, false) if self.jin.action == Run && dir != Vec2::ZERO => moves::Strike::Slide,
                    (true, false) => moves::Strike::K,
                    _ => moves::Strike::P,
                };
                self.strike(room, attack);
            } else if self.jin.air == 0 {
                let action = if pad & GUARD != 0 {
                    Guard
                } else if dir == Vec2::ZERO {
                    Stand
                } else if self.locked.is_some() {
                    match dir.dot(self.jin.facing) {
                        d if d > 0.6 => Walk,
                        d if d < -0.6 => Back,
                        _ if dir.dot(self.jin.facing.perp()) > 0. => Right,
                        _ => Left,
                    }
                } else if self.jin.action == Run {
                    Run
                } else {
                    StartRun
                };
                self.jin.set(action);
            }
        } else if let Strike(s) = self.jin.action
            && let Some((k, _)) = self.pending
            && self.jin.frame >= s.data().cancel
            && let Some(next) = s.follow(k)
        {
            self.strike(room, next);
        }
        if self.jin.air > 0 {
            self.jin.velocity = self.jin.velocity.lerp(dir * 0.09, 0.052);
            let v = self.jin.velocity;
            slide(&mut self.jin, v, room.pass);
        } else {
            let speed = match self.jin.action {
                StartRun => 0.026 + 0.093 * (self.jin.frame as f32 / START_RUN as f32),
                Run => 3.8 / 32.,
                Walk => 1.8 / 34.,
                Back => 1.57 / 40.,
                Left | Right => 1.715 / 30.,
                _ => 0.,
            };
            let mut v = dir * speed;
            // Guide a straight approach through the tapered entrance.
            // A lateral input always overrides this small correction.
            if (23.0..38.).contains(&self.jin.pos.y) && dir.y > 0.98 {
                let edge = (112. - self.jin.pos.x).clamp(-3., 3.);
                v.x += (edge - edge.clamp(-0.28, 0.28)).clamp(-speed * 0.4, speed * 0.4);
            }
            slide(&mut self.jin, v, room.pass);
        }
        if let Strike(s) = self.jin.action {
            self.attack(room, s);
        }
    }
}

/// What everybody shares: the guards, the door and the crates.
pub struct Room {
    pub soldiers: Vec<Body>,
    pub score: u32,
    // The first two flags are the crates. The last is clearance under the door.
    pass: [bool; 3],
    lift: Option<u8>,
    pub impact: Option<Impact>,
    freeze: u8,
    engaged: bool,
    group: bool,
}

impl Room {
    fn new(players: usize) -> Self {
        // The first active pair (EVB records 360 and 361). Each further
        // player brings one more guard.
        let guard = |i: usize| {
            let (row, side) = ((i / 2) as f32, (i % 2) as f32);
            Body::new(Vec2::new(91. - 2. * row, 41. + 2. * side), Vec2::X, GUARD_LIFE)
        };
        Self {
            soldiers: (0..players + 1).map(guard).collect(),
            score: 0,
            pass: [false; 3],
            lift: None,
            impact: None,
            freeze: 0,
            engaged: false,
            group: players > 1,
        }
    }
    pub fn hidden(&self, name: &str) -> bool {
        OBJECTS[..DOOR].iter().enumerate().any(|(i, (n, _))| self.pass[i] && *n == name)
    }
    pub fn door_height(&self) -> f32 {
        // The panel starts moving on contact, clears Jin partway through
        // its stroke and comes to rest in the lintel.
        let t = f32::from(self.lift.unwrap_or(0)) / 36.;
        4.6 * t * t * (3. - 2. * t)
    }
    fn remaining(&self) -> usize {
        self.soldiers.iter().filter(|e| e.hp > 0).count()
    }

    // The ticks that both sides hold still.
    fn contact(&mut self, point: Vec2, height: f32, blocked: bool, kick: bool) -> u8 {
        self.impact = Some(Impact { point, height: FLOOR + height, blocked, by: None, age: 0, drift: Vec2::ZERO });
        let still = if blocked {
            2
        } else if kick {
            5
        } else {
            3
        };
        audio::play(
            35,
            if blocked {
                2
            } else if kick {
                16
            } else {
                7
            },
            0.4,
            None,
        );
        // A group plays on while two of them collide.
        if self.group {
            return still;
        }
        self.freeze = still;
        0
    }
}

pub struct Run {
    pub heroes: Vec<Hero>,
    pub room: Room,
    pub state: State,
    pub ticks: u32,
    // Several players on one device look through the camera of the leader.
    shared: bool,
    lead: usize,
    // The hero of this device in a network game. Never part of the match.
    own: Option<usize>,
    // Ticks since the end, for the way back to the lobby.
    pub over: u16,
}

impl Default for Run {
    fn default() -> Self {
        Self::group([Crew::Player, Crew::Nobody, Crew::Nobody, Crew::Nobody])
    }
}

impl Run {
    fn play(&mut self, pads: [u16; 4]) {
        let lead = self.leading();
        if lead != self.lead {
            self.heroes[lead].camera = self.heroes[self.lead].camera;
            self.lead = lead;
        }
        let shared = self.shared.then(|| self.heroes[lead].camera);
        let mut steps = [(0, 0, Vec2::ZERO); 4];
        for (h, step) in steps.iter_mut().enumerate().take(self.heroes.len()) {
            let brain = (self.heroes[h].crew == Crew::Computer).then(|| self.think(h));
            let hero = &mut self.heroes[h];
            let pad = brain.map_or(pads[hero.seat], |b| b.0);
            let press = pad & !hero.previous;
            hero.target(&self.room, pad, press);
            let dir = match brain {
                Some((_, dir)) => dir,
                None => hero.direction(&self.room, pad, shared),
            };
            hero.previous = pad;
            if press & (PUNCH | KICK) != 0 {
                hero.pending = Some((press & KICK != 0, 24));
            }
            *step = (pad, press, dir);
        }
        let room = &mut self.room;
        if let Some(hit) = &mut room.impact {
            hit.age += 1;
            if hit.age >= 16 {
                room.impact = None;
            }
        }
        if let Some(f) = &mut room.lift {
            *f = (*f + 1).min(36);
            room.pass[DOOR] = room.door_height() > 2.05;
        }
        if room.freeze > 0 {
            room.freeze -= 1;
            return;
        }
        self.ticks = self.ticks.wrapping_add(1);
        for (hero, (pad, press, dir)) in self.heroes.iter_mut().zip(steps) {
            hero.combo_time = hero.combo_time.saturating_sub(1);
            if hero.combo_time == 0 {
                hero.hits = 0;
            }
            if hero.jin.halt > 0 {
                hero.jin.halt -= 1;
                continue;
            }
            hero.jin.advance(room.pass);
            if hero.jin.hp > 0 {
                hero.control(room, pad, press, dir);
            }
            hero.pending = hero.pending.and_then(|(k, n)| n.checked_sub(1).map(|t| (k, t)));
        }
        self.guards();
        if self.state == State::Defeat {
            return;
        }
        for (hero, (.., dir)) in self.heroes.iter_mut().zip(steps) {
            hero.steer(&self.room, dir);
        }
        self.partners();
        if self.room.remaining() == 0 && self.heroes.iter().any(|h| h.jin.hp > 0 && h.jin.pos.x < END) {
            self.state = State::Clear;
        }
    }

    // The hero a guard goes for: the closest who stands on the walkway.
    fn prey(&self, guard: &Body) -> Option<usize> {
        let open = |b: &Body| b.hp > 0 && b.pos.y >= 39. && b.pos.x <= 110.;
        (0..self.heroes.len()).filter(|&h| open(&self.heroes[h].jin)).min_by(|&a, &b| {
            let rank = |h: usize| {
                let jin = &self.heroes[h].jin;
                (jin.fallen(), jin.pos.distance_squared(guard.pos))
            };
            let (a, b) = (rank(a), rank(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
    }

    fn guards(&mut self) {
        let prey: Vec<_> = self.room.soldiers.iter().map(|e| self.prey(e)).collect();
        let room = &mut self.room;
        let count = room.soldiers.len();
        for (h, hero) in self.heroes.iter_mut().enumerate() {
            hero.wait = hero.wait.saturating_sub(1);
            let jin = &hero.jin;
            let ready = |&i: &usize| {
                let e = &room.soldiers[i];
                prey[i] == Some(h) && e.hp > 0 && e.free() && e.pos.distance(jin.pos) < 1.65
            };
            room.engaged |= jin.hp > 0 && room.soldiers.iter().any(|e| e.pos.distance(jin.pos) < 3.35);
            if !ready(&hero.next_guard)
                && let Some(i) = (1..count).map(|k| (hero.next_guard + k) % count).find(ready)
            {
                hero.next_guard = i;
            }
        }
        for (i, prey) in prey.into_iter().enumerate() {
            let e = &mut room.soldiers[i];
            if e.halt > 0 {
                e.halt -= 1;
                continue;
            }
            e.advance(room.pass);
            let Some(hero) = prey.map(|h| &mut self.heroes[h]) else { continue };
            if e.hp == 0 {
                continue;
            }
            let d = hero.jin.pos - e.pos;
            let gap = d.length();
            if e.free() {
                e.facing = turn(e.facing, d.normalize_or(e.facing), 0.16);
                // In PCSX2 the first pair meets the player at about x=94.7.
                // The second guard hangs back while his partner attacks.
                let hold = hero.jin.fallen()
                    || (!room.engaged && e.pos.x >= 94.65 - 2. * (i / 2) as f32)
                    || (hero.wait > 0 && hero.next_guard == i && gap < 2.2);
                if hold {
                    e.set(Action::Stand);
                } else if gap > 1.45 {
                    e.set(Action::Walk);
                    slide(e, e.facing * (1.8 / 34.), room.pass);
                } else if hero.wait == 0 && hero.next_guard == i && d.dot(e.facing) > 0.7 * gap {
                    e.set(Action::Strike(if i % 2 == 0 { Strike::Jab } else { Strike::Mid }));
                    hero.wait = 54;
                    hero.next_guard = (i + 1) % count;
                } else {
                    e.set(Action::Stand);
                }
            }
            if let Action::Strike(s) = e.action
                && e.move_attack(s, room.pass)
            {
                let jin = &mut hero.jin;
                let delta = jin.pos - e.pos;
                let dir = e.facing;
                let reach = if s.kick() { 1.53 } else { 1.24 };
                if (0.1..reach).contains(&delta.dot(dir))
                    && delta.dot(dir.perp()).abs() < 0.56
                    && !jin.fallen()
                    && jin.height() < 1.1
                    && !matches!(jin.action, Action::Hurt | Action::BodyHit)
                {
                    e.contacted = true;
                    let blocked = matches!(jin.action, Action::Guard | Action::Block) && jin.facing.dot(dir) < -0.25;
                    if blocked {
                        jin.set(Action::Block);
                        jin.push = dir * 0.016;
                    } else {
                        jin.hit(s, dir);
                        hero.pending = None;
                        hero.hits = 0;
                        if hero.crew == Crew::Player && self.own.is_none_or(|own| own == hero.seat) {
                            sdk::rumble(if self.own.is_some() { 0 } else { hero.seat as u8 }, 0.25, 0.22);
                        }
                    }
                    let point = hero.jin.pos - dir * 0.33;
                    let still = room.contact(point, if s.kick() { 1.1 } else { 1.32 }, blocked, s.kick());
                    hero.jin.halt = still;
                    room.soldiers[i].halt = still;
                }
            }
        }
        if self.heroes.iter().all(|h| h.jin.hp == 0) {
            self.state = State::Defeat;
            return;
        }
        let pass = room.pass;
        for i in 1..count {
            let (before, after) = room.soldiers.split_at_mut(i);
            for e in before {
                separate(e, &mut after[0], pass);
            }
        }
        for h in 0..self.heroes.len() {
            let (before, after) = self.heroes.split_at_mut(h);
            for e in &mut room.soldiers {
                separate(&mut after[0].jin, e, pass);
            }
            for other in before {
                separate(&mut other.jin, &mut after[0].jin, pass);
            }
        }
    }
}

// Walkable strips from the upper floor in lab_A_001. Test the four corners
// of the footprint, so overlapping strips don't catch a foot at a seam.
pub const WALKWAY: [[f32; 4]; 6] = [
    [104., 10., 22., 8.],
    [108., 18., 18., 4.],
    [108., 22., 8., 8.],
    [110., 30., 4., 14.],
    [82., 40., 28., 4.],
    [82., 26., 4., 14.],
];
// Past the last guards, where the second bend begins.
const END: f32 = 88.5;
const BENDS: [f32; 2] = [108., 88.];
// The pillars of the entrance, two metres wide.
const PILLARS: [Vec2; 4] = [Vec2::new(117., 11.), Vec2::new(125., 11.), Vec2::new(117., 21.), Vec2::new(125., 21.)];
fn floor(p: Vec2) -> bool {
    // Both bends are quarter circles, not square corners. The pipe bends
    // around (108,38) and (88,38) with 2 m and 6 m inner and outer radii.
    if p.y >= 38.
        && let Some(x) = BENDS.into_iter().find(|&x| if x > 100. { p.x >= x } else { p.x <= x })
    {
        return (4.0..=36.).contains(&p.distance_squared(Vec2::new(x, 38.)));
    }
    WALKWAY.iter().any(|&[x, z, w, d]| (x..=x + w).contains(&p.x) && (z..=z + d).contains(&p.y))
}
fn allowed(pos: Vec2, pass: [bool; 3], radius: f32) -> bool {
    for x in [-radius, radius] {
        for z in [-radius, radius] {
            if !floor(pos + Vec2::new(x, z)) {
                return false;
            }
        }
    }
    if PILLARS.iter().any(|c| (pos - *c).abs().max_element() <= 1. + radius) {
        return false;
    }
    OBJECTS.iter().enumerate().all(|(i, (_, center))| {
        let d = (pos - *center).abs();
        pass[i] || if i == DOOR { d.x > 2. + radius || d.y > 0.76 + radius } else { d.max_element() > 1.2 + radius }
    })
}

fn slide(body: &mut Body, delta: Vec2, pass: [bool; 3]) {
    for movement in [Vec2::X * delta.x, Vec2::Y * delta.y] {
        if allowed(body.pos + movement, pass, 0.34) {
            body.pos += movement;
        }
    }
}

fn separate(a: &mut Body, b: &mut Body, pass: [bool; 3]) {
    if a.fallen() || b.fallen() || (a.height() - b.height()).abs() > 1.6 {
        return;
    }
    let axis = (b.pos - a.pos).normalize_or(a.facing);
    let gap = b.pos.distance(a.pos);
    if gap < 0.93 {
        let push = axis * (0.93 - gap);
        let start = b.pos;
        slide(b, push * 0.5, pass);
        slide(a, (b.pos - start) - push, pass);
        slide(b, axis * (0.93 - b.pos.distance(a.pos)).max(0.), pass);
    }
}

fn turn(from: Vec2, to: Vec2, step: f32) -> Vec2 {
    let angle = from.perp_dot(to).atan2(from.dot(to));
    if angle.abs() <= step { to } else { Vec2::from_angle(step.copysign(angle)).rotate(from).normalize() }
}

impl Session {
    pub(super) fn within_tick(&mut self, input: &Input) {
        // A partner with a pad of their own may pause too.
        let run = &mut self.within;
        let pressed = |key| {
            let seats = |seat: u8| seat == 0 || run.heroes.iter().any(|h| h.plays(usize::from(seat)));
            input.keys.iter().any(|&(seat, k)| k == key && seats(seat))
        };
        let (start, back) = (pressed(Key::Start), pressed(Key::Back));
        if back && run.state != State::Play {
            self.go(if self.within.room.group { Page::Party } else { Page::Menu });
            return;
        }
        if input.blurred || back || start {
            run.state = match run.state {
                State::Play => State::Paused,
                State::Paused if start && !input.blurred => State::Play,
                State::Defeat | State::Clear if start => {
                    *run = run.again();
                    State::Play
                }
                s => s,
            };
            sdk::duck(run.state == State::Paused);
        } else if run.state == State::Play {
            run.play(input.pads);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const UP: u16 = button::UP;

    fn advance(run: &mut Run, pad: u16, frames: usize) {
        for _ in 0..frames {
            if run.state == State::Play {
                run.play([pad, 0, 0, 0]);
            }
        }
    }

    #[test]
    fn door_opens_on_impact_and_the_corridor_leads_to_clear() {
        let mut run = Run::default();
        advance(&mut run, UP, 60);
        assert_eq!(run.heroes[0].jin.pos.y, 16.);
        assert_eq!(run.heroes[0].camera, -Vec2::X);
        advance(&mut run, button::LEFT, 60);
        assert_eq!(run.heroes[0].camera, Vec2::Y);
        advance(&mut run, UP, 80);
        assert!((29.2..29.5).contains(&run.heroes[0].jin.pos.y), "{:?}", run.heroes[0].jin.pos);
        assert_eq!(run.room.door_height(), 0.);
        advance(&mut run, UP | PUNCH, 9);
        assert_eq!(run.room.lift, None);
        advance(&mut run, UP, 1);
        assert_eq!(run.room.lift, Some(0));
        advance(&mut run, UP, 12);
        assert!((0.9..1.4).contains(&run.room.door_height()));
        assert!(!run.room.pass[DOOR]);
        advance(&mut run, UP, 8);
        assert!(run.room.pass[DOOR]);
        assert!(!run.room.hidden(DOOR_NAME));
        assert_eq!(run.room.score, 0);
        advance(&mut run, UP, 120);
        assert!(run.heroes[0].jin.pos.y >= 40.4, "{:?}", run.heroes[0].jin.pos);
        assert_eq!(run.room.remaining(), 2);
        advance(&mut run, button::RIGHT, 60);
        advance(&mut run, button::TAG | UP, 85);
        assert!(run.heroes[0].locked.is_some(), "{:?}", run.heroes[0].jin.pos);
        for _ in 0..32 {
            advance(&mut run, button::TAG | KICK | UP, 1);
            advance(&mut run, button::TAG | UP, 20);
            if run.room.remaining() == 0 {
                break;
            }
        }
        assert_eq!(
            run.room.remaining(),
            0,
            "{:?} {:?} {:?}",
            run.state,
            run.heroes[0].jin.pos,
            run.room.soldiers.iter().map(|e| (e.pos, e.hp)).collect::<Vec<_>>()
        );
        // Reorient on the open stretch after the lock releases.
        let forward = [UP, button::RIGHT, button::DOWN, button::LEFT];
        let i = forward
            .into_iter()
            .min_by(|a, b| {
                let x = |&k: &u16| {
                    let mut v = Hero { camera: run.heroes[0].camera, ..Hero::new(0, Crew::Player) };
                    v.direction(&run.room, k, None).x
                };
                x(a).total_cmp(&x(b))
            })
            .unwrap();
        advance(&mut run, 0, 1);
        advance(&mut run, i, 450);
        assert_eq!(run.state, State::Clear, "{:?}", run.heroes[0].jin.pos);
        assert!(run.heroes[0].jin.hp > 0 && run.room.score >= 1000);
    }

    #[test]
    fn strikes_buffer_during_startup_and_stop_at_recovery() {
        let mut run = Run::default();
        advance(&mut run, 1, 1);
        advance(&mut run, 0, 3);
        advance(&mut run, 4, 1);
        assert_eq!(run.heroes[0].jin.motion(true).0, "amjz_p");
        advance(&mut run, 0, 12);
        assert_eq!(run.heroes[0].jin.motion(true), ("amjz_pk", 0, false));
        advance(&mut run, 0, 52);
        assert_eq!(run.heroes[0].jin.action, Action::Stand);
        advance(&mut run, 4, 1);
        assert_eq!(run.heroes[0].jin.motion(true).0, "amjz_k");
    }

    #[test]
    fn punch_has_one_contact_and_misses_a_guard_beside_jin() {
        let mut r = Run::default();
        r.room.soldiers[0].pos = r.heroes[0].jin.pos - Vec2::X * 1.4;
        r.room.soldiers[1].pos = r.heroes[0].jin.pos + Vec2::Y * 1.1;
        advance(&mut r, PUNCH, 9);
        assert_eq!(r.room.soldiers[0].hp, GUARD_LIFE);
        advance(&mut r, 0, 12);
        assert_eq!(r.room.soldiers[0].hp, GUARD_LIFE - 10);
        assert_eq!(r.room.soldiers[1].hp, GUARD_LIFE);
        assert_eq!(r.heroes[0].hits, 1);
        assert_eq!(r.room.soldiers[0].motion(false).0, "Tco_y_kao100");
    }

    #[test]
    fn lock_walk_switch_and_release() {
        let mut r = Run::default();
        r.heroes[0].jin.pos = Vec2::new(97., 41.);
        r.room.lift = Some(36);
        r.room.pass[DOOR] = true;
        advance(&mut r, button::SHOULDERS[2] | button::LEFT, 6);
        assert_eq!(r.heroes[0].locked, Some(0));
        assert_eq!(r.heroes[0].jin.motion(true).0, "naco_wkleft_4");
        assert!(r.heroes[0].jin.pos.y > 41. && r.heroes[0].jin.facing.x < -0.9);
        advance(&mut r, button::TAG | button::SHOULDERS[1], 2);
        assert_eq!(r.heroes[0].locked, Some(1));
        advance(&mut r, button::TAG | button::SHOULDERS[3], 2);
        assert_eq!(r.heroes[0].locked, Some(0));
        advance(&mut r, 0, 1);
        assert_eq!(r.heroes[0].locked, None);
    }

    #[test]
    fn pillars_and_both_bends_are_solid_for_actors_and_cameras() {
        let none = [true; 3];
        for c in PILLARS {
            assert!(floor(c) && !allowed(c, none, 0.34));
            for side in [Vec2::X, -Vec2::X, Vec2::Y, -Vec2::Y] {
                let mut body = Body::new(c + side * 3., side, LIFE);
                if !allowed(body.pos, none, 0.34) {
                    continue;
                }
                for _ in 0..80 {
                    slide(&mut body, -side * 0.1, none);
                }
                assert!((1.33..1.5).contains(&(body.pos - c).dot(side)), "{c} {side} {}", body.pos);
            }
        }
        // The outer corners of the bends lie behind the wall.
        assert!(!allowed(Vec2::new(83., 43.), none, 0.34) && !allowed(Vec2::new(113., 43.), none, 0.34));
        assert!(allowed(Vec2::new(84., 38.), none, 0.34) && allowed(Vec2::new(85.2, 40.8), none, 0.34));
        // The camera stays on this side of a pillar.
        let mut run = Run::default();
        run.heroes[0].jin.pos = Vec2::new(117., 19.);
        run.heroes[0].camera = -Vec2::Y;
        for boom in [BOOM, WIDE_BOOM] {
            assert!(run.heroes[0].eye(&run.room, boom).y < 19.9);
        }
        // Any lane of the last stretch reaches the end.
        for z in [40.4, 42., 43.6] {
            let mut body = Body::new(Vec2::new(92., z), -Vec2::X, LIFE);
            for _ in 0..80 {
                slide(&mut body, -Vec2::X * 0.1, none);
            }
            assert!(body.pos.x < END, "{}", body.pos);
        }
    }

    #[test]
    fn heavy_hit_knocks_down_then_plays_the_get_up_once() {
        let mut r = Run::default();
        r.heroes[0].jin.hit(Strike::Mid, -Vec2::X);
        advance(&mut r, UP, 48);
        assert_eq!(r.heroes[0].jin.motion(true).0, "dwfkao00");
        assert!(r.heroes[0].jin.pos.x < 118.);
        advance(&mut r, UP, 4);
        assert_eq!(r.heroes[0].jin.motion(true).0, "naco_Uaohs");
        advance(&mut r, UP, 48);
        assert_eq!(r.heroes[0].jin.motion(true).0, "naco_run00");
    }

    #[test]
    fn jump_guard_damage_and_defeat() {
        let mut run = Run::default();
        advance(&mut run, 8, 25);
        assert!(run.heroes[0].jin.height() > 2.4);
        advance(&mut run, 4, 1);
        assert_eq!(run.heroes[0].jin.motion(true).0, "amjz_jumpkick");
        advance(&mut run, 0, 23);
        assert_eq!(run.heroes[0].jin.motion(true).0, "naco_chaku");
        advance(&mut run, 0, 10);
        assert_eq!(run.heroes[0].jin.height(), 0.);
        run.heroes[0].jin.pos = Vec2::new(92., 42.);
        run.heroes[0].jin.facing = -Vec2::X;
        run.heroes[0].camera = -Vec2::X;
        advance(&mut run, 2, 150);
        assert_eq!(run.heroes[0].jin.hp, LIFE);
        advance(&mut run, 0, 1500);
        assert_eq!(
            run.state,
            State::Defeat,
            "{:?} {} {:?}",
            run.heroes[0].jin.pos,
            run.heroes[0].jin.hp,
            run.room.soldiers.iter().map(|e| (e.pos, e.action)).collect::<Vec<_>>()
        );
        assert_eq!(run.heroes[0].jin.hp, 0);
    }

    #[test]
    fn break_one_box_preserve_the_other_and_slide_along_walls() {
        let mut run = Run::default();
        run.heroes[0].jin.pos = Vec2::new(107., 17.);
        advance(&mut run, 1, 14);
        assert_eq!(run.room.pass, [true, false, false]);
        assert!(allowed(OBJECTS[0].1, run.room.pass, 0.34));
        assert!(!allowed(OBJECTS[1].1, run.room.pass, 0.34));
        for _ in 0..80 {
            slide(&mut run.heroes[0].jin, Vec2::new(-0.1, -0.05), run.room.pass);
        }
        assert!(run.heroes[0].jin.pos.x >= 104.34 && run.heroes[0].jin.pos.y < 14.);
        assert!(allowed(run.heroes[0].eye(&run.room, BOOM), run.room.pass, 0.17));
    }

    #[test]
    fn pause_freezes_and_back_returns_to_the_menu() {
        let mut g = Session { page: Page::Within, cursor: 7, ..Session::default() };
        let key = |k| Input { keys: vec![(0, k)], ..Default::default() };
        g.within_tick(&Input { blurred: true, ..Default::default() });
        g.within_tick(&Input::default());
        assert_eq!(g.within.ticks, 0);
        g.within_tick(&key(Key::Start));
        g.within_tick(&Input::default());
        assert_eq!(g.within.ticks, 1);
        g.within_tick(&key(Key::Back));
        g.within_tick(&key(Key::Back));
        assert_eq!(g.page, Page::Menu);
        assert_eq!(g.cursor, 7);
    }

    const OUT: [Crew; 4] = [Crew::Nobody; 4];

    fn pair(second: Crew) -> Run {
        Run::group([Crew::Player, second, OUT[2], OUT[3]])
    }

    #[test]
    fn a_partner_helps_a_fallen_hero_up_and_all_must_fall() {
        let mut run = pair(Crew::Player);
        assert_eq!((run.heroes.len(), run.room.soldiers.len()), (2, 3));
        run.heroes[1].jin.hit(Strike::Mid, Vec2::X);
        run.heroes[1].jin.hp = 0;
        advance(&mut run, 0, 60);
        assert_eq!(run.state, State::Play);
        // Too far away.
        run.heroes[0].jin.pos = run.heroes[1].jin.pos - Vec2::X * 3.;
        advance(&mut run, 0, 200);
        assert_eq!((run.heroes[1].jin.hp, run.heroes[1].helped()), (0, 0.));
        run.heroes[0].jin.pos = run.heroes[1].jin.pos - Vec2::X;
        advance(&mut run, 0, 60);
        assert!((0.4..0.6).contains(&run.heroes[1].helped()));
        advance(&mut run, 0, 61);
        assert_eq!(run.heroes[1].jin.hp, 40);
        advance(&mut run, 0, 60);
        assert_eq!(run.heroes[1].jin.action, Action::Stand);
        for h in &mut run.heroes {
            h.jin.hit(Strike::Mid, Vec2::X);
            h.jin.hp = 0;
        }
        advance(&mut run, 0, 1);
        assert_eq!(run.state, State::Defeat);
        let next = run.again();
        assert_eq!(
            next.heroes.iter().map(|h| (h.seat, h.crew)).collect::<Vec<_>>(),
            [(0, Crew::Player), (1, Crew::Player)]
        );
    }

    #[test]
    fn a_partners_blows_pass_through_and_both_are_guarded_against() {
        let mut run = pair(Crew::Player);
        run.heroes[1].jin.pos = run.heroes[0].jin.pos - Vec2::X;
        run.play([PUNCH, 0, 0, 0]);
        advance(&mut run, 0, 40);
        assert_eq!(run.heroes[1].jin.hp, LIFE);
        // Each guard goes for the hero next to him.
        let mut run = Run::online([true, true, false, false], 0);
        run.heroes[0].jin.pos = Vec2::new(106., 42.);
        run.heroes[1].jin.pos = Vec2::new(90., 42.);
        for (e, x) in run.room.soldiers.iter_mut().zip([104.8, 91.2, 92.]) {
            e.pos = Vec2::new(x, 42.);
        }
        assert_eq!([0, 1].map(|i| run.prey(&run.room.soldiers[i])), [Some(0), Some(1)]);
        advance(&mut run, 0, 200);
        assert!(run.heroes.iter().all(|h| h.jin.hp < LIFE), "{:?}", [0, 1].map(|h| run.heroes[h].jin.hp));
    }

    // Walk the leader along the walkway through the eyes of the common camera.
    fn guide(run: &Run) -> u16 {
        let jin = &run.heroes[0].jin;
        let way = [(112., 16.), (112., 29.4), (112., 41.), (84., 42.)];
        let i = match jin.pos {
            p if p.y < 20. && p.x > 112.8 => 0,
            p if !run.room.pass[DOOR] && p.y < 30. => 1,
            p if p.y < 40. && p.x > 109. => 2,
            _ => 3,
        };
        let to = (Vec2::from(way[i]) - jin.pos).normalize_or_zero();
        // A held stick keeps its direction. Release it for every second tick.
        if run.ticks.is_multiple_of(2) {
            return 0;
        }
        let door = if i == 1 && jin.pos.y > 28.9 && run.ticks % 40 < 2 { PUNCH } else { 0 };
        let camera = run.heroes[run.lead].camera;
        let (along, across) = (to.dot(camera), to.dot(camera.perp()));
        let axis = |v: f32, plus, minus| {
            if v > 0.4 {
                plus
            } else if v < -0.4 {
                minus
            } else {
                0
            }
        };
        door | axis(along, button::UP, button::DOWN) | axis(across, button::RIGHT, button::LEFT)
    }

    #[test]
    fn computers_follow_fight_and_clear_the_floor_with_the_leader() {
        for count in 2..=4 {
            let crew = std::array::from_fn(|i| match i {
                0 => Crew::Player,
                i if i < count => Crew::Computer,
                _ => Crew::Nobody,
            });
            let mut run = Run::group(crew);
            assert_eq!(run.room.soldiers.len(), count + 1);
            let mut farthest = 0_f32;
            for _ in 0..12000 {
                if run.state != State::Play {
                    break;
                }
                let pad = guide(&run);
                run.play([pad, 0, 0, 0]);
                for h in &run.heroes {
                    assert!(allowed(h.jin.pos, run.room.pass, 0.3), "{:?}", h.jin.pos);
                    if h.jin.hp > 0 && run.lead == 0 {
                        farthest = farthest.max(h.jin.pos.distance(run.heroes[0].jin.pos));
                    }
                }
            }
            let life: Vec<_> = run.heroes.iter().map(|h| h.jin.hp).collect();
            let left: Vec<_> = run.room.soldiers.iter().map(|e| (e.hp, e.pos)).collect();
            println!("{count}: {:?} after {} ticks, life {life:?}, apart {farthest}", run.state, run.ticks);
            assert_eq!(run.state, State::Clear, "{:?} {left:?}", run.heroes[0].jin.pos);
            assert!(farthest < 14.);
        }
    }

    #[test]
    fn stragglers_return_and_a_fallen_leader_hands_over_the_picture() {
        let mut run = pair(Crew::Player);
        run.room.pass[DOOR] = true;
        run.heroes[0].jin.pos = Vec2::new(112., 24.);
        advance(&mut run, 0, 70);
        let gap = run.heroes[1].jin.pos.distance(run.heroes[0].jin.pos);
        assert!((0.8..2.).contains(&gap), "{gap}");
        assert_eq!(run.me().seat, 0);
        run.heroes[0].jin.hp = 0;
        run.heroes[0].jin.set(Action::Down);
        advance(&mut run, 0, 1);
        assert_eq!(run.me().seat, 1);
        // Everybody has a camera of their own over the network.
        let mut run = Run::online([true, false, true, false], 2);
        assert_eq!((run.me().seat, run.heroes.len()), (2, 2));
        run.heroes[0].jin.pos = Vec2::new(112., 24.);
        advance(&mut run, 0, 200);
        assert!(run.heroes[1].jin.pos.y < 18.);
    }

    #[test]
    fn a_partner_can_pause_and_back_returns_to_the_seats() {
        let mut g = Session { page: Page::Within, within: pair(Crew::Player), ..Session::default() };
        let key = |seat, k| Input { keys: vec![(seat, k)], ..Default::default() };
        g.within_tick(&key(2, Key::Start));
        assert_eq!(g.within.state, State::Play);
        g.within_tick(&key(1, Key::Start));
        assert_eq!(g.within.state, State::Paused);
        g.within_tick(&key(1, Key::Back));
        assert_eq!(g.page, Page::Party);
    }
}
