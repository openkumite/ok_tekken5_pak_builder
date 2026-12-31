//! Run the costume's loose joints after move blending and stage placement.
//! The same state follows the waist through shared motions, throws and
//! locally baked clips. Camera motion never contributes to velocity.
use super::ModelData;
use crate::drape::{Joint, Rig, Shape};
use crate::fight::ranked::REPLAY_LOOKBACK;
use anyhow::{Context, Result, ensure};
use glam::{Mat4, Quat, Vec3};
use std::collections::VecDeque;

// Inertia is measured at a common distance, independent of strand length.
const FAR: f32 = 1000.;
const SETTLE: usize = 180;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sample {
    pub tick: u32,
    pub slot: u16,
    pub frame: u16,
    pub cinematic: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Playback {
    Live,
    Record,
    Replay,
}

#[derive(Clone)]
struct Driver {
    bone: usize,
    bind: Mat4,
    from: Mat4,
    to: Mat4,
}

#[derive(Default, Clone)]
struct Swing {
    last: Vec3,
    push: Vec3,
}

#[derive(Clone)]
pub(crate) struct Simulation {
    world: Vec<Mat4>,
    drivers: Vec<Driver>,
    rest: Vec<Mat4>,
    state: Vec<Swing>,
    previous: Option<Sample>,
    history: VecDeque<(Sample, Vec<Quat>)>,
}

fn along(m: Mat4, length: f32) -> Vec3 {
    m.w_axis.truncate() + length * m.x_axis.truncate()
}

// Inverse rotate a vector in a rigid, millimetre-space frame.
fn local(m: Mat4, v: Vec3) -> Vec3 {
    Vec3::new(m.x_axis.truncate().dot(v), m.y_axis.truncate().dot(v), m.z_axis.truncate().dot(v))
}

fn project(shape: &Shape, world: &[Mat4], tip: Vec3) -> Option<Vec3> {
    let m = world[shape.on] * Mat4::from_cols_array(&shape.place);
    let size = Vec3::from(shape.size);
    let u = local(m, tip - m.w_axis.truncate()) / size;
    let normal = match shape.kind {
        1 => u,
        2 if u.y.abs() < 0.5 => u.with_y(0.),
        4 if u.y >= 0. => u,
        _ => return None,
    };
    let radius = normal.length();
    if radius >= 1. {
        return None;
    }
    // Keep a little compliance at the surface, as in the clip baker.
    let offset = normal.try_normalize().unwrap_or(Vec3::X) * (0.95 * (1. - radius));
    Some(m.transform_point3((u + offset) * size))
}

fn aim(rest: Mat4, target: Vec3, limits: Option<&Joint>) -> Mat4 {
    let v = local(rest, target - rest.w_axis.truncate());
    let mut y = (-v.z).atan2(v.x.hypot(v.y));
    let mut z = v.y.atan2(v.x);
    if let Some(j) = limits {
        let [a, b, c, d] = j.limits;
        if j.flags & 1 != 0 {
            // Elliptical cone, encoded as inverse radii and centre.
            let radius = ((y - b) * a).hypot((z - d) * c);
            if radius > 1. {
                y = b + (y - b) / radius;
                z = d + (z - d) / radius;
            }
        } else {
            if j.flags & 0x20 != 0 {
                y = y.min(a).max(b);
            }
            if j.flags & 0x40 != 0 {
                z = z.min(c).max(d);
            }
        }
    }
    rest * Mat4::from_rotation_z(z) * Mat4::from_rotation_y(y)
}

impl Simulation {
    pub(crate) fn new(rig: &Rig, data: &ModelData) -> Result<Self> {
        let count = data.joints.len();
        ensure!(count == data.inverse_bind.len(), "incomplete cloth binding");
        let mut loose = vec![false; count];
        let mut needed = vec![false; count];
        let mut rest = Vec::new();
        for j in &rig.joints {
            let node = data.joints.get(j.bone).and_then(|&i| data.nodes.get(i)).context("missing cloth bone")?;
            ensure!(!loose[j.bone] && !needed[j.bone] && j.bone != j.parent, "invalid cloth hierarchy");
            loose[j.bone] = true;
            if !*loose.get(j.parent).context("missing cloth parent")? {
                needed[j.parent] = true;
            }
            rest.push(Mat4::from_rotation_translation(node.r, node.t));
            for &index in &j.shapes {
                let shape = rig.shapes.get(index).context("missing cloth collider")?;
                if shape.kind == 5 {
                    ensure!(shape.on < rig.joints.len(), "invalid cloth tie");
                } else {
                    ensure!(Vec3::from(shape.size).min_element() > 0., "invalid cloth collider size");
                    *needed.get_mut(shape.on).context("missing collider parent")? = true;
                }
            }
        }
        let drivers = needed
            .into_iter()
            .enumerate()
            .filter(|&(_, n)| n)
            .map(|(bone, _)| Driver {
                bone,
                bind: data.inverse_bind[bone].inverse(),
                from: Mat4::IDENTITY,
                to: Mat4::IDENTITY,
            })
            .collect();
        Ok(Self {
            world: vec![Mat4::IDENTITY; count],
            drivers,
            rest,
            state: vec![Swing::default(); rig.joints.len()],
            previous: None,
            history: VecDeque::new(),
        })
    }

    pub(crate) fn shift(&mut self, by: Vec3) {
        for m in &mut self.world {
            m.w_axis += by.extend(0.);
        }
        for s in &mut self.state {
            s.last += by;
        }
    }

    pub(crate) fn apply(
        &mut self,
        rig: &Rig,
        data: &ModelData,
        bones: &mut [Mat4],
        sample: Sample,
        playback: Playback,
    ) {
        // Undo skinning only for the handful of body bones that drive cloth.
        let mm = Mat4::from_scale(Vec3::splat(1000.));
        let mut moved = false;
        let mut jump = false;
        for d in &mut self.drivers {
            d.from = self.world[d.bone];
            d.to = mm * bones[d.bone] * d.bind;
            moved |= d.to != d.from;
            jump |= d.from.w_axis.distance_squared(d.to.w_axis) > 1000. * 1000.;
        }
        if playback == Playback::Replay
            && let Some((_, turns)) = self.history.iter().rev().find(|(k, _)| *k == sample)
        {
            // Reattach local rotations to this replay pose. A recording of
            // world positions could pull the belt off a blended waist.
            for d in &self.drivers {
                self.world[d.bone] = d.to;
            }
            for (i, j) in rig.joints.iter().enumerate() {
                self.world[j.bone] =
                    self.world[j.parent] * Mat4::from_rotation_translation(turns[i], self.rest[i].w_axis.truncate());
            }
            self.previous = None;
        } else {
            self.advance(rig, sample, moved, jump);
            if playback == Playback::Record && self.history.back().is_none_or(|(k, _)| *k != sample) {
                if self.history.back().is_some_and(|(k, _)| k.tick >= sample.tick) {
                    self.history.clear();
                }
                let mut turns = if self.history.len() == REPLAY_LOOKBACK {
                    self.history.pop_front().map(|(_, v)| v).unwrap_or_default()
                } else {
                    Vec::new()
                };
                turns.clear();
                for j in &rig.joints {
                    let parent = Quat::from_mat4(&self.world[j.parent]);
                    turns.push((parent.conjugate() * Quat::from_mat4(&self.world[j.bone])).normalize());
                }
                self.history.push_back((sample, turns));
            }
        }
        let metres = Mat4::from_scale(Vec3::splat(0.001));
        for j in &rig.joints {
            bones[j.bone] = metres * self.world[j.bone] * data.inverse_bind[j.bone];
        }
    }

    fn advance(&mut self, rig: &Rig, sample: Sample, moved: bool, jump: bool) {
        let dt = self.previous.and_then(|p| sample.tick.checked_sub(p.tick));
        let cut = self.previous.is_none_or(|p| p.cinematic != sample.cinematic || p.cinematic && sample.slot != p.slot);
        let held = !moved && self.previous.is_some_and(|p| p.slot == sample.slot && p.frame == sample.frame);
        if cut || jump || !matches!(dt, Some(0..=8)) || dt == Some(0) && !held {
            for d in &self.drivers {
                self.world[d.bone] = d.to;
            }
            self.settle(rig);
        } else if !held && let Some(ticks) = dt {
            // Reconstruct short gaps when rendering below the game tick rate.
            for n in 1..=ticks {
                for d in &self.drivers {
                    self.world[d.bone] = if n == ticks {
                        d.to
                    } else {
                        let t = n as f32 / ticks as f32;
                        let a = Quat::from_mat4(&d.from).normalize();
                        let b = Quat::from_mat4(&d.to).normalize();
                        Mat4::from_rotation_translation(a.slerp(b, t), d.from.w_axis.lerp(d.to.w_axis, t).truncate())
                    };
                }
                self.step(rig);
            }
        }
        self.previous = Some(sample);
    }

    fn settle(&mut self, rig: &Rig) {
        for (i, j) in rig.joints.iter().enumerate() {
            self.world[j.bone] = self.world[j.parent] * self.rest[i];
            self.state[i] = Swing { last: along(self.world[j.bone], FAR), push: Vec3::ZERO };
        }
        for _ in 0..SETTLE {
            self.step(rig);
        }
    }

    fn step(&mut self, rig: &Rig) {
        let world = &mut self.world;
        for (i, j) in rig.joints.iter().enumerate() {
            let rest = world[j.parent] * self.rest[i];
            let state = &mut self.state[i];
            let now = along(world[j.bone], FAR);
            let goal = now + (now - state.last) * j.keep + state.push - Vec3::Y * j.drop;
            state.push = Vec3::ZERO;
            let mut m = aim(rest, goal.lerp(along(rest, FAR), j.stiff), Some(j));
            let mut tip = along(m, j.length);
            let mut hit = false;
            for shape in j.shapes.iter().map(|&q| &rig.shapes[q]).filter(|s| s.kind != 5) {
                if let Some(out) = project(shape, world, tip) {
                    tip = out;
                    hit = true;
                }
            }
            if hit {
                m = aim(rest, tip, None);
                tip = along(m, j.length);
            }
            let base = rest.w_axis.truncate();
            let old = world[j.bone].x_axis.truncate();
            let floor = j.flags & 8 == 0;
            if floor && tip.y < 0. {
                // A buried anchor cannot always reach the surface. Follow
                // its horizontal direction instead of snapping straight up.
                let flat = (tip - base).with_y(0.).try_normalize().unwrap_or(Vec3::X);
                let reach = (j.length * j.length - base.y * base.y).abs().sqrt();
                m = aim(rest, (base + flat * reach).with_y(0.), None);
                hit = true;
            }
            // A deep collision can project the tip past its own anchor.
            // Split a reversal over successive ticks, preserving the length
            // and keeping the tip above ground for an above-ground anchor.
            let next = m.x_axis.truncate();
            if old.dot(next) < 0. {
                let bisect = |a: Vec3, b: Vec3, fallback: Vec3| {
                    if (a + b).length_squared() < 1e-6 { fallback } else { (a + b).normalize() }
                };
                let mid = bisect(old, next, world[j.bone].y_axis.truncate());
                // If that arc passes underground, turn along the floor.
                let dir = if floor && base.y + mid.y * j.length < 0. {
                    let a = old.with_y(0.).try_normalize().unwrap_or(Vec3::X);
                    let b = next.with_y(0.).try_normalize().unwrap_or(a);
                    bisect(a, b, a.cross(Vec3::Y))
                } else {
                    mid
                };
                m = aim(rest, base + dir * j.length, None);
                hit = true;
            }
            // Stop velocity on contact at the inertia point, not the much
            // shorter physical tip, or the next tick launches the strand.
            state.last = if hit { along(m, FAR) } else { now };
            world[j.bone] = m;
        }
        // Only stretched strings exert a force. Each tie contributes equal
        // and opposite impulses, including on panels with several ties.
        for (i, j) in rig.joints.iter().enumerate() {
            for s in j.shapes.iter().map(|&q| &rig.shapes[q]).filter(|s| s.kind == 5) {
                let other = &rig.joints[s.on];
                let d = along(world[other.bone], other.length) - along(world[j.bone], j.length);
                let k = ((d.length() - s.size[0]) * s.size[1] * 1e-5).clamp(0., 1.);
                let pull = d * (k * k);
                self.state[i].push += pull;
                self.state[s.on].push -= pull;
            }
        }
        for i in (1..rig.joints.len()).rev() {
            if rig.joints[i].parent == rig.joints[i - 1].bone {
                let pull = self.state[i].push;
                self.state[i - 1].push += pull * 0.1;
            }
        }
        for s in &mut self.state {
            s.push = s.push.clamp_length_max(500.);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use kumite_assets::console::formats::gltf_model::Node;

    // A two-piece belt hanging from a moving waist. Give the second
    // joint a bind offset so an incorrect space conversion is visible.
    fn belt() -> (Rig, ModelData) {
        let joint = |bone| Joint {
            bone,
            parent: bone - 1,
            drop: 24.,
            keep: 0.94,
            stiff: 0.01,
            length: 200.,
            limits: [0.; 4],
            flags: 0,
            shapes: Vec::new(),
        };
        let rig = Rig { joints: vec![joint(1), joint(2)], shapes: vec![] };
        let nodes = (0usize..3)
            .map(|i| Node {
                name: String::new(),
                parent: i.checked_sub(1),
                t: if i == 2 { Vec3::X * 200. } else { Vec3::ZERO },
                r: Quat::IDENTITY,
                s: Vec3::ONE,
            })
            .collect();
        let data = ModelData {
            nodes,
            joints: vec![0, 1, 2],
            inverse_bind: vec![Mat4::IDENTITY, Mat4::IDENTITY, Mat4::from_translation(Vec3::X * -200.)],
            vertices: vec![],
            indices: vec![],
            prims: vec![],
            images: vec![],
            clips: Default::default(),
        };
        (rig, data)
    }

    fn pose(x: f32, y: f32) -> [Mat4; 3] {
        let root = Mat4::from_translation(Vec3::new(x, y, 0.)) * Mat4::from_scale(Vec3::splat(0.001));
        [root, Mat4::ZERO, Mat4::ZERO]
    }
    fn sample(tick: u32) -> Sample {
        Sample { tick, frame: tick as u16, slot: 0x8000, cinematic: false }
    }

    #[test]
    fn belt_hangs_and_follows_through_into_a_throw() -> Result<()> {
        let (rig, data) = belt();
        let mut sim = Simulation::new(&rig, &data)?;
        let mut bones = pose(0., 1.);
        sim.apply(&rig, &data, &mut bones, sample(0), Playback::Live);
        assert!(sim.world[1].x_axis.y < -0.85);
        let rest = bones[1].x_axis;
        let moved = pose(0.2, 1.);
        bones = moved;
        let grab = Sample { slot: 0xffff, frame: 0, ..sample(1) };
        sim.apply(&rig, &data, &mut bones, grab, Playback::Live);
        assert_eq!(bones[0], moved[0]);
        assert!(bones[1].x_axis.x < rest.x - 0.0001);
        assert!(bones[1].w_axis.abs_diff_eq(moved[0].w_axis, 1e-6));
        let end = Vec3::X * 200.;
        assert!(bones[1].transform_point3(end).abs_diff_eq(bones[2].transform_point3(end), 1e-6));
        let held = bones;
        for tick in [1, 2, 3, 3] {
            bones = moved;
            sim.apply(&rig, &data, &mut bones, Sample { tick, ..grab }, Playback::Live);
            assert_eq!(bones, held);
        }
        let cut = Sample { cinematic: true, ..sample(4) };
        sim.apply(&rig, &data, &mut bones, cut, Playback::Live);
        assert!(bones[1].x_axis.abs_diff_eq(rest, 1e-6));
        Ok(())
    }

    #[test]
    fn skipped_draws_and_quarter_speed_replay_keep_the_swing() -> Result<()> {
        let (rig, data) = belt();
        let mut live = Simulation::new(&rig, &data)?;
        let mut half = Simulation::new(&rig, &data)?;
        let mut recorded = Vec::new();
        for tick in 0..=20 {
            let mut bones = pose(tick as f32 * 0.025, 1.);
            let mut slow = bones;
            live.apply(&rig, &data, &mut bones, sample(tick), Playback::Record);
            recorded.push(bones);
            if tick % 2 == 0 {
                half.apply(&rig, &data, &mut slow, sample(tick), Playback::Live);
                assert!(slow[2].abs_diff_eq(bones[2], 1e-5));
            }
        }
        for tick in [3, 4, 4, 4, 4, 5, 6] {
            let mut bones = pose(tick as f32 * 0.025, 1.);
            live.apply(&rig, &data, &mut bones, sample(tick), Playback::Replay);
            assert!(bones[2].abs_diff_eq(recorded[tick as usize][2], 1e-5));
        }
        Ok(())
    }

    #[test]
    fn cloth_respects_floor_body_limits_and_ties() -> Result<()> {
        let (mut rig, data) = belt();
        let mut sim = Simulation::new(&rig, &data)?;
        sim.apply(&rig, &data, &mut pose(0., 0.1), sample(0), Playback::Live);
        for bone in [1, 2] {
            assert!(along(sim.world[bone], 200.).y >= -0.001);
        }
        let j = &mut rig.joints[0];
        j.flags = 0x40;
        j.limits[3] = -0.4;
        let m = aim(Mat4::IDENTITY, -Vec3::Y, Some(j));
        assert!((m.x_axis.y + 0.4f32.sin()).abs() < 1e-6);
        j.flags = 1;
        j.limits = [2., 0., 2., 0.];
        let m = aim(Mat4::IDENTITY, Vec3::Z, Some(j));
        assert!((m.x_axis.z - 0.5f32.sin()).abs() < 1e-6);
        let mut s = Shape { kind: 1, on: 0, place: Mat4::IDENTITY.to_cols_array(), size: [10.; 3] };
        let body = [Mat4::IDENTITY];
        assert!(project(&s, &body, Vec3::Y).is_some_and(|v| v.y > 9.5));
        s.kind = 4;
        assert!(project(&s, &body, -Vec3::Y).is_none());
        s.kind = 2;
        assert!(project(&s, &body, Vec3::Y * 6.).is_none());
        assert!(project(&s, &body, Vec3::ONE).is_some_and(|v| v.y == 1. && v.length() > 9.));
        rig.joints[1].parent = 0;
        rig.joints[0].shapes.push(0);
        rig.shapes.push(Shape { kind: 5, on: 1, place: Mat4::IDENTITY.to_cols_array(), size: [30., 500., 0.] });
        let mut sim = Simulation::new(&rig, &data)?;
        sim.world[0] = Mat4::from_translation(Vec3::Y * 1000.);
        sim.step(&rig);
        assert!(sim.state[0].push.length() > 0.);
        assert_eq!(sim.state[0].push, -sim.state[1].push);
        Ok(())
    }

    #[test]
    fn disc_throw_keeps_every_costume_attached() -> Result<()> {
        use crate::view::{BattlePose, Model, place};
        use crate::{Catalog, Pick};
        use glam::Vec2;
        use kumite_sdk::{self as sdk, Call};
        use std::{fs::File, io::BufReader};

        let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
        let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
        sdk::set_handler(move |call| match call {
            Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
            Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
            _ => Some(vec![]),
        });
        let data = Catalog::load()?;
        // King's first throw carries the receiver through several landings.
        let grab = &data.combat.fighters[3].throws[0];
        let mut checked = 0;
        for (id, fighter) in data.roster.iter().enumerate() {
            for costume in 0..fighter.count {
                let c = data.model(Pick { id, costume });
                let Some(rig) = &c.cloth else { continue };
                let mut actor = Model::load(&c.file, 1, None)?;
                let mut last = vec![Vec3::ZERO; rig.joints.len()];
                let bind: Vec<_> = actor.data.inverse_bind.iter().map(Mat4::inverse).collect();
                for t in 0..grab.victim.len() {
                    let slot = 0xffff;
                    let frame = t as u16;
                    let pose = BattlePose {
                        receiving: false,
                        slot,
                        frame,
                        looped: false,
                        victim: Some(&grab.victim),
                        acting: &Default::default(),
                        copied: None,
                    };
                    let raw = actor.poser.battle(&actor.data, &data.combat.fighters[id], &data.combat.common, pose)?;
                    let [x, z] = grab.path[t][1];
                    let pos = -Vec2::new(f32::from(z), f32::from(x)) * 0.001;
                    let mut bones = place(&actor.data, raw, pos, Vec2::X)?;
                    let stamp = Sample { tick: t as u32, slot, frame, cinematic: false };
                    actor.poser.drape(&actor.data, c, &mut bones, stamp, Playback::Live)?;
                    for (j, previous) in rig.joints.iter().zip(&mut last) {
                        let m = bones[j.bone] * bind[j.bone];
                        let parent = bones[j.parent] * bind[j.parent];
                        let node = &actor.data.nodes[actor.data.joints[j.bone]];
                        let origin = m.w_axis.truncate();
                        assert!(origin.distance(parent.transform_point3(node.t)) < 1e-5);
                        let axis = m.x_axis.truncate() * 1000.;
                        assert!((axis.length() - 1.).abs() < 0.001);
                        assert!(axis.dot(*previous) >= -0.001, "flip in {} bone {} at {t}", c.name, j.bone);
                        if j.flags & 8 == 0 && origin.y >= 0. {
                            assert!(origin.y + axis.y * j.length * 0.001 >= -1e-5);
                        }
                        *previous = axis;
                        checked += 1;
                    }
                }
            }
        }
        assert_eq!(checked, 1507 * 300);
        Ok(())
    }
}
