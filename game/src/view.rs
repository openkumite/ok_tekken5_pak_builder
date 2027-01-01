//! One stage and up to two fighters, resident only while used.
//! Fighter vertices have up to four joint influences. Crowd members each
//! have their own skeleton, and share geometry in the original GLB.
#[path = "acting.rs"]
pub(crate) mod acting;
#[path = "batch.rs"]
mod batch;
#[path = "borrowed.rs"]
mod borrowed;
#[path = "brawl.rs"]
mod brawl;
#[path = "cloth.rs"]
pub(crate) mod cloth;
#[path = "cracks.rs"]
mod cracks;
#[path = "flashes.rs"]
mod flashes;
#[path = "flight.rs"]
pub(crate) mod flight;
#[path = "gaze.rs"]
pub(crate) mod gaze;
#[path = "herd.rs"]
mod herd;
#[path = "layers.rs"]
mod layers;
#[path = "mannequin.rs"]
mod mannequin;
#[path = "raid_view.rs"]
mod raid_view;
use flashes::Doing;
use flight::Flight;
pub use flight::own as flight_picture;
#[path = "scenery.rs"]
mod scenery;
#[path = "shade.rs"]
mod shade;
#[path = "sway.rs"]
mod sway;
#[path = "vapor.rs"]
mod vapor;
use crate::{Catalog, Page, Session, fight::Action, glb, mimic};
use crate::{
    book::Book,
    fight::{Phase, Player, ranked::Cut},
};
use anyhow::{Context, Result, anyhow, ensure};
pub use brawl::{Lens, group_lens};
use cloth::{Playback, Sample};
use glam::{Mat4, Quat, Vec2, Vec3};
use kumite_assets::console::formats::gltf_model::{self as model, ModelData, Track};
use kumite_sdk::{
    self as sdk,
    scene::{self, Filter, Light, Scene, Shadow, Surface, Vertex},
};
use ok_tekken5_converter::{helpers, math, motion, skeleton};
pub use raid_view::{raid_lens, raid_shows};
use scenery::State;
pub use scenery::Wear;
use std::sync::Arc;
pub use vapor::Vapor;

const PIRATES_COVE: &str = "arenas/06.glb";
const POLAR_PARADISE: &str = "arenas/10.glb";

fn vertical(horizontal: f32) -> f32 {
    2. * ((horizontal.to_radians() * 0.5).tan() * 0.75).atan()
}

// Keep the camera on the same side of the fight when the view crosses
// the ring. Clip foreground scenery up to the wall, stopping short of
// either fighter, and raise the eye gradually as the ring closes in.
fn wall_camera(f: &crate::fight::Fight, mid: Vec2, eye: Vec2) -> (f32, f32) {
    wall_lens(&f.data, f.arena, &f.players.map(|p| p.pos), mid, eye)
}
fn wall_lens(data: &crate::book::Combat, arena: usize, fighters: &[Vec2], mid: Vec2, eye: Vec2) -> (f32, f32) {
    let ray = eye - mid;
    let d = ray.length();
    let toward = ray.normalize_or_zero();
    let mut exit = f32::INFINITY;
    let solid = data.solid.get(arena).map_or(&[][..], Vec::as_slice);
    if !solid.is_empty() {
        exit = borrowed::exit(solid, &[&[mid], fighters].concat(), ray);
    }
    for w in data.arenas[arena].iter().filter(|_| solid.is_empty()) {
        let n = Vec2::from(w.normal);
        let outward = -toward.dot(n);
        if outward > 0.001 {
            exit = exit.min((mid - Vec2::from(w.a)).dot(n) / outward);
        }
    }
    let front = fighters.iter().map(|p| (*p - mid).dot(toward)).fold(0., f32::max);
    // The Cove gate and stacked crates project into the ring. Clip only
    // the foreground at the lens, never an entire object at the fighters'
    // midpoint. Keep the camera rise tied to the actual collision wall.
    let clearance = if arena == 6 { 1.25 } else { 0.25 * smooth(d - exit) };
    let near = (d - exit + clearance).min(d - front - 1.15).max(0.04);
    (near, 0.72 * smooth((d - exit) / d.max(0.1)))
}

// The angle of the lens over the height, and how far it stands from the middle
// of two fighters.
fn reach(f: &crate::fight::Fight, aspect: f32, fighting: bool) -> (f32, f32) {
    let ((mid, distance), screen) = (f.framing(), f.screen_axis());
    // Convert the USA camera's horizontal angle at 4:3
    // to the vertical field of view used by OpenKumite.
    let mut fov = vertical(if fighting { crate::fight::FIGHT_FOV } else { 42.2 });
    if fighting && aspect < 4. / 3. {
        fov = 2. * ((fov * 0.5).tan() * (4. / 3.) / aspect.max(0.01)).atan();
    }
    let half_width = (fov * 0.5).tan() * aspect.max(0.25);
    let fit = f.players.iter().map(|p| {
        let delta = p.pos - mid;
        let margin = if fighting { 0.20 } else { 0.8 };
        delta.dot(screen.perp()) + (delta.dot(screen).abs() + margin) / half_width
    });
    // Keep both ears and feet inside the frame in bear
    // matchups, including the landing of the round crane.
    let minimum = if f.players.iter().any(|p| matches!(p.fighter, 12 | 13)) { 5.12 } else { 4.10 };
    let desired = if fighting { f.camera().0 } else { 4.10 + 0.66 * (distance - 1.).max(0.) };
    (fov, fit.fold(0., f32::max).max(desired).max(minimum))
}

struct Shot {
    d: f32,
    height: f32,
    fov: f32,
    elevation: f32,
    level: f32,
}
impl Shot {
    fn grapple(&mut self, f: &crate::fight::Fight) {
        let Some(pair) = f.pair else { return };
        let distance = f.framing().1;
        let book = f.book(pair.attacker);
        let grab = &book.throws[pair.hand];
        let frame = f.players[pair.attacker].frame;
        let index = usize::from(frame);
        let frames = grab.path.len().max(1);
        let t = f32::from(frame) / frames as f32;
        let weight = smooth(f32::from(frame) / 10.) * smooth(frames.saturating_sub(index) as f32 / 14.);
        if let Some(receiver) = grab.victim.get(index) {
            let hips = (receiver[0][1] + receiver[1][1]) * 0.001;
            let rise = (hips - 1.04).max(0.) * 0.48;
            self.height += weight * (1. + rise - self.height);
            self.level = weight;
            self.d += weight * (4.2 + (distance - 1.8).max(0.) * 0.85 + rise * 1.3 - self.d);
            // The throw camera in the 4:3 recording holds about
            // 42 horizontal degrees and follows the hips level.
            self.fov += weight * (vertical(42.2) - self.fov);
        }
        if let Some(slot) = book.positional.iter().position(|&h| h == Some(pair.hand)) {
            let arc = (t * std::f32::consts::PI).sin().powi(2);
            self.elevation = arc * if slot == 0 { 0.46 } else { 1.03 };
            self.d -= 0.29 * arc;
            self.height -= 0.20 * arc;
        }
    }
}

fn jolt(f: &crate::fight::Fight) -> f32 {
    let hit = f.impact.filter(|h| !h.blocked && h.age < 7);
    hit.map_or(0., |h| 0.035 * (h.age as f32 * 2.1).sin() * (1. - h.age as f32 / 7.)) + scenery::shake(f)
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

pub(crate) fn read(file: &str) -> Result<Vec<u8>> {
    sdk::file(&format!("assets/{file}")).with_context(|| format!("Missing {file}"))
}

/// `len` bytes of a file from `at` on.
pub(crate) fn read_part(file: &str, at: u64, len: u32) -> Result<Vec<u8>> {
    sdk::file_part(&format!("assets/{file}"), at, len).with_context(|| format!("Missing {file}"))
}

// Keep the impact materials outside the five model slots.
const IMPACT: u32 = 5 * 4096;
/// The sprites of a hit, towards the camera, and which picture of the bank they show.
pub fn burst(eye: Vec3, target: Vec3, hit: crate::fight::Impact, knockout: bool) -> (u32, Vec<Vertex>) {
    let age = f32::from(hit.age);
    let spray = !hit.blocked && !knockout;
    let radius = if spray {
        0.13 + (0.019 + 0.006 * smooth((hit.drift.length() - 0.038) * 110.)) * age.min(19.)
    } else if hit.blocked {
        0.34
    } else {
        0.22 + 0.073 * age.min(5.)
    };
    let normal = (eye - target).normalize();
    let right = Vec3::Y.cross(normal).normalize();
    let up = normal.cross(right);
    // Put the effect just in front of the contact, clear of the fist.
    let point = if spray { hit.point + hit.drift * age } else { hit.point };
    let center = Vec3::new(point.x, hit.height, point.y) + normal * 0.32;
    let alpha = if spray { 1. - smooth((age - 18.) / 6.) } else { (1. - (age / 15.).powi(2)).max(0.) };
    let color = if hit.blocked { [0.77, 0.91, 1., alpha] } else { [1.25, 1.17, 0.68, alpha] };
    let mut vertices = Vec::with_capacity(if knockout { 12 } else { 6 });
    let mut sprite = |radius: f32, color, v0: f32, v1: f32| {
        let vertex = |x: f32, y: f32| Vertex {
            pos: (center + (right * x + up * y) * radius).into(),
            uv: [0.5 + 0.499 * x, if y > 0. { v0 } else { v1 }],
            color,
            ..Default::default()
        };
        let [a, b, c, d] = [vertex(-1., -1.), vertex(1., -1.), vertex(1., 1.), vertex(-1., 1.)];
        vertices.extend_from_slice(&[a, b, c, a, c, d]);
    };
    let texture = if knockout {
        // The core expands through the spray on the finishing hit.
        sprite(radius, color, 0.002, 0.498);
        if age < 10. {
            sprite(0.68, [1.5, 2.35, 1.9, alpha], 0.502, 0.998);
        }
        34 + u32::from(hit.age.min(14))
    } else {
        sprite(radius, color, 0.002, 0.998);
        // The red burst grows for about twenty frames. Play the last
        // four scattered frames at full speed as it dissipates.
        if hit.blocked {
            17 + u32::from(hit.age.min(15))
        } else {
            u32::from(if hit.age < 22 { hit.age / 2 } else { hit.age - 10 }.min(15))
        }
    };
    (texture, vertices)
}
fn sparks(scene: &mut Scene, hit: crate::fight::Impact, knockout: bool) {
    let (picture, vertices) = burst(scene.eye.into(), scene.target.into(), hit, knockout);
    scene.sparks = Some((IMPACT + picture, bytemuck::cast_slice(&vertices).to_vec()));
    let age = f32::from(hit.age);
    // OpenKumite consumes (light color, world position), in that order.
    let light = if hit.blocked {
        [0.3, 0.6, 1.]
    } else if knockout {
        [1.28, 0.59, 1.12]
    } else {
        [1.1, 0.49, 0.18]
    };
    scene.flash_radius = 0.45;
    scene.flash = Some((light.map(|c| c * (1. - age / 15.).max(0.)), [hit.point.x, hit.height, hit.point.y]));
}

// Approximate the soft edges of the interlaced display on the small
// gauge sprites once at upload. Filter in premultiplied alpha so transparent
// texels do not leave a dark fringe around the clock or the player names.
fn gauge_texture(slot: u32, mut image: image::RgbaImage) -> image::RgbaImage {
    // The red overlay has a blue pedestal in the captured signal. The gold
    // fill meets the silver bevel on two half-covered scanlines.
    if slot == 12 {
        for pixel in image.pixels_mut() {
            pixel[2] = pixel[2].saturating_add(32);
        }
    } else if slot == 13 {
        for (_, y, pixel) in image.enumerate_pixels_mut() {
            if matches!(y, 3 | 19) {
                let bevel = if y == 3 { 218 } else { 76 };
                for c in &mut pixel.0[..3] {
                    *c = u8::midpoint(*c, bevel);
                }
            }
        }
    }
    let (w, h) = image.dimensions();
    image::RgbaImage::from_fn(w, h, |x, y| {
        let mut color = [0u32; 3];
        let mut alpha = 0;
        for (dy, wy) in [(-1, 1), (0, 3), (1, 1)] {
            for (dx, wx) in [(-1, 1), (0, 3), (1, 1)] {
                let pixel =
                    image.get_pixel(x.saturating_add_signed(dx).min(w - 1), y.saturating_add_signed(dy).min(h - 1));
                let a = u32::from(pixel[3]) * wx * wy;
                alpha += a;
                for i in 0..3 {
                    color[i] += u32::from(pixel[i]) * a;
                }
            }
        }
        let [r, g, b] = color.map(|c| ((c + alpha / 2) / alpha.max(1)) as u8);
        image::Rgba([r, g, b, ((alpha + 12) / 25) as u8])
    })
}

pub fn picture(id: u32, file: &str) -> Result<()> {
    let img = image::load_from_memory_with_format(&read(file)?, image::ImageFormat::Png)?.into_rgba8();
    ensure!(sdk::texture(id, [img.width(), img.height()], true, &img), "Cannot load {file}");
    Ok(())
}

pub fn portraits(data: &Catalog) -> Result<()> {
    if let Some(within) = &data.within {
        for hud in &within.hud {
            let img = image::load_from_memory_with_format(&read(&hud.file)?, image::ImageFormat::Png)?.into_rgba8();
            ensure!(
                hud.slot < 50 && sdk::texture(crate::ui::WITHIN + hud.slot, [img.width(), img.height()], true, &img),
                "Cannot load {}",
                hud.file
            );
        }
    }
    for slot in 0..=32 {
        let file = format!("t5/textures/0017_{slot:02}.png");
        let img = image::load_from_memory_with_format(&read(&file)?, image::ImageFormat::Png)?.into_rgba8();
        // The engine accepts one additive texture per frame. Place the
        // impact and the ring from bank 17 on the same sheet for KOs.
        if slot < 15 {
            let ring = format!("t5/textures/0017_{:02}.png", 34 + (slot / 2 + 5).min(9));
            let ring = image::load_from_memory_with_format(&read(&ring)?, image::ImageFormat::Png)?.into_rgba8();
            let (w, h) = img.dimensions();
            ensure!(ring.dimensions() == (w, h), "unexpected impact texture size");
            let mut sheet = image::RgbaImage::new(w, h * 2);
            image::imageops::replace(&mut sheet, &img, 0, 0);
            image::imageops::replace(&mut sheet, &ring, 0, i64::from(h));
            ensure!(scene::material(IMPACT + 34 + slot, [w, h * 2], Filter::Smooth, &sheet), "Cannot load KO effect");
        }
        ensure!(
            scene::material(IMPACT + slot, [img.width(), img.height()], Filter::Smooth, &img),
            "Cannot load {file}"
        );
    }
    // The same red glow is used for high, middle and low contact labels.
    let glow =
        image::load_from_memory_with_format(&read("t5/textures/0017_16.png")?, image::ImageFormat::Png)?.into_rgba8();
    for kind in 0..3 {
        let mut img = glow.clone();
        for pixel in img.pixels_mut() {
            let [r, g, b, a] = pixel.0;
            let strength = r.saturating_mul(5);
            let a = a.min(strength);
            pixel.0 = match kind {
                0 => [strength, g, b, a],
                1 => [strength, strength, b, a],
                _ => [b, g, strength, a],
            };
        }
        ensure!(
            sdk::texture(crate::ui::LEVEL + 4 + kind, [img.width(), img.height()], true, &img),
            "Cannot load hit label"
        );
    }
    for (id, file) in [
        (crate::ui::VS, "t5/textures/0186_04.png"),
        (crate::ui::VS + 1, "t5/textures/0186_03.png"),
        (crate::ui::FONT + 1, "t5/textures/0012_00.png"),
        (crate::ui::FONT + 2, "t5/textures/0012_01.png"),
        (crate::ui::FONT, "t5/textures/0012_02.png"),
        (crate::ui::TITLE + 2, "t5/textures/0072_03.png"),
        (crate::ui::VERSUS, "t5/textures/1236_00.png"),
        (crate::ui::TEAM, "t5/textures/1237_00.png"),
        (crate::ui::EDDY, "t5/textures/0075_45.png"),
        (crate::ui::PANDA, "t5/textures/0075_46.png"),
        (crate::ui::TITLE, "t5/textures/0072_10.png"),
        (crate::ui::TITLE + 3, "t5/textures/0072_07.png"),
        (crate::ui::BACK, "t5/textures/0073_26.png"),
    ] {
        let mut img = image::load_from_memory_with_format(&read(file)?, image::ImageFormat::Png)?.into_rgba8();
        if id == crate::ui::TITLE + 3 {
            ensure!(img.width() >= 640 && img.height() >= 282, "invalid ranking logo");
            img = image::imageops::crop_imm(&img, 0, 60, 640, 222).to_image();
            for pixel in img.pixels_mut() {
                let [r, g, b, _] = pixel.0;
                pixel[3] = r.max(g).max(b).saturating_sub(28).saturating_mul(6);
            }
        }
        ensure!(sdk::texture(id, [img.width(), img.height()], true, &img), "Cannot load {file}");
    }
    for (bank, base, slots) in [
        (17, crate::ui::LEVEL - 113, 113..117),
        (1231, crate::ui::HUD, 0..55),
        (1231, crate::ui::HUD, 61..73),
        (1230, crate::ui::ROUND, 0..100),
        (81, crate::ui::SELECT, 1..128),
        (1232, crate::ui::PAUSE, 0..1),
        (77, crate::ui::PAD, 3..15),
        (78, crate::ui::BOARD, 0..24),
        (78, crate::ui::BOARD, 69..70),
        (1233, crate::ui::LIST, 0..1),
        (73, crate::ui::MODE, 2..6),
        (79, crate::ui::ARENA, 1..14),
        (1235, crate::ui::BADGE, 60..72),
        (1234, crate::ui::TRAIN, 0..6),
        (1233, crate::ui::STRIP, 0..9),
    ] {
        for slot in slots {
            let file = format!("t5/textures/{bank:04}_{slot:02}.png");
            let mut img = image::load_from_memory_with_format(&read(&file)?, image::ImageFormat::Png)?.into_rgba8();
            if bank == 78 && matches!(slot, 21 | 22) {
                // Recolor the warm glow around the white lettering.
                for pixel in img.pixels_mut() {
                    let [r, g, b, a] = pixel.0;
                    pixel.0 =
                        if slot == 21 { [b, g.saturating_add((r.saturating_sub(g)) / 2), r, a] } else { [g, r, b, a] };
                }
            }
            if bank == 1231 {
                img = gauge_texture(slot, img);
            }
            // The arena lamps are additive on the PS2. The UI draws straight
            // alpha, so convert their black background to transparent pixels.
            if (bank == 79 && matches!(slot, 3 | 7 | 8 | 12)) || (bank == 1230 && matches!(slot, 0..=2 | 10)) {
                for pixel in img.pixels_mut() {
                    let [r, g, b, _] = pixel.0;
                    let strength = r.max(g).max(b);
                    if strength != 0 {
                        for channel in &mut pixel.0[..3] {
                            *channel = (u16::from(*channel) * 255 / u16::from(strength)) as u8;
                        }
                    }
                    pixel.0[3] = strength;
                }
            }
            ensure!(sdk::texture(base + slot, [img.width(), img.height()], true, &img), "Cannot load {file}");
        }
    }
    flight::load(data.guests.as_ref().map_or(&[], |g| &g.flights))?;
    if let Some(g) = &data.guests {
        let plates = [&g.names, &g.wins].map(|list| list.iter().map(|p| &p.file));
        let [names, wins] = plates;
        for (k, file) in g.faces.iter().enumerate() {
            picture(crate::ui::GUEST + k as u32, file)?;
        }
        for (kind, list) in [names, wins].into_iter().enumerate() {
            for (k, file) in list.enumerate() {
                picture(crate::ui::GUEST + 10 + 10 * kind as u32 + k as u32, file)?;
            }
        }
    }
    let other = data.guests.as_ref().and_then(|g| g.other.as_ref());
    if let Some(o) = other {
        for (kind, p) in [&o.name, &o.win].into_iter().enumerate() {
            picture(crate::ui::GUEST + 10 + 10 * kind as u32 + crate::GUESTS as u32, &p.file)?;
        }
    }
    let first = data.roster.iter().map(|p| p.first).enumerate();
    for (i, costume) in first.chain(other.map(|o| (crate::OTHER, o.costume))) {
        if let Some(file) = &data.fighters[costume].portrait {
            let img = image::load_from_memory_with_format(&read(file)?, image::ImageFormat::Png)?.into_rgba8();
            ensure!(sdk::texture(i as u32, [img.width(), img.height()], true, &img), "Cannot load {file}");
        }
    }
    Ok(())
}

fn apply_palette(map: &crate::book::Swatch, shades: [u8; 3], rgba: &mut [u8]) -> Result<()> {
    let &shade = shades.get(usize::from(map.group)).context("unknown costume color group")?;
    ensure!(shade <= 8 && map.default <= 8, "invalid costume color");
    if shade == map.default {
        return Ok(());
    }
    let slot = usize::from(shade - u8::from(shade > map.default));
    let palette = map.colors.as_chunks::<256>().0.get(slot).context("missing costume colors")?;
    ensure!(rgba.len().is_multiple_of(4) && map.indices.len() == rgba.len() / 4, "invalid costume index map");
    for (pixel, &index) in rgba.as_chunks_mut::<4>().0.iter_mut().zip(&map.indices) {
        *pixel = palette[usize::from(index)];
    }
    Ok(())
}

pub struct Part {
    id: u32,
    node: usize,
    /// Index of its picture in the model.
    pub image: usize,
    pub surface: Surface,
    pub dynamic: bool,
    /// Its vertices are others than those of the last picture.
    pub moved: bool,
    // A dynamic mesh has one source index per uploaded vertex.
    pub source: Vec<usize>,
    pub vertices: Vec<Vertex>,
    scroll: Vec2,
    layer: layers::Layer,
    skin: Option<usize>,
    local: Option<Mat4>,
    film: bool,
    plant: bool,
    // Centre of an above-ground scenery part. The camera can move
    // outside the ring, leaving fences and pillars in the foreground.
    obstacle: Option<Vec2>,
    pub(crate) state: State,
    // The engine has them. An actor's stay for its shadow on the floor sheets.
    pub indices: Vec<u32>,
    // The level triangles of a translucent mesh at the fighters' feet.
    sheet: Vec<[shade::Corner; 3]>,
    // How a door or a flying piece is moved in the vertices now.
    pose: Mat4,
    away: bool,
    // A crowd member got its first pose.
    posed: bool,
    rules: borrowed::Rules,
    // How a stream carries it.
    flow: Vec<[f32; 3]>,
    veil: Option<borrowed::Veil>,
    // The first vertex of its mesh in the file.
    first: usize,
    // Where a still part is, and the batch that draws it.
    ball: Option<batch::Ball>,
    batch: Option<usize>,
    // The nodes of an actor's joined vertices, to hide a garment.
    owners: Vec<usize>,
}

impl Part {
    /// It moves, or is not always seen.
    pub fn changes(&self) -> bool {
        self.dynamic || self.film || self.obstacle.is_some()
    }
}

/// Where the camera looks at an arena from: from `toward` the point `mid` between the fighters.
#[derive(Clone, Copy)]
pub struct Front {
    pub mid: Vec2,
    pub toward: Vec2,
    /// Leaves out what stands farther than this before them.
    pub open: Option<f32>,
}

/// A picture and how it is sampled.
pub struct Picture {
    pub index: usize,
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
    pub filter: Filter,
}

pub(crate) struct BattlePose<'a> {
    pub receiving: bool,
    pub slot: u16,
    pub frame: u16,
    pub looped: bool,
    pub victim: Option<&'a [motion::Frame]>,
    pub acting: &'a acting::Acting,
    /// The clip of somebody else, whose moves these are.
    pub copied: Option<&'a model::Clip>,
}

