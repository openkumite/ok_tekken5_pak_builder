//! The soldiers of Tekken Force. Tekken 4 keeps its moves in nearly the same
//! records as Tekken 5 and plays the same 23 motion tracks on bones with
//! other numbers. Rewrite both into the move books of this pak.
use crate::{
    book::{Book, CLIP, Force, IMPULSE_TICKS, Link, Reaction, Strike},
    combat::{bake, receive, rise, stance},
    glb::{Source, Writer},
};
use anyhow::{Context, Result, ensure};
use ok_converter_common::io::Vfs;
use ok_tekken5_converter::{
    motion::{Bank, Frame},
    skeleton,
};
use serde::Deserialize;
use serde_json::json;
use std::collections::{BTreeMap, BTreeSet, btree_map::Entry};

pub const TYPES: usize = 6;
const TRACKS: usize = 23;

// Our joint for each joint of a Tekken 4 fighter. Joint 0 is the root, which
// Tekken 4 leaves out, and 1 never moves.
const JOINT: [usize; 21] = [2, 3, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 4, 15, 16, 17, 21, 18, 19, 20, 22];
const JOINTS: usize = 23;
const PARENT: [Option<usize>; JOINTS] = [
    None,
    Some(0),
    Some(1),
    Some(2),
    Some(1),
    Some(3),
    Some(5),
    Some(3),
    Some(7),
    Some(8),
    Some(9),
    Some(3),
    Some(11),
    Some(12),
    Some(13),
    Some(4),
    Some(15),
    Some(16),
    Some(4),
    Some(18),
    Some(19),
    Some(17),
    Some(20),
];

#[derive(Deserialize)]
struct File {
    scale: f32,
    moves: Tables,
    motions: BTreeMap<u16, Motion>,
}
#[derive(Deserialize)]
struct Motion {
    frames: usize,
    at: usize,
}
#[derive(Deserialize)]
struct Tables {
    aliases: Vec<u32>,
    moves: Vec<Vec<u32>>,
    cancels: Vec<[u32; 5]>,
    groups: Vec<[u32; 5]>,
    requirements: Vec<[u16; 2]>,
    hits: Vec<[u32; 3]>,
    reactions: Vec<Vec<u8>>,
    pushbacks: Vec<(u16, i16, u16, u32)>,
    pushback_values: Vec<i16>,
    sound_lists: Vec<u16>,
}

impl Tables {
    fn word(&self, m: usize, k: usize) -> Result<u32> {
        self.moves.get(m).and_then(|w| w.get(k)).copied().with_context(|| format!("no soldier move {m}"))
    }
    // Moves above 0x8000 are shortcuts, the same in every list.
    fn named(&self, m: u32) -> Option<usize> {
        let m = if m & 0x8000 != 0 { *self.aliases.get((m & 0x7fff) as usize)? } else { m };
        Some(m as usize).filter(|&m| m < self.moves.len())
    }
    // The ways out of a move, with shared lists in place. The last one is
    // where it goes on its own.
    fn cancels(&self, m: usize) -> Result<Vec<[u32; 5]>> {
        let mut out = vec![];
        for &c in self.cancels.iter().skip(self.word(m, 3)? as usize).take(4096) {
            if c[0] == 0x8003 {
                out.extend(self.groups.iter().skip(c[2] as usize).take(1024).take_while(|c| c[0] != 0x8004));
                continue;
            }
            out.push(c);
            if c[0] == 0x8000 {
                return Ok(out);
            }
        }
        anyhow::bail!("soldier move {m} has no end")
    }
    fn needs(&self, k: u32) -> impl Iterator<Item = [u16; 2]> {
        let list = self.requirements.iter().copied().skip(k as usize).take(32);
        list.take_while(|r| r[0] != 263).filter(|r| r[0] != 0 && r[0] & 0x8000 == 0)
    }
    fn free(&self, c: &[u32; 5]) -> bool {
        self.needs(c[1]).next().is_none()
    }
    fn strikes(&self, m: usize) -> bool {
        // 0x4000 is a grab. The pair would need both of its bodies.
        self.word(m, 12).is_ok_and(|w| w & 0xff != 0) && self.hit(m).is_ok_and(|h| h[1] > 0 && h[1] < 0x100)
    }
    // Each hit record has its conditions. The last of the list has none.
    fn hit(&self, m: usize) -> Result<[u32; 3]> {
        let list = self.hits.iter().skip(self.word(m, 6)? as usize).take(16);
        list.copied().find(|h| self.needs(h[0]).next().is_none()).context("soldier strike without a hit")
    }
    fn end(&self, m: usize) -> Result<[u32; 5]> {
        self.cancels(m)?.last().copied().context("no end")
    }
}

