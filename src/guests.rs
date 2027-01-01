//! Fighters of Tekken Tag Tournament, for a pak with that disc too. Both games
//! turn the same joints about the same axes, and even share some motions. So
//! each motion becomes the 23 tracks of Tekken 5, and the move tables become
//! the same books as those of its own fighters.
use crate::flashes::Table;
use crate::{
    book::{
        Book, CleanHit, Cue, DirectionChange, Flash, Flashes, GROUND, GUARDED, HIT, IMPULSE_TICKS, Landing, Link,
        Reaction, Receiver, Sequence, Show, State, Strike, Throw,
    },
    combat::{bake, receive, rise, stance},
    drape::{Loose, Push, Shade, Strand, Wings},
    glb::{Source, Writer},
    plates::{self, Font, Picture},
    soldiers::skeleton_file,
};
use anyhow::{Context, Result, ensure};
use ok_converter_common::{
    io::Vfs,
    psx::{Pcm, flac},
};
use ok_tekken5_converter::{
    math::{M3, V3, inv, mul, mul3, quat, transpose, trs},
    motion::{self, Bank, Frame},
    skeleton,
};
use serde::{Deserialize, de::DeserializeOwned};
use serde_json::{Value, json};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet, HashMap, VecDeque},
    f64::consts::TAU,
    rc::Rc,
};

// Joints of a Tekken Tag motion, by their slot.
const SLOTS: usize = 18;
const CHANNELS: usize = 3 + 3 * SLOTS;
const ROOT: usize = 0;
const CHEST: usize = 1;
const HEAD: usize = 2;
const PELVIS: usize = 11;
const JOINTS: [&str; SLOTS] = [
    "root",
    "chest",
    "head",
    "clavicle_A",
    "upperarm_A",
    "forearm_A",
    "hand_A",
    "clavicle_B",
    "upperarm_B",
    "forearm_B",
    "hand_B",
    "pelvis",
    "thigh_A",
    "shin_A",
    "foot_A",
    "thigh_B",
    "shin_B",
    "foot_B",
];
// The bone of Tekken 5 that carries each of them.
const BONE: [usize; SLOTS] = [0, 3, 6, 7, 8, 9, 10, 11, 12, 13, 14, 4, 15, 16, 17, 18, 19, 20];
// How a move names them. See `combat::bake`.
const LIMB: [u8; SLOTS] = [0, 3, 0xff, 5, 6, 7, 8, 9, 10, 11, 12, 4, 14, 15, 16, 18, 19, 20];
const PARENT: [Option<usize>; 21] = [
    None,
    Some(0),
    Some(1),
    Some(2),
    Some(1),
    Some(3),
    Some(5),
    Some(3),
    Some(7),
    Some(8),
    Some(9),
    Some(3),
    Some(11),
    Some(12),
    Some(13),
    Some(4),
    Some(15),
    Some(16),
    Some(4),
    Some(18),
    Some(19),
];
// Tekken 5 bends its spine here, this far above the hips.
const SPINE: f32 = 130.;
// Feet are the one joint whose axes differ: a quarter turn about Z.
const FOOT: M3 = [[0., 1., 0.], [-1., 0., 0.], [0., 0., 1.]];
const ONE: M3 = [[1., 0., 0.], [0., 1., 0.], [0., 0., 1.]];
// The axes of a head that looks ahead, on those of the chest.
const AHEAD: M3 = [[0., 0., 1.], [1., 0., 0.], [0., 1., 0.]];

pub struct Guest {
    pub name: &'static str,
    // The short name in capitals.
    pub plate: &'static str,
    // Three letters for the tables of records.
    tag: &'static str,
    body: usize,
    moveset: usize,
    models: &'static [u16],
}
pub const GUESTS: [Guest; 7] = [
    Guest { name: "Jun Kazama", plate: "JUN", tag: "JUN", body: 30, moveset: 28, models: &[726, 672, 675, 678] },
    Guest { name: "Kunimitsu", plate: "KUNIMITSU", tag: "KUN", body: 28, moveset: 26, models: &[654, 657, 660] },
    Guest { name: "Michelle Chang", plate: "MICHELLE", tag: "MIC", body: 23, moveset: 21, models: &[615, 618, 621] },
    Guest { name: "Ogre", plate: "OGRE", tag: "OGR", body: 14, moveset: 14, models: &[534, 537, 528, 531] },
    Guest { name: "True Ogre", plate: "TRUE OGRE", tag: "TOG", body: 20, moveset: 14, models: &[597, 600, 591, 594] },
    Guest { name: "Unknown", plate: "UNKNOWN", tag: "UNK", body: 33, moveset: 28, models: &[693, 696] },
    // The last costume is Angel.
    Guest { name: "Devil", plate: "DEVIL", tag: "DEV", body: 29, moveset: 27, models: &[663, 669, 666] },
];
// A costume of Devil with a name and a portrait of its own.
const ANGEL: u16 = 666;
const ANGEL_BODY: usize = 38;
const ROGER: usize = 22;
// Another costume of Roger Jr.
pub const ALEX: u16 = 570;

/// One pose: where the root is, in millimetres, and the turn of each joint.
struct Pose {
    place: V3,
    turns: [M3; SLOTS],
}

fn axes(x: f64, y: f64, z: f64) -> M3 {
    let ((sx, cx), (sy, cy), (sz, cz)) = (x.sin_cos(), y.sin_cos(), z.sin_cos());
    [
        [cz * cy, cz * sy * sx - sz * cx, cz * sy * cx + sz * sx],
        [sz * cy, sz * sy * sx + cz * cx, sz * sy * cx - cz * sx],
        [-sy, cy * sx, cy * cx],
    ]
    .map(|r| r.map(|v| v as f32))
}

fn pose(channels: &[u16]) -> Pose {
    let angle = |k: usize| f64::from(channels[k]) * TAU / 65536.;
    let (heading, far) = (angle(0), f64::from(channels[2]));
    Pose {
        place: [heading.sin() * far, f64::from(channels[1]), -heading.cos() * far].map(|v| v as f32),
        turns: std::array::from_fn(|j| {
            let k = 3 + 3 * j;
            axes(-angle(k), -angle(k + 1), angle(k + 2))
        }),
    }
}

// The numbers of a Tekken 5 rotation track that give this turn.
fn track(m: M3) -> V3 {
    let unit = 65536. / std::f32::consts::TAU;
    let [x, y, z, w] = quat(m);
    let long = (x * x + y * y + z * z).sqrt();
    if long < 1e-6 {
        return [0.; 3];
    }
    let d = [x, y, z].map(|v| v / long);
    let wrap = |v: f32| (v * unit).round() as i32 as i16;
    [-(d[1].clamp(-1., 1.).asin()), d[0].atan2(d[2]), -2. * long.atan2(w)].map(|v| f32::from(wrap(v)))
}

// Half of a turn.
fn half(m: M3) -> M3 {
    let [x, y, z, w] = quat(m);
    let q = if w < 0. { [-x, -y, -z, 1. - w] } else { [x, y, z, 1. + w] };
    let long = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    let [x, y, z, w] = q.map(|v| v / long);
    [
        [1. - 2. * (y * y + z * z), 2. * (x * y - z * w), 2. * (x * z + y * w)],
        [2. * (x * y + z * w), 1. - 2. * (x * x + z * z), 2. * (y * z - x * w)],
        [2. * (x * z - y * w), 2. * (y * z + x * w), 1. - 2. * (x * x + y * y)],
    ]
}

fn frame(p: &Pose) -> Frame {
    let mut f: Frame = [[0.; 3]; motion::TRACKS];
    // The clips of Tekken 5 walk backwards along Z.
    f[0] = [p.place[0], 0., p.place[2]];
    f[1] = [0., p.place[1], 0.];
    f[3] = track(p.turns[ROOT]);
    f[4] = track(p.turns[CHEST]);
    f[5] = track(p.turns[PELVIS]);
    f[6] = [-400., 0., 0.];
    // Its chest leans a little from the turn of that track. Take the lean
    // out again where the neck and the arms begin.
    let spine = motion::pose(&f, 1.).1;
    let of = |b: usize| spine.iter().find(|s| s.0 == b).map_or(FOOT, |s| s.1);
    let back = mul3(transpose(mul3(of(2), of(3))), p.turns[CHEST]);
    let head = mul3(back, p.turns[HEAD]);
    let neck = half(mul3(head, transpose(AHEAD)));
    f[7] = track(neck);
    f[8] = track(mul3(transpose(neck), head));
    for (t, slot) in (9..=16).zip(3..=10) {
        let turn = p.turns[slot];
        f[t] = track(if matches!(slot, 3 | 7) { mul3(back, turn) } else { turn });
    }
    for (t, slot) in (17..=22).zip(12..=17) {
        let turn = p.turns[slot];
        f[t] = track(if matches!(slot, 14 | 17) { mul3(turn, FOOT) } else { turn });
    }
    f
}

fn clip(bytes: &[u8]) -> Result<Vec<Pose>> {
    let s = Source::open(bytes)?;
    let data = s.indices(&s.doc["animations"][0]["extras"]["angles"])?;
    let data: Vec<u16> = data.into_iter().map(|v| v as u16).collect();
    ensure!(!data.is_empty() && data.len().is_multiple_of(CHANNELS), "bad motion of the Tekken Tag disc");
    Ok(data.as_chunks::<CHANNELS>().0.iter().map(|p| pose(p)).collect())
}

// Moves can share a motion, which has the number of the first of them.
fn file_number<'de, D: serde::Deserializer<'de>>(d: D) -> Result<u16, D::Error> {
    let name = String::deserialize(d)?;
    let number = name.strip_prefix("motion_").and_then(|n| n.parse().ok());
    number.ok_or_else(|| serde::de::Error::custom(format!("bad motion {name}")))
}

#[derive(Deserialize)]
struct Move {
    #[serde(rename = "anim", deserialize_with = "file_number")]
    motion: u16,
    frames: u16,
    posture: Posture,
    attack_mask: Mask,
    cancel_start: usize,
    next: Alias,
    hit: usize,
    active: [u16; 2],
    sounds: Option<Vec<Sound>>,
    properties: Option<Vec<Property>>,
    attack: Option<Attack>,
}
#[derive(Deserialize)]
struct Posture {
    raw: u32,
}
#[derive(Deserialize)]
struct Mask {
    level: u8,
}
#[derive(Deserialize)]
struct Alias {
    alias: u16,
}
#[derive(Deserialize)]
struct Sound {
    #[serde(rename = "type")]
    kind: u8,
    index: u16,
}
#[derive(Deserialize)]
struct Property {
    frame: u16,
    op: u8,
    arg: i32,
}
#[derive(Deserialize)]
struct Attack {
    bones: Bones,
    object_driven: bool,
}
#[derive(Deserialize)]
struct Bones {
    end0: usize,
    end1: usize,
}
#[derive(Clone, Deserialize)]
struct Cancel {
    cmd: u16,
    kind: String,
    req: u8,
    cond: u8,
    #[serde(default)]
    param: i32,
    dest: u16,
    #[serde(default)]
    transition_type: u16,
    win_start: u16,
    win_end: u16,
    exec: u16,
    shared_list_start: Option<usize>,
}
#[derive(Deserialize)]
struct Steps {
    cmd: u16,
    window: u16,
    steps: Vec<Step>,
}
#[derive(Deserialize)]
struct Step {
    dir: u8,
    buttons: Vec<u8>,
    tag: bool,
}
#[derive(Deserialize)]
struct Hit {
    gate: Option<u16>,
    damage: u16,
    damage_type: u8,
    reaction: usize,
    close_reaction: usize,
    close_distance: u16,
}
#[derive(Deserialize)]
struct Record {
    victims: [u16; 14],
    params: [Option<i32>; 7],
}
#[derive(Deserialize)]
struct Curve {
    constant_frames: u16,
    velocity: i16,
    impulses: Vec<i16>,
}
#[derive(Deserialize)]
struct List<T> {
    entries: Vec<T>,
}
#[derive(Deserialize)]
struct Moves {
    moves: Vec<Move>,
}
#[derive(Deserialize)]
struct Cancels {
    cancels: List<Cancel>,
    shared_cancels: List<Cancel>,
    sequences: List<Steps>,
}
#[derive(Deserialize)]
struct Hits {
    records: Vec<Hit>,
}
#[derive(Deserialize)]
struct Reactions {
    entries: Vec<Record>,
    pushback_curves: List<Curve>,
}
#[derive(Deserialize)]
struct Shortcuts {
    aliases: Vec<Option<usize>>,
}

/// The tables of the disc, which all its fighters share.
pub struct Tag<'a> {
    files: &'a dyn Vfs,
    moves: Vec<Move>,
    cancels: Cancels,
    hits: Vec<Hit>,
    reactions: Reactions,
    motions: RefCell<HashMap<u16, Rc<Vec<Frame>>>>,
}

fn read<T: DeserializeOwned>(files: &dyn Vfs, name: &str) -> Result<T> {
    let bytes = files.read(name)?;
    serde_json::from_slice(&bytes).with_context(|| format!("unexpected {name}"))
}

