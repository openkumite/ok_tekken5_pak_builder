//! One room of the campaign while it is played: what stands in it, what its
//! script asks for and who is in it. The layout and the script are the disc's.
use super::{
    reactor::Reactor,
    solid::{STEP, Solid},
    vm::{Args, Globals, Host, Machine, Script, Value},
};
use crate::book::{Area, Foe};
use glam::{Mat4, Quat, Vec2, Vec2Swizzles, Vec3, Vec3Swizzles};
use std::collections::BTreeSet;

// Keys of the numbers in the layout.
const MODE: u16 = 0x2d;
const DELAY: u16 = 0x102;
const SWING_FROM: u16 = 0x112;
const SWING: u16 = 0x113;
const PERIOD: u16 = 0x114;
const TARGET: [u16; 3] = [0x1ae, 0x1af, 0x1b0];
const TARGET_YAW: u16 = 0xbd;
const WAIT_FAR: u16 = 0x1cf;
const TRAVEL: u16 = 0x1d0;
const WAIT_HOME: u16 = 0x1d1;
const RETURN: u16 = 0x1d2;
const SEAL: u16 = 0x1d5;
const NEED: u16 = 0x1d6;
// How many seconds a block stays away from its place.
const AWAY: u16 = 0x102;
const DROP: u16 = 0x1e2;
const KEY: u16 = 0x1e6;
const TROPHY: u16 = 0x1f0;

/// The modes of an object, as the scripts know them.
const READY: i32 = 0;
const INSIDE: i32 = 2;
pub(super) const ABSENT: i32 = 3;

const DOOR_TIME: f32 = 36.;
const DOOR_RISE: f32 = 4.6;
const DOOR_MIDDLE: Vec3 = Vec3::new(2., 0., 0.5);
// A key door opens for somebody this near to it.
const DOOR_NEAR: f32 = 3.4;
const WARP_NEAR: f32 = 1.5;
// A zone counts whose hips are inside.
const HIPS: f32 = 1.05;
const TAKE_NEAR: f32 = 1.15;
// A block takes this part of the speed of whoever leans on it.
const PUSH: f32 = 0.84;
const CRATE_HALF: f32 = 1.;
const CRATE_FALL: f32 = 9.80665 / 3600.;
/// The side of a square of the map.
pub const MAP: f32 = 1.;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Item {
    Gold(u32),
    Life(u16),
    Trophy(u32),
}
impl Item {
    // By the number of its model on the disc.
    fn new(model: u32) -> Option<Self> {
        Some(match model {
            2163 => Self::Gold(100),
            2164 => Self::Gold(500),
            2165 => Self::Gold(1000),
            2166 => Self::Life(100),
            2167 => Self::Life(250),
            _ => return None,
        })
    }
    pub fn model(self) -> &'static str {
        match self {
            Self::Gold(..500) => "gold_S",
            Self::Gold(500..1000) => "gold_M",
            Self::Gold(_) => "gold_L",
            Self::Life(..250) => "life_S",
            Self::Life(_) => "life_M",
            Self::Trophy(_) => "collect",
        }
    }
}

// From the axis of a pendulum to its seat.
const ARM: f32 = 8.;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Kind {
    // Goes to pieces when it is hit, perhaps with something inside.
    Crate,
    // Only the devil's beam opens this door.
    Ward,
    // A crate with a key, or the seal of a door.
    Statue,
    // Slides up when it is hit.
    Lift,
    // Opens for good for somebody with the keys.
    Locked,
    // Follows its key: the script shuts it for the length of a fight.
    Shutter,
    // Leads to another place.
    Gate,
    Item(Item),
    // Breaks under a blow from above.
    Lid,
    // Falls soon after somebody stands on it, and comes back.
    Loose,
    // Carries whoever stands on it between two places.
    Raft { from: Vec3, to: Vec3 },
    // Can be shoved around, over an edge and onto a switch. After a while it
    // is back in its place.
    Block,
    Switch,
    // Its seat carries somebody along an arc. This is the axis of the arm.
    Pendulum { axis: Vec3 },
    Laser,
    // Feeds the core. It can be broken while its barrier is down.
    Crystal,
    // Flies about and hurts.
    Core,
    // Only there to be seen, or to stand on.
    Still,
}

/// An object of the room.
pub struct Piece {
    pub name: String,
    pub kind: Kind,
    pub mode: i32,
    pub at: Vec3,
    // The middle of the opening. A door lies at its hinge.
    door: Vec3,
    /// From its place in the layout.
    pub shift: Vec3,
    /// Of the arm of a pendulum.
    pub turn: Quat,
    pub(super) frame: u32,
    solid: Solid,
    active: bool,
    moved: Vec3,
    // Of a block. It keeps it while it falls.
    speed: Vec3,
    source: Option<usize>,
}

impl Piece {
    pub fn shown(&self) -> bool {
        self.mode != ABSENT
    }
    fn blocks(&self) -> bool {
        self.shown() && !matches!(self.kind, Kind::Item(_) | Kind::Switch | Kind::Laser | Kind::Core)
    }
    pub fn place(&self) -> Vec3 {
        self.at + self.shift
    }
    /// To another place, with whoever stands on it.
    pub(super) fn carry(&mut self, shift: Vec3) {
        self.moved = shift - self.shift;
        self.shift = shift;
    }
}

/// Something that lies around after its crate broke.
pub struct Loot {
    pub item: Item,
    pub pos: Vec3,
    pub age: u32,
}

