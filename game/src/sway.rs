//! The further bones of the fighters from Tekken Tag Tournament. That game
//! moves them by rules of its own, simpler than those of `cloth`: the tip of
//! a strand lags behind, hangs a little and keeps out of the body.
use super::{ModelData, cloth::Sample};
use crate::drape::{Loose, Push, Strand};
use anyhow::{Context, Result, ensure};
use glam::{Mat3, Mat4, Quat, Vec2, Vec3};

const SETTLE: usize = 90;
// The last ticks of a wing's opening and beat in its track.
const OPEN: usize = 16;
const BEAT: usize = 18;

#[derive(Clone)]
pub(super) struct Simulation {
    // Where every bone rests on its parent, and is in the world. In
    // millimetres.
    rest: Vec<(Quat, Vec3)>,
    bind: Vec<Mat4>,
    world: Vec<Mat4>,
    tips: Vec<Vec3>,
    wolf: Vec3,
    wings: usize,
    previous: Option<Sample>,
}

fn turned(from: Vec3, to: Vec3, length: f32) -> Vec3 {
    from + (to - from).normalize_or_zero() * length
}

fn turn(s: &Strand, v: Vec3, limited: bool) -> Mat4 {
    let hold = |a: f32, most: f32, least: f32| if limited && most != least { a.min(most).max(least) } else { a };
    let [y1, y0, z1, z0] = s.limits;
    if s.swapped {
        let y = hold((-v.z).atan2(v.x), y1, y0);
        let z = hold(v.y.atan2(v.x.hypot(v.z)), z1, z0);
        Mat4::from_rotation_y(y) * Mat4::from_rotation_z(z)
    } else {
        let y = hold((-v.z).atan2(v.x.hypot(v.y)), y1, y0);
        let z = hold(v.y.atan2(v.x), z1, z0);
        Mat4::from_rotation_z(z) * Mat4::from_rotation_y(y)
    }
}

// The tip of a strand that hangs at `pivot`, out of a body at `at`.
fn push(b: &Push, at: Mat4, pivot: Vec3, tip: Vec3, length: f32) -> Vec3 {
    let size = Vec3::from(b.size);
    if b.kind == 2 {
        let from = at.w_axis.truncate();
        let far = tip.distance(from);
        let reach = if far < size.z { far * 0.8 + size.z * 0.2 } else { size.z };
        return turned(pivot, turned(from, tip, reach), length);
    }
    if size.min_element() <= 0. || b.kind > 2 {
        return tip;
    }
    let back = at.inverse();
    let p = back.transform_point3(pivot);
    let t = turned(p, back.transform_point3(tip), length);
    match surface(size, b.kind == 1, p, t, length) {
        Some(to) if to.is_finite() => turned(pivot, at.transform_point3(to), length),
        _ => tip,
    }
}

// Where the strand from `p` to `t` leaves an ellipsoid or an upright column
// that it goes through. None: it does not.
fn surface(size: Vec3, column: bool, p: Vec3, t: Vec3, length: f32) -> Option<Vec3> {
    let flat = |v: Vec3| if column { v.with_y(0.) } else { v };
    let unit = |v: Vec3| flat(v / size);
    let reach = flat(t - p).length();
    let onto = |v: Vec3| {
        let out = flat(v).normalize_or_zero() * size;
        let end = turned(flat(p), out, reach);
        let to = unit(end).normalize_or_zero() * size;
        if column { to.with_y(t.y) } else { to }
    };
    let inside = |v: Vec3| unit(v).length_squared() <= 1.05;
    if inside(p) && !(column && p.y.abs() > size.y) {
        return inside(t).then(|| onto(unit(t)));
    }
    let way = (t - p).normalize_or_zero();
    let (d, o) = (unit(way), unit(p));
    let (a, half, c) = (d.length_squared(), d.dot(o), o.length_squared() - 1.);
    let under = half * half - a * c;
    if a <= 0. || under <= 0. {
        return None;
    }
    let mut ends = [(-half - under.sqrt()) / a, (-half + under.sqrt()) / a];
    if ends[1] < 0. || ends[0] > length {
        return None;
    }
    if column {
        let high = ends.map(|k| p.y + way.y * k);
        if high.iter().all(|y| *y > size.y) || high.iter().all(|y| *y < -size.y) {
            return None;
        }
        for (k, y) in ends.iter_mut().zip(high) {
            if y.abs() > size.y {
                *k = (size.y.copysign(y) - p.y) / way.y;
            }
        }
    }
    let [a, b] = ends.map(|k| p + way * k).map(|e| if flat(e - p).length() > reach { t } else { e });
    Some(onto(unit(a + b)))
}

