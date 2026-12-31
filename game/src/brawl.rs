//! The picture of a fight between four.
use super::*;
use crate::fight::melee::{Melee, SEATS};

pub struct Lens {
    pub eye: Vec3,
    pub target: Vec3,
    pub fov: f32,
    pub near: f32,
}
impl Lens {
    // The place on the 1280 by 960 overlay that covers the whole window.
    pub fn project(&self, p: Vec3, aspect: f32) -> Option<[f32; 2]> {
        let forward = (self.target - self.eye).normalize();
        let right = forward.cross(Vec3::Y).normalize();
        let up = right.cross(forward);
        let d = p - self.eye;
        let depth = d.dot(forward);
        let half = (self.fov * 0.5).tan() * depth;
        (depth > 0.1).then(|| [640. + 640. * d.dot(right) / (half * aspect), 480. - 480. * d.dot(up) / half])
    }
}

// How long the picture takes from the group to the last two, in ticks.
const CLOSE_IN: f32 = 60.;
const BEHIND_RING: f32 = 1.2;
const WIDEST: f32 = 1.5;
// From the middle of the picture to above a standing fighter.
const HEADROOM: f32 = 1.3;

// The floor of the Cathedral ends right behind its windows.
const CATHEDRAL: usize = 8;

// How far the ring of an arena reaches from MID. The ring is convex,
// so this changes without jumps.
fn ring_edge(data: &crate::book::Combat, arena: usize, mid: Vec2, toward: Vec2) -> f32 {
    let reach = data.arenas[arena].iter().filter_map(|w| {
        let n = Vec2::from(w.normal);
        let outward = -toward.dot(n);
        (outward > 0.001).then(|| ((mid - Vec2::from(w.a)).dot(n) / outward).max(0.))
    });
    reach.fold(f32::INFINITY, f32::min)
}

// Where a duel's lens looks, on the height. At a wall of a borrowed arena the
// near plane cuts the floor, and the lens looks up like that of the group.
pub(super) fn above_the_cut(solid: bool, eye: f32, target: f32, d: f32, fov: f32, near: f32) -> f32 {
    let steepest = steepest(eye - KERB, fov, near) - fov * 0.5;
    if solid && ((eye - target) / d.max(0.1)).atan() > steepest { eye - d * steepest.tan() } else { target }
}

// The pavement before a wall can be this much higher than the ring.
const KERB: f32 = 0.25;

// The angle down to the floor where the near plane cuts it.
fn steepest(height: f32, fov: f32, near: f32) -> f32 {
    (height * (fov * 0.5).cos() / (near * 1.04)).min(1.).asin()
}

// How far down the lens looks, in radians. Where the near plane cuts the floor
// that the lower edge shows, the lens looks up until the floor fills it again.
fn tilt(height: f32, floor: f32, d: f32, fov: f32, near: f32) -> f32 {
    let down = ((height - 0.98) / d.max(0.1)).atan();
    down.min(steepest(height - floor, fov, near) - fov * 0.5)
}

// The camera of VS Battle, for the last two opponents.
fn duel_lens(f: &crate::fight::Fight, aspect: f32) -> Lens {
    let mid = f.framing().0;
    let fighting = f.pair.is_none();
    let (_, target, eye) = f.camera();
    let (fov, d) = reach(f, aspect, fighting);
    let height = if fighting { target } else { [1.042, 1.12][usize::from(f.arena == 5)] };
    let mut shot = Shot { d, height, fov, elevation: 0., level: 0. };
    shot.grapple(f);
    let at = mid + f.screen_axis().perp() * shot.d;
    let level = if fighting {
        eye
    } else if f.arena == 5 {
        0.968 + 0.11 * (shot.d - 4.7)
    } else {
        1.119 + 0.06 * (shot.d - 4.76).max(0.)
    };
    let (near, rise) = wall_camera(f, mid, at);
    let shake = jolt(f);
    let up = level + (shot.height - level) * shot.level + shake + shot.elevation + rise;
    let solid = borrowed::walled(&f.data, f.arena);
    let look = above_the_cut(solid, up, shot.height + shake, shot.d, shot.fov, near);
    Lens { eye: Vec3::new(at.x, up, at.y), target: Vec3::new(mid.x, look, mid.y), fov: shot.fov, near }
}

