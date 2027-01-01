//! What leaves the body of a guest: the beam of Devil, the breath of True
//! Ogre and Gon, gas and mist. The pictures come from the fighter's own disc.
//! Devil Jin's laser and the fire of Jinpachi use the effects of this game.
use super::*;
use crate::book::{Book, FIREBALL, FLIGHTS, LASER, Strike};
use crate::fight::{Action, Player};

const FLIGHT: u32 = IMPACT + 64;
const CELL: u32 = 128;
// The hit bursts follow the cells of a flight on its sheet, because the
// engine accepts one additive texture per frame.
const OWN_ROWS: u32 = 4;
const ROWS: u32 = OWN_ROWS + 5;

/// One flight in the air.
#[derive(Clone, Copy)]
pub(crate) struct Flight {
    pub kind: u8,
    // Ticks since it began, its last striking tick and those left of the move.
    pub age: u16,
    pub active: u16,
    pub left: u16,
    pub from: Vec3,
    pub axis: Vec2,
    pub gap: f32,
    // Aimed at the floor.
    pub down: bool,
    // Over the sky, by one who has won.
    pub win: bool,
}
impl Flight {
    pub(crate) fn from(p: &Player, book: &Book, head: gaze::Head, axis: Vec2, gap: f32) -> Option<Self> {
        match p.action {
            Action::Attack(id) => Self::of(book.strikes.get(&id)?, p.frame, head.brow(), axis, gap),
            Action::Win => {
                let (kind, [first, last]) = book.win_flight;
                let age = p.frame.checked_sub(first).filter(|_| kind != 0)?;
                let left = (last + 30).saturating_sub(p.frame);
                let from = head.brow();
                Some(Self { kind, age, active: last - first, left, from, axis, gap, down: false, win: true })
            }
            _ => None,
        }
    }
    fn of(m: &Strike, frame: u16, from: Vec3, axis: Vec2, gap: f32) -> Option<Self> {
        let age = frame.checked_sub(m.first).filter(|_| m.flight != 0)?;
        let down = m.contacts.last().is_some_and(|c| c[1] < 500);
        Some(Self {
            kind: m.flight,
            age,
            active: m.last - m.first,
            left: m.end.saturating_sub(frame),
            from,
            axis,
            gap,
            down,
            win: false,
        })
    }
}

type Read<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>>;

fn bank(read: Read, slot: u32) -> Result<image::RgbaImage> {
    let file = read(&format!("t5/textures/0017_{slot:02}.png"))?;
    Ok(image::load_from_memory_with_format(&file, image::ImageFormat::Png)?.into_rgba8())
}
fn fit(img: &image::RgbaImage) -> image::RgbaImage {
    image::imageops::resize(img, CELL, CELL, image::imageops::FilterType::Triangle)
}
fn place(sheet: &mut image::RgbaImage, n: u32, img: &image::RgbaImage) {
    let (x, y) = (n % 8 * CELL, n / 8 * CELL);
    image::imageops::replace(sheet, img, i64::from(x), i64::from(y));
}

/// The laser is the tip of a ray, its even part and a pink burst. The fire is
/// eight flames and three balls.
pub fn own(read: Read, kind: u8) -> Result<image::RgbaImage> {
    let mut sheet = image::RgbaImage::new(8 * CELL, OWN_ROWS * CELL);
    if kind == LASER {
        // The ray points up. Lay it on its side, with the tip to the left.
        let ray = image::imageops::rotate270(&bank(read, 66)?);
        let (w, h) = ray.dimensions();
        place(&mut sheet, 0, &fit(&ray));
        place(&mut sheet, 1, &fit(&image::imageops::crop_imm(&ray, w - 2, 0, 1, h).to_image()));
        for k in 0..10 {
            place(&mut sheet, 2 + k, &fit(&bank(read, 34 + k)?));
        }
    } else {
        for k in 0..8 {
            place(&mut sheet, k, &fit(&bank(read, 68 + k)?));
        }
        for k in 0..3 {
            place(&mut sheet, 8 + k, &fit(&bank(read, 95 + k)?));
        }
    }
    Ok(sheet)
}

