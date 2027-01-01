//! A fighter of this game in a match with those of others. The one they face is known here only by what a `View` says
//! of them, which the second player of the fight, a shadow, stands for.
use super::*;
use crate::{
    Catalog, Costume, arcade,
    audio::{EFFECT, VOICE, blow, cry, whoosh},
    book::{Cue, Wall},
    view::{
        BattlePose, Front, Model, Part, Picture, Poser, Wear, acting,
        cloth::{Playback, Sample},
        flashes::{Doing, Flashes, joints},
        flight::{Flight, alone},
        gaze,
    },
};
use anyhow::ensure;
use glam::{Mat4, Vec3, Vec3Swizzles};
use kumite_assets::console::formats::gltf_model::{ModelData, Vertex as Corner};
use ok_pak_common::{
    input::Pad,
    rig::{Joint, Rig},
    versus::{Attack, Contact, Grab, Impulse, Level, Phase as Stage, Sweep, View},
};

/// The skeleton is in millimetres.
const UNIT: f32 = 0.001;
/// Of a fist and a foot: with the other's body it is about as far as this game's own blows go past them.
const FIST: f32 = 0.2;
/// The joints of the body, which come first, with what of them can be hit.
const FLESH: [(usize, f32); 15] = [
    (0, 0.2),
    (3, 0.2),
    (5, 0.15),
    (6, 0.14),
    (8, 0.1),
    (9, 0.08),
    (10, 0.08),
    (12, 0.1),
    (13, 0.08),
    (14, 0.08),
    (16, 0.09),
    (17, 0.08),
    (19, 0.09),
    (20, 0.08),
    (4, 0.18),
];
const HEAD: usize = 6;
const NAMED: usize = 23;
/// The clip of somebody who lies on their back.
const LYING: u16 = 0x81eb;
/// Somebody hit in the air tumbles.
const TUMBLE: u16 = 0x8140;

/// How far a blow of another game sends them: what most of this game's own do.
const HURT: [i16; 8] = [200, 200, 100, 100, 50, 40, 20, 20];
const BLOCK: [i16; 5] = [200, 200, 100, 30, 20];
const LAUNCH: [i16; 4] = [160, 80, 40, 20];
const THROWN: [i16; 4] = [300, 200, 100, 50];

/// Of the arenas without walls, metres.
const ENDLESS: f32 = 9.;

/// A sound of this game's and how loud it is, 1 being as it was recorded.
pub type Call = (String, f32);
type Read<'a> = &'a dyn Fn(&str) -> Result<Vec<u8>>;

struct Data {
    who: usize,
    /// Without its vertices.
    model: ModelData,
    costume: Costume,
    /// The joints that move something, among those of the model.
    skin: Vec<usize>,
    /// Of each, its place at rest, and back.
    bind: Vec<Mat4>,
    rest: Vec<Mat4>,
    /// For every joint of the model the one of `skin` that carries it: itself, or the next above.
    carrier: Vec<usize>,
    rig: Rig,
    /// A strike of the own for each level, which stands for one of another game.
    strikes: [Option<u16>; 3],
    /// How they enter and how they win, with what the face and the hands do.
    clips: [Option<(arcade::Clip, Vec<u8>)>; 2],
    lines: Vec<String>,
    /// What blows and moves show, of everybody.
    flashes: crate::book::Flashes,
}

/// What is in the air around a guest, kept by whoever draws them.
#[derive(Default)]
pub struct Air(Flashes);

#[derive(Clone)]
pub struct Guest {
    data: Arc<Data>,
    /// The guest, and the shadow of whom they face.
    fight: Fight,
    health: i32,
    /// Of the one in a throw.
    victim: i32,
    floor: f32,
    cpu: bool,
    rival: rival::Rival,
    /// Another's way out of a throw is pressed already.
    held: bool,
    /// The clip they pose in is that of their entrance.
    enters: bool,
    shot: Option<acting::Shot>,
    posers: [Poser; 2],
    /// The skin as it is shown over a floor at zero, of the guest, and of the shadow while they throw it.
    shown: [Vec<Mat4>; 2],
    /// Where the joints were a tick ago.
    previous: Vec<Vec3>,
    calls: Vec<Call>,
}

/// Hair, ribbons and cloth of a guest whom another game's motion moves, kept by whoever draws them.
pub struct Hair {
    poser: Poser,
    tick: u32,
    /// The fight's tick and the pose of the last picture.
    last: (u32, Vec<Mat4>),
}

/// A mesh with one picture.
pub struct Skin {
    /// Index of its picture.
    pub image: usize,
    pub vertices: Vec<kumite_sdk::scene::Vertex>,
    /// The joints that move each vertex, and how much.
    pub joints: Vec<([u32; 4], [f32; 4])>,
    pub indices: Vec<u32>,
}
/// What to draw of a fighter.
pub struct Look {
    pub skins: Vec<Skin>,
    pub pictures: Vec<Picture>,
}

fn points(damage: u8) -> i32 {
    i32::from(damage) * 10000 / i32::from(LIFE)
}
/// Of 10000, for this game: nobody stands with none.
fn life(health: i32) -> u8 {
    ((health.max(0) * i32::from(LIFE) + 9999) / 10000) as u8
}
fn world(v: Vec2, y: f32) -> Vec3 {
    Vec3::new(v.x, y, v.y)
}
/// The ground an entrance is recorded on, for who enters at `pos`.
fn stage(pos: Vec2, facing: Vec2) -> Mat4 {
    Mat4::from_translation(world(pos, 0.)) * Mat4::from_rotation_y(facing.x.atan2(facing.y))
}
fn flat(v: Vec3) -> Vec2 {
    v.xz().normalize_or(Vec2::X)
}
fn read(p: Pad) -> u16 {
    let ways = [(p.up, UP), (p.down, DOWN), (p.left, LEFT), (p.right, RIGHT)];
    ways.into_iter().fold(u16::from(p.buttons & 15), |all, (on, bit)| if on { all | bit } else { all })
}

/// The fighters of the disc look along +Z at rest, their left at +X.
fn kind(joint: usize) -> Option<Joint> {
    use Joint::*;
    Some(match joint {
        4 => Hips,
        0 => Waist,
        3 => Chest,
        6 => Head,
        7 => CollarL,
        8 => ArmL,
        9 => ElbowL,
        10 => HandL,
        11 => CollarR,
        12 => ArmR,
        13 => ElbowR,
        14 => HandR,
        15 => ThighL,
        16 => KneeL,
        17 => FootL,
        21 => ToeL,
        18 => ThighR,
        19 => KneeR,
        20 => FootR,
        22 => ToeR,
        _ => return None,
    })
}

impl Catalog {
    /// Everybody's name, and how many costumes they have.
    pub fn people(&self) -> impl Iterator<Item = (&str, usize)> {
        self.roster.iter().map(|p| (p.name.as_str(), p.count))
    }
    /// Their names and files. The last on the disc has nothing in it.
    pub fn arenas(&self) -> impl Iterator<Item = (&str, &str)> {
        self.stages.iter().filter(|s| s.name != "Empty").map(|s| (s.name.as_str(), s.file.as_str()))
    }
    /// The edge of an arena, and what stands there, whole.
    pub fn arena(&self, read: Read<'_>, arena: usize) -> Result<(Ring, Model)> {
        let mut combat = postcard::from_bytes::<Combat>(&read("t5/combat.t5")?)?;
        ensure!(arena < combat.arenas.len() && arena < combat.props.len(), "no such arena");
        let file = &self.stages.get(arena).context("no such arena")?.file;
        let mut model = Model::parse(read(file)?, file, false, None, &combat.props[arena], &[])?;
        model.parts.retain(|p| Wear::default().shows(p.state));
        Ok((Ring { walls: combat.arenas.swap_remove(arena), ahead: opening(arena) }, model))
    }
    /// The song of an arena, and where it starts again.
    pub fn song(&self, arena: usize) -> Option<(&str, f64)> {
        let id = *crate::TRACK.get(arena)?;
        let song = self.music.iter().find(|s| s.id == id)?;
        Some((&song.file, song.loop_start.unwrap_or_default()))
    }
    fn costume(&self, who: usize, costume: usize) -> Result<&crate::Costume> {
        let person = self.roster.get(who).filter(|p| costume < p.count).context("No such costume")?;
        Ok(&self.fighters[person.first + costume])
    }
    pub fn portrait(&self, who: usize, costume: usize) -> Option<&str> {
        // Nobody picks Jinpachi there, so his face is another picture.
        Some(self.costume(who, costume).ok()?.portrait.as_deref().unwrap_or("t5/textures/0082_42.png"))
    }
}

