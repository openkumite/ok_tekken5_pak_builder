//! The effects of blows: fire, lightning, petals and sparks. Every model
//! file holds those of its fighter: 16 records in section 14, which of them
//! make up an effect in section 15 and their pictures in section 16. The
//! disc's files 15 and 17 are the same for the effects all share.
use crate::book::{Book, Flash, Flashes, Halo, LASER, Layer, Missile, RAY, STAR, Shard, Show, Strike};
use crate::plates::Picture;
use anyhow::{Context, Result, ensure};
use ok_pak_common::builder::Vfs;
use ok_tekken5_converter::{
    archive::{Disc, sections, u32_at},
    character::FIGHTERS,
    nud, tim2,
};
use serde::Deserialize;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap, btree_map::Entry};

const RECORD: usize = 128;
const LAYERS: usize = 16;
/// More particles than any effect on the disc has.
const MOST: usize = 64;

/// Of the shared effects: a hit, a strong hit, a guard, a parry and the dust.
const SHARED: [u8; 9] = [2, 4, 5, 6, 7, 8, 9, 60, 61];

fn at(d: &[u8], o: usize) -> Result<usize> {
    Ok(u32_at(d, o)? as usize)
}
fn u16_at(d: &[u8], o: usize) -> Result<u16> {
    let b = d.get(o..).and_then(|d| d.first_chunk()).context("truncated effect data")?;
    Ok(u16::from_le_bytes(*b))
}
fn short(d: &[u8], o: usize) -> Result<i16> {
    Ok(u16_at(d, o)? as i16)
}

// Pictures shine with up to twice their light: 0x80 of alpha is one, 0xff is
// nearly two. The reader cuts that off at one, so it gets half of it.
fn halved(data: &[u8]) -> Result<Vec<u8>> {
    let mut out = data.to_vec();
    for (p, _) in tim2::scan(data) {
        let (colors, image, head) = (at(data, p + 4)?, at(data, p + 8)?, usize::from(u16_at(data, p + 12)?));
        let kinds = data.get(p + 18..p + 20).context("truncated picture")?;
        let start = p + head;
        let range = match kinds {
            [_, 3] => start..start + image,
            [3, 4 | 5] => start + image..start + image + colors,
            _ => continue,
        };
        for c in out.get_mut(range).context("truncated picture")?.as_chunks_mut::<4>().0 {
            c[3] = c[3].div_ceil(2);
        }
    }
    Ok(out)
}

/// The pictures of a bank and what plays them.
struct Bank<'a> {
    data: &'a [u8],
    pictures: Vec<tim2::Picture>,
    // The numbers of the pictures, and where the path is.
    films: Vec<(Vec<usize>, Option<usize>)>,
}
impl<'a> Bank<'a> {
    // u32 films, a size, start of the paths, start of the pictures. A film
    // is u32 frames, i32 path from the start of those or -1, then 8 bytes for
    // each frame, the first of which is the picture.
    fn read(data: &'a [u8]) -> Result<Self> {
        let (count, paths, start) = (at(data, 0)?, at(data, 8)?, at(data, 12)?);
        ensure!(count <= 256, "bad effect bank");
        let pictures: Vec<_> =
            tim2::scan(&halved(data.get(start..).context("no effect pictures")?)?).into_iter().map(|p| p.1).collect();
        ensure!(!pictures.is_empty(), "no effect pictures");
        let mut pos = 16;
        let mut films = Vec::with_capacity(count);
        for _ in 0..count {
            let frames = at(data, pos)?;
            let path = u32_at(data, pos + 4)? as i32;
            pos += 8;
            let rows = data.get(pos..).and_then(|d| d.get(..8 * frames)).context("truncated film")?;
            films.push((
                rows.as_chunks::<8>().0.iter().map(|r| usize::from(r[0])).collect(),
                usize::try_from(path).ok().map(|p| paths + p),
            ));
            pos += 8 * frames;
        }
        Ok(Self { data, pictures, films })
    }

    // A motion bank of version 2, whose frames are plain numbers. Three
    // tracks for each particle: place, size and what is gone of its alpha.
    fn path(&self, from: usize) -> Result<Vec<Vec<[i16; 6]>>> {
        let d = self.data.get(from..).context("no effect path")?;
        let tracks = usize::from(u16_at(d, 4)?);
        ensure!(u16_at(d, 0)? == 2 && tracks > 0 && tracks.is_multiple_of(3), "unknown effect path");
        let motion = at(d, 8)? & !1;
        (0..usize::from(u16_at(d, motion)?))
            .map(|t| {
                (0..tracks / 3)
                    .map(|k| {
                        let o = motion + 2 + 6 * tracks * t + 18 * k;
                        Ok([short(d, o)?, short(d, o + 2)?, short(d, o + 4)?, short(d, o + 8)?, short(d, o + 12)?, 0])
                    })
                    .collect()
            })
            .collect()
    }