/// Where the group goes next.
#[derive(Clone, PartialEq, Debug)]
pub struct Way {
    pub room: Option<String>,
    pub chamber: Option<String>,
    pub pos: Option<Vec3>,
    pub facing: Vec2,
}

/// What the room did that the rest of the game has to know.
#[derive(Clone, PartialEq, Debug)]
pub enum Event {
    Take(Item, Vec3),
    Break(Vec3, bool),
    // Something took a blow and stands.
    Dent(Vec3),
    Open(Vec3),
    Key(Vec3),
    Music(String),
    Silence,
    Clear,
    Save,
}

/// One enemy of the layout.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Watch {
    Waiting,
    Present,
    Dead,
    // Not needed for this number of players.
    Left,
}

#[derive(Clone, Copy, Default)]
struct Clock {
    on: bool,
    ticks: u32,
    // One more than the last tick at which the script asked, and the time before that.
    asked: u32,
    before: u32,
}

impl Clock {
    /// Has this much time passed since the script asked last? Whoever leaves
    /// a zone just then would never hear of it otherwise.
    fn passes(&mut self, time: u32) -> bool {
        if self.asked != self.ticks + 1 {
            self.before = self.asked;
            self.asked = self.ticks + 1;
        }
        self.on && (self.before..self.asked).contains(&time)
    }
}

pub struct Place {
    pub id: String,
    pub chamber: String,
    pub pieces: Vec<Piece>,
    pub loot: Vec<Loot>,
    pub foes: Vec<Foe>,
    pub watch: Vec<Watch>,
    /// Who of them stands on another floor or far from everybody.
    pub strays: BTreeSet<usize>,
    pub events: Vec<Event>,
    pub way: Option<Way>,
    pub limit: usize,
    pub held: bool,
    ground: Solid,
    // The ground of every chamber.
    chambers: Vec<(String, Solid)>,
    fence: Solid,
    pub zones: Vec<(String, Mat4, bool, bool)>,
    area: Area,
    script: Script,
    machine: Machine,
    // The groups that this state of the script asked for.
    called: BTreeSet<String>,
    clocks: [Clock; 8],
    named: [String; 32],
    initial: bool,
    lowest: f32,
    players: usize,
    /// The machine at the end of the fourth stage.
    pub reactor: Option<Reactor>,
}

fn kind(name: &str, at: &Mat4, value: impl Fn(u16) -> Option<u32>, path: Option<(Vec3, Vec3)>) -> Kind {
    let short = name.strip_prefix("gim_").unwrap_or(name);
    let short = ["lab_", "egy_", "blu_"].iter().find_map(|p| short.strip_prefix(p)).unwrap_or(short);
    let is = |p: &str| short.starts_with(p);
    if let Some(item) = short.strip_prefix("item_") {
        let model = match () {
            () if item.starts_with("gold_S") => 2163,
            () if item.starts_with("gold_M") => 2164,
            () if item.starts_with("gold_L") => 2165,
            () if item.starts_with("life_S") => 2166,
            () if item.starts_with("life_M") => 2167,
            () => 0,
        };
        return Kind::Item(Item::new(model).unwrap_or(Item::Trophy(value(TROPHY).unwrap_or(0))));
    }
    match () {
        () if is("statue") => Kind::Statue,
        () if is("box") && is("boxD") => Kind::Block,
        () if is("box") || is("pole") || is("wall") => Kind::Crate,
        () if is("doorA_devil") => Kind::Ward,
        () if is("doorA_col") => Kind::Lift,
        () if is("doorA_key_p02") => Kind::Shutter,
        () if is("doorA_key") => Kind::Locked,
        () if is("doorA_wap") || is("doorA_seal") => Kind::Gate,
        () if is("floorA_col") => Kind::Lid,
        () if is("floorA_fal") => Kind::Loose,
        () if is("floorA_laser") => Kind::Laser,
        () if is("switchA") => Kind::Switch,
        () if is("BossStage04_Cry") => Kind::Crystal,
        () if is("BossStage04_Core") => Kind::Core,
        () if is("pendulum") => Kind::Pendulum { axis: at.x_axis.truncate().normalize_or(Vec3::X) },
        () if is("trestleB") => path.map_or(Kind::Still, |(from, to)| Kind::Raft { from, to: to - from }),
        () => Kind::Still,
    }
}

