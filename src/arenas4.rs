//! Arenas of an optional Tekken 4 disc as extra stages. Its converter keeps
//! the PS2's draw rules as glTF extras. Translate them into the few surfaces
//! the engine draws, join the still parts and find a level ring to fight in.
use crate::{
    book::{Prop, Wall},
    glb::{Source, Writer},
    ring,
};
use anyhow::{Context, Result, bail, ensure};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3, Vec3Swizzles};
use ok_converter_common::{
    io::{DiscFile, Vfs},
    psx,
};
use ok_tekken4_converter::{adpcm, archive::Archive, bgm, index::stage_names, stage_snd};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet};

pub struct Level {
    pub entry: Value,
    pub ring: Vec<Wall>,
    // The parts of real walls. The other edges of the ring only keep the
    // fighters on level ground.
    pub solid: Vec<[f32; 4]>,
    pub props: Vec<Prop>,
}

/// The converter also writes fighters and menus. Keep the arenas only.
pub fn wanted(path: &str) -> Option<String> {
    if path == "manifest.json" {
        return Some(path.into());
    }
    let path = path.strip_prefix("assets/")?;
    let arena = ["t4/stage_", "stages/stage_", "t4/music/stage_", "t4/sound/stage_", "t4/effects/effects."]
        .iter()
        .any(|p| path.starts_with(p));
    // Tekken Force has stages, soldiers, pictures and songs of its own.
    let force = [
        "t4/force/",
        "t4/ui/force_",
        "t4/ui/hud_00.",
        "t4/front/force_card_",
        "t4/front/front.json",
        "t4/music/force_",
    ];
    let arena = arena || force.iter().any(|p| path.starts_with(p));
    let card = path.strip_prefix("pictures/t4/select_").is_some_and(|p| p.starts_with(|c: char| c.is_ascii_digit()));
    (arena || card).then(|| path.into())
}

fn finish(stage: usize) -> String {
    format!("t4/music/stage_{stage:02}_finish.flac")
}

/// Most songs of the arenas have an ending for a knockout. The converter
/// leaves it out of its files.
pub fn endings(disc: &dyn DiscFile, to: &dyn Vfs) -> Result<()> {
    let mut disc = Archive::open(disc)?;
    let songs = bgm::songs(&disc.elf, &stage_names(&disc.elf), disc.release);
    let music = stage_snd::info(&disc.elf, disc.release).music;
    for (stage, song) in music.iter().enumerate() {
        let song = songs.iter().find(|s| i64::from(*song) == s.index as i64);
        let Some((song, last)) = song.and_then(|s| Some((s, s.segments.get(s.ending?)?))) else { continue };
        let file = disc.read(song.entry)?;
        let data = file.get(last.start..last.start + last.size).context("the end of a song is missing")?;
        let sides = adpcm::decode(data, adpcm::Layout { channels: 2, interleave: 0x200 });
        let [left, right] = &sides[..] else { bail!("a song without two channels") };
        let samples = left.iter().zip(right).flat_map(|(a, b)| [*a, *b]).collect();
        to.write(&finish(stage), &psx::flac(&psx::Pcm { rate: 44_100, channels: 2, samples })?)?;
    }
    Ok(())
}

pub fn add(from: &dyn Vfs, to: &dyn Vfs, mut go: impl FnMut() -> Result<()>) -> Result<Vec<Level>> {
    let index: Value = serde_json::from_slice(&from.read("manifest.json")?)?;
    let mut out = vec![];
    for stage in index["stages"].as_array().context("no Tekken 4 arenas")? {
        go()?;
        let name = stage["name"].as_str().context("unnamed arena")?;
        out.push(level(stage, from, to).with_context(|| format!("adding the Tekken 4 arena {name}"))?);
    }
    ensure!(!out.is_empty(), "no Tekken 4 arenas");
    Ok(out)
}

fn level(stage: &Value, from: &dyn Vfs, to: &dyn Vfs) -> Result<Level> {
    let id = stage["id"].as_u64().context("no arena number")?;
    let bytes = from.read(stage["file"].as_str().context("no arena file")?)?;
    let source = Source::open(&bytes)?;
    let scene = &source.doc["scenes"][0]["extras"];
    let ground = ring::find(scene)?;
    let mut scenery = Scenery::new(&source, ground.height)?;
    scenery.read()?;
    if let Some(people) = stage["people"].as_array() {
        scenery.crowd(200 + id, people, &stage["crowd_light"], from)?;
    }
    let props = scenery.props.clone();
    let sounds = sounds(stage, &scenery, from, to)?;
    let vapor = vapor(scene, &scenery, from, to)?;
    let file = format!("t4/arenas/{id:02}.glb");
    to.write(&file, &scenery.finish()?)?;
    let mut entry = json!({"name": stage["name"], "file": file, "game": "Tekken 4", "air": air(scene)});
    let finish = json!(finish(id as usize));
    for (key, path) in [("picture", &stage["pictures"][0]), ("music", &stage["music"]), ("finish", &finish)] {
        if let Some(path) = path.as_str().filter(|p| key != "finish" || from.exists(p)) {
            to.write(path, &from.read(path)?)?;
            entry[key] = path.into();
        }
    }
    entry["loop_start"] = stage["loop_start"].clone();
    if !sounds.is_empty() {
        entry["sounds"] = sounds.into();
    }
    if let Some(vapor) = vapor {
        entry["vapor"] = vapor;
    }
    Ok(Level { entry, ring: ground.walls, solid: ground.solid, props })
}

// The sea, the city, the crowd and the like, placed in this arena.
fn sounds(stage: &Value, scenery: &Scenery, from: &dyn Vfs, to: &dyn Vfs) -> Result<Vec<Value>> {
    let mut out = vec![];
    for sound in stage["sounds"].as_array().into_iter().flatten() {
        let mut role = sound["role"].clone();
        match role["kind"].as_str() {
            Some("point") => role["position"] = json!((vec3(&role["position"]) - Vec3::Y * scenery.lift).to_array()),
            Some("follow_object") => {
                // One of the helicopters is only in the list of the sounds.
                let k = index(&role["object"])?;
                let Some(name) = scenery.beacons.values().find(|b| **b == k).map(|k| beacon(*k)) else { continue };
                role["node"] = name.into();
            }
            // The program measures from the eye in millimetres to the line in
            // metres. Moved into this arena, the line keeps that scale.
            _ if role["shoreline"].is_object() => {
                let place = scenery.place();
                for end in ["p1", "p2"] {
                    let p = place.transform_vector3(vec3(&role["shoreline"][end])) + place.w_axis.truncate() * 1000.;
                    role["shoreline"][end] = json!(p.to_array());
                }
            }
            _ => {}
        }
        let file = sound["file"].as_str().context("a sound without a file")?;
        to.write(file, &from.read(file)?)?;
        out.push(json!({"file": file, "loop_start": sound["loop_start_s"], "volume": sound["volume"], "role": role}));
    }
    Ok(out)
}

