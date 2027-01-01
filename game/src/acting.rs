//! The v1 banks beside a fighter's body animation in the USA disc.
//! Camera, face and hands each have their own clock and last pose.
use super::*;
use crate::arcade::Clip;
use ok_tekken5_converter::archive::u32_at;
use std::rc::Rc;

// Both performances come from the lead actor's bank, even when P2
// wins. Keep only the active bank and one decoded partner motion.
#[derive(Default)]
pub(crate) struct Bank {
    file: String,
    bytes: Vec<u8>,
    partner: Option<(String, Rc<Vec<motion::Frame>>)>,
}

impl Bank {
    pub(crate) fn cast(&mut self, file: &str, side: usize, clip: &Clip, frame: u16) -> Result<[Acting; 2]> {
        if self.file != file {
            *self = Self { file: file.into(), bytes: read(file)?, partner: None };
        }
        let mut actors = [Acting::default(), Acting::default()];
        actors[side] = Acting::sample(&self.bytes, clip, frame)?;
        if let Some(partner) = &clip.partner {
            if self.partner.as_ref().is_none_or(|(file, _)| *file != partner.file) {
                let bytes = read(&partner.file)?;
                let body: Vec<motion::Frame> =
                    postcard::from_bytes(bytes.strip_prefix(b"T5VP").context("bad victory motion")?)?;
                ensure!(body.len() == usize::from(clip.frames) && !body.is_empty(), "mismatched victory motion");
                self.partner = Some((partner.file.clone(), Rc::new(body)));
            }
            let mut other = Acting::sample_at(&self.bytes, partner.tracks.map(|id| (id, usize::from(frame))))?;
            other.shot = actors[side].shot;
            other.body = self.partner.as_ref().map(|(_, body)| Rc::clone(body));
            actors[1 - side] = other;
        }
        Ok(actors)
    }
}

fn half(bytes: &[u8], offset: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(*bytes.get(offset..).and_then(|s| s.first_chunk()).context("short animation word")?))
}

// Each channel stores its own length in the first nine bits (in words).
// The next four bits select a delta width and an optional repeat count.
fn channel(data: &[u8], first: i16, steps: usize, shift: u32) -> Result<i16> {
    let mut bit = 9usize;
    let mut take = |width: usize| -> Result<i32> {
        ensure!(bit + width <= data.len() * 8, "short animation code");
        let mut value = 0;
        for i in 0..width {
            value |= i32::from((data[bit / 8] >> (bit % 8)) & 1) << i;
            bit += 1;
        }
        Ok(value)
    };
    let mut value = first;
    let mut repeat = 0;
    let mut code = 0;
    for _ in 0..steps {
        if repeat == 0 {
            let tag = take(4)?;
            code = tag & 7;
            if tag >= 8 {
                repeat = take(4)? + 1;
            }
        } else {
            repeat -= 1;
        }
        let delta = match code {
            1 => take(6)? - 84,
            2 => take(4)? - 20,
            3 => take(2)? - 4,
            4 => take(2)? + 1,
            5 => take(4)? + 5,
            6 => take(6)? + 21,
            7 => {
                value = 0;
                (take(12)? ^ 2048) - 2048
            }
            _ => 0,
        };
        value = value.wrapping_add((delta << shift) as i16);
    }
    Ok(value)
}

struct Motion<'a> {
    types: &'a [u8],
    data: &'a [u8],
    frames: usize,
}
impl<'a> Motion<'a> {
    fn open(bank: &'a [u8], id: Option<u16>, tracks: usize) -> Result<Option<Self>> {
        let Some(id) = id else { return Ok(None) };
        if bank.len() < 8 || half(bank, 0)? != 1 || half(bank, 4)? as usize != tracks {
            return Ok(None);
        }
        let count = half(bank, 2)?;
        if id >= count {
            return Ok(None);
        }
        let start = 8 + 4 * usize::from(count);
        let types = bank.get(start..start + 2 * tracks).context("short track table")?;
        let at = (u32_at(bank, 8 + 4 * usize::from(id))? & !1) as usize;
        ensure!(at >= start + types.len(), "invalid acting offset");
        // Two slots can point at the same clip, and the hand table in
        // Ganryu's final scene repeats earlier offsets out of order.
        let mut end = bank.len();
        for entry in bank[8..start].as_chunks::<4>().0 {
            let offset = (u32_at(entry, 0)? & !1) as usize;
            if offset > at {
                end = end.min(offset);
            }
        }
        let data = bank.get(at..end).context("missing acting motion")?;
        let frames = usize::from(half(data, 0)?);
        ensure!(frames > 0, "empty acting motion");
        Ok(Some(Self { types, data, frames }))
    }

