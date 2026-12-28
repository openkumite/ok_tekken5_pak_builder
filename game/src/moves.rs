//! Pad notation is relative to the opponent. The nine direction mask bits
//! run from down-back (2), through neutral (32), to up-forward (512).
use crate::book::{Book, Link};
use kumite_sdk::button::*;

#[derive(Clone, Copy, Default)]
pub struct Footwork {
    state: u16,
    frame: u16,
    tap: (u16, u8),
    history: [(u16, u16); 8],
}
impl Footwork {
    fn matches(&self, command: &crate::book::Sequence, buttons: u16, dir: u16) -> bool {
        let l = command.input;
        if buttons != l.buttons || (l.directions != 0 && l.directions & dir == 0) {
            return false;
        }
        if command.prefix.is_empty() {
            return true;
        }
        // The last direction and its button can arrive on different ticks.
        // A quiet controller before the first input is neutral.
        let skip = usize::from(self.history[0].0 == dir);
        let mut time = 1;
        if skip == 1 {
            time += u32::from(self.history[0].1);
        }
        for (i, &want) in command.prefix.iter().rev().enumerate() {
            let (got, held) = self.history[i + skip];
            let initial = i + 1 == command.prefix.len();
            if want & (if got == 0 && initial { 32 } else { got }) == 0 {
                return false;
            }
            if !initial {
                time += u32::from(held);
            }
        }
        time <= u32::from(command.ticks)
    }
    pub fn grab(&self, b: &Book, buttons: u16, dir: u16) -> Option<usize> {
        b.throws.iter().position(|t| self.matches(&t.command, buttons, dir))
    }
    pub fn button(&self, b: &Book, buttons: u16, dir: u16) -> Option<Link> {
        if let Some(command) = b.techniques.iter().find(|t| self.matches(t, buttons, dir)) {
            return Some(command.input);
        }
        let state = b.states.get(&self.state)?;
        find(&state.attacks, buttons, dir, self.frame.saturating_add(1))
    }
    pub fn step(&mut self, b: &Book, dir: u16, press: bool) {
        if self.history[0].0 == dir {
            self.history[0].1 = self.history[0].1.saturating_add(1)
        } else {
            self.history.rotate_right(1);
            self.history[0] = (dir, 1);
        }
        let mut dash = None;
        self.tap.1 = self.tap.1.saturating_sub(1);
        if press && matches!(dir, 16 | 64) {
            if self.tap.0 == dir && self.tap.1 > 0 {
                dash = Some(if dir == 64 { 0x8001 } else { 0x8002 });
                self.tap = (0, 0);
            } else {
                self.tap = (dir, 13)
            }
        }
        self.frame = self.frame.saturating_add(1);
        let Some(s) = b.states.get(&self.state).or_else(|| b.states.get(&b.base)) else { return };
        let next = s.next.iter().find(|l| {
            (l.first..=l.last).contains(&self.frame)
                && (l.directions < 128 && l.directions & dir != 0 || Some(l.directions) == dash)
        });
        if let Some(l) = next {
            self.state = l.to;
            self.frame = 0;
        } else if self.frame >= s.end {
            self.state = s.rest;
            self.frame = 0;
        }
    }
}

pub fn direction(pad: u16, side: usize) -> u16 {
    let axis = |a, b| i32::from(pad & a != 0) - i32::from(pad & b != 0);
    let f = if side == 0 { axis(RIGHT, LEFT) } else { axis(LEFT, RIGHT) };
    1 << (5 + f + 3 * axis(UP, DOWN))
}
pub fn find(links: &[Link], buttons: u16, direction: u16, frame: u16) -> Option<Link> {
    links.iter().copied().find(|l| {
        l.buttons == buttons
            && (l.directions == 0 || l.directions & direction != 0)
            && (l.first..=l.last).contains(&frame)
    })
}
pub fn opener(b: &Book, buttons: u16, dir: u16) -> Option<Link> {
    find(&b.openers, buttons, dir, 1)
        .or_else(|| find(&b.openers, buttons, 32, 1))
        .or_else(|| find(&b.openers, 1 << (buttons.trailing_zeros().min(3)), 32, 1))
}
pub fn describe(pad: u16) -> String {
    let mut s = match direction(pad, 0) {
        2 => "db",
        4 => "d",
        8 => "df",
        16 => "b",
        64 => "f",
        128 => "ub",
        256 => "u",
        512 => "uf",
        _ => "",
    }
    .to_string();
    for (i, bit) in ATTACKS.iter().enumerate() {
        if pad & bit != 0 {
            if !s.is_empty() {
                s.push('+')
            }
            s.push(char::from(b'1' + i as u8));
        }
    }
    s
}

pub fn notation(c: &crate::book::Command) -> String {
    let mut before = 0;
    let mut keys = vec![];
    for &(pad, _) in &c.pads {
        if pad & !before != 0 {
            keys.push(describe(pad))
        }
        before = pad;
    }
    keys.join("  ")
}

// An input may replace the next hit *before* its active frame, or lead
// into a later hit on the same animation. Restart only on a fresh clip.
pub fn transition(b: &Book, id: u16, frame: u16, pending: Option<Link>) -> Option<(u16, u16)> {
    let m = &b.strikes[&id];
    let link = pending.or(m.automatic)?;
    if frame <= link.switch && frame < m.end {
        return None;
    }
    let next = &b.strikes[&link.to];
    let carry = m.motion == next.motion && next.first >= frame;
    Some((link.to, if carry { frame } else { 0 }))
}

// Only mark a string as mapped if every button edge resolves in order,
// including its activation window. This does not predict damage or hits.
pub fn status(b: &Book, c: &crate::book::Command) -> &'static str {
    let mut previous = 0;
    let mut active = None;
    let mut steps = Footwork::default();
    let mut found = false;
    let mut frame = 0;
    let mut pending: Option<Link> = None;
    for &(pad, n) in &c.pads {
        for _ in 0..n {
            let press = pad & !previous;
            let edge = press & 15;
            previous = pad;
            frame += 1;
            if let Some(id) = active {
                let m = &b.strikes[&id];
                if let Some((to, t)) = transition(b, id, frame, pending) {
                    active = Some(to);
                    frame = t;
                    pending = None;
                } else if frame >= m.end {
                    active = None;
                }
            }
            if edge == 0 {
                if active.is_none() {
                    steps.step(b, direction(pad, 0), press & (RIGHT | LEFT) != 0);
                }
                continue;
            }
            found = true;
            let dir = direction(pad, 0);
            if let Some(id) = active {
                if pending.is_some() {
                    return "Partial input support";
                }
                let Some(l) = find(&b.strikes[&id].links, pad & 15, dir, frame) else { return "Partial input support" };
                pending = Some(l);
            } else {
                if steps.grab(b, pad & 15, dir).is_some() {
                    return "Front throw input";
                }
                let Some(l) = steps.button(b, pad & 15, dir).or_else(|| find(&b.openers, pad & 15, dir, 1)) else {
                    return "Partial input support";
                };
                active = Some(l.to);
                steps = Footwork::default();
                frame = 0;
            }
        }
    }
    if found { "Button sequence mapped" } else { "Directional inputs only" }
}
