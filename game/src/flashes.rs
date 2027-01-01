//! The effects of blows: every fighter has their own on a strong hit, and
//! moves show more at the hands, the feet and the body. The records come from
//! the disc and keep its units; the rules of the particles are those of the
//! original program. Only pictures live here: the fight knows nothing of them,
//! so that games over a network and replays need no more than their ticks.
use super::*;
use crate::ALEX;
use crate::book::{Flash, Flashes as Effects, GROUND, Halo, Layer, Missile, RAY, STAR, Show};
use crate::fight::Impact;
use crate::view::vapor::Vapor;
use std::collections::BTreeMap;

const SHEET: u32 = IMPACT + 1024;
// Layers of a fighter, and the place of the shared ones after all of them.
const OWN: u32 = 16;
const SHARED: u32 = SHEET + 64 * OWN;
// Four things for each effect of a fighter fly off, after the shared ones.
const THINGS: u32 = SHARED + 256;
// What a strong hit adds to the spray of every hit.
const STRONG: [u8; 3] = [2, 60, 61];
const SEATS: usize = 6;
// Half the side of a sprite of size one, in metres, and of the units of the
// places.
const HALF: f32 = 0.032;
const MM: f32 = 0.001;

/// What a fighter does at the moment, and the effects that belong to it.
#[derive(Clone, Copy)]
pub(crate) struct Doing<'a> {
    pub key: (u8, u32),
    pub frame: u16,
    pub list: &'a [Flash],
    /// The fighter and the other one.
    pub who: [usize; 2],
    /// When a laser begins and when it is let go.
    pub beam: Option<[u16; 2]>,
}
impl<'a> Doing<'a> {
    /// `source` is the book of the one whose blow this fighter takes.
    pub fn of(
        p: &crate::fight::Player,
        book: &'a crate::book::Book,
        source: &'a crate::book::Book,
        who: [usize; 2],
    ) -> Option<Self> {
        let (motion, frame, receiving) = p.motion(book);
        if let Action::Attack(id) = p.action {
            let m = book.strikes.get(&id)?;
            let begins = m.cues.iter().find(|c| c.1 == crate::book::Cue::Beam);
            let beam = begins.map(|c| [c.0, m.last]);
            return Some(Self { key: (0, u32::from(id)), frame: p.frame, list: &m.flashes, who, beam });
        }
        let list = &source.reactions.get(&motion).filter(|_| receiving)?.flashes;
        Some(Self { key: (1, u32::from(motion)), frame: frame + 1, list, who, beam: None })
    }
    /// In a throw. `side` 0 is the one who throws.
    pub fn held(throw: &'a crate::book::Throw, hand: usize, frame: u16, side: usize, who: [usize; 2]) -> Self {
        Self { key: (2, hand as u32), frame, list: &throw.flashes[side], who, beam: None }
    }
    /// In an entrance or a victory. `role` 1 is the one who lost.
    pub fn acts(clip: &'a crate::arcade::Clip, frame: u16, role: usize, who: [usize; 2]) -> Self {
        let list = if role == 0 { &clip.flashes[..] } else { clip.partner.as_ref().map_or(&[][..], |p| &p.flashes) };
        let beam = clip.beam.filter(|_| role == 0);
        Self { key: (3, u32::from(clip.slot)), frame, list, who, beam }
    }
}

/// A layer of an effect in the air.
#[derive(Clone, Copy)]
pub(super) struct Live {
    // The owner of a layer of one's own, the effect and which of its layers.
    from: (Option<u8>, u8, usize),
    tick: u32,
    pub at: Vec3,
    toward: Vec2,
    seed: u32,
}
impl Live {
    pub fn new(at: Vec3, toward: Vec2, seed: u32) -> Self {
        Self { from: (None, 0, 0), tick: 0, at, toward, seed }
    }
}

/// A laser in this picture: whose, from where, which way, for how long and when it is let go.
#[derive(Clone, Copy)]
struct Ray {
    who: u8,
    at: Vec3,
    way: Vec3,
    age: u16,
    hold: u16,
}
impl Ray {
    /// Where it ends and begins, in metres from the brow, and how bright it is. As seen in a video of the disc: it
    /// leaves the brow after eight ticks, and flies on and fades once it is let go.
    fn reach(age: u16, hold: u16) -> Option<[f32; 3]> {
        let out = f32::from(age.checked_sub(8)?);
        let loose = f32::from(age.saturating_sub(hold));
        (loose < 10.).then(|| [(0.7 + 0.5 * out).min(30.), 0.5 * loose, 1. - loose / 10.])
    }
}

#[derive(Default)]
pub(crate) struct Flashes {
    live: Vec<Live>,
    // Things that fly off, whose ticks can still be to come.
    thrown: Vec<Live>,
    seen: [Option<((u8, u32), i32)>; SEATS],
    hit: Option<(u8, Vec2)>,
    // Whether it was Alex who struck last, and not Roger Jr.
    alex: bool,
    // The lights of this picture: which of them and where.
    halos: Vec<(usize, Vec3)>,
    rays: Vec<Ray>,
    tick: u32,
    origin: Vec2,
    count: u32,
    /// Whether the pictures of `lists` hold their light as often as `sheets` says already.
    pub lit: bool,
    pub(super) ground: cracks::Ground,
    // The arena whose vapor is loaded.
    air: String,
    // The sheets the renderer holds, and the meshes of the last picture.
    sheets: std::collections::BTreeSet<u32>,
    meshes: Vec<u32>,
}