/// The edge of an arena. A round starts at its middle, with the second player along `ahead`.
#[derive(Clone)]
pub struct Ring {
    walls: Vec<Wall>,
    pub ahead: Vec2,
}
impl Ring {
    /// The nearest place to stand at. Six arenas go on without end, but not what is built around their middle.
    pub fn keep(&self, at: Vec2) -> Vec2 {
        if self.walls.is_empty() { at.clamp_length_max(ENDLESS) } else { at + wall_shift(&[at], &self.walls) }
    }
    /// What the lens at `eye` leaves out of the picture of `mid`, once it is behind a wall.
    pub fn front(&self, eye: Vec2, mid: Vec2, cove: bool) -> Front {
        let (d, toward) = ((eye - mid).length(), (eye - mid).normalize_or(Vec2::Y));
        let exit = self.exit(mid, toward);
        // The long side walls of the Cove stand until the lens is at them.
        let limit = if cove { (exit - 2.4).max(0.) } else { 0. };
        Front { mid, toward, open: (d > exit).then_some(limit) }
    }
    fn exit(&self, mid: Vec2, toward: Vec2) -> f32 {
        let ways = self.walls.iter().filter_map(|w| {
            let n = Vec2::from(w.normal);
            let outward = -toward.dot(n);
            (outward > 0.001).then(|| (mid - Vec2::from(w.a)).dot(n) / outward)
        });
        ways.fold(if self.walls.is_empty() { ENDLESS } else { f32::INFINITY }, f32::min)
    }
}

impl Data {
    fn new(
        catalog: &Catalog,
        read: Read<'_>,
        (who, costume): (usize, usize),
        book: &Book,
        flashes: crate::book::Flashes,
    ) -> Result<(Self, Look)> {
        let costume = catalog.costume(who, costume)?;
        let mut m = Model::parse(read(&costume.file)?, &costume.file, true, None, &[], &[])?;
        let corners = std::mem::take(&mut m.data.vertices);
        // Two costumes have more joints than another pak can draw, and some move nothing.
        let mut used = vec![false; m.data.joints.len()];
        used.get_mut(..NAMED).context("Incomplete skeleton")?.fill(true);
        for v in &corners {
            for (j, _) in v.joints.iter().zip(v.weights).filter(|(_, w)| *w > 0.) {
                *used.get_mut(*j as usize).context("joint outside the skeleton")? = true;
            }
        }
        let skin: Vec<usize> = (0..used.len()).filter(|i| used[*i]).collect();
        let slot = |joint: u32| skin.binary_search(&(joint as usize)).unwrap_or(0) as u32;
        let skins = m.parts.drain(..).map(|p: Part| {
            let on = |c: &Corner| (c.joints.map(slot), c.weights);
            let joints = p.source.iter().map(|i| on(&corners[*i])).collect();
            Skin { image: p.image, vertices: p.vertices, joints, indices: p.indices }
        });
        let look = Look { skins: skins.collect(), pictures: std::mem::take(&mut m.pictures) };
        let model = std::mem::replace(&mut m.data, ModelData::empty());
        let above = |joint: usize| {
            let mut node = model.nodes[model.joints[joint]].parent;
            while let Some(n) = node {
                if let Some(i) = skin.iter().position(|j| model.joints[*j] == n) {
                    return Some(i);
                }
                node = model.nodes[n].parent;
            }
            None
        };
        let rest: Vec<Mat4> = skin.iter().map(|j| model.inverse_bind[*j]).collect();
        let bind: Vec<Mat4> = rest.iter().map(Mat4::inverse).collect();
        let plain = |m: &Mat4| {
            let (_, turn, at) = m.to_scale_rotation_translation();
            Mat4::from_rotation_translation(turn, at * UNIT)
        };
        let parents = skin.iter().map(|j| above(*j)).collect();
        let carrier = (0..used.len()).map(|j| skin.binary_search(&j).ok().or_else(|| above(j)).unwrap_or(0)).collect();
        let kinds = skin.iter().map(|j| kind(*j)).collect();
        let rig = Rig::new(bind.iter().map(plain).collect(), parents, kinds, UNIT, None);
        let level = |n: u8| book.strikes.iter().find(|(_, m)| m.first > 0 && m.level == n).map(|(id, _)| *id);
        let scenes = catalog.arcade.scenes.get(who);
        let clip = |list: &[arcade::Clip]| {
            let found = list.iter().find(|c| c.partner.is_none()).zip(scenes.and_then(|s| s.acting.as_ref()));
            found.map(|(clip, bank)| anyhow::Ok((clip.clone(), read(&bank.file)?))).transpose()
        };
        let clips = match scenes {
            Some(s) => {
                // (the disc has some for each, and only in a few of them they speak: here one is seen)
                let (said, rest) = s.intro.iter().cloned().partition::<Vec<_>, _>(|c| !c.voice.is_empty());
                [clip(&[said, rest].concat())?, clip(&s.victory)?]
            }
            None => [None, None],
        };
        let lines = catalog.arcade.speech.get(who).into_iter().flatten().map(|l| l.file.clone()).collect();
        let strikes = [level(5), level(2), level(1)];
        Ok((
            Self {
                who,
                model,
                costume: costume.clone(),
                skin,
                bind,
                rest,
                carrier,
                rig,
                strikes,
                clips,
                lines,
                flashes,
            },
            look,
        ))
    }
}

impl Guest {
    /// The guest and what to draw. `read`: a file of the pak that `convert` made. `who` counts through `people`.
    pub fn load(catalog: &Catalog, read: Read<'_>, who: usize, costume: usize) -> Result<(Self, Look)> {
        let book: Book = postcard::from_bytes(&read(&format!("t5/books/{who:02}.t5"))?)?;
        let Combat { common, flashes, .. } = postcard::from_bytes(&read("t5/combat.t5")?)?;
        let (data, look) = Data::new(catalog, read, (who, costume), &book, flashes)?;
        // Both go by the guest's own book. The other game's arena holds them, so here the walls are far away: without
        // any, a fight goes back to the middle by itself.
        let mut fighters: Vec<Book> = std::iter::repeat_with(Book::default).take(who).collect();
        fighters.push(book);
        let far = |n: Vec2| Wall { a: (n * -1e4).into(), b: (n * -1e4 + n.perp()).into(), normal: n.into() };
        let combat = Combat {
            fighters,
            arenas: vec![[Vec2::X, Vec2::Y, -Vec2::X, -Vec2::Y].map(far).into()],
            common,
            ..Combat::default()
        };
        let mut fight = Fight::new(Mode::Versus, [who; 2], Arc::new(combat), 0);
        fight.phase = Phase::Play;
        fight.difficulty = 2;
        let mut guest = Self {
            data: Arc::new(data),
            fight,
            health: 10000,
            victim: 10000,
            floor: 0.,
            cpu: false,
            rival: Default::default(),
            held: false,
            enters: false,
            shot: None,
            posers: Default::default(),
            shown: Default::default(),
            previous: vec![],
            calls: vec![],
        };
        guest.reset(Vec3::ZERO, Vec3::X);
        ensure!(!guest.shown[0].is_empty(), "{} cannot stand", catalog.roster[who].name);
        Ok((guest, look))
    }

