//! Several players in the encounter: who plays, the computer's part, helping
//! a partner up and the common picture. The disc has a campaign for one, so
//! these rules are our own.
use super::{Action, BOOM, Body, Data, GUARD, Hero, JUMP, KICK, LIFE, POWER, PUNCH, Run, State, WIDE_BOOM};
use crate::fight::melee::{Fold, SEATS};
use glam::{Vec2, Vec3, Vec3Swizzles};
use std::rc::Rc;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Crew {
    Player,
    Computer,
    Nobody,
}
impl Crew {
    pub const ALL: [Self; 3] = [Self::Player, Self::Computer, Self::Nobody];
    pub fn name(self) -> &'static str {
        match self {
            Self::Player => "PLAYER",
            Self::Computer => "CPU",
            Self::Nobody => "NOBODY",
        }
    }
}

// Two seconds beside a partner bring him back with some of his life.
const HELP: u8 = 120;
const HELPED_LIFE: u16 = LIFE / 5 * 2;
const HELP_REACH: f32 = 1.4;
// Farther from the leader than this he is out of the common picture.
// Between two stages of a network game. The way back to the lobby takes longer.
const NEXT: u16 = 120;
const ASTRAY: f32 = 7.;
const ASTRAY_TIME: u8 = 60;

impl Hero {
    pub fn plays(&self, seat: usize) -> bool {
        self.seat == seat && self.crew == Crew::Player
    }
    /// How far a partner has helped him up, from 0 to 1.
    pub fn helped(&self) -> f32 {
        f32::from(self.help) / f32::from(HELP)
    }
}

impl Run {
    pub fn group(crew: [Crew; SEATS], data: Rc<Data>) -> Self {
        let heroes: Vec<_> = (0..SEATS).filter(|&i| crew[i] != Crew::Nobody).map(|i| Hero::new(i, crew[i])).collect();
        Self {
            shared: heroes.len() > 1,
            heroes,
            foes: vec![],
            shots: vec![],
            place: None,
            state: State::Play,
            ticks: 0,
            gold: 0,
            score: 0,
            stage: 0,
            impact: None,
            song: None,
            blank: 0,
            saved: 0,
            map: vec![],
            cast: vec![],
            data,
            globals: Default::default(),
            gone: Default::default(),
            start: Default::default(),
            freeze: 0,
            dice: 0x5eed_da7a,
            lead: 0,
            own: None,
            over: 0,
        }
    }
    /// A network game: every player has a camera of their own.
    pub fn online(human: [bool; SEATS], own: usize, data: Rc<Data>) -> Self {
        let crew = human.map(|h| if h { Crew::Player } else { Crew::Nobody });
        Self { shared: false, own: Some(own), ..Self::group(crew, data) }
    }
    pub fn again(&self) -> Self {
        let mut crew = [Crew::Nobody; SEATS];
        for h in &self.heroes {
            crew[h.seat] = h.crew;
        }
        Self::group(crew, self.data.clone())
    }
    /// Is this the end of the campaign?
    pub fn last(&self) -> bool {
        self.stage + 1 >= self.data.stages.len()
    }
    /// One tick of a network game, also after its end.
    pub fn step(&mut self, pads: [u16; SEATS]) {
        if self.state == State::Play {
            return self.play(pads);
        }
        self.over = self.over.saturating_add(1);
        // The group goes on to the next stage together.
        if self.state == State::Clear && self.over == NEXT && self.stage + 1 < self.data.stages.len() {
            let own = self.own;
            *self = Self { shared: false, own, ..self.next_stage() };
        }
    }
    /// The same group at the start of the next stage.
    pub(super) fn next_stage(&self) -> Self {
        let from = super::Progress { gold: self.gold, score: self.score, ..Self::stage_start(self.stage + 1) };
        let mut run = self.again();
        run.begin(from);
        run
    }

