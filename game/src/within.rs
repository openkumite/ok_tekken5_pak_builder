//! Devil Within: Jin's way through the stages of the disc, alone or with
//! others. Metres and ticks of 60 Hz. The rooms bring their own rules.
use crate::{
    Page, Session, audio,
    book::{Area, Brawler, Within},
    fight::Impact,
};
use glam::{Vec2, Vec3, Vec3Swizzles};
use kumite_sdk::{self as sdk, Input, Key, button};
use std::{
    collections::{BTreeMap, BTreeSet},
    rc::Rc,
};

mod body;
mod crew;
mod devil;
mod foes;
mod reactor;
mod solid;
pub mod stage;
mod vm;
pub use body::Body;
use body::{Action, pace, turn};
pub use crew::{Crew, overhead};
use devil::POWER;
pub use devil::{Devil, FULL};
pub use foes::{Enemy, Shot};
use stage::{Event, Item, Place, Way};
use vm::Globals;

#[derive(serde::Deserialize)]
pub struct Assets {
    pub stages: Vec<Stage>,
    pub hud: Vec<Hud>,
    pub moves: String,
    /// The models of the fighters by their codes.
    pub actors: BTreeMap<String, String>,
    pub items: String,
    /// Empty when the pak was built without music.
    #[serde(default)]
    pub music: BTreeMap<String, crate::Tune>,
}
#[derive(serde::Deserialize)]
pub struct Stage {
    pub name: String,
    pub rooms: Vec<Room>,
}
#[derive(serde::Deserialize)]
pub struct Room {
    pub file: String,
    pub layout: String,
    pub fog: Option<[f32; 5]>,
}
impl Room {
    /// Its name on the disc, such as `lab_A_001`.
    pub fn id(&self) -> &str {
        self.layout.rsplit('/').next().unwrap_or("").trim_end_matches(".room")
    }
}

/// Is this node of a room, or of what lies around, ever moved?
pub fn moves(node: &str) -> bool {
    const LOOSE: [&str; 9] = [
        "BossStage04_Sat",
        "BossStage04_Cry",
        "BossStage04_Core",
        "doorA_col",
        "doorA_key",
        "floorA_fal",
        "boxD",
        "switchA",
        "pendulum",
    ];
    node.starts_with("gold_")
        || node.starts_with("life_")
        || node.starts_with("gim_") && (LOOSE.iter().any(|l| node.contains(l)) || node.contains("trestleB"))
}

/// What the row of the menu starts.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Entry {
    #[default]
    New,
    Saved,
    Group,
    Stage(usize),
}
impl Entry {
    fn all(stages: usize) -> Vec<Self> {
        let mut all = vec![Self::New];
        all.extend(sdk::saved(SAVE).map(|_| Self::Saved));
        all.push(Self::Group);
        all.extend((0..stages).map(Self::Stage));
        all
    }
    pub fn label(self) -> String {
        match self {
            Self::New => "NEW GAME".into(),
            Self::Saved => "CONTINUE".into(),
            Self::Group => "CO-OP".into(),
            Self::Stage(n) => format!("STAGE {}", n + 1),
        }
    }
}
#[derive(serde::Deserialize)]
pub struct Hud {
    pub file: String,
    pub slot: u32,
}

pub const LIFE: u16 = 500;
pub const ALONE: [Crew; 4] = [Crew::Player, Crew::Nobody, Crew::Nobody, Crew::Nobody];
// Every seat but the first wears another shade.
pub const TINTS: [Option<[f32; 3]>; 4] =
    [None, Some([0.78, 0.92, 1.35]), Some([0.8, 1.12, 0.78]), Some([1.22, 1.08, 0.72])];
/// So many bodies of enemies are ready in a room at most.
pub const CAST: usize = 14;
const PUNCH: u16 = 1;
const GUARD: u16 = 2;
const KICK: u16 = 4;
const JUMP: u16 = 8;
const LOCK: u16 = button::TAG | button::SHOULDERS[2];
const CHANGE: u16 = button::SHOULDERS[1] | button::TARGET;
const BOOM: f32 = 4.6;
// One picture for several players needs more room.
const WIDE_BOOM: f32 = 6.4;
const SEEN: f32 = 9.;
const BLANK: u16 = 20;
// The columns of the inputs in the move table.
const BY_PUNCH: usize = 0;
const BY_KICK: usize = 1;
const BY_BOTH: usize = 3;
const RUN_PUNCH: usize = 4;
const RUN_KICK: usize = 5;
const AIR_PUNCH: usize = 6;
const AIR_KICK: usize = 7;
const FALLEN_PUNCH: usize = 8;
const FORWARD_KICK: usize = 9;
const GUARD_PUNCH: usize = 10;
const GUARD_KICK: usize = 11;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum State {
    Play,
    Paused,
    Defeat,
    Clear,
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
    // Which buttons wait for their turn, and for how long.
    pending: Option<(u16, u8)>,
    /// The foe he looks at, by his place in the layout.
    pub locked: Option<usize>,
    pub hits: u8,
    combo_time: u8,
    // How far a partner has helped him up, and how long he is out of sight.
    help: u8,
    astray: u8,
    pub devil: Devil,
}