/// The flights of this game, and those that came with fighters of other discs.
pub(super) fn load(files: &[(u8, String)]) -> Result<()> {
    let bursts = (0..33).map(|slot| Ok(fit(&bank(&read, slot)?))).collect::<Result<Vec<_>>>()?;
    let add = |kind: u8, own: &image::RgbaImage| {
        let mut sheet = image::RgbaImage::new(8 * CELL, ROWS * CELL);
        image::imageops::replace(&mut sheet, own, 0, 0);
        for (n, burst) in (OWN_ROWS * 8..).zip(&bursts) {
            place(&mut sheet, n, burst);
        }
        scene::material(FLIGHT + u32::from(kind), [8 * CELL, ROWS * CELL], Filter::Smooth, &sheet)
    };
    for kind in [LASER, FIREBALL] {
        ensure!(add(kind, &own(&read, kind)?), "Cannot load effect {kind}");
    }
    for (kind, file) in files {
        ensure!((1..FLIGHTS.len()).contains(&usize::from(*kind)), "unknown effect {kind}");
        let own = image::load_from_memory_with_format(&read(file)?, image::ImageFormat::Png)?.into_rgba8();
        ensure!(own.width() == 8 * CELL && own.height() <= OWN_ROWS * CELL, "unexpected size of {file}");
        ensure!(add(*kind, &own), "Cannot load {file}");
    }
    Ok(())
}

// Keep half a pixel away from the neighbours.
fn cell(n: u32, [u, v]: [f32; 2]) -> [f32; 2] {
    let edge = 0.5 / CELL as f32;
    let at = |c: u32, t: f32, of: u32| (c as f32 + t.clamp(edge, 1. - edge)) / of as f32;
    [at(n % 8, u, 8), at(n / 8, v, ROWS)]
}

struct Brush<'a> {
    out: &'a mut Vec<Vertex>,
    eye: Vec3,
    view: Vec3,
}
impl Brush<'_> {
    fn quad(&mut self, n: u32, corners: [Vec3; 4], color: [f32; 4]) {
        let uv = [[0., 1.], [1., 1.], [1., 0.], [0., 0.]];
        let [a, b, c, d]: [Vertex; 4] =
            std::array::from_fn(|i| Vertex { pos: corners[i].into(), uv: cell(n, uv[i]), color, ..Default::default() });
        self.out.extend_from_slice(&[a, b, c, a, c, d]);
    }
    fn puff(&mut self, n: u32, at: Vec3, radius: f32, color: [f32; 4]) {
        let right = Vec3::Y.cross(self.view).normalize_or(Vec3::X) * radius;
        let up = self.view.cross(right);
        let at = at + self.view * 0.15;
        self.quad(n, [at - right - up, at + right - up, at + right + up, at - right + up], color);
    }
    // A strip from A to B that faces the lens.
    fn strip(&mut self, n: u32, a: Vec3, b: Vec3, half: f32, color: [f32; 4]) {
        let side = (b - a).cross(self.eye - a).normalize_or(Vec3::Y) * half;
        self.quad(n, [a - side, b - side, b + side, a + side], color);
    }
}

// Devil's beam after a victory: up to 6.4 metres in 9 ticks, then from side to
// side as far as 67.5 degrees round him. It trembles by up to a metre.
fn sweep(age: u16, ahead: Vec3) -> Vec3 {
    let up = Vec3::Y * 0.8 * f32::from(age.min(8));
    let Some(t) = age.checked_sub(9) else { return up };
    // 24 steps of 512 of the 65536 in a turn, there and back.
    let step = (t + 24) % 96;
    let turn = f32::from(step.min(96 - step)) - 24.;
    let way = Quat::from_rotation_y(turn * std::f32::consts::TAU / 128.) * ahead;
    let shake = |n: u32| f32::from((n.wrapping_mul(0x41c6_4e6d).wrapping_add(12345) >> 16) as u16 & 0x3ff) / 1000.;
    let n = u32::from(age) * 2;
    up + Vec3::new(way.x * shake(n), 0., way.z * shake(n + 1))
}

