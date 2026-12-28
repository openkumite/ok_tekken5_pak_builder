//! Local 60 Hz matches. Test both players against the same pre-contact state.
use crate::{
    book::{Book, Combat, Link, Reaction, Strike},
    moves,
};
use glam::Vec2;
use kumite_sdk::{Input, Key, button::*};
use std::rc::Rc;

#[path = "practice.rs"]
mod practice;
use practice::Drill;
pub use practice::{PracticeMode, Training};

pub const CLOCK: u16 = 60 * 60;
pub const LIFE: u8 = 144;
const TRAIL_TICKS: u8 = 30;
const READY: u16 = 114;
const GAP: f32 = 0.77;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Arcade,
    Solo,
    Versus,
    Practice,
    Demo,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Action {
    Idle,
    Approach(u16),
    Step(bool),
    Dash(bool),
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
    turn_delay: u8,
    buffer: Option<moves::Buffered>,
    pending: Option<Link>,
    connected: bool,
    opener: bool,
    leap: i8,
    chained_miss: bool,
    string_hit: bool,
    push: [i16; 8],
    slide: (u16, i16),
    tap: (u16, u8),
    vertical_tap: Option<u16>,
    steps: moves::Footwork,
}
impl Player {
    fn new(fighter: usize, pos: Vec2) -> Self {
        Self {
            fighter,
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
            turn_delay: 0,
            buffer: None,
            pending: None,
            connected: false,
            opener: false,
            leap: 0,
            chained_miss: false,
            string_hit: false,
            push: [0; 8],
            slide: (0, 0),
            tap: (0, 0),
            vertical_tap: None,
            steps: moves::Footwork::default(),
        }
    }
    pub fn slot(&self, b: &Book) -> u16 {
        match self.action {
            Action::Idle | Action::Block(false) => b.stand,
            Action::Approach(slot) => slot,
            Action::Step(f) => b.walk[usize::from(!f)],
            Action::Dash(f) => b.dash[usize::from(!f)],
            Action::Side(left) => {
                if left {
                    0x802c
                } else {
                    0x802e
                }
            }
            Action::SideWalk(true) => 0x802d,
            Action::SideWalk(false) => 0x802f,
            Action::Jump(_) => 0x813f,
            Action::CrouchWalk => 0x8034,
            Action::Roll(true) => 0x8165,
            Action::Roll(false) => 0x8167,
            Action::Block(true) => b.crouch,
            Action::Attack(a) => b.strikes[&a].motion,
            Action::Grab(k) => b.throws[k].grab,
            Action::Stun(slot, ..) | Action::Guard(slot, ..) => slot,
            Action::Rise => 0x8174,
            Action::Down => 0x81eb,
            Action::Win => b.win,
        }
    }
    fn airborne(&self) -> bool {
        // The hips leave the ground at different times in the common
        // jump, stagger, launcher and air-reaction clips.
        match self.action {
            Action::Jump(_) => (8..=36).contains(&self.frame),
            Action::Stun(slot, _, true) => match slot {
                0x8049 | 0x8096 | 0x8097 => (8..=30).contains(&self.frame),
                0x81cc => self.frame <= 49,
                0x8007 => self.frame <= 43,
                0x8140 => self.frame <= 34,
                0x82c5 | 0x82c6 | 0x82c7 | 0x82c8 | 0x82c9 | 0x8212 => self.frame <= 27,
                _ => false,
            },
            _ => false,
        }
    }
    fn set(&mut self, a: Action) {
        if self.action != a {
            self.frame = 0;
            self.action = a;
        }
    }
    fn begin(&mut self, to: u16, axis: Vec2, opener: bool) {
        self.vertical_tap = None;
        self.opener = opener;
        self.leap = 0;
        if opener {
            self.string_hit = false;
        }
        self.frame = 0;
        self.steps = moves::Footwork::default();
        self.chained_miss = false;
        self.action = Action::Attack(to);
        self.connected = false;
        self.locked = axis;
        self.buffer = None;
        self.pending = None;
    }
    pub fn facing(self, axis: Vec2) -> Vec2 {
        if (self.turn_delay > 0 && self.action == Action::Idle)
            || matches!(
                self.action,
                Action::Attack(_) | Action::Grab(_) | Action::Stun(..) | Action::Guard(..) | Action::Down | Action::Win
            )
        {
            self.locked
        } else {
            axis
        }
    }
    fn queue(&mut self, pad: u16, press: u16, side: usize, frozen: bool) {
        if press & 15 != 0 {
            self.buffer = Some(moves::Buffered::new(pad, press, side));
        } else if !frozen {
            self.buffer = self.buffer.and_then(moves::Buffered::age);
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
    fn advance(&mut self, book: &Book, opponent: &Book, pad: u16, press: u16, separation: Vec2, side: usize) {
        let gap = separation.length();
        let axis = separation.normalize_or(Vec2::X);
        self.decay();
        self.tap.1 = self.tap.1.saturating_sub(1);
        self.frame = self.frame.wrapping_add(1);
        let vertical = self.vertical_tap.take();
        let mut takeoff = 0;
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
                if self.frame < 46 && (self.frame > 8 || self.buffer.is_none()) {
                    if self.airborne() {
                        self.pos += axis * (f32::from(travel) * 0.041);
                    }
                    return;
                }
                if self.frame <= 8 {
                    takeoff = travel;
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
                if self.frame <= duration {
                    let frame = usize::from(self.frame);
                    let impulse = self.push.get(frame - 1).copied().unwrap_or(0);
                    let slide = if self.frame <= self.slide.0 { self.slide.1 } else { 0 };
                    self.pos -= self.locked * ((f32::from(impulse) + f32::from(slide)) * 0.001);
                    if let Some(&[x, z]) = opponent.reactions.get(&slot).and_then(|c| c.travel.get(frame)) {
                        self.pos -= (self.locked * f32::from(z) + self.locked.perp() * f32::from(x)) * 0.001;
                    }
                    return;
                }
                if matches!(self.action, Action::Stun(_, _, true)) {
                    self.set(Action::Rise);
                    return;
                }
            }
            Action::Rise if self.frame < 24 => return,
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
                        self.action = Action::Grab(hand);
                        self.frame = 0;
                        self.buffer = None;
                        return;
                    }
                    if let Some(l) = moves::find(&book.openers, buttons, dir, 1) {
                        self.begin(l.to, axis, true);
                        return;
                    }
                }
                if self.pending.is_none()
                    && let Some(l) = self.buffer.and_then(|b| b.follow(&m.links, self.frame))
                {
                    self.pending = Some(l);
                    self.buffer = None;
                }
                moves::hold(m, self.frame, dir, &mut self.pending);
                let mut m = m;
                if let Some((to, t)) = moves::transition(book, id, self.frame, self.pending) {
                    // A preparation or a cancelled wind-up has not yet had
                    // a chance to hit. Carry the previous result through it.
                    let attempted = m.first != 0 && self.frame > m.first;
                    let missed = if attempted { !self.connected } else { self.chained_miss };
                    if missed {
                        self.string_hit = false;
                    }
                    if t == 0 {
                        // A second edge queued just before the switch belongs to the next part.
                        let queued = self.buffer;
                        self.begin(to, axis, false);
                        self.buffer = queued;
                        self.chained_miss = missed;
                        return;
                    }
                    self.chained_miss = missed;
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
                if let Some(&[x, z]) = m.travel.get(self.frame as usize) {
                    // A missed jab can be cancelled before the hips return. Avoid
                    // adding the entire lean of the follow-up to the first lunge.
                    let jab = m.level == 5 && m.first <= 12 && m.damage <= 12;
                    let stride = if jab && self.chained_miss { 0.21 } else { 1. };
                    let sway = if jab { 0.55 } else { 1. };
                    self.pos -=
                        (self.locked * (f32::from(z) * stride) + self.locked.perp() * (f32::from(x) * sway)) * 0.001;
                }
                if self.leap != 0 && (8..=36).contains(&self.frame) {
                    self.pos += self.locked * (f32::from(self.leap) * 0.041);
                }
                if self.frame < m.end {
                    return;
                }
            }
            _ => {}
        }
        if let Some(moves::Buffered { buttons, dir, .. }) = self.buffer.take() {
            if let Some(hand) = self.steps.grab(book, buttons, dir) {
                self.steps = Default::default();
                self.locked = axis;
                self.action = Action::Grab(hand);
                self.frame = 0;
                return;
            }
            if self.fighter == 18 && matches!(buttons, 4 | 8) && dir == 32 {
                self.set(Action::Side(buttons == 4));
                return;
            }
            if let Some(l) = self.steps.button(book, buttons, dir).or_else(|| moves::opener(book, buttons, dir)) {
                self.begin(l.to, axis, true);
                // A directional jumping strike with no forward root motion
                // keeps the travel of the jump it interrupted.
                if takeoff != 0 && dir >= 128 {
                    let m = &book.strikes[&l.to];
                    if m.first >= 8 && m.travel.iter().take(usize::from(m.first) + 1).all(|v| v[1] == 0) {
                        self.leap = takeoff;
                    }
                }
                return;
            }
        }
        self.steps.step(book, dir, press & (LEFT | RIGHT) != 0, gap);
        if !guarding && let Some((slot, frame, dz)) = self.steps.motion(book) {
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
        // A second vertical press during a sidestep continues around
        // the opponent. Rotate the separation vector to keep the radius.
        if let Action::Side(left) | Action::SideWalk(left) = self.action
            && matches!(dir, 4 | 256)
            && left == ((dir == 256) ^ (side != 0))
            && !guarding
        {
            self.set(Action::SideWalk(left));
            let angle = if left { 0.021 } else { -0.021 };
            self.pos += (axis - Vec2::from_angle(angle).rotate(axis)) * gap;
            return;
        }
        if let Action::Side(left) = self.action
            && self.frame <= 20
            && dir == 32
            && !guarding
        {
            // Approximate the travel of common clips 2c/2e in 5-frame segments.
            let speed = [0.091, 0.073, 0.021, 0.005][usize::from((self.frame - 1) / 5)];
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
        } else if dir == 32 {
            self.set(Action::Idle);
        } else {
            let f = dir == 64;
            self.set(Action::Step(f));
            self.pos += axis * if f { 0.024 } else { -0.016 };
        }
    }
    fn stagger(&mut self, axis: Vec2, r: Reaction, blocked: bool, low: bool) {
        let fall = r.knockdown && !blocked;
        let fallback = match (blocked, low) {
            (true, true) => 0x8269,
            (true, false) => 0x825c,
            (false, true) => 0x82bb,
            _ => 0x8292,
        };
        let slot = if r.motion & 0xc000 != 0 {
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
        self.vertical_tap = None;
        self.push = r.push;
        self.slide = r.slide;
        self.frame = 0;
        self.pending = None;
        self.buffer = None;
    }
}

#[derive(Clone, Copy)]
pub struct Impact {
    pub point: Vec2,
    pub height: f32,
    pub blocked: bool,
    pub age: u8,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    Intro(u16),
    Ready(u16),
    Play,
    Result(u16),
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
    frame: u16,
}
pub struct Fight {
    pub training: Training,
    pub drill: Drill,
    pub totals: [u32; 2],
    pub difficulty: u8,
    pub goal: u8,
    pub pair: Option<Pair>,
    swapped: bool,
    pub mode: Mode,
    pub players: [Player; 2],
    pub wins: [u8; 2],
    pub phase: Phase,
    pub time: u16,
    pub paused: bool,
    pub impact: Option<Impact>,
    // Practice labels remain at the contact point after the spark fades.
    pub marks: [Option<(Impact, u8)>; 4],
    pub round: u16,
    pub ticks: u32,
    previous: [u16; 2],
    demo_attack: Option<(u32, u16)>,
    freeze: u8,
    quiet: u16,
    seed: u32,
    cpu: [u16; 2],
    think: [u8; 2],
    pub data: Rc<Combat>,
    pub arena: usize,
    pub list: Option<usize>,
    selected: [usize; 2],
    pub playback: Option<(usize, usize, u8)>,
    // Park the paused session while the recording runs in isolation.
    saved: Option<Box<Fight>>,
    finish_delay: u8,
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

fn wall_limit(pos: &mut Vec2, walls: &[crate::book::Wall]) {
    // Finite segments, including convex and recessed corners.
    for _ in 0..2 {
        for w in walls {
            let a = Vec2::from(w.a);
            let ab = Vec2::from(w.b) - a;
            let normal = Vec2::from(w.normal);
            let d = (*pos - a).dot(normal);
            if !(-1.0..0.28).contains(&d) {
                continue;
            }
            let along = (*pos - a).dot(ab) / ab.length_squared();
            let extra = 0.28 / ab.length();
            if (-extra..=1. + extra).contains(&along) {
                *pos += normal * (0.28 - d)
            }
        }
    }
}

impl Fight {
    pub fn new(mode: Mode, ids: [usize; 2], data: Rc<Combat>, arena: usize) -> Self {
        // In Moonlit Wilderness the opening camera looks down the positive X axis.
        let origin = if arena == 5 { Vec2::Y } else { Vec2::X };
        Self {
            mode,
            players: [Player::new(ids[0], -origin), Player::new(ids[1], origin)],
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
            demo_attack: None,
            freeze: 0,
            impact: None,
            marks: [None; 4],
            round: 1,
            ticks: 0,
            quiet: 0,
            seed: 9029,
            cpu: [0; 2],
            think: [0; 2],
            data,
            arena,
            list: None,
            selected: [0; 2],
            playback: None,
            saved: None,
            finish_delay: 0,
            pair: None,
            swapped: false,
        }
    }
    pub fn entrance(&self) -> Option<(usize, u16)> {
        match self.phase {
            Phase::Intro(n) => Some((usize::from(n >= 120), n % 120)),
            _ => None,
        }
    }
    pub fn book(&self, i: usize) -> &Book {
        &self.data.fighters[self.players[i].fighter]
    }
    fn fresh(&self) -> Self {
        let mut next = Self::new(self.mode, self.players.map(|p| p.fighter), self.data.clone(), self.arena);
        next.training = self.training;
        next.difficulty = self.difficulty;
        next.goal = self.goal;
        next
    }
    pub fn axis(&self) -> Vec2 {
        (self.players[1].pos - self.players[0].pos).normalize_or(Vec2::X)
    }
    // A throw can leave the attacker on the opposite side. Keep input
    // direction relative to the screen, independent of player number.
    fn side(&self, i: usize) -> usize {
        i ^ usize::from(self.swapped)
    }
    pub fn screen_axis(&self) -> Vec2 {
        if let Some(p) = self.pair {
            let t = &self.book(p.attacker).throws[p.hand];
            let progress = (f32::from(p.frame) / (t.path.len() as f32 * 0.8).max(1.)).min(1.);
            let smooth = progress * progress * (3. - 2. * progress);
            return Vec2::from_angle(smooth * p.turn).rotate(p.camera);
        }
        if self.swapped { -self.axis() } else { self.axis() }
    }
    pub fn winner(&self) -> Option<usize> {
        let [a, b] = self.players.map(|p| p.hp);
        (a != b).then_some(usize::from(a < b))
    }
    pub fn finished(&self) -> bool {
        self.wins.contains(&self.goal)
    }
    fn ai(&mut self, i: usize) -> u16 {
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
    pub fn space(&mut self) {
        let walls = if self.saved.is_some() { &[][..] } else { self.data.arenas[self.arena].as_slice() };
        let axis = self.axis();
        let [a, b] = &mut self.players;
        for _ in 0..3 {
            let gap = a.pos.distance(b.pos);
            let push = (GAP - gap).max(0.) * 0.5 - (gap - 6.4).max(0.) * 0.5;
            a.pos -= axis * push;
            b.pos += axis * push;
            wall_limit(&mut a.pos, walls);
            wall_limit(&mut b.pos, walls);
        }
        // Infinite stages scroll with the fighters. Keep the scenery close to the origin.
        if walls.is_empty() {
            let mid = (a.pos + b.pos) * 0.5;
            let scroll = mid - mid.clamp_length_max(3.);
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
    fn contact(&mut self) -> Event {
        let before = self.players;
        let mut sound = Event::None;
        for i in 0..2 {
            let j = 1 - i;
            let (a, b) = (before[i], before[j]);
            let Action::Attack(id) = a.action else { continue };
            let m = &self.data.fighters[a.fighter].strikes[&id];
            let air = b.airborne();
            if a.connected
                || m.first == 0
                || !(m.first..=m.last).contains(&a.frame)
                || matches!(b.action, Action::Roll(_))
                || (matches!(b.action, Action::Stun(_, _, true)) && !air)
                || (m.level == 1 && air)
                || b.action == Action::Rise && b.frame < 12
            {
                continue;
            }
            let delta = b.pos - a.pos;
            let Some(height) = connects(&a, m, delta, air) else { continue };
            let low = m.level == 1;
            if (m.level == 5 || m.level == 4 && m.damage > 10) && b.action.low() {
                continue;
            }
            if let Action::Attack(defense) = b.action
                && let Some(p) = self.book(j).strikes[&defense]
                    .parries
                    .iter()
                    .find(|p| p.level == m.level && (p.first..=p.last).contains(&b.frame) && m.limbs.contains(&p.limb))
            {
                let to = p.to;
                self.players[j].begin(to, -a.locked, false);
                self.players[i].connected = true;
                self.players[i].string_hit = false;
                self.quiet = 0;
                sound = Event::Guard;
                continue;
            }
            let blocked = match b.action {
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
            let blocked = m.level != 7 && !air && self.dummy_guard(j, b.action).unwrap_or(blocked);
            // The extended string flag keeps the practice counter
            // through a gap in hit stun. Ordinary late hits start over.
            let continuing =
                matches!(b.action, Action::Stun(..)) || (m.extended_string && a.string_hit && a.combo != 0);
            let counter = (matches!(b.action, Action::Attack(_)) && !b.connected)
                || (self.mode == Mode::Practice
                    && self.training.mode != PracticeMode::Cpu
                    && self.training.counter
                    && !continuing);
            let clean = m.clean.filter(|c| !blocked && !air && delta.length() <= f32::from(c.distance) * 0.001);
            let air_hits = if air && matches!(b.action, Action::Stun(..)) { b.air_hits } else { 0 };
            let r = if air {
                // The common airborne recoil has its own fall and landing.
                // Successive hits push the receiver farther out of range.
                Reaction {
                    motion: 0x8140,
                    frames: 50,
                    knockdown: true,
                    slide: (32, if air_hits == 0 { 15 } else { 55 }),
                    ..Reaction::default()
                }
            } else if blocked {
                m.guard
            } else if let Some(c) = clean {
                c.hit
            } else if counter && m.counter.motion != 0 {
                m.counter
            } else {
                m.hit
            };
            self.freeze = self.freeze.max(if blocked {
                3
            } else if m.damage >= 20 {
                7
            } else {
                4
            });
            self.quiet = 0;
            let impact = Impact { point: b.pos - a.locked * 0.22, height, blocked, age: 0 };
            self.impact = Some(impact);
            let target = &mut self.players[j];
            target.stagger(-a.locked, r, blocked, low);
            target.air_hits = if air { air_hits.saturating_add(1) } else { 0 };
            self.players[i].connected = true;
            self.players[i].string_hit = !blocked;
            if blocked {
                if sound != Event::Hit {
                    sound = Event::Guard
                }
                continue;
            }
            let percent = if clean.is_some() {
                150
            } else if !air {
                100
            } else if air_hits == 0 {
                70
            } else {
                50
            };
            let base = if counter { m.damage.saturating_add(m.damage / 5) } else { m.damage };
            let damage =
                clean.map_or_else(|| ((u16::from(base) * u16::from(percent) / 100) as u8).max(1), |c| c.damage);
            let target = &mut self.players[j];
            self.totals[j] = self.totals[j].saturating_add(u32::from(damage));
            target.take_damage(damage, self.mode == Mode::Practice);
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
            sound = Event::Hit;
        }
        sound
    }
    fn catch(&mut self, press: [u16; 2]) -> bool {
        for i in 0..2 {
            let j = 1 - i;
            let a = self.players[i];
            let b = self.players[j];
            let Action::Grab(hand) = a.action else { continue };
            let t = &self.book(i).throws[hand];
            let delta = b.pos - a.pos;
            if !(t.first..=t.last).contains(&a.frame)
                || delta.length() > f32::from(t.range) * 0.001
                || delta.dot(a.locked) <= 0.
                || delta.perp_dot(a.locked).abs() > 0.45
                || b.airborne()
                || b.action.low()
                || matches!(
                    b.action,
                    Action::Roll(_) | Action::Rise | Action::Stun(..) | Action::Guard(..) | Action::Side(_)
                )
            {
                continue;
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
            let hand = if dot < 0.7 { self.book(i).positional[slot].unwrap_or(hand) } else { hand };
            let t = &self.book(i).throws[hand];
            if matches!(b.action, Action::Grab(_)) || press[j] & 3 == t.escape {
                self.break_grip();
                return true;
            }
            // Side and rear clips have different local forward axes. Align
            // the initial separation to the actual grip, then follow the
            // landing without spinning the camera through a half turn.
            let separation = |[[ax, az], [bx, bz]]: [[i16; 2]; 2]| {
                Vec2::new(f32::from(az) - f32::from(bz), f32::from(ax) - f32::from(bx)).normalize_or(Vec2::X)
            };
            let Some(&first) = t.path.first() else {
                continue;
            };
            let initial = separation(first);
            let axis = delta.normalize_or(a.locked).rotate(Vec2::new(initial.x, -initial.y));
            let final_axis = axis.rotate(separation(*t.path.last().unwrap_or(&first)));
            let camera = self.screen_axis();
            let end = if self.side(i) == 0 { final_axis } else { -final_axis };
            let swap = camera.dot(end) < -0.25;
            let turn = camera.angle_to(if swap { -end } else { end });
            let pair = Pair { attacker: i, hand, axis, camera, turn, swap, origin: b.pos, frame: 0 };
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
                self.marks[3] =
                    Some((Impact { point: b.pos - a.locked * 0.22, height: 1.51, blocked: false, age: 0 }, 5));
            }
            self.quiet = 0;
            self.pair = Some(pair);
            return true;
        }
        false
    }
    fn break_grip(&mut self) {
        let axis = self.axis();
        for (i, p) in self.players.iter_mut().enumerate() {
            let face = if i == 0 { axis } else { -axis };
            p.stagger(
                face,
                Reaction { frames: 17, push: [95, 78, 50, 39, 20, 0, 0, 0], ..Default::default() },
                true,
                false,
            );
        }
        self.pair = None;
    }
    fn throw_frame(&mut self, mut pair: Pair, press: u16) -> Event {
        let i = pair.attacker;
        let j = 1 - i;
        let t = &self.data.fighters[self.players[i].fighter].throws[pair.hand];
        if pair.frame < 10 && press & 3 == t.escape {
            self.break_grip();
            return Event::Guard;
        }
        let Some(path) = t.path.get(usize::from(pair.frame)) else {
            self.pair = None;
            self.swapped ^= pair.swap;
            self.think = [0; 2];
            for p in &mut self.players {
                p.tap = (0, 0);
                p.frame = 0;
                p.buffer = None;
                p.steps = Default::default();
            }
            self.space();
            return Event::None;
        };
        let mut offset = Vec2::ZERO;
        for (side, [x, z]) in [i, j].into_iter().zip(*path) {
            let pos = pair.origin - (pair.axis * f32::from(z) + pair.axis.perp() * f32::from(x)) * 0.001;
            let mut limited = pos;
            if self.saved.is_none() {
                wall_limit(&mut limited, &self.data.arenas[self.arena]);
            }
            offset += limited - pos;
            self.players[side].pos = pos;
            self.players[side].frame = pair.frame;
            self.players[side].locked = pair.axis;
        }
        for p in &mut self.players {
            p.decay();
            p.pos += offset
        }
        pair.origin += offset;
        let mut event = Event::None;
        for &(frame, damage) in &t.hits {
            if frame != pair.frame {
                continue;
            }
            let target = &mut self.players[j];
            self.totals[j] = self.totals[j].saturating_add(u32::from(damage));
            target.take_damage(damage, self.mode == Mode::Practice);
            self.impact = Some(Impact { point: target.pos, height: 0.82, blocked: false, age: 0 });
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
        pair.frame += 1;
        self.pair = Some(pair);
        event
    }
    fn next_round(&mut self) {
        let mut next = self.fresh();
        next.wins = self.wins;
        next.round = self.round.saturating_add(1);
        next.seed = self.seed;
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
            return self.command_list(input, row);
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
        if matches!(self.phase, Phase::Intro(_))
            && !self.paused
            && !input.blurred
            && input.keys.iter().any(|(_, k)| matches!(k, Key::Start | Key::Button(_)))
        {
            self.phase = Phase::Ready(READY);
            return Event::None;
        }
        if self.mode == Mode::Demo && key(Key::Start) {
            self.mode = Mode::Solo;
            self.paused = false;
            return Event::None;
        }
        if input.blurred {
            self.paused = true
        } else if key(Key::Start) {
            if matches!(self.phase,Phase::Result(n) if n>=45) && self.finished() {
                return Event::Continue;
            }
            if !matches!(self.phase, Phase::Result(_)) || self.paused {
                self.paused = !self.paused;
            }
            return Event::None;
        }
        if self.paused {
            if self.mode == Mode::Practice {
                return self.practice_menu(input);
            } else if key(Key::Button(2)) {
                *self = self.fresh();
            }
            return Event::None;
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
            if h.age >= 15 {
                self.impact = None
            }
        }
        match self.phase {
            Phase::Intro(n) => {
                self.phase = if n >= 239 { Phase::Ready(READY) } else { Phase::Intro(n + 1) };
                return Event::None;
            }
            Phase::Ready(n) => {
                self.phase = if n <= 1 { Phase::Play } else { Phase::Ready(n - 1) };
                for p in &mut self.players {
                    p.frame += 1;
                }
                return if n == 1 { Event::Round } else { Event::None };
            }
            Phase::Result(n) => {
                for p in &mut self.players {
                    p.decay();
                    p.frame = p.frame.saturating_add(1);
                    if n == 36 && p.hp > 0 && self.wins.contains(&self.goal) {
                        p.set(Action::Win)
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
        if self.mode == Mode::Demo {
            pads[0] = self.ai(0);
        }
        match self.mode {
            Mode::Practice => pads = self.practice_pads(pads[0]),
            Mode::Versus => {}
            _ => pads[1] = self.ai(1),
        }
        let press = [pads[0] & !self.previous[0], pads[1] & !self.previous[1]];
        for i in 0..2 {
            let side = self.side(i);
            self.players[i].queue(pads[i], press[i], side, self.freeze > 0);
        }
        self.previous = pads;
        if self.freeze > 0 {
            self.freeze -= 1;
            return Event::None;
        }
        let event = if let Some(pair) = self.pair {
            self.throw_frame(pair, press[1 - pair.attacker])
        } else {
            let prior = self.players;
            for i in 0..2 {
                let opponent = &self.data.fighters[self.players[1 - i].fighter];
                let side = self.side(i);
                let roll = self.quick_roll(i, pads[i]);
                let p = &mut self.players[i];
                // A stationary opponent takes time to realign. Use the
                // previous tick for both sides so player order is irrelevant.
                let face = if i == 0 { axis } else { -axis };
                if p.action != Action::Idle || pads[i] != 0 {
                    p.turn_delay = 0;
                } else if matches!(prior[1 - i].action, Action::Side(_) | Action::SideWalk(_)) {
                    if p.turn_delay == 0 {
                        p.locked = face;
                    }
                    p.turn_delay = 26;
                } else {
                    p.turn_delay = p.turn_delay.saturating_sub(1);
                }
                p.advance(
                    &self.data.fighters[p.fighter],
                    opponent,
                    pads[i],
                    press[i],
                    prior[1 - i].pos - prior[i].pos,
                    side,
                );
                if p.action == Action::Rise
                    && p.frame == 0
                    && let Some(left) = roll
                {
                    p.set(Action::Roll(left));
                }
            }
            self.space();
            let event = self.contact();
            if event == Event::None
                && self.catch(press)
                && let Some(pair) = self.pair
            {
                self.throw_frame(pair, 0)
            } else {
                event
            }
        };
        if self.mode == Mode::Practice {
            self.quiet = self.quiet.saturating_add(1);
            if self.quiet > 120 {
                for player in &mut self.players {
                    player.hp = LIFE;
                    player.trail_ticks = 0;
                }
            }
        } else {
            self.time = self.time.saturating_sub(1);
            if self.time == 0 || self.players.iter().any(|p| p.hp == 0) {
                if let Some(pair) = self.pair.take() {
                    self.swapped = self.axis().dot(pair.camera) < 0.;
                }
                self.phase = Phase::Result(0);
                for (i, p) in self.players.iter_mut().enumerate() {
                    p.locked = if i == 0 { axis } else { -axis };
                    p.set(if p.hp == 0 { Action::Down } else { Action::Idle });
                }
                if let Some(i) = self.winner() {
                    self.wins[i] += 1;
                    return Event::Finish(i);
                }
            }
        }
        event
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
    // The legs of a tumbling target extend toward the attacker.
    let extension = if air {
        0.24
    } else if m.level == 2 && matches!(m.limbs[0], 8 | 12) {
        // The measured joint is at the wrist. Account for the fist.
        0.10
    } else {
        0.
    };
    let contact =
        |x: f32, z: f32, radius: f32| forward <= z + radius + extension && (lateral - x * 0.42).abs() <= width;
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