fn right(v: Vec2) -> Vec2 {
    v.perp()
}

impl Hero {
    fn new(seat: usize, crew: Crew) -> Self {
        Self {
            jin: Body::new(Vec3::ZERO, Vec2::Y, LIFE, false),
            seat,
            crew,
            camera: Vec2::Y,
            heading: Vec2::Y,
            shoulder: 0.,
            camera_rise: 0.,
            previous: 0,
            pending: None,
            locked: None,
            hits: 0,
            combo_time: 0,
            help: 0,
            astray: 0,
            devil: Devil::default(),
        }
    }

    // The target overlay uses the very same lens as the 3D pass.
    fn lens(&self, place: Option<&Place>, boom: f32) -> ([f32; 3], [f32; 3], f32) {
        let feet = self.jin.pos.with_y(self.jin.pos.y - self.camera_rise);
        let ahead = Vec3::new(self.camera.x, 0., self.camera.y);
        let side = right(self.camera) * self.shoulder;
        // Look over the partners who follow the leader.
        let above = if boom > BOOM { 1.25 } else { 0. };
        let head = feet + Vec3::Y * 1.55;
        let want = feet - ahead * boom + Vec3::new(side.x, 2.16 + above, side.y);
        let open = |from: Vec3, to: Vec3| place.map_or(1., |p| p.sight(from, to));
        let k = (open(head, want) - 0.18 / boom).clamp(0.08, 1.);
        let mut eye = head + (want - head) * k;
        // Close to a wall look down over his shoulder.
        let t = 1. - k;
        let close = t * t * (3. - 2. * t);
        let up = eye + Vec3::Y * 1.7 * close;
        eye += (up - eye) * (open(eye, up) - 0.12).clamp(0., 1.);
        let aim = feet + ahead * (1.25 - 1.04 * close) + Vec3::Y * (1.48 - 0.5 * close);
        (eye.into(), aim.into(), 2. * (0.75 * 31_f32.to_radians().tan()).atan())
    }

    fn direction(&mut self, foes: &[Enemy], pad: u16, shared: Option<Vec2>) -> Vec2 {
        let axes = button::UP | button::DOWN | button::LEFT | button::RIGHT;
        let held = |k| f32::from(u8::from(pad & k != 0));
        let forward = held(button::UP) - held(button::DOWN);
        let side = held(button::RIGHT) - held(button::LEFT);
        // Keep the direction of a held stick in world space as the
        // camera swings round. A fresh deflection uses the new camera.
        if let (Some(e), None) = (self.target(foes), shared) {
            self.heading = (e.body.flat() - self.jin.flat()).normalize_or(self.camera);
        } else if (pad ^ self.previous) & (axes | LOCK) != 0 {
            self.heading = shared.unwrap_or(self.camera);
        }
        (self.heading * forward + right(self.heading) * side).normalize_or_zero()
    }