struct Shared {
    slot: u16,
    frames: Vec<motion::Frame>,
    rig: Vec<skeleton::Bone>,
    scale: f32,
}

#[derive(Clone, PartialEq, Eq)]
enum PoseId {
    Battle(u16),
    Within(std::sync::Arc<str>),
}

#[derive(Clone)]
struct Blend {
    frame: u16,
    cinematic: bool,
    slot: PoseId,
    // Turn and place of each node. Replays copy this on every tick.
    from: Vec<(Quat, Vec3)>,
    current: Vec<(Quat, Vec3)>,
}

#[cfg(test)]
impl Blend {
    fn globals(&self, data: &ModelData) -> Vec<Mat4> {
        let mut nodes = data.nodes.clone();
        for (n, &(r, t)) in nodes.iter_mut().zip(&self.current) {
            (n.r, n.t) = (r, t);
        }
        model::rest_globals(&nodes)
    }
}

/// What a fighter's pose carries over from one tick to the next.
#[derive(Clone, Default)]
pub(crate) struct Poser {
    shared: Option<Arc<Shared>>,
    blend: Option<Blend>,
    cloth: Option<cloth::Simulation>,
    sway: Option<sway::Simulation>,
    facing: Vec2,
    pub gaze: gaze::Tracker,
}

pub struct Model {
    shades: Option<[u8; 3]>,
    poser: Poser,
    // Whose motions this fighter copies.
    moves: Option<mimic::Moves>,
    shine: Vec<[f32; 4]>,
    file: String,
    pub data: ModelData,
    pub parts: Vec<Part>,
    pub pictures: Vec<Picture>,
    batches: Vec<batch::Batch>,
    materials: Vec<u32>,
    skins: Vec<Vec<(usize, Mat4)>>,
    herd: herd::Herd,
    /// Half the distance between the fighters.
    pub half: f32,
    heaps: scenery::Heaps,
    // Where the doors of a Tekken Force stage are. None: broken.
    doors: Vec<Option<Mat4>>,
    // The lens of the next picture, if nothing moves it after the arena.
    sight: Option<batch::Sight>,
    // How much more the picture shows on each side than the original.
    wide: f32,
    // Moving parts with a sound: the name, the node, and where it is now.
    beacons: Vec<(String, usize, Vec3)>,
}
impl Drop for Model {
    fn drop(&mut self) {
        // The engine never got it.
        if self.materials.is_empty() {
            return;
        }
        for part in &self.parts {
            scene::mesh(part.id, 0, Surface::Scenery, false, &[], &[]);
        }
        for b in &self.batches {
            scene::mesh(b.id, 0, Surface::Scenery, false, &[], &[]);
        }
        for &id in &self.materials {
            scene::material(id, [0, 0], Filter::Smooth, &[]);
        }
    }
}

pub(crate) fn place(data: &ModelData, mut bones: Vec<Mat4>, pos: Vec2, facing: Vec2) -> Result<Vec<Mat4>> {
    // Remove root travel in the fight plane. Simulation controls spacing.
    let hip = (*bones.first().context("missing hips")? * data.inverse_bind[0].inverse()).w_axis;
    let place = Mat4::from_translation(Vec3::new(pos.x, 0., pos.y))
        * Mat4::from_rotation_y(facing.x.atan2(facing.y))
        * Mat4::from_translation(Vec3::new(-hip.x, 0., -hip.z));
    for bone in &mut bones {
        *bone = place * *bone;
    }
    Ok(bones)
}

impl Poser {
    fn sample_clip(data: &ModelData, nodes: &mut [model::Node], name: &str, frame: u32, looped: bool) -> Result<()> {
        Self::sample(data.clips.get(name).with_context(|| format!("Missing {name}"))?, nodes, frame, looped);
        Ok(())
    }
    fn sample(c: &model::Clip, nodes: &mut [model::Node], frame: u32, looped: bool) {
        let t = frame as f32 / 60.;
        let t = if looped && c.duration > 0. { t % c.duration } else { t.min(c.duration) };
        for ch in &c.channels {
            let (a, b, f) = model::sample_index(&ch.times, t);
            let n = &mut nodes[ch.node];
            match &ch.track {
                Track::T(v) => n.t = v[a].lerp(v[b], f),
                Track::R(v) => n.r = v[a].slerp(v[b], f),
                Track::S(v) => n.s = v[a].lerp(v[b], f),
            }
        }
    }

    fn within(
        &mut self,
        data: &ModelData,
        body: &crate::within::Body,
        who: &crate::book::Brawler,
    ) -> Result<Vec<Mat4>> {
        let (name, tick, looped) = body.motion(who);
        let mut nodes = data.nodes.clone();
        Self::sample_clip(data, &mut nodes, name, tick, looped)?;
        // Jump11 carries the jump in its hip channel. Remove the gameplay
        // displacement before crossfading into an aerial attack, then add
        // it once to the placed skeleton, including on the landing tick.
        if name == "naco_jump11" {
            let root = data.joints[2];
            nodes[root].t.y -= body.authored() * 1000.;
        }
        // These fall by themselves too.
        if matches!(name, "naco_jump22" | "naco_rakka") {
            nodes[data.joints[2]].t.y = 1000.;
        }
        let receiving = matches!(name, "Tco_y_kao100" | "Tco_y_hara" | "naco_gurd2hm");
        let bones = self.finish_pose(
            data,
            nodes,
            PoseId::Within(name.into()),
            body.frame.min(u16::MAX as u32) as u16,
            looped,
            receiving,
            false,
        );
        let mut bones = self.place(data, bones, body.flat(), body.facing)?;
        for m in &mut bones {
            m.w_axis.y += body.pos.y;
        }
        Ok(bones)
    }

    // The common motions have no copies in the costume GLBs. Decode one
    // clip on demand, then apply its local rotations to this fighter's rig.
    pub fn battle(&mut self, data: &ModelData, book: &Book, common: &[u8], pose: BattlePose<'_>) -> Result<Vec<Mat4>> {
        let BattlePose { slot, frame, looped, victim, acting, receiving, copied } = pose;
        let mut nodes = data.nodes.clone();
        if slot & 0x8000 != 0 || victim.is_some() {
            if self.shared.as_ref().is_none_or(|c| c.slot != slot) {
                let bank = motion::Bank::parse(common)?;
                let frames = if victim.is_some() {
                    vec![]
                } else {
                    let offset = bank.offsets.get((slot & 0x7fff) as usize).context("unknown common motion")?;
                    bank.decode(*offset)?
                };
                self.shared = Some(Arc::new(Shared {
                    slot,
                    frames,
                    rig: skeleton::parse(&book.skeleton)?,
                    scale: skeleton::scale(&book.skeleton)?,
                }));
            }
            let c = self.shared.as_ref().context("missing shared clip")?;
            let frames = victim.unwrap_or(&c.frames);
            let count = frames.len();
            let i = if looped { usize::from(frame) % count } else { usize::from(frame).min(count - 1) };
            let (place, mut rot) = motion::pose(&frames[i], c.scale);
            // The guests have none. Their further bones are clothes and hair.
            if book.helpers != [0.; 5] {
                rot.extend(helpers::turns_for(&c.rig, &rot, &book.helpers));
            }
            for (j, r) in rot {
                if let Some(&k) = data.joints.get(j) {
                    nodes[k].r = Quat::from_array(math::quat(r)).normalize();
                }
            }
            nodes[data.joints[0]].t = place.into();
        } else if let Some(clip) = copied {
            Self::sample(clip, &mut nodes, u32::from(frame), looped);
        } else {
            let name = format!("a_{slot:04}");
            Self::sample_clip(data, &mut nodes, &name, u32::from(frame), looped)?;
        }
        if acting.shot.is_some() {
            // Body export stores forward travel with the opposite sign.
            // Cinematics use the unmodified stage-space root and lens.
            nodes[data.joints[0]].t.z *= -1.;
        }
        acting.apply(&mut nodes, &data.joints);
        Ok(self.finish_pose(data, nodes, PoseId::Battle(slot), frame, looped, receiving, acting.shot.is_some()))
    }

    #[allow(clippy::too_many_arguments)]
    fn finish_pose(
        &mut self,
        data: &ModelData,
        mut nodes: Vec<model::Node>,
        slot: PoseId,
        frame: u16,
        looped: bool,
        receiving: bool,
        cinematic: bool,
    ) -> Vec<Mat4> {
        // Blend joint-local poses before skinning so a switch never shortens
        // a limb. During hit stop, repeated draws use the same source pose.
        let history = self.blend.get_or_insert_with(|| Blend {
            frame,
            slot: slot.clone(),
            cinematic,
            from: vec![],
            current: vec![],
        });
        if cinematic || history.cinematic {
            // A hard cut has no transition from the previous camera pose.
            history.from.clear();
            history.slot = slot;
            history.cinematic = cinematic;
        } else if history.slot != slot || (!looped && frame < history.frame) {
            // Two consecutive impacts may restart the same reaction clip.
            history.from = std::mem::take(&mut history.current);
            history.slot = slot;
        }
        history.frame = frame;
        if frame < 4 {
            // The impact tick already held the previous pose. Apply
            // the receiving hip height immediately and let the limbs
            // reach the flinch over the first two ticks.
            let t = ((frame + 1) as f32 * if receiving { 0.5 } else { 0.2 }).min(1.);
            for (i, (n, prev)) in nodes.iter_mut().zip(&history.from).enumerate() {
                n.r = prev.0.slerp(n.r, t);
                if !receiving || i != data.joints[0] {
                    n.t = prev.1.lerp(n.t, t);
                }
            }
        }
        history.current = nodes.iter().map(|n| (n.r, n.t)).collect();
        let globals = model::rest_globals(&nodes);
        data.joints.iter().zip(&data.inverse_bind).map(|(&j, ib)| globals[j] * *ib).collect()
    }
    pub fn place(&mut self, data: &ModelData, bones: Vec<Mat4>, pos: Vec2, facing: Vec2) -> Result<Vec<Mat4>> {
        self.facing = facing;
        place(data, bones, pos, facing)
    }
    /// Everything went this far over the floor.
    pub fn shift(&mut self, by: Vec3) {
        if let Some(cloth) = &mut self.cloth {
            cloth.shift(by * 1000.);
        }
    }
    pub fn drape(
        &mut self,
        data: &ModelData,
        costume: &crate::Costume,
        bones: &mut [Mat4],
        sample: Sample,
        playback: Playback,
    ) -> Result<()> {
        if let Some(rig) = &costume.cloth {
            if self.cloth.is_none() {
                self.cloth = Some(cloth::Simulation::new(rig, data)?);
            }
            if let Some(sim) = &mut self.cloth {
                sim.apply(rig, data, bones, sample, playback);
            }
        }
        if let Some(rig) = &costume.loose {
            if self.sway.is_none() {
                self.sway = Some(sway::Simulation::new(rig, data)?);
            }
            if let Some(sim) = &mut self.sway {
                sim.apply(rig, data, bones, sample, self.facing);
            }
        }
        Ok(())
    }
}

// Blend the bones first and move the vertex once. Plain lanes of four let the
// compiler use vectors.
fn skin(vertices: &mut [Vertex], source: &[usize], data: &ModelData, bones: &[Mat4]) -> Result<()> {
    let bones: Vec<[[f32; 4]; 4]> = bones.iter().map(Mat4::to_cols_array_2d).collect();
    for (out, &i) in vertices.iter_mut().zip(source) {
        let v = &data.vertices[i];
        let mut m = [[0_f32; 4]; 4];
        for (j, w) in v.joints.into_iter().zip(v.weights) {
            if w > 0. {
                let bone = bones.get(j as usize).context("joint outside the skeleton")?;
                for (sum, column) in m.iter_mut().zip(bone) {
                    for k in 0..4 {
                        sum[k] += column[k] * w;
                    }
                }
            }
        }
        let turn =
            |[x, y, z]: [f32; 3]| -> [f32; 4] { std::array::from_fn(|k| m[0][k] * x + m[1][k] * y + m[2][k] * z) };
        let ([x, y, z, _], n) = (turn(v.pos), turn(v.normal));
        out.pos = [x + m[3][0], y + m[3][1], z + m[3][2]];
        // The square root of `std` is one instruction. That of `glam` here is not.
        let long = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        let k = if long > 1e-20 { 1. / long } else { 0. };
        out.normal = [n[0] * k, n[1] * k, n[2] * k, 0.];
    }
    Ok(())
}