    pub fn rig(&self) -> Rig {
        self.data.rig.clone()
    }
    pub fn inverse_bind(&self) -> impl Iterator<Item = &Mat4> {
        self.data.rest.iter()
    }
    fn me(&self) -> &Player {
        &self.fight.players[0]
    }
    fn strike(&self) -> Option<(u16, &Strike)> {
        let Action::Attack(id) = self.me().action else { return None };
        Some((id, self.fight.book(0).strikes.get(&id)?))
    }
    pub fn position(&self) -> Vec3 {
        world(self.me().pos, self.floor)
    }
    pub fn motion(&self) -> String {
        format!("t5_{:04x}", self.me().motion(self.fight.book(0)).0)
    }
    pub fn checksum(&self) -> u64 {
        use std::hash::{Hash, Hasher};
        let mut h = std::hash::DefaultHasher::new();
        (self.fight.ticks, self.health, self.victim, self.fight.seed).hash(&mut h);
        for p in &self.fight.players {
            (p.pos.x.to_bits(), p.pos.y.to_bits(), p.frame).hash(&mut h);
            p.slot(self.fight.book(0)).hash(&mut h);
        }
        h.finish()
    }
    pub fn set_cpu(&mut self, on: bool) {
        // Two of them in one match do not think alike.
        if on && !self.cpu {
            self.fight.seed = 9029 ^ (self.me().pos.x * 1000.) as i32 as u32;
            self.rival = rival::Rival::new(self.fight.seed);
        }
        self.cpu = on;
    }
    /// They stand and may do as they please.
    pub fn free(&self) -> bool {
        use Action::*;
        let still = matches!(self.me().action, Idle | Approach(_) | Step(_) | SideWalk(_) | CrouchWalk | Block(_));
        self.health > 0 && self.fight.pair.is_none() && still
    }
    pub fn shift(&mut self, d: Vec3) {
        let by = d.with_y(0.);
        self.fight.players.iter_mut().for_each(|p| p.pos += d.xz());
        self.shown.iter_mut().flatten().for_each(|m| m.w_axis += by.extend(0.));
        self.posers.iter_mut().for_each(|p| p.shift(by));
        self.previous.iter_mut().for_each(|p| *p += by);
        self.floor += d.y;
    }
    pub fn set_floor(&mut self, y: f32) {
        self.floor = y;
    }