fn set(all: &Effects, who: usize) -> Option<&BTreeMap<u8, Vec<Layer>>> {
    if who == ALEX { Some(&all.alex) } else { all.own.get(who) }
}
fn layers(all: &Effects, from: (Option<u8>, u8)) -> &[Layer] {
    match from.0 {
        Some(who) => set(all, who.into()).and_then(|own| own.get(&from.1)).map_or(&[], Vec::as_slice),
        None => all.shared.get(&from.1).map_or(&[], std::slice::from_ref),
    }
}

// The number of a sheet, which is in its name. Effects can share a layer.
fn sheet(from: (Option<u8>, u8, usize), layer: &Layer) -> u32 {
    from.0.map_or(SHARED + u32::from(from.1), |who| plate(who, layer))
}
fn plate(who: u8, layer: &Layer) -> u32 {
    let k = layer.file.trim_end_matches(".png").rsplit('_').next().and_then(|k| k.parse::<u32>().ok());
    SHEET + u32::from(who) * OWN + k.unwrap_or(0).min(OWN - 1)
}

impl Flashes {
    /// Before the fighters of a picture. `origin` moves with the arena.
    pub fn begin(&mut self, data: &Catalog, fighters: &[usize], arena: usize, ticks: u32, origin: Vec2) -> Result<()> {
        // The stages of Tekken Force are not in the list, and do not crack.
        let stage = data.stages.get(arena);
        let file = stage.map_or("", |s| &s.file);
        self.ground.begin(file, ticks)?;
        if self.air != file {
            self.air = file.into();
            stage.and_then(|s| s.vapor.as_ref()).map_or(Ok(()), |v| v.load())?;
        }
        self.turn(ticks, origin);
        self.load(&data.combat.flashes, fighters)
    }
    /// On to the picture of this tick.
    pub fn turn(&mut self, ticks: u32, origin: Vec2) {
        // A replay or another round begins with nothing in the air.
        let passed = ticks.wrapping_sub(self.tick);
        if passed > 60 {
            self.live.clear();
            self.thrown.clear();
            self.seen = Default::default();
            self.hit = None;
        } else if passed < 8 && origin.distance(self.origin) > 3. {
            // The endless arenas move the fighters back to the middle.
            let by = origin - self.origin;
            for f in self.live.iter_mut().chain(&mut self.thrown) {
                f.at += Vec3::new(by.x, 0., by.y);
            }
            self.ground.shift(by);
        }
        (self.tick, self.origin) = (ticks, origin);
        self.halos.clear();
        self.rays.clear();
    }