// The steam, the fountains and the mist on the floor.
fn vapor(scene: &Value, scenery: &Scenery, from: &dyn Vfs, to: &dyn Vfs) -> Result<Option<Value>> {
    let vents = scene["ps2_emitters"].as_array().map_or(&[][..], Vec::as_slice);
    let mut mist = scene["ps2_mist"].clone();
    if vents.is_empty() && mist.is_null() {
        return Ok(None);
    }
    // shortcut: no steam or mist from the USA disc, until the converter finds
    // its effects.
    let file = "t4/effects/effects.json";
    if !from.exists(file) {
        return Ok(None);
    }
    let effects: Value = serde_json::from_slice(&from.read(file)?)?;
    let picture = effects["picture"].as_str().context("effects without a picture")?;
    let sheet = crate::plates::Picture::read(&from.read(picture)?)?;
    let columns = index(&effects["columns"])?.max(1);
    let side = sheet.w / columns;
    // One still picture of the sheet. That of added light has half its alpha.
    let cut = |slot: &Value, added: bool| -> Result<String> {
        let n = index(&effects["slots"][index(slot)?]["cell"])?;
        ensure!((n / columns + 1) * side <= sheet.h, "a cut picture of an effect");
        let rows = sheet.px.chunks(sheet.w).skip(n / columns * side).take(side);
        let mut px: Vec<_> = rows.flat_map(|r| r[n % columns * side..][..side].to_vec()).collect();
        if added {
            px.iter_mut().for_each(|p| p[3] /= 2);
        }
        let file = format!("t4/effects/{n:03}.png");
        to.write(&file, &crate::plates::Picture { w: side, h: side, px }.write()?)?;
        Ok(file)
    };
    let place = scenery.place();
    let mut out = vec![];
    for vent in vents {
        // A record that starts another, which starts the puffs.
        let kind = |k: &Value| -> Result<&Value> { Ok(&effects["kinds"][index(k)?]) };
        let first = kind(&vent["kind"])?;
        let burst = kind(&first["next"])?;
        let puff = kind(&burst["next"])?;
        let flags = index(&puff["flags"])?;
        let moves = |r: &Value| matches!(r["type"].as_u64(), Some(6 | 7));
        if first["type"] != 5 || burst["type"] != 5 || !moves(puff) || flags & 3 != 2 {
            continue;
        }
        let added = puff["blend"] == 1;
        let layer = json!({
            "kind": puff["type"], "file": cut(&puff["slot"], added)?, "grid": [1, 1], "frames": 1, "added": added,
            "color": puff["rgba"].as_array().and_then(|c| c.get(..3)), "spread": puff["scale"],
            "alpha": [puff["alpha"], puff["alpha_to"]], "size": [puff["size"], puff["size_to"]],
            "lens": puff["depth"], "depth": puff["z"], "count": puff["count"], "life": puff["life"],
            "faces": false, "round": flags & 4 != 0, "room": puff["spread"], "weight": puff["gravity"],
            "speed": puff["speed"], "scatter": puff["speed_var"], "aim": [puff["tilt"], puff["turn"]],
            "fan": puff["cone"], "longer": puff["life_var"], "uneven": puff["size_var"], "turn": [0, 0, 0, 0],
            "path": [],
        });
        let r = vec3(&vent["r"]);
        let toward = Quat::from_euler(glam::EulerRot::YXZ, r.y, r.x, r.z) * Vec3::Z;
        let toward = place.transform_vector3(toward);
        ensure!(toward.y.abs() < 0.05, "a vent that points up or down");
        out.push(json!({
            "at": place.transform_point3(vec3(&vent["p"])).to_array(), "toward": [toward.x, toward.z],
            "rest": [first["life"], first["life_var"]], "gap": index(&burst["life"])? + 1, "count": burst["bounds"],
            "layer": layer,
        }));
    }
    if mist.is_object() {
        mist["file"] = cut(&mist["slot"], false)?.into();
        mist["place"] = json!(place.to_cols_array());
    }
    Ok(Some(json!({"vents": out, "mist": mist})))
}

fn beacon(k: usize) -> String {
    format!("t4_sound_{k}")
}

pub(crate) fn vec3(v: &Value) -> Vec3 {
    Vec3::from_array([0, 1, 2].map(|k| number(&v[k])))
}
pub(crate) fn number(v: &Value) -> f32 {
    v.as_f64().unwrap_or_default() as f32
}

// 128 is full strength on the PS2.
pub(crate) fn air(scene: &Value) -> Value {
    let l = &scene["fighter_light"];
    let part = |v: &Value| (vec3(v) / 128.).to_array();
    let mut out = json!({
        "ambient": part(&l["ambient"]),
        "lights": ([0, 1, 2].map(|k| json!({"color": part(&l["lights"][k]["rgb"]), "toward": vec3(&l["lights"][k]["dir"]).to_array()}))),
        "shadow": vec3(&l["shadow_dir"]).normalize_or(Vec3::Y).to_array(),
        "dark": number(&l["shadow_alpha"]).clamp(0., 1.),
    });
    let fog = &scene["ps2_fog"];
    let (near, far) = (number(&fog["near"]), number(&fog["far"]));
    let (a, b) = (number(&fog["at_near"]), number(&fog["at_far"]));
    if far > near && b < 255. {
        let slope = (b - a) / ((far - near) * 1000.);
        out["fog"] = json!([vec3(&fog["color"]).to_array(), [a - slope * near * 1000., slope, b]]);
    }
    out
}

#[derive(Clone, Default)]
struct Mesh {
    pos: Vec<Vec3>,
    normal: Vec<Vec3>,
    uv: Vec<Vec2>,
    color: Vec<[f32; 4]>,
    tris: Vec<[u32; 3]>,
    // Where a mask covers each vertex, and how strongly. Empty without one.
    veil: Vec<Vec3>,
}
impl Mesh {
    // Still parts of one material become one draw call.
    fn take(&mut self, from: &Mesh, tris: impl Iterator<Item = [u32; 3]>) {
        let mut seen = BTreeMap::new();
        for t in tris {
            let t = t.map(|i| {
                *seen.entry(i).or_insert_with(|| {
                    let i = i as usize;
                    self.pos.push(from.pos[i]);
                    self.normal.push(from.normal[i]);
                    self.uv.push(from.uv[i]);
                    self.color.push(from.color[i]);
                    self.veil.extend(from.veil.get(i));
                    self.pos.len() as u32 - 1
                })
            });
            self.tris.push(t);
        }
    }
    fn bounds(&self) -> (Vec3, Vec3) {
        let start = (Vec3::INFINITY, Vec3::NEG_INFINITY);
        self.pos.iter().fold(start, |(lo, hi), &p| (lo.min(p), hi.max(p)))
    }
    fn level(&self) -> bool {
        self.tris.iter().all(|t| {
            let p = t.map(|i| self.pos[i as usize]);
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            n == Vec3::ZERO || n.y.abs() > 0.8
        })
    }
    // Cut the triangles along the lines of a grid on the mask, so that the
    // vertices can carry it.
    fn cut(self, lines: f32) -> Mesh {
        let mut mesh = self;
        for axis in 0..2 {
            let mut out = Mesh::default();
            for t in &mesh.tris {
                let at = t.map(|i| mesh.veil[i as usize][axis] * lines);
                let (lo, hi) = (at[0].min(at[1]).min(at[2]), at[0].max(at[1]).max(at[2]));
                let start = (lo + 0.001).floor() as i32;
                for band in start..((hi - 0.001).ceil() as i32).max(start + 1) {
                    // Corners of the piece as shares of the triangle's.
                    let mut piece = vec![Vec3::X, Vec3::Y, Vec3::Z];
                    if hi - lo > 0.01 {
                        for (line, side) in [(band as f32, 1.), (band as f32 + 1., -1.)] {
                            let gap = |p: Vec3| (p.dot(Vec3::from(at)) - line) * side;
                            let ends = piece.iter().zip(piece.iter().cycle().skip(1));
                            let cut = |(&a, &b): (&Vec3, &Vec3)| {
                                let (from, to) = (gap(a), gap(b));
                                let cross = (from * to < 0.).then(|| a.lerp(b, from / (from - to)));
                                (from >= 0.).then_some(a).into_iter().chain(cross)
                            };
                            piece = ends.flat_map(cut).collect();
                        }
                    }
                    let first = out.pos.len() as u32;
                    for share in &piece {
                        out.blend(&mesh, *t, *share);
                    }
                    out.tris.extend((2..piece.len() as u32).map(|k| [first, first + k - 1, first + k]));
                }
            }
            mesh = out;
        }
        mesh
    }
    fn blend(&mut self, from: &Mesh, t: [u32; 3], share: Vec3) {
        let [a, b, c] = t.map(|i| i as usize);
        let three = |v: &[Vec3]| v[a] * share.x + v[b] * share.y + v[c] * share.z;
        self.pos.push(three(&from.pos));
        self.normal.push(three(&from.normal).normalize_or(Vec3::Y));
        self.uv.push(from.uv[a] * share.x + from.uv[b] * share.y + from.uv[c] * share.z);
        let color = |k: usize| from.color[a][k] * share.x + from.color[b][k] * share.y + from.color[c][k] * share.z;
        self.color.push([0, 1, 2, 3].map(color));
        self.veil.push(three(&from.veil));
    }
    // The sliding water of two arenas has 512 triangles in each square
    // metre, only to bend reflections. Four squares a side look the same.
    fn thin(&self) -> Mesh {
        const SIDE: usize = 4;
        let (lo, hi) = self.bounds();
        let mut out = Mesh::default();
        for k in 0..(SIDE + 1) * (SIDE + 1) {
            let share = Vec2::new((k % (SIDE + 1)) as f32, (k / (SIDE + 1)) as f32) / SIDE as f32;
            let at = lo.xz() + (hi - lo).xz() * share;
            let gap = |i: usize| self.pos[i].xz().distance_squared(at);
            let Some(i) = (0..self.pos.len()).min_by(|&a, &b| gap(a).total_cmp(&gap(b))) else { return out };
            out.pos.push(self.pos[i]);
            out.normal.push(self.normal[i]);
            out.uv.push(self.uv[i]);
            out.color.push(self.color[i]);
        }
        for z in 0..SIDE {
            for x in 0..SIDE {
                let a = (z * (SIDE + 1) + x) as u32;
                let c = a + SIDE as u32 + 1;
                out.tris.extend([[a, c, a + 1], [a + 1, c, c + 1]]);
            }
        }
        out
    }
}