// A shiny surface shows the part of its picture that lies between the way it
// faces and the way to the lens.
fn reflect(vertices: &mut [Vertex], source: &[usize], data: &ModelData, shine: &[[f32; 4]], eye: Vec3, target: Vec3) {
    let ahead = (target - eye).normalize_or(Vec3::NEG_Z);
    let right = ahead.cross(Vec3::Y).normalize_or(Vec3::X);
    let up = right.cross(ahead);
    for (out, &i) in vertices.iter_mut().zip(source) {
        let uv = data.vertices[i].uv;
        let Some([u, v, w, h]) = shine.iter().find(|s| s[..2] == uv) else { continue };
        let [x, y, z, _] = out.normal;
        let half = (eye - Vec3::from(out.pos)).normalize_or_zero() + Vec3::new(x, y, z);
        // Not onto the pictures around it.
        let at = |a: f32| (0.5 + 0.5 * a).clamp(0.02, 0.98);
        out.uv = [u + w * at(half.dot(right)), v + h * at(-half.dot(up))];
    }
}

// Pieces of a fighter with the same texture.
fn garments(m: &ModelData) -> Result<Vec<Vec<usize>>> {
    let points: Vec<_> = m.vertices.iter().map(|v| Vec3::from(v.pos)).collect();
    let mut pieces = Vec::with_capacity(m.prims.len());
    for p in &m.prims {
        let start = p.first_index as usize;
        let ix = m.indices.get(start..start + p.count as usize).context("bad triangle list")?;
        ensure!(ix.iter().all(|i| (*i as usize) < points.len()), "bad vertex");
        pieces.push((p.texture, batch::Shape::new(&points, ix)));
    }
    Ok(batch::plan(&pieces))
}

type Piece = (usize, (Option<(usize, Option<i32>)>, batch::Shape), Vec<Vertex>, Vec<u32>);

// The vertices of some primitives, their triangles and, for several, the
// node of each vertex.
fn gather(m: &ModelData, prims: &[usize]) -> Result<(Vec<usize>, Vec<u32>, Vec<usize>)> {
    let (mut source, mut indices, mut owners) = (Vec::new(), Vec::new(), Vec::new());
    for &k in prims {
        let p = &m.prims[k];
        let start = p.first_index as usize;
        let ix = m.indices.get(start..start + p.count as usize).context("bad triangle list")?;
        let lo = *ix.iter().min().context("empty primitive")?;
        let hi = *ix.iter().max().context("empty primitive")? as usize;
        ensure!(hi < m.vertices.len(), "bad vertex");
        let first = source.len() as u32;
        source.extend(lo as usize..=hi);
        indices.extend(ix.iter().map(|i| i - lo + first));
        if prims.len() > 1 {
            owners.resize(source.len(), p.node as usize);
        }
    }
    Ok((source, indices, owners))
}

impl Model {
    fn load(file: &str, slot: usize, outfit: Option<([u8; 3], &str)>) -> Result<Self> {
        Self::load_with(file, slot, outfit, &[], &[])
    }
    fn load_with(
        file: &str,
        slot: usize,
        outfit: Outfit,
        props: &[crate::book::Prop],
        doors: &[Vec<u16>],
    ) -> Result<Self> {
        let mut maps = Vec::<crate::book::Swatch>::new();
        if let Some((_, path)) = outfit {
            let bytes = read(path)?;
            maps = postcard::from_bytes(bytes.strip_prefix(b"T5CL").context("bad palette file")?)?;
        }
        let outfit = outfit.map(|v| (v.0, &maps[..]));
        let actor = !matches!(slot, 0 | ITEMS);
        let mut this = Self::parse(read(file)?, file, actor, outfit, props, doors)?;
        // The soldiers of Tekken Force share motions of their own.
        let bare = matches!(slot, 0 | 3 | ITEMS) || file.starts_with("t4/force/");
        ensure!(bare || !this.data.clips.is_empty(), "Incomplete fighter {file}");
        this.send(slot as u32 * 4096)?;
        Ok(this)
    }

    /// Reads a model of the pak. `actor`: a fighter or an item one wears, not an arena.
    pub(crate) fn parse(
        mut bytes: Vec<u8>,
        file: &str,
        actor: bool,
        outfit: Option<([u8; 3], &[crate::book::Swatch])>,
        props: &[crate::book::Prop],
        doors: &[Vec<u16>],
    ) -> Result<Self> {
        let info = glb::prepare(&mut bytes)?;
        let data = ModelData::from_glb(&bytes).map_err(|e| anyhow!("{file}: {e}"))?;
        drop(bytes);
        ensure!(!data.prims.is_empty() && data.prims.len() < 4096 && data.images.len() < 4096, "Invalid model {file}");
        let mut this = Self {
            shades: outfit.map(|v| v.0),
            poser: Poser::default(),
            moves: None,
            shine: vec![],
            file: file.into(),
            data,
            parts: vec![],
            pictures: vec![],
            batches: vec![],
            materials: vec![],
            skins: vec![],
            herd: Default::default(),
            half: 1.,
            heaps: Default::default(),
            doors: vec![],
            sight: None,
            wide: 0.,
            beacons: vec![],
        };
        let m = &mut this.data;
        let mut looks = vec![None; m.images.len()];
        for mat in &info.materials {
            if let Some(i) = mat["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64() {
                *looks.get_mut(i as usize).context("invalid texture")? = Some(mat);
            }
        }
        let foreign = borrowed::is(file);
        let moonlit = !foreign && file.ends_with("arenas/05.glb");
        let cove = !foreign && file.ends_with(PIRATES_COVE);
        let spans = if actor { Vec::new() } else { layers::ranges(m, moonlit, &looks)? };
        // Pictures of a film are entries without a material.
        let mut films = std::collections::BTreeMap::new();
        for (i, look) in looks.iter().enumerate() {
            let Some(list) = look.and_then(|mat| mat["extras"]["frames"].as_array()) else { continue };
            let images: Option<Vec<_>> = list.iter().map(|v| m.images.get(v.as_u64()? as usize)).collect();
            films.insert(i, borrowed::film(&images.context("missing film picture")?).context("bad film")?);
        }
        let gains = if foreign { floor_gains(m, &looks) } else { vec![0.; looks.len()] };
        // The average light and alpha of each picture.
        let mut means = vec![(0., 0.); looks.len()];
        let mut grids = vec![[1u32; 2]; looks.len()];
        let mut layers = vec![layers::Layer::default(); looks.len()];
        let mut opacity = vec![0.; looks.len()];
        for (i, mut im) in m.images.drain(..).enumerate() {
            let Some(mat) = looks[i] else { continue };
            if let Some((shades, maps)) = outfit
                && let Some(name) = mat["name"].as_str().and_then(|s| s.strip_prefix("tex_"))
                && let Ok(id) = u32::from_str_radix(name, 16)
                && let Some(map) = maps
                    .iter()
                    .find(|m| m.texture == id && u32::from(m.width) == im.width && u32::from(m.height) == im.height)
            {
                apply_palette(map, shades, &mut im.rgba)?;
            }
            if mat["alphaMode"] == "OPAQUE" {
                for texel in im.rgba.as_chunks_mut::<4>().0 {
                    texel[3] = 255;
                }
            }
            if !actor && mat["alphaMode"] == "BLEND" {
                let sum: u64 = im.rgba.as_chunks::<4>().0.iter().map(|t| u64::from(t[3])).sum();
                opacity[i] = sum as f32 / 255. / (im.rgba.len() / 4).max(1) as f32;
            }
            if let Some(kind) = mat["extras"]["texel"].as_str() {
                borrowed::texels(kind, &mut im.rgba);
            }
            if gains[i] > 0. {
                borrowed::screen(&mut im.rgba, gains[i]);
            }
            if foreign {
                means[i] = borrowed::average(&im.rgba);
            }
            let fixed = films.contains_key(&i) || mat["extras"]["mirror"].is_object();
            if let Some((sheet, grid)) = films.remove(&i) {
                (im, grids[i]) = (sheet, grid);
            }
            if let Some(Some(span)) = spans.get(i).filter(|_| !fixed) {
                let scroll_y = mat["extras"]["scroll"][1].as_f64().unwrap_or_default();
                layers[i] = layers::Layer::prepare(&mut im, span.clone(), scroll_y != 0.);
            }
            let (size, filter) = ([im.width, im.height], layers[i].filter());
            this.pictures.push(Picture { index: i, size, rgba: im.rgba, filter });
        }
        if foreign {
            // How much of the light on the floor comes from the sheet. Black
            // sheets have none and need no shadow of their own.
            let base = floor_light(m, &looks, &means).max(0.01);
            for ((share, (light, alpha)), look) in opacity.iter_mut().zip(&means).zip(&looks) {
                if look.is_some_and(|mat| mat["alphaMode"] == "BLEND") {
                    *share = light / (light + (1. - alpha) * base).max(0.001);
                }
            }
        }
        let rest = model::rest_globals(&m.nodes);
        let mut animated = vec![false; m.nodes.len()];
        if !actor {
            for clip in m.clips.values() {
                for ch in &clip.channels {
                    animated[ch.node] = true;
                }
            }
            for spec in &info.skins {
                let joints = spec["joints"].as_array().context("crowd skeleton without joints")?;
                let mut palette = Vec::new();
                for joint in joints {
                    let i = joint.as_u64().context("bad crowd joint")? as usize;
                    let matrix = *rest.get(i).context("missing crowd joint")?;
                    palette.push((i, matrix.inverse()));
                }
                this.skins.push(palette);
            }
        } else {
            ensure!(!m.joints.is_empty(), "Incomplete fighter {file}");
        }
        // One mesh for each texture of a fighter.
        let joined = if actor { garments(m)? } else { (0..m.prims.len()).map(|i| vec![i]).collect() };
        let mut list = vec![];
        for joined in joined {
            let node = m.prims[joined[0]].node as usize;
            let states =
                if actor { vec![State::Always] } else { scenery::states(file, &m.nodes[node].name, props, doors) };
            list.extend(states.into_iter().map(|s| (joined.clone(), s)));
        }
        for (i, (joined, state)) in list.iter().enumerate() {
            let state = *state;
            let p = &m.prims[joined[0]];
            let node = p.node as usize;
            let loose = matches!(state, State::Loose | State::Piece(..) | State::Door(_));
            let spec = &info.nodes[node];
            let skin = spec["skin"].as_u64().map(|v| v as usize);
            let film = spec["extras"]["film"] == true;
            let mut parent = Some(node);
            let mut moves = false;
            let mut can_obstruct = !actor && !moonlit && !cove;
            while let Some(k) = parent {
                moves |= animated[k];
                // Only solid perimeter props can obstruct the fight here.
                // The cave, ship and light sheets span multiple sides of
                // the ring and must not pop out as the camera passes them.
                can_obstruct |= cove && matches!(m.nodes[k].name.as_str(), "layer_2" | "layer_3");
                parent = m.nodes[k].parent;
            }
            let texture = p.texture.context("untextured surface")?;
            let mat = looks.get(texture).copied().flatten().context("missing material")?;
            let layer = layers[texture];
            let extras = &mat["extras"];
            let scroll = Vec2::from_array([0, 1].map(|k| extras["scroll"][k].as_f64().unwrap_or_default() as f32));
            let plant = moonlit && m.nodes[node].name.contains("MATRIX");
            let surface = if actor {
                Surface::Actor
            } else if extras["blend"] == "additive" && gains[texture] == 0. {
                Surface::Additive
            } else if plant || mat["alphaMode"] == "BLEND" {
                Surface::Translucent
            } else {
                Surface::Scenery
            };
            let mut rules = if foreign {
                borrowed::Rules::read(&spec["extras"], extras).solid(surface == Surface::Scenery)
            } else {
                Default::default()
            };
            if foreign && skin.is_some() {
                rules = rules.person();
            }
            let fog = if extras["fog"] == true { 16. } else { 0. };
            let mover = file.starts_with("t5/within/") && crate::within::moves(&m.nodes[node].name);
            let dynamic = mover
                || rules.moves()
                || plant
                || actor
                || skin.is_some()
                || loose
                || scroll != Vec2::ZERO
                || (moves && !film)
                || foreign && spec["extras"]["mask"].is_object();
            // The SDK loader applies rest transforms to unskinned vertices.
            let local = if !actor && skin.is_some() {
                Some(rest[node])
            } else if moves && dynamic && rest[node].determinant() != 0. {
                Some(rest[node].inverse())
            } else {
                None
            };
            let (source, indices, owners) = gather(m, joined)?;
            let ticks = extras["ticks"].as_f64().unwrap_or(1.) as f32;
            let mut vertices: Vec<_> = source
                .iter()
                .map(|&i| {
                    let v = &m.vertices[i];
                    let mut color = v.color;
                    for x in &mut color[..3] {
                        *x = x.max(0.).powf(1. / 2.2);
                    }
                    if moonlit {
                        let light = if m.nodes[node].name.contains("moon") {
                            [1.35, 1.33, 1.06]
                        } else if plant {
                            [1.09, 1.14, 1.18]
                        } else {
                            [0.8, 0.86, 0.95]
                        };
                        for (c, k) in color.iter_mut().zip(light) {
                            *c *= k;
                        }
                    }
                    let material = match surface {
                        Surface::Actor => [0.08, 16., 0., 1.],
                        Surface::Scenery => [0.; 4],
                        _ => [grids[texture][0] as f32, grids[texture][1] as f32, ticks, 1.],
                    };
                    Vertex {
                        pos: v.pos,
                        normal: Vec3::from(v.normal).extend(fog).into(),
                        uv: layer.uv(v.uv, Vec2::ZERO),
                        color,
                        material,
                    }
                })
                .collect();
            if gains[texture] > 0. {
                // The strongest color goes to the opacity.
                let most = borrowed::strength(&vertices);
                rules.gain = most / gains[texture];
                for v in &mut vertices {
                    v.color = [v.color[0] / most, v.color[1] / most, v.color[2] / most, v.color[3] * rules.gain];
                }
            }
            let first = source.iter().min().copied().unwrap_or_default();
            let source = if dynamic { source } else { vec![] };
            // A crowd member stands where its bones are, not its mesh.
            let obstacle = if let Some(k) = skin.filter(|_| foreign) {
                let feet = this.skins.get(k).and_then(|s| s.first()).map(|s| rest[s.0].w_axis);
                feet.map(|p| Vec2::new(p.x, p.z))
            } else if can_obstruct && skin.is_none() && !loose {
                let mut min = Vec3::splat(f32::INFINITY);
                let mut max = -min;
                for v in &vertices {
                    let p = Vec3::from(v.pos);
                    min = min.min(p);
                    max = max.max(p);
                }
                let centre = (min + max) * 0.5;
                let centre = Vec2::new(centre.x, centre.z);
                // Pirate's Cove has loose treasure and raised floor
                // panels inside the ring. Only the perimeter props
                // belong to the camera cutaway, starting beyond 8 m.
                let perimeter = !cove || centre.length_squared() >= 8. * 8.;
                // The lens looks over a kerb. Without it there is a hole.
                let low = if foreign { 0.4 } else { 0.04 };
                // The far city is one part for each picture, all around the ring.
                let around = foreign && (max - min).max_element() > 24.;
                (perimeter && !around && max.y > low && min.y < 4.).then_some(centre)
            } else {
                None
            };
            let veil = if foreign { borrowed::Veil::read(&spec["extras"]) } else { None };
            let flow = if foreign { borrowed::flow(&spec["extras"]) } else { vec![] };
            let level = surface == Surface::Translucent
                && rules.still()
                && !loose
                && !plant
                && !film
                && !moves
                && !mover
                && skin.is_none();
            // The parts of a stream take turns to cover the same floor.
            let way = if flow.is_empty() { Some(Vec3::ZERO) } else { borrowed::drift(&flow, 0.) };
            let mut sheet = if level {
                shade::level(&vertices, &indices, opacity[texture] * veil.as_ref().map_or(1., |v| v.mean()))
            } else {
                vec![]
            };
            match way {
                Some(way) => sheet.as_flattened_mut().iter_mut().for_each(|c| c.0 += way),
                None => sheet.clear(),
            }
            // Around everything that stays in its place. What turns to the
            // eye does so around its node.
            let ball = if actor || mover || skin.is_some() || plant || (moves && dynamic) || !rules.stays() {
                None
            } else if rules.still() {
                batch::Ball::around(vertices.iter().map(|v| v.pos.into()))
            } else {
                let at = rest[node].w_axis.truncate();
                let radius = vertices.iter().map(|v| at.distance(v.pos.into())).fold(0., f32::max);
                Some(batch::Ball { at, radius })
            };
            this.parts.push(Part {
                id: i as u32,
                node,
                image: texture,
                surface,
                dynamic,
                moved: false,
                source,
                vertices,
                scroll,
                layer,
                skin,
                local,
                film,
                plant,
                obstacle,
                state,
                indices,
                sheet,
                pose: Mat4::IDENTITY,
                away: false,
                posed: false,
                rules,
                flow,
                veil,
                first,
                ball,
                batch: None,
                owners,
            });
        }
        let centre = |p: &Part| {
            let points = p.source.iter().map(|&i| Vec3::from(m.vertices[i].pos));
            points.sum::<Vec3>() / p.source.len().max(1) as f32
        };
        this.heaps = scenery::Heaps::new(props, this.parts.iter().map(|p| (p.state, centre(p))));
        m.indices.clear();
        m.prims.clear();
        let beacons = m.nodes.iter().enumerate().filter(|(_, n)| foreign && n.name.starts_with("t4_sound_"));
        this.beacons = beacons.map(|(i, n)| (n.name.clone(), i, Vec3::ZERO)).collect();
        Ok(this)
    }

