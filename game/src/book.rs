//! Combat data shared between the disc reader and the game. Distances are in
//! millimetres and the move IDs are local to a fighter. Bit 15 selects the
//! common motion bank. Other IDs are canonical slots of the fighter's GLB.
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

pub const VERSION: u32 = 17;

// Fighter samples and shared effects use separate banks on the disc.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Cue {
    Voice(u8),
    Effect(u8),
}
// An effect that a move shows at a joint of a fighter.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flash {
    pub at: u16,
    // A joint of the file's skeleton.
    pub joint: u8,
    pub show: Show,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Show {
    // One of the fighter's own effects. Number 0 is that of the strong hits.
    Own(u8),
    // The same of the opponent, on this fighter's body.
    Theirs(u8),
    // One that all share, a key of `Flashes::shared`.
    Shared(u8),
    // A blow to the floor, which can crack: its strength, up to 60.
    Floor(u8),
    // The same for the next time the body lands. Without it that is 40.
    Landing(u8),
}

/// The pictures and the behaviour of the effects.
#[derive(Default, Serialize, Deserialize)]
pub struct Flashes {
    // By fighter: the layers of each of the effects its moves use.
    pub own: Vec<BTreeMap<u8, Vec<Layer>>>,
    pub shared: BTreeMap<u8, Layer>,
    // Alex is a costume with effects of his own.
    pub alex: BTreeMap<u8, Vec<Layer>>,
    // What always burns around the wolf of one fighter.
    pub aura: Option<(u8, Vec<Halo>)>,
}
/// The joint of an effect on the floor.
pub const GROUND: u8 = 0xff;

/// A light that stays at the mean of some points of the wolf: which of its
/// bones, and how many millimetres along that.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Halo {
    pub layer: Layer,
    pub points: Vec<(u8, i16)>,
    // Ticks for each picture.
    pub every: u8,
    pub random: bool,
}

/// One set of particles of an effect: a record of the disc, in its units.
#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Layer {
    // How the particles move and which picture they show at what age.
    pub kind: u8,
    pub file: String,
    // The pictures lie in rows on the sheet of the file.
    pub grid: [u8; 2],
    pub frames: u16,
    // Whether its light is added to what is behind it. Its sheet has half
    // of the alpha then.
    pub added: bool,
    pub color: [u8; 3],
    // How far the particles spread along each axis, in hundredths.
    pub spread: [i16; 3],
    // At birth and at the end of the life. 128 is the picture as it is.
    pub alpha: [u16; 2],
    pub size: [u16; 2],
    // Sizes are divided by it.
    pub lens: u16,
    pub depth: i16,
    pub count: u16,
    pub life: u16,
    // It faces the lens, and does not follow the blow.
    pub faces: bool,
    pub round: bool,
    pub room: [u8; 3],
    pub weight: i8,
    pub speed: i16,
    pub scatter: u8,
    pub aim: [i8; 2],
    pub fan: u8,
    pub longer: u8,
    pub uneven: u8,
    // The angle at birth, what chance adds, and the same of the spin.
    pub turn: [i16; 4],
    // Recorded paths: for each tick and particle the place in millimetres,
    // the size in percent, the alpha in thousandths and the picture.
    pub path: Vec<Vec<[i16; 6]>>,
}
// The longest USA pushback record spans 19 ticks.
pub const IMPULSE_TICKS: usize = 19;

#[derive(Default, Serialize, Deserialize)]
pub struct Combat {
    pub fighters: Vec<Book>,
    pub arenas: Vec<Vec<Wall>>,
    // Real walls near the edge of the ring, as two ends on X and Z. Only
    // these answer a hit. An empty list means every edge is a wall.
    pub solid: Vec<Vec<[f32; 4]>>,
    // Breakable scenery, listed per arena in the same order.
    pub props: Vec<Vec<Prop>>,
    pub common: Vec<u8>,
    pub flashes: Flashes,
}

// One breakable object by the wall. The scene holds both states at the
// same place, so the IDs name the parts to draw before and after impact.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Prop {
    // Footprint in metres: nearest and farthest corner on X and Z.
    pub min: [f32; 2],
    pub max: [f32; 2],
    pub height: f32,
    pub intact: Vec<u16>,
    pub broken: Vec<u16>,
    // Fragments that fly off. They can also be a part of the intact object.
    pub pieces: Vec<u16>,
    // The first hit only cracks it: parts that go then, parts to show until
    // the second hit, and fragments of the first.
    pub tough: bool,
    pub fresh: Vec<u16>,
    pub cracked: Vec<u16>,
    pub chips: Vec<u16>,
}