    pub fn pose(&mut self, at: Vec3, forward: Vec3) {
        let ahead = flat(forward);
        let who = self.data.who;
        let f = &mut self.fight;
        for (p, pos) in f.players.iter_mut().zip([at.xz(), at.xz() + ahead * 2.]) {
            *p = Player { hp: p.hp, ..Player::new(who, pos) };
        }
        (f.players[0].locked, f.players[1].locked) = (ahead, -ahead);
        (f.pair, f.settle, f.previous, f.think) = (None, None, [0; 2], [0; 2]);
        self.floor = at.y;
        (self.posers, self.previous, self.shot) = Default::default();
        self.calls.clear();
        self.settle(None);
    }
    /// How long it takes, in ticks.
    pub fn win(&mut self, at: Vec3, forward: Vec3) -> u32 {
        self.show(at, forward, false) + 30
    }
    /// The same before the first round; 0: they have no entrance.
    pub fn enter(&mut self, at: Vec3, forward: Vec3) -> u32 {
        if self.data.clips[0].is_none() {
            self.pose(at, forward);
            return 0;
        }
        self.show(at, forward, true)
    }
    /// The disc's camera of the entrance that goes on: from where, to where, and how wide up and down.
    pub fn shot(&self) -> Option<(Vec3, Vec3, f32)> {
        let (shot, p) = (self.shot?, self.me());
        let place = Mat4::from_translation(Vec3::Y * self.floor) * stage(p.pos, p.facing(self.fight.axis()));
        Some((place.transform_point3(shot.eye), place.transform_point3(shot.target), shot.fov))
    }
    fn clip<'a>(&self, data: &'a Data) -> Option<&'a (arcade::Clip, Vec<u8>)> {
        data.clips[usize::from(!self.enters)].as_ref()
    }
    fn show(&mut self, at: Vec3, forward: Vec3, enters: bool) -> u32 {
        self.pose(at, forward);
        self.enters = enters;
        self.fight.impact = None;
        self.fight.players[0].set(Action::Win);
        self.posers = Default::default();
        self.settle(None);
        self.clip(&self.data).map_or(120, |(clip, _)| u32::from(clip.frames))
    }
    pub fn reset(&mut self, at: Vec3, other: Vec3) {
        self.health = 10000;
        self.fight.players.iter_mut().for_each(|p| p.hp = LIFE);
        (self.fight.ticks, self.fight.impact) = (0, None);
        self.pose(at, other - at);
    }

    /// Takes the picture of this tick. `foe`: the other's head, over a floor at zero.
    fn settle(&mut self, foe: Option<Vec3>) {
        let held = self.fight.pair.is_some() || self.victim_lies();
        if !held {
            self.posers[1] = Poser::default();
        }
        for i in 0..if held { 2 } else { 1 } {
            // What the converter made is checked where it is read: the last picture stays if one is missing.
            if let Ok(bones) = self.picture(i, foe) {
                self.shown[i] = bones;
            }
        }
        if self.previous.is_empty() {
            self.previous = self.joints();
        }
    }
    fn victim_lies(&self) -> bool {
        matches!(self.fight.players[1].action, Action::Ground(Landing::Throw(_)))
    }
    fn picture(&mut self, i: usize, foe: Option<Vec3>) -> Result<Vec<Mat4>> {
        let clip = self.clip(&self.data);
        let (d, f, poser) = (&*self.data, &self.fight, &mut self.posers[i]);
        let p = &f.players[i];
        let mut shown = f.posed(i)?;
        let mut face = acting::Acting::default();
        if p.action == Action::Win
            && let Some((clip, bank)) = clip
        {
            // They stay as they end.
            shown.slot = clip.slot;
            shown.frame = shown.frame.min(clip.frames.saturating_sub(1));
            face = acting::Acting::sample(bank, clip, shown.frame)?;
            // The match has its own camera for a victory. That of an entrance sees them where the clip takes them.
            let shot = face.shot.take().filter(|_| self.enters);
            if i == 0 {
                self.shot = shot;
            }
        }
        let Posed { slot, frame, looped, receiving, facing, victim } = shown;
        let pose = BattlePose { slot, frame, looped, receiving, victim, acting: &face, copied: None };
        let bones = poser.battle(&d.model, f.book(i), &f.data.common, pose)?;
        let mut bones = match self.shot {
            Some(_) if i == 0 => {
                let place = stage(p.pos, facing);
                bones.into_iter().map(|b| place * b).collect()
            }
            _ => poser.place(&d.model, bones, p.pos, facing)?,
        };
        if i == 0 {
            let sample = Sample { tick: f.ticks, slot, frame, cinematic: false };
            let own = if f.pair.is_none() { gaze::Head::read(&d.model, &bones) } else { None };
            poser.gaze.apply(&d.model, &mut bones, gaze::aim(p, own, foe), sample, Playback::Live);
            poser.drape(&d.model, &d.costume, &mut bones, sample, Playback::Live)?;
        }
        Ok(d.skin.iter().map(|j| bones[*j]).collect())
    }
    /// Where the joints of the body are, over a floor at zero.
    fn joints(&self) -> Vec<Vec3> {
        self.shown[0].iter().zip(&self.data.bind).take(NAMED).map(|(m, b)| (*m * *b).w_axis.truncate()).collect()
    }
    fn pose_of(&self, i: usize) -> Vec<Mat4> {
        let up = Mat4::from_translation(Vec3::Y * self.floor);
        self.shown[i].iter().zip(&self.data.bind).map(|(m, b)| up * *m * *b).collect()
    }
    pub fn matrices(&self) -> Vec<Mat4> {
        self.pose_of(0)
    }
    pub fn partner_pose(&self) -> Vec<Mat4> {
        self.pose_of(1)
    }
    /// Hangs hair, ribbons and cloth on a `pose` that is not the guest's own, a tick on whenever it or the fight has changed.
    /// `hair`: none until then, when they go on from where they were.
    pub fn drape(&self, hair: &mut Option<Hair>, pose: &mut [Mat4]) -> Result<()> {
        let d = &*self.data;
        let hair = hair.get_or_insert_with(|| Hair {
            poser: self.posers[0].clone(),
            tick: self.fight.ticks,
            last: (0, vec![]),
        });
        // (while they are held the fight stands still, and who lies still does not move)
        if hair.last.0 != self.fight.ticks || hair.last.1 != pose {
            (hair.last, hair.tick) = ((self.fight.ticks, pose.to_vec()), hair.tick.wrapping_add(1));
        }
        let down = Mat4::from_translation(Vec3::NEG_Y * self.floor);
        let mut bones: Vec<Mat4> = d.carrier.iter().map(|&i| down * pose[i] * d.rest[i]).collect();
        let sample = Sample { tick: hair.tick, slot: 0, frame: 0, cinematic: false };
        hair.poser.drape(&d.model, &d.costume, &mut bones, sample, Playback::Live)?;
        let up = Mat4::from_translation(Vec3::Y * self.floor);
        for ((m, j), bind) in pose.iter_mut().zip(&d.skin).zip(&d.bind) {
            *m = up * bones[*j] * *bind;
        }
        Ok(())
    }
    fn head(&self, i: usize) -> Option<Vec3> {
        let head = *self.shown[i].get(HEAD)? * *self.data.bind.get(HEAD)?;
        Some(head.w_axis.truncate() + Vec3::Y * self.floor)
    }

    /// Makes no sound, for whoever does not step now.
    pub fn hush(&mut self) {
        self.calls.clear();
    }
    pub fn calls(&self) -> &[Call] {
        &self.calls
    }
    /// The last blow, above their floor.
    pub fn impact(&self) -> Option<Impact> {
        self.fight.impact
    }
    /// Whether `flight` ever shows anything.
    pub fn breathes_fire(&self) -> bool {
        self.fight.book(0).strikes.values().any(|m| m.flight == crate::book::FIREBALL)
    }
    /// The files of the pictures that `effects` uses, by their numbers, and how often a picture's light times its
    /// alpha is added, in the picture already: 0 covers what is behind.
    pub fn effect_sheets(&self) -> Vec<(u32, &str, u8)> {
        Flashes::sheets(&self.data.flashes, &[self.data.who])
            .into_iter()
            .map(|(n, (file, times))| (n, file.as_str(), times))
            .collect()
    }
    /// What their blows and moves show, as triangles: the number of the picture and whether its light is added.
    pub fn effects(&self, air: &mut Air, eye: Vec3, target: Vec3) -> Vec<(u32, bool, Vec<kumite_sdk::scene::Vertex>)> {
        let (d, f, p) = (&*self.data, &self.fight, self.me());
        // (what belongs to whom they face is not here)
        let who = [d.who, usize::MAX];
        let doing = match f.pair {
            Some(pair) => Some(Doing::held(&f.book(0).throws[pair.hand], pair.hand, pair.frame, 0, who)),
            None if p.action == Action::Win => self.clip(d).map(|(clip, _)| Doing::acts(clip, p.frame, 0, who)),
            None => Doing::of(p, f.book(0), f.book(0), who),
        };
        let all = &d.flashes;
        air.0.lit = true;
        air.0.turn(f.ticks, p.pos);
        air.0.watch(all, 0, doing, &joints(&d.model, &self.bones()), p.facing(f.axis()));
        air.0.struck(all, f.impact, 0.);
        let up = Vec3::Y * self.floor;
        let mut lists = air.0.lists(all, eye - up, target - up);
        lists.values_mut().flat_map(|l| &mut l.1).for_each(|v| v.pos[1] += self.floor);
        lists.into_iter().map(|(n, (added, list))| (n, added, list)).collect()
    }
    /// Of the whole model as it is shown, over a floor at zero.
    fn bones(&self) -> Vec<Mat4> {
        self.data.carrier.iter().map(|&i| *self.shown[0].get(i).unwrap_or(&Mat4::IDENTITY)).collect()
    }
    /// The fire that leaves them now, which kind it is (`view::flight_picture`) and where it is seen.
    pub fn flight(&self, eye: Vec3, target: Vec3) -> Option<(u8, Vec<kumite_sdk::scene::Vertex>)> {
        let (d, f, p) = (&*self.data, &self.fight, self.me());
        let (axis, gap) = (p.facing(f.axis()), p.pos.distance(f.players[1].pos));
        let flight = Flight::from(p, f.book(0), gaze::Head::read(&d.model, &self.bones())?, axis, gap)?;
        let up = Vec3::Y * self.floor;
        let mut all = alone(&flight, eye - up, target - up);
        all.iter_mut().for_each(|v| v.pos[1] += self.floor);
        (!all.is_empty()).then_some((flight.kind, all))
    }
    pub fn floor(&self) -> f32 {
        self.floor
    }
    fn call(&mut self, bank: usize, (slot, volume): (usize, f32)) {
        self.calls.push((format!("t5/effects/{bank:02}_{slot:02}"), volume));
    }
    fn cue(&mut self, cue: Cue) {
        match cue {
            Cue::Voice(slot) => self.call(self.data.who, (usize::from(slot), VOICE)),
            Cue::Beam => self.call(self.data.who, (crate::book::BEAM.into(), VOICE)),
            Cue::Effect(slot) => self.call(35, (usize::from(slot), EFFECT)),
        }
    }

    /// The shadow does as the other does.
    fn mirror(&mut self, other: &View, axis: Vec3) {
        let f = &mut self.fight;
        let near = other.windup.as_ref().map(|w| (&w.0, w.1)).or(other.attack.as_ref().map(|a| (a, 0)));
        // A strike of its own at that height stands for theirs.
        let strike = near.and_then(|(a, soon)| {
            let id = self.data.strikes[height(a.level)]?;
            Some((Action::Attack(id), f.book(1).strikes[&id].first.saturating_sub(soon as u16)))
        });
        let (action, frame) = match strike {
            _ if other.down => (Action::Ground(Landing::Hit(LYING)), 0),
            Some(strike) => strike,
            _ if other.crouch => (Action::Block(true), 0),
            _ => (Action::Idle, 0),
        };
        let s = &mut f.players[1];
        (s.action, s.frame, s.connected) = (action, frame, false);
        (s.pos, s.locked, s.hp) = (other.position.xz(), flat(other.forward), life(other.health));
        f.swapped = (f.players[1].pos - f.players[0].pos).dot(axis.xz()) < 0.;
    }

    pub fn step(&mut self, pad: Pad, other: &View, axis: Vec3, phase: Stage) {
        self.previous = self.joints();
        self.calls.clear();
        self.age();
        if self.me().action == Action::Win {
            self.celebrate();
            return;
        }
        self.mirror(other, axis);
        let bits = match phase == Stage::Fight && self.health > 0 {
            false => 0,
            true if self.cpu => self.rival.pad(&self.fight, other).unwrap_or_else(|| self.fight.ai(0)),
            true => read(pad),
        };
        let f = &mut self.fight;
        let press = bits & !f.previous[0];
        f.previous[0] = bits;
        let before = (f.players[0].action, f.players[0].frame);
        // Who has no health left stays where they fall.
        let fallen = match before {
            (Action::Stun(_, end, true), at) => at >= end,
            (Action::Ground(_) | Action::Down, _) => true,
            _ => false,
        };
        if self.health > 0 || !fallen {
            let (prior, side) = (f.players, f.side(0));
            f.players[0].queue(bits, press, side, false);
            f.step(0, bits, press, &prior, f.axis());
        }
        let now = self.me();
        if (now.action, now.frame) != before {
            self.hear(before.0);
        }
        let head = other.head.unwrap_or(other.position + Vec3::Y * 1.6);
        self.settle(Some(head - Vec3::Y * self.floor));
    }
    fn age(&mut self) {
        let f = &mut self.fight;
        f.ticks = f.ticks.wrapping_add(1);
        f.impact = f.impact.map(|h| Impact { age: h.age + 1, ..h }).filter(|h| h.age < if h.blocked { 15 } else { 26 });
    }
    fn celebrate(&mut self) {
        self.fight.players[0].frame += 1;
        let data = Arc::clone(&self.data);
        if let Some((clip, _)) = self.clip(&data) {
            let now = self.me().frame;
            // (what is heard with the first picture is heard a tick later)
            for (_, cue) in clip.cues.iter().filter(|c| c.0.max(1) == now) {
                self.cue(*cue);
            }
            let said = clip.voice.iter().filter(|v| v.0.max(1) == now).filter_map(|v| data.lines.get(v.1));
            // (without what the file ends with, as the effects)
            self.calls.extend(said.filter_map(|l| Some((l.strip_suffix(".flac")?.to_owned(), 0.74))));
        }
        self.settle(None);
    }
    /// What a strike sounds like as it goes on.
    fn hear(&mut self, before: Action) {
        let now = *self.me();
        let Some((_, m)) = self.strike() else { return };
        let due = |at: u16| at == now.frame || (at == 0 && now.frame == 1 && before != now.action);
        let cues: Vec<Cue> = m.cues.iter().filter(|c| due(c.0)).map(|c| c.1).collect();
        let miss = (m.first > 0 && now.frame == m.first).then(|| whoosh(m));
        cues.into_iter().for_each(|c| self.cue(c));
        miss.into_iter().for_each(|c| self.call(35, c));
    }

    /// The joints of the leg or the arm that strikes.
    fn limb(m: &Strike) -> std::ops::Range<usize> {
        match m.limbs[0] {
            8 => 8..11,
            12 => 12..15,
            16 => 16..18,
            20 => 19..21,
            _ => 0..0,
        }
    }
    /// What others bump into: without the arms, and without the leg that strikes.
    pub fn body(&self) -> Vec<Sweep> {
        let out = self.strike().filter(|(_, m)| m.first > 0).map_or(0..0, |(_, m)| Self::limb(m));
        let solid = FLESH.into_iter().filter(|(j, _)| !(8..15).contains(j) && !out.contains(j));
        let now = self.joints();
        let up = Vec3::Y * self.floor;
        solid.map(|(j, radius)| Sweep { from: now[j] + up, to: now[j] + up, radius }).collect()
    }
    fn hurt(&self) -> Vec<Sweep> {
        let (now, up) = (self.joints(), Vec3::Y * self.floor);
        let ball = |(j, radius): (usize, f32)| Sweep { from: self.previous[j] + up, to: now[j] + up, radius };
        FLESH.into_iter().map(ball).collect()
    }

    /// The way of the fist or the foot since the last tick, and from the middle of the body.
    fn reach(&self, m: &Strike) -> Vec<Sweep> {
        let p = self.me();
        let ahead = p.aim.unwrap_or(p.locked);
        let at = |sample: usize| {
            let [x, y, z] = m.contacts.get(sample).or(m.contacts.last())?.map(|v| f32::from(v) * UNIT);
            // Some have no limb: the body itself is what hits.
            let (x, y, z) = if z < 0.25 { (x, if m.level == 1 { 0.45 } else { y.max(0.9) }, 0.75) } else { (x, y, z) };
            Some(world(p.pos + ahead * z - ahead.perp() * x, y + self.floor))
        };
        let sample = usize::from(p.frame - m.first);
        let (Some(from), Some(to)) = (at(sample), at(sample + 1)) else { return vec![] };
        let middle = world(p.pos, to.y);
        [from, middle].map(|from| Sweep { from, to, radius: FIST }).to_vec()
    }
    /// What a reaction of this game does to somebody of another.
    fn effect(&self, r: &Reaction) -> (u32, Impulse) {
        let clip = self.fight.book(0).reactions.get(&r.motion);
        let ticks = if r.frames == 0 {
            clip.map_or(if r.knockdown { 50 } else { 16 }, |c| c.travel.len() as u16)
        } else {
            r.frames
        };
        let slide = |t: usize| if t < usize::from(r.slide.0) { r.slide.1 } else { 0 };
        let step = |t: usize| f32::from(r.push.get(t).copied().unwrap_or(0) + slide(t)) * UNIT;
        let steps = || (0..usize::from(ticks)).map(step);
        (u32::from(ticks), Impulse { speed: steps().fold(0., f32::max), travel: steps().sum::<f32>().max(0.) })
    }
    /// What this blow does, by this game's own reactions.
    fn attack(&self, m: &Strike, volumes: Vec<Sweep>) -> Attack {
        let f = &self.fight;
        let gap = f.players[0].pos.distance(f.players[1].pos);
        let clean = m.clean.as_ref().filter(|c| gap <= f32::from(c.distance) * UNIT);
        let (hit, damage) = clean.map_or((&m.hit, m.damage), |c| (&c.hit, c.damage));
        let counter = if clean.is_none() && m.counter.motion != 0 { &m.counter } else { hit };
        let hurt = if clean.is_none() { damage.saturating_add(damage / 5) } else { damage };
        let [(stun, a), (counter_stun, b), (guard_stun, c)] = [hit, counter, &m.guard].map(|r| self.effect(r));
        let hips = |r: &Reaction| {
            let up = f.book(0).reactions.get(&r.motion)?.heights.iter().max()?;
            Some((f32::from(*up) / 1040. - 1.).max(0.))
        };
        Attack {
            name: self.motion(),
            level: match m.level {
                1 => Level::Low,
                // Guarded in any way. The strong ones go over who crouches.
                4 if m.damage <= 10 => Level::SpecialLow,
                4 | 5 => Level::High,
                _ => Level::Mid,
            },
            damage: points(damage),
            native_damage: damage.into(),
            impulses: Some([a, b, c]),
            turn: None,
            limb: m.limbs[0].into(),
            kick: Some(matches!(m.limbs[0], 16 | 20)),
            stun,
            knockdown: hit.knockdown,
            counter_knockdown: counter.knockdown,
            rise: hit.knockdown.then(|| hips(hit)).flatten(),
            counter_stun,
            guard_stun,
            counter_damage: points(hurt),
            unblockable: m.level == 7,
            volumes,
        }
    }

    pub fn view(&self) -> View {
        use Action::*;
        let (p, f) = (self.me(), &self.fight);
        let air = p.airborne(f.book(1));
        let strike = self.strike().map(|s| s.1).filter(|m| m.first > 0 && !p.connected);
        let out = strike.filter(|m| (m.first..=m.last).contains(&p.frame));
        let soon = strike.filter(|m| p.frame < m.first);
        View {
            position: self.position(),
            forward: world(p.facing(f.axis()), 0.),
            health: self.health,
            crouch: p.action.low(),
            // This game guards whoever stands still.
            guard: matches!(p.action, Idle | Block(_) | Guard(..) | Step(false)),
            down: self.health == 0 || matches!(p.action, Ground(_) | Down),
            air,
            attacking: strike.is_some(),
            invulnerable: match p.action {
                Roll(_) | Win => true,
                Rise | ProneRise => p.frame < 12,
                Stun(_, _, true) => !air,
                _ => f.pair.is_some(),
            },
            head: self.head(0),
            hurt: self.hurt(),
            attack: out.map(|m| self.attack(m, self.reach(m))),
            windup: soon.map(|m| (self.attack(m, vec![]), u32::from(m.first - p.frame))),
        }
    }

    pub fn connected(&mut self, h: &Contact) {
        let m = self.strike().map(|s| s.1);
        let sounds: Vec<_> = blow(m, h.attack.native_damage.clamp(0, 255) as u8, h.blocked).collect();
        sounds.into_iter().for_each(|s| self.call(35, s));
        let damage = h.attack.native_damage as f32;
        let p = &mut self.fight.players[0];
        (p.connected, p.string_hit) = (true, !h.blocked);
        let drift = if h.blocked { Vec2::ZERO } else { p.locked * (0.011 + 0.0012 * damage.min(32.)) };
        let height = h.point.y - self.floor;
        // (as in this game's own fights, the strong ones show whose they are)
        let by = u8::try_from(self.data.who).ok().filter(|_| !h.blocked && damage >= 21.);
        self.fight.impact = Some(Impact { drift, point: h.point.xz(), height, blocked: h.blocked, by, age: 0 });
    }

    pub fn hit(&mut self, h: &Contact, source: &View) {
        let f = &mut self.fight;
        let p = f.players[0];
        let ahead = (source.position.xz() - p.pos).normalize_or(p.locked);
        // The moves that catch a blow turn it back at whoever gave it.
        if let Action::Attack(id) = p.action {
            let level = [5, 2, 1][height(h.attack.level)];
            let catches = |limb: u8| h.attack.kick.is_none_or(|kick| kick == matches!(limb, 16 | 20));
            let parries = &f.book(0).strikes[&id].parries;
            let found =
                parries.iter().find(|c| c.level == level && (c.first..=c.last).contains(&p.frame) && catches(c.limb));
            if let Some(to) = found.map(|c| c.to) {
                f.players[0].begin(to, ahead, false);
                self.call(35, (20, 0.36));
                return;
            }
        }
        let (air, low) = (p.airborne(f.book(1)), h.attack.level == Level::Low);
        if !h.blocked {
            self.health = (self.health - h.attack.damage).max(0);
            f.players[0].hp = life(self.health);
            let taken = (h.attack.damage * i32::from(LIFE) / 10000).clamp(0, 255) as u8;
            if taken >= 18 {
                self.call(self.data.who, cry(None, taken));
            }
        }
        let lies = matches!(p.action, Action::Ground(_) | Action::Down);
        if lies {
            return;
        }
        let heavy = h.attack.stun >= 35;
        let falls = !h.blocked && (h.attack.knockdown || self.health == 0 || air);
        let stun = (if h.blocked { h.attack.guard_stun } else { h.attack.stun }).clamp(4, 75) as u16;
        let up = h.attack.rise.unwrap_or(0.) > 0.5;
        let level = height(h.attack.level);
        let (motion, frames, push, slide): (u16, u16, &[i16], _) = match () {
            _ if h.blocked => ([0x825c, 0x8254, 0x8269][if p.action.low() { 2 } else { level }], stun, &BLOCK, (0, 0)),
            _ if air => (TUMBLE, 50, &THROWN, (32, if p.air_hits == 0 { 15 } else { 55 })),
            _ if falls && up => (0x81cc, 64, &LAUNCH, (52, 10)),
            _ if falls && low => (0x82c5, 60, &LAUNCH, (33, 5)),
            _ if falls => (0x8212, 45, &THROWN, (33, 70)),
            _ => {
                ([[0x8292, 0x82ac], [0x82b4, 0x82db], [0x82bb, 0x82bb]][level][usize::from(heavy)], stun, &HURT, (0, 0))
            }
        };
        let mut r = Reaction { motion, frames, slide, knockdown: falls, ..Reaction::default() };
        r.push[..push.len()].copy_from_slice(push);
        // (another of this fighter gave it: what that very blow does)
        let native = h.attack.native_damage;
        let mut own = self.fight.book(0).strikes.values().filter(|m| format!("t5_{:04x}", m.motion) == h.attack.name);
        if let (false, Some(m)) =
            (h.blocked, own.clone().find(|m| i32::from(m.damage) == native).or_else(|| own.next()))
        {
            let known = |r: &Reaction| r.motion != 0;
            let crouch = p.action.low();
            let exact = if air {
                m.airborne
            } else {
                let counter = [crouch.then_some(m.crouch_counter), Some(m.counter)].map(|r| r.filter(|_| h.counter));
                let clean =
                    m.clean.as_ref().filter(|c| i32::from(c.damage) == native && c.damage != m.damage).map(|c| c.hit);
                let hit = [clean, crouch.then_some(m.crouch_hit), Some(m.hit)];
                counter.into_iter().chain(hit).flatten().find(known)
            };
            // (who is out falls, whatever it does to others)
            if let Some(exact) = exact.filter(|r| known(r) && (r.knockdown || self.health > 0)) {
                r = exact;
                if r.knockdown && r.frames == 0 {
                    r.frames = self.fight.book(0).reactions.get(&r.motion).map_or(0, |c| c.travel.len() as u16);
                }
            }
        }
        let shown = p.motion(self.fight.book(0));
        let target = &mut self.fight.players[0];
        let facing = p.facing(ahead);
        target.stagger(
            if facing.dot(ahead) > 0. { facing } else { ahead },
            r,
            h.blocked,
            if h.blocked { p.action.low() } else { low },
        );
        target.impulse = -ahead;
        // Somebody's own throw has no picture without the other.
        target.contact_pose = (shown.0 != 0xffff).then_some(shown);
        target.air_hits = if air { p.air_hits.saturating_add(1) } else { 0 };
    }

    /// Goes on by themselves, after another game had them.
    pub fn release(&mut self, v: &View) {
        self.health = v.health;
        self.fight.players[0].hp = life(v.health);
        self.pose(v.position, v.forward);
        if v.health <= 0 || v.down {
            // Lying already, not on the way there.
            let p = &mut self.fight.players[0];
            // Whoever can gets up after a while.
            (p.action, p.floor_wait) = (Action::Ground(Landing::Hit(LYING)), if v.health > 0 { 21 } else { 0 });
            self.posers[0] = Poser::default();
            self.settle(None);
        }
    }

    pub fn grab(&self, other: &View) -> Option<Grab> {
        let p = self.me();
        let Action::Grab(hand) = p.action else { return None };
        let t = &self.fight.book(0).throws[hand];
        let way = other.position.xz() - p.pos;
        let near =
            way.length() <= f32::from(t.range) * UNIT && way.dot(p.locked) > 0. && way.perp_dot(p.locked).abs() <= 0.45;
        let due = (t.first..=t.last).contains(&p.frame);
        let stands = !other.crouch && !other.down && !other.air;
        let at = other.hurt.first()?.to;
        // (each throw is for who stands, crouches, lies or falls)
        (due && near && stands && self.caught(other).is_some()).then(|| Grab {
            name: "t5_throw".into(),
            low: false,
            volumes: vec![Sweep { from: at, to: at, radius: 0.3 }],
        })
    }
    /// The fight once the throw has them, if it is one for them.
    fn caught(&self, other: &View) -> Option<Fight> {
        let mut f = self.fight.clone();
        let who = self.data.who;
        // They keep the way they look: from behind and from the side it is another throw.
        f.players[1] =
            Player { locked: flat(other.forward), turn_delay: 1, hp: LIFE, ..Player::new(who, other.position.xz()) };
        f.catch([0; 2]).then_some(f)
    }
    pub fn begin_grab(&mut self, other: &View) {
        (self.victim, self.held) = (other.health, true);
        if let Some(f) = self.caught(other) {
            self.fight = f;
        }
        self.posers[1] = Poser::default();
        self.advance_grab(0);
    }
    /// `escape`: the other presses what breaks a throw. True when it is over: the other lies, or got away.
    pub fn step_grab(&mut self, escape: bool) -> bool {
        self.previous = self.joints();
        self.calls.clear();
        self.age();
        // A button held since before does not count.
        let new = escape && !self.held;
        self.held = escape;
        let way_out = |p: Pair| {
            let t = &self.fight.book(0).throws[p.hand];
            // Most throws have a throw of their own for an escape, with its own button.
            let own = t.escapes.iter().find(|c| (c.first..=c.last).contains(&p.frame.max(1)));
            own.and_then(|c| c.keys.last().copied()).unwrap_or(t.escape)
        };
        let press = self.fight.pair.filter(|_| new).map_or(0, way_out);
        self.advance_grab(press);
        self.fight.pair.is_none()
    }
    fn advance_grab(&mut self, press: u16) {
        let Some(pair) = self.fight.pair else { return };
        self.fight.players[1].hp = LIFE;
        let event = self.fight.throw_frame(pair, [0, press]);
        let taken = LIFE - self.fight.players[1].hp;
        self.victim = (self.victim - points(taken)).max(0);
        match event {
            Event::Guard => self.call(35, (20, 0.36)),
            Event::Hit => blow(None, taken, false).for_each(|c| self.call(35, c)),
            _ => {}
        }
        self.settle(None);
    }
    pub fn victim(&self) -> View {
        let p = &self.fight.players[1];
        View {
            health: self.victim,
            position: world(p.pos, self.floor),
            forward: world(p.facing(-self.fight.axis()), 0.),
            down: matches!(p.action, Action::Ground(_)),
            head: self.head(1),
            ..View::default()
        }
    }
}

