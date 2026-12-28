//! A few short cues for the menus and sparring, using the converter's
//! PS-ADPCM decoder without the desktop-only Ogg encoder. The bank layout
//! is documented in ok_tekken5_converter/src/media.rs.
use anyhow::{Context, Result, ensure};
use ok_converter_common::psx::{Pcm, flac};
use ok_pak_common::builder::Vfs;
use ok_tekken5_converter::{
    archive::{Disc, sections, u32_at},
    character::FIGHTERS,
    sound,
};
use serde_json::{Value, json};

fn sample(header: &[u8], body: &[u8], i: usize) -> Result<Vec<u8>> {
    ensure!(header.starts_with(b"PHDp") && u32_at(header, 12)? as usize == body.len(), "wrong sound bank");
    ensure!(i < (u32_at(header, 8)? & 0xffff) as usize, "missing sample {i}");
    let row = 0x10 + 0x50 * i;
    let pitch = u32_at(header, row + 0x18)? & 0xffff;
    let rate = if pitch == 0x759 { 22050 } else { pitch * 48000 / 4096 };
    let len = u32_at(header, row + 0x38)? as usize;
    let at = u32_at(header, row + 0x3c)? as usize;
    let adpcm = body.get(at..).and_then(|b| b.get(..len)).context("sample outside bank")?;
    let samples = sound::mono(adpcm).into_iter().flatten().map(|n| (n * 32768.) as i16).collect();
    flac(&Pcm { rate, channels: 1, samples })
}

pub fn add(disc: &Disc, files: &dyn Vfs) -> Result<()> {
    let headers = disc.read(6)?.context("missing sound index")?;
    let banks = sections(&headers)?;
    let mut index: Value = serde_json::from_slice(&files.read("manifest.json")?)?;
    index["effects"] = json!([]);
    let mut write = |bank: usize, file: u32, slots: &[usize]| -> Result<()> {
        let header = banks.get(bank).context("missing bank")?;
        let body = disc.read(file)?.context("missing sample data")?;
        for &i in slots {
            let path = format!("t5/effects/{bank:02}_{i:02}.flac");
            files.write(&path, &sample(header, &body, i)?)?;
            index["effects"].as_array_mut().context("missing effects index")?.push(json!({"file":path}));
        }
        Ok(())
    };
    for (bank, (_, range)) in FIGHTERS.iter().enumerate() {
        write(bank, 239 + 11 * range.start, &[0, 1, 2])?;
    }
    write(34, 11, &[0, 1])?;
    write(35, 10, &[2, 3, 4, 5])?;
    files.write("manifest.json", &serde_json::to_vec(&index)?)
}