    pub fn target<'a>(&self, foes: &'a [Enemy]) -> Option<&'a Enemy> {
        foes.iter().find(|e| Some(e.index) == self.locked)
    }

    fn lock(&mut self, foes: &[Enemy], pad: u16, press: u16) {
        if pad & LOCK == 0 || self.jin.hp == 0 {
            self.locked = None;
            return;
        }
        let gap = |e: &Enemy| e.body.pos.distance(self.jin.pos);
        let mut seen: Vec<_> = foes.iter().filter(|e| e.body.hp > 0 && !e.body.fallen() && gap(e) < SEEN).collect();
        seen.sort_by(|a, b| gap(a).total_cmp(&gap(b)).then(a.index.cmp(&b.index)));
        let current = seen.iter().position(|e| Some(e.index) == self.locked);
        let next = match current {
            Some(_) if press & CHANGE != 0 => {
                // The next one by number, so that the button visits all.
                let own = self.locked.unwrap_or(0);
                let after = seen.iter().filter(|e| e.index > own).min_by_key(|e| e.index);
                after.or_else(|| seen.iter().min_by_key(|e| e.index)).copied()
            }
            Some(i) => Some(seen[i]),
            None => seen.first().copied(),
        };
        self.locked = next.map(|e| e.index);
    }

    fn steer(&mut self, foes: &[Enemy], dir: Vec2) {
        // The picture follows a jump only partly, and a fall at once.
        let lift = if self.jin.ground { 0. } else { self.jin.authored() * 0.39 };
        self.camera_rise += (lift - self.camera_rise) * 0.14;
        let target = self.target(foes).map(|e| e.body.flat() - self.jin.flat());
        // Keep the target visible past Jin's shoulder. Keep the chosen
        // side until release, even when a sidestep crosses the centre.
        let offset = match target {
            Some(_) if self.shoulder.abs() < 0.08 => 1.62,
            Some(_) => 1.62_f32.copysign(self.shoulder),
            None => 0.,
        };
        self.shoulder += (offset - self.shoulder) * 0.13;
        let want = match target {
            Some(d) => d.normalize_or(self.camera),
            None if dir != Vec2::ZERO && dir.dot(self.camera) > -0.65 => dir,
            None => return,
        };
        let rate = if target.is_some() { 0.085 } else { 0.045 };
        self.camera = turn(self.camera, want, rate);
    }

    // Which blow the buttons mean here.
    fn choose(&self, who: &Brawler, foes: &[Enemy], keys: u16, pad: u16, dir: Vec2) -> Option<u8> {
        if let Some(beam) = self.beam_for(keys, pad) {
            return Some(beam);
        }
        let kick = keys & KICK != 0;
        let both = keys & (PUNCH | KICK) == PUNCH | KICK;
        let ahead = |e: &&Enemy| {
            let d = e.body.flat() - self.jin.flat();
            e.body.hp > 0 && e.body.fallen() && d.length() < 1.5 && d.normalize_or_zero().dot(self.jin.facing) > 0.4
        };
        let toward = self.locked.is_some() && dir.dot(self.jin.facing) > 0.7;
        let column = match () {
            () if !self.jin.ground => {
                if kick {
                    AIR_KICK
                } else {
                    AIR_PUNCH
                }
            }
            () if both => BY_BOTH,
            () if matches!(self.jin.action, Action::Run) && dir != Vec2::ZERO => {
                if kick {
                    RUN_KICK
                } else {
                    RUN_PUNCH
                }
            }
            () if pad & GUARD != 0 => {
                if kick {
                    GUARD_KICK
                } else {
                    GUARD_PUNCH
                }
            }
            () if !kick && foes.iter().any(|e| ahead(&e)) => FALLEN_PUNCH,
            () if kick && toward => FORWARD_KICK,
            () => {
                if kick {
                    BY_KICK
                } else {
                    BY_PUNCH
                }
            }
        };
        let blow = |column: usize| who.starts.get(column).copied().filter(|b| *b > 0);
        let beam = |b: &u8| who.blows.get(usize::from(*b)).is_some_and(|m| !m.beam.is_empty());
        // Some of the devil's columns are beams. Without the gauge he strikes.
        blow(column).filter(|b| !beam(b) || self.devil.beams()).or_else(|| blow(if kick { BY_KICK } else { BY_PUNCH }))
    }

    fn strike(&mut self, foes: &[Enemy], blow: u8) {
        let jin = &mut self.jin;
        let near = foes
            .iter()
            .filter(|e| e.body.hp > 0 && self.locked.is_none_or(|k| e.index == k))
            .filter(|e| (e.body.pos.y - jin.pos.y).abs() < 2.)
            .map(|e| e.body.flat() - jin.flat())
            .filter(|d| d.length() < 2.6 && d.normalize_or_zero().dot(jin.facing) > 0.52)
            .min_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
        if let Some(d) = near {
            jin.facing = d.normalize_or(jin.facing);
        }
        jin.set(Action::Strike(blow));
        // The same blow can come twice in a string.
        (jin.frame, jin.contacted) = (0, false);
        self.pending = None;
    }

    fn control(&mut self, who: &Brawler, place: &mut Place, foes: &[Enemy], pad: u16, press: u16, dir: Vec2) {
        use Action::*;
        let early = |b: &Body| b.blow(who).is_some_and(|m| b.frame + 3 < u32::from(m.first));
        if self.jin.free() || early(&self.jin) {
            if let Some(e) = self.target(foes) {
                let d = e.body.flat() - self.jin.flat();
                self.jin.facing = turn(self.jin.facing, d.normalize_or(self.jin.facing), 0.33);
            } else if dir != Vec2::ZERO && self.jin.free() {
                self.jin.facing = turn(self.jin.facing, dir, 0.35);
            }
        }
        if self.jin.free() {
            if press & JUMP != 0 && self.jin.ground && self.jin.action != Jump {
                self.jin.set(Jump);
            } else if press & JUMP != 0 && !self.jin.ground {
                self.jin.leap(dir);
            }
            // A second button within three ticks makes it both.
            let keys = self.pending.filter(|(k, n)| *n < 22 || *k == PUNCH | KICK).map(|(k, _)| k);
            if let Some(blow) = keys.and_then(|k| self.choose(who, foes, k, pad, dir)) {
                self.strike(foes, blow);
                if self.jin.blow(who).is_some_and(|b| !b.beam.is_empty()) {
                    self.pay();
                }
            } else if self.jin.ground && self.jin.action != Jump {
                let action = if pad & GUARD != 0 {
                    Guard
                } else if dir == Vec2::ZERO {
                    Stand
                } else if self.locked.is_some() {
                    match dir.dot(self.jin.facing) {
                        d if d > 0.6 => Walk,
                        d if d < -0.6 => Back,
                        _ if dir.dot(right(self.jin.facing)) > 0. => Right,
                        _ => Left,
                    }
                } else if self.jin.action == Run {
                    Run
                } else {
                    StartRun
                };
                self.jin.set(action);
            }
        } else if let (Some(m), Some((keys, _))) = (self.jin.blow(who), self.pending)
            && self.jin.frame >= m.follows()
        {
            let next = m.next.get(if keys & KICK != 0 { BY_KICK } else { BY_PUNCH }).copied().unwrap_or(0);
            if next > 0 {
                self.strike(foes, next);
            }
        }
        if self.jin.action == Hang {
            let ahead = dir.dot(self.jin.facing);
            if press & JUMP != 0 || ahead > 0.5 {
                self.jin.climb(true);
            } else if ahead < -0.5 || press & GUARD != 0 {
                self.jin.climb(false);
            }
        }
        if matches!(self.jin.action, Hang | Climb) {
            return;
        }
        if self.jin.ground && self.jin.action == Jump {
            self.jin.glide(dir);
        }
        if !self.jin.ground {
            self.jin.glide(dir);
            let v = self.jin.velocity;
            self.jin.travel(v, place);
            self.jin.grasp(place);
            return;
        }
        if matches!(self.jin.action, StartRun | Run | Walk | Back | Left | Right) {
            let (name, frame, looped) = self.jin.motion(who);
            let step = who.clips.get(name).map_or(Vec2::ZERO, |c| pace(c, frame, looped));
            let touched = self.jin.travel(dir * step.length(), place);
            if let Some(i) = touched {
                place.shove(i, dir * step.length());
            }
        }
    }
}

