//! The computer's player of a guest. It knows the whole move list of its fighter, strings and throws included, does
//! not repeat itself, blocks what it sees coming at the right height and answers what was blocked or missed.
use super::*;
use crate::book::{STANDING, Sequence};
use ok_pak_common::versus::{Level, View};
use std::collections::VecDeque;

/// In percent: how often it blocks a blow, steps out of its way, goes on with a string, answers an opening.
const BLOCKS: u32 = 72;
const STEPS: u32 = 10;
const STRINGS: u32 = 76;
const ANSWERS: u32 = 80;
/// Ticks each direction of a motion is held, and a button.
const TAP: u8 = 2;
/// Metres a limb reaches from where its owner stands.
const LIMB: f32 = 1.25;

#[derive(Clone, Default)]
pub(super) struct Rival {
    /// What to press next: a direction and the buttons.
    keys: VecDeque<(u16, u16)>,
    wait: u8,
    /// The last moves it began.
    recent: VecDeque<usize>,
    /// The blow in the way: how it is met, and for how many ticks yet.
    guard: Option<(u16, u8)>,
    met: Option<String>,
    /// The strike whose follow-up is chosen.
    string: Option<u16>,
    seed: u32,
}

/// A move from a standing start.
struct Plan<'a> {
    prefix: &'a [u16],
    input: Link,
    reach: f32,
    low: bool,
    throws: bool,
}

fn plans(book: &Book) -> Vec<Plan<'_>> {
    let strike = |prefix, input: Link| {
        let m = book.strikes.get(&input.to)?;
        // (a motion with conditions of its own is left to people)
        let plain = input.buttons & 15 != 0 && input.directions < 1024 && m.first > 0 && m.damage > 0;
        let ahead = m.travel.iter().take(m.first.into()).map(|t| -f32::from(t[1])).sum::<f32>() * 0.001;
        plain.then_some(Plan { prefix, input, reach: LIMB + ahead.clamp(-0.2, 1.6), low: m.level == 1, throws: false })
    };
    let openers = book.openers.iter().filter_map(|l| strike(&[][..], *l));
    let standing = |s: &&Sequence| s.states.is_empty() || s.states.contains(&book.base);
    let motions = book.techniques.iter().filter(standing).filter_map(|s| strike(&s.prefix[..], s.input));
    let throws = book
        .throws
        .iter()
        .filter(|t| t.target == STANDING && standing(&&t.command) && t.command.input.buttons != 0)
        .map(|t| Plan {
            prefix: &t.command.prefix,
            input: t.command.input,
            reach: f32::from(t.range) * 0.001,
            low: false,
            throws: true,
        });
    openers.chain(motions).chain(throws).collect()
}

/// One of the directions of a mask, neutral where that will do.
fn one(mask: u16) -> u16 {
    let mask = mask & 0x3fe;
    if mask == 0 || mask & 32 != 0 { 32 } else { mask.isolate_lowest_one() }
}
/// The pad for a direction toward (right) or away from the other.
fn pad(dir: u16, side: usize) -> u16 {
    let i = dir.trailing_zeros() as i32 - 1;
    let (x, y) = (i % 3 - 1, i / 3 - 1);
    let (fore, back) = if side == 0 { (RIGHT, LEFT) } else { (LEFT, RIGHT) };
    [(x > 0, fore), (x < 0, back), (y > 0, UP), (y < 0, DOWN)].into_iter().filter(|v| v.0).map(|v| v.1).sum()
}
const BACK: u16 = 16;
const AHEAD: u16 = 64;
const LOW_BACK: u16 = 2;

