//! The picture of a Tekken Force stage. The soldiers of Tekken 4 have the
//! skeleton of the fighters, so both take the same motions.
use super::*;
use crate::{
    book::CLIP,
    fight::raid::{BOSS, HEROES, Raid, Scene as Moment, Seat},
};

pub(super) const TROOP: usize = 8;
const TROOPS: usize = 12;
pub(super) const CHIEF: usize = TROOP + TROOPS;
// Soldiers closer to the lens than this are not drawn.
const CLEAR: f32 = 2.;
// The marks for items use the numbers of the next slot.
const MARK: u32 = (CHIEF as u32 + 1) * 4096;
const MARKS: usize = 10;
const TYPES: usize = 6;
const FOV: f32 = 46.5;

pub fn raid_lens(r: &Raid, aspect: f32) -> Lens {
    let mut fov = vertical(FOV);
    if aspect < 4. / 3. {
        fov = 2. * ((fov * 0.5).tan() * (4. / 3.) / aspect.max(0.01)).atan();
    }
    let up = Vec3::Y * scenery::shake(&r.f);
    let eye = r.lens.eye + up;
    let d = eye.distance(r.lens.at);
    // Look through a wall that stands right behind the players.
    // The cut never reaches a player.
    let view = (r.lens.at - r.lens.eye).normalize_or(Vec3::X);
    let depth = |s: &Seat| (Vec3::new(s.player.pos.x, s.floor + 1., s.player.pos.y) - r.lens.eye).dot(view);
    let first = r.seats[..r.heroes].iter().filter(|s| s.present).map(depth).fold(f32::MAX, f32::min);
    let near = if r.lens.exit < d { (d - r.lens.exit + 0.15).min(first - 0.6).max(0.) } else { 0. };
    Lens { eye, target: r.lens.at + up, fov, near }
}

/// What the picture needs: the stage, the players and the boss, and two
/// soldiers of each type to begin with.
pub(super) fn raid_cast<'a>(data: &'a Catalog, r: &Raid, g: &Session) -> Vec<(usize, &'a str, Outfit<'a>)> {
    let Some(force) = &data.force else { return vec![] };
    let mut list = vec![(0, force.stages[r.stage].file.as_str(), None)];
    for i in 0..r.heroes {
        list.push((i + 1, data.model(g.raid_pick(r, i)).file.as_str(), None));
    }
    list.push((CHIEF, data.model(g.raid_pick(r, BOSS)).file.as_str(), None));
    list.extend((0..TROOPS).map(|i| (TROOP + i, force.soldiers[i % TYPES].as_str(), None)));
    list
}

#[derive(Default)]
pub(super) struct Troop {
    // The model of each soldier's seat, and whether the marks are loaded.
    slots: [Option<usize>; TROOPS],
    // The model and the age of each body in the last picture that moved it.
    drawn: [Option<(usize, u16)>; BOSS + 1],
    marks: bool,
}

impl View {
    /// Load at most one more model. The soldiers may have changed places.
    pub(super) fn prepare_raid(&mut self, data: &Catalog, g: &Session, r: &Raid) -> Result<bool> {
        let force = data.force.as_ref().context("missing Tekken Force")?;
        let first = self.slots[TROOP..CHIEF].iter().any(Option::is_none);
        for (slot, file, _) in raid_cast(data, r, g) {
            if (TROOP..CHIEF).contains(&slot) && !first {
                continue;
            }
            if self.slots[slot].as_ref().is_some_and(|m| m.file == file) {
                continue;
            }
            if slot == 0 {
                let ground = &r.land.force.stages[r.stage];
                let props: Vec<_> = ground
                    .barriers
                    .iter()
                    .map(|b| crate::book::Prop {
                        min: [0.; 2],
                        max: [0.; 2],
                        intact: b.intact.clone(),
                        broken: b.broken.clone(),
                        pieces: b.pieces.clone(),
                        ..Default::default()
                    })
                    .collect();
                let nodes = |o: &crate::force::Object| match o.open {
                    Some(_) => o.nodes.iter().map(|n| *n as u16).collect(),
                    None => vec![],
                };
                let doors: Vec<_> = r.rules.stage.objects.iter().map(nodes).collect();
                self.slots[0] = None;
                self.slots[0] = Some(Model::load_with(file, 0, None, &props, &doors)?);
                self.shade.reset();
            } else {
                self.dressed(slot, file, None)?;
            }
            return Ok(false);
        }
        if !self.troop.marks {
            marks()?;
            self.troop.marks = true;
        }
        let boss = mimic::style(r.bosses[r.stage], r.f.luck, r.stage as u16 + 1, BOSS);
        let heroes = r.seats[..r.heroes].iter().enumerate().map(|(i, s)| (i + 1, s.player.fighter, s.player.style));
        for (slot, id, style) in heroes.chain([(CHIEF, r.bosses[r.stage], boss)]) {
            if self.slots[slot].as_mut().context("missing fighter")?.learn(data, id, style)? {
                return Ok(false);
            }
        }
        self.assign(force, r)
    }