    /// The sheets of these fighters, by the numbers of `lists`, and how often their light is added: 0 covers.
    pub fn sheets<'a>(all: &'a Effects, fighters: &[usize]) -> BTreeMap<u32, (&'a String, u8)> {
        let of = |l: &'a Layer| (&l.file, if l.added { 2 } else { 0 });
        let mut wanted = BTreeMap::new();
        let own = fighters.iter().filter_map(|&f| Some((u8::try_from(f).ok()?, set(all, f)?)));
        for (who, set) in own {
            for (&effect, list) in set {
                for (k, layer) in list.iter().enumerate() {
                    wanted.insert(sheet((Some(who), effect, k), layer), of(layer));
                }
            }
            for (&(_, effect), list) in all.things.range((who, 0)..=(who, u8::MAX)) {
                for (k, thing) in list.iter().enumerate() {
                    wanted.insert(piece(who, effect, k), (&thing.file, thing.added.into()));
                }
            }
        }
        if let Some((who, halos)) = &all.aura
            && fighters.contains(&usize::from(*who))
        {
            wanted.extend(halos.iter().map(|h| (plate(*who, &h.layer), of(&h.layer))));
        }
        for (&effect, layer) in &all.shared {
            wanted.insert(sheet((None, effect, 0), layer), of(layer));
        }
        wanted
    }
    // Those of others go.
    fn load(&mut self, all: &Effects, fighters: &[usize]) -> Result<()> {
        let wanted = Self::sheets(all, fighters);
        for id in self.sheets.iter().filter(|id| !wanted.contains_key(id)) {
            scene::material(*id, [1, 1], Filter::Sharp, &[0; 4]);
        }
        self.sheets.retain(|id| wanted.contains_key(id));
        for (id, (file, _)) in wanted {
            if self.sheets.contains(&id) {
                continue;
            }
            let image = image::load_from_memory_with_format(&read(file)?, image::ImageFormat::Png)?.into_rgba8();
            ensure!(scene::material(id, [image.width(), image.height()], Filter::Smooth, &image), "Cannot load {file}");
            self.sheets.insert(id);
        }
        Ok(())
    }

    fn show(&mut self, all: &Effects, from: (Option<u8>, u8), tick: u32, at: Vec3, toward: Vec2) {
        for k in 0..layers(all, from).len() {
            self.count = self.count.wrapping_add(1);
            self.live.push(Live { from: (from.0, from.1, k), tick, at, toward, seed: self.count });
        }
        let things = from.0.and_then(|who| all.things.get(&(who, from.1)));
        for (k, thing) in things.into_iter().flatten().enumerate() {
            let tick = tick.wrapping_add(thing.after.into());
            self.thrown.push(Live { from: (from.0, from.1, k), tick, at, toward, seed: 0 });
        }
    }

    /// The effects of what a fighter does, since the last picture.
    pub fn watch(&mut self, all: &Effects, seat: usize, doing: Option<Doing>, joints: &[Vec3], toward: Vec2) {
        let Some(seen) = self.seen.get_mut(seat) else { return };
        self.ground.land(seat, joints);
        let Some(d) = doing else {
            *seen = None;
            return;
        };
        let frame = i32::from(d.frame);
        let before = match *seen {
            Some((key, before)) if key == d.key && before <= frame => before,
            _ => (frame - 8).max(-1),
        };
        *seen = Some((d.key, frame));
        if d.key.0 == 0 && matches!(d.who[0], ALEX | crate::ROGER) {
            self.alex = d.who[0] == ALEX;
        }
        if let (Some([from, to]), Some(&[at, before]), Ok(who)) =
            (d.beam, joints.get(21..23).and_then(|j| j.first_chunk()), u8::try_from(d.who[0]))
            && let Some(age) = d.frame.checked_sub(from)
        {
            self.rays.push(Ray { who, at, way: (before - at).normalize_or(Vec3::Y), age, hold: to - from });
        }
        let floor = joints.iter().map(|j| j.y).fold(f32::INFINITY, f32::min);
        let due = |f: &&Flash| (before + 1..=frame).contains(&i32::from(f.at));
        for f in d.list.iter().filter(due) {
            let on_floor = f.joint == GROUND;
            let Some(&(mut at)) = joints.get(if on_floor { 0 } else { usize::from(f.joint) }) else { continue };
            if on_floor {
                at.y = floor;
            }
            let own = |who: usize| u8::try_from(who).ok();
            let from = match f.show {
                Show::Own(n) => (own(d.who[0]), n),
                Show::Theirs(n) => (own(d.who[1]), n),
                Show::Shared(n) => (None, n),
                Show::Floor(strength) => {
                    self.ground.hit(at, strength);
                    continue;
                }
                Show::Landing(strength) => {
                    self.ground.expect(seat, strength);
                    continue;
                }
            };
            if from.0.is_some() || matches!(f.show, Show::Shared(_)) {
                // Angles go from Z to X, those of the plane from X to Z.
                let turn = -f32::from(f.turn) * std::f32::consts::TAU / 65536.;
                let toward = toward.rotate(Vec2::from_angle(turn));
                self.show(all, from, self.tick.wrapping_sub(d.frame.saturating_sub(f.at).into()), at, toward);
            }
        }
    }

    /// The hit of the picture, `floor` metres up.
    pub fn struck(&mut self, all: &Effects, hit: Option<Impact>, floor: f32) {
        let new = hit.filter(|h| self.hit.is_none_or(|(age, _)| h.age < age));
        self.hit = hit.map(|h| (h.age, h.point));
        let Some((h, who)) = new.and_then(|h| Some((h, h.by?))) else { return };
        let at = Vec3::new(h.point.x, floor + h.height, h.point.y);
        let tick = self.tick.wrapping_sub(h.age.into());
        let toward = h.drift.normalize_or(Vec2::X);
        for n in STRONG {
            self.show(all, (None, n), tick, at, toward);
        }
        let who = if usize::from(who) == crate::ROGER && self.alex { ALEX as u8 } else { who };
        self.show(all, (Some(who), 0), tick, at, toward);
    }

    /// The lights around the wolf, whose bones are in `rig`.
    pub fn glow(&mut self, all: &Effects, who: usize, rig: &[usize], data: &ModelData, bones: &[Mat4]) {
        let Some((_, halos)) = all.aura.as_ref().filter(|a| usize::from(a.0) == who) else { return };
        let point = |&(n, along): &(u8, i16)| {
            let b = *rig.get(usize::from(n))?;
            let m = *bones.get(b)? * data.inverse_bind.get(b)?.inverse();
            Some(m.transform_point3(Vec3::X * f32::from(along) * MM))
        };
        for (n, h) in halos.iter().enumerate() {
            let at: Option<Vec<_>> = h.points.iter().map(point).collect();
            let Some(at) = at.filter(|a| !a.is_empty()) else { continue };
            self.halos.push((n, at.iter().sum::<Vec3>() / at.len() as f32));
        }
    }

    /// What is in the air, by sheet: whether its light is added, and its triangles.
    pub fn lists(&mut self, all: &Effects, eye: Vec3, target: Vec3) -> BTreeMap<u32, (bool, Vec<Vertex>)> {
        let lens = Lens { lit: self.lit, ..Lens::new(eye, target) };
        let tick = self.tick;
        let mut lists = BTreeMap::<u32, (bool, Vec<Vertex>)>::new();
        self.live.retain(|f| {
            let Some(layer) = layers(all, (f.from.0, f.from.1)).get(f.from.2) else { return false };
            let age = tick.wrapping_sub(f.tick);
            // The longest life with all that chance adds.
            if age >= u32::from(layer.life) + u32::from(layer.longer).max(32) {
                return false;
            }
            let out = lists.entry(sheet(f.from, layer)).or_insert((layer.added, vec![]));
            for n in 0..layer.count {
                if let Some(p) = particle(layer, f, n, age as u16, &lens) {
                    lens.sprite(&mut out.1, layer, &p, layer.color.map(f32::from));
                }
            }
            true
        });
        self.thrown.retain(|f| {
            let (Some(who), effect, k) = f.from else { return false };
            let Some(thing) = all.things.get(&(who, effect)).and_then(|t| t.get(k)) else { return false };
            let age = tick.wrapping_sub(f.tick) as i32;
            if age >= thing.path.len() as i32 {
                return false;
            }
            if let Ok(age) = usize::try_from(age) {
                let out = lists.entry(piece(who, effect, k)).or_insert((thing.added, vec![]));
                pieces(&mut out.1, thing, f, age, eye);
            }
            true
        });
        if let Some((who, halos)) = &all.aura {
            for &(n, at) in &self.halos {
                let Some(Halo { layer, every, random, .. }) = halos.get(n) else { continue };
                let start = if *random { (chance(n as u32, 0, 0) * f32::from(layer.frames)) as u32 } else { 0 };
                let picture = (start + tick / u32::from(*every).max(1)) % u32::from(layer.frames).max(1);
                let [alpha, half] = [f32::from(layer.alpha[0]) / 128., f32::from(layer.size[0]) * MM];
                let p = Particle { at, half, alpha, angle: 0., picture: picture as u16 };
                let out = lists.entry(plate(*who, layer)).or_insert((layer.added, vec![]));
                lens.sprite(&mut out.1, layer, &p, layer.color.map(f32::from));
            }
        }
        for ray in &self.rays {
            let own = |n: u8| layers(all, (Some(ray.who), n)).first();
            if let (Some(layer), Some([tip, tail, light])) = (own(RAY), Ray::reach(ray.age, ray.hold)) {
                let out = lists.entry(plate(ray.who, layer)).or_insert((layer.added, vec![]));
                strip(&mut out.1, layer, ray, [tail, tip], light, &lens);
            }
            if let Some(layer) = own(STAR) {
                let star = Live::new(ray.at, Vec2::X, 0);
                if let Some(p) = particle(layer, &star, 0, ray.age, &lens) {
                    let out = lists.entry(plate(ray.who, layer)).or_insert((layer.added, vec![]));
                    lens.sprite(&mut out.1, layer, &p, layer.color.map(f32::from));
                }
            }
        }
        for (_, (_, list)) in lists.iter_mut().filter(|l| *l.0 < THINGS) {
            *list = list.as_chunks::<4>().0.iter().flat_map(|q| [0, 1, 2, 0, 2, 3].map(|k| q[k])).collect();
        }
        lists
    }

    pub fn draw(&mut self, all: &Effects, vapor: Option<&Vapor>, s: &mut Scene) -> Result<()> {
        let (eye, target) = (Vec3::from(s.eye), Vec3::from(s.target));
        let lists = self.lists(all, eye, target);
        // The star lights up who it burns on.
        if let (None, Some(ray)) = (s.flash, self.rays.iter().find(|r| r.age < 28)) {
            let fade = 1. - f32::from(ray.age) / 28.;
            s.flash_radius = 0.45;
            s.flash = Some(([1., 0.25, 0.35].map(|c| c * fade), ray.at.into()));
        }
        let mut meshes = self.ground.draw()?;
        if let Some(v) = vapor {
            meshes.extend(v.draw(self.tick, &Lens::new(eye, target), target, (s.fov * 0.5).tan())?);
        }
        for (id, (added, vertices)) in lists {
            if vertices.is_empty() || !self.sheets.contains(&id) {
                continue;
            }
            let indices: Vec<_> = (0..vertices.len() as u32).collect();
            let surface = if added { Surface::Additive } else { Surface::Translucent };
            ensure!(scene::mesh(id, id, surface, false, &vertices, &indices), "Cannot draw an effect");
            meshes.push(id);
        }
        for id in self.meshes.iter().filter(|id| !meshes.contains(id)) {
            scene::mesh(*id, 0, Surface::Scenery, false, &[], &[]);
        }
        s.meshes.extend(&meshes);
        self.meshes = meshes;
        Ok(())
    }
}

