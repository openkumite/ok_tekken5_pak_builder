//! Aim from the placed skeleton, after blending but before cloth and skinning.
//! The face, horns, hair and other children follow the same two pivots.
use super::{ModelData, Playback, Sample};
use crate::fight::{Action, Player, ranked::REPLAY_LOOKBACK};
use glam::{Mat4, Quat, Vec2, Vec3};
use std::collections::VecDeque;

const NECK: usize = 5;
const HEAD: usize = 6;

pub(crate) fn aim(p: &Player, own: Option<Head>, target: Option<Vec3>) -> Option<(Head, Vec2)> {
    let (head, target) = (own?, target?);
    let angles = match p.action {
        Action::Idle
        | Action::Step(_)
        | Action::Dash(_)
        | Action::Side(_)
        | Action::SideWalk(_)
        | Action::CrouchWalk
        | Action::Block(_)
        | Action::Approach(_)
        | Action::Guard(..)
        | Action::Attack(_)
        | Action::Jump(_)
        | Action::Grab(_) => head.angles(target),
        // Let the receiving pose control a flinch, fall or roll.
        // Release the previous correction over successive frames.
        _ => Vec2::ZERO,
    };
    Some((head, angles))
}

#[derive(Clone, Copy)]
pub(crate) struct Head {
    hips: Vec3,
    neck: Vec3,
    pivot: Vec3,
    forward: Vec3,
    up: Vec3,
}
impl Head {
    pub(crate) fn read(data: &ModelData, bones: &[Mat4]) -> Option<Self> {
        let world = |i: usize| Some(*bones.get(i)? * data.inverse_bind.get(i)?.inverse());
        let head = world(HEAD)?;
        Some(Self {
            hips: world(0)?.w_axis.truncate(),
            neck: world(NECK)?.w_axis.truncate(),
            pivot: head.w_axis.truncate(),
            forward: head.x_axis.truncate().try_normalize()?,
            up: head.z_axis.truncate().try_normalize()?,
        })
    }
    pub(super) fn eyes(&self) -> Vec3 {
        self.target()
    }
    /// What flies out of the face begins at the first, towards the second: the joint is in the middle of the head.
    pub(super) fn brow(&self) -> [Vec3; 2] {
        [0.1, 0.15].map(|ahead| self.target() + self.forward * ahead)
    }
    fn target(self) -> Vec3 {
        self.pivot + self.up * 0.1
    }
    pub(crate) fn focus(self) -> Vec3 {
        // A downed fighter can roll the head past the observer's feet.
        // Shift towards the chest as the spine goes horizontal. Use the
        // actual pose so the target moves continuously through a get-up.
        let upright = (self.neck - self.hips).normalize_or_zero().y.clamp(0., 1.);
        self.neck.lerp(self.hips, 0.45).lerp(self.target(), upright * upright)
    }
    fn angles(self, target: Vec3) -> Vec2 {
        let flat = |v: Vec3| Vec2::new(v.z, v.x);
        let delta = target - self.target();
        if delta.length_squared() < 1e-8 {
            return Vec2::ZERO;
        }
        let from = flat(self.forward).normalize_or_zero();
        let to = flat(delta).normalize_or_zero();
        // Keep the full turn when the target comes alongside. Fade
        // behind the shoulder before the yaw changes sign at 180°.
        let front = (1. + from.dot(to) / 0.60).clamp(0., 1.);
        let yaw = from.perp_dot(to).atan2(from.dot(to));
        let pitch = |v: Vec3| v.y.atan2(flat(v).length());
        // Directly under the chin there is no useful horizontal bearing.
        // Stop chasing yaw, but keep looking down even as the target
        // crosses the fighter's vertical axis.
        let horizontal = flat(delta).length();
        let bearing = (horizontal / 0.35).min(1.);
        // A roll can carry the torso behind the feet. When the
        // vertical drop dominates, keep pitch independent of yaw.
        let below = ((-delta.y - horizontal) / 0.75).clamp(0., 1.);
        let lift = pitch(delta) - pitch(self.forward);
        Vec2::new(
            yaw.clamp(-LIMIT.x, LIMIT.x) * front * bearing,
            lift.clamp(-LIMIT.y, 40f32.to_radians()) * front.max(below),
        )
    }
    fn turn(self, angles: Vec2) -> (Mat4, Mat4) {
        let yaw = Quat::from_rotation_y(angles.x);
        let axis = (yaw * self.forward).cross(Vec3::Y).normalize_or(Vec3::X);
        let turn = Quat::from_axis_angle(axis, angles.y) * yaw;
        let neck = Quat::IDENTITY.slerp(turn, 0.35);
        let shift = self.neck + neck * (self.pivot - self.neck);
        (
            Mat4::from_rotation_translation(neck, self.neck - neck * self.neck),
            Mat4::from_rotation_translation(turn, shift - turn * self.pivot),
        )
    }
}

