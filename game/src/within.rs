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
mod moves;
mod tour;
use crate::fight::Impact;
use moves::Strike;
pub use tour::Tour;

#[derive(serde::Deserialize)]
pub struct Hud {
    pub file: String,
    pub slot: u32,
}

pub const DOOR_NAME: &str = "gim_lab_doorA_col_p00_000125";
const PUNCH: u16 = 1;
const GUARD: u16 = 2;
const KICK: u16 = 4;
const JUMP: u16 = 8;
const LOCK: u16 = button::TAG | button::SHOULDERS[2];
const CHANGE: u16 = button::SHOULDERS[1] | button::SHOULDERS[3] | button::TARGET;
const START_RUN: u32 = 36;
const FLIGHT: u8 = 48;
const BOOM: f32 = 4.6;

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

pub struct Run {
    pub jin: Body,
    pub soldiers: [Body; 2],
    pub state: State,
    pub score: u32,
    pub ticks: u32,
    // The first two flags are the crates. The last is clearance under the door.
    pass: [bool; 3],
    lift: Option<u8>,
    pub camera: Vec2,
    heading: Vec2,
    shoulder: f32,
    camera_rise: f32,
    previous: u16,
    pending: Option<(bool, u8)>,
    pub locked: Option<usize>,
    pub impact: Option<Impact>,
    pub hits: u8,
    combo_time: u8,
    freeze: u8,
    engaged: bool,
    next_guard: usize,
    wait: u8,
}