/// Everything read from the disc once for the whole campaign.
#[derive(Default)]
pub struct Data {
    pub fighters: Vec<Brawler>,
    /// The rooms of every stage, by their names on the disc.
    pub stages: Vec<Vec<String>>,
}
impl Data {
    #[cfg(test)]
    pub fn hero(&self) -> &Brawler {
        &self.fighters[0]
    }
    /// Jin's other form. Nothing in paks that lack it.
    pub fn devil(&self) -> Option<usize> {
        self.fighters.iter().position(|f| f.code == "devil")
    }
    /// Who a hero is now, by his place in the list.
    pub fn form(&self, hero: &Hero) -> usize {
        self.devil().filter(|_| hero.devil.on).unwrap_or(0)
    }
}

/// What a group takes from room to room, and what a save keeps.
#[derive(Clone, Default, serde::Serialize, serde::Deserialize)]
pub struct Progress {
    pub stage: usize,
    pub room: String,
    pub chamber: Option<String>,
    pub at: Option<([f32; 3], [f32; 2])>,
    pub globals: Globals,
    pub gone: BTreeMap<String, BTreeSet<String>>,
    pub gold: u32,
    pub score: u32,
    pub life: Vec<u16>,
    /// The devil's gauges, and who is the devil now.
    pub gauges: Vec<(u16, bool)>,
}

pub struct Run {
    pub heroes: Vec<Hero>,
    pub foes: Vec<Enemy>,
    pub shots: Vec<Shot>,
    pub place: Option<Place>,
    pub state: State,
    pub ticks: u32,
    pub gold: u32,
    pub score: u32,
    pub stage: usize,
    pub impact: Option<Impact>,
    /// The song that the room asked for.
    pub song: Option<String>,
    /// Counts down after the group came to another place.
    pub blank: u16,
    /// Shows that a save was made.
    pub saved: u16,
    /// Where there is ground, for the map: square, height and length to the east.
    pub map: Vec<[i16; 4]>,
    /// Which fighter every body of the room is.
    pub cast: Vec<usize>,
    pub data: Rc<Data>,
    globals: Globals,
    gone: BTreeMap<String, BTreeSet<String>>,
    start: Progress,
    freeze: u8,
    dice: u32,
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
        Self::group(ALONE, Rc::default())
    }
}