impl Place {
    /// Nothing if the room is damaged. `gone` are the names of what was broken
    /// or taken, and of who fell, when somebody was here before.
    pub fn new(id: &str, area: Area, chamber: Option<&str>, players: usize, gone: &BTreeSet<String>) -> Option<Self> {
        let script = Script::new(&area.script)?;
        let ground = Solid::new(&area.solid, Mat4::IDENTITY);
        let entries: Vec<_> = area.points.iter().filter(|p| !p.chamber.starts_with("point_master")).collect();
        let mut pieces = vec![];
        for (i, t) in area.things.iter().enumerate() {
            let at = Mat4::from_cols_array(&t.at);
            let value = |k: u16| t.values.get(&k).copied();
            let path = t.point.as_ref().and_then(|name| {
                let mut ends = area.points.iter().filter(|p| p.chamber == *name).map(|p| Vec3::from(p.pos));
                Some((ends.next()?, ends.next()?))
            });
            let mode = if gone.contains(&t.name) { ABSENT } else { value(MODE).unwrap_or(0) as i32 };
            pieces.push(Piece {
                name: t.name.clone(),
                kind: kind(&t.name, &at, value, path),
                mode,
                at: at.w_axis.truncate(),
                door: at.transform_point3(DOOR_MIDDLE),
                shift: Vec3::ZERO,
                turn: Quat::IDENTITY,
                frame: 0,
                solid: Solid::new(&t.solid, at),
                active: false,
                moved: Vec3::ZERO,
                speed: Vec3::ZERO,
                source: Some(i),
            });
        }
        let watch = area.foes.iter().map(|f| if gone.contains(&f.name) { Watch::Dead } else { Watch::Waiting });
        let lowest = area.solid.iter().flatten().map(|p| p[1]).fold(f32::MAX, f32::min);
        let first = entries.first().map(|p| p.chamber.clone());
        let ends = area.chambers.iter().skip(1).map(|c| c.1 as usize).chain([area.solid.len()]);
        let chambers =
            area.chambers.iter().zip(ends).filter(|(c, _)| !c.0.is_empty()).filter_map(|((name, from), to)| {
                Some((name.clone(), Solid::new(area.solid.get(*from as usize..to)?, Mat4::IDENTITY)))
            });
        let chambers = chambers.collect();
        let reactor =
            Reactor::new(&pieces, |p, key| area.things[p.source?].values.get(&key).copied().map(f32::from_bits));
        Some(Self {
            id: id.into(),
            chamber: chamber.map(str::to_string).or(first).unwrap_or_default(),
            chambers,
            pieces,
            loot: vec![],
            watch: watch.collect(),
            strays: BTreeSet::new(),
            events: vec![],
            way: None,
            limit: 6,
            held: false,
            fence: Solid::new(&area.fence, Mat4::IDENTITY),
            zones: area
                .zones
                .iter()
                .map(|z| (z.name.clone(), Mat4::from_cols_array(&z.into), z.round, false))
                .collect(),
            script,
            machine: Machine::default(),
            called: BTreeSet::new(),
            clocks: Default::default(),
            named: Default::default(),
            initial: true,
            lowest,
            players,
            reactor,
            ground,
            foes: area.foes.clone(),
            area,
        })
    }

    pub fn number(&self, piece: &Piece, key: u16) -> Option<u32> {
        self.area.things[piece.source?].values.get(&key).copied()
    }

    // ---- standing and moving -------------------------------------------

    /// The surface under a place between two heights, and what it belongs to.
    pub fn floor(&self, at: Vec2, low: f32, high: f32) -> Option<(f32, Option<usize>)> {
        let mut best = self.ground.floor(at, low, high).map(|y| (y, None));
        for (i, p) in self.pieces.iter().enumerate().filter(|(_, p)| p.blocks()) {
            let s = p.shift;
            if let Some(y) = p.solid.floor(at - s.xz(), low - s.y, high - s.y).map(|y| y + s.y)
                && best.is_none_or(|(b, _)| y >= b)
            {
                best = Some((y, Some(i)));
            }
        }
        best
    }
    pub fn roof(&self, at: Vec2, low: f32, high: f32) -> Option<f32> {
        let pieces = self.pieces.iter().filter(|p| p.blocks()).filter_map(|p| {
            let s = p.shift;
            p.solid.roof(at - s.xz(), low - s.y, high - s.y).map(|y| y + s.y)
        });
        self.ground.roof(at, low, high).into_iter().chain(pieces).reduce(f32::min)
    }
    /// Out of the walls. The number of the object that was touched, if any.
    pub fn push(&self, pos: &mut Vec3, radius: f32, tall: f32, foe: bool) -> Option<usize> {
        let mut touched = None;
        for _ in 0..2 {
            self.ground.push(pos, radius, tall);
            if foe {
                self.fence.push(pos, radius, tall);
            }
            for (i, p) in self.pieces.iter().enumerate().filter(|(_, p)| p.blocks()) {
                let mut own = *pos - p.shift;
                if p.solid.push(&mut own, radius, tall) {
                    *pos = own + p.shift;
                    touched = Some(i);
                }
            }
            if let Some(r) = &self.reactor {
                r.push(&self.pieces, pos, radius);
            }
        }
        touched
    }
    /// How much of the way between two places is open, from 0 to 1.
    pub fn sight(&self, from: Vec3, to: Vec3) -> f32 {
        let pieces = self.pieces.iter().filter(|p| p.blocks()).map(|p| p.solid.ray(from - p.shift, to - p.shift));
        pieces.fold(self.ground.ray(from, to), f32::min)
    }
    pub fn below(&self, pos: Vec3) -> bool {
        pos.y < self.lowest - 6.
    }

    // ---- the rules -----------------------------------------------------

    /// Where there is ground, in squares of a map: place, height and how
    /// many squares it goes on to the east.
    pub fn plan(&self) -> Vec<[i16; 4]> {
        let mut squares = BTreeSet::new();
        for t in &self.area.solid {
            let [a, b, c] = t.map(Vec3::from);
            let n = (b - a).cross(c - a);
            if n.y.abs() < 0.7 * n.length() || n == Vec3::ZERO {
                continue;
            }
            let (min, max) = (a.min(b).min(c), a.max(b).max(c));
            let cell = |v: f32| (v / MAP).floor() as i16;
            for z in cell(min.z)..=cell(max.z) {
                for x in cell(min.x)..=cell(max.x) {
                    let p = Vec2::new(f32::from(x) + 0.5, f32::from(z) + 0.5) * MAP;
                    let side = |a: Vec3, b: Vec3| (b.xz() - a.xz()).perp_dot(p - a.xz());
                    let s = [side(a, b), side(b, c), side(c, a)];
                    if s.iter().all(|v| *v >= 0.) || s.iter().all(|v| *v <= 0.) {
                        let y = a.y - (n.x * (p.x - a.x) + n.z * (p.y - a.z)) / n.y;
                        squares.insert((y.round() as i16, z, x));
                    }
                }
            }
        }
        let mut rows: Vec<[i16; 4]> = vec![];
        for (y, z, x) in squares {
            match rows.last_mut() {
                Some(r) if r[1] == y && r[2] == z && r[0] + r[3] == x => r[3] += 1,
                _ => rows.push([x, y, z, 1]),
            }
        }
        rows
    }