impl<'a> Tag<'a> {
    pub fn open(files: &'a dyn Vfs) -> Result<Self> {
        let mut moves = read::<Moves>(files, "gamedata/moves.json")?.moves;
        // Feints name a blow that comes after their end.
        for m in moves.iter_mut().filter(|m| m.active[0] >= m.frames) {
            m.active = [0; 2];
        }
        Ok(Self {
            files,
            moves,
            cancels: read(files, "gamedata/cancels.json")?,
            hits: read::<Hits>(files, "gamedata/hits.json")?.records,
            reactions: read(files, "gamedata/reactions.json")?,
            motions: Default::default(),
        })
    }
    /// Those of one fighter of the Tekken 3 disc, and its shortcuts.
    pub fn third(files: &'a dyn Vfs, moveset: usize) -> Result<(Self, Vec<Option<usize>>)> {
        let t = crate::third::tables(files, moveset)?;
        let mut moves = serde_json::from_value::<Moves>(t.moves).context("Tekken 3 moves")?.moves;
        for m in moves.iter_mut().filter(|m| m.active[0] >= m.frames) {
            m.active = [0; 2];
        }
        let tag = Self {
            files,
            moves,
            cancels: serde_json::from_value(t.cancels).context("Tekken 3 cancels")?,
            hits: serde_json::from_value::<Hits>(t.hits).context("Tekken 3 hits")?.records,
            reactions: serde_json::from_value(t.reactions).context("Tekken 3 reactions")?,
            motions: Default::default(),
        };
        Ok((tag, t.aliases))
    }
    /// The motions in the file of a Tekken 3 fighter. Its joints are solved.
    fn learn(&self, model: &[u8]) -> Result<()> {
        let s = Source::open(model)?;
        let names: Vec<&str> = s.list("nodes").iter().map(|n| n["name"].as_str().unwrap_or_default()).collect();
        let rest: Vec<M3> = s.list("nodes").iter().map(|n| rotation(&place(n))).collect();
        let slots = JOINTS.map(|j| names.iter().position(|n| *n == j));
        for a in s.list("animations") {
            // The clips of the demo count from 0 again.
            if a["name"].as_str().is_some_and(|n| n.starts_with("embu_")) {
                continue;
            }
            let id = crate::third::motion(&a["name"])? as u16;
            let mut poses: Vec<Pose> = vec![];
            for c in a["channels"].as_array().into_iter().flatten() {
                let node = c["target"]["node"].as_u64().map(|n| n as usize);
                let Some(slot) = slots.iter().position(|s| s.is_some() && *s == node) else { continue };
                let sampler = &a["samplers"][c["sampler"].as_u64().unwrap_or_default() as usize];
                let keys = s.floats(&sampler["output"])?;
                let turn = c["target"]["path"] == "rotation";
                let count = keys.len() / if turn { 4 } else { 3 };
                while poses.len() < count {
                    let turns = slots.map(|s| s.map_or(ONE, |n| rest[n]));
                    poses.push(Pose { place: [0.; 3], turns });
                }
                for (k, p) in poses.iter_mut().enumerate() {
                    let k = k.min(count.max(1) - 1);
                    if turn {
                        let q = keys.as_chunks::<4>().0.get(k).context("empty track")?;
                        let long = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
                        p.turns[slot] = rotation(&local([0.; 3], q.map(|v| v / long)));
                    } else if slot == ROOT {
                        p.place = keys.as_chunks::<3>().0.get(k).context("empty track")?.map(|v| v * 1000.);
                    }
                }
            }
            ensure!(!poses.is_empty(), "empty motion {id} of the Tekken 3 disc");
            self.motions.borrow_mut().insert(id, Rc::new(poses.iter().map(frame).collect()));
        }
        Ok(())
    }
    fn motion(&self, id: u16) -> Result<Rc<Vec<Frame>>> {
        if let Some(m) = self.motions.borrow().get(&id) {
            return Ok(m.clone());
        }
        let bytes = self.files.read(&format!("motions/motion_{id:04}.glb"))?;
        let frames = Rc::new(clip(&bytes).with_context(|| format!("motion {id}"))?.iter().map(frame).collect());
        self.motions.borrow_mut().insert(id, Rc::clone(&frames));
        Ok(frames)
    }
}

/// The shortcuts of the moves that everybody has.
#[derive(Clone, Copy)]
struct Basics {
    stand: u16,
    crouch: u16,
    // All below this one are ways to move.
    moves: u16,
    power: u16,
    win: u16,
    intro: u16,
    // A second stance, on the floor.
    floor: Option<u16>,
    // Tekken 3, whose moves have fewer kinds of timed events.
    old: bool,
    // What the things that fly are, by their number at the end of a limb.
    flights: &'static [(usize, usize, u8)],
}
const TAG: Basics = Basics {
    stand: 58,
    crouch: 80,
    moves: 346,
    power: 61,
    win: 4770,
    intro: 4,
    floor: None,
    old: false,
    // Devil and True Ogre.
    flights: &[(29, 24, BEAM), (20, 24, BREATH)],
};
// They follow the names in the game's book.
const BEAM: u8 = 1;
const FIRE: u8 = 2;
const GAS: u8 = 3;
const MIST: u8 = 4;
const BREATH: u8 = 5;
// The disc of Tekken 3 lists these in its rules. Dr. Bosconovitch has a
// stance of his own, because his usual one is to lie on the floor.
const THIRD: Basics = Basics {
    stand: 3,
    crouch: 40,
    moves: 342,
    power: 6,
    win: 3431,
    intro: 0,
    floor: None,
    old: true,
    flights: &[(17, 26, FIRE), (17, 27, GAS), (19, 25, MIST), (19, 28, MIST)],
};
const DOCTOR: Basics = Basics { stand: 40, crouch: 3583, floor: Some(3), ..THIRD };

/// A fighter's own view of the tables.
struct Fighter<'a> {
    basics: Basics,
    tag: &'a Tag<'a>,
    body: usize,
    moveset: usize,
    aliases: Vec<Option<usize>>,
    bones: &'a [skeleton::Bone],
    scale: f32,
}

// Directions are the same bits in both games, four places apart.
fn directions(cmd: u16) -> u16 {
    cmd >> 4 & 0x3fe
}

