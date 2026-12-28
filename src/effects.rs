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

// Each menu sound keys two separately panned SPU2 voices on one
// sample. The pitches and gains come from the voice registers. The
// delayed right channel was measured against stereo captures at 48 kHz.
// Pitch is in 1/4096 sample steps and gain in units of 1/16384.
fn menu_mix(slot: usize, mono: &[f32], select: bool) -> Result<Pcm> {
    let voices: [(usize, i32, usize); 2] = match slot {
        5 => [(0x555, 6617, 0), (0x4b2, 5653, 4008)], // move
        6 => [(0x5a6, 4754, 0), (0x545, 6617, if select { 3226 } else { 3888 })], // accept
        3 => [(0x4c0, 5653, 0), (0x4b2, 5653, 4134)], // back
        8 => [(0x759, 7902, 0), (0x743, 7902, 3984)], // versus
        _ => anyhow::bail!("unrecognized menu effect"),
    };
    let frames =
        voices.iter().map(|&(pitch, _, delay)| delay + (mono.len() * 4096).div_ceil(pitch)).max().unwrap_or_default();
    let mut samples = vec![0; 2 * frames];
    for (channel, (pitch, gain, delay)) in voices.into_iter().enumerate() {
        for (t, pair) in samples.as_chunks_mut::<2>().0.iter_mut().skip(delay).enumerate() {
            let pos = t * pitch;
            let n = pos / 4096;
            let Some(&a) = mono.get(n) else {
                break;
            };
            let f = (pos % 4096) as f32 / 4096.;
            let b = mono.get(n + 1).copied().unwrap_or(0.);
            pair[channel] = ((a + (b - a) * f) * 2. * gain as f32).round() as i16;
        }
    }
    Ok(Pcm { rate: 48000, channels: 2, samples })
}

fn sample(bank: usize, header: &[u8], body: &[u8], i: usize, select: bool) -> Result<Vec<u8>> {
    ensure!(header.starts_with(b"PHDp") && u32_at(header, 12)? as usize == body.len(), "wrong sound bank");
    ensure!(i < (u32_at(header, 8)? & 0xffff) as usize, "missing sample {i}");
    let row = 0x10 + 0x50 * i;
    let pitch = u32_at(header, row + 0x18)? & 0xffff;
    let rate = if pitch == 0x759 { 22050 } else { pitch * 48000 / 4096 };
    let len = u32_at(header, row + 0x38)? as usize;
    let at = u32_at(header, row + 0x3c)? as usize;
    let adpcm = body.get(at..).and_then(|b| b.get(..len)).context("sample outside bank")?;
    let mono = sound::mono(adpcm).pop().context("empty sample")?;
    if bank == 33 {
        return flac(&menu_mix(i, &mono, select)?);
    }
    let samples = mono.into_iter().map(|n| (n * 32768.) as i16).collect();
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
            files.write(&path, &sample(bank, header, &body, i, false)?)?;
            if (bank, i) == (33, 6) {
                let special = "t5/effects/33_select.flac";
                files.write(special, &sample(bank, header, &body, i, true)?)?;
                index["effects"].as_array_mut().context("missing effects index")?.push(json!({"file":special}));
            }
            index["effects"].as_array_mut().context("missing effects index")?.push(json!({"file":path}));
        }
        Ok(())
    };
    for (bank, (_, range)) in FIGHTERS.iter().enumerate() {
        // COM attack samples occupy slots 0..=12. Some banks are shorter.
        let header = banks.get(bank).context("missing fighter sound bank")?;
        let count = (u32_at(header, 8)? & 0xffff).min(13) as usize;
        write(bank, 239 + 11 * range.start, &(0..count).collect::<Vec<_>>())?;
    }
    write(33, 8, &[3, 5, 6, 8])?;
    let shared: Vec<_> = (0..=37).chain([39, 42, 43, 44, 45, 46, 64, 67]).collect();
    write(35, 10, &shared)?;
    write(53, 80, &(0..34).filter(|&i| i != 23).collect::<Vec<_>>())?;
    write(54, 9, &[0, 1, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19])?;
    files.write("manifest.json", &serde_json::to_vec(&index)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_pair_tracks_both_pitches() -> Result<()> {
        for (slot, select, delay) in
            [(5, false, 4008), (6, false, 3888), (6, true, 3226), (3, false, 4134), (8, false, 3984)]
        {
            let pcm = menu_mix(slot, &[1.; 1600], select)?;
            assert_eq!((pcm.channels, pcm.rate), (2, 48000));
            assert_ne!(pcm.samples[0], 0);
            assert!(pcm.samples[..2 * delay].as_chunks::<2>().0.iter().all(|pair| pair[1] == 0));
            assert_ne!(pcm.samples[2 * delay + 1], 0);
        }
        let pcm = menu_mix(5, &[1.; 1600], false)?;
        assert_eq!(pcm.samples[0], 13234);
        assert_eq!(&pcm.samples[10_000..10_002], &[0, 11306]);
        assert_eq!(pcm.samples.len(), 2 * (4008 + (1600usize * 4096).div_ceil(0x4b2)));
        assert!(menu_mix(99, &[0.], false).is_err());
        Ok(())
    }
}
