//! Story resources shared by the builder and the game.
use serde::{Deserialize, Serialize};

pub const BOUTS: usize = 9;

#[derive(Serialize, Deserialize)]
pub struct Asset {
    pub file: String,
}

#[derive(Serialize, Deserialize)]
pub struct Card {
    pub picture: Asset,
    pub narration: Asset,
    pub ticks: u32,
    // Reveal tick, vertical coordinate in the 448-line image, text.
    pub lines: Vec<(u32, u32, String)>,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Stage {
    #[serde(default)]
    pub performances: [Vec<Performance>; 3],
    pub opponent: Option<[usize; 2]>,
    pub arena: Option<usize>,
    // Before the fight, after winning, after losing. Some encounters
    // play two successive scripts with independent clocks.
    pub scenes: [Vec<Vec<(u32, u32, String)>>; 3],
}

#[derive(Default, Serialize, Deserialize)]
pub struct Route {
    #[serde(default)]
    pub banks: Option<Banks>,
    pub cards: Vec<Card>,
    pub stages: [Stage; BOUTS],
    pub exclude: Vec<usize>,
}

#[derive(Serialize, Deserialize)]
pub struct Ending {
    pub hero: usize,
    pub parts: Vec<Asset>,
    pub frames: u32,
    pub audio: Asset,
}

#[derive(Default, Serialize, Deserialize)]
pub struct Actor {
    pub slot: u16,
    // Camera, face, left and right hand. Each cue restarts its own clock.
    pub tracks: [Vec<(u16, u16)>; 4],
}

#[derive(Default, Serialize, Deserialize)]
pub struct Performance {
    pub actors: Vec<Actor>,
    pub ticks: u32,
    pub speech: Vec<(u16, u8, Asset)>,
}

#[derive(Serialize, Deserialize)]
pub struct Banks {
    pub body: Asset,
    pub acting: Asset,
}
