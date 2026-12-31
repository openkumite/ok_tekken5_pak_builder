//! The enemies: who comes, how he looks for a way to attack and what he does
//! then. How often each attack comes and from how far is the disc's.
use super::{
    Run,
    body::{Action, Body, pace, separate, turn},
    stage::{Event, Watch},
};
use crate::{
    book::{Brawler, Foe},
    fight::Impact,
};
use glam::{Vec2, Vec3, Vec3Swizzles};

const LEVEL: u16 = 0x3a;
const SHARE: u16 = 0x3c;
const LIFE: u16 = 0x3d;
// Only so many attack at a time. More players draw more of them.
const TURNS: usize = 2;
const PATIENCE: u16 = 150;
const SHOT_SPEED: f32 = 0.2;
const SHOT_LIFE: u16 = 100;
const SEEN: f32 = 16.;

pub struct Enemy {
    pub body: Body,
    /// His place in the layout, his fighter and his body among the cast.
    pub index: usize,
    pub who: usize,
    pub slot: usize,
    pub life: u16,
    level: usize,
    share: u32,
    wait: u16,
    // The attack he is about to make, and for how long he has tried.
    plan: Option<(u8, u16)>,
    // Turns away from the straight way while something stands in it.
    detour: i8,
    pub boss: bool,
}

pub struct Shot {
    pub pos: Vec3,
    way: Vec3,
    blow: (usize, u8),
    share: u32,
    age: u16,
}

impl Enemy {
    pub fn new(index: usize, foe: &Foe, fighters: &[Brawler]) -> Option<Self> {
        // `chr_tk_standard1_lv2_000123`: the fighter has the longest name that fits.
        let name = foe.name.strip_prefix("chr_").unwrap_or(&foe.name);
        let fits = fighters.iter().enumerate().filter(|(_, f)| name.starts_with(f.code.as_str()));
        let who = fits.max_by_key(|(_, f)| f.code.len())?.0;
        let value = |k: u16, or: u32| foe.values.get(&k).copied().unwrap_or(or);
        let life = value(LIFE, 100).clamp(1, u32::from(u16::MAX)) as u16;
        let mut body = Body::new(foe.pos.into(), foe.facing.into(), life, true);
        // Some drop in from above.
        body.ground = false;
        body.set(Action::Fall);
        Some(Self {
            body,
            index,
            who,
            slot: 0,
            life,
            level: value(LEVEL, 0) as usize,
            share: value(SHARE, 100),
            wait: 40,
            plan: None,
            detour: 0,
            boss: name.starts_with("boss"),
        })
    }
    pub fn striking(&self) -> bool {
        self.plan.is_some() || matches!(self.body.action, Action::Strike(_))
    }
}

impl Run {
    /// Whoever the room calls comes in.
    pub(super) fn arrivals(&mut self) {
        let Some(place) = &mut self.place else { return };
        for i in 0..place.foes.len() {
            if place.watch[i] != Watch::Present || self.foes.iter().any(|e| e.index == i) {
                continue;
            }
            match Enemy::new(i, &place.foes[i], &self.data.fighters) {
                Some(mut e) => {
                    // He waits outside until a body is free for him.
                    let used = |s: &usize| self.foes.iter().any(|o| o.slot == *s);
                    let free = (0..self.cast.len()).find(|s| self.cast[*s] == e.who && !used(s));
                    if let Some(slot) = free {
                        e.slot = slot;
                        self.foes.push(e);
                    } else if let Some(k) = self.foes.iter().position(|o| o.who == e.who && !place.wanted(o.index)) {
                        // Somebody left behind steps back for him.
                        // One who lies beaten does not come back.
                        if self.foes[k].body.hp > 0 {
                            place.watch[self.foes[k].index] = Watch::Waiting;
                        }
                        self.foes.remove(k);
                    }
                }
                None => place.watch[i] = Watch::Dead,
            }
        }
        let near = |foe: &Body| {
            self.heroes.iter().any(|h| {
                let d = h.jin.pos - foe.pos;
                d.y.abs() < 6. && d.xz().length() < 40.
            })
        };
        place.strays = self.foes.iter().filter(|e| !near(&e.body)).map(|e| e.index).collect();
        // Bodies stay for a moment.
        self.foes.retain(|e| e.body.hp > 0 || e.body.frame < 110);
    }

    // The hero a foe goes for: the closest who stands and can be seen.
    fn prey(&self, foe: &Body) -> Option<usize> {
        let rank = |h: usize| {
            let jin = &self.heroes[h].jin;
            (jin.fallen(), jin.pos.distance_squared(foe.pos))
        };
        let near = |h: &usize| {
            let jin = &self.heroes[*h].jin;
            jin.hp > 0 && jin.pos.distance(foe.pos) < SEEN && (jin.pos.y - foe.pos.y).abs() < 3.5
        };
        (0..self.heroes.len()).filter(near).min_by(|&a, &b| {
            let (a, b) = (rank(a), rank(b));
            a.0.cmp(&b.0).then(a.1.total_cmp(&b.1))
        })
    }

