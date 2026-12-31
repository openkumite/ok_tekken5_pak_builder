//! Devil Within campaign rooms and the opening encounter's actors.
//! BDPK, EVB and GYM readers adapted from ok_tekken5_converter/src/devil.rs
//! (MIT, portvex 2026). The installable builder targets WASI, so the rooms
//! are converted one at a time without the CLI's Vorbis and Rayon dependencies.
use crate::book::{Blow, Clip};
use anyhow::{Context, Result, bail, ensure};
use ok_converter_common::psx::{Pcm, flac};
use ok_pak_common::builder::Vfs;
use ok_tekken5_converter::{
    archive::{Disc, u32_at},
    arena,
    glb::Glb,
    lz,
    math::{V3, euler_zyx, quat},
    nud,
    skeleton::Bone,
    sound,
    tim2::{self, Picture},
};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};

/// The program's load address (less its place in the file), and the addresses of the archive's index and names.
const BASE: usize = 0xff000;
const INDEX: (usize, usize) = (0x362904, 326);
const NAMES: usize = 0x363d60;

type Files<'a> = BTreeMap<String, &'a [u8]>;
type Pictures = HashMap<u32, Picture>;

fn text(d: &[u8], o: usize) -> Result<String> {
    let d = d.get(o..).context("name is outside the file")?;
    Ok(String::from_utf8_lossy(&d[..d.iter().position(|&b| b == 0).unwrap_or(d.len())]).into_owned())
}

fn half(d: &[u8], o: usize) -> Result<u16> {
    let b = d.get(o..o + 2).with_context(|| format!("no u16 at {o:#x}"))?;
    Ok(u16::from_le_bytes([b[0], b[1]]))
}

fn index<'a>(program: &[u8], data: &'a [u8]) -> Result<Files<'a>> {
    let mut out = Files::new();
    for i in 0..INDEX.1 {
        let r = INDEX.0 - BASE + 16 * i;
        let name = text(program, NAMES - BASE + u32_at(program, r)? as usize)?;
        let (o, n) = (u32_at(program, r + 4)? as usize, u32_at(program, r + 8)? as usize);
        out.insert(name.clone(), data.get(o..o + n).with_context(|| format!("{name} is outside the archive"))?);
    }
    Ok(out)
}

fn unpak(d: &[u8]) -> Result<Files<'_>> {
    ensure!(d.starts_with(b"BDPK"), "not a pak");
    let mut out = Files::new();
    let count = u32_at(d, 4)? as usize;
    // Some test paks declare unused slots beyond the last stored record.
    let count = count.min((d.len() / 0x80).saturating_sub(1));
    for r in (0..count).map(|i| 0x80 + 0x80 * i) {
        // the developers' test paks have empty records
        if d.get(r..r + 2) != Some(b"BD") {
            continue;
        }
        let (n, o) = (u32_at(d, r + 8)? as usize, u32_at(d, r + 16)? as usize);
        let name = text(d.get(r..r + 0x80).context("pak record is cut off")?, 0x14)?;
        let f = d.get(o..o + n).with_context(|| format!("{name} is outside its pak"))?;
        out.insert(name, f);
    }
    Ok(out)
}

// Campaign order and final area numbers for the supported SLUS-21059 disc.
// Area 000 contains shared resources, without a playable room layout.
const LEVELS: [(&str, &str, usize); 5] = [
    ("lab_A", "Laboratory A", 6),
    ("lab_B", "Laboratory B", 6),
    ("egy_A", "Egypt", 7),
    ("blu_A", "Blue Ruins A", 9),
    ("blu_B", "Blue Ruins B", 9),
];

mod area;
mod moves;

struct Node {
    // Its place in the file.
    at: usize,
    name: String,
    kind: u32,
    parent: String,
    values: BTreeMap<u32, u32>,
}

impl Node {
    fn float(&self, key: u32) -> f32 {
        self.values.get(&key).map_or(0.0, |v| f32::from_bits(*v))
    }
}

