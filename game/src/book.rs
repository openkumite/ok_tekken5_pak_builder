//! Combat data shared between the disc reader and the game. Distances are in
//! millimetres and the move IDs are local to a fighter. Bit 15 selects the
//! common motion bank. Other IDs are canonical slots of the fighter's GLB.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const VERSION: u32 = 11;

// Fighter samples and shared effects use separate banks on the disc.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cue {
    Voice(u8),
    Effect(u8),
}
// The longest USA pushback record spans 19 ticks.
pub const IMPULSE_TICKS: usize = 19;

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
    pub standing_body: Vec<Body>,
    pub alternate: Option<Stance>,
    pub crouching_body: Vec<Body>,
    pub rise: Vec<[i16; 2]>,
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
    // Root travel for shared and fighter-specific reactions. Only the
    // latter need to store a separate copy of their animation frames.
    pub reactions: BTreeMap<u16, Receiver>,
    pub throws: Vec<Throw>,
    // Shared rear, left and right catches for a standard grab.
    pub positional: [Option<usize>; 3],
    pub commands: Vec<Command>,
}

// A second standing state has its own command graph and idle pose.
// The sorted move IDs are the clips whose terminal cancel selects it.
#[derive(Serialize, Deserialize)]
pub struct Stance {
    pub state: u16,
    pub stand: u16,
    pub body: Vec<Body>,
    pub walk: [(u16, u16); 2],
    pub after: Vec<u16>,
}

#[derive(Serialize, Deserialize)]
pub struct Receiver {
    // Initial poses can still overlap the striking limb.
    pub body: Vec<Body>,
    pub heights: Vec<i16>,
    // Last airborne tick of a lifted reaction, before the landing bounce.
    pub lift: Option<u16>,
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

// Direction-only stance changes. Some keep the current animation
// clock while replacing the input table used by the next tick.
#[derive(Serialize, Deserialize)]
pub struct StanceStep {
    pub input: Link,
    pub carry: bool,
    pub beyond: u16,
}

// Neck, elbows, pelvis, knees and ankles in the fighter's local basis.
// Horizontal coordinates are relative to the pelvis and Y is above the floor.
pub type Body = [[i16; 3]; 8];

#[derive(Default, Serialize, Deserialize)]
pub struct Strike {
    pub cues: Vec<(u16, Cue)>,
    pub contact_sound: Option<u8>,
    // Only rate-adjusted animations need an explicit tick-to-pose table.
    pub poses: Vec<u16>,
    // Local hip offset, separate from the moving origin of a string.
    pub lean: Vec<[i16; 2]>,
    pub disabled: u8,
    pub body: Vec<Body>,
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
    // A receiving or guarded hit can change the landing without
    // starting the approach a second time.
    pub on_contact: Option<Link>,
    pub steps: Vec<StanceStep>,
    pub travel: Vec<[i16; 2]>,
    pub contacts: Vec<[i16; 3]>,
    pub hit: Reaction,
    pub guard: Reaction,
    pub counter: Reaction,
    pub crouch_hit: Reaction,
    pub crouch_counter: Reaction,
    pub crouch_guard: Reaction,
    pub grounded: [Reaction; 2],
    pub airborne: Option<Reaction>,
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
    // Signed deflection from the line between the hips. One turn is 65536.
    pub angle: i16,
    pub push: [i16; IMPULSE_TICKS],
    // Additional travel in millimetres per frame, with its duration.
    pub slide: (u16, i16),
    pub knockdown: bool,
    pub prone: bool,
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
    pub camera: Option<u16>,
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

// Per-costume indexed textures. Each row of 256 colors is one alternate
// CLUT. Keep the original image in the GLB for the default selection.
#[derive(Serialize, Deserialize)]
pub struct Swatch {
    pub texture: u32,
    pub group: u8,
    pub default: u8,
    pub width: u16,
    pub height: u16,
    pub indices: Vec<u8>,
    pub colors: Vec<[u8; 4]>,
}