pub fn group_lens(m: &Melee, aspect: f32) -> Lens {
    let Some(duel) = &m.duel else { return wide_lens(m, aspect) };
    let one = duel_lens(&m.f, aspect);
    let t = smooth(f32::from(duel.age) / CLOSE_IN);
    if t >= 1. {
        return one;
    }
    let all = wide_lens(m, aspect);
    let ease = |a: f32, b: f32| a + (b - a) * t;
    Lens {
        eye: all.eye.lerp(one.eye, t),
        target: all.target.lerp(one.target, t),
        fov: ease(all.fov, one.fov),
        near: ease(all.near, one.near),
    }
}

// Everybody stays in the frame. The eye is higher than in a duel, so that
// those behind remain visible.
fn wide_lens(m: &Melee, aspect: f32) -> Lens {
    let mut fov = vertical(crate::fight::FIGHT_FOV);
    if aspect < 4. / 3. {
        fov = 2. * ((fov * 0.5).tan() * (4. / 3.) / aspect.max(0.01)).atan();
    }
    let half = (fov * 0.5).tan() * aspect.max(0.25);
    let toward = m.lens.right.perp();
    let mid = m.lens.mid;
    let shown: Vec<Vec2> = (0..SEATS).filter(|&i| m.shown(i)).map(|i| m.seats[i].player.pos).collect();
    let fit = |p: &Vec2| {
        let d = *p - mid;
        d.dot(toward) + (d.dot(m.lens.right).abs() + 0.95) / half
    };
    let mut d = shown.iter().map(fit).fold(0., f32::max).max(4.4 + 0.42 * m.lens.width);
    // The floor of a borrowed arena can end at its walls. Stay close to the
    // ring there and see as much through a wider lens.
    let ring = ring_edge(&m.f.data, m.f.arena, mid, toward);
    let edge = ring + BEHIND_RING;
    let walled = borrowed::walled(&m.f.data, m.f.arena);
    if walled && d > edge {
        // The closest fighter needs room for his head as well.
        let front = shown.iter().map(|p| (*p - mid).dot(toward)).fold(0., f32::max);
        let tall = HEADROOM * aspect.max(0.25);
        d = edge.max(d / WIDEST).max((front + tall / (half * WIDEST)).min(d));
        let need = |p: &Vec2| {
            let v = *p - mid;
            (v.dot(m.lens.right).abs() + 0.95).max(tall) / (d - v.dot(toward)).max(1.)
        };
        let wide = shown.iter().map(need).fold(half, f32::max).min(half * WIDEST);
        fov = 2. * (wide / aspect.max(0.25)).atan();
    }
    let eye = mid + toward * d;
    let (near, rise) = wall_lens(&m.f.data, m.f.arena, &shown, mid, eye);
    let shake = scenery::shake(&m.f);
    let height = 1.55 + 0.10 * (d - 5.).max(0.) + rise;
    let mut down = tilt(height, if walled { KERB } else { 0. }, d, fov, near);
    if m.f.arena == CATHEDRAL && d > ring {
        down = down.min((height / (d - ring + 0.2)).atan() - fov * 0.5);
    }
    let look = height - d * down.tan();
    Lens { eye: Vec3::new(eye.x, height + shake, eye.y), target: Vec3::new(mid.x, look + shake, mid.y), fov, near }
}

