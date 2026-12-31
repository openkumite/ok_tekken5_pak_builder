//! Jin's other self. The gauge, its prices and the beam are those of Jin's
//! script on the disc.
use super::{GUARD, Hero, KICK, PUNCH, Run};
use crate::book::{Blow, Brawler};
use glam::{Vec2, Vec3, Vec3Swizzles};
use kumite_sdk::button;

pub const FULL: f32 = 1000.;
/// Held for the beam, and with the guard for the other form.
pub const POWER: u16 = button::SHOULDERS[3] | button::TARGET;
// The form lasts half a minute, and takes a little life with it.
const BURN: f32 = 5. / 9.;
const LIFE_BURN: f32 = 5. / 90.;
const LAST_LIFE: u16 = 10;
const PRICE: f32 = 75.;
const LIFE_PRICE: f32 = 7.5;
const PER_HIT: f32 = 3.;
const PER_WOUND: f32 = 2.;
// Beams from the ground: straight ahead, and all around.
const AHEAD: u8 = 13;
const AROUND: u8 = 12;
const FROM_AIR: u8 = 25;
/// How far a beam goes at most, and how thick it is.
const FAR: f32 = 30.;
const THICK: f32 = 0.55;
// The eyes turn fast. Every tick is looked at in so many steps.
const STEPS: u8 = 6;

/// What Jin has of the devil.
#[derive(Clone, Default)]
pub struct Devil {
    pub on: bool,
    pub gauge: f32,
    // Life that is burnt but not yet a whole point.
    ash: f32,
    /// Counts down after a change, for the flash.
    pub flash: u8,
    /// The beam in this tick: from the eyes to where it ends.
    pub beam: Option<[Vec3; 2]>,
    // Who was met by this beam already, by the places in the layout.
    met: Vec<usize>,
}

impl Devil {
    pub fn new(on: bool, gauge: f32) -> Self {
        Self { on, gauge, ..Default::default() }
    }
    pub fn fill(&mut self, points: f32) {
        self.gauge = (self.gauge + points).clamp(0., FULL);
    }
    pub fn wound(&mut self, damage: u16) {
        self.fill(f32::from(damage) * PER_WOUND);
    }
    pub fn landed(&mut self) {
        self.fill(PER_HIT);
    }
    pub fn beams(&self) -> bool {
        self.on && self.gauge >= PRICE
    }
    fn change(&mut self) {
        self.on = !self.on;
        self.flash = 24;
        self.beam = None;
    }
}

impl Hero {
    fn burn(&mut self, life: f32) {
        self.devil.ash += life;
        let whole = self.devil.ash.floor();
        self.devil.ash -= whole;
        // It never takes the last of his life.
        if self.jin.hp > LAST_LIFE {
            self.jin.hp = self.jin.hp.saturating_sub(whole as u16).max(LAST_LIFE);
        }
    }

    /// The form changes by the buttons, and goes when the gauge is empty.
    /// True: the buttons were for this.
    pub(super) fn transform(&mut self, able: bool, pad: u16, press: u16) -> bool {
        let d = &mut self.devil;
        d.flash = d.flash.saturating_sub(1);
        if self.jin.hp == 0 {
            if d.on {
                d.change();
            }
            return false;
        }
        if d.on {
            d.fill(-BURN);
            self.burn(LIFE_BURN);
        }
        let d = &mut self.devil;
        let asked = able && pad & POWER != 0 && press & GUARD != 0;
        let ready = self.jin.ground && self.jin.free();
        if ready && (d.on && (asked || d.gauge <= 0.) || !d.on && asked && d.gauge >= FULL) {
            d.change();
            self.pending = None;
            self.jin.set(super::Action::Stand);
            return true;
        }
        false
    }

    /// The beam that the buttons mean, if any.
    pub(super) fn beam_for(&self, keys: u16, pad: u16) -> Option<u8> {
        if pad & POWER == 0 || !self.devil.beams() {
            return None;
        }
        Some(match () {
            () if !self.jin.ground => FROM_AIR,
            () if keys & (PUNCH | KICK) == KICK => AROUND,
            () => AHEAD,
        })
    }