impl Simulation {
    pub(super) fn new(rig: &Loose, data: &ModelData) -> Result<Self> {
        let count = data.joints.len();
        ensure!(count == data.inverse_bind.len(), "incomplete binding");
        let wings = rig.wings.iter().flat_map(|w| &w.bones).map(|b| [b[0], b[1]]);
        let wolf = rig.wolf.iter().flat_map(|s| [[s.bone, s.parent], [s.of.0, s.before.0]]);
        let strands = rig.strands.iter().map(|s| [s.bone, s.parent]);
        let bodies = rig.bodies.iter().map(|b| [b.bone; 2]);
        ensure!(wings.chain(wolf).chain(strands).chain(bodies).flatten().all(|b| b < count), "missing loose bone");
        ensure!(rig.strands.iter().flat_map(|s| &s.bodies).all(|&b| b < rig.bodies.len()), "missing body");
        if let Some(w) = &rig.wings {
            ensure!(w.frames.len() > BEAT && w.frames.iter().all(|f| f.len() == w.bones.len()), "incomplete wings");
        }
        let rest = data.joints.iter().map(|&j| data.nodes.get(j).map(|n| (n.r, n.t)).context("missing bone"));
        Ok(Self {
            rest: rest.collect::<Result<_>>()?,
            bind: data.inverse_bind.iter().map(|m| m.inverse()).collect(),
            world: vec![Mat4::IDENTITY; count],
            tips: vec![Vec3::ZERO; rig.strands.len()],
            wolf: Vec3::ZERO,
            wings: 0,
            previous: None,
        })
    }

    pub(super) fn apply(&mut self, rig: &Loose, data: &ModelData, bones: &mut [Mat4], sample: Sample, facing: Vec2) {
        let own = |b: usize| {
            rig.strands.iter().any(|s| s.bone == b)
                || rig.wolf.iter().any(|s| s.bone == b)
                || rig.wings.iter().flat_map(|w| &w.bones).any(|w| w[0] == b)
        };
        let mm = Mat4::from_scale(Vec3::splat(1000.));
        let hips = self.world.first().map_or(Vec3::ZERO, |m| m.w_axis.truncate());
        for (b, bone) in bones.iter().enumerate() {
            if !own(b) {
                self.world[b] = mm * *bone * self.bind[b];
            }
        }
        let jump = self.world.first().is_some_and(|m| m.w_axis.truncate().distance(hips) > 1000.);
        let ticks = self.previous.and_then(|p| sample.tick.checked_sub(p.tick));
        let cut = self.previous.is_none_or(|p| p.cinematic != sample.cinematic || p.cinematic && p.slot != sample.slot);
        match ticks {
            // A held picture stays as it is.
            Some(0) if !cut && !jump => self.hold(rig),
            Some(n @ 1..=8) if !cut && !jump => {
                for _ in 0..n {
                    self.step(rig, facing);
                }
            }
            _ => {
                self.wolf = self.den(facing);
                self.wings = 0;
                self.carry(rig);
                for (tip, s) in self.tips.iter_mut().zip(&rig.strands) {
                    let (r, t) = self.rest[s.bone];
                    self.world[s.bone] = self.world[s.parent] * Mat4::from_rotation_translation(r, t);
                    *tip = self.world[s.bone].transform_point3(Vec3::X * s.length);
                }
                for _ in 0..SETTLE {
                    self.strands(rig);
                }
            }
        }
        self.previous = Some(sample);
        let metres = Mat4::from_scale(Vec3::splat(0.001));
        for (b, bone) in bones.iter_mut().enumerate() {
            if own(b) {
                *bone = metres * self.world[b] * data.inverse_bind[b];
            }
        }
    }

