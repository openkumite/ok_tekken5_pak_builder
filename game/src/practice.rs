//! Practice controls. Menu previews, defensive drills and live recordings
//! feed the same pad processing as a local match.
use super::*;
use crate::book::Command;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PracticeMode {
    Freestyle,
    Cpu,
    Defensive,
}
use PracticeMode::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Training {
    pub cursor: usize,
    pub mode: PracticeMode,
    pub dummy: usize,
    pub counter: bool,
    pub capture: bool,
    pub stats: usize,
    pub analysis: bool,
    pub interval: usize,
    pub confirm: Option<bool>,
}
impl Default for Training {
    fn default() -> Self {
        Self {
            cursor: 0,
            mode: Freestyle,
            dummy: 0,
            counter: false,
            capture: false,
            stats: 1,
            analysis: false,
            interval: 0,
            confirm: None,
        }
    }
}
impl Training {
    pub const DUMMIES: [&str; 8] =
        ["STAND", "STAND GUARD", "CROUCH", "CROUCH GUARD", "GUARD ALL", "AUTO GUARD", "QUICK ROLL", "QUICK ROLL"];
    pub const INTERVALS: [&str; 3] = ["NORMAL", "SLOW", "FAST"];
    pub fn enabled(self, row: usize) -> bool {
        !matches!((self.mode, row), (Cpu, 4 | 5) | (Defensive, 5))
    }
}

#[derive(Clone, Default)]
pub struct Drill {
    // Map the visible row to its original command index.
    pub rows: Vec<usize>,
    pub choices: Vec<usize>,
    pub running: bool,
    next: usize,
    command: Option<(usize, usize, u8)>,
    wait: u8,
    pub recording: bool,
    pub tape: Vec<u16>,
    pub playing: Option<usize>,
    select: bool,
    chord: bool,
}
impl Drill {
    pub(super) fn new(commands: &[Command]) -> Self {
        let rows = commands.iter().enumerate().filter_map(|(i, c)| c.defensive().map(|_| i)).collect();
        Self { rows, ..Self::default() }
    }
    fn stop(&mut self) {
        self.running = false;
        self.next = 0;
        self.wait = 0;
        self.command = None;
        self.recording = false;
        self.playing = None;
        self.select = false;
        self.chord = false;
    }
    fn capture(&mut self, raw: u16) -> u16 {
        // Resolve Select on release so Select + circle never starts a replay.
        let held = raw & TAG != 0;
        let released = self.select && !held;
        self.select = held;
        if held && raw & 8 != 0 && !self.chord {
            self.chord = true;
            self.playing = None;
            self.recording = !self.recording;
            if self.recording {
                self.tape.clear();
            }
        }
        if self.chord {
            self.chord = held || raw & 8 != 0;
            return raw & !(TAG | 8);
        }
        let live = raw & !(TAG | START);
        if released && !self.tape.is_empty() {
            self.recording = false;
            self.playing = self.playing.is_none().then_some(0);
        }
        if self.recording {
            if !held {
                self.tape.push(live);
                self.recording = self.tape.len() < 30 * 60;
            }
        } else if live != 0 {
            self.playing = None;
        } else if let Some(n) = self.playing {
            self.playing = (n + 1 < self.tape.len()).then_some(n + 1);
            return self.tape[n];
        }
        live
    }
}

