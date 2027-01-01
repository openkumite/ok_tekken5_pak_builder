//! Local 60 Hz matches. Test both players against the same pre-contact state.
use crate::{
    book::{Book, Combat, Link, Reaction, Strike},
    mimic, moves,
};
use anyhow::{Context, Result};
use glam::Vec2;
use kumite_sdk::{Input, Key, button::*};
use std::sync::Arc;

#[path = "guest.rs"]
pub mod guest;
#[path = "melee.rs"]
pub mod melee;
#[path = "practice.rs"]
mod practice;
#[path = "raid.rs"]
pub mod raid;
#[path = "ranked.rs"]
pub mod ranked;
#[path = "rival.rs"]
mod rival;
#[path = "walls.rs"]
pub mod walls;
use practice::Drill;
pub use practice::{PracticeMode, Training};

pub const CLOCK: u16 = 60 * 60;
pub const LIFE: u8 = 144;
pub const FIGHT_FOV: f32 = 50.;
const TRAIL_TICKS: u8 = 30;
const READY: u16 = 114;
const GAP: f32 = 0.77;
const RUN_STEP: u16 = 16;
const RUN: f32 = 0.105;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Arcade,
    Solo,
    Versus,
    Practice,
    Demo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Landing {
    Hit(u16),
    // The receiving track belongs to the opponent's throw, not to the
    // downed player's own animation bank.
    Throw(usize),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Idle,
    Approach(u16),
    Step(bool),
    Dash(bool),
    // Only in Tekken Force, where the ways are long.
    Run,
    Side(bool),
    SideWalk(bool),
    Jump(i8),
    CrouchWalk,
    Roll(bool),
    Block(bool),
    Attack(u16),
    Grab(usize),
    Stun(u16, u16, bool),
    Guard(u16, u16, bool),
    Rise,
    ProneRise,
    Ground(Landing),
    Down,
    Win,
}
impl Action {
    fn low(self) -> bool {
        matches!(self, Self::Block(true) | Self::CrouchWalk | Self::Guard(_, _, true))
    }
}
#[derive(Clone, Copy)]
pub struct Player {
    pub fighter: usize,
    /// Whose moves this is. Mokujin has those of somebody else.
    pub style: usize,
    // The fighter whose move list holds the current reaction.
    pub by: usize,
    // The same for the pose held on the tick of a new hit.
    held_by: usize,
    pub pos: Vec2,
    pub hp: u8,
    before_hit: u8,
    trail_ticks: u8,
    pub action: Action,
    pub frame: u16,
    pub combo: u8,
    pub throw_damage: bool,
    pub damage: u16,
    pub last_damage: u8,
    pub damage_percent: u8,
    air_hits: u8,
    pub counter: bool,
    chain: u16,
    locked: Vec2,
    impulse: Vec2,
    aim: Option<Vec2>,
    turn_delay: u8,
    buffer: Option<moves::Buffered>,
    pending: Option<Link>,
    connected: bool,
    opener: bool,
    leap: i8,
    // Ticks of the jump before the attack replaced it.
    lifted: u16,
    // The clip on show looks away from the opponent.
    away: bool,
    // The way to the head while on the floor, for a press of a button.
    head: Option<Vec2>,
    // The opponent is on the floor.
    prey: bool,
    chained_miss: bool,
    string_hit: bool,
    // The last blow was a counter hit.
    surprise: bool,
    // The grab follows a blow that has landed.
    sure: bool,
    // The buttons and the direction of the last tick.
    held: (u16, u16),
    // The clip went on with the clock of the one before.
    carried: bool,
    // Presses that came to nothing.
    pub missed: u8,
    // Keep playing the last clip while neutral control is available.
    recovery: Option<Action>,
    reaction: Reaction,
    contact_pose: Option<(u16, u16, bool)>,
    floor_wait: u8,
    pub stuck: Option<walls::Stuck>,
    // The disc allows one wall hit in a combo.
    walled: bool,
    auto_rise: bool,
    tap: (u16, u8),
    vertical_tap: Option<u16>,
    steps: moves::Footwork,
    runner: bool,
}
impl Player {
    fn new(fighter: usize, pos: Vec2) -> Self {
        Self {
            fighter,
            style: fighter,
            by: fighter,
            held_by: fighter,
            pos,
            hp: LIFE,
            before_hit: LIFE,
            trail_ticks: 0,
            action: Action::Idle,
            frame: 0,
            combo: 0,
            throw_damage: false,
            damage: 0,
            last_damage: 0,
            damage_percent: 100,
            air_hits: 0,
            counter: false,
            chain: 0,
            locked: Vec2::X,
            impulse: -Vec2::X,
            aim: None,
            turn_delay: 0,
            buffer: None,
            pending: None,
            connected: false,
            opener: false,
            leap: 0,
            lifted: 0,
            away: false,
            head: None,
            prey: false,
            chained_miss: false,
            string_hit: false,
            surprise: false,
            sure: false,
            held: (0, 0),
            carried: false,
            missed: 0,
            recovery: None,
            reaction: Reaction::default(),
            contact_pose: None,
            floor_wait: 0,
            stuck: None,
            walled: false,
            auto_rise: false,
            tap: (0, 0),
            vertical_tap: None,
            steps: moves::Footwork::default(),
            runner: false,
        }
    }
    pub fn slot(&self, b: &Book) -> u16 {
        match self.action {
            Action::Idle | Action::Block(false) => self.steps.stance(b).map_or(b.stand, |s| s.stand),
            Action::Approach(slot) => slot,
            Action::Step(f) => {
                let i = usize::from(!f);
                self.steps.stance(b).map_or(b.walk[i], |s| s.walk[i].1)
            }
            Action::Dash(f) => b.dash[usize::from(!f)],
            // One clip for each foot.
            Action::Run => 0x814d + self.frame / RUN_STEP % 2,
            Action::Side(left) => {
                if left {
                    0x802c
                } else {
                    0x802e
                }
            }
            Action::SideWalk(true) => 0x802d,
            Action::SideWalk(false) => 0x802f,
            Action::Jump(HOP) => 0x8219,
            Action::Jump(_) => 0x813f,
            Action::CrouchWalk => 0x8034,
            Action::Roll(true) => 0x8165,
            Action::Roll(false) => 0x8167,
            Action::Block(true) => b.crouch,
            Action::Attack(a) => b.strikes[&a].motion,
            Action::Grab(k) => b.throws[k].grab,
            Action::Stun(slot, ..) | Action::Guard(slot, ..) | Action::Ground(Landing::Hit(slot)) => slot,
            Action::Ground(Landing::Throw(_)) => 0xffff,
            Action::Rise => 0x8174,
            Action::ProneRise if self.frame < 5 => 0x81b4,
            Action::ProneRise => 0x81b7,
            Action::Down => 0x81eb,
            Action::Win => b.win,
        }
    }
    // Attack and reaction clocks on the disc count the first pose as one.
    // Keep the actual clip ending separate from the return of control.
    pub fn motion(&self, book: &Book) -> (u16, u16, bool) {
        if self.frame == 0
            && matches!(self.action, Action::Guard(..) | Action::Stun(..))
            && let Some(pose) = self.contact_pose
        {
            return pose;
        }
        let recovery = if self.action == Action::Idle { self.recovery } else { None };
        let extra = |first: u16| if recovery.is_some() { first.saturating_add(self.frame) } else { self.frame };
        match recovery.unwrap_or(self.action) {
            Action::Attack(id) => {
                let m = &book.strikes[&id];
                let t = extra(m.end);
                let frame = m.poses.get(usize::from(t)).copied().unwrap_or(t);
                (m.motion, frame.saturating_sub(1), false)
            }
            Action::Stun(..) | Action::Ground(Landing::Hit(_)) if self.stuck.is_some() && self.floor_wait == 0 => {
                let (motion, pose) = self.stuck.map_or((0, 0), |s| s.pose(self.frame));
                (motion, pose, true)
            }
            Action::Stun(slot, duration, _) | Action::Guard(slot, duration, _) => {
                (slot, extra(duration.saturating_add(1)).saturating_sub(1), true)
            }
            Action::Ground(Landing::Hit(_)) if self.floor_wait > 0 && !self.reaction.prone => {
                if self.floor_wait == 1 {
                    (0x8161, 0, true)
                } else {
                    (0x8162, u16::from(21 - self.floor_wait), true)
                }
            }
            Action::Rise if self.auto_rise && self.frame < 10 => (0x8173, self.frame, true),
            Action::Run => (self.slot(book), self.frame % RUN_STEP, false),
            Action::Grab(k) if let Some((slot, ticks)) = book.throws[k].lead => {
                if self.frame < ticks {
                    (slot, self.frame, false)
                } else {
                    (book.throws[k].grab, self.frame - ticks, false)
                }
            }
            _ => (self.slot(book), self.frame, matches!(self.action, Action::Ground(_))),
        }
    }
    // The fighter whose move list holds the clip on the screen.
    /// Whose moves these are. `who` is the fighter, or a costume of its own.
    pub fn moves(&self, who: usize) -> usize {
        if self.style == self.fighter { who } else { self.style }
    }
    pub fn origin(&self) -> usize {
        let held = self.frame == 0
            && self.contact_pose.is_some()
            && matches!(self.action, Action::Guard(..) | Action::Stun(..));
        if held { self.held_by } else { self.by }
    }
    pub fn recovering(&self) -> bool {
        self.action == Action::Idle && self.recovery.is_some()
    }
    // Height of the hips above the clip after a hit into the wall.
    pub fn raise(&self) -> f32 {
        self.stuck.map_or(0., |s| s.raise())
    }
    fn airborne(&self, opponent: &Book) -> bool {
        if self.stuck.is_some_and(|s| s.clinging) {
            return true;
        }
        // The hips leave the ground at different times in the common
        // jump, stagger, launcher and air-reaction clips.
        match self.action {
            Action::Jump(HOP) => (9..=33).contains(&self.frame),
            Action::Jump(_) => (8..=36).contains(&self.frame),
            Action::Stun(slot, _, true) => {
                let start = if matches!(slot, 0x8049 | 0x8096 | 0x8097) { 8 } else { 0 };
                self.fall(opponent).is_some_and(|end| (start..=end).contains(&self.frame))
            }
            _ => false,
        }
    }
    // The tick on which a falling body reaches the floor.
    fn fall(&self, opponent: &Book) -> Option<u16> {
        let Action::Stun(slot, _, true) = self.action else { return None };
        match slot {
            0x8049 | 0x8096 | 0x8097 => Some(30),
            0x81cc => Some(49),
            0x8007 => Some(43),
            0x8140 => Some(34),
            // The hips drop below 50 cm after these ticks of the clips.
            0x82c5 | 0x82c6 | 0x82c7 | 0x82c9 => Some(32),
            0x8212 => Some(30),
            0x82c8 => Some(27),
            _ => opponent.reactions.get(&slot).and_then(|r| r.lift),
        }
    }
    // The body has reached the floor and still bounces or slides. A hit on
    // the floor does not count, or a stomp could repeat without end.
    fn landed(&self, opponent: &Book) -> bool {
        self.stuck.is_none() && self.fall(opponent).is_some_and(|end| self.frame > end)
    }
    fn set(&mut self, a: Action) {
        if self.action != a {
            self.frame = 0;
            self.action = a;
            self.auto_rise = false;
            self.recovery = None;
            self.stuck = None;
            self.pending = None;
        }
    }
    fn begin(&mut self, to: u16, axis: Vec2, opener: bool) {
        self.vertical_tap = None;
        self.recovery = None;
        self.aim = None;
        self.opener = opener;
        self.leap = 0;
        self.lifted = 0;
        if opener {
            // Preserve the starting stance for one poll so a chord
            // arriving on adjacent ticks uses the same command table.
            self.string_hit = false;
        } else {
            self.steps.renew();
        }
        self.frame = 0;
        self.chained_miss = false;
        self.carried = false;
        self.action = Action::Attack(to);
        self.connected = false;
        self.locked = axis;
        self.buffer = None;
        self.pending = None;
    }
    pub fn facing(self, axis: Vec2) -> Vec2 {
        if self.away && matches!(self.action, Action::Attack(_) | Action::Approach(_)) {
            return -Self { away: false, ..self }.facing(axis);
        }
        if matches!(self.action, Action::Attack(_))
            && let Some(aim) = self.aim
        {
            return aim;
        }
        if (self.turn_delay > 0 && self.action == Action::Idle)
            || matches!(
                self.action,
                Action::Attack(_)
                    | Action::Grab(_)
                    | Action::Stun(..)
                    | Action::Guard(..)
                    | Action::Ground(_)
                    | Action::Down
                    | Action::Win
            )
        {
            self.locked
        } else {
            axis
        }
    }
    fn queue(&mut self, pad: u16, press: u16, side: usize, frozen: bool) {
        let old = self.buffer;
        if press & 15 != 0 {
            let mut key = moves::Buffered::new(pad, press, side);
            key.spare = self.pending.is_some_and(|l| l.buttons == key.buttons);
            self.buffer = Some(key);
        } else if !frozen {
            self.buffer = old.and_then(moves::Buffered::age);
        }
        // A chord whose buttons arrive one by one replaces its own start.
        let dropped =
            |b: moves::Buffered| !b.spare && (self.buffer.is_none() || press & 15 != 0 && b.buttons & !pad != 0);
        if old.is_some_and(dropped) {
            self.missed = self.missed.saturating_add(1);
        }
    }
    fn take_damage(&mut self, damage: u8, practice: bool) {
        self.before_hit = self.hp;
        self.hp = self.hp.saturating_sub(damage).max(u8::from(practice));
        self.trail_ticks = TRAIL_TICKS;
    }
    // A new hit replaces the previous red segment. Its duration is independent
    // of damage, including during hit stop and paired throw animations.
    pub fn trail(&self) -> Option<(f32, f32)> {
        if self.trail_ticks == 0 || self.before_hit <= self.hp {
            return None;
        }
        let t = f32::from(self.trail_ticks) / f32::from(TRAIL_TICKS);
        Some((f32::from(self.hp) + f32::from(self.before_hit - self.hp) * t, t))
    }
    fn decay(&mut self) {
        self.chain = self.chain.saturating_sub(1);
        if self.chain == 0 {
            self.combo = 0;
            self.counter = false;
        }
    }
    fn recoil(&mut self, opponent: &Book, slot: u16) {
        let frame = usize::from(self.frame);
        let impulse = self.reaction.push.get(frame - 1).copied().unwrap_or(0);
        let slide = if self.frame <= self.reaction.slide.0 { self.reaction.slide.1 } else { 0 };
        self.pos += self.impulse * ((f32::from(impulse) + f32::from(slide)) * 0.001);
        if let Some(&[x, z]) = opponent.reactions.get(&slot).and_then(|c| c.travel.get(frame - 1)) {
            self.pos -= (self.locked * f32::from(z) + self.locked.perp() * f32::from(x)) * 0.001;
        }
    }
    fn strike_travel(&mut self, m: &Strike) {
        if let Some(&[x, z]) = m.travel.get(self.frame as usize) {
            // A missed jab can be cancelled before the hips return. Avoid
            // adding the entire lean of the follow-up to the first lunge.
            let jab = m.level == 5 && m.first <= 12 && m.damage <= 12;
            let stride = if jab && self.chained_miss { 0.21 } else { 1. };
            self.pos -= (self.locked * (f32::from(z) * stride) + self.locked.perp() * f32::from(x)) * 0.001;
        }
        if self.leap != 0 && (8..=36).contains(&(self.frame + self.lifted)) {
            self.pos += self.locked * hop(self.leap);
        }
    }
    // In the stance that is on the floor.
    fn lying(&self, book: &Book) -> bool {
        // The neck of a sitting body is about 60 cm above the floor.
        if self.bent(book).is_some_and(|y| y < 450) {
            return true;
        }
        let stance = self.steps.stance(book).is_some_and(|s| s.lies);
        stance && matches!(self.action, Action::Idle | Action::Block(false) | Action::Step(_))
    }
    /// Begin a round on the floor, if that is the usual stance.
    pub(crate) fn settle_down(&mut self, book: &Book) {
        self.steps.lie(book);
    }
    fn prone(&self, opponent: &Book) -> bool {
        // The local forward axis of the root points into the floor
        // after a face-down throw. Co_UToki pushes up for five frames
        // before Co_UTokiSt_ brings the receiver to their feet.
        if matches!(self.action, Action::Ground(Landing::Hit(_)) | Action::Stun(_, _, true)) {
            return self.reaction.prone;
        }
        matches!(self.action, Action::Ground(Landing::Throw(hand))
        if opponent.throws[hand].victim.last().is_some_and(|frame| {
            let (_, turns) = ok_tekken5_converter::motion::pose(frame, 1.);
            turns[0].1[1][2] < 0.
        }))
    }
    fn rise_travel(&mut self, book: &Book) {
        if let Some(&[x, z]) = book.rise.get(usize::from(self.frame)) {
            self.pos -= (self.locked * f32::from(z) + self.locked.perp() * f32::from(x)) * 0.001;
        }
    }
    // An attack from the floor and the way its body faces.
    fn wake_up(&self, book: &Book, opponent: &Book, pad: u16, axis: Vec2, dir: u16) -> Option<(Link, Vec2)> {
        let prone = self.prone(opponent);
        // On the back the feet point ahead, face down the head does.
        let facing = self.head.map(|h| if prone { h } else { -h })?;
        let tables = &book.floor[usize::from(prone)];
        let behind = usize::from(facing.dot(axis) < 0.);
        let find = |side: usize| moves::find(&tables[side], pad & 15, dir, 1);
        let link = find(behind).or_else(|| find(0))?;
        let away = book.strikes.get(&link.to)?.away;
        // The body lies as it does, but the attack follows the opponent.
        let line = if facing.dot(axis).abs() > 0.5 { axis * facing.dot(axis).signum() } else { facing };
        Some((link, if away { -line } else { line }))
    }
    // The victory pose of one who still stands, once the last move is over.
    // One who lies gets up for it.
    fn celebrate(&mut self, source: &Book) {
        match self.action {
            Action::Ground(Landing::Throw(hand)) if usize::from(self.frame) < source.throws[hand].victim.len() => {}
            Action::Ground(_) => self.rise_from_floor(source),
            Action::Idle
            | Action::Approach(_)
            | Action::Step(_)
            | Action::Dash(_)
            | Action::Run
            | Action::SideWalk(_)
            | Action::CrouchWalk
            | Action::Block(_) => {
                self.locked = self.facing(self.locked);
                self.steps = Default::default();
                self.buffer = None;
                self.set(Action::Win);
            }
            _ => {}
        }
    }
    fn rise_from_floor(&mut self, opponent: &Book) {
        self.set(if self.prone(opponent) { Action::ProneRise } else { Action::Rise });
    }
    // The thrower can recover before the receiver finishes tumbling.
    // Keep the shared basis until the last receiving pose.
    fn follow_landing(&mut self, grab: &crate::book::Throw) -> bool {
        let index = usize::from(self.frame);
        let Some(frame) = grab.victim.get(index) else { return false };
        if let Some(previous) = index.checked_sub(1).and_then(|i| grab.victim.get(i)) {
            let delta = |i| frame[0][i] + frame[1][i] - previous[0][i] - previous[1][i];
            self.pos += (self.locked * delta(2) - self.locked.perp() * delta(0)) * 0.001;
        }
        true
    }
    fn advance(&mut self, book: &Book, opponent: &Book, pad: u16, press: u16, separation: Vec2, side: usize) {
        self.act(book, opponent, pad, press, separation, side);
        self.held = (pad & 15, moves::direction(pad, side));
        self.away = match self.action {
            Action::Attack(id) => book.strikes.get(&id).is_some_and(|m| m.away),
            Action::Approach(_) => self.steps.posture(book).is_some_and(|s| s.away),
            _ => false,
        };
    }
    fn act(&mut self, book: &Book, opponent: &Book, pad: u16, press: u16, separation: Vec2, side: usize) {
        let prior = self.action;
        if pad != 0 || self.buffer.is_some() || self.action != Action::Idle {
            self.recovery = None;
        }
        let gap = separation.length();
        let axis = separation.normalize_or(Vec2::X);
        self.decay();
        self.tap.1 = self.tap.1.saturating_sub(1);
        if self.action == Action::Win {
            self.frame = self.frame.saturating_add(1);
            return;
        }
        self.frame = self.frame.wrapping_add(1);
        let vertical = self.vertical_tap.take();
        let mut takeoff = 0;
        let mut lifted = 0;
        let dir = moves::direction(pad, side);
        let guarding = pad & (TARGET | SHOULDERS[3]) != 0;
        if let Some(tap) = vertical
            && !guarding
            && self.buffer.is_none()
            && self.frame <= 6
        {
            if dir == 32 {
                self.set(Action::Side((tap == 256) ^ (side != 0)));
                return;
            } else if dir == tap {
                self.vertical_tap = Some(tap);
            }
        }
        match self.action {
            Action::Jump(travel) => {
                // During takeoff a late face button can still select a jumping attack.
                // Let go early, and the jump to the front stays short.
                if travel == 1
                    && self.frame <= 8
                    && self.buffer.is_none()
                    && dir & 0x70 != 0
                    && !book.jump[3].is_empty()
                {
                    self.set(Action::Jump(HOP));
                    return;
                }
                if travel == HOP || self.frame > 8 {
                    // The tick of the takeoff is the first of the clip.
                    let tick = self.frame + 1;
                    let links = &book.jump[(travel + 1) as usize];
                    if self.pending.is_none()
                        && let Some(l) = self.buffer.and_then(|b| b.follow(links, tick))
                    {
                        self.pending = Some(l);
                        self.buffer = None;
                    }
                    if let Some(l) = self.pending.filter(|l| tick >= l.switch) {
                        // The clip goes on with the leap.
                        self.begin(l.to, axis, false);
                        self.string_hit = false;
                        return;
                    }
                }
                let end = if travel == HOP { 35 } else { 46 };
                if self.frame < end && (travel == HOP || self.frame > 8 || self.buffer.is_none()) {
                    if self.airborne(opponent) {
                        self.pos += axis * hop(travel);
                    }
                    return;
                }
                if self.frame <= 8 && travel != HOP {
                    takeoff = travel;
                    lifted = self.frame - 1;
                }
                self.set(Action::Idle);
            }
            Action::Roll(left) => {
                if self.frame < 20 {
                    self.pos += axis.perp() * if left { -0.047 } else { 0.047 };
                } else {
                    self.set(Action::Rise);
                }
                return;
            }
            Action::Stun(slot, duration, _) | Action::Guard(slot, duration, _) => {
                if self.slide_down() {
                    return;
                }
                if self.frame <= duration {
                    self.recoil(opponent, slot);
                    return;
                }
                if matches!(self.action, Action::Stun(_, _, true)) {
                    self.set(if self.reaction.prone { Action::ProneRise } else { Action::Rise });
                    return;
                }
            }
            Action::Ground(landing) => {
                if let Landing::Throw(hand) = landing
                    && self.follow_landing(&opponent.throws[hand])
                {
                    return;
                }
                // Hold the landing pose. A neutral Practice receiver also
                // wakes automatically after a short window for floor attacks.
                let auto_rise = self.floor_wait == 1;
                self.floor_wait = self.floor_wait.saturating_sub(1);
                self.buffer = None;
                if let Some((link, facing)) = self.wake_up(book, opponent, pad, axis, dir) {
                    self.begin(link.to, facing, true);
                } else if pad & 15 != 0 {
                    self.set(Action::Roll((pad & 3 != 0 && pad & DOWN == 0) ^ (side != 0)));
                } else if auto_rise || pad & (LEFT | RIGHT | UP | TARGET) != 0 {
                    self.rise_from_floor(opponent);
                    self.auto_rise = auto_rise && self.action == Action::Rise && pad == 0;
                    if self.auto_rise {
                        self.rise_travel(book);
                    }
                } else {
                    self.frame -= 1;
                }
                return;
            }
            Action::Rise if self.auto_rise && self.frame < 30 => {
                self.rise_travel(book);
                return;
            }
            Action::Rise if self.frame < 24 => return,
            Action::ProneRise if self.frame < 30 => return,
            Action::Grab(hand) if self.frame < book.throws[hand].end => {
                if let Some(&[x, z]) = book.throws[hand].travel.get(usize::from(self.frame)) {
                    self.pos -= (self.locked * f32::from(z) + self.locked.perp() * f32::from(x)) * 0.001;
                }
                return;
            }
            Action::Attack(id) => {
                let m = &book.strikes[&id];
                // A keyboard chord can arrive across adjacent polls. Only
                // change a fresh opener, before it moves or makes contact.
                if self.frame == 1
                    && self.opener
                    && press & 15 != 0
                    && !self.connected
                    && self.pending.is_none()
                    && let Some(moves::Buffered { buttons, dir, .. }) = self.buffer
                    && buttons.count_ones() == 2
                    && press & 15 != buttons
                {
                    if let Some(hand) = self.steps.grab(book, buttons, dir) {
                        self.steps = moves::Footwork::default();
                        self.action = Action::Grab(hand);
                        self.frame = 0;
                        self.buffer = None;
                        return;
                    }
                    if let Some(l) =
                        self.steps.button(book, buttons, dir).or_else(|| moves::find(&book.openers, buttons, dir, 1))
                    {
                        self.begin(l.to, axis, true);
                        return;
                    }
                }
                if self.frame == 1 && self.opener {
                    self.steps.renew();
                }
                self.steps.note(dir);
                // Some hits lead into a throw by themselves. The clip can
                // begin on the only tick of the window.
                let itself = |l: &&Link| l.buttons == 0 && (l.first..=l.last + 1).contains(&self.frame);
                if self.string_hit
                    && let Some(&l) = m.grabs.iter().find(itself)
                {
                    self.catch(usize::from(l.to), axis);
                    self.sure = true;
                    return;
                }
                // A chord that waits for its throw does not strike with one
                // of its buttons.
                let mut waits = false;
                if let Some(l) = self.buffer.and_then(|b| b.follow(&m.grabs, self.frame.max(1)))
                    && self.pending.is_none()
                {
                    // The switch can come later than the press.
                    if self.frame < l.switch.min(m.end) {
                        self.buffer = self.buffer.map(moves::Buffered::keep);
                        waits = true;
                    } else {
                        // The clip after a hit has no blow of its own.
                        let sure = m.first == 0 && self.string_hit;
                        self.catch(usize::from(l.to), axis);
                        self.sure = sure;
                        return;
                    }
                }
                // A button can still replace a motion that waits for its switch.
                let turning =
                    |l: Link| self.frame <= l.switch && m.motions.iter().any(|t| t.input == l && l.buttons == 0);
                if self.pending.is_none_or(turning)
                    && !waits
                    && let Some(l) = self.buffer.and_then(|b| b.follow(&m.links, self.frame))
                {
                    self.pending = Some(l);
                    self.buffer = None;
                }
                if self.pending.is_none()
                    && !waits
                    && let Some(l) = self.steps.during(m, self.frame, self.buffer, dir)
                {
                    self.pending = Some(l);
                    if l.buttons != 0 {
                        self.buffer = None;
                    }
                }
                self.pending = self.pending.or_else(|| moves::steer(m, self.frame, dir, side));
                moves::hold(m, self.frame, dir, &mut self.pending);
                let mut m = m;
                let on = match (self.string_hit, self.surprise) {
                    (false, _) => crate::book::GUARDED,
                    (true, false) => crate::book::HIT,
                    (true, true) => crate::book::HIT | crate::book::COUNTER,
                };
                let on = if self.connected { on } else { 0 };
                if self.pending.is_none()
                    && let Some((l, pressed)) = [Some((pad & 15, dir)), self.carried.then_some(self.held)]
                        .into_iter()
                        .flatten()
                        // What was let go on this very tick still counts
                        // in a clip that took over the clock.
                        .find_map(|held| moves::landing(m, self.frame.saturating_sub(1), on, held, self.buffer))
                {
                    self.pending = Some(l);
                    if pressed {
                        self.buffer = None;
                    }
                }
                if let Some((to, t)) = moves::transition(book, id, self.frame, self.pending, dir, gap) {
                    // A preparation or a cancelled wind-up has not yet had
                    // a chance to hit. Carry the previous result through it.
                    let attempted = m.first != 0 && self.frame > m.first;
                    let missed = if attempted { !self.connected } else { self.chained_miss };
                    if missed {
                        self.string_hit = false;
                    }
                    if t != self.frame {
                        // A second edge queued just before the switch belongs to the next part.
                        let queued = self.buffer;
                        // The next animation starts at the previous root,
                        // not at the tip of the outgoing hip sway.
                        if !attempted && m.first == 0 && self.frame == m.end {
                            self.strike_travel(m);
                        }
                        if attempted && let Some(&[x, z]) = m.lean.get(usize::from(self.frame - 1)) {
                            self.pos += (self.locked * f32::from(z) + self.locked.perp() * f32::from(x)) * 0.001;
                        }
                        self.begin(to, axis, false);
                        self.buffer = queued;
                        self.chained_miss = missed;
                        // The switch tick already belongs to the next
                        // strike. Do not insert a second startup frame.
                        if attempted || t > 0 {
                            self.frame = t.max(1);
                            self.strike_travel(&book.strikes[&to]);
                        }
                        return;
                    }
                    self.chained_miss = missed;
                    self.carried = true;
                    self.action = Action::Attack(to);
                    self.connected = false;
                    self.pending = None;
                    m = &book.strikes[&to];
                }
                // A sidestepping attack turns back toward the target at
                // the end of its own lateral step. Ordinary straight attacks
                // stay on their original line so the opponent can dodge.
                if self.frame == m.first && m.first > 0 {
                    let step: i32 = m.travel.iter().take(usize::from(m.first)).map(|v| i32::from(v[0])).sum();
                    if step.abs() >= 350 && self.locked.dot(axis) > 0. {
                        self.locked = axis;
                    }
                }
                self.strike_travel(m);
                if self.frame < m.end {
                    return;
                }
                self.steps.unnote();
                if let Action::Attack(finished) = self.action {
                    self.steps.finish(book, finished);
                }
            }
            _ => {}
        }
        if self.steps.posture(book).is_some() {
            return self.pose(book, axis, dir, press, gap, side);
        }
        let lying = self.lying(book);
        let queued = self.buffer;
        if let Some(moves::Buffered { buttons, dir, .. }) = self.buffer.take() {
            if self.action == Action::Run
                && let Some(l) = moves::find(&book.run.links, buttons, dir, 1)
            {
                self.begin(l.to, axis, true);
                return;
            }
            if lying && self.steps.button(book, buttons, dir).is_none() {
                // Other buttons get up.
                self.steps = Default::default();
                self.set(Action::Idle);
                return;
            }
            if let Some(hand) = self.steps.grab(book, buttons, dir) {
                self.steps = Default::default();
                self.locked = axis;
                self.action = Action::Grab(hand);
                self.frame = 0;
                return;
            }
            if let Action::Side(left) | Action::SideWalk(left) = self.action
                && let Some(l) = moves::find(&book.sidestep[usize::from(left)], buttons, dir, self.frame)
            {
                if self.frame >= l.switch {
                    self.begin(l.to, axis, true);
                    return;
                }
                // Finish the first part of the step.
                self.buffer = queued;
            } else if self.style == 18 && matches!(buttons, 4 | 8) && dir == 32 {
                self.set(Action::Side(buttons == 4));
                return;
            } else if let Some(l) = self.steps.button(book, buttons, dir).or_else(|| moves::opener(book, buttons, dir))
            {
                self.begin(l.to, axis, true);
                // A directional jumping strike with no forward root motion
                // keeps the travel of the jump it interrupted.
                // Up with the button on the same tick has that travel too.
                let takeoff = match dir {
                    _ if takeoff != 0 => takeoff,
                    128 => -1,
                    512 => 1,
                    _ => 0,
                };
                if takeoff != 0 && dir >= 128 {
                    let m = &book.strikes[&l.to];
                    if m.first >= 8 && m.travel.iter().take(usize::from(m.first) + 1).all(|v| v[1] == 0) {
                        self.leap = takeoff;
                        self.lifted = lifted;
                    }
                }
                return;
            }
        }
        let strike = self.steps.step(book, dir, press & (LEFT | RIGHT) != 0, gap, side);
        if !lying && let Some(l) = strike {
            self.begin(l.to, axis, true);
            return;
        }
        if lying {
            if dir >= 128 {
                self.steps = Default::default();
            }
            let walks = matches!(dir, 16 | 64) && self.steps.stance(book).is_some();
            self.set(if walks { Action::Step(dir == 64) } else { Action::Idle });
            return;
        }
        if !guarding && let Some((slot, frame, [_, dz])) = self.steps.motion(book) {
            self.action = Action::Approach(slot);
            self.frame = frame;
            self.pos += axis * (f32::from(dz) * 0.001);
            return;
        }
        if press & (LEFT | RIGHT) != 0 && matches!(dir, 16 | 64) {
            if self.tap.0 == dir && self.tap.1 != 0 {
                self.set(Action::Dash(dir == 64));
                self.tap = (0, 0);
            } else {
                self.tap = (dir, 13);
            }
        }
        if let Action::Dash(f) = self.action
            && self.frame < 13
            && pad & (UP | DOWN) == 0
        {
            self.pos += axis * if f { 0.083 } else { -0.069 };
            return;
        }
        if matches!(self.action, Action::Dash(true) | Action::Run)
            && matches!(dir, 8 | 64 | 512)
            && !guarding
            && (self.runner || self.action == Action::Run || gap > 2.)
        {
            // A long run ends in a stomp or a charge, a short one in a tackle.
            let steps = if self.action == Action::Run { self.frame / RUN_STEP } else { 0 };
            let run = &book.run;
            if steps >= 2 && gap <= 1.8 && self.prey && run.stomp != 0 {
                return self.begin(run.stomp, axis, true);
            }
            if steps >= 2 && gap <= 1.8 && !self.prey && run.ram != 0 {
                return self.begin(run.ram, axis, true);
            }
            if steps == 1
                && gap <= 1.1
                && !self.prey
                && let Some(hand) = run.tackle
            {
                return self.catch(usize::from(hand), axis);
            }
            if gap > 1. {
                self.set(Action::Run);
                self.pos += axis * RUN;
                return;
            }
        }
        // A second vertical press during a sidestep continues around
        // the opponent. Rotate the separation vector to keep the radius.
        if let Action::Side(left) | Action::SideWalk(left) = self.action
            && matches!(dir, 4 | 256)
            && left == ((dir == 256) ^ (side != 0))
            && !guarding
        {
            if matches!(self.action, Action::Side(_)) {
                // The second press continues the step. Restarting its
                // burst can carry a side grab past the opponent's back.
                let elapsed = self.frame.saturating_sub(1);
                self.set(Action::SideWalk(left));
                self.frame = elapsed;
            }
            // Finish the quick step before settling into a walk. Its
            // travel is in metres, so the orbit is faster at close range.
            let travel = match self.frame {
                0..=4 => 0.085,
                5..=9 => 0.068,
                10..=19 => 0.044,
                _ => 0.0185 * gap.clamp(1.85, 2.),
            };
            let angle = (if left { travel } else { -travel }) / gap.max(1.17);
            self.pos += (axis - Vec2::from_angle(angle).rotate(axis)) * gap;
            return;
        }
        if let Action::Side(left) | Action::SideWalk(left) = self.action
            && self.frame <= 20
            && dir == 32
            && !guarding
        {
            // A second tap that is let go at once leaves the quick step to
            // finish. The next press can go on walking from there.
            let elapsed = self.frame;
            self.set(Action::Side(left));
            self.frame = elapsed;
            // Approximate the travel of common clips 2c/2e in 5-frame segments.
            let speed = [0.085, 0.068, 0.019, 0.005][usize::from((self.frame - 1) / 5)];
            self.pos += axis.perp() * if left { -speed } else { speed };
            return;
        }
        if guarding || dir == 2 {
            self.set(Action::Block(dir & 14 != 0));
        } else if dir >= 128 {
            self.set(Action::Jump(match dir {
                128 => -1,
                512 => 1,
                _ => 0,
            }));
            if dir == 256 && press & UP != 0 {
                self.vertical_tap = Some(dir);
            }
        } else if dir == 8 {
            self.set(Action::CrouchWalk);
            self.pos += axis * 0.0145;
        } else if dir == 4 {
            self.set(Action::Block(true));
            if self.frame == 0 && press & DOWN != 0 {
                self.vertical_tap = Some(dir);
            }
        } else if dir == 32
            && let Action::Step(f) = self.action
            && self.frame < book.stride[usize::from(!f)]
        {
            // Even a short tap finishes the step.
            self.pos += axis * pace(book, f, self.frame);
        } else if dir == 32 {
            self.set(Action::Idle);
            if matches!(prior, Action::Attack(_) | Action::Guard(..) | Action::Stun(_, _, false)) {
                self.recovery = Some(prior);
            }
            // Only motion continues. There are no extra attack windows,
            // impulses, or locked frames once the normal cancel is reached.
            match self.recovery {
                Some(Action::Attack(id)) => {
                    let m = &book.strikes[&id];
                    let tick = usize::from(m.end) + usize::from(self.frame);
                    if tick >= m.travel.len() {
                        self.recovery = None;
                        self.frame = 0;
                    } else if self.frame > 0 {
                        let [x, z] = m.travel[tick];
                        self.pos -= (self.locked * f32::from(z) + self.locked.perp() * f32::from(x)) * 0.001;
                    }
                }
                Some(Action::Guard(slot, end, _) | Action::Stun(slot, end, _)) => {
                    let tick = usize::from(end) + usize::from(self.frame);
                    if let Some(&[x, z]) = opponent.reactions.get(&slot).and_then(|c| c.travel.get(tick)) {
                        self.pos -= (self.locked * f32::from(z) + self.locked.perp() * f32::from(x)) * 0.001;
                    } else {
                        self.recovery = None;
                        self.frame = 0;
                    }
                }
                _ => {}
            }
        } else {
            let f = dir == 64;
            self.set(Action::Step(f));
            self.pos += axis * pace(book, f, self.frame);
        }
    }
    // A stance of one's own, like the animals of Lei. It has its own
    // commands, and stays until one of them leads out of it.
    fn pose(&mut self, book: &Book, axis: Vec2, dir: u16, press: u16, gap: f32, side: usize) {
        if let Some(moves::Buffered { buttons, dir, .. }) = self.buffer
            && let Some(hand) = self.steps.hold(book, buttons, dir)
        {
            self.catch(hand, axis);
            return;
        }
        if let Some(moves::Buffered { buttons, dir, .. }) = self.buffer
            && let Some(l) = self.steps.button(book, buttons, dir)
        {
            self.begin(l.to, axis, true);
            return;
        }
        if let Some(l) = self.steps.step(book, dir, press & (LEFT | RIGHT) != 0, gap, side) {
            self.begin(l.to, axis, true);
            return;
        }
        let Some((slot, frame, [x, z])) = self.steps.motion(book).filter(|_| self.steps.posture(book).is_some()) else {
            self.set(Action::Idle);
            return;
        };
        self.set(Action::Approach(slot));
        self.frame = frame;
        self.pos += (axis * f32::from(z) + axis.perp() * f32::from(x)) * 0.001;
    }
    // Reach for a throw out of a move or a stance.
    fn catch(&mut self, hand: usize, axis: Vec2) {
        self.steps = Default::default();
        self.locked = axis;
        self.action = Action::Grab(hand);
        self.sure = false;
        self.frame = 0;
        self.buffer = None;
        self.pending = None;
    }
    // The neck, in millimetres, while in such a stance.
    fn bent(&self, book: &Book) -> Option<i16> {
        let state = self.steps.posture(book).filter(|_| matches!(self.action, Action::Approach(_)))?;
        state.body.get(usize::from(self.frame)).or_else(|| state.body.last()).map(|b| b[0][1])
    }
    // High attacks pass over whoever crouches.
    fn low(&self, book: &Book) -> bool {
        let neck = |bodies: &[crate::book::Body]| bodies.first().map_or(0, |b| b[0][1]);
        let limit = || neck(&book.standing_body).midpoint(neck(&book.crouching_body));
        self.action.low() || self.bent(book).is_some_and(|y| y < limit())
    }
    fn stagger(&mut self, axis: Vec2, r: Reaction, blocked: bool, low: bool) {
        let fall = r.knockdown && !blocked;
        let fallback = match (blocked, low) {
            (true, true) => 0x8269,
            (true, false) => 0x825c,
            (false, true) => 0x82bb,
            _ => 0x8292,
        };
        let slot = if r.motion & (0xc000 | crate::book::CLIP) != 0 {
            r.motion
        } else if fall {
            0x81eb
        } else {
            fallback
        };
        let frames = if r.frames == 0 { if fall { 50 } else { 16 } } else { r.frames.clamp(4, 120) };
        self.steps = moves::Footwork::default();
        self.action = if blocked { Action::Guard(slot, frames, low) } else { Action::Stun(slot, frames, fall) };
        self.locked = axis;
        self.impulse = -axis;
        self.vertical_tap = None;
        self.recovery = None;
        self.contact_pose = None;
        self.stuck = None;
        self.reaction = r;
        self.floor_wait = 0;
        self.auto_rise = false;
        self.frame = 0;
        self.pending = None;
        self.buffer = None;
    }
}

