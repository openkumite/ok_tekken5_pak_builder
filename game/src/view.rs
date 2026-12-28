//! One stage and up to two fighters, resident only while used.
//! Fighter vertices have up to four joint influences. Crowd members each
//! have their own skeleton, and share geometry in the original GLB.
#[path = "mannequin.rs"]
mod mannequin;
use crate::{Catalog, Page, Session, fight::Action, glb};
use crate::{book::Book, fight::Phase};
use anyhow::{Context, Result, anyhow, ensure};
use glam::{Mat4, Quat, Vec2, Vec3};
use kumite_assets::console::formats::gltf_model::{self as model, ModelData, Track};
use kumite_sdk::{
    self as sdk,
    scene::{self, Filter, Light, Scene, Shadow, Surface, Vertex},
};
use ok_tekken5_converter::{helpers, math, motion, skeleton};

fn read(file: &str) -> Result<Vec<u8>> {
    sdk::file(&format!("assets/{file}")).with_context(|| format!("Missing {file}"))
}

// Keep the impact materials outside the four model slots.
const IMPACT: u32 = 4 * 4096;
fn sparks(scene: &mut Scene, hit: crate::fight::Impact) {
    let age = f32::from(hit.age);
    let radius = if hit.blocked { 0.34 } else { 0.22 + 0.073 * age.min(5.) };
    let normal = (Vec3::from(scene.eye) - Vec3::from(scene.target)).normalize();
    let right = Vec3::Y.cross(normal).normalize();
    let up = normal.cross(right);
    // Put the effect just in front of the contact, clear of the fist.
    let center = Vec3::new(hit.point.x, hit.height, hit.point.y) + normal * 0.32;
    let alpha = 1. - (age / 15.).powi(2);
    let color = if hit.blocked { [0.77, 0.91, 1., alpha] } else { [1.25, 1.17, 0.68, alpha] };
    let v = |x: f32, y: f32| Vertex {
        pos: (center + (right * x + up * y) * radius).into(),
        uv: [0.5 + 0.499 * x, 0.5 - 0.499 * y],
        color,
        ..Default::default()
    };
    let [a, b, c, d] = [v(-1., -1.), v(1., -1.), v(1., 1.), v(-1., 1.)];
    let texture = IMPACT + if hit.blocked { 17 } else { 0 } + u32::from(hit.age.min(15));
    scene.sparks = Some((texture, bytemuck::cast_slice(&[a, b, c, a, c, d]).to_vec()));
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

pub fn portraits(data: &Catalog) -> Result<()> {
    for slot in 0..=32 {
        let file = format!("t5/textures/0017_{slot:02}.png");
        let img = image::load_from_memory_with_format(&read(&file)?, image::ImageFormat::Png)?.into_rgba8();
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
        (crate::ui::FONT + 1, "t5/textures/0012_00.png"),
        (crate::ui::FONT + 2, "t5/textures/0012_01.png"),
        (crate::ui::FONT, "t5/textures/0012_02.png"),
        (crate::ui::TITLE + 2, "t5/textures/0072_03.png"),
        (crate::ui::VERSUS, "t5/textures/1236_00.png"),
        (crate::ui::TEAM, "t5/textures/1237_00.png"),
        (crate::ui::EDDY, "t5/textures/0075_45.png"),
        (crate::ui::PANDA, "t5/textures/0075_46.png"),
        (crate::ui::TITLE, "t5/textures/0072_10.png"),
        (crate::ui::BACK, "t5/textures/0073_26.png"),
    ] {
        let img = image::load_from_memory_with_format(&read(file)?, image::ImageFormat::Png)?.into_rgba8();
        ensure!(sdk::texture(id, [img.width(), img.height()], true, &img), "Cannot load {file}");
    }
    for (bank, base, slots) in [
        (17, crate::ui::LEVEL - 113, 113..117),
        (1231, crate::ui::HUD, 0..55),
        (1230, crate::ui::ROUND, 0..65),
        (81, crate::ui::SELECT, 1..128),
        (1232, crate::ui::PAUSE, 0..1),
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
            if bank == 1231 {
                img = gauge_texture(slot, img);
            }
            // The arena lamps are additive on the PS2. The UI draws straight
            // alpha, so convert their black background to transparent pixels.
            if bank == 79 && matches!(slot, 3 | 7 | 8 | 12) {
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

struct Part {
    id: u32,
    node: usize,
    // A dynamic mesh has one source index per uploaded vertex.
    source: Vec<usize>,
    vertices: Vec<Vertex>,
    scroll: Vec2,
    skin: Option<usize>,
    local: Option<Mat4>,
    film: bool,
    plant: bool,
}

struct Shared {
    slot: u16,
    frames: Vec<motion::Frame>,
    rig: Vec<skeleton::Bone>,
    scale: f32,
}

struct Blend {
    slot: u16,
    from: Vec<model::Node>,
    current: Vec<model::Node>,
}

struct Model {
    shared: Option<Shared>,
    blend: Option<Blend>,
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
    fn load(file: &str, slot: usize) -> Result<Self> {
        let mut bytes = read(file)?;
        let info = glb::prepare(&mut bytes)?;
        let data = ModelData::from_glb(&bytes).map_err(|e| anyhow!("{file}: {e}"))?;
        drop(bytes);
        let actor = slot != 0;
        ensure!(!data.prims.is_empty() && data.prims.len() < 4096 && data.images.len() < 4096, "Invalid model {file}");
        let base = slot as u32 * 4096;
        let mut this = Self {
            shared: None,
            blend: None,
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
        for (i, mut im) in m.images.drain(..).enumerate() {
            let Some(mat) = looks[i] else { continue };
            if mat["alphaMode"] == "OPAQUE" {
                for texel in im.rgba.as_chunks_mut::<4>().0 {
                    texel[3] = 255;
                }
            }
            let id = base + i as u32;
            ensure!(
                scene::material(id, [im.width, im.height], Filter::Smooth, &im.rgba),
                "Cannot load texture in {file}"
            );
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
            let spec = &info.nodes[node];
            let skin = spec["skin"].as_u64().map(|v| v as usize);
            let film = spec["extras"]["film"] == true;
            let mut parent = Some(node);
            let mut moves = false;
            while let Some(k) = parent {
                moves |= animated[k];
                parent = m.nodes[k].parent;
            }
            let texture = p.texture.context("untextured surface")?;
            let mat = looks.get(texture).copied().flatten().context("missing material")?;
            let extras = &mat["extras"];
            let scroll = Vec2::from_array([0, 1].map(|k| extras["scroll"][k].as_f64().unwrap_or_default() as f32));
            let moonlit = file.ends_with("arenas/05.glb");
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
            let dynamic = plant || actor || skin.is_some() || scroll != Vec2::ZERO || (moves && !film);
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
                            [0.96, 1., 1.1]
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
                    Vertex { pos: v.pos, normal: Vec3::from(v.normal).extend(0.).into(), uv: v.uv, color, material }
                })
                .collect();
            let indices: Vec<_> = ix.iter().map(|i| i - lo as u32).collect();
            let id = base + i as u32;
            ensure!(
                scene::mesh(id, base + texture as u32, surface, dynamic, &vertices, &indices),
                "Rejected mesh in {file}"
            );
            let source = if dynamic { (lo..=hi).collect() } else { vec![] };
            let vertices = if dynamic { vertices } else { vec![] };
            this.parts.push(Part { id, node, source, vertices, scroll, skin, local, film, plant });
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
    // The common motions have no copies in the costume GLBs. Decode one
    // clip on demand, then apply its local rotations to this fighter's rig.
    fn battle(
        &mut self,
        book: &Book,
        common: &[u8],
        slot: u16,
        frame: u16,
        looped: bool,
        victim: Option<&[motion::Frame]>,
    ) -> Result<Vec<Mat4>> {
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
            let c = self.data.clips.get(&name).with_context(|| format!("Missing {name} in {}", self.file))?;
            let t = f32::from(frame) / 60.;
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
        // Blend joint-local poses before skinning so a switch never shortens
        // a limb. During hit stop, repeated draws use the same source pose.
        let history = self.blend.get_or_insert_with(|| Blend { slot, from: vec![], current: vec![] });
        if history.slot != slot {
            history.from = std::mem::take(&mut history.current);
            history.slot = slot;
        }
        if frame < 4 {
            let t = (frame + 1) as f32 * 0.2;
            for (n, prev) in nodes.iter_mut().zip(&history.from) {
                n.r = prev.r.slerp(n.r, t);
                n.t = prev.t.lerp(n.t, t);
            }
        }
        history.current = nodes;
        let globals = model::rest_globals(&history.current);
        Ok(self.data.joints.iter().zip(&self.data.inverse_bind).map(|(&j, ib)| globals[j] * *ib).collect())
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
        for p in &mut self.parts {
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
                            (0.61 - depth * 1.55).clamp(0.012, 1.)
                        });
                        v.color[3] = m.vertices[i].color[3] * opacity;
                    }
                }
                if p.scroll != Vec2::ZERO {
                    for (v, &i) in p.vertices.iter_mut().zip(&p.source) {
                        v.uv = (Vec2::from(m.vertices[i].uv) + p.scroll * seconds).into();
                    }
                }
                ensure!(scene::mesh_move(p.id, &p.vertices), "Cannot animate scenery");
            }
            s.meshes.push(p.id);
        }
        Ok(())
    }
}