fn piece(who: u8, effect: u8, k: usize) -> u32 {
    THINGS + 4 * (u32::from(who) * OWN + u32::from(effect).min(OWN - 1)) + (k as u32).min(3)
}

// The triangles of a thing at this age, the far ones first.
fn pieces(out: &mut Vec<Vertex>, thing: &Missile, f: &Live, age: usize, eye: Vec3) {
    let Some(step) = thing.path.get(age) else { return };
    let toward = if thing.back { -f.toward } else { f.toward };
    let base = Mat4::from_translation(f.at) * Mat4::from_rotation_y(toward.x.atan2(toward.y));
    let mut all = vec![];
    for (part, p) in thing.parts.iter().zip(step) {
        let [x, y, z, a, b, c, w, h, d, alpha] = p.map(f32::from);
        if alpha <= 0. {
            continue;
        }
        let [a, b, c] = [a, b, c].map(|v| v * std::f32::consts::TAU / 65536.);
        let place = base
            * Mat4::from_translation(Vec3::new(x, y, z) * MM)
            * Mat4::from_euler(glam::EulerRot::ZYX, c, b, a)
            * Mat4::from_scale(Vec3::new(w, h, d) * MM * MM);
        // The sheets of added light have half their alpha.
        let alpha = alpha * MM / 128. * if thing.added { 2. } else { 1. };
        for t in part.corners.as_chunks::<3>().0 {
            let t = t.map(|(at, uv, color)| {
                let [r, g, b, a] = color.map(f32::from);
                let light = a * alpha;
                let more = if thing.added { light.max(1.) } else { 1. } / 128.;
                Vertex {
                    pos: place.transform_point3(at.into()).into(),
                    uv,
                    color: [r * more, g * more, b * more, light.min(1.)],
                    material: [1.; 4],
                    ..Default::default()
                }
            });
            let middle = t.iter().map(|v| Vec3::from(v.pos)).sum::<Vec3>() / 3.;
            all.push((middle.distance_squared(eye), t));
        }
    }
    all.sort_by(|a, b| b.0.total_cmp(&a.0));
    out.extend(all.into_iter().flat_map(|t| t.1));
}