// The damage from which a hit shows the attacker's own effect.
const STRONG: u8 = 21;
#[derive(Clone, Copy)]
pub struct Impact {
    pub drift: Vec2,
    pub point: Vec2,
    pub height: f32,
    pub blocked: bool,
    // The fighter whose effect a strong hit shows.
    pub by: Option<u8>,
    pub age: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Intro(u16),
    Ready(u16),
    Play,
    Result(u16),
}

// The last presses during a throw: the new buttons, all that are held, and the tick.
#[derive(Clone, Copy, Default)]
struct Keys([(u16, u16, u16); 8]);
impl Keys {
    fn press(&mut self, buttons: u16, held: u16, now: u16) {
        if buttons == 0 {
            return;
        }
        let (last, _, at) = self.0[7];
        // The buttons of a chord can arrive on different ticks.
        if last != 0 && now - at < 4 && last & buttons == 0 {
            self.0[7] = (last | buttons, held, at);
        } else {
            self.0.rotate_left(1);
            self.0[7] = (buttons, held, now);
        }
    }
    // A chord also counts when a part of it was already down.
    fn entered(&self, c: &crate::book::Chain, dir: u16) -> bool {
        if c.directions != 0 && c.directions & dir == 0 {
            return false;
        }
        let Some(from) = 8usize.checked_sub(c.keys.len()) else { return false };
        let typed = &self.0[from..];
        typed.iter().zip(&c.keys).all(|(t, k)| t.0 == *k || t.1 == *k)
            && (c.keys.len() < 2 || typed[c.keys.len() - 1].2 - typed[0].2 <= c.ticks)
    }
}
// The travel of the short hop to the front.
const HOP: i8 = 2;
// Metres of a tick of a jump to the front or the back.
fn hop(way: i8) -> f32 {
    match way {
        0 => 0.,
        HOP => 0.0274,
        1.. => 0.041,
        _ => -0.031,
    }
}
// Metres of a tick of walking.
fn pace(book: &Book, forward: bool, tick: u16) -> f32 {
    let [first, rest] = &book.pace[usize::from(!forward)];
    let tick = usize::from(tick);
    let again = tick.checked_sub(first.len()).and_then(|t| rest.get(t % rest.len().max(1)));
    match first.get(tick).or(again) {
        Some(&mm) => f32::from(mm) * 0.001,
        None if forward => 0.024,
        None => -0.0134,
    }
}
// Paired bodies in the plane, seen from the victim.
fn separation([[ax, az], [bx, bz]]: [[i16; 2]; 2]) -> Vec2 {
    Vec2::new(f32::from(az) - f32::from(bz), f32::from(ax) - f32::from(bx)).normalize_or(Vec2::X)
}