impl Fighter<'_> {
    fn get(&self, alias: u16) -> Option<&Move> {
        self.tag.moves.get((*self.aliases.get(usize::from(alias))?)?)
    }
    fn named(&self, alias: u16) -> Result<&Move> {
        self.get(alias).with_context(|| format!("no move {alias}"))
    }
    // Some moves in the shared tables belong to one fighter. What asks for a
    // partner or a certain opponent never passes here.
    fn allowed(&self, need: u8) -> bool {
        let n = usize::from(need);
        match n {
            0 | 0xed => true,
            0x01..=0x21 => self.moveset == n - 1,
            0x22..=0x42 => self.moveset != n - 0x22,
            0x85..=0xa6 => self.body == n - 0x85,
            0xc9..=0xea => self.body != n - 0xc9,
            _ => false,
        }
    }
    // The ways out of a move, with shared lists in place. The last one is
    // where it goes on its own.
    fn cancels(&self, m: &Move) -> Result<Vec<&Cancel>> {
        let mut out = vec![];
        for c in self.tag.cancels.cancels.entries.iter().skip(m.cancel_start) {
            if let Some(start) = c.shared_list_start {
                let shared = self.tag.cancels.shared_cancels.entries.iter().skip(start);
                out.extend(shared.take_while(|c| c.kind != "return").filter(|c| self.allowed(c.req)));
            } else if c.kind == "end" {
                out.push(c);
                return Ok(out);
            } else if self.allowed(c.req) {
                out.push(c);
            }
        }
        anyhow::bail!("move without an end")
    }
    fn end(&self, m: &Move) -> Result<&Cancel> {
        self.cancels(m)?.pop().context("move without an end")
    }
    // Each hit can have conditions about the opponent. The last has none.
    fn hit(&self, m: &Move) -> Result<&Hit> {
        self.tag.hits.iter().skip(m.hit).take(32).find(|h| h.gate.is_none()).context("strike without a hit")
    }
    fn flight(&self, m: &Move) -> u8 {
        let end = m.attack.as_ref().map_or(0, |a| a.bones.end0);
        self.basics.flights.iter().find(|f| (f.0, f.1) == (self.body, end)).map_or(0, |f| f.2)
    }
    fn strikes(&self, m: &Move) -> bool {
        m.active[0] != 0 && self.hit(m).is_ok_and(|h| h.damage_type != 1 && (1..256).contains(&h.damage))
    }
    fn grabs(&self, m: &Move) -> bool {
        m.active[0] != 0 && self.hit(m).is_ok_and(|h| h.damage_type == 1)
    }
    // Moves without a blow of their own count if one follows.
    fn playable(&self, alias: u16) -> Result<bool> {
        let Some(m) = self.get(alias) else { return Ok(false) };
        if self.strikes(m) || alias == self.basics.power {
            return Ok(true);
        }
        if m.active[0] != 0 || alias < self.basics.moves {
            return Ok(false);
        }
        Ok(self.follows(alias, m)?.is_some()
            || self.inputs(m)?.iter().any(|c| {
                c.cmd < 0x4000
                    && c.cmd & 15 != 0
                    && c.cond == 0
                    && c.dest >= self.basics.moves
                    && self.get(c.dest).is_some_and(|m| self.strikes(m))
            }))
    }
    // The inputs of a move and of the one that goes on with its motion from
    // the first tick.
    fn inputs(&self, m: &Move) -> Result<Vec<&Cancel>> {
        let mut all = self.cancels(m)?;
        let on = all.iter().find(|c| c.kind == "command" && c.cmd == 0x10 && c.cond == 0 && c.exec == 1);
        let on = on.and_then(|c| self.get(c.dest));
        if let Some(on) = on.filter(|on| m.active[0] == 0 && on.active[0] == 0 && on.motion == m.motion) {
            all.extend(self.cancels(on)?);
        }
        Ok(all)
    }
    fn links(&self, m: &Move) -> Result<Vec<Link>> {
        let mut links: Vec<Link> = vec![];
        for c in self.inputs(m)? {
            let buttons = c.cmd & 15;
            if c.kind != "command" || c.cmd >= 0x4000 || buttons == 0 || !matches!(c.cond, 0 | 37) {
                continue;
            }
            if buttons == 15 && c.dest != self.basics.power {
                continue;
            }
            if c.win_start > c.win_end || !self.playable(c.dest)? {
                continue;
            }
            // With this mark, any of the buttons does it.
            let either = c.cmd & 16 != 0 && buttons != 15;
            let singles = (1..15).filter(|b| either && b & !buttons == 0);
            for buttons in singles.chain((!either).then_some(buttons)) {
                let link = Link {
                    buttons,
                    directions: directions(c.cmd),
                    first: c.win_start,
                    last: c.win_end,
                    switch: c.exec,
                    to: c.dest,
                };
                let same = |l: &Link| (l.buttons, l.directions, l.first, l.last);
                if !links.iter().any(|l| same(l) == same(&link)) {
                    links.push(link);
                }
            }
        }
        Ok(links)
    }
    // Where a blow leads once it has landed.
    fn landings(&self, alias: u16, m: &Move) -> Result<Vec<Landing>> {
        let either = if self.basics.old { 57 } else { 60 };
        let mut out: Vec<Landing> = vec![];
        for c in self.cancels(m)? {
            let on = match c.cond {
                26 => HIT,
                27 | 28 => GUARDED,
                n if n == either => HIT | GUARDED,
                _ => continue,
            };
            if c.kind != "command" || c.cmd >= 0x4000 || c.dest == alias || c.dest < self.basics.moves {
                continue;
            }
            if c.win_start > c.win_end || c.win_end < m.active[0] || c.win_end > 255 || c.exec > 255 {
                continue;
            }
            // Throws have their own rules.
            let Some(to) = self.get(c.dest).filter(|to| to.active[0] == 0 || self.strikes(to)) else { continue };
            let buttons = c.cmd & 15;
            let input = Link {
                buttons,
                directions: directions(c.cmd),
                first: c.win_start,
                last: c.win_end,
                switch: c.exec,
                to: c.dest,
            };
            match out.iter_mut().find(|l| l.input == input) {
                Some(l) => l.on |= on,
                None => {
                    let keep = to.motion == m.motion && matches!(c.transition_type, 1..=3 | 20..=22);
                    out.push(Landing { on, keep, input });
                }
            }
        }
        Ok(out)
    }
    // What a move turns into with no input: its next hit, or the blow that
    // its preparation leads to.
    fn follows(&self, alias: u16, m: &Move) -> Result<Option<Link>> {
        for c in self.cancels(m)? {
            let end = c.kind == "end";
            if !(end || c.cmd == 0x10) || c.cond != 0 || c.dest == alias {
                continue;
            }
            let first = c.win_start == c.win_end || matches!(c.transition_type, 1..=3 | 20..=22);
            let Some(to) = self.get(c.dest).filter(|to| self.strikes(to)) else { continue };
            if end {
                let at = self.length(m)?.saturating_sub(1).max(1);
                return Ok(Some(Link { buttons: 0, directions: 0, first: at, last: at, switch: at, to: c.dest }));
            }
            // The next part of the same motion starts at its own blow.
            let late = to.motion == m.motion && to.active[0] > m.active[1];
            if !first || c.exec == 0 || c.exec < m.active[0] && !late {
                continue;
            }
            return Ok(Some(Link {
                buttons: 0,
                directions: 0,
                first: c.win_start,
                last: c.win_end,
                switch: c.exec,
                to: c.dest,
            }));
        }
        Ok(None)
    }
    // A direction held through the wind-up makes the blow a later one.
    fn charge(&self, m: &Move) -> Result<Option<Link>> {
        for c in self.cancels(m)? {
            let code = directions(c.cmd);
            if c.kind != "command" || c.cmd & 0x401f != 0x10 || !matches!(code, 16 | 64) || c.cond != 0 {
                continue;
            }
            if c.win_start == 0 || c.win_start >= c.win_end || c.exec != c.win_end || c.exec >= m.active[0] {
                continue;
            }
            if self.get(c.dest).is_some_and(|to| to.active[0] > m.active[0] && self.strikes(to)) {
                return Ok(Some(Link {
                    buttons: 0,
                    directions: code,
                    first: c.win_start,
                    last: c.win_end,
                    switch: c.exec,
                    to: c.dest,
                }));
            }
        }
        Ok(None)
    }
    fn length(&self, m: &Move) -> Result<u16> {
        let end = self.end(m)?.exec;
        Ok(if end == 0 || end > m.frames.max(1) { m.frames } else { end })
    }
    fn reaction(&self, record: usize, slot: usize) -> Result<Reaction> {
        let r = self.tag.reactions.entries.get(record).context("no reaction")?;
        let Some(m) = self.get(r.victims[slot]) else { return Ok(Reaction::default()) };
        // The angle and the curve of the push behind each group of slots.
        let [angle, curve] = match slot {
            2 | 3 => [2, 3],
            10 | 11 => [7, 6],
            12 | 13 => [4, 5],
            _ => [0, 1],
        };
        let curve = r.params[curve].unwrap_or(0);
        let curve = usize::try_from(curve).ok().and_then(|k| self.tag.reactions.pushback_curves.entries.get(k));
        let curve = curve.context("no pushback")?;
        let mut push = [0; IMPULSE_TICKS];
        for (p, v) in push.iter_mut().zip(&curve.impulses) {
            *p = *v;
        }
        let mut after = self.get(self.end(m)?.dest);
        let state = after.map_or(0, |m| m.posture.raw);
        // Lying, or in the second part of a fall.
        let knockdown = state & 4 != 0 || state & 0x402 == 0x402;
        // The side to lie on shows when the fall is over.
        for _ in 0..4 {
            let Some(m) = after.filter(|m| m.posture.raw & 0x406 == 0x402) else { break };
            after = self.get(self.end(m)?.dest);
        }
        let lying = after.map_or(state, |m| m.posture.raw);
        Ok(Reaction {
            motion: 0x4000 | m.motion,
            frames: self.length(m)?,
            angle: r.params.get(angle).copied().flatten().unwrap_or(0) as u16 as i16,
            push,
            slide: (curve.constant_frames, curve.velocity),
            knockdown,
            prone: lying & 0x204 == 0x204,
            wall: 0,
        })
    }
    fn strike(&self, alias: u16) -> Result<Strike> {
        let m = self.named(alias)?;
        let frames = self.tag.motion(m.motion)?;
        let [first, mut last] = [m.active[0], m.active[1].max(m.active[0])];
        let attack = m.attack.as_ref();
        let ends = attack.map_or([0; 2], |a| [a.bones.end0, a.bones.end1]);
        let flight = self.flight(m);
        // These two still strike after the move has let them go.
        let lasts = match flight {
            FIRE => 24,
            GAS => 46,
            _ => 0,
        };
        if first > 0 {
            last = last.max((first + lasts).min(self.length(m)?.max(2) - 2));
        }
        // Past the joints there are blades, tails and the things that fly.
        let (mut limbs, mut more) = ([0; 4], 0);
        for (limb, end) in limbs.iter_mut().zip(ends) {
            (*limb, more) = match end {
                22 => (LIMB[6], more.max(300)),
                18 | 19 if self.body == 20 => (LIMB[PELVIS], more.max(900)),
                20 | 23 => (LIMB[HEAD], more.max(500)),
                _ => (LIMB.get(end).copied().unwrap_or(0), more),
            };
        }
        let mut baked = bake(self.bones, self.scale, &frames, &[], (first, last), limbs)?;
        for c in &mut baked.contacts {
            if attack.is_none_or(|a| a.object_driven) || c[2] <= 0 {
                *c = [0, 1100, 1400];
            }
            c[2] += more;
        }
        for (n, c) in baked.contacts.iter_mut().enumerate() {
            // True Ogre breathes down from the air, where he drifts back.
            if flight == BREATH {
                c[1] = c[1].min(1100);
            }
            c[2] = match flight {
                // Millimetres in each tick.
                BEAM => 600 + 200 * n as i32,
                FIRE => 500 + 128 * n as i32,
                BREATH => (600 + 100 * n as i32).min(3000),
                _ => continue,
            }
            .min(12000) as i16;
        }
        // A blade, a tail or a thing that flies has no joints at its ends.
        if more > 0 || flight != 0 || attack.is_none_or(|a| a.object_driven) {
            baked.shafts.clear();
        }
        let end = self.length(m)?.max(last + 1);
        let mut out = Strike {
            lean: baked.lean,
            body: baked.body,
            travel: baked.travel,
            contacts: baked.contacts,
            shafts: baked.shafts,
            limbs,
            motion: m.motion,
            first,
            last,
            end,
            links: self.links(m)?,
            automatic: self.follows(alias, m)?,
            flight,
            flashes: self.flashes(m),
            ..Strike::default()
        };
        if first == 0 {
            return Ok(out);
        }
        let hit = self.hit(m)?;
        out.charge = self.charge(m)?;
        out.landings = self.landings(alias, m)?;
        out.damage = hit.damage as u8;
        out.level = match m.attack_mask.level {
            1 => 1,
            3 => 4,
            4 => 5,
            // None of these can be guarded.
            6 | 7 | 9 => 7,
            _ => 2,
        };
        let strong = out.damage >= 20;
        for s in m.sounds.iter().flatten() {
            match s.kind {
                6 => out.cues.push((0, Cue::Effect(if strong { 0x1f } else { 0x1e }))),
                7 => out.contact_sound = Some(if strong { 0x1f } else { 0x1e }),
                _ => {}
            }
        }
        out.cues.truncate(1);
        let of = |slot| self.reaction(hit.reaction, slot);
        out.hit = of(0)?;
        out.crouch_hit = of(1)?;
        out.counter = of(2)?;
        out.crouch_counter = of(3)?;
        out.guard = of(if out.level == 1 { 11 } else { 10 })?;
        out.crouch_guard = of(11)?;
        out.grounded = [of(12)?, of(13)?];
        if hit.close_distance > 0 && hit.close_reaction != 0 {
            out.clean = Some(CleanHit {
                distance: hit.close_distance,
                damage: (hit.damage + hit.damage / 2).min(255) as u8,
                hit: self.reaction(hit.close_reaction, 0)?,
            });
        }
        Ok(out)
    }
    // Walk the directions from standing and crouching. Each step changes
    // what the buttons do next.
    fn footwork(&self) -> Result<BTreeMap<u16, State>> {
        let mut todo = VecDeque::from([self.basics.stand, self.basics.crouch]);
        todo.extend(self.basics.floor);
        let mut states = BTreeMap::new();
        while let Some(id) = todo.pop_front() {
            if states.contains_key(&id) {
                continue;
            }
            let Some(m) = self.get(id).filter(|m| m.active[0] == 0) else { continue };
            let last = self.end(m)?;
            let rest = if last.exec == 0 { m.next.alias } else { last.dest };
            let rest = if self.get(rest).is_some_and(|m| m.active[0] == 0) { rest } else { self.basics.stand };
            let mut state = State {
                step: None,
                body: vec![],
                grabs: vec![],
                attacks: self.links(m)?,
                next: vec![],
                end: self.length(m)?.max(1),
                rest,
                away: false,
            };
            todo.push_back(rest);
            for c in self.cancels(m)? {
                let dash = matches!(c.cmd, 0x8001 | 0x8002);
                let code = if dash { c.cmd } else { directions(c.cmd) };
                // One input may stand for a side and its diagonals. Those with
                // up alone are jumps.
                let code = if !dash && code & 0x7e != 0 { code & 0x7e } else { code };
                let plain = c.cmd >= 0x8000 || c.cmd & 0x401f == 0x10;
                let always = c.cond == 0 || dash && c.cond == 37;
                if !plain || code == 0 || (128..0x8000).contains(&code) || !always || c.kind == "end" {
                    continue;
                }
                if c.win_start > c.win_end || !self.get(c.dest).is_some_and(|m| m.active[0] == 0) {
                    continue;
                }
                todo.push_back(c.dest);
                state.next.push(DirectionChange {
                    directions: code,
                    first: c.win_start,
                    last: c.win_end,
                    to: c.dest,
                    within: None,
                    side: 0,
                });
            }
            states.insert(id, state);
        }
        Ok(states)
    }
    // A button with a direction, or behind a series of them.
    fn sequence(&self, c: &Cancel) -> Option<Sequence> {
        let link = |buttons, directions| Link {
            buttons,
            directions,
            first: c.win_start,
            last: c.win_end,
            switch: c.exec,
            to: c.dest,
        };
        if c.cmd < 0x8000 {
            let buttons = c.cmd & 15;
            let plain = c.kind == "command" && c.cmd < 0x4000 && buttons != 0 && buttons != 15;
            return plain.then(|| Sequence {
                states: vec![],
                prefix: vec![],
                ticks: 0,
                input: link(buttons, directions(c.cmd)),
            });
        }
        let s = self.tag.cancels.sequences.entries.iter().find(|s| s.cmd == c.cmd)?;
        let bit = |d: u8| 1_u16 << d.clamp(1, 9);
        let (end, prefix) = s.steps.split_last()?;
        if prefix.len() > 7 || s.steps.iter().any(|s| s.tag) || prefix.iter().any(|s| !s.buttons.is_empty()) {
            return None;
        }
        let buttons = end.buttons.iter().fold(0, |b, k| b | 1 << (k.clamp(&1, &4) - 1));
        (buttons != 0).then(|| Sequence {
            states: vec![],
            prefix: prefix.iter().map(|s| bit(s.dir)).collect(),
            ticks: s.window,
            input: link(buttons, bit(end.dir)),
        })
    }
    // APPROACH is the side the opponent shows: 2 front, 3 back, 4 and 5 sides.
    // The effects of a move at the joints of its fighter. The spray
    // of a hit, 8, is left out: the game shows that at every contact.
    fn flashes(&self, m: &Move) -> Vec<Flash> {
        let mut out = vec![];
        for p in m.properties.iter().flatten() {
            let list: &[Show] = match p.op {
                4 | 10 => &[Show::Shared(9)],
                6 => &[Show::Own(0)],
                7 => &[Show::Theirs(0)],
                9 => &[Show::Shared(7), Show::Shared(8)],
                // Tekken 3 has damage there.
                11 if !self.basics.old => &[Show::Shared(5), Show::Shared(6)],
                _ => continue,
            };
            let slot = usize::try_from(p.arg).unwrap_or(0);
            let joint = match slot {
                _ if p.op == 4 => GROUND,
                // Past the joints there are a blade and what is in the head.
                22 => BONE[6] as u8,
                _ => BONE.get(slot).map_or(BONE[HEAD], |&b| b) as u8,
            };
            out.extend(list.iter().map(|&show| Flash { at: p.frame, joint, turn: 0, show }));
        }
        out
    }
    fn throw(&self, command: &Sequence, approach: u8) -> Result<Option<Throw>> {
        let grab = self.named(command.input.to)?;
        let cancels = self.cancels(grab)?;
        let Some(c) = cancels.iter().find(|c| c.cmd == 0x10 && c.cond == approach) else { return Ok(None) };
        let Some(m) = self.get(c.dest) else { return Ok(None) };
        let hit = self.hit(m)?;
        let record = self.tag.reactions.entries.get(hit.reaction).context("throw without a victim")?;
        let Some(v) = self.get(record.victims[0]) else { return Ok(None) };
        let (body, victim) = (self.tag.motion(m.motion)?, self.tag.motion(v.motion)?);
        let ground = |f: &Frame| {
            let (p, _) = motion::pose(f, self.scale);
            [p[0].round() as i16, p[2].round() as i16]
        };
        let path: Vec<_> = body.iter().zip(victim.iter()).map(|(a, b)| [ground(a), ground(b)]).collect();
        ensure!(!path.is_empty(), "empty throw");
        // The hits are timed on either of the two.
        let mut hits = vec![];
        let damage = if self.basics.old { 11 } else { 12 };
        for (side, op) in [(m, damage), (v, damage + 1)] {
            for p in side.properties.iter().flatten().filter(|p| p.op == op && usize::from(p.frame) < path.len()) {
                let damage = if p.arg == 0 { i32::from(hit.damage) } else { p.arg };
                if (1..256).contains(&damage) {
                    hits.push((p.frame, damage as u8));
                }
            }
            if !hits.is_empty() {
                break;
            }
        }
        if hits.is_empty() {
            hits.push(((path.len() * 2 / 3) as u16, if hit.damage == 0 { 30 } else { hit.damage.min(255) as u8 }));
        }
        // 1, 2 or both get away. Four stands for no way out.
        let escape = self.cancels(v)?.iter().find_map(|c| matches!(c.cond, 61..=63).then(|| u16::from(c.cond) - 60));
        let mut previous = None;
        let travel = self.tag.motion(grab.motion)?;
        let travel = travel.iter().map(|f| {
            let p = ground(f);
            let prev = previous.replace(p).unwrap_or(p);
            [p[0].saturating_sub(prev[0]), p[1].saturating_sub(prev[1])]
        });
        Ok(Some(Throw {
            command: command.clone(),
            escape: escape.unwrap_or(4),
            grab: grab.motion,
            range: u16::try_from(c.param).unwrap_or(1500),
            end: self.length(grab)?.max(grab.active[1] + 1),
            travel: travel.collect(),
            first: grab.active[0],
            last: grab.active[1].max(grab.active[0]),
            attacker: m.motion,
            camera: None,
            victim: victim.iter().take(path.len()).copied().collect(),
            path,
            hits,
            flashes: [self.flashes(m), self.flashes(v)],
            target: crate::book::STANDING,
            others: vec![],
            around: [None; 3],
            lead: None,
            clip: 0,
            next: vec![],
            escapes: vec![],
            then: vec![],
        }))
    }
    // The last command of the stance with this code is the plain one.
    fn step(&self, code: u16) -> Result<u16> {
        let list = self.cancels(self.named(self.basics.stand)?)?;
        // Dr. Bosconovitch does not walk. He stays in his stance.
        let to = list.iter().rfind(|c| c.cmd == code && c.cond == 0).map_or(self.basics.stand, |c| c.dest);
        Ok(self.named(to)?.motion)
    }

    // The stance on the floor and the plain ways to lie that follow it.
    fn lying(&self, state: u16) -> Result<Vec<u16>> {
        let mut all = vec![state];
        while all.len() < 4 {
            let next = self.end(self.named(all[all.len() - 1])?)?.dest;
            if all.contains(&next) || self.get(next).is_none_or(|m| m.active[0] != 0) {
                break;
            }
            all.push(next);
        }
        Ok(all)
    }

    // The stance on the floor. Forward gets up from it, back guards there.
    fn floor(
        &self,
        state: u16,
        states: &mut BTreeMap<u16, State>,
        strikes: &BTreeMap<u16, Strike>,
    ) -> Result<crate::book::Stance> {
        let idle = self.named(state)?;
        let graph = states.get_mut(&state).context("no stance on the floor")?;
        graph.rest = state;
        let to = |way: u16| graph.next.iter().find(|c| c.directions & way != 0 && c.to != state).map(|c| c.to);
        let (up, guard) = (to(64).context("no way up")?, to(16).context("no guard on the floor")?);
        graph.next.retain(|c| c.to == up || c.to == guard);
        let mut after = vec![];
        let lying = self.lying(state)?;
        for &id in strikes.keys() {
            if lying.contains(&self.end(self.named(id)?)?.dest) {
                after.push(id);
            }
        }
        if let Some(s) = states.get_mut(&guard) {
            s.rest = state;
        }
        Ok(crate::book::Stance {
            state,
            stand: idle.motion,
            body: stance(self.bones, self.scale, &self.tag.motion(idle.motion)?)?,
            walk: [(up, self.named(up)?.motion), (guard, self.named(guard)?.motion)],
            after,
            lies: true,
        })
    }

    fn book(&self, common: &Bank) -> Result<Book> {
        let mut states = self.footwork()?;
        if let Some(floor) = self.basics.floor {
            let mut more = vec![];
            for id in self.lying(floor)?.into_iter().skip(1) {
                more.extend(self.links(self.named(id)?)?);
            }
            states.get_mut(&floor).context("no stance on the floor")?.attacks.extend(more);
        }
        let openers = self.links(self.named(self.basics.stand)?)?;
        let mut sequences: Vec<(Sequence, bool)> = vec![];
        let mut known = HashMap::new();
        let base = std::iter::once(self.basics.stand);
        for state in base.chain(states.keys().copied().filter(|&k| k != self.basics.stand)) {
            for c in self.cancels(self.named(state)?)? {
                // The states hold their plain blows, but not their grabs.
                let known_there =
                    state != self.basics.stand && c.cmd < 0x8000 && !self.get(c.dest).is_some_and(|m| self.grabs(m));
                if known_there || !matches!(c.cond, 0 | 37) {
                    continue;
                }
                let Some(command) = self.sequence(c) else { continue };
                let k = *known.entry((c.cmd, c.dest)).or_insert_with(|| {
                    // One step alone is still no plain command.
                    sequences.push((command, c.cmd >= 0x8000));
                    sequences.len() - 1
                });
                sequences[k].0.states.push(state);
            }
        }
        let (mut techniques, mut throws) = (vec![], vec![]);
        for (mut s, listed) in sequences {
            if s.states.first() == Some(&self.basics.stand) {
                s.states.clear();
            }
            let Some(m) = self.get(s.input.to) else { continue };
            if self.grabs(m) {
                throws.extend(self.throw(&s, 2)?);
            } else if listed && self.playable(s.input.to)? {
                techniques.push(s);
            }
        }
        // Longer inputs first, and the plain grab last.
        throws.sort_by_key(|t| std::cmp::Reverse((t.command.prefix.len(), t.command.input.directions != 0)));
        let mut positional = [None; 3];
        let plain = |t: &&Throw| {
            let c = &t.command;
            c.prefix.is_empty() && c.input.directions == 0 && c.input.buttons == 5
        };
        if let Some(command) = throws.iter().find(plain).map(|t| t.command.clone()) {
            for (slot, approach) in positional.iter_mut().zip(3..=5) {
                if let Some(t) = self.throw(&command, approach)? {
                    *slot = Some(throws.len());
                    throws.push(t);
                }
            }
        }
        let attacks = states.values().flat_map(|s| s.attacks.iter()).chain(&openers).map(|l| l.to);
        let mut todo: VecDeque<u16> = attacks.chain(techniques.iter().map(|t| t.input.to)).collect();
        let mut strikes = BTreeMap::new();
        while let Some(id) = todo.pop_front() {
            if strikes.contains_key(&id) {
                continue;
            }
            let s = self.strike(id).with_context(|| format!("strike {id}"))?;
            todo.extend(s.links.iter().chain(&s.automatic).chain(&s.charge).map(|l| l.to));
            todo.extend(s.landings.iter().map(|l| l.input.to));
            strikes.insert(id, s);
        }
        let mut reactions: BTreeMap<u16, Receiver> = BTreeMap::new();
        for s in strikes.values() {
            let all = [s.hit, s.guard, s.counter, s.crouch_hit, s.crouch_counter, s.crouch_guard];
            for r in all.into_iter().chain(s.grounded).chain(s.clean.map(|c| c.hit)) {
                if r.motion != 0 && !reactions.contains_key(&r.motion) {
                    let frames = self.tag.motion(r.motion & 0x3fff)?;
                    let mut clip = receive(self.bones, self.scale, &frames, None)?;
                    clip.frames = frames.to_vec();
                    let mut of = self.tag.moves.iter().filter(|m| m.motion == r.motion & 0x3fff);
                    clip.flashes = of.find_map(|m| Some(self.flashes(m)).filter(|l| !l.is_empty())).unwrap_or_default();
                    reactions.insert(r.motion, clip);
                }
            }
        }
        let alternate = match self.basics.floor {
            Some(state) => Some(self.floor(state, &mut states, &strikes)?),
            None => None,
        };
        let motion = |alias: u16| self.named(alias).map(|m| m.motion);
        let body = |alias: u16| stance(self.bones, self.scale, &self.tag.motion(motion(alias)?)?);
        Ok(Book {
            skeleton: skeleton_file(self.bones, self.scale),
            stand: motion(self.basics.stand)?,
            standing_body: body(self.basics.stand)?,
            crouch: motion(self.basics.crouch)?,
            crouching_body: body(self.basics.crouch)?,
            rise: rise(common, self.scale)?,
            walk: [self.step(0x410)?, self.step(0x110)?],
            dash: [self.step(0x8001)?, self.step(0x8002)?],
            win: motion(self.basics.win)?,
            win_flight: self.named(self.basics.win).map(|m| (self.flight(m), m.active))?,
            intro: motion(self.basics.intro)?,
            base: self.basics.stand,
            alternate,
            states,
            openers,
            strikes,
            techniques,
            reactions,
            throws,
            positional,
            ..Book::default()
        })
    }
}