    /// The pictures of a film on one sheet, and how many in a row and a column.
    /// Added light keeps half of its alpha, which the game doubles.
    fn sheet(&self, film: &[usize], blend: u8) -> Result<(Picture, [u8; 2])> {
        let tiles: Vec<_> =
            film.iter().map(|&n| self.pictures.get(n).context("missing effect picture")).collect::<Result<_>>()?;
        let (w, h) = tiles.iter().fold((0, 0), |a, p| (p.width.max(a.0), p.height.max(a.1)));
        let columns = tiles.len().min(8);
        let rows = tiles.len().div_ceil(8);
        let mut out = Picture { w: w * columns, h: h * rows, px: vec![[0; 4]; w * h * columns * rows] };
        for (n, tile) in tiles.iter().enumerate() {
            let (x0, y0) = (n % 8 * w, n / 8 * h);
            for y in 0..h {
                for x in 0..w {
                    let from = 4 * (y * tile.height / h * tile.width + x * tile.width / w);
                    let mut c = [0, 1, 2, 3].map(|i| tile.rgba[from + i]);
                    if blend != 1 {
                        c[3] = c[3].saturating_mul(2);
                    }
                    if blend == 2 {
                        // Its light is taken away from what is behind it.
                        let light = c[..3].iter().copied().max().unwrap_or(0);
                        c = [0, 0, 0, (u16::from(light) * u16::from(c[3]) / 255) as u8];
                    }
                    out.px[(y0 + y) * out.w + x0 + x] = c;
                }
            }
        }
        Ok((out, [columns as u8, rows as u8]))
    }

    /// `film` is the number of the pictures. None: the record shows nothing.
    fn layer(&self, r: &[u8], film: usize, file: String, files: &dyn Vfs) -> Result<Option<Layer>> {
        ensure!(r.len() == RECORD, "truncated effect");
        let Some((pictures, path)) = self.films.get(film).filter(|f| !f.0.is_empty()) else { return Ok(None) };
        let flags = r[11];
        let mut path = match path {
            Some(p) if flags & 1 != 0 => self.path(*p)?,
            _ => vec![],
        };
        let (count, life) = match path.first() {
            Some(first) => (first.len() as i16, path.len() as i16),
            None => (short(r, 0x1c)?, short(r, 0x1e)?),
        };
        let (Ok(count), Ok(life)) = (u16::try_from(count), u16::try_from(life)) else { return Ok(None) };
        if count == 0 || life == 0 {
            return Ok(None);
        }
        ensure!(usize::from(count) <= MOST, "an effect of {count} particles");
        let kind = u8::try_from(u32_at(r, 0)?)?;
        // Once through the pictures, or all of them over the whole life.
        for (t, step) in path.iter_mut().enumerate() {
            let n = if matches!(kind, 0 | 12) { t } else { t * pictures.len() / usize::from(life) };
            step.iter_mut().for_each(|p| p[5] = n.min(pictures.len() - 1) as i16);
        }
        let blend = r[10];
        let (sheet, grid) = self.sheet(pictures, blend)?;
        files.write(&file, &sheet.write()?)?;
        // Without the block of the physics nothing changes but by the kind.
        let moves = flags & 2 != 0;
        let byte = |o: usize| if moves { r[o] } else { 0 };
        let word = |o: usize| if moves { short(r, o) } else { Ok(0) };
        let (alpha, size) = (u16_at(r, 0x12)?, u16_at(r, 0x16)?);
        let lens = u16_at(r, 0x14)?;
        ensure!(lens > 0, "an effect without a lens");
        Ok(Some(Layer {
            kind,
            file,
            grid,
            frames: pictures.len() as u16,
            added: blend == 1,
            color: if blend == 2 { [128; 3] } else { [r[4], r[5], r[6]] },
            spread: [short(r, 12)?, short(r, 14)?, short(r, 16)?],
            alpha: if moves { [alpha, u16_at(r, 0x24)?] } else { [alpha; 2] },
            size: if moves { [size, u16_at(r, 0x26)?] } else { [size; 2] },
            lens,
            depth: short(r, 0x18)?,
            count,
            life,
            faces: flags & 0x10 != 0,
            round: flags & 4 != 0,
            room: [byte(0x20), byte(0x21), byte(0x22)],
            weight: byte(0x23) as i8,
            speed: word(0x28)?,
            scatter: byte(0x2a),
            aim: [byte(0x2b) as i8, byte(0x2c) as i8],
            fan: byte(0x2d),
            longer: byte(0x2e),
            uneven: byte(0x30),
            turn: [word(0x38)?, word(0x3a)?, word(0x3c)?, word(0x3e)?],
            path,
        }))
    }
}