#[derive(Clone, Copy)]
pub struct Pair {
    pub attacker: usize,
    pub hand: usize,
    pub axis: Vec2,
    camera: Vec2,
    turn: f32,
    swap: bool,
    origin: Vec2,
    pub frame: u16,
    clock: u16,
    // Those of the attacker and of the victim.
    keys: [Keys; 2],
    held: [u16; 2],
    // The next throw and the tick it begins.
    go: Option<(u16, u16)>,
    escaping: bool,
    // The side the victim covers under a mount.
    guard: u8,
}
// Advance tracking on simulation ticks. Replays and skipped draws must
// see the same pan and zoom as the live fight.
#[derive(Clone, Copy)]
struct Tracking {
    mid: Vec2,
    width: f32,
    right: Vec2,
    heading: Vec2,
    orbit: bool,
    sweep: u8,
    rise: f32,
    distance: f32,
    height: f32,
    pitch: f32,
}

pub(crate) struct Posed<'a> {
    pub slot: u16,
    pub frame: u16,
    pub looped: bool,
    pub receiving: bool,
    pub facing: Vec2,
    // The other's motion bank moves whoever is held or staggered by it.
    pub victim: Option<&'a [ok_tekken5_converter::motion::Frame]>,
}

#[derive(Clone)]
pub struct Fight {
    jump_heights: [std::sync::OnceLock<Vec<f32>>; 2],
    tracking: Option<Tracking>,
    pub ranked: Option<Box<ranked::Ranked>>,
    pub menu: ranked::Menu,
    pub controls: [ranked::Settings; 2],
    pub poses: [crate::arcade::Poses; 2],
    pub training: Training,
    pub drill: Drill,
    pub totals: [u32; 2],
    pub difficulty: u8,
    pub goal: u8,
    pub pair: Option<Pair>,
    swapped: bool,
    // Last displayed direction and tick for a camera that is still
    // moving after the fighters regain independent control.
    settle: Option<(Vec2, u32)>,
    pub mode: Mode,
    pub players: [Player; 2],
    pub wins: [u8; 2],
    pub phase: Phase,
    pub time: u16,
    pub paused: bool,
    pub impact: Option<Impact>,
    // Last hit into a wall and a bit for each broken prop of the arena.
    pub thud: Option<walls::Thud>,
    pub broken: u32,
    // The same for those that took the first of two hits.
    pub cracked: u32,
    // Practice labels remain at the contact point after the spark fades.
    pub marks: [Option<(Impact, u8)>; 4],
    pub round: u16,
    pub ticks: u32,
    previous: [u16; 2],
    // Ticks until the opponent of a lesson leaves the ground.
    pub(crate) launched: u16,
    demo_attack: Option<(u32, u16)>,
    // The command on show.
    lesson: Option<usize>,
    freeze: u8,
    quiet: u16,
    seed: u32,
    // What the styles come from. None: everybody has the moves of the disc.
    pub luck: Option<u32>,
    cpu: [u16; 2],
    think: [u8; 2],
    pub data: Arc<Combat>,
    pub arena: usize,
    pub list: Option<usize>,
    pub selected: [usize; 2],
    pub playback: Option<(usize, usize, u8)>,
    // How the demonstration of a fighter's command went.
    pub verdict: Option<(usize, usize, &'static str)>,
    // Park the paused session while the recording runs in isolation.
    saved: Option<Box<Fight>>,
    finish_delay: u8,
    // Two of four fighters. The melee keeps the bodies near the origin.
    melee: bool,
    // The target faces somebody else and cannot guard.
    exposed: bool,
    // The wall beside the body in a place that is not a ring.
    beside: Option<(Vec2, Vec2)>,
}
#[derive(PartialEq, Eq, Debug)]
pub enum Event {
    None,
    Hit,
    Guard,
    Round,
    Finish(usize),
    Continue,
    Leave,
    Select,
}

const WALL_RADIUS: f32 = 0.28;

// The enclosed MHO rings are convex. Their inward planes meet at corners
// even where two mesh pieces have a small seam. Project the *destination*
// into their intersection so no amount of travel can skip a boundary.
// A grip uses the innermost constraint of both roots, once per plane.
// Find the closest feasible shift. Alternately pushing along each normal
// lets a long knockback slide past the nearest corner on a bevelled ring.
fn wall_shift(points: &[Vec2], walls: &[crate::book::Wall]) -> Vec2 {
    let plane = |wall: &crate::book::Wall| {
        let n = Vec2::from(wall.normal);
        let a = Vec2::from(wall.a);
        let depth = points.iter().map(|p| WALL_RADIUS - (*p - a).dot(n)).fold(f32::NEG_INFINITY, f32::max);
        (n, depth)
    };
    if !walls.iter().any(|w| plane(w).1 > 1e-6) {
        return Vec2::ZERO;
    }
    let mut best = None;
    // The nearest point lies on a face or at one of its two ends.
    // Intersect each face with all the other inward half-planes, then
    // clamp the perpendicular projection to the remaining interval.
    for w in walls {
        let (normal, depth) = plane(w);
        if depth <= 0. {
            continue;
        }
        let base = normal * (depth / normal.length_squared());
        let tangent = normal.perp();
        let (mut lo, mut hi) = (f32::NEG_INFINITY, f32::INFINITY);
        for other in walls {
            let (n, d) = plane(other);
            let along = tangent.dot(n);
            let gap = d - base.dot(n);
            if along.abs() < 1e-6 {
                if gap > 1e-5 {
                    lo = f32::INFINITY;
                    hi = f32::NEG_INFINITY;
                    break;
                }
            } else if along > 0. {
                lo = lo.max(gap / along);
            } else {
                hi = hi.min(gap / along);
            }
        }
        if lo <= hi {
            let candidate = base + tangent * 0f32.clamp(lo, hi);
            if best.is_none_or(|b: Vec2| candidate.length_squared() < b.length_squared()) {
                best = Some(candidate);
            }
        }
    }
    best.unwrap_or_default()
}

/// Where player two starts.
// USA opening axes. The Pirate's Cove crane looks straight down
// on a diagonal grid and settles with the ship behind player two.
fn opening(arena: usize) -> Vec2 {
    match arena {
        5 => Vec2::Y,
        6 => Vec2::from_angle(std::f32::consts::FRAC_PI_4),
        _ => Vec2::X,
    }
}

/// Play the recording of a command and see whether every press took effect.
pub fn judge(data: &Arc<Combat>, who: usize, row: usize) -> &'static str {
    let c = &data.fighters[who].commands[row];
    let guess = moves::status(&data.fighters[who], c);
    if matches!(guess, "Throw input" | "Directional inputs only") {
        return guess;
    }
    let mut f = Fight::new(Mode::Practice, [who, (who + 1) % data.fighters.len().min(33)], data.clone(), 0);
    f.paused = true;
    f.list = Some(row);
    f.tick(&Input { keys: vec![(0, Key::Start)], ..Default::default() });
    for _ in 0..c.demo().pads.iter().map(|&(_, n)| usize::from(n)).sum::<usize>() * 8 + 240 {
        f.tick(&Input::default());
        if f.playback.is_none() && f.pair.is_none() && f.players[0].action == Action::Idle {
            break;
        }
    }
    if f.players[0].missed == 0 { "Button sequence mapped" } else { "Partial input support" }
}

