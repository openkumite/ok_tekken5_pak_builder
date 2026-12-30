//! Costume-specific secondary motion. Distances are in millimetres, time
//! in 60 Hz ticks, and angles in radians. Joint order is parent first.
use serde::{Deserialize, Serialize};

#[derive(Clone, Serialize, Deserialize)]
pub struct Rig {
    pub joints: Vec<Joint>,
    pub shapes: Vec<Shape>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Joint {
    pub bone: usize,
    pub parent: usize,
    pub drop: f32,
    pub keep: f32,
    pub stiff: f32,
    pub length: f32,
    pub limits: [f32; 4],
    pub flags: u8,
    pub shapes: Vec<usize>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Shape {
    pub kind: u32,
    // Body bone, or the index of the other cloth joint for a string.
    pub on: usize,
    pub place: [f32; 16],
    pub size: [f32; 3],
}

/// What moves the further bones of a fighter of Tekken Tag Tournament.
/// Turns are quaternions, matrices have columns.
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Loose {
    pub strands: Vec<Strand>,
    pub bodies: Vec<Push>,
    pub wings: Option<Wings>,
    // Unknown's wolf takes the turns of her body. Its root is the first.
    pub wolf: Vec<Shade>,
    // The bones of the wolf with a light around them.
    pub aura: Vec<usize>,
    // Small pictures that surfaces reflect: a corner and a size in the
    // texture. Such a surface has the corner at all its points.
    pub shine: Vec<[f32; 4]>,
}

/// Hair, belts, cloth and tails, parents first.
#[derive(Clone, Serialize, Deserialize)]
pub struct Strand {
    pub bone: usize,
    pub parent: usize,
    pub keep: f32,
    pub gravity: f32,
    // The tip is an average over this many ticks.
    pub frames: f32,
    pub length: f32,
    // Most and least about y, then about z. Equal: none.
    pub limits: [f32; 4],
    // The turn about y comes first.
    pub swapped: bool,
    // How much longer it is when it points up, and down.
    pub stretch: [f32; 2],
    pub bodies: Vec<usize>,
}

/// What a strand cannot go through.
#[derive(Clone, Serialize, Deserialize)]
pub struct Push {
    pub kind: u32,
    pub bone: usize,
    pub place: [f32; 16],
    pub size: [f32; 3],
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Wings {
    pub bones: Vec<[usize; 2]>,
    // A turn and a size for each bone.
    pub frames: Vec<Vec<[f32; 7]>>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Shade {
    pub bone: usize,
    pub parent: usize,
    // The joint it follows and the one before that: the bones that carry
    // them, and their turns there.
    pub of: (usize, [f32; 4]),
    pub before: (usize, [f32; 4]),
}
