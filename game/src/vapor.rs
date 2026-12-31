//! What hangs in the air of some arenas from the Tekken 4 disc: steam from
//! the pipes, fountains, and mist on the floor. The numbers are the disc's and
//! the rules those of its program. All of it follows from the tick, so that a
//! replay shows the same.
use super::*;
use crate::book::Layer;
use serde::Deserialize;
use std::f32::consts::TAU;

const MESH: u32 = IMPACT + 3 * 1024 + 512;
const PUFFS: usize = 4;
const MIST: u32 = MESH + PUFFS as u32;
// How far before the lens the nearer mist is: clear of its near plane, which
// would cut away single triangles.
const FRONT: f32 = crate::view::borrowed::NEAR * 1.2;

#[derive(Deserialize)]
pub struct Vapor {
    vents: Vec<Vent>,
    mist: Option<Mist>,
}

#[derive(Deserialize)]
struct Vent {
    at: [f32; 3],
    toward: [f32; 2],
    // Ticks between two bursts, and what chance adds.
    rest: [u16; 2],
    // Ticks between two puffs of a burst, and how many there are.
    gap: u16,
    count: u16,
    layer: Layer,
}

#[derive(Deserialize)]
struct Mist {
    file: String,
    place: [f32; 16],
    step: f32,
    layers: Vec<Bank>,
}

// A layer of the mist, in millimetres and ticks. Speeds are in sixteenths.
#[derive(Deserialize)]
struct Bank {
    count: u32,
    period: u32,
    rgb: [i32; 3],
    alpha: i32,
    fade_in: i32,
    fade_out: i32,
    size: [i32; 2],
    speed: [i32; 3],
    speed_var: [i32; 3],
    x: [i32; 2],
    y: [i32; 2],
    z: [i32; 2],
    wave: [i32; 3],
    wave_period: u32,
    near: i32,
    far: i32,
}

fn load(id: u32, file: &str) -> Result<()> {
    let mut image = image::load_from_memory_with_format(&read(file)?, image::ImageFormat::Png)?.into_rgba8();
    if id == MIST {
        soften(&mut image);
    }
    ensure!(scene::material(id, [image.width(), image.height()], Filter::Smooth, &image), "Cannot load {file}");
    Ok(())
}

// The picture of the mist is not quite clear at its border. As large as it is
// drawn, that would show as a straight line.
fn soften(image: &mut image::RgbaImage) {
    let (w, h) = image.dimensions();
    for (x, y, p) in image.enumerate_pixels_mut() {
        let edge = x.min(y).min(w - 1 - x).min(h - 1 - y).min(8);
        p.0[3] = (u32::from(p.0[3]) * edge / 8) as u8;
    }
}

impl Vapor {
    // The pictures of the vents, each once.
    fn puffs(&self) -> Vec<&Layer> {
        let mut out: Vec<&Layer> = vec![];
        for v in &self.vents {
            if out.len() < PUFFS && out.iter().all(|l| l.file != v.layer.file) {
                out.push(&v.layer);
            }
        }
        out
    }
    pub(super) fn load(&self) -> Result<()> {
        for (k, l) in self.puffs().iter().enumerate() {
            load(MESH + k as u32, &l.file)?;
        }
        self.mist.as_ref().map_or(Ok(()), |m| load(MIST, &m.file))
    }

    /// The meshes of this tick. `half` is the tangent of half the height of
    /// the picture, and the fighters stand around the target of the lens.
    pub(super) fn draw(&self, tick: u32, lens: &flashes::Lens, target: Vec3, half: f32) -> Result<Vec<u32>> {
        let mut out = vec![];
        let mut send = |id: u32, added: bool, vertices: &[Vertex]| {
            let surface = if added { Surface::Additive } else { Surface::Translucent };
            let indices: Vec<_> =
                (0..vertices.len() as u32 / 4).flat_map(|q| [0, 1, 2, 0, 2, 3].map(|k| 4 * q + k)).collect();
            if !vertices.is_empty() {
                ensure!(scene::mesh(id, id, surface, false, vertices, &indices), "Cannot draw vapor");
                out.push(id);
            }
            Ok(())
        };
        for (k, l) in self.puffs().iter().enumerate() {
            let mut vertices = vec![];
            let vents = self.vents.iter().enumerate().filter(|(_, v)| v.layer.file == l.file);
            vents.for_each(|(n, v)| v.draw(n as u32, tick, lens, &mut vertices));
            send(MESH + k as u32, l.added, &vertices)?;
        }
        if let Some(m) = &self.mist {
            send(MIST, false, &m.draw(tick, lens, target, half))?;
        }
        Ok(out)
    }
}