impl Fight {
    pub fn new(mode: Mode, ids: [usize; 2], data: Arc<Combat>, arena: usize) -> Self {
        let origin = opening(arena);
        let mut players = [
            Player { by: ids[1], ..Player::new(ids[0], -origin) },
            Player { by: ids[0], ..Player::new(ids[1], origin) },
        ];
        // The demonstrations in Practice begin on the feet.
        if mode != Mode::Practice {
            for p in &mut players {
                if let Some(book) = data.fighters.get(p.fighter) {
                    p.settle_down(book);
                }
            }
        }
        Self {
            ranked: None,
            menu: ranked::Menu::default(),
            controls: [ranked::Settings::new(1); 2],
            poses: Default::default(),
            mode,
            players,
            difficulty: 1,
            goal: 2,
            training: Training::default(),
            drill: if mode == Mode::Practice { Drill::new(&data.fighters[ids[1]].commands) } else { Drill::default() },
            totals: [0; 2],
            phase: if mode == Mode::Practice { Phase::Play } else { Phase::Ready(READY) },
            wins: [0; 2],
            time: CLOCK,
            paused: false,
            previous: [0; 2],
            launched: 0,
            demo_attack: None,
            lesson: None,
            freeze: 0,
            impact: None,
            thud: None,
            broken: 0,
            cracked: 0,
            marks: [None; 4],
            round: 1,
            ticks: 0,
            quiet: 0,
            seed: 9029,
            luck: None,
            cpu: [0; 2],
            think: [0; 2],
            data,
            arena,
            list: None,
            selected: [0; 2],
            playback: None,
            verdict: None,
            saved: None,
            finish_delay: 0,
            melee: false,
            exposed: false,
            beside: None,
            pair: None,
            swapped: false,
            settle: None,
            jump_heights: Default::default(),
            tracking: None,
        }
    }
    /// Draws the styles of a fighter who copies others.
    pub fn draw(&mut self, luck: u32) {
        self.luck = Some(luck);
        self.restyle();
    }
    // The style of this round.
    fn restyle(&mut self) {
        let old = self.players.map(|p| p.style);
        for (i, p) in self.players.iter_mut().enumerate() {
            p.style = mimic::style(p.fighter, self.luck, self.round, i);
        }
        let new = self.players.map(|p| p.style);
        if new == old {
            return;
        }
        for (i, p) in self.players.iter_mut().enumerate() {
            p.by = new[1 - i];
            if new[i] != old[i] && self.mode != Mode::Practice {
                p.settle_down(&self.data.fighters[new[i]]);
            }
        }
        if self.mode == Mode::Practice {
            self.drill = Drill::new(&self.data.fighters[new[1]].commands);
        }
    }
    pub fn reseed(&mut self, seed: u32) {
        self.seed ^= seed;
    }
    pub fn entrance(&self) -> Option<(usize, u16)> {
        match self.phase {
            Phase::Intro(n) => {
                let span = self.intro_span(0);
                Some(if n < span { (0, n) } else { (1, n - span) })
            }
            _ => None,
        }
    }
    pub fn book(&self, i: usize) -> &Book {
        &self.data.fighters[self.players[i].style]
    }
    // The move list that the reaction of this player comes from.
    pub fn source(&self, i: usize) -> &Book {
        &self.data.fighters[self.players[i].by]
    }
    fn fresh(&self) -> Self {
        let mut next = Self::new(self.mode, self.players.map(|p| p.fighter), self.data.clone(), self.arena);
        next.training = self.training;
        next.controls = self.controls;
        next.difficulty = self.difficulty;
        next.goal = self.goal;
        next.luck = self.luck;
        next.restyle();
        next
    }
    /// What a player shows now, before a cutscene has its say.
    pub(crate) fn posed(&self, i: usize) -> Result<Posed<'_>> {
        let (p, book) = (&self.players[i], self.book(i));
        let other = &self.data.fighters[p.origin()];
        let (slot, mut frame, receiving) = p.motion(book);
        if p.action == Action::ProneRise && slot == 0x81b7 {
            frame = frame.saturating_sub(5);
        }
        let still = matches!(
            p.action,
            Action::Idle | Action::Step(_) | Action::Block(_) | Action::CrouchWalk | Action::SideWalk(_)
        );
        let mut shown = Posed {
            slot,
            frame,
            looped: still && !p.recovering() && self.pair.is_none(),
            receiving: receiving && matches!(p.action, Action::Guard(..) | Action::Stun(..)) && p.frame > 0,
            facing: p.facing(if i == 0 { self.axis() } else { -self.axis() }),
            victim: None,
        };
        if let Some(pair) = self.pair {
            let t = &self.book(pair.attacker).throws[pair.hand];
            shown.facing = pair.axis;
            if i == pair.attacker {
                shown.slot = t.attacker;
            } else {
                (shown.slot, shown.victim) = (0xffff, Some(t.victim.as_slice()));
            }
        } else if let Action::Ground(Landing::Throw(hand)) = p.action
            && slot == 0xffff
        {
            shown.victim = Some(&other.throws[hand].victim);
        } else if receiving && slot & 0xc000 == 0x4000 {
            shown.victim = Some(&other.reactions.get(&slot).context("Missing target reaction")?.frames);
        }
        Ok(shown)
    }
    pub fn axis(&self) -> Vec2 {
        (self.players[1].pos - self.players[0].pos).normalize_or(Vec2::X)
    }
    // A throw can leave the attacker on the opposite side. Keep input
    // direction relative to the screen, independent of player number.
    fn side(&self, i: usize) -> usize {
        i ^ usize::from(self.swapped)
    }
    pub fn ready_ticks(&self) -> u16 {
        if self.ranked.is_some() { ranked::READY_TICKS } else { READY }
    }
    pub fn framing(&self) -> (Vec2, f32) {
        let [a, b] = self.players.map(|p| p.pos);
        self.tracking.map_or(((a + b) * 0.5, a.distance(b)), |t| (t.mid, t.width))
    }

    // Sample the same common motion as the skeleton. Only the heights
    // are needed by the simulation, including on ticks with no draw.
    fn jump_height(&self, short: bool, frame: u16) -> Option<f32> {
        self.jump_heights[usize::from(short)]
            .get_or_init(|| {
                let Ok(bank) = ok_tekken5_converter::motion::Bank::parse(&self.data.common) else { return vec![] };
                let Some(&offset) = bank.offsets.get(if short { 0x219 } else { 0x13f }) else { return vec![] };
                bank.decode(offset).unwrap_or_default().iter().map(|pose| pose[0][1] + pose[1][1]).collect()
            })
            .get(usize::from(frame))
            .copied()
    }

    fn track_camera(&mut self) {
        if self.pair.is_some() {
            self.tracking = None;
            return;
        }
        let [a, b] = self.players.map(|p| p.pos);
        let mid = (a + b) * 0.5;
        let width = a.distance(b);
        let axis = if self.swapped { -self.axis() } else { self.axis() };
        let last = self.tracking.unwrap_or(Tracking {
            mid,
            width,
            right: axis,
            heading: axis,
            orbit: false,
            sweep: 0,
            rise: 0.,
            height: 1.14,
            pitch: 0.04,
            distance: Self::camera_distance(width),
        });
        // A single sidestep recentres. A sustained walk lets the
        // fighters turn about 25 degrees off square before following,
        // and holds that composition when they stop.
        let walking = self.players.iter().find(|p| matches!(p.action, Action::SideWalk(_)));
        let idle = self.players.iter().all(|p| p.action == Action::Idle && !p.recovering());
        let stepping = self.players.iter().any(|p| matches!(p.action, Action::Side(_)));
        let orbit = walking.map_or((last.orbit && idle) || (stepping && width < 1.5), |p| width < 1.5 || p.frame >= 24);
        let margin = if orbit {
            25_f32.to_radians()
        } else if idle || walking.is_some() || stepping {
            0.
        } else {
            0.32
        };
        let offset = axis.angle_to(last.heading).clamp(-margin, margin);
        let heading = Vec2::from_angle(offset).rotate(axis);
        let turn = last.right.angle_to(heading);
        let right = Vec2::from_angle((turn * 0.10).clamp(-0.025, 0.025)).rotate(last.right);
        // Rise during the initial sweep, then descend more slowly.
        let sweep = if orbit && (last.sweep > 0 || walking.is_some() && offset.abs() >= margin) {
            last.sweep.saturating_add(1)
        } else {
            0
        };
        let rise = if (1..=48).contains(&sweep) {
            let lift = (0.54 / width.max(1.)).min(0.40);
            last.rise + (lift - last.rise) * 0.055
        } else {
            (last.rise - 0.005).max(0.)
        };
        let span = (b - a).dot(right).abs();
        let distance = Self::camera_distance(span);
        // Track the height of the attacking and receiving clips. Stop
        // following the hips down once a fighter is lying on the ground.
        let heights = [0, 1].map(|i| {
            let p = &self.players[i];
            let frame = usize::from(p.frame.saturating_sub(1));
            if let Action::Jump(way) = p.action {
                return self.jump_height(way == HOP, p.frame).unwrap_or(1040.) * 0.001;
            }
            let y = match p.action {
                Action::Block(true) | Action::CrouchWalk | Action::Side(_) => Some(965),
                Action::SideWalk(_) if p.frame < 16 => Some(965),
                Action::SideWalk(_) => Some(1080),
                Action::Attack(id) => self.book(i).strikes[&id].body.get(frame).map(|pose| pose[3][1]),
                Action::Stun(slot, ..) | Action::Guard(slot, ..) => {
                    let y = self.source(i).reactions.get(&slot).and_then(|r| r.heights.get(frame).copied());
                    let raise = (p.raise() * 1000.) as i16;
                    if p.stuck.is_some() { Some(y.unwrap_or(0) + raise) } else { y }
                }
                Action::Ground(_) | Action::Rise | Action::ProneRise => Some(960),
                _ => None,
            };
            f32::from(y.unwrap_or(1040)) * 0.001
        });
        let aim = 0.1 + 0.5 * (heights[0].max(0.965) + heights[1].max(0.965));
        let height = last.height + (aim - last.height) * 0.10;
        // Pitch catches up at half the aim rate. Preserve it through
        // landing instead of snapping level when the jump clip ends.
        let pitch = last.pitch + ((height - 1.10).max(0.03) - last.pitch) * 0.05;
        self.tracking = Some(Tracking {
            mid: last.mid.lerp(mid, 0.10),
            width: last.width + (width - last.width) * 0.10,
            distance: last.distance + (distance - last.distance) * 0.10,
            height,
            pitch,
            rise,
            orbit,
            sweep,
            heading,
            right,
        });
    }
    fn camera_distance(width: f32) -> f32 {
        4.2 + 0.94 * (width - 2.35).max(0.)
    }
    pub fn camera(&self) -> (f32, f32, f32) {
        let (radius, height, eye) = self.tracking.map_or_else(
            || (Self::camera_distance(self.framing().1), 1.14, 1.10),
            |c| (c.distance, c.height, c.height - c.pitch + c.rise),
        );
        let vertical = height - eye;
        ((radius * radius - vertical * vertical).max(0.).sqrt(), height, eye)
    }
    pub fn marker(&self, h: Impact, aspect: f32) -> (f32, f32) {
        // Apply the same pan, zoom and perspective as the fight view. The
        // overlay stretches from 4:3 to the screen. The lens keeps its vertical
        // angle on a wider one and its horizontal angle on a narrower one.
        let stretch = aspect.max(0.01) / (4. / 3.);
        let (distance, height, eye) = self.camera();
        let axis = self.screen_axis();
        let delta = h.point - self.framing().0;
        let ray = Vec2::new(distance, height - eye).normalize_or(Vec2::X);
        let point = Vec2::new(distance - delta.dot(axis.perp()), h.height - eye);
        let depth = ray.dot(point).max(0.5);
        let scale = 640. / ((FIGHT_FOV.to_radians() * 0.5).tan() * depth);
        let (x, y) = (scale / stretch.max(1.), scale * stretch.min(1.));
        (640. + delta.dot(axis) * x, 480. - ray.perp().dot(point) * y)
    }

    pub fn screen_axis(&self) -> Vec2 {
        if let Some(p) = self.pair {
            let t = &self.book(p.attacker).throws[p.hand];
            // Keep the grip side-on during a lift. Swing behind the
            // landing as the last impact separates the players.
            let end = t.path.len() as f32;
            let release = t.hits.iter().map(|&(frame, _)| f32::from(frame)).fold(0., f32::max);
            let now = f32::from(p.frame);
            let ease = |from: f32, until: f32| {
                let u = ((now - from) / (until - from).max(1.)).clamp(0., 1.);
                u * u * (3. - 2. * u)
            };
            // Live USA captures in Moonlit Wilderness. The kick starts
            // panning at the catch. The lift has a small counter-turn
            // before the camera swings through on release.
            let angle = match t.camera {
                Some(207) => {
                    // First 18 ticks on the grip. In the capture the
                    // camera has turned 0.42 rad by tick 40 and 1.76 by
                    // tick 108. Scale the pan to the live landing axis.
                    let pan = ((now - 20.) / (end - 30.).max(1.)).clamp(0., 1.);
                    p.turn * pan + 0.047 * (ease(0., 18.) - ease(18., 32.))
                }
                Some(204) => {
                    let grip = 0.13 * (ease(0., 22.) - ease(42., 62.));
                    grip + p.turn * ease(release + 4., release + 40.)
                }
                _ => {
                    let start = (release - 5.).min(end - 19.).max(0.);
                    p.turn * ease(start, end.min(start + 32.))
                }
            };
            return Vec2::from_angle(angle).rotate(p.camera);
        }
        let axis = self.tracking.map_or_else(|| if self.swapped { -self.axis() } else { self.axis() }, |t| t.right);
        if let Some((from, tick)) = self.settle {
            let age = self.ticks.wrapping_sub(tick);
            if age < 30 {
                let remaining = (1. - age as f32 / 30.).powi(2);
                return Vec2::from_angle(axis.angle_to(from) * remaining).rotate(axis);
            }
        }
        axis
    }
    pub fn winner(&self) -> Option<usize> {
        let [a, b] = self.players.map(|p| p.hp);
        (a != b).then_some(usize::from(a < b))
    }
    pub fn finished(&self) -> bool {
        self.wins.contains(&self.goal)
    }
    // The CPU goes on with a throw, or gets out of one, more often the harder it is.
    fn throw_pad(&self, pair: Pair, i: usize) -> Option<u16> {
        let t = &self.book(pair.attacker).throws[pair.hand];
        let attacks = i == pair.attacker;
        let chains = if attacks { &t.next } else { &t.escapes };
        let r = (self.seed >> 16) as usize + pair.hand * 37 + i * 11;
        let skill = 20 + usize::from(self.difficulty) * 20;
        let picked = chains.get(r % chains.len().max(1)).filter(|_| r % 100 < skill);
        let Some(chain) = picked else { return (!chains.is_empty()).then_some(0) };
        let n = pair.frame.checked_sub(chain.first.max(4))?;
        Some(if n % 6 < 2 { chain.keys.get(usize::from(n / 6)).copied().unwrap_or(0) } else { 0 })
    }
    fn ai(&mut self, i: usize) -> u16 {
        if let Some(pad) = self.pair.and_then(|pair| self.throw_pad(pair, i)) {
            return pad;
        }
        if self.think[i] > 0 {
            self.think[i] -= 1;
            return self.cpu[i];
        }
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        let r = (self.seed >> 16) % 100;
        let [a, b] = [self.players[i], self.players[1 - i]];
        let gap = a.pos.distance(b.pos);
        let approach = if self.side(i) == 0 { RIGHT } else { LEFT };
        let back = if self.side(i) == 0 { LEFT } else { RIGHT };
        self.think[i] = 8 - self.difficulty * 2 + (r % 7) as u8;
        self.cpu[i] = if let Action::Attack(id) = a.action {
            let m = &self.book(i).strikes[&id];
            if let Some(l) = m.links.first()
                && a.frame <= l.last
                && r < 48 + u32::from(self.difficulty) * 12
            {
                if self.previous[i] & l.buttons != 0 {
                    0
                } else {
                    l.buttons | if l.directions & 14 != 0 { DOWN } else { 0 }
                }
            } else {
                0
            }
        } else if let Some(state) = a.steps.posture(self.book(i)) {
            // Strike out of the stance, or leave it.
            let leave = a.steps.leave(self.book(i)).unwrap_or(4);
            let pad = |mask: u16| {
                (if mask & 0x92 != 0 && mask & 0x24 == 0 { back } else { 0 })
                    | (if mask & 0x248 != 0 && mask & 0x24 == 0 { approach } else { 0 })
                    | (if mask & 14 != 0 && mask & 0x20 == 0 { DOWN } else { 0 })
                    | (if mask & 0x380 != 0 && mask & 0x20 == 0 { UP } else { 0 })
            };
            match state.attacks.get(self.seed as usize % state.attacks.len().max(1)) {
                Some(l) if gap < 2. && r < 60 && self.previous[i] & 15 == 0 => {
                    l.buttons | if l.directions == 0 { 0 } else { pad(l.directions) }
                }
                _ => pad(leave),
            }
        } else if gap > 1.68 {
            approach
        } else if let Action::Attack(id) = b.action
            && r < 22 + u32::from(self.difficulty) * 12
        {
            back | if self.book(1 - i).strikes[&id].level == 1 && r < 27 { DOWN } else { 0 }
        } else {
            match r {
                0..=3 if gap < 1.3 => 5,
                4..=8 => approach,
                9..=16 => back,
                17..=23 => UP,
                24..=30 => TARGET,
                31..=47 => 1,
                48..=55 => 2,
                56..=65 => DOWN | approach | 2,
                66..=72 => 4,
                73..=85 => DOWN | 8,
                86..=92 => approach | 3,
                _ => 8,
            }
        };
        self.cpu[i]
    }
    // The USA game checks separate balls around the neck, elbows, hips,
    // knees and ankles. A close kick can push the attacker back before
    // the striking foot arrives. The displacement affects the next pose.
    fn crowding(&self) -> Vec2 {
        let axis = self.axis();
        let [a, b] = &self.players;
        if a.pos.distance_squared(b.pos) > 4.
            || !matches!(a.action, Action::Attack(_)) && !matches!(b.action, Action::Attack(_))
        {
            return Vec2::ZERO;
        }
        let points = |p: &Player, book: &Book, opposite: &Book, dir: Vec2| {
            let pose = |frames: &[crate::book::Body]| frames.get(usize::from(p.frame) % frames.len().max(1)).copied();
            let mut radii = BALLS;
            let body = match p.action {
                Action::Attack(id) => {
                    let m = &book.strikes[&id];
                    if m.first > 0 {
                        radii[1..3].fill(0.);
                    } else if !m.steps.is_empty() {
                        // The returning foot crosses the opponent's shin
                        // when a stance dash stops at close range. Let
                        // the upper bodies set the gap through that step.
                        radii[4..].fill(0.);
                    }
                    for (i, r) in radii.iter_mut().enumerate() {
                        if m.disabled & (1 << i) != 0 {
                            *r = 0.;
                        }
                    }
                    m.body.get(usize::from(p.frame.checked_sub(1)?)).copied()?
                }
                Action::Stun(slot, ..) | Action::Guard(slot, ..) if p.frame > 0 => {
                    radii[6..].fill(0.);
                    *opposite.reactions.get(&slot)?.body.get(usize::from(p.frame - 1))?
                }
                Action::Guard(..) | Action::Stun(..) => pose(&book.standing_body)?,
                Action::Block(true) | Action::CrouchWalk => pose(&book.crouching_body)?,
                Action::Idle | Action::Block(false) | Action::Step(_) => pose(p.steps.body(book))?,
                Action::Approach(_) if p.steps.posture(book).is_some() => pose(p.steps.body(book))?,
                _ => return None,
            };
            let face = p.facing(dir);
            Some(
                body.map(|v| {
                    let [x, y, z] = v.map(f32::from);
                    let pos = p.pos * 1000. + face * z - face.perp() * x;
                    glam::Vec3::new(pos.x, y, pos.y)
                })
                .into_iter()
                .zip(radii),
            )
        };
        let Some(left) = points(a, self.book(0), self.source(0), axis) else { return Vec2::ZERO };
        let Some(right) = points(b, self.book(1), self.source(1), -axis) else { return Vec2::ZERO };
        let mut overlap = 0_f32;
        // A head kick can still overlap the first flinch pose. The
        // receiver already has its own impulse. Clear the striking
        // foot along the fight axis instead of splitting a radial push.
        let first_flinch = |p: &Player| matches!(p.action, Action::Stun(_, _, false)) && p.frame == 1;
        let attack = |p: &Player| match p.action {
            Action::Attack(id) => self.data.fighters[p.style].strikes[&id].level == 5,
            _ => false,
        };
        let high = first_flinch(a) && attack(b) || first_flinch(b) && attack(a);
        for (i, (x, r)) in left.enumerate().filter(|(_, (_, r))| *r > 0.) {
            for (j, (y, s)) in right.clone().enumerate().filter(|(_, (_, s))| *s > 0.) {
                let diff = y - x;
                if diff.length_squared() < (r + s) * (r + s) {
                    let heel = high && matches!((i, j), (6 | 7, 0) | (0, 6 | 7));
                    let separation = if heel {
                        2. * (r + s - Vec2::new(diff.x, diff.z).dot(axis).abs())
                    } else {
                        r + s - diff.length()
                    };
                    overlap = overlap.max(separation);
                }
            }
        }
        let push = match (a.action, b.action) {
            (Action::Attack(_) | Action::Grab(_), Action::Idle) if a.locked.dot(axis) > 0. => a.locked,
            (Action::Idle, Action::Attack(_) | Action::Grab(_)) if b.locked.dot(-axis) > 0. => -b.locked,
            _ => axis,
        };
        push * overlap.min(260.) * 0.0005
    }
    pub fn space(&mut self) {
        let walls = if self.saved.is_some() { &[][..] } else { self.data.arenas[self.arena].as_slice() };
        let fallback = self.axis();
        let [a, b] = &mut self.players;
        let limit = |p| p + wall_shift(&[p], walls);
        a.pos = limit(a.pos);
        b.pos = limit(b.pos);
        for _ in 0..6 {
            let delta = b.pos - a.pos;
            let gap = delta.length();
            let correction = gap.clamp(GAP, 6.4) - gap;
            if correction.abs() < 0.0001 {
                break;
            }
            let axis = delta.normalize_or(fallback);
            // A rushing grab drives a standing opponent back instead of
            // sliding around the body.
            let axis = match (a.action, b.action) {
                (Action::Grab(_), Action::Idle) if a.locked.dot(axis) > 0.5 => a.locked,
                (Action::Idle, Action::Grab(_)) if b.locked.dot(-axis) > 0.5 => -b.locked,
                _ => axis,
            };
            let half = axis * (correction * 0.5);
            let left = limit(a.pos - half);
            let right = limit(b.pos + half);
            // Transfer any blocked part of the push to the free fighter.
            let blocked = ((left - a.pos) + (right - b.pos)).dot(axis);
            a.pos = limit(left + axis * blocked.min(0.));
            b.pos = limit(right + axis * blocked.max(0.));
        }
        // Infinite stages scroll with the fighters. Keep the scenery close to the origin.
        if walls.is_empty() && !self.melee {
            let mid = (a.pos + b.pos) * 0.5;
            let scroll = mid - mid.clamp_length_max(3.);
            if let Some(t) = &mut self.tracking {
                t.mid -= scroll;
            }
            a.pos -= scroll;
            b.pos -= scroll;
            if let Some(h) = &mut self.impact {
                h.point -= scroll;
            }
            for (h, _) in self.marks.iter_mut().flatten() {
                h.point -= scroll;
            }
        }
    }
    // Move two overlapping bodies apart by half the overlap each.
    fn uncross(&mut self, prior: &[Player; 2]) {
        let correction = self.crowding();
        // The sideways leg flinch can leave the planted feet crossed
        // after the first impulse. Move the receiver clear as well
        // as clearing the attacking foot on the following tick.
        let leg = prior.iter().any(|p| matches!(p.action, Action::Stun(0x82bb, _, false)) && p.frame == 1);
        for (p, dir) in self.players.iter_mut().zip([-1., 1.]) {
            let shift = if leg {
                correction * if matches!(p.action, Action::Attack(_)) { 2. } else { 1. }
            } else if matches!(p.action, Action::Stun(..) | Action::Guard(..)) {
                Vec2::ZERO
            } else if matches!(p.action, Action::Idle | Action::Step(_) | Action::Block(_)) {
                correction.clamp_length_max(0.035)
            } else {
                correction
            };
            p.pos += shift * dir;
        }
    }
    // One tick of player I's own movement. PRIOR holds both players before
    // this tick and AXIS points from the first to the second.
    fn step(&mut self, i: usize, pad: u16, press: u16, prior: &[Player; 2], axis: Vec2) {
        let opponent = &self.data.fighters[self.players[i].by];
        let side = self.side(i);
        let roll = self.quick_roll(i, pad);
        let down = matches!(self.players[i].action, Action::Ground(_)) && pad & 15 != 0;
        self.players[i].head = if down { self.head(i) } else { None };
        self.players[i].prey = matches!(prior[1 - i].action, Action::Ground(_));
        let dummy_rolls = self.mode == Mode::Practice && i == 1 && matches!(self.training.dummy, 6 | 7);
        let neutral_dummy = self.mode == Mode::Practice
            && i == 1
            && self.training.mode == PracticeMode::Freestyle
            && self.training.dummy == 0
            && self.saved.is_none()
            && pad == 0;
        let p = &mut self.players[i];
        // A stationary opponent takes time to realign. Use the
        // previous tick for both sides so player order is irrelevant.
        let face = if i == 0 { axis } else { -axis };
        if p.action != Action::Idle || pad != 0 {
            p.turn_delay = 0;
        } else if matches!(prior[1 - i].action, Action::Attack(_)) {
            if p.turn_delay == 0 {
                p.locked = face;
            }
            p.turn_delay = 2;
        } else if matches!(prior[1 - i].action, Action::Side(_) | Action::SideWalk(_)) {
            if p.turn_delay == 0 {
                p.locked = face;
            }
            p.turn_delay = 26;
        } else {
            p.turn_delay = p.turn_delay.saturating_sub(1);
        }
        if let Action::Ground(Landing::Throw(hand)) = p.action
            && self.ranked.is_none()
            && usize::from(p.frame) + 1 >= opponent.throws[hand].victim.len()
            && pad & 15 == 0
        {
            // The neutral Practice dummy holds the last key
            // for about 22 ticks. A recorded input can wake it
            // immediately. Arcade waits for a wake-up command.
            if self.mode == Mode::Practice
                && i == 1
                && pad == 0
                && usize::from(p.frame) + 1 < opponent.throws[hand].victim.len() + 22
            {
                p.frame += 1;
                p.decay();
                p.buffer = None;
            } else {
                p.rise_from_floor(opponent);
            }
            return;
        }
        p.advance(&self.data.fighters[p.style], opponent, pad, press, prior[1 - i].pos - prior[i].pos, side);
        // A connected string turns to follow a staggered receiver
        // while keeping its authored footwork on the takeoff axis.
        // Stop tracking once the opponent can sidestep again.
        if matches!(p.action, Action::Attack(_))
            && !p.connected
            && p.string_hit
            && matches!(prior[1 - i].action, Action::Stun(_, _, false))
            && p.locked.dot(face) > 0.
        {
            p.aim = Some(face);
        }
        let tap = if neutral_dummy { None } else { roll.filter(|_| dummy_rolls || press & 15 != 0) };
        p.wall_roll(tap);
        if !matches!(p.action, Action::Stun(..) | Action::Ground(_)) {
            p.walled = false;
            p.stuck = None;
        }
        if matches!(p.action, Action::Rise | Action::ProneRise) && p.frame == 0 {
            if let Some(left) = roll {
                p.set(Action::Roll(left));
            } else if (self.ranked.is_some() || neutral_dummy)
                && pad & (LEFT | RIGHT | UP | TARGET) == 0
                && let Action::Stun(slot, duration, true) = prior[i].action
            {
                p.action = Action::Ground(Landing::Hit(slot));
                p.stuck = prior[i].stuck;
                p.frame = duration;
                p.floor_wait = if neutral_dummy { if p.reaction.prone { 20 } else { 21 } } else { 0 };
                p.buffer = None;
            }
        }
    }
    fn contact(&mut self) -> Event {
        let before = self.players;
        let mut sound = Event::None;
        for i in 0..2 {
            match self.strike(i, &before) {
                Event::Hit => sound = Event::Hit,
                Event::Guard if sound != Event::Hit => sound = Event::Guard,
                _ => {}
            }
        }
        sound
    }
    // The attack of player I against the state before this tick's contacts.
    fn strike(&mut self, i: usize, before: &[Player; 2]) -> Event {
        let j = 1 - i;
        let (mut a, b) = (before[i], before[j]);
        a.locked = a.aim.unwrap_or(a.locked);
        let Action::Attack(id) = a.action else { return Event::None };
        let m = &self.data.fighters[a.style].strikes[&id];
        let air = b.airborne(self.source(j));
        // Only a strike with a reaction on the floor reaches a landed body.
        let landed = b.landed(self.source(j)) && m.grounded[usize::from(b.prone(self.source(j)))].motion != 0;
        if a.connected
            || m.first == 0
            || !(m.first..=m.last).contains(&a.frame)
            || matches!(b.action, Action::Roll(_))
            || (matches!(b.action, Action::Stun(_, _, true)) && !air && !landed)
            || (m.level == 1 && air)
            || matches!(b.action, Action::Rise | Action::ProneRise) && b.frame < 12
        {
            return Event::None;
        }
        let delta = b.pos - a.pos;
        let delta = if matches!(b.action, Action::Ground(_)) { self.floor_gap(j, delta) } else { delta };
        let Some(height) = connects(&a, m, delta, air)
            .or_else(|| reaches_body(self.book(j), &a, &b, m))
            .or_else(|| reaches_reaction(&self.data, &a, &b, m))
        else {
            return Event::None;
        };
        let lying = b.lying(self.book(j));
        let grounded = lying || landed || matches!(b.action, Action::Ground(_));
        // A prone target has no standing hurt volume. Use the sampled
        // hand or foot height to reject attacks that pass overhead.
        // The joint of a stamping foot or a falling fist is higher.
        let limit =
            if m.level == 1 && m.grounded[usize::from(b.prone(self.source(j)))].motion != 0 { 0.8 } else { 0.53 };
        let floor = m.grounded[usize::from(b.prone(self.source(j)))].motion != 0;
        if grounded && (height > limit || m.level == 5 || m.level == 4 && !floor) {
            return Event::None;
        }
        let low = m.level == 1;
        if (m.level == 5 || m.level == 4 && m.damage > 10) && b.low(self.book(j)) {
            return Event::None;
        }
        if let Action::Attack(defense) = b.action
            && let Some(p) = self.book(j).strikes[&defense]
                .parries
                .iter()
                .find(|p| p.stops(m.level) && (p.first..=p.last).contains(&b.frame) && m.limbs.contains(&p.limb))
        {
            let to = p.to;
            self.players[j].begin(to, -a.locked, false);
            self.players[i].connected = true;
            self.players[i].string_hit = false;
            self.quiet = 0;
            return Event::Guard;
        }
        let blocked = match b.action {
            // Back guards on the floor as well.
            _ if lying => b.action == Action::Step(false),
            Action::Idle => {
                !low && (self.mode != Mode::Practice
                    || j == 0
                    || self.training.mode == PracticeMode::Cpu
                    || (self.training.mode == PracticeMode::Freestyle && self.training.dummy == 5))
            }
            Action::Block(crouch) | Action::Guard(_, _, crouch) => crouch == low || m.level == 4,
            Action::Step(false) => !low,
            _ => false,
        };
        // Level 7 uses the red exclamation mark and bypasses guard.
        let blocked = m.level != 7 && !air && !self.exposed && self.dummy_guard(j, b.action).unwrap_or(blocked);
        // The extended string flag keeps the practice counter
        // through a gap in hit stun. Ordinary late hits start over.
        let continuing = matches!(b.action, Action::Stun(..)) || (m.extended_string && a.string_hit && a.combo != 0);
        let counter = (matches!(b.action, Action::Attack(_)) && !b.connected)
            || (self.mode == Mode::Practice
                && self.training.mode != PracticeMode::Cpu
                && self.training.counter
                && !continuing);
        let clean =
            m.clean.filter(|c| !grounded && !blocked && !air && delta.length() <= f32::from(c.distance) * 0.001);
        let air_hits = if air && matches!(b.action, Action::Stun(..)) { b.air_hits } else { 0 };
        let crouching = b.low(self.book(j));
        let mut r = if grounded {
            m.grounded[usize::from(b.prone(self.source(j)))]
        } else if air {
            // Prefer the move's airborne branch. A strike without one
            // uses the common tumbling motion and juggle scaling.
            m.airborne.unwrap_or(Reaction {
                wall: self.book(i).tumble,
                motion: 0x8140,
                frames: 50,
                knockdown: true,
                slide: (32, if air_hits == 0 { 15 } else { 55 }),
                ..Reaction::default()
            })
        } else if blocked {
            if crouching && m.crouch_guard.motion != 0 { m.crouch_guard } else { m.guard }
        } else if let Some(c) = clean {
            c.hit
        } else if counter && crouching && m.crouch_counter.motion != 0 {
            m.crouch_counter
        } else if counter && m.counter.motion != 0 {
            m.counter
        } else if crouching && m.crouch_hit.motion != 0 {
            m.crouch_hit
        } else {
            m.hit
        };
        // A zero switch tick on a fall leaves the length to the clip.
        if r.knockdown
            && r.frames == 0
            && let Some(clip) = self.book(i).reactions.get(&r.motion)
        {
            r.frames = clip.travel.len() as u16;
        }
        self.quiet = 0;
        let push = delta.normalize_or(a.locked);
        let angle = f32::from(r.angle) * (std::f32::consts::TAU / 65536.);
        let impulse = Vec2::from_angle(angle).rotate(push);
        // Keep the training marker on the point of contact. The burst
        // travels along the impact line after the limb pulls back.
        let drift = if blocked { Vec2::ZERO } else { impulse * (0.011 + 0.0012 * f32::from(m.damage.min(32))) };
        let contact_pose = b.motion(self.book(j));
        let strong = !blocked && m.damage >= STRONG;
        let by = u8::try_from(a.style).ok().filter(|_| strong);
        let impact = Impact { drift, point: b.pos - a.locked * 0.22, height, blocked, by, age: 0 };
        self.impact = Some(impact);
        let target = &mut self.players[j];
        if grounded && r.motion == 0 {
            // No floor reaction recorded for this side of the body.
            target.pos += a.locked * 0.13;
        } else {
            // The receiving animation keeps the victim's heading. Push
            // follows the hip-to-hip line at contact, plus the reaction
            // record's signed deflection. Successive hits may turn it.
            let facing = b.facing(-push);
            target.stagger(
                if facing.dot(push) < 0. { facing } else { -push },
                r,
                blocked,
                if blocked { crouching } else { low },
            );
            target.held_by = b.origin();
            target.by = a.style;
            target.impulse = impulse;
            // A paired throw uses an external frame stream that ends
            // when the grab releases. It cannot become a common slot.
            target.contact_pose = (contact_pose.0 != 0xffff).then_some(contact_pose);
        }
        target.air_hits = if air { air_hits.saturating_add(1) } else { 0 };
        self.players[i].connected = true;
        self.players[i].string_hit = !blocked;
        self.players[i].surprise = counter;
        if blocked {
            return Event::Guard;
        }
        let percent = if clean.is_some() {
            150
        } else if grounded {
            70
        } else if !air {
            100
        } else if air_hits == 0 {
            70
        } else {
            50
        };
        let base = if counter { m.damage.saturating_add(m.damage / 5) } else { m.damage };
        let damage = clean.map_or_else(|| ((u16::from(base) * u16::from(percent) / 100) as u8).max(1), |c| c.damage);
        let target = &mut self.players[j];
        self.totals[j] = self.totals[j].saturating_add(u32::from(damage));
        target.take_damage(damage, self.mode == Mode::Practice);
        // The ordinary punch string advances on every tick. Reserve
        // the dramatic hold for the finishing contact.
        if target.hp == 0 {
            self.freeze = self.freeze.max(if damage >= 20 { 7 } else { 4 });
        }
        let attacker = &mut self.players[i];
        if !continuing || a.combo == 0 {
            attacker.combo = 0;
            attacker.damage = 0;
            attacker.counter = false;
        }
        attacker.combo = attacker.combo.saturating_add(1);
        attacker.damage = attacker.damage.saturating_add(u16::from(damage));
        attacker.throw_damage = false;
        attacker.last_damage = damage;
        attacker.damage_percent = percent;
        if self.mode == Mode::Practice && i == 0 {
            if !continuing {
                self.marks.fill(None);
            }
            self.marks.rotate_left(1);
            self.marks[3] = Some((impact, m.level));
        }
        attacker.chain = 66;
        attacker.counter |= counter;
        Event::Hit
    }
    fn catch(&mut self, press: [u16; 2]) -> bool {
        (0..2).any(|i| self.grab(i, press[1 - i]))
    }
    // What a thrower at that offset finds: see `Throw::target`.
    fn posture_of(&self, j: usize, from: Vec2) -> Option<u8> {
        use crate::book::{CROUCHING, FALLING, FLOOR, STANDING};
        let (b, book) = (&self.players[j], self.book(j));
        if b.airborne(self.source(j)) {
            return Some(FALLING);
        }
        if matches!(b.action, Action::Ground(_)) {
            let (head, prone) = (self.head(j)?, b.prone(self.source(j)));
            let from = from.normalize_or(head);
            let along = from.dot(head);
            let side = if along.abs() > 0.7 {
                u8::from((along > 0.) != prone)
            } else {
                // The left hand of whoever lies on the back is on the
                // other side than with the face down.
                2 + u8::from((head.perp_dot(from) > 0.) == prone)
            };
            return Some(FLOOR.start() + if prone { 4 } else { 0 } + side);
        }
        let away = b.lying(book)
            || matches!(
                b.action,
                Action::Roll(_)
                    | Action::Rise
                    | Action::ProneRise
                    | Action::Down
                    | Action::Stun(..)
                    | Action::Guard(..)
                    | Action::Side(_)
            );
        (!away).then_some(if b.low(book) { CROUCHING } else { STANDING })
    }
    // The way from the hips to the neck of a body on the floor.
    fn head(&self, j: usize) -> Option<Vec2> {
        use ok_tekken5_converter::motion;
        let b = &self.players[j];
        let source = &self.data.fighters[b.by];
        let shared;
        let frame = match b.action {
            Action::Ground(Landing::Hit(slot)) if slot & 0x8000 != 0 => {
                let bank = motion::Bank::parse(&self.data.common).ok()?;
                shared = bank.decode(*bank.offsets.get(usize::from(slot & 0x7fff))?).ok()?;
                shared.last()?
            }
            Action::Ground(Landing::Hit(slot)) => source.reactions.get(&slot)?.frames.last()?,
            Action::Ground(Landing::Throw(hand)) => source.throws.get(hand)?.victim.last()?,
            _ => return None,
        };
        let raw = neck(&self.data.fighters[b.fighter].skeleton, frame)?;
        (b.locked * raw.y - b.locked.perp() * raw.x).try_normalize()
    }
    // The gap to a body on the floor ends at its nearest part, not at the
    // hips. The neck is half a metre from them and the feet are further.
    fn floor_gap(&self, j: usize, delta: Vec2) -> Vec2 {
        let (Some(head), Some(way)) = (self.head(j), delta.try_normalize()) else { return delta };
        let along = -way.dot(head);
        let extent = if along > 0. { 0.5 * along } else { -0.75 * along };
        way * (delta.length() - extent).max(delta.length().min(0.4))
    }
    fn grab(&mut self, i: usize, press: u16) -> bool {
        let j = 1 - i;
        let a = self.players[i];
        let b = self.players[j];
        let Action::Grab(hand) = a.action else { return false };
        let delta = b.pos - a.pos;
        // A throw out of a blow that has landed takes whoever still reels
        // from it, also when the same blow begins a fall. Among four the
        // opponent can be another one by then, who may stand far away.
        let reels = a.sure && matches!(b.action, Action::Stun(..));
        let target = if reels { Some(crate::book::STANDING) } else { self.posture_of(j, -delta) };
        let Some(target) = target else { return false };
        // The same grab has other pairs for whoever crouches, lies or falls.
        let throws = &self.book(i).throws;
        let fits = |&hand: &usize| throws.get(hand).is_some_and(|t| t.target == target);
        let others = throws[hand].others.iter().map(|&hand| usize::from(hand));
        let Some(hand) = std::iter::once(hand).chain(others).find(fits) else { return false };
        let t = &throws[hand];
        let reach = if a.sure { 2.5 } else { f32::from(t.range) * 0.001 };
        if !(t.first..=t.last).contains(&a.frame)
            || delta.length() > reach
            || delta.dot(a.locked) <= 0.
            || delta.perp_dot(a.locked).abs() > 0.45
        {
            return false;
        }
        let facing = b.facing(-a.locked);
        let toward = -delta.normalize_or(a.locked);
        let dot = facing.dot(toward);
        let slot = if dot < -0.7 {
            0
        } else if facing.perp_dot(toward) < 0. {
            1
        } else {
            2
        };
        let hand = if target == crate::book::STANDING && dot < 0.7 {
            let own = self.book(i).throws[hand].around[slot].map(usize::from);
            own.or(self.book(i).positional[slot]).unwrap_or(hand)
        } else {
            hand
        };
        let t = &self.book(i).throws[hand];
        if matches!(b.action, Action::Grab(_)) || press & 3 == t.escape {
            self.break_grip();
            return true;
        }
        // Side and rear clips have different local forward axes. Align
        // the initial separation to the actual grip, then follow the
        // landing without spinning the camera through a half turn.
        let Some(&first) = t.path.first() else {
            return false;
        };
        let initial = separation(first);
        let axis = delta.normalize_or(a.locked).rotate(Vec2::new(initial.x, -initial.y));
        let pair = Pair { origin: b.pos, ..self.pair_up(i, hand, axis) };
        self.settle = None;
        for p in &mut self.players {
            p.buffer = None;
            p.pending = None;
            p.combo = 0;
            p.counter = false;
            p.vertical_tap = None;
            p.turn_delay = 0;
            p.action = Action::Idle;
            p.frame = 0;
        }
        if self.mode == Mode::Practice && i == 0 {
            // The catch is labelled high before the throw deals damage.
            self.marks.fill(None);
            self.marks[3] = Some((
                Impact {
                    drift: Vec2::ZERO,
                    point: b.pos - a.locked * 0.22,
                    height: 1.51,
                    blocked: false,
                    by: None,
                    age: 0,
                },
                5,
            ));
        }
        self.quiet = 0;
        self.pair = Some(pair);
        true
    }
    // The camera of a throw comes around to the line on which it ends.
    fn pair_up(&self, i: usize, hand: usize, axis: Vec2) -> Pair {
        let t = &self.book(i).throws[hand];
        let final_axis = axis.rotate(t.path.last().map_or(Vec2::X, |&p| separation(p)));
        let camera = self.screen_axis();
        let end = if self.side(i) == 0 { final_axis } else { -final_axis };
        // Double Face Kick crosses the screen in a live fight.
        // The command-list demonstration uses the near side instead.
        let swap = (t.camera == Some(207) && self.saved.is_none()) || camera.dot(end) < -0.25;
        let turn = camera.angle_to(if swap { -end } else { end });
        Pair {
            attacker: i,
            hand,
            axis,
            camera,
            turn,
            swap,
            origin: Vec2::ZERO,
            frame: 0,
            clock: 0,
            keys: [Keys::default(); 2],
            held: [15; 2],
            go: None,
            escaping: false,
            guard: if self.mode == Mode::Practice { crate::book::HELPLESS } else { 0 },
        }
    }
    // A throw goes on with another one. The one who is held stays where the
    // last pose left the body.
    fn follow_throw(&self, pair: Pair, to: usize) -> Option<Pair> {
        let i = pair.attacker;
        let book = self.book(i);
        let (old, new) = (&book.throws[pair.hand], book.throws.get(to)?);
        let pose = old.victim.get(usize::from(pair.frame)).or_else(|| old.victim.last())?;
        let mut axis = pair.axis;
        // A tackle from the side continues along the body on the floor.
        let [before, after] = [pose, new.victim.first()?].map(|f| {
            let n = neck(&book.skeleton, f).unwrap_or_default();
            Vec2::new(n.y, -n.x)
        });
        if before.length() > 250. && after.length() > 250. {
            axis = Vec2::from_angle(after.angle_to(before)).rotate(axis);
        }
        let [_, [x, z]] = *new.path.first()?;
        let origin = self.players[1 - i].pos + (axis * f32::from(z) + axis.perp() * f32::from(x)) * 0.001;
        Some(Pair { origin, guard: pair.guard, held: pair.held, ..self.pair_up(i, to, axis) })
    }
    fn break_grip(&mut self) {
        let axis = self.axis();
        for (i, p) in self.players.iter_mut().enumerate() {
            let face = if i == 0 { axis } else { -axis };
            let mut r = Reaction { frames: 17, ..Default::default() };
            r.push[..5].copy_from_slice(&[95, 78, 50, 39, 20]);
            p.stagger(face, r, true, false);
        }
        self.pair = None;
    }
    // The pose and wall correction also run after a finishing throw.
    // Only the live match can break a grip, score a hit or start another combo.
    fn throw_motion(&mut self, mut pair: Pair, path: [[i16; 2]; 2]) {
        let i = pair.attacker;
        let j = 1 - i;
        for (side, [x, z]) in [i, j].into_iter().zip(path) {
            let pos = pair.origin - (pair.axis * f32::from(z) + pair.axis.perp() * f32::from(x)) * 0.001;
            self.players[side].pos = pos;
            self.players[side].frame = pair.frame;
            self.players[side].locked = pair.axis;
        }
        if self.saved.is_none() {
            let offset = wall_shift(&self.players.map(|p| p.pos), &self.data.arenas[self.arena]);
            for p in &mut self.players {
                p.pos += offset;
            }
            pair.origin += offset;
        }
        pair.frame = pair.frame.saturating_add(1);
        self.pair = Some(pair);
    }
    fn release_pair(&mut self, pair: Pair) {
        if self.book(pair.attacker).throws[pair.hand].camera == Some(204) {
            self.settle = Some((self.screen_axis(), self.ticks));
        }
        self.pair = None;
        self.swapped ^= pair.swap;
    }
    fn land_throw(&mut self, pair: Pair) {
        let grab = &self.data.fighters[self.players[pair.attacker].style].throws[pair.hand];
        // Some paired moves end standing. Only keep a grounded receiver
        // when the hips actually finish below the crouching stance.
        if let Some(end) = grab.victim.last()
            && end[0][1] + end[1][1] < 550.
        {
            let by = self.players[pair.attacker].style;
            let p = &mut self.players[1 - pair.attacker];
            p.locked = pair.axis;
            p.by = by;
            p.action = Action::Ground(Landing::Throw(pair.hand));
            p.frame = pair.frame.saturating_sub(1);
        }
    }
    // The pads of the attacker and of the victim.
    fn throw_frame(&mut self, mut pair: Pair, pads: [u16; 2]) -> Event {
        let i = pair.attacker;
        let j = 1 - i;
        let t = &self.data.fighters[self.players[i].style].throws[pair.hand];
        let new: [u16; 2] = std::array::from_fn(|k| pads[k] & !pair.held[k] & 15);
        pair.held = pads;
        if pair.frame < 10 && new[1] & 3 == t.escape {
            self.break_grip();
            return Event::Guard;
        }
        pair.clock = pair.clock.saturating_add(1);
        for (k, keys) in pair.keys.iter_mut().enumerate() {
            keys.press(new[k], pads[k] & 15, pair.clock);
        }
        match new[1] & 3 {
            1 => pair.guard = 1,
            2 => pair.guard = 2,
            3 => pair.guard = 0,
            _ => {}
        }
        if !pair.escaping {
            let input = |chains: &[crate::book::Chain], who: usize, player: usize| {
                let dir = moves::direction(pads[who], self.side(player));
                let now = pair.frame.max(1);
                chains
                    .iter()
                    .find(|c| (c.first..=c.last).contains(&now) && pair.keys[who].entered(c, dir))
                    .map(|c| (c.to, c.switch))
            };
            if let Some(go) = input(&t.escapes, 1, j) {
                (pair.go, pair.escaping) = (Some(go), true);
            } else if let Some(go) = input(&t.next, 0, i) {
                pair.go = Some(go);
            }
        }
        let end = t.path.len() as u16;
        // A blow on the tick of the switch still counts.
        let due = |at: u16| if at == 0 { end } else { (at + 1).min(end) };
        let to = pair.go.filter(|&(_, at)| pair.frame >= due(at)).map(|(to, _)| to).or_else(|| {
            let now = || t.then.iter().filter(|n| due(n.at) == pair.frame);
            let side = if now().any(|n| n.guard == Some(pair.guard)) || pair.guard != crate::book::HELPLESS {
                pair.guard
            } else {
                0
            };
            now().find(|n| n.guard.is_none_or(|g| g == side)).map(|n| n.to)
        });
        if let Some(next) = to.and_then(|to| self.follow_throw(pair, usize::from(to))) {
            pair = next;
        }
        let t = &self.data.fighters[self.players[i].style].throws[pair.hand];
        let Some(&path) = t.path.get(usize::from(pair.frame)) else {
            self.release_pair(pair);
            self.think = [0; 2];
            for p in &mut self.players {
                p.tap = (0, 0);
                p.frame = 0;
                p.buffer = None;
                p.steps = Default::default();
            }
            self.land_throw(pair);
            let t = &self.data.fighters[self.players[i].style].throws[pair.hand];
            let receiver = &mut self.players[j];
            if matches!(receiver.action, Action::Ground(_)) && usize::from(pair.frame) < t.victim.len() {
                receiver.frame = pair.frame;
                receiver.follow_landing(t);
            }
            self.space();
            return Event::None;
        };
        for p in &mut self.players {
            p.decay();
        }
        self.throw_motion(pair, path);
        let t = &self.data.fighters[self.players[i].style].throws[pair.hand];
        let mut event = Event::None;
        for &(frame, damage) in &t.hits {
            if frame != pair.frame {
                continue;
            }
            let target = &mut self.players[j];
            self.totals[j] = self.totals[j].saturating_add(u32::from(damage));
            target.take_damage(damage, self.mode == Mode::Practice);
            let hips =
                t.victim.get(usize::from(pair.frame)).or(t.victim.last()).map_or(0.82, |f| (f[0][1] + f[1][1]) * 0.001);
            self.impact = Some(Impact {
                drift: Vec2::ZERO,
                point: target.pos,
                height: hips.clamp(0.2, 1.7),
                blocked: false,
                by: None,
                age: 0,
            });
            self.quiet = 0;
            let a = &mut self.players[i];
            a.damage = if a.combo == 0 { damage as u16 } else { a.damage.saturating_add(damage as u16) };
            a.combo = a.combo.saturating_add(1);
            a.throw_damage = true;
            a.last_damage = damage;
            a.damage_percent = 100;
            // A long throw may have more than 45 ticks between hits.
            a.chain = 45.max(u16::try_from(t.path.len()).unwrap_or(u16::MAX).saturating_sub(pair.frame));
            event = Event::Hit;
        }
        event
    }
    pub(crate) fn next_round(&mut self) {
        let mut next = self.fresh();
        next.poses = std::mem::take(&mut self.poses);
        next.wins = self.wins;
        // Broken scenery stays that way for the rest of the match.
        next.broken = self.broken;
        next.cracked = self.cracked;
        next.round = self.round.saturating_add(1);
        next.seed = self.seed;
        next.restyle();
        *self = next;
    }
    pub fn preview(&self) -> Option<usize> {
        self.saved.as_ref().and_then(|old| old.list)
    }
    pub fn tick(&mut self, input: &Input) -> Event {
        let key = |k| input.keys.iter().any(|v| v.1 == k);
        if self.saved.is_some() {
            if self.playback.is_none() && self.pair.is_none() && !matches!(self.players[0].action, Action::Attack(_)) {
                self.finish_delay = self.finish_delay.saturating_add(1);
            }
            if (self.finish_delay >= 60
                || input.blurred
                || key(Key::Back)
                || key(Key::Start)
                || input.keys.iter().any(|v| matches!(v.1, Key::Button(_))))
                && let Some(saved) = self.saved.take()
            {
                *self = *saved;
                return Event::None;
            }
        }
        if let Some(row) = self.list {
            let event = self.command_list(input, row);
            let who = self.players[0].style;
            if let Some(row) = self.list.filter(|_| self.mode == Mode::Practice && self.training.capture)
                && self.verdict.is_none_or(|v| (v.0, v.1) != (who, row))
            {
                self.verdict = Some((who, row, judge(&self.data, who, row)));
            }
            return event;
        }
        if let Phase::Intro(n) = self.phase
            && !self.paused
            && !input.blurred
            && !key(Key::Back)
        {
            self.ticks = self.ticks.wrapping_add(1);
            // A match over a network has the pads alone.
            let pads = [input.pads[0], input.pads[1]];
            let pressed = pads.iter().zip(self.previous).any(|(pad, old)| pad & !old & 15 != 0);
            self.previous = pads;
            let skip = pressed || input.keys.iter().any(|(_, k)| matches!(k, Key::Start | Key::Button(_)));
            let first = self.intro_span(0);
            let total = first + self.intro_span(1);
            let next = if !skip {
                n + 1
            } else if n < first {
                first
            } else {
                total
            };
            let ready = self.ready_ticks();
            self.phase = if next >= total { Phase::Ready(ready) } else { Phase::Intro(next) };
            return Event::None;
        }
        if self.paused && self.mode != Mode::Practice {
            return self.battle_menu(input);
        }
        if self.ranked.is_some() {
            if key(Key::Back) && !self.paused {
                return Event::Leave;
            }
            if input.blurred || (key(Key::Start) && matches!(self.phase, Phase::Ready(_) | Phase::Play)) {
                self.paused = true;
                self.menu = ranked::Menu::default();
                return Event::None;
            }
            if let Phase::Result(n) = self.phase {
                self.ticks = self.ticks.wrapping_add(1);
                for p in &mut self.players {
                    p.trail_ticks = p.trail_ticks.saturating_sub(1);
                }
                if let Some(h) = &mut self.impact {
                    h.age += 1;
                    if h.age >= 15 {
                        self.impact = None;
                    }
                }
                return self.arcade_result(n, input);
            }
        }
        if self.paused && self.mode == Mode::Practice && self.training.confirm.is_some() {
            return self.practice_menu(input);
        }
        if key(Key::Back) {
            if self.paused && self.mode == Mode::Practice {
                self.paused = false;
                return Event::None;
            }
            return Event::Leave;
        }
        if self.mode == Mode::Demo && key(Key::Start) {
            self.mode = Mode::Solo;
            self.paused = false;
            return Event::None;
        }
        if input.blurred {
            self.paused = true;
            self.menu = ranked::Menu::default();
            return Event::None;
        } else if key(Key::Start) {
            if matches!(self.phase,Phase::Result(n) if n>=45) && self.finished() {
                return Event::Continue;
            }
            if !matches!(self.phase, Phase::Result(_)) || self.paused {
                self.paused = !self.paused;
                self.menu = ranked::Menu::default();
            }
            return Event::None;
        }
        if self.paused {
            return self.practice_menu(input);
        }
        // Save the pose actually shown on the preceding tick, before
        // advancing the scenery, spark age or red life trail.
        if self.phase == Phase::Play && self.ranked.is_some() {
            let frame = self.frame();
            if let Some(state) = &mut self.ranked {
                state.remember(frame);
            }
        }
        self.ticks = self.ticks.wrapping_add(1);
        for p in &mut self.players {
            p.trail_ticks = p.trail_ticks.saturating_sub(1);
        }
        for mark in &mut self.marks {
            if let Some((hit, _)) = mark {
                hit.age += 1;
                if hit.age >= 54 {
                    *mark = None;
                }
            }
        }
        if let Some(h) = &mut self.impact {
            h.age += 1;
            if h.age >= if h.blocked { 15 } else { 26 } {
                self.impact = None
            }
        }
        match self.phase {
            Phase::Intro(_) => return Event::None,
            Phase::Ready(n) => {
                self.phase = if n <= 1 { Phase::Play } else { Phase::Ready(n - 1) };
                for p in &mut self.players {
                    p.frame += 1;
                }
                return if n == 1 { Event::Round } else { Event::None };
            }
            Phase::Result(n) => {
                // Long launches can still be travelling when the victory
                // pose would normally start. Finish the recoil first.
                let falling = self
                    .players
                    .iter()
                    .any(|p| matches!(p.action, Action::Stun(_, duration, true) if p.frame < duration));
                let follow = self.time != 0 && (n < 36 || self.pair.is_some() || falling);
                if follow {
                    self.follow_through();
                }
                let winner = if n >= 36 && self.finished() { self.winner() } else { None };
                for (side, p) in self.players.iter_mut().enumerate() {
                    p.decay();
                    if !follow {
                        p.frame = p.frame.saturating_add(1);
                        if winner == Some(side) {
                            p.set(Action::Win)
                        }
                    }
                }
                self.phase = Phase::Result(n.saturating_add(1));
                if n >= 145 {
                    if !self.finished() {
                        self.next_round()
                    } else if self.mode == Mode::Demo {
                        return Event::Leave;
                    }
                }
                return Event::None;
            }
            Phase::Play => {}
        }
        let axis = self.axis();
        let mut pads = [input.pads[0], input.pads[1]];
        if let Some(state) = &self.ranked {
            pads[0] = state.settings.pad(pads[0]);
        } else if self.mode != Mode::Practice {
            pads = std::array::from_fn(|i| self.controls[i].pad(pads[i]));
        }
        if self.mode == Mode::Demo {
            pads[0] = self.ai(0);
        }
        match self.mode {
            Mode::Practice => pads = self.practice_pads(pads[0]),
            Mode::Versus => {}
            Mode::Arcade if self.ranked.is_some() => pads[1] = self.arcade_cpu(),
            _ => pads[1] = self.ai(1),
        }
        let press = [pads[0] & !self.previous[0], pads[1] & !self.previous[1]];
        for i in 0..2 {
            let side = self.side(i);
            self.players[i].queue(pads[i], press[i], side, self.freeze > 0);
            // A throw that goes on with these buttons reads them itself.
            let reads = |c: &crate::book::Chain| c.keys.iter().any(|k| k & press[i] & 15 != 0);
            if let Some(pair) = self.pair.filter(|pair| pair.attacker == i)
                && self.book(i).throws[pair.hand].next.iter().any(reads)
                && let Some(key) = &mut self.players[i].buffer
            {
                key.spare = true;
            }
        }
        self.previous = pads;
        if self.freeze > 0 {
            self.freeze -= 1;
            if self.ranked.is_some() {
                self.time = self.time.saturating_sub(1);
                if self.time == 0 {
                    return self.end_round(axis);
                }
            }
            return Event::None;
        }
        let event = if let Some(pair) = self.pair {
            self.throw_frame(pair, [pads[pair.attacker], pads[1 - pair.attacker]])
        } else {
            let prior = self.players;
            self.uncross(&prior);
            for i in 0..2 {
                self.step(i, pads[i], press[i], &prior, axis);
            }
            self.space();
            let event = self.contact();
            // A grounded hit can move the receiver after normal movement,
            // immediately before hit stop freezes both roots.
            if event != Event::None {
                self.space();
            }
            self.hit_walls();
            if event == Event::None
                && self.catch(press)
                && let Some(pair) = self.pair
            {
                self.throw_frame(pair, [0; 2])
            } else {
                event
            }
        };
        self.track_camera();
        if self.mode == Mode::Practice {
            self.quiet = self.quiet.saturating_add(1);
            if self.quiet > 120 {
                for player in &mut self.players {
                    player.hp = LIFE;
                    player.trail_ticks = 0;
                }
            }
        } else {
            // A knockout on the last tick is a knockout. The clock at zero
            // means that the time ran out.
            let ko = self.players.iter().any(|p| p.hp == 0);
            self.time = self.time.saturating_sub(1).max(u16::from(ko));
            if ko || self.time == 0 {
                return self.end_round(axis);
            }
        }
        event
    }
    fn end_round(&mut self, axis: Vec2) -> Event {
        self.phase = Phase::Result(0);
        if self.time != 0 {
            // Keep the actual strike, reaction or paired throw on the KO frame.
            if self.ranked.is_some() {
                self.record_ko();
            }
        } else {
            if let Some(pair) = self.pair.take() {
                self.swapped = self.axis().dot(pair.camera) < 0.;
            }
            for (i, p) in self.players.iter_mut().enumerate() {
                p.locked = if i == 0 { axis } else { -axis };
                p.set(if p.hp == 0 { Action::Down } else { Action::Idle });
            }
        }
        if let Some(i) = self.winner() {
            self.wins[i] += 1;
            return Event::Finish(i);
        }
        Event::None
    }
}