// The PS2 writes some pictures only to the alpha of the frame. A light on the
// same triangles then shows as strongly as that. Here the vertices of the
// light carry it.
struct Veil {
    order: u64,
    image: usize,
    scroll: Vec2,
    // The place on the picture and the strength, by the corner.
    corners: [([i32; 3], Vec3); 3],
}

struct Picture {
    size: [usize; 2],
    alpha: Vec<u8>,
}
impl Picture {
    // Smooth, and repeated at the edges, like the game does it.
    fn at(&self, uv: Vec2) -> f32 {
        let p = uv * Vec2::new(self.size[0] as f32, self.size[1] as f32) - 0.5;
        let (low, f) = (p.floor(), p - p.floor());
        let texel = |dx: i32, dy: i32| {
            let x = (low.x as i32 + dx).rem_euclid(self.size[0] as i32) as usize;
            let y = (low.y as i32 + dy).rem_euclid(self.size[1] as i32) as usize;
            f32::from(self.alpha[y * self.size[0] + x]) / 255.
        };
        let row = |dy| texel(0, dy) * (1. - f.x) + texel(1, dy) * f.x;
        row(0) * (1. - f.y) + row(1) * f.y
    }
}

type Corners = [[i32; 3]; 3];
// Both passes have the very same corners, in any order.
fn corners(p: [Vec3; 3]) -> (Corners, Corners) {
    let own = p.map(|p| (p * 1000.).round().as_ivec3().to_array());
    let mut key = own;
    key.sort_unstable();
    (key, own)
}

// How far a picture moves in a second.
fn scroll(m: &Value, fx: &Value) -> Option<[f32; 2]> {
    m["ps2_scroll"].is_array().then(|| {
        if fx["flags"].as_u64().is_some_and(|f| f & 0x400 != 0) {
            let tiles = |k: usize| m["ps2_uvscale"][k].as_f64().unwrap_or(1.) as f32;
            [number(&fx["du"]) * tiles(0) * 60., number(&fx["dv"]) * tiles(1) * 60.]
        } else {
            [0, 1].map(|k| number(&m["ps2_scroll"][k]))
        }
    })
}

// Parts are drawn in this order.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Layer {
    Solid,
    // Shown on the PS2 only where nothing else is.
    Back(u32),
    // Decals and water on the ground, below whatever stands there.
    Ground,
    // The game sorts these by distance.
    Air,
}

struct Part {
    layer: Layer,
    look: usize,
    name: String,
    extras: Value,
    // Moving parts keep their node. The others are in place already.
    node: Option<usize>,
    mesh: Mesh,
}

pub(crate) struct Scenery<'a> {
    source: &'a Source<'a>,
    out: Writer,
    looks: BTreeMap<String, usize>,
    films: BTreeMap<String, Vec<usize>>,
    joined: BTreeMap<(usize, String, String, [i32; 3]), usize>,
    parts: Vec<Part>,
    globals: Vec<Mat4>,
    parents: Vec<Option<usize>>,
    moving: BTreeSet<usize>,
    // Water and sand that slide along X: the time, how far, and the height
    // of each key.
    flowing: BTreeMap<usize, Vec<[f32; 3]>>,
    // Nodes of the source that move, by their number there.
    kept: BTreeMap<usize, usize>,
    lift: f32,
    pub(crate) hidden: BTreeSet<u16>,
    props: Vec<Prop>,
    // The fight wanders through the whole scene instead of a ring.
    pub(crate) long: bool,
    veils: BTreeMap<Corners, Vec<Veil>>,
    pictures: BTreeMap<usize, Picture>,
    // Moving objects that can carry a sound, by their node.
    beacons: BTreeMap<usize, usize>,
}

fn matrix(node: &Value) -> Mat4 {
    if let Some(m) = node["matrix"].as_array() {
        let mut v = [0.; 16];
        v.iter_mut().zip(m).for_each(|(v, m)| *v = number(m));
        return Mat4::from_cols_array(&v);
    }
    let or = |key: &str, rest: Vec3| if node[key].is_array() { vec3(&node[key]) } else { rest };
    let r = &node["rotation"];
    let turn = if r.is_array() { Quat::from_vec4(vec3(r).extend(number(&r[3]))).normalize() } else { Quat::IDENTITY };
    Mat4::from_scale_rotation_translation(or("scale", Vec3::ONE), turn, or("translation", Vec3::ZERO))
}

impl<'a> Scenery<'a> {
    // From the axes of the disc to those of this arena.
    fn place(&self) -> Mat4 {
        let node = self.source.list("nodes").iter().position(|n| n["name"] == "t4_place");
        node.map_or(Mat4::from_translation(Vec3::Y * -self.lift), |i| self.globals[i])
    }
    pub(crate) fn new(source: &'a Source<'a>, lift: f32) -> Result<Self> {
        let nodes = source.list("nodes");
        let mut parents = vec![None; nodes.len()];
        for (i, n) in nodes.iter().enumerate() {
            for c in n["children"].as_array().into_iter().flatten() {
                *parents.get_mut(c.as_u64().context("bad child")? as usize).context("missing child")? = Some(i);
            }
        }
        let down = Mat4::from_translation(Vec3::Y * -lift);
        let globals = (0..nodes.len())
            .map(|i| {
                let chain = std::iter::successors(Some(i), |&k| parents[k]).take(nodes.len());
                down * chain.fold(Mat4::IDENTITY, |m, k| matrix(&nodes[k]) * m)
            })
            .collect();
        let (mut moving, mut flowing) = (BTreeSet::new(), BTreeMap::new());
        let objects =
            source.list("animations").iter().filter(|c| c["name"].as_str().is_some_and(|n| n.ends_with("_motion")));
        let objects = objects.filter_map(|c| c["channels"][0]["target"]["node"].as_u64());
        let beacons = objects.enumerate().map(|(k, node)| (node as usize, k)).collect();
        for clip in source.list("animations") {
            let flow = clip["name"].as_str().is_some_and(|n| n.contains("_flow"));
            for c in clip["channels"].as_array().into_iter().flatten() {
                let node = c["target"]["node"].as_u64().context("bad channel")? as usize;
                if flow {
                    let sampler = &clip["samplers"][c["sampler"].as_u64().context("bad sampler")? as usize];
                    let (times, keys) = (source.floats(&sampler["input"])?, source.floats(&sampler["output"])?);
                    let keys = times.iter().zip(keys.as_chunks::<3>().0);
                    // Rounded to a tenth of a millimetre for a small file.
                    let keys = keys.map(|(&t, v)| [t, v[0], v[1]].map(|v| (v * 1e4).round() / 1e4));
                    flowing.insert(node, keys.collect());
                } else {
                    moving.insert(node);
                }
            }
        }
        let mut this = Self {
            source,
            out: Writer::default(),
            looks: BTreeMap::new(),
            films: BTreeMap::new(),
            joined: BTreeMap::new(),
            parts: vec![],
            globals,
            parents,
            moving,
            flowing,
            kept: BTreeMap::new(),
            lift,
            hidden: BTreeSet::new(),
            props: vec![],
            long: false,
            veils: BTreeMap::new(),
            pictures: BTreeMap::new(),
            beacons,
        };
        this.breakable();
        this.masks()?;
        Ok(this)
    }

