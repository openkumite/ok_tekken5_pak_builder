//! Story Battle assets and route tables on the USA disc.
use crate::script::{Asset, Card, Route, Stage};
use anyhow::{Context, Result, ensure};
use ok_converter_common::psx::{Pcm, flac};
use ok_pak_common::builder::Vfs;
use ok_tekken5_converter::{
    archive::{Disc, sections, u32_at},
    character::{COSTUMES, FIGHTERS},
    sound, tim2,
};

fn asset(disc: &Disc, id: u32) -> Result<Vec<u8>> {
    disc.read(id)?.with_context(|| format!("missing story asset {id}"))
}

fn word(b: &[u8], at: usize) -> Result<usize> {
    Ok(u16::from_le_bytes(b.get(at..at + 2).context("short story resource")?.try_into()?) as usize)
}

// TK5RESU1 indexes strings in four-byte words. The timed records refer
// back to these strings, with a separate command for each page break.
fn captions(d: &[u8], mut line: impl FnMut(u32, u32, usize, &str) -> Result<()>) -> Result<()> {
    ensure!(d.starts_with(b"TK5RESU1"), "unknown story resource");
    let offset = word(d, 12)? * 4;
    let count = word(d, 14)?;
    for i in 0..u32_at(d, offset)? as usize {
        let p = offset + 4 + i * 8;
        let key = word(d, p + 4)?;
        ensure!(key < count, "invalid story caption");
        let at = word(d, 16 + key * 2)? * 4;
        ensure!(u32_at(d, at)? as usize == key, "bad story caption index");
        let bytes = d[at + 4..].split(|&c| c == 0).next().unwrap_or_default();
        line(word(d, p)? as u32, word(d, p + 2)? as u32, word(d, p + 6)?, std::str::from_utf8(bytes)?)?;
    }
    Ok(())
}

fn prologue(disc: &Disc, files: &dyn Vfs, id: u32) -> Result<Vec<Card>> {
    let pictures = tim2::scan(&asset(disc, 83 + id)?);
    let speech = asset(disc, 115 + id)?;
    let parts = sections(&speech)?;
    ensure!(parts.len() == 3 && pictures.len() >= 3, "incomplete prologue {id}");
    let mut result = Vec::new();
    let mut lines = vec![];
    let mut base = 0;
    captions(&asset(disc, 147 + id)?, |start, end, command, text| {
        ensure!(end >= start && start >= base, "invalid prologue times");
        if command == 0x3c02 {
            let page = result.len();
            let frame = &pictures.get(page).context("missing story picture")?.1;
            ensure!((frame.width, frame.height) == (640, 448), "invalid story picture");
            let prefix = format!("t5/story/{id:02}_{page}");
            let picture = Asset { file: format!("{prefix}.png") };
            files.write(&picture.file, &tim2::png(frame)?)?;
            let narration = Asset { file: format!("{prefix}.flac") };
            let mono = sound::mono(parts.get(page).context("missing narration")?).pop().context("empty narration")?;
            let samples = mono.into_iter().map(|s| (s * 32768.) as i16).collect();
            files.write(&narration.file, &flac(&Pcm { rate: 22050, channels: 1, samples })?)?;
            result.push(Card { picture, narration, ticks: end - base, lines: std::mem::take(&mut lines) });
            base = end;
        } else {
            let mut chars = text.strip_prefix("\u{fff0}F\u{fff1}").context("missing caption coordinates")?.chars();
            let y = chars.next().context("missing caption height")? as u32;
            let text = chars.as_str().trim();
            if !text.is_empty() {
                lines.push((start - base, y, text.to_owned()));
            }
        }
        Ok(())
    })?;
    ensure!(result.len() == 3 && lines.is_empty(), "incomplete story pages");
    Ok(result)
}

// The USA subtitle dispatcher indexes a table of 134 case addresses.
// Each populated case selects a TK5RESU1 file and initializes its timer.
// The shared tail adds three ticks before the first animation sample.
fn dialogue(disc: &Disc, scene: u8) -> Result<Vec<(u32, u32, String)>> {
    ensure!(scene < 134, "invalid story scene");
    let case = u32_at(disc.at(0x47efa0 + usize::from(scene) * 4, 4)?, 0)? as usize;
    if case == 0x2da6c0 {
        return Ok(vec![]);
    }
    ensure!((0x2d9ea0..0x2da6c0).contains(&case) && case.is_multiple_of(16), "bad story dispatch address");
    let words = disc.at(case, 16)?;
    let (timer, load) = match u32_at(words, 0)? {
        0xaf80bbd8 => (0, u32_at(words, 8)?),
        op if op >> 16 == 0x2402 && u32_at(words, 12)? == 0xaf82bbd8 => (op & 0xffff, u32_at(words, 4)?),
        _ => anyhow::bail!("unknown story timer for scene {scene}"),
    };
    let file = load & 0xffff;
    ensure!(load >> 16 == 0x2405 && (1374..1504).contains(&file), "invalid story caption resource");
    let lead = timer + 3;
    let mut result = vec![];
    captions(&asset(disc, file)?, |from, to, _, text| {
        let s = text.strip_prefix("\u{fff5}\u{1}").context("missing dialogue prefix")?;
        ensure!(from <= to, "invalid dialogue times");
        if to > lead {
            result.push((from.saturating_sub(lead), to - lead, s.trim().to_owned()));
        }
        Ok(())
    })?;
    Ok(result)
}