    pub(super) fn chance(&mut self, of: u32) -> u32 {
        // Xorshift: equal on every device.
        self.dice ^= self.dice << 13;
        self.dice ^= self.dice >> 17;
        self.dice ^= self.dice << 5;
        self.dice % of.max(1)
    }

    pub(super) fn enemies(&mut self) {
        let Some(place) = self.place.take() else { return };
        let data = self.data.clone();
        let turns = TURNS + self.heroes.len() - 1;
        let mut lost = vec![];
        for i in 0..self.foes.len() {
            let e = &mut self.foes[i];
            if e.body.halt > 0 {
                e.body.halt -= 1;
                continue;
            }
            let who = &data.fighters[e.who];
            e.body.advance(who, &place);
            // Whoever is knocked into the depth is beaten as well.
            if e.body.hp > 0 && e.body.pos.y < e.body.safe.y - 30. {
                e.body.hp = 0;
                lost.push(i);
            }
            e.wait = e.wait.saturating_sub(1);
            if e.body.hp == 0 || place.held {
                continue;
            }
            let prey = self.prey(&self.foes[i].body);
            if let Some(h) = prey {
                self.decide(i, h, who, &place, turns);
            } else if self.foes[i].body.free() && self.foes[i].body.ground {
                self.foes[i].body.set(Action::Stand);
            }
            self.foe_blow(i, who, &place);
        }
        for i in 1..self.foes.len() {
            let (before, after) = self.foes.split_at_mut(i);
            for e in before {
                separate(&mut e.body, &mut after[0].body, &place);
            }
        }
        for h in 0..self.heroes.len() {
            let (before, after) = self.heroes.split_at_mut(h);
            for e in self.foes.iter_mut().filter(|e| e.body.hp > 0) {
                separate(&mut after[0].jin, &mut e.body, &place);
            }
            for other in before {
                separate(&mut other.jin, &mut after[0].jin, &place);
            }
        }
        self.place = Some(place);
        for i in lost {
            self.beaten(i);
        }
        self.shots();
    }

    fn decide(&mut self, i: usize, h: usize, who: &Brawler, place: &super::stage::Place, turns: usize) {
        let busy = self.foes.iter().filter(|e| e.body.hp > 0 && e.striking()).count();
        let jin = &self.heroes[h].jin;
        let (goal, down) = (jin.pos, jin.fallen());
        let e = &self.foes[i];
        let d = (goal - e.body.pos).xz();
        let gap = d.length();
        if !e.body.free() || !e.body.ground {
            return;
        }
        // Weights by level say which attack comes. Those that fit the distance count.
        if e.plan.is_none() && e.wait == 0 && !down && busy < turns {
            let weight = |t: &&crate::book::Trick| {
                let near = (t.near..=t.far.max(t.near + 1.)).contains(&gap);
                let w = t.weights.get(e.level.min(t.weights.len().saturating_sub(1))).copied().unwrap_or(0);
                if near { u32::from(w) } else { 0 }
            };
            let sum: u32 = who.tricks.iter().map(|t| weight(&t)).sum();
            if sum > 0 {
                let mut left = self.chance(sum);
                let e = &self.foes[i];
                let level = e.level;
                let pick = who.tricks.iter().find(|t| {
                    let near = (t.near..=t.far.max(t.near + 1.)).contains(&gap);
                    let w = t.weights.get(level.min(t.weights.len().saturating_sub(1))).copied().unwrap_or(0);
                    let w = if near { u32::from(w) } else { 0 };
                    let hit = left < w;
                    left = left.saturating_sub(w);
                    hit
                });
                self.foes[i].plan = pick.map(|t| (t.blow, PATIENCE));
            }
        }
        let e = &mut self.foes[i];
        let body = &mut e.body;
        body.facing = turn(body.facing, d.normalize_or(body.facing), 0.14);
        let want = match e.plan {
            Some((b, _)) => reach(who, b),
            // Whoever waits keeps his distance.
            None => 2.6 + (e.index % 3) as f32 * 0.5,
        };
        if let Some((b, left)) = e.plan {
            if down || left == 0 {
                e.plan = None;
                e.wait = 30;
            } else if gap <= want && d.dot(body.facing) > 0.8 * gap {
                body.set(Action::Strike(b));
                body.frame = 0;
                e.plan = None;
                e.wait = (100 - 14 * e.level.min(4)) as u16;
                return;
            } else {
                e.plan = Some((b, left - 1));
            }
        }
        let action = if gap > want + 4. {
            Action::Run
        } else if gap > want {
            Action::Walk
        } else if gap < want - 1.2 && e.plan.is_none() {
            Action::Back
        } else {
            Action::Stand
        };
        body.set(action);
        let (name, frame, looped) = body.motion(who);
        let step = who.clips.get(name).map_or(Vec2::ZERO, |c| pace(c, frame, looped));
        if action == Action::Stand {
            return;
        }
        // Around whatever stands in the way.
        let before = body.flat();
        let angle = f32::from(e.detour) * 0.5;
        let way = Vec2::from_angle(angle).rotate(body.facing) * step.y;
        body.travel(way, place);
        let moved = body.flat().distance(before);
        if step.y.abs() > 0.004 && moved < step.y.abs() * 0.35 {
            e.detour = match e.detour {
                0 => 1 - 2 * (e.index % 2) as i8,
                n if n.abs() < 4 => n + n.signum(),
                n => -n.signum(),
            };
        } else if self.ticks.is_multiple_of(40) {
            e.detour -= e.detour.signum();
        }
    }

