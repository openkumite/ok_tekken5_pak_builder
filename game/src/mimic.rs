//! The motions of another fighter, for Mokujin. The disc has no moves of
//! Mokujin's own: every round goes in the style of somebody else.
//! Only the clips that are seen are decoded. A whole model takes too long
//! between two rounds.
use crate::view::read_part;
use anyhow::{Context, Result, ensure};
use glam::{Quat, Vec3};
use kumite_assets::console::formats::gltf_model::{Channel, Clip, Track};
use serde::Deserialize;
use serde_json::value::RawValue;
use std::collections::BTreeMap;

/// The joints of the body come first and are the same for everybody. The
/// clothes and the hair of each fighter follow.
const BODY: usize = 55;

/// The fighter of each style, in the order of the disc. Nobody copies
/// Mokujin or Jinpachi, and two fighters share the moves of another one.
const STYLES: [usize; 29] =
    [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 12, 14, 15, 16, 17, 18, 19, 21, 22, 23, 24, 25, 26, 27, 28, 29, 30, 31];
pub const MOKUJIN: usize = 20;

/// Whose moves a fighter has in this round. The disc draws the styles of all
/// rounds before a match, one list for each side. `luck` is the same for
/// everybody who sees the match.
pub fn style(fighter: usize, luck: Option<u32>, round: u16, seat: usize) -> usize {
    let Some(luck) = luck.filter(|_| fighter == MOKUJIN) else { return fighter };
    let mut x = luck ^ (u32::from(round) << 4 | seat as u32).wrapping_mul(0x9e37_79b9);
    for k in [0x85eb_ca6b, 0xc2b2_ae35] {
        x = (x ^ x >> 15).wrapping_mul(k);
    }
    STYLES[(x ^ x >> 16) as usize % STYLES.len()]
}

#[derive(Deserialize)]
struct Doc<'a> {
    #[serde(borrow)]
    animations: Vec<&'a RawValue>,
    accessors: Vec<Accessor>,
    #[serde(rename = "bufferViews")]
    views: Vec<Place>,
    skins: Vec<Skin>,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: Option<usize>,
    #[serde(default)]
    byte_offset: usize,
    component_type: u32,
    count: usize,
}
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Place {
    #[serde(default)]
    byte_offset: usize,
    byte_length: usize,
}
#[derive(Deserialize)]
struct Skin {
    joints: Vec<usize>,
}
#[derive(Deserialize)]
struct Motion<'a> {
    name: &'a str,
    samplers: Vec<Sampler>,
    channels: Vec<Way<'a>>,
}
#[derive(Deserialize)]
struct Sampler {
    input: usize,
    output: usize,
}
#[derive(Deserialize)]
struct Way<'a> {
    sampler: usize,
    #[serde(borrow)]
    target: Target<'a>,
}
#[derive(Deserialize)]
struct Target<'a> {
    node: usize,
    path: &'a str,
}