// The soldiers of Tekken Force from the Tekken 4 disc. Their books join the
// list of fighters behind the last one of Tekken 5.
#[derive(Default, Serialize, Deserialize)]
pub struct Force {
    pub soldiers: Vec<Book>,
    // Motions the types share. A clip holds the 23 tracks of each pose.
    pub clips: Vec<Vec<[[i16; 3]; 23]>>,
    pub stages: Vec<Ground>,
}

// What the fighters of a Tekken Force stage stand on and run into, in
// metres. Doors name their walls by number.
#[derive(Default, Serialize, Deserialize)]
pub struct Ground {
    pub walls: Vec<Wall>,
    pub floor: Vec<[[f32; 3]; 3]>,
    pub barriers: Vec<Barrier>,
}

// An object that breaks. A locked one stands until the script frees it.
#[derive(Default, Serialize, Deserialize)]
pub struct Barrier {
    pub id: i16,
    pub locked: bool,
    pub health: u16,
    pub walls: Vec<u16>,
    // Nodes of the scene that go and those that appear.
    pub intact: Vec<u16>,
    pub broken: Vec<u16>,
    pub pieces: Vec<u16>,
}
// Motion slots of a book that name such a clip.
pub const CLIP: u16 = 0x2000;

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
    // Ticks of a step after a tap of forward and back.
    pub stride: [u16; 2],
    // Millimetres of every tick of walking that way: the first clip and the one that repeats.
    pub pace: [[Vec<i16>; 2]; 2],
    pub dash: [u16; 2],
    pub win: u16,
    pub intro: u16,
    pub base: u16,
    pub states: BTreeMap<u16, State>,
    pub openers: Vec<Link>,
    // Attacks of a sidestep only: toward the right hand, then the left.
    pub sidestep: [Vec<Link>; 2],
    // Attacks in the air and on landing: a jump back, up and forward, and
    // the short hop forward.
    pub jump: [Vec<Link>; 4],
    // Attacks from the floor, on the back and face down. The second list of
    // each is for an opponent on the side of the head.
    pub floor: [[Vec<Link>; 2]; 2],
    pub run: Run,
    pub strikes: BTreeMap<u16, Strike>,
    pub techniques: Vec<Sequence>,
    // Root travel for shared and fighter-specific reactions. Only the
    // latter need to store a separate copy of their animation frames.
    pub reactions: BTreeMap<u16, Receiver>,
    // Wall contacts by the move ID of the reaction they interrupt, and
    // the wall reactions they lead to. Both belong to the attacker.
    pub exits: BTreeMap<u16, Vec<WallExit>>,
    pub splats: BTreeMap<u16, Splat>,
    // The common tumble for strikes without an airborne record.
    pub tumble: u16,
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
    // This one is on the floor.
    pub lies: bool,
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
    pub flashes: Vec<Flash>,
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
    // The key in `Book::states` of the stance it begins in. Zero is standing.
    pub start: u16,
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
    pub flashes: Vec<Flash>,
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
    // Throws out of this move. Each target is an index into `Book::throws`.
    pub grabs: Vec<Link>,
    // The key in `Book::states` of the stance it ends in. Zero is standing.
    pub rest: u16,
    // The clip looks away from the opponent when it starts.
    pub away: bool,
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
    // What leaves the body: see FLIGHTS.
    pub flight: u8,
}
/// The pictures of a flight, by its number: beam, fire, gas, mist, breath.
pub const FLIGHTS: [&str; 6] = ["", "beam", "fire", "gas", "mist", "breath"];
/// Devil Jin's laser and the fire of Jinpachi. Their pictures are with the
/// hit effects of this game.
pub const LASER: u8 = 6;
pub const FIREBALL: u8 = 7;

#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct CleanHit {
    pub distance: u16,
    pub damage: u8,
    pub hit: Reaction,
}
/// A parry that takes high and mid attacks alike.
pub const ANY_LEVEL: u8 = 0xff;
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
    // Key into `Book::exits`. Zero reactions ignore the wall.
    pub wall: u16,
}

// Sides of the receiver, as used by requirements 133 and 134.
pub const BACK: u8 = 1;
pub const RIGHT_SIDE: u8 = 2;
pub const FRONT: u8 = 4;
pub const LEFT_SIDE: u8 = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct WallExit {
    pub first: u16,
    pub last: u16,
    pub side: u8,
    // Most wall hits happen once per combo. A few staggers repeat.
    pub again: bool,
    pub to: u16,
}

// Playback speeds in 1/4096 of a pose per tick, each from a given pose.
pub type Rates = [(u16, u16); 4];