fn nodes(d: &[u8]) -> Result<Vec<Node>> {
    let (table, count, base) = (u32_at(d, 0x10)? as usize, u32_at(d, 0x14)? as usize, u32_at(d, 0x18)? as usize);
    ensure!(count <= d.len() / 4, "short EVB directory");
    (0..count)
        .map(|i| {
            let o = base + u32_at(d, table + 4 * i)? as usize;
            let values = (0..u32_at(d, o + 8)? as usize)
                .map(|k| Ok((u32_at(d, o + 16 + 8 * k)?, u32_at(d, o + 20 + 8 * k)?)))
                .collect::<Result<BTreeMap<_, _>>>()?;
            let parent = values.get(&0x32).map_or(Ok(String::new()), |p| text(d, o + *p as usize))?;
            Ok(Node { at: o, name: text(d, o + u32_at(d, o)? as usize)?, kind: u32_at(d, o + 4)?, parent, values })
        })
        .collect()
}

/// The models of a placed thing. Rooms call them `bg_X_000012`, `obj_X_000012` and `gim_X_000012`; what moves or breaks
/// has models for its states and parts, of which the first state's are taken.
fn models(node: &Node, have: &Files) -> Vec<String> {
    let name = node.name.rsplit_once('_').filter(|(_, n)| n.len() == 6 && n.parse::<u32>().is_ok());
    let name = name.map_or(node.name.as_str(), |(n, _)| n);
    if node.kind != 4 {
        return Vec::from_iter(Some(format!("obj_{name}")).filter(|m| have.contains_key(m)));
    }
    let name = format!("obj_obj_{}", name.trim_start_matches("gim_"));
    // the satellites of the fourth stage have a model with a name of its own
    let name = name.replace("BossStage04_Sat_p00", "BossStage04_B");
    // the letter of a variant, which has its own model only sometimes
    let plain = name.trim_end_matches(['b', 'c']);
    // the key and seal doors p00 wear the model of p01
    let door = plain.replace("_p00", "_p01");
    for n in [name.as_str(), plain, door.as_str()] {
        for whole in [n.to_string(), format!("{n}_d00")] {
            if have.contains_key(&whole) {
                return vec![whole];
            }
        }
        // no whole one: it is made of parts
        let parts: Vec<_> = (0..4).map(|i| format!("{n}_a{i:02}_d00")).filter(|m| have.contains_key(m)).collect();
        if !parts.is_empty() {
            return parts;
        }
    }
    Vec::new()
}

struct Track {
    parent: Option<usize>,
    kind: u16,
    at: usize,
}

struct Motion<'a> {
    d: &'a [u8],
    tracks: Vec<Track>,
    keys: usize,
    fps: f32,
}

impl<'a> Motion<'a> {
    fn parse(d: &'a [u8]) -> Result<Self> {
        let (tracks, frames, stride) = (half(d, 2)? as usize, half(d, 4)? as usize, half(d, 6)? as usize);
        let every_other = u32_at(d, 12)? & 0x2000_0000 != 0;
        let (keys, fps) = if every_other { (frames / 2 + 1, 30.0) } else { (frames, 60.0) };
        let table = u32_at(d, 0x20)? as usize;
        let tracks = (0..tracks)
            .map(|i| {
                let t = table + 16 * i;
                let parent = Some(half(d, t)? as usize).filter(|&p| p != 0xffff);
                let kind = half(d, t + 4)? & 15;
                let at = u32_at(d, t + 8)? as usize;
                ensure!(at + if kind == 7 { 6 } else { 12 } <= stride, "track {i} is outside its key");
                ensure!(parent.is_none_or(|p| p < i), "track {i} comes before its parent");
                Ok(Track { parent, kind, at })
            })
            .collect::<Result<Vec<_>>>()?;
        ensure!(stride > 0, "empty GYM key");
        let start = u32_at(d, 0x28)? as usize;
        let d = d.get(start..start + keys * stride).context("motion is cut off")?;
        ensure!(keys > 0 && !tracks.is_empty(), "empty motion");
        Ok(Motion { d, tracks, keys, fps })
    }