    // Every soldier keeps its model. A new one takes a free model of its
    // type if there is one.
    fn assign(&mut self, force: &crate::ForceIndex, r: &Raid) -> Result<bool> {
        let file = |k: usize| force.soldiers.get(r.seats[HEROES + k].player.fighter.saturating_sub(r.land.first));
        for k in 0..TROOPS {
            let here = r.seats[HEROES + k].present;
            let fits = |slot: usize| self.slots[slot].as_ref().map(|m| &m.file) == file(k);
            if !here || self.troop.slots[k].is_some_and(|s| !fits(s)) {
                self.troop.slots[k] = None;
            }
        }
        for k in (0..TROOPS).filter(|&k| r.seats[HEROES + k].present) {
            if self.troop.slots[k].is_some() {
                continue;
            }
            let free = |s: &usize| !self.troop.slots.contains(&Some(*s));
            let fits = |s: &usize| self.slots[*s].as_ref().map(|m| &m.file) == file(k);
            let slot = (TROOP..CHIEF).find(|s| free(s) && fits(s));
            // Replace a type that has several models at rest.
            let spare = |s: &usize| {
                let name = self.slots[*s].as_ref().map(|m| &m.file);
                (TROOP..CHIEF).filter(|o| free(o) && self.slots[*o].as_ref().map(|m| &m.file) == name).count()
            };
            let slot = slot.or_else(|| (TROOP..CHIEF).filter(free).max_by_key(spare)).context("too many soldiers")?;
            self.dressed(slot, file(k).context("unknown soldier")?, None)?;
            self.troop.slots[k] = Some(slot);
        }
        Ok(true)
    }

