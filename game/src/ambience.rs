//! The sounds of an arena from the Tekken 4 disc: the sea, the city, planes,
//! helicopters and the cheers of a crowd. Tekken 5 has none of its own.
use super::*;
use fight::{LIFE, Phase};
use glam::Vec3;

// The second speaker's cheer comes this many ticks after the first one's.
const LATE: u32 = 5;
// The game sets the volumes of the steady sounds from its option, 104 of 128.
const FULL: f32 = 104. / 128.;
// A hit that takes 22 of the 165 points of a Tekken 4 fighter gets a cheer,
// and the next one has to wait.
const BIG: [u32; 2] = [22, 165];
const WAIT: u32 = 30;

#[derive(Deserialize)]
pub struct Sound {
    file: String,
    // Seconds. Without it the sound plays once.
    loop_start: Option<f64>,
    volume: f32,
    role: Role,
}

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
enum Role {
    Centre { gain: f32 },
    Left { gain: f32, shoreline: Option<Shore> },
    Right { gain: f32, shoreline: Option<Shore> },
    Point { near: f32, far: f32, position: [f32; 3] },
    // A moving part of the arena, by its name in the file.
    FollowObject { near: f32, far: f32, node: String },
    Periodic { first_s: f32, period_s: f32 },
    HitCheer {},
    KoCheer {},
}

// The sea fades with the distance of the eye to the line of the shore.
#[derive(Clone, Debug, PartialEq, Deserialize)]
struct Shore {
    p1: [f32; 3],
    p2: [f32; 3],
    near: f32,
    far: f32,
}

struct Clip {
    samples: Vec<f32>,
    rate: f64,
    loop_at: Option<usize>,
    role: Role,
    // Ticks until a sound that comes again and again.
    left: u32,
}

struct Voice {
    clip: usize,
    at: f64,
    gain: [f32; 2],
    wait: u32,
}

/// Where the camera stands and looks, and where the moving parts are.
pub struct Ears<'a> {
    pub eye: Vec3,
    pub forward: Vec3,
    pub place: &'a dyn Fn(&str) -> Option<Vec3>,
    // The fight shows its knockout again.
    pub replay: bool,
}

#[derive(Default)]
pub struct Ambience {
    file: String,
    clips: Vec<Clip>,
    voices: Vec<Voice>,
    stream: sdk::Stream,
    // The health of the fighters, for the cheers.
    life: Vec<u8>,
    wait: u32,
    cheered: bool,
}

// Full within `near` of the eye and none from `far` on. Half in each speaker
// ahead or behind, and all in one of them at a side.
fn heard(ears: &Ears, at: Vec3, near: f32, far: f32) -> [f32; 2] {
    let d = at - ears.eye;
    let level = 1. - ((d.length() - near) / (far - near).max(0.01)).clamp(0., 1.);
    let right = ears.forward.cross(Vec3::Y).normalize_or_zero();
    let (x, z) = (d.dot(right), d.dot(ears.forward));
    let z = if z < 0. { z * 1.6 } else { z };
    let side = 1. - z.abs() / x.hypot(z).max(1e-6);
    let (on, off) = (level * (1. + side) / 2., level * (1. - side) / 2.);
    if x < 0. { [on, off] } else { [off, on] }
}

impl Shore {
    // The disc has the ends of the line in metres and the eye in millimetres.
    fn level(&self, eye: Vec3) -> f32 {
        let (a, b, eye) = (Vec3::from(self.p1), Vec3::from(self.p2), eye * 1000.);
        let d = (eye - a).cross(eye - b).length() / a.distance(b).max(0.01);
        1. - ((d - self.near) / (self.far - self.near).max(0.01)).clamp(0., 1.)
    }
}

impl Role {
    // None: a sound that plays once keeps the volume of its start.
    fn gain(&self, ears: &Ears) -> Option<[f32; 2]> {
        let shore = |gain: f32, s: &Option<Shore>| gain * s.as_ref().map_or(1., |s| s.level(ears.eye));
        let gain = match self {
            Self::Centre { gain } => [*gain; 2],
            Self::Left { gain, shoreline } => [shore(*gain, shoreline), 0.],
            Self::Right { gain, shoreline } => [0., shore(*gain, shoreline)],
            Self::Point { near, far, position } => heard(ears, Vec3::from(*position), *near, *far),
            Self::FollowObject { near, far, node } => {
                (ears.place)(node).map_or([0.; 2], |at| heard(ears, at, *near, *far))
            }
            Self::Periodic { .. } | Self::HitCheer {} | Self::KoCheer {} => return None,
        };
        Some(if ears.replay { [0.; 2] } else { gain.map(|g| g * FULL) })
    }
}

