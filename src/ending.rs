//! Demultiplex DATA0 without transcoding the video. Start each part on a
//! sequence header so the guest only needs a few groups of pictures in RAM.
use crate::script::{Asset, Ending};
use anyhow::{Context, Result, bail, ensure};
use ok_converter_common::psx::{Pcm, flac};
use ok_pak_common::builder::{Job, Vfs};
use ok_tekken5_converter::{
    archive::{Disc, decrypt, u32_at},
    sound,
};

// DATA0 movies 5..36 in the converter's ending order. Eddy shares Christie's.
const HEROES: [usize; 32] = [
    30, 31, 26, 15, 16, 10, 17, 18, 2, 5, 23, 0, 1, 6, 28, 8, 19, 3, 11, 25, 14, 4, 27, 21, 13, 12, 24, 32, 29, 22, 20,
    7,
];

pub fn add(disc: &Disc, files: &dyn Vfs, job: &Job) -> Result<Vec<Ending>> {
    let mut endings = Vec::new();
    for (i, hero) in HEROES.into_iter().enumerate() {
        job.go()?;
        let id = i as u32 + 5;
        let mut raw = disc.raw(true, disc.movie(id)?.context("missing ending movie")?)?;
        decrypt(id, &mut raw);
        let mut video = Vec::with_capacity(raw.len());
        let mut stereo = Vec::new();
        for block in raw.as_chunks::<0x4800>().0 {
            let data = block[64..].get(..u32_at(block, 8)? as usize).context("short movie packet")?;
            match u32_at(block, 0)? {
                0 => video.extend_from_slice(data),
                1 => stereo.extend_from_slice(data),
                _ => bail!("bad movie packet"),
            }
        }
        let prefix = format!("t5/endings/{hero:02}");
        let mut parts = Vec::new();
        let mut frames = 0;
        let mut start = 0;
        let mut write = |end: usize| -> Result<()> {
            let file = format!("{prefix}_{:02}.m2v", parts.len());
            files.write(&file, &video[start..end])?;
            parts.push(Asset { file });
            start = end;
            Ok(())
        };
        ensure!(video.starts_with(&[0, 0, 1, 0xb3]), "missing sequence header");
        let mut next = 2 << 20;
        for (at, code) in video.windows(4).enumerate() {
            match code {
                [0, 0, 1, 0] => frames += 1,
                [0, 0, 1, 0xb3] if at >= next => {
                    write(at)?;
                    next = at + (2 << 20);
                }
                _ => {}
            }
        }
        ensure!(frames > 0, "empty ending");
        write(video.len())?;
        let channels = sound::split(&stereo, 2, 0x2200);
        let [left, right] = channels.as_slice() else { bail!("expected stereo movie") };
        let samples = left.iter().zip(right).flat_map(|(&l, &r)| [(l * 32768.) as i16, (r * 32768.) as i16]).collect();
        let audio = Asset { file: format!("{prefix}.flac") };
        files.write(&audio.file, &flac(&Pcm { rate: 44100, channels: 2, samples })?)?;
        endings.push(Ending { hero, parts, frames, audio });
    }
    Ok(endings)
}