    /// Track `t` in every key; angles in radians.
    fn track(&self, t: usize) -> Vec<V3> {
        let Track { kind, at, .. } = self.tracks[t];
        self.d
            .chunks(self.d.len() / self.keys)
            .map(|k| {
                std::array::from_fn(|c| {
                    if kind == 7 {
                        let o = at + 2 * c;
                        i16::from_le_bytes([k[o], k[o + 1]]) as f32 * std::f32::consts::TAU / 65536.0
                    } else {
                        let o = at + 4 * c;
                        f32::from_le_bytes([k[o], k[o + 1], k[o + 2], k[o + 3]])
                    }
                })
            })
            .collect()
    }

    fn turns(&self, t: usize) -> Vec<[f32; 4]> {
        self.track(t).into_iter().map(|r| quat(euler_zyx(r))).collect()
    }
}

fn skeleton(d: &[u8]) -> Result<Vec<Bone>> {
    let m = Motion::parse(d)?;
    let mut bones = Vec::new();
    for (t, k) in m.tracks.chunks(3).enumerate() {
        ensure!(k.len() == 3 && [k[0].kind, k[1].kind, k[2].kind] == [0xb, 7, 3], "bone {t} has other tracks");
        let [place, turn, size] = [0, 1, 2].map(|i| m.track(3 * t + i)[0]);
        bones.push(Bone { parent: k[0].parent.map(|p| p / 3), t: place, r: turn, size, turn: None });
    }
    Ok(bones)
}

// How everybody is hit, falls, gets up and dies.
const REACTIONS: [&str; 14] = [
    "Tco_y_kao100",
    "Tco_y_hara",
    "Nco_y_hiza",
    "Mco_y_nodo",
    "Nco_y_haigoP",
    "dwfkao00",
    "naco_Uaohs",
    "noco_ao",
    "noco_utu",
    "naco_aokam",
    "naco_ut2std",
    "Ico_FATALITY_y",
    "ouch",
    "naco_chaku",
];
// What only Jin does: jump, fall, hang on an edge and guard.
const HERO: [&str; 13] = [
    "naco_jump11",
    "naco_jump22",
    "naco_jmp2k",
    "naco_rakka",
    "naco_rakka2rp",
    "naco_chaku2",
    "naco_tsukami2st",
    "naco_tsukami",
    "naco_tsukami2ja",
    "naco_tsukami2ed",
    "naco_gurd",
    "naco_gurd2st",
    "naco_gurd2hm",
];