    fn frame<const N: usize>(&self, time: usize) -> Result<[[i16; 3]; N]> {
        ensure!(self.types.len() == N * 2, "wrong track count");
        let last = time > 0 && time >= self.frames - 1;
        let key = if last { 2 + 6 * N } else { 2 };
        let step = time.saturating_sub(1);
        let mut stream = if time == 0 || last {
            None
        } else {
            Some(2 * usize::from(half(self.data, 2 + 12 * N + 2 * (step / 16))?))
        };
        let mut frame = [[0; 3]; N];
        for (i, values) in frame.iter_mut().enumerate() {
            let shift = if (5..=8).contains(&half(self.types, i * 2)?) { 4 } else { 2 };
            for (axis, v) in values.iter_mut().enumerate() {
                *v = half(self.data, key + 6 * i + 2 * axis)? as i16;
                if let Some(at) = &mut stream {
                    let size = 2 * usize::from(half(self.data, *at)? & 511);
                    let data = self.data.get(*at..*at + size).context("short acting channel")?;
                    *v = channel(data, *v, step % 16 + 1, shift)?;
                    *at += size;
                }
            }
        }
        Ok(frame)
    }

    fn camera(&self, time: usize) -> Result<Option<Shot>> {
        if self.frames < 3 {
            return Ok(None);
        }
        // Camera frames 0 and 1 hold the per-axis divisors and origins.
        // Both positions use wrapped 14-bit samples, starting at frame 2.
        let scale = self.frame::<5>(0)?;
        let origin = self.frame::<5>(1)?;
        let frame = self.frame::<5>(time + 2)?;
        if scale[..2].iter().flatten().any(|&v| v == 0) {
            return Ok(None);
        }
        let point = |i: usize| {
            let [x, y, z] = std::array::from_fn(|j| {
                let n = (i32::from(frame[i][j]) + 8192).rem_euclid(16384) - 8192;
                0.01 * f32::from(origin[i][j]) + 0.1 * n as f32 / f32::from(scale[i][j])
            });
            Vec3::new(x, y, z)
        };
        let angle = f32::from(frame[2][0].rem_euclid(16384)) * 0.01;
        let (eye, target) = (point(0), point(1));
        if !(2.0..155.).contains(&angle) || (eye - target).cross(Vec3::Y).length_squared() < 1e-6 {
            return Ok(None);
        }
        // The USA camera specifies horizontal degrees at 4:3. Keep
        // vertical coverage constant when the viewport is wider.
        let fov = 2. * ((angle.to_radians() * 0.5).tan() * 0.75).atan();
        Ok(Some(Shot { eye, target, fov }))
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Shot {
    pub eye: Vec3,
    pub target: Vec3,
    pub fov: f32,
}
impl Shot {
    pub(crate) fn apply(&self, scene: &mut Scene) {
        scene.eye = self.eye.into();
        scene.target = self.target.into();
        scene.fov = self.fov;
    }
}

// Model-file bones for the 38 COM face channels, in track order. Jaw,
// lip corners, lids, brows and tongue have independent transforms.
const FACE: [usize; 38] = [
    85, 85, 100, 109, 98, 107, 101, 110, 99, 108, 97, 106, 95, 104, 94, 103, 93, 102, 93, 102, 92, 96, 105, 92, 96,
    105, 87, 89, 87, 89, 86, 88, 86, 88, 90, 91, 90, 91,
];

fn rotation([a, b, c]: [i16; 3]) -> Quat {
    let unit = std::f32::consts::TAU / 65536.;
    let (sa, ca) = (f32::from(a) * unit).sin_cos();
    let (sb, cb) = (f32::from(b) * unit).sin_cos();
    Quat::from_axis_angle(Vec3::new(ca * sb, -sa, ca * cb), -f32::from(c) * unit).normalize()
}

#[derive(Default)]
pub(crate) struct Acting {
    pub body: Option<Rc<Vec<motion::Frame>>>,
    pub shot: Option<Shot>,
    face: Option<[[i16; 3]; 38]>,
    hands: [Option<[[i16; 3]; 15]>; 2],
}

impl Acting {
    pub(crate) fn sample(bytes: &[u8], clip: &Clip, time: u16) -> Result<Self> {
        Self::sample_at(bytes, clip.tracks.map(|id| (id, usize::from(time))))
    }

    pub(crate) fn story(bytes: &[u8], actor: &crate::script::Actor, time: u16) -> Result<Self> {
        let current = actor.tracks.each_ref().map(|cues| {
            cues.iter()
                .rev()
                .find(|(start, _)| *start <= time)
                .map_or((None, 0), |&(start, id)| (Some(id), usize::from(time - start)))
        });
        Self::sample_at(bytes, current)
    }

    fn sample_at(bytes: &[u8], tracks: [(Option<u16>, usize); 4]) -> Result<Self> {
        let [camera, face, hands]: [&[u8]; 3] =
            postcard::from_bytes(bytes.strip_prefix(b"T5AC").context("bad acting file")?)?;
        let [(lens, cam_t), (mouth, face_t), left, right] = tracks;
        let fingers = |(id, t)| Motion::open(hands, id, 15)?.map(|m| m.frame(t)).transpose();
        Ok(Self {
            body: None,
            shot: Motion::open(camera, lens, 5)?.map(|m| m.camera(cam_t)).transpose()?.flatten(),
            face: Motion::open(face, mouth, 38)?.map(|m| m.frame(face_t)).transpose()?,
            hands: [fingers(left)?, fingers(right)?],
        })
    }

    pub(crate) fn apply(&self, nodes: &mut [model::Node], joints: &[usize]) {
        if let Some(tracks) = &self.face
            && joints.len() >= 111
        {
            for (i, (&bone, &v)) in FACE.iter().zip(tracks).enumerate() {
                let n = &mut nodes[joints[bone]];
                match i {
                    1 | 6..=15 | 18..=19 | 23..=25 | 28..=29 | 32..=33 => n.t = Vec3::from(v.map(f32::from)) * 0.2,
                    36..=37 => n.s = Vec3::from(v.map(f32::from)) * 0.01,
                    _ => n.r = rotation(v),
                }
            }
        }
        for (side, hand) in self.hands.iter().enumerate() {
            let Some(keys) = hand else { continue };
            if joints.len() < 85 {
                continue;
            }
            for (i, &v) in keys.iter().enumerate() {
                let mut q = rotation(v);
                if side == 1 {
                    // Reflect the finger basis, including the different
                    // local Z convention at each knuckle.
                    if i % 3 == 0 {
                        q.x = -q.x;
                        q.z = -q.z;
                    } else {
                        q.y = -q.y;
                        q.z = -q.z;
                    }
                }
                nodes[joints[55 + side * 15 + i]].r = q;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Catalog;

    #[test]
    fn repeated_deltas_absolute_keys_and_truncation() {
        // Three +1 codes with distinct two-bit operands, then -1 absolute.
        let word = (12u64 << 9) | (1 << 13) | (1 << 19) | (2 << 21) | (7 << 23) | (4095 << 27);
        let stream = word.to_le_bytes();
        assert_eq!(channel(&stream, 10, 3, 2).unwrap(), 34);
        assert_eq!(channel(&stream, 10, 4, 2).unwrap(), -4);
        assert_eq!(channel(&stream, 10, 4, 4).unwrap(), -16);
        assert!(channel(&stream[..4], 10, 4, 2).is_err());
    }

    #[test]
    fn short_or_absent_tracks_do_not_borrow_adjacent_keys() -> Result<()> {
        let words: [u16; 14] = [1, 1, 1, 1, 14, 0, 8, 2, 5, 6, 7, 8, 9, 10];
        let data = words.into_iter().flat_map(u16::to_le_bytes).collect::<Vec<_>>();
        assert!(Motion::open(&data, None, 1)?.is_none());
        assert!(Motion::open(&data, Some(1), 1)?.is_none());
        let motion = Motion::open(&data, Some(0), 1)?.unwrap();
        assert_eq!(motion.frame::<1>(0)?, [[5, 6, 7]]);
        assert_eq!(motion.frame::<1>(100)?, [[8, 9, 10]]);
        assert!(motion.frame::<2>(0).is_err());
        let bad = Motion::open(&data[..24], Some(0), 1)?.unwrap();
        assert!(bad.frame::<1>(1).is_err());
        Ok(())
    }

    #[test]
    fn disc_cinematics_sample_every_frame() -> Result<()> {
        use std::{fs::File, io::BufReader};
        let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
        let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
        let catalog: Catalog = serde_json::from_slice(&pak.read("assets/manifest.json")?)?;
        let mut counts = [0usize; 4];
        let mut frames = 0;
        for (id, scenes) in catalog.arcade.scenes.iter().enumerate() {
            let bank = &scenes.acting.as_ref().context("missing scene bank")?.file;
            let bytes = pak.read(&format!("assets/{bank}"))?;
            for clip in scenes.intro.iter().chain(&scenes.victory) {
                let first = Acting::sample(&bytes, clip, 0)?;
                let present =
                    [first.shot.is_some(), first.face.is_some(), first.hands[0].is_some(), first.hands[1].is_some()];
                assert_eq!(present, clip.tracks.map(|k| k.is_some()), "{id} slot {}", clip.slot);
                for (count, active) in counts.iter_mut().zip(present) {
                    *count += usize::from(active);
                }
                for n in 0..clip.frames {
                    frames += 1;
                    let sample = Acting::sample(&bytes, clip, n)?;
                    let Some(shot) = sample.shot else { panic!("no lens {id} slot {} frame {n}", clip.slot) };
                    // PCSX2, Cp_Start_A. The move counter is one-based.
                    if id == 8 && clip.slot == 483 && n == 30 {
                        assert!(shot.eye.distance(Vec3::new(0.12730, 1.23078, 0.47777)) < 0.00002);
                        assert!(shot.target.distance(Vec3::new(0.21703, 1.51454, -1.46993)) < 0.00002);
                    }
                    assert!(shot.eye.is_finite() && shot.target.is_finite() && shot.fov.is_finite());
                    assert!(shot.eye.distance(shot.target) > 0.01);
                }
            }
            if id == 10 {
                let clip = &scenes.intro[0];
                let idle = Acting::sample(&bytes, clip, 0)?;
                let speech = Acting::sample(&bytes, clip, 116)?;
                assert_ne!(idle.face.unwrap()[0], speech.face.unwrap()[0]);
                let first = idle.shot.unwrap();
                // Jin starts behind the raised gauntlet, then faces the
                // lens after the cut. Stage units here are metres.
                assert!(first.eye.distance(Vec3::new(-1.005, 1.163, -1.105)) < 0.003);
                assert!(speech.shot.unwrap().eye.z > 1.5);
            }
        }
        assert_eq!(counts, [290, 236, 200, 200]);
        assert_eq!(frames, 61_525);
        Ok(())
    }

    #[test]
    fn story_timeline_covers_both_actors_and_camera_changes() -> Result<()> {
        use std::{fs::File, io::BufReader};
        let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
        let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
        let catalog: Catalog = serde_json::from_slice(&pak.read("assets/manifest.json")?)?;
        let mut count = [0usize; 4];
        let mut missing = vec![];
        for (id, route) in catalog.arcade.story.iter().enumerate() {
            let Some(banks) = &route.banks else { continue };
            let body = pak.read(&format!("assets/{}", banks.body.file))?;
            let bank = motion::Bank::parse(&body)?;
            let bytes = pak.read(&format!("assets/{}", banks.acting.file))?;
            for stage in &route.stages {
                for (part, lines) in stage.performances.iter().zip(&stage.scenes) {
                    assert_eq!(part.len(), lines.len());
                    for scene in part {
                        count[0] += 1;
                        count[1] += scene.actors.len();
                        count[2] += scene.speech.len();
                        count[3] += scene.ticks as usize;
                        assert!(
                            scene
                                .speech
                                .iter()
                                .all(|(t, side, _)| u32::from(*t) < scene.ticks
                                    && usize::from(*side) < scene.actors.len())
                        );
                        for (i, actor) in scene.actors.iter().enumerate() {
                            let frames = bank.decode(bank.offsets[usize::from(actor.slot)])?;
                            assert!(!frames.is_empty());
                            let mut invalid = 0;
                            for time in 0..scene.ticks {
                                let pose = Acting::story(&bytes, actor, time as u16)
                                    .with_context(|| format!("hero {id} slot {} tick {time}", actor.slot))?;
                                if i == 0 && pose.shot.is_none() {
                                    invalid += 1;
                                }
                            }
                            if invalid > 0 {
                                missing.push((id, actor.slot, invalid));
                            }
                        }
                    }
                }
            }
        }
        assert!(missing.is_empty(), "missing shots {missing:?}");
        assert_eq!(count, [133, 265, 381, 160_884]);
        Ok(())
    }
}