// How far the body reaches past the joint of a strike, in metres. These are
// the balls of the USA game around the ankles, knees and elbows. A fist
// counts from the wrist.
fn flesh(m: &Strike) -> f32 {
    match m.limbs[0] {
        // In the original, Jin's second punch misses from the opening
        // distance.
        8 | 12 if m.level == 5 => 0.1,
        // The foot or the toes, all measured at the ankle, and the knees.
        16 | 17 | 20 | 21 | 110 | 15 | 19 => 0.144,
        // The arms from the shoulder to the wrist.
        6..=8 | 10..=13 => 0.115,
        _ => 0.,
    }
}

// Reach is measured from the animated limb. Approximate the defender's
// torso and legs with a vertical capsule, widened for rotating kicks.
fn connects(a: &Player, m: &Strike, delta: Vec2, air: bool) -> Option<f32> {
    let forward = delta.dot(a.locked);
    if forward <= 0. {
        return None;
    }
    let lateral = delta.perp_dot(a.locked);
    let sample = usize::from(a.frame - m.first);
    // Check the arc between animation samples as well as the current
    // position. A rising foot can pass head height in one simulation tick.
    let current = m.contacts.get(sample + 1).or_else(|| m.contacts.last()).copied().unwrap_or_default();
    let previous = m.contacts.get(sample).copied().unwrap_or(current);
    let width = if m.level == 1 { 0.7 } else { 0.48 };
    let [x, y, z] = current.map(|v| f32::from(v) * 0.001);
    // High round kicks pass beside the head before crossing it. Use
    // the full lateral ankle offset. About 44 cm (head plus foot)
    // keeps Jin's rising kick in range without counting the corner
    // of the old rectangular test as an early hit for Hwoarang.
    if !air && m.level == 5 && m.last > m.first && matches!(m.limbs[0], 16 | 20) && z >= 0.25 {
        let [px, _, pz] = previous.map(|v| f32::from(v) * 0.001);
        let (from, step) = (Vec2::new(px, pz), Vec2::new(x - px, z - pz));
        let target = Vec2::new(lateral, forward);
        let t = ((target - from).dot(step) / step.length_squared().max(0.0001)).clamp(0., 1.);
        let miss = target - from - step * t;
        let miss = Vec2::new(miss.x, miss.y.max(0.));
        return (miss.length_squared() <= 0.44 * 0.44).then_some(y.clamp(0.22, 1.95));
    }
    // The legs of a tumbling target extend toward the attacker.
    let extension = if air { 0.24 } else { flesh(m) };
    let contact = |x: f32, z: f32, radius: f32| {
        forward <= z + radius + extension && ((lateral - x * 0.42).abs() <= width || (lateral - x).abs() <= 0.30)
    };
    if z < 0.25 {
        if !contact(x, 0.75, 0.43) {
            return None;
        }
    } else if !contact(x, z, 0.43) {
        let [px, py, pz] = previous.map(|v| f32::from(v) * 0.001);
        if (y - py).abs() < 0.25 || !contact(px, pz, 0.48) {
            return None;
        }
        return Some(py.clamp(0.22, 1.95));
    }
    Some(if y > 0.1 {
        y.clamp(0.22, 1.95)
    } else if m.level == 1 {
        0.45
    } else {
        1.32
    })
}