    /// Where the group stands at first.
    pub fn entry(&self, way: Option<&Way>) -> (Vec3, Vec2) {
        let points = || self.area.points.iter().filter(|p| !p.chamber.starts_with("point_master"));
        let point = points().find(|p| p.chamber == self.chamber).or_else(|| points().next());
        let own =
            point.map_or((Vec3::ZERO, Vec2::Y), |p| (Vec3::from(p.pos), Vec2::from(p.facing).normalize_or(Vec2::Y)));
        // A door names the point where it leads. Its own numbers are not always right.
        let named = way.and_then(|w| self.area.points.iter().find(|p| Some(&p.name) == w.chamber.as_ref()));
        let pos = named.map(|p| p.pos.into()).or_else(|| way?.pos);
        way.and_then(|w| Some((pos?, w.facing))).unwrap_or(own)
    }

    /// One tick before the bodies move. `near` are the feet of the heroes that stand.
    pub fn tick(&mut self, globals: &mut Globals, near: &[Vec3]) {
        // The ground under the first of them says which chamber they are in.
        let below = |s: &Solid, p: Vec3| s.floor(p.xz(), p.y - 0.3, p.y + STEP).is_some();
        if let Some(p) = near.first()
            && !self.chambers.iter().any(|(name, s)| *name == self.chamber && below(s, *p))
            && let Some((name, _)) = self.chambers.iter().find(|(_, s)| below(s, *p))
        {
            self.chamber = name.clone();
            self.initial = true;
        }
        for (_, into, round, inside) in &mut self.zones {
            *inside = near.iter().any(|p| {
                let q = into.transform_point3(*p + Vec3::Y * HIPS);
                let a = q.abs();
                if *round { a.x <= 1. && q.yz().length_squared() <= 1. } else { a.max_element() <= 1. }
            });
        }
        for c in self.clocks.iter_mut().filter(|c| c.on) {
            c.ticks += 1;
        }
        let script = std::mem::take(&mut self.script);
        let mut machine = std::mem::take(&mut self.machine);
        let state = machine.state;
        script.tick(&mut machine, &mut Calls { place: self, globals });
        if machine.state != state {
            self.called.clear();
        }
        (self.script, self.machine) = (script, machine);
        self.move_pieces(globals, near);
        if let Some(mut r) = self.reactor.take() {
            // Its own satellites are in nobody's way here.
            let mut pieces = std::mem::take(&mut self.pieces);
            r.tick(&mut pieces, globals, near, |a, b| self.ground.ray(a, b) >= 1.);
            (self.reactor, self.pieces) = (Some(r), pieces);
        }
        self.take(near, globals);
        self.gates(globals, near);
        for l in &mut self.loot {
            l.age += 1;
        }
    }

    fn move_pieces(&mut self, globals: &mut Globals, near: &[Vec3]) {
        for i in 0..self.pieces.len() {
            if self.pieces[i].kind == Kind::Block {
                self.slide(i);
                continue;
            }
            let p = &self.pieces[i];
            let real = |k: u16, or: f32| self.number(p, k).map_or(or, f32::from_bits);
            let key = self.number(p, KEY).unwrap_or(0) as i32;
            let need = self.number(p, NEED).unwrap_or(1) as i32;
            let held = globals.get(&key).copied().unwrap_or(0);
            let before = p.shift;
            let on_it = near.iter().any(|n| self.stands(i, *n));
            let ways = [real(WAIT_HOME, 3.), real(TRAVEL, 5.), real(WAIT_FAR, 3.)].map(|s| (s * 60.).max(1.));
            let (delay, back) = ((real(DELAY, 0.6) * 60.) as u32, (real(RETURN, 3.) * 60.) as u32);
            let (from, swing, period) = (real(SWING_FROM, 0.), real(SWING, 0.), real(PERIOD, 7.) * 60.);
            let pressed = matches!(p.kind, Kind::Switch)
                && (near.iter().any(|n| n.distance(p.at) < 0.9)
                    || self.pieces.iter().any(|b| {
                        b.kind == Kind::Block && b.shown() && {
                            let d = b.place() - p.at;
                            d.xz().abs().max_element() < CRATE_HALF + 0.3 && d.y.abs() < 0.6
                        }
                    }));
            let p = &mut self.pieces[i];
            if !p.shown() {
                continue;
            }
            match p.kind {
                Kind::Lift | Kind::Locked | Kind::Shutter => {
                    let open = match p.kind {
                        Kind::Lift => p.active,
                        Kind::Shutter => held >= need,
                        _ => p.active || held >= need && near.iter().any(|n| n.distance(p.door) < DOOR_NEAR),
                    };
                    if open != p.active || open && p.frame == 0 && p.kind == Kind::Lift {
                        self.events.push(Event::Open(p.at));
                    }
                    p.active = open;
                    let end = DOOR_TIME as u32;
                    p.frame = if open { (p.frame + 1).min(end) } else { p.frame.saturating_sub(1) };
                    let t = p.frame as f32 / DOOR_TIME;
                    p.shift.y = DOOR_RISE * t * t * (3. - 2. * t);
                }
                Kind::Loose => {
                    p.active |= on_it;
                    if p.active {
                        p.frame += 1;
                        if p.frame > delay {
                            let t = (p.frame - delay) as f32;
                            p.shift.y = -0.006 * t * t;
                        }
                        if p.frame > delay + back.max(30) {
                            (p.active, p.frame, p.shift) = (false, 0, Vec3::ZERO);
                        }
                    }
                }
                Kind::Raft { from, to } => {
                    p.frame += 1;
                    let [home, travel, far] = ways;
                    let t = p.frame as f32 % (home + far + 2. * travel);
                    let k = match t {
                        t if t < home => 0.,
                        t if t < home + travel => (t - home) / travel,
                        t if t < home + travel + far => 1.,
                        t => 1. - (t - home - travel - far) / travel,
                    };
                    p.shift = from - p.at + to * (k * k * (3. - 2. * k));
                }
                Kind::Pendulum { axis } => {
                    p.frame += 1;
                    let phase = p.frame as f32 / period * std::f32::consts::TAU + from.to_radians();
                    p.turn = Quat::from_axis_angle(axis, (swing * Vec2::from_angle(phase).y).to_radians());
                    p.shift = p.turn * (Vec3::NEG_Y * ARM);
                }
                Kind::Switch if pressed != p.active => {
                    p.active = pressed;
                    p.shift.y = if pressed { -0.12 } else { 0. };
                    *globals.entry(key).or_default() += if pressed { 1 } else { -1 };
                    self.events.push(Event::Open(p.at));
                }
                _ => {}
            }
            p.moved = p.shift - before;
        }
    }