// Body tracks have the same numbering on Jin and the standard soldier.
// Both use the common reaction and locomotion clips.
fn actor(
    paks: &BTreeMap<&str, Files>,
    all: &Files,
    code: &str,
    actions: &BTreeSet<String>,
    out: &dyn Vfs,
) -> Result<BTreeMap<String, Clip>> {
    let model = format!("obj_obj_{code}");
    let mut polys = nud::parse(all.get(&model).context("no character model")?)?;
    for p in &mut polys {
        p.colored = false;
        for v in p.strips.iter_mut().flatten() {
            v.color = [0x80; 4];
            v.bones = v.bones.map(|b| b.saturating_add(1));
        }
    }
    let bones = skeleton(all.get(&format!("gym_init_obj_{code}")).context("no skeleton")?)?;
    ensure!(bones.len() >= 26, "incomplete body");
    let mut g = Glb::default();
    let (_, skin, first) = g.skeleton(&bones);
    let pics = paks
        .iter()
        .filter(|(_, f)| f.contains_key(&model))
        .map(|(name, files)| pictures(paks, name, files))
        .find(|look| polys.iter().all(|p| look.contains_key(&p.texture)))
        .context("incomplete character textures")?;
    let (mesh, _) = g.mesh(code, &polys.iter().collect::<Vec<_>>(), &pics, false)?;
    let mesh = g.node(json!({"name": code, "mesh": mesh.context("empty model")?, "skin": skin}));
    g.roots.push(mesh);
    let mut clips = BTreeMap::new();
    for name in actions {
        let data = all.get(&format!("gym_{name}")).with_context(|| format!("missing {name}"))?;
        let m = Motion::parse(data)?;
        ensure!(matches!(m.tracks.len(), 27 | 35), "bad body animation {name}");
        let root: Vec<[f32; 3]> = m.track(0).into_iter().map(|v| v.map(|x| x * bones[0].size[1])).collect();
        clips.insert(name.clone(), path(&root, m.keys, m.fps));
        let places = [(first, root), (first + 2, m.track(1))];
        let turns: Vec<_> = (3..25).filter(|&t| m.tracks[t].kind == 7).map(|t| (first + t + 1, m.turns(t))).collect();
        g.clip(name, m.keys, m.fps, &places, &turns, &[]);
    }
    out.write(&format!("t5/within/{code}.glb"), &g.finish()?)?;
    Ok(clips)
}

const HEAD: usize = 11;

// Where a fighter looks while a beam leaves his eyes.
fn gaze(all: &Files, code: &str, blow: &Blow) -> Result<Vec<[i16; 5]>> {
    use glam::{Quat, Vec3};
    let bones = skeleton(all.get(&format!("gym_init_obj_{code}")).context("no skeleton")?)?;
    let m = Motion::parse(all.get(&format!("gym_{}", blow.clip)).with_context(|| format!("missing {}", blow.clip))?)?;
    ensure!(matches!(m.tracks.len(), 27 | 35), "bad body animation {}", blow.clip);
    // The bones over the head, from the hips on, with their turns and places in this motion.
    let mut chain = vec![];
    let mut next = Some(HEAD);
    while let Some(i) = next {
        let bone = bones.get(i).context("no head")?;
        chain.push((i, bone));
        next = bone.parent;
        ensure!(chain.len() < 30, "the bones go round");
    }
    chain.reverse();
    let still = |b: &Bone| Quat::from_array(quat(b.matrix()));
    let ahead = chain.iter().fold(Quat::IDENTITY, |q, (_, b)| q * still(b)).inverse() * Vec3::Z;
    let size = bones[0].size[1];
    let tracks: Vec<_> = chain
        .iter()
        .map(|&(i, b)| {
            let turns = (4..26).contains(&i).then_some(i - 1).filter(|&t| m.tracks[t].kind == 7).map(|t| m.turns(t));
            let places = match i {
                0 => Some(m.track(0).into_iter().map(|v| v.map(|x| x * size)).collect()),
                2 => Some(m.track(1)),
                _ => None,
            };
            (b, turns, places)
        })
        .collect();
    let first = usize::from(blow.first);
    let at = |tick: usize| {
        let k = ((tick as f32 * m.fps / 60.) as usize).min(m.keys - 1);
        let (mut turn, mut pos) = (Quat::IDENTITY, Vec3::ZERO);
        for (b, turns, places) in &tracks {
            pos += turn * Vec3::from(places.as_ref().map_or(b.t, |p: &Vec<V3>| p[k]));
            turn *= turns.as_ref().map_or_else(|| still(b), |t| Quat::from_array(t[k]));
        }
        // The body itself goes its way by the clip.
        let root = tracks[0].2.as_ref().map_or(Vec3::ZERO, |p| Vec3::from(p[k]));
        let (pos, look) = (pos - root.with_y(0.), turn * ahead);
        let degrees = [look.x.atan2(look.z), look.y.clamp(-1., 1.).asin()].map(|a| a.to_degrees().round() as i16);
        let [x, y, z] = (pos * 0.1).round().to_array().map(|v| v as i16);
        [x, y, z, degrees[0], degrees[1]]
    };
    Ok((first..first + blow.beam.len()).map(at).collect())
}