// Turns and places as the converter's files write them, in metres.
fn place(node: &Value) -> [f32; 16] {
    let list = |key: &str, or: &[f32]| -> Vec<f32> {
        node[key].as_array().map_or(or.to_vec(), |a| a.iter().map(|v| v.as_f64().unwrap_or(0.) as f32).collect())
    };
    let (t, r) = (list("translation", &[0.; 3]), list("rotation", &[0., 0., 0., 1.]));
    local([t[0], t[1], t[2]], [r[0], r[1], r[2], r[3]])
}
fn local(t: V3, [x, y, z, w]: [f32; 4]) -> [f32; 16] {
    let turn = [
        [1. - 2. * (y * y + z * z), 2. * (x * y - z * w), 2. * (x * z + y * w)],
        [2. * (x * y + z * w), 1. - 2. * (x * x + z * z), 2. * (y * z - x * w)],
        [2. * (x * z - y * w), 2. * (y * z + x * w), 1. - 2. * (x * x + y * y)],
    ];
    trs(t, turn)
}
fn rotation(m: &[f32; 16]) -> M3 {
    [[m[0], m[4], m[8]], [m[1], m[5], m[9]], [m[2], m[6], m[10]]]
}

// Set the nodes as one pose of a clip has them. The hands and faces are such
// clips, with a pose a frame.
fn posed(nodes: &[Value], locals: &mut [[f32; 16]], bytes: &[u8], frame: usize) -> Result<()> {
    let s = Source::open(bytes)?;
    let clip = &s.doc["animations"][0];
    for c in clip["channels"].as_array().into_iter().flatten() {
        let name = &s.doc["nodes"][c["target"]["node"].as_u64().unwrap_or_default() as usize]["name"];
        let name = name.as_str().unwrap_or_default();
        if !name.starts_with("node_") {
            continue;
        }
        let Some(k) = nodes.iter().position(|n| n["name"] == name) else { continue };
        let sampler = c["sampler"].as_u64().unwrap_or_default() as usize;
        let keys = s.floats(&clip["samplers"][sampler]["output"])?;
        let m = locals[k];
        let at = |width: usize| {
            let last = (keys.len() / width).max(1) - 1;
            keys.get(frame.min(last) * width..).and_then(|v| v.get(..width))
        };
        match c["target"]["path"].as_str() {
            Some("rotation") => {
                if let Some(&[x, y, z, w]) = at(4) {
                    locals[k] = local([m[12], m[13], m[14]], [x, y, z, w]);
                }
            }
            Some("translation") => {
                if let Some(t) = at(3) {
                    locals[k][12..15].copy_from_slice(t);
                }
            }
            _ => {}
        }
    }
    Ok(())
}

struct Body {
    out: Writer,
    nodes: Vec<usize>,
    bones: Vec<skeleton::Bone>,
    loose: Loose,
}

// What moves the nodes behind the skeleton, as the converter notes it.
#[derive(Default, Deserialize)]
#[serde(default)]
struct Extras {
    cloth: Vec<Sway>,
    bodies: Vec<Block>,
    wings: Option<Flight>,
    // Nodes of the wolf, and the joint that each follows.
    follow: Vec<[usize; 2]>,
    // Blades that show with the moves of another fighter only.
    moveset: Vec<[usize; 2]>,
}
#[derive(Deserialize)]
struct Sway {
    node: usize,
    keep: f32,
    gravity: f32,
    frames: f32,
    length: f32,
    limits: [f32; 4],
    flags: u8,
    stretch: [f32; 2],
    bodies: Vec<usize>,
}
#[derive(Deserialize)]
struct Block {
    node: usize,
    kind: u32,
    matrix: [f32; 16],
    radii: [f32; 3],
}
#[derive(Deserialize)]
struct Flight {
    nodes: Vec<usize>,
    frames: Vec<Vec<[f32; 7]>>,
}

#[derive(Deserialize)]
struct Model {
    model: u16,
    motion_scale: f32,
    hands: Option<Pack>,
    face: Option<Pack>,
}
#[derive(Deserialize)]
struct Pack {
    file: String,
    default: Option<usize>,
}
#[derive(Deserialize)]
struct Models {
    models: Vec<Model>,
}