// The balls of the USA game around the neck, elbows, hips, knees and ankles.
const BALLS: [f32; 8] = [288., 115., 115., 360., 144., 144., 144., 144.];

// The guard, the head and the front leg extend well in front of the hips. For
// example, Hwoarang's rising right punch catches Feng's leading elbow at the
// opening gap. Test the balls of a standing or crouching body against the
// sampled limb.
fn reaches_body(book: &Book, a: &Player, b: &Player, m: &Strike) -> Option<f32> {
    if b.recovering() {
        return None;
    }
    let poses = match b.action {
        Action::Idle | Action::Block(false) => b.steps.body(book),
        Action::Block(true) => &book.crouching_body,
        _ => return None,
    };
    let body = poses.get(usize::from(b.frame) % poses.len().max(1))?;
    let sample = usize::from(a.frame - m.first) + 1;
    let tip = *m.contacts.get(sample)?;
    let delta = b.pos - a.pos;
    if delta.dot(a.locked) <= 0. || tip[2] <= 0 {
        return None;
    }
    // The tip, and the shin or forearm behind it.
    let limbs = [Some([tip; 2]), m.shafts.get(sample).copied()];
    let face = b.facing(-delta.normalize_or(a.locked));
    let size = flesh(m) * 1000.;
    // A high strike passes over the guard. In the original, Jin's second punch
    // misses although it touches the leading elbow.
    let balls = if m.level == 5 { 1 } else { BALLS.len() };
    body.iter().zip(BALLS).take(balls).find_map(|(ball, radius)| {
        let [u, h, v] = ball.map(f32::from);
        let center = (delta * 1000. + face * v - face.perp() * u).extend(h);
        let reach = radius + size;
        limbs.into_iter().flatten().find_map(|ends| {
            let [from, to] = ends.map(|p| {
                let [x, y, z] = p.map(f32::from);
                (a.locked * z - a.locked.perp() * x).extend(y)
            });
            let step = to - from;
            let t = ((center - from).dot(step) / step.length_squared().max(1.)).clamp(0., 1.);
            let point = from + step * t;
            (point.distance_squared(center) <= reach * reach).then_some(point.z * 0.001)
        })
    })
}