// The way of a body in millimetres, from its first key.
fn path(root: &[[f32; 3]], keys: usize, fps: f32) -> Clip {
    let ticks = (keys.saturating_sub(1) as f32 * 60. / fps).round();
    let at = |tick: f32| {
        let k = tick * fps / 60.;
        let i = (k as usize).min(root.len().saturating_sub(1));
        let (a, b) = (root[i], root[(i + 1).min(root.len() - 1)]);
        [0, 2].map(|c| ((a[c] + (b[c] - a[c]) * (k - i as f32).clamp(0., 1.) - root[0][c]) * 0.1).round() as i16)
    };
    let way = if root.is_empty() { vec![] } else { (1..=ticks as usize / 6 + 1).map(|i| at((6 * i) as f32)).collect() };
    Clip { ticks: ticks as u16, way }
}

/// The textures that are loaded with a pak: those of `common/base.pak`, the pak's own and those of its `_tex` pak.
fn pictures(paks: &BTreeMap<&str, Files>, pak: &str, files: &Files) -> Pictures {
    let tex = pak.replace(".pak", "_tex.pak");
    let own = [paks.get("common/base.pak"), Some(files), paks.get(tex.as_str())];
    own.into_iter()
        .flatten()
        .flat_map(|f| f.iter().filter(|(n, _)| n.starts_with("nut_")))
        .flat_map(|(_, d)| tim2::scan(d))
        .filter_map(|(_, p)| Some((p.id?, p)))
        .collect()
}

fn room(paks: &BTreeMap<&str, Files>, all: &Files, base: &str, evb: &[u8], out: &dyn Vfs) -> Result<Value> {
    let pak = format!("{base}.pak");
    let files = paks.get(pak.as_str()).context("missing area pak")?;
    let mut have = paks.get("common/base.pak").context("no base pak")?.clone();
    have.extend(files.iter().map(|(n, d)| (n.clone(), *d)));
    // Collision-only records can have the same name as a visual mesh.
    let bare: Files = have.iter().filter(|(_, d)| d.starts_with(b"HD51")).map(|(n, d)| (n.clone(), *d)).collect();
    have.retain(|_, d| d.starts_with(b"NUDP"));
    let pics = pictures(paks, &pak, files);
    let mut g = Glb::default();
    let mut meshes = HashMap::new();
    let mut groups: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
    let mut fog = None;
    let mut entry = None;
    let nodes = nodes(evb)?;
    let id = base.rsplit('/').next().context("missing room name")?;
    let script = all.get(&format!("bhb_gm_{id}")).with_context(|| format!("no script for {id}"))?;
    let area = area::read(evb, &nodes, &have, &bare, script)?;
    let layout = format!("t5/within/{id}.room");
    out.write(&layout, &postcard::to_allocvec(&area)?)?;
    for node in nodes {
        let group = match node.kind {
            2 => "rooms",
            3 if !node.name.contains("_hit") => "things",
            4 => "gimmicks",
            8 if fog.is_none() && node.float(0x1ba) > 0. => {
                fog = Some([0x1b6, 0x1b7, 0x1b8, 0x1b9, 0x1ba].map(|k| node.float(k)));
                continue;
            }
            // Point masters also have slaves, but those are motion paths.
            16 if entry.is_none() && !node.parent.starts_with("point_master") => {
                let pos = [13, 14, 15].map(|k| node.float(k) / 1000.);
                let facing = [node.float(9), node.float(11)];
                entry = Some((pos, facing));
                continue;
            }
            17 => "enemies",
            _ => continue,
        };
        let matrix: [f32; 16] = std::array::from_fn(|k| node.float(k as u32 + 1));
        if node.kind == 17 {
            let at = g.node(json!({"name":node.name,"matrix":matrix}));
            groups.entry(group).or_default().push(at);
            continue;
        }
        let mut all = models(&node, &have);
        // Every crystal of the fourth stage has a barrier around it.
        let barrier = "obj_obj_blu_BossStage04_barrier";
        if node.name.contains("BossStage04_Cry") && have.contains_key(barrier) {
            all.push(barrier.into());
        }
        for model in all {
            // The seat of a pendulum hangs level on its arm.
            let part = match () {
                () if model.contains("pendulum") && model.contains("_a01") => "_seat",
                () if model == barrier => "_barrier",
                () => "",
            };
            let name = format!("{}{part}", node.name);
            let mesh = if let Some(m) = meshes.get(&model) {
                *m
            } else {
                let polys = nud::parse(have[&model]).with_context(|| model.clone())?;
                let (m, _) = g.mesh(&model, &polys.iter().collect::<Vec<_>>(), &pics, true)?;
                meshes.insert(model, m);
                m
            };
            if let Some(mesh) = mesh {
                let at = g.node(json!({"name":name,"mesh":mesh,"matrix":matrix}));
                groups.entry(group).or_default().push(at);
            }
        }
    }
    let (start, facing) = entry.context("missing player entry")?;
    ensure!(groups.contains_key("rooms"), "no room geometry");
    let enemies = groups.get("enemies").map_or(0, Vec::len);
    let top = groups.into_iter().map(|(name, children)| g.node(json!({"name":name,"children":children}))).collect();
    let file = format!("t5/within/{id}.glb");
    arena::write(g, top, out, &file)?;
    Ok(json!({"file":file,"start":start,"facing":facing,"enemies":enemies,"fog":fog,"layout":layout}))
}