impl View {
    pub(super) fn brawl(
        &mut self,
        data: &Catalog,
        g: &Session,
        m: &Melee,
        aspect: f32,
        s: &mut Scene,
    ) -> Result<[[f32; 3]; 2]> {
        let f = &m.f;
        s.tick = f.ticks;
        let lens = group_lens(m, aspect);
        (s.eye, s.target, s.fov) = (lens.eye.into(), lens.target.into(), lens.fov);
        if f.arena == 5 {
            s.ambient = [0.60, 0.69, 0.99];
            s.lights[2] = Light { toward: [-0.98, 0.18, 0.], color: [0.22, 0.22, 0.45] };
            s.lights[0].color = [0.29, 0.55, 0.94];
            s.lights[1].color = [0.26, 0.43, 0.78];
        }
        let floor = self.floor(data, f);
        if let Some((i, t)) = m.entrance() {
            return self.opening(data, g, m, (i, t), (aspect, s));
        }
        // Not for an entrance: its lens is close enough to cut the fighter open.
        s.clip[0] = lens.near.max(s.clip[0]);
        let stage = self.arena(data, f.arena)?;
        stage.half = m.lens.width * 0.5;
        stage.sight = batch::Sight::new(s, aspect);
        stage.wide = borrowed::wide(s.fov, aspect);
        stage.stage(s, Some((m.lens.mid, m.lens.right.perp())), Wear::new(f, floor))?;
        let picks = group_picks(g);
        let mut placed = Vec::with_capacity(SEATS);
        let mut flights: Vec<Flight> = vec![];
        let who: Vec<_> =
            m.seats.iter().zip(&picks).map(|(s, &p)| data.flair(s.player.fighter, data.model(p))).collect();
        let moves: Vec<_> = m.seats.iter().zip(&who).map(|(s, &w)| s.player.moves(w)).collect();
        self.flashes.begin(data, &[&who[..], &moves].concat(), f.arena, f.ticks, m.seats[0].player.pos)?;
        for (i, seat) in m.seats.iter().enumerate() {
            let p = &seat.player;
            let costume = data.model(picks[i]);
            let book = m.book(i);
            let source = &f.data.fighters[p.origin()];
            let (motion, frame, receiving) = p.motion(book);
            let mut slot = motion;
            let mut facing = p.facing(m.toward(i));
            let frame = if p.action == Action::ProneRise && slot == 0x81b7 { frame.saturating_sub(5) } else { frame };
            let looped = matches!(
                p.action,
                Action::Idle | Action::Step(_) | Action::Block(_) | Action::CrouchWalk | Action::SideWalk(_)
            ) && !p.recovering();
            let mut victim = if let Action::Ground(crate::fight::Landing::Throw(hand)) = p.action
                && slot == 0xffff
            {
                Some(source.throws[hand].victim.as_slice())
            } else if receiving && slot & 0xc000 == 0x4000 {
                Some(source.reactions.get(&slot).context("Missing target reaction")?.frames.as_slice())
            } else {
                None
            };
            let grip = m.held(i);
            if let Some(grip) = grip {
                let t = &m.book(grip.attacker).throws[grip.pair.hand];
                facing = grip.pair.axis;
                (slot, victim) = if i == grip.attacker { (t.attacker, None) } else { (0xffff, Some(&t.victim[..])) };
            }
            let fighter = self.dressed(i + 1, &costume.file, None)?;
            let pose = BattlePose {
                receiving: receiving && matches!(p.action, Action::Guard(..) | Action::Stun(..)) && p.frame > 0,
                slot,
                frame,
                looped: looped && grip.is_none(),
                victim,
                acting: &Default::default(),
                copied: None,
            };
            let bones = fighter.fight(data, p, pose)?;
            let mut bones = fighter.place(bones, p.pos, facing)?;
            for b in &mut bones {
                b.w_axis.y += p.raise();
            }
            let head = if grip.is_none() { gaze::Head::read(&fighter.data, &bones) } else { None };
            if let Some(head) = head {
                let gap = seat.player.pos.distance(m.seats[seat.foe].player.pos);
                flights.extend(Flight::from(p, book, head, facing, gap));
            }
            let doing = match grip {
                Some(grip) => {
                    let (side, other) = if i == grip.attacker { (0, seat.foe) } else { (1, grip.attacker) };
                    let throw = &m.book(grip.attacker).throws[grip.pair.hand];
                    Some(Doing::held(throw, grip.pair.hand, grip.pair.frame, side, [moves[i], moves[other]]))
                }
                None => Doing::of(p, book, source, [moves[i], p.origin()]),
            };
            let joints = flashes::joints(&fighter.data, &bones);
            self.flashes.watch(&data.combat.flashes, i, doing, &joints, facing);
            placed.push((bones, head, Sample { tick: s.tick, slot, frame, cinematic: false }));
        }
        let heads: Vec<_> = placed.iter().map(|p| p.1).collect();
        for (i, (mut bones, _, sample)) in placed.into_iter().enumerate() {
            let seat = &m.seats[i];
            let fighter = self.slots[i + 1].as_mut().context("missing placed fighter")?;
            let aim = gaze::aim(&seat.player, heads[i], heads[seat.foe].map(gaze::Head::focus));
            fighter.poser.gaze.apply(&fighter.data, &mut bones, aim, sample, Playback::Live);
            fighter.drape(data.model(picks[i]), &mut bones, sample, Playback::Live)?;
            if let Some(rig) = &data.model(picks[i]).loose {
                self.flashes.glow(&data.combat.flashes, who[i], &rig.aura, &fighter.data, &bones);
            }
            fighter.animate(s, &bones, &[], None)?;
        }
        if let Some(h) = f.impact {
            sparks(s, h, false);
        }
        if let Some(hit) = f.thud {
            scenery::dust(s, hit, f.ticks);
        }
        flight::draw(s, &flights);
        self.flashes.struck(&data.combat.flashes, f.impact, 0.);
        self.flashes.draw(&data.combat.flashes, data.vapor(f.arena), s)?;
        Ok(ends(m))
    }