// The body on our bones. What hangs on a joint for good becomes a part of
// it. What swings in the wind has bones of its own behind the others.
fn model(files: &dyn Vfs, m: &Model) -> Result<Body> {
    let bytes = files.read(&format!("characters/model_{:03}.glb", m.model))?;
    let s = Source::open(&bytes)?;
    let list = s.list("nodes");
    let mut locals: Vec<[f32; 16]> = list.iter().map(place).collect();
    if let Some(h) = &m.hands {
        let kind = h.default.unwrap_or(0);
        let frame = if kind == 0 { 0 } else { kind + 15 };
        posed(list, &mut locals, &files.read(&format!("characters/{}", h.file))?, frame)?;
    }
    if let Some(f) = &m.face {
        posed(list, &mut locals, &files.read(&format!("characters/{}", f.file))?, 0)?;
    }
    let mut parent = vec![None; list.len()];
    for (i, n) in list.iter().enumerate() {
        for c in n["children"].as_array().into_iter().flatten() {
            *parent.get_mut(c.as_u64().unwrap_or_default() as usize).context("bad child")? = Some(i);
        }
    }
    let slot = |i: usize| {
        let name = list[i]["name"].as_str().unwrap_or_default();
        JOINTS.iter().position(|j| *j == name.split('.').next().unwrap_or_default())
    };
    // Our bones do not all have the frame of the joint they carry.
    let shift = |slot: usize| match slot {
        CHEST => trs([-SPINE / 1000., 0., 0.], ONE),
        14 | 17 => trs([0.; 3], transpose(FOOT)),
        _ => trs([0.; 3], ONE),
    };
    let skin = &s.doc["skins"][0];
    let extra = match &skin["extras"] {
        Value::Null => Extras::default(),
        v => serde_json::from_value(v.clone()).context("bad notes on a fighter")?,
    };
    let wings = extra.wings.iter().flat_map(|w| w.nodes.iter().copied());
    let swings = extra.cloth.iter().map(|c| c.node).chain(extra.follow.iter().map(|f| f[0]));
    let swings: BTreeSet<usize> = swings.chain(wings).collect();
    let mut own: Vec<usize> = vec![]; // nodes with a bone of their own
    let depth = |mut i: usize| {
        let mut n = 0;
        while let Some(p) = parent[i] {
            (i, n) = (p, n + 1);
        }
        n
    };
    let mut order: Vec<usize> = swings.into_iter().filter(|&i| i < list.len() && slot(i).is_none()).collect();
    order.sort_by_key(|&i| (depth(i), i));
    own.extend(order);
    // The bone a node follows, and its place on that bone.
    let hold = |mut i: usize, own: &[usize]| -> (usize, [f32; 16]) {
        let mut at = trs([0.; 3], ONE);
        loop {
            if let Some(k) = own.iter().position(|&n| n == i) {
                return (21 + k, at);
            }
            if let Some(slot) = slot(i) {
                return (BONE[slot], mul(&shift(slot), &at));
            }
            at = mul(&locals[i], &at);
            match parent[i] {
                Some(p) => i = p,
                None => return (0, at),
            }
        }
    };
    let mut bones: Vec<skeleton::Bone> = PARENT
        .iter()
        .map(|&parent| skeleton::Bone { parent, t: [0.; 3], r: [0.; 3], size: [1.; 3], turn: None })
        .collect();
    bones[0].t = [0., 1000., 0.];
    bones[3].t = [SPINE, 0., 0.];
    for (i, _) in list.iter().enumerate() {
        let name = list[i]["name"].as_str().unwrap_or_default();
        let Some(k) = JOINTS.iter().position(|j| *j == name).filter(|&k| !matches!(k, ROOT | CHEST | PELVIS)) else {
            continue;
        };
        let Some(up) = parent[i] else { continue };
        let at = mul(&hold(up, &[]).1, &locals[i]);
        let t = [12, 13, 14].map(|c| at[c] * 1000.);
        // The head turns where its neck ends.
        bones[if k == HEAD { 5 } else { BONE[k] }].t = t;
    }
    for (k, &i) in own.iter().enumerate() {
        let Some(up) = parent[i] else { continue };
        let (bone, at) = hold(up, &own[..k]);
        let at = mul(&at, &locals[i]);
        bones.push(skeleton::Bone {
            parent: Some(bone),
            t: [12, 13, 14].map(|c| at[c] * 1000.),
            r: [0.; 3],
            size: [1.; 3],
            turn: Some(rotation(&at)),
        });
    }
    ensure!(bones.len() < 85, "a fighter with {} bones", bones.len());

    let mut loose = loosen(&extra, &own, &parent, |i| hold(i, &own))?;

    // Every joint of the mesh: its bone, and the way there from the mesh.
    let joints: Vec<usize> =
        skin["joints"].as_array().context("no skin")?.iter().map(|j| j.as_u64().unwrap_or_default() as usize).collect();
    let binds = s.floats(&skin["inverseBindMatrices"])?;
    let mut ways = Vec::with_capacity(joints.len());
    let mut inverse: Vec<Option<[f32; 16]>> = vec![None; bones.len()];
    for (&i, bind) in joints.iter().zip(binds.as_chunks::<16>().0) {
        let (bone, at) = hold(i, &own);
        let way = mul(&at, bind);
        let main = own.contains(&i) || slot(i).is_some_and(|k| list[i]["name"] == JOINTS[k]);
        if main {
            inverse[bone] = Some(way);
        }
        ways.push((bone, way));
    }
    let world = skeleton::world(&bones);
    let inverse: Vec<[f32; 16]> = inverse
        .into_iter()
        .zip(&world)
        .map(|(m, w)| {
            m.unwrap_or_else(|| {
                let mut w = *w;
                w[12..15].iter_mut().for_each(|v| *v /= 1000.);
                inv(&w)
            })
        })
        .collect();
    let back: Vec<[f32; 16]> = ways.iter().map(|(b, way)| mul(&inv(&inverse[*b]), way)).collect();

    let hidden: Vec<bool> = joints.iter().map(|&i| extra.moveset.iter().any(|b| b[0] == i)).collect();

    let mut out = Writer::default();
    let image = s.doc["textures"][0]["source"].as_u64().context("fighter without a picture")? as usize;
    let mut meshes = vec![];
    for p in s.doc["meshes"][0]["primitives"].as_array().context("empty fighter")? {
        let look = s.doc["materials"][p["material"].as_u64().unwrap_or_default() as usize]["name"].as_str();
        let mode = match look {
            Some("opaque") => "MASK",
            // It darkens what is behind it, which our surfaces cannot.
            Some("shade") => continue,
            _ => "BLEND",
        };
        let a = &p["attributes"];
        let (pos, normal) = (s.floats(&a["POSITION"])?, s.floats(&a["NORMAL"])?);
        let uv = s.floats(&a["TEXCOORD_0"])?;
        // How a point is lit: 2 is a reflection.
        if let (Some(_), Some(_)) = (a.get("TEXCOORD_1"), a.get("TEXCOORD_2")) {
            let (light, size) = (s.floats(&a["TEXCOORD_1"])?, s.floats(&a["TEXCOORD_2"])?);
            let points = uv.as_chunks::<2>().0.iter().zip(light.as_chunks::<2>().0).zip(size.as_chunks::<2>().0);
            for ((&[u, v], light), &[w, h]) in points {
                if light[1] == 2. && !loose.shine.contains(&[u, v, w, h]) {
                    loose.shine.push([u, v, w, h]);
                }
            }
        }
        let (weights, on) = (s.floats(&a["WEIGHTS_0"])?, s.indices(&a["JOINTS_0"])?);
        let (mut places, mut normals) = (Vec::with_capacity(pos.len()), Vec::with_capacity(pos.len()));
        let mut bone = Vec::with_capacity(on.len());
        let vertices = pos.as_chunks::<3>().0.iter().zip(normal.as_chunks::<3>().0);
        // A few of True Ogre's points are not numbers.
        let whole = pos.as_chunks::<3>().0.iter().zip(on.as_chunks::<4>().0);
        let whole: Vec<bool> =
            whole.map(|(v, j)| v.iter().all(|v| v.is_finite()) && hidden.get(j[0] as usize) != Some(&true)).collect();
        let mut triangles = s.indices(&p["indices"])?;
        triangles = triangles
            .as_chunks::<3>()
            .0
            .iter()
            .filter(|t| t.iter().all(|&i| whole.get(i as usize) == Some(&true)))
            .flatten()
            .copied()
            .collect();
        if triangles.is_empty() {
            continue;
        }
        for ((v, n), (w, j)) in vertices.zip(weights.as_chunks::<4>().0.iter().zip(on.as_chunks::<4>().0)) {
            let (mut at, mut face) = ([0.; 3], [0.; 3]);
            for (&w, &j) in w.iter().zip(j) {
                let (b, _) = ways.get(j as usize).context("joint outside the skin")?;
                bone.push(*b as u32);
                let m = &back[j as usize];
                for c in 0..3 {
                    at[c] += w * (m[c] * v[0] + m[4 + c] * v[1] + m[8 + c] * v[2] + m[12 + c]);
                    face[c] += w * (m[c] * n[0] + m[4 + c] * n[1] + m[8 + c] * n[2]);
                }
            }
            if !at.iter().all(|v| v.is_finite()) {
                at = [0.; 3];
            }
            places.extend(at.map(|v| v * 1000.));
            normals.extend(ok_tekken5_converter::math::unit(face));
        }
        let picture = out.image(&s, image)?;
        let mut look = json!({"name": look, "alphaMode": mode, "doubleSided": true, "pbrMetallicRoughness": {
            "baseColorTexture": {"index": picture}, "metallicFactor": 0.0}});
        if mode == "MASK" {
            look["alphaCutoff"] = json!(0.5);
        }
        out.materials.push(look);
        let attributes = json!({
            "POSITION": out.floats(&places, 3)?, "NORMAL": out.floats(&normals, 3)?,
            "TEXCOORD_0": out.floats(&uv, 2)?,
            "JOINTS_0": out.joints(&bone)?, "WEIGHTS_0": out.floats(&weights, 4)?,
        });
        let indices = out.indices(&triangles);
        let material = out.materials.len() - 1;
        meshes.push(out.mesh(json!({"attributes": attributes, "indices": indices, "material": material})));
    }
    let root = out.node(json!({"name": "root", "scale": [0.001, 0.001, 0.001]}));
    let mut nodes: Vec<usize> = vec![];
    for (i, b) in bones.iter().enumerate() {
        let node = json!({"name": format!("bone_{i:03}"), "translation": b.t, "rotation": quat(b.matrix())});
        nodes.push(out.child(b.parent.map_or(root, |p| nodes[p]), node));
    }
    let binds: Vec<f32> = inverse
        .iter()
        .flat_map(|m| {
            let mut m = *m;
            m[12..15].iter_mut().for_each(|v| *v *= 1000.);
            m
        })
        .collect();
    let binds = out.floats(&binds, 16)?;
    out.skins.push(json!({"joints": nodes, "inverseBindMatrices": binds}));
    for (k, mesh) in meshes.into_iter().enumerate() {
        out.node(json!({"name": format!("part_{k}"), "mesh": mesh, "skin": 0}));
    }
    Ok(Body { out, nodes, bones, loose })
}

// The rules of the loose nodes, on our bones and in millimetres. `own` are
// the nodes with such bones.
fn loosen(
    extra: &Extras,
    own: &[usize],
    parent: &[Option<usize>],
    hold: impl Fn(usize) -> (usize, [f32; 16]),
) -> Result<Loose> {
    let bone = |n: usize| own.iter().position(|&o| o == n).map(|k| 21 + k).context("loose node without a bone");
    let up = |n: usize| parent.get(n).copied().flatten().context("loose node without a parent");
    let mut out = Loose::default();
    let mut order: Vec<&Sway> = extra.cloth.iter().collect();
    order.sort_by_key(|c| own.iter().position(|&o| o == c.node));
    for c in order {
        out.strands.push(Strand {
            bone: bone(c.node)?,
            parent: hold(up(c.node)?).0,
            keep: c.keep,
            gravity: c.gravity,
            frames: c.frames.max(1.),
            length: c.length * 1000.,
            limits: c.limits,
            swapped: c.flags & 4 != 0,
            stretch: c.stretch,
            bodies: c.bodies.clone(),
        });
    }
    for b in &extra.bodies {
        let (bone, at) = hold(b.node);
        let mut place = mul(&at, &b.matrix);
        place[12..15].iter_mut().for_each(|v| *v *= 1000.);
        out.bodies.push(Push { kind: b.kind, bone, place, size: b.radii.map(|v| v * 1000.) });
    }
    if let Some(w) = &extra.wings {
        // Parents first.
        let mut order: Vec<usize> = (0..w.nodes.len()).collect();
        order.sort_by_key(|&k| own.iter().position(|&o| o == w.nodes[k]));
        let mut bones = vec![];
        let mut turns = vec![];
        for &k in &order {
            let (on, at) = hold(up(w.nodes[k])?);
            bones.push([bone(w.nodes[k])?, on]);
            turns.push(trs([0.; 3], rotation(&at)));
        }
        // A beat ends the part of the track that a fight shows.
        let frames = w.frames.iter().take(47).map(|f| {
            let one = order.iter().zip(&turns).map(|(&k, turn)| {
                let [x, y, z, w, a, b, c] = *f.get(k).context("short wing track")?;
                let [x, y, z, w] = quat(rotation(&mul(turn, &local([0.; 3], [x, y, z, w]))));
                Ok([x, y, z, w, a, b, c])
            });
            one.collect::<Result<Vec<_>>>()
        });
        let frames = frames.collect::<Result<_>>()?;
        out.wings = Some(Wings { bones, frames });
    }
    let turn = |n: usize| {
        let (bone, at) = hold(n);
        (bone, quat(rotation(&at)))
    };
    let mut wolf = extra.follow.clone();
    wolf.sort_by_key(|f| own.iter().position(|&o| o == f[0]));
    for [n, of] in wolf {
        let before = parent.get(of).copied().flatten().unwrap_or(of);
        let on = up(n).map_or(0, |p| hold(p).0);
        out.wolf.push(Shade { bone: bone(n)?, parent: on, of: turn(of), before: turn(before) });
    }
    if !out.wolf.is_empty() {
        out.aura = crate::flashes::WOLF.iter().map(|&n| bone(n)).collect::<Result<_>>()?;
    }
    Ok(out)
}

