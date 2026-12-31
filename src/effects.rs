//! A few short cues for the menus and sparring, using the converter's
//! PS-ADPCM decoder without the desktop-only Ogg encoder. The bank layout
//! is documented in ok_tekken5_converter/src/media.rs.
use crate::book::{BEAM, CRIES};
use anyhow::{Context, Result, ensure};
use ok_converter_common::psx::{Pcm, flac};
use ok_pak_common::builder::Vfs;
use ok_tekken5_converter::{
    archive::{Disc, sections, u32_at},
    character::FIGHTERS,
    sound,
};
use serde_json::{Value, json};

const DEVIL_JIN: usize = 29;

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

// The groups of file 7 follow the numbers that the program gives the voices.
// Eddy comes after Mokujin there, and the ones between move up.
fn group(fighter: usize) -> usize {
    match fighter {
        9 => 20,
        10..=20 => fighter - 1,
        _ => fighter,
    }
}

/// The samples of the voices of a fighter of one kind, in the order of their
/// numbers. A row of file 7 has the group in its second byte, the sample and
/// the kinds that it is of. The first sample of Devil Jin is his laser, which
/// has no kind.
fn voices(table: &[u8], group: usize, kind: u8) -> Vec<usize> {
    let rows = table.get(16..).unwrap_or_default().as_chunks::<8>().0;
    let rows = rows.iter().filter(|r| usize::from(r[1]) == group && r[6] & 1 << kind != 0);
    rows.map(|r| usize::from(u16::from_le_bytes([r[2], r[3]]))).collect()
}

// The kinds of voices: the cries of light hits and of those from 20 damage on,
// and what the codes of moves from 0x2000 name.
const HURT: [u8; 2] = [2, 3];
const CODES: u8 = 5;

/// How many cries of each kind the fighters have.
pub fn cries(disc: &Disc) -> Result<Vec<[u8; 2]>> {
    let table = disc.read(7)?.context("missing list of voices")?;
    Ok((0..FIGHTERS.len()).map(|n| HURT.map(|kind| voices(&table, group(n), kind).len() as u8)).collect())
}

pub fn add(disc: &Disc, files: &dyn Vfs) -> Result<()> {
    let headers = disc.read(6)?.context("missing sound index")?;
    let banks = sections(&headers)?;
    let mut index: Value = serde_json::from_slice(&files.read("manifest.json")?)?;
    index["effects"] = json!([]);
    let table = disc.read(7)?.context("missing list of voices")?;
    // Each slot with the sample that it gets.
    let mut write = |bank: usize, file: u32, slots: &[(usize, usize)]| -> Result<()> {
        let header = banks.get(bank).context("missing bank")?;
        let body = disc.read(file)?.context("missing sample data")?;
        for &(i, from) in slots {
            let path = format!("t5/effects/{bank:02}_{i:02}.flac");
            files.write(&path, &sample(bank, header, &body, from, false)?)?;
            if (bank, i) == (33, 6) {
                let special = "t5/effects/33_select.flac";
                files.write(special, &sample(bank, header, &body, from, true)?)?;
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
        let of = |kind| voices(&table, group(bank), kind);
        let voices = of(CODES);
        let mut slots: Vec<_> = (0..count).map(|i| (i, voices.get(i).copied().unwrap_or(i))).collect();
        for (first, kind) in CRIES.into_iter().zip(HURT) {
            slots.extend(of(kind).into_iter().enumerate().map(|(i, from)| (usize::from(first) + i, from)));
        }
        if bank == DEVIL_JIN {
            ensure!(!voices.contains(&0), "the laser is among the voices");
            slots.push((BEAM.into(), 0));
        }
        write(bank, 239 + 11 * range.start, &slots)?;
    }
    let same = |slots: &[usize]| slots.iter().map(|&i| (i, i)).collect::<Vec<_>>();
    write(33, 8, &same(&[3, 5, 6, 8]))?;
    let shared: Vec<_> = (0..=37).chain([39, 42, 43, 44, 45, 46, 64, 67]).collect();
    write(35, 10, &same(&shared))?;
    write(53, 80, &same(&(0..34).filter(|&i| i != 23).collect::<Vec<_>>()))?;
    write(54, 9, &same(&[0, 1, 10, 11, 12, 13, 14, 15, 16, 17, 18, 19]))?;
    files.write("manifest.json", &serde_json::to_vec(&index)?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_laser_is_no_voice_of_devil_jin() {
        let mut table = vec![0; 16];
        // The laser, two shouts, a cry, and a shout of the next fighter.
        for (group, sample, kinds) in [(29, 0, 0), (29, 1, 35), (29, 2, 32), (29, 10, 68), (30, 0, 35)] {
            table.extend([sample, group, sample, 0, 255, 255, kinds, 0]);
        }
        assert_eq!(voices(&table, 29, CODES), [1, 2]);
        assert_eq!(voices(&table, 30, CODES), [0]);
        assert_eq!(HURT.map(|kind| voices(&table, 29, kind)), [vec![10], vec![]]);
        assert!(voices(&table, 19, CODES).is_empty());
        assert_eq!([0, 9, 10, 20, 21, 29].map(group), [0, 20, 9, 19, 21, 29]);
    }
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