struct Tables<'a> {
    disc: &'a Disc,
    boot: &'a [u8],
}
impl Tables<'_> {
    // Each entry is a count followed by a pointer. Short arrays are
    // in SLUS_210.59, larger ones in the program packed in TK5DATA3.
    fn entries<const N: usize>(&self, b: &[u8], at: usize) -> Result<&[[u8; N]]> {
        let count = u32_at(b, at)? as usize;
        let addr = u32_at(b, at + 4)? as usize;
        ensure!(count <= 32, "oversized story table");
        if count == 0 {
            return Ok(&[]);
        }
        let size = count * N;
        let raw = if (0x152000..0x153000).contains(&addr) {
            let p = addr - 0xff000;
            self.boot.get(p..p + size).context("story table outside executable")?
        } else {
            self.disc.at(addr, size)?
        };
        Ok(raw.as_chunks::<N>().0)
    }
}

pub fn routes(disc: &Disc, boot: &[u8], files: &dyn Vfs) -> Result<Vec<Route>> {
    let tables = Tables { disc, boot };
    // Match the internal character/costume pair to a roster entry.
    // Eddy has his own ID, while Panda is Kuma's second outfit.
    let mut outfits = std::collections::BTreeMap::new();
    for model in 0..COSTUMES - 1 {
        let row = disc.at(0x465b68 + model as usize * 36, 36)?;
        let id = u32_at(row, 20)? as usize;
        let range = &FIGHTERS.get(id).context("bad story fighter")?.1;
        ensure!(range.contains(&model), "invalid story outfit");
        outfits.insert((word(row, 0)?, word(row, 2)?), [id, (model - range.start) as usize]);
    }
    let mut routes = vec![];
    let mut written = std::collections::BTreeSet::new();
    for hero in 0..FIGHTERS.len() {
        let row = disc.at(0x3ab708 + hero * 64, 64)?;
        let mut route = Route::default();
        if hero < 32 {
            route.cards = prologue(disc, files, hero as u32)?;
        }
        let stage = |i: u8| -> Result<usize> {
            ensure!((i as usize) < crate::script::BOUTS, "invalid story stage");
            Ok(i as usize)
        };
        for &[bout, id, number] in tables.entries::<3>(row, 40)? {
            let key = (id as usize, usize::from(number.saturating_sub(1)));
            route.stages[stage(bout)?].opponent = Some(*outfits.get(&key).context("unknown rival costume")?);
        }
        for &[bout, arena, _] in tables.entries::<3>(row, 48)? {
            ensure!(arena < 17, "invalid story arena");
            route.stages[stage(bout)?].arena = Some(arena as usize);
        }
        for &[id] in tables.entries::<1>(row, 56)? {
            route.exclude.push(outfits.get(&(id as usize, 0)).context("unknown excluded opponent")?[0]);
        }
        let cues = tables.entries::<28>(row, 24)?;
        let mut takes = if hero < 32 {
            let (banks, takes) = crate::combat::story_takes(disc, hero, files)?;
            route.banks = Some(banks);
            takes
        } else {
            vec![]
        };
        for cues in cues {
            let Stage { scenes, performances, .. } =
                route.stages.get_mut(u32_at(cues, 0)? as usize).context("bad scene stage")?;
            for (k, variants) in scenes.iter_mut().enumerate() {
                for &[id, bank, _] in tables.entries::<3>(cues, 4 + k * 8)? {
                    if id == 255 {
                        continue;
                    }
                    // The last shot of Lei's ending shares its predecessor's
                    // speech bank in the route table but has no voice events.
                    let expected = (!matches!(id, 14 | 50 | 91)).then_some(bank);
                    let i = takes
                        .iter()
                        .position(|t| t.bank == expected)
                        .with_context(|| format!("missing performance for fighter {hero}, script {id}, bank {bank}"))?;
                    let mut take = takes.remove(i);
                    let lines = dialogue(disc, id)?;
                    if let Some(last) = lines.last() {
                        take.scene.ticks = take.scene.ticks.max(last.1);
                    }
                    if !take.voices.is_empty() {
                        let speech = asset(disc, 1210 + u32::from(bank))?;
                        let sounds = sections(&speech)?;
                        for (at, side, code) in take.voices {
                            ensure!(code >> 8 == u16::from(bank), "mixed story voices");
                            let voice = Asset { file: format!("t5/story/voice_{code:04x}.flac") };
                            let sample = sounds.get(usize::from(code & 255)).context("missing dialogue voice")?;
                            if written.insert(code) {
                                let pcm = sound::mono(sample).pop().context("empty dialogue voice")?;
                                let samples = pcm.into_iter().map(|s| (s * 32768.) as i16).collect();
                                files.write(&voice.file, &flac(&Pcm { rate: 22050, channels: 1, samples })?)?;
                            }
                            take.scene.ticks = take.scene.ticks.max(u32::from(at) + 1);
                            take.scene.speech.push((at, side, voice));
                        }
                    }
                    variants.push(lines);
                    performances[k].push(take.scene);
                }
            }
        }
        routes.push(route);
    }
    Ok(routes)
}