    fn stands(&self, i: usize, feet: Vec3) -> bool {
        self.floor(feet.xz(), feet.y - 0.12, feet.y + 0.12).is_some_and(|(_, on)| on == Some(i))
    }
    /// How far an object moved in this tick, for whoever stands on it.
    pub fn moved(&self, i: usize) -> Vec3 {
        let p = &self.pieces[i];
        // Nobody holds on to a floor that falls away.
        if p.kind == Kind::Loose { Vec3::ZERO } else { p.moved }
    }

    fn take(&mut self, near: &[Vec3], globals: &mut Globals) {
        let close = |at: Vec3| near.iter().any(|n| (*n + Vec3::Y * 0.7).distance(at + Vec3::Y * 0.5) < TAKE_NEAR);
        for p in self.pieces.iter_mut().filter(|p| p.shown()) {
            if let Kind::Item(item) = p.kind
                && close(p.at)
            {
                (p.mode, p.active) = (ABSENT, true);
                if let Item::Trophy(n) = item {
                    globals.insert(1000 + n as i32, 1);
                }
                self.events.push(Event::Take(item, p.at));
            }
        }
        self.loot.retain(|l| {
            let got = l.age > 20 && close(l.pos);
            if got {
                self.events.push(Event::Take(l.item, l.pos));
            }
            !got
        });
    }

    fn gates(&mut self, globals: &Globals, near: &[Vec3]) {
        if self.way.is_some() || self.held {
            return;
        }
        for p in self.pieces.iter().filter(|p| p.kind == Kind::Gate && p.mode == READY) {
            let t = &self.area.things[p.source.unwrap_or(0)];
            let sealed = t.values.get(&SEAL).is_some_and(|k| {
                globals.get(&(*k as i32)).copied().unwrap_or(0) < t.values.get(&NEED).map_or(1, |n| *n as i32)
            });
            if sealed || !near.iter().any(|n| n.distance(p.door) < WARP_NEAR) {
                continue;
            }
            let real = |k: u16| t.values.get(&k).map_or(0., |v| f32::from_bits(*v));
            let target = Vec3::from(TARGET.map(|k| real(k) * 0.001));
            // Zero is no place. The point of arrival has it then.
            let point = self.area.points.iter().find(|q| t.room.is_none() && Some(&q.name) == t.point.as_ref());
            let pos = (target != Vec3::ZERO).then_some(target).or_else(|| point.map(|q| q.pos.into()));
            let yaw = real(TARGET_YAW).to_radians();
            self.way =
                Some(Way { room: t.room.clone(), chamber: t.point.clone(), pos, facing: Vec2::from_angle(yaw).yx() });
            return;
        }
    }

    /// The group walks into another part of the same room.
    pub fn enter(&mut self) {
        self.way = None;
    }
    /// The part of a room that a point lies in.
    pub fn chamber_of(area: &Area, point: Option<&str>) -> Option<String> {
        area.points.iter().find(|p| Some(p.name.as_str()) == point).map(|p| p.chamber.clone())
    }