fn clip(sound: &Sound) -> Result<Clip> {
    let bytes = sdk::file(&format!("assets/{}", sound.file)).with_context(|| format!("Missing {}", sound.file))?;
    let mut flac = claxon::FlacReader::new(bytes.as_slice())?;
    let info = flac.streaminfo();
    ensure!(info.channels == 1 && info.sample_rate > 0, "{} is not mono", sound.file);
    let full = sound.volume / (1u32 << (info.bits_per_sample - 1)) as f32;
    let samples = flac.samples().map(|s| Ok(s? as f32 * full)).collect::<Result<Vec<_>>>()?;
    ensure!(!samples.is_empty(), "{} is empty", sound.file);
    let rate = f64::from(info.sample_rate);
    let loop_at = sound.loop_start.map(|s| ((s * rate).round() as usize).min(samples.len() - 1));
    Ok(Clip::new(samples, rate, loop_at, sound.role.clone()))
}

impl Clip {
    fn new(samples: Vec<f32>, rate: f64, loop_at: Option<usize>, role: Role) -> Self {
        let left = if let Role::Periodic { first_s, .. } = role { (first_s * 60.) as u32 } else { 0 };
        Self { samples, rate, loop_at, role, left }
    }
}

impl Ambience {
    /// Starts the sounds of this arena, or stops all of them.
    pub fn enter(&mut self, file: &str, sounds: &[Sound]) -> Result<()> {
        if self.file != file {
            let clips = sounds.iter().map(clip).collect::<Result<_>>()?;
            *self = Self { file: file.into(), stream: std::mem::take(&mut self.stream), ..Self::of(clips) };
        }
        Ok(())
    }
    fn of(clips: Vec<Clip>) -> Self {
        let steady = clips.iter().enumerate().filter(|(_, c)| c.loop_at.is_some());
        let voices = steady.map(|(clip, _)| Voice { clip, at: 0., gain: [0.; 2], wait: 0 }).collect();
        Self { clips, voices, ..Default::default() }
    }

    /// One tick of all sounds.
    pub fn tick(&mut self, ears: &Ears, cheers: [bool; 2]) {
        if self.clips.is_empty() {
            return;
        }
        let samples = self.mix(ears, cheers, self.stream.rate, self.stream.wanted as usize);
        self.stream = sdk::stream(&samples);
    }

    /// Whether a hard hit or a knockout gets a cheer on this tick.
    pub fn cheers(&mut self, life: impl Iterator<Item = u8>, phase: Phase) -> [bool; 2] {
        self.wait = self.wait.saturating_sub(1);
        let life: Vec<_> = life.collect();
        let hard = |(old, new): (&u8, &u8)| {
            u32::from(old.saturating_sub(*new)) * BIG[1] >= BIG[0] * u32::from(LIFE) && *old > 0
        };
        let hit = self.life.len() == life.len() && self.life.iter().zip(&life).any(hard);
        let over = matches!(phase, Phase::Result(_)) && life.contains(&0);
        let knockout = over && !std::mem::replace(&mut self.cheered, over);
        self.cheered = over;
        self.life = life;
        let hit = hit && self.wait == 0;
        if hit {
            self.wait = WAIT;
        }
        [hit, knockout]
    }

    fn start(&mut self, ears: &Ears, [hit, knockout]: [bool; 2]) {
        for (clip, c) in self.clips.iter_mut().enumerate() {
            let cheer = match c.role {
                Role::Periodic { period_s, .. } => {
                    c.left = c.left.saturating_sub(1);
                    if c.left == 0 && !ears.replay {
                        c.left = (period_s * 60.) as u32;
                        self.voices.push(Voice { clip, at: 0., gain: [1.; 2], wait: 0 });
                    }
                    false
                }
                Role::HitCheer {} => hit,
                Role::KoCheer {} => knockout,
                _ => false,
            };
            if cheer {
                self.voices.push(Voice { clip, at: 0., gain: [1., 0.], wait: 0 });
                self.voices.push(Voice { clip, at: 0., gain: [0., 1.], wait: LATE });
            }
        }
    }