impl Fight {
    pub fn list_side(&self) -> usize {
        usize::from(self.training.mode == Defensive)
    }
    pub fn list_len(&self) -> usize {
        if self.list_side() == 1 { self.drill.rows.len() } else { self.book(0).commands.len() }
    }
    pub fn command_id(&self, row: usize) -> usize {
        if self.list_side() == 1 { self.drill.rows[row] } else { row }
    }
    pub(super) fn command_list(&mut self, input: &Input, row: usize) -> Event {
        let key = |k| input.keys.iter().any(|v| v.1 == k);
        if self.two_pads() {
            if key(Key::Back) || key(Key::Button(0)) || key(Key::Button(1)) || input.blurred {
                self.list = None;
                return Event::None;
            }
            for &(player, key) in &input.keys {
                let side = usize::from(player);
                if side >= 2 {
                    continue;
                }
                let delta = match key {
                    Key::Up => -1,
                    Key::Down => 1,
                    Key::Left => -3,
                    Key::Right => 3,
                    _ => continue,
                };
                let last = self.book(side).commands.len().saturating_sub(1);
                self.selected[side] = self.selected[side].saturating_add_signed(delta).min(last);
            }
            self.list = Some(self.selected[0]);
            return Event::None;
        }
        let side = self.list_side();
        if key(Key::Back) || key(Key::Button(0)) || key(Key::Button(1)) || input.blurred {
            self.list = None;
            self.selected[side] = row;
        } else if key(Key::Start) || key(Key::Button(2)) || key(Key::Button(3)) {
            if self.mode != Mode::Practice {
                return Event::None;
            }
            if side == 1 {
                self.drill.stop();
                let row = self.command_id(row);
                if let Some(i) = self.drill.choices.iter().position(|&r| r == row) {
                    self.drill.choices.remove(i);
                } else {
                    self.drill.choices.push(row);
                }
            } else if row < self.book(0).commands.len() {
                let d = (f32::from(self.book(0).commands[row].demo().distance) * 0.0005).clamp(0.45, 2.);
                let mut preview = self.fresh();
                preview.training = Training::default();
                preview.players[0].pos = -d * Vec2::X;
                preview.players[1].pos = d * Vec2::X;
                preview.playback = Some((row, 0, 0));
                preview.lesson = Some(row);
                preview.players[0].steps = moves::Footwork::at(self.book(0).commands[row].demo().start);
                preview.demo_attack = self.reversal_setup(row);
                match self.book(0).commands[row].demo().setup {
                    5 => preview.lay_down(1, false),
                    6 => preview.lay_down(1, true),
                    12 => preview.launch(self.book(0).commands[row].demo()),
                    _ => {}
                }
                match self.book(0).commands[row].demo().start {
                    crate::book::ON_BACK => preview.lay_down(0, false),
                    crate::book::FACE_DOWN => preview.lay_down(0, true),
                    _ => {}
                }
                self.selected[0] = row;
                let paused = std::mem::replace(self, preview);
                self.saved = Some(Box::new(paused));
            }
        } else {
            let delta = if key(Key::Up) {
                -1
            } else if key(Key::Down) {
                1
            } else if key(Key::Left) {
                -6
            } else if key(Key::Right) {
                6
            } else {
                0
            };
            self.list = Some(row.saturating_add_signed(delta).min(self.list_len() - 1));
        }
        Event::None
    }
    pub(super) fn practice_menu(&mut self, input: &Input) -> Event {
        let key = |k| input.keys.iter().any(|v| v.1 == k);
        let cancel = key(Key::Button(0)) || key(Key::Button(1)) || key(Key::Back);
        let ok = key(Key::Button(2)) || key(Key::Button(3));
        let adjust = key(Key::Left) || key(Key::Right);
        let t = &mut self.training;
        if let Some(yes) = t.confirm {
            if cancel || input.blurred {
                t.confirm = None;
            } else if adjust {
                t.confirm = Some(!yes);
            } else if ok || key(Key::Start) {
                t.confirm = None;
                if yes {
                    return if t.cursor == 8 { Event::Select } else { Event::Leave };
                }
            }
        } else if key(Key::Up) || key(Key::Down) {
            loop {
                t.cursor = crate::cycle(t.cursor, if key(Key::Up) { -1 } else { 1 }, 10);
                if t.enabled(t.cursor) {
                    break;
                }
            }
        } else if cancel {
            self.paused = false;
        } else if ok || adjust {
            let delta = if key(Key::Left) { -1 } else { 1 };
            match t.cursor {
                0 if key(Key::Button(2)) => {
                    let mut reset = self.fresh();
                    reset.drill = std::mem::take(&mut self.drill);
                    reset.drill.stop();
                    *self = reset;
                }
                1 if ok => self.paused = false,
                0 | 2 if ok => {
                    let side = self.list_side();
                    if self.list_len() > 0 {
                        self.list = Some(self.selected[side]);
                    }
                }
                0 => {
                    t.mode = [Freestyle, Cpu, Defensive][crate::cycle(t.mode as usize, delta, 3)];
                    self.drill.stop();
                    self.think[1] = 0;
                }
                3 => match t.mode {
                    Freestyle => t.dummy = crate::cycle(t.dummy, delta, Training::DUMMIES.len()),
                    Cpu => {
                        self.difficulty =
                            crate::cycle(self.difficulty as usize, delta, crate::DIFFICULTIES.len()) as u8;
                        self.think[1] = 0;
                    }
                    Defensive => t.interval = crate::cycle(t.interval, delta, Training::INTERVALS.len()),
                },
                4 => t.counter = !t.counter,
                5 => {
                    t.capture = !t.capture;
                    self.drill.stop();
                }
                6 => t.stats = crate::cycle(t.stats, delta, 3),
                7 => t.analysis = !t.analysis,
                8 | 9 if ok => t.confirm = Some(false),
                _ => {}
            }
        }
        if !self.paused {
            // The engine releases the keyboard only. The pad or touch button
            // that closed the menu is still down and must not attack.
            self.previous[0] = input.pads[0];
        }
        Event::None
    }