    // A script shows and hides numbered nodes when a wall takes a hit. Each
    // step has a budget that the strength of a blow uses up. A blow that
    // throws somebody into the wall is worth 100, one step.
    fn breakable(&mut self) {
        let scene = &self.source.doc["scenes"][0]["extras"];
        let breaks = &scene["t4_breaks"];
        let list = |v: &Value| -> Vec<Value> { v.as_array().cloned().unwrap_or_default() };
        let id = |v: &Value| v.as_u64().and_then(|v| u16::try_from(v).ok());
        self.hidden = list(&breaks["hidden"]).iter().filter_map(id).collect();
        let debris = list(&breaks["debris"]);
        for r in list(&breaks["records"]) {
            if r["locked"] == true {
                continue;
            }
            // What a node does at the first hit and at the second.
            let mut state: BTreeMap<u16, [Option<bool>; 2]> = BTreeMap::new();
            let mut thrown = [BTreeSet::new(), BTreeSet::new()];
            let mut spent = 0;
            for key in list(&r["keys"]) {
                let hit = usize::from(spent > 100);
                for key in list(&key) {
                    match (key[0].as_u64(), key[1].as_u64()) {
                        (Some(0), Some(budget)) => spent += budget,
                        (Some(1), Some(n)) if n >= 100 => {
                            let parts = debris.iter().filter(|d| d["id"].as_u64() == Some(n - 100));
                            thrown[hit].extend(parts.flat_map(|d| list(&d["nodes"])).filter_map(|n| id(&n[0])));
                        }
                        (Some(2 | 3), _) => {
                            if let Some(node) = id(&key[1]) {
                                state.entry(node).or_default()[hit] = Some(key[0] == 2);
                            }
                        }
                        _ => {}
                    }
                }
            }
            let tough = state.values().any(|s| s[1].is_some());
            // The nodes seen in exactly these states: before, between and after.
            let ids = |want: [bool; 3]| -> Vec<u16> {
                let seen = |(&node, &[one, two]): (&u16, &[Option<bool>; 2])| {
                    let before = !self.hidden.contains(&node);
                    let between = one.unwrap_or(before);
                    let after = two.unwrap_or(between);
                    // One hit is the whole way for most of them.
                    let between = if tough { between } else { before };
                    ([before, between, after] == want).then_some(node)
                };
                state.iter().filter_map(seen).collect()
            };
            let intact = ids([true, true, false]);
            let broken = [ids([false, false, true]), ids([false, true, true])].concat();
            let (fresh, cracked) = (ids([true, false, false]), ids([false, true, false]));
            let ends: Vec<Vec2> = list(&r["walls"])
                .iter()
                .filter_map(|w| scene["t4_walls"].get(w.as_u64()? as usize))
                .flat_map(|w| [Vec2::new(number(&w[0]), number(&w[1])), Vec2::new(number(&w[2]), number(&w[3]))])
                .collect();
            if broken.is_empty() && intact.is_empty() && fresh.is_empty() || ends.is_empty() {
                continue;
            }
            let min = ends.iter().fold(Vec2::INFINITY, |a, &b| a.min(b));
            let max = ends.iter().fold(Vec2::NEG_INFINITY, |a, &b| a.max(b));
            let [first, second] = thrown.map(|t| t.into_iter().collect());
            let (chips, pieces) = if tough { (first, second) } else { (vec![], first) };
            let (min, max) = (min.into(), max.into());
            self.props.push(Prop { min, max, floor: false, intact, broken, pieces, tough, fresh, cracked, chips });
        }
    }

    pub(crate) fn read(&mut self) -> Result<()> {
        // The PS2 draws the world, then the objects in turn.
        let nodes = self.source.list("nodes");
        let world = |i: &usize| !nodes[*i]["name"].as_str().is_some_and(|n| n.contains("_world"));
        let mut order: Vec<usize> = (0..nodes.len()).filter(|&i| nodes[i]["mesh"].is_u64()).collect();
        order.sort_by_key(world);
        for i in order {
            self.node(i, &nodes[i]).with_context(|| format!("node {i}"))?;
        }
        Ok(())
    }