/// The numbers of the own effects in what the fighters of a book do.
fn used(book: &Book, scenes: &[Flash]) -> BTreeSet<u8> {
    let blows = book.strikes.values().flat_map(|s: &Strike| &s.flashes);
    let holds = book.throws.iter().flat_map(|t| t.flashes.iter().flatten());
    let mut out: BTreeSet<_> = blows
        .chain(holds)
        .chain(scenes)
        .filter_map(|f| match f.show {
            Show::Own(n) => Some(n),
            _ => None,
        })
        .collect();
    out.insert(0);
    out
}

fn own(chr: &[u8], n: usize, wanted: &BTreeSet<u8>, laser: bool, files: &dyn Vfs) -> Result<BTreeMap<u8, Vec<Layer>>> {
    let parts = sections(chr)?;
    let part = |k: usize| parts.get(k).copied().with_context(|| format!("no section {k}"));
    let (records, effects, bank) = (part(14)?, part(15)?, Bank::read(part(16)?)?);
    let mut layers: BTreeMap<usize, Option<Layer>> = BTreeMap::new();
    let mut out = BTreeMap::new();
    for &effect in wanted.iter().filter(|&&e| usize::from(e) < LAYERS) {
        // Bit k: the record k with the film k.
        let mask = u32_at(effects, 16 * usize::from(effect))?;
        let mut list = vec![];
        for k in (0..LAYERS).filter(|k| mask >> k & 1 != 0) {
            let layer = match layers.entry(k) {
                Entry::Occupied(e) => e.into_mut(),
                Entry::Vacant(e) => {
                    let r = records.get(RECORD * k..RECORD * (k + 1)).context("missing effect record")?;
                    e.insert(bank.layer(r, k, format!("t5/flashes/{n:02}_{k}.png"), files)?)
                }
            };
            list.extend(layer.clone());
        }
        if !list.is_empty() {
            out.insert(effect, list);
        }
    }
    // No effect has the pieces of a laser: its event plays their records.
    for (effect, k) in [(STAR, 1), (RAY, 2)].into_iter().filter(|_| laser) {
        let r = records.get(RECORD * k..RECORD * (k + 1)).context("missing record of the laser")?;
        let layer = bank.layer(r, k, format!("t5/flashes/{n:02}_{k}.png"), files)?;
        out.insert(effect, vec![layer.context("a laser without pictures")?]);
    }
    Ok(out)
}

// The effects of the entrances and victories of a fighter.
fn scenes(scene: &Value) -> Result<Vec<Flash>> {
    let mut out = vec![];
    for clip in ["intro", "victory"].iter().filter_map(|k| scene[k].as_array()).flatten() {
        for list in [&clip["flashes"], &clip["partner"]["flashes"]] {
            if !list.is_null() {
                out.extend(Vec::<Flash>::deserialize(list)?);
            }
        }
    }
    Ok(out)
}

// The flights of a model: u32 0x1c, nodes and frames from the start of the
// motion. Each node has twelve floats on every tick, the last two unused.
fn flight(d: &[u8], nodes: usize) -> Result<Vec<Vec<[i16; 10]>>> {
    ensure!(u16_at(d, 0)? == 2 && usize::from(u16_at(d, 6)?) == nodes && nodes > 0, "unknown flight");
    let rows = d.get(at(d, 8)? + 12..).context("truncated flight")?.as_chunks::<48>().0;
    ensure!(!rows.is_empty() && rows.len().is_multiple_of(nodes), "uneven flight");
    let node = |r: &[u8; 48]| -> [i16; 10] {
        let value = |k: usize| f32::from_le_bytes([r[4 * k], r[4 * k + 1], r[4 * k + 2], r[4 * k + 3]]);
        std::array::from_fn(|k| value(k) as i16)
    };
    Ok(rows.chunks(nodes).map(|tick| tick.iter().map(node).collect()).collect())
}

