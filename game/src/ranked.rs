//! Battle pause controls, Arcade round timing and instant replay.
use super::*;
use std::collections::VecDeque;

pub const INTRO: u16 = 150;
pub const READY_TICKS: u16 = 174;
pub const KO_TICKS: u16 = 120;
// Four knockouts in the 59.94 Hz PCSX2 recordings all cut away 523
// frames after replay began. Approximate the slowdown around contact.
pub const REPLAY_TICKS: u16 = 523;
const HISTORY: usize = 180;
// The renderer needs the lead-in until the knockout hold finishes.
pub const REPLAY_LOOKBACK: usize = HISTORY + KO_TICKS as usize + 1;
const IMPACT_TICK: u16 = 210;
const FOLLOW_THROUGH: u16 = (REPLAY_TICKS - 1 - IMPACT_TICK) / 4;
pub const BUTTONS: [u16; 8] = [1, 2, 4, 8, SHOULDERS[0], SHOULDERS[1], SHOULDERS[2], SHOULDERS[3]];
pub const BINDINGS: [u16; 16] = [0, 1, 2, 4, 8, 3, 12, 5, 10, 6, 9, 7, 11, 13, 14, 15];

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Settings {
    pub level: u8,
    pub mapping: [u16; 8],
    pub vibration: bool,
}
impl Settings {
    pub fn new(level: u8) -> Self {
        Self { level, mapping: [1, 2, 4, 8, 0, 0, 0, 0], vibration: false }
    }
    pub fn pad(self, pad: u16) -> u16 {
        let mut out = pad & (UP | DOWN | LEFT | RIGHT | TARGET | TAG);
        for (bit, value) in BUTTONS.into_iter().zip(self.mapping) {
            if pad & bit != 0 {
                out |= value;
            }
        }
        out
    }
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Menu {
    pub row: usize,
    pub confirm: Option<bool>,
    pub controller: Option<[usize; 2]>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Item {
    Resume,
    Commands,
    Difficulty,
    Controller,
    Exit,
}

#[derive(Clone, Copy)]
pub struct Frame {
    pub ticks: u32,
    pub players: [Player; 2],
    pub totals: [u32; 2],
    pub pair: Option<Pair>,
    pub impact: Option<Impact>,
    pub swapped: bool,
    settle: Option<(Vec2, u32)>,
    tracking: Option<Tracking>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cut {
    Finish,
    Replay(u16),
    Victory(u16),
}

pub struct Ranked {
    pub story: bool,
    // Winner-indexed. A scripted result replaces the stock victory pose.
    pub scripted: [bool; 2],
    pub settings: Settings,
    pub cut: Cut,
    pub choice: usize,
    command: Option<(usize, usize, u8)>,
    frames: VecDeque<Frame>,
    impact_index: usize,
}

impl Ranked {
    pub fn new(settings: Settings) -> Self {
        Self {
            story: false,
            scripted: [false; 2],
            settings,
            cut: Cut::Finish,
            choice: 1,
            command: None,
            frames: VecDeque::with_capacity(HISTORY + 1 + FOLLOW_THROUGH as usize),
            impact_index: 0,
        }
    }
    pub fn replay(&self) -> Option<Frame> {
        let Cut::Replay(n) = self.cut else { return None };
        // Play a single continuous exchange. The lead-in is real time,
        // then half speed before the blow, quarter speed on the landing.
        let index = if n < IMPACT_TICK {
            let before = if n < 150 { HISTORY - usize::from(n) } else { usize::from((IMPACT_TICK - n).div_ceil(2)) };
            self.impact_index.saturating_sub(before)
        } else {
            self.impact_index + usize::from((n - IMPACT_TICK) / 4)
        };
        self.frames.get(index).copied()
    }
    pub fn remember(&mut self, frame: Frame) {
        if self.frames.len() == HISTORY {
            self.frames.pop_front();
        }
        self.frames.push_back(frame);
    }

    fn first_tick(&self) -> u16 {
        // An unusually early KO has less than three seconds of history.
        let lead = self.impact_index as u16;
        if lead < 30 { IMPACT_TICK - 2 * lead } else { HISTORY as u16 - lead }
    }
}

impl Fight {
    pub(super) fn record_ko(&mut self) {
        let frame = self.frame();
        if let Some(r) = &mut self.ranked {
            r.impact_index = r.frames.len();
            r.frames.push_back(frame);
        }
    }

    // No input, new contacts, damage, or clock changes after a decision.
    // Continue the same movement as the live attack, including its hit stop.
    pub(super) fn follow_through(&mut self) {
        if self.freeze > 0 {
            self.freeze -= 1;
            return;
        }
        if let Some(pair) = self.pair {
            let path = &self.book(pair.attacker).throws[pair.hand].path;
            if let Some(&step) = path.get(usize::from(pair.frame)) {
                self.throw_motion(pair, step);
                return;
            }
            self.release_pair(pair);
            let axis = self.axis();
            for (i, p) in self.players.iter_mut().enumerate() {
                p.locked = if i == 0 { axis } else { -axis };
                p.action = if p.hp == 0 { Action::Down } else { Action::Idle };
                p.frame = 0;
            }
            self.land_throw(pair);
        }
        for i in 0..2 {
            let opponent = &self.data.fighters[self.players[1 - i].fighter];
            let p = &mut self.players[i];
            p.frame = p.frame.saturating_add(1);
            match p.action {
                Action::Stun(slot, duration, fall) => {
                    if p.frame <= duration {
                        p.recoil(opponent, slot);
                    }
                    // A standing flinch normally ends in recovery. A KO
                    // instead carries that initial impulse into a fall.
                    if !fall && p.frame >= duration.min(8) {
                        p.set(Action::Down);
                    }
                }
                Action::Attack(id) => {
                    let m = &self.data.fighters[p.fighter].strikes[&id];
                    p.strike_travel(m);
                    if p.frame >= m.end {
                        p.set(Action::Idle);
                    }
                }
                Action::Ground(landing) => {
                    if !matches!(landing, Landing::Throw(hand) if p.follow_landing(&opponent.throws[hand])) {
                        p.frame -= 1;
                    }
                }
                _ if p.hp == 0 => p.set(Action::Down),
                _ => p.set(Action::Idle),
            }
        }
        self.space();
        self.track_camera();
    }

    pub fn intro_span(&self, side: usize) -> u16 {
        let fallback = if self.ranked.is_some() { INTRO } else { 120 };
        self.poses[side].intro.as_ref().map_or(fallback, |clip| clip.frames.clamp(1, 1200))
    }

    pub fn scene_cue(&self) -> Option<(usize, &crate::arcade::Clip, u16)> {
        if let Some((i, n)) = self.entrance() {
            return Some((i, self.poses[i].intro.as_ref()?, n));
        }
        if !self.finished() || !matches!(self.phase, Phase::Result(_)) {
            return None;
        }
        let i = self.winner()?;
        let n = match self.ranked.as_ref().map(|r| r.cut) {
            Some(Cut::Victory(n)) => n,
            // Local modes start the pose after the last hit has settled.
            None if self.players[i].action == Action::Win => self.players[i].frame,
            _ => return None,
        };
        Some((i, self.poses[i].victory.as_ref()?, n))
    }
    pub fn set_opponent(&mut self, rank: u8) {
        self.seed ^= (self.players[1].fighter as u32) << 20 | u32::from(rank) << 11;
    }

    pub fn enable_arcade(&mut self, settings: Settings) {
        self.difficulty = settings.level;
        self.phase = Phase::Ready(READY_TICKS);
        self.ranked = Some(Box::new(Ranked::new(settings)));
    }
    // Use the opponent's recorded directional inputs, including multi-hit
    // strings. A hit or throw breaks the sequence. Never advance it in hit stop.
    pub(super) fn arcade_cpu(&mut self) -> u16 {
        if self.freeze > 0 {
            return self.previous[1];
        }
        let [hero, cpu] = self.players;
        let mut command = self.ranked.as_ref().and_then(|s| s.command);
        if matches!(cpu.action, Action::Ground(_)) {
            // Recover instead of finishing a queued string on the floor.
            command = None;
            self.cpu[1] = if self.side(1) == 0 { LEFT } else { RIGHT };
            self.think[1] = 5;
        } else if self.pair.is_some()
            || matches!(cpu.action, Action::Stun(..) | Action::Down | Action::Grab(_) | Action::Guard(..))
        {
            command = None;
        } else if command.is_none() && self.think[1] == 0 && matches!(cpu.action, Action::Idle | Action::Step(_)) {
            let list = &self.book(1).commands;
            let gap = hero.pos.distance(cpu.pos);
            let threshold = 18 + u32::from(self.difficulty) * 10;
            if matches!(hero.action, Action::Ground(_)) && gap <= 1.42 && (self.seed >> 12) % 100 < threshold {
                self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
                self.cpu[1] = DOWN | if self.seed & 1 == 0 { 4 } else { 8 };
                self.think[1] = 6;
            } else if !list.is_empty() && (self.seed >> 12) % 100 < threshold {
                let first = self.seed as usize % list.len();
                let row = (0..list.len().min(12)).map(|i| (i + first) % list.len()).find(|&row| {
                    let c = &list[row];
                    c.prerequisites.is_empty()
                        && c.defensive().is_some_and(|r| {
                            r.setup == 0
                                && !r.pads.is_empty()
                                && gap <= (f32::from(r.distance) * 0.001).clamp(0.9, 2.5) + 0.05
                        })
                });
                if let Some(row) = row {
                    self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
                    command = Some((row, 0, 0));
                    self.cpu[1] = 0;
                    self.think[1] = 10 - 2 * self.difficulty;
                }
            }
        }
        let pad = if command.is_some() { self.sample(1, &mut command) } else { self.ai(1) };
        if let Some(r) = &mut self.ranked {
            r.command = command;
        }
        pad
    }
    pub fn replay(&self) -> Option<Frame> {
        self.ranked.as_ref()?.replay()
    }
    pub fn replay_pose(&self) -> Option<Fight> {
        let sample = self.replay()?;
        let mut f = self.fresh();
        f.phase = Phase::Play;
        f.ticks = sample.ticks;
        f.players = sample.players;
        f.swapped = sample.swapped;
        f.settle = sample.settle;
        f.tracking = sample.tracking;
        f.pair = sample.pair;
        f.impact = sample.impact;
        Some(f)
    }
    pub fn frame(&self) -> Frame {
        Frame {
            ticks: self.ticks,
            players: self.players,
            totals: self.totals,
            pair: self.pair,
            impact: self.impact,
            swapped: self.swapped,
            settle: self.settle,
            tracking: self.tracking,
        }
    }
    pub fn two_pads(&self) -> bool {
        self.mode == Mode::Versus && self.ranked.is_none()
    }

    pub fn pause_items(&self) -> &'static [Item] {
        use Item::*;
        if self.ranked.is_some() {
            &[Resume, Commands, Difficulty, Controller, Exit]
        } else {
            &[Resume, Commands, Controller, Exit]
        }
    }

    fn controller_menu(&mut self, input: &Input, mut rows: [usize; 2]) {
        let count = if self.two_pads() { 2 } else { 1 };
        for (side, row) in rows.iter_mut().enumerate().take(count) {
            let pad = input.pads[side];
            if *row == 0 && pad & TAG != 0 {
                self.menu.controller = None;
                return;
            }
            let mut keys = input.keys.iter().filter(|&&(player, _)| usize::from(player) == side).map(|&(_, k)| k);
            let Some(key) = keys.next() else { continue };
            let settings =
                if let Some(state) = &mut self.ranked { &mut state.settings } else { &mut self.controls[side] };
            let delta = if matches!(key, Key::Up | Key::Left) { -1 } else { 1 };
            let accept = matches!(key, Key::Button(2 | 3));
            if *row == 0
                && let Some(which) = BUTTONS.iter().position(|bit| pad & bit != 0)
            {
                if let Some(direction) = std::iter::once(key).chain(keys).find(|k| matches!(k, Key::Left | Key::Right))
                {
                    let delta = if direction == Key::Left { -1 } else { 1 };
                    let binding = &mut settings.mapping[which];
                    let i = BINDINGS.iter().position(|b| b == binding).unwrap_or(0);
                    *binding = BINDINGS[crate::cycle(i, delta, BINDINGS.len())];
                }
                continue;
            }
            match key {
                Key::Up | Key::Down => *row = crate::cycle(*row, delta, 4),
                Key::Left | Key::Right if *row == 1 => settings.vibration ^= true,
                _ if accept && *row == 2 => *settings = Settings::new(settings.level),
                _ if matches!(key, Key::Back | Key::Start | Key::Button(0 | 1)) || (accept && *row == 3) => {
                    self.menu.controller = None;
                    return;
                }
                _ => {}
            }
        }
        self.menu.controller = Some(rows);
    }

    pub(super) fn battle_menu(&mut self, input: &Input) -> Event {
        if input.blurred {
            return Event::None;
        }
        if let Some(rows) = self.menu.controller {
            self.controller_menu(input, rows);
            return Event::None;
        }
        let Some(&(_, key)) = input.keys.first() else { return Event::None };
        let cancel = matches!(key, Key::Back | Key::Button(0 | 1));
        let accept = matches!(key, Key::Button(2 | 3));
        let delta = if matches!(key, Key::Up | Key::Left) { -1 } else { 1 };
        let items = self.pause_items();
        let m = &mut self.menu;
        let item = items[m.row];
        if let Some(yes) = m.confirm {
            match key {
                Key::Left | Key::Right => m.confirm = Some(!yes),
                _ if accept && yes => return Event::Leave,
                _ if cancel || accept || key == Key::Start => m.confirm = None,
                _ => {}
            }
        } else if cancel || key == Key::Start || (accept && item == Item::Resume) {
            self.paused = false;
            self.previous = std::array::from_fn(|i| self.controls[i].pad(input.pads[i]));
            if let Some(state) = &self.ranked {
                self.previous[0] = state.settings.pad(input.pads[0]);
            }
        } else {
            match key {
                Key::Up | Key::Down => m.row = crate::cycle(m.row, delta, items.len()),
                Key::Left | Key::Right if item == Item::Difficulty => {
                    if let Some(state) = &mut self.ranked {
                        state.settings.level =
                            crate::cycle(state.settings.level as usize, delta, crate::DIFFICULTIES.len()) as u8
                    }
                }
                _ if accept
                    && item == Item::Commands
                    && !self.data.fighters[self.players[0].fighter].commands.is_empty() =>
                {
                    self.list = Some(self.selected[0])
                }
                _ if accept && item == Item::Controller => m.controller = Some([0; 2]),
                _ if accept && item == Item::Exit => m.confirm = Some(false),
                _ => {}
            }
        }
        Event::None
    }

    pub(super) fn arcade_result(&mut self, n: u16, input: &Input) -> Event {
        let skip = input.keys.iter().any(|(_, key)| *key == Key::Start);
        let won = self.wins[0] >= self.goal;
        let finished = self.finished();
        if n + 1 < KO_TICKS {
            self.phase = Phase::Result(n + 1);
            if self.time != 0 {
                self.follow_through();
                if n < FOLLOW_THROUGH {
                    let frame = self.frame();
                    if let Some(r) = &mut self.ranked {
                        r.frames.push_back(frame);
                    }
                }
            } else {
                for p in &mut self.players {
                    p.frame = p.frame.saturating_add(1);
                }
            }
            return Event::None;
        }
        let Some(state) = self.ranked.as_mut() else { return Event::None };
        let victory = match state.cut {
            Cut::Finish => {
                self.pair = None;
                if self.time != 0 && !skip {
                    state.cut = Cut::Replay(state.first_tick());
                    return Event::None;
                }
                0
            }
            Cut::Replay(t) if !skip && t + 1 < REPLAY_TICKS => {
                state.cut = Cut::Replay(t + 1);
                return Event::None;
            }
            Cut::Replay(_) => 0,
            Cut::Victory(t) => {
                if won && !state.story {
                    for &(_, key) in &input.keys {
                        state.choice = match key {
                            Key::Up => 0,
                            Key::Right => 1,
                            Key::Down => 2,
                            Key::Left => crate::arcade::EXIT,
                            _ => state.choice,
                        };
                    }
                }
                let duration = if finished {
                    self.poses[usize::from(!won)].victory.as_ref().map_or(240, |v| v.frames.clamp(150, 900))
                } else {
                    150
                };
                if (skip && t >= 10) || t + 1 >= duration {
                    if finished {
                        return Event::Continue;
                    }
                    let settings = state.settings;
                    let story = state.story;
                    let scripted = state.scripted;
                    let current = self.difficulty;
                    self.next_round();
                    self.enable_arcade(settings);
                    if let Some(r) = &mut self.ranked {
                        r.story = story;
                        r.scripted = scripted;
                    }
                    // The pause setting takes effect on the next stage.
                    self.difficulty = current;
                    return Event::None;
                }
                t + 1
            }
        };
        if finished && state.scripted[usize::from(!won)] {
            return Event::Continue;
        }
        state.cut = Cut::Victory(victory);
        if victory == 0 {
            if let Some(i) = self.winner() {
                self.players[i].set(Action::Win);
            }
        } else {
            for p in &mut self.players {
                p.frame = p.frame.saturating_add(1);
            }
        }
        Event::None
    }
}