    fn node(&mut self, i: usize, node: &Value) -> Result<()> {
        let source = self.source;
        let ex = &node["extras"];
        if ex["ps2_shadow_only"] == true {
            return Ok(());
        }
        let mut name = String::from("t4");
        if let Some(id) = ex["ps2_brk"].as_u64().and_then(|v| u16::try_from(v).ok()) {
            let off = if self.hidden.contains(&id) { "_DRWOFF" } else { "" };
            name = format!("t4_DSNID{id}{off}");
        }
        let mut place = self.globals[i];
        let mut kept = None;
        let flow = self.flowing.get(&i).cloned();
        if flow.is_some() {
            place.w_axis = self.parents[i].map_or(Mat4::IDENTITY, |p| self.globals[p]).w_axis;
        } else if std::iter::successors(Some(i), |&k| self.parents[k]).any(|k| self.moving.contains(&k)) {
            kept = Some(self.keep(i)?);
            place = Mat4::IDENTITY;
        }
        let mut base = json!({});
        let flows = flow.is_some();
        if flows {
            base["flow"] = json!(flow);
        }
        if ex["ps2_billboard"] == true {
            let (scale, _, at) = place.to_scale_rotation_translation();
            kept = Some(self.out.node(json!({"name": "t4_glow", "translation": at.to_array()})));
            place = Mat4::from_scale(scale);
            base["face"] = true.into();
        }
        if ex["ps2_eye"] == true {
            base["eye"] = true.into();
        }
        let mesh = &source.doc["meshes"][node["mesh"].as_u64().context("no mesh")? as usize];
        for prim in mesh["primitives"].as_array().context("empty mesh")? {
            let mat = &source.doc["materials"][prim["material"].as_u64().context("no material")? as usize];
            let m = &mat["extras"];
            // The engine cannot read the frame's alpha back.
            if m["ps2_alpha_only"] == true {
                continue;
            }
            let mesh = self.mesh(prim, place, mat)?;
            let list = if m["ps2_dst_alpha"] == true {
                self.veiled(&mesh, prim["extras"]["ps2_order"].as_u64().unwrap_or_default())?
            } else {
                vec![(mesh, Value::Null)]
            };
            for (mut mesh, mask) in list {
                if flows {
                    mesh = mesh.thin();
                }
                if mesh.tris.is_empty() {
                    continue;
                }
                let solid = mat["alphaMode"] != "BLEND";
                let level = mesh.level();
                let fx = &ex["ps2_fx"];
                let flags = fx["flags"].as_u64().unwrap_or_default();
                let (near, far) = (number(&fx["near"]), number(&fx["far"]));
                // A coarse copy for the distance. The full one is always there.
                if solid && flags & 0x200 != 0 && near >= far {
                    continue;
                }
                let mut extras = base.clone();
                if !mask.is_null() {
                    extras["mask"] = mask;
                }
                // 0x20, 0x10 and 0x08 clear the view between the eye and the fighters.
                if flags & 0x38 != 0 && !level {
                    extras["front"] = true.into();
                }
                let fades = flags & if solid { 0x100 } else { 0x300 };
                if fades != 0 && !(solid && level) {
                    let turn = |v: Vec3| self.globals[i].transform_vector3(v).normalize_or_zero();
                    let root = self.parents[i].map_or(self.globals[i], |p| self.globals[p]);
                    let axis = root.transform_vector3(vec3(&fx["axis"])).normalize_or(turn(Vec3::Z));
                    let round = |v: f32| if solid { (v * 20.).round() / 20. } else { v };
                    extras["fade"] = json!({
                        "angle": (fades & 0x100 != 0).then(|| [round(axis.x), round(axis.z), round(number(&fx["a"])), round(number(&fx["b"]))]),
                        "distance": (fades & 0x200 != 0).then(|| {
                            let at = root.transform_point3(vec3(&ex["centre"]));
                            [at.x, at.y, at.z, near, far]
                        }),
                    });
                }
                let z0 = m["ps2_z0"] == true;
                // The PS2 draws these floors first and lets the others cover them.
                if ex["ps2_underlay"] == true {
                    let down = if solid { 0.02 } else { 0.5 };
                    mesh.pos.iter_mut().for_each(|p| p.y -= down);
                }
                // Passes over a surface lie on it exactly. Without room between
                // them the depth test shows bits of either.
                if !solid {
                    let Mesh { pos, normal, .. } = &mut mesh;
                    pos.iter_mut().zip(&*normal).for_each(|(p, n)| *p += *n * 0.0015);
                }
                let layer = if solid {
                    Layer::Solid
                } else if z0 {
                    Layer::Back(prim["extras"]["ps2_order"].as_u64().unwrap_or_default() as u32)
                } else if level && kept.is_none() && (self.long || mesh.bounds().1.y < 0.3) {
                    Layer::Ground
                } else {
                    Layer::Air
                };
                for look in self.looks(mat, fx)? {
                    self.put(layer, look, name.clone(), extras.clone(), kept, &mesh);
                }
            }
        }
        Ok(())
    }

    // The passes that write only to the frame's alpha, by their triangles.
    fn masks(&mut self) -> Result<()> {
        for (i, node) in self.source.list("nodes").iter().enumerate() {
            let Some(mesh) = node["mesh"].as_u64() else { continue };
            for prim in self.source.doc["meshes"][mesh as usize]["primitives"].as_array().into_iter().flatten() {
                let mat = &self.source.doc["materials"][index(&prim["material"])?];
                if mat["extras"]["ps2_alpha_only"] != true {
                    continue;
                }
                let mesh = self.mesh(prim, self.globals[i], mat)?;
                let texture = index(&mat["pbrMetallicRoughness"]["baseColorTexture"]["index"])?;
                let image = index(&self.source.doc["textures"][texture]["source"])?;
                let size = self.source.size(image)?;
                let scroll = scroll(&mat["extras"], &node["extras"]["ps2_fx"]).unwrap_or_default();
                let scroll = Vec2::from(scroll.map(|v| if v.abs() < 1e-6 { 0. } else { v }));
                for t in &mesh.tris {
                    let (key, own) = corners(t.map(|i| mesh.pos[i as usize]));
                    let place = |k: usize| {
                        let i = t[k] as usize;
                        let mut uv = mesh.uv[i];
                        for axis in 0..2 {
                            // The ends of a picture that stands still do not mix.
                            if scroll[axis] == 0. && (0. ..=1.).contains(&uv[axis]) {
                                let edge = 0.5 / size[axis] as f32;
                                uv[axis] = uv[axis].clamp(edge, 1. - edge);
                            }
                        }
                        (own[k], uv.extend(mesh.color[i][3]))
                    };
                    let order = prim["extras"]["ps2_order"].as_u64().unwrap_or_default();
                    let veil = Veil { order, image, scroll, corners: [0, 1, 2].map(place) };
                    self.veils.entry(key).or_default().push(veil);
                }
                if let std::collections::btree_map::Entry::Vacant(slot) = self.pictures.entry(image) {
                    let p = crate::plates::Picture::read(self.source.png(image)?)?;
                    slot.insert(Picture { size: [p.w, p.h], alpha: p.px.iter().map(|t| t[3]).collect() });
                }
            }
        }
        Ok(())
    }

    // A light split by the masks below it. One that stands still goes into
    // the vertices, and the game moves the others.
    fn veiled(&self, mesh: &Mesh, order: u64) -> Result<Vec<(Mesh, Value)>> {
        let mut parts: BTreeMap<(usize, [u32; 2]), Mesh> = BTreeMap::new();
        for t in &mesh.tris {
            let (key, own) = corners(t.map(|i| mesh.pos[i as usize]));
            // The last one before it. The converter joins some lights to
            // one, which then comes before most of its masks.
            let veils = self.veils.get(&key).into_iter().flatten();
            let Some(veil) = veils.min_by_key(|v| if v.order < order { order - v.order } else { v.order << 32 }) else {
                continue;
            };
            let part = parts.entry((veil.image, veil.scroll.to_array().map(f32::to_bits))).or_default();
            let first = part.pos.len() as u32;
            for k in 0..3 {
                let i = t[k] as usize;
                let place = veil.corners.iter().find(|c| c.0 == own[k]).context("odd mask")?.1;
                part.pos.push(mesh.pos[i]);
                part.normal.push(mesh.normal[i]);
                part.uv.push(mesh.uv[i]);
                part.color.push(mesh.color[i]);
                part.veil.push(place);
            }
            part.tris.push([first, first + 1, first + 2]);
        }
        let mut out = vec![];
        for ((image, scroll), part) in parts {
            let picture = self.pictures.get(&image).context("no mask")?;
            let scroll = scroll.map(f32::from_bits);
            let mut mesh = part.cut(16.);
            let still = scroll == [0.; 2];
            for (c, v) in mesh.color.iter_mut().zip(&mesh.veil) {
                c[3] = if still { picture.at(v.truncate()) * v.z } else { 1. };
            }
            let mask = if still {
                mesh.veil.clear();
                Value::Null
            } else {
                json!({"size": picture.size, "alpha": picture.alpha, "scroll": scroll})
            };
            out.push((mesh, mask));
        }
        Ok(out)
    }

    // A copy of a moving node and all nodes above it.
    fn keep(&mut self, i: usize) -> Result<usize> {
        if let Some(&k) = self.kept.get(&i) {
            return Ok(k);
        }
        let mut node = self.source.list("nodes")[i].clone();
        let fields = node.as_object_mut().context("bad node")?;
        fields.retain(|k, _| matches!(k.as_str(), "matrix" | "translation" | "rotation" | "scale"));
        let name = self.beacons.get(&i).map_or_else(|| format!("t4_move_{i}"), |k| beacon(*k));
        fields.insert("name".into(), name.into());
        let k = if let Some(p) = self.parents[i] {
            let parent = self.keep(p)?;
            self.out.child(parent, node)
        } else {
            let down = json!({"name": "t4_down", "translation": [0., -self.lift, 0.]});
            let parent = self.out.node(down);
            self.out.child(parent, node)
        };
        self.kept.insert(i, k);
        Ok(k)
    }