// What the scripts of the rooms ask for.
const SONGS: [&str; 5] = ["BGM_labo01", "BGM_site01", "BGM_monu", "BGM_robo", "BGM_ogre02"];
// What crates hold. Several of each can lie around at once.
const ITEMS: [&str; 5] = ["gold_S", "gold_M", "gold_L", "life_S", "life_M"];
pub const COPIES: usize = 4;

fn items(paks: &BTreeMap<&str, Files>, all: &Files, out: &dyn Vfs) -> Result<()> {
    let mut g = Glb::default();
    let mut top = vec![];
    for item in ITEMS {
        let model = format!("obj_obj_item_{item}_p00_d00");
        let polys = nud::parse(all.get(&model).with_context(|| format!("no {model}"))?)?;
        let look = paks
            .iter()
            .filter(|(_, f)| f.contains_key(&model))
            .map(|(name, files)| pictures(paks, name, files))
            .find(|look| polys.iter().all(|p| look.contains_key(&p.texture)))
            .with_context(|| format!("incomplete textures of {item}"))?;
        for i in 0..COPIES {
            let (mesh, _) = g.mesh(&format!("{item}_{i}"), &polys.iter().collect::<Vec<_>>(), &look, true)?;
            top.push(g.node(json!({"name": format!("{item}_{i}"), "mesh": mesh.context("empty item")?})));
        }
    }
    arena::write(g, top, out, "t5/within/items.glb")
}