    // The limb of a foe meets a hero, or his shot leaves.
    fn foe_blow(&mut self, i: usize, who: &Brawler, place: &super::stage::Place) {
        let e = &mut self.foes[i];
        let Action::Strike(b) = e.body.action else { return };
        let Some(blow) = who.blows.get(usize::from(b)) else { return };
        if let Some(clip) = who.clips.get(&blow.clip) {
            e.body.follow(pace(clip, e.body.frame, false), place);
        }
        if e.body.frame + 3 == u32::from(blow.first) {
            crate::audio::play(35, if blow.foot { 31 } else { 30 }, 0.23, None);
        }
        if blow.shot() {
            let clip = who.clips.get(&blow.clip).map_or(40, |c| u32::from(c.ticks));
            if e.body.frame == (clip / 2).max(1) && !e.body.contacted {
                e.body.contacted = true;
                let from = e.body.pos + Vec3::Y * 1.2;
                let near = self.heroes.iter().filter(|h| h.jin.hp > 0).map(|h| h.jin.pos + Vec3::Y);
                let at = near.min_by(|a, b| a.distance_squared(from).total_cmp(&b.distance_squared(from)));
                let ahead = Vec3::new(e.body.facing.x, 0., e.body.facing.y);
                let way = at.map_or(ahead, |p| (p - from).normalize_or(ahead)) * SHOT_SPEED;
                self.shots.push(Shot { pos: from, way, blow: (e.who, b), share: e.share, age: 0 });
            }
            return;
        }
        let live = u32::from(blow.first)..=u32::from(blow.last).max(u32::from(blow.first) + 2);
        if e.body.contacted || blow.damage == 0 || !live.contains(&e.body.frame) {
            return;
        }
        let (at, dir, share) = (e.body.pos, e.body.facing, e.share);
        for h in 0..self.heroes.len() {
            let jin = &self.heroes[h].jin;
            let d = jin.flat() - at.xz();
            let fits = (0.05..if blow.foot { 1.55 } else { 1.3 }).contains(&d.dot(dir))
                && d.perp_dot(dir).abs() < 0.6
                && (jin.pos.y - at.y).abs() < 1.1;
            if fits && self.hit_hero(h, blow, share, dir) {
                self.foes[i].body.contacted = true;
                self.foes[i].body.halt = self.heroes[h].jin.halt;
            }
        }
    }

    /// A blow, a shot or a trap meets a hero. False: he was not open to it.
    pub(super) fn hit_hero(&mut self, h: usize, blow: &crate::book::Blow, share: u32, dir: Vec2) -> bool {
        let own = self.own;
        let hero = &mut self.heroes[h];
        let jin = &mut hero.jin;
        if jin.hp == 0 || jin.fallen() || matches!(jin.action, Action::Hurt | Action::BodyHit) {
            return false;
        }
        let blocked = matches!(jin.action, Action::Guard | Action::Block) && jin.facing.dot(dir) < -0.25;
        if blocked {
            jin.set(Action::Block);
            jin.frame = 0;
            jin.drift = dir * 0.016;
        } else {
            // The devil feels only half of it.
            let before = jin.hp;
            jin.take(blow, if hero.devil.on { share / 2 } else { share }, dir);
            hero.devil.wound(before - jin.hp);
            hero.pending = None;
            hero.hits = 0;
            if hero.crew == super::Crew::Player && own.is_none_or(|own| own == hero.seat) {
                kumite_sdk::rumble(if own.is_some() { 0 } else { hero.seat as u8 }, 0.25, 0.22);
            }
        }
        let point = hero.jin.pos + Vec3::new(-dir.x * 0.33, if blow.foot { 1.1 } else { 1.32 }, -dir.y * 0.33);
        let still = self.contact(point, blocked, blow.foot);
        self.heroes[h].jin.halt = still;
        true
    }