// Write one motion into the model as a clip.
fn record(body: &mut Body, slot: u16, frames: &[Frame], scale: f32) -> Result<()> {
    let mut places = Vec::with_capacity(frames.len());
    let mut turns: Vec<(usize, Vec<[f32; 4]>)> = vec![];
    for f in frames {
        let (place, turned) = motion::pose(f, scale);
        places.push(place);
        for (k, (bone, turn)) in turned.into_iter().enumerate() {
            if turns.len() == k {
                turns.push((body.nodes[bone], Vec::with_capacity(frames.len())));
            }
            turns[k].1.push(quat(turn));
        }
    }
    body.out.clip(&format!("a_{slot:04}"), body.nodes[0], &places, &turns)
}

// Every motion a book draws from the model's own clips.
fn drawn(b: &Book) -> BTreeSet<u16> {
    let mut all: BTreeSet<u16> = [b.stand, b.crouch, b.win, b.intro].into_iter().chain(b.walk).chain(b.dash).collect();
    all.extend(b.alternate.iter().flat_map(|s| [s.stand, s.walk[0].1, s.walk[1].1]));
    all.extend(b.strikes.values().map(|s| s.motion));
    all.extend(b.throws.iter().flat_map(|t| [t.grab, t.attacker]));
    all
}

/// The converter also writes arenas, menus and endings. Keep the fighters.
pub fn wanted(path: &str) -> Option<String> {
    let path = path.strip_prefix("assets/")?;
    let data = ["moves", "cancels", "hits", "reactions", "roster", "sound", "movesets/"];
    let data = path.strip_prefix("gamedata/").is_some_and(|p| data.iter().any(|d| p.starts_with(d)));
    let numbered = |dir: &str| path.strip_prefix(dir).and_then(|p| p.get(..3)?.parse::<u16>().ok());
    // Pictures 3 are the faces, the later ones the portraits.
    let picture = numbered("pictures/").is_some_and(|n| n == 3 || (143..=182).contains(&n))
        || path == "pictures/effects/effects.json"
        || path.starts_with("pictures/effects/character_");
    let voice = numbered("audio/sfx/").is_some_and(|n| all_models().any(|m| m == n + 1));
    let body = ["model_", "hands_", "face_"].iter().find_map(|k| numbered(&format!("characters/{k}")));
    let body = body.is_some_and(|n| all_models().any(|m| m == n));
    (data || picture || voice || body || path.starts_with("motions/motion_")).then(|| path.into())
}
fn all_models() -> impl Iterator<Item = u16> {
    GUESTS.iter().flat_map(|g| g.models.iter().copied()).chain([ALEX])
}

#[derive(Deserialize)]
struct Roster {
    front_end: Front,
}
#[derive(Deserialize)]
struct Front {
    select: Select,
    command_list: crate::lists::Lists,
}
#[derive(Deserialize)]
struct Select {
    faces: Vec<String>,
    portraits: Vec<String>,
}
#[derive(Deserialize)]
struct Sounds {
    voice_banks: Banks,
    voice_rows: Rows,
    groups: List<Group>,
}
#[derive(Deserialize)]
struct Banks {
    characters: Vec<VoiceBank>,
}
#[derive(Deserialize)]
struct VoiceBank {
    model_record: u16,
    bank: u16,
    voice_row: u16,
}
#[derive(Deserialize)]
struct Rows {
    rows: Vec<Voices>,
}
#[derive(Clone, Deserialize)]
pub struct Voices {
    pub row: u16,
    pub counts: Vec<u16>,
    pub codes: Vec<u16>,
    pub attack: Vec<u16>,
    pub hurt: Vec<Vec<u16>>,
}
#[derive(Deserialize)]
struct Group {
    first_id: u16,
    voice_row: Option<u16>,
}
impl Voices {
    // The voices of a move are of four kinds, 2 to 5.
    fn code(&self, entry: u16) -> Option<usize> {
        let kind = usize::from(entry >> 12).checked_sub(2)?;
        let before: u16 = self.counts.get(..kind)?.iter().sum();
        (entry & 0xfff < *self.counts.get(kind)?).then_some(usize::from(before + (entry & 0xfff)))
    }
}

// The voices of one model, and where its sounds are.
struct Speaker<'a> {
    row: &'a Voices,
    bank: u16,
    first: u16,
}
impl Sounds {
    fn voice(&self, model: u16) -> Result<Speaker<'_>> {
        let bank = self.voice_banks.characters.iter().find(|c| c.model_record == model);
        let bank = bank.context("fighter without a voice")?;
        let row = self.voice_rows.rows.iter().find(|r| r.row == bank.voice_row).context("no voices")?;
        let group = self.groups.entries.iter().find(|g| g.voice_row == Some(bank.voice_row));
        Ok(Speaker { row, bank: bank.bank, first: group.context("no voices")?.first_id })
    }
}
impl Speaker<'_> {
    fn sound(&self, from: &dyn Vfs, code: usize) -> Result<Vec<u8>> {
        let sample = self.row.codes.get(code).and_then(|c| c.checked_sub(self.first)).context("no such voice")?;
        from.read(&format!("audio/sfx/{:03}/{sample:03}.wav", self.bank))
    }
}

/// The voices of the guests have banks of their own behind those of the disc.
const BANK: usize = 60;
// Behind the most guests that a pak can have.
const ANGEL_BANK: usize = BANK + 9;
// Slot 1 is the cry of a hard hit. The others follow the disc's list.
const CRY: usize = 1;
const FIRST_VOICE: usize = 2;

fn wav(bytes: &[u8]) -> Result<Vec<u8>> {
    let at = |o: usize| Some(u32::from_le_bytes(*bytes.get(o..)?.first_chunk()?));
    ensure!(bytes.starts_with(b"RIFF") && at(20) == Some(0x1_0001), "not a mono sound");
    let rate = at(24).context("short sound")?;
    let mut p = 12;
    while bytes.get(p..p + 4).context("sound without samples")? != b"data" {
        p += 8 + (at(p + 4).context("short sound")? as usize).next_multiple_of(2);
    }
    let data = bytes.get(p + 8..).context("short sound")?;
    let samples = data.as_chunks::<2>().0.iter().map(|&b| i16::from_le_bytes(b)).collect();
    flac(&Pcm { rate, channels: 1, samples })
}

fn speak(book: &mut Book, tag: &Tag, f: &Fighter, voices: &Voices) {
    let slot = |entry| voices.code(entry).map(|k| Cue::Voice((FIRST_VOICE + k) as u8));
    for (n, (&id, s)) in book.strikes.iter_mut().enumerate() {
        let Some(m) = f.aliases.get(usize::from(id)).copied().flatten().and_then(|k| tag.moves.get(k)) else {
            continue;
        };
        let own = m.sounds.iter().flatten().find(|s| (2..=5).contains(&s.kind));
        // The disc draws lots for a shout at the start of a blow. Choose
        // by the move, for all players of a network match hear the same.
        let lot = (s.damage > 0 && n % 2 == 0).then(|| voices.attack.get(n / 2 % voices.attack.len().max(1)));
        let entry = own.map(|s| u16::from(s.kind) << 12 | s.index).or(lot.flatten().copied());
        if let Some(cue) = entry.and_then(slot) {
            s.cues.push((1, cue));
        }
        s.cues.sort_by_key(|c| c.0);
    }
}

// The pictures of what flies, as one sheet for each kind.
fn flight(to: &dyn Vfs, index: &mut Value, kind: u8, sheet: &Picture) -> Result<()> {
    let name = crate::book::FLIGHTS.get(usize::from(kind)).context("unknown effect")?;
    let file = format!("flights/{name}.png");
    to.write(&file, &sheet.write()?)?;
    index["guests"]["flights"].as_array_mut().context("no fighters of other discs")?.push(json!([kind, file]));
    Ok(())
}

/// How many fighters of other discs the pak has already.
fn joined(index: &Value) -> usize {
    index["guests"]["tags"].as_array().map_or(0, Vec::len)
}
fn join(index: &mut Value, tag: &str, face: String, name: Value, win: Value) {
    if index["guests"].is_null() {
        index["guests"] = json!({"tags": [], "faces": [], "names": [], "wins": [], "flights": []});
    }
    for (list, v) in [("tags", json!(tag)), ("faces", json!(face)), ("names", name), ("wins", win)] {
        if let Some(l) = index["guests"][list].as_array_mut() {
            l.push(v);
        }
    }
}

/// Gon and Dr. Bosconovitch, behind all others.
pub fn visitors(
    from: &dyn Vfs,
    to: &dyn Vfs,
    common: &Bank,
    like: &Book,
    index: &mut Value,
    flashes: &mut Flashes,
) -> Result<Vec<Book>> {
    let effects = Table::read(from)?;
    let frame = Picture::read(&to.read("t5/textures/0081_120.png")?)?;
    let sounds: Value = read(from, "gamedata/sound.json")?;
    let samples: Value = read(from, "audio/index.json")?;
    let mut books = vec![];
    for v in &crate::third::VISITORS {
        let bank = BANK + joined(index);
        let save = |kind: &str, p: &Picture| -> Result<String> {
            let file = format!("t3/{kind}_{}.png", v.character);
            to.write(&file, &p.write()?)?;
            Ok(file)
        };
        let art = Picture::read(&from.read(&format!("pictures/portraits/{:02}.png", v.character))?)?;
        let portrait = save("portrait", &plates::portrait(&art))?;
        let face = save("face", &plates::face(&frame, &art))?;
        let [name, win] = [("name", Font::Name), ("win", Font::Winner)].map(|(kind, font)| -> Result<Value> {
            let p = font.plate(to, v.plate)?;
            Ok(json!({"file": save(kind, &p)?, "width": p.w}))
        });
        join(index, v.tag, face, name?, win?);
        let voices = crate::third::voices(&sounds, v.character)?;
        let mut book: Option<Book> = None;
        for (n, &id) in v.models.iter().enumerate() {
            let (tag, aliases) = Tag::third(from, v.moveset)?;
            tag.learn(&from.read(&format!("characters/model_{id}.glb"))?)?;
            let mut body = model(from, &Model { model: id, motion_scale: 4096., hands: None, face: None })?;
            let book = match &mut book {
                Some(b) => b,
                None => {
                    let basics = if v.lies { DOCTOR } else { THIRD };
                    let f = Fighter {
                        basics,
                        tag: &tag,
                        body: v.character,
                        moveset: v.moveset,
                        aliases,
                        bones: &body.bones,
                        scale: 1.,
                    };
                    let mut b = f.book(common).with_context(|| format!("reading {}", v.name))?;
                    let say = |slot: usize, code: u16| -> Result<()> {
                        let bytes = from.read(&crate::third::sample(&samples, id, code)?)?;
                        to.write(&format!("t5/effects/{bank:02}_{slot:02}.flac"), &wav(&bytes)?)
                    };
                    for (k, &code) in voices.codes.iter().enumerate() {
                        say(FIRST_VOICE + k, code)?;
                    }
                    let cry = voices.hurt.last().and_then(|h| h.first()).and_then(|&e| voices.code(e));
                    say(CRY, voices.codes[cry.context("no cry")?])?;
                    speak(&mut b, &tag, &f, &voices);
                    walls(&mut b, like);
                    b.commands = crate::lists::commands(&crate::third::commands(from, id)?, 0, &b)
                        .with_context(|| format!("listing the commands of {}", v.name))?;
                    book.insert(b)
                }
            };
            let mut clips = vec![];
            for slot in drawn(book) {
                let frames = tag.motion(slot)?;
                clips.push(json!([format!("a_{slot:04}"), frames.len()]));
                record(&mut body, slot, &frames, 1.)?;
            }
            let file = format!("t3/characters/{id}.glb");
            to.write(&file, &body.out.finish()?)?;
            let list = index["fighters"].as_array_mut().context("no fighters")?;
            list.push(json!({
                "costume": list.len(), "name": format!("{} {}", v.name, n + 1), "file": file, "portrait": portrait,
                "stance": format!("a_{:04}", book.stand), "clips": clips, "loose": body.loose,
            }));
        }
        let file = format!("t3/flashes/{}_0.png", v.character);
        flashes.own.push([(0, vec![effects.layer(v.models[0], from, to, file)?])].into());
        books.extend(book);
    }
    // Pairs of ticks show one of these cells each.
    let sheet = Picture::read(&from.read("pictures/effects/atlas.png")?)?;
    for (kind, cells) in [(FIRE, 96..109), (GAS, 109..136), (MIST, 136..163)] {
        flight(to, index, kind, &sheet.cells(32, cells, 128)?)?;
    }
    Ok(books)
}