    // Hand the parts and pictures to the engine. Only what is needed later
    // stays here.
    fn send(&mut self, base: u32) -> Result<()> {
        for p in self.pictures.drain(..) {
            let id = base + p.index as u32;
            ensure!(scene::material(id, p.size, p.filter, &p.rgba), "Cannot load texture in {}", self.file);
            self.materials.push(id);
        }
        // The pieces of the arena that can share a mesh.
        let mut still = Vec::new();
        for (i, p) in self.parts.iter_mut().enumerate() {
            p.id += base;
            ensure!(
                scene::mesh(p.id, base + p.image as u32, p.surface, p.dynamic, &p.vertices, &p.indices),
                "Rejected mesh in {}",
                self.file
            );
            if p.surface == Surface::Actor {
                continue;
            }
            let indices = std::mem::take(&mut p.indices);
            if p.dynamic {
                continue;
            }
            let vertices = std::mem::take(&mut p.vertices);
            if p.surface == Surface::Scenery {
                let points: Vec<_> = vertices.iter().map(|v| Vec3::from(v.pos)).collect();
                // The camera hides what stands on its own side.
                let side = p.obstacle.map(|c| (c.to_angle() * 4. / std::f32::consts::PI).floor() as i32);
                let key = (p.state == State::Always && !p.film && p.rules.steady()).then_some((p.image, side));
                still.push((i, (key, batch::Shape::new(&points, &indices)), vertices, indices));
            }
        }
        let first = self.parts.last().map_or(base, |p| p.id + 1);
        self.join(still, base, first);
        Ok(())
    }

    // Give the engine the still pieces with the same texture as one mesh too.
    // Without room for it they stay apart.
    fn join(&mut self, still: Vec<Piece>, base: u32, first: u32) {
        let mut shapes = Vec::with_capacity(still.len());
        let mut meshes = Vec::with_capacity(still.len());
        for (part, shape, vertices, indices) in still {
            shapes.push(shape);
            meshes.push((part, vertices, indices));
        }
        for group in batch::plan(&shapes).into_iter().filter(|g| g.len() > 1) {
            let id = first + self.batches.len() as u32;
            if id >= base + 4096 {
                break;
            }
            let Some((texture, _)) = shapes[group[0]].0 else { continue };
            let (mut vertices, mut indices) = (Vec::new(), Vec::new());
            for &g in &group {
                let first = vertices.len() as u32;
                vertices.extend_from_slice(&meshes[g].1);
                indices.extend(meshes[g].2.iter().map(|i| i + first));
            }
            if !scene::mesh(id, base + texture as u32, Surface::Scenery, false, &vertices, &indices) {
                continue;
            }
            let parts: Vec<_> = group.iter().map(|&g| meshes[g].0).collect();
            for &i in &parts {
                self.parts[i].batch = Some(self.batches.len());
            }
            self.batches.push(batch::Batch { id, parts });
        }
    }

    fn pose(&mut self, name: &str, frame: u32, looped: bool, pos: Vec2, facing: Vec2) -> Result<Vec<Mat4>> {
        let m = &self.data;
        let clip = m.clips.get(name).with_context(|| format!("Missing {name} in {}", self.file))?;
        let time = frame as f32 / 60.;
        let t = if looped && clip.duration > 0. { time % clip.duration } else { time.min(clip.duration) };
        let bones = model::pose(m, Some(clip), t, false);
        self.poser.place(m, bones, pos, facing)
    }
    fn within_pose(&mut self, body: &crate::within::Body, who: &crate::book::Brawler) -> Result<Vec<Mat4>> {
        self.poser.within(&self.data, body, who)
    }
    // Put a loose part of a room where it is now.
    fn put(&mut self, part: usize, turn: Quat, about: Vec3, shift: Vec3) -> Result<()> {
        let part = &mut self.parts[part];
        for (v, &i) in part.vertices.iter_mut().zip(&part.source) {
            let rest = Vec3::from(self.data.vertices[i].pos);
            v.pos = (about + turn * (rest - about) + shift).into();
        }
        ensure!(scene::mesh_move(part.id, &part.vertices), "Cannot move a part of {}", self.file);
        Ok(())
    }
    fn battle(&mut self, book: &Book, common: &[u8], pose: BattlePose<'_>) -> Result<Vec<Mat4>> {
        self.poser.battle(&self.data, book, common, pose)
    }
    // Loads the motions of the style that this fighter has now.
    // False: they were there.
    fn learn(&mut self, data: &Catalog, fighter: usize, style: usize) -> Result<bool> {
        if fighter == style {
            self.moves = None;
            return Ok(false);
        }
        let file = &data.fighters[data.roster[style].first].file;
        if self.moves.as_ref().is_some_and(|m| &m.file == file) {
            return Ok(false);
        }
        let [own, theirs] = [fighter, style].map(|i| skeleton::scale(&data.combat.fighters[i].skeleton));
        self.moves = Some(mimic::Moves::load(file, own? / theirs?)?);
        Ok(true)
    }
    // The pose of a fight, by the moves of the style.
    fn fight(&mut self, data: &Catalog, p: &Player, pose: BattlePose<'_>) -> Result<Vec<Mat4>> {
        self.learn(data, p.fighter, p.style)?;
        let copied = match &mut self.moves {
            Some(moves) if pose.slot & 0x8000 == 0 && pose.victim.is_none() => {
                Some(moves.clip(&format!("a_{:04}", pose.slot), &self.data.joints)?)
            }
            _ => None,
        };
        let pose = BattlePose { copied, ..pose };
        self.poser.battle(&self.data, &data.combat.fighters[p.fighter], &data.combat.common, pose)
    }
    fn place(&mut self, bones: Vec<Mat4>, pos: Vec2, facing: Vec2) -> Result<Vec<Mat4>> {
        self.poser.place(&self.data, bones, pos, facing)
    }
    fn drape(
        &mut self,
        costume: &crate::Costume,
        bones: &mut [Mat4],
        sample: Sample,
        playback: Playback,
    ) -> Result<()> {
        if let Some(rig) = &costume.loose
            && self.shine != rig.shine
        {
            self.shine.clone_from(&rig.shine);
        }
        self.poser.drape(&self.data, costume, bones, sample, playback)
    }
    fn animate(&mut self, s: &mut Scene, bones: &[Mat4], hidden: &[String], tint: Option<[f32; 3]>) -> Result<()> {
        let m = &self.data;
        for p in &mut self.parts {
            let gone = |node: usize| hidden.contains(&m.nodes[node].name);
            if if p.owners.is_empty() { gone(p.node) } else { p.owners.iter().all(|n| gone(*n)) } {
                continue;
            }
            skin(&mut p.vertices, &p.source, m, bones)?;
            if !self.shine.is_empty() {
                reflect(&mut p.vertices, &p.source, m, &self.shine, s.eye.into(), s.target.into());
            }
            if !hidden.is_empty() {
                // Triangles without a size draw nothing.
                for (v, _) in p.vertices.iter_mut().zip(&p.owners).filter(|(_, n)| gone(**n)) {
                    v.pos = [0.; 3];
                }
            }
            if let Some(tint) = tint {
                for v in &mut p.vertices {
                    v.color[..3].copy_from_slice(&tint);
                }
            }
            ensure!(scene::mesh_move(p.id, &p.vertices), "Cannot move fighter");
            if tint.is_some() {
                for (v, &i) in p.vertices.iter_mut().zip(&p.source) {
                    v.color[..3].copy_from_slice(&m.vertices[i].color[..3]);
                    for c in &mut v.color[..3] {
                        *c = c.max(0.).powf(1. / 2.2);
                    }
                }
            }
            s.meshes.push(p.id);
        }
        Ok(())
    }

    fn stage(&mut self, s: &mut Scene, plane: Option<(Vec2, Vec2)>, wear: Wear) -> Result<()> {
        // The Cove has long side walls. Keep their visible ends until the
        // lens approaches the wall itself, even when both fighters move left.
        let foreign = borrowed::is(&self.file);
        let near = if foreign { borrowed::NEAR } else { 0.04 };
        let limit = if foreign || self.file.ends_with(PIRATES_COVE) {
            let [x, _, z] = s.eye;
            plane.map_or(0., |(mid, _)| ((Vec2::new(x, z) - mid).length() - s.clip[0] - 1.15).max(0.))
        } else {
            0.
        };
        let front = plane.map(|(mid, toward)| Front { mid, toward, open: (s.clip[0] > near).then_some(limit) });
        for i in self.scenery(s, front, wear)? {
            let p = &self.parts[i];
            ensure!(!p.moved || scene::mesh_move(p.id, &p.vertices), "Cannot animate scenery");
            s.meshes.push(p.id);
        }
        Ok(())
    }

    /// Moves an arena on to the tick of this picture. Returns which of its parts are seen, in the order to draw them.
    pub fn scenery(&mut self, s: &Scene, front: Option<Front>, wear: Wear) -> Result<Vec<usize>> {
        let plane = front.map(|f| (f.mid, f.toward));
        let mut shown = vec![];
        let sight = self.sight.take();
        let m = &self.data;
        let mut nodes = m.nodes.clone();
        let seconds = s.tick as f32 / 60.;
        for (name, c) in &m.clips {
            let phase = if let Some(person) = name.strip_prefix("person_") {
                person.parse::<f32>().unwrap_or_default() * 0.37
            } else {
                0.
            };
            let t = (seconds + phase) % c.duration.max(1. / 60.);
            for ch in &c.channels {
                let (a, b, f) = model::sample_index(&ch.times, t);
                let n = &mut nodes[ch.node];
                match &ch.track {
                    Track::T(v) => n.t = v[a].lerp(v[b], f),
                    Track::R(v) => n.r = v[a].slerp(v[b], f),
                    Track::S(v) => n.s = if name.starts_with("film_") { v[a] } else { v[a].lerp(v[b], f) },
                }
            }
        }
        let globals = model::rest_globals(&nodes);
        for (_, node, at) in &mut self.beacons {
            *at = globals[*node].w_axis.truncate();
        }
        let foreign = borrowed::is(&self.file);
        let mut moved = vec![Vec3::ZERO; self.skins.len()];
        if let Some((mid, toward)) = plane.filter(|_| !foreign && self.file.ends_with(POLAR_PARADISE)) {
            let lens = (Vec2::new(s.eye[0], s.eye[2]) - mid).length();
            let fight = herd::Fight { mid, toward, half: self.half, lens };
            let passed = self.herd.advance(s.tick);
            for (k, (bones, moved)) in self.skins.iter().zip(&mut moved).enumerate() {
                let sum: Vec3 = bones.iter().map(|&(j, _)| globals[j].w_axis.truncate()).sum();
                let home = Vec2::new(sum.x, sum.z) / bones.len().max(1) as f32;
                let to = self.herd.place(k, home, fight, passed) - home;
                *moved = Vec3::new(to.x, 0., to.y);
            }
        }
        let eye = Vec3::from(s.eye);
        let mut sheets = vec![];
        for (n, p) in self.parts.iter_mut().enumerate() {
            p.moved = false;
            if !wear.shows(p.state) {
                continue;
            }
            if !p.flow.is_empty() {
                let Some(way) = borrowed::drift(&p.flow, seconds) else { continue };
                p.rules.carry(way);
            }
            let opacity = if foreign { p.rules.opacity(s, p.obstacle, plane, self.wide) } else { 1. };
            if opacity <= 1. / 255. {
                continue;
            }
            if let (Some(Front { mid, toward, open: Some(limit) }), Some(centre)) = (front, p.obstacle)
                && (centre - mid).dot(toward) > limit
            {
                continue;
            }
            if p.film && nodes[p.node].s.x < 0.5 {
                continue;
            }
            if p.dynamic {
                let pose = match p.state {
                    State::Door(k) => match self.doors.get(usize::from(k)).copied().flatten() {
                        Some(pose) => pose,
                        None => continue,
                    },
                    state if wear.flies(state) => {
                        let points = p.source.iter().map(|&i| Vec3::from(m.vertices[i].pos));
                        let centre = points.sum::<Vec3>() / p.source.len().max(1) as f32;
                        wear.throw(p.node, centre, self.heaps.way(state, wear.prop).map(|way| centre + way))
                    }
                    _ => Mat4::IDENTITY,
                };
                p.away = pose != Mat4::IDENTITY;
                if !p.away
                    && !sight
                        .as_ref()
                        .zip(p.ball)
                        .is_none_or(|(sight, ball)| sight.sees(batch::Ball { at: ball.at + p.rules.way(), ..ball }))
                {
                    continue;
                }
                let mut changed = true;
                if p.pose != pose {
                    p.pose = pose;
                    p.rules.forget();
                    for (v, &i) in p.vertices.iter_mut().zip(&p.source) {
                        v.pos = pose.transform_point3(m.vertices[i].pos.into()).into();
                    }
                } else if p.rules.moves() && !p.away {
                    let place = globals[p.node];
                    changed = p.rules.bend(&mut p.vertices, &p.source, m, place, eye, opacity);
                } else if let Some(k) = p.skin {
                    let bones = self.skins.get(k).context("missing crowd skin")?;
                    // Nobody poses outside the picture.
                    if let Some(sight) = &sight
                        && let Some(mut ball) =
                            batch::Ball::around(bones.iter().map(|&(j, _)| moved[k] + globals[j].w_axis.truncate()))
                    {
                        ball.radius += 0.6;
                        if !sight.sees(ball) {
                            p.posed = false;
                            continue;
                        }
                    }
                    // A crowd of seventy is too much for every frame. Each
                    // third of it moves in turn.
                    if foreign && p.posed && !(k as u32 + s.tick).is_multiple_of(3) {
                        shown.push(n);
                        continue;
                    }
                    p.posed = true;
                    let rest = p.local.context("missing crowd transform")?;
                    let bones: Vec<_> = bones
                        .iter()
                        .map(|&(j, inv)| Mat4::from_translation(moved[k]) * globals[j] * inv * rest)
                        .collect();
                    skin(&mut p.vertices, &p.source, m, &bones)?;
                } else if let Some(inv) = p.local {
                    let matrix = globals[p.node] * inv;
                    for (v, &i) in p.vertices.iter_mut().zip(&p.source) {
                        v.pos = matrix.transform_point3(m.vertices[i].pos.into()).into();
                    }
                } else {
                    changed = false;
                }
                // Thin out grass in front of the fight plane so the players' legs
                // remain visible when the camera changes sides.
                if p.plant {
                    changed = true;
                    for (v, &i) in p.vertices.iter_mut().zip(&p.source) {
                        let [x, _, z] = v.pos;
                        let opacity = plane.map_or(1., |(mid, toward)| {
                            let depth = (Vec2::new(x, z) - mid).dot(toward);
                            (0.74 - depth * 1.32).clamp(0.064, 1.)
                        });
                        v.color[3] = m.vertices[i].color[3] * opacity;
                    }
                }
                if p.scroll != Vec2::ZERO {
                    changed = true;
                    for (v, &i) in p.vertices.iter_mut().zip(&p.source) {
                        v.uv = p.layer.uv(m.vertices[i].uv, p.scroll * seconds);
                    }
                }
                if let Some(veil) = &p.veil {
                    changed = true;
                    for (v, &i) in p.vertices.iter_mut().zip(&p.source) {
                        v.color[3] = m.vertices[i].color[3] * p.rules.gain * opacity * veil.shows(i - p.first, seconds);
                    }
                }
                p.moved = changed;
            }
            match far(p, &globals, eye) {
                Some(far) => sheets.push((far, n)),
                None => shown.push(n),
            }
        }
        sheets.sort_by(|a, b| b.0.total_cmp(&a.0));
        shown.extend(sheets.into_iter().map(|p| p.1));
        Ok(shown)
    }
}

// See-through parts of a borrowed arena wait until all their distances are
// known. The others keep the order of the file.
fn far(p: &Part, globals: &[Mat4], eye: Vec3) -> Option<f32> {
    let turned = || (p.rules.moves() && !p.rules.still()).then(|| globals[p.node].w_axis.truncate().distance(eye));
    p.rules.far(eye).or_else(turned)
}

// The triangles of a primitive with its colors as the loader makes them.
fn plain(m: &ModelData, p: &model::Prim) -> Option<(Vec<Vertex>, Vec<u32>)> {
    let ix = m.indices.get(p.first_index as usize..(p.first_index + p.count) as usize)?;
    let (lo, hi) = (*ix.iter().min()?, *ix.iter().max()?);
    let vertices = m.vertices.get(lo as usize..=hi as usize)?.iter().map(|v| {
        let [r, g, b, a] = v.color;
        let color = [r, g, b].map(|x| x.max(0.).powf(1. / 2.2));
        Vertex { pos: v.pos, color: [color[0], color[1], color[2], a], ..Default::default() }
    });
    Some((vertices.collect(), ix.iter().map(|i| i - lo).collect()))
}

// For each picture that only adds light, and does so on the floor by the
// fighters: the strongest color and opacity of its meshes. Zero for others.
fn floor_gains(m: &ModelData, looks: &[Option<&serde_json::Value>]) -> Vec<f32> {
    let mut on_floor = vec![false; looks.len()];
    let mut gains = vec![0f32; looks.len()];
    for p in &m.prims {
        let Some(i) = p.texture else { continue };
        if looks[i].is_none_or(|mat| mat["extras"]["blend"] != "additive") {
            continue;
        }
        let Some((vertices, indices)) = plain(m, p) else { continue };
        let alpha = vertices.iter().fold(0f32, |a, v| a.max(v.color[3]));
        gains[i] = gains[i].max(borrowed::strength(&vertices) * alpha.min(1.));
        on_floor[i] |= shade::level(&vertices, &indices, 1.).iter().any(|t| t.iter().any(|(p, _)| near_ring(*p)));
    }
    gains.iter().zip(on_floor).map(|(g, on)| if on { g.max(0.01) } else { 0. }).collect()
}