/// Reads the layout of a room.
fn layout(id: &str) -> Option<Area> {
    postcard::from_bytes(&sdk::file(&format!("assets/t5/within/{id}.room"))?).ok()
}

impl Run {
    /// The fighters of the disc. Nothing for paks without the campaign.
    pub fn read(assets: &Assets) -> Option<Rc<Data>> {
        let all: Within = postcard::from_bytes(&sdk::file(&format!("assets/{}", assets.moves))?).ok()?;
        let stages = assets.stages.iter().map(|s| s.rooms.iter().map(|r| r.id().to_string()).collect()).collect();
        (!all.fighters.is_empty()).then(|| Rc::new(Data { fighters: all.fighters, stages }))
    }

    /// Begin a stage, or go on from a save. False: the pak has no such room.
    pub fn begin(&mut self, from: Progress) -> bool {
        self.stage = from.stage;
        self.globals = from.globals.clone();
        self.gone = from.gone.clone();
        (self.gold, self.score) = (from.gold, from.score);
        for (i, h) in self.heroes.iter_mut().enumerate() {
            h.jin.hp = from.life.get(i).copied().filter(|l| *l > 0).unwrap_or(LIFE);
            let (gauge, on) = from.gauges.get(i).copied().unwrap_or_default();
            h.devil = Devil::new(on, f32::from(gauge));
        }
        let room = if from.room.is_empty() {
            self.data.stages.get(self.stage).and_then(|s| s.first()).cloned().unwrap_or_default()
        } else {
            from.room.clone()
        };
        let way = Way {
            room: Some(room.clone()),
            chamber: from.chamber.clone(),
            pos: from.at.map(|(p, _)| p.into()),
            facing: from.at.map_or(Vec2::Y, |(_, f)| f.into()),
        };
        self.start = from;
        let Some(area) = layout(&room) else { return false };
        self.settle(&room, area, &way)
    }
    /// The model of the room.
    pub fn room<'a>(&self, assets: &'a Assets) -> Option<&'a Room> {
        let id = &self.place.as_ref()?.id;
        assets.stages.iter().flat_map(|s| &s.rooms).find(|r| r.id() == id)
    }
    pub fn stage_start(stage: usize) -> Progress {
        Progress { stage, ..Default::default() }
    }

    // Everybody arrives in a room.
    fn settle(&mut self, room: &str, area: Area, way: &Way) -> bool {
        let none = BTreeSet::new();
        let gone = self.gone.get(room).unwrap_or(&none);
        let chamber = Place::chamber_of(&area, way.chamber.as_deref()).or_else(|| way.chamber.clone());
        let chamber = chamber.filter(|c| c.starts_with("chamber"));
        let Some(place) = Place::new(room, area, chamber.as_deref(), self.heroes.len(), gone) else { return false };
        self.map = place.plan();
        self.cast = foes::cast(&place, &self.data.fighters, self.heroes.len());
        self.foes.clear();
        self.shots.clear();
        let (pos, facing) = place.entry(Some(way));
        self.place = Some(place);
        self.gather_at(pos, facing);
        true
    }

    // The group stands behind and beside the first.
    fn gather_at(&mut self, pos: Vec3, facing: Vec2) {
        let Some(place) = &self.place else { return };
        let side = right(facing);
        let spots = [Vec2::ZERO, side * 1.1, -side * 1.1, -facing * 1.2];
        for (h, spot) in self.heroes.iter_mut().zip(spots) {
            let mut jin = Body::new(pos, facing, h.jin.hp, false);
            jin.travel(spot, place);
            jin.ground = true;
            if let Some((y, on)) = place.floor(jin.flat(), pos.y - 1.5, pos.y + 0.6) {
                (jin.pos.y, jin.on) = (y, on);
            } else {
                jin.pos = pos;
                jin.ground = false;
            }
            jin.safe = jin.pos;
            jin.set(Action::Stand);
            h.jin = jin;
            (h.camera, h.heading, h.shoulder, h.camera_rise) = (facing, facing, 0., 0.);
            (h.locked, h.pending, h.astray) = (None, None, 0);
        }
        self.blank = BLANK;
        self.freeze = 0;
    }

    fn progress(&self, way: Option<&Way>) -> Progress {
        let place = self.place.as_ref();
        Progress {
            stage: self.stage,
            room: way.and_then(|w| w.room.clone()).or_else(|| place.map(|p| p.id.clone())).unwrap_or_default(),
            chamber: way.and_then(|w| w.chamber.clone()).or_else(|| place.map(|p| p.chamber.clone())),
            at: way.and_then(|w| Some((w.pos?.into(), w.facing.into()))),
            globals: self.globals.clone(),
            gone: self.gone.clone(),
            gold: self.gold,
            score: self.score,
            life: self.heroes.iter().map(|h| h.jin.hp).collect(),
            gauges: self.heroes.iter().map(|h| (h.devil.gauge as u16, h.devil.on)).collect(),
        }
    }
    fn remember(&mut self) {
        if let Some(p) = &self.place {
            let gone = p.gone().map(str::to_string).collect();
            self.gone.insert(p.id.clone(), gone);
        }
    }

    // Through a door: to another part of the room or to another room.
    fn walk_on(&mut self, way: Way) {
        self.remember();
        match way.room.clone() {
            Some(room) => {
                // The numbers below the keys belong to the script of a room.
                self.globals.retain(|k, _| *k >= 100);
                self.start = self.progress(Some(&way));
                let Some(area) = layout(&room) else {
                    self.state = State::Clear;
                    return;
                };
                if !self.settle(&room, area, &way) {
                    self.state = State::Clear;
                }
            }
            None => {
                if let Some(p) = &mut self.place {
                    p.enter();
                    let (pos, facing) = p.entry(Some(&way));
                    self.gather_at(pos, facing);
                }
                self.start = self.progress(Some(&way));
            }
        }
        // Whoever lay on the ground comes along on his feet.
        for h in self.heroes.iter_mut().filter(|h| h.jin.hp == 0) {
            h.jin.hp = LIFE / 4;
        }
    }

    pub(super) fn play(&mut self, pads: [u16; 4]) {
        if self.place.is_none() || self.data.fighters.is_empty() {
            return;
        }
        let lead = self.leading();
        if lead != self.lead {
            self.heroes[lead].camera = self.heroes[self.lead].camera;
            self.lead = lead;
        }
        let shared = self.shared.then(|| self.heroes[lead].camera);
        let held = self.place.as_ref().is_some_and(|p| p.held);
        let mut steps = [(0, 0, Vec2::ZERO); 4];
        for (h, step) in steps.iter_mut().enumerate().take(self.heroes.len()) {
            let brain = (self.heroes[h].crew == Crew::Computer).then(|| self.think(h));
            let hero = &mut self.heroes[h];
            let pad = if held { 0 } else { brain.map_or(pads[hero.seat], |b| b.0) };
            let press = pad & !hero.previous;
            hero.lock(&self.foes, pad, press);
            let dir = match brain {
                Some((_, dir)) if !held => dir,
                Some(_) => Vec2::ZERO,
                None => hero.direction(&self.foes, pad, shared),
            };
            hero.previous = pad;
            let keys = press & (PUNCH | KICK);
            if keys != 0 {
                // Both at once, or the second right after the first.
                let old = hero.pending.filter(|(_, n)| *n >= 21).map_or(0, |(k, _)| k);
                hero.pending = Some((keys | old, 24));
            }
            *step = (pad, press, dir);
        }
        self.blank = self.blank.saturating_sub(1);
        self.saved = self.saved.saturating_sub(1);
        if let Some(hit) = &mut self.impact {
            hit.age += 1;
            if hit.age >= 16 {
                self.impact = None;
            }
        }
        if self.freeze > 0 {
            self.freeze -= 1;
            return;
        }
        self.ticks = self.ticks.wrapping_add(1);
        let near: Vec<_> = self.heroes.iter().filter(|h| h.jin.hp > 0).map(|h| h.jin.pos).collect();
        let Some(mut place) = self.place.take() else { return };
        place.tick(&mut self.globals, &near);
        let data = self.data.clone();
        let able = data.devil().is_some();
        for (hero, (pad, press, dir)) in self.heroes.iter_mut().zip(steps) {
            let changed = hero.transform(able, pad, press);
            let press = if changed { 0 } else { press };
            let who = &data.fighters[data.form(hero)];
            hero.combo_time = hero.combo_time.saturating_sub(1);
            if hero.combo_time == 0 {
                hero.hits = 0;
            }
            if hero.jin.halt > 0 {
                hero.jin.halt -= 1;
                continue;
            }
            hero.jin.advance(who, &place);
            if hero.jin.hp > 0 {
                hero.control(who, &mut place, &self.foes, pad, press, dir);
            }
            hero.pending = hero.pending.and_then(|(k, n)| n.checked_sub(1).map(|t| (k, t)));
            // Out of the depth he returns to where he stood, a little hurt.
            if place.below(hero.jin.pos) {
                let life = hero.jin.hp.saturating_sub(LIFE / 10);
                let safe = hero.jin.safe;
                hero.jin = Body::new(safe, hero.jin.facing, if hero.jin.hp > 0 { life } else { 0 }, false);
                if hero.jin.hp == 0 {
                    hero.jin.set(Action::Down);
                }
            }
        }
        self.place = Some(place);
        for h in 0..self.heroes.len() {
            let who = &data.fighters[data.form(&self.heroes[h])];
            self.hero_blow(h, who);
            self.beam(h, who);
        }
        self.arrivals();
        self.enemies();
        self.traps();
        self.told();
        if self.heroes.iter().all(|h| h.jin.hp == 0) {
            self.state = State::Defeat;
            return;
        }
        for (hero, (.., dir)) in self.heroes.iter_mut().zip(steps) {
            hero.steer(&self.foes, dir);
        }
        self.partners();
        if self.state == State::Play
            && let Some(way) = self.place.as_mut().and_then(|p| p.way.take())
        {
            self.walk_on(way);
        }
    }

    // What the room says: things taken, broken and opened, music and the end.
    fn told(&mut self) {
        for e in self.news() {
            match e {
                Event::Take(item, at) => {
                    match item {
                        Item::Gold(n) => self.gold += n,
                        Item::Trophy(_) => self.score += 1000,
                        Item::Life(n) => {
                            let near = self.heroes.iter_mut().filter(|h| h.jin.hp > 0);
                            let gap = |h: &Hero| h.jin.pos.distance_squared(at);
                            if let Some(h) = near.min_by(|a, b| gap(a).total_cmp(&gap(b))) {
                                h.jin.hp = (h.jin.hp + n).min(LIFE);
                            }
                        }
                    }
                    audio::accept();
                }
                Event::Break(at, _) => {
                    self.score += 100;
                    self.contact(at, false, true);
                }
                Event::Dent(at) => _ = self.contact(at, false, false),
                Event::Key(_) => audio::accept(),
                Event::Open(_) => audio::play(35, 31, 0.3, None),
                Event::Music(song) => self.song = Some(song),
                Event::Silence => self.song = None,
                Event::Clear => self.state = State::Clear,
                Event::Save => {
                    self.saved = 150;
                    for h in self.heroes.iter_mut().filter(|h| h.jin.hp > 0) {
                        h.jin.hp = LIFE;
                    }
                    self.remember();
                    let way = self.place.as_ref().map(|p| Way {
                        room: Some(p.id.clone()),
                        chamber: None,
                        pos: None,
                        facing: Vec2::Y,
                    });
                    self.start = self.progress(way.as_ref());
                }
            }
        }
    }

    // The limb of a hero meets a foe or an object.
    fn hero_blow(&mut self, h: usize, who: &Brawler) {
        let hero = &mut self.heroes[h];
        if hero.jin.halt > 0 {
            return;
        }
        let Some(blow) = hero.jin.blow(who) else { return };
        let Some(place) = &mut self.place else { return };
        if let Some(clip) = who.clips.get(&blow.clip)
            && hero.jin.ground
        {
            hero.jin.follow(pace(clip, hero.jin.frame, false), place);
        }
        let jin = &hero.jin;
        if jin.frame + 3 == u32::from(blow.first) {
            audio::play(35, if blow.foot { 31 } else { 30 }, 0.23, None);
        }
        if !blow.beam.is_empty() {
            return;
        }
        let first = u32::from(blow.first);
        let live = first.saturating_sub(1)..=u32::from(blow.last).clamp(first + 2, first + 24);
        if jin.contacted || blow.damage == 0 || !live.contains(&jin.frame) {
            return;
        }
        let reach = if blow.foot { 1.58 } else { 1.35 };
        let low = blow.kind & 0x800 != 0;
        let height = match blow.foot {
            _ if low => 0.45,
            true => 1.12,
            false => 1.36,
        };
        let (pos, dir) = (jin.pos, jin.facing);
        let from = pos + Vec3::Y * height;
        let tip = from + Vec3::new(dir.x, 0., dir.y) * reach;
        let mut point = None;
        let mut felled = vec![];
        for (i, e) in self.foes.iter_mut().enumerate() {
            let d = e.body.flat() - pos.xz();
            let (along, across) = (d.dot(dir), d.perp_dot(dir).abs());
            let lying = matches!(e.body.action, Action::Down) && e.body.ground;
            if e.body.hp == 0
                || e.body.action == Action::Rise
                || lying && !low
                || !(0.1..reach + 0.15).contains(&along)
                || across > if blow.foot { 0.78 } else { 0.58 }
                || !(-1.2..1.9).contains(&(e.body.pos.y - pos.y))
            {
                continue;
            }
            // A boss is not thrown about by every blow.
            let strong = e.boss && e.striking();
            if strong {
                e.body.hp = e.body.hp.saturating_sub(blow.damage);
            } else {
                e.body.take(blow, 100, dir);
            }
            if e.body.hp == 0 {
                if strong {
                    e.body.take(blow, 0, dir);
                }
                felled.push(i);
            }
            if e.body.fallen() && hero.locked == Some(e.index) && !e.boss {
                hero.locked = None;
            }
            hero.hits = hero.hits.saturating_add(1);
            hero.devil.landed();
            hero.combo_time = 66;
            point = Some((e.body.pos + Vec3::new(-dir.x * 0.3, height, -dir.y * 0.3), i));
        }
        let down = !jin.ground || low;
        if point.is_none() {
            // A fist in the air can come down on a lid.
            let tip = if jin.ground { tip } else { tip - Vec3::Y * 1.2 };
            if place.strike(from, tip, down, blow.damage, &mut self.globals).is_some() {
                hero.jin.contacted = true;
            }
            return;
        }
        hero.jin.contacted = true;
        for i in felled {
            self.beaten(i);
        }
        if let Some((at, _)) = point {
            let still = self.contact(at, false, blow.foot);
            self.heroes[h].jin.halt = still;
            for e in self.foes.iter_mut().filter(|e| e.body.frame == 0 && e.body.halt == 0) {
                e.body.halt = still;
            }
        }
    }
}