const LIMIT: Vec2 = Vec2::new(58f32.to_radians(), 62f32.to_radians());

#[derive(Clone, Default)]
pub(crate) struct Tracker {
    branches: Vec<(usize, bool)>,
    previous: Option<(Sample, Vec2)>,
    history: VecDeque<(Sample, Vec2)>,
}

impl Tracker {
    fn smooth(&mut self, desired: Vec2, sample: Sample, playback: Playback) -> Vec2 {
        if playback == Playback::Replay
            && let Some((_, turn)) = self.history.iter().rev().find(|(key, _)| *key == sample)
        {
            return *turn;
        }
        let angles = match self.previous {
            Some((last, turn)) if last == sample => return turn,
            Some((last, turn)) if sample.tick > last.tick && sample.tick - last.tick <= 10 => {
                let dt = (sample.tick - last.tick) as f32;
                let change = (desired - turn) * (1. - 0.65_f32.powf(dt));
                turn + change.clamp_length_max(5f32.to_radians() * dt)
            }
            _ => desired,
        };
        self.previous = Some((sample, angles));
        if playback == Playback::Record {
            if self.history.back().is_some_and(|(last, _)| last.tick >= sample.tick) {
                self.history.clear();
            }
            if self.history.len() == REPLAY_LOOKBACK {
                self.history.pop_front();
            }
            self.history.push_back((sample, angles));
        }
        angles
    }