    /// A blow lands at a place. The object that it meets, if it gives way or
    /// stops the limb.
    pub fn strike(&mut self, from: Vec3, tip: Vec3, down: bool, damage: u16, globals: &mut Globals) -> Option<Vec3> {
        let (i, point) = self.struck(from, tip, down)?;
        self.hurt(i, point, damage, globals);
        Some(point)
    }
    /// The first object on the way of a beam that gives way to it, and where.
    pub fn scorch(&mut self, from: Vec3, to: Vec3, damage: u16, globals: &mut Globals) -> Option<Vec3> {
        let burns = |p: &Piece| {
            p.blocks() && matches!(p.kind, Kind::Crate | Kind::Statue | Kind::Lid | Kind::Ward)
                || p.kind == Kind::Lift && p.blocks() && !p.active
        };
        let open = |i: usize| self.reactor.as_ref().is_some_and(|r| r.open(i));
        let met = self.pieces.iter().enumerate().filter(|(i, p)| burns(p) || open(*i));
        let met = met.map(|(i, p)| (p.solid.ray(from - p.shift, to - p.shift), i)).filter(|(k, _)| *k < 1.);
        let (k, i) = met.min_by(|a, b| a.0.total_cmp(&b.0))?;
        let point = from + (to - from) * k;
        if self.pieces[i].kind != Kind::Crystal || self.reactor.as_mut().is_some_and(Reactor::burns) {
            self.hurt(i, point, damage, globals);
        }
        Some(point)
    }
    /// A ledge that hands reach from the hips, and the way out of its wall.
    pub fn ledge(&self, hips: Vec3, facing: Vec2) -> Option<(Vec3, Vec2)> {
        let near = |[a, b, out]: &[[f32; 3]; 3]| {
            let (a, b) = (Vec3::from(*a), Vec3::from(*b));
            let out = Vec3::from(*out).xz().normalize_or_zero();
            let k = ((hips - a).xz().dot((b - a).xz()) / (b - a).xz().length_squared().max(1e-6)).clamp(0., 1.);
            let at = a.lerp(b, k);
            let fits = (1.5..=1.8).contains(&(at.y - hips.y))
                && at.distance(hips) <= 1.9
                && facing.dot(-out) > std::f32::consts::FRAC_1_SQRT_2;
            fits.then_some((at, out))
        };
        self.area.ledges.iter().filter_map(near).min_by(|a, b| a.0.distance(hips).total_cmp(&b.0.distance(hips)))
    }
    /// The object that a limb reaches, and where.
    pub fn struck(&self, from: Vec3, tip: Vec3, down: bool) -> Option<(usize, Vec3)> {
        let mut best: Option<(f32, usize, Vec3)> = None;
        for (i, p) in self.pieces.iter().enumerate().filter(|(_, p)| p.blocks()) {
            let fits = match p.kind {
                Kind::Crate | Kind::Statue => true,
                Kind::Lift => !p.active,
                Kind::Lid => down,
                Kind::Crystal => self.reactor.as_ref().is_some_and(|r| r.open(i)),
                _ => false,
            };
            if !fits {
                continue;
            }
            // Low things are in the way of the body behind the limb.
            let low = Vec3::Y * 0.75;
            let k = p.solid.ray(from - p.shift, tip - p.shift);
            let k = k.min(p.solid.ray(from - low - p.shift, tip - low - p.shift));
            // Somebody who jumps under a lid strikes it from below.
            let above = Vec3::Y * 1.4;
            let k = match p.kind {
                Kind::Lid => {
                    [from, tip].iter().map(|q| p.solid.ray(from - p.shift, *q + above - p.shift)).fold(k, f32::min)
                }
                _ => k,
            };
            // An arm can already be inside a thin shape when it is tested.
            let mut own = tip.with_y(from.y - 1.) - p.shift;
            let near = p.solid.push(&mut own, 0.35, 1.4);
            if (k < 1. || near) && best.is_none_or(|(b, ..)| k < b) {
                best = Some((k, i, from + (tip - from) * k));
            }
        }
        best.map(|(_, i, point)| (i, point))
    }

    pub fn hurt(&mut self, i: usize, point: Vec3, damage: u16, globals: &mut Globals) {
        let p = &self.pieces[i];
        let at = p.place();
        match p.kind {
            Kind::Lift => self.pieces[i].active = true,
            Kind::Crystal => {
                if self.reactor.as_mut().is_some_and(|r| r.wound(i, damage)) {
                    (self.pieces[i].mode, self.pieces[i].active) = (ABSENT, true);
                    self.events.push(Event::Break(at + Vec3::Y * 1.5, false));
                } else {
                    self.events.push(Event::Dent(point));
                }
            }
            Kind::Crate | Kind::Statue | Kind::Lid | Kind::Ward => {
                let item = self.number(p, DROP).and_then(Item::new);
                let key = self.number(p, KEY).map(|k| k as i32);
                let statue = p.kind == Kind::Statue;
                (self.pieces[i].mode, self.pieces[i].active) = (ABSENT, true);
                self.events.push(Event::Break(point, statue));
                if statue && let Some(key) = key {
                    *globals.entry(key).or_default() += 1;
                    self.events.push(Event::Key(at));
                }
                if let Some(item) = item {
                    let y = self.floor(at.xz(), at.y - 2., at.y + 2.).map_or(at.y, |f| f.0);
                    self.loot.push(Loot { item, pos: at.with_y(y), age: 0 });
                }
            }
            _ => {}
        }
    }