/// Convert the guests. Their books go behind the fighters of this game and
/// their costumes behind its own. LIKE lends the tumbles into a wall, which
/// Tekken Tag does not know.
pub fn add(
    from: &dyn Vfs,
    to: &dyn Vfs,
    common: &Bank,
    like: &Book,
    index: &mut Value,
    flashes: &mut Flashes,
) -> Result<Vec<Book>> {
    let effects = Table::read(from)?;
    let start = joined(index);
    let tag = Tag::open(from)?;
    let models: Models = read(from, "gamedata/movesets/index.json")?;
    let Front { select: front, command_list } = read::<Roster>(from, "gamedata/roster.json")?.front_end;
    let sounds: Sounds = read(from, "gamedata/sound.json")?;
    let find = |id: u16| models.models.iter().find(|m| m.model == id).with_context(|| format!("no fighter model {id}"));
    let art = |file: &String| Picture::read(&from.read(&format!("pictures/{file}"))?);
    let frame = Picture::read(&to.read("t5/textures/0081_120.png")?)?;
    let mut books = vec![];
    for (k, g) in GUESTS.iter().enumerate() {
        let picture = |list: &[String]| art(list.get(g.body).context("fighter without a picture")?);
        let save = |kind: &str, p: &Picture| -> Result<String> {
            let file = format!("ttt/{kind}_{k}.png");
            to.write(&file, &p.write()?)?;
            Ok(file)
        };
        let portrait = save("portrait", &plates::portrait(&picture(&front.portraits)?))?;
        let face = save("face", &plates::face(&frame, &picture(&front.faces)?))?;
        let [name, win] = [("name", Font::Name), ("win", Font::Winner)].map(|(kind, font)| -> Result<Value> {
            let p = font.plate(to, g.plate)?;
            Ok(json!({"file": save(kind, &p)?, "width": p.w}))
        });
        join(index, g.tag, face, name?, win?);
        let file = format!("gamedata/movesets/moveset_{:02}.json", g.moveset);
        let aliases = read::<Shortcuts>(from, &file)?.aliases;
        let mut book = None;
        for (n, &id) in g.models.iter().enumerate() {
            let m = find(id)?;
            let mut body = model(from, m)?;
            let scale = m.motion_scale / 4096.;
            // All costumes fight alike, as the first of them.
            let book = match &mut book {
                Some(b) => b,
                None => {
                    let aliases = aliases.clone();
                    let f = Fighter {
                        basics: TAG,
                        tag: &tag,
                        body: g.body,
                        moveset: g.moveset,
                        aliases,
                        bones: &body.bones,
                        scale,
                    };
                    let mut b = f.book(common).with_context(|| format!("reading {}", g.name))?;
                    let voice = sounds.voice(id)?;
                    let row = voice.row;
                    let say = |slot: usize, code: usize| -> Result<()> {
                        let bytes = voice.sound(from, code)?;
                        to.write(&format!("t5/effects/{:02}_{slot:02}.flac", BANK + start + k), &wav(&bytes)?)
                    };
                    for code in 0..row.codes.len() {
                        say(FIRST_VOICE + code, code)?;
                    }
                    let cry = row.hurt.last().and_then(|h| h.first()).and_then(|&e| row.code(e));
                    say(CRY, cry.context("no cry")?)?;
                    speak(&mut b, &tag, &f, row);
                    walls(&mut b, like);
                    // Unknown has no list on the disc. She has the moves of Jun.
                    let list = if g.moveset == GUESTS[0].moveset { GUESTS[0].body } else { g.body };
                    b.commands = crate::lists::commands(&command_list, list, &b)
                        .with_context(|| format!("listing the commands of {}", g.name))?;
                    book.insert(b)
                }
            };
            let mut clips = vec![];
            for slot in drawn(book) {
                let frames = tag.motion(slot)?;
                clips.push(json!([format!("a_{slot:04}"), frames.len()]));
                record(&mut body, slot, &frames, scale)?;
            }
            let file = format!("ttt/characters/{id}.glb");
            to.write(&file, &body.out.finish()?)?;
            let mut portrait = portrait.clone();
            if id == ANGEL {
                // Another number of cries than Devil has.
                let own = sounds.voice(ANGEL)?;
                let slots = sounds.voice(g.models[0])?;
                let mut slot = FIRST_VOICE;
                let mut before = 0;
                for (kind, &count) in slots.row.counts.iter().enumerate() {
                    let have = own.row.counts.get(kind).copied().filter(|&n| n > 0).context("no voice of Angel")?;
                    for n in 0..count {
                        let bytes = own.sound(from, usize::from(before + n % have))?;
                        to.write(&format!("t5/effects/{ANGEL_BANK:02}_{slot:02}.flac"), &wav(&bytes)?)?;
                        slot += 1;
                    }
                    before += have;
                }
                let cry = own.row.hurt.last().and_then(|h| h.first()).and_then(|&e| own.row.code(e));
                let bytes = own.sound(from, cry.context("no cry")?)?;
                to.write(&format!("t5/effects/{ANGEL_BANK:02}_{CRY:02}.flac"), &wav(&bytes)?)?;
                let bust = art(front.portraits.get(ANGEL_BODY).context("no portrait of Angel")?)?;
                portrait = save("portrait_angel", &plates::portrait(&bust))?;
                let [name, win] = [("name_angel", Font::Name), ("win_angel", Font::Winner)].map(|(kind, font)| {
                    let p = font.plate(to, "ANGEL")?;
                    anyhow::Ok(json!({"file": save(kind, &p)?, "width": p.w}))
                });
                index["guests"]["other"] = json!({"costume": index["fighters"].as_array().map_or(0, Vec::len),
                    "name": name?, "win": win?});
            }
            let list = index["fighters"].as_array_mut().context("no fighters")?;
            list.push(json!({
                "costume": list.len(), "name": format!("{} {}", g.name, n + 1), "file": file, "portrait": portrait,
                "stance": format!("a_{:04}", book.stand), "clips": clips, "loose": body.loose,
            }));
        }
        let file = |n: usize| format!("ttt/flashes/{k}_{n}.png");
        let aura = effects.aura(g.models[0], from, to, file)?;
        if !aura.is_empty() {
            flashes.aura = Some((u8::try_from(flashes.own.len())?, aura));
        }
        flashes.own.push([(0, vec![effects.layer(g.models[0], from, to, file(0))?])].into());
        books.extend(book);
    }
    // The cells for the eyes, for the beam and for its end.
    let sheet = |n: u8| Picture::read(&from.read(&format!("pictures/effects/character_{n}.png"))?);
    flight(to, index, BEAM, &sheet(31)?.cells(128, 38..69, 128)?)?;
    flight(to, index, BREATH, &sheet(22)?.cells(64, 41..71, 128)?)?;
    let extra = alex(from, to, find(ALEX)?, index).context("adding Alex")?;
    index["guests"]["alex"] = extra;
    // He has the moves of Roger Jr., and one effect for all of them.
    let layer = effects.layer(ALEX, from, to, "ttt/flashes/alex_0.png".into())?;
    let numbers = flashes.own.get(ROGER).into_iter().flat_map(|own| own.keys());
    flashes.alex = numbers.map(|&n| (n, vec![layer.clone()])).collect();
    Ok(books)
}

// Falls into a wall are motions that all fighters have.
fn walls(b: &mut Book, like: &Book) {
    let shared = |slot: u16| slot & 0x8000 != 0;
    b.tumble = like.tumble;
    b.splats = like
        .splats
        .iter()
        .filter(|(_, s)| shared(s.motion) && s.cling.is_none_or(|c| shared(c.motion)))
        .map(|(&k, &s)| (k, s))
        .collect();
    b.exits = like
        .exits
        .iter()
        .map(|(&k, v)| (k, v.iter().copied().filter(|e| b.splats.contains_key(&e.to)).collect()))
        .collect();
    for (&k, r) in like.reactions.iter().filter(|(k, _)| shared(**k)) {
        b.reactions.entry(k).or_insert_with(|| Receiver {
            body: r.body.clone(),
            heights: r.heights.clone(),
            lift: r.lift,
            frames: r.frames.clone(),
            travel: r.travel.clone(),
            flashes: r.flashes.clone(),
        });
    }
    let tumble = b.tumble;
    for s in b.strikes.values_mut() {
        let more = s.clean.iter_mut().map(|c| &mut c.hit);
        for r in [&mut s.hit, &mut s.counter, &mut s.crouch_hit, &mut s.crouch_counter].into_iter().chain(more) {
            if r.knockdown {
                r.wall = tumble;
            }
        }
    }
}