// How often to draw a sprite of this alpha, and how strong. The sheets of added light have half their alpha. The console
// limits a colour before it adds it more than once.
fn light(l: &Layer, alpha: f32, lit: bool) -> (usize, f32) {
    let light = match (l.added, lit) {
        (false, _) => alpha.min(1.),
        (_, true) => alpha,
        _ => 2. * alpha,
    };
    let times = light.ceil().max(1.);
    (times as usize, light / times)
}

// The pieces of a ray between these distances, turned towards the lens. Each shows the same picture, the next one every
// tick. Their size comes from a video of the disc.
fn strip(out: &mut Vec<Vertex>, l: &Layer, ray: &Ray, [tail, tip]: [f32; 2], light: f32, lens: &Lens) {
    const LONG: f32 = 0.5;
    const HALF: f32 = 0.0875;
    // It ends at the floor.
    let tip = if ray.way.y < -0.01 { tip.min(ray.at.y / -ray.way.y) } else { tip };
    let side = ray.way.cross(lens.eye - ray.at).normalize_or(Vec3::Y) * HALF;
    let (times, light) = self::light(l, f32::from(l.alpha[0]) / 128. * light, lens.lit);
    let [r, g, b] = l.color.map(|c| f32::from(c) / 128.);
    let color = [r, g, b, light];
    let [columns, rows] = l.grid.map(f32::from);
    let n = ray.age % l.frames;
    let (u, v) = (f32::from(n % u16::from(l.grid[0])), f32::from(n / u16::from(l.grid[0])));
    let mut from = tail;
    while from < tip {
        let to = (from + LONG).min(tip);
        let end = (to - from) / LONG * 0.992 + 0.004;
        let corner = |at: f32, side: Vec3, du: f32, dv: f32| Vertex {
            pos: (ray.at + ray.way * at + side).into(),
            uv: [(u + du) / columns, (v + dv) / rows],
            color,
            material: [1.; 4],
            ..Default::default()
        };
        let quad = [
            corner(from, -side, 0.004, 0.996),
            corner(to, -side, end, 0.996),
            corner(to, side, end, 0.004),
            corner(from, side, 0.004, 0.004),
        ];
        (0..times).for_each(|_| out.extend(quad));
        from = to;
    }
}

pub(super) struct Particle {
    pub at: Vec3,
    half: f32,
    pub alpha: f32,
    // In turns.
    angle: f32,
    picture: u16,
}

// From 0 to 1, the same for the whole life of a particle.
pub(super) fn chance(seed: u32, n: u16, k: u32) -> f32 {
    let mut x = seed.wrapping_mul(0x9e37_79b9) ^ (u32::from(n) << 16 | k).wrapping_mul(0x85eb_ca6b);
    for _ in 0..2 {
        x = (x ^ x >> 15).wrapping_mul(0x2c1b_3c6d);
        x = (x ^ x >> 12).wrapping_mul(0x297a_2d39);
    }
    (x >> 8) as f32 / 16_777_216.
}

// A direction this far up and to the side of the Z axis, in radians.
fn heading(up: f32, side: f32) -> Vec3 {
    Vec3::new(up.cos() * side.sin(), up.sin(), up.cos() * side.cos())
}