    fn mesh(&self, prim: &Value, place: Mat4, mat: &Value) -> Result<Mesh> {
        let a = &prim["attributes"];
        let turn = Mat3::from_mat4(place);
        let threes = |v: Vec<f32>| v.as_chunks::<3>().0.iter().map(|&v| Vec3::from(v)).collect::<Vec<_>>();
        let pos: Vec<_> =
            threes(self.source.floats(&a["POSITION"])?).into_iter().map(|p| place.transform_point3(p)).collect();
        let normal: Vec<_> =
            threes(self.source.floats(&a["NORMAL"])?).into_iter().map(|n| (turn * n).normalize_or(Vec3::Y)).collect();
        let mut uv: Vec<_> =
            self.source.floats(&a["TEXCOORD_0"])?.as_chunks::<2>().0.iter().map(|&v| Vec2::from(v)).collect();
        let mut color = self.source.floats(&a["COLOR_0"])?.as_chunks::<4>().0.to_vec();
        ensure!(normal.len() == pos.len() && uv.len() == pos.len() && color.len() == pos.len(), "uneven vertices");
        if mat["alphaMode"] != "BLEND" {
            color.iter_mut().for_each(|c| c[3] = 1.);
        }
        // The engine repeats every texture. Keep clamped ones half a texel
        // from the edge, or the opposite edge shows through.
        let texture = &self.source.doc["textures"][index(&mat["pbrMetallicRoughness"]["baseColorTexture"]["index"])?];
        let wrap = &self.source.doc["samplers"][texture["sampler"].as_u64().unwrap_or_default() as usize];
        let size = self.source.size(index(&texture["source"])?)?;
        for (k, key) in ["wrapS", "wrapT"].into_iter().enumerate() {
            if wrap[key] == 33071 && mat["extras"]["ps2_scroll"].is_null() {
                let edge = 0.5 / size[k] as f32;
                uv.iter_mut().for_each(|v| v[k] = v[k].clamp(edge, 1. - edge));
            }
        }
        let tris = self.source.indices(&prim["indices"])?.as_chunks::<3>().0.to_vec();
        ensure!(tris.iter().flatten().all(|&i| (i as usize) < pos.len()), "bad triangle");
        Ok(Mesh { pos, normal, uv, color, tris, veil: vec![] })
    }

    // The loader wants one material for each texture. Every distinct way to
    // draw a picture gets its own entry that shares the picture's bytes.
    fn looks(&mut self, mat: &Value, fx: &Value) -> Result<Vec<usize>> {
        let m = &mat["extras"];
        let texture = index(&mat["pbrMetallicRoughness"]["baseColorTexture"]["index"])?;
        let image = index(&self.source.doc["textures"][texture]["source"])?;
        let mut extras = json!({});
        if let Some(scroll) = scroll(m, fx) {
            extras["scroll"] = json!(scroll);
        }
        if m["ps2_envmap"].is_array() {
            let scale = m["ps2_envscale"].as_f64().unwrap_or(1.);
            extras["mirror"] = json!({"flat": m["ps2_envmode"] == 1, "scale": scale, "map": m["ps2_envmap"]});
        }
        if m["ps2_fog"] == true {
            extras["fog"] = true.into();
        }
        if let Some(frames) = m["ps2_frames"].as_array().filter(|f| f.len() > 1) {
            extras["frames"] = json!(self.film(frames)?);
            extras["ticks"] = json!((60. / m["ps2_fps"].as_f64().unwrap_or(30.)).round().max(1.));
        }
        let blend = m["ps2_blend"].as_str();
        let raw = m["ps2_alpha_raw"] == true;
        let mut kinds = vec![];
        match blend {
            // The picture darkens what is behind it by its alpha. The raw
            // kind can also brighten, up to twice.
            Some("multiply") => {
                kinds.push(("BLEND", json!({"texel": if raw { "shade_raw" } else { "shade" }})));
                if raw {
                    kinds.push(("BLEND", json!({"texel": "shine", "blend": "additive"})));
                }
            }
            Some("additive") => kinds.push(("BLEND", json!({"blend": "additive"}))),
            _ => kinds.push((mat["alphaMode"].as_str().unwrap_or("OPAQUE"), json!({}))),
        }
        let mut out = vec![];
        for (mode, more) in kinds {
            let mut extras = extras.clone();
            // Its own alpha does not count.
            if m["ps2_dst_alpha"] == true {
                extras["texel"] = "full".into();
            }
            for (k, v) in more.as_object().into_iter().flatten() {
                extras[k] = v.clone();
            }
            let key = format!("{image} {mode} {extras}");
            let look = if let Some(&k) = self.looks.get(&key) {
                k
            } else {
                let k = self.out.image(self.source, image)?;
                self.out.materials.push(json!({
                    "name": format!("t4_{k}"), "alphaMode": mode, "extras": extras, "doubleSided": true,
                    "pbrMetallicRoughness": {"baseColorTexture": {"index": k}},
                }));
                // Pictures of films have no material, so the two are not
                // numbered alike.
                let look = self.out.materials.len() - 1;
                self.looks.insert(key, look);
                look
            };
            out.push(look);
        }
        Ok(out)
    }

    fn film(&mut self, frames: &[Value]) -> Result<Vec<usize>> {
        let key = serde_json::to_string(frames)?;
        if let Some(list) = self.films.get(&key) {
            return Ok(list.clone());
        }
        let mut list = vec![];
        for f in frames {
            let image = index(&self.source.doc["textures"][index(f)?]["source"])?;
            list.push(self.out.image(self.source, image)?);
        }
        self.films.insert(key, list.clone());
        Ok(list)
    }

    fn put(&mut self, layer: Layer, look: usize, name: String, extras: Value, node: Option<usize>, mesh: &Mesh) {
        if layer != Layer::Solid || node.is_some() {
            let mut part = Mesh::default();
            part.take(mesh, mesh.tris.iter().copied());
            self.parts.push(Part { layer, look, name, extras, node, mesh: part });
            return;
        }
        // The camera hides whole parts that stand in its way. Keep those
        // near the ring small, and the ground apart from what is on it.
        let mut cells: BTreeMap<[i32; 3], Vec<[u32; 3]>> = BTreeMap::new();
        for &t in &mesh.tris {
            let p = t.map(|i| mesh.pos[i as usize]);
            let c = (p[0] + p[1] + p[2]) / 3.;
            let near = !self.long && c.xz().length() < 18.;
            let size = if self.long {
                12.
            } else if near {
                4.
            } else {
                60.
            };
            let low = !self.long && p.iter().all(|p| p.y <= 0.04);
            let cell = [(c.x / size).floor() as i32, (c.z / size).floor() as i32, i32::from(near) * 2 + i32::from(low)];
            cells.entry(if low { [0, 0, cell[2]] } else { cell }).or_default().push(t);
        }
        let text = extras.to_string();
        for (cell, tris) in cells {
            let at = *self.joined.entry((look, name.clone(), text.clone(), cell)).or_insert_with(|| {
                let (name, extras) = (name.clone(), extras.clone());
                self.parts.push(Part { layer, look, name, extras, node: None, mesh: Mesh::default() });
                self.parts.len() - 1
            });
            self.parts[at].mesh.take(mesh, tris.into_iter());
        }
    }

