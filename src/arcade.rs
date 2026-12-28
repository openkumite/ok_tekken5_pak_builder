//! Arcade opponent and rank text on the USA disc.
use anyhow::{Context, Result, ensure};
use ok_converter_common::{disc::Iso, io::DiscFile};
use ok_tekken5_converter::archive::{Disc, u32_at};
use serde_json::{Value, json};

fn text(bytes: &[u8]) -> Result<&str> {
    let end = bytes.iter().position(|c| !(32..127).contains(c)).context("Unterminated arcade label")?;
    ensure!((1..=20).contains(&end), "Bad arcade label length");
    Ok(std::str::from_utf8(&bytes[..end])?)
}

pub fn labels(disc: &Disc, image: &dyn DiscFile, files: &dyn ok_pak_common::builder::Vfs) -> Result<Value> {
    // The name pointers refer to two string pools. Short labels live in
    // the data segment of SLUS_210.59 (VA 0x130e00, file offset 0x31e00).
    let mut iso = Iso::open(image)?;
    let (sector, size) = iso.find("SLUS_210.59").context("Missing USA program")?;
    let boot = iso.read_file(sector, size.min(0x55000))?;
    let mut names = Vec::with_capacity(780);
    let mut colors = Vec::with_capacity(780);
    for entry in disc.at(0x477130, 30 * 26 * 12)?.as_chunks::<12>().0 {
        let addr = u32_at(entry, 0)? as usize;
        let bytes = match addr {
            0x153730..0x153b50 => boot.get(addr - 0xff000..addr - 0xff000 + 8).context("Short name outside program")?,
            _ => disc.at(addr, 24)?,
        };
        names.push(text(bytes)?);
        // Three 5-bit color choices for each of the two standard outfits.
        let word = u32_at(entry, 8)?;
        let choices: [u8; 6] = std::array::from_fn(|i| ((word >> (i * 5)) & 31) as u8);
        ensure!(choices.iter().all(|&c| c <= 8), "bad opponent colors");
        colors.push(choices);
    }

    // File 13 lists the titles from highest to lowest. The opponent
    // table and the local progression use Beginner first.
    let strings = disc.read(13)?.context("Missing rank table")?;
    let mut offset = 0xbb8;
    let mut ranks = Vec::with_capacity(26);
    for n in 0..26 {
        ensure!(u32_at(&strings, offset - 4)? == n, "Bad rank index");
        let label = text(strings.get(offset..).context("Truncated rank table")?)?;
        ranks.push(label);
        offset += (label.len() + 11).next_multiple_of(4) + 4;
    }
    ranks.reverse();
    Ok(
        json!({ "story":crate::story::routes(disc,&boot,files)?, "ranks": ranks, "names": names, "colors": colors,"subtitles":subtitles(&strings)? }),
    )
}

// Resource group 12 contains the English fighter subtitles. Each string
// ends with a color reset and one or more zero padding bytes.
fn subtitles(data: &[u8]) -> Result<Value> {
    let mut out = serde_json::Map::new();
    for p in (0x12cdc..data.len().saturating_sub(4)).step_by(4) {
        let key = u32_at(data, p)?;
        if key >> 16 != 12 {
            continue;
        }
        let line = data[p + 4..].split(|&v| v == 0).next().unwrap_or_default();
        let s = std::str::from_utf8(line)?.trim_start_matches('_').split('\u{fff2}').next().unwrap_or_default();
        out.insert((key & 0xffff).to_string(), json!(s));
    }
    Ok(Value::Object(out))
}

pub fn speech(disc: &Disc, files: &dyn ok_pak_common::builder::Vfs) -> Result<Value> {
    use ok_converter_common::psx::{Pcm, flac};
    use ok_tekken5_converter::{archive::sections, character::FIGHTERS, sound};
    let mut speech = vec![];
    for (id, (_, range)) in FIGHTERS.into_iter().enumerate() {
        let mut lines = vec![];
        if let Some(raw) = disc.read(238 + 11 * range.start)? {
            for part in sections(&raw)?.into_iter().filter(|v| !v.is_empty()) {
                let Some(mono) = sound::mono(part).into_iter().next() else { continue };
                let samples = mono.into_iter().map(|s| (s * 32768.) as i16).collect();
                let file = format!("t5/lines/{id:02}_{:02}.flac", lines.len());
                files.write(&file, &flac(&Pcm { rate: 22050, channels: 1, samples })?)?;
                lines.push(json!({"file":file}));
            }
        }
        speech.push(lines);
    }
    Ok(json!(speech))
}