    // The common picture follows a player as long as one stands.
    pub(super) fn leading(&self) -> usize {
        let up = |player: bool| {
            let fits = |h: &Hero| h.jin.hp > 0 && (h.crew == Crew::Player || !player);
            if fits(&self.heroes[self.lead]) { Some(self.lead) } else { self.heroes.iter().position(fits) }
        };
        up(true).or_else(|| up(false)).unwrap_or(self.lead)
    }
    /// The hero whose picture and life this device shows.
    pub fn me(&self) -> &Hero {
        let own = self.own.and_then(|seat| self.heroes.iter().position(|h| h.seat == seat));
        &self.heroes[own.unwrap_or(self.lead)]
    }
    // The target overlay uses the very same lens as the 3D pass.
    pub fn lens(&self) -> ([f32; 3], [f32; 3], f32) {
        self.me().lens(self.place.as_ref(), if self.shared { WIDE_BOOM } else { BOOM })
    }

    pub(super) fn partners(&mut self) {
        if self.heroes.len() < 2 {
            return;
        }
        for i in 0..self.heroes.len() {
            let pos = self.heroes[i].jin.pos;
            let helper =
                |h: &Hero| h.jin.hp > 0 && h.jin.ground && h.jin.free() && h.jin.pos.distance(pos) < HELP_REACH;
            let near = self.heroes.iter().any(helper);
            let hero = &mut self.heroes[i];
            if hero.jin.hp > 0 || hero.jin.frame < 50 {
                hero.help = 0;
                continue;
            }
            hero.help = if near { hero.help + 1 } else { hero.help.saturating_sub(1) };
            if hero.help >= HELP {
                hero.help = 0;
                hero.jin.hp = HELPED_LIFE;
                hero.jin.set(Action::Rise);
            }
        }
        if self.shared {
            self.gather();
        }
    }

    // Whoever stays out of the common picture returns beside the leader.
    fn gather(&mut self) {
        let Some(place) = &self.place else { return };
        let lead = &self.heroes[self.lead].jin;
        if !lead.ground {
            return;
        }
        let (pos, facing) = (lead.pos, lead.facing);
        for (i, hero) in self.heroes.iter_mut().enumerate() {
            let far = hero.jin.pos.distance(pos) >= ASTRAY || (hero.jin.pos.y - pos.y).abs() > 3.;
            if i == self.lead || hero.jin.hp == 0 || !far {
                hero.astray = 0;
                continue;
            }
            hero.astray += 1;
            if hero.astray < ASTRAY_TIME {
                continue;
            }
            hero.astray = 0;
            let spots = [facing.perp(), -facing.perp(), -facing, facing];
            let mut body = Body::new(pos, facing, hero.jin.hp, false);
            // The first side with a floor beside him, or his own place.
            let spot = (0..4).map(|k| pos.xz() + spots[(k + i) % 4] * 1.2).find(|p| {
                let to = Vec3::new(p.x, pos.y + 1., p.y);
                place.sight(pos + Vec3::Y, to) >= 1. && place.floor(*p, pos.y - 0.5, pos.y + 0.5).is_some()
            });
            if let Some(p) = spot {
                body.travel(p - pos.xz(), place);
            }
            hero.jin = body;
            hero.locked = None;
            hero.pending = None;
        }
    }

