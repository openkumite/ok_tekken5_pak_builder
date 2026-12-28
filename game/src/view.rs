//! One stage and up to two fighters, resident only while used.
//! Fighter vertices have up to four joint influences. Crowd members each
//! have their own skeleton, and share geometry in the original GLB.
#[path = "acting.rs"]
mod acting;
#[path = "cloth.rs"]
mod cloth;
#[path = "gaze.rs"]
mod gaze;
#[path = "layers.rs"]
mod layers;
#[path = "mannequin.rs"]
mod mannequin;
use crate::{Catalog, Page, Session, fight::Action, glb};
use crate::{
    book::Book,
    fight::{Phase, ranked::Cut},
};
use anyhow::{Context, Result, anyhow, ensure};
use cloth::{Playback, Sample};
use glam::{Mat4, Quat, Vec2, Vec3};
use kumite_assets::console::formats::gltf_model::{self as model, ModelData, Track};
use kumite_sdk::{
    self as sdk,
    scene::{self, Filter, Light, Scene, Shadow, Surface, Vertex},
};
use ok_tekken5_converter::{helpers, math, motion, skeleton};

const PIRATES_COVE: &str = "arenas/06.glb";

// The disc includes alternate states for the same prop at the same
// coordinates. Submitting both makes the chest lids flash over the hull.
// Keep the intact row (IDs ending in 50) and omit its broken variants.
fn cove_hidden(name: &str) -> bool {
    if name.contains("_DRWOFF_") {
        return true;
    }
    let Some((_, id)) = name.split_once("_DSNID") else { return false };
    matches!(
        id.split('_').next(),
        Some("1451" | "1551" | "1651" | "1653" | "1751" | "1851" | "1951" | "1953" | "2051" | "2053")
    )
}

fn vertical(horizontal: f32) -> f32 {
    2. * ((horizontal.to_radians() * 0.5).tan() * 0.75).atan()
}

// Keep the camera on the same side of the fight when the view crosses
// the ring. Clip foreground scenery up to the wall, stopping short of
// either fighter, and raise the eye gradually as the ring closes in.
fn wall_camera(f: &crate::fight::Fight, mid: Vec2, eye: Vec2) -> (f32, f32) {
    let ray = eye - mid;
    let d = ray.length();
    let toward = ray.normalize_or_zero();
    let mut exit = f32::INFINITY;
    for w in &f.data.arenas[f.arena] {
        let n = Vec2::from(w.normal);
        let outward = -toward.dot(n);
        if outward > 0.001 {
            exit = exit.min((mid - Vec2::from(w.a)).dot(n) / outward);
        }
    }
    let front = f.players.iter().map(|p| (p.pos - mid).dot(toward)).fold(0., f32::max);
    // The Cove gate and stacked crates project into the ring. Clip only
    // the foreground at the lens, never an entire object at the fighters'
    // midpoint. Keep the camera rise tied to the actual collision wall.
    let clearance = if f.arena == 6 { 1.25 } else { 0.25 * smooth(d - exit) };
    let near = (d - exit + clearance).min(d - front - 1.15).max(0.04);
    (near, 0.72 * smooth((d - exit) / d.max(0.1)))
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0., 1.);
    t * t * (3. - 2. * t)
}

fn read(file: &str) -> Result<Vec<u8>> {
    sdk::file(&format!("assets/{file}")).with_context(|| format!("Missing {file}"))
}

// Keep the impact materials outside the four model slots.
const IMPACT: u32 = 4 * 4096;
fn sparks(scene: &mut Scene, hit: crate::fight::Impact, knockout: bool) {
    let age = f32::from(hit.age);
    let spray = !hit.blocked && !knockout;
    let radius = if spray {
        0.13 + (0.019 + 0.006 * smooth((hit.drift.length() - 0.038) * 110.)) * age.min(19.)
    } else if hit.blocked {
        0.34
    } else {
        0.22 + 0.073 * age.min(5.)
    };
    let normal = (Vec3::from(scene.eye) - Vec3::from(scene.target)).normalize();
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
        IMPACT + 34 + u32::from(hit.age.min(14))
    } else {
        sprite(radius, color, 0.002, 0.998);
        // The red burst grows for about twenty frames. Play the last
        // four scattered frames at full speed as it dissipates.
        if hit.blocked {
            IMPACT + 17 + u32::from(hit.age.min(15))
        } else {
            IMPACT + u32::from(if hit.age < 22 { hit.age / 2 } else { hit.age - 10 }.min(15))
        }
    };
    scene.sparks = Some((texture, bytemuck::cast_slice(&vertices).to_vec()));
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