fn window(c: &[u32; 5]) -> [u16; 3] {
    [0, 8, 16].map(|k| (c[4] >> k & 0xff) as u16)
}

struct Soldier<'a> {
    file: File,
    channels: &'a [u8],
    scale: f32,
    bones: Vec<skeleton::Bone>,
}

impl Soldier<'_> {
    fn motion(&self, m: usize) -> Result<u16> {
        Ok(self.file.moves.word(m, 0)? as u16)
    }
    fn clip(&self, id: u16) -> Result<Vec<[[i16; 3]; TRACKS]>> {
        let m = self.file.motions.get(&id).with_context(|| format!("no soldier motion {id}"))?;
        let size = 6 * TRACKS;
        let data = self.channels.get(m.at * size..(m.at + m.frames) * size).context("short soldier motions")?;
        let pose =
            |p: &[u8]| std::array::from_fn(|t| [0, 2, 4].map(|c| i16::from_le_bytes([p[6 * t + c], p[6 * t + c + 1]])));
        Ok(data.chunks_exact(size).map(pose).collect())
    }
    fn frames(&self, id: u16) -> Result<Vec<Frame>> {
        Ok(self.clip(id)?.into_iter().map(|p| p.map(|t| t.map(f32::from))).collect())
    }
    fn length(&self, m: usize, frames: usize) -> Result<u16> {
        let [_, _, at] = window(&self.file.moves.end(m)?);
        Ok(if at == 0 { frames as u16 } else { at })
    }

    // The records match the ones of Tekken 5. See `Source::reaction`.
    fn reaction(&self, record: u32, slot: usize, push: usize) -> Result<Reaction> {
        let t = &self.file.moves;
        let r = t.reactions.get(record as usize).context("no soldier reaction")?;
        let half = |o: usize| r.get(o..o + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]));
        let n = half(slot);
        let Some(m) = (n != 0).then(|| t.named(n.into())).flatten() else { return Ok(Reaction::default()) };
        let motion = self.motion(m)?;
        let frames = self.file.motions.get(&motion).context("no reaction motion")?.frames;
        let end = t.end(m)?[2];
        let &(ticks, speed, count, first) = t.pushbacks.get(usize::from(half(push))).context("no pushback")?;
        let mut delta = [0; IMPULSE_TICKS];
        for (d, v) in delta.iter_mut().zip(t.pushback_values.iter().skip(first as usize).take(usize::from(count))) {
            *d = *v;
        }
        Ok(Reaction {
            motion,
            frames: self.length(m, frames)?,
            angle: if push < 24 { half(28 + push / 2) as i16 } else { 0 },
            push: delta,
            slide: (ticks, speed),
            knockdown: (0x8004..=0x800e).contains(&end),
            prone: (0x8008..=0x800e).contains(&end),
            wall: 0,
        })
    }

    fn strike(&self, m: usize) -> Result<Strike> {
        let t = &self.file.moves;
        let motion = self.motion(m)?;
        let frames = self.frames(motion)?;
        let active = t.word(m, 12)?;
        let first = (active & 0xff) as u16;
        let last = ((active >> 8 & 0xff) as u16).max(first);
        let limbs = t.word(m, 11)?.to_le_bytes();
        let baked = bake(&self.bones, self.scale, &frames, &[], (first, last), limbs)?;
        let [_, damage, record] = t.hit(m)?;
        // Bits of the second byte: low, middle, high. Seven of them all
        // cannot be guarded.
        let level = match t.word(m, 2)? >> 8 & 7 {
            1 | 3 | 5 => 1,
            4 => 5,
            7 => 7,
            _ => 2,
        };
        let mut links = vec![];
        let mut automatic = None;
        for c in t.cancels(m)? {
            let [first, last, switch] = window(&c);
            let link = Link {
                buttons: (c[0] >> 16) as u16 & 15,
                directions: c[0] as u16 & 0x3ff,
                first,
                last,
                switch,
                to: c[2] as u16,
            };
            if c[0] >= 0x8000 && c[0] >> 28 != 2 || c[2] >= 0x8000 || !t.strikes(c[2] as usize) || !t.free(&c) {
                continue;
            }
            if link.buttons != 0 {
                links.push(link);
            } else if c[0] == 0 && automatic.is_none() {
                automatic = Some(link);
            }
        }
        let mut cues = vec![];
        let mut contact_sound = None;
        for &code in t.sound_lists.iter().skip(t.word(m, 8)? as usize).take_while(|&&c| c != 0xffff).take(16) {
            match code {
                // The strike in the air and its landing. Their voices are
                // on the other disc.
                0x6014 | 0x6015 => cues.push((0, crate::book::Cue::Effect(if code == 0x6014 { 0x1e } else { 0x1f }))),
                0x700c..=0x7010 => contact_sound = Some(if damage >= 20 { 0x1f } else { 0x1e }),
                _ => {}
            }
        }
        let low = level == 1;
        let down = self.reaction(record, 0x4c, 20)?;
        let end = self.length(m, frames.len())?.max(last + 1);
        Ok(Strike {
            cues,
            contact_sound,
            lean: baked.lean,
            body: baked.body,
            travel: baked.travel,
            contacts: baked.contacts,
            shafts: baked.shafts,
            limbs,
            motion,
            first,
            last,
            end,
            level,
            damage: damage as u8,
            links,
            automatic,
            hit: self.reaction(record, 0x34, 0)?,
            counter: self.reaction(record, 0x38, 16)?,
            guard: self.reaction(record, if low { 0x4a } else { 0x48 }, 24)?,
            crouch_hit: self.reaction(record, 0x36, 0)?,
            crouch_counter: self.reaction(record, 0x3a, 16)?,
            crouch_guard: self.reaction(record, 0x4a, 24)?,
            grounded: [down; 2],
            airborne: Some(self.reaction(record, 0x4e, 20)?).filter(|r| r.motion != 0),
            ..Strike::default()
        })
    }

    // Everything the stance can attack with, and what follows it.
    fn attacks(&self) -> Result<BTreeSet<usize>> {
        let t = &self.file.moves;
        let start = t.named(0x8001).context("soldier without a stance")?;
        let mut todo = vec![start];
        let mut seen = BTreeSet::new();
        while let Some(m) = todo.pop() {
            for c in t.cancels(m)? {
                let Some(to) = t.named(c[2]).filter(|_| c[0] != 0x8000) else { continue };
                if (m == start || c[2] < 0x8000) && t.strikes(to) && seen.insert(to) {
                    todo.push(to);
                }
            }
        }
        ensure!(!seen.is_empty(), "soldier without attacks");
        Ok(seen)
    }
    // The plain walk or dash behind an input of the stance.
    fn step(&self, code: u32) -> Result<u16> {
        let t = &self.file.moves;
        let list = t.cancels(t.named(0x8001).context("soldier without a stance")?)?;
        let to = list.iter().rfind(|c| c[0] == code).and_then(|c| t.named(c[2])).context("soldier cannot walk")?;
        self.motion(to)
    }

    fn book(&self, common: &Bank) -> Result<Book> {
        let t = &self.file.moves;
        let mut strikes = BTreeMap::new();
        for m in self.attacks()? {
            strikes.insert(u16::try_from(m)?, self.strike(m).with_context(|| format!("soldier strike {m}"))?);
        }
        let mut reactions = BTreeMap::new();
        for s in strikes.values() {
            let all = [s.hit, s.guard, s.counter, s.crouch_hit, s.crouch_counter, s.crouch_guard, s.grounded[0]];
            for r in all.into_iter().chain(s.airborne).filter(|r| r.motion != 0) {
                if let Entry::Vacant(place) = reactions.entry(r.motion) {
                    let frames = self.frames(r.motion)?;
                    let mut clip = receive(&self.bones, self.scale, &frames, None)?;
                    clip.frames = vec![];
                    place.insert(clip);
                }
            }
        }
        let idle = |k: u32| self.motion(t.named(0x8000 | k).context("no soldier stance")?);
        let (stand, crouch) = (idle(1)?, idle(2)?);
        Ok(Book {
            skeleton: skeleton_file(&self.bones, self.scale),
            stand,
            standing_body: stance(&self.bones, self.scale, &self.frames(stand)?)?,
            crouch,
            crouching_body: stance(&self.bones, self.scale, &self.frames(crouch)?)?,
            rise: rise(common, self.scale)?,
            walk: [self.step(0x40)?, self.step(0x10)?],
            dash: [self.step(0x8001)?, self.step(0x8002)?],
            win: stand,
            intro: stand,
            base: 0x8001,
            strikes,
            reactions,
            ..Book::default()
        })
    }
}