    // The pad and the direction of a computer's hero.
    pub(super) fn think(&self, h: usize) -> (u16, Vec2) {
        let me = &self.heroes[h].jin;
        let lead = &self.heroes[self.lead].jin;
        let threat = |p: Vec3, reach: f32| {
            let near = self.foes.iter().map(|e| &e.body).filter(move |e| e.hp > 0 && e.pos.distance(p) < reach);
            near.min_by(|a, b| a.pos.distance_squared(p).total_cmp(&b.pos.distance_squared(p)))
        };
        let toward = |p: Vec3| {
            let d = (p - me.pos).xz().normalize_or_zero();
            // Around the edge of what stands in the way.
            let open = |d: Vec2| {
                let from = me.pos + Vec3::Y;
                self.place.as_ref().is_none_or(|q| q.sight(from, from + Vec3::new(d.x, 0., d.y) * 1.3) >= 1.)
            };
            let turns = [0., 0.6, -0.6, 1.2, -1.2, 1.8, -1.8];
            turns.iter().map(|a| Vec2::from_angle(*a).rotate(d)).find(|d| open(*d)).unwrap_or(d)
        };
        let fallen = self.heroes.iter().filter(|o| o.jin.hp == 0 && threat(o.jin.pos, 2.6).is_none());
        let fallen =
            fallen.min_by(|a, b| a.jin.pos.distance_squared(me.pos).total_cmp(&b.jin.pos.distance_squared(me.pos)));
        if let Some(friend) = fallen {
            let near = friend.jin.pos.distance(me.pos) < HELP_REACH - 0.3;
            return (0, if near { Vec2::ZERO } else { toward(friend.jin.pos) });
        }
        let reach = if lead.pos.distance(me.pos) < 6. { 5.5 } else { 1.8 };
        if let Some(e) = threat(me.pos, reach) {
            let dir = toward(e.pos);
            let gap = e.pos.distance(me.pos);
            // He sees most attacks coming, not all of them.
            let turn = self.ticks / 50 + h as u32;
            if gap < 1.8 && matches!(e.action, Action::Strike(_)) && !turn.is_multiple_of(3) {
                return (GUARD, dir);
            }
            if gap > 1.25 || e.fallen() {
                return (0, if gap > 1.25 { dir } else { Vec2::ZERO });
            }
            // With a full gauge he calls the devil, who also uses his eyes.
            let own = &self.heroes[h];
            if self.data.devil().is_some() && !own.devil.on && own.devil.gauge >= super::FULL {
                return (POWER | if own.previous & GUARD == 0 { GUARD } else { 0 }, Vec2::ZERO);
            }
            let beat = (self.ticks + 7 * h as u32) % 88;
            let pad = match beat {
                0 | 22 => PUNCH,
                44 => KICK,
                _ => 0,
            };
            return (pad, dir);
        }
        // Nobody is in the way: he helps to break the crystal.
        if let Some(at) = self.place.as_ref().and_then(|p| p.prize(me.pos)) {
            let dir = (at - me.pos).xz().normalize_or_zero();
            let near = at.xz().distance(me.pos.xz()) < 1.9;
            return (if near && (self.ticks + 7 * h as u32).is_multiple_of(22) { PUNCH } else { 0 }, dir);
        }
        let gap = lead.pos.distance(me.pos);
        // Up after the leader when he is on something higher.
        let hop = if gap < 4. && lead.pos.y > me.pos.y + 0.6 && self.ticks.is_multiple_of(50) { JUMP } else { 0 };
        (hop, if gap > 2.2 { toward(lead.pos) } else { Vec2::ZERO })
    }

    /// Equal on every device of a network game.
    pub fn hash(&self) -> u32 {
        let mut f = Fold::default();
        let bodies = self.heroes.iter().map(|h| &h.jin).chain(self.foes.iter().map(|e| &e.body));
        for b in bodies {
            f.add(b.pos.x.to_bits());
            f.add(b.pos.y.to_bits());
            f.add(b.pos.z.to_bits());
            f.add(b.facing.x.to_bits() ^ b.facing.y.to_bits().rotate_left(7));
            f.add(u32::from(b.hp) << 16 | b.frame & 0xffff);
        }
        for h in &self.heroes {
            f.add(h.camera.x.to_bits() ^ h.camera.y.to_bits().rotate_left(7));
            f.add(u32::from(h.help) | u32::from(h.devil.on) << 8);
            f.add(h.devil.gauge.to_bits());
        }
        f.add(self.place.as_ref().map_or(0, |p| p.mark()));
        f.add(self.ticks);
        f.add(self.dice);
        f.add(self.gold);
        f.add(self.score << 8 | u32::from(self.over));
        f.0
    }
}

/// The height of a hero's head in the room, for his marker.
pub fn overhead(b: &Body) -> f32 {
    b.pos.y + if b.hp == 0 || b.fallen() { 0.7 } else { 2.05 }
}