fn near_ring(p: Vec3) -> bool {
    p.x.abs().max(p.z.abs()) < 14.
}

// The average light of the solid floor by the fighters.
fn floor_light(m: &ModelData, looks: &[Option<&serde_json::Value>], means: &[(f32, f32)]) -> f32 {
    let (mut sum, mut all) = (0., 0.);
    for p in &m.prims {
        let Some(i) = p.texture else { continue };
        if looks[i].is_none_or(|mat| mat["alphaMode"] == "BLEND") {
            continue;
        }
        let Some((vertices, indices)) = plain(m, p) else { continue };
        for t in indices.as_chunks::<3>().0 {
            let t = t.map(|k| &vertices[k as usize]);
            let [a, b, c] = t.map(|v| Vec3::from(v.pos));
            let normal = (b - a).cross(c - a);
            if normal.y.abs() < 0.8 * normal.length() || a.y.abs() > 0.1 || !near_ring((a + b + c) / 3.) {
                continue;
            }
            let color = t.iter().map(|v| v.color[0] + v.color[1] + v.color[2]).sum::<f32>() / 9.;
            let area = normal.length().min(50.);
            sum += area * color * means[i].0;
            all += area;
        }
    }
    if all > 0. { sum / all } else { 0.5 }
}

struct StoryBanks {
    file: String,
    body: Vec<u8>,
    acting: Vec<u8>,
}

type Outfit<'a> = Option<([u8; 3], &'a str)>;

// The palette of a ranked arcade opponent.
fn rival<'a>(data: &'a Catalog, g: &Session) -> Outfit<'a> {
    let pick = g.picks[1];
    if g.ranked() { data.arcade.outfit(pick, g.arcade.rank, data.model(pick).costume) } else { None }
}

// Slots five to seven belong to the hit effects and the floor shade.
const EXTRA: usize = 8;
fn hero_slot(seat: usize) -> usize {
    if seat == 0 { 1 } else { EXTRA - 1 + seat }
}
fn guard_slot(i: usize) -> usize {
    if i < 2 { 2 + i } else { EXTRA + 1 + i }
}
// What broken crates leave in Devil Within.
const ITEMS: usize = EXTRA + 1 + crate::within::CAST;
// Jin's other form waits beside every hero, since it takes his place at once.
fn devil_slot(seat: usize) -> usize {
    ITEMS + 1 + seat
}
const SLOTS: usize = ITEMS + 1 + crate::fight::melee::SEATS;

// The models of the current picture, or of the fight after the versus screen.
fn cast<'a>(data: &'a Catalog, g: &Session) -> Vec<(usize, &'a str, Outfit<'a>)> {
    let stage = (0, data.stages[g.arena].file.as_str(), None);
    let fighter = |slot: usize, pick| (slot, data.model(pick).file.as_str(), None);
    if let Some((_, performance)) = g.performance(data) {
        let actors = performance.actors.iter().enumerate().take(2);
        return std::iter::once(stage).chain(actors.map(|(i, _)| fighter(i + 1, g.story_actor(i)))).collect();
    }
    if let Some(m) = g.party.melee.as_ref().filter(|_| g.page == Page::Melee || g.party.set(g.page)) {
        let picks = brawl::group_picks(g);
        return std::iter::once(stage).chain((0..m.seats.len()).map(|i| fighter(i + 1, picks[i]))).collect();
    }
    if g.page == Page::Within
        && let Some(assets) = &data.within
        && let Some(room) = g.within.room(assets)
    {
        let actor = |who: usize| assets.actors.get(&g.within.data.fighters[who].code).map_or("", String::as_str);
        let heroes = g.within.heroes.iter().map(|h| (hero_slot(h.seat), actor(0), None));
        let foes = g.within.cast.iter().enumerate().map(|(i, who)| (guard_slot(i), actor(*who), None));
        let devil = g.within.data.devil();
        let other = g.within.heroes.iter().filter_map(|h| Some((devil_slot(h.seat), actor(devil?), None)));
        let heroes = heroes.chain(other);
        let still = [(0, room.file.as_str(), None), (ITEMS, assets.items.as_str(), None)];
        return still.into_iter().chain(heroes).chain(foes).collect();
    }
    let ranked = match g.page {
        Page::Versus(mode) => mode == crate::Mode::Arcade,
        Page::Battle | Page::Continue | Page::GameOver => {
            let Some(f) = &g.game else { return vec![] };
            f.ranked.is_some()
        }
        _ => return vec![],
    };
    let mut list = vec![stage, fighter(1, g.picks[0]), fighter(2, g.picks[1])];
    if g.game.as_ref().is_some_and(|f| f.preview().is_some()) {
        list.remove(0);
    }
    if ranked && let Some(last) = list.last_mut() {
        last.2 = rival(data, g);
    }
    list
}

// The styles that a VS screen can load before the fight: the model, the
// fighter and the style.
fn copies(g: &Session) -> Vec<(usize, usize, usize)> {
    if let Some(m) = g.party.melee.as_ref().filter(|_| g.party.set(g.page)) {
        return m.seats.iter().enumerate().map(|(i, s)| (i + 1, s.player.fighter, s.player.style)).collect();
    }
    if !matches!(g.page, Page::Versus(_)) {
        return vec![];
    }
    g.picks.iter().enumerate().map(|(i, p)| (i + 1, p.id, mimic::style(p.id, Some(g.luck), 1, i))).collect()
}

#[derive(Default)]
pub struct View {
    acting: acting::Bank,
    story: Option<std::rc::Rc<StoryBanks>>,
    // The arena and four actors. After the numbers of the effects, the
    // further actors of a group in Devil Within.
    slots: [Option<Model>; SLOTS],
    troop: raid_view::Troop,
    studio: mannequin::Studio,
    shade: shade::Shade,
    flashes: flashes::Flashes,
    // The eye of the last picture and the way it looks.
    lens: Option<(Vec3, Vec3)>,
}
impl View {
    /// Where the last picture was taken from, if it shows this arena.
    pub fn lens(&self, arena: &str) -> Option<(Vec3, Vec3)> {
        self.lens.filter(|_| self.slots[0].as_ref().is_some_and(|m| m.file == arena))
    }
    /// Where a moving part of the arena was in it.
    pub fn place(&self, name: &str) -> Option<Vec3> {
        self.slots[0].as_ref()?.beacons.iter().find(|b| b.0 == name).map(|b| b.2)
    }
    fn model(&mut self, slot: usize, file: &str) -> Result<&mut Model> {
        self.dressed(slot, file, None)
    }
    // The props in the floor that the landings broke.
    fn floor(&mut self, data: &Catalog, f: &crate::fight::Fight) -> u32 {
        let (Some(props), Some(stage)) = (data.combat.props.get(f.arena), data.stages.get(f.arena)) else { return 0 };
        self.flashes.ground.holes(&stage.file, props, (f.round, f.ticks))
    }
    fn arena(&mut self, data: &Catalog, arena: usize) -> Result<&mut Model> {
        let file = &data.stages[arena].file;
        if self.slots[0].as_ref().is_none_or(|m| &m.file != file) {
            self.slots[0] = None;
            let props = data.combat.props.get(arena).map_or(&[][..], Vec::as_slice);
            self.slots[0] = Some(Model::load_with(file, 0, None, props, &[])?);
            self.shade.reset();
        }
        self.slots[0].as_mut().context("Missing arena")
    }
    fn dressed(&mut self, slot: usize, file: &str, outfit: Option<([u8; 3], &str)>) -> Result<&mut Model> {
        let entry = &mut self.slots[slot];
        if entry.as_ref().is_none_or(|m| m.file != file || m.shades != outfit.map(|v| v.0)) {
            *entry = None;
            *entry = Some(Model::load(file, slot, outfit)?);
            self.shade.reset();
        }
        entry.as_mut().context("Missing model")
    }
    fn laboratory(&mut self, assets: &crate::within::Assets, run: &crate::within::Run, s: &mut Scene) -> Result<()> {
        let (Some(place), Some(room)) = (&run.place, run.room(assets)) else { return Ok(()) };
        let data = run.data.clone();
        let p = run.me().jin.pos;
        s.tick = run.ticks;
        (s.eye, s.target, s.fov) = run.lens();
        s.clip = [0.06, 400.];
        s.ambient = [0.62, 0.66, 0.71];
        if let Some([r, g, b, near, far]) = room.fog
            && far > near
        {
            // The EVB distances and the scene fog coefficient use millimetres.
            let slope = -255. / (far - near);
            s.fog = Some(([r, g, b], [255. - near * slope, slope, 0.]));
            s.background = Some([r, g, b].map(|v| (255. * v) as u8));
        }
        let model = self.model(0, &room.file)?;
        for i in 0..model.parts.len() {
            let name = model.data.nodes[model.parts[i].node].name.as_str();
            let arm = name.contains("pendulum") && !name.ends_with("_seat");
            let piece =
                place.pieces.iter().find(|q| q.name == name.trim_end_matches("_seat").trim_end_matches("_barrier"));
            if piece.is_some_and(|q| !q.shown()) {
                continue;
            }
            // A barrier flickers while it comes and goes.
            if name.ends_with("_barrier") {
                let crystal = place.pieces.iter().position(|q| name.starts_with(&q.name));
                let reactor = place.reactor.as_ref();
                let up = reactor.zip(crystal).and_then(|(r, i)| Some(r.shields[r.crystal(i)?])).unwrap_or(0.);
                if up <= 0. || up < 1. && (run.ticks % 6) as f32 >= up * 6. {
                    continue;
                }
            }
            if let Some(q) = piece.filter(|_| model.parts[i].dynamic && crate::within::moves(name)) {
                let (turn, shift) = if arm { (q.turn, Vec3::ZERO) } else { (Quat::IDENTITY, q.shift) };
                model.put(i, turn, q.at, shift)?;
            }
            s.meshes.push(model.parts[i].id);
        }
        // Some of every kind can lie around at once.
        let items = self.model(ITEMS, &assets.items)?;
        let mut used = std::collections::BTreeMap::new();
        for l in &place.loot {
            let n: &mut usize = used.entry(l.item.model()).or_default();
            let name = format!("{}_{n}", l.item.model());
            *n += 1;
            let hop = (l.age as f32 / 20.).min(1.);
            let at = l.pos + Vec3::Y * (1.6 * hop * (1. - hop));
            for i in 0..items.parts.len() {
                if items.data.nodes[items.parts[i].node].name == name {
                    items.put(i, Quat::IDENTITY, Vec3::ZERO, at)?;
                    s.meshes.push(items.parts[i].id);
                }
            }
        }
        if let Some(hit) = run.impact {
            sparks(s, hit, false);
        }
        use glam::Vec3Swizzles;
        let ground = |at: Vec3| place.floor(at.xz(), at.y - 8., at.y + 0.4).map_or(at.y, |f| f.0);
        let floor = ground(p);
        let mut points = [[p.x, floor, p.z]; 2];
        let mut widest = 0.;
        // The shadow picture reaches from this player to somebody on the same floor.
        let mut reach = |at: Vec3| {
            let gap = at.xz().distance(p.xz());
            if gap < 7. && gap > widest && (ground(at) - floor).abs() < 0.3 {
                widest = gap;
                points[1] = [at.x, floor, at.z];
            }
        };
        let files = |who: usize| assets.actors.get(&data.fighters[who].code).context("missing a fighter");
        for hero in &run.heroes {
            let form = data.form(hero);
            let actor =
                self.model(if form == 0 { hero_slot(hero.seat) } else { devil_slot(hero.seat) }, files(form)?)?;
            let bones = actor.within_pose(&hero.jin, &data.fighters[form])?;
            actor.animate(s, &bones, &[], crate::within::TINTS[hero.seat])?;
            reach(hero.jin.pos);
        }
        for e in &run.foes {
            if e.body.hp == 0 && e.body.frame > 75 {
                continue;
            }
            let actor = self.model(guard_slot(e.slot), files(e.who)?)?;
            let bones = actor.within_pose(&e.body, &data.fighters[e.who])?;
            actor.animate(s, &bones, &[], None)?;
            if e.body.hp > 0 {
                reach(e.body.pos);
            }
        }
        s.shadow = Some(Shadow { toward: s.lights[0].toward, floor, alpha: 0.55, around: points });
        Ok(())
    }

    // The fighters' shadows on the translucent sheets over the floor.
    fn shade(&mut self, s: &mut Scene) -> Result<()> {
        let [stage, actors @ ..] = &self.slots;
        let Some(stage) = stage else { return Ok(()) };
        let sheets = stage.parts.iter().map(|p| (p.id, &p.sheet[..]));
        let shown: Vec<_> =
            actors.iter().flatten().flat_map(|m| &m.parts).filter(|p| s.meshes.contains(&p.id)).collect();
        let casters = shown.into_iter().map(|p| (&p.vertices[..], &p.indices[..]));
        self.shade.draw(s, sheets, casters)
    }

    fn show(&mut self, s: &Scene, aspect: f32) {
        let (eye, target) = (Vec3::from(s.eye), Vec3::from(s.target));
        self.lens = Some((eye, (target - eye).normalize_or(Vec3::NEG_Z)));
        let mut s = s.clone();
        if let Some(stage) = &self.slots[0] {
            let sight = batch::Sight::new(&s, aspect);
            s.meshes = batch::pack(&s.meshes, &stage.parts, &stage.batches, sight.as_ref());
        }
        scene::show(Some(s));
    }

    fn banks(&mut self, data: &Catalog, g: &Session) -> Result<()> {
        let Some((banks, _)) = g.performance(data) else {
            if self.story.take().is_some() {
                self.slots[1..].fill_with(|| None);
            }
            return Ok(());
        };
        if self.story.as_ref().is_none_or(|v| v.file != banks.body.file) {
            // The same numeric motion slot can refer to different
            // bodies in the fight bank and the scene bank.
            self.slots[1..].fill_with(|| None);
            self.story = Some(std::rc::Rc::new(StoryBanks {
                file: banks.body.file.clone(),
                body: read(&banks.body.file)?,
                acting: read(&banks.acting.file)?,
            }));
        }
        Ok(())
    }

    /// Load at most one model that the session needs next. Android offers to
    /// close an app that answers no touch for ten seconds, and an arena with
    /// two fighters can take that long on a phone. True: nothing was missing.
    pub(crate) fn prepare(&mut self, data: &Catalog, g: &Session) -> Result<bool> {
        self.banks(data, g)?;
        if let Some(r) = g.raid() {
            return self.prepare_raid(data, g, r);
        }
        for (slot, file, outfit) in cast(data, g) {
            let shades = outfit.map(|v| v.0);
            if self.slots[slot].as_ref().is_none_or(|m| m.file != file || m.shades != shades) {
                // An arena needs the list of what breaks in it.
                if slot == 0 && data.stages[g.arena].file == file {
                    self.arena(data, g.arena)?;
                } else {
                    self.dressed(slot, file, outfit)?;
                }
                return Ok(false);
            }
        }
        for (slot, id, style) in copies(g) {
            let model = self.slots[slot].as_mut().context("missing fighter")?;
            if model.learn(data, id, style)? {
                return Ok(false);
            }
        }
        Ok(true)
    }

