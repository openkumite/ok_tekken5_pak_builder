//! Combat data shared between the disc reader and the game. Distances are in
//! millimetres and the move IDs are local to a fighter. Bit 15 selects the
//! common motion bank. Other IDs are canonical slots of the fighter's GLB.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const VERSION: u32 = 2;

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
    pub distance: u16,
    pub pads: Vec<(u16, u8)>,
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

#[derive(Clone, Copy, Default, Serialize, Deserialize)]
pub struct Reaction {
    pub motion: u16,
    pub frames: u16,
    pub push: [i16; 8],
    // Additional travel in millimetres per frame, with its duration.
    pub slide: (u16, i16),
    pub knockdown: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Sequence {
    pub prefix: Vec<u16>,
    pub ticks: u16,
    pub input: Link,
}

#[derive(Serialize, Deserialize)]
pub struct Throw {
    pub command: Sequence,
    pub escape: u16,
    pub grab: u16,
    pub first: u16,
    pub last: u16,
    pub attacker: u16,
    pub victim: Vec<ok_tekken5_converter::motion::Frame>,
    pub path: Vec<[[i16; 2]; 2]>,
    pub hits: Vec<(u16, u8)>,
}

#[derive(Serialize, Deserialize)]
pub struct State {
    pub attacks: Vec<Link>,
    pub next: Vec<Link>,
    pub end: u16,
    pub rest: u16,
}
