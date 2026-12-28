//! Costume-specific secondary motion. Distances are in millimetres, time
//! in 60 Hz ticks, and angles in radians. Joint order is parent first.
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
pub struct Rig {
    pub joints: Vec<Joint>,
    pub shapes: Vec<Shape>,
}

#[derive(Serialize, Deserialize)]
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

#[derive(Serialize, Deserialize)]
pub struct Shape {
    pub kind: u32,
    // Body bone, or the index of the other cloth joint for a string.
    pub on: usize,
    pub place: [f32; 16],
    pub size: [f32; 3],
}