/// What flies off with the effects of a fighter. The rows that name them are
/// in section 15 of the model, the tables in the files 6 and 7 of the costume:
/// eight rows of four times (number, thing or -1, way, delay), and the
/// pictures, models, materials, pairs of flight and model, and flights.
fn things(disc: &Disc, id: u32, who: usize, effects: &[u8], wanted: &BTreeSet<u8>, files: &dyn Vfs) -> Result<Things> {
    let mut out = Things::new();
    let (Some(bank), Some(table)) = (disc.read(id + 6)?, disc.read(id + 7)?) else { return Ok(out) };
    let parts = sections(&bank)?;
    let part = |k: usize| parts.get(k).copied().with_context(|| format!("no part {k} of the things"));
    let (pictures, models, pairs, flights) = (sections(part(0)?)?, sections(part(1)?)?, part(3)?, sections(part(4)?)?);
    for &effect in wanted.iter().filter(|&&e| usize::from(e) < LAYERS) {
        let row = u32_at(effects, 16 * usize::from(effect) + 4)? as i32;
        let Ok(row) = usize::try_from(row) else { continue };
        let mut list = vec![];
        for k in 0..4 {
            let entry = 64 * row + 16 * k;
            let Ok(thing) = usize::try_from(u32_at(&table, entry + 4)? as i32) else { continue };
            let (way, after) = (u32_at(&table, entry + 8)?, u32_at(&table, entry + 12)?);
            ensure!(matches!(way, 1 | 2), "a thing flies in an unknown way");
            let (path, model) = (at(pairs, 16 + 64 * thing + 8)?, at(pairs, 16 + 64 * thing + 12)?);
            let mesh = nud::parse(models.get(model).context("no such model")?)?;
            let nodes = mesh.iter().map(|p| p.object + 1).max().context("an empty model")?;
            let file = format!("t5/flashes/{who:02}_thing_{model}.png");
            // Its blend is that of the graphics chip: 0x48 adds.
            let added = mesh.iter().any(|p| p.alpha & 0xff == 0x48);
            let mut shards = vec![Shard::default(); nodes];
            for p in &mesh {
                for strip in &p.strips {
                    for t in strip.windows(3).filter(|t| !t[2].no_draw) {
                        shards[p.object].corners.extend(t.iter().map(|v| (v.pos, v.uv, v.color)));
                    }
                }
            }
            let data = pictures.get(model).context("no picture of the model")?;
            let data = if added { halved(data)? } else { data.to_vec() };
            let (_, picture) = tim2::scan(&data).into_iter().next().context("no picture of the model")?;
            files.write(&file, &tim2::png(&picture)?)?;
            let path = flight(flights.get(path).context("no such flight")?, nodes)?;
            list.push(Missile { after: u8::try_from(after)?, back: way == 2, file, added, parts: shards, path });
        }
        if !list.is_empty() {
            out.insert((u8::try_from(who)?, effect), list);
        }
    }
    Ok(out)
}
type Things = BTreeMap<(u8, u8), Vec<Missile>>;

pub fn add(disc: &Disc, books: &[Book], acts: &[Value], files: &dyn Vfs) -> Result<Flashes> {
    let file = |id: u32| disc.read(id)?.with_context(|| format!("missing file {id}"));
    let (records, pictures) = (file(15)?, file(17)?);
    let bank = Bank::read(&pictures)?;
    let mut out = Flashes::default();
    for n in SHARED {
        let r = records.get(RECORD * usize::from(n)..).and_then(|r| r.get(..RECORD)).context("missing effect")?;
        let film = usize::try_from(short(r, 8)?)?;
        let layer = bank.layer(r, film, format!("t5/flashes/shared_{n:02}.png"), files)?;
        out.shared.insert(n, layer.with_context(|| format!("empty effect {n}"))?);
    }
    for (n, ((name, costumes), book)) in FIGHTERS.iter().zip(books).enumerate() {
        let id = 230 + 11 * costumes.start;
        let chr = file(id + 10)?;
        let wanted = used(book, &acts.get(n).map_or(Ok(vec![]), scenes)?);
        let laser = book.strikes.values().any(|s| s.flight == LASER);
        let set = own(&chr, n, &wanted, laser, files).with_context(|| format!("reading the effects of {name}"))?;
        let effects = sections(&chr)?;
        let effects = effects.get(15).context("no effects")?;
        let more =
            things(disc, id, n, effects, &wanted, files).with_context(|| format!("reading what {name} throws"))?;
        out.things.extend(more);
        ensure!(set.contains_key(&0), "{name} has no effect");
        out.own.push(set);
    }
    Ok(out)
}