pub(crate) fn skeleton_file(bones: &[skeleton::Bone], scale: f32) -> Vec<u8> {
    let n = bones.len() as u32;
    let mut out: Vec<u8> = [50 | n << 16, scale.to_bits(), 20, 20 + 4 * n, 20 + 16 * n]
        .into_iter()
        .chain(bones.iter().map(|b| b.parent.map_or(u32::MAX, |p| p as u32)))
        .chain(bones.iter().flat_map(|b| b.t.map(f32::to_bits)))
        .flat_map(u32::to_le_bytes)
        .collect();
    out.resize(out.len() + 12 * bones.len(), 0);
    out
}

// The model on our joints. Its clips stay behind: they are in the book.
fn model(bytes: &[u8]) -> Result<(Vec<u8>, Vec<skeleton::Bone>)> {
    let s = Source::open(bytes)?;
    let skin = &s.doc["skins"][0];
    let binds = s.floats(&skin["inverseBindMatrices"])?;
    let binds = binds.as_chunks::<16>().0;
    ensure!(binds.len() == JOINT.len(), "a soldier has {} joints", binds.len());
    let mut at = [[0_f32; 3]; JOINTS];
    for (m, &j) in binds.iter().zip(&JOINT) {
        at[j] = [-m[12], -m[13], -m[14]];
    }
    at[1] = at[0];
    let bones: Vec<skeleton::Bone> = PARENT
        .iter()
        .zip(&at)
        .map(|(&parent, t)| skeleton::Bone {
            parent,
            t: std::array::from_fn(|k| t[k] - parent.map_or(0., |p| at[p][k])),
            r: [0.; 3],
            size: [1.; 3],
            turn: None,
        })
        .collect();
    let mut out = Writer::default();
    let image = s.doc["textures"][0]["source"].as_u64().context("soldier without a picture")? as usize;
    let look = out.image(&s, image)?;
    out.materials.push(
        json!({"name": "soldier", "alphaMode": "MASK", "pbrMetallicRoughness": {"baseColorTexture": {"index": look}}}),
    );
    let (mut pos, mut normal, mut uv, mut joints, mut weights, mut tris) =
        (vec![], vec![], vec![], vec![], vec![], vec![]);
    for p in s.doc["meshes"][0]["primitives"].as_array().context("empty soldier")? {
        let a = &p["attributes"];
        let base = pos.len() as u32 / 3;
        pos.extend(s.floats(&a["POSITION"])?);
        normal.extend(s.floats(&a["NORMAL"])?);
        uv.extend(s.floats(&a["TEXCOORD_0"])?);
        weights.extend(s.floats(&a["WEIGHTS_0"])?);
        for j in s.indices(&a["JOINTS_0"])? {
            joints.push(*JOINT.get(j as usize).context("soldier joint outside the skeleton")? as u32);
        }
        tris.extend(s.indices(&p["indices"])?.into_iter().map(|i| i + base));
    }
    let attributes = json!({
        "POSITION": out.floats(&pos, 3)?, "NORMAL": out.floats(&normal, 3)?, "TEXCOORD_0": out.floats(&uv, 2)?,
        "JOINTS_0": out.joints(&joints)?, "WEIGHTS_0": out.floats(&weights, 4)?,
    });
    let indices = out.indices(&tris);
    let mesh = out.mesh(json!({"attributes": attributes, "indices": indices, "material": 0}));
    let root = out.node(json!({"name": "soldier", "scale": [0.001, 0.001, 0.001]}));
    let mut nodes: Vec<usize> = vec![];
    for (i, b) in bones.iter().enumerate() {
        let above = b.parent.map_or(root, |p| nodes[p]);
        nodes.push(out.child(above, json!({"name": format!("bone_{i:03}"), "translation": b.t})));
    }
    let binds: Vec<f32> =
        at.iter().flat_map(|t| [1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., -t[0], -t[1], -t[2], 1.]).collect();
    let binds = out.floats(&binds, 16)?;
    out.skins.push(json!({"joints": nodes, "inverseBindMatrices": binds}));
    out.node(json!({"name": "body", "mesh": mesh, "skin": 0}));
    Ok((out.finish()?, bones))
}

