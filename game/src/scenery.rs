//! States of the breakable scenery. An arena file holds every state of a prop
//! and the loose pieces that fly off, all at their places on the disc.
use super::*;
use crate::{book::Prop, fight::walls::Thud};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum State {
    Always,
    Intact(u8),
    Broken(u8),
    Loose,
    // Of an object that takes two hits: until the first one, and between them.
    Fresh(u8),
    Cracked(u8),
    // Until one of these props takes a hit, a bit for each.
    Whole(u32),
    // A fragment in the air: a bit for each prop that throws it when it gets
    // a crack, and when it breaks.
    Piece(u32, u32),
    // A panel of the floor, whole or with a hole.
    Panel(u8, bool),
    // A door of Tekken Force, by its number in the script.
    Door(u8),
}

pub(super) fn id(name: &str) -> Option<u16> {
    let digits = name.split_once("_DSNID")?.1;
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse().ok()
}

// Fragments that the disc moves by a matrix. At rest they would hang in the
// air by the first prop of their kind.
fn loose(arena: usize, id: u16) -> bool {
    match arena {
        0 => matches!(id, 500..=503 | 1200..=1201 | 1300..=1306),
        1 => matches!(id, 700..=703),
        2 => matches!(id, 1000..=1007),
        6 => matches!(id, 500..=503 | 800..=809),
        7 => matches!(id, 800..=803),
        9 => matches!(id, 800..=804 | 1100..=1103 | 1200..=1203),
        11 => matches!(id, 300..=302 | 500..=508),
        13 => matches!(id, 600..=608 | 700..=701 | 800..=801),
        _ => false,
    }
}

fn number(file: &str) -> Option<usize> {
    file.strip_prefix("t5/arenas/")?.strip_suffix(".glb")?.parse().ok()
}

// None leaves the part out of the scene for good.
// A fragment that is also a part of the object has two states.
pub(super) fn states(file: &str, name: &str, props: &[Prop], doors: &[Vec<u16>]) -> Vec<State> {
    if borrowed::is(file) && id(name).is_none_or(|id| !doors.iter().any(|d| d.contains(&id))) {
        return borrowed::states(name, props);
    }
    state(file, name, props, doors).into_iter().collect()
}

fn state(file: &str, name: &str, props: &[Prop], doors: &[Vec<u16>]) -> Option<State> {
    if let Some(k) = id(name).and_then(|id| doors.iter().position(|d| d.contains(&id))) {
        return Some(State::Door(k as u8));
    }
    // The floor takes its cracks from here when somebody falls on it.
    if number(file).is_some() && cracks::is_crack(file, name) {
        return None;
    }
    let (Some(arena), Some(id)) = (number(file), id(name)) else { return Some(State::Always) };
    if arena == 6 && (1000..=1007).contains(&id) {
        let id = id - 1000;
        return Some(State::Panel(id as u8 / 2, id % 2 == 1));
    }
    if name.contains("O_MATRIX") && loose(arena, id) {
        return Some(State::Loose);
    }
    for (k, prop) in props.iter().enumerate().take(32) {
        if prop.broken.contains(&id) {
            return Some(State::Broken(k as u8));
        }
        if prop.intact.contains(&id) {
            return Some(State::Intact(k as u8));
        }
    }
    (!name.contains("DRWOFF")).then_some(State::Always)
}

#[derive(Clone, Copy, Default)]
pub struct Wear {
    pub broken: u32,
    pub cracked: u32,
    // The place, direction and age in ticks of flying pieces.
    pub burst: Option<(Vec3, Vec2, u32)>,
    pub prop: u8,
    // A bit for each panel of the floor that broke.
    pub panels: u8,
}

impl Wear {
    pub(super) fn new(f: &crate::fight::Fight) -> Self {
        let burst = f.thud.and_then(|t| {
            t.prop?;
            Some((Vec3::new(t.point.x, t.height, t.point.y), t.normal, f.ticks.wrapping_sub(t.tick)))
        });
        let prop = f.thud.and_then(|t| t.prop).unwrap_or_default();
        Self { broken: f.broken, cracked: f.cracked, burst: burst.filter(|b| b.2 < FLIGHT), prop, panels: 0 }
    }
    pub(crate) fn shows(&self, state: State) -> bool {
        match state {
            State::Always | State::Door(_) => true,
            State::Intact(k) => self.broken & (1 << k) == 0,
            State::Broken(k) => self.broken & (1 << k) != 0,
            State::Panel(k, broken) => (self.panels & (1 << k) != 0) == broken,
            State::Loose => self.burst.is_some(),
            State::Fresh(k) => (self.cracked | self.broken) & (1 << k) == 0,
            State::Cracked(k) => self.cracked & !self.broken & (1 << k) != 0,
            State::Whole(props) => (self.cracked | self.broken) & props == 0,
            State::Piece(..) => self.flies(state),
        }
    }
    pub(super) fn flies(&self, state: State) -> bool {
        match state {
            State::Loose => true,
            State::Piece(chips, pieces) => {
                let prop = 1 << self.prop;
                self.burst.is_some() && if self.broken & prop != 0 { pieces } else { chips } & prop != 0
            }
            _ => false,
        }
    }
    // Throw each piece away from the wall. The disc keeps its own paths in
    // code, so the speeds here are an estimate. `home`: where the piece was
    // in the object. Without it the piece comes from the contact.
    pub(super) fn throw(&self, piece: usize, centre: Vec3, home: Option<Vec3>) -> Mat4 {
        let Some((from, normal, age)) = self.burst else { return Mat4::IDENTITY };
        let t = age as f32;
        let spread = ((piece * 7) % 11) as f32 / 5. - 1.;
        let rise = 0.02 + 0.006 * ((piece * 5) % 7) as f32;
        let out = normal * (0.012 + 0.004 * ((piece * 3) % 5) as f32) + normal.perp() * spread * 0.022;
        let from = home.unwrap_or(from);
        let y = (from.y + rise * t - 0.0016 * t * t).max(0.04);
        let place = Vec3::new(from.x + out.x * t, y, from.z + out.y * t);
        let axis = Vec3::new(1., spread, 0.4).normalize();
        Mat4::from_translation(place) * Mat4::from_axis_angle(axis, 0.13 * t.min(60.)) * Mat4::from_translation(-centre)
    }
}