#[derive(Default)]
pub struct View {
    slots: [Option<Model>; 4],
    studio: mannequin::Studio,
}
impl View {
    fn model(&mut self, slot: usize, file: &str) -> Result<&mut Model> {
        let entry = &mut self.slots[slot];
        if entry.as_ref().is_none_or(|m| m.file != file) {
            *entry = None;
            *entry = Some(Model::load(file, slot)?);
        }
        entry.as_mut().context("Missing model")
    }
    pub fn draw(&mut self, data: &Catalog, g: &Session, aspect: f32) -> Result<Scene> {
        let mut s = Scene::new([0., 1.45, 4.], [0., 1., 0.], 0.62);
        s.clip = [0.04, 6000.];
        s.background = Some([29, 31, 42]);
        s.ambient = [0.66, 0.64, 0.66];
        let dir = [0.36, 0.84, 0.4];
        s.lights[0] = Light { toward: dir, color: [0.54, 0.49, 0.44] };
        s.lights[1] = Light { toward: [-0.4, 0.44, -0.8], color: [0.23, 0.29, 0.38] };
        s.tick = g.game.as_ref().map_or(g.time, |f| f.ticks);
        let preview = g.game.as_ref().is_some_and(|f| f.preview().is_some());
        if preview {
            self.studio.backdrop(&mut s)?;
            s.ambient = [0.74, 0.73, 0.75];
            s.lights[0].color = [0.49, 0.49, 0.48];
        } else {
            let plane = g.game.as_ref().map(|f| {
                let [a, b] = f.players.map(|p| p.pos);
                ((a + b) * 0.5, f.screen_axis().perp())
            });
            self.model(0, &data.stages[g.arena].file)?.stage(&mut s, plane)?;
        }
        let mut points = [[0.; 3]; 2];
        if let Some(f) = &g.game {
            let axis = f.axis();
            let screen = f.screen_axis();
            let [a, b] = f.players.map(|p| p.pos);
            let mut mid = (a + b) * 0.5;
            let distance = a.distance(b);
            let mut d = ((distance + 1.77) / (aspect * 0.606)).max(4.47 + 0.10 * distance);
            if preview {
                d *= 1.012;
            }
            if g.arena == 5 && !preview {
                s.ambient = [0.52, 0.56, 0.89];
                s.lights[2] = Light { toward: [-0.98, 0.18, 0.], color: [0.22, 0.22, 0.45] };
                s.lights[0].color = [0.28, 0.49, 0.80];
                s.lights[1].color = [0.18, 0.35, 0.64];
            }
            let mut yaw = 0.;
            let mut height = if preview { 1.146 } else { 1.12 };
            let entrance = f.entrance();
            if let Some((i, frame)) = entrance {
                let t = f32::from(frame) / 120.;
                mid = f.players[i].pos;
                d = 3.68 - 1.35 * t;
                yaw = (0.88 + 0.65 * t) * if i == 0 { -1. } else { 1. };
                height = 1.04 + 0.29 * t;
            }
            if let Phase::Result(n) = f.phase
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
            let lift = f
                .players
                .iter()
                .filter(|p| matches!(p.action, Action::Jump(_)))
                .map(|p| {
                    let t = (f32::from(p.frame) - 22.5) / 15.;
                    0.175 * (1. - t * t).max(0.)
                })
                .fold(0.0, f32::max);
            // Swing higher for a positional throw. The first and last
            // poses keep the regular camera height for a continuous cut.
            let mut elevation = 0.;
            if let Some(pair) = f.pair {
                let book = f.book(pair.attacker);
                if let Some(slot) = book.positional.iter().position(|&h| h == Some(pair.hand)) {
                    let frames = book.throws[pair.hand].path.len().max(1);
                    let t = f32::from(f.players[pair.attacker].frame) / frames as f32;
                    let arc = (t * std::f32::consts::PI).sin().powi(2);
                    elevation = arc * if slot == 0 { 0.46 } else { 1.03 };
                    d -= 0.29 * arc;
                    height -= 0.20 * arc;
                }
            }
            let eye = mid + Vec2::from_angle(yaw).rotate(screen.perp()) * d;
            let eye_height = if g.arena == 5 && !preview && entrance.is_none() { 0.968 } else { 1.066 };
            s.eye = [eye.x, eye_height + 0.11 * (d - 4.7) + shake + lift + elevation, eye.y];
            s.target = [mid.x, height + shake + lift, mid.y];
            for (i, p) in f.players.iter().enumerate() {
                if entrance.is_some_and(|(side, _)| side != i) {
                    continue;
                }
                let c = data.model(g.picks[i]);
                let book = f.book(i);
                let looped = matches!(
                    p.action,
                    Action::Idle | Action::Step(_) | Action::Block(_) | Action::CrouchWalk | Action::SideWalk(_)
                );
                let mut facing = p.facing(if i == 0 { axis } else { -axis });
                let (mut slot, frame) = entrance.map_or((p.slot(book), p.frame), |(_, frame)| (book.intro, frame));
                let mut victim = if matches!(p.action, Action::Guard(..) | Action::Stun(..)) && slot & 0xc000 == 0x4000
                {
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
                let fighter = self.model(i + 1, &c.file)?;
                let bones = fighter.battle(
                    book,
                    &data.combat.common,
                    slot,
                    frame,
                    looped && f.pair.is_none() && entrance.is_none(),
                    victim,
                )?;
                let bones = fighter.place(bones, p.pos, facing)?;
                if preview && i == 1 {
                    let (studio, slots) = (&mut self.studio, &self.slots);
                    studio.draw(
                        &mut s,
                        &slots[i + 1].as_ref().context("Missing training target")?.data,
                        &bones,
                        facing,
                    )?;
                } else {
                    let tint = f.analysis_tint(i);
                    fighter.animate(&mut s, &bones, &[], tint)?;
                }
                points[i] = [p.pos.x, 0., p.pos.y];
            }
            if let Some(h) = f.impact {
                sparks(&mut s, h);
                s.flash_radius = 0.45;
                let color = if h.blocked { [0.3, 0.6, 1.] } else { [1.1, 0.49, 0.18] };
                s.flash = Some(([h.point.x, h.height, h.point.y], color.map(|c| c * (1. - f32::from(h.age) / 15.))));
            }
        } else if g.page == Page::Gallery {
            let c = data.model(g.picks[0]);
            let (name, _) = &c.clips[g.clip];
            s.eye = [g.zoom * g.yaw.sin(), 1.24, g.zoom * g.yaw.cos()];
            let item = data.worn(g);
            let fighter = self.model(1, &c.file)?;
            let bones = fighter.pose(name, g.time, true, Vec2::ZERO, Vec2::Y)?;
            fighter.animate(&mut s, &bones, item.map_or(&[][..], |i| &i.hides), None)?;
            if let Some(item) = item {
                self.model(3, &item.file)?.animate(&mut s, &bones, &[], None)?;
            }
        } else {
            let yaw = g.time as f32 * 0.003;
            s.eye = [4.5 * yaw.sin(), 1.65, 4.5 * yaw.cos()];
        }
        if g.page != Page::Stage {
            s.shadow = Some(Shadow { toward: dir, floor: 0., alpha: 0.52, around: points });
        }
        scene::show(Some(s.clone()));
        Ok(s)
    }
}