    /// Somebody leans against an object. A block gives way where it can.
    pub fn shove(&mut self, i: usize, step: Vec2) -> bool {
        let p = &self.pieces[i];
        if p.kind != Kind::Block || step == Vec2::ZERO || p.speed.y != 0. {
            return false;
        }
        let way = if step.x.abs() > step.y.abs() { Vec3::X * step.x } else { Vec3::Z * step.y } * PUSH;
        let free = self.free(i, way);
        if free {
            let p = &mut self.pieces[i];
            p.shift += way;
            p.speed = way;
        }
        free
    }
    // Is there nothing in the way of a block?
    fn free(&mut self, i: usize, way: Vec3) -> bool {
        let at = self.pieces[i].place() + way;
        let axis = way.normalize_or_zero();
        let side = Vec3::new(axis.z, 0., axis.x) * (CRATE_HALF - 0.1);
        let shown = std::mem::replace(&mut self.pieces[i].mode, ABSENT);
        let free = [-1., 0., 1.].into_iter().all(|k| {
            let from = at + Vec3::Y * 0.6 + side * k;
            self.sight(from, from + axis * CRATE_HALF) >= 1.
        });
        self.pieces[i].mode = shown;
        free
    }
    /// One tick of a block by itself. It falls when all of it is over an edge.
    pub fn slide(&mut self, i: usize) {
        let away = self.number(&self.pieces[i], AWAY).map_or(10., f32::from_bits);
        let p = &mut self.pieces[i];
        p.moved = Vec3::ZERO;
        if p.shift == Vec3::ZERO || !p.shown() {
            return;
        }
        p.frame += 1;
        if p.frame as f32 >= away * 60. {
            (p.shift, p.speed, p.frame) = (Vec3::ZERO, Vec3::ZERO, 0);
            return;
        }
        let at = p.place();
        let drop = p.speed.y - CRATE_FALL;
        let shown = std::mem::replace(&mut p.mode, ABSENT);
        let under = [(0., 0.), (1., 1.), (1., -1.), (-1., 1.), (-1., -1.)].map(|(x, z)| {
            let at = at + Vec3::new(x, 0., z) * (CRATE_HALF - 0.02);
            self.floor(at.xz(), at.y + drop - 0.02, at.y + 0.1).map_or(f32::MIN, |f| f.0)
        });
        self.pieces[i].mode = shown;
        let floor = under.into_iter().fold(f32::MIN, f32::max);
        let flat = self.pieces[i].speed.with_y(0.);
        if floor > f32::MIN {
            let p = &mut self.pieces[i];
            p.moved = Vec3::Y * (floor - at.y);
            p.shift += p.moved;
            p.speed = Vec3::ZERO;
        } else if at.y > self.lowest - 20. {
            let on = flat != Vec3::ZERO && self.free(i, flat);
            let p = &mut self.pieces[i];
            p.speed = if on { flat.with_y(drop) } else { Vec3::Y * drop };
            p.moved = p.speed;
            p.shift += p.speed;
        }
    }

    /// A crystal within reach of a few steps that can be broken now.
    pub fn prize(&self, feet: Vec3) -> Option<Vec3> {
        let r = self.reactor.as_ref()?;
        let open = self.pieces.iter().enumerate().filter(|(i, p)| p.shown() && r.open(*i)).map(|(_, p)| p.place());
        open.into_iter().find(|at| (at.y - feet.y).abs() < 0.5 && at.xz().distance(feet.xz()) < 4.6)
    }

    /// What flies into somebody: the way it pushes and how much it hurts.
    pub fn touch(&mut self, feet: Vec3) -> Option<(Vec2, u16)> {
        self.reactor.as_mut()?.touch(&self.pieces, feet)
    }

    /// What burns or cuts somebody who stands there, and where it pushes to.
    pub fn hazard(&self, feet: Vec3) -> Option<Vec2> {
        self.pieces.iter().filter(|p| p.shown()).find_map(|p| match p.kind {
            Kind::Laser => {
                let d = feet - p.at;
                (d.xz().abs().max_element() < 2. && d.y.abs() < 1.).then(|| d.xz().normalize_or(Vec2::X))
            }
            _ => None,
        })
    }

    // ---- the enemies ---------------------------------------------------

    fn group<'a>(&'a self, name: &'a str) -> impl Iterator<Item = usize> + 'a {
        self.foes.iter().enumerate().filter(move |(_, f)| f.group == name).map(|(i, _)| i)
    }
    // Whoever is here because of the fight that the script is at. Those left
    // behind in another part of the room do not hold it up.
    fn present(&self) -> usize {
        let here = |i: &usize| self.watch[*i] == Watch::Present && self.wanted(*i) && !self.strays.contains(i);
        (0..self.foes.len()).filter(here).count()
    }
    /// Does the script ask for this enemy now?
    pub fn wanted(&self, i: usize) -> bool {
        self.called.contains(&self.foes[i].group)
    }
    /// Everything that never comes back: broken, taken or beaten.
    pub fn gone(&self) -> impl Iterator<Item = &str> {
        // The machine is whole again for whoever comes back to it.
        let broken = |p: &&Piece| p.mode == ABSENT && p.active && p.kind != Kind::Crystal;
        let pieces = self.pieces.iter().filter(broken);
        let foes = self.foes.iter().zip(&self.watch).filter(|(_, w)| **w == Watch::Dead);
        pieces.map(|p| p.name.as_str()).chain(foes.map(|(f, _)| f.name.as_str()))
    }

    pub fn mark(&self) -> u32 {
        let pieces = self.pieces.iter().fold(0u32, |h, p| {
            h.rotate_left(3)
                ^ p.mode as u32
                ^ p.frame << 4
                ^ p.shift.x.to_bits()
                ^ p.shift.y.to_bits()
                ^ p.shift.z.to_bits()
        });
        let watch = self.watch.iter().fold(0u32, |h, w| h.rotate_left(2) ^ *w as u32);
        let reactor = self.reactor.as_ref().map_or(0, Reactor::mark);
        pieces ^ watch.rotate_left(9) ^ self.machine.mark() ^ reactor
    }
}

struct Calls<'a> {
    place: &'a mut Place,
    globals: &'a mut Globals,
}