    pub(crate) fn draw(&mut self, data: &Catalog, g: &Session, aspect: f32) -> Result<Scene> {
        let mut s = Scene::new([0., 1.45, 4.], [0., 1., 0.], 0.62);
        s.clip = [0.04, 6000.];
        s.background = Some([29, 31, 42]);
        s.ambient = [0.66, 0.64, 0.66];
        let dir = [0.36, 0.84, 0.4];
        s.lights[0] = Light { toward: dir, color: [0.54, 0.49, 0.44] };
        s.lights[1] = Light { toward: [-0.4, 0.44, -0.8], color: [0.23, 0.29, 0.38] };
        if g.page == Page::Within {
            let assets = data.within.as_ref().context("missing Devil Within assets")?;
            // A smaller group than before leaves its models.
            let used: Vec<_> = cast(data, g).iter().map(|c| c.0).collect();
            for (i, slot) in self.slots.iter_mut().enumerate() {
                if !used.contains(&i) {
                    *slot = None;
                }
            }
            self.laboratory(assets, &g.within, &mut s)?;
            self.show(&s, aspect);
            return Ok(s);
        }
        if let Some(r) = g.raid() {
            self.assault(data, g, r, aspect, &mut s)?;
            self.show(&s, aspect);
            return Ok(s);
        }
        self.slots[EXTRA..].fill_with(|| None);
        self.troop = Default::default();
        let air = data.stages.get(g.arena).and_then(|a| a.air.as_ref());
        let (dir, dark) = borrowed::shadow(air);
        self.banks(data, g)?;
        if let Some((_, performance)) = g.performance(data) {
            let banks = self.story.clone().context("missing performance data")?;
            let mut lens = None;
            let mut points = [[0.; 3]; 2];
            s.tick = g.time;
            self.arena(data, g.arena)?.stage(&mut s, None, Wear::default())?;
            for (side, actor) in performance.actors.iter().enumerate().take(2) {
                let pick = g.story_actor(side);
                let frame = g.time as u16;
                let mut acting = acting::Acting::story(&banks.acting, actor, frame)?;
                if side == 0 {
                    lens = acting.shot;
                    if let Some(shot) = lens {
                        shot.apply(&mut s);
                    }
                } else {
                    acting.shot = lens;
                }
                let fighter = self.model(side + 1, &data.model(pick).file)?;
                let pose = BattlePose {
                    receiving: false,
                    slot: actor.slot | 0x8000,
                    frame,
                    looped: false,
                    victim: None,
                    acting: &acting,
                    copied: None,
                };
                let mut bones = fighter.battle(&data.combat.fighters[pick.id], &banks.body, pose)?;
                fighter.drape(
                    data.model(pick),
                    &mut bones,
                    Sample { tick: s.tick, slot: actor.slot, frame, cinematic: true },
                    Playback::Live,
                )?;
                fighter.animate(&mut s, &bones, &[], None)?;
                let root = bones[0].transform_point3(Vec3::ZERO);
                points[side] = [root.x, 0., root.z];
            }
            if aspect < 4. / 3. {
                s.fov = 2. * ((s.fov * 0.5).tan() * (4. / 3.) / aspect.max(0.01)).atan();
            }
            s.ambient = if g.arena == 6 { [0.52, 0.46, 0.40] } else { [0.60, 0.56, 0.54] };
            s.lights[1] = Light {
                toward: (Vec3::from(s.eye) - Vec3::from(s.target)).normalize().into(),
                color: [0.23, 0.21, 0.19],
            };
            s.shadow = Some(Shadow { toward: dir, floor: 0., alpha: 0.52, around: points });
            self.shade(&mut s)?;
            self.show(&s, aspect);
            return Ok(s);
        }
        s.tick = g.game.as_ref().map_or(g.time, |f| f.ticks);
        let replay = g.game.as_ref().and_then(|f| f.replay_pose());
        let active = replay.as_ref().or(g.game.as_ref());
        if let Some(sample) = &replay {
            s.tick = sample.ticks;
        }
        let cut = g.game.as_ref().and_then(|f| f.ranked.as_ref().map(|r| r.cut));
        let melee = g.party.melee.as_ref().filter(|_| g.page == Page::Melee);
        let awaiting = matches!(g.page, Page::Continue | Page::GameOver);
        let preview = g.game.as_ref().is_some_and(|f| f.preview().is_some());
        if let Some(air) = air.filter(|_| !preview && g.page != Page::Gallery) {
            borrowed::light(&mut s, air);
        }
        if preview {
            self.studio.backdrop(&mut s)?;
            s.ambient = [0.74, 0.73, 0.75];
            s.lights[0].color = [0.49, 0.49, 0.48];
        } else if active.is_none() && melee.is_none() {
            self.arena(data, g.arena)?.stage(&mut s, None, Wear::default())?;
        }
        let mut points = [[0.; 3]; 2];
        if let Some(m) = melee {
            points = self.brawl(data, g, m, aspect, &mut s)?;
        } else if let Some(f) = active {
            let axis = f.axis();
            let screen = f.screen_axis();
            let (mut mid, distance) = f.framing();
            let cue = if awaiting { None } else { f.scene_cue() };
            let playing = !preview
                && !awaiting
                && cue.is_none()
                && f.entrance().is_none()
                && !matches!(cut, Some(Cut::Victory(_)));
            // Stay on one lens from the round opening through the KO follow-through.
            // Entrances and victories have effects of their own.
            let vivid = !awaiting && (playing || preview || cue.is_some());
            let fighting = playing && f.pair.is_none() && matches!(cut, None | Some(Cut::Finish));
            let (_, target_y, eye_y) = f.camera();
            let mut d = ((distance + 1.77) / (aspect * 0.606)).max(4.47 + 0.10 * distance);
            if playing {
                (s.fov, d) = reach(f, aspect, fighting);
            }
            if preview {
                d *= 1.012;
            }
            if g.arena == 5 && !preview {
                s.ambient = [0.60, 0.69, 0.99];
                s.lights[2] = Light { toward: [-0.98, 0.18, 0.], color: [0.22, 0.22, 0.45] };
                s.lights[0].color = [0.29, 0.55, 0.94];
                s.lights[1].color = [0.26, 0.43, 0.78];
            }
            let mut yaw = 0.;
            let mut height = if fighting {
                target_y
            } else if preview {
                1.146
            } else if playing && g.arena != 5 {
                1.042
            } else {
                1.12
            };
            let mut wide = 0.;
            let entrance = f.entrance();
            let mut placed = [None, None];
            let mut flights: Vec<Flight> = vec![];
            let mut heads = [None, None];
            if let Some((i, frame)) = entrance {
                let t = f32::from(frame) / f32::from(f.intro_span(i));
                mid = f.players[i].pos;
                d = 3.68 - 1.35 * t;
                yaw = (0.88 + 0.65 * t) * if i == 0 { -1. } else { 1. };
                height = 1.04 + 0.29 * t;
            }
            // Who has won and has no scene for it, like a guest, is alone in the picture as well.
            let hero = f.winner().filter(|&i| {
                let over = matches!(f.phase, Phase::Result(_)) && f.finished();
                over && cut.is_none() && cue.is_none() && f.players[i].action == Action::Win
            });
            if let Some(i) = hero {
                mid = f.players[i].pos;
                d = 3.45;
                yaw = if i == 0 { -1.15 } else { 1.15 };
                height = 1.26;
            }
            let shake = jolt(f);
            // Follow the receiver through the lift without zooming in
            // every time the hips cross during a grapple.
            let mut shot = Shot { d, height, fov: s.fov, elevation: 0., level: 0. };
            shot.grapple(f);
            let Shot { mut elevation, level, .. } = shot;
            (d, height, s.fov) = (shot.d, shot.height, shot.fov);
            if awaiting {
                mid = Vec2::ZERO;
                // Pull back over the countdown and hold the wide shot at Game Over.
                let t = if g.page == Page::GameOver {
                    1.
                } else {
                    (g.time as f32 / crate::arcade::CONTINUE_TICKS as f32).min(1.)
                };
                d = 3.08 + 4.02 * t;
                yaw = -1.89;
                height = 0.49 - 0.13 * t;
                elevation = 0.62 + 0.45 * t;
            } else if let Some(Cut::Replay(t)) = cut {
                // Orbit behind the winner once. Anchor the camera to the
                // recorded finish axis so throw switches cannot reverse it.
                let end = g.game.as_ref().unwrap_or(f);
                let progress = f32::from(t) / f32::from(crate::fight::ranked::REPLAY_TICKS);
                let sign = if end.winner() == Some(1) { -1. } else { 1. };
                let behind = end.axis().perp().rotate(Vec2::from_angle(sign * (0.52 + 0.52 * progress)));
                yaw = screen.perp().angle_to(behind);
                d = (d * (0.98 - 0.06 * progress)).max(4.20);
                elevation = 0.66 - 0.30 * progress;
                height = 0.98;
            } else if let Some(Cut::Victory(n)) = cut
                && let Some(i) = f.winner()
            {
                let t = (f32::from(n) / 230.).min(1.);
                mid = f.players[i].pos;
                d = 2.95 - 0.82 * t;
                yaw = (1.18 + 0.76 * t) * if i == 0 { -1. } else { 1. };
                height = 1.29 + t * 0.21;
            } else if fighting && let Phase::Ready(n) = f.phase {
                // The USA Paul run opens overhead at Dragon's Nest,
                // The Final Frontier and Pirate's Cove. Waterfall has
                // the level push-in, as do subsequent Arcade rounds.
                let overhead =
                    cut.is_some() && if g.story.is_some() { matches!(g.arena, 0 | 6 | 12) } else { f.round == 1 };
                let age = f32::from(f.ready_ticks().saturating_sub(n));
                if !overhead {
                    wide = 1. - smooth((age - 9.) / 51.);
                    d += (9.848 - d).max(0.) * wide;
                } else {
                    // The round opens wide. Keep the arena visible through
                    // the first READY frames, then descend and close in.
                    let descend = smooth((age - 12.) / 33.);
                    let zoom = smooth((age - 9.) / 51.);
                    let angle = 1.49 * (1. - descend);
                    let radius = d + (9.0 - d) * (1. - zoom);
                    elevation = radius * angle.sin();
                    d = radius * angle.cos();
                    height *= 0.56 + 0.44 * descend;
                }
            } else if cut.is_some()
                && let Some((side, frame)) = entrance
            {
                let t = f32::from(frame) / f32::from(f.intro_span(side));
                d = 2.12 - 0.77 * t;
                height = 1.13 + 0.41 * t;
                if side == 1 {
                    d -= 0.19 * t;
                    height -= 0.11 * t;
                }
                yaw = if side == 0 { -0.15 - 1.58 * t } else { 0.74 + 0.94 * t };
                elevation = if side == 0 { -0.58 * (1. - t) } else { 0.52 - 0.22 * t };
            }
            let direction = if awaiting {
                Vec2::X
            } else if matches!(cut, Some(Cut::Victory(_))) {
                axis
            } else {
                screen
            };
            let eye = mid + Vec2::from_angle(yaw).rotate(direction.perp()) * d;
            let eye_height = if g.arena == 5 && !preview && entrance.is_none() { 0.968 } else { 1.066 };
            let eye_height = if fighting {
                eye_y + 0.195 * wide
            } else if playing && g.arena != 5 {
                1.119 + 0.06 * (d - 4.76).max(0.)
            } else {
                eye_height + 0.11 * (d - 4.7)
            };
            let eye_height = eye_height + (height - eye_height) * level + shake;
            if playing {
                let (near, rise) = wall_camera(f, mid, eye);
                s.clip[0] = near.max(s.clip[0]);
                let weight = match f.phase {
                    Phase::Ready(n) => smooth(f32::from(f.ready_ticks().saturating_sub(n)) / 60.),
                    _ => 1.,
                };
                elevation += rise * weight;
            }
            s.eye = [eye.x, eye_height + elevation, eye.y];
            let solid = playing && borrowed::walled(&f.data, g.arena);
            let look = brawl::above_the_cut(solid, s.eye[1], height + shake, d, s.fov, s.clip[0]);
            s.target = [mid.x, look, mid.y];
            if !preview {
                let toward = (eye - mid).normalize_or(screen.perp());
                let floor = self.floor(data, f);
                let stage = self.arena(data, g.arena)?;
                stage.half = (f.players[0].pos - f.players[1].pos).length() * 0.5;
                stage.wide = borrowed::wide(s.fov, aspect);
                stage.stage(&mut s, Some((mid, toward)), Wear::new(f, floor))?;
            }
            let actors = if let Some((side, clip, t)) = cue
                && let Some(bank) = data.arcade.scenes.get(f.players[side].fighter).and_then(|s| s.acting.as_ref())
            {
                self.acting.cast(&bank.file, side, clip, t)?
            } else {
                Default::default()
            };
            let solo = if awaiting {
                Some(0)
            } else if let Some((side, clip, _)) = cue {
                clip.partner.is_none().then_some(side)
            } else if matches!(cut, Some(Cut::Victory(_))) {
                f.winner()
            } else {
                hero.or(entrance.map(|(side, _)| side))
            };
            let who = [0, 1].map(|i| data.flair(f.players[i].fighter, data.model(g.picks[i])));
            let moves = [0, 1].map(|i| f.players[i].moves(who[i]));
            let sheets = [who, moves].concat();
            self.flashes.begin(data, &sheets, g.arena, f.ticks, f.players[0].pos)?;
            for (i, p) in f.players.iter().enumerate() {
                if solo.is_some_and(|side| side != i) {
                    continue;
                }
                let c = data.model(g.picks[i]);
                let book = f.book(i);
                let body = &data.combat.fighters[p.fighter];
                let looped = matches!(
                    p.action,
                    Action::Idle | Action::Step(_) | Action::Block(_) | Action::CrouchWalk | Action::SideWalk(_)
                );
                let mut facing = p.facing(if i == 0 { axis } else { -axis });
                let (motion, tick, receiving) = p.motion(book);
                let (mut slot, mut frame) = entrance.map_or((motion, tick), |(_, frame)| (body.intro, frame));
                if p.action == Action::ProneRise && slot == 0x81b7 {
                    frame = frame.saturating_sub(5);
                }
                let mut looped = looped && !p.recovering();
                // Scenes are of the body, not of the style.
                let mut scene = entrance.is_some() || cue.is_some();
                if let Some(r) = &f.ranked {
                    let poses = &f.poses[i];
                    if awaiting {
                        scene = true;
                        let (fall, duration) = poses.fall.unwrap_or((0x81eb, 0));
                        let t = g.time as u16;
                        if t < duration && g.page == Page::Continue {
                            slot = fall;
                            frame = t;
                            looped = false;
                        } else {
                            slot = poses.loss.or(poses.defeated).unwrap_or(0x81eb);
                            frame = t.saturating_sub(duration);
                            looped = poses.loss.is_some();
                        }
                        facing = Vec2::X;
                    } else if matches!(r.cut, Cut::Victory(_))
                        && !f.finished()
                        && let Some(round) = poses.round
                    {
                        scene = true;
                        slot = round;
                    }
                }
                let acting = &actors[i];
                let mut victim = if let Some((side, clip, t)) = cue {
                    frame = t;
                    looped = false;
                    facing = if side == 0 { axis } else { -axis };
                    if i == side {
                        slot = clip.slot;
                        None
                    } else {
                        slot = clip.partner.as_ref().context("missing victory partner")?.slot;
                        Some(acting.body.as_ref().context("missing victory motion")?.as_slice())
                    }
                } else if let Action::Ground(crate::fight::Landing::Throw(hand)) = p.action
                    && slot == 0xffff
                {
                    Some(f.data.fighters[p.origin()].throws[hand].victim.as_slice())
                } else if receiving && slot & 0xc000 == 0x4000 {
                    Some(
                        f.data.fighters[p.origin()]
                            .reactions
                            .get(&slot)
                            .context("Missing target reaction")?
                            .frames
                            .as_slice(),
                    )
                } else {
                    None
                };
                if let Some(pair) = f.pair {
                    let t = &f.book(pair.attacker).throws[pair.hand];
                    facing = pair.axis;
                    if i == pair.attacker {
                        slot = t.attacker;
                    } else {
                        victim = Some(t.victim.as_slice());
                        slot = 0xffff;
                    }
                }
                let outfit = if i == 1 && cut.is_some() { rival(data, g) } else { None };
                let fighter = self.dressed(i + 1, &c.file, outfit)?;
                let pose = BattlePose {
                    receiving: receiving && matches!(p.action, Action::Guard(..) | Action::Stun(..)) && p.frame > 0,
                    slot,
                    frame,
                    looped: looped && f.pair.is_none() && entrance.is_none(),
                    victim,
                    acting,
                    copied: None,
                };
                let bones = if scene {
                    fighter.battle(body, &data.combat.common, pose)?
                } else {
                    fighter.fight(data, p, pose)?
                };
                let bones = if let Some(shot) = &acting.shot {
                    // The camera follows the authored root travel. Removing
                    // that travel here would move the actor out of frame.
                    shot.apply(&mut s);
                    // The stage key light alone leaves the eyes and
                    // inside of the mouth black during reverse angles.
                    s.ambient = [0.79, 0.78, 0.77];
                    s.lights[1] = Light {
                        toward: (Vec3::from(s.eye) - Vec3::from(s.target)).normalize().into(),
                        color: [0.32, 0.30, 0.27],
                    };
                    bones
                } else {
                    let mut bones = fighter.place(bones, if awaiting { Vec2::ZERO } else { p.pos }, facing)?;
                    if !awaiting && cue.is_none() {
                        for m in &mut bones {
                            m.w_axis.y += p.raise();
                        }
                    }
                    bones
                };
                if playing && f.pair.is_none() {
                    heads[i] = gaze::Head::read(&fighter.data, &bones);
                }
                if hero == Some(i)
                    && let Some(head) = gaze::Head::read(&fighter.data, &bones)
                {
                    // The shot is made for a grown human who stands. Gon is small, and the Doctor may lie.
                    let tall = head.eyes().y / 1.62;
                    s.target[1] = height * tall.clamp(0.3, 1.3);
                    let near = tall.clamp(0.65, 1.3);
                    s.eye[0] = mid.x + (s.eye[0] - mid.x) * near;
                    s.eye[2] = mid.y + (s.eye[2] - mid.y) * near;
                }
                // The demonstrations show them as well.
                if (playing || preview)
                    && !awaiting
                    && let Some(head) = gaze::Head::read(&fighter.data, &bones)
                {
                    let gap = f.players[0].pos.distance(f.players[1].pos);
                    flights.extend(Flight::from(p, book, head, facing, gap));
                }
                if vivid {
                    let who = [i, 1 - i].map(|i| if scene { who[i] } else { moves[i] });
                    let doing = match f.pair {
                        _ if let Some((side, clip, t)) = cue => Some(Doing::acts(clip, t, usize::from(i != side), who)),
                        Some(pair) => {
                            let side = usize::from(i != pair.attacker);
                            let throw = &f.book(pair.attacker).throws[pair.hand];
                            Some(Doing::held(throw, pair.hand, pair.frame, side, who))
                        }
                        None => Doing::of(p, book, &f.data.fighters[p.origin()], who),
                    };
                    let joints = flashes::joints(&fighter.data, &bones);
                    // The shots of the disc have their own ground plan.
                    let toward = if acting.shot.is_some() { Vec2::Y } else { facing };
                    self.flashes.watch(&data.combat.flashes, i, doing, &joints, toward);
                }
                let tick = if awaiting { g.time } else { s.tick };
                points[i] = if acting.shot.is_some() {
                    let root = bones[0].transform_point3(Vec3::ZERO);
                    [root.x, 0., root.z]
                } else {
                    [p.pos.x, 0., p.pos.y]
                };
                placed[i] = Some((bones, facing, Sample { tick, slot, frame, cinematic: acting.shot.is_some() }));
            }
            // Both targets must come from this frame, before either actor
            // turns. Otherwise side two would chase side one's correction.
            let playback = if replay.is_some() {
                Playback::Replay
            } else if !awaiting && matches!(cut, Some(Cut::Finish)) {
                Playback::Record
            } else {
                Playback::Live
            };
            for (i, pose) in placed.into_iter().enumerate() {
                let Some((mut bones, facing, sample)) = pose else { continue };
                let fighter = self.slots[i + 1].as_mut().context("missing placed fighter")?;
                if preview && i == 1 {
                    self.studio.draw(&mut s, &fighter.data, &bones, facing)?;
                } else {
                    let aim = gaze::aim(&f.players[i], heads[i], heads[1 - i].map(gaze::Head::focus));
                    fighter.poser.gaze.apply(&fighter.data, &mut bones, aim, sample, playback);
                    fighter.drape(data.model(g.picks[i]), &mut bones, sample, playback)?;
                    if let Some(rig) = &data.model(g.picks[i]).loose {
                        self.flashes.glow(&data.combat.flashes, who[i], &rig.aura, &fighter.data, &bones);
                    }
                    let tint = f.analysis_tint(i);
                    fighter.animate(&mut s, &bones, &[], tint)?;
                }
            }
            if let Some(h) = f.impact {
                let knockout = cut.is_some() && !h.blocked && f.players.iter().any(|p| p.hp == 0);
                sparks(&mut s, h, knockout);
            }
            if let Some(hit) = f.thud {
                scenery::dust(&mut s, hit, f.ticks);
            }
            flight::draw(&mut s, &flights);
            if playing || preview {
                self.flashes.struck(&data.combat.flashes, f.impact, 0.);
            }
            if vivid {
                self.flashes.draw(&data.combat.flashes, data.vapor(g.arena), &mut s)?;
            }
        } else if g.page == Page::Rankings {
            let angle = g.time as f32 * 0.0028;
            s.eye = [3.1 * angle.sin(), 1.32, 3.1 * angle.cos()];
            s.target = [0., 1.27, 0.];
        } else if g.page == Page::Gallery {
            let c = data.model(g.picks[0]);
            let (name, _) = &c.clips[g.clip];
            s.eye = [g.zoom * g.yaw.sin(), 1.24, g.zoom * g.yaw.cos()];
            let item = data.worn(g);
            let fighter = self.model(1, &c.file)?;
            let mut bones = fighter.pose(name, g.time, true, Vec2::ZERO, Vec2::Y)?;
            let sample = Sample { tick: g.time, slot: g.clip as u16, frame: g.time as u16, cinematic: false };
            fighter.drape(c, &mut bones, sample, Playback::Live)?;
            fighter.animate(&mut s, &bones, item.map_or(&[][..], |i| &i.hides), None)?;
            if let Some(item) = item {
                self.model(3, &item.file)?.animate(&mut s, &bones, &[], None)?;
            }
        } else {
            let yaw = g.time as f32 * 0.003;
            s.eye = [4.5 * yaw.sin(), 1.65, 4.5 * yaw.cos()];
        }
        if !matches!(g.page, Page::Stage | Page::Rankings) {
            s.shadow = Some(Shadow { toward: dir, floor: 0., alpha: dark, around: points });
            self.shade(&mut s)?;
        }
        self.show(&s, aspect);
        Ok(s)
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn the_city_stays_behind_a_duel_at_the_wall() -> anyhow::Result<()> {
        use crate::fight::melee::{Melee, Rule};
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let ids = [0, 3, 12, 6];
        let mut view = View::default();
        let mut g = Session { page: crate::Page::Melee, ..Default::default() };
        g.party.picks = ids.map(|id| crate::Pick { id, costume: 0 });
        g.party.arena = 22;
        let mut m = Melee::new(Rule::Teams, ids, [true; 4], data.combat.clone(), 22);
        m.f.difficulty = 4;
        m.f.set_seed(424);
        g.party.melee = Some(m);
        // At times the lens backs into a wall and cuts what is before it.
        let mut cut = 0;
        for t in 0..6000 {
            g.party.melee.as_mut().unwrap().tick(&kumite_sdk::Input::default());
            if t % 5 != 0 {
                continue;
            }
            let s = view.draw(&data, &g, 16. / 9.)?;
            if s.clip[0] <= 0.25 {
                continue;
            }
            cut += 1;
            let wide = |p: &&Part| p.ball.is_some_and(|b| b.radius > 60.) && p.rules.steady();
            let city: Vec<_> = view.slots[0].as_ref().unwrap().parts.iter().filter(wide).map(|p| p.id).collect();
            assert!(city.len() > 3, "{} wide parts", city.len());
            assert!(city.iter().all(|id| s.meshes.contains(id)), "a part of the city is gone");
            if cut == 20 {
                break;
            }
        }
        assert!(cut > 0, "the lens is never at a wall");
        Ok(())
    }

    pub(crate) fn disc_catalog() -> Result<Option<Catalog>> {
        use std::{fs::File, io::BufReader};
        let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(None) };
        let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
        sdk::set_handler(move |call| match call {
            sdk::Call::FileSize(path) => postcard::to_allocvec(&pak.size(path)?).ok(),
            sdk::Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
            _ => Some(vec![]),
        });
        Ok(Some(Catalog::load()?))
    }