pub(super) fn particle(l: &Layer, f: &Live, n: u16, age: u16, lens: &Lens) -> Option<Particle> {
    let luck = |k: u32| chance(f.seed, n, k);
    let spread = Vec3::from(l.spread.map(f32::from)) * 0.01;
    let t = f32::from(age);
    let scale = |size: f32| HALF * size * 10. / f32::from(l.lens);
    // Those that face the lens spread along the picture, the others along
    // the blow.
    let turned = |v: Vec3| {
        if l.faces {
            lens.right * v.x + lens.up * v.y + lens.back * v.z
        } else {
            let z = Vec3::new(f.toward.x, 0., f.toward.y);
            Vec3::Y.cross(z) * v.x + Vec3::Y * v.y + z * v.z
        }
    };
    let film = f32::from(l.frames);
    let even = |life: f32| ((t * film / life) as u16).min(l.frames - 1);
    if !l.path.is_empty() {
        let [x, y, z, size, alpha, picture] = *l.path.get(usize::from(age))?.get(usize::from(n))?;
        return Some(Particle {
            at: f.at + turned(Vec3::new(f32::from(x), f32::from(y), f32::from(z)) * spread) * MM,
            half: scale(f32::from(l.size[0]) * f32::from(size) * 0.01),
            alpha: f32::from(l.alpha[0]) / 128. * f32::from(alpha) * MM,
            angle: 0.,
            picture: picture as u16,
        });
    }
    // Sparks fly off and shrink to nothing.
    if matches!(l.kind, 2 | 3) {
        let life = f32::from(l.life) + (luck(0) * 32.).floor();
        if t >= life {
            return None;
        }
        let v = if l.kind == 2 {
            let (a, b) = ((luck(1) - 0.5) * 2.0944, (luck(2) - 0.5) * 2.0944);
            let (slow, fast) = (luck(3) * 4., 13. + luck(4) * 4.);
            heading(a, b) * (slow + (fast - slow) * 0.59) * t
        } else {
            let start = Vec3::new(luck(1) - 0.5, luck(2) - 0.5, luck(3) - 0.5) * 64.;
            let speed = 8. + (luck(4) - 0.5) * 32.;
            start + heading((luck(5) - 0.5) * 0.19635, (luck(6) - 0.5) * 0.19635) * speed * (t + 0.125)
        };
        return Some(Particle {
            at: f.at + turned(v * spread) * MM,
            half: scale(f32::from(l.size[0]) * 0.4 * (1. - t / life)),
            alpha: f32::from(l.alpha[0]) / 128.,
            angle: 0.,
            picture: even(life),
        });
    }
    let life = f32::from(l.life) + (luck(0) * (f32::from(l.longer) + 1.)).floor();
    if t >= life {
        return None;
    }
    let room = Vec3::from(l.room.map(f32::from));
    let start = if l.round {
        let [a, b] = [luck(1), luck(2)].map(|v| (v - 0.5) * std::f32::consts::PI);
        heading(a, b) * (luck(3) - 0.5) * room
    } else {
        Vec3::new(luck(1) - 0.5, luck(2) - 0.5, luck(3) - 0.5) * room
    };
    let speed = f32::from(l.speed) * 0.1;
    let speed = speed * (1. + (luck(4) - 0.5) * f32::from(l.scatter) * 0.02);
    let fan = f32::from(l.fan) * 0.062_831_9;
    let [up, side] = l.aim.map(|v| f32::from(v) * 0.031_415_9);
    let v = heading((luck(5) - 0.5) * fan - up, (luck(6) - 0.5) * fan + side) * speed;
    // The weight adds up from tick to tick.
    let fall = f32::from(l.weight) * 0.02 * t * (t - 1.) * 0.5;
    let uneven = 1. + (luck(7) - 0.5) * f32::from(l.uneven) * 0.02;
    let done = t / life;
    let mix = |v: [u16; 2]| f32::from(v[0]) + (f32::from(v[1]) - f32::from(v[0])) * done;
    let [first, more, spin, wild] = l.turn.map(f32::from);
    let picture = match l.kind {
        // From any picture on, one each tick.
        9 => ((luck(8) * film) as u16 + age) % l.frames,
        10 => age % l.frames,
        _ => even(life),
    };
    Some(Particle {
        at: f.at + (turned((start + v * t) * spread) - Vec3::Y * fall) * MM,
        half: scale(mix(l.size) * uneven),
        alpha: mix(l.alpha).clamp(0., 255.) / 128.,
        angle: (first + more * luck(9)) * 0.01 + (spin + wild * luck(10)) * 0.0001 * t,
        picture,
    })
}