impl Session {
    pub(super) fn choose_entry(&mut self, assets: &Assets, delta: isize) {
        let all = Entry::all(assets.stages.len());
        let at = all.iter().position(|e| *e == self.entry).unwrap_or(0);
        self.entry = all[crate::cycle(at, delta, all.len())];
    }

    /// Start what the menu shows. False: the pak lacks something.
    pub(super) fn enter_within(&mut self, assets: &Assets, crew: [Crew; 4]) -> bool {
        let Some(data) = Run::read(assets) else { return false };
        let from = match self.entry {
            Entry::Saved => Progress::load().filter(|p| p.stage < assets.stages.len()),
            Entry::Stage(n) => Some(Run::stage_start(n)),
            _ => None,
        };
        self.within = Run::group(crew, data);
        self.within.begin(from.unwrap_or_else(|| Run::stage_start(0)))
    }

    pub(super) fn within_tick(&mut self, input: &Input) {
        // The models of the next room are still on their way.
        if self.loading {
            return;
        }
        // A partner with a pad of their own may pause too.
        let run = &mut self.within;
        let pressed = |key| {
            let seats = |seat: u8| seat == 0 || run.heroes.iter().any(|h| h.plays(usize::from(seat)));
            input.keys.iter().any(|&(seat, k)| k == key && seats(seat))
        };
        let (start, back) = (pressed(Key::Start), pressed(Key::Back));
        if back && run.state != State::Play {
            self.go(if self.within.heroes.len() > 1 { Page::Party } else { Page::Menu });
            return;
        }
        if input.blurred || back || start {
            run.state = match run.state {
                State::Play => State::Paused,
                State::Paused if start && !input.blurred => State::Play,
                State::Defeat if start => {
                    let from = run.start.clone();
                    *run = run.again();
                    run.begin(from);
                    State::Play
                }
                State::Clear if start => {
                    if run.stage + 1 >= run.data.stages.len() {
                        self.go(Page::Menu);
                        return;
                    }
                    *run = run.next_stage();
                    run.start.store();
                    State::Play
                }
                s => s,
            };
            sdk::duck(run.state == State::Paused);
        } else if run.state == State::Play {
            let saved = run.saved;
            run.play(input.pads);
            if run.saved > saved {
                run.start.store();
            }
        }
    }
}

const SAVE: &str = "within";
impl Progress {
    fn store(&self) {
        if let Ok(bytes) = postcard::to_allocvec(self) {
            sdk::save(SAVE, &bytes);
        }
    }
    /// Where the player saved last.
    pub fn load() -> Option<Self> {
        postcard::from_bytes(&sdk::saved(SAVE)?).ok()
    }
}

#[cfg(test)]
pub mod tests;
