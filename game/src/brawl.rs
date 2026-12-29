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

const BEHIND_RING: f32 = 1.2;
const WIDEST: f32 = 1.5;
// From the middle of the picture to above a standing fighter.
const HEADROOM: f32 = 1.3;

// How far the ring of a borrowed arena reaches from MID. The ring is convex,
// so this changes without jumps.
fn ring_edge(data: &crate::book::Combat, arena: usize, mid: Vec2, toward: Vec2) -> f32 {
    if data.solid.get(arena).is_none_or(Vec::is_empty) {
        return f32::INFINITY;
    }
    let reach = data.arenas[arena].iter().filter_map(|w| {
        let n = Vec2::from(w.normal);
        let outward = -toward.dot(n);
        (outward > 0.001).then(|| ((mid - Vec2::from(w.a)).dot(n) / outward).max(0.))
    });
    reach.fold(f32::INFINITY, f32::min)
}

// How far down the lens looks, in radians. Where the near plane cuts the floor
// that the lower edge shows, the lens looks up until the floor fills it again.
fn tilt(height: f32, d: f32, fov: f32, near: f32) -> f32 {
    let down = ((height - 0.98) / d.max(0.1)).atan();
    let steepest = (height * (fov * 0.5).cos() / (near * 1.04)).min(1.).asin();
    down.min(steepest - fov * 0.5)
}

// Everybody stays in the frame. The eye is higher than in a duel, so that
// those behind remain visible.
pub fn group_lens(m: &Melee, aspect: f32) -> Lens {
    let mut fov = vertical(crate::fight::FIGHT_FOV);
    if aspect < 4. / 3. {
        fov = 2. * ((fov * 0.5).tan() * (4. / 3.) / aspect.max(0.01)).atan();
    }
    let half = (fov * 0.5).tan() * aspect.max(0.25);
    let toward = m.lens.right.perp();
    let mid = m.lens.mid;
    let shown: Vec<Vec2> = (0..SEATS).filter(|&i| m.alive(i)).map(|i| m.seats[i].player.pos).collect();
    let fit = |p: &Vec2| {
        let d = *p - mid;
        d.dot(toward) + (d.dot(m.lens.right).abs() + 0.95) / half
    };
    let mut d = shown.iter().map(fit).fold(0., f32::max).max(4.4 + 0.42 * m.lens.width);
    // The floor of a borrowed arena can end at its walls. Stay close to the
    // ring there and see as much through a wider lens.
    let edge = ring_edge(&m.f.data, m.f.arena, mid, toward) + BEHIND_RING;
    if d > edge {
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
    let look = height - d * tilt(height, d, fov, near).tan();
    Lens { eye: Vec3::new(eye.x, height + shake, eye.y), target: Vec3::new(mid.x, look + shake, mid.y), fov, near }
}

impl View {
    pub(super) fn brawl(&mut self, data: &Catalog, g: &Session, m: &Melee, aspect: f32, s: &mut Scene) -> Result<()> {
        let f = &m.f;
        s.tick = f.ticks;
        let lens = group_lens(m, aspect);
        (s.eye, s.target, s.fov) = (lens.eye.into(), lens.target.into(), lens.fov);
        s.clip[0] = lens.near.max(s.clip[0]);
        if f.arena == 5 {
            s.ambient = [0.60, 0.69, 0.99];
            s.lights[2] = Light { toward: [-0.98, 0.18, 0.], color: [0.22, 0.22, 0.45] };
            s.lights[0].color = [0.29, 0.55, 0.94];
            s.lights[1].color = [0.26, 0.43, 0.78];
        }
        let stage = self.arena(data, f.arena)?;
        stage.half = m.lens.width * 0.5;
        stage.sight = batch::Sight::new(s, aspect);
        stage.stage(s, Some((m.lens.mid, m.lens.right.perp())), Wear::new(f))?;
        let picks = group_picks(g);
        let mut placed = Vec::with_capacity(SEATS);
        let mut flights: Vec<Flight> = vec![];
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
            };
            let bones = fighter.battle(book, &data.combat.common, pose)?;
            let mut bones = fighter.place(bones, p.pos, facing)?;
            for b in &mut bones {
                b.w_axis.y += p.raise();
            }
            let head = if grip.is_none() { gaze::Head::read(&fighter.data, &bones) } else { None };
            if let Action::Attack(id) = seat.player.action
                && let Some(blow) = m.book(i).strikes.get(&id)
                && let Some(head) = &head
            {
                let gap = seat.player.pos.distance(m.seats[seat.foe].player.pos);
                flights.extend(Flight::of(blow, seat.player.frame, head.eyes(), facing, gap));
            }
            placed.push((bones, head, Sample { tick: s.tick, slot, frame, cinematic: false }));
        }
        let heads: Vec<_> = placed.iter().map(|p| p.1).collect();
        for (i, (mut bones, _, sample)) in placed.into_iter().enumerate() {
            let seat = &m.seats[i];
            let fighter = self.slots[i + 1].as_mut().context("missing placed fighter")?;
            let aim = gaze::aim(&seat.player, heads[i], heads[seat.foe].map(gaze::Head::focus));
            fighter.poser.gaze.apply(&fighter.data, &mut bones, aim, sample, Playback::Live);
            fighter.drape(data.model(picks[i]), &mut bones, sample, Playback::Live)?;
            fighter.animate(s, &bones, &[], None)?;
        }
        if let Some(h) = f.impact {
            sparks(s, h, false);
        }
        if let Some(hit) = f.thud {
            scenery::dust(s, hit, f.ticks);
        }
        flight::draw(s, &flights);
        Ok(())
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