pub(super) struct Lens {
    pub eye: Vec3,
    pub right: Vec3,
    pub up: Vec3,
    pub back: Vec3,
    lit: bool,
}
impl Lens {
    pub fn new(eye: Vec3, target: Vec3) -> Self {
        let back = (eye - target).normalize_or(Vec3::Z);
        let right = Vec3::Y.cross(back).normalize_or(Vec3::X);
        Self { eye, right, up: back.cross(right), back, lit: false }
    }
    pub fn sprite(&self, out: &mut Vec<Vertex>, l: &Layer, p: &Particle, color: [f32; 3]) {
        if p.half <= 0. || p.alpha <= 0. {
            return;
        }
        // In front of the limb that struck, but no larger for that.
        let far = p.at.distance(self.eye).max(0.1);
        let near = (f32::from(l.depth.min(900)) / 900. * 0.32).min(far * 0.5) / far;
        let at = p.at.lerp(self.eye, near);
        let (sin, cos) = (p.angle * std::f32::consts::TAU).sin_cos();
        let half = p.half * (1. - near);
        let (x, y) = ((self.right * cos + self.up * sin) * half, (self.up * cos - self.right * sin) * half);
        let (times, light) = light(l, p.alpha, self.lit);
        let [r, g, b] = color.map(|c| c / 128.);
        let color = [r, g, b, light];
        let [columns, rows] = l.grid.map(f32::from);
        let (n, across) = (p.picture, u16::from(l.grid[0]));
        let (u, v) = (f32::from(n % across), f32::from(n / across));
        // Half a texel away from the neighbours.
        let (low, high) = (0.004, 0.996);
        let corners =
            [(at - x - y, low, high), (at + x - y, high, high), (at + x + y, high, low), (at - x + y, low, low)];
        let quad = corners.map(|(pos, du, dv)| Vertex {
            pos: pos.into(),
            uv: [(u + du) / columns, (v + dv) / rows],
            color,
            material: [1.; 4],
            ..Default::default()
        });
        (0..times).for_each(|_| out.extend(quad));
    }
}

