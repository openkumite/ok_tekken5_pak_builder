//! Reactions to the arena wall. The attacker's move list names the ticks of
//! a stagger that can end on a wall and the clip for each side of the body.
use super::*;
use crate::book::{BACK, FRONT, LEFT_SIDE, Prop, RIGHT_SIDE, Splat, Wall, pose_at};

// The disc lowers a falling body by this much per tick, every tick.
const GRAVITY: f32 = 0.006;
// A body lower on the wall than the main clip starts there. A higher one
// slides down to it over a few ticks.
const SETTLE: f32 = 6.;
// Collision walls follow the front of the scenery to within half a metre.
const REACH: f32 = 0.6;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Stuck {
    pub splat: Splat,
    pub clinging: bool,
    // Height of the hips in the first pose of the main clip.
    base: f32,
    // Current distance above that clip and its fall speed.
    lift: f32,
    speed: f32,
    drop: f32,
    pub(super) roll: Option<bool>,
}
impl Stuck {
    pub fn pose(&self, frame: u16) -> (u16, u16) {
        let (motion, rates) = match self.splat.cling {
            Some(c) if self.clinging => (c.motion, c.rates),
            _ => (self.splat.motion, self.splat.rates),
        };
        (motion, pose_at(&rates, frame).saturating_sub(1))
    }
    // The clinging clip has no height of its own.
    pub fn raise(&self) -> f32 {
        self.lift + if self.clinging { self.base } else { 0. }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Thud {
    pub tick: u32,
    pub side: usize,
    pub point: Vec2,
    pub normal: Vec2,
    pub height: f32,
    pub heavy: bool,
    pub prop: Option<u8>,
}

pub fn distance(prop: &Prop, p: Vec2) -> f32 {
    let (min, max) = (Vec2::from(prop.min), Vec2::from(prop.max));
    (p - p.clamp(min, max)).length()
}

// Other edges of a ring only end the level ground.
pub(crate) fn at_wall(point: Vec2, solid: &[[f32; 4]]) -> bool {
    let gap = |w: &[f32; 4]| {
        let (a, b) = (Vec2::new(w[0], w[1]), Vec2::new(w[2], w[3]));
        let along = b - a;
        let t = ((point - a).dot(along) / along.length_squared().max(1e-6)).clamp(0., 1.);
        point.distance(a + along * t)
    };
    solid.is_empty() || solid.iter().any(|w| gap(w) <= REACH)
}

// The wall in contact with this position and the point on it.
fn touching(p: Vec2, walls: &[Wall]) -> Option<(Vec2, Vec2)> {
    let gap = |w: &Wall| (p - Vec2::from(w.a)).dot(Vec2::from(w.normal));
    let w = walls.iter().min_by(|a, b| gap(a).total_cmp(&gap(b)))?;
    let normal = Vec2::from(w.normal);
    (gap(w) <= WALL_RADIUS + 0.02).then(|| (p - normal * gap(w), normal))
}

fn touched_side(facing: Vec2, normal: Vec2) -> u8 {
    let (ahead, across) = (-facing.dot(normal), -facing.perp().dot(normal));
    if ahead.abs() >= across.abs() {
        if ahead > 0. { FRONT } else { BACK }
    } else if across > 0. {
        LEFT_SIDE
    } else {
        RIGHT_SIDE
    }
}

impl Player {
    fn hit_wall(&mut self, splat: Splat, side: u8, normal: Vec2, hips: f32, base: f32) {
        self.locked = match if splat.side == 0 { side } else { splat.side } {
            FRONT => -normal,
            LEFT_SIDE => normal.perp(),
            RIGHT_SIDE => -normal.perp(),
            _ => normal,
        };
        let rise = splat.cling.map_or(0., |c| f32::from(c.rise) * 0.001);
        let lift = (hips - base).max(0.) + rise;
        self.stuck = Some(Stuck {
            splat,
            clinging: splat.cling.is_some(),
            base,
            lift,
            speed: 0.,
            drop: lift / SETTLE,
            roll: None,
        });
        self.walled = true;
        self.impulse = Vec2::ZERO;
        self.contact_pose = None;
        self.floor_wait = 0;
        self.reaction = Reaction {
            motion: splat.motion,
            frames: splat.frames,
            knockdown: splat.fall,
            prone: splat.prone,
            ..Default::default()
        };
        self.frame = 1;
        // The time on the wall depends on the height. Leave it open.
        self.action = match splat.cling {
            Some(c) => Action::Stun(c.motion, u16::MAX, true),
            None => Action::Stun(splat.motion, splat.frames, splat.fall),
        };
    }
    // Returns whether the body still hangs on the wall.
    pub(super) fn slide_down(&mut self) -> bool {
        let Some(s) = &mut self.stuck else { return false };
        if !s.clinging {
            s.lift = (s.lift - s.drop).max(0.);
            return false;
        }
        if self.frame <= s.splat.cling.map_or(0, |c| c.hold) {
            return true;
        }
        s.speed += GRAVITY;
        s.lift -= s.speed;
        if s.lift > 0. {
            return true;
        }
        s.lift = 0.;
        s.drop = 0.;
        s.clinging = false;
        self.frame = 1;
        self.action = Action::Stun(s.splat.motion, s.splat.frames, s.splat.fall);
        true
    }
    #[cfg(test)]
    pub(crate) fn mark_walled(&mut self) {
        self.walled = true;
    }
    // A press in the tech window rolls on its last tick.
    pub(super) fn wall_roll(&mut self, left: Option<bool>) {
        let Some(s) = &mut self.stuck else { return };
        let (Some((first, at)), false, Action::Stun(..)) = (s.splat.tech, s.clinging, self.action) else { return };
        if (first..=at).contains(&self.frame) {
            s.roll = s.roll.or(left);
        }
        if self.frame == at
            && let Some(left) = s.roll
        {
            self.set(Action::Roll(left));
        }
    }
}

impl Fight {
    // Player two takes the common juggle hit, facing this way.
    #[cfg(test)]
    pub(crate) fn launch_for_test(&mut self, facing: Vec2) {
        let wall = self.book(0).tumble;
        let r = Reaction { motion: 0x8140, frames: 50, knockdown: true, slide: (32, 15), wall, ..Default::default() };
        self.players[1].stagger(facing, r, false, false);
        self.players[1].impulse = (self.players[1].pos - self.players[0].pos).normalize_or(Vec2::X);
    }
    pub(super) fn hit_walls(&mut self) {
        // Command recordings run on an open floor.
        if self.saved.is_some() || self.pair.is_some() {
            return;
        }
        for i in 0..2 {
            self.hit_wall(i);
        }
    }
    pub(super) fn hit_wall(&mut self, i: usize) {
        let data = self.data.clone();
        let p = self.players[i];
        let Action::Stun(slot, ..) = p.action else { return };
        let book = self.source(i);
        let Some(exits) = book.exits.get(&p.reaction.wall).filter(|_| p.reaction.wall != 0) else { return };
        let Some((point, normal)) = self.beside.or_else(|| touching(p.pos, &data.arenas[self.arena])) else { return };
        if data.solid.get(self.arena).is_some_and(|s| !at_wall(point, s)) {
            return;
        }
        let side = touched_side(p.locked, normal);
        let Some(exit) = exits
            .iter()
            .find(|e| (e.first..=e.last).contains(&p.frame) && e.side & side != 0 && (e.again || !p.walled))
        else {
            return;
        };
        let Some(&splat) = book.splats.get(&exit.to) else { return };
        let metres =
            |slot, at: usize| book.reactions.get(&slot).and_then(|r| r.heights.get(at)).map(|&y| f32::from(y) * 0.001);
        let base = metres(splat.motion, 0).unwrap_or(1.04);
        let hips = metres(slot, usize::from(p.frame.saturating_sub(1))).unwrap_or(base) + p.raise();
        let prop = self.nearest_prop(point);
        if let Some(k) = prop {
            let tough = data.props[self.arena][usize::from(k)].tough;
            let worn = if tough && self.cracked & (1 << k) == 0 { &mut self.cracked } else { &mut self.broken };
            *worn |= 1 << k;
        }
        self.thud = Some(Thud {
            tick: self.ticks,
            side: i,
            point,
            normal,
            height: hips.clamp(0.3, 1.9),
            heavy: splat.fall,
            prop,
        });
        self.players[i].hit_wall(splat, side, normal, hips, base);
        // The combo lasts as long as the receiver cannot act.
        let attacker = &mut self.players[1 - i];
        if attacker.combo > 0 {
            attacker.chain = attacker.chain.max(splat.frames + 66);
        }
    }
    fn nearest_prop(&self, point: Vec2) -> Option<u8> {
        let props = self.data.props.get(self.arena)?;
        let near = props
            .iter()
            .enumerate()
            .take(32)
            .filter(|(_, p)| !p.floor)
            .map(|(k, p)| (k, distance(p, point), (Vec2::from(p.min) + Vec2::from(p.max)) * 0.5))
            .filter(|&(_, d, _)| d <= REACH)
            // Several props can touch the same spot of the wall.
            .min_by(|a, b| a.1.total_cmp(&b.1).then(a.2.distance(point).total_cmp(&b.2.distance(point))))?;
        (self.broken & (1 << near.0) == 0).then_some(near.0 as u8)
    }
}