/// The table of effects of the Tekken Tag and Tekken 3 converters.
#[derive(Deserialize)]
pub struct Table {
    characters: HashMap<String, Own>,
}
#[derive(Deserialize)]
struct Own {
    // Tekken 3: one picture for each tick.
    #[serde(default)]
    cells: Vec<usize>,
    #[serde(default)]
    life: usize,
    // Tekken Tag: a sheet and the paths of the particles.
    sheet: Option<Sheet>,
    burst: Option<Burst>,
    #[serde(default)]
    special: Vec<Vec<usize>>,
    #[serde(default)]
    aura: Vec<Aura>,
}
#[derive(Deserialize)]
struct Sheet {
    file: String,
    cell: usize,
}
#[derive(Deserialize)]
struct Burst {
    level: f32,
    blend: String,
    // Metres, the side of the sprite, how much has faded and the picture.
    paths: Vec<Vec<[f32; 6]>>,
}
#[derive(Deserialize)]
struct Aura {
    slot: usize,
    points: Vec<(usize, f32)>,
    size: f32,
    level: f32,
    nearer: f32,
    every: u8,
    random: bool,
}
/// The nodes of the wolf that its lights are on.
pub const WOLF: [usize; 3] = [98, 112, 113];
// With these a size of one percent is a millimetre from the middle.
const LENS: u16 = 320;
const SIZE: u16 = 100;
// A square of the older game, from the middle, in millimetres.
const SQUARE: i16 = 377;

impl Table {
    pub fn read(from: &dyn Vfs) -> Result<Self> {
        serde_json::from_slice(&from.read("pictures/effects/effects.json")?).context("reading the effects")
    }
    fn own(&self, model: u16) -> Result<&Own> {
        self.characters.get(&model.to_string()).with_context(|| format!("model {model} has no effect"))
    }
    /// The effect of a fighter of either disc. Its sheet goes to FILE.
    pub fn layer(&self, model: u16, from: &dyn Vfs, to: &dyn Vfs, file: String) -> Result<Layer> {
        let own = self.own(model)?;
        if let (Some(sheet), Some(burst)) = (&own.sheet, &own.burst) {
            let life = burst.paths.iter().map(Vec::len).max().unwrap_or(0);
            let path: Vec<Vec<_>> = (0..life)
                .map(|t| {
                    let at = |p: &Vec<[f32; 6]>| {
                        let Some(&[x, y, z, side, faded, n]) = p.get(t) else { return [0; 6] };
                        let half = side * 500.;
                        [x * 1000., y * 1000., z * 1000., half, (1. - faded) * 1000., n].map(|v| v.round() as i16)
                    };
                    burst.paths.iter().map(at).collect()
                })
                .collect();
            let last = path.iter().flatten().map(|p| p[5]).max().context("an effect without particles")?;
            let added = burst.blend == "add";
            let cells = usize::try_from(last)? + 1;
            let image = Picture::read(&from.read(&format!("pictures/effects/{}", sheet.file))?)?;
            let look = Look { image: &image, cell: sheet.cell, to: sheet.cell, added };
            return look.layer(0..cells, burst.level, 300, path, file, to);
        }
        ensure!(!own.cells.is_empty() && own.life > 0, "model {model} has an empty effect");
        let path = (0..own.life)
            .map(|t| {
                // It fades over the last ten ticks.
                let left = 1000 - 75 * (t as i16 + 11 - own.life as i16).max(0);
                vec![[0, 0, 0, SQUARE, left, t.min(own.cells.len() - 1) as i16]]
            })
            .collect();
        let image = Picture::read(&from.read("pictures/effects/atlas.png")?)?;
        let look = Look { image: &image, cell: 32, to: 64, added: true };
        look.layer(own.cells.iter().copied(), 1., 900, path, file, to)
    }
    /// The lights around the wolf of a fighter. FILE names their sheets.
    pub fn aura(&self, model: u16, from: &dyn Vfs, to: &dyn Vfs, file: impl Fn(usize) -> String) -> Result<Vec<Halo>> {
        let own = self.own(model)?;
        let sheet = own.sheet.as_ref().context("no pictures of the aura")?;
        let image = Picture::read(&from.read(&format!("pictures/effects/{}", sheet.file))?)?;
        let look = Look { image: &image, cell: sheet.cell, to: sheet.cell, added: true };
        let halo = |a: &Aura| {
            let cells = own.special.get(a.slot).context("no pictures of the aura")?;
            // 0.32 metres nearer for 900.
            let depth = (a.nearer / 0.32 * 900.) as i16;
            let mut layer = look.layer(cells.iter().copied(), a.level, depth, vec![], file(a.slot + 1), to)?;
            layer.size = [(a.size * 500.).round() as u16; 2];
            let point = |&(node, along): &(usize, f32)| {
                let n = WOLF.iter().position(|&n| n == node).context("unknown point of the aura")?;
                Ok((n as u8, (along * 1000.).round() as i16))
            };
            let points = a.points.iter().map(point).collect::<Result<_>>()?;
            Ok(Halo { layer, points, every: a.every, random: a.random })
        };
        own.aura.iter().map(halo).collect()
    }
}