// Alex fights as Roger Jr. does, with the body of Tekken Tag and all the
// clips of the first costume.
fn alex(from: &dyn Vfs, to: &dyn Vfs, m: &Model, index: &Value) -> Result<Value> {
    let like = index["fighters"].as_array().into_iter().flatten().find(|c| c["name"] == "Roger Jr. 1");
    let like = like.context("no Roger Jr.")?;
    let bytes = to.read(like["file"].as_str().context("no model")?)?;
    let s = Source::open(&bytes)?;
    let mut body = model(from, m)?;
    let skin = s.doc["skins"][0]["joints"].as_array().context("no skin")?;
    let bone = |node: &Value| skin.iter().take(21).position(|j| j == node);
    let length = |t: V3| t.iter().map(|v| v * v).sum::<f32>().sqrt();
    let rest = |k: usize| -> V3 {
        let node = &s.doc["nodes"][skin.get(k).and_then(Value::as_u64).unwrap_or_default() as usize];
        [0, 1, 2].map(|c| node["translation"][c].as_f64().unwrap_or_default() as f32)
    };
    // The hips move with the length of the legs.
    let legs = length(body.bones[16].t) + length(body.bones[17].t);
    let ratio = legs / (length(rest(16)) + length(rest(17))).max(1.);
    ensure!((0.5..2.).contains(&ratio), "Alex has strange legs: {ratio}");
    for clip in s.list("animations") {
        let name = clip["name"].as_str().context("unnamed clip")?;
        let mut tracks: Vec<(usize, bool, Vec<f32>, Vec<f32>)> = vec![];
        for c in clip["channels"].as_array().into_iter().flatten() {
            let Some(b) = bone(&c["target"]["node"]) else { continue };
            let turn = c["target"]["path"] == "rotation";
            if !turn && (b != 0 || c["target"]["path"] != "translation") {
                continue;
            }
            let sampler = &clip["samplers"][c["sampler"].as_u64().unwrap_or_default() as usize];
            tracks.push((b, turn, s.floats(&sampler["input"])?, s.floats(&sampler["output"])?));
        }
        let end = tracks.iter().filter_map(|t| t.2.last()).copied().fold(0., f32::max);
        let count = (end * 60.).round() as usize + 1;
        let mut places = vec![body.bones[0].t; count];
        let mut turns = vec![];
        for (b, turn, times, keys) in &tracks {
            let width = if *turn { 4 } else { 3 };
            ensure!(!times.is_empty() && keys.len() == times.len() * width, "bad clip {name}");
            let at = |f: usize| -> [f32; 4] {
                let t = f as f32 / 60.;
                let i = times.partition_point(|&k| k <= t).clamp(1, times.len().max(2) - 1).min(times.len() - 1);
                let j = i.saturating_sub(1);
                let part = if i == j { 0. } else { ((t - times[j]) / (times[i] - times[j])).clamp(0., 1.) };
                let (a, z) = (&keys[j * width..][..width], &keys[i * width..][..width]);
                let back = *turn && a.iter().zip(z).map(|(a, z)| a * z).sum::<f32>() < 0.;
                let mut out = [0.; 4];
                for (o, (a, z)) in out.iter_mut().zip(a.iter().zip(z)) {
                    *o = a + (if back { -z } else { *z } - a) * part;
                }
                out
            };
            if *turn {
                let unit = |q: [f32; 4]| {
                    let long = q.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
                    q.map(|v| v / long)
                };
                turns.push((body.nodes[*b], (0..count).map(|f| unit(at(f))).collect()));
            } else {
                places = (0..count).map(&at).map(|[x, y, z, _]| [x, y, z].map(|v| v * ratio)).collect();
            }
        }
        body.out.clip(name, body.nodes[0], &places, &turns)?;
    }
    let file = format!("ttt/characters/{ALEX}.glb");
    to.write(&file, &body.out.finish()?)?;
    Ok(json!({"costume": 1000, "name": "Alex", "file": file, "portrait": like["portrait"], "stance": like["stance"],
        "clips": like["clips"], "loose": body.loose}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn doctor_and_gon_read_like_the_guests() -> Result<()> {
        let Some(path) = std::env::var_os("OK_T3") else { return Ok(()) };
        let files = ok_converter_common::io::StdFs(path.into());
        // The moveset, and the shortcuts of standing and crouching.
        for (name, body, moveset, basics) in [("Gon", 17, 19, THIRD), ("Dr. Bosconovitch", 19, 18, DOCTOR)] {
            let Basics { stand, crouch, .. } = basics;
            let (tag, aliases) = Tag::third(&files, moveset)?;
            let known = aliases.iter().flatten().count();
            let f = Fighter { basics, tag: &tag, body, moveset, aliases, bones: &[], scale: 1. };
            for (id, posture) in [(stand, 0x1952), (crouch, 0x3129)] {
                assert_eq!(f.named(id)?.posture.raw & 0xffff, posture, "{name} {id}");
            }
            let blows = (0..f.aliases.len() as u16).filter(|&a| f.get(a).is_some_and(|m| f.strikes(m))).count();
            let from = f.cancels(f.named(stand)?)?.len();
            eprintln!("{name}: {known} shortcuts, {blows} blows, {from} ways out of the stance");
            assert!(blows > 50 && from > 20);
            let model = if moveset == 19 { 239 } else { 247 };
            tag.learn(&files.read(&format!("characters/model_{model}.glb"))?)?;
            if moveset == 18 {
                assert_eq!(tag.motion(0)?.len(), 65, "{name} moves as in the demo");
            }
            for id in [stand, crouch] {
                let m = f.named(id)?;
                let frames = tag.motion(m.motion)?;
                let height = motion::pose(&frames[0], 1.).0[1];
                eprintln!("  {id}: motion {}, {} frames of {}, hips at {height:.0}", m.motion, frames.len(), m.frames);
                assert!(frames.len() >= usize::from(m.frames) && height > 100.);
            }
            let missing =
                (0..f.aliases.len() as u16).filter_map(|a| f.get(a)).filter(|m| tag.motion(m.motion).is_err());
            assert_eq!(missing.count(), 0, "{name} lacks motions");
            let id = model;
            let m = Model { model: id, motion_scale: 4096., hands: None, face: None };
            let shape = super::model(&files, &m).with_context(|| format!("body of {name}"))?;
            let legs = [16, 17].map(|b| shape.bones[b].t.iter().map(|v| v * v).sum::<f32>().sqrt());
            eprintln!("  {} bones, legs {legs:.0?}", shape.bones.len());
            assert!(legs.iter().all(|l| *l > 100.));
            let Some((_, bytes)) = disc() else { continue };
            let common = Bank::parse(&bytes)?;
            let f = Fighter { bones: &shape.bones, ..f };
            let b = f.book(&common).with_context(|| format!("book of {name}"))?;
            assert!(b.states.len() > 30 && b.strikes.len() > 90, "{name} lacks moves");
            eprintln!(
                "  {} openers, {} states, {} strikes, {} techniques, {} throws, {} reactions",
                b.openers.len(),
                b.states.len(),
                b.strikes.len(),
                b.techniques.len(),
                b.throws.len(),
                b.reactions.len()
            );
            for a in 0..f.aliases.len() as u16 {
                if let Some(m) = f.get(a) {
                    f.cancels(m).with_context(|| format!("{name} {a}"))?;
                }
            }
            let list = crate::lists::commands(&crate::third::commands(&files, model)?, 0, &b)?;
            assert_eq!(list.len(), 20, "{name}");
            for c in &list {
                eprintln!("  {:<28} {:<24} {}", c.name, crate::moves::notation(c), crate::moves::status(&b, c));
            }
            for (id, s) in b.strikes.iter().filter(|s| s.1.flight != 0) {
                eprintln!("  flight {} in {id}: {}..{} of {}", s.flight, s.first, s.last, s.end);
            }
            assert!(b.strikes.values().any(|s| s.flight != 0), "{name} breathes nothing");
            if let Some(s) = &b.alternate {
                eprintln!("  floor {} walk {:?}, {} moves end there", s.state, s.walk, s.after.len());
                assert!(s.lies && s.after.len() > 20);
            }
            assert_eq!(b.alternate.is_some(), basics.floor.is_some());
        }
        Ok(())
    }
    #[test]
    fn a_turn_survives_its_track() {
        for (x, y, z) in [(0.3, -1.1, 2.), (0., 0., 0.), (3.1, 0.2, -0.4), (0., 1.57, 0.)] {
            let r = axes(x, y, z);
            let mut f: Frame = [[0.; 3]; motion::TRACKS];
            f[9] = track(r);
            let back = motion::pose(&f, 1.).1.into_iter().find(|b| b.0 == 7).map_or(FOOT, |b| b.1);
            assert!(back.as_flattened().iter().zip(r.as_flattened()).all(|(a, b)| (a - b).abs() < 1e-3), "{back:?}");
            let h = half(r);
            let whole = mul3(h, h);
            assert!(whole.as_flattened().iter().zip(r.as_flattened()).all(|(a, b)| (a - b).abs() < 1e-3), "{whole:?}");
        }
    }

    // OK_TTT is the assets folder of the converted disc, OK_T5_COMBAT a combat.t5.
    fn disc() -> Option<(ok_converter_common::io::StdFs, Vec<u8>)> {
        let combat = std::fs::read(std::env::var("OK_T5_COMBAT").ok()?).ok()?;
        // An old one must not skip the tests.
        let combat: crate::book::Combat = postcard::from_bytes(&combat).expect("OK_T5_COMBAT of another format");
        Some((ok_converter_common::io::StdFs(std::env::var("OK_TTT").ok()?.into()), combat.common))
    }

    #[test]
    fn both_games_share_a_flinch() -> Result<()> {
        let Some((files, common)) = disc() else { return Ok(()) };
        let bank = Bank::parse(&common)?;
        let five = bank.decode(bank.offsets[0x292])?;
        let tag: Vec<Frame> = clip(&files.read("motions/motion_4995.glb")?)?.iter().map(frame).collect();
        assert_eq!(five.len(), tag.len());
        for (a, b) in five.iter().zip(&tag) {
            let ((p, a), (q, b)) = (motion::pose(a, 1.), motion::pose(b, 1.));
            assert!(p.iter().zip(q).all(|(a, b)| (a - b).abs() < 4.), "{p:?} {q:?}");
            for ((i, a), (j, b)) in a.iter().zip(&b).filter(|(a, _)| !matches!(a.0, 5 | 6)) {
                let near = a.as_flattened().iter().zip(b.as_flattened()).all(|(a, b)| (a - b).abs() < 0.1);
                assert!(i == j && near, "bone {i}: {a:?} {b:?}");
            }
        }
        Ok(())
    }

    /// OK_TTT and OK_T3 are folders with the converted discs.
    #[test]
    fn every_guest_of_both_discs_has_an_effect() -> Result<()> {
        let out = ok_converter_common::io::StdFs(std::env::temp_dir().join("flashes"));
        let own = GUESTS.iter().map(|g| g.models[0]).chain([ALEX]);
        let discs: [(&str, Vec<u16>); 2] =
            [("OK_TTT", own.collect()), ("OK_T3", crate::third::VISITORS.iter().map(|v| v.models[0]).collect())];
        for (name, models) in discs {
            let Some(path) = std::env::var_os(name) else { continue };
            let from = ok_converter_common::io::StdFs(path.into());
            let table = Table::read(&from)?;
            for id in models {
                let l = table.layer(id, &from, &out, format!("{id}_0.png"))?;
                let sheet = Picture::read(&out.read(&l.file)?)?;
                eprintln!("{id}: {} pictures of {}, {} particles, {} ticks", l.frames, sheet.w / 8, l.count, l.life);
                assert!(l.added && l.count > 0 && (20..70).contains(&l.life));
                assert!(l.path.iter().flatten().all(|p| (0..l.frames as i16).contains(&p[5])));
                let shown = |p: &&[i16; 6]| p[3] > 100 && p[4] > 200;
                assert!(l.path.iter().filter(|t| t.iter().any(|p| shown(&p))).count() > 12, "{id} hardly shows");
                let aura = table.aura(id, &from, &out, |n| format!("{id}_{n}.png"));
                assert_eq!(aura.map_or(0, |a| a.len()), if id == 693 { 4 } else { 0 });
            }
        }
        Ok(())
    }
    #[test]
    fn guests_of_the_disc() -> Result<()> {
        let Some((files, common)) = disc() else { return Ok(()) };
        let bank = Bank::parse(&common)?;
        let tag = Tag::open(&files)?;
        let index: Models = read(&files, "gamedata/movesets/index.json")?;
        for g in &GUESTS {
            let m = index.models.iter().find(|m| m.model == g.models[0]).context("no model")?;
            let body = model(&files, m)?;
            let scale = m.motion_scale / 4096.;
            let aliases =
                read::<Shortcuts>(&files, &format!("gamedata/movesets/moveset_{:02}.json", g.moveset))?.aliases;
            let f = Fighter {
                basics: TAG,
                tag: &tag,
                body: g.body,
                moveset: g.moveset,
                aliases,
                bones: &body.bones,
                scale,
            };
            let b = f.book(&bank).with_context(|| g.name)?;
            for t in &b.techniques {
                let i = &t.input;
                println!("  technique {:?} buttons {:04b} dir {} to {}", t.prefix, i.buttons, i.directions, i.to);
            }
            let reach = |s: &Strike| s.contacts.iter().map(|c| c[2]).max().unwrap_or(0);
            println!(
                "{}: bones {} openers {} states {} strikes {} ({} hit) techniques {} throws {} {:?} reactions {} clips {}",
                g.name,
                body.bones.len(),
                b.openers.len(),
                b.states.len(),
                b.strikes.len(),
                b.strikes.values().filter(|s| s.first > 0).count(),
                b.techniques.len(),
                b.throws.len(),
                b.positional,
                b.reactions.len(),
                drawn(&b).len()
            );
            for t in &b.throws {
                println!(
                    "  throw {:?} {} esc {} range {} hits {:?} {} frames",
                    t.command.prefix,
                    t.command.input.buttons,
                    t.escape,
                    t.range,
                    t.hits,
                    t.path.len()
                );
            }
            let [head, .., foot] = b.standing_body[0];
            println!("  stand {:?}", b.standing_body[0]);
            let short: Vec<_> = b
                .strikes
                .iter()
                .filter(|(_, s)| s.first > 0 && reach(s) < 350)
                .map(|(k, s)| (*k, reach(s), s.limbs))
                .collect();
            println!("  short {short:?}");
            assert!((1100..2000).contains(&head[1]) && (0..250).contains(&foot[1]), "{head:?} {foot:?}");
            for s in b.strikes.values() {
                assert!(s.first == 0 || s.end > s.last && s.damage > 0 && s.hit.motion != 0 && s.guard.motion != 0);
                let landings = s.landings.iter().map(|l| &l.input);
                for l in s.links.iter().chain(&s.automatic).chain(&s.charge).chain(landings) {
                    assert!(b.strikes.contains_key(&l.to));
                }
            }
        }
        Ok(())
    }

    /// OK_GUESTS is a folder with the manifest, the combat data, the menu
    /// textures and Roger Jr. of a finished pak. The guests are added to it.
    #[test]
    fn guests_join_a_pak() -> Result<()> {
        let (Some((from, common)), Some(to)) = (disc(), std::env::var_os("OK_GUESTS")) else { return Ok(()) };
        let to = ok_converter_common::io::StdFs(to.into());
        let mut combat: crate::book::Combat = postcard::from_bytes(&to.read("t5/combat.t5")?)?;
        let mut index: Value = serde_json::from_slice(&to.read("manifest.json")?)?;
        combat.fighters.truncate(33);
        let mut flashes = std::mem::take(&mut combat.flashes);
        flashes.own.truncate(33);
        index["fighters"].as_array_mut().context("no fighters")?.truncate(80);
        index["guests"] = Value::Null;
        let mut books = add(&from, &to, &Bank::parse(&common)?, &combat.fighters[0], &mut index, &mut flashes)?;
        assert_eq!(books.len(), GUESTS.len());
        for (g, b) in GUESTS.iter().zip(&books) {
            let lost = |c: &&crate::book::Command| crate::moves::status(b, c) == "Partial input support";
            let lost: Vec<_> =
                b.commands.iter().filter(lost).map(|c| format!("{} {}", c.name, crate::moves::notation(c))).collect();
            eprintln!("{}: {} commands, unmapped {lost:#?}", g.name, b.commands.len());
        }
        let costumes: usize = GUESTS.iter().map(|g| g.models.len()).sum();
        assert_eq!(index["fighters"].as_array().map(Vec::len), Some(80 + costumes));
        if let Some(third) = std::env::var_os("OK_T3") {
            let third = ok_converter_common::io::StdFs(third.into());
            books.extend(visitors(&third, &to, &Bank::parse(&common)?, &combat.fighters[0], &mut index, &mut flashes)?);
            assert_eq!(index["fighters"].as_array().map(Vec::len), Some(84 + costumes));
            assert_eq!(joined(&index), books.len());
        }
        assert_eq!(flashes.own.len(), 33 + books.len());
        assert_eq!(flashes.alex.is_empty(), flashes.own[ROGER].is_empty());
        combat.flashes = flashes;
        combat.fighters.extend(books);
        to.write("t5/combat.t5", &postcard::to_allocvec(&combat)?)?;
        to.write("manifest.json", &serde_json::to_vec(&index)?)
    }
}
