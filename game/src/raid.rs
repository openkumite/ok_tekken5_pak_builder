//! Tekken Force of Tekken 4 with the fighters of Tekken 5: one to four
//! players go through four stages full of soldiers. The script of the disc
//! decides who comes and when. The fighting runs through the rules of the
//! ordinary fight, one couple at a time, as in the fight of four.
use super::melee::{Blow, Fold};
use super::*;
use crate::book::Force;
use crate::force::{Act, Field, Point, RECORDS, Rules, Seen, Stage};
use crate::terrain::Terrain;
use glam::Vec3;

pub const HEROES: usize = 4;
pub const BOSS: usize = HEROES + RECORDS;
// Who has nobody to fight turns to the place the script points to.
const PHANTOM: usize = BOSS + 1;
const SEATS: usize = PHANTOM + 1;
pub const STAGES: usize = 4;
/// The players have 160 percent of the life of a match.
pub const FULL: u16 = 230;
// A body holds this much life at most. The rest waits in reserve.
const BODY: u16 = 200;
// Tekken 4 counts 165 points of life for the 144 here.
const LIFE_T4: u16 = 165;
// The players stay together.
const LEASH: f32 = 7.;
const CHARGED: u16 = 600;
const CHAIN: u16 = 0x80;
// A player turns to opponents this close, and forgets them farther away.
const SIGHT: f32 = 6.;
const LOST: f32 = 7.5;
// The lens stays this far away and looks through the wall behind it.
const CLOSEST: f32 = 4.7;
const RESPITE: u16 = 40;
const CARD: u32 = 230;
const FALL: u32 = 170;
pub const ASK: u32 = 600;
const TALLY: u32 = 720;
const TURNS: [Vec2; HEROES] = [Vec2::ZERO, Vec2::new(-0.9, 0.), Vec2::new(0.9, 0.), Vec2::new(0., -1.)];

pub fn scaled(points: u16) -> u16 {
    ((u32::from(points) * u32::from(LIFE) + u32::from(LIFE_T4) / 2) / u32::from(LIFE_T4)).max(1) as u16
}