/// High, middle or low.
fn height(l: Level) -> usize {
    match l {
        Level::High => 0,
        Level::Low | Level::SpecialLow | Level::Ground => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumite_sdk::scene::Scene;
    use ok_pak_common::versus::{body_overlap, contacts};

    fn step(g: &mut [Guest; 2], pads: [Pad; 2]) {
        let seen = [g[0].view(), g[1].view()];
        for i in 0..2 {
            g[i].step(pads[i], &seen[1 - i], Vec3::X, Stage::Fight);
        }
        let seen = [g[0].view(), g[1].view()];
        for h in contacts([&seen[0], &seen[1]]) {
            g[h.attacker].connected(&h);
            g[1 - h.attacker].hit(&h, &seen[h.attacker]);
        }
        let by = Vec3::X * body_overlap(&g[0].body(), &g[1].body(), Vec3::X) / 2.;
        g[0].shift(-by);
        g[1].shift(by);
    }
    fn place(g: &mut [Guest; 2], apart: f32) {
        let at = [Vec3::X * -apart / 2., Vec3::X * apart / 2.];
        (0..2).for_each(|i| g[i].reset(at[i], at[1 - i]));
        (0..20).for_each(|_| step(g, [pad(0); 2]));
    }
    fn pad(buttons: u8) -> Pad {
        Pad { buttons, ..Pad::default() }
    }

    /// `T5_ASSETS`: what `convert` made. Everybody stands, strikes, guards, throws, falls and wins.
    #[test]
    fn everybody_fights_as_a_guest() -> Result<()> {
        let Some(root) = std::env::var_os("T5_ASSETS") else { return Ok(()) };
        let root = std::path::PathBuf::from(root);
        let read = |name: &str| std::fs::read(root.join(name)).with_context(|| name.to_owned());
        let catalog = Catalog::parse(&read("manifest.json")?)?;
        // (those borrowed from Tekken 4 have their songs beside them)
        for (i, (name, _)) in catalog.arenas().enumerate().take(crate::TRACK.len()) {
            let (ring, mut m) = catalog.arena(&read, i)?;
            ensure!(ring.keep(Vec2::ZERO) == Vec2::ZERO && (5. ..60.).contains(&ring.keep(Vec2::X * 99.).x), "{name}");
            // From behind a wall nothing hides the fight.
            let s = Scene::new([0., 1., 40.], [0., 1., 0.], 0.6);
            let all = m.scenery(&s, None, Wear::default())?.len();
            let front = ring.front(Vec2::Y * 40., Vec2::ZERO, i == 6);
            let seen = m.scenery(&s, Some(front), Wear::default())?.len();
            ensure!(seen <= all && catalog.song(i).is_some(), "{name}: {seen} of {all}");
        }
        let failed: Vec<String> = std::thread::scope(|scope| {
            let part = |n: usize| {
                let (catalog, read) = (&catalog, &read);
                let mine = catalog.people().enumerate().skip(n).step_by(6);
                move || {
                    mine.filter_map(|(i, p)| Some(format!("{}: {:#}", p.0, fights(catalog, read, i, p).err()?)))
                        .collect::<Vec<_>>()
                }
            };
            let threads: Vec<_> = (0..6).map(|n| scope.spawn(part(n))).collect();
            threads.into_iter().flat_map(|t| t.join().unwrap_or_else(|_| vec!["panicked".into()])).collect()
        });
        ensure!(failed.is_empty(), "{}", failed.join("\n"));
        Ok(())
    }
    /// `T5_ASSETS`: the lasers of Devil Jin and the fire of Jinpachi are seen, and reach who stands at a round's start.
    #[test]
    fn what_flies_is_seen_and_lands() -> Result<()> {
        let Some(root) = std::env::var_os("T5_ASSETS") else { return Ok(()) };
        let root = std::path::PathBuf::from(root);
        let read = |name: &str| std::fs::read(root.join(name)).with_context(|| name.to_owned());
        let catalog = Catalog::parse(&read("manifest.json")?)?;
        for (who, kind) in [(29, crate::book::LASER), (32, crate::book::FIREBALL)] {
            crate::view::fire(&read)?;
            let (me, _) = Guest::load(&catalog, &read, who, 0)?;
            let mut g = [me.clone(), me];
            let book = g[0].fight.book(0);
            let blows: Vec<u16> = book.strikes.iter().filter(|(_, m)| m.flight == kind).map(|(id, _)| *id).collect();
            // (the other guards those that can be guarded)
            let (mut seen, mut lands) = (0, 0);
            for id in &blows {
                place(&mut g, 2.);
                g[0].fight.players[0].set(Action::Attack(*id));
                let (mut shown, before, mut air) = (false, g[1].health, Air::default());
                for _ in 0..160 {
                    step(&mut g, [pad(0); 2]);
                    let (eye, target) = (Vec3::new(0., 1., 4.), Vec3::Y);
                    let far = |v: &[kumite_sdk::scene::Vertex]| v.iter().any(|v| v.pos[0] > 0.);
                    shown |= if kind == crate::book::LASER {
                        g[0].effects(&mut air, eye, target).iter().any(|e| far(&e.2))
                    } else {
                        g[0].flight(eye, target).is_some_and(|f| f.0 == kind && far(&f.1))
                    };
                }
                seen += usize::from(shown);
                lands += usize::from(g[1].health < before);
            }
            ensure!(seen == blows.len() && lands > 0, "{who}: {seen} seen and {lands} land of {}", blows.len());
        }
        Ok(())
    }
    /// The computer knows many moves, goes on with its strings and blocks most of what comes at it.
    fn plays(me: &Guest, name: &str) -> Result<()> {
        let mut g = [me.clone(), me.clone()];
        place(&mut g, 2.);
        g[0].set_cpu(true);
        let mut begun = std::collections::BTreeSet::new();
        for t in 0..3600 {
            step(&mut g, [pad(0); 2]);
            begun.extend(g[0].strike().map(|s| s.0));
            if t % 120 == 0 {
                place(&mut g, 1.6);
                g[0].set_cpu(true);
            }
        }
        let mut blocked = 0;
        for n in 0..40 {
            // (it takes over as the blow begins, each time in another mood)
            g[0].set_cpu(false);
            place(&mut g, 1.1 + n as f32 * 0.002);
            let mut met = false;
            for t in 0..40 {
                if t == 3 {
                    g[0].set_cpu(true);
                }
                step(&mut g, [pad(0), pad(if t == 2 { 1 << (n % 4) } else { 0 })]);
                met |= matches!(g[0].me().action, Action::Guard(..));
            }
            blocked += usize::from(met);
        }
        // (the bears are slow to turn a blow away)
        ensure!(begun.len() >= 25 && blocked >= 12, "{name} is dull: {} strikes, {blocked} of 40 blocked", begun.len());
        Ok(())
    }
    fn fights(catalog: &Catalog, read: Read<'_>, who: usize, (name, costumes): (&str, usize)) -> Result<()> {
        for costume in 1..costumes {
            let (g, look) = Guest::load(catalog, read, who, costume)?;
            ensure!(
                g.data.skin.len() <= 160 && !look.skins.is_empty(),
                "costume {costume}: {} joints",
                g.data.skin.len()
            );
        }
        let (me, _) = Guest::load(catalog, read, who, 0)?;
        let rig = me.rig();
        let bone = |j| rig.slot(j).map(|i| rig.bind[i].w_axis.truncate()).context("no such bone");
        ensure!((-1.3..-0.3).contains(&bone(Joint::HandL)?.x) && bone(Joint::HandR)?.x > 0.3, "hands");
        let mut g = [me.clone(), me];
        // They stand on the floor and look at each other.
        place(&mut g, 2.4);
        let joints = g[0].joints();
        ensure!(
            [17, 20].iter().all(|j| (0. ..0.35).contains(&joints[*j].y)),
            "feet at {} {}",
            joints[17].y,
            joints[20].y
        );
        ensure!(g[0].view().forward.x > 0.99 && g[1].view().forward.x < -0.99, "they look away");
        // In a pose of another game, bent forward, what hangs from them falls.
        let lean = Mat4::from_translation(Vec3::Y) * Mat4::from_rotation_z(-1.3) * Mat4::from_translation(Vec3::NEG_Y);
        let stiff: Vec<Mat4> = g[0].matrices().iter().map(|m| lean * *m).collect();
        let (mut hair, mut hung) = (None, vec![]);
        for t in 0..120 {
            // (nobody is quite still)
            hung = stiff.iter().map(|m| Mat4::from_translation(Vec3::X * 1e-4 * (t % 2) as f32) * *m).collect();
            g[0].drape(&mut hair, &mut hung)?;
        }
        let fell: Vec<f32> = hung.iter().zip(&stiff).map(|(a, b)| a.w_axis.y - b.w_axis.y).collect();
        ensure!(hung.iter().all(|m| m.is_finite() && m.w_axis.y > -0.05), "torn");
        // (Asuka's headband)
        ensure!(name != "Asuka Kazama" || fell.iter().any(|y| *y < -0.05), "{fell:?}");
        ensure!(fell.iter().all(|y| *y < 0.25), "it rises: {fell:?}");
        // Every button hits from near who crouches or walks on, and none who guards.
        let mut landed = 0;
        for button in 0..4 {
            for guarded in [false, true] {
                place(&mut g, 1.);
                let other = Pad { left: !guarded, ..pad(0) };
                let mut low = false;
                for t in 0..60 {
                    step(&mut g, [pad(if t == 0 { 1 << button } else { 0 }), other]);
                    low |= g[0].view().windup.is_some_and(|w| w.0.level == Level::Low);
                }
                if guarded {
                    ensure!(low || g[1].health == 10000, "button {button} went through the guard");
                } else {
                    landed += usize::from(g[1].health < 10000);
                }
            }
        }
        // (Steve Fox only steps aside with the feet)
        ensure!(landed >= if who == 18 { 2 } else { 3 }, "{landed} of 4 strikes land");
        plays(&g[0], name)?;
        // Whatever throw is offered has the other in it from its first tick.
        for (hand, first) in g[0].fight.book(0).throws.iter().map(|t| t.first).enumerate().collect::<Vec<_>>() {
            place(&mut g, 0.8);
            let v = g[1].view();
            let me = &mut g[0].fight.players[0];
            (me.action, me.frame) = (Action::Grab(hand), first);
            let offered = g[0].grab(&v).is_some();
            ensure!(
                !offered || {
                    g[0].begin_grab(&v);
                    g[0].fight.pair.is_some() && !g[0].partner_pose().is_empty()
                },
                "throw {hand} holds nobody"
            );
        }
        // A throw ends with the other hurt, or broken without.
        for (buttons, behind) in [(5, false), (10, false), (5, true)] {
            for escape in [false, true] {
                place(&mut g, 1.);
                let mut seen = [g[0].view(), g[1].view()];
                if behind {
                    seen[1].forward = Vec3::X;
                }
                for t in 0..60 {
                    g[0].step(pad(if t < 2 { buttons } else { 0 }), &seen[1], Vec3::X, Stage::Fight);
                    if g[0].grab(&seen[1]).is_some() {
                        break;
                    }
                }
                ensure!(g[0].grab(&seen[1]).is_some(), "{buttons} grabs nobody");
                let Action::Grab(front) = g[0].me().action else { anyhow::bail!("no grab") };
                g[0].begin_grab(&seen[1]);
                if behind {
                    let hand = g[0].fight.pair.context("no throw")?.hand;
                    let book = g[0].fight.book(0);
                    let own = book.throws[front].around[0].map(usize::from);
                    ensure!(
                        // (a throw's own pair from behind comes before the common one)
                        own.or(book.positional[0]).is_none_or(|h| h == hand),
                        "from behind it is throw {hand}"
                    );
                }
                let long = (0..600).find(|t| g[0].step_grab(escape && *t > 4)).context("the throw has no end")?;
                let v = g[0].victim();
                ensure!((v.health < 10000) != escape, "{buttons}: {} after {long} ticks", v.health);
                ensure!(g[0].partner_pose().iter().all(|m| m.is_finite()) && !g[0].partner_pose().is_empty());
                g[1].release(&v);
                (0..60).for_each(|_| step(&mut g, [pad(0); 2]));
                ensure!(g[1].free(), "still on the floor: {:?}", g[1].me().action);
            }
        }
        // The computer beats who does nothing, and both come to rest.
        place(&mut g, 2.);
        g[0].set_cpu(true);
        let long = (0..3600).find(|_| {
            step(&mut g, [pad(0); 2]);
            g[1].health == 0
        });
        let left = g[1].health;
        g[0].set_cpu(false);
        (0..200).for_each(|_| step(&mut g, [pad(0); 2]));
        ensure!(left > 0 || g[1].joints()[0].y < 0.5, "who has lost stands: {:?}", g[1].me().action);
        let ticks = g[0].win(Vec3::ZERO, Vec3::Z);
        let mut said = 0;
        for _ in 0..ticks {
            step(&mut g, [pad(0); 2]);
            said += g[0].calls().len();
        }
        let (ticks, mut words, mut moved) = (g[0].enter(Vec3::ZERO, Vec3::X), 0, 0.);
        let mut filmed = 0;
        let first = g[0].joints();
        for _ in 0..ticks {
            step(&mut g, [pad(0); 2]);
            words += g[0].calls().iter().filter(|c| !c.0.starts_with("t5/effects")).count();
            if let Some((eye, target, fov)) = g[0].shot() {
                // somebody is in the picture
                let way = (target - eye).normalize();
                let near = |j: &Vec3| (*j - eye).angle_between(way) < fov && (*j - eye).length() < 15.;
                filmed += u32::from(g[0].joints().iter().any(near));
            }
            moved = first.iter().zip(g[0].joints()).map(|(a, b)| a.distance(b)).fold(moved, f32::max);
        }
        println!("{name} enters in {ticks} ticks with {words} lines, moves by {moved:.1}, filmed for {filmed}");
        // (Julia speaks with the face alone)
        ensure!(ticks == 0 || moved > 0.1 || words > 0, "{name} enters like a statue");
        // (some walk in from behind the camera)
        ensure!(filmed * 10 >= ticks * 4, "{name} enters beside the picture");
        ensure!(g[0].matrices().iter().all(|m| m.is_finite()));
        println!("{name}: {landed} of 4 land, wins in {long:?}, {ticks} ticks of victory with {said} sounds");
        Ok(())
    }
}
