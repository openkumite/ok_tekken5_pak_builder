//! A fighter of the campaign in three dimensions. The motions, their length
//! and way, the damage and the frames of every blow are the disc's.
use super::stage::Place;
use crate::book::{Blow, Brawler, Clip};
use glam::{Vec2, Vec3, Vec3Swizzles};

pub const RADIUS: f32 = 0.34;
pub const TALL: f32 = 1.75;
// The numbers of Jin's own script, in metres and ticks.
pub const TAKE_OFF: u32 = 7;
// The motion naco_jump11 itself rises 2.62 m between its ticks 8 and 48.
const DRAWN: [f32; 3] = [8., 40., 2.62];
const LEAP: f32 = 0.23;
const SECOND: f32 = 0.2;
const GRAVITY: f32 = 0.0092;
const FASTEST: f32 = 0.28;
const AIR_SPEED: f32 = 0.103;
const AIR_PUSH: f32 = 0.01;
const AIR_DRAG: f32 = 0.003;
const LEAP_DRAG: f32 = 0.012;
// naco_tsukami hangs this far below the edge, and is reached from here.
const HANG_UNDER: f32 = 2.8;
const HANG_OFF: f32 = 0.15;
// The hold is looked for from here.
const HIPS: f32 = 1.;
const PULL_UP: u32 = 44;
// Ends of a blow that the disc leaves open last to the end of its motion.
const OPEN: u16 = u16::MAX;
// How a blow is taken, from the flags in the move tables.
const LOW: u32 = 0x800;
const AWAY: u32 = 0x1000;
const LAUNCH: u32 = 0x2000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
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
    // The second jump, from the air.
    Leap,
    Fall,
    // At an edge above him, and up over it.
    Hang,
    Climb,
    Land,
    Hurt,
    BodyHit,
    Down,
    Rise,
    Strike(u8),
}
#[cfg(test)]
impl Action {
    /// Everything but the attacks.
    pub const ALL: [Self; 19] = {
        use Action::*;
        [
            Stand, StartRun, Run, Walk, Back, Left, Right, Guard, Block, Jump, Leap, Fall, Hang, Climb, Land, Hurt,
            BodyHit, Down, Rise,
        ]
    };
}

#[derive(Clone)]
pub struct Body {
    pub pos: Vec3,
    pub facing: Vec2,
    pub hp: u16,
    pub action: Action,
    pub frame: u32,
    pub ground: bool,
    /// What it stands on, if that is an object.
    pub on: Option<usize>,
    pub rise: f32,
    pub velocity: Vec2,
    pub drift: Vec2,
    pub contacted: bool,
    // Ticks this body holds still after a hit in a group.
    pub halt: u8,
    pub foe: bool,
    pub safe: Vec3,
    // The second jump is spent.
    leapt: bool,
    // The place of the edge that he holds.
    edge: Vec3,
}

impl Blow {
    pub fn length(&self, who: &Brawler) -> u32 {
        let clip = who.clips.get(&self.clip).map_or(40, |c| u32::from(c.ticks));
        if self.end == OPEN || self.end == 0 { clip } else { u32::from(self.end).min(clip.max(1)) }
    }
    pub fn follows(&self) -> u32 {
        if self.cancel == OPEN { u32::MAX } else { u32::from(self.cancel) }
    }
    pub fn floors(&self) -> bool {
        self.kind & (LOW | AWAY | LAUNCH) != 0
    }
    /// A shot leaves the body, long after the tables let a limb touch.
    pub fn shot(&self) -> bool {
        self.damage > 0 && (100..OPEN).contains(&self.first)
    }
}

/// The step of a motion at a tick: to the left and forward, in metres.
pub fn pace(clip: &Clip, frame: u32, looped: bool) -> Vec2 {
    let ticks = u32::from(clip.ticks).max(1);
    let f = if looped { frame % ticks } else { frame };
    if f >= ticks {
        return Vec2::ZERO;
    }
    let i = (f / 6) as usize;
    let at = |i: usize| clip.way.get(i).map_or(Vec2::ZERO, |w| Vec2::new(f32::from(w[0]), f32::from(w[1])));
    let from = if i == 0 { Vec2::ZERO } else { at(i - 1) };
    let span = (ticks - 6 * i as u32).min(6) as f32;
    (at(i) - from) * 0.01 / span
}