/// The fragments of the objects of an arena, each set where it is in the file.
#[derive(Default)]
pub(super) struct Heaps {
    boxes: Vec<[Vec2; 2]>,
    // The props of each set, and the least and greatest of its places.
    sets: Vec<(State, [Vec2; 2])>,
}

impl Heaps {
    pub(super) fn new(props: &[Prop], pieces: impl Iterator<Item = (State, Vec3)>) -> Self {
        let boxes = props.iter().map(|p| [p.min.into(), p.max.into()]).collect();
        let mut sets: Vec<(State, [Vec2; 2])> = vec![];
        for (state, at) in pieces.filter(|p| matches!(p.0, State::Piece(..))) {
            let at = Vec2::new(at.x, at.z);
            match sets.iter_mut().find(|s| s.0 == state) {
                Some((_, [min, max])) => (*min, *max) = (min.min(at), max.max(at)),
                None => sets.push((state, [at; 2])),
            }
        }
        Self { boxes, sets }
    }
    /// The way from a set in the file to the object that throws it. Objects of
    /// one kind share a set, which is at one of them. None: the set is all
    /// over the arena, or nobody knows where the object is.
    pub(super) fn way(&self, state: State, prop: u8) -> Option<Vec3> {
        let &[min, max] = self.boxes.get(usize::from(prop)).filter(|b| b[0] != b[1])?;
        let &[low, high] = self.sets.iter().find(|s| s.0 == state).map(|s| &s.1)?;
        if (high - low).max_element() > (max - min).max_element() + 1.5 {
            return None;
        }
        let at = (low + high) * 0.5;
        if at.cmpge(min - 0.5).all() && at.cmple(max + 0.5).all() {
            return Some(Vec3::ZERO);
        }
        let way = (min + max) * 0.5 - at;
        Some(Vec3::new(way.x, 0., way.y))
    }
}

pub(super) const FLIGHT: u32 = 80;

// A pale puff at the contact, using the soft frames of the hit spray.
pub(super) fn dust(scene: &mut Scene, hit: Thud, ticks: u32) {
    let age = ticks.wrapping_sub(hit.tick);
    if age >= 24 || scene.sparks.is_some() {
        return;
    }
    let t = age as f32 / 24.;
    let normal = (Vec3::from(scene.eye) - Vec3::from(scene.target)).normalize();
    let right = Vec3::Y.cross(normal).normalize();
    let up = normal.cross(right);
    let at = hit.point + hit.normal * 0.15;
    let center = Vec3::new(at.x, hit.height + 0.1 * t, at.y) + normal * 0.2;
    let radius = if hit.heavy { 0.45 + 0.5 * t } else { 0.3 + 0.35 * t };
    let color = [0.62, 0.58, 0.52, 0.8 * (1. - t)];
    let vertex = |x: f32, y: f32| Vertex {
        pos: (center + (right * x + up * y) * radius).into(),
        uv: [0.5 + 0.499 * x, if y > 0. { 0.002 } else { 0.998 }],
        color,
        ..Default::default()
    };
    let [a, b, c, d] = [vertex(-1., -1.), vertex(1., -1.), vertex(1., 1.), vertex(-1., 1.)];
    scene.sparks = Some((IMPACT + 17 + age.min(15), bytemuck::cast_slice(&[a, b, c, a, c, d]).to_vec()));
}

pub(super) fn shake(f: &crate::fight::Fight) -> f32 {
    let Some(hit) = f.thud else { return 0. };
    let age = f.ticks.wrapping_sub(hit.tick);
    if age >= 12 {
        return 0.;
    }
    let size = if hit.heavy { 0.05 } else { 0.025 };
    size * (age as f32 * 2.1).sin() * (1. - age as f32 / 12.)
}