/// Where the joints of the body of a posed model are, then the brow and a point just before it.
pub(crate) fn joints(data: &ModelData, bones: &[Mat4]) -> Vec<Vec3> {
    let body = bones.iter().zip(&data.inverse_bind).take(21).map(|(b, i)| (*b * i.inverse()).w_axis.truncate());
    body.chain(gaze::Head::read(data, bones).into_iter().flat_map(|h| h.brow())).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fire() -> Layer {
        Layer {
            kind: 4,
            grid: [8, 4],
            frames: 30,
            added: true,
            color: [128; 3],
            spread: [100; 3],
            alpha: [128, 0],
            size: [200, 400],
            lens: 200,
            count: 1,
            life: 30,
            ..Default::default()
        }
    }
    fn live() -> Live {
        Live { from: (Some(0), 0, 0), tick: 0, at: Vec3::new(1., 1.2, 0.), toward: Vec2::X, seed: 3 }
    }

    #[test]
    fn an_effect_grows_fades_and_ends_as_its_record_says() {
        let lens = Lens::new(Vec3::new(0., 1., 5.), Vec3::Y);
        let at = |age| particle(&fire(), &live(), 0, age, &lens);
        let (first, half) = (at(0).unwrap(), at(15).unwrap());
        assert_eq!((first.picture, half.picture), (0, 15));
        assert!((first.half - 0.32).abs() < 1e-5 && (half.half - 0.48).abs() < 1e-5);
        assert!((first.alpha - 1.).abs() < 1e-5 && (half.alpha - 0.5).abs() < 1e-5);
        assert_eq!(first.at, half.at);
        assert!(at(29).is_some() && at(30).is_none());
    }

    #[test]
    fn a_recorded_path_places_each_particle() {
        let lens = Lens::new(Vec3::new(0., 1., 5.), Vec3::Y);
        let path = vec![vec![[0, 0, 0, 100, 1000, 0], [0, 100, 200, 50, 500, 7]]; 2];
        let layer = Layer { kind: 0, path, count: 2, life: 2, ..fire() };
        let p = particle(&layer, &live(), 1, 1, &lens).unwrap();
        // Along the blow and up.
        assert!(p.at.distance(Vec3::new(1.2, 1.3, 0.)) < 1e-5);
        assert_eq!(p.picture, 7);
        assert!((p.half - 0.16).abs() < 1e-5 && (p.alpha - 0.5).abs() < 1e-5);
        assert!(particle(&layer, &live(), 1, 2, &lens).is_none());
    }

    #[test]
    fn a_move_shows_each_of_its_effects_once() {
        let mut all = Effects { own: vec![Default::default(); 2], ..Default::default() };
        all.own[1].insert(0, vec![fire()]);
        let list = [
            Flash { at: 5, joint: 10, turn: 0, show: Show::Own(0) },
            Flash { at: 7, joint: 14, turn: 0, show: Show::Theirs(0) },
        ];
        let mut f = Flashes::default();
        let mut step = |frame: u16, key: u32| {
            f.tick = f.tick.wrapping_add(1);
            let doing = Doing { key: (0, key), frame, list: &list, who: [1, 0], beam: None };
            f.watch(&all, 0, Some(doing), &[Vec3::ONE; 21], Vec2::X);
            f.live.len()
        };
        // The other fighter has no such effect.
        assert_eq!([4, 5, 5, 6, 8].map(|t| step(t, 9)), [0, 1, 1, 1, 1]);
        // Again, and in another move that is entered later.
        assert_eq!([1, 6].map(|t| step(t, 9)), [1, 2]);
        assert_eq!([6, 7].map(|t| step(t, 10)), [3, 3]);
    }

    #[test]
    fn a_strong_hit_shows_the_effect_of_the_one_who_struck() {
        let mut all = Effects { own: vec![Default::default(); 2], ..Default::default() };
        all.own[1].insert(0, vec![fire()]);
        let hit = |by, age| {
            Some(Impact { drift: Vec2::ZERO, point: Vec2::new(1., 2.), height: 1.4, blocked: false, by, age })
        };
        let mut f = Flashes { tick: 100, ..Default::default() };
        f.struck(&all, hit(None, 0), 0.);
        assert!(f.live.is_empty());
        f.struck(&all, hit(None, 3), 0.);
        f.struck(&all, hit(Some(1), 0), 0.5);
        f.struck(&all, hit(Some(1), 0), 0.5);
        f.struck(&all, hit(Some(1), 1), 0.5);
        assert_eq!(f.live.iter().map(|l| (l.tick, l.at)).collect::<Vec<_>>(), [(100, Vec3::new(1., 1.9, 2.))]);
    }

    #[test]
    fn alex_shows_his_own_effect_and_not_that_of_roger() {
        let mut all = Effects { own: vec![Default::default(); 33], ..Default::default() };
        all.own[crate::ROGER].insert(0, vec![fire()]);
        all.alex.insert(0, vec![fire(); 2]);
        let hit = Some(Impact {
            drift: Vec2::ZERO,
            point: Vec2::ZERO,
            height: 1.4,
            blocked: false,
            by: Some(crate::ROGER as u8),
            age: 0,
        });
        for (who, count) in [(crate::ROGER, 1), (ALEX, 2)] {
            let mut f = Flashes::default();
            let doing = Doing { key: (0, 1), frame: 3, list: &[], who: [who, 0], beam: None };
            f.watch(&all, 0, Some(doing), &[Vec3::ONE; 21], Vec2::X);
            f.struck(&all, hit, 0.);
            assert_eq!(f.live.len(), count);
        }
    }

    #[test]
    fn dust_rises_from_the_floor_below_the_body() {
        let mut all = Effects::default();
        all.shared.insert(9, fire());
        let list = [Flash { at: 0, joint: GROUND, turn: 0, show: Show::Shared(9) }];
        let mut f = Flashes::default();
        let doing = Doing { key: (1, 1), frame: 0, list: &list, who: [0, 1], beam: None };
        f.watch(&all, 0, Some(doing), &[Vec3::new(2., 1., 3.), Vec3::new(9., 0.25, 9.)], Vec2::X);
        assert_eq!(f.live[0].at, Vec3::new(2., 0.25, 3.));
    }
    #[test]
    fn a_laser_grows_and_flies_off() {
        assert!(Ray::reach(7, 20).is_none());
        assert_eq!(Ray::reach(8, 20), Some([0.7, 0., 1.]));
        assert_eq!(Ray::reach(20, 20), Some([6.7, 0., 1.]));
        let [tip, tail, light] = Ray::reach(25, 20).unwrap_or_default();
        assert!(tail == 2.5 && tip > 9. && light == 0.5);
        assert!(Ray::reach(30, 20).is_none());
    }
    #[test]
    fn a_cartridge_case_leaves_the_hand_to_the_side_and_is_gone_at_the_end() {
        use crate::book::Shard;
        let mut all = Effects::default();
        let corners = [[0.; 3], [1000., 0., 0.], [0., 1000., 0.]].map(|at| (at, [0.; 2], [128; 4])).to_vec();
        let step = |x, z, alpha| vec![[x, 0, z, 0, 0, 0, 25, 25, 25, alpha]];
        let path = vec![step(0, 0, 1000), step(-300, 0, 500), step(0, 1000, 500)];
        let thing = Missile { after: 1, parts: vec![Shard { corners }], path, ..Default::default() };
        all.things.insert((21, 6), vec![thing]);
        let mut f = Flashes { tick: 50, ..Default::default() };
        // A quarter turn from Z leads to X.
        let list = [Flash { at: 4, joint: 0, turn: 16384, show: Show::Own(6) }];
        let doing = Doing { key: (3, 1), frame: 4, list: &list, who: [21, 0], beam: None };
        f.watch(&all, 0, Some(doing), &[Vec3::ONE], Vec2::Y);
        assert_eq!((f.live.len(), f.thrown.len(), f.thrown[0].tick), (0, 1, 51));
        let corner = |age| {
            let mut out = vec![];
            pieces(&mut out, &all.things[&(21, 6)][0], &f.thrown[0], age, Vec3::ZERO);
            out.first().map(|v| (Vec3::from(v.pos), v.color[3]))
        };
        let near = |age, at: [f32; 3], alpha: f32| {
            let (p, a) = corner(age).unwrap();
            assert!(p.distance(at.into()) < 1e-4 && (a - alpha).abs() < 1e-5, "{p} {a}");
        };
        near(0, [1., 1., 1.], 1.);
        near(1, [1., 1., 1.3], 0.5);
        near(2, [2., 1., 1.], 0.5);
        assert!(corner(3).is_none());
    }
}