impl Default for Run {
    fn default() -> Self {
        // Player entry and the first active pair (EVB records 360 and 361).
        Self {
            jin: Body::new(Vec2::new(120., 16.), -Vec2::X, LIFE),
            soldiers: [41., 43.].map(|z| Body::new(Vec2::new(91., z), Vec2::X, GUARD_LIFE)),
            state: State::Play,
            score: 0,
            ticks: 0,
            pass: [false; 3],
            camera: -Vec2::X,
            previous: 0,
            lift: None,
            heading: -Vec2::X,
            shoulder: 0.,
            camera_rise: 0.,
            locked: None,
            hits: 0,
            combo_time: 0,
            freeze: 0,
            engaged: false,
            next_guard: 0,
            wait: 0,
            pending: None,
            impact: None,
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
fn floor(p: Vec2) -> bool {
    // PathA_p11 is a quarter circle, not a square corner. The pipe
    // bends around (108,38) with 2 m and 6 m inner and outer radii.
    if p.x >= 108. && p.y >= 38. {
        return (4.0..=36.).contains(&p.distance_squared(Vec2::new(108., 38.)));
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

impl Run {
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

    pub fn eye(&self) -> Vec2 {
        // Stop before the first wall, even when the far end of the
        // camera ray would fall inside another walkable strip.
        let mut distance = 0.;
        let mut direction = self.camera;
        // Against the side of the passage let the boom slide inwards
        // rather than snapping up to an overhead camera at lock-on.
        let p = self.jin.pos;
        if p.x < 108. && p.y >= 40. && self.camera.x.abs() > 0.4 {
            let desired_z = (p.y - self.camera.y * BOOM + self.shoulder).clamp(40.55, 43.45);
            let z = (p.y - desired_z) / BOOM;
            direction = Vec2::new((1. - z * z).sqrt().copysign(self.camera.x), z);
        }
        for _ in 0..(BOOM * 10.) as usize {
            if !allowed(self.jin.pos - direction * (distance + 0.1), self.pass, 0.17) {
                let mut step = 0.05;
                for _ in 0..5 {
                    if allowed(self.jin.pos - direction * (distance + step), self.pass, 0.17) {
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
    pub fn lens(&self) -> ([f32; 3], [f32; 3], f32) {
        let eye = self.eye();
        let d = eye.distance(self.jin.pos);
        let t = (1. - d / BOOM).clamp(0., 1.);
        let close = t * t * (3. - 2. * t);
        let rise = self.camera_rise;
        let aim = self.jin.pos + self.camera * (1.25 - 1.04 * close);
        let from = [eye.x, FLOOR + 2.16 + 2.95 * close + rise, eye.y];
        let to = [aim.x, FLOOR + 1.48 - 0.66 * close + rise, aim.y];
        (from, to, 2. * (0.75 * 31_f32.to_radians().tan()).atan())
    }

    fn direction(&mut self, pad: u16) -> Vec2 {
        let axes = button::UP | button::DOWN | button::LEFT | button::RIGHT;
        let held = |k| f32::from(u8::from(pad & k != 0));
        let forward = held(button::UP) - held(button::DOWN);
        let side = held(button::RIGHT) - held(button::LEFT);
        // Keep the direction of a held stick in world space as the
        // camera swings round. A fresh deflection uses the new camera.
        if let Some(i) = self.locked {
            self.heading = (self.soldiers[i].pos - self.jin.pos).normalize_or(self.camera);
        } else if (pad ^ self.previous) & (axes | LOCK) != 0 {
            self.heading = self.camera;
        }
        (self.heading * forward + self.heading.perp() * side).normalize_or_zero()
    }

    fn target(&mut self, pad: u16, press: u16) {
        if pad & LOCK == 0 || !self.pass[DOOR] || self.jin.pos.y < 39. {
            self.locked = None;
            return;
        }
        let visible = |i: usize| {
            let e = &self.soldiers[i];
            e.hp > 0 && !e.fallen() && e.pos.distance(self.jin.pos) < 9.
        };
        let current = self.locked.filter(|&i| visible(i));
        if press & CHANGE != 0
            && let Some(i) = current
            && visible(1 - i)
        {
            self.locked = Some(1 - i);
        } else {
            self.locked = current.or_else(|| {
                (0..self.soldiers.len()).filter(|&i| visible(i)).min_by(|&i, &j| {
                    let gap = |k: usize| self.soldiers[k].pos.distance_squared(self.jin.pos);
                    gap(i).total_cmp(&gap(j))
                })
            });
        }
    }

    fn steer(&mut self, dir: Vec2) {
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
            let d = (self.soldiers[i].pos - self.jin.pos).normalize_or(self.camera);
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

    fn strike(&mut self, s: Strike) {
        let jin = &mut self.jin;
        if let Some(d) = self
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

    fn contact(&mut self, point: Vec2, height: f32, blocked: bool, kick: bool) {
        self.impact = Some(Impact { point, height: FLOOR + height, blocked, age: 0, drift: Vec2::ZERO });
        self.freeze = if blocked {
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
    }

    fn attack(&mut self, s: Strike) {
        if !self.jin.move_attack(s, self.pass) {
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
            if self.pass[i] || i == DOOR && self.lift.is_some() || i != DOOR && height > 2.1 {
                continue;
            }
            let extent = if i == DOOR { Vec2::new(2., 0.2) } else { Vec2::splat(1.2) };
            let point = tip.clamp(*center - extent, *center + extent);
            let d = point - jin.pos;
            if point.distance(tip) < 0.48 && d.dot(jin.facing) > 0. {
                if i == DOOR {
                    self.lift = Some(0);
                } else {
                    self.pass[i] = true;
                    self.score += 100;
                }
                self.jin.contacted = true;
                self.contact(point, height, false, s.kick());
                return;
            }
        }
        if height > 1.95 {
            return;
        }
        let mut hit = None;
        for (i, e) in self.soldiers.iter_mut().enumerate() {
            let d = e.pos - jin.pos;
            let along = d.dot(jin.facing);
            let across = d.dot(jin.facing.perp()).abs();
            if e.hp == 0 || e.fallen() || along < 0.25 || along > reach || across > if s.kick() { 0.76 } else { 0.54 } {
                continue;
            }
            e.hit(s, jin.facing);
            if e.hp == 0 {
                self.score += 500;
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
            self.contact(p, height, false, s.kick());
        }
    }
    fn guards(&mut self) {
        self.wait = self.wait.saturating_sub(1);
        let ready = |i: usize| {
            self.soldiers[i].hp > 0 && self.soldiers[i].free() && self.soldiers[i].pos.distance(self.jin.pos) < 1.65
        };
        self.engaged |= self.soldiers.iter().any(|e| e.pos.distance(self.jin.pos) < 3.35);
        if !ready(self.next_guard) && ready(1 - self.next_guard) {
            self.next_guard = 1 - self.next_guard;
        }
        for i in 0..self.soldiers.len() {
            let e = &mut self.soldiers[i];
            e.advance(self.pass);
            if e.hp == 0 || self.jin.pos.y < 39. || self.jin.pos.x > 110. {
                continue;
            }
            let d = self.jin.pos - e.pos;
            let gap = d.length();
            if e.free() {
                e.facing = turn(e.facing, d.normalize_or(e.facing), 0.16);
                // In PCSX2 the first pair meets the player at about x=94.7.
                // The second guard hangs back while his partner attacks.
                let hold = self.jin.fallen()
                    || (!self.engaged && e.pos.x >= 94.65)
                    || (self.wait > 0 && self.next_guard == i && gap < 2.2);
                if hold {
                    e.set(Action::Stand);
                } else if gap > 1.45 {
                    e.set(Action::Walk);
                    slide(e, e.facing * (1.8 / 34.), self.pass);
                } else if self.wait == 0 && self.next_guard == i && d.dot(e.facing) > 0.7 * gap {
                    e.set(Action::Strike(if i == 0 { Strike::Jab } else { Strike::Mid }));
                    self.wait = 54;
                    self.next_guard = 1 - i;
                } else {
                    e.set(Action::Stand);
                }
            }
            if let Action::Strike(s) = e.action
                && e.move_attack(s, self.pass)
            {
                let delta = self.jin.pos - e.pos;
                let dir = e.facing;
                let reach = if s.kick() { 1.53 } else { 1.24 };
                if (0.1..reach).contains(&delta.dot(dir))
                    && delta.dot(dir.perp()).abs() < 0.56
                    && !self.jin.fallen()
                    && self.jin.height() < 1.1
                    && !matches!(self.jin.action, Action::Hurt | Action::BodyHit)
                {
                    e.contacted = true;
                    let blocked =
                        matches!(self.jin.action, Action::Guard | Action::Block) && self.jin.facing.dot(dir) < -0.25;
                    if blocked {
                        self.jin.set(Action::Block);
                        self.jin.push = dir * 0.016;
                    } else {
                        self.jin.hit(s, dir);
                        self.pending = None;
                        self.hits = 0;
                        sdk::rumble(0, 0.25, 0.22);
                    }
                    self.contact(self.jin.pos - dir * 0.33, if s.kick() { 1.1 } else { 1.32 }, blocked, s.kick());
                    if self.jin.hp == 0 {
                        self.state = State::Defeat;
                        return;
                    }
                }
            }
        }
        let [a, b] = &mut self.soldiers;
        separate(a, b, self.pass);
        for e in &mut self.soldiers {
            separate(&mut self.jin, e, self.pass);
        }
    }

    fn control(&mut self, pad: u16, press: u16, dir: Vec2) {
        use Action::*;
        let can_turn = self.jin.free() || matches!(self.jin.action, Strike(s) if self.jin.frame+3<s.data().contact);
        if can_turn {
            if let Some(i) = self.locked {
                let d = self.soldiers[i].pos - self.jin.pos;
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
                self.strike(attack);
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
            self.strike(next);
        }
        if self.jin.air > 0 {
            self.jin.velocity = self.jin.velocity.lerp(dir * 0.09, 0.052);
            let v = self.jin.velocity;
            slide(&mut self.jin, v, self.pass);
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
            slide(&mut self.jin, v, self.pass);
        }
        if let Strike(s) = self.jin.action {
            self.attack(s);
        }
    }

    fn play(&mut self, pad: u16) {
        let press = pad & !self.previous;
        self.target(pad, press);
        let dir = self.direction(pad);
        self.previous = pad;
        if press & (PUNCH | KICK) != 0 {
            self.pending = Some((press & KICK != 0, 24));
        }
        if let Some(hit) = &mut self.impact {
            hit.age += 1;
            if hit.age >= 16 {
                self.impact = None;
            }
        }
        if let Some(f) = &mut self.lift {
            *f = (*f + 1).min(36);
            self.pass[DOOR] = self.door_height() > 2.05;
        }
        if self.freeze > 0 {
            self.freeze -= 1;
            return;
        }
        self.ticks = self.ticks.wrapping_add(1);
        self.combo_time = self.combo_time.saturating_sub(1);
        if self.combo_time == 0 {
            self.hits = 0;
        }
        self.jin.advance(self.pass);
        self.control(pad, press, dir);
        self.pending = self.pending.and_then(|(k, n)| n.checked_sub(1).map(|t| (k, t)));
        self.guards();
        self.steer(dir);
        if self.remaining() == 0 && self.jin.pos.x < 86. {
            self.state = State::Clear;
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
        let start = input.keys.contains(&(0, Key::Start));
        let back = input.keys.contains(&(0, Key::Back));
        let run = &mut self.within;
        if back && run.state != State::Play {
            self.go(Page::Menu);
            return;
        }
        if input.blurred || back || start {
            run.state = match run.state {
                State::Play => State::Paused,
                State::Paused if start && !input.blurred => State::Play,
                State::Defeat | State::Clear if start => {
                    *run = Run::default();
                    State::Play
                }
                s => s,
            };
            sdk::duck(run.state == State::Paused);
        } else if run.state == State::Play {
            run.play(input.pads[0]);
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
                run.play(pad);
            }
        }
    }

    #[test]
    fn door_opens_on_impact_and_the_corridor_leads_to_clear() {
        let mut run = Run::default();
        advance(&mut run, UP, 60);
        assert_eq!(run.jin.pos.y, 16.);
        assert_eq!(run.camera, -Vec2::X);
        advance(&mut run, button::LEFT, 60);
        assert_eq!(run.camera, Vec2::Y);
        advance(&mut run, UP, 80);
        assert!((29.2..29.5).contains(&run.jin.pos.y), "{:?}", run.jin.pos);
        assert_eq!(run.door_height(), 0.);
        advance(&mut run, UP | PUNCH, 9);
        assert_eq!(run.lift, None);
        advance(&mut run, UP, 1);
        assert_eq!(run.lift, Some(0));
        advance(&mut run, UP, 12);
        assert!((0.9..1.4).contains(&run.door_height()));
        assert!(!run.pass[DOOR]);
        advance(&mut run, UP, 8);
        assert!(run.pass[DOOR]);
        assert!(!run.hidden(DOOR_NAME));
        assert_eq!(run.score, 0);
        advance(&mut run, UP, 120);
        assert!(run.jin.pos.y >= 40.4, "{:?}", run.jin.pos);
        assert_eq!(run.remaining(), 2);
        advance(&mut run, button::RIGHT, 60);
        advance(&mut run, button::TAG | UP, 85);
        assert!(run.locked.is_some(), "{:?}", run.jin.pos);
        for _ in 0..32 {
            advance(&mut run, button::TAG | KICK | UP, 1);
            advance(&mut run, button::TAG | UP, 20);
            if run.remaining() == 0 {
                break;
            }
        }
        assert_eq!(
            run.remaining(),
            0,
            "{:?} {:?} {:?}",
            run.state,
            run.jin.pos,
            run.soldiers.each_ref().map(|e| (e.pos, e.hp))
        );
        // Reorient on the open stretch after the lock releases.
        let forward = [UP, button::RIGHT, button::DOWN, button::LEFT];
        let i = forward
            .into_iter()
            .min_by(|a, b| {
                let x = |&k: &u16| {
                    let mut v = Run { camera: run.camera, ..Run::default() };
                    v.direction(k).x
                };
                x(a).total_cmp(&x(b))
            })
            .unwrap();
        advance(&mut run, 0, 1);
        advance(&mut run, i, 450);
        assert_eq!(run.state, State::Clear, "{:?}", run.jin.pos);
        assert!(run.jin.hp > 0 && run.score >= 1000);
    }

    #[test]
    fn strikes_buffer_during_startup_and_stop_at_recovery() {
        let mut run = Run::default();
        advance(&mut run, 1, 1);
        advance(&mut run, 0, 3);
        advance(&mut run, 4, 1);
        assert_eq!(run.jin.motion(true).0, "amjz_p");
        advance(&mut run, 0, 12);
        assert_eq!(run.jin.motion(true), ("amjz_pk", 0, false));
        advance(&mut run, 0, 52);
        assert_eq!(run.jin.action, Action::Stand);
        advance(&mut run, 4, 1);
        assert_eq!(run.jin.motion(true).0, "amjz_k");
    }

    #[test]
    fn punch_has_one_contact_and_misses_a_guard_beside_jin() {
        let mut r = Run::default();
        r.soldiers[0].pos = r.jin.pos - Vec2::X * 1.4;
        r.soldiers[1].pos = r.jin.pos + Vec2::Y * 1.1;
        advance(&mut r, PUNCH, 9);
        assert_eq!(r.soldiers[0].hp, GUARD_LIFE);
        advance(&mut r, 0, 12);
        assert_eq!(r.soldiers[0].hp, GUARD_LIFE - 10);
        assert_eq!(r.soldiers[1].hp, GUARD_LIFE);
        assert_eq!(r.hits, 1);
        assert_eq!(r.soldiers[0].motion(false).0, "Tco_y_kao100");
    }

    #[test]
    fn lock_walk_switch_and_release() {
        let mut r = Run::default();
        r.jin.pos = Vec2::new(97., 41.);
        r.lift = Some(36);
        r.pass[DOOR] = true;
        advance(&mut r, button::SHOULDERS[2] | button::LEFT, 6);
        assert_eq!(r.locked, Some(0));
        assert_eq!(r.jin.motion(true).0, "naco_wkleft_4");
        assert!(r.jin.pos.y > 41. && r.jin.facing.x < -0.9);
        advance(&mut r, button::TAG | button::SHOULDERS[1], 2);
        assert_eq!(r.locked, Some(1));
        advance(&mut r, button::TAG | button::SHOULDERS[3], 2);
        assert_eq!(r.locked, Some(0));
        advance(&mut r, 0, 1);
        assert_eq!(r.locked, None);
    }

    #[test]
    fn heavy_hit_knocks_down_then_plays_the_get_up_once() {
        let mut r = Run::default();
        r.jin.hit(Strike::Mid, -Vec2::X);
        advance(&mut r, UP, 48);
        assert_eq!(r.jin.motion(true).0, "dwfkao00");
        assert!(r.jin.pos.x < 118.);
        advance(&mut r, UP, 4);
        assert_eq!(r.jin.motion(true).0, "naco_Uaohs");
        advance(&mut r, UP, 48);
        assert_eq!(r.jin.motion(true).0, "naco_run00");
    }

    #[test]
    fn jump_guard_damage_and_defeat() {
        let mut run = Run::default();
        advance(&mut run, 8, 25);
        assert!(run.jin.height() > 2.4);
        advance(&mut run, 4, 1);
        assert_eq!(run.jin.motion(true).0, "amjz_jumpkick");
        advance(&mut run, 0, 23);
        assert_eq!(run.jin.motion(true).0, "naco_chaku");
        advance(&mut run, 0, 10);
        assert_eq!(run.jin.height(), 0.);
        run.jin.pos = Vec2::new(92., 42.);
        run.jin.facing = -Vec2::X;
        run.camera = -Vec2::X;
        advance(&mut run, 2, 150);
        assert_eq!(run.jin.hp, LIFE);
        advance(&mut run, 0, 1500);
        assert_eq!(
            run.state,
            State::Defeat,
            "{:?} {} {:?}",
            run.jin.pos,
            run.jin.hp,
            run.soldiers.each_ref().map(|e| (e.pos, e.action))
        );
        assert_eq!(run.jin.hp, 0);
    }

    #[test]
    fn break_one_box_preserve_the_other_and_slide_along_walls() {
        let mut run = Run::default();
        run.jin.pos = Vec2::new(107., 17.);
        advance(&mut run, 1, 14);
        assert_eq!(run.pass, [true, false, false]);
        assert!(allowed(OBJECTS[0].1, run.pass, 0.34));
        assert!(!allowed(OBJECTS[1].1, run.pass, 0.34));
        for _ in 0..80 {
            slide(&mut run.jin, Vec2::new(-0.1, -0.05), run.pass);
        }
        assert!(run.jin.pos.x >= 104.34 && run.jin.pos.y < 14.);
        assert!(allowed(run.eye(), run.pass, 0.17));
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
}
