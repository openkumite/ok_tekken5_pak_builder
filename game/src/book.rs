//! Combat data shared between the disc reader and the game. Distances are in
//! millimetres and the move IDs are local to a fighter. Bit 15 selects the
//! common motion bank. Other IDs are canonical slots of the fighter's GLB.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

// Confirmed receiving voice in the USA fighter banks.
pub const KAZUYA: usize = 16;
pub const KAZUYA_HURT: usize = 8;
pub const VERSION: u32 = 5;

#[derive(Default, Serialize, Deserialize)]
pub struct Combat {
    pub fighters: Vec<Book>,
    pub arenas: Vec<Vec<Wall>>,
    pub common: Vec<u8>,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Wall {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub normal: [f32; 2],
}

#[derive(Default, Serialize, Deserialize)]
pub struct Book {
    pub skeleton: Vec<u8>,
    pub helpers: [f32; 5],
    pub stand: u16,
    pub crouch: u16,
    pub walk: [u16; 2],
    pub dash: [u16; 2],
    pub win: u16,
    pub intro: u16,
    pub base: u16,
    pub states: BTreeMap<u16, State>,
    pub openers: Vec<Link>,
    pub strikes: BTreeMap<u16, Strike>,
    pub techniques: Vec<Sequence>,
    // Victim clips stored in the attacking fighter's motion bank.
    pub reactions: BTreeMap<u16, Receiver>,
    pub throws: Vec<Throw>,
    // Shared rear, left and right catches for a standard grab.
    pub positional: [Option<usize>; 3],
    pub commands: Vec<Command>,
}

#[derive(Serialize, Deserialize)]
pub struct Receiver {
    pub frames: Vec<ok_tekken5_converter::motion::Frame>,
    pub travel: Vec<[i16; 2]>,
}

#[derive(Serialize, Deserialize)]
pub struct Command {
    pub name: String,
    // The US command sheet uses private-use characters for pad glyphs.
    pub notation: String,
    pub prerequisites: Vec<u16>,
    pub drill: u16,
    pub recordings: Vec<Recording>,
}

#[derive(Serialize, Deserialize)]
pub struct Recording {
    pub setup: u16,
    pub timing: u16,
    pub distance: u16,
    pub pads: Vec<(u16, u8)>,
    // For each pad run, how many new command icons should light up.
    pub cues: Vec<u8>,
}

impl Command {
    pub fn demo(&self) -> &Recording {
        &self.recordings[0]
    }
    pub fn defensive(&self) -> Option<&Recording> {
        match self.drill {
            1 | 3 => self.recordings.first(),
            2 | 4 => self.recordings.get(1),
            _ => None,
        }
    }
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Link {
    pub buttons: u16,
    pub directions: u16,
    pub first: u16,
    pub last: u16,
    pub switch: u16,
    pub to: u16,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Strike {
    pub clean: Option<CleanHit>,
    pub charge: Option<Link>,
    pub extended_string: bool,
    pub limbs: [u8; 4],
    pub parries: Vec<Parry>,
    pub motion: u16,
    pub first: u16,
    pub last: u16,
    pub end: u16,
    pub level: u8,
    pub damage: u8,
    pub links: Vec<Link>,
    pub automatic: Option<Link>,
    pub travel: Vec<[i16; 2]>,
    pub contacts: Vec<[i16; 3]>,
    pub hit: Reaction,
    pub guard: Reaction,
    pub counter: Reaction,
}

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct CleanHit {
    pub distance: u16,
    pub damage: u8,
    pub hit: Reaction,
}
#[derive(Serialize, Deserialize)]
pub struct Parry {
    pub first: u16,
    pub last: u16,
    pub level: u8,
    pub limb: u8,
    pub to: u16,
}
#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Reaction {
    pub motion: u16,
    pub frames: u16,
    pub push: [i16; 8],
    // Additional travel in millimetres per frame, with its duration.
    pub slide: (u16, i16),
    pub knockdown: bool,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Sequence {
    pub states: Vec<u16>,
    pub prefix: Vec<u16>,
    pub ticks: u16,
    pub input: Link,
}

#[derive(Serialize, Deserialize)]
pub struct Throw {
    pub command: Sequence,
    pub escape: u16,
    pub grab: u16,
    pub range: u16,
    pub end: u16,
    pub travel: Vec<[i16; 2]>,
    pub first: u16,
    pub last: u16,
    pub attacker: u16,
    pub victim: Vec<ok_tekken5_converter::motion::Frame>,
    pub path: Vec<[[i16; 2]; 2]>,
    pub hits: Vec<(u16, u8)>,
}

#[derive(Serialize, Deserialize)]
pub struct StepMotion {
    pub slot: u16,
    pub travel: Vec<i16>,
}

#[derive(Serialize, Deserialize)]
pub struct DirectionChange {
    pub directions: u16,
    pub first: u16,
    pub last: u16,
    pub to: u16,
    pub within: Option<u16>,
}

#[derive(Serialize, Deserialize)]
pub struct State {
    pub step: Option<StepMotion>,
    pub attacks: Vec<Link>,
    pub next: Vec<DirectionChange>,
    pub end: u16,
    pub rest: u16,
}
