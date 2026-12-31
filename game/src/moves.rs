//! Pad notation is relative to the opponent. The nine direction mask bits
//! run from down-back (2), through neutral (32), to up-forward (512).
use crate::{
    book::{Book, Link},
    button::*,
};

#[derive(Clone, Copy, Default)]
pub struct Footwork {
    state: u16,
    frame: u16,
    tap: (u16, u8),
    history: [(u16, u16); 8],
}
impl Footwork {
    // The final cancel controls which standing moves are available
    // during recovery. Hit stun and a new opener both reset this state.
    pub fn finish(&mut self, b: &Book, id: u16) {
        if let Some(s) = &b.alternate
            && s.after.binary_search(&id).is_ok()
        {
            self.state = s.state;
            self.frame = 0;
        } else if let Some(m) = b.strikes.get(&id).filter(|m| m.rest != 0 && b.states.contains_key(&m.rest)) {
            self.state = m.rest;
            self.frame = 0;
        }
    }
    /// Begin in a stance, as some recordings do.
    pub fn at(state: u16) -> Self {
        Self { state, ..Default::default() }
    }
    /// The current stance of one's own, or a clip that leads through it.
    pub fn posture<'a>(&self, b: &'a Book) -> Option<&'a crate::book::State> {
        b.states.get(&self.state).filter(|s| !s.body.is_empty())
    }
    /// The way out of it by the shortest direction, for the CPU.
    pub fn leave(&self, b: &Book) -> Option<u16> {
        let s = self.posture(b)?;
        let out = |to: &u16| b.states.get(to).is_none_or(|s| s.body.is_empty() || s.rest == b.base);
        s.next.iter().find(|l| l.directions < 1024 && out(&l.to)).map(|l| l.directions)
    }
    /// Take the second stance, if it is on the floor.
    pub fn lie(&mut self, b: &Book) {
        if let Some(s) = b.alternate.as_ref().filter(|s| s.lies) {
            *self = Self { state: s.state, ..Default::default() };
        }
    }
    pub fn stance<'a>(&self, b: &'a Book) -> Option<&'a crate::book::Stance> {
        b.alternate.as_ref().filter(|s| self.state == s.state || s.walk.iter().any(|&(id, _)| id == self.state))
    }
    pub fn body<'a>(&self, b: &'a Book) -> &'a [crate::book::Body] {
        let own = self.stance(b).map(|s| &s.body).or_else(|| self.posture(b).map(|s| &s.body));
        own.unwrap_or(&b.standing_body)
    }
    pub fn motion(&self, b: &Book) -> Option<(u16, u16, [i16; 2])> {
        let m = b.states.get(&self.state)?.step.as_ref()?;
        Some((m.slot, self.frame, *m.travel.get(usize::from(self.frame))?))
    }
    /// Forget all but the last directions. A motion can span two moves.
    pub fn renew(&mut self) {
        *self = Self { history: self.history, ..Self::default() };
    }
    /// Remember the direction of this tick.
    pub fn note(&mut self, dir: u16) {
        if self.history[0].0 == dir {
            self.history[0].1 = self.history[0].1.saturating_add(1)
        } else {
            self.history.rotate_right(1);
            self.history[0] = (dir, 1);
        }
    }
    /// The tick a move ends on belongs to what follows.
    pub fn unnote(&mut self) {
        self.history[0].1 = self.history[0].1.saturating_sub(1);
    }
    /// A motion of the stick that begins a move without a button.
    fn turn(&self, b: &Book, dir: u16) -> Option<Link> {
        b.techniques.iter().find(|t| t.input.buttons == 0 && self.matches(t, 0, dir)).map(|t| t.input)
    }
    /// A motion of the stick during a move, some with a button at the end.
    pub fn during(&self, m: &crate::book::Strike, frame: u16, buffer: Option<Buffered>, dir: u16) -> Option<Link> {
        let done = |t: &&crate::book::Sequence| {
            let (buttons, dir) = match buffer {
                _ if t.input.buttons == 0 => (0, dir),
                Some(b) => (b.buttons, b.dir),
                None => return false,
            };
            let new = t.input.directions & crate::book::NEWLY == 0 || self.history[0].1 == 1;
            new && (t.input.first..=t.input.last).contains(&frame) && self.matches(t, buttons, dir)
        };
        m.motions.iter().find(done).map(|t| t.input)
    }
    fn matches(&self, command: &crate::book::Sequence, buttons: u16, dir: u16) -> bool {
        if !command.states.is_empty() && !command.states.contains(&self.state) {
            return false;
        }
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
        let mut offset = skip;
        for (i, &want) in command.prefix.iter().rev().enumerate() {
            // The crouching throw recording briefly releases down and
            // returns to it for two ticks. Treat this as one hold unless
            // the command itself asks for neutral. Charge the elapsed time.
            if offset > 0
                && want & 32 == 0
                && self.history.get(offset) == Some(&(32, 1))
                && let Some(&(older, length)) = self.history.get(offset + 1)
                && older == self.history[offset - 1].0
            {
                time += 1 + u32::from(length);
                offset += 2;
            }
            let Some(&(got, held)) = self.history.get(offset) else { return false };
            offset += 1;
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
        // A directional command throw takes precedence over a parry
        // on its last input. A plain grab loses to the exact parry chord.
        let hand = b.throws.iter().position(|t| self.matches(&t.command, buttons, dir))?;
        let plain = b.throws[hand].command.input.directions == 0;
        // Up with the same buttons is an attack in the air.
        let jumps = |l: &Link| l.buttons == buttons && l.directions & dir != 0;
        if plain && (parry(b, buttons, dir) || dir >= 128 && b.openers.iter().any(jumps)) {
            return None;
        }
        Some(hand)
    }
    /// The throw that belongs to the current stance.
    pub fn hold(&self, b: &Book, buttons: u16, dir: u16) -> Option<usize> {
        let l = find(&self.posture(b)?.grabs, buttons, dir, self.frame.saturating_add(1))?;
        Some(usize::from(l.to))
    }
    pub fn button(&self, b: &Book, buttons: u16, dir: u16) -> Option<Link> {
        if let Some(command) = b.techniques.iter().find(|t| self.matches(t, buttons, dir)) {
            return Some(command.input);
        }
        let state = b.states.get(&self.state)?;
        find(&state.attacks, buttons, dir, self.frame.saturating_add(1))
    }
    /// Follow the directions. A direction or a motion alone can begin a move.
    pub fn step(&mut self, b: &Book, dir: u16, press: bool, gap: f32, side: usize) -> Option<Link> {
        self.note(dir);
        // The clip that the last direction leaves still reads its motions.
        if let Some(l) = self.turn(b, dir) {
            return Some(l);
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
        let s = b.states.get(&self.state).or_else(|| b.states.get(&b.base))?;
        let taken = |directions: u16| directions < 1024 && directions & dir != 0 || Some(directions) == dash;
        let strike = s
            .attacks
            .iter()
            .find(|l| l.buttons == 0 && (l.first..=l.last).contains(&self.frame) && taken(l.directions));
        if strike.is_some() {
            return strike.copied();
        }
        // Entries for the first tick alone take up a hold after a brief
        // release. Rolling from one direction to the next does not use them.
        let released = self.history[1].0 == 32;
        let next = s.next.iter().find(|l| {
            (l.first..=l.last).contains(&self.frame)
                && (l.last > 1 || released)
                && l.within.is_none_or(|mm| gap <= f32::from(mm) * 0.001)
                && (l.side == 0 || usize::from(l.side) == side + 1)
                && taken(l.directions)
        });
        if let Some(l) = next {
            self.state = l.to;
            self.frame = 0;
        } else if self.frame >= s.end {
            self.state = s.rest;
            self.frame = 0;
        }
        None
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
// Keep the current chord and its new edges separate. In a sliding
// input such as 4~3 both buttons can be down for one tick.
#[derive(Clone, Copy)]
pub struct Buffered {
    pub buttons: u16,
    pub dir: u16,
    edge: u16,
    remaining: u8,
    // The same buttons already have an effect.
    pub spare: bool,
}
impl Buffered {
    pub fn new(pad: u16, press: u16, side: usize) -> Self {
        Self { buttons: pad & 15, dir: direction(pad, side), edge: press & 15, remaining: 9, spare: false }
    }
    pub fn age(mut self) -> Option<Self> {
        self.remaining -= 1;
        (self.remaining != 0).then_some(self)
    }
    // Outlast the wait for a late switch.
    pub fn keep(self) -> Self {
        Self { remaining: 9, ..self }
    }
    pub fn follow(self, links: &[Link], frame: u16) -> Option<Link> {
        // The original asks that one button of the entry is new and all of
        // them are down. Others may go with them: 1+2 is also a 1.
        let part = |t| {
            links.iter().copied().find(|l| {
                l.buttons & self.edge != 0
                    && l.buttons & self.buttons == l.buttons
                    && (l.directions == 0 || l.directions & self.dir != 0)
                    && (l.first..=l.last).contains(&t)
            })
        };
        let at = |t| {
            find(links, self.buttons, self.dir, t).or_else(|| find(links, self.edge, self.dir, t)).or_else(|| part(t))
        };
        // The switch happens on the tick after the window. A press on
        // that same tick is still in time.
        let late =
            || at(frame.checked_sub(1)?).filter(|l| l.last + 1 == frame && (l.switch == l.last || l.switch == frame));
        at(frame).or_else(late)
    }
}
impl crate::book::Parry {
    pub fn stops(&self, level: u8) -> bool {
        self.level == level || self.level == crate::book::ANY_LEVEL && level != 1
    }
}
// A parry can wait behind a clip of one tick.
fn catches(b: &Book, id: u16) -> bool {
    let next = |m: &crate::book::Strike| m.automatic.and_then(|l| b.strikes.get(&l.to));
    b.strikes.get(&id).is_some_and(|m| !m.parries.is_empty() || next(m).is_some_and(|m| !m.parries.is_empty()))
}
fn parry(b: &Book, buttons: u16, dir: u16) -> bool {
    b.openers.iter().any(|l| l.buttons == buttons && l.directions & dir != 0 && catches(b, l.to))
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
    for &(pad, _) in &c.demo().pads {
        if pad & !before != 0 {
            keys.push(describe(pad))
        }
        before = pad;
    }
    keys.join("  ")
}

// A direction alone can steer a wind-up. Its links are for the left side of
// the screen, and the right side swaps up and down.
pub fn steer(m: &crate::book::Strike, frame: u16, dir: u16, side: usize) -> Option<Link> {
    let dir = match dir {
        _ if side == 0 => dir,
        2 | 4 | 8 => 256,
        128 | 256 | 512 => 4,
        _ => return None,
    };
    let held = |l: &&Link| l.buttons == 0 && l.directions & dir != 0 && (l.first..=l.last).contains(&frame);
    m.links.iter().find(held).copied()
}

// Start tracking the direction on the first hold frame. Releasing
// early leaves the original strike intact. Do not require a second edge.
pub fn hold(m: &crate::book::Strike, frame: u16, dir: u16, pending: &mut Option<Link>) {
    let Some(link) = m.charge else {
        return;
    };
    if !(link.first..=link.last).contains(&frame) {
        return;
    }
    if frame == link.first && dir & link.directions != 0 && pending.is_none() {
        *pending = Some(link);
    } else if dir & link.directions == 0 && pending.is_some_and(|l| l.buttons == 0) {
        *pending = None;
    }
}

/// Where the blow that landed on the last tick leads, or what is held on the pad.
pub fn landing(
    m: &crate::book::Strike,
    frame: u16,
    on: u8,
    held: (u16, u16),
    buffer: Option<Buffered>,
) -> Option<(Link, bool)> {
    let (buttons, dir) = held;
    use crate::book::{HELD, RELEASED};
    let on = on | HELD | RELEASED;
    m.landings.iter().filter(|l| l.on & on != 0).find_map(|l| {
        let i = l.input;
        // The pad is read at the switch.
        let first = if l.on < HELD { i.first } else { i.first.max(i.switch.min(i.last)) };
        if !(first..=i.last).contains(&frame) {
            return None;
        }
        let pressed = l.on < HELD && i.buttons != 0;
        let down = if l.on == RELEASED { !buttons } else { buttons };
        let holds = i.buttons & !down == 0 && (i.directions == 0 || i.directions & dir != 0);
        let taken = if pressed { buffer.is_some_and(|b| b.follow(&[i], frame).is_some()) } else { holds };
        taken.then_some((i, pressed))
    })
}

// The clock of a clip counts poses. Parts of one motion can run at different
// speeds, so another tick can show the same pose there.
fn same_pose(from: &crate::book::Strike, to: &crate::book::Strike, frame: u16) -> u16 {
    if from.poses == to.poses {
        return frame;
    }
    let pose = from.poses.get(usize::from(frame)).copied().unwrap_or(frame);
    if to.poses.is_empty() { pose } else { to.poses.partition_point(|&v| v < pose) as u16 }.max(1)
}

// An input may replace the next hit *before* its active frame, or lead
// into a later hit on the same animation. Restart only on a fresh clip.
pub fn transition(b: &Book, id: u16, frame: u16, pending: Option<Link>, dir: u16, gap: f32) -> Option<(u16, u16)> {
    let m = &b.strikes[&id];
    // A buffered attack takes priority over stance movement. Check
    // direction on the last pose before switching to the next one.
    if pending.is_none()
        && let Some(step) = m.steps.iter().find(|s| {
            let l = s.input;
            l.directions & dir != 0
                && (l.first.max(l.switch)..=l.last).contains(&frame.saturating_sub(1))
                && gap >= f32::from(s.beyond) * 0.001
        })
    {
        return Some((step.input.to, if step.carry { frame } else { 1 }));
    }
    let link = pending.or(m.automatic)?;
    if frame <= link.switch && frame < m.end {
        return None;
    }
    // A clip that begins behind the window of its own switch keeps going.
    if pending.is_none() && frame > link.last.max(link.switch) + 1 {
        return None;
    }
    let next = &b.strikes[&link.to];
    // A motion begins its move anew, even in the same clip.
    if pending.is_some() && m.motions.iter().any(|t| t.input == link) {
        return Some((link.to, 0));
    }
    let landing = m.landings.iter().find(|l| l.input == link);
    if let Some(l) = landing {
        return Some((link.to, if l.keep { same_pose(m, next, frame) } else { 0 }));
    }
    // A different clip can contain the same approach before branching
    // into a follow-up. Replaying the approach doubles the travel and
    // drops buttons queued for the next attack. Ignore stationary starts.
    if next.first == 0 && link.buttons == 0 && m.motion == next.motion {
        return Some((link.to, frame));
    }
    let prefix = usize::from(frame);
    let carry = next.first >= frame
        && ((link.buttons == 0 && link.directions != 0)
            || m.motion == next.motion
            || prefix >= 8
                && m.travel.get(..prefix).is_some_and(|steps| {
                    // Each axis was rounded to the nearest millimetre.
                    steps.iter().filter(|&&v| v != [0, 0]).count() >= 4
                        && next.travel.get(..prefix).is_some_and(|other| {
                            steps.iter().zip(other).all(|(a, b)| a[0].abs_diff(b[0]) <= 1 && a[1].abs_diff(b[1]) <= 1)
                        })
                }));
    Some((link.to, if carry { frame } else { 0 }))
}

// Only mark a string as mapped if every button edge resolves in order,
// including its activation window. This does not predict damage or hits.
pub fn status(b: &Book, c: &crate::book::Command) -> &'static str {
    let mut previous = 0;
    let mut active = None;
    let mut steps = Footwork::at(c.demo().start);
    let mut found = false;
    let mut frame = 0;
    let mut pending = None;
    let mut queued: Option<Buffered> = None;
    for &(pad, n) in &c.demo().pads {
        for _ in 0..n {
            let press = pad & !previous;
            previous = pad;
            if press & 15 != 0 {
                if queued.is_some() {
                    return "Partial input support";
                }
                found = true;
                queued = Some(Buffered::new(pad, press, 0));
            } else if let Some(key) = queued {
                queued = key.age();
                if queued.is_none() {
                    return "Partial input support";
                }
            }
            frame += 1;
            if let Some(id) = active {
                let m = &b.strikes[&id];
                if queued.is_some_and(|key| key.follow(&m.grabs, frame).is_some()) {
                    return "Throw input";
                }
                if pending.is_none()
                    && let Some(l) = queued.and_then(|key| key.follow(&m.links, frame))
                {
                    pending = Some(l);
                    queued = None;
                }
                hold(m, frame, direction(pad, 0), &mut pending);
                // The recordings expect their blows to land.
                let on = if m.first > 0 && frame > m.first { crate::book::HIT } else { 0 };
                if pending.is_none()
                    && let Some((l, pressed)) = landing(m, frame - 1, on, (pad & 15, direction(pad, 0)), queued)
                {
                    pending = Some(l);
                    if pressed {
                        queued = None;
                    }
                }
                if let Some((to, t)) =
                    transition(b, id, frame, pending, direction(pad, 0), f32::from(c.demo().distance) * 0.001)
                {
                    active = Some(to);
                    frame = t;
                    pending = None;
                    continue;
                }
                if frame < m.end {
                    continue;
                }
                steps.finish(b, id);
                active = None;
            }
            if let Some(Buffered { buttons, dir, .. }) = queued.take() {
                if steps.grab(b, buttons, dir).is_some() || steps.hold(b, buttons, dir).is_some() {
                    return "Throw input";
                }
                let opener = if steps.posture(b).is_some() { None } else { find(&b.openers, buttons, dir, 1) };
                let Some(l) = steps.button(b, buttons, dir).or(opener) else {
                    return "Partial input support";
                };
                active = Some(l.to);
                steps = Footwork::default();
                frame = 0;
            } else {
                steps.step(b, direction(pad, 0), press & (RIGHT | LEFT) != 0, f32::from(c.demo().distance) * 0.001, 0);
            }
        }
    }
    if queued.is_some() {
        "Partial input support"
    } else if found {
        "Button sequence mapped"
    } else {
        "Directional inputs only"
    }
}