pub fn story_picture(file: &str) -> Result<()> {
    let img = image::load_from_memory_with_format(&read(file)?, image::ImageFormat::Png)?.into_rgba8();
    ensure!(sdk::texture(crate::ui::STORY, [img.width(), img.height()], true, &img), "Cannot load {file}");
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
    for (i, person) in data.roster.iter().enumerate() {
        if let Some(file) = &data.fighters[person.first].portrait {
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

struct Part {
    id: u32,
    node: usize,
    // A dynamic mesh has one source index per uploaded vertex.
    source: Vec<usize>,
    vertices: Vec<Vertex>,
    scroll: Vec2,
    layer: layers::Layer,
    skin: Option<usize>,
    local: Option<Mat4>,
    film: bool,
    plant: bool,
    // Centre of an above-ground scenery part. The camera can move
    // outside the ring, leaving fences and pillars in the foreground.
    obstacle: Option<Vec2>,
}

struct BattlePose<'a> {
    receiving: bool,
    slot: u16,
    frame: u16,
    looped: bool,
    victim: Option<&'a [motion::Frame]>,
    acting: &'a acting::Acting,
}

struct Shared {
    slot: u16,
    frames: Vec<motion::Frame>,
    rig: Vec<skeleton::Bone>,
    scale: f32,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PoseId {
    Battle(u16),
    Within(&'static str),
}

struct Blend {
    frame: u16,
    cinematic: bool,
    slot: PoseId,
    from: Vec<model::Node>,
    current: Vec<model::Node>,
}

struct Model {
    shades: Option<[u8; 3]>,
    shared: Option<Shared>,
    blend: Option<Blend>,
    cloth: Option<cloth::Simulation>,
    gaze: gaze::Tracker,
    file: String,
    data: ModelData,
    parts: Vec<Part>,
    materials: Vec<u32>,
    skins: Vec<Vec<(usize, Mat4)>>,
}
impl Drop for Model {
    fn drop(&mut self) {
        for part in &self.parts {
            scene::mesh(part.id, 0, Surface::Scenery, false, &[], &[]);
        }
        for &id in &self.materials {
            scene::material(id, [0, 0], Filter::Smooth, &[]);
        }
    }
}

fn skin(vertices: &mut [Vertex], source: &[usize], data: &ModelData, bones: &[Mat4]) -> Result<()> {
    for (out, &i) in vertices.iter_mut().zip(source) {
        let v = &data.vertices[i];
        let (mut p, mut n) = (Vec3::ZERO, Vec3::ZERO);
        for (j, w) in v.joints.into_iter().zip(v.weights) {
            if w > 0. {
                let m = bones.get(j as usize).context("joint outside the skeleton")?;
                p += m.transform_point3(v.pos.into()) * w;
                n += m.transform_vector3(v.normal.into()) * w;
            }
        }
        out.pos = p.into();
        out.normal = n.normalize_or_zero().extend(0.).into();
    }
    Ok(())
}

impl Model {
    fn load(file: &str, slot: usize, outfit: Option<([u8; 3], &str)>) -> Result<Self> {
        let mut maps = Vec::<crate::book::Swatch>::new();
        if let Some((_, path)) = outfit {
            let bytes = read(path)?;
            maps = postcard::from_bytes(bytes.strip_prefix(b"T5CL").context("bad palette file")?)?;
        }
        let mut bytes = read(file)?;
        let info = glb::prepare(&mut bytes)?;
        let data = ModelData::from_glb(&bytes).map_err(|e| anyhow!("{file}: {e}"))?;
        drop(bytes);
        let actor = slot != 0;
        ensure!(!data.prims.is_empty() && data.prims.len() < 4096 && data.images.len() < 4096, "Invalid model {file}");
        let base = slot as u32 * 4096;
        let mut this = Self {
            shades: outfit.map(|v| v.0),
            shared: None,
            blend: None,
            cloth: None,
            gaze: Default::default(),
            file: file.into(),
            data,
            parts: vec![],
            materials: vec![],
            skins: vec![],
        };
        let m = &mut this.data;
        let mut looks = vec![None; m.images.len()];
        for mat in &info.materials {
            if let Some(i) = mat["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64() {
                *looks.get_mut(i as usize).context("invalid texture")? = Some(mat);
            }
        }
        let moonlit = file.ends_with("arenas/05.glb");
        let cove = file.ends_with(PIRATES_COVE);
        let spans = if actor { Vec::new() } else { layers::ranges(m, moonlit, &looks)? };
        let mut layers = vec![layers::Layer::default(); looks.len()];
        for (i, mut im) in m.images.drain(..).enumerate() {
            let Some(mat) = looks[i] else { continue };
            if let Some((shades, _)) = outfit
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
            let id = base + i as u32;
            if let Some(Some(span)) = spans.get(i) {
                let scroll_y = mat["extras"]["scroll"][1].as_f64().unwrap_or_default();
                layers[i] = layers::Layer::prepare(&mut im, span.clone(), scroll_y != 0.);
            }
            let filter = layers[i].filter();
            ensure!(scene::material(id, [im.width, im.height], filter, &im.rgba), "Cannot load texture in {file}");
            this.materials.push(id);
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
            ensure!(!m.joints.is_empty() && (slot == 3 || !m.clips.is_empty()), "Incomplete fighter {file}");
        }
        for (i, p) in m.prims.iter().enumerate() {
            let node = p.node as usize;
            if cove && cove_hidden(&m.nodes[node].name) {
                continue;
            }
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
            } else if extras["blend"] == "additive" {
                Surface::Additive
            } else if plant || mat["alphaMode"] == "BLEND" {
                Surface::Translucent
            } else {
                Surface::Scenery
            };
            let dynamic = m.nodes[node].name == crate::within::DOOR_NAME
                || plant
                || actor
                || skin.is_some()
                || scroll != Vec2::ZERO
                || (moves && !film);
            // The SDK loader applies rest transforms to unskinned vertices.
            let local = if !actor && skin.is_some() {
                Some(rest[node])
            } else if moves && dynamic && rest[node].determinant() != 0. {
                Some(rest[node].inverse())
            } else {
                None
            };
            let start = p.first_index as usize;
            let ix = m.indices.get(start..start + p.count as usize).context("bad triangle list")?;
            let lo = *ix.iter().min().context("empty primitive")? as usize;
            let hi = *ix.iter().max().context("empty primitive")? as usize;
            let slice = m.vertices.get(lo..=hi).context("bad vertex")?;
            let vertices: Vec<_> = slice
                .iter()
                .map(|v| {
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
                        _ => [1., 1., 1., 1.],
                    };
                    Vertex {
                        pos: v.pos,
                        normal: Vec3::from(v.normal).extend(0.).into(),
                        uv: layer.uv(v.uv, Vec2::ZERO),
                        color,
                        material,
                    }
                })
                .collect();
            let indices: Vec<_> = ix.iter().map(|i| i - lo as u32).collect();
            let id = base + i as u32;
            ensure!(
                scene::mesh(id, base + texture as u32, surface, dynamic, &vertices, &indices),
                "Rejected mesh in {file}"
            );
            let source = if dynamic { (lo..=hi).collect() } else { vec![] };
            let obstacle = if can_obstruct {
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
                (perimeter && max.y > 0.04 && min.y < 4.).then_some(centre)
            } else {
                None
            };
            let vertices = if dynamic { vertices } else { vec![] };
            this.parts.push(Part { id, node, source, vertices, scroll, layer, skin, local, film, plant, obstacle });
        }
        m.indices.clear();
        m.prims.clear();
        Ok(this)
    }

    fn pose(&self, name: &str, frame: u32, looped: bool, pos: Vec2, facing: Vec2) -> Result<Vec<Mat4>> {
        let m = &self.data;
        let clip = m.clips.get(name).with_context(|| format!("Missing {name} in {}", self.file))?;
        let time = frame as f32 / 60.;
        let t = if looped && clip.duration > 0. { time % clip.duration } else { time.min(clip.duration) };
        self.place(model::pose(m, Some(clip), t, false), pos, facing)
    }
    fn sample_clip(&self, nodes: &mut [model::Node], name: &str, frame: u32, looped: bool) -> Result<()> {
        let c = self.data.clips.get(name).with_context(|| format!("Missing {name} in {}", self.file))?;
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

        Ok(())
    }

    fn within_pose(&mut self, body: &crate::within::Body, hero: bool) -> Result<Vec<Mat4>> {
        let (name, tick, looped) = body.motion(hero);
        let mut nodes = self.data.nodes.clone();
        self.sample_clip(&mut nodes, name, tick, looped)?;
        // Jump11 carries the jump in its hip channel. Remove the gameplay
        // displacement before crossfading into an aerial attack, then add
        // it once to the placed skeleton, including on the landing tick.
        if name == "naco_jump11" {
            let root = self.data.joints[2];
            nodes[root].t.y -= body.height() * 1000.;
        }
        let receiving = matches!(name, "Tco_y_kao100" | "Tco_y_hara" | "naco_gurd2hm");
        let bones = self.finish_pose(
            nodes,
            PoseId::Within(name),
            body.frame.min(u16::MAX as u32) as u16,
            looped,
            receiving,
            false,
        );
        let mut bones = self.place(bones, body.pos, body.facing)?;
        for m in &mut bones {
            m.w_axis.y += crate::within::FLOOR + body.height();
        }
        Ok(bones)
    }

    // The common motions have no copies in the costume GLBs. Decode one
    // clip on demand, then apply its local rotations to this fighter's rig.
    fn battle(&mut self, book: &Book, common: &[u8], pose: BattlePose<'_>) -> Result<Vec<Mat4>> {
        let BattlePose { slot, frame, looped, victim, acting, receiving } = pose;
        let mut nodes = self.data.nodes.clone();
        if slot & 0x8000 != 0 || victim.is_some() {
            if self.shared.as_ref().is_none_or(|c| c.slot != slot) {
                let bank = motion::Bank::parse(common)?;
                let frames = if victim.is_some() {
                    vec![]
                } else {
                    let offset = bank.offsets.get((slot & 0x7fff) as usize).context("unknown common motion")?;
                    bank.decode(*offset)?
                };
                self.shared = Some(Shared {
                    slot,
                    frames,
                    rig: skeleton::parse(&book.skeleton)?,
                    scale: skeleton::scale(&book.skeleton)?,
                });
            }
            let c = self.shared.as_ref().context("missing shared clip")?;
            let frames = victim.unwrap_or(&c.frames);
            let count = frames.len();
            let i = if looped { usize::from(frame) % count } else { usize::from(frame).min(count - 1) };
            let (place, mut rot) = motion::pose(&frames[i], c.scale);
            rot.extend(helpers::turns_for(&c.rig, &rot, &book.helpers));
            for (j, r) in rot {
                if let Some(&k) = self.data.joints.get(j) {
                    nodes[k].r = Quat::from_array(math::quat(r)).normalize();
                }
            }
            nodes[self.data.joints[0]].t = place.into();
        } else {
            let name = format!("a_{slot:04}");
            self.sample_clip(&mut nodes, &name, u32::from(frame), looped)?;
        }
        if acting.shot.is_some() {
            // Body export stores forward travel with the opposite sign.
            // Cinematics use the unmodified stage-space root and lens.
            nodes[self.data.joints[0]].t.z *= -1.;
        }
        acting.apply(&mut nodes, &self.data.joints);
        Ok(self.finish_pose(nodes, PoseId::Battle(slot), frame, looped, receiving, acting.shot.is_some()))
    }

    fn finish_pose(
        &mut self,
        mut nodes: Vec<model::Node>,
        slot: PoseId,
        frame: u16,
        looped: bool,
        receiving: bool,
        cinematic: bool,
    ) -> Vec<Mat4> {
        // Blend joint-local poses before skinning so a switch never shortens
        // a limb. During hit stop, repeated draws use the same source pose.
        let history = self.blend.get_or_insert_with(|| Blend { frame, slot, cinematic, from: vec![], current: vec![] });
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
                n.r = prev.r.slerp(n.r, t);
                if !receiving || i != self.data.joints[0] {
                    n.t = prev.t.lerp(n.t, t);
                }
            }
        }
        history.current = nodes;
        let globals = model::rest_globals(&history.current);
        self.data.joints.iter().zip(&self.data.inverse_bind).map(|(&j, ib)| globals[j] * *ib).collect()
    }
    fn place(&self, mut bones: Vec<Mat4>, pos: Vec2, facing: Vec2) -> Result<Vec<Mat4>> {
        let m = &self.data;
        // Remove root travel in the fight plane. Simulation controls spacing.
        let hip = (*bones.first().context("missing hips")? * m.inverse_bind[0].inverse()).w_axis;
        let place = Mat4::from_translation(Vec3::new(pos.x, 0., pos.y))
            * Mat4::from_rotation_y(facing.x.atan2(facing.y))
            * Mat4::from_translation(Vec3::new(-hip.x, 0., -hip.z));
        for bone in &mut bones {
            *bone = place * *bone;
        }
        Ok(bones)
    }
    fn drape(
        &mut self,
        costume: &crate::Costume,
        bones: &mut [Mat4],
        sample: Sample,
        playback: Playback,
    ) -> Result<()> {
        if let Some(rig) = &costume.cloth {
            if self.cloth.is_none() {
                self.cloth = Some(cloth::Simulation::new(rig, &self.data)?);
            }
            if let Some(sim) = &mut self.cloth {
                sim.apply(rig, &self.data, bones, sample, playback);
            }
        }
        Ok(())
    }
    fn animate(&mut self, s: &mut Scene, bones: &[Mat4], hidden: &[String], tint: Option<[f32; 3]>) -> Result<()> {
        let m = &self.data;
        for p in &mut self.parts {
            if hidden.contains(&m.nodes[p.node].name) {
                continue;
            }
            skin(&mut p.vertices, &p.source, m, bones)?;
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

    fn stage(&mut self, s: &mut Scene, plane: Option<(Vec2, Vec2)>) -> Result<()> {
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
        // The Cove has long side walls. Keep their visible ends until the
        // lens approaches the wall itself, even when both fighters move left.
        let limit = if self.file.ends_with(PIRATES_COVE) {
            let [x, _, z] = s.eye;
            plane.map_or(0., |(mid, _)| ((Vec2::new(x, z) - mid).length() - s.clip[0] - 1.15).max(0.))
        } else {
            0.
        };
        for p in &mut self.parts {
            if let (Some((mid, toward)), Some(centre)) = (plane, p.obstacle)
                && s.clip[0] > 0.04
                && (centre - mid).dot(toward) > limit
            {
                continue;
            }
            if p.film && nodes[p.node].s.x < 0.5 {
                continue;
            }
            if !p.vertices.is_empty() {
                if let Some(k) = p.skin {
                    let rest = p.local.context("missing crowd transform")?;
                    let bones: Vec<_> = self
                        .skins
                        .get(k)
                        .context("missing crowd skin")?
                        .iter()
                        .map(|&(j, inv)| globals[j] * inv * rest)
                        .collect();
                    skin(&mut p.vertices, &p.source, m, &bones)?;
                } else if let Some(inv) = p.local {
                    let matrix = globals[p.node] * inv;
                    for (v, &i) in p.vertices.iter_mut().zip(&p.source) {
                        v.pos = matrix.transform_point3(m.vertices[i].pos.into()).into();
                    }
                }
                // Thin out grass in front of the fight plane so the players' legs
                // remain visible when the camera changes sides.
                if p.plant {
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
                    for (v, &i) in p.vertices.iter_mut().zip(&p.source) {
                        v.uv = p.layer.uv(m.vertices[i].uv, p.scroll * seconds);
                    }
                }
                ensure!(scene::mesh_move(p.id, &p.vertices), "Cannot animate scenery");
            }
            s.meshes.push(p.id);
        }
        Ok(())
    }
}

struct StoryBanks {
    file: String,
    body: Vec<u8>,
    acting: Vec<u8>,
}

#[derive(Default)]
pub struct View {
    acting: acting::Bank,
    story: Option<std::rc::Rc<StoryBanks>>,
    slots: [Option<Model>; 4],
    studio: mannequin::Studio,
}
impl View {
    fn model(&mut self, slot: usize, file: &str) -> Result<&mut Model> {
        self.dressed(slot, file, None)
    }
    fn dressed(&mut self, slot: usize, file: &str, outfit: Option<([u8; 3], &str)>) -> Result<&mut Model> {
        let entry = &mut self.slots[slot];
        if entry.as_ref().is_none_or(|m| m.file != file || m.shades != outfit.map(|v| v.0)) {
            *entry = None;
            *entry = Some(Model::load(file, slot, outfit)?);
        }
        entry.as_mut().context("Missing model")
    }
    fn laboratory(&mut self, assets: &crate::within::Assets, run: &crate::within::Run, s: &mut Scene) -> Result<()> {
        use crate::within::FLOOR;
        let p = run.jin.pos;
        s.tick = run.ticks;
        (s.eye, s.target, s.fov) = run.lens();
        s.clip = [0.06, 180.];
        s.ambient = [0.62, 0.66, 0.71];
        let room = self.model(0, &assets.room.file)?;
        for part in &mut room.parts {
            let name = &room.data.nodes[part.node].name;
            if name == crate::within::DOOR_NAME {
                // Frame, glass and logo are separate primitives on one node.
                // Always offset the rest vertices, even on pause and retry.
                for (v, &index) in part.vertices.iter_mut().zip(&part.source) {
                    v.pos[1] = room.data.vertices[index].pos[1] + run.door_height();
                }
                ensure!(scene::mesh_move(part.id, &part.vertices), "Cannot slide laboratory door");
            }
            if !run.hidden(name) {
                s.meshes.push(part.id);
            }
        }
        if let Some(hit) = run.impact {
            sparks(s, hit, false);
        }
        let mut points = [[p.x, FLOOR, p.y]; 2];
        for (i, body) in std::iter::once(&run.jin).chain(&run.soldiers).enumerate() {
            if body.hp == 0 && body.frame > 75 && i != 0 {
                continue;
            }
            let file = if i == 0 { &assets.jin.file } else { &assets.soldier.file };
            let actor = self.model(i + 1, file)?;
            let bones = actor.within_pose(body, i == 0)?;
            actor.animate(s, &bones, &[], None)?;
            if i != 0 && body.hp > 0 && body.pos.distance(p) < 7. {
                points[1] = [body.pos.x, FLOOR, body.pos.y];
            }
        }
        s.shadow = Some(Shadow { toward: s.lights[0].toward, floor: FLOOR, alpha: 0.55, around: points });
        Ok(())
    }

    pub fn draw(&mut self, data: &Catalog, g: &Session, aspect: f32) -> Result<Scene> {
        let mut s = Scene::new([0., 1.45, 4.], [0., 1., 0.], 0.62);
        s.clip = [0.04, 6000.];
        s.background = Some([29, 31, 42]);
        s.ambient = [0.66, 0.64, 0.66];
        let dir = [0.36, 0.84, 0.4];
        s.lights[0] = Light { toward: dir, color: [0.54, 0.49, 0.44] };
        s.lights[1] = Light { toward: [-0.4, 0.44, -0.8], color: [0.23, 0.29, 0.38] };
        if g.page == Page::Within {
            let assets = data.within.as_ref().context("missing Devil Within assets")?;
            if let Some(tour) = &g.tour {
                let room = tour.room(assets);
                s.eye = tour.eye.into();
                s.target = (tour.eye + tour.forward()).into();
                s.fov = vertical(76.);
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
                s.meshes.extend(model.parts.iter().map(|p| p.id));
            } else {
                self.laboratory(assets, &g.within, &mut s)?;
            }
            scene::show(Some(s.clone()));
            return Ok(s);
        }
        if let Some((banks, performance)) = g.performance(data) {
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
            let banks = self.story.clone().context("missing performance data")?;
            let mut lens = None;
            let mut points = [[0.; 3]; 2];
            s.tick = g.time;
            self.model(0, &data.stages[g.arena].file)?.stage(&mut s, None)?;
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
            scene::show(Some(s.clone()));
            return Ok(s);
        }
        if self.story.take().is_some() {
            self.slots[1..].fill_with(|| None);
        }
        s.tick = g.game.as_ref().map_or(g.time, |f| f.ticks);
        let replay = g.game.as_ref().and_then(|f| f.replay_pose());
        let active = replay.as_ref().or(g.game.as_ref());
        if let Some(sample) = &replay {
            s.tick = sample.ticks;
        }
        let cut = g.game.as_ref().and_then(|f| f.ranked.as_ref().map(|r| r.cut));
        let awaiting = matches!(g.page, Page::Continue | Page::GameOver);
        let preview = g.game.as_ref().is_some_and(|f| f.preview().is_some());
        if preview {
            self.studio.backdrop(&mut s)?;
            s.ambient = [0.74, 0.73, 0.75];
            s.lights[0].color = [0.49, 0.49, 0.48];
        } else if active.is_none() {
            self.model(0, &data.stages[g.arena].file)?.stage(&mut s, None)?;
        }
        let mut points = [[0.; 3]; 2];
        if let Some(f) = active {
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
            let fighting = playing && f.pair.is_none() && matches!(cut, None | Some(Cut::Finish));
            let (radius, target_y, eye_y) = f.camera();
            let mut d = ((distance + 1.77) / (aspect * 0.606)).max(4.47 + 0.10 * distance);
            if playing {
                // Convert the USA camera's horizontal angle at 4:3
                // to the vertical field of view used by OpenKumite.
                s.fov = vertical(if fighting { crate::fight::FIGHT_FOV } else { 42.2 });
                if fighting && aspect < 4. / 3. {
                    s.fov = 2. * ((s.fov * 0.5).tan() * (4. / 3.) / aspect.max(0.01)).atan();
                }
                let half_width = (s.fov * 0.5).tan() * aspect.max(0.25);
                let fit = f
                    .players
                    .iter()
                    .map(|p| {
                        let delta = p.pos - mid;
                        let margin = if fighting { 0.20 } else { 0.8 };
                        delta.dot(screen.perp()) + (delta.dot(screen).abs() + margin) / half_width
                    })
                    .fold(0., f32::max);
                // Keep both ears and feet inside the frame in bear
                // matchups, including the landing of the round crane.
                let minimum = if f.players.iter().any(|p| matches!(p.fighter, 12 | 13)) { 5.12 } else { 4.10 };
                let desired = if fighting { radius } else { 4.10 + 0.66 * (distance - 1.).max(0.) };
                d = fit.max(desired).max(minimum);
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
            let mut heads = [None, None];
            if let Some((i, frame)) = entrance {
                let t = f32::from(frame) / f32::from(f.intro_span(i));
                mid = f.players[i].pos;
                d = 3.68 - 1.35 * t;
                yaw = (0.88 + 0.65 * t) * if i == 0 { -1. } else { 1. };
                height = 1.04 + 0.29 * t;
            }
            if let Phase::Result(n) = f.phase
                && cut.is_none()
                && f.finished()
                && let Some(i) = f.winner()
            {
                let t = (f32::from(n.saturating_sub(30)) / 55.).min(1.);
                let fade = t * t * (3. - 2. * t);
                mid = mid.lerp(f.players[i].pos, fade);
                d += (3.45 - d) * fade;
                yaw = fade * if i == 0 { -1.15 } else { 1.15 };
                height += fade * 0.14;
            }
            let shake = f
                .impact
                .filter(|h| !h.blocked && h.age < 7)
                .map_or(0., |h| 0.035 * (h.age as f32 * 2.1).sin() * (1. - h.age as f32 / 7.));
            // Follow the receiver through the lift without zooming in
            // every time the hips cross during a grapple.
            let mut elevation = 0.;
            let mut level = 0.;
            if let Some(pair) = f.pair {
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
                    height += weight * (1. + rise - height);
                    level = weight;
                    d += weight * (4.2 + (distance - 1.8).max(0.) * 0.85 + rise * 1.3 - d);
                    // The throw camera in the 4:3 recording holds about
                    // 42 horizontal degrees and follows the hips level.
                    s.fov += weight * (vertical(42.2) - s.fov);
                }
                if let Some(slot) = book.positional.iter().position(|&h| h == Some(pair.hand)) {
                    let arc = (t * std::f32::consts::PI).sin().powi(2);
                    elevation = arc * if slot == 0 { 0.46 } else { 1.03 };
                    d -= 0.29 * arc;
                    height -= 0.20 * arc;
                }
            }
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
                s.clip[0] = near;
                let weight = match f.phase {
                    Phase::Ready(n) => smooth(f32::from(f.ready_ticks().saturating_sub(n)) / 60.),
                    _ => 1.,
                };
                elevation += rise * weight;
            }
            s.eye = [eye.x, eye_height + elevation, eye.y];
            s.target = [mid.x, height + shake, mid.y];
            if !preview {
                let toward = (eye - mid).normalize_or(screen.perp());
                self.model(0, &data.stages[g.arena].file)?.stage(&mut s, Some((mid, toward)))?;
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
                entrance.map(|(side, _)| side)
            };
            for (i, p) in f.players.iter().enumerate() {
                if solo.is_some_and(|side| side != i) {
                    continue;
                }
                let c = data.model(g.picks[i]);
                let book = f.book(i);
                let looped = matches!(
                    p.action,
                    Action::Idle | Action::Step(_) | Action::Block(_) | Action::CrouchWalk | Action::SideWalk(_)
                );
                let mut facing = p.facing(if i == 0 { axis } else { -axis });
                let (motion, tick, receiving) = p.motion(book);
                let (mut slot, mut frame) = entrance.map_or((motion, tick), |(_, frame)| (book.intro, frame));
                if p.action == Action::ProneRise && slot == 0x81b7 {
                    frame = frame.saturating_sub(5);
                }
                let mut looped = looped && !p.recovering();
                if let Some(r) = &f.ranked {
                    let poses = &f.poses[i];
                    if awaiting {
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
                    } else if matches!(r.cut, Cut::Victory(_)) && !f.finished() {
                        slot = poses.round.unwrap_or(slot);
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
                    Some(f.book(1 - i).throws[hand].victim.as_slice())
                } else if receiving && slot & 0xc000 == 0x4000 {
                    Some(f.book(1 - i).reactions.get(&slot).context("Missing target reaction")?.frames.as_slice())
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
                let outfit = if i == 1 && g.ranked() && cut.is_some() {
                    data.arcade.outfit(g.picks[i], g.arcade.rank, c.costume)
                } else {
                    None
                };
                let fighter = self.dressed(i + 1, &c.file, outfit)?;
                let pose = BattlePose {
                    receiving: receiving && matches!(p.action, Action::Guard(..) | Action::Stun(..)) && p.frame > 0,
                    slot,
                    frame,
                    looped: looped && f.pair.is_none() && entrance.is_none(),
                    victim,
                    acting,
                };
                let bones = fighter.battle(book, &data.combat.common, pose)?;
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
                    fighter.place(bones, if awaiting { Vec2::ZERO } else { p.pos }, facing)?
                };
                if playing && f.pair.is_none() {
                    heads[i] = gaze::Head::read(&fighter.data, &bones);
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
                    let aim = gaze::aim(&f.players[i], heads[i], heads[1 - i]);
                    fighter.gaze.apply(&fighter.data, &mut bones, aim, sample, playback);
                    fighter.drape(data.model(g.picks[i]), &mut bones, sample, playback)?;
                    let tint = f.analysis_tint(i);
                    fighter.animate(&mut s, &bones, &[], tint)?;
                }
            }
            if let Some(h) = f.impact {
                let knockout = cut.is_some() && !h.blocked && f.players.iter().any(|p| p.hp == 0);
                sparks(&mut s, h, knockout);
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
            s.shadow = Some(Shadow { toward: dir, floor: 0., alpha: 0.52, around: points });
        }
        scene::show(Some(s.clone()));
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disc_catalog() -> Result<Option<Catalog>> {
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

    #[test]
    fn all_campaign_rooms_load_without_the_laboratory_encounter() -> Result<()> {
        use kumite_sdk::{Input, Key, button};
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let assets = data.within.as_ref().context("missing Devil Within")?;
        let mut g = Session { cursor: 7, ..Default::default() };
        let mut view = View::default();
        let key = |k| Input { keys: vec![(0, k)], ..Default::default() };
        g.tick(&data, &key(Key::Right));
        g.tick(&data, &key(Key::Start));
        assert_eq!(g.page, Page::Within);
        let mut count = 0;
        for (stage, level) in assets.stages.iter().enumerate() {
            for (area, room) in level.rooms.iter().enumerate() {
                let t = g.tour.as_ref().context("expected a free camera")?;
                assert_eq!((t.stage, t.area), (stage, area));
                assert_eq!(t.eye, Vec3::from(room.start) + Vec3::Y * 1.65);
                let scene = view.draw(&data, &g, 4. / 3.)?;
                assert!(scene.meshes.len() > 1 && scene.meshes.iter().all(|id| *id < 4096));
                assert!(view.slots[1..].iter().all(Option::is_none));
                let m = view.slots[0].as_ref().unwrap();
                assert_eq!(m.file, room.file);
                let markers =
                    m.data.nodes.iter().filter(|n| n.parent.is_some_and(|p| m.data.nodes[p].name == "enemies")).count();
                assert_eq!(markers, room.enemies, "{}", room.file);
                assert_eq!(scene.fog.is_some(), room.fog.is_some());
                assert!(scene.target.iter().all(|v| v.is_finite()));
                g.tick(&data, &key(Key::Button(1)));
                count += 1;
            }
        }
        assert_eq!(count, 37);
        let first = &assets.stages[0].rooms[0];
        let eye = Vec3::from(first.start) + Vec3::Y * 1.65;
        assert_eq!(g.tour.as_ref().unwrap().eye, eye);
        g.tick(&data, &Input { pads: [button::UP, 0, 0, 0], ..Default::default() });
        let moved = g.tour.as_ref().unwrap().eye;
        assert!(moved.x < eye.x && moved.y == eye.y);
        g.tick(&data, &key(Key::Start));
        assert_eq!(g.tour.as_ref().unwrap().eye, eye);
        g.tick(&data, &key(Key::Button(0)));
        let t = g.tour.as_ref().unwrap();
        assert_eq!((t.stage, t.area), (4, 8));
        assert_eq!(g.within.ticks, 0);
        g.tick(&data, &key(Key::Back));
        assert_eq!(g.page, Page::Menu);
        g.tick(&data, &key(Key::Right));
        assert!(g.tour.is_none());
        g.tick(&data, &key(Key::Start));
        assert_eq!(g.page, Page::Within);
        assert!(view.draw(&data, &g, 4. / 3.)?.meshes.iter().any(|id| *id >= 4096));
        Ok(())
    }

    #[test]
    fn laboratory_door_and_actor_clips_survive_the_pak_round_trip() -> Result<()> {
        use crate::within::DOOR_NAME;
        use kumite_sdk::{Input, button};
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let mut view = View::default();
        let mut g = Session { page: Page::Within, ..Default::default() };
        let mut step = |pad: u16, frames: usize| -> Result<f32> {
            for _ in 0..frames {
                g.within_tick(&Input { pads: [pad, 0, 0, 0], ..Default::default() });
            }
            let scene = view.draw(&data, &g, 4. / 3.)?;
            let room = view.slots[0].as_ref().unwrap();
            let mut count = 0;
            for part in &room.parts {
                if room.data.nodes[part.node].name != DOOR_NAME {
                    continue;
                }
                assert!(scene.meshes.contains(&part.id));
                assert!(!part.vertices.is_empty());
                for (v, &i) in part.vertices.iter().zip(&part.source) {
                    let dy = v.pos[1] - room.data.vertices[i].pos[1];
                    assert!((dy - g.within.door_height()).abs() < 0.00001);
                }
                count += 1;
            }
            assert_eq!(count, 3);
            Ok(g.within.door_height())
        };
        step(button::UP, 60)?;
        step(button::LEFT, 60)?;
        assert_eq!(step(button::UP, 60)?, 0.);
        let middle = step(button::UP | 1, 23)?;
        assert!((0.5..2.).contains(&middle));
        assert_eq!(step(0, 0)?, middle);
        assert_eq!(step(button::UP, 217)?, 4.6);
        step(button::RIGHT, 60)?;
        step(button::TAG | button::UP, 38)?;
        step(button::TAG | button::UP, 65)?;
        step(button::TAG | 1, 11)?;
        assert!(g.within.locked.is_some());
        Ok(())
    }

    #[test]
    fn pirates_cove_keeps_one_prop_state_and_a_stable_backdrop() -> Result<()> {
        let Some(data) = disc_catalog()? else { return Ok(()) };
        let mut stage = Model::load(&data.stages[6].file, 0, None)?;
        let parts = |label: &str| {
            stage
                .parts
                .iter()
                .filter(|p| stage.data.nodes[p.node].name.contains(label))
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
                stage.stage(&mut s, Some((mid, toward)))?;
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
            stage.stage(&mut s, Some((mid, Vec2::Y)))?;
            assert!(stage.parts.iter().filter(|p| p.obstacle.is_some()).all(|p| s.meshes.contains(&p.id)));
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
                    let pose = m.blend.as_ref().unwrap();
                    assert!(pose.cinematic && pose.frame == t);
                    if i != side {
                        let pelvis = model::rest_globals(&pose.current)[m.data.joints[0]].w_axis.truncate();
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
        let mut f = Fight::new(Mode::Versus, [0, 1], std::rc::Rc::new(data), 0);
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