    pub(crate) fn apply(
        &mut self,
        data: &ModelData,
        bones: &mut [Mat4],
        aim: Option<(Head, Vec2)>,
        sample: Sample,
        playback: Playback,
    ) {
        let Some((head, desired)) = aim else {
            self.previous = (!sample.cinematic).then_some((sample, Vec2::ZERO));
            return;
        };
        // glTF parents are node indices, not joint indices. The converter
        // reparents the duplicate neck and face bones to joints 5 and 6.
        if self.branches.is_empty() {
            for (joint, &node) in data.joints.iter().enumerate() {
                let mut current = Some(node);
                while let Some(n) = current {
                    if n == data.joints[HEAD] || n == data.joints[NECK] {
                        self.branches.push((joint, n == data.joints[HEAD]));
                        break;
                    }
                    current = data.nodes[n].parent;
                }
            }
        }
        let turn = self.smooth(desired, sample, playback);
        let (neck, skull) = head.turn(turn);
        for &(i, on_head) in &self.branches {
            bones[i] = (if on_head { skull } else { neck }) * bones[i];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::view::place;

    fn head() -> Head {
        Head { hips: Vec3::Y, neck: Vec3::Y * 1.4, pivot: Vec3::Y * 1.5, forward: Vec3::Z, up: Vec3::Y }
    }

    fn stamp(tick: u32) -> Sample {
        Sample { tick, slot: 1, frame: tick as u16, cinematic: false }
    }

    #[test]
    fn tracking_follows_height_and_side_without_turning_backwards() {
        let h = head();
        for point in [Vec3::new(-0.7, 1., 1.4), Vec3::new(0.8, 2.2, 1.4), Vec3::new(0., 0., 0.2)] {
            let angles = h.angles(point);
            assert!(angles.abs().cmple(LIMIT).all());
            let (neck, skull) = h.turn(angles);
            let direction = (point - h.target()).normalize();
            let forward = skull.transform_vector3(h.forward);
            assert!(direction.dot(forward) > direction.dot(h.forward));
            assert!(neck.transform_point3(h.pivot).distance(skull.transform_point3(h.pivot)) < 1e-6);
            assert!(neck.transform_point3(h.neck).distance(h.neck) < 1e-6);
        }
        assert_eq!(h.angles(h.target()), Vec2::ZERO);
        assert_eq!(h.angles(h.target() - Vec3::Z), Vec2::ZERO);
    }

    #[test]
    fn a_fallen_opponent_stays_in_view_even_directly_below_the_head() {
        let h = head();
        let other = Head {
            hips: Vec3::new(0., 0.2, 0.7),
            neck: Vec3::new(0., 0.15, -0.1),
            pivot: Vec3::new(0., 0.13, -0.2),
            up: -Vec3::Z,
            ..head()
        };
        let ground = other.focus();
        assert!(ground.z > 0. && ground.y < 0.2);
        for point in [ground, Vec3::ZERO, Vec3::new(0.01, 0.1, -0.01)] {
            let turn = h.angles(point);
            assert!(turn.x.abs() < 0.04);
            let (_, skull) = h.turn(turn);
            assert!(skull.transform_vector3(h.forward).y < -0.8);
        }
        assert_eq!(h.focus(), h.target());
    }

    #[test]
    fn the_head_follows_a_side_roll_across_the_feet() {
        let h = head();
        for sign in [-1., 1.] {
            let side = Vec3::new(sign * 1.15, 0.2, 0.);
            let turn = h.angles(side);
            assert!((turn.x - sign * LIMIT.x).abs() < 0.001);
            let (_, skull) = h.turn(turn);
            let forward = skull.transform_vector3(h.forward);
            assert!(forward.dot((side - h.target()).normalize()) > 0.91);
            for i in 0..=20 {
                let across = Vec3::new(sign * 0.1, 0.2, 0.6 - i as f32 * 0.06);
                let (_, skull) = h.turn(h.angles(across));
                assert!(skull.transform_vector3(h.forward).y < -0.8);
            }
        }
        assert_eq!(h.angles(Vec3::new(0., 0.2, -2.)), Vec2::ZERO);
    }

    #[test]
    fn movement_is_rate_limited_and_replay_uses_the_recorded_turn() {
        let mut tracker = Tracker::default();
        let start = tracker.smooth(-LIMIT, stamp(0), Playback::Record);
        let step = tracker.smooth(LIMIT, stamp(1), Playback::Record);
        assert!(step.distance(start) <= 5.001f32.to_radians());
        assert_eq!(tracker.smooth(LIMIT, stamp(1), Playback::Record), step);
        for t in 2..=45 {
            tracker.smooth(LIMIT, stamp(t), Playback::Record);
        }
        assert!(tracker.previous.unwrap().1.distance(LIMIT) < 0.001);
        for _ in 0..4 {
            assert_eq!(tracker.smooth(Vec2::ZERO, stamp(1), Playback::Replay), step);
        }
    }

    #[test]
    fn disc_hwoarang_watches_feng_land_and_stand_up() -> anyhow::Result<()> {
        use crate::{Catalog, Mode, Pick, Session, view::View};
        use kumite_sdk::{self as sdk, Call, Input, button};
        use std::{fs::File, io::BufReader};
        let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
        let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
        sdk::set_handler(move |call| match call {
            Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
            Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
            _ => Some(vec![]),
        });
        let data = Catalog::load()?;
        let mut view = View::default();
        let mut g = Session {
            arena: 5,
            cursor: 6,
            picks: [Pick { id: 6, costume: 0 }, Pick { id: 31, costume: 0 }],
            ..Default::default()
        };
        g.begin(&data, Mode::Practice, false);
        let f = g.game.as_mut().unwrap();
        f.players[0].pos.y = -0.62;
        f.players[1].pos.y = 0.62;
        for t in 0..=146 {
            let pad = if t == 0 { button::RIGHT | button::DOWN | 2 } else { 0 };
            g.game.as_mut().unwrap().tick(&Input { pads: [pad, 0, 0, 0], ..Default::default() });
            if t % 2 != 0 {
                continue;
            }
            view.draw(&data, &g, 4. / 3.)?;
            let f = g.game.as_ref().unwrap();
            let head = |i: usize| -> anyhow::Result<Head> {
                let actor = view.slots[i + 1].as_ref().unwrap();
                let globals = actor.poser.blend.as_ref().unwrap().globals(&actor.data);
                let raw =
                    actor.data.joints.iter().zip(&actor.data.inverse_bind).map(|(&j, ib)| globals[j] * *ib).collect();
                let p = f.players[i];
                let facing = p.facing(if i == 0 { f.axis() } else { -f.axis() });
                let bones = place(&actor.data, raw, p.pos, facing)?;
                Ok(Head::read(&actor.data, &bones).unwrap())
            };
            let own = head(0)?;
            let other = head(1)?;
            let (_, turn) = view.slots[1].as_ref().unwrap().poser.gaze.previous.unwrap();
            let (_, skull) = own.turn(turn);
            let gaze = skull.transform_vector3(own.forward);
            let target = (other.focus() - own.target()).normalize();
            if t >= 24 {
                assert!(gaze.dot(target) > 0.97, "lost Feng at {t}");
            }
            match t {
                32 => assert!(gaze.y > 0.35),
                80 | 88 | 96 => {
                    assert!(matches!(f.players[1].action, Action::Ground(_)));
                    assert!(gaze.y < -0.45);
                }
                136 => assert!(gaze.y.abs() < 0.15),
                _ => {}
            }
        }
        Ok(())
    }

    #[test]
    fn disc_head_turn_keeps_the_face_attached_on_every_costume() -> anyhow::Result<()> {
        use crate::view::{BattlePose, Model};
        use crate::{Catalog, Pick};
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
        let mut checked = 0;
        for (id, fighter) in data.roster.iter().enumerate() {
            for costume in 0..fighter.count {
                let c = data.model(Pick { id, costume });
                let mut actor = Model::load(&c.file, 1, None)?;
                let book = &data.combat.fighters[id];
                let pose = BattlePose {
                    receiving: false,
                    slot: book.stand,
                    frame: 0,
                    looped: true,
                    victim: None,
                    acting: &Default::default(),
                    copied: None,
                };
                let raw = actor.poser.battle(&actor.data, book, &data.combat.common, pose)?;
                let before = place(&actor.data, raw, -Vec2::X, Vec2::X)?;
                let h = Head::read(&actor.data, &before).unwrap();
                let target = Vec3::new(1., 1.55, 0.25);
                let mut after = before.clone();
                actor.poser.gaze.apply(&actor.data, &mut after, Some((h, h.angles(target))), stamp(0), Playback::Live);
                let aimed = Head::read(&actor.data, &after).unwrap();
                assert!(after.iter().all(|b| b.is_finite()));
                assert!(aimed.neck.distance(h.neck) < 1e-5, "{}", c.name);
                assert!((aimed.pivot.distance(aimed.neck) - h.pivot.distance(h.neck)).abs() < 1e-5);
                for i in [0, 3, 8, 12, 16, 20] {
                    assert_eq!(before[i], after[i], "body joint {i} in {}", c.name);
                }
                if matches!(id, 8 | 29) {
                    let dir = (target - h.target()).normalize();
                    assert!(aimed.forward.dot(dir) > h.forward.dot(dir), "{}", c.name);
                }
                let world = |bones: &[Mat4], i: usize| bones[i] * actor.data.inverse_bind[i].inverse();
                // Compare in metres. Inverting the head into model-space
                // millimetres first magnifies cancellation at the neck.
                let turn = world(&after, HEAD) * world(&before, HEAD).inverse();
                // Those of the Tekken Tag disc have other bones there.
                for i in [24, 25, 26, 85, 92, 109] {
                    if i < before.len() && c.loose.is_none() {
                        let expected = turn * world(&before, i);
                        assert!(expected.abs_diff_eq(world(&after, i), 1e-5), "{} joint {i}", c.name);
                    }
                }
                checked += 1;
            }
        }
        assert_eq!(checked, data.roster.iter().map(|p| p.count).sum::<usize>());
        assert!(checked >= 79);
        Ok(())
    }
}