// A stagger can take the torso outside the standing capsule while a shoulder,
// head or leg still crosses the strike. Only decode a receiving pose for
// otherwise missed follow-ups. Use the defender's rig for both motion banks.
// The neck from the hips in the space of a clip, sideways and forward.
pub(crate) fn neck(skeleton: &[u8], frame: &ok_tekken5_converter::motion::Frame) -> Option<Vec2> {
    use ok_tekken5_converter::{motion, skeleton as rig};
    let mut bones = rig::parse(skeleton).ok()?;
    let (_, turns) = motion::pose(frame, rig::scale(skeleton).ok()?);
    bones.first_mut()?.t = [0.; 3];
    for (joint, turn) in turns {
        bones.get_mut(joint)?.turn = Some(turn);
    }
    let world = rig::world(&bones);
    let p = world.get(5)?;
    Some(Vec2::new(p[12], p[14]))
}
fn reaches_reaction(data: &Combat, a: &Player, b: &Player, m: &Strike) -> Option<f32> {
    use glam::Vec3;
    use ok_tekken5_converter::{motion, skeleton};
    let (Action::Stun(slot, _, false) | Action::Guard(slot, ..)) = b.action else { return None };
    let gap = b.pos - a.pos;
    if gap.dot(a.locked) <= 0. {
        return None;
    }
    let sample = usize::from(a.frame - m.first);
    let [start, end] = [*m.contacts.get(sample)?, *m.contacts.get(sample + 1)?];
    if end[2] < 250 || start[2] < 250 {
        return None;
    }
    let shared;
    let frames = if slot & 0x8000 != 0 {
        let bank = motion::Bank::parse(&data.common).ok()?;
        shared = bank.decode(*bank.offsets.get(usize::from(slot & 0x7fff))?).ok()?;
        &shared
    } else {
        &data.fighters[b.by].reactions.get(&slot)?.frames
    };
    let frame = frames.get(usize::from(b.frame.saturating_sub(1))).or_else(|| frames.last())?;
    let skeleton = &data.fighters[b.fighter].skeleton;
    let mut bones = skeleton::parse(skeleton).ok()?;
    let (root, turns) = motion::pose(frame, skeleton::scale(skeleton).ok()?);
    // Work in millimetres relative to the defender's hips in the fight plane.
    bones.first_mut()?.t = [0., root[1], 0.];
    for (joint, turn) in turns {
        bones.get_mut(joint)?.turn = Some(turn);
    }
    let world = skeleton::world(&bones);
    let local = |p: [i16; 3]| {
        let [x, y, z] = p.map(f32::from);
        let d = a.locked * z - a.locked.perp() * x - gap * 1000.;
        Vec3::new(d.perp_dot(b.locked), y, d.dot(b.locked))
    };
    let start = local(start);
    let step = local(end) - start;
    // Sweep from the last sampled limb position to the current one.
    // Radii include the striking hand or foot.
    for j in [0, 3, 4, 5, 6, 7, 8, 9, 11, 12, 13, 15, 16, 18, 19] {
        let p = world.get(j)?;
        let center = Vec3::new(p[12], p[13], p[14]);
        let radius = match j {
            0 | 3 | 4 => 360.,
            5 | 6 => 288.,
            _ => 144.,
        } + if flesh(m) > 0.115 { 144. } else { 115. };
        let t = ((center - start).dot(step) / step.length_squared().max(1.)).clamp(0., 1.);
        let point = start + step * t;
        if point.distance_squared(center) <= radius * radius {
            return Some((point.y * 0.001).clamp(0.22, 1.95));
        }
    }
    None
}
