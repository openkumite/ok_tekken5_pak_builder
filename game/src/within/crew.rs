//! Several players in the encounter: who plays, the computer's part, helping
//! a partner up and the common picture. The disc has a campaign for one, so
//! these rules are our own.
use super::{Action, BOOM, Body, FLOOR, GUARD, Hero, KICK, PUNCH, Room, Run, State, WIDE_BOOM, allowed};
use crate::fight::melee::{Fold, SEATS};
use glam::Vec2;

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
const HELPED_LIFE: u8 = 40;
const HELP_REACH: f32 = 1.4;
// Farther from the leader than this he is out of the common picture.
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
    pub fn group(crew: [Crew; SEATS]) -> Self {
        let heroes: Vec<_> = (0..SEATS).filter(|&i| crew[i] != Crew::Nobody).map(|i| Hero::new(i, crew[i])).collect();
        Self {
            room: Room::new(heroes.len()),
            shared: heroes.len() > 1,
            heroes,
            state: State::Play,
            ticks: 0,
            lead: 0,
            own: None,
            over: 0,
        }
    }
    /// A network game: every player has a camera of their own.
    pub fn online(human: [bool; SEATS], own: usize) -> Self {
        let crew = human.map(|h| if h { Crew::Player } else { Crew::Nobody });
        Self { shared: false, own: Some(own), ..Self::group(crew) }
    }
    pub fn again(&self) -> Self {
        let mut crew = [Crew::Nobody; SEATS];
        for h in &self.heroes {
            crew[h.seat] = h.crew;
        }
        Self::group(crew)
    }
    /// One tick of a network game, also after its end.
    pub fn step(&mut self, pads: [u16; SEATS]) {
        if self.state == State::Play { self.play(pads) } else { self.over = self.over.saturating_add(1) }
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
        self.me().lens(&self.room, if self.shared { WIDE_BOOM } else { BOOM })
    }

    pub(super) fn partners(&mut self) {
        if !self.room.group {
            return;
        }
        for i in 0..self.heroes.len() {
            let pos = self.heroes[i].jin.pos;
            let helper =
                |h: &Hero| h.jin.hp > 0 && h.jin.air == 0 && h.jin.free() && h.jin.pos.distance(pos) < HELP_REACH;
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
        let lead = &self.heroes[self.lead].jin;
        let (pos, facing, pass) = (lead.pos, lead.facing, self.room.pass);
        for (i, hero) in self.heroes.iter_mut().enumerate() {
            if i == self.lead || hero.jin.hp == 0 || hero.jin.pos.distance(pos) < ASTRAY {
                hero.astray = 0;
                continue;
            }
            hero.astray += 1;
            if hero.astray < ASTRAY_TIME {
                continue;
            }
            hero.astray = 0;
            let spots = [facing.perp(), -facing.perp(), -facing, facing];
            let spot = (0..4).map(|k| pos + spots[(k + i) % 4] * 1.2).find(|&p| allowed(p, pass, 0.34));
            hero.jin = Body { hp: hero.jin.hp, ..Body::new(spot.unwrap_or(pos), facing, 0) };
            hero.locked = None;
            hero.pending = None;
        }
    }

    // The pad and the direction of a computer's hero.
    pub(super) fn think(&self, h: usize) -> (u16, Vec2) {
        let me = &self.heroes[h].jin;
        let lead = &self.heroes[self.lead].jin;
        let threat = |p: Vec2, reach: f32| {
            let near = self.room.soldiers.iter().filter(move |e| e.hp > 0 && e.pos.distance(p) < reach);
            near.min_by(|a, b| a.pos.distance_squared(p).total_cmp(&b.pos.distance_squared(p)))
        };
        let toward = |p: Vec2| (route(me.pos, p) - me.pos).normalize_or_zero();
        let fallen = self.heroes.iter().filter(|o| o.jin.hp == 0 && threat(o.jin.pos, 2.6).is_none());
        let fallen =
            fallen.min_by(|a, b| a.jin.pos.distance_squared(me.pos).total_cmp(&b.jin.pos.distance_squared(me.pos)));
        if let Some(friend) = fallen {
            let near = friend.jin.pos.distance(me.pos) < HELP_REACH - 0.3;
            return (0, if near { Vec2::ZERO } else { toward(friend.jin.pos) });
        }
        let reach = if lead.pos.distance(me.pos) < 6. { 5.5 } else { 1.8 };
        if me.pos.y >= 39.
            && let Some(e) = threat(me.pos, reach)
        {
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
            let beat = (self.ticks + 7 * h as u32) % 88;
            let pad = match beat {
                0 | 22 => PUNCH,
                44 => KICK,
                _ => 0,
            };
            return (pad, dir);
        }
        (0, if lead.pos.distance(me.pos) > 2.2 { toward(lead.pos) } else { Vec2::ZERO })
    }

    /// Equal on every device of a network game.
    pub fn hash(&self) -> u32 {
        let mut f = Fold::default();
        let bodies = self.heroes.iter().map(|h| &h.jin).chain(&self.room.soldiers);
        for b in bodies {
            f.add(b.pos.x.to_bits());
            f.add(b.pos.y.to_bits());
            f.add(b.facing.x.to_bits() ^ b.facing.y.to_bits().rotate_left(7));
            f.add(u32::from(b.hp) << 24 | (b.frame & 0xffff) << 8 | u32::from(b.air));
        }
        for h in &self.heroes {
            f.add(h.camera.x.to_bits() ^ h.camera.y.to_bits().rotate_left(7));
            f.add(u32::from(h.help) << 8 | u32::from(h.wait));
        }
        f.add(self.ticks);
        f.add(self.room.score << 8 | u32::from(self.over));
        f.0
    }
}

// The walkway has two bends. Go through the next one first.
fn route(from: Vec2, to: Vec2) -> Vec2 {
    let part = |p: Vec2| if p.y < 21. { 0 } else { usize::from(p.y >= 38.5) + 1 };
    match (part(from), part(to)) {
        (0, 1 | 2) => {
            if from.x > 113. {
                Vec2::new(112., 20.)
            } else {
                Vec2::new(112., 24.)
            }
        }
        (1, 2) => Vec2::new(111.5, 40.5),
        (1, 0) => Vec2::new(112., 20.),
        (2, 0 | 1) => {
            if from.x > 110.5 {
                Vec2::new(112., 36.)
            } else {
                Vec2::new(111.8, 39.5)
            }
        }
        _ => to,
    }
}

/// The height of a hero's head over the floor of the room, for his marker.
pub fn overhead(b: &Body) -> f32 {
    FLOOR + if b.hp == 0 || b.fallen() { 0.7 } else { 2.05 } + b.height()
}