    // Each spectator is a skinned model of its own with one looping clip.
    fn crowd(&mut self, stage: u64, people: &[Value], light: &Value, from: &dyn Vfs) -> Result<()> {
        let mut models: BTreeMap<u64, Person> = BTreeMap::new();
        let mut banks: BTreeMap<u64, Vec<u8>> = BTreeMap::new();
        let mut clips: BTreeMap<Vec<u64>, Vec<Track>> = BTreeMap::new();
        for (k, person) in people.iter().enumerate() {
            let model = person["model"].as_u64().context("no crowd model")?;
            if let std::collections::btree_map::Entry::Vacant(slot) = models.entry(model) {
                let bytes = from.read(&format!("stages/stage_{stage}_p{model}.glb"))?;
                slot.insert(Person::read(&bytes, &mut self.out)?);
            }
            let script = person["script"].as_array().context("no crowd script")?;
            let last = script.last().context("empty crowd script")?;
            let back = last["back"].as_u64().unwrap_or_default() as usize;
            let first = script.len().saturating_sub(back + 1);
            let motions: Vec<u64> = script[first..].iter().filter_map(|s| s["motions"][0].as_u64()).collect();
            if !clips.contains_key(&motions) {
                for m in &motions {
                    if let std::collections::btree_map::Entry::Vacant(slot) = banks.entry(m / 1000) {
                        slot.insert(from.read(&format!("stages/stage_{stage}_motions_{}.glb", m / 1000))?);
                    }
                }
                let tracks = tracks(stage, &motions, &banks, &mut self.out)?;
                clips.insert(motions.clone(), tracks);
            }
            let body = models.get(&model).context("missing crowd model")?;
            let turn = Quat::from_rotation_y(number(&person["heading"]).to_radians());
            let at = vec3(&person["at"]) - Vec3::Y * self.lift;
            let root =
                json!({"name": format!("t4_person_{k}"), "translation": at.to_array(), "rotation": turn.to_array()});
            let joints = body.place(root, turn, light, &mut self.out)?;
            let tracks = clips.get(&motions).context("missing crowd clip")?;
            let mut samplers = vec![];
            let mut channels = vec![];
            for t in tracks {
                let node = *joints.get(t.joint).context("bad crowd joint")?;
                channels.push(json!({"sampler": samplers.len(), "target": {"node": node, "path": t.path}}));
                samplers.push(json!({"input": t.input, "output": t.output, "interpolation": "LINEAR"}));
            }
            self.out
                .animations
                .push(json!({"name": format!("person_{k}"), "samplers": samplers, "channels": channels}));
        }
        Ok(())
    }

    pub(crate) fn finish(mut self) -> Result<Vec<u8>> {
        let mut parts = std::mem::take(&mut self.parts);
        parts.sort_by_key(|p| p.layer);
        for mut p in parts {
            if p.layer == Layer::Air && p.node.is_none() {
                let (lo, hi) = p.mesh.bounds();
                p.extras["sort"] = json!((lo + hi).extend((hi - lo).length()).map(|v| v * 0.5).to_array());
            }
            let m = &p.mesh;
            if !m.veil.is_empty() {
                let short = |v: f32| (v * 1e4).round() / 1e4;
                p.extras["mask"]["at"] = m.veil.iter().map(|v| json!(v.to_array().map(short))).collect();
            }
            let flat3 = |v: &[Vec3]| v.iter().flat_map(|v| v.to_array()).collect::<Vec<_>>();
            let attributes = json!({
                "POSITION": self.out.floats(&flat3(&m.pos), 3)?,
                "NORMAL": self.out.floats(&flat3(&m.normal), 3)?,
                "TEXCOORD_0": self.out.floats(&m.uv.iter().flat_map(|v| v.to_array()).collect::<Vec<_>>(), 2)?,
                "COLOR_0": self.out.floats(m.color.as_flattened(), 4)?,
            });
            let indices = self.out.indices(m.tris.as_flattened());
            let mesh = self.out.mesh(json!({"attributes": attributes, "indices": indices, "material": p.look}));
            let node = json!({"name": p.name, "mesh": mesh, "extras": p.extras});
            match p.node {
                Some(parent) => self.out.child(parent, node),
                None => self.out.node(node),
            };
        }
        for clip in self.source.list("animations") {
            let mut clip = clip.clone();
            let channels = clip["channels"].as_array_mut().context("empty clip")?;
            for c in channels.iter_mut() {
                let node = index(&c["target"]["node"])?;
                c["target"]["node"] = json!(self.kept.get(&node));
            }
            channels.retain(|c| c["target"]["node"].is_u64());
            if channels.is_empty() {
                continue;
            }
            for s in clip["samplers"].as_array_mut().context("empty clip")? {
                let times = self.source.floats(&s["input"])?;
                let values = self.source.floats(&s["output"])?;
                let width = values.len() / times.len().max(1);
                s["input"] = self.out.floats(&times, 1)?.into();
                s["output"] = self.out.floats(&values, width)?.into();
            }
            self.out.animations.push(clip);
        }
        self.out.finish()
    }
}

fn index(v: &Value) -> Result<usize> {
    Ok(v.as_u64().context("missing index")? as usize)
}

struct Track {
    joint: usize,
    path: String,
    input: usize,
    output: usize,
}

// Play the looping steps of a script one after another.
fn tracks(stage: u64, motions: &[u64], banks: &BTreeMap<u64, Vec<u8>>, out: &mut Writer) -> Result<Vec<Track>> {
    let mut joined: BTreeMap<(usize, String), (Vec<f32>, Vec<f32>)> = BTreeMap::new();
    let mut start = 0.;
    for m in motions {
        let bank = Source::open(banks.get(&(m / 1000)).context("missing crowd motions")?)?;
        let name = format!("stage_{stage}_m{m}");
        let clip =
            bank.list("animations").iter().find(|a| a["name"] == name.as_str()).context("missing crowd motion")?;
        let mut end = start;
        for c in clip["channels"].as_array().context("empty crowd motion")? {
            let path = c["target"]["path"].as_str().context("bad crowd channel")?;
            let sampler = &clip["samplers"][index(&c["sampler"])?];
            let (times, values) = joined.entry((index(&c["target"]["node"])?, path.into())).or_default();
            for t in bank.floats(&sampler["input"])? {
                times.push(start + t);
                end = f32::max(end, start + t);
            }
            values.extend(bank.floats(&sampler["output"])?);
        }
        start = end + 1. / 60.;
    }
    let mut list = vec![];
    for ((joint, path), (times, values)) in joined {
        let width = if path == "rotation" { 4 } else { 3 };
        ensure!(values.len() == times.len() * width, "uneven crowd motion");
        list.push(Track { joint, path, input: out.floats(&times, 1)?, output: out.floats(&values, width)? });
    }
    Ok(list)
}

struct Person {
    look: usize,
    normals: Vec<Vec3>,
    attributes: Value,
    indices: usize,
    // The parent joint and the rest offset from it.
    joints: Vec<(Option<usize>, Vec3)>,
}

impl Person {
    fn read(bytes: &[u8], out: &mut Writer) -> Result<Self> {
        let s = Source::open(bytes)?;
        let skin = &s.doc["skins"][0];
        let joints: Vec<usize> =
            skin["joints"].as_array().context("no crowd joints")?.iter().map(index).collect::<Result<_>>()?;
        let binds = s.floats(&skin["inverseBindMatrices"])?;
        let binds: Vec<Vec3> = binds.as_chunks::<16>().0.iter().map(|m| -Vec3::new(m[12], m[13], m[14])).collect();
        ensure!(binds.len() == joints.len(), "uneven crowd skeleton");
        let nodes = s.list("nodes");
        let rest = joints
            .iter()
            .enumerate()
            .map(|(i, &j)| {
                let has = |k: &usize| nodes[*k]["children"].as_array().is_some_and(|c| c.iter().any(|c| *c == j));
                let parent = joints.iter().position(has);
                (parent, binds[i] - parent.map_or(Vec3::ZERO, |p| binds[p]))
            })
            .collect();
        let image = index(&s.doc["textures"][0]["source"])?;
        let look = out.image(&s, image)?;
        let mode = s.doc["materials"][0]["alphaMode"].as_str().unwrap_or("OPAQUE");
        out.materials.push(json!({"name": format!("t4_{look}"), "alphaMode": mode, "pbrMetallicRoughness": {"baseColorTexture": {"index": look}}}));
        let (mut pos, mut normal, mut uv, mut bones, mut weights, mut tris) =
            (vec![], vec![], vec![], vec![], vec![], vec![]);
        for p in s.doc["meshes"][0]["primitives"].as_array().context("empty crowd model")? {
            let a = &p["attributes"];
            let base = pos.len() as u32 / 3;
            pos.extend(s.floats(&a["POSITION"])?);
            normal.extend(s.floats(&a["NORMAL"])?);
            uv.extend(s.floats(&a["TEXCOORD_0"])?);
            bones.extend(s.indices(&a["JOINTS_0"])?);
            weights.extend(s.floats(&a["WEIGHTS_0"])?);
            tris.extend(s.indices(&p["indices"])?.into_iter().map(|i| i + base));
        }
        let attributes = json!({
            "POSITION": out.floats(&pos, 3)?, "NORMAL": out.floats(&normal, 3)?, "TEXCOORD_0": out.floats(&uv, 2)?,
            "JOINTS_0": out.joints(&bones)?, "WEIGHTS_0": out.floats(&weights, 4)?,
        });
        let normals = normal.as_chunks::<3>().0.iter().map(|&n| Vec3::from(n)).collect();
        Ok(Self { look, normals, attributes, indices: out.indices(&tris), joints: rest })
    }