impl Body {
    pub fn new(pos: Vec3, facing: Vec2, hp: u16, foe: bool) -> Self {
        Self {
            pos,
            facing: facing.normalize_or(Vec2::Y),
            hp,
            action: Action::Stand,
            frame: 0,
            ground: true,
            on: None,
            rise: 0.,
            velocity: Vec2::ZERO,
            drift: Vec2::ZERO,
            contacted: false,
            halt: 0,
            foe,
            safe: pos,
            leapt: false,
            edge: Vec3::ZERO,
        }
    }
    pub fn set(&mut self, a: Action) {
        if a != self.action {
            self.frame = 0;
            self.action = a;
            self.contacted = false;
        }
    }
    pub fn flat(&self) -> Vec2 {
        self.pos.xz()
    }
    pub fn fallen(&self) -> bool {
        matches!(self.action, Action::Down | Action::Rise)
    }
    pub fn free(&self) -> bool {
        use Action::*;
        matches!(self.action, Run | StartRun | Walk | Back | Left | Right | Stand | Guard | Jump | Leap | Fall)
    }
    pub fn blow<'a>(&self, who: &'a Brawler) -> Option<&'a Blow> {
        match self.action {
            Action::Strike(b) => who.blows.get(usize::from(b)),
            _ => None,
        }
    }

    /// What the body does by itself: motions end, it flies, falls and lands.
    pub fn advance(&mut self, who: &Brawler, place: &Place) {
        self.frame = self.frame.wrapping_add(1);
        if self.drift.length_squared() > 0.000001 {
            self.travel(self.drift, place);
            self.drift *= 0.89;
        }
        if matches!(self.action, Action::Hang | Action::Climb) {
            return self.hold_on(who, place);
        }
        if let Some(i) = self.on {
            self.pos += place.moved(i);
            // It can fall away or break under the feet.
            let floor = place.floor(self.flat(), self.pos.y - 0.3, self.pos.y + super::solid::STEP);
            match floor.filter(|_| self.ground) {
                Some((y, on)) => (self.pos.y, self.on) = (y, on),
                None => self.drop_off(Vec2::ZERO),
            }
        } else if self.ground && self.frame.is_multiple_of(8) && !self.foe {
            if let Some((_, on)) = place.floor(self.flat(), self.pos.y - 0.1, self.pos.y + 0.1) {
                self.on = on;
            }
            // A place well away from every edge.
            let around = [Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y].map(|d| self.flat() + d * 0.7);
            let firm = |p: &Vec2| place.floor(*p, self.pos.y - 0.5, self.pos.y + 0.5).is_some_and(|f| f.1.is_none());
            if around.iter().all(firm) {
                self.safe = self.pos;
            }
        }
        let length = |name: &str, or: u32| who.clips.get(name).map_or(or, |c| u32::from(c.ticks));
        let end = self.blow(who).map(|b| b.length(who));
        match self.action {
            Action::Jump if self.ground && self.frame == TAKE_OFF => {
                self.ground = false;
                self.on = None;
                self.rise = LEAP;
            }
            Action::StartRun if self.frame >= length("naco_run00", 36) => self.set(Action::Run),
            Action::Strike(_) if self.frame >= end.unwrap_or(0) => {
                self.set(if self.ground { Action::Stand } else { Action::Fall });
            }
            Action::Down if self.hp > 0 && self.ground && self.frame >= 50 => self.set(Action::Rise),
            Action::Rise if self.frame >= 48 => self.set(Action::Stand),
            Action::Block if self.frame >= 12 => self.set(Action::Guard),
            Action::Land if self.frame >= 8 => self.set(Action::Stand),
            Action::Hurt | Action::BodyHit if self.frame >= 22 => self.set(Action::Stand),
            _ => {}
        }
        self.fall(place);
    }

    /// Once more up, from the air.
    pub fn leap(&mut self, dir: Vec2) {
        if !self.leapt {
            self.leapt = true;
            self.rise = SECOND;
            self.velocity = dir * AIR_SPEED;
            self.set(Action::Leap);
        }
    }

    /// Where the stick takes him in the air, and just before.
    pub fn glide(&mut self, dir: Vec2) {
        if self.ground {
            self.velocity = dir * AIR_SPEED;
            return;
        }
        let drag = if self.action == Action::Leap && self.rise > 0. { LEAP_DRAG } else { AIR_DRAG };
        let v = self.velocity + dir * AIR_PUSH;
        let speed = v.length();
        self.velocity = v.normalize_or_zero() * (speed - drag).clamp(0., AIR_SPEED);
    }

    /// Take hold of a ledge in front of him. The disc lists them.
    pub fn grasp(&mut self, place: &Place) {
        if self.rise > 0.04 || self.ground || !matches!(self.action, Action::Jump | Action::Leap | Action::Fall) {
            return;
        }
        let Some((at, out)) = place.ledge(self.pos + Vec3::Y * HIPS, self.facing) else { return };
        self.edge = at;
        self.on = None;
        self.facing = -out;
        self.pos = at + Vec3::new(out.x, 0., out.y) * HANG_OFF - Vec3::Y * HANG_UNDER;
        (self.rise, self.velocity) = (0., Vec2::ZERO);
        self.set(Action::Hang);
    }
    /// Pull himself up, or let go.
    pub fn climb(&mut self, up: bool) {
        if self.action == Action::Hang && self.frame >= 10 {
            if up {
                self.set(Action::Climb);
            } else {
                // His feet were lower than the hanging motion counts them.
                self.pos.y = self.edge.y - 2.3;
                self.set(Action::Fall);
            }
        }
    }
    fn hold_on(&mut self, who: &Brawler, place: &Place) {
        if self.action != Action::Climb {
            return;
        }
        if let Some(clip) = who.clips.get("naco_tsukami2ja") {
            self.pos += Vec3::new(self.facing.x, 0., self.facing.y) * pace(clip, self.frame - 1, false).y;
        }
        if self.frame >= PULL_UP {
            // On top for sure, whatever the motion says.
            let over = (self.flat() - self.edge.xz()).dot(self.facing);
            let step = self.facing * (RADIUS + 0.1 - over).max(0.);
            self.pos = Vec3::new(self.pos.x + step.x, self.edge.y, self.pos.z + step.y);
            place.push(&mut self.pos, RADIUS, TALL, false);
            self.ground = true;
            self.leapt = false;
            self.set(Action::Stand);
        }
    }

    fn fall(&mut self, place: &Place) {
        if self.ground {
            return;
        }
        let before = self.pos.y;
        self.pos.y += self.rise;
        self.rise = (self.rise - GRAVITY).max(-FASTEST);
        if self.rise > 0. {
            if place.roof(self.flat(), before + 1., self.pos.y + TALL).is_some() {
                self.pos.y = before;
                self.rise = 0.;
            }
        } else if let Some((y, on)) = place.floor(self.flat(), self.pos.y - 0.02, before + 0.15) {
            self.pos.y = y;
            self.ground = true;
            self.leapt = false;
            self.on = on;
            self.velocity = Vec2::ZERO;
            self.rise = 0.;
            if self.free() || matches!(self.action, Action::Strike(_)) {
                self.set(Action::Land);
            }
        }
    }

    /// Move over the ground, along walls and up steps. The object it leans on.
    pub fn travel(&mut self, way: Vec2, place: &Place) -> Option<usize> {
        let steps = (way.length() / 0.15).ceil().max(1.);
        let mut touched = None;
        for _ in 0..steps as usize {
            let old = self.pos;
            let step = way / steps;
            self.pos += Vec3::new(step.x, 0., step.y);
            touched = place.push(&mut self.pos, RADIUS, TALL, self.foe).or(touched);
            if !self.ground {
                continue;
            }
            match place.floor(self.flat(), self.pos.y - 0.5, self.pos.y + super::solid::STEP) {
                Some((y, on)) => {
                    self.pos.y = y;
                    self.on = on;
                }
                // An enemy stays on his floor. Jin may step off it.
                None if self.foe && !self.fallen() => {
                    self.pos = old;
                    break;
                }
                None => self.drop_off(way),
            }
        }
        touched
    }

    fn drop_off(&mut self, way: Vec2) {
        self.ground = false;
        self.on = None;
        self.rise = 0.;
        self.velocity = (way * 0.8).clamp_length_max(0.1);
        if self.free() {
            self.set(Action::Fall);
        }
    }

    /// Follow the way of a motion, seen from the body.
    pub fn follow(&mut self, step: Vec2, place: &Place) {
        // The left of the body, seen from above with x across and z along.
        let left = Vec2::new(self.facing.y, -self.facing.x);
        self.travel(left * step.x + self.facing * step.y, place);
    }

    /// Take a blow, with its share of the damage in hundredths.
    pub fn take(&mut self, blow: &Blow, share: u32, dir: Vec2) {
        let damage = (u32::from(blow.damage) * share / 100).min(u32::from(u16::MAX));
        self.hp = self.hp.saturating_sub(damage as u16);
        let floors = self.hp == 0 || !self.ground || blow.floors();
        self.set(if floors {
            Action::Down
        } else if blow.foot {
            Action::BodyHit
        } else {
            Action::Hurt
        });
        self.frame = 0;
        self.velocity = Vec2::ZERO;
        if floors && blow.kind & LAUNCH != 0 {
            self.ground = false;
            self.on = None;
            self.rise = LEAP * 0.7;
        }
        self.drift = dir
            * if floors {
                if blow.kind & LOW != 0 { 0.09 } else { 0.24 }
            } else if blow.foot {
                0.058
            } else {
                0.031
            };
    }

    /// The part of the height that the jump motion shows by itself.
    pub fn authored(&self) -> f32 {
        if self.action != Action::Jump {
            return 0.;
        }
        let [start, length, peak] = DRAWN;
        let t = ((self.frame as f32 - start) / length).clamp(0., 1.);
        4. * peak * t * (1. - t)
    }

    pub fn motion<'a>(&self, who: &'a Brawler) -> (&'a str, u32, bool) {
        use Action::*;
        let common = |i: usize, or: &'static str| {
            who.common.get(i).map(String::as_str).filter(|n| who.clips.contains_key(*n)).unwrap_or(or)
        };
        let clip = match self.action {
            Stand => common(0, "noco_ao"),
            StartRun => common(11, "naco_run00"),
            Run => common(12, "naco_run01"),
            Walk => common(9, "naco_walk02"),
            Back => common(14, "naco_walkb"),
            Left => common(21, "naco_wkleft_4"),
            Right => common(18, "naco_wkright_4"),
            Hurt => "Tco_y_kao100",
            BodyHit => "Tco_y_hara",
            Down if self.frame < 50 || !self.ground => "dwfkao00",
            Rise => "naco_Uaohs",
            Down => "noco_ao",
            Guard => "naco_gurd",
            Block => "naco_gurd2hm",
            Jump => "naco_jump11",
            Leap => "naco_jump22",
            Fall => "naco_rakka",
            Hang if self.frame < 20 => "naco_tsukami2st",
            Hang => "naco_tsukami",
            Climb => "naco_tsukami2ja",
            Land => "naco_chaku",
            Strike(_) => self.blow(who).map_or(common(0, "noco_ao"), |b| b.clip.as_str()),
        };
        let looped = matches!(self.action, Stand | Run | Guard | Walk | Back | Left | Right);
        match clip {
            "naco_jump11" if who.clips.contains_key(clip) => {
                (clip, self.frame.min((DRAWN[0] + DRAWN[1]) as u32), false)
            }
            _ if who.clips.contains_key(clip) => (clip, self.frame, looped),
            // Only Jin and the devil have a motion for a fall. The others
            // come down as they land.
            "naco_rakka" if who.clips.contains_key("naco_chaku") => ("naco_chaku", 0, false),
            _ => (common(0, "noco_ao"), self.frame, true),
        }
    }
}

/// Keep two standing bodies apart.
pub fn separate(a: &mut Body, b: &mut Body, place: &Place) {
    if a.fallen() || b.fallen() || (a.pos.y - b.pos.y).abs() > 1.6 {
        return;
    }
    let axis = (b.flat() - a.flat()).normalize_or(a.facing);
    let gap = b.flat().distance(a.flat());
    if gap < 0.93 {
        let start = b.flat();
        b.travel(axis * (0.93 - gap) * 0.5, place);
        a.travel((b.flat() - start) - axis * (0.93 - gap), place);
    }
}

pub fn turn(from: Vec2, to: Vec2, step: f32) -> Vec2 {
    let angle = from.perp_dot(to).atan2(from.dot(to));
    if angle.abs() <= step { to } else { Vec2::from_angle(step.copysign(angle)).rotate(from).normalize() }
}