// Where the pictures of an effect are, and how they are drawn.
struct Look<'a> {
    image: &'a Picture,
    cell: usize,
    to: usize,
    added: bool,
}
impl Look<'_> {
    fn layer(
        &self,
        cells: impl ExactSizeIterator<Item = usize>,
        level: f32,
        depth: i16,
        path: Vec<Vec<[i16; 6]>>,
        file: String,
        to: &dyn Vfs,
    ) -> Result<Layer> {
        let frames = cells.len();
        ensure!(frames > 0, "an effect without pictures");
        to.write(&file, &self.image.cells(self.cell, cells, self.to)?.write()?)?;
        Ok(Layer {
            file,
            grid: [8, frames.div_ceil(8) as u8],
            frames: frames as u16,
            added: self.added,
            color: [128; 3],
            spread: [100; 3],
            // Half of the light, as in the sheets of this game.
            alpha: [(level * if self.added { 64. } else { 128. }).round() as u16; 2],
            size: [SIZE; 2],
            lens: LENS,
            depth,
            count: path.first().map_or(0, Vec::len) as u16,
            life: path.len() as u16,
            path,
            ..Layer::default()
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// OK_T5_DISC is the disc image. OK_OUT, a folder, keeps the sheets.
    #[test]
    fn every_fighter_of_the_disc_has_an_effect() -> Result<()> {
        let Some(path) = std::env::var_os("OK_T5_DISC") else { return Ok(()) };
        let image = ok_converter_common::disc::Disc::open_path(std::path::Path::new(&path))?;
        let disc = Disc::open(image.data()?)?;
        let out = std::env::var_os("OK_OUT").map_or_else(std::env::temp_dir, Into::into);
        let files = ok_converter_common::io::StdFs(out);
        let books: Vec<_> = FIGHTERS
            .iter()
            .map(|_| {
                let flashes =
                    [3, 7].map(|n| crate::book::Flash { at: 1, joint: 10, turn: 0, show: Show::Own(n) }).to_vec();
                Book { strikes: [(1, Strike { flashes, ..Default::default() })].into(), ..Default::default() }
            })
            .collect();
        let all = add(&disc, &books, &[], &files)?;
        assert_eq!((all.own.len(), all.shared.len()), (FIGHTERS.len(), SHARED.len()));
        for layer in all.own.iter().flat_map(|o| o.values().flatten()).chain(all.shared.values()) {
            let sheet = Picture::read(&files.read(&layer.file)?)?;
            let [columns, rows] = layer.grid.map(usize::from);
            assert!(columns * rows >= usize::from(layer.frames));
            assert!(sheet.w.is_multiple_of(columns) && sheet.h.is_multiple_of(rows));
            assert!(sheet.px.iter().any(|p| p[3] > 0), "{} is empty", layer.file);
            assert!(layer.path.iter().all(|step| step.len() == usize::from(layer.count)));
        }
        // The fire of Paul is one picture film on a path. The lightning of
        // Jin comes twice, and his father's has another colour.
        let counts = [0, 10, 16].map(|n: usize| all.own[n][&0].len());
        assert_eq!(counts, [1, 2, 1]);
        assert_eq!((all.own[0][&0][0].life, all.own[16][&0][0].color), (30, [0x70, 0x60, 0xff]));
        // Heihachi's hands show a longer lightning.
        assert_eq!(all.own[15][&3][0].life, 28);
        Ok(())
    }
}