fn paint(brush: &mut Brush, f: Flight) {
    let ahead = Vec3::new(f.axis.x, 0., f.axis.y);
    let age = f32::from(f.age);
    let fade = (f32::from(f.left) / 6.).min(1.);
    match f.kind {
        1 => {
            // The beam grows by 20 cm a tick, slightly towards the floor.
            let after = f32::from(f.age.saturating_sub(f.active));
            let t =
                if f.win { f32::from(f.left) / f32::from(f.active + 30) } else { (1. - after / 30.).max(0.) * fade };
            if t == 0. {
                return;
            }
            let (way, length) = if f.win {
                let line = sweep(f.age, ahead);
                (line.normalize_or(Vec3::Y), line.length().max(0.2))
            } else {
                ((ahead - Vec3::Y * 0.1).normalize(), (0.2 * age).clamp(0.2, 12.).min(f.from.y / 0.1))
            };
            let color = [1., 1., 1., if f.win { 1. } else { t }];
            let half = 0.1 + 0.2 * t;
            let count = (length / 0.5).ceil().max(1.) as u32;
            for k in 0..count {
                let (near, far) = (k as f32 * 0.5, ((k + 1) as f32 * 0.5).min(length));
                let jitter = (k * 5 + u32::from(f.age)) % 7;
                let n = if k + 1 == count { 23 } else { 15 } + jitter;
                // The left side of a picture is the far one.
                brush.strip(n, f.from + way * far, f.from + way * near, half, color);
            }
            if f.age < 15 {
                brush.puff(u32::from(f.age), f.from, 0.34, [1.; 4]);
            }
        }
        2 => {
            // The flame leaves the mouth, sinks to the floor and runs on.
            let loose = f.age.saturating_sub(f.active);
            if loose >= 10 {
                return;
            }
            let run = (0.128 * age).min(f.gap.max(0.4)).min(0.128 * f32::from(f.active));
            let y = (f.from.y - 0.05 * age).max(0.216);
            let n = match (loose, f.age / 2) {
                (1.., _) => 8 + loose / 2,
                (_, k @ 0..4) => k,
                (_, k) => 4 + k % 4,
            };
            let at = Vec3::new(f.from.x, y, f.from.z) + ahead * run;
            brush.puff(u32::from(n), at, 0.42, [1., 1., 1., fade]);
        }
        3 | 4 => {
            // Soft clouds, one after the other, that rise and thin out.
            let (count, low) = if f.kind == 3 { (6, 0.35) } else { (3, f.from.y) };
            for k in 0..count {
                let Some(t) = f.age.checked_sub(k * 4).filter(|&t| t < 54) else { continue };
                let rise = 0.0045 * f32::from(t);
                let out = 0.25 + 0.17 * f32::from(k) + 0.004 * f32::from(t);
                let at = Vec3::new(f.from.x, low + rise + 0.05 * f32::from(k % 2), f.from.z) + ahead * out;
                let radius = 0.24 + 0.005 * f32::from(t);
                // Overlapping clouds add up, so each one is dim.
                let dim = if f.kind == 3 { 0.2 } else { 0.3 };
                brush.puff(u32::from(t / 2), at, radius, [dim, dim, dim, fade]);
            }
        }
        LASER => {
            // As long as its reach, with a white core.
            let after = f32::from(f.age.saturating_sub(f.active));
            let t = (1. - after / 12.).max(0.) * fade;
            if t == 0. {
                return;
            }
            let slope = if f.down { 0.8 } else { 0.1 };
            let way = (ahead - Vec3::Y * slope).normalize();
            let length = (0.6 + 0.2 * age).min(12.).min(f.from.y / -way.y);
            let tip = length.min(0.6);
            let wave = if f.age.is_multiple_of(2) { 1. } else { 0.85 };
            let end = f.from + way * length;
            for (half, color) in [(0.11 * wave, [1., 0.12, 0.45, t]), (0.04, [1., 0.85, 1., t])] {
                brush.strip(0, end, end - way * tip, half, color);
                if length > tip {
                    brush.strip(1, end - way * tip, f.from, half, color);
                }
            }
            brush.puff(2 + u32::from(f.age / 2 % 10), f.from, 0.3, [1., 1., 1., t]);
        }
        FIREBALL => {
            // It leaves the mouth in the belly and drags flames behind it.
            let after = f32::from(f.age.saturating_sub(f.active));
            let t = (1. - after / 10.).max(0.) * fade;
            if t == 0. {
                return;
            }
            let run = (0.6 + 0.1 * age.min(f32::from(f.active))).min(3.5).min(f.gap.max(0.6));
            let at = Vec3::new(f.from.x, (f.from.y - 0.55).max(0.4), f.from.z) + ahead * run;
            for k in 1..=4u16 {
                let back = 0.17 * f32::from(k);
                if back < run {
                    let dim = t * (1. - 0.2 * f32::from(k));
                    let n = u32::from((f.age / 2 + k * 3) % 8);
                    brush.puff(n, at - ahead * back, 0.42 - 0.05 * f32::from(k), [1., 1., 1., dim]);
                }
            }
            brush.puff(8 + u32::from(f.age / 2 % 3), at, 0.38, [1., 1., 1., t]);
        }
        _ => {
            // A new flame every other tick for as long as the breath lasts.
            // From the air it goes down to the chest of the other fighter.
            let slope = ((f.from.y - 1.1) / 2.4).clamp(0.2, 1.5);
            for born in (0..=f.active.min(f.age)).step_by(2) {
                let t = f.age - born;
                if t >= 30 {
                    continue;
                }
                let s = f32::from(t);
                let out = 0.2 + 0.1 * s;
                let mut at = f.from + ahead * out - Vec3::Y * slope * out;
                at.y = at.y.max(0.15);
                let color = [0.9, 0.9, 0.9, fade * (1. - s / 30.)];
                brush.puff(u32::from((t + born / 2) % 30), at, 0.14 + 0.024 * s, color);
            }
        }
    }
}