impl Vent {
    // When a burst begins, for this vent.
    fn start(&self, seed: u32, burst: u32) -> u32 {
        // The first one is under way when the fight begins, as after the
        // introduction of the original.
        let [rest, more] = self.rest.map(f32::from);
        (burst as f32 * (rest + more / 2.) + flashes::chance(seed, 0, burst) * more / 2.) as u32
    }
    fn draw(&self, n: u32, tick: u32, lens: &flashes::Lens, out: &mut Vec<Vertex>) {
        let l = &self.layer;
        let longest = u32::from(l.life) + u32::from(l.longer);
        let lasts = u32::from(self.count) * u32::from(self.gap) + longest;
        let seed = (n + 1) * 7919;
        let mean = (u32::from(self.rest[0]) + u32::from(self.rest[1]) / 2).max(1);
        for burst in (tick / mean).saturating_sub(1)..=tick / mean {
            let Some(t) = tick.checked_sub(self.start(seed, burst)).filter(|t| *t < lasts) else { continue };
            let gap = u32::from(self.gap.max(1));
            for e in t.saturating_sub(longest) / gap..=(t / gap).min(u32::from(self.count.max(1)) - 1) {
                let from = seed ^ (burst * 1024 + e);
                let live = flashes::Live::new(self.at.into(), self.toward.into(), from);
                for k in 0..l.count {
                    let Some(mut p) = flashes::particle(l, &live, k, (t - e * gap) as u16, lens) else { continue };
                    // It clears before the lens.
                    let near = (live.at - lens.eye).with_y(0.).length();
                    let gone = if l.kind == 7 { 1.7 } else { 2.5 };
                    p.alpha *= ((near - gone) / (5. - gone)).clamp(0., 1.);
                    let color = if l.kind == 6 { glow(p.at - live.at) } else { l.color.map(f32::from) };
                    lens.sprite(out, l, &p, color);
                }
            }
        }
    }
}

// A fountain is lit from below: orange at its foot and blue above, less far up
// the farther out.
fn glow(at: Vec3) -> [f32; 3] {
    let at = at * 1000.;
    let up = ((at.y - (150. - at.x.hypot(at.z)) / 0.3) * 0.002).clamp(0., 1.);
    let (low, high) = (Vec3::new(255., 170., 115.), Vec3::new(220., 225., 255.));
    low.lerp(high, up).into()
}

impl Bank {
    // Where a particle is at this tick, in millimetres, and its alpha.
    fn at(&self, seed: u32, n: u16, tick: u32) -> (Vec3, f32) {
        let luck = |k: u32| flashes::chance(seed, n, k);
        let (period, wave) = (self.period.max(1), self.wave_period.max(4));
        let phase = (luck(6) * period as f32) as u32;
        let t = phase.wrapping_add(tick);
        let age = (t % period) as i32;
        let wide = |r: [i32; 2]| (r[1] - r[0]) as f32;
        let start = Vec3::new(
            (luck(0) - 0.5) * wide(self.x),
            luck(1) * wide(self.y) + self.y[0] as f32,
            (luck(2) - 0.5) * wide(self.z),
        );
        let speed = [0, 1, 2].map(|k| {
            let more = (luck(3 + k as u32) * 2. - 1.) * self.speed_var[k] as f32;
            (self.speed[k] as f32 + more) / 16.
        });
        let mut at = start + Vec3::from(speed) * age as f32;
        // Out on one side and in on the other.
        let wrap = |p: f32, r: [i32; 2]| (p - r[0] as f32).rem_euclid(wide(r).max(1.)) + r[0] as f32;
        (at.x, at.z) = (wrap(at.x, self.x), wrap(at.z, self.z));
        let turn = (t % wave) as f32 / wave as f32;
        // Up and down like a sine that starts at its top.
        at += Vec3::from(self.wave.map(|w| w as f32)) * (((turn - 0.5).abs() - 0.25) * TAU).sin();
        let out = period as i32 - self.fade_out;
        let fade = if age < self.fade_in {
            age as f32 / self.fade_in as f32
        } else {
            1. - (age - out).max(0) as f32 / self.fade_out.max(1) as f32
        };
        (at, self.alpha as f32 * fade)
    }
}