/// The stages as the pak holds them.
pub struct Land {
    // The books of the soldiers follow those of the fighters from here.
    pub first: usize,
    pub force: Force,
    pub scripts: Vec<Arc<Stage>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scene {
    Card,
    Play,
    // The boss or all players are down.
    Down(bool),
    Clear,
    Continue,
    Over,
    Won,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Plan {
    Wait,
    Near,
    Strike(u16),
    Around(bool),
    Back,
    Guard,
}
#[derive(Clone, Copy)]
struct Brain {
    level: u8,
    plan: Plan,
    left: u16,
    next: Option<Link>,
}

#[derive(Clone, Copy)]
pub struct Seat {
    pub player: Player,
    pub present: bool,
    pub foe: usize,
    pub controls: ranked::Settings,
    pub reserve: u16,
    pub full: u16,
    pub charge: u16,
    /// Height of the floor under the feet.
    pub floor: f32,
    // Soldiers let a player recover from the last blow.
    respite: u16,
    /// Ticks since the body came, and since it fell.
    pub age: u16,
    pub down: u16,
    hitter: usize,
    previous: u16,
    raw: u16,
    command: u16,
    think: u8,
    // The opponent is on the left of the picture.
    turned: bool,
    struck: bool,
    // This strike has already hit a barrier.
    smashed: bool,
    // Where a player without an opponent goes, and for how long.
    course: Vec2,
    paced: u8,
    astray: u16,
    // This soldier has had a free way to a player.
    met: bool,
    // A soldier that comes over the walls lands here.
    entry: Option<Vec2>,
    brain: Brain,
}
impl Seat {
    // Somebody who copies others has another style in each stage.
    fn styled(mut self, luck: Option<u32>, stage: usize, seat: usize) -> Self {
        let p = &mut self.player;
        p.style = mimic::style(p.fighter, luck, stage as u16 + 1, seat);
        p.by = p.style;
        self
    }
    fn new(fighter: usize, pos: Vec2) -> Self {
        Self {
            player: Player { runner: true, ..Player::new(fighter, pos) },
            present: false,
            foe: PHANTOM,
            controls: ranked::Settings::new(1),
            reserve: 0,
            full: FULL,
            charge: 0,
            floor: 0.,
            respite: 0,
            age: 0,
            down: 0,
            hitter: PHANTOM,
            previous: 0,
            raw: 0,
            command: 0,
            think: 0,
            turned: false,
            struck: false,
            smashed: false,
            course: Vec2::ZERO,
            paced: 0,
            astray: 0,
            met: false,
            entry: None,
            brain: Brain { level: 0, plan: Plan::Wait, left: 0, next: None },
        }
    }
    pub fn life(&self) -> u16 {
        u16::from(self.player.hp) + self.reserve
    }
    fn set_life(&mut self, life: u16) {
        self.player.hp = life.min(BODY) as u8;
        self.reserve = life - u16::from(self.player.hp);
    }
    pub fn alive(&self) -> bool {
        self.present && self.player.hp > 0
    }
}

pub struct Grip {
    pub attacker: usize,
    pub victim: usize,
    pub pair: Pair,
}

/// A line over the scene that rises from its place.
#[derive(Clone, Copy)]
pub struct Note {
    pub what: What,
    pub at: Vec3,
    pub left: u8,
}
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum What {
    Points(u16),
    Life(u16),
    Charge,
    Bonus,
}
#[derive(Clone, Copy)]
pub struct Extra {
    pub seconds: u16,
    pub left: u8,
    pub row: u8,
}
#[derive(Clone, Copy, Default)]
pub struct Chain {
    pub links: u32,
    pub left: u16,
    pub slide: i16,
    pub flash: i16,
}

/// The lens that walks behind the players. Lengths are metres.
#[derive(Clone, Copy, Debug)]
pub struct Follow {
    pub eye: Vec3,
    pub at: Vec3,
    // From the opponent to the player.
    line: Vec2,
    point: Vec2,
    yaw: f32,
    length: f32,
    rise: f32,
    near: f32,
    // How far the way from the middle to the eye is free.
    pub exit: f32,
    fresh: bool,
}
impl Default for Follow {
    fn default() -> Self {
        let zero = Vec3::ZERO;
        Self {
            eye: zero,
            at: zero,
            line: Vec2::X,
            point: Vec2::ZERO,
            yaw: 0.,
            length: 5.25,
            rise: 0.56,
            near: 5.25,
            exit: f32::INFINITY,
            fresh: true,
        }
    }
}
fn wrap(a: f32) -> f32 {
    (a + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

pub struct Raid {
    pub f: Fight,
    pub seats: Vec<Seat>,
    pub heroes: usize,
    pub grips: Vec<Grip>,
    pub blows: Vec<Blow>,
    pub sounds: Vec<u16>,
    pub door: bool,
    pub rules: Rules,
    pub terrain: Terrain,
    pub land: Arc<Land>,
    pub stage: usize,
    pub scene: Scene,
    pub clock: u32,
    pub lens: Follow,
    pub right: Vec2,
    pub notes: Vec<Note>,
    pub extras: Vec<Extra>,
    pub chain: Chain,
    pub taken: [u32; 5],
    pub totals: [u32; STAGES],
    pub bosses: [usize; STAGES],
    /// Barriers that broke, with the tick and the place, for the pieces.
    pub burst: Option<(usize, u32, Vec2, Vec2)>,
    damage: Vec<u16>,
    pub field: Field,
    reach: Vec<Vec<(u16, f32)>>,
    pub online: bool,
}

// The strikes that open an attack and how far from the hips they reach.
fn openers(b: &Book) -> Vec<(u16, f32)> {
    let follows =
        |id: u16| b.strikes.values().any(|s| s.links.iter().chain(&s.automatic).any(|l| l.to == id && s.motion != 0));
    let reach = |s: &Strike| {
        let run: i32 = s.travel.iter().take(usize::from(s.first)).map(|t| -i32::from(t[1])).sum();
        let limb = s.contacts.iter().map(|c| c[2]).max().unwrap_or(0);
        (run + i32::from(limb)) as f32 * 0.001 + 0.3
    };
    let mut out: Vec<_> = b.strikes.iter().filter(|(id, _)| !follows(**id)).map(|(&id, s)| (id, reach(s))).collect();
    if out.is_empty() {
        out = b.strikes.iter().map(|(&id, s)| (id, reach(s))).collect();
    }
    out.retain(|r| (0.7..4.).contains(&r.1));
    out
}

impl Raid {
    pub fn new(heroes: &[usize], bosses: [usize; STAGES], data: Arc<Combat>, land: Arc<Land>, seed: u32) -> Self {
        let arena = data.arenas.len() - 1;
        let mut f = Fight::new(Mode::Versus, [heroes[0]; 2], data.clone(), arena);
        f.melee = true;
        f.seed ^= seed;
        f.luck = Some(seed);
        let mut seats = vec![Seat::new(heroes[0], Vec2::ZERO); SEATS];
        for (s, &id) in seats.iter_mut().zip(heroes) {
            s.player.fighter = id;
        }
        let reach = data.fighters.iter().skip(land.first).map(openers).collect();
        let rules = Rules::new(land.scripts[0].clone(), 1, &Field::default(), &mut vec![]);
        let mut r = Self {
            f,
            seats,
            heroes: heroes.len().min(HEROES),
            grips: vec![],
            blows: vec![],
            sounds: vec![],
            door: false,
            rules,
            terrain: Terrain::new(&land.force.stages[0]),
            land,
            stage: 0,
            scene: Scene::Card,
            clock: 0,
            lens: Follow::default(),
            right: Vec2::X,
            notes: vec![],
            extras: vec![],
            chain: Chain::default(),
            taken: [0; 5],
            totals: [0; STAGES],
            bosses,
            burst: None,
            damage: vec![],
            field: Field::default(),
            reach,
            online: false,
        };
        r.enter(0);
        r
    }

    /// Start a stage from its first point with full life.
    pub fn enter(&mut self, stage: usize) {
        self.stage = stage;
        self.scene = Scene::Card;
        self.clock = 0;
        self.f.phase = Phase::Play;
        self.f.impact = None;
        self.f.thud = None;
        self.f.freeze = 0;
        self.f.broken = 0;
        for (i, s) in self.seats.iter_mut().enumerate() {
            let controls = s.controls;
            *s = Seat::new(s.player.fighter, Vec2::ZERO).styled(self.f.luck, stage, i);
            s.controls = controls;
            s.present = i < self.heroes;
            s.set_life(FULL);
        }
        // The point the players look to is no body.
        self.seats[PHANTOM].player.hp = 0;
        self.grips.clear();
        self.blows.clear();
        self.sounds.clear();
        self.notes.clear();
        self.extras.clear();
        self.burst = None;
        self.chain = Chain::default();
        self.taken = [0; 5];
        let land = self.land.clone();
        let ground = &land.force.stages[stage];
        self.damage = ground.barriers.iter().map(|b| scaled(b.health.max(1))).collect();
        self.terrain = Terrain::new(ground);
        let mut acts = vec![];
        let players = vec![Seen { hp: 1, ..Seen::default() }; self.heroes];
        self.field = Field { players, ..Field::default() };
        self.rules = Rules::new(land.scripts[stage].clone(), self.f.seed, &self.field, &mut acts);
        let ends = |&q: &usize| ground.walls.get(q).map(|w| [Vec2::from(w.a) * 1000., Vec2::from(w.b) * 1000.]);
        self.rules.gates = self.rules.stage.objects.iter().map(|o| o.quads.iter().filter_map(ends).collect()).collect();
        self.rules.lock(ground.barriers.iter().filter(|b| b.locked).map(|b| b.id));
        self.obey(acts);
        // The helicopter of the second stage is a film that START ends.
        let mut acts = vec![];
        self.rules.land(&mut acts);
        self.obey(acts);
        self.terrain.follow(ground, &self.rules.stage, &self.rules);
        self.lens = Follow::default();
        for i in 0..self.heroes {
            self.seats[i].floor = self.terrain.height(self.seats[i].player.pos).unwrap_or(0.);
            self.seats[i].player.locked = self.toward(i);
        }
        self.follow();
        self.look();
    }

    pub fn book(&self, i: usize) -> &Book {
        &self.f.data.fighters[self.seats[i].player.style]
    }
    pub fn held(&self, i: usize) -> Option<&Grip> {
        self.grips.iter().find(|g| g.attacker == i || g.victim == i)
    }
    pub fn toward(&self, i: usize) -> Vec2 {
        let s = &self.seats[i];
        let foe = if self.led(i) { self.beacon(i) } else { self.seats[s.foe].player.pos };
        (foe - s.player.pos).normalize_or(s.player.locked)
    }
    fn enemies(&self, i: usize, j: usize) -> bool {
        (i < HEROES) != (j < HEROES)
    }
    /// The first player standing leads the group.
    pub fn lead(&self) -> usize {
        (0..self.heroes).find(|&i| self.seats[i].alive()).unwrap_or(0)
    }
    /// The one whose life the right bar shows.
    pub fn target(&self) -> Option<usize> {
        let foe = self.seats[self.lead()].foe;
        if foe != PHANTOM && self.seats[foe].present { Some(foe) } else { self.seats[BOSS].present.then_some(BOSS) }
    }
    /// The way through the stage. Forward on the pad follows it.
    pub fn onward(&self) -> Vec2 {
        -self.lens.line
    }
    /// Sideways as seen by the lens, away from it.
    pub fn aside(&self) -> Vec2 {
        let side = self.onward().perp();
        let deep = self.lens.at - self.lens.eye;
        if side.dot(Vec2::new(deep.x, deep.z)) < 0. { -side } else { side }
    }
    // Whoever follows a way of its own does not turn to the opponent.
    fn led(&self, i: usize) -> bool {
        self.seats[i].foe == PHANTOM || self.seats[i].course != Vec2::ZERO
    }
    // Without an opponent a player looks to where it goes.
    fn beacon(&self, i: usize) -> Vec2 {
        let s = &self.seats[i];
        s.player.pos + s.course.try_normalize().unwrap_or(s.player.locked) * 3.
    }
    // The place that the script points to. Close to it the players keep
    // their direction.
    fn goal(&self) -> Vec2 {
        let me = self.seats[self.lead()].player.pos;
        let look = Vec2::new(self.rules.look.x, self.rules.look.z) * 0.001;
        if look.distance(me) > 1.6 || self.lens.fresh { look } else { me + self.onward() * 1.6 }
    }

    fn obey(&mut self, acts: Vec<Act>) {
        let place = |p: &Point| Vec2::new(p.at[0], p.at[2]) * 0.001;
        let turn = |p: &Point| {
            let (s, c) = (f32::from(p.facing) * (std::f32::consts::TAU / 65536.)).sin_cos();
            Vec2::new(s, c)
        };
        let land = self.land.clone();
        let ground = &land.force.stages[self.stage];
        for act in acts {
            match act {
                Act::Start(p) => {
                    let (at, face) = (place(&p), turn(&p));
                    for (i, step) in TURNS.into_iter().enumerate().take(self.heroes) {
                        let to = at + face * step.y + face.perp() * step.x;
                        let s = &mut self.seats[i].player;
                        s.pos = self.terrain.walk(at, to);
                        s.locked = face;
                    }
                }
                Act::Place { slot, at, hp, model, level } => {
                    let fighter = self.land.first + usize::from(model).min(self.reach.len().saturating_sub(1));
                    let mut s = Seat::new(fighter, place(&at));
                    s.player.locked = turn(&at);
                    s.present = true;
                    s.full = scaled(hp);
                    s.set_life(s.full);
                    // The menu's difficulty shifts the levels of the script.
                    let shift = [-2, 0, 1, 2, 3][usize::from(self.f.difficulty).min(4)];
                    s.brain.level = (i32::from(level) + shift).clamp(0, 7) as u8;
                    s.brain.left = 20;
                    let up = at.at[1] * 0.001;
                    s.floor = self.terrain.height(s.player.pos).unwrap_or(0.) + up;
                    self.survey();
                    if up > 0.5 && self.terrain.lead(s.player.pos).is_none() {
                        s.entry = self.terrain.inside(s.player.pos).filter(|p| p.distance(s.player.pos) < 6.);
                    }
                    let k = HEROES + slot;
                    self.grips.retain(|g| g.attacker != k && g.victim != k);
                    self.seats[k] = s;
                    self.seats[k].foe = self.prey(k);
                }
                Act::Boss(p) => {
                    let mut s = Seat::new(self.bosses[self.stage], place(&p)).styled(self.f.luck, self.stage, BOSS);
                    s.player.locked = turn(&p);
                    s.present = true;
                    s.set_life(FULL);
                    s.floor = self.terrain.height(s.player.pos).unwrap_or(0.);
                    self.seats[BOSS] = s;
                    self.seats[BOSS].foe = self.prey(BOSS);
                }
                Act::Fell(k) => self.fell(HEROES + k),
                Act::Remove(k) => {
                    let k = HEROES + k;
                    self.seats[k].present = false;
                    self.grips.retain(|g| g.attacker != k && g.victim != k);
                    for s in self.seats.iter_mut().filter(|s| s.foe == k) {
                        s.foe = PHANTOM;
                    }
                }
                Act::Heal { seat, amount } => {
                    let s = &mut self.seats[seat];
                    let at = Vec3::new(s.player.pos.x, s.floor + 1.2, s.player.pos.y);
                    s.set_life((s.life() + scaled(amount)).min(FULL));
                    let small = usize::from(amount >= 20) + usize::from(amount >= 50);
                    self.taken[small] += 1;
                    self.notes.push(Note { what: What::Life(amount), at, left: 60 });
                }
                Act::Charge(seat) => {
                    let s = &mut self.seats[seat];
                    s.charge = CHARGED;
                    let at = Vec3::new(s.player.pos.x, s.floor + 1.2, s.player.pos.y);
                    self.taken[3] += 1;
                    self.notes.push(Note { what: What::Charge, at, left: 60 });
                }
                Act::Burst(id) => {
                    if let Some(k) = ground.barriers.iter().position(|b| b.id == id) {
                        self.shatter(k, None);
                    }
                }
                Act::Rebuild(id) => {
                    if let Some(k) = ground.barriers.iter().position(|b| b.id == id).filter(|&k| k < 32) {
                        self.f.broken &= !(1 << k);
                    }
                }
                Act::Bonus(seconds) => {
                    let row = (0..8).find(|r| self.extras.iter().all(|e| e.row != *r)).unwrap_or(0);
                    self.extras.push(Extra { seconds, left: 64, row });
                }
                Act::Sound(code) => {
                    if code == 0x115 {
                        let s = &self.seats[self.lead()];
                        let at = Vec3::new(s.player.pos.x, s.floor + 1.2, s.player.pos.y);
                        self.taken[4] += 1;
                        self.notes.push(Note { what: What::Bonus, at, left: 60 });
                    }
                    self.sounds.push(code);
                }
                Act::Door => self.door = true,
            }
        }
    }

    // The script beats a soldier without a blow.
    fn fell(&mut self, k: usize) {
        if !self.seats[k].alive() {
            return;
        }
        self.grips.retain(|g| g.attacker != k && g.victim != k);
        let axis = self.toward(k);
        let s = &mut self.seats[k];
        s.set_life(0);
        s.player.by = s.player.style;
        let r = Reaction { motion: 0x8140, frames: 50, knockdown: true, slide: (20, 15), ..Reaction::default() };
        s.player.stagger(axis, r, false, false);
    }

    fn shatter(&mut self, k: usize, by: Option<Vec2>) {
        let land = self.land.clone();
        let b = &land.force.stages[self.stage].barriers[k];
        self.rules.broke(b.id);
        if k < 32 {
            self.f.broken |= 1 << k;
        }
        let ends = b.walls.iter().map(|&w| &land.force.stages[self.stage].walls[usize::from(w)]);
        let points: Vec<Vec2> = ends.flat_map(|w| [Vec2::from(w.a), Vec2::from(w.b)]).collect();
        let mid = points.iter().sum::<Vec2>() / points.len().max(1) as f32;
        let from = by.unwrap_or_else(|| self.seats[self.lead()].player.pos);
        self.burst = Some((k, self.f.ticks, mid, (mid - from).normalize_or(Vec2::X)));
        self.sounds.push(BREAK);
    }

    // Run a rule of the two-player fight for I facing J.
    fn couple<R>(&mut self, i: usize, j: usize, act: impl FnOnce(&mut Fight) -> R) -> R {
        if j == PHANTOM {
            self.seats[PHANTOM].player.pos = self.beacon(i);
        }
        let (a, b) = (self.seats[i], self.seats[j]);
        let f = &mut self.f;
        f.players = [a.player, b.player];
        f.previous = [a.previous, b.previous];
        f.cpu = [a.command, b.command];
        f.think = [a.think, b.think];
        f.swapped = a.turned;
        f.pair = None;
        f.settle = None;
        f.tracking = None;
        let out = act(f);
        for (seat, k) in [(i, 0), (j, 1)] {
            let s = &mut self.seats[seat];
            s.player = f.players[k];
            s.command = f.cpu[k];
            s.think = f.think[k];
        }
        out
    }

    // The reserve flows into the body after each loss.
    fn refill(&mut self, i: usize) {
        let s = &mut self.seats[i];
        let life = s.life();
        s.set_life(life);
    }

    fn prey(&self, i: usize) -> usize {
        let me = self.seats[i].player.pos;
        let near = |j: &usize| self.seats[*j].player.pos.distance_squared(me);
        let open = (0..self.heroes).filter(|&j| self.seats[j].alive());
        open.min_by(|a, b| near(a).total_cmp(&near(b))).unwrap_or(PHANTOM)
    }
    fn open(&self) -> impl Iterator<Item = usize> + '_ {
        std::iter::once(BOSS).chain((HEROES..BOSS).rev()).filter(|&k| self.seats[k].alive())
    }
    // Walls hide the others, and those far away do not hold a player.
    fn sees(&self, i: usize, j: usize, reach: f32) -> bool {
        let (a, b) = (&self.seats[i], &self.seats[j]);
        let reach = if j == BOSS { reach * 2. } else { reach };
        a.player.pos.distance(b.player.pos) <= reach
            && (a.floor - b.floor).abs() < 1.5
            && !self.terrain.blocked(a.player.pos, b.player.pos)
    }
    // Whoever is close and in front comes first, then the closest.
    fn pick(&self, i: usize) -> usize {
        let me = self.seats[i].player.pos;
        let base = self.toward(i);
        let way = |j: usize| self.seats[j].player.pos - me;
        let seen: Vec<usize> = self.open().filter(|&j| self.sees(i, j, SIGHT)).collect();
        let ahead = seen.iter().copied().filter(|&j| way(j).length() <= 2. && way(j).dot(base) > 0.);
        let ahead = ahead.min_by(|&a, &b| base.angle_to(way(a)).abs().total_cmp(&base.angle_to(way(b)).abs()));
        let near = || seen.iter().copied().min_by(|&a, &b| way(a).length().total_cmp(&way(b).length()));
        ahead.or_else(near).unwrap_or(PHANTOM)
    }
    // The next one to the left or right of the current opponent.
    fn turn_to(&self, i: usize, left: bool) -> usize {
        let foe = self.seats[i].foe;
        let me = self.seats[i].player.pos;
        let base = self.toward(i);
        let angle = |j: usize| {
            let a = base.angle_to(self.seats[j].player.pos - me).rem_euclid(std::f32::consts::TAU);
            if left { std::f32::consts::TAU - a } else { a }
        };
        let others = self.open().filter(|&j| j != foe && self.sees(i, j, SIGHT));
        others.min_by(|&a, &b| angle(a).total_cmp(&angle(b))).unwrap_or(foe)
    }

    fn separate(&mut self) {
        let solid: Vec<usize> = (0..=BOSS)
            .filter(|&i| {
                let s = &self.seats[i];
                let lies = matches!(s.player.action, Action::Ground(_) | Action::Down);
                s.present && self.held(i).is_none() && (s.player.hp > 0 || !lies)
            })
            .collect();
        for _ in 0..3 {
            let mut moved = false;
            for (n, &i) in solid.iter().enumerate() {
                for &j in &solid[n + 1..] {
                    let (a, b) = (self.seats[i].player.pos, self.seats[j].player.pos);
                    let gap = a.distance(b);
                    if gap >= GAP - 0.0001 || (self.seats[i].floor - self.seats[j].floor).abs() > 1. {
                        continue;
                    }
                    let axis = (b - a).normalize_or(self.right);
                    let half = axis * ((GAP - gap) * 0.5);
                    let (left, right) = (self.terrain.walk(a, a - half), self.terrain.walk(b, b + half));
                    let blocked = ((left - a) + (right - b)).dot(axis);
                    self.seats[i].player.pos = self.terrain.walk(left, left + axis * blocked.min(0.));
                    self.seats[j].player.pos = self.terrain.walk(right, right + axis * blocked.max(0.));
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
    }

    fn contacts(&mut self) {
        let before: Vec<Player> = self.seats.iter().map(|s| s.player).collect();
        let gripped: Vec<bool> = (0..SEATS).map(|i| self.held(i).is_some()).collect();
        let ready = |i: usize| self.seats[i].present && before[i].hp > 0 && !gripped[i];
        let strikers: Vec<usize> =
            (0..=BOSS).filter(|&i| ready(i) && matches!(before[i].action, Action::Attack(_))).collect();
        let bodies: Vec<usize> = (0..=BOSS).filter(|&i| ready(i)).collect();
        for i in strikers {
            for &j in &bodies {
                if !self.enemies(i, j)
                    || before[i].pos.distance_squared(before[j].pos) > 16.
                    || (self.seats[i].floor - self.seats[j].floor).abs() > 0.9
                {
                    continue;
                }
                let away = before[i].pos - before[j].pos;
                let face = before[j].facing(self.toward(j));
                let charged = i < HEROES && self.seats[i].charge > 0;
                // Unlike a fighter at rest, a soldier guards only on purpose.
                let open = (HEROES..BOSS).contains(&j) && self.seats[j].brain.plan != Plan::Guard;
                self.f.exposed = charged || open || face.dot(away) < 0.;
                let event = self.couple(i, j, |f| f.strike(0, &[before[i], before[j]]));
                self.f.exposed = false;
                let damage = match event {
                    Event::Hit => Some(self.seats[i].player.last_damage),
                    Event::Guard => None,
                    _ => continue,
                };
                if let Some(d) = damage {
                    if charged {
                        self.seats[j].player.take_damage(d / 2, false);
                    }
                    self.seats[j].struck = true;
                    self.refill(j);
                    if i < HEROES {
                        self.link(i, j);
                    }
                }
                self.seats[j].hitter = i;
                self.blows.push(Blow { attacker: i, victim: j, damage });
            }
        }
    }

    // Points for a hit. Blows that take somebody off the feet make a chain.
    fn link(&mut self, i: usize, j: usize) {
        let s = &self.seats[j];
        if self.notes.iter().filter(|n| matches!(n.what, What::Points(_))).count() < 20 {
            let at = Vec3::new(s.player.pos.x, s.floor + 1.1, s.player.pos.y);
            self.notes.push(Note { what: What::Points(10), at, left: 30 });
        }
        let falls = matches!(s.player.action, Action::Stun(_, _, true));
        if falls && self.seats[i].player.combo <= 1 {
            let c = &mut self.chain;
            if c.links == 0 {
                c.slide = -240;
            }
            c.links += 1;
            (c.left, c.flash) = (CHAIN, 0x80);
            self.rules.score = (self.rules.score + (c.links * 100).min(1000)).min(999_999);
        }
    }

    // The blows of the players break what stands in the way.
    fn smash(&mut self) {
        let land = self.land.clone();
        let barriers = &land.force.stages[self.stage].barriers;
        for i in 0..self.heroes {
            let s = &self.seats[i];
            let Action::Attack(id) = s.player.action else { continue };
            let m = &self.book(i).strikes[&id];
            let t = s.player.frame;
            if t < m.first || t > m.last || m.first == 0 || !s.alive() {
                self.seats[i].smashed = false;
                continue;
            }
            if s.smashed {
                continue;
            }
            let [x, _, z] = m.contacts.get(usize::from(t - m.first) + 1).map_or([0, 0, 900], |c| *c);
            let p = &s.player;
            let limb = p.pos + (p.locked * f32::from(z.max(400)) - p.locked.perp() * f32::from(x)) * 0.001;
            let damage = u16::from(m.damage);
            let near = |b: &crate::book::Barrier| {
                self.rules.breakable(b.id)
                    && self.rules.stands(b.id)
                    && self
                        .terrain
                        .distance(limb, &b.walls)
                        .min(self.terrain.distance(p.pos + p.locked * 0.4, &b.walls))
                        <= 0.45
            };
            let Some(k) = barriers.iter().position(near) else { continue };
            let from = p.pos;
            self.hit_barrier(k, damage, from);
            self.seats[i].smashed = true;
            self.f.impact =
                Some(Impact { drift: Vec2::ZERO, point: limb, height: 1.1, blocked: true, by: None, age: 0 });
        }
    }
    fn hit_barrier(&mut self, k: usize, damage: u16, from: Vec2) {
        let left = self.damage[k].saturating_sub(damage);
        self.damage[k] = left;
        if left == 0 {
            self.shatter(k, Some(from));
        } else {
            self.sounds.push(KNOCK);
        }
    }

    fn walls(&mut self) {
        let land = self.land.clone();
        for i in 0..=BOSS {
            if !self.seats[i].present
                || self.held(i).is_some()
                || !matches!(self.seats[i].player.action, Action::Stun(..))
            {
                continue;
            }
            let Some(touch) = self.terrain.touching(self.seats[i].player.pos) else { continue };
            let (hitter, before) = (self.seats[i].hitter, self.f.thud.map(|t| t.tick));
            self.f.beside = Some(touch);
            self.couple(i, hitter, |f| f.hit_wall(0));
            self.f.beside = None;
            let ticks = self.f.ticks;
            let Some(t) = &mut self.f.thud else { continue };
            if t.tick != ticks || before == Some(ticks) {
                continue;
            }
            t.side = i;
            // A body thrown into a barrier breaks it as well.
            let point = t.point;
            let barriers = &land.force.stages[self.stage].barriers;
            let open = |b: &crate::book::Barrier| self.rules.breakable(b.id) && self.rules.stands(b.id);
            if let Some(k) = barriers.iter().position(|b| open(b) && self.terrain.distance(point, &b.walls) < 0.1) {
                let from = self.seats[i].player.pos;
                self.hit_barrier(k, 30, from);
            }
        }
    }

    fn grabs(&mut self, press: &[u16; SEATS]) {
        for i in (0..self.heroes).chain([BOSS]) {
            let j = self.seats[i].foe;
            if !matches!(self.seats[i].player.action, Action::Grab(_))
                || j == PHANTOM
                || self.held(i).is_some()
                || self.held(j).is_some()
                || !self.seats[i].alive()
                || !self.seats[j].alive()
                || self.terrain.blocked(self.seats[i].player.pos, self.seats[j].player.pos)
            {
                continue;
            }
            let pair = self.couple(i, j, |f| {
                if f.grab(0, press[j])
                    && let Some(pair) = f.pair
                {
                    f.throw_frame(pair, [0; 2]);
                }
                f.pair.take()
            });
            if let Some(pair) = pair {
                self.seats[j].hitter = i;
                self.grips.push(Grip { attacker: i, victim: j, pair });
                self.fit(self.grips.len() - 1);
            }
        }
    }

    // Both bodies of a throw stay on the right side of the walls.
    fn fit(&mut self, k: usize) {
        let g = &self.grips[k];
        let (a, b) = (g.attacker, g.victim);
        let shift = |p: Vec2| self.terrain.walk(p, p) - p;
        let [u, v] = [a, b].map(|i| shift(self.seats[i].player.pos));
        let off = if u.length_squared() > v.length_squared() { u } else { v };
        for i in [a, b] {
            self.seats[i].player.pos += off;
        }
        self.grips[k].pair.origin += off;
    }

    fn hold(&mut self, pads: &[u16; SEATS]) {
        for mut g in std::mem::take(&mut self.grips) {
            let hp = self.seats[g.victim].player.hp;
            let places = [g.attacker, g.victim].map(|i| self.seats[i].player.pos);
            let pair = self.couple(g.attacker, g.victim, |f| {
                f.pair = Some(g.pair);
                f.throw_frame(g.pair, [pads[g.attacker], pads[g.victim]]);
                f.pair.take()
            });
            let damage = hp.saturating_sub(self.seats[g.victim].player.hp);
            if damage > 0 {
                self.refill(g.victim);
                self.blows.push(Blow { attacker: g.attacker, victim: g.victim, damage: Some(damage) });
            }
            if let Some(pair) = pair {
                g.pair = pair;
                self.grips.push(g);
                self.fit(self.grips.len() - 1);
            } else {
                for (i, from) in [g.attacker, g.victim].into_iter().zip(places) {
                    let p = &mut self.seats[i].player;
                    p.pos = self.terrain.walk(from, p.pos);
                }
            }
        }
    }

    // What a soldier does. Few of them attack at the same time, the others
    // stand around the player.
    fn soldier(&mut self, k: usize) -> u16 {
        let s = self.seats[k];
        let foe = s.foe;
        let Brain { level, .. } = s.brain;
        if let Some(to) = s.entry {
            let s = &mut self.seats[k];
            let way = to - s.player.pos;
            if way.length() < 0.15 {
                (s.entry, s.course) = (None, Vec2::ZERO);
            } else {
                // Over the wall while in the air.
                s.course = way.normalize();
                s.turned = s.course.dot(self.right) < 0.;
                s.player.pos += way.clamp_length_max(0.05);
                return 0;
            }
        }
        // A door has shut between them. The script may wait for this soldier to
        // fall, so it comes back to the players.
        if s.foe != PHANTOM && self.terrain.blocked(s.player.pos, self.seats[foe].player.pos) {
            let cut = self.terrain.lead(s.player.pos).is_none();
            let s = &mut self.seats[k];
            s.met |= !cut;
            s.astray = if cut && s.met { s.astray + 1 } else { 0 };
            if s.astray > 120
                && let Some(to) = self.terrain.inside(s.player.pos)
            {
                (s.astray, s.player.pos) = (0, to);
                s.floor = self.terrain.height(to).unwrap_or(s.floor);
            }
        } else {
            (self.seats[k].met, self.seats[k].astray) = (true, 0);
        }
        let s = self.seats[k];
        // A wall in between: go around it.
        self.seats[k].course = Vec2::ZERO;
        if foe != PHANTOM
            && !matches!(s.player.action, Action::Attack(_))
            && self.terrain.blocked(s.player.pos, self.seats[foe].player.pos)
            && let Some(to) = self.terrain.lead(s.player.pos)
        {
            let s = &mut self.seats[k];
            s.course = (to - s.player.pos).normalize_or(s.player.locked);
            s.turned = s.course.dot(self.right) < 0.;
            if s.player.action == Action::Idle || matches!(s.player.action, Action::Step(_)) && s.player.frame > 20 {
                s.player.set(Action::Dash(true));
            }
            return if s.turned { LEFT } else { RIGHT };
        }
        let (fore, back) = if s.turned { (LEFT, RIGHT) } else { (RIGHT, LEFT) };
        if foe == PHANTOM || self.rules.cpu_hold != 0 {
            return 0;
        }
        let way = self.seats[foe].player.pos - s.player.pos;
        let gap = way.length();
        self.f.seed = self.f.seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let dice = self.f.seed >> 16;
        let (r, side) = (dice % 100, dice & 0x100 != 0);
        if let Action::Attack(id) = s.player.action {
            let m = &self.book(k).strikes[&id];
            let mut next = s.brain.next;
            if s.player.frame <= 1 {
                // The string goes on now and then, more often if it hits.
                let more = r < 14 + 6 * u32::from(level);
                next = m.links.get(dice as usize / 128 % m.links.len().max(1)).copied().filter(|_| more);
            }
            let due = next.filter(|l| (l.first..=l.last).contains(&s.player.frame));
            let s = &mut self.seats[k];
            s.brain.next = if due.is_some() { None } else { next };
            if s.player.pending.is_none() {
                s.player.pending = due;
            }
            return 0;
        }
        let free = matches!(
            s.player.action,
            Action::Idle | Action::Step(_) | Action::Block(_) | Action::Run | Action::Dash(_)
        );
        if !free {
            return 0;
        }
        let theirs = self.seats[foe].player;
        let danger = matches!(theirs.action, Action::Attack(id) if theirs.frame == 3
            && theirs.fighter < self.land.first && self.book(foe).strikes[&id].first < 30);
        let mut plan = s.brain.plan;
        let mut left = s.brain.left.saturating_sub(1);
        if danger && gap < 2.2 && level > 2 && r < u32::from(level - 2) * 11 {
            (plan, left) = (Plan::Guard, 26);
        } else if left == 0 {
            let busy = (HEROES..BOSS).filter(|&j| {
                let o = &self.seats[j];
                j != k
                    && o.alive()
                    && o.foe == foe
                    && (matches!(o.brain.plan, Plan::Strike(_)) || matches!(o.player.action, Action::Attack(_)))
            });
            let prey = &self.seats[foe];
            let ready = prey.respite <= 3 * u16::from(level);
            let turn = ready && self.rules.hold == 0 && busy.count() < 1 + usize::from(level > 4);
            let hot = 16 + 5 * u32::from(level);
            let list = &self.reach[s.player.fighter - self.land.first];
            (plan, left) = if gap > 6. {
                (Plan::Near, 40)
            } else if turn && r < hot && !list.is_empty() {
                (Plan::Strike(list[dice as usize / 100 % list.len()].0), 100)
            } else if gap > 2.8 || self.terrain.blocked(s.player.pos, self.seats[foe].player.pos) {
                (Plan::Near, 30)
            } else {
                match r % 5 {
                    0 | 1 => (Plan::Around(side), 22),
                    2 if gap < 1.6 => (Plan::Back, 24),
                    _ => (Plan::Wait, (34 - 3 * u16::from(level)) + (r % 20) as u16),
                }
            };
        }
        let mut pad = match plan {
            Plan::Wait => 0,
            Plan::Near if gap < 2.1 => {
                left = left.min(1);
                0
            }
            Plan::Near => fore,
            Plan::Back => back,
            Plan::Guard => TARGET,
            // A press up and a release make a step to the side.
            Plan::Around(up) => match left {
                21.. => 0,
                20 => {
                    if up {
                        UP
                    } else {
                        DOWN
                    }
                }
                _ => 0,
            },
            // Another soldier was faster.
            Plan::Strike(_) if self.seats[foe].respite > 3 * u16::from(level) => {
                (plan, left) = (Plan::Wait, 20 + (r % 30) as u16);
                0
            }
            Plan::Strike(id) => {
                let reach =
                    self.reach[s.player.fighter - self.land.first].iter().find(|v| v.0 == id).map_or(1., |v| v.1);
                if gap <= reach.min(3.2) {
                    if !self.terrain.blocked(s.player.pos, self.seats[foe].player.pos) {
                        let axis = way.normalize_or(s.player.locked);
                        self.seats[k].player.begin(id, axis, true);
                        self.seats[k].smashed = false;
                    }
                    (plan, left) = (Plan::Wait, 30 + (r % 40) as u16 - 4 * u16::from(level));
                    0
                } else {
                    fore
                }
            }
        };
        // They run to a player far away.
        if pad == fore && gap > 4.2 && !matches!(s.player.action, Action::Run | Action::Dash(_)) {
            self.seats[k].player.set(Action::Dash(true));
        } else if pad == fore && gap < 3. && s.player.action == Action::Run {
            pad = 0;
        }
        let b = &mut self.seats[k].brain;
        (b.plan, b.left) = (plan, left);
        pad
    }

    // Nobody to fight: the pad leads the player anywhere, and a longer walk
    // becomes a run.
    fn stroll(&mut self, i: usize, pad: &mut u16) {
        let held = |bit: u16| f32::from(u8::from(*pad & bit != 0));
        let ahead = if self.onward().dot(self.right) < 0. { -1. } else { 1. };
        let way = self.onward() * (held(RIGHT) - held(LEFT)) * ahead + self.aside() * (held(UP) - held(DOWN));
        let s = &mut self.seats[i];
        *pad &= !(UP | DOWN | LEFT | RIGHT);
        if way == Vec2::ZERO {
            s.paced = 0;
            return;
        }
        if s.course == Vec2::ZERO {
            s.course = s.player.locked;
        }
        // Turn quickly, but not at once.
        s.course = Vec2::from_angle(s.course.angle_to(way).clamp(-0.16, 0.16)).rotate(s.course).normalize_or(way);
        s.turned = s.course.dot(self.right) < 0.;
        *pad |= if s.turned { LEFT } else { RIGHT };
        s.paced = s.paced.saturating_add(1);
        if s.paced > 14 && matches!(s.player.action, Action::Step(true)) {
            s.player.set(Action::Dash(true));
        }
    }

    fn survey(&mut self) {
        let up: Vec<Vec2> = self.seats[..self.heroes].iter().filter(|s| s.alive()).map(|s| s.player.pos).collect();
        self.terrain.survey(up.into_iter(), 90);
    }

    fn advance(&mut self, input: [u16; HEROES]) {
        let playing = self.scene == Scene::Play;
        let waiting = !playing || self.rules.hold != 0;
        let mut pads = [0u16; SEATS];
        for (i, &raw) in input.iter().enumerate().take(self.heroes) {
            let old = std::mem::replace(&mut self.seats[i].raw, raw);
            let s = self.seats[i];
            if waiting || !s.alive() {
                continue;
            }
            // Shoulder buttons with an attack of their own stay with it.
            let free = |k: usize| s.controls.mapping[4 + k] == 0;
            let edge = |bit: u16| raw & bit != 0 && old & bit == 0;
            let left = edge(SHOULDERS[0]) && free(0) || edge(TARGET);
            let right = edge(SHOULDERS[2]) && free(2) || edge(TAG);
            if left || right {
                self.seats[i].foe = self.turn_to(i, left);
            }
            let guard = if raw & SHOULDERS[3] != 0 && free(3) { TARGET } else { 0 };
            pads[i] = s.controls.pad(raw & !(TARGET | TAG)) & 0xff | guard;
            if self.seats[i].foe == PHANTOM {
                self.stroll(i, &mut pads[i]);
            } else {
                (self.seats[i].course, self.seats[i].paced) = (Vec2::ZERO, 0);
            }
        }
        // The script holds the players alone while others make their entrance.
        if playing {
            if self.clock % 20 == 1 {
                self.survey();
            }
            for k in HEROES..BOSS {
                if self.seats[k].alive() && self.held(k).is_none() {
                    pads[k] = self.soldier(k);
                }
            }
            if self.seats[BOSS].alive() && self.seats[BOSS].foe != PHANTOM && self.rules.cpu_hold == 0 {
                let foe = self.seats[BOSS].foe;
                pads[BOSS] = self.couple(BOSS, foe, |f| f.ai(0));
            }
        }
        let press: [u16; SEATS] = std::array::from_fn(|i| pads[i] & !self.seats[i].previous);
        let frozen = self.f.freeze > 0;
        for i in 0..=BOSS {
            if !self.seats[i].present {
                continue;
            }
            let flat = self.toward(i).dot(self.right);
            let s = &mut self.seats[i];
            // Straight ahead of the lens a small move must not turn the pad.
            if flat.abs() > 0.12 && s.course == Vec2::ZERO {
                s.turned = flat < 0.;
            }
            let side = usize::from(s.turned);
            s.player.queue(pads[i], press[i], side, frozen);
            s.previous = pads[i];
        }
        if frozen {
            self.f.freeze -= 1;
            return;
        }
        self.hold(&pads);
        let prior: Vec<Player> = self.seats.iter().map(|s| s.player).collect();
        let gripped: Vec<bool> = (0..SEATS).map(|i| self.held(i).is_some()).collect();
        for i in 0..=BOSS {
            if !self.seats[i].present || gripped[i] {
                continue;
            }
            let foe = self.seats[i].foe;
            if prior[i].hp == 0 {
                self.couple(i, foe, |f| f.settle_body(0));
            } else {
                let other = if self.led(i) {
                    self.seats[PHANTOM].player.pos = self.beacon(i);
                    self.seats[PHANTOM].player
                } else {
                    prior[foe]
                };
                let mutual = self.seats[foe].foe == i;
                let uncross = !self.led(i) && !gripped[foe] && other.hp > 0 && (!mutual || i < foe);
                let axis = (other.pos - prior[i].pos).normalize_or(prior[i].locked);
                let couple = [prior[i], other];
                self.couple(i, if self.led(i) { PHANTOM } else { foe }, |f| {
                    if uncross {
                        f.uncross(&couple);
                    }
                    f.step(0, pads[i], press[i], &couple, axis);
                });
            }
        }
        for i in 0..=BOSS {
            if self.seats[i].present && !gripped[i] && self.seats[i].entry.is_none() {
                self.seats[i].player.pos = self.terrain.walk(prior[i].pos, self.seats[i].player.pos);
            }
        }
        self.leash(&prior);
        self.separate();
        if playing {
            self.contacts();
            self.smash();
            self.separate();
        }
        self.walls();
        if playing && self.blows.is_empty() {
            self.grabs(&press);
        }
        self.choose();
    }

    fn leash(&mut self, prior: &[Player]) {
        let lead = self.lead();
        let (home, floor) = (self.seats[lead].player.pos, self.seats[lead].floor);
        for i in (0..self.heroes).filter(|&i| i != lead) {
            let s = &mut self.seats[i];
            let (was, now) = (prior[i].pos.distance(home), s.player.pos.distance(home));
            if s.player.hp > 0 && now > LEASH && now > was {
                s.player.pos = prior[i].pos;
            }
            // Whoever is left behind joins the first player again.
            s.astray = if s.player.hp > 0 && now > LEASH + 2. { s.astray + 1 } else { 0 };
            if s.astray > 90 {
                (s.astray, s.floor) = (0, floor);
                s.player.pos = self.terrain.walk(home, home + TURNS[i]);
            }
        }
    }

    fn choose(&mut self) {
        for i in 0..self.heroes {
            let foe = self.seats[i].foe;
            if self.seats[i].alive() && (foe == PHANTOM || !self.seats[foe].alive() || !self.sees(i, foe, LOST)) {
                let busy = matches!(self.seats[i].player.action, Action::Attack(_) | Action::Grab(_));
                if self.held(i).is_none() && !(busy && foe != PHANTOM) {
                    self.seats[i].foe = self.pick(i);
                }
            }
        }
        for k in HEROES..=BOSS {
            let s = &self.seats[k];
            let gone = s.foe == PHANTOM || !self.seats[s.foe].alive();
            if s.alive() && (gone || self.f.ticks as usize % 32 == k && !matches!(s.player.action, Action::Attack(_))) {
                self.seats[k].foe = self.prey(k);
            }
        }
    }

    // The first player leads the lens. It looks past the opponent from
    // behind and a little from the side.
    fn follow(&mut self) {
        let alive: Vec<Vec2> =
            (0..self.heroes).filter(|&i| self.seats[i].alive()).map(|i| self.seats[i].player.pos).collect();
        let lead = self.lead();
        let me = &self.seats[lead];
        let mid = if alive.is_empty() { me.player.pos } else { alive.iter().sum::<Vec2>() / alive.len() as f32 };
        let spread = alive.iter().map(|p| p.distance(mid)).fold(0., f32::max);
        let foe = if me.foe == PHANTOM { self.goal() } else { self.seats[me.foe].player.pos };
        let floor = me.floor;
        let c = &mut self.lens;
        c.point = if c.fresh { foe } else { c.point + (foe - c.point) * if me.foe == PHANTOM { 0.03 } else { 0.06 } };
        let line = mid - c.point;
        if c.fresh || line.length_squared() >= 0.3 {
            c.line = line.normalize_or(c.line);
        }
        let angle = |v: Vec2| v.y.atan2(v.x);
        let base = angle(c.line);
        let off = wrap(c.yaw - base);
        let (low, high) = (-40_f32.to_radians(), -35_f32.to_radians());
        let target = mid - c.line * 1.2;
        let at = Vec3::new(target.x, floor + 1., target.y);
        let length = 5.25 + 1.1 * spread;
        // Where a wall is in the way the lens swings to the freer side.
        let room = |yaw: f32| {
            let ray = Vec2::from_angle(yaw);
            let ends = [-0.6, 0., 0.6].map(|side| ray * length + ray.perp() * side);
            let ahead =
                ends.map(|e| self.terrain.exit(target, e.normalize_or(ray))).into_iter().fold(f32::MAX, f32::min);
            // The way to the player has to be free as well.
            let own = target + ray * length - mid;
            let share = self.terrain.exit(mid, own.normalize_or(ray)) / own.length().max(0.1);
            ahead.min(share * (length + 0.3)).min(length + 0.3)
        };
        let usual = base + if c.fresh { high } else { off.clamp(low, high) };
        let yaw = if room(usual) >= length {
            usual
        } else {
            let swings = (-8..=8).map(|k| base + k as f32 * 12_f32.to_radians()).chain([usual]);
            // Stay near the present side unless another is clearly better.
            let wide = |yaw: f32| (wrap(yaw - base).abs() - 0.7).max(0.);
            let turn = |yaw: f32| wrap(yaw - if c.fresh { usual } else { c.yaw }).abs();
            let score = |yaw: f32| room(yaw) - 0.8 * turn(yaw) - 1.5 * wide(yaw);
            swings.max_by(|a, b| score(*a).total_cmp(&score(*b))).unwrap_or(usual)
        };
        if c.fresh {
            (c.at, c.yaw, c.length, c.rise) = (at, yaw, length, 0.62 + 0.25 * spread);
        } else {
            c.at += (at - c.at) * 0.08;
            c.yaw = wrap(c.yaw + wrap(yaw - c.yaw) * 0.04);
            c.length += (length - c.length) * 0.05;
            c.rise += (0.62 + 0.25 * spread - c.rise) * 0.05;
        }
        let first = std::mem::take(&mut c.fresh);
        // In a narrow place the lens comes a little closer.
        let ray = Vec2::from_angle(c.yaw);
        let at = Vec2::new(c.at.x, c.at.z);
        let own = at + ray * c.length - mid;
        let share = self.terrain.exit(mid, own.normalize_or(ray)) / own.length().max(0.1);
        let exit = self.terrain.exit(at, ray).min(share * c.length);
        let room = (exit - 0.3).clamp(CLOSEST, c.length);
        c.near = if first { room } else { c.near + (room - c.near) * if room < c.near { 0.2 } else { 0.05 } };
        c.exit = exit;
        let back = ray * c.near;
        c.eye = c.at + Vec3::new(back.x, c.rise, back.y);
        self.right = Vec2::new(back.y, -back.x).normalize_or(Vec2::X);
    }

    // What the script sees of the fight.
    fn look(&mut self) {
        let seen = |s: &Seat| Seen {
            at: Vec3::new(s.player.pos.x * 1000., 1000., s.player.pos.y * 1000.),
            hp: if s.present { i32::from(s.life()) } else { 0 },
            struck: s.struck,
        };
        self.field = Field {
            players: self.seats[..self.heroes].iter().map(seen).collect(),
            soldiers: std::array::from_fn(|k| seen(&self.seats[HEROES + k])),
            boss: seen(&self.seats[BOSS]),
        };
        for s in &mut self.seats {
            s.struck = false;
        }
    }

    fn play(&mut self, pads: [u16; HEROES]) {
        let mut acts = vec![];
        let ground = |v: Vec3| Vec2::new(v.x, v.z) * 0.001;
        let lay: Vec<Vec3> = self.rules.items.iter().map(|i| i.at).collect();
        self.rules.tick(&self.field, &mut acts);
        // Thrown items stay on this side of the walls.
        if self.rules.items.len() == lay.len() {
            for (item, from) in self.rules.items.iter_mut().zip(lay) {
                if item.at != from && self.terrain.blocked(ground(from), ground(item.at)) {
                    item.stop(from);
                }
            }
        }
        let points: Vec<_> =
            acts.iter().filter_map(|a| if let Act::Remove(k) = a { Some(HEROES + k) } else { None }).collect();
        self.obey(acts);
        self.grips.retain(|g| !points.contains(&g.victim));
        let land = self.land.clone();
        self.terrain.follow(&land.force.stages[self.stage], &self.rules.stage, &self.rules);
        self.advance(pads);
        for i in 0..=BOSS {
            let s = &mut self.seats[i];
            if !s.present {
                continue;
            }
            s.age = s.age.saturating_add(1);
            s.charge = s.charge.saturating_sub(1);
            // Nobody starts an attack on a player who still reels.
            let reels = matches!(s.player.action, Action::Stun(..) | Action::Ground(_) | Action::Rise);
            s.respite = if reels { RESPITE } else { s.respite.saturating_sub(1) };
            s.down = if s.player.hp == 0 { s.down.saturating_add(1) } else { 0 };
            if let Some(y) = self.terrain.height(s.player.pos) {
                // Down a step one falls, up a step one climbs quickly.
                s.floor += (y - s.floor).clamp(-0.12, 0.16);
            }
        }
        self.look();
        self.follow();
        let c = &mut self.chain;
        if c.left > 0 {
            c.left -= 1;
            if c.left < 12 {
                c.slide -= 20;
            } else {
                c.slide = (c.slide + 20).min(0);
                c.flash = (c.flash - 8).max(0);
            }
            if c.left == 0 {
                c.links = 0;
            }
        }
    }

    /// Points of a finished stage: the time, the life and the items.
    pub fn bonus(&self) -> [u32; 7] {
        let life = u32::from(self.seats[self.lead()].life()) * 100 / u32::from(FULL);
        let worth = [10, 30, 50, 100, 7650];
        let mut out = [0; 7];
        out[0] = self.rules.timer / 60 * 100;
        out[1] = life * 100;
        for k in 0..5 {
            out[2 + k] = self.taken[k] * worth[k];
        }
        out
    }
    pub fn total(&self) -> u32 {
        self.totals.iter().sum()
    }

    fn change(&mut self, scene: Scene) {
        self.scene = scene;
        self.clock = 0;
    }

    /// KEYS drive the pause and are empty online. Every other choice comes
    /// from the pads, so that all computers make the same one.
    pub fn tick(&mut self, input: &Input) -> Event {
        let key = |k| input.keys.iter().any(|v| v.1 == k);
        self.blows.clear();
        self.sounds.clear();
        self.door = false;
        if self.f.paused {
            let event = self.f.battle_menu(input);
            if !self.f.paused {
                for (s, c) in self.seats.iter_mut().zip(self.f.controls) {
                    s.controls = c;
                }
                for s in &mut self.seats {
                    s.previous = u16::MAX;
                }
            }
            return event;
        }
        if !self.online {
            if key(Key::Back) {
                return Event::Leave;
            }
            if matches!(self.scene, Scene::Play) && (input.blurred || key(Key::Start)) {
                self.f.paused = true;
                self.f.menu = ranked::Menu::default();
                return Event::None;
            }
        }
        self.f.ticks = self.f.ticks.wrapping_add(1);
        self.clock += 1;
        let pads: [u16; HEROES] = std::array::from_fn(|i| input.pads[i]);
        let mut accept = !self.online && key(Key::Start);
        if self.scene != Scene::Play {
            for (s, pad) in self.seats.iter_mut().zip(pads).take(self.heroes) {
                accept |= pad & 15 & !s.raw != 0;
                s.raw = pad;
            }
        }
        for s in &mut self.seats {
            s.player.trail_ticks = s.player.trail_ticks.saturating_sub(1);
        }
        if let Some(h) = &mut self.f.impact {
            h.age += 1;
            if h.age >= if h.blocked { 15 } else { 26 } {
                self.f.impact = None;
            }
        }
        self.notes.retain_mut(|n| {
            n.left -= 1;
            n.at.y += 0.012;
            n.left > 0
        });
        self.extras.retain_mut(|e| {
            e.left -= 1;
            e.left > 0
        });
        match self.scene {
            Scene::Card => {
                if self.clock >= CARD || accept && self.clock > 40 {
                    self.change(Scene::Play);
                    for s in &mut self.seats {
                        s.previous = u16::MAX;
                    }
                    return Event::Round;
                }
            }
            Scene::Play => {
                self.play(pads);
                if let Some(won) = self.rules.over {
                    self.change(Scene::Down(won));
                    return Event::Finish(usize::from(!won));
                }
                if self.blows.iter().any(|b| b.damage.is_some()) {
                    return Event::Hit;
                }
                if !self.blows.is_empty() {
                    return Event::Guard;
                }
            }
            Scene::Down(won) => {
                self.play([0; HEROES]);
                if won && self.clock > 60 {
                    for i in 0..self.heroes {
                        let held = self.held(i).is_some();
                        let p = &mut self.seats[i].player;
                        if p.hp > 0 && !held {
                            p.celebrate(&self.f.data.fighters[p.origin()]);
                        }
                    }
                }
                if self.clock >= FALL + if won { 90 } else { 0 } {
                    if won {
                        self.totals[self.stage] = self.rules.score + self.bonus().iter().sum::<u32>();
                    }
                    self.change(if won { Scene::Clear } else { Scene::Continue });
                }
            }
            Scene::Clear => {
                if self.clock >= TALLY || accept && self.clock > 60 {
                    if self.stage + 1 < STAGES {
                        self.enter(self.stage + 1);
                    } else {
                        self.change(Scene::Won);
                    }
                }
            }
            Scene::Continue => {
                if accept && self.clock > 20 {
                    self.enter(self.stage);
                } else if self.clock >= ASK {
                    self.change(Scene::Over);
                }
            }
            Scene::Over => {
                if self.clock >= 300 || accept && self.clock > 60 {
                    return Event::Continue;
                }
            }
            Scene::Won => {
                if self.clock >= 1200 || accept && self.clock > 90 {
                    return Event::Continue;
                }
            }
        }
        Event::None
    }

    /// Everything the next tick reads and that two computers could
    /// disagree on.
    pub fn hash(&self) -> u32 {
        let mut h = Fold::default();
        for s in self.seats.iter().filter(|s| s.present) {
            h.player(&s.player);
            h.add(s.foe as u32 | u32::from(s.reserve) << 8 | u32::from(s.turned) << 31);
        }
        h.add(self.f.seed);
        h.add(self.f.ticks);
        h.add(self.rules.timer);
        h.add(self.rules.score);
        h.add(self.right.x.to_bits());
        h.0
    }
}

// Sounds of our own among those of the script.
pub const BREAK: u16 = 1;
pub const KNOCK: u16 = 2;