fn quads<'a>(flights: impl Iterator<Item = &'a Flight>, eye: Vec3, target: Vec3) -> Vec<Vertex> {
    let mut out = vec![];
    let view = (eye - target).normalize_or(Vec3::Z);
    for f in flights {
        paint(&mut Brush { out: &mut out, eye, view }, *f);
    }
    out
}
/// One flight by itself, on the picture of `own`.
pub(crate) fn alone(flight: &Flight, eye: Vec3, target: Vec3) -> Vec<Vertex> {
    let mut all = quads(std::iter::once(flight), eye, target);
    all.iter_mut().for_each(|v| v.uv[1] *= ROWS as f32 / OWN_ROWS as f32);
    all
}

/// Draw these behind the sparks, which are in the scene already.
pub(super) fn draw(scene: &mut Scene, flights: &[Flight]) {
    let Some(kind) = flights.first().map(|f| f.kind) else { return };
    // The last blow of a round has a sheet of its own.
    if scene.sparks.as_ref().is_some_and(|s| s.0 >= IMPACT + 33) {
        return;
    }
    let mut out = quads(flights.iter().filter(|f| f.kind == kind), scene.eye.into(), scene.target.into());
    if out.is_empty() {
        return;
    }
    if let Some((id, bytes)) = scene.sparks.take() {
        for v in bytemuck::pod_collect_to_vec::<u8, Vertex>(&bytes) {
            out.push(Vertex { uv: cell(OWN_ROWS * 8 + (id - IMPACT), v.uv), ..v });
        }
    }
    if scene.flash.is_none() && kind != 3 && kind != 4 {
        let from = flights[0].from;
        let color = match kind {
            1 => [0.8, 0.4, 0.8],
            LASER => [1., 0.25, 0.5],
            _ => [1., 0.5, 0.15],
        };
        let t = (flights[0].left as f32 / 20.).min(1.);
        scene.flash_radius = 0.45;
        scene.flash = Some((color.map(|c| c * t), [from.x, from.y, from.z]));
    }
    scene.sparks = Some((FLIGHT + u32::from(kind), bytemuck::cast_slice(&out).to_vec()));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_beam_of_a_winner_rises_and_swings() {
        let ends: Vec<Vec3> = (0..162).map(|t| sweep(t, Vec3::Z)).collect();
        assert_eq!((ends[0], ends[8]), (Vec3::ZERO, Vec3::Y * 6.4));
        assert!(ends[9..].iter().all(|e| e.y == 6.4 && e.with_y(0.).length() < 1.5));
        assert!(ends.iter().any(|e| e.x > 0.4) && ends.iter().any(|e| e.x < -0.4));
    }
}