// Each type has the same motions under its own numbers.
#[derive(Default)]
struct Pool {
    clips: Vec<Vec<[[i16; 3]; TRACKS]>>,
    known: BTreeMap<Vec<[[i16; 3]; TRACKS]>, u16>,
}
impl Pool {
    fn slot(&mut self, clip: Vec<[[i16; 3]; TRACKS]>) -> Result<u16> {
        if let Some(&k) = self.known.get(&clip) {
            return Ok(k);
        }
        let k = CLIP | u16::try_from(self.clips.len())?;
        ensure!(k < 2 * CLIP, "too many soldier motions");
        self.clips.push(clip.clone());
        self.known.insert(clip, k);
        Ok(k)
    }
}

/// Converts the six types. Returns their data and the paths of their models.
pub fn add(from: &dyn Vfs, to: &dyn Vfs, common: &[u8]) -> Result<(Force, Vec<String>)> {
    let common = Bank::parse(common)?;
    let mut pool = Pool::default();
    let mut soldiers = vec![];
    let mut files = vec![];
    for k in 0..TYPES {
        let path = |kind: &str| format!("t4/force/soldier_{k}.{kind}");
        let (glb, bones) = model(&from.read(&path("glb"))?)?;
        let file: File = serde_json::from_slice(&from.read(&path("json"))?)?;
        let channels = from.read(&path("channels"))?;
        let scale = file.scale / 100.;
        let soldier = Soldier { file, channels: &channels, scale, bones };
        let mut book = soldier.book(&common).with_context(|| format!("soldier type {k}"))?;
        let mut slot = |id: &mut u16| -> Result<()> {
            if *id != 0 {
                *id = pool.slot(soldier.clip(*id)?)?;
            }
            Ok(())
        };
        for id in [&mut book.stand, &mut book.crouch, &mut book.win, &mut book.intro] {
            slot(id)?;
        }
        for id in book.walk.iter_mut().chain(&mut book.dash) {
            slot(id)?;
        }
        for s in book.strikes.values_mut() {
            slot(&mut s.motion)?;
            let all = [
                &mut s.hit,
                &mut s.guard,
                &mut s.counter,
                &mut s.crouch_hit,
                &mut s.crouch_counter,
                &mut s.crouch_guard,
            ];
            for r in all.into_iter().chain(&mut s.grounded).chain(&mut s.airborne) {
                slot(&mut r.motion)?;
            }
        }
        for (mut id, clip) in std::mem::take(&mut book.reactions) {
            slot(&mut id)?;
            book.reactions.insert(id, clip);
        }
        let file = format!("t4/force/type_{k}.glb");
        to.write(&file, &glb)?;
        files.push(file);
        soldiers.push(book);
    }
    Ok((Force { soldiers, clips: pool.clips, stages: vec![] }, files))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn joints_follow_their_parents() {
        assert!(PARENT.iter().enumerate().all(|(i, p)| p.is_none_or(|p| p < i)));
        let used: BTreeSet<usize> = JOINT.into_iter().collect();
        assert_eq!(used, (2..JOINTS).collect());
    }

    #[test]
    fn a_skeleton_reads_back() -> Result<()> {
        let bone = |parent, t| skeleton::Bone { parent, t, r: [0.; 3], size: [1.; 3], turn: None };
        let bytes = skeleton_file(&[bone(None, [1., 2., 3.]), bone(Some(0), [4., 5., 6.])], 1.05);
        let read = skeleton::parse(&bytes)?;
        assert_eq!(skeleton::scale(&bytes)?, 1.05);
        assert_eq!((read[1].parent, read[1].t, read[0].t), (Some(0), [4., 5., 6.], [1., 2., 3.]));
        Ok(())
    }

    /// OK_T4_FORCE=… OK_T5_COMBAT=…/combat.t5 cargo test soldiers_of_the_disc
    #[test]
    fn soldiers_of_the_disc() -> Result<()> {
        let (Ok(force), Ok(combat)) = (std::env::var("OK_T4_FORCE"), std::env::var("OK_T5_COMBAT")) else {
            return Ok(());
        };
        let combat: crate::book::Combat = postcard::from_bytes(&std::fs::read(combat)?)?;
        let bank = Bank::parse(&combat.common)?;
        for k in 0..TYPES {
            let path = |kind: &str| std::path::Path::new(&force).join(format!("soldier_{k}.{kind}"));
            let (_, bones) = model(&std::fs::read(path("glb"))?)?;
            let file: File = serde_json::from_slice(&std::fs::read(path("json"))?)?;
            let channels = std::fs::read(path("channels"))?;
            let scale = file.scale / 100.;
            let book = Soldier { file, channels: &channels, scale, bones }.book(&bank)?;
            let reach = |s: &Strike| s.contacts.iter().map(|c| c[2]).max().unwrap_or(0);
            let s = book.strikes.values();
            println!(
                "type {k}: {} strikes, {} reactions, reach {}..{}, stand {:?}",
                s.len(),
                book.reactions.len(),
                s.clone().map(reach).min().unwrap_or(0),
                s.clone().map(reach).max().unwrap_or(0),
                book.standing_body[0]
            );
            // Head over the hips, ankles near the floor, limbs in reach.
            let [head, .., foot] = book.standing_body[0];
            assert!((1300..1800).contains(&head[1]) && (20..200).contains(&foot[1]), "type {k}: {head:?} {foot:?}");
            assert!(s.clone().all(|s| s.end > s.last && s.damage > 0 && s.hit.motion != 0));
            assert!(s.clone().filter(|s| reach(s) > 400).count() * 10 >= s.len() * 9);
            for l in s.flat_map(|s| s.links.iter().chain(&s.automatic)) {
                assert!(book.strikes.contains_key(&l.to));
            }
        }
        Ok(())
    }
}