    pub(super) fn assault(&mut self, data: &Catalog, g: &Session, r: &Raid, aspect: f32, s: &mut Scene) -> Result<()> {
        let force = data.force.as_ref().context("missing Tekken Force")?;
        let air = &force.stages[r.stage].air;
        borrowed::light(s, air);
        if !r.rules.fog {
            s.fog = None;
        }
        s.tick = r.f.ticks;
        let lens = raid_lens(r, aspect);
        (s.eye, s.target, s.fov) = (lens.eye.into(), lens.target.into(), lens.fov);
        s.clip = [lens.near.max(0.1), 400.];
        let sight = batch::Sight::new(s, aspect);
        let stage = self.slots[0].as_mut().context("missing stage")?;
        stage.sight = batch::Sight::new(s, aspect);
        stage.wide = borrowed::wide(s.fov, aspect);
        let objects = r.rules.stage.objects.iter().zip(&r.rules.doors);
        stage.doors = objects
            .map(|(o, d)| {
                let pivot = Vec3::from(o.pivot) * 0.001;
                r.rules.stands(o.id).then(|| {
                    Mat4::from_translation(pivot)
                        * Mat4::from_rotation_y(d.turn)
                        * Mat4::from_translation(d.shift * 0.001 - pivot)
                })
            })
            .collect();
        let burst = r.burst.filter(|b| b.0 < 32).map(|(_, tick, at, way)| {
            let up = r.terrain.height(at).unwrap_or(0.);
            (Vec3::new(at.x, up + 0.9, at.y), way, r.f.ticks.wrapping_sub(tick))
        });
        let prop = r.burst.map_or(0, |b| b.0.min(31) as u8);
        let wear =
            Wear { broken: r.f.broken, burst: burst.filter(|b| b.2 < scenery::FLIGHT), prop, ..Default::default() };
        stage.stage(s, None, wear)?;

        let lead = &r.seats[r.lead()];
        let who = |i: usize| data.flair(r.seats[i].player.fighter, data.model(g.raid_pick(r, i)));
        // The soldiers have no effects of their own.
        let cast: Vec<_> = (0..HEROES).chain([BOSS]).filter(|&i| r.seats[i].present).map(who).collect();
        let moves = |i: usize| r.seats[i].player.moves(who(i));
        let learnt = (0..HEROES).chain([BOSS]).filter(|&i| r.seats[i].present).map(moves);
        let cast: Vec<_> = cast.into_iter().chain(learnt).collect();
        self.flashes.begin(data, &cast, r.f.arena, r.f.ticks, lead.player.pos)?;
        let mut placed = Vec::with_capacity(BOSS + 1);
        for (i, seat) in r.seats.iter().enumerate().take(BOSS + 1) {
            let blinks = seat.down > 120 && i >= HEROES && i != BOSS && seat.down / 3 % 2 == 0;
            let at = Vec3::new(seat.player.pos.x, seat.floor + 0.9, seat.player.pos.y);
            let seen = sight.as_ref().is_none_or(|v| v.sees(batch::Ball { at, radius: 1.4 }));
            // A body right before the lens would hide the fight.
            let gap = (at - lens.eye).dot((lens.target - lens.eye).normalize_or(Vec3::X));
            let hides = (HEROES..BOSS).contains(&i) && gap < (lens.near + 0.6).max(CLEAR);
            if !seat.present || blinks || !seen || hides {
                continue;
            }
            let slot = match i {
                BOSS => CHIEF,
                _ if i < HEROES => i + 1,
                _ => self.troop.slots[i - HEROES].context("soldier without a model")?,
            };
            // Soldiers in the background move at half the rate.
            let busy = r.seats[..r.heroes].iter().any(|h| h.foe == i || h.player.pos.distance(seat.player.pos) < 4.5);
            let drawn = self.troop.drawn[i] == Some((slot, seat.age.wrapping_sub(1)));
            if (HEROES..BOSS).contains(&i) && !busy && drawn && !r.f.paused {
                let model = self.slots[slot].as_ref().context("missing soldier")?;
                s.meshes.extend(model.parts.iter().map(|p| p.id));
                continue;
            }
            self.troop.drawn[i] = Some((slot, seat.age));
            let (bones, head, sample) = self.stance(data, r, i, slot)?;
            if i < HEROES || i == BOSS {
                let model = self.slots[slot].as_ref().context("missing fighter")?;
                let joints = flashes::joints(&model.data, &bones);
                let p = &seat.player;
                let doing = match r.held(i) {
                    Some(grip) => {
                        let (side, other) = if i == grip.attacker { (0, seat.foe) } else { (1, grip.attacker) };
                        let throw = &r.book(grip.attacker).throws[grip.pair.hand];
                        let other = r.seats.get(other).map_or(usize::MAX, |s| s.player.style);
                        Some(Doing::held(throw, grip.pair.hand, grip.pair.frame, side, [moves(i), other]))
                    }
                    None => Doing::of(p, r.book(i), &data.combat.fighters[p.origin()], [moves(i), p.origin()]),
                };
                self.flashes.watch(&data.combat.flashes, i.min(HEROES), doing, &joints, p.facing(r.toward(i)));
            }
            placed.push((i, slot, bones, head, sample));
        }
        let heads: Vec<_> = placed.iter().map(|p| (p.0, p.3)).collect();
        let head = |seat: usize| heads.iter().find(|h| h.0 == seat).and_then(|h| h.1);
        for (i, slot, mut bones, own, sample) in placed {
            let seat = &r.seats[i];
            let model = self.slots[slot].as_mut().context("missing placed fighter")?;
            if i < HEROES || i == BOSS {
                let aim = gaze::aim(&seat.player, own, head(seat.foe).map(gaze::Head::focus));
                model.poser.gaze.apply(&model.data, &mut bones, aim, sample, Playback::Live);
                let costume = data.model(g.raid_pick(r, i));
                model.drape(costume, &mut bones, sample, Playback::Live)?;
                if let Some(rig) = &costume.loose {
                    self.flashes.glow(&data.combat.flashes, who(i), &rig.aura, &model.data, &bones);
                }
            }
            // Charged fists glow.
            let glow = seat.charge > 0 && (seat.charge > 120 || (seat.charge / 6).is_multiple_of(2));
            let pulse = 1. + 0.35 * (f32::from(seat.charge) * 0.2).sin();
            model.animate(s, &bones, &[], glow.then_some([1.5 * pulse, 1.15 * pulse, 0.6]))?;
        }
        self.items(r, s)?;
        if let Some(h) = r.f.impact {
            let up = r.seats[r.lead()].floor;
            sparks(s, crate::fight::Impact { height: h.height + up, ..h }, false);
        }
        self.flashes.struck(&data.combat.flashes, r.f.impact, lead.floor);
        self.flashes.draw(&data.combat.flashes, None, s)?;
        if let Some(hit) = r.f.thud {
            let up = r.seats[hit.side.min(BOSS)].floor;
            scenery::dust(s, crate::fight::walls::Thud { height: hit.height + up, ..hit }, r.f.ticks);
        }
        let (toward, dark) = borrowed::shadow(Some(air));
        let at = |v: &Seat| [v.player.pos.x, lead.floor, v.player.pos.y];
        let near = |v: &&Seat| v.present && v.player.pos.distance(lead.player.pos) < 5.;
        let far = |v: &&Seat| (v.player.pos.distance(lead.player.pos) * 100.) as i32;
        let other = r.seats[..=BOSS].iter().filter(near).max_by_key(far).unwrap_or(lead);
        s.shadow = Some(Shadow { toward, floor: lead.floor, alpha: dark, around: [at(lead), at(other)] });
        self.shade(s)
    }