impl Mist {
    fn draw(&self, tick: u32, lens: &flashes::Lens, target: Vec3, half: f32) -> Vec<Vertex> {
        let place = Mat4::from_cols_array(&self.place);
        let stand = lens.eye.distance(target);
        let mut puffs = vec![];
        for (k, l) in self.layers.iter().enumerate() {
            let (x, y, z) = (l.x[1] - l.x[0], l.y[1] - l.y[0], l.z[1] - l.z[0]);
            let [x, y, z] = [x, y, z].map(|v| v as f32 * self.step);
            let around = [Vec3::new(x, y, 0.), Vec3::Z * z, Vec3::X * -x, Vec3::new(0., -y, -z)];
            for n in 0..l.count.min(64) as u16 * 8 {
                let (at, alpha) = l.at(1 + k as u32, n, tick);
                for (i, off) in around.iter().enumerate() {
                    let pos = place.transform_point3((at + *off) / 1000.);
                    let depth = (lens.eye - pos).dot(lens.back);
                    if depth <= FRONT {
                        continue;
                    }
                    let full = l.alpha as f32;
                    let mm = depth * 1000.;
                    let alpha = alpha - full * mm / l.far.max(1) as f32 - full * l.near as f32 / mm;
                    if alpha < 1. {
                        continue;
                    }
                    puffs.push((depth, pos, alpha / 128., l, (usize::from(n) + i + 2) % 4));
                }
            }
        }
        puffs.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut out = Vec::with_capacity(4 * puffs.len());
        for (depth, pos, alpha, l, turn) in puffs {
            // The arena hides none of it. What is behind the fighters comes up
            // right behind them, and the rest before the lens, as large in the
            // picture as it was.
            let to = if depth > stand { (stand + 1.).min(depth) } else { FRONT };
            let near = to / depth;
            let pos = lens.eye + (pos - lens.eye) * near;
            let [w, h] = l.size.map(|s| s as f32 * 800. / 224. * half * near / 1000.);
            let (x, y) = (lens.right * w, lens.up * h);
            let flip = |on: bool| if on { (0.996, 0.004) } else { (0.004, 0.996) };
            let ((u0, u1), (v0, v1)) = (flip(turn < 2), flip(turn == 0 || turn == 3));
            let [r, g, b] = l.rgb.map(|c| c as f32 / 128.);
            let color = [r, g, b, alpha.min(1.)];
            let corners = [(pos - x - y, u0, v1), (pos + x - y, u1, v1), (pos + x + y, u1, v0), (pos - x + y, u0, v0)];
            out.extend(corners.map(|(pos, u, v)| Vertex {
                pos: pos.into(),
                uv: [u, v],
                color,
                material: [1.; 4],
                ..Default::default()
            }));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_vent_puffs_in_bursts() {
        let layer = Layer {
            kind: 7,
            grid: [1, 1],
            frames: 1,
            spread: [100; 3],
            alpha: [180, 20],
            size: [300; 2],
            lens: 200,
            count: 1,
            life: 110,
            weight: 11,
            speed: 150,
            aim: [18, 0],
            ..Default::default()
        };
        let vent = Vent { at: [0., 2.4, 0.], toward: [0., 1.], rest: [360, 255], gap: 3, count: 80, layer };
        let lens = flashes::Lens::new(Vec3::new(0., 1.4, 9.), Vec3::Y);
        let start = vent.start(7919, 3);
        let at = |t: u32| {
            let mut out = vec![];
            vent.draw(0, start + t, &lens, &mut out);
            out
        };
        assert_eq!(at(0).len(), 4);
        assert_eq!(at(108).len(), 4 * 37);
        assert!(at(350).is_empty());
        // Out of the wall and down, however the lens sees it.
        let late = at(300);
        assert!(!late.is_empty() && late.iter().all(|v| v.pos[2] > 0. && v.pos[1] < 2.4));
    }

    #[test]
    fn the_border_of_the_mist_is_clear() {
        let mut image = image::RgbaImage::from_pixel(32, 16, image::Rgba([200, 200, 200, 80]));
        soften(&mut image);
        let alpha = |x, y| image.get_pixel(x, y).0[3];
        assert_eq!(
            [alpha(0, 7), alpha(31, 7), alpha(9, 0), alpha(9, 15), alpha(4, 7), alpha(9, 7)],
            [0, 0, 0, 0, 40, 70]
        );
    }

    #[test]
    fn the_mist_stays_in_its_place_and_fades() {
        let bank = Bank {
            count: 5,
            period: 512,
            rgb: [180, 210, 255],
            alpha: 90,
            fade_in: 128,
            fade_out: 128,
            size: [900, 450],
            speed: [0, 12, 138],
            speed_var: [20, 22, 32],
            x: [-3500, 3500],
            y: [0, 0],
            z: [-8000, 4000],
            wave: [50, 150, 50],
            wave_period: 128,
            near: 1250,
            far: 30_000,
        };
        for n in 0..40 {
            for t in (0..1024).step_by(16) {
                let (at, alpha) = bank.at(1, n, t);
                assert!(at.x.abs() <= 3551. && (-8051. ..=4051.).contains(&at.z), "{at}");
                assert!((0. ..=90.).contains(&alpha), "{alpha}");
                // No jump but where it is clear.
                let next = bank.at(1, n, t + 1);
                assert!((next.1 - alpha).abs() < 1.5);
            }
        }
        // Its layers reach behind the fighters and before them.
        let mist = Mist { file: String::new(), place: Mat4::IDENTITY.to_cols_array(), step: 0.2, layers: vec![bank] };
        let (eye, target) = (Vec3::new(0., 1.4, 5.), Vec3::Y);
        let out = mist.draw(100, &flashes::Lens::new(eye, target), target, 0.36);
        let middle = |q: &[Vertex; 4]| (Vec3::from(q[0].pos) + Vec3::from(q[2].pos)) / 2.;
        let far: Vec<_> = out.as_chunks::<4>().0.iter().map(|q| middle(q).distance(eye)).collect();
        assert!(far.iter().any(|d| *d < 1.) && far.iter().any(|d| *d > 5.));
        // The near plane cuts none of it.
        let lens = flashes::Lens::new(eye, target);
        let depth = |v: &Vertex| (eye - Vec3::from(v.pos)).dot(lens.back);
        assert!(out.iter().all(|v| depth(v) > crate::view::borrowed::NEAR * 1.1));
    }
}
