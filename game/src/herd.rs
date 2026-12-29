//! The animals of Polar Paradise wander over the whole ice, and its ring has
//! no wall. Let them make way for the fighters and for the camera.
use super::Vec2;

// Metres an animal walks in a tick, at most.
const PACE: f32 = 0.06;
// Free ground beside a fighter and behind the lens.
const BESIDE: f32 = 1.4;
const BEHIND: f32 = 0.8;

/// The fight as the animals see it.
#[derive(Clone, Copy)]
pub(super) struct Fight {
    pub mid: Vec2,
    /// Towards the camera.
    pub toward: Vec2,
    /// From the middle to a fighter, and to the lens.
    pub half: f32,
    pub lens: f32,
}

impl Fight {
    // The free ground in a direction: around both fighters, and as far as
    // the lens on its side.
    fn clear(&self, dir: Vec2) -> f32 {
        let beside = self.half + BESIDE;
        let front = super::smooth((dir.dot(self.toward) + 0.1) / 0.7);
        beside + ((self.lens + BEHIND).min(11.).max(beside) - beside) * front
    }
}

#[derive(Default)]
pub(super) struct Herd {
    tick: u32,
    at: Vec<Option<Vec2>>,
}

impl Herd {
    /// The ticks since the last picture. None: a cut or a rewind.
    pub(super) fn advance(&mut self, tick: u32) -> Option<u32> {
        let passed = tick.checked_sub(self.tick).filter(|t| *t <= 30);
        self.tick = tick;
        passed
    }

    /// Where animal `k`, `home` in its own walk, stands instead.
    pub(super) fn place(&mut self, k: usize, home: Vec2, fight: Fight, passed: Option<u32>) -> Vec2 {
        if self.at.len() <= k {
            self.at.resize(k + 1, None);
        }
        let rel = home - fight.mid;
        let want = rel.normalize_or(-fight.toward);
        let away = |dir: Vec2| rel.length().hypot(fight.clear(dir));
        let before = self.at[k].zip(passed).map(|(at, n)| (at - fight.mid, n as f32 * PACE));
        let to = match before.filter(|(at, _)| at.length() > 0.01) {
            None => want * away(want),
            Some((at, step)) => {
                // Around the fight, never across it.
                let r = at.length();
                let turn = at.angle_to(want).clamp(-step / r, step / r);
                let dir = Vec2::from_angle(turn).rotate(at / r);
                dir * (r + (away(dir) - r).clamp(-step, step))
            }
        };
        let at = fight.mid + to;
        self.at[k] = Some(at);
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const FIGHT: Fight = Fight { mid: Vec2::ZERO, toward: Vec2::Y, half: 1., lens: 4.2 };

    #[test]
    fn animals_leave_the_fight_and_the_view_free() {
        let mut herd = Herd::default();
        for i in 0..400 {
            let home = Vec2::from_angle(i as f32 * 2.4) * (i as f32 * 0.03);
            let at = herd.place(i, home, FIGHT, None);
            assert!(at.length() >= 1. + BESIDE - 1e-3);
            // Nobody stands between the fighters and the lens.
            assert!(at.normalize().dot(Vec2::Y) < 0.61 || at.length() >= 5. - 1e-3);
            // Far ones hardly notice.
            assert!(home.length() < 8. || (at - home).length() < 1.7);
        }
    }

    #[test]
    fn an_animal_whose_walk_crosses_the_fight_goes_around_at_its_pace() {
        let mut herd = Herd::default();
        let mut last: Option<Vec2> = None;
        for tick in 0..1200 {
            let home = Vec2::new(-4. + tick as f32 * 0.007, 0.01);
            let passed = herd.advance(tick).filter(|_| tick > 0);
            let at = herd.place(0, home, FIGHT, passed);
            if let Some(last) = last {
                assert!((at - last).length() < 2. * PACE);
            }
            assert!(at.length() > 2.3, "{tick}: {at}");
            last = Some(at);
        }
        assert!(last.unwrap().x > 4.);
        // A pause keeps everyone in place, a rewind starts over.
        let held = herd.advance(1199);
        assert_eq!(held, Some(0));
        assert!((herd.place(0, Vec2::X, FIGHT, held) - last.unwrap()).length() < 1e-4);
        assert_eq!(herd.advance(5), None);
    }
}