pub fn add(disc: &Disc, out: &dyn Vfs, songs: bool, checkpoint: impl Fn() -> Result<()>) -> Result<serde_json::Value> {
    let program = lz::unpack(&disc.part(4)?)?;
    let data = disc.devil()?;
    let files = index(&program, &data)?;
    let mut paks = BTreeMap::new();
    for (name, bytes) in &files {
        if name.ends_with(".pak") && !bytes.is_empty() {
            paks.insert(name.as_str(), unpak(bytes).with_context(|| name.clone())?);
        }
    }
    // Scripts name motions by the numbers of the records.
    let mut motions = BTreeMap::new();
    for (_, bytes) in files.iter().filter(|(n, b)| n.ends_with(".pak") && !b.is_empty()) {
        for r in bytes.get(0x80..).unwrap_or(&[]).as_chunks::<0x80>().0.iter().take(u32_at(bytes, 4)? as usize) {
            if r.starts_with(b"BD")
                && let Ok(name) = text(r, 0x14)
                && name.starts_with("gym_")
            {
                motions.entry(u32_at(r, 4)?).or_insert(name);
            }
        }
    }
    let all: Files = paks.values().flatten().map(|(n, d)| (n.clone(), *d)).collect();
    let mut stages = Vec::new();
    for (code, title, count) in LEVELS {
        let mut rooms = Vec::with_capacity(count);
        for n in 1..=count {
            checkpoint()?;
            let base = format!("area/{code}/{code}_{n:03}");
            let layout = format!("{base}.evb");
            let evb = files.get(&layout).with_context(|| format!("missing {layout}"))?;
            rooms.push(room(&paks, &all, &base, evb, out).with_context(|| format!("converting {layout}"))?);
        }
        stages.push(json!({"name":title,"rooms":rooms}));
    }
    checkpoint()?;
    items(&paks, &all, out)?;
    let mut music = BTreeMap::new();
    for song in SONGS.iter().filter(|_| songs) {
        checkpoint()?;
        let data = files.get(&format!("stream/{song}.nps")).with_context(|| format!("missing {song}"))?;
        let sound::Song { channels, rate, from, .. } = sound::stream(data).with_context(|| song.to_string())?;
        let [left, right] = channels.as_slice() else { bail!("{song} is not stereo") };
        let samples = left.iter().zip(right).flat_map(|(&l, &r)| [l, r].map(|v| (v * 32768.) as i16)).collect();
        let file = format!("t5/within/{song}.flac");
        out.write(&file, &flac(&Pcm { rate, channels: 2, samples })?)?;
        music.insert(*song, json!({"file": file, "loop_start": from.map(|f| f64::from(f) / f64::from(rate))}));
    }
    let mut fighters = moves::read(&all, &motions)?;
    for (monster, soldier) in moves::SAME {
        let mut copy = fighters.iter().find(|f| f.code == soldier).context("no soldier for a monster")?.clone();
        copy.code = monster.into();
        fighters.push(copy);
    }
    let mut actors = BTreeMap::new();
    for f in &mut fighters {
        checkpoint()?;
        let own = f.common.iter().chain(f.blows.iter().map(|b| &b.clip)).filter(|c| !c.is_empty()).cloned();
        let mut clips: BTreeSet<String> = own.chain(REACTIONS.map(str::to_string)).collect();
        if matches!(f.code.as_str(), "jin" | "devil") {
            clips.extend(HERO.map(str::to_string));
        }
        for b in f.blows.iter_mut().filter(|b| !b.beam.is_empty()) {
            b.beam = gaze(&all, &f.code, b)?;
        }
        f.clips = actor(&paks, &all, &f.code, &clips, out).with_context(|| format!("converting {}", f.code))?;
        actors.insert(f.code.clone(), format!("t5/within/{}.glb", f.code));
    }
    out.write("t5/within/moves.t5", &postcard::to_allocvec(&crate::book::Within { fighters })?)?;
    let pictures = tim2::scan(all.get("nut_base").context("missing laboratory HUD")?);
    let mut hud = Vec::new();
    for slot in [
        11, 12, 15, 16, 17, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27, 29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 41,
        42, 43, 45,
    ] {
        let (_, picture) = pictures.get(slot).context("incomplete laboratory HUD")?;
        let file = format!("t5/within/hud_{slot:02}.png");
        out.write(&file, &tim2::png(picture)?)?;
        hud.push(json!({"file": file, "slot":slot}));
    }
    Ok(json!({
        "hud":hud,
        "stages": stages,
        "moves": "t5/within/moves.t5",
        "actors": actors,
        "items": "t5/within/items.glb",
        "music": music
    }))
}
