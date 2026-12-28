//! One stage and up to two fighters, resident only while used.
//! Fighter vertices have up to four joint influences. Crowd members each
//! have their own skeleton, and share geometry in the original GLB.
use crate::{Catalog, Page, Session, fight::Action, glb};
use anyhow::{Context, Result, anyhow, ensure};
use glam::{Mat4, Vec2, Vec3};
use kumite_assets::console::formats::gltf_model::{self as model, ModelData, Track};
use kumite_sdk::{
    self as sdk,
    scene::{self, Filter, Light, Scene, Shadow, Surface, Vertex},
};

fn read(file: &str) -> Result<Vec<u8>> {
    sdk::file(&format!("assets/{file}")).with_context(|| format!("Missing {file}"))
}

pub fn portraits(data: &Catalog) -> Result<()> {
    for (id, file) in [(crate::ui::TITLE, "t5/textures/0072_10.png"), (crate::ui::BACK, "t5/textures/0073_26.png")] {
        let img = image::load_from_memory_with_format(&read(file)?, image::ImageFormat::Png)?.into_rgba8();
        ensure!(sdk::texture(id, [img.width(), img.height()], true, &img), "Cannot load {file}");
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
}

struct Model {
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
        let mut this = Self { file: file.into(), data, parts: vec![], materials: vec![], skins: vec![] };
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
            let surface = if actor {
                Surface::Actor
            } else if extras["blend"] == "additive" {
                Surface::Additive
            } else if mat["alphaMode"] == "BLEND" {
                Surface::Translucent
            } else {
                Surface::Scenery
            };
            let dynamic = actor || skin.is_some() || scroll != Vec2::ZERO || (moves && !film);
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
            this.parts.push(Part { id, node, source, vertices, scroll, skin, local, film });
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
        let mut bones = model::pose(m, Some(clip), t, false);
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
    fn animate(&mut self, s: &mut Scene, bones: &[Mat4], hidden: &[String]) -> Result<()> {
        let m = &self.data;
        for p in &mut self.parts {
            if hidden.contains(&m.nodes[p.node].name) {
                continue;
            }
            skin(&mut p.vertices, &p.source, m, bones)?;
            ensure!(scene::mesh_move(p.id, &p.vertices), "Cannot move fighter");
            s.meshes.push(p.id);
        }
        Ok(())
    }

    fn stage(&mut self, s: &mut Scene) -> Result<()> {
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
        self.model(0, &data.stages[g.arena].file)?.stage(&mut s)?;
        let mut points = [[0.; 3]; 2];
        if let Some(f) = &g.game {
            let axis = f.axis();
            let [a, b] = f.players.map(|p| p.pos);
            let mid = (a + b) * 0.5;
            let distance = a.distance(b);
            let d = ((distance + 2.2) / (aspect * 0.59)).max(4.35 + 0.18 * distance);
            let eye = mid + axis.perp() * d;
            s.eye = [eye.x, 1.23 + 0.11 * (d - 4.35), eye.y];
            s.target = [mid.x, 1.06, mid.y];
            for (i, p) in f.players.iter().enumerate() {
                let c = data.model(g.picks[i]);
                let slot = p.style().slot(p.action);
                let clip = slot.map_or_else(|| c.stance.clone(), |n| format!("a_{n:04}"));
                let frame = u32::from(p.frame);
                let looped = matches!(p.action, Action::Idle | Action::Step(_) | Action::Block(_));
                let facing = p.facing(if i == 0 { axis } else { -axis });
                let fighter = self.model(i + 1, &c.file)?;
                let bones = fighter.pose(&clip, frame, looped, p.pos, facing)?;
                fighter.animate(&mut s, &bones, &[])?;
                points[i] = [p.pos.x, 0., p.pos.y];
            }
            if let Some(h) = f.impact {
                let color = if h.blocked { [0.3, 0.6, 1.] } else { [1.6, 0.68, 0.15] };
                s.flash = Some((
                    [h.point.x, if h.low { 0.46 } else { 1.28 }, h.point.y],
                    color.map(|c| c * (1. - f32::from(h.age) / 15.)),
                ));
            }
        } else if g.page == Page::Gallery {
            let c = data.model(g.picks[0]);
            let (name, _) = &c.clips[g.clip];
            s.eye = [g.zoom * g.yaw.sin(), 1.24, g.zoom * g.yaw.cos()];
            let item = data.worn(g);
            let fighter = self.model(1, &c.file)?;
            let bones = fighter.pose(name, g.time, true, Vec2::ZERO, Vec2::Y)?;
            fighter.animate(&mut s, &bones, item.map_or(&[][..], |i| &i.hides))?;
            if let Some(item) = item {
                self.model(3, &item.file)?.animate(&mut s, &bones, &[])?;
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