    // The engine lights only fighters. Give the crowd its light in advance.
    fn place(&self, root: Value, turn: Quat, light: &Value, out: &mut Writer) -> Result<Vec<usize>> {
        let ambient = vec3(&light["ambient"]);
        let lamps = [0, 1, 2].map(|k| (vec3(&light["lights"][k]["dir"]), vec3(&light["lights"][k]["rgb"])));
        let color = |n: &Vec3| {
            let n = turn * *n;
            let sum = lamps.iter().fold(ambient, |sum, (dir, rgb)| sum + *rgb * n.dot(*dir).max(0.));
            let c = (sum / 128.).min(Vec3::splat(2.)).powf(2.2);
            [c.x, c.y, c.z, 1.]
        };
        let colors: Vec<f32> = self.normals.iter().flat_map(color).collect();
        let root = out.node(root);
        let mut nodes: Vec<usize> = vec![];
        for (k, (parent, at)) in self.joints.iter().enumerate() {
            let above = match parent {
                Some(p) => *nodes.get(*p).context("crowd joint before its parent")?,
                None => root,
            };
            nodes.push(out.child(above, json!({"name": format!("t4_joint_{k}"), "translation": at.to_array()})));
        }
        let mut attributes = self.attributes.clone();
        attributes["COLOR_0"] = out.floats(&colors, 4)?.into();
        let mesh = out.mesh(json!({"attributes": attributes, "indices": self.indices, "material": self.look}));
        out.skins.push(json!({"joints": nodes}));
        let skin = out.skins.len() - 1;
        out.child(root, json!({"name": "t4_crowd", "mesh": mesh, "skin": skin}));
        Ok(nodes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ok_converter_common::io::StdFs;

    #[test]
    fn a_light_is_cut_along_its_mask() {
        let mesh = Mesh {
            pos: vec![Vec3::ZERO, Vec3::X * 8., Vec3::Z * 4.],
            normal: vec![Vec3::Y; 3],
            uv: vec![Vec2::ZERO, Vec2::X, Vec2::Y],
            color: vec![[1.; 4]; 3],
            tris: vec![[0, 1, 2]],
            veil: vec![Vec3::new(0., 0.5, 1.), Vec3::new(1., 0.5, 1.), Vec3::new(0., 0.5, 1.)],
        };
        let area = |m: &Mesh| -> f32 {
            let one = |t: &[u32; 3]| {
                let p = t.map(|i| m.pos[i as usize]);
                (p[1] - p[0]).cross(p[2] - p[0]).length() / 2.
            };
            m.tris.iter().map(one).sum()
        };
        let cut = mesh.clone().cut(4.);
        assert!((area(&cut) - area(&mesh)).abs() < 1e-3 && cut.tris.len() == 7);
        for (p, v) in cut.pos.iter().zip(&cut.veil) {
            assert!((p.x / 8. - v.x).abs() < 1e-5 && v.y == 0.5);
        }
        for t in &cut.tris {
            let at = t.map(|i| cut.veil[i as usize].x);
            assert!(at[0].max(at[1]).max(at[2]) - at[0].min(at[1]).min(at[2]) < 0.2501);
        }
        // One place on the mask for all of it.
        let flat = Mesh { veil: vec![Vec3::new(0.25, 0.5, 1.); 3], ..mesh };
        assert_eq!(flat.cut(4.).tris.len(), 1);
        let p = Picture { size: [2, 1], alpha: vec![0, 255] };
        assert_eq!([0.25, 0.5, 0.75, 1., 1.75].map(|x| p.at(Vec2::new(x, 0.5))), [0., 0.5, 1., 0.5, 1.]);
    }

    #[test]
    fn only_the_arenas_of_the_second_disc_are_kept() {
        for path in [
            "assets/t4/stage_03.glb",
            "assets/stages/stage_200_p1.glb",
            "assets/t4/music/stage_03.flac",
            "assets/t4/sound/stage_05_snd_232.flac",
            "assets/t4/effects/effects.json",
            "assets/pictures/t4/select_03_0.png",
            "assets/t4/force/stage_12.json",
            "assets/t4/ui/force_04.png",
        ] {
            assert_eq!(wanted(path).as_deref(), path.strip_prefix("assets/"));
        }
        for path in [
            "assets/t4/fighters/jin.glb",
            "assets/pictures/t4/select_panel_00.png",
            "assets/t4/music/menu.flac",
            "assets/t4/movies/a.avi",
            "",
        ] {
            assert_eq!(wanted(path), None, "{path}");
        }
        assert_eq!(wanted("manifest.json").as_deref(), Some("manifest.json"));
    }

    // OK_T4_DIR holds a converted disc.
    #[test]
    fn every_converted_arena_becomes_a_stage() -> Result<()> {
        let Some(dir) = std::env::var_os("OK_T4_DIR") else { return Ok(()) };
        let out = std::env::var_os("OK_T4_OUT").context("OK_T4_OUT is not set")?;
        let to = StdFs(out.into());
        let levels = add(&StdFs(dir.into()), &to, || Ok(()))?;
        assert_eq!(levels.len(), 13);
        let mut stages = vec![];
        for l in &levels {
            let bytes = to.read(l.entry["file"].as_str().context("no file")?)?;
            let s = Source::open(&bytes)?;
            let ring: Vec<Vec2> = l.ring.iter().map(|w| w.a.into()).collect();
            let size = ring.iter().zip(ring.iter().cycle().skip(1)).map(|(a, b)| a.perp_dot(*b)).sum::<f32>() / 2.;
            println!(
                "{} {:.0} m2, {} edges, {} walls, {} props, {} nodes, {} materials, {} skins, {} KB",
                l.entry["name"],
                size,
                l.ring.len(),
                l.solid.len(),
                l.props.len(),
                s.list("nodes").len(),
                s.list("materials").len(),
                s.list("skins").len(),
                bytes.len() / 1024
            );
            assert!(size > 40. && l.ring.len() >= 3 && l.props.len() <= 32);
            for wall in &l.ring {
                for p in [Vec2::new(-1.02, 0.), Vec2::new(1.02, 0.)] {
                    assert!((p - Vec2::from(wall.a)).dot(Vec2::from(wall.normal)) > 0.4);
                }
            }
            assert_eq!(s.list("images").len(), s.list("textures").len());
            for prim in s.list("meshes").iter().flat_map(|m| m["primitives"].as_array().unwrap()) {
                assert!(index(&prim["material"])? < s.list("materials").len());
            }
            stages.push(json!({"entry": l.entry, "ring": l.ring, "solid": l.solid, "props": l.props}));
        }
        to.write("levels.json", &serde_json::to_vec(&stages)?)
    }
}