    // The bones of one body in its place.
    fn stance(
        &mut self,
        data: &Catalog,
        r: &Raid,
        i: usize,
        slot: usize,
    ) -> Result<(Vec<Mat4>, Option<gaze::Head>, Sample)> {
        let seat = &r.seats[i];
        let p = &seat.player;
        let book = r.book(i);
        let source = &data.combat.fighters[p.origin()];
        let (motion, frame, receiving) = p.motion(book);
        let mut motion = motion;
        let mut facing = p.facing(r.toward(i));
        let frame = if p.action == Action::ProneRise && motion == 0x81b7 { frame.saturating_sub(5) } else { frame };
        let looped = matches!(
            p.action,
            Action::Idle | Action::Step(_) | Action::Block(_) | Action::CrouchWalk | Action::SideWalk(_) | Action::Run
        ) && !p.recovering();
        let own;
        let mut victim = if let Action::Ground(crate::fight::Landing::Throw(hand)) = p.action
            && motion == 0xffff
        {
            Some(source.throws[hand].victim.as_slice())
        } else if motion & 0xe000 == CLIP {
            // A motion of the soldiers, one pose at a time.
            let clip = r.land.force.clips.get(usize::from(motion & !CLIP)).context("unknown soldier motion")?;
            let count = clip.len().max(1);
            let k = if looped { usize::from(frame) % count } else { usize::from(frame).min(count - 1) };
            own = [clip.get(k).context("empty soldier motion")?.map(|t| t.map(f32::from))];
            Some(&own[..])
        } else if receiving && motion & 0xc000 == 0x4000 {
            Some(source.reactions.get(&motion).context("Missing target reaction")?.frames.as_slice())
        } else {
            None
        };
        let grip = r.held(i);
        if let Some(grip) = grip {
            let t = &r.book(grip.attacker).throws[grip.pair.hand];
            facing = grip.pair.axis;
            (motion, victim) = if i == grip.attacker { (t.attacker, None) } else { (0xffff, Some(&t.victim[..])) };
        }
        let model = self.slots[slot].as_mut().context("missing fighter")?;
        let pose = BattlePose {
            receiving: receiving && matches!(p.action, Action::Guard(..) | Action::Stun(..)) && p.frame > 0,
            slot: motion,
            frame,
            looped: looped && grip.is_none(),
            victim,
            acting: &Default::default(),
            copied: None,
        };
        let bones = model.fight(data, p, pose)?;
        let mut bones = model.place(bones, p.pos, facing)?;
        for b in &mut bones {
            b.w_axis.y += p.raise() + seat.floor;
        }
        let head =
            if grip.is_none() && (i < HEROES || i == BOSS) { gaze::Head::read(&model.data, &bones) } else { None };
        Ok((bones, head, Sample { tick: r.f.ticks, slot: motion, frame, cinematic: false }))
    }