    // One fighter alone, as the disc shows the entrances before a duel.
    fn opening(
        &mut self,
        data: &Catalog,
        g: &Session,
        m: &Melee,
        (i, t): (usize, u16),
        (aspect, s): (f32, &mut Scene),
    ) -> Result<[[f32; 3]; 2]> {
        let p = &m.seats[i].player;
        let book = &data.combat.fighters[p.fighter];
        let clip = m.opening[i].as_ref();
        let bank = data.arcade.scenes.get(p.fighter).and_then(|s| s.acting.as_ref());
        let [acting, _] = match (clip, bank) {
            (Some(clip), Some(bank)) => self.acting.cast(&bank.file, 0, clip, t)?,
            _ => Default::default(),
        };
        let facing = m.toward(i);
        let mut mid = p.pos;
        if let Some(shot) = &acting.shot {
            shot.apply(s);
            mid = Vec2::ZERO;
            // The key light alone leaves the eyes black.
            s.ambient = [0.79, 0.78, 0.77];
            let toward = (Vec3::from(s.eye) - Vec3::from(s.target)).normalize().into();
            s.lights[1] = Light { toward, color: [0.32, 0.30, 0.27] };
        } else {
            let done = f32::from(t) / f32::from(m.span(i));
            let side = if i % 2 == 0 { -1. } else { 1. };
            let toward = m.lens.right.perp().rotate(Vec2::from_angle((0.88 + 0.65 * done) * side));
            let eye = mid + toward * (3.68 - 1.35 * done);
            let height = 1.04 + 0.29 * done;
            (s.eye, s.target) = ([eye.x, height + 0.03, eye.y], [mid.x, height, mid.y]);
        }
        let toward = (Vec2::new(s.eye[0], s.eye[2]) - mid).normalize_or(Vec2::Y);
        let floor = self.floor(data, &m.f);
        let stage = self.arena(data, m.f.arena)?;
        stage.sight = None;
        stage.wide = borrowed::wide(s.fov, aspect);
        stage.stage(s, Some((mid, toward)), Wear::new(&m.f, floor))?;
        let pick = group_picks(g)[i];
        let costume = data.model(pick);
        let who = data.flair(p.fighter, costume);
        self.flashes.begin(data, &[who], m.f.arena, m.f.ticks, m.seats[0].player.pos)?;
        let fighter = self.dressed(i + 1, &costume.file, None)?;
        let slot = clip.map_or(book.intro, |c| c.slot);
        let pose =
            BattlePose { receiving: false, slot, frame: t, looped: false, victim: None, acting: &acting, copied: None };
        let mut bones = fighter.battle(book, &data.combat.common, pose)?;
        if acting.shot.is_none() {
            // The camera of the disc follows the recorded way instead.
            bones = fighter.place(bones, p.pos, facing)?;
        }
        let joints = flashes::joints(&fighter.data, &bones);
        let doing = clip.map(|c| Doing::acts(c, t, 0, [who; 2]));
        let toward = if acting.shot.is_some() { Vec2::Y } else { facing };
        let root = bones[0].transform_point3(Vec3::ZERO);
        let sample = Sample { tick: s.tick, slot, frame: t, cinematic: acting.shot.is_some() };
        fighter.poser.gaze.apply(&fighter.data, &mut bones, None, sample, Playback::Live);
        fighter.drape(costume, &mut bones, sample, Playback::Live)?;
        fighter.animate(s, &bones, &[], None)?;
        self.flashes.watch(&data.combat.flashes, i, doing, &joints, toward);
        self.flashes.draw(&data.combat.flashes, data.vapor(m.f.arena), s)?;
        Ok([[root.x, 0., root.z]; 2])
    }
}

pub(super) fn group_picks(g: &Session) -> [crate::Pick; SEATS] {
    g.party.link.as_ref().map_or(g.party.picks, |l| l.setup.picks)
}
// The two ends of the group. The shadow is sharp between them.
pub(super) fn ends(m: &Melee) -> [[f32; 3]; 2] {
    let along = |i: &usize| m.seats[*i].player.pos.dot(m.lens.right);
    let order = |a: &usize, b: &usize| along(a).total_cmp(&along(b));
    let at = |i: Option<usize>| m.seats[i.unwrap_or(0)].player.pos;
    [at((0..SEATS).min_by(order)), at((0..SEATS).max_by(order))].map(|p| [p.x, 0., p.y])
}