    pub(super) fn dummy_guard(&self, defender: usize, action: Action) -> Option<bool> {
        if self.mode != Mode::Practice || self.training.mode != Freestyle || defender != 1 {
            return None;
        }
        match (self.training.dummy, action) {
            (2, Action::Block(true)) => Some(false),
            (4, Action::Block(_) | Action::Idle | Action::Guard(..)) => Some(true),
            _ => None,
        }
    }
    pub(super) fn quick_roll(&self, side: usize, pad: u16) -> Option<bool> {
        if !matches!(self.players[side].action, Action::Stun(_, _, true)) {
            return None;
        }
        if self.mode == Mode::Practice && side == 1 && self.training.mode == Freestyle {
            return match self.training.dummy {
                6 => Some(!self.swapped),
                7 => Some(self.swapped),
                _ => None,
            };
        }
        (pad & 15 != 0).then_some((pad & 3 != 0) ^ (self.side(side) != 0))
    }

    // Disc command pads are relative to P1 and run-length encoded. Do not
    // consume a new sample on hit stop. Raw player recordings keep every tick.
    pub(super) fn sample(&self, side: usize, state: &mut Option<(usize, usize, u8)>) -> u16 {
        let Some((row, index, n)) = *state else { return 0 };
        let c = &self.book(side).commands[row];
        let recording = if side == 0 { Some(c.demo()) } else { c.defensive() };
        let Some(&(current, len)) = recording.and_then(|r| r.pads.get(index)) else {
            *state = None;
            return 0;
        };
        *state = Some(if n + 1 >= len { (row, index + 1, 0) } else { (row, index, n + 1) });
        if self.side(side) == 0 {
            current
        } else {
            (current & !(LEFT | RIGHT)) | ((current & LEFT) << 1) | ((current & RIGHT) >> 1)
        }
    }
    fn defensive_pad(&mut self, pad: u16) -> u16 {
        let held = pad & TAG != 0;
        if held && !self.drill.select && !self.drill.choices.is_empty() {
            self.drill.running = !self.drill.running;
            self.drill.command = None;
            self.drill.wait = 0;
        }
        self.drill.select = held;
        if !self.drill.running {
            return 0;
        }
        if self.freeze > 0 {
            return self.previous[1];
        }
        if self.drill.wait != 0 {
            self.drill.wait -= 1;
            return 0;
        }
        if self.drill.command.is_none() {
            let row = self.drill.choices[self.drill.next];
            let Some(r) = self.book(1).commands[row].defensive() else {
                self.drill.stop();
                return 0;
            };
            let start = r.start;
            let distance = (f32::from(r.distance) * 0.001).clamp(0.9, 4.);
            if self.pair.is_some() || !matches!(self.players[1].action, Action::Idle | Action::Step(_)) {
                return 0;
            }
            if self.players[0].pos.distance(self.players[1].pos) > distance + 0.025 {
                return if self.side(1) == 0 { RIGHT } else { LEFT };
            }
            self.drill.command = Some((row, 0, 0));
            if start != 0 {
                self.players[1].steps = moves::Footwork::at(start);
            }
        }
        let mut state = self.drill.command;
        let current = self.sample(1, &mut state);
        self.drill.command = state;
        if state.is_none() {
            self.drill.next = (self.drill.next + 1) % self.drill.choices.len();
            self.drill.wait = [45, 90, 15][self.training.interval];
        }
        current
    }
    fn saved_demo(&self) -> Option<&crate::book::Recording> {
        let row = self.lesson?;
        Some(self.book(0).commands.get(row)?.demo())
    }
    // Some lessons are for a fighter on the floor. Any blow of the
    // demonstrating fighter that throws a body down that way gives the pose.
    fn lay_down(&mut self, side: usize, prone: bool) {
        let by = self.players[0].style;
        let blows = self.data.fighters[by].strikes.iter();
        let falls = blows.flat_map(|(id, m)| [m.hit, m.counter].map(|r| (*id, r)));
        // Some falls play their whole clip and give no length of their own.
        let book = &self.data.fighters[by];
        let length = |r: &crate::book::Reaction| match r.frames {
            0 => book.reactions.get(&r.motion).map_or(0, |c| c.frames.len() as u16),
            n => n,
        };
        let falls = falls.filter(|(_, r)| r.knockdown && r.prone == prone).map(|(id, r)| (id, length(&r), r));
        let Some((_, end, fall)) = falls.filter(|(_, end, _)| *end > 0).min_by_key(|(id, ..)| *id) else { return };
        let p = &mut self.players[side];
        p.reaction = fall;
        p.by = by;
        p.action = Action::Ground(crate::fight::Landing::Hit(fall.motion));
        p.frame = end;
        p.locked = if side == 0 { Vec2::X } else { -Vec2::X };
    }
    // Others are for an opponent in the air: the longest flight that a blow
    // of the demonstrating fighter gives.
    // It is about half over when the first button takes effect.
    fn launch(&mut self, lesson: &crate::book::Recording) {
        let by = self.players[0].style;
        let book = &self.data.fighters[by];
        let height = |motion: u16| match motion {
            0x81cc => 49,
            0x8007 => 43,
            _ => book.reactions.get(&motion).and_then(|r| r.lift).unwrap_or(0),
        };
        let falls = book.strikes.values().flat_map(|m| [m.hit, m.counter]).filter(|r| r.knockdown);
        let Some(fall) = falls.max_by_key(|r| height(r.motion)).filter(|r| height(r.motion) > 0) else { return };
        let p = &mut self.players[1];
        p.reaction = fall;
        p.by = by;
        p.action = Action::Stun(fall.motion, fall.frames, true);
        p.locked = -Vec2::X;
        let before = lesson.pads.iter().take_while(|(pad, _)| pad & 15 == 0).map(|&(_, n)| u16::from(n)).sum::<u16>();
        let press = before + 13;
        p.frame = (height(fall.motion) / 2).saturating_sub(press);
        self.launched = press.saturating_sub(height(fall.motion) / 2);
    }
    // A reversal demonstration needs an incoming attack. The PS2 parry
    // preview uses a high kick. Allow a jab when a fighter has no suitable
    // kick. Live inputs never use this timing adjustment.
    fn reversal_setup(&self, row: usize) -> Option<(u32, u16)> {
        let b = self.book(0);
        let r = b.commands[row].demo();
        let attacks: &[u16] = match r.setup {
            7 => &[1, 2],
            8 if r.timing == 15 => &[8, 4, 1],
            8 => &[1, 4, 8],
            9 => &[8],
            _ => return None,
        };
        let dummy = self.book(1);
        let mut tick = 1u32;
        let (mut counters, mut before) = (false, 0);
        // A blow, or the clip it goes on as, that has more after a counter hit.
        let more = |id: u16| {
            let next = |id| b.strikes.get(&id);
            let counts = |m: &crate::book::Strike| m.landings.iter().any(|l| l.on & crate::book::COUNTER != 0);
            next(id).is_some_and(|m| counts(m) || m.automatic.and_then(|l| next(l.to)).is_some_and(counts))
        };
        for (k, &(pad, len)) in r.pads.iter().enumerate() {
            let (new, dir) = (pad & 15 & !before, moves::direction(pad, 0));
            let tables = std::iter::once(&b.openers).chain(b.states.values().map(|s| &s.attacks));
            counters |= new != 0 && tables.filter_map(|t| moves::find(t, pad & 15, dir, 1)).any(|l| more(l.to));
            if let Some(l) = moves::find(&b.openers, pad & 15, moves::direction(pad, 0), 1) {
                // The catch can sit in the clip behind a short one, or
                // behind a step of the stick.
                let mut catch = &b.strikes[&l.to];
                let mut wait = 0;
                if let Some(next) = catch.automatic.filter(|_| catch.parries.is_empty()) {
                    wait = u32::from(next.switch);
                    catch = &b.strikes[&next.to];
                }
                if catch.parries.is_empty() {
                    let mut at = u32::from(len);
                    for &(pad, len) in &r.pads[k + 1..] {
                        let dir = moves::direction(pad, 0);
                        let step = |l: &&crate::book::Landing| {
                            l.on == crate::book::HELD && l.input.buttons == 0 && l.input.directions & dir != 0
                        };
                        let to = catch.landings.iter().find(step).map(|l| l.input.to);
                        if let Some(next) = to.and_then(|to| b.strikes.get(&to)).filter(|m| !m.parries.is_empty()) {
                            wait += at;
                            catch = next;
                            break;
                        }
                        at += u32::from(len);
                    }
                }
                let windows = &catch.parries;
                for &input in attacks {
                    let Some(opener) = moves::find(&dummy.openers, input, 32, 1) else { continue };
                    let attack = &dummy.strikes[&opener.to];
                    let Some(p) = windows.iter().find(|p| p.stops(attack.level) && attack.limbs.contains(&p.limb))
                    else {
                        continue;
                    };
                    let startup = u32::from(attack.first);
                    let open = tick + wait;
                    let impact =
                        (u32::from(r.timing) + 1 + startup).clamp(open + u32::from(p.first), open + u32::from(p.last));
                    if let Some(start) = impact.checked_sub(startup)
                        && start > 0
                    {
                        return Some((start, input));
                    }
                }
            }
            tick += u32::from(len);
            before = pad;
        }
        // Nothing here catches a blow. The lesson has more after a counter hit, so the
        // dummy just swings when the recording says: with its slowest basic
        // blow, as the lesson has to land first.
        let start = |a: u16| moves::find(&dummy.openers, a, 32, 1).map(|l| (dummy.strikes[&l.to].first, a));
        let swing = [1, 2, 4, 8].into_iter().filter_map(start).max();
        swing.filter(|_| r.setup == 8 && counters).map(|(_, input)| (u32::from(r.timing) + 1, input))
    }
    pub(super) fn practice_pads(&mut self, pad: u16) -> [u16; 2] {
        if self.saved.is_some() || self.playback.is_some() {
            let mut state = self.playback;
            let current = if self.freeze > 0 { self.previous[0] } else { self.sample(0, &mut state) };
            self.playback = state;
            // Whoever is about to be in the air waits for it on the ground.
            if self.launched > 0 && self.saved.is_some() {
                self.launched -= 1;
                self.players[1].frame = 0;
                self.players[1].pos.x =
                    self.saved_demo().map_or(1., |r| f32::from(r.distance) * 0.0005).clamp(0.45, 2.);
            }
            // The other fighter crouches or guards when the lesson asks for it.
            let stance = match self.saved_demo().map(|r| r.setup) {
                Some(2) => DOWN,
                Some(3) => TARGET,
                _ => 0,
            };
            let other = self.demo_attack.filter(|(tick, _)| *tick == self.ticks).map_or(stance, |(_, button)| button);
            return [current, other];
        }
        let t = self.training;
        match t.mode {
            Cpu => [pad, self.ai(1)],
            Defensive => [pad & !TAG, self.defensive_pad(pad)],
            Freestyle => {
                let p1 = if t.capture { self.drill.capture(pad) } else { pad };
                let p2 = match t.dummy {
                    1 | 4 => TARGET,
                    2 => DOWN,
                    3 => TARGET | DOWN,
                    _ => 0,
                };
                [p1, p2]
            }
        }
    }

    pub fn analysis_tint(&self, side: usize) -> Option<[f32; 3]> {
        if self.mode != Mode::Practice || !self.training.analysis || self.impact.is_none_or(|h| h.age >= 4) {
            return None;
        }
        match self.players[side].action {
            Action::Guard(..) => Some([0.35, 1.3, 2.0]),
            Action::Stun(..) => Some([2.0, 0.28, 0.22]),
            Action::Attack(_) => Some([0.45, 1.6, 0.65]),
            _ => None,
        }
    }
}