impl Host for Calls<'_> {
    fn call(&mut self, id: u16, a: &Args<'_>) -> Option<Value> {
        let p = &mut *self.place;
        let yes = |b: bool| Some(Value::Int(i32::from(b)));
        match id {
            // The state of objects and zones, by name or by a number given to one.
            0x22a => Some(Value::Int(p.mode(a.text(0)))),
            0x39a => Some(Value::Int(p.named.get(a.int(0) as usize).map_or(0, |n| p.mode(n)))),
            0x22c => {
                p.set_mode(a.text(1), a.int(0));
                None
            }
            0x39c => {
                if let Some(name) = p.named.get(a.int(1) as usize).cloned() {
                    p.set_mode(&name, a.int(0));
                }
                None
            }
            0x395 => {
                if let Some(n) = p.named.get_mut(a.int(1) as usize) {
                    *n = a.text(0).into();
                }
                None
            }
            0x229 => {
                let name = a.text(0);
                // Hidden things are there too, broken ones are not.
                yes(p.pieces.iter().any(|q| q.name == name && (q.shown() || !q.active)))
            }
            // The numbers of the campaign.
            0x22e => Some(Value::Int(self.globals.get(&a.int(0)).copied().unwrap_or(0))),
            0x1f1 => {
                self.globals.insert(a.int(1), a.int(0));
                None
            }
            // Stop watches.
            0x234 | 0x235 => {
                if let Some(c) = p.clocks.get_mut(a.int(0) as usize) {
                    *c = Clock { on: id == 0x235, ..Default::default() };
                }
                None
            }
            0x236 => {
                let time = a.real(0).max(0.) as u32;
                yes(p.clocks.get_mut(a.int(1) as usize).is_some_and(|c| c.passes(time)))
            }
            // The room and its parts.
            0x1e8 => yes(a.text(0) == p.id),
            0x1e9 => yes(a.text(0) == p.chamber),
            0x1ea => yes(p.initial),
            0x1eb => {
                p.initial = false;
                None
            }
            // Groups of enemies.
            0x1e6 => {
                p.call(a.text(1).to_string(), a.int(0).max(0) as usize);
                None
            }
            0x39f => {
                if let Some(name) = p.named.get(a.int(1) as usize).cloned() {
                    p.call(name, a.int(0).max(0) as usize);
                }
                None
            }
            // A boss, and who comes with it.
            0x1e3 => {
                let name = a.text(0).to_string();
                let members: Vec<_> = p.group(&name).filter(|i| p.watch[*i] == Watch::Waiting).collect();
                p.called.insert(name);
                for i in members {
                    p.watch[i] = Watch::Present;
                }
                None
            }
            0x1e7 => Some(Value::Int(p.alive(a.text(0)))),
            0x3a1 => Some(Value::Int(p.named.get(a.int(0) as usize).map_or(0, |n| p.alive(n)))),
            0x3aa => Some(Value::Int(p.present() as i32)),
            0x3a8 => {
                p.limit = if a.int(0) < 0 { 6 } else { a.int(0) as usize };
                None
            }
            0x40a => {
                // The disc has more of them than one player meets.
                let keep = a.int(0).max(0) as usize * (1 + p.players) / 2;
                let extra: Vec<_> = p.group(a.text(1)).skip(keep).collect();
                for i in extra {
                    if p.watch[i] == Watch::Waiting {
                        p.watch[i] = Watch::Left;
                    }
                }
                None
            }
            0x9a => yes(true),
            0x418 | 0x142 | 0x131 | 0x132 => Some(Value::Int(0)),
            0x3d5 | 0x42c => Some(Value::Int(1)),
            // The flow of the stage.
            0x1bc => {
                p.events.push(Event::Music(a.text(1).into()));
                None
            }
            0x284 => {
                p.events.push(Event::Silence);
                None
            }
            0x283 => {
                p.events.push(Event::Clear);
                None
            }
            0x3e5 => {
                p.events.push(Event::Save);
                None
            }
            0x41a | 0x41b => {
                p.held = id == 0x41a;
                None
            }
            _ => None,
        }
    }
}

impl Place {
    /// Brings waiting enemies of a group until so many of them stand.
    fn call(&mut self, name: String, mut left: usize) {
        // More players meet more of them at once.
        left += if left > 0 { self.players.saturating_sub(1) } else { 0 };
        let members: Vec<_> = self.group(&name).collect();
        self.called.insert(name);
        for i in members {
            let room = self.present() < self.limit + self.players - 1;
            match self.watch[i] {
                Watch::Present => left = left.saturating_sub(1),
                Watch::Waiting if left > 0 && room => {
                    self.watch[i] = Watch::Present;
                    left -= 1;
                }
                _ => {}
            }
        }
    }
    fn alive(&self, name: &str) -> i32 {
        let alive = |i: &usize| matches!(self.watch[*i], Watch::Waiting | Watch::Present);
        self.group(name).filter(alive).count() as i32
    }
    fn mode(&self, name: &str) -> i32 {
        if let Some((.., inside)) = self.zones.iter().find(|z| z.0 == name) {
            return if *inside { INSIDE } else { 1 };
        }
        self.pieces.iter().find(|p| p.name == name).map_or(0, |p| p.mode)
    }
    fn set_mode(&mut self, name: &str, mode: i32) {
        let Some(p) = self.pieces.iter_mut().find(|p| p.name == name) else { return };
        // Scripts repeat what they want. Nothing broken comes back by that.
        let broken = p.mode == ABSENT && p.active;
        if p.mode != mode && !broken {
            p.mode = mode;
            p.frame = 0;
        }
    }
}