    pub(super) fn pay(&mut self) {
        self.devil.fill(-PRICE);
        self.burn(LIFE_PRICE);
        self.devil.met.clear();
    }
}

// From the body into the room.
fn placed(at: Vec3, facing: Vec2, [x, y, z, yaw, pitch]: [f32; 5]) -> (Vec3, Vec3) {
    let left = Vec2::new(facing.y, -facing.x);
    let flat = |side: f32, ahead: f32| left * side + facing * ahead;
    let eyes = flat(x, z);
    let (yaw, pitch) = (Vec2::from_angle(yaw.to_radians()), Vec2::from_angle(pitch.to_radians()));
    let look = flat(yaw.y, yaw.x) * pitch.x;
    (at + Vec3::new(eyes.x, y, eyes.y), Vec3::new(look.x, pitch.y, look.y))
}

// Between two ticks of a beam, the short way round.
fn between(a: [i16; 5], b: [i16; 5], k: f32) -> [f32; 5] {
    std::array::from_fn(|i| {
        let mut d = f32::from(b[i]) - f32::from(a[i]);
        if i == 3 {
            d = (d + 540.).rem_euclid(360.) - 180.;
        }
        let v = f32::from(a[i]) + d * k;
        if i < 3 { v * 0.01 } else { v }
    })
}

impl Run {
    /// The beam of a hero burns whatever it sweeps over.
    pub(super) fn beam(&mut self, h: usize, who: &Brawler) {
        let hero = &mut self.heroes[h];
        hero.devil.beam = None;
        let jin = &hero.jin;
        let Some(blow) = jin.blow(who).filter(|b| !b.beam.is_empty()) else { return };
        let Some(i) = jin.frame.checked_sub(u32::from(blow.first)).map(|i| i as usize) else { return };
        let Some(&now) = blow.beam.get(i) else { return };
        let before = blow.beam[i.saturating_sub(1)];
        if i == 0 {
            crate::audio::play(35, 31, 0.4, None);
        }
        let (at, facing) = (jin.pos, jin.facing);
        for step in 1..=STEPS {
            let (eyes, look) = placed(at, facing, between(before, now, f32::from(step) / f32::from(STEPS)));
            self.ray(h, blow, eyes, look);
        }
    }

    fn ray(&mut self, h: usize, blow: &Blow, eyes: Vec3, look: Vec3) {
        let Some(place) = &mut self.place else { return };
        let far = eyes + look * FAR;
        let end = eyes + (far - eyes) * place.sight(eyes, far).min(1.);
        let hit = place.scorch(eyes, end + look * 0.1, blow.damage, &mut self.globals);
        let end = hit.unwrap_or(end);
        self.heroes[h].devil.beam = Some([eyes, end]);
        let mut felled = vec![];
        let mut points = vec![];
        for (i, e) in self.foes.iter_mut().enumerate() {
            let hero = &mut self.heroes[h];
            if e.body.hp == 0 || hero.devil.met.contains(&e.index) {
                continue;
            }
            // The nearest point of the beam to the middle of the body.
            let middle = e.body.pos + Vec3::Y * 0.95;
            let k = (middle - eyes).dot(look).clamp(0., eyes.distance(end));
            let near = eyes + look * k;
            if near.xz().distance(middle.xz()) > THICK || (near.y - middle.y).abs() > 1.05 {
                continue;
            }
            hero.devil.met.push(e.index);
            let dir = look.xz().normalize_or(hero.jin.facing);
            let strong = e.boss && e.striking();
            if strong {
                e.body.hp = e.body.hp.saturating_sub(blow.damage);
            } else {
                e.body.take(blow, 100, dir);
            }
            if e.body.hp == 0 {
                if strong {
                    e.body.take(blow, 0, dir);
                }
                felled.push(i);
            }
            hero.hits = hero.hits.saturating_add(1);
            hero.combo_time = 66;
            points.push(near);
        }
        for i in felled {
            self.beaten(i);
        }
        for at in points {
            self.contact(at, false, true);
        }
    }
}
