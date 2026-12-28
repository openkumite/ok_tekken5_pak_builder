//! The disc streams 30000/1001 pictures a second. Keep the reference
//! pictures between chunks, including the last delayed picture at EOF.
use super::*;
use filmcraft_mpeg2v::{Decoder, Picture, access_units};
use script::Ending;
use std::{collections::VecDeque, ops::Range};

const TEXTURE: u32 = 771;

pub fn frame(ticks: u32) -> u32 {
    (u64::from(ticks) * 500 / 1001) as u32
}

pub struct Player {
    pub hero: usize,
    pub time: u32,
    displayed: u32,
    decoder: Decoder,
    part: usize,
    bytes: Vec<u8>,
    packets: VecDeque<Range<usize>>,
    pictures: VecDeque<Picture>,
    rgba: Vec<u8>,
    height: u32,
}
impl Player {
    pub fn new(film: &Ending) -> Self {
        Self {
            hero: film.hero,
            time: 0,
            displayed: 0,
            decoder: Decoder::new(),
            part: 0,
            bytes: vec![],
            packets: VecDeque::new(),
            pictures: VecDeque::new(),
            rgba: vec![],
            height: 0,
        }
    }

    fn picture(&mut self, film: &Ending, mut load: impl FnMut(&str) -> Result<Vec<u8>>) -> Result<Option<Picture>> {
        while self.pictures.is_empty() {
            if let Some(range) = self.packets.pop_front() {
                self.pictures.extend(self.decoder.decode(&self.bytes[range], 0).context("ending picture")?);
            } else if let Some(part) = film.parts.get(self.part) {
                self.bytes = load(&part.file)?;
                self.packets = access_units(&self.bytes).into();
                ensure!(!self.packets.is_empty(), "empty ending segment");
                self.part += 1;
            } else if self.part == film.parts.len() {
                self.pictures.extend(self.decoder.flush());
                self.part += 1;
            } else {
                return Ok(None);
            }
        }
        Ok(self.pictures.pop_front())
    }

    fn convert(&mut self, p: Picture) -> Result<()> {
        ensure!(
            matches!(
                (p.width, p.height, p.chroma_width(), p.chroma_height()),
                (640, 448, 320, 224) | (640, 320, 320, 160)
            ),
            "unexpected ending dimensions"
        );
        self.height = p.height;
        self.rgba.resize(640 * self.height as usize * 4, 255);
        // BT.601 limited range, 4:2:0 subsampling.
        for (y, row) in self.rgba.as_chunks_mut::<{ 640 * 4 }>().0.iter_mut().enumerate() {
            for (x, pixel) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let c = (y / 2) * 320 + x / 2;
                let u = i32::from(p.cb[c]) - 128;
                let v = i32::from(p.cr[c]) - 128;
                let l = 298 * (i32::from(p.y[y * 640 + x]) - 16);
                let component = |delta: i32| ((l + delta + 128) >> 8).clamp(0, 255) as u8;
                pixel.copy_from_slice(&[component(409 * v), component(-100 * u - 208 * v), component(516 * u), 255]);
            }
        }
        Ok(())
    }

    pub fn draw(&mut self, film: &Ending, time: u32, [w, h]: [f32; 2]) -> Result<()> {
        self.time = time;
        let wanted = frame(time) + 1;
        while self.displayed < wanted {
            let p = self
                .picture(film, |file| sdk::file(&format!("assets/{file}")).context("missing ending segment"))?
                .context("short ending")?;
            self.displayed += 1;
            if self.displayed == wanted {
                self.convert(p)?;
                sdk::texture(TEXTURE, [640, self.height], true, &self.rgba);
            }
        }
        // The boss film alone carries a widescreen sequence header.
        let aspect = if self.height == 320 { 16. / 9. } else { 4. / 3. };
        let width = w.min(h * aspect);
        let height = width / aspect;
        sdk::draw(vec![
            sdk::Draw::Rect { at: [0., 0., w, h], round: 0., color: [0, 0, 0, 255] },
            sdk::Draw::Image {
                texture: TEXTURE,
                at: [(w - width) / 2., (h - height) / 2., width, height],
                from: [0., 0., 1., 1.],
                tint: [255; 4],
            },
        ]);
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{fs::File, io::BufReader};

    #[test]
    fn clock_keeps_ntsc_rate() {
        assert_eq!([0, 1, 2, 3, 1000, 1001].map(frame), [0, 0, 0, 1, 499, 500]);
    }

    #[test]
    fn all_endings_decode_in_display_order() -> Result<()> {
        let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
        let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
        let index: serde_json::Value = serde_json::from_slice(&pak.read("assets/manifest.json")?)?;
        let films: Vec<Ending> = serde_json::from_value(index["arcade"]["endings"].clone())?;
        assert_eq!(films.len(), 32);
        let mut total = 0;
        for film in films {
            let mut player = Player::new(&film);
            let mut count = 0;
            while let Some(p) = player.picture(&film, |f| pak.read(&format!("assets/{f}")))? {
                if count % 120 == 0 {
                    player.convert(p)?;
                }
                count += 1;
            }
            assert_eq!(player.decoder.errors(), 0, "hero {}", film.hero);
            assert_eq!(player.decoder.sequence().unwrap().frame_rate, Some((30000, 1001)));
            assert_eq!(count, film.frames, "hero {}", film.hero);
            let header = pak.read_part(&format!("assets/{}", film.audio.file), 18, 8)?;
            let info = u64::from_be_bytes(header.try_into().unwrap());
            assert_eq!(info >> 44, 44100);
            assert_eq!((info >> 41) & 7, 1);
            let samples = info & ((1 << 36) - 1);
            let duration = u64::from(count) * 1001 * 44100 / 30000;
            assert!(duration.abs_diff(samples) < 44100, "{}: {samples} vs {duration}", film.hero);
            total += count;
        }
        eprintln!("Decoded {total} ending pictures");
        Ok(())
    }
}