    fn shots(&mut self) {
        let data = self.data.clone();
        for mut s in std::mem::take(&mut self.shots) {
            s.age += 1;
            let next = s.pos + s.way;
            let wall = self.place.as_ref().is_some_and(|p| p.sight(s.pos, next) < 1.);
            let blow = &data.fighters[s.blow.0].blows[usize::from(s.blow.1)];
            let met = (0..self.heroes.len()).find(|&h| {
                let jin = &self.heroes[h].jin;
                jin.hp > 0 && (jin.pos + Vec3::Y).distance(next) < 0.75
            });
            let done = met.is_some_and(|h| self.hit_hero(h, blow, s.share, s.way.xz().normalize_or(Vec2::X)));
            if !wall && !done && s.age < SHOT_LIFE {
                self.shots.push(Shot { pos: next, ..s });
            }
        }
    }

    /// Somebody fell for good.
    pub(super) fn beaten(&mut self, i: usize) {
        let e = &self.foes[i];
        self.gold += if e.boss { 5000 } else { u32::from(e.life) };
        self.score += if e.boss { 5000 } else { 500 };
        if let Some(p) = &mut self.place {
            p.watch[e.index] = Watch::Dead;
        }
    }

    // What both see and hear of a contact, and how long they hold still.
    pub(super) fn contact(&mut self, point: Vec3, blocked: bool, kick: bool) -> u8 {
        self.impact = Some(Impact { point: point.xz(), height: point.y, blocked, by: None, age: 0, drift: Vec2::ZERO });
        let still = if blocked {
            2
        } else if kick {
            5
        } else {
            3
        };
        let sound = if blocked {
            2
        } else if kick {
            16
        } else {
            7
        };
        crate::audio::play(35, sound, 0.4, None);
        // A group plays on while two of them collide.
        if self.heroes.len() > 1 {
            return still;
        }
        self.freeze = still;
        0
    }

    pub(super) fn traps(&mut self) {
        for h in 0..self.heroes.len() {
            let dir = self.place.as_ref().and_then(|p| p.hazard(self.heroes[h].jin.pos));
            if let Some(dir) = dir {
                let blow = crate::book::Blow { damage: 50, kind: 0x1000, foot: true, ..Default::default() };
                let jin = &mut self.heroes[h].jin;
                // Nobody guards against a blade.
                if matches!(jin.action, Action::Guard | Action::Block) {
                    jin.set(Action::Stand);
                }
                self.hit_hero(h, &blow, 100, dir);
            }
            let jin = &self.heroes[h].jin;
            let feet = jin.pos;
            let awake = jin.hp > 0 && !jin.fallen();
            if let Some((dir, damage)) = self.place.as_mut().filter(|_| awake).and_then(|p| p.touch(feet)) {
                let blow = crate::book::Blow { damage, kind: 0x1000, ..Default::default() };
                self.hit_hero(h, &blow, 100, dir);
            }
        }
    }

    /// The room tells its news once a tick.
    pub(super) fn news(&mut self) -> Vec<Event> {
        self.place.as_mut().map(|p| std::mem::take(&mut p.events)).unwrap_or_default()
    }
}

/// The bodies a room needs at once, fighter by fighter. Their models are
/// loaded before anybody comes in.
pub fn cast(place: &super::stage::Place, fighters: &[Brawler], players: usize) -> Vec<usize> {
    let mut most: Vec<usize> = vec![0; fighters.len()];
    let mut groups: Vec<&str> = place.foes.iter().map(|f| f.group.as_str()).collect();
    groups.sort_unstable();
    groups.dedup();
    for g in groups {
        let mut here = vec![0; fighters.len()];
        for f in place.foes.iter().filter(|f| f.group == g) {
            if let Some(e) = Enemy::new(0, f, fighters) {
                here[e.who] += 1;
            }
        }
        for (m, h) in most.iter_mut().zip(here) {
            *m = (*m).max(h.min(3 + players));
        }
    }
    // Fewer of the most common ones where there are too many kinds.
    while most.iter().sum::<usize>() > super::CAST {
        let Some(i) = (0..most.len()).max_by_key(|&i| most[i]) else { break };
        most[i] -= 1;
    }
    most.iter().enumerate().flat_map(|(who, n)| std::iter::repeat_n(who, *n)).collect()
}

// How near a foe has to come so that the blow lands: its way and the limb.
fn reach(who: &Brawler, b: u8) -> f32 {
    let Some(blow) = who.blows.get(usize::from(b)) else { return 1. };
    if blow.shot() {
        return 12.;
    }
    let way = who.clips.get(&blow.clip).and_then(|c| c.way.get(usize::from(blow.first.min(600)) / 6));
    let way = way.map_or(0., |w| f32::from(w[1]) * 0.01);
    (way + if blow.foot { 1.2 } else { 1. }).clamp(1., 5.)
}