impl Rival {
    pub fn new(seed: u32) -> Self {
        Self { seed, ..Default::default() }
    }
    fn chance(&mut self, of: usize) -> usize {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 16) as usize % of.max(1)
    }
    fn likely(&mut self, percent: u32) -> bool {
        self.chance(100) < percent as usize
    }
    fn hold(&mut self, dir: u16, buttons: u16, ticks: u8) {
        self.keys.extend((0..ticks).map(|_| (dir, buttons)));
    }

    /// The pad of this tick. `None`: the fight's own player knows better.
    pub fn pad(&mut self, f: &Fight, other: &View) -> Option<u16> {
        let me = &f.players[0];
        let (book, side) = (f.book(0), f.side(0));
        if f.pair.is_some() || me.steps.posture(book).is_some() && !matches!(me.action, Action::Attack(_)) {
            self.keys.clear();
            return None;
        }
        let gap = me.pos.distance(f.players[1].pos);
        if let Action::Attack(id) = me.action {
            self.guard = None;
            self.follow(&book.strikes[&id], id, me.frame);
            return Some(self.keys.pop_front().map_or(0, |(dir, buttons)| pad(dir, side) | buttons));
        }
        self.string = None;
        let ready = matches!(
            me.action,
            Action::Idle
                | Action::Approach(_)
                | Action::Step(_)
                | Action::Block(_)
                | Action::CrouchWalk
                | Action::SideWalk(_)
        );
        if !ready {
            self.keys.clear();
            // (up again, by one way or another)
            let down = matches!(me.action, Action::Ground(_) | Action::Down);
            return Some(if down && self.likely(8) { [UP, LEFT, RIGHT, 4, 8, 1][self.chance(6)] } else { 0 });
        }
        if let Some(dir) = self.meet(other, gap) {
            return Some(pad(dir, side));
        }
        if let Some((dir, buttons)) = self.keys.pop_front() {
            return Some(pad(dir, side) | buttons);
        }
        // Somebody who recovers from a blow is open.
        let open = other.attacking && other.attack.is_none() && other.windup.is_none() && gap < 2.;
        if open && self.wait > 0 && self.likely(ANSWERS) {
            self.wait = 0;
        }
        if self.wait > 0 {
            self.wait -= 1;
            return Some(0);
        }
        self.choose(book, other, gap);
        self.keys.pop_front().map(|(dir, buttons)| pad(dir, side) | buttons).or(Some(0))
    }

    /// Blocks or steps aside, once for each blow.
    fn meet(&mut self, other: &View, gap: f32) -> Option<u16> {
        let blow = other.attack.as_ref().or(other.windup.as_ref().map(|w| &w.0));
        // (each blow of a string anew)
        if let Some(a) = blow.filter(|a| gap < 2.6 && self.met.as_ref() != Some(&a.name)) {
            self.met = Some(a.name.clone());
            let low = matches!(a.level, Level::Low | Level::SpecialLow | Level::Ground);
            if self.likely(BLOCKS) {
                self.keys.clear();
                self.guard = Some((if low { LOW_BACK } else { BACK }, 40));
            } else if self.likely(STEPS) {
                self.keys.clear();
                let dir = if self.likely(50) { 256 } else { 4 };
                self.hold(dir, 0, TAP);
                self.hold(32, 0, 12);
            }
        }
        self.met.take_if(|_| blow.is_none());
        let (dir, left) = self.guard?;
        self.guard = (blow.is_some() && left > 0).then(|| (dir, left - 1));
        if self.guard.is_none() {
            self.wait = self.chance(4) as u8;
        }
        Some(dir)
    }

    /// The next blow of a string, one of those there are.
    fn follow(&mut self, m: &Strike, id: u16, frame: u16) {
        if self.string != Some(id) {
            self.string = Some(id);
            // (what is still pressed is of this strike, or too late)
            self.keys.clear();
            let next: Vec<Link> =
                m.links.iter().copied().filter(|l| l.buttons & 15 != 0 && l.last > frame + 2).collect();
            if !next.is_empty() && self.likely(STRINGS) {
                let l = next[self.chance(next.len())];
                // (the button has to be a new one: let go first)
                let early = l.first.saturating_sub(frame).max(2);
                self.hold(32, 0, early.min(60) as u8);
                self.hold(one(l.directions), l.buttons & 15, TAP);
            }
        }
    }

    fn choose(&mut self, book: &Book, other: &View, gap: f32) {
        self.wait = 2 + self.chance(28) as u8;
        if gap > 2.4 {
            // Dash in, or walk.
            for (dir, ticks) in
                if self.likely(60) { [(AHEAD, 2), (32, 2), (AHEAD, 8)] } else { [(AHEAD, 8), (AHEAD, 6), (AHEAD, 4)] }
            {
                self.hold(dir, 0, ticks);
            }
            self.wait = 0;
            return;
        }
        let still = self.chance(100);
        if still < 6 {
            self.hold(BACK, 0, 10);
            return;
        } else if still < 12 {
            self.hold(if still.is_multiple_of(2) { 256 } else { 4 }, 0, TAP);
            self.hold(32, 0, 10);
            return;
        }
        let all = plans(book);
        let down = other.down;
        let fits = |p: &Plan| p.reach >= gap && if down { p.low } else { !p.throws || !other.air && !other.crouch };
        let mut can: Vec<usize> = (0..all.len()).filter(|i| fits(&all[*i]) && !self.recent.contains(i)).collect();
        // (one throw in four near by, however many there are)
        let throws = self.likely(25);
        if can.iter().any(|i| all[*i].throws == throws) {
            can.retain(|i| all[*i].throws == throws);
        }
        let Some(&i) = can.get(self.chance(can.len())) else {
            self.recent.pop_front();
            self.hold(if down { BACK } else { AHEAD }, 0, 6);
            return;
        };
        self.recent.push_back(i);
        if self.recent.len() > 12 {
            self.recent.pop_front();
        }
        let p = &all[i];
        self.hold(32, 0, TAP);
        for dir in p.prefix {
            self.hold(one(*dir), 0, TAP);
        }
        self.hold(one(p.input.directions), p.input.buttons & 15, TAP);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_direction_is_the_pad_that_gives_it() {
        for dir in (1..10).map(|i| 1u16 << i) {
            for side in 0..2 {
                assert_eq!(moves::direction(pad(dir, side), side), dir);
            }
        }
        assert_eq!([one(0), one(0x3fe), one(2 | 4), one(64)], [32, 32, 2, 64]);
    }
}