    // The place of the wolf: behind the fighter and a little higher.
    fn den(&self, facing: Vec2) -> Vec3 {
        let hips = self.world.first().map_or(Vec3::ZERO, |m| m.w_axis.truncate());
        hips + Vec3::new(facing.x, 0., facing.y) * -800. + Vec3::Y * 150.
    }

    fn step(&mut self, rig: &Loose, facing: Vec2) {
        self.wolf += (self.den(facing) - self.wolf) / 16.;
        if rig.wings.is_some() {
            // They open in a jump, and not in a fall.
            let [hips, chest] = [0, 3].map(|b| self.world.get(b).map_or(0., |m| m.w_axis.y));
            let open = hips > 1450. && chest > hips + 100.;
            self.wings = if open { (self.wings + 1).min(OPEN) } else { self.wings.saturating_sub(1) };
        }
        self.carry(rig);
        self.strands(rig);
    }

    // The wings and the wolf, which have no weight of their own.
    fn carry(&mut self, rig: &Loose) {
        if let Some(w) = &rig.wings {
            for (&[bone, parent], &[x, y, z, q, a, b, c]) in w.bones.iter().zip(&w.frames[self.wings]) {
                let r = Quat::from_xyzw(x, y, z, q).normalize();
                let t = self.rest[bone].1;
                self.world[bone] = self.world[parent] * Mat4::from_scale_rotation_translation(Vec3::new(a, b, c), r, t);
            }
        }
        for (i, s) in rig.wolf.iter().enumerate() {
            let turn = |(bone, q): (usize, [f32; 4])| Quat::from_mat4(&self.world[bone]) * Quat::from_array(q);
            self.world[s.bone] = if i == 0 {
                Mat4::from_rotation_translation(turn(s.of), self.wolf)
            } else {
                let r = turn(s.before).conjugate() * turn(s.of);
                self.world[s.parent] * Mat4::from_rotation_translation(r.normalize(), self.rest[s.bone].1)
            };
        }
    }

    // The body can still move under a held picture: a camera cut.
    fn hold(&mut self, rig: &Loose) {
        self.carry(rig);
        for s in &rig.strands {
            let base = (self.world[s.parent] * self.rest[s.bone].1.extend(1.)).truncate();
            self.world[s.bone].w_axis = base.extend(1.);
        }
    }

    fn strands(&mut self, rig: &Loose) {
        for (s, last) in rig.strands.iter().zip(&mut self.tips) {
            let (r, t) = self.rest[s.bone];
            let rest = self.world[s.parent] * Mat4::from_rotation_translation(r, t);
            let end = Vec3::X * s.length;
            let base = rest.w_axis.truncate();
            *last = (*last * (s.frames - 1.) + self.world[s.bone].transform_point3(end)) / s.frames;
            let back = Mat3::from_mat4(rest).inverse();
            let lag = (back * (*last - base)).normalize_or_zero();
            let mut v = lag * s.keep - back * Vec3::Y * s.gravity + Vec3::X * (1. - s.keep - s.gravity);
            if !s.bodies.is_empty() {
                let tip = rest.transform_point3(v.normalize_or(Vec3::X) * s.length);
                let tip = s.bodies.iter().map(|&b| &rig.bodies[b]).fold(tip, |tip, b| {
                    push(b, self.world[b.bone] * Mat4::from_cols_array(&b.place), base, tip, s.length)
                });
                v = back * (tip - base);
            }
            let mut world = rest * turn(s, v, true);
            let up = world.x_axis.truncate().normalize_or_zero().y;
            world *= Mat4::from_scale(Vec3::new(1. + up.abs() * s.stretch[usize::from(up <= 0.)], 1., 1.));
            let tip = world.transform_point3(end);
            if tip.y < 0. {
                // A tip under the floor lies on it.
                let flat = (tip - base).with_y(0.).normalize_or_zero();
                let out = (s.length * s.length - base.y * base.y).max(0.).sqrt();
                world = rest * turn(s, back * (flat * out).with_y(-base.y), false);
            }
            self.world[s.bone] = world;
        }
    }
}