    // A run at the first place of a stage, or of a room.
    fn campaign(data: &Catalog, crew: [crate::within::Crew; 4], stage: usize, room: &str) -> Result<Session> {
        use crate::within::{Progress, Run};
        let assets = data.within.as_ref().context("missing Devil Within")?;
        let mut run = Run::group(crew, Run::read(assets).context("no fighters")?);
        ensure!(run.begin(Progress { stage, room: room.into(), ..Default::default() }), "no room {room}");
        Ok(Session { page: Page::Within, within: run, ..Default::default() })
    }

    #[test]
    fn all_campaign_rooms_draw_with_their_people() -> Result<()> {
        use crate::within::Crew;
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let assets = data.within.as_ref().context("missing Devil Within")?;
        let alone = [Crew::Player, Crew::Nobody, Crew::Nobody, Crew::Nobody];
        let mut view = View::default();
        let mut count = 0;
        for (stage, level) in assets.stages.iter().enumerate() {
            for room in &level.rooms {
                let mut g = campaign(&data, alone, stage, room.id())?;
                while !view.prepare(&data, &g)? {}
                for _ in 0..90 {
                    g.within_tick(&Default::default());
                }
                let scene = view.draw(&data, &g, 4. / 3.)?;
                assert!(scene.meshes.len() > 1, "{}", room.file);
                assert_eq!(view.slots[0].as_ref().map(|m| m.file.as_str()), Some(room.file.as_str()));
                assert_eq!(scene.fog.is_some(), room.fog.is_some_and(|f| f[4] > f[3]));
                assert!(scene.target.iter().chain(&scene.eye).all(|v| v.is_finite()));
                let ids: std::collections::BTreeSet<_> = scene.meshes.iter().collect();
                assert_eq!(ids.len(), scene.meshes.len(), "{}", room.file);
                count += 1;
            }
        }
        assert_eq!(count, 37);
        Ok(())
    }

    #[test]
    fn every_fighter_of_the_campaign_has_a_motion_for_all_he_does() -> Result<()> {
        use crate::within::{Body, Run, tests::Action};
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let assets = data.within.as_ref().context("missing Devil Within")?;
        let all = Run::read(assets).context("no fighters")?;
        for who in &all.fighters {
            let mut view = View::default();
            let model = view.model(1, &assets.actors[&who.code])?;
            let strikes = (0..who.blows.len() as u8).map(Action::Strike);
            for action in Action::ALL.into_iter().chain(strikes) {
                for frame in [0, 20, 60] {
                    let mut body = Body::new(Vec3::ZERO, Vec2::Y, 1, false);
                    body.set(action);
                    body.frame = frame;
                    model.within_pose(&body, who).with_context(|| format!("{} {action:?} {frame}", who.code))?;
                }
            }
        }
        Ok(())
    }

    #[test]
    fn fights_load_a_model_a_frame_and_shade_covered_floors() -> Result<()> {
        use kumite_sdk::{Input, Key};
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let mut view = View::default();
        // Ice, haze and glass lie over the floor of these arenas.
        for (arena, covered) in [(10, true), (12, true), (4, true), (15, true), (17, false)] {
            let mut g = Session {
                arena,
                picks: [0, 1].map(|id| crate::Pick { id, ..Default::default() }),
                page: Page::Versus(crate::Mode::Versus),
                ..Default::default()
            };
            let mut loads = 0;
            while !view.prepare(&data, &g)? {
                loads += 1;
                assert!(loads <= 3, "arena {arena} never finishes loading");
            }
            assert!(loads >= 1);
            for _ in 0..600 {
                if g.page == Page::Battle {
                    break;
                }
                g.tick(&data, &Input { keys: vec![(0, Key::Start)], ..Default::default() });
            }
            assert_eq!(g.page, Page::Battle);
            assert_eq!(g.arena, arena);
            assert!(view.prepare(&data, &g)?, "the fight needs more than its Versus screen loaded");
            for _ in 0..400 {
                g.tick(&data, &Input::default());
            }
            let scene = view.draw(&data, &g, 20. / 9.)?;
            let shades = scene.meshes.iter().filter(|id| **id >= 5 * 4096).count();
            eprintln!("arena {arena}: {shades} shades, {:?}", scene.shadow);
            assert_eq!(shades > 0, covered, "arena {arena}");
        }
        Ok(())
    }

    #[test]
    fn loose_parts_of_a_room_follow_their_pieces() -> Result<()> {
        use crate::within::Crew;
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let alone = [Crew::Player, Crew::Nobody, Crew::Nobody, Crew::Nobody];
        let mut view = View::default();
        // Egypt has platforms that move by themselves.
        let mut g = campaign(&data, alone, 2, "egy_A_003")?;
        let mut far = 0_f32;
        for _ in 0..12 {
            for _ in 0..50 {
                g.within_tick(&Default::default());
            }
            view.draw(&data, &g, 4. / 3.)?;
            let room = view.slots[0].as_ref().context("no room")?;
            let place = g.within.place.as_ref().context("no place")?;
            for part in room.parts.iter().filter(|p| p.dynamic) {
                let name = &room.data.nodes[part.node].name;
                let Some(piece) =
                    place.pieces.iter().find(|p| p.name == *name && p.turn == Quat::IDENTITY && p.shown())
                else {
                    continue;
                };
                far = far.max(piece.shift.length());
                for (v, &i) in part.vertices.iter().zip(&part.source) {
                    let moved = Vec3::from(v.pos) - Vec3::from(room.data.vertices[i].pos);
                    assert!(moved.distance(piece.shift) < 0.001, "{name}");
                }
            }
        }
        assert!(far > 1., "nothing moved: {far}");
        Ok(())
    }

    #[test]
    fn blending_the_bones_first_moves_every_vertex_alike() -> Result<()> {
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let mut view = View::default();
        let actor = view.model(1, &data.within.as_ref().context("missing Devil Within")?.actors["jin"])?;
        let run = crate::within::Run::read(data.within.as_ref().context("no campaign")?).context("no fighters")?;
        let jin = crate::within::Body::new(Vec3::ZERO, Vec2::Y, 1, false);
        let bones = actor.within_pose(&jin, run.hero())?;
        let m = &actor.data;
        for p in &mut actor.parts {
            skin(&mut p.vertices, &p.source, m, &bones)?;
            for (out, &i) in p.vertices.iter().zip(&p.source) {
                let v = &m.vertices[i];
                let weights = || v.joints.into_iter().zip(v.weights).filter(|(_, w)| *w > 0.);
                let pos: Vec3 = weights().map(|(j, w)| bones[j as usize].transform_point3(v.pos.into()) * w).sum();
                let normal: Vec3 =
                    weights().map(|(j, w)| bones[j as usize].transform_vector3(v.normal.into()) * w).sum();
                assert!(pos.distance(out.pos.into()) < 0.0002);
                let turned = Vec3::new(out.normal[0], out.normal[1], out.normal[2]);
                assert!(normal.normalize_or_zero().distance(turned) < 0.001);
            }
        }
        Ok(())
    }

    #[test]
    fn a_full_group_enters_the_laboratory_and_leaves_no_models_behind() -> Result<()> {
        use crate::within::Crew;
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let mut view = View::default();
        let crew = [Crew::Player, Crew::Computer, Crew::Computer, Crew::Computer];
        let mut g = campaign(&data, crew, 0, "lab_A_001")?;
        let mut loads = 0;
        while !view.prepare(&data, &g)? {
            loads += 1;
        }
        // The room, what crates hold, four heroes in both forms and the guards.
        let all = 10 + g.within.cast.len();
        assert_eq!(loads, all);
        let scene = view.draw(&data, &g, 4. / 3.)?;
        assert_eq!(view.slots.iter().flatten().count(), all);
        let ids: std::collections::BTreeSet<_> = scene.meshes.iter().collect();
        assert_eq!(ids.len(), scene.meshes.len());
        for seat in 0..4 {
            let model = view.slots[hero_slot(seat)].as_ref().context("no hero")?;
            assert!(model.parts.iter().any(|p| ids.contains(&p.id)), "seat {seat}");
        }
        g = campaign(&data, [Crew::Player, Crew::Nobody, Crew::Nobody, Crew::Nobody], 0, "lab_A_006")?;
        view.draw(&data, &g, 4. / 3.)?;
        assert_eq!(view.slots.iter().flatten().count(), 4 + g.within.cast.len());
        Ok(())
    }

    // Go through the stages from place to place of their scripts.
    #[test]
    fn the_stages_of_tekken_force_draw_with_everybody() -> Result<()> {
        use crate::fight::raid::{BOSS, STAGES, Scene as Moment};
        use kumite_sdk::Input;
        use std::time::Instant;
        let Some(data) = disc_catalog()?.filter(|d| d.land.is_some()) else { return Ok(()) };
        for players in [1, 4] {
            let mut view = View::default();
            let mut g = Session::default();
            g.party.players = players;
            g.begin_force(&data);
            for stage in 0..STAGES {
                g.party.assault.as_mut().context("no raid")?.enter(stage);
                let t = Instant::now();
                let mut loads = 0;
                while !view.prepare(&data, &g)? {
                    loads += 1;
                }
                let load = t.elapsed();
                let r = g.party.assault.as_mut().context("no raid")?;
                r.scene = Moment::Play;
                let (mut times, mut most) = ([0.; 4], [0usize; 3]);
                const FRAMES: u32 = 240;
                for n in 0..FRAMES {
                    let t = Instant::now();
                    let r = g.party.assault.as_mut().context("no raid")?;
                    r.rules.timer = 3000;
                    r.tick(&Input {
                        pads: [if n % 40 < 3 { 1 } else { crate::button::RIGHT }; 4],
                        ..Default::default()
                    });
                    let tick = t.elapsed();
                    let t = Instant::now();
                    assert!(view.prepare(&data, &g)?);
                    let r = g.party.assault.as_ref().context("no raid")?;
                    let mut s = Scene::new([0., 1.45, 4.], [0., 1., 0.], 0.62);
                    view.assault(&data, &g, r, 20. / 9., &mut s)?;
                    let whole = t.elapsed();
                    let ids: std::collections::BTreeSet<_> = s.meshes.iter().collect();
                    assert_eq!(ids.len(), s.meshes.len(), "a part of stage {stage} is drawn twice");
                    let stage = view.slots[0].as_mut().context("no stage")?;
                    let t = Instant::now();
                    let mut only = Scene { meshes: vec![], tick: s.tick + 1, ..s.clone() };
                    stage.sight = batch::Sight::new(&s, 20. / 9.);
                    stage.stage(&mut only, None, Wear::default())?;
                    let scenery = t.elapsed();
                    let t = Instant::now();
                    let sight = batch::Sight::new(&s, 20. / 9.);
                    let packed = batch::pack(&s.meshes, &stage.parts, &stage.batches, sight.as_ref());
                    let pack = t.elapsed();
                    for (sum, t) in times.iter_mut().zip([tick, whole, scenery, pack]) {
                        *sum += t.as_secs_f64() * 1000. / f64::from(FRAMES);
                    }
                    let here = r.seats[..=BOSS].iter().filter(|s| s.present).count();
                    for (m, v) in most.iter_mut().zip([s.meshes.len(), packed.len(), here]) {
                        *m = (*m).max(v);
                    }
                }
                let parts = &view.slots[0].as_ref().context("no stage")?.parts;
                let moving: usize = parts.iter().map(|p| p.vertices.len()).sum();
                let sheets: usize = parts.iter().map(|p| p.sheet.len()).sum();
                println!(
                    "stage {} with {players}: {loads} loads {load:.1?}, tick {:.2} draw {:.2} (scenery {:.2}, pack {:.2}) ms, {} parts, {} meshes, {} packed, {} bodies, {moving} moving, {sheets} sheets",
                    stage + 1,
                    times[0],
                    times[1],
                    times[2],
                    times[3],
                    parts.len(),
                    most[0],
                    most[1],
                    most[2]
                );
                assert!(most[0] > 20 && most[2] >= players);
            }
        }
        Ok(())
    }

    #[test]
    fn every_prop_swaps_its_state_and_its_pieces_start_hidden() -> Result<()> {
        let Some(data) = disc_catalog()? else { return Ok(()) };
        for (arena, props) in data.combat.props.iter().enumerate().filter(|(_, p)| !p.is_empty()) {
            let stage = Model::load_with(&data.stages[arena].file, 0, None, props, &[])?;
            let count =
                |wear: &Wear, state| stage.parts.iter().filter(|p| p.state == state && wear.shows(state)).count();
            for k in 0..props.len() as u8 {
                // Some things have one state only. They vanish, leave a cloud
                // of pieces or get a crack.
                let has = |state| stage.parts.iter().any(|p| p.state == state);
                if arena < crate::ARENAS {
                    let prop = &props[usize::from(k)];
                    let named = [!prop.intact.is_empty(), !prop.broken.is_empty()];
                    assert_eq!([has(State::Intact(k)), has(State::Broken(k))], named, "arena {arena}, prop {k}");
                }
                let both = [has(State::Intact(k)), has(State::Broken(k))];
                let piece = |p: &Part| matches!(p.state, State::Piece(_, pieces) if pieces & (1 << k) != 0);
                assert!(both[0] || both[1] || stage.parts.iter().any(piece), "arena {arena}, prop {k}");
                for broken in [false, true] {
                    let wear = Wear { broken: u32::from(broken) << k, ..Default::default() };
                    let shown = [State::Intact(k), State::Broken(k), State::Loose].map(|s| count(&wear, s) > 0);
                    assert_eq!(shown, [!broken && both[0], broken && both[1], false], "arena {arena}, prop {k}");
                }
            }
        }
        Ok(())
    }