    // Cases that turn on the floor. The disc's own models of the items are
    // not among the converted files.
    fn items(&mut self, r: &Raid, s: &mut Scene) -> Result<()> {
        for (k, item) in r.rules.items.iter().enumerate().take(MARKS) {
            let at = item.at * 0.001;
            let floor = r.terrain.height(Vec2::new(at.x, at.z)).unwrap_or(0.);
            let size = item.half() * 0.001;
            let bob = 0.04 * (r.f.ticks as f32 * 0.07).sin();
            let place = Mat4::from_translation(Vec3::new(at.x, floor + at.y + size + 0.12 + bob, at.z))
                * Mat4::from_rotation_y(r.f.ticks as f32 * 0.05)
                * Mat4::from_scale(Vec3::new(size, size * 0.8, size * 0.62));
            let kind = usize::from(item.kind).min(4);
            let id = MARK + (kind * MARKS + k) as u32;
            let vertices: Vec<_> = cube()
                .0
                .into_iter()
                .map(|v| Vertex {
                    pos: place.transform_point3(v.pos.into()).into(),
                    normal: place.transform_vector3(Vec3::from_slice(&v.normal[..3])).normalize().extend(0.).into(),
                    ..v
                })
                .collect();
            ensure!(scene::mesh_move(id, &vertices), "Cannot move item");
            s.meshes.push(id);
        }
        Ok(())
    }
}

fn cube() -> (Vec<Vertex>, Vec<u32>) {
    let (mut vertices, mut indices) = (vec![], vec![]);
    for n in [Vec3::X, Vec3::NEG_X, Vec3::Y, Vec3::NEG_Y, Vec3::Z, Vec3::NEG_Z] {
        let up = if n.y == 0. { Vec3::Y } else { Vec3::Z };
        let right = up.cross(n);
        let first = vertices.len() as u32;
        for (x, y) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
            vertices.push(Vertex {
                pos: (n + right * x + up * y).into(),
                normal: n.extend(0.).into(),
                uv: [0.5 + 0.5 * x, 0.5 - 0.5 * y],
                color: [1.; 4],
                material: [0.3, 24., 0.25, 1.],
            });
        }
        indices.extend([0, 1, 2, 0, 2, 3].map(|i| first + i));
    }
    (vertices, indices)
}

// A white case with a cross for each size of life, a golden one with a bolt
// for a charge and a blue one with a star for a bonus.
fn label(kind: usize) -> Vec<u8> {
    let (back, sign) = [
        ([236, 240, 236], [40, 170, 70]),
        ([236, 240, 236], [235, 120, 20]),
        ([236, 240, 236], [215, 30, 40]),
        ([255, 190, 40], [120, 30, 0]),
        ([40, 90, 220], [255, 235, 120]),
    ][kind];
    let mut out = Vec::with_capacity(64 * 64 * 4);
    for y in 0..64 {
        for x in 0..64 {
            let (u, v) = ((x as f32 - 31.5) / 32., (y as f32 - 31.5) / 32.);
            let inside = match kind {
                0..=2 => u.abs().max(v.abs()) < 0.62 && u.abs().min(v.abs()) < 0.2,
                3 => {
                    let lean = u + v * 0.35;
                    (v < 0.12 && v > -0.7 && (lean - 0.12).abs() < 0.2)
                        || (v > -0.12 && v < 0.7 && (lean + 0.12).abs() < 0.2)
                }
                _ => {
                    let a = (u.atan2(-v) * 5. / std::f32::consts::TAU).rem_euclid(1.) - 0.5;
                    Vec2::new(u, v).length() < 0.3 + 0.4 * (a.abs() * 2.).powi(2)
                }
            };
            let edge = u.abs().max(v.abs()) > 0.88;
            let c = if inside { sign } else { back };
            let k = if edge { 0.55 } else { 1. };
            out.extend(c.map(|c: u8| (f32::from(c) * k) as u8));
            out.push(255);
        }
    }
    out
}
fn marks() -> Result<()> {
    let (vertices, indices) = cube();
    for kind in 0..5 {
        let material = MARK + kind as u32;
        ensure!(scene::material(material, [64, 64], Filter::Smooth, &label(kind)), "Cannot load item");
        for k in 0..MARKS {
            let id = MARK + (kind * MARKS + k) as u32;
            ensure!(scene::mesh(id, material, Surface::Actor, true, &vertices, &indices), "Cannot load item");
        }
    }
    Ok(())
}
impl Drop for Troop {
    fn drop(&mut self) {
        if !self.marks {
            return;
        }
        for i in 0..5 * MARKS as u32 {
            scene::mesh(MARK + i, 0, Surface::Scenery, false, &[], &[]);
        }
        for i in 0..5 {
            scene::material(MARK + i, [0, 0], Filter::Smooth, &[]);
        }
    }
}

/// The lens may load the rest behind the card of the stage.
pub fn raid_shows(r: &Raid) -> bool {
    matches!(r.scene, Moment::Play | Moment::Down(_))
}