/// The clips of a fighter, on the joints of somebody else.
pub struct Moves {
    pub file: String,
    clips: BTreeMap<String, Clip>,
    texts: BTreeMap<String, Box<str>>,
    accessors: Vec<Accessor>,
    views: Vec<Place>,
    joints: Vec<usize>,
    // How much bigger the one who copies is.
    size: f32,
    // The part of the file with the motions, and where it begins.
    data: (usize, Vec<u8>),
}
impl Moves {
    pub fn load(file: &str, size: f32) -> Result<Self> {
        let head = read_part(file, 0, 20)?;
        let len = u32::from_le_bytes(head.get(12..16).context("short GLB")?.try_into()?);
        let json = read_part(file, 20, len)?;
        let doc: Doc = serde_json::from_slice(&json).with_context(|| format!("bad motions of {file}"))?;
        let mut texts = BTreeMap::new();
        let (mut from, mut to) = (usize::MAX, 0);
        for raw in doc.animations {
            #[derive(Deserialize)]
            struct Name<'a> {
                name: &'a str,
            }
            let name = serde_json::from_str::<Name>(raw.get())?.name;
            if !name.starts_with("a_") {
                continue;
            }
            for s in serde_json::from_str::<Motion>(raw.get())?.samplers {
                for k in [s.input, s.output] {
                    let view =
                        doc.accessors.get(k).and_then(|a| doc.views.get(a.buffer_view?)).context("bad motion")?;
                    from = from.min(view.byte_offset);
                    to = to.max(view.byte_offset + view.byte_length);
                }
            }
            texts.insert(name.to_owned(), raw.get().into());
        }
        ensure!(from < to, "{file} has no motions");
        // The JSON and the head of the other chunk come before it.
        let data = read_part(file, 28 + u64::from(len) + from as u64, u32::try_from(to - from)?)?;
        ensure!(data.len() == to - from, "short motions of {file}");
        let joints = doc.skins.into_iter().next().context("fighter without joints")?.joints;
        ensure!(joints.len() >= BODY, "incomplete skeleton in {file}");
        Ok(Self {
            file: file.into(),
            clips: BTreeMap::new(),
            texts,
            accessors: doc.accessors,
            views: doc.views,
            joints,
            size,
            data: (from, data),
        })
    }

    /// A clip for the joints of the one who copies.
    pub fn clip(&mut self, name: &str, joints: &[usize]) -> Result<&Clip> {
        if !self.clips.contains_key(name) {
            let text = self.texts.get(name).with_context(|| format!("Missing {name} in {}", self.file))?;
            let motion: Motion = serde_json::from_str(text)?;
            let mut clip = Clip { duration: 0., channels: vec![] };
            for way in &motion.channels {
                let Some(joint) = self.joints[..BODY].iter().position(|&n| n == way.target.node) else { continue };
                let node = *joints.get(joint).context("missing joint")?;
                let s = motion.samplers.get(way.sampler).with_context(|| format!("bad clip {}", motion.name))?;
                let times: Vec<f32> = self.floats(s.input, 1)?;
                let values = |n| self.floats(s.output, n);
                let track = match way.target.path {
                    "translation" => Track::T(
                        values(3)?.as_chunks().0.iter().map(|v: &[f32; 3]| Vec3::from(*v) * self.size).collect(),
                    ),
                    "rotation" => {
                        Track::R(values(4)?.as_chunks().0.iter().map(|v: &[f32; 4]| Quat::from_array(*v)).collect())
                    }
                    "scale" => Track::S(values(3)?.as_chunks().0.iter().map(|v: &[f32; 3]| Vec3::from(*v)).collect()),
                    _ => continue,
                };
                clip.duration = clip.duration.max(times.last().copied().unwrap_or(0.));
                clip.channels.push(Channel { node, times, track });
            }
            self.clips.insert(name.into(), clip);
        }
        self.clips.get(name).context("missing clip")
    }

    fn floats(&self, accessor: usize, parts: usize) -> Result<Vec<f32>> {
        let a = self.accessors.get(accessor).context("bad accessor")?;
        let view = a.buffer_view.and_then(|v| self.views.get(v)).context("bad view")?;
        let at = view.byte_offset + a.byte_offset - self.data.0;
        let count = a.count * parts;
        let bytes = |size: usize| self.data.1.get(at..at + count * size).context("short motion");
        Ok(match a.component_type {
            5126 => bytes(4)?.as_chunks().0.iter().map(|b| f32::from_le_bytes(*b)).collect(),
            5122 => {
                bytes(2)?.as_chunks().0.iter().map(|b| (f32::from(i16::from_le_bytes(*b)) / 32767.).max(-1.)).collect()
            }
            kind => anyhow::bail!("unknown kind {kind} of numbers"),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        Catalog, Mode,
        fight::{Fight, Player, melee},
        view,
    };
    use kumite_assets::console::formats::gltf_model::ModelData;
    use kumite_sdk::{self as sdk, Call};
    use std::{collections::BTreeSet, fs::File, io::BufReader};

    #[test]
    fn a_style_for_every_round_and_side() {
        assert_eq!(style(16, Some(5), 1, 0), 16);
        assert_eq!(style(MOKUJIN, None, 1, 0), MOKUJIN);
        let mut count = [0; 33];
        for luck in 0..2900 {
            count[style(MOKUJIN, Some(luck), 1, 0)] += 1;
        }
        for (who, &n) in count.iter().enumerate() {
            let copied = !matches!(who, 9 | 13 | MOKUJIN | 32);
            assert_eq!(n > 0, copied, "{who}");
            assert!(!copied || (60..150).contains(&n), "{who}: {n}");
        }
        let rounds: BTreeSet<_> = (1..=9).map(|r| style(MOKUJIN, Some(3), r, 0)).collect();
        assert!(rounds.len() > 4);
        let sides = (0..100).filter(|&n| style(MOKUJIN, Some(n), 1, 0) == style(MOKUJIN, Some(n), 1, 1)).count();
        assert!(sides < 15);
    }

    #[test]
    fn mokujin_fights_like_somebody_else() -> Result<()> {
        let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
        let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
        sdk::set_handler(move |call| match call {
            Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
            Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
            _ => Some(vec![]),
        });
        let data = Catalog::load()?;
        let file = |id: usize| &data.fighters[data.roster[id].first].file;
        let wood = ModelData::from_glb(&view::read(file(MOKUJIN))?).map_err(anyhow::Error::msg)?;
        // Kuma is the smallest, Jack-5 the biggest.
        for (id, size) in [(12, 1. / 0.85), (19, 1. / 1.2)] {
            let whole = ModelData::from_glb(&view::read(file(id))?).map_err(anyhow::Error::msg)?;
            let mut moves = Moves::load(file(id), size)?;
            let mut names: Vec<_> = whole.clips.keys().filter(|n| n.starts_with("a_")).collect();
            names.sort();
            assert!(names.len() > 200);
            for name in names {
                let (a, b) = (&whole.clips[name], moves.clip(name, &wood.joints)?);
                assert_eq!(a.duration, b.duration, "{name}");
                let own = |n: usize| whole.joints[..BODY].iter().position(|&j| j == n).map(|j| wood.joints[j]);
                let wanted: Vec<_> = a.channels.iter().filter_map(|c| Some((own(c.node)?, c))).collect();
                assert_eq!(wanted.len(), b.channels.len(), "{name}");
                for ((node, a), b) in wanted.into_iter().zip(&b.channels) {
                    assert_eq!((node, &a.times), (b.node, &b.times), "{name}");
                    assert!(match (&a.track, &b.track) {
                        (Track::T(a), Track::T(b)) => a.iter().zip(b).all(|(a, b)| (*a * size).distance(*b) < 0.01),
                        (Track::R(a), Track::R(b)) => a.iter().zip(b).all(|(a, b)| (*a - *b).length() < 1e-5),
                        (Track::S(a), Track::S(b)) => a == b,
                        _ => false,
                    });
                }
            }
        }
        // Each round of a match brings the moves of the style, to both sides.
        let mut f = Fight::new(Mode::Versus, [MOKUJIN, 5], data.combat.clone(), 0);
        f.draw(7);
        let mut seen = BTreeSet::new();
        for round in 1..=6 {
            let p = f.players;
            assert_eq!(p.map(|p: Player| (p.fighter, p.by)), [(MOKUJIN, 5), (5, p[0].style)]);
            assert_eq!(p[0].style, style(MOKUJIN, Some(7), round, 0));
            assert_eq!(p[1].style, 5);
            assert!(std::ptr::eq(f.book(0), &data.combat.fighters[p[0].style]));
            seen.insert(p[0].style);
            f.next_round();
        }
        assert!(seen.len() > 2);
        let mut m = melee::Melee::new(melee::Rule::All, [MOKUJIN; 4], [true; 4], data.combat.clone(), 0);
        m.draw(7);
        for i in 0..4 {
            assert_eq!(m.seats[i].player.style, style(MOKUJIN, Some(7), 1, i));
            assert_eq!(m.seats[i].player.by, m.seats[i ^ 1].player.style);
        }
        Ok(())
    }
}