    // So many stereo frames at this rate.
    fn mix(&mut self, ears: &Ears, cheers: [bool; 2], rate: u32, frames: usize) -> Vec<f32> {
        self.start(ears, cheers);
        let mut out = vec![0f32; 2 * frames];
        let Self { clips, voices, .. } = self;
        voices.retain_mut(|v| {
            if v.wait > 0 {
                v.wait -= 1;
                return true;
            }
            let c = &clips[v.clip];
            let to = c.role.gain(ears).unwrap_or(v.gain);
            let (from, step) = (std::mem::replace(&mut v.gain, to), c.rate / f64::from(rate.max(1)));
            let end = c.samples.len();
            for (k, pair) in out.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                let i = v.at as usize;
                let Some(&a) = c.samples.get(i) else { return false };
                let next = if i + 1 < end { Some(i + 1) } else { c.loop_at };
                let b = next.and_then(|i| c.samples.get(i)).copied().unwrap_or(0.);
                let s = a + (b - a) * (v.at - i as f64) as f32;
                // The volume slides through the tick, so that nothing clicks.
                let t = (k + 1) as f32 / frames as f32;
                for (out, (from, to)) in pair.iter_mut().zip(from.iter().zip(to)) {
                    *out += s * (from + (to - from) * t);
                }
                v.at += step;
                if let Some(first) = c.loop_at.filter(|_| v.at >= end as f64) {
                    v.at = first as f64 + (v.at - end as f64) % (end - first) as f64;
                }
            }
            true
        });
        out.iter_mut().for_each(|s| *s = s.clamp(-1., 1.));
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ears(replay: bool) -> Ears<'static> {
        Ears { eye: Vec3::ZERO, forward: Vec3::NEG_Z, place: &|name| (name == "a").then_some(Vec3::X * 4.), replay }
    }
    fn one(role: Role, loop_at: Option<usize>) -> Ambience {
        Ambience::of(vec![Clip::new(vec![0.5; 100], 48_000., loop_at, role)])
    }
    fn near(got: [f32; 2], want: [f32; 2]) {
        assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-4), "{got:?} {want:?}");
    }

    #[test]
    fn a_sound_is_louder_nearby_and_on_its_side() {
        near(heard(&ears(false), Vec3::NEG_Z * 4., 5., 60.), [0.5, 0.5]);
        near(heard(&ears(false), Vec3::X * 4., 5., 60.), [0., 1.]);
        near(heard(&ears(false), Vec3::X * -32.5, 5., 60.), [0.5, 0.]);
        near(heard(&ears(false), Vec3::Z * 70., 5., 60.), [0., 0.]);
        let follow = |node: &str| Role::FollowObject { near: 5., far: 60., node: node.into() };
        near(follow("a").gain(&ears(false)).unwrap(), [0., FULL]);
        near(follow("b").gain(&ears(false)).unwrap(), [0., 0.]);
        // The Beach on the disc, from a place where its volume is known.
        let shore = r#"{"kind":"left","gain":1.0,"shoreline":{"p1":[9.573,0.4,-36.988],"p2":[-11.239,0.4,39.573],"near":6000.0,"far":30000.0}}"#;
        let beach = Ears { eye: Vec3::new(-4.173, 1.4, -18.558), ..ears(false) };
        let gain = serde_json::from_str::<Role>(shore).unwrap().gain(&beach).unwrap();
        near(gain.map(|g| (g / FULL * 100.).round()), [87., 0.]);
    }

    #[test]
    fn a_loop_goes_on_and_a_replay_is_silent() {
        let mut a = one(Role::Left { gain: 1., shoreline: None }, Some(40));
        a.mix(&ears(false), [false; 2], 48_000, 800);
        let on = a.mix(&ears(false), [false; 2], 48_000, 800);
        assert!(on.as_chunks::<2>().0.iter().all(|&p| p == [0.5 * FULL, 0.]));
        a.mix(&ears(true), [false; 2], 48_000, 800);
        assert!(a.mix(&ears(true), [false; 2], 48_000, 800).iter().all(|&s| s == 0.));
    }

    #[test]
    fn a_plane_comes_again_and_a_crowd_cheers_once() {
        let mut a = one(Role::Periodic { first_s: 0.05, period_s: 0.17 }, None);
        let loud: Vec<_> = (0..14).filter(|_| a.mix(&ears(false), [false; 2], 48_000, 100)[0] > 0.).collect();
        assert_eq!(loud, [2, 12]);
        let mut a = one(Role::HitCheer {}, None);
        let sides: Vec<_> =
            (0..8).map(|k| a.mix(&ears(false), [k == 0, false], 48_000, 100)).map(|m| [m[0] > 0., m[1] > 0.]).collect();
        assert_eq!((sides[0], sides[5]), ([true, false], [false, true]));
        assert_eq!(sides.as_flattened().iter().filter(|&&on| on).count(), 2);
    }

    #[test]
    fn only_hard_hits_and_knockouts_get_a_cheer() {
        let mut a = Ambience::default();
        let mut step = |life: [u8; 2], phase| a.cheers(life.into_iter(), phase);
        assert_eq!(step([144, 144], Phase::Play), [false; 2]);
        assert_eq!(step([144, 130], Phase::Play), [false; 2]);
        assert_eq!(step([144, 110], Phase::Play), [true, false]);
        // Another one right after it.
        assert_eq!(step([110, 110], Phase::Play), [false; 2]);
        for _ in 0..WAIT {
            step([110, 110], Phase::Play);
        }
        assert_eq!(step([110, 0], Phase::Result(9)), [true, true]);
        assert_eq!(step([110, 0], Phase::Result(8)), [false; 2]);
        assert_eq!(step([144, 144], Phase::Play), [false; 2]);
    }
}