pub fn pose_at(rates: &Rates, tick: u16) -> u16 {
    let mut pose = 0_u32;
    let mut rate = 4096;
    for _ in 0..tick {
        for &(_, r) in rates.iter().filter(|&&(at, r)| r != 0 && u32::from(at) <= pose >> 12) {
            rate = r;
        }
        pose += u32::from(rate);
    }
    (pose >> 12).min(u32::from(u16::MAX)) as u16
}

// The reaction after the body meets a wall. A receiver high above the
// floor can stick to it first, then drop into the main clip.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Splat {
    // The side against the wall. Zero keeps the side that touched.
    pub side: u8,
    pub motion: u16,
    pub frames: u16,
    pub rates: Rates,
    pub cling: Option<Cling>,
    // Ticks between which a button press rolls, and when the roll starts.
    pub tech: Option<(u16, u16)>,
    pub fall: bool,
    pub prone: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cling {
    pub motion: u16,
    pub rates: Rates,
    pub hold: u16,
    // Height gained on contact, in millimetres.
    pub rise: i16,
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
    // Those of the attacker and those of the victim.
    pub flashes: [Vec<Flash>; 2],
    // Whom it takes hold of: one of the numbers below. The same grab can
    // have other pairs for other opponents, listed by their place in
    // `Book::throws`.
    pub target: u8,
    pub others: Vec<u16>,
    // Its own pairs for an opponent caught from behind, the left and the
    // right. `Book::positional` holds the common ones.
    pub around: [Option<u16>; 3],
    // The clip that carries the fighter into the grab, and its ticks.
    pub lead: Option<(u16, u16)>,
    // The move ID of the first actor, and the throws it can lead to.
    pub clip: u16,
    pub next: Vec<Chain>,
    // The same for the one who is held.
    pub escapes: Vec<Chain>,
    pub then: Vec<Then>,
}
/// A throw out of a throw. The buttons come one after another, each a chord.
/// `to` is an index into `Book::throws`.
#[derive(Default, Serialize, Deserialize)]
pub struct Chain {
    pub keys: Vec<u16>,
    pub directions: u16,
    pub ticks: u16,
    pub first: u16,
    pub last: u16,
    // Zero is the end of the clip.
    pub switch: u16,
    pub to: u16,
}
/// Where a throw goes by itself.
#[derive(Clone, Copy, Serialize, Deserialize)]
pub struct Then {
    // Zero is the end of the clip.
    pub at: u16,
    pub to: u16,
    // Only while the victim guards that side. See `HELPLESS`.
    pub guard: Option<u8>,
}
/// Whoever does not defend at all, as in a demonstration.
pub const HELPLESS: u8 = 9;

/// Attacks at the end of a run.
#[derive(Default, Serialize, Deserialize)]
pub struct Run {
    pub links: Vec<Link>,
    // An index into `Book::throws` for a short run.
    pub tackle: Option<u16>,
    // Strikes after a longer one, and over a body on the floor.
    pub ram: u16,
    pub stomp: u16,
}
/// The opponents of a throw, by the numbers of the requirements on the disc.
/// Those on the floor are on the back (at the feet, the head, the left and
/// the right), then face down in the same order but with the head first.
pub const STANDING: u8 = 2;
pub const CROUCHING: u8 = 6;
pub const FLOOR: std::ops::RangeInclusive<u8> = 10..=17;
pub const FALLING: u8 = 24;

#[derive(Serialize, Deserialize)]
pub struct StepMotion {
    pub slot: u16,
    // Sideways and forward, for each pose.
    pub travel: Vec<[i16; 2]>,
}

#[derive(Serialize, Deserialize)]
pub struct DirectionChange {
    pub directions: u16,
    pub first: u16,
    pub last: u16,
    pub to: u16,
    pub within: Option<u16>,
    // The side of the screen it is for, counted from one. Zero is both.
    pub side: u8,
}

#[derive(Serialize, Deserialize)]
pub struct State {
    pub step: Option<StepMotion>,
    // Only for a stance other than standing and crouching, and the clips
    // that lead through it. Such a state always has a step.
    pub body: Vec<Body>,
    // Throws, as in `Strike::grabs`.
    pub grabs: Vec<Link>,
    pub attacks: Vec<Link>,
    pub next: Vec<DirectionChange>,
    pub end: u16,
    pub rest: u16,
    // The clip looks away from the opponent.
    pub away: bool,
}
/// Added to the key of a state for the same clip with the back turned.
pub const TURNED: u16 = 0x4000;
/// Recordings that start on the floor.
pub const ON_BACK: u16 = 0xfffe;
pub const FACE_DOWN: u16 = 0xffff;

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