    #[test]
    fn falls_break_the_floor_of_the_disc_and_the_picture_shows_it() -> Result<()> {
        use crate::fight::{Fight, Mode};
        let Some(data) = disc_catalog()? else { return Ok(()) };
        for arena in [6, 7, 8, 9] {
            let props = &data.combat.props[arena];
            assert!(props.iter().any(|p| p.floor), "arena {arena}");
            let mut open = 0;
            for round in 0..12 {
                let ids = [round, (round + 7) % 33];
                let mut view = View::default();
                let fight = Fight::new(Mode::Demo, ids, data.combat.clone(), arena);
                let picks = ids.map(|id| crate::Pick { id, costume: 0 });
                let mut g = Session { page: Page::Battle, arena, picks, game: Some(fight), ..Default::default() };
                for t in 0..3000 {
                    let f = g.game.as_mut().context("no fight")?;
                    f.tick(&kumite_sdk::Input::default());
                    let f = f.clone();
                    // A landing shows from the next picture on.
                    let shown = view.floor(&data, &f);
                    let s = view.draw(&data, &g, 16. / 9.)?;
                    open = shown;
                    assert!(t > 0 || open == 0, "arena {arena} starts broken");
                    let stage = view.slots[0].as_ref().context("no stage")?;
                    let drawn = |state: State| stage.parts.iter().any(|p| p.state == state && s.meshes.contains(&p.id));
                    for k in (0..props.len() as u8).filter(|k| props[usize::from(*k)].floor) {
                        let hidden = if open & 1 << k == 0 { State::Broken(k) } else { State::Intact(k) };
                        assert!(!drawn(hidden), "arena {arena}, prop {k}, tick {t}");
                    }
                    if open != 0 {
                        println!("arena {arena}: {open:b} on tick {t} of {ids:?}");
                        break;
                    }
                }
                if open != 0 {
                    break;
                }
            }
            assert!(open != 0, "nothing breaks the floor of arena {arena}");
        }
        Ok(())
    }

    #[test]
    fn an_arena_loaded_ahead_of_the_fight_can_break() -> Result<()> {
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let breaks =
            |m: &Model| m.parts.iter().filter(|p| p.state != State::Always).map(|p| p.state).collect::<Vec<_>>();
        let mut seen = 0;
        for arena in 0..data.stages.len() {
            let props = &data.combat.props[arena];
            if props.is_empty() {
                continue;
            }
            let file = &data.stages[arena].file;
            let want = breaks(&Model::parse(read(file)?, file, false, None, props, &[])?);
            for group in [false, true] {
                let mut view = View::default();
                let mut g = Session { page: Page::Battle, arena, ..Default::default() };
                let f = crate::fight::Fight::new(crate::Mode::Versus, [0, 1], data.combat.clone(), arena);
                g.game = Some(f);
                if group {
                    use crate::fight::melee::{Melee, Rule};
                    g.page = Page::Melee;
                    g.party.arena = arena;
                    g.party.melee = Some(Melee::new(Rule::Teams, [0, 3, 12, 6], [true; 4], data.combat.clone(), arena));
                }
                // The arena comes first.
                view.prepare(&data, &g)?;
                let stage = view.slots[0].as_ref().context("no arena")?;
                assert!(&stage.file == file && breaks(stage) == want, "arena {arena}, group {group}");
            }
            seen += usize::from(!want.is_empty());
        }
        assert!(seen > 0, "no arena breaks");
        Ok(())
    }

    #[test]
    fn the_pieces_of_an_object_fly_from_where_it_stood() -> Result<()> {
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let mut seen = 0;
        for arena in crate::ARENAS..data.stages.len() {
            let props = &data.combat.props[arena];
            let mut stage = Model::load_with(&data.stages[arena].file, 0, None, props, &[])?;
            for (k, prop) in props.iter().enumerate() {
                let (min, max) = (Vec2::from(prop.min), Vec2::from(prop.max));
                let at = (min + max) * 0.5;
                let hit = Vec3::new(at.x, 1., at.y);
                for age in [1, 40] {
                    let wear =
                        Wear { broken: 1 << k, burst: Some((hit, Vec2::X, age)), prop: k as u8, ..Default::default() };
                    let s = Scene::new([at.x, 2., at.y + 5.], [at.x, 1., at.y], 0.62);
                    for i in stage.scenery(&s, None, wear)? {
                        let p = &stage.parts[i];
                        if !matches!(p.state, State::Piece(..)) || stage.heaps.way(p.state, k as u8).is_none() {
                            continue;
                        }
                        let sum: Vec3 = p.vertices.iter().map(|v| Vec3::from(v.pos)).sum();
                        let place = sum / p.vertices.len() as f32;
                        let place = Vec2::new(place.x, place.z);
                        // As far as the edge of the box, and a flight of at most 40 ticks.
                        let off = (place - place.clamp(min, max)).length();
                        assert!(
                            off < if age == 1 { 1.2 } else { 2.8 },
                            "arena {arena}, prop {k}, age {age}: {off} m away"
                        );
                        seen += 1;
                    }
                }
            }
        }
        assert!(seen > 400, "{seen} pieces");
        println!("{seen} pieces");
        Ok(())
    }

    #[test]
    fn borrowed_arenas_draw_from_all_sides_and_break() -> Result<()> {
        let Some(data) = disc_catalog()? else { return Ok(()) };
        for arena in crate::ARENAS..data.stages.len() {
            let props = &data.combat.props[arena];
            let mut stage = Model::load_with(&data.stages[arena].file, 0, None, props, &[])?;
            let mut f = crate::fight::Fight::new(crate::Mode::Practice, [16, 10], data.combat.clone(), arena);
            let corners: Vec<_> = data.combat.arenas[arena].iter().map(|w| Vec2::from(w.a)).collect();
            let (mut least, mut most, mut lens) = (usize::MAX, 0, 0f32);
            for (k, corner) in corners.iter().chain([&Vec2::ZERO]).enumerate() {
                let mid = *corner * 0.7;
                for side in 0..12 {
                    let toward = Vec2::from_angle(side as f32 * std::f32::consts::TAU / 12.);
                    f.players[0].pos = mid - toward.perp() * 0.8;
                    f.players[1].pos = mid + toward.perp() * 0.8;
                    let eye = mid + toward * 4.2;
                    let (near, rise) = wall_camera(&f, mid, eye);
                    assert!((0.04..=3.1).contains(&near) && (0. ..=0.72).contains(&rise));
                    let mut s = Scene::new([eye.x, 1.1, eye.y], [mid.x, 1.1, mid.y], 0.62);
                    s.tick = (k * 12 + side) as u32;
                    borrowed::light(&mut s, data.stages[arena].air.as_ref().unwrap());
                    s.clip[0] = near.max(s.clip[0]);
                    let broken = if side % 3 == 2 { u32::MAX } else { 0 };
                    let cracked = if side % 3 > 0 { u32::MAX } else { 0 };
                    let wear = Wear { broken, cracked, ..Default::default() };
                    stage.stage(&mut s, Some((mid, toward)), wear)?;
                    let ids: std::collections::HashSet<_> = s.meshes.iter().collect();
                    assert_eq!(ids.len(), s.meshes.len(), "a part of arena {arena} is drawn twice");
                    let before = |p: &&Part| {
                        p.skin.is_some()
                            && p.obstacle.is_some_and(|at| {
                                (at - mid).dot(toward) > 0.6 && (at - mid).perp_dot(toward).abs() < 3.5
                            })
                    };
                    let person = stage.parts.iter().filter(before).find(|p| ids.contains(&p.id));
                    assert!(person.is_none(), "somebody of arena {arena} stands before the lens");
                    (least, most, lens) = (least.min(ids.len()), most.max(ids.len()), lens.max(near));
                }
            }
            let crowd = stage.parts.iter().filter(|p| p.skin.is_some()).count();
            let moving: usize = stage.parts.iter().map(|p| p.vertices.len()).sum();
            println!(
                "{arena} {}: {} parts, {least} to {most} shown, {crowd} people, {moving} moving vertices, lens {lens:.2}",
                data.stages[arena].name,
                stage.parts.len()
            );
            assert!(least > 5);
        }
        Ok(())
    }

    #[test]
    fn pirates_cove_keeps_one_prop_state_and_a_stable_backdrop() -> Result<()> {
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let mut stage = Model::load_with(&data.stages[6].file, 0, None, &data.combat.props[6], &[])?;
        let parts = |label: &str| {
            stage
                .parts
                .iter()
                .filter(|p| stage.data.nodes[p.node].name.contains(label) && Wear::default().shows(p.state))
                .map(|p| p.id)
                .collect::<Vec<_>>()
        };
        for (intact, damaged) in
            [("DSNID1650_", "DSNID1651_"), ("DSNID1950_", "DSNID1951_"), ("DSNID1000_", "DSNID1001_")]
        {
            assert!(!parts(intact).is_empty() && parts(damaged).is_empty(), "{intact}");
        }
        let ship = parts("ship_O_MATRIX");
        let cave = parts("__O_OBJ_O_CUL_4");
        let lights = parts("AIM_CAM2");
        assert!(!lights.is_empty());
        let gate = parts("temae__");
        let crate_a = parts("DSNID1450_");
        assert!([&ship, &cave, &gate, &crate_a].iter().all(|ids| !ids.is_empty()));
        let mut f = crate::fight::Fight::new(crate::Mode::Practice, [16, 10], data.combat.clone(), 6);
        // These headings put the lens at the ship view, gate posts and crate.
        for (degrees, radius) in [(153_f32, 10.515), (249., 10.711), (287., 10.457), (288., 10.515), (299., 10.403)] {
            let toward = Vec2::from_angle(degrees.to_radians());
            let mid = toward * (radius - 4.2);
            f.players[0].pos = mid - toward.perp();
            f.players[1].pos = mid + toward.perp();
            let mut render = |offset: f32| -> Result<Vec<u32>> {
                let eye = toward * (radius + offset);
                let mut s = Scene::new([eye.x, 1.12, eye.y], [mid.x, 1.14, mid.y], 0.62);
                s.clip[0] = wall_camera(&f, mid, eye).0;
                assert!((s.clip[0] - (1.25 + offset)).abs() < 0.005);
                stage.stage(&mut s, Some((mid, toward)), Wear::default())?;
                Ok(s.meshes)
            };
            let inside = render(-0.14)?;
            assert_eq!(inside, render(0.14)?, "crossing at {degrees} degrees");
            assert!(ship.iter().chain(&cave).chain(&lights).all(|id| inside.contains(id)));
            if degrees == 153. {
                assert!(gate.iter().chain(&crate_a).all(|id| inside.contains(id)));
            } else if degrees == 299. {
                assert!(crate_a.iter().all(|id| !inside.contains(id)));
            } else {
                assert!(gate.iter().all(|id| !inside.contains(id)));
            }
        }
        // Slide along the left edge, with the camera still inside. A prop
        // crossing the fight plane must stay in the scene on both sides.
        for z in [-2., -1., 0.] {
            let mid = Vec2::new(-8., z);
            let eye = mid + Vec2::Y * 4.2;
            let mut s = Scene::new([eye.x, 1.12, eye.y], [mid.x, 1.14, mid.y], 0.62);
            f.players[0].pos = mid - Vec2::X;
            f.players[1].pos = mid + Vec2::X;
            s.clip[0] = wall_camera(&f, mid, eye).0;
            assert_eq!(s.clip[0], 0.04);
            stage.stage(&mut s, Some((mid, Vec2::Y)), Wear::default())?;
            let solid = stage.parts.iter().filter(|p| p.obstacle.is_some() && Wear::default().shows(p.state));
            assert!(solid.into_iter().all(|p| s.meshes.contains(&p.id)));
        }
        Ok(())
    }

    #[test]
    fn kazuya_victory_places_the_defeated_fighter_in_the_winners_shot() -> Result<()> {
        use crate::{Mode, Pick};
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let mut view = View::default();
        for side in 0..2 {
            let mut g = Session {
                cursor: if side == 0 { 1 } else { 3 },
                arena: 13,
                picks: [Pick { id: 16, costume: 1 }, Pick { id: 8, costume: 1 }],
                ..Default::default()
            };
            g.picks.swap(0, side);
            g.begin(&data, if side == 0 { Mode::Arcade } else { Mode::Versus }, true);
            let f = g.game.as_mut().unwrap();
            f.phase = Phase::Result(119);
            f.wins[side] = f.goal;
            f.players[1 - side].hp = 0;
            // PCSX2, Poolside, Kz_Win_A and Kz_Win_A_y. COM counters
            // 8, 71, 95 and 168 are one-based. Positions are in metres.
            for (t, x, z) in
                [(7, 0.493224, 0.048855), (70, 0.492878, 0.073178), (94, 0.493272, 0.057630), (167, 0.492720, 0.065396)]
            {
                let f = g.game.as_mut().unwrap();
                if let Some(r) = &mut f.ranked {
                    r.cut = Cut::Victory(t);
                } else {
                    f.players[side].action = Action::Win;
                    f.players[side].frame = t;
                }
                let scene = view.draw(&data, &g, 4. / 3.)?;
                if t == 94 {
                    assert!(Vec3::from(scene.eye).distance(Vec3::new(0.728923, 1.226033, 2.672121)) < 0.00002);
                    assert!(Vec3::from(scene.target).distance(Vec3::new(0.323907, 1.191454, 0.701742)) < 0.00002);
                }
                for i in 0..2 {
                    assert!(scene.meshes.iter().any(|&id| id as usize / 4096 == i + 1));
                    let m = view.slots[i + 1].as_ref().unwrap();
                    let pose = m.poser.blend.as_ref().unwrap();
                    assert!(pose.cinematic && pose.frame == t);
                    if i != side {
                        let pelvis = pose.globals(&m.data)[m.data.joints[0]].w_axis.truncate();
                        assert!(pelvis.distance(Vec3::new(x, 1.724569, z)) < 0.00002, "{t} {pelvis:?}");
                    }
                }
            }
            // The next solo cut must not reuse the cached partner.
            let f = g.game.as_mut().unwrap();
            f.poses[side].victory = Some(data.arcade.scenes[16].victory[1].clone());
            let scene = view.draw(&data, &g, 4. / 3.)?;
            assert!(!scene.meshes.iter().any(|&id| id as usize / 4096 == 2 - side));
        }
        Ok(())
    }

    #[test]
    fn arcade_colors_skip_the_stock_shade_in_each_group() -> Result<()> {
        let map = crate::book::Swatch {
            texture: 0,
            group: 1,
            default: 3,
            width: 2,
            height: 1,
            indices: vec![255, 4],
            colors: (0..2048).map(|i| [(i / 256) as u8, i as u8, 3, 255]).collect(),
        };
        let mut image = [77; 8];
        apply_palette(&map, [0, 3, 8], &mut image)?;
        assert_eq!(image, [77; 8]);
        for (choice, slot) in [(0, 0), (2, 2), (4, 3), (8, 7)] {
            apply_palette(&map, [3, choice, 3], &mut image)?;
            assert_eq!(image, [slot, 255, 3, 255, slot, 4, 3, 255]);
        }
        assert!(apply_palette(&map, [0, 9, 0], &mut image).is_err());
        assert!(apply_palette(&map, [0; 3], &mut image[..4]).is_err());
        Ok(())
    }

    #[test]
    fn wall_camera_stops_before_fighters_and_releases_in_open_space() {
        use crate::book::{Combat, Wall};
        use crate::fight::{Fight, Mode};
        let data =
            Combat { arenas: vec![vec![Wall { a: [-4., 2.], b: [4., 2.], normal: [0., -1.] }]], ..Default::default() };
        let mut f = Fight::new(Mode::Versus, [0, 1], Arc::new(data), 0);
        let origin = Vec2::ZERO;
        assert_eq!(wall_camera(&f, origin, -Vec2::Y * 5.), (0.04, 0.));
        let (near, rise) = wall_camera(&f, origin, Vec2::Y * 5.);
        assert!(near > 3. && near < 4. && rise > 0.);
        f.players[1].pos.y = 1.72;
        let (near, _) = wall_camera(&f, origin, Vec2::Y * 5.);
        assert!(near <= 5. - 1.72 - 1.14);
    }

    #[test]
    fn hit_light_stays_at_the_contact_and_fades_in_place() {
        let mut scene = Scene::new([0., 1., 4.], [0., 1., 0.], 0.62);
        let mut hit = crate::fight::Impact {
            drift: Vec2::ZERO,
            point: Vec2::new(-2., 0.5),
            height: 1.25,
            age: 0,
            blocked: false,
            by: None,
        };
        sparks(&mut scene, hit, true);
        let (first, position) = scene.flash.unwrap();
        assert_eq!(position, [-2., 1.25, 0.5]);
        assert_eq!(scene.sparks.as_ref().unwrap().1.len(), 12 * size_of::<Vertex>());
        hit.age = 10;
        sparks(&mut scene, hit, true);
        let (later, point) = scene.flash.unwrap();
        assert_eq!(position, point);
        assert!(later.iter().zip(first).all(|(&c, before)| c > 0. && c < before));
    }
}
