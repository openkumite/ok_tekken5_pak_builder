//! The four-player pages in the order of the disc's own: a list of modes,
//! the fighters, the stage and the VS screen. The first player chooses for
//! every seat without a pad of its own, as in VS Battle.
use crate::{
    Catalog, Page, Session, VS_TICKS, audio, cycle,
    fight::melee::{Rule, SEATS},
};
use kumite_sdk::{Input, Key};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Mode,
    Fighters,
    Stage,
    Versus,
    // Who plays in Devil Within.
    Crew,
}
impl Step {
    fn seconds(self) -> u32 {
        match self {
            Step::Fighters => 30,
            Step::Stage => 10,
            _ => 0,
        }
    }
}

#[derive(Default)]
pub struct Lineup {
    pub step: Step,
    pub ready: [bool; SEATS],
    // These seats choose with a pad of their own.
    pub here: [bool; SEATS],
    // Tekken Force leaves the last seats out.
    pub absent: usize,
}
impl Lineup {
    pub fn seats(&self) -> usize {
        SEATS - self.absent.min(SEATS - 1)
    }
    /// The seat that the first player chooses for.
    pub fn turn(&self) -> Option<usize> {
        (0..self.seats()).find(|&i| !self.ready[i] && !self.here[i])
    }
    pub fn choosing(&self, seat: usize) -> bool {
        seat < self.seats() && !self.ready[seat] && (self.here[seat] || self.turn() == Some(seat))
    }
    /// What the counter shows.
    pub fn left(&self, time: u32) -> u32 {
        self.step.seconds().saturating_sub(time / 60)
    }
}

pub const MODES: [&str; 3] = ["2 VS 2", "FREE FOR ALL", "DEVIL WITHIN"];

impl Session {
    pub(super) fn lineup(&mut self, step: Step) {
        self.party.lineup.step = step;
        self.time = 0;
        self.party.lineup.absent = if self.party.force { SEATS - self.party.players } else { 0 };
        if step == Step::Fighters {
            self.party.lineup.ready = [false; SEATS];
        }
        if step == Step::Mode {
            self.party.lineup.here = [false; SEATS];
        }
    }

    /// The stage on the card, while there is one.
    pub(super) fn stage_card(&self) -> Option<usize> {
        match self.page {
            Page::Stage => Some(self.arena),
            Page::Party if self.party.lineup.step == Step::Stage => Some(self.party.arena),
            _ => None,
        }
    }

    pub(super) fn lineup_tick(&mut self, data: &Catalog, input: &Input) {
        let step = self.party.lineup.step;
        match step {
            Step::Fighters if self.time == 69 => audio::choose(),
            Step::Versus if self.time == 12 => audio::battle(),
            Step::Versus if self.time >= VS_TICKS => return self.fight_party(),
            _ => {}
        }
        if step.seconds() > 0 && self.time >= step.seconds() * 60 {
            // Whoever has not chosen takes the fighter under the cursor.
            self.time = 0;
            for seat in 1..SEATS {
                if self.party.lineup.here[seat] && !self.party.lineup.ready[seat] {
                    self.take(data, seat, Key::Start);
                }
            }
            // The last of them may have opened the next page.
            if self.party.lineup.step == step {
                self.lineup_key(data, 0, Key::Start);
            }
            return;
        }
        for &(seat, key) in &input.keys {
            if self.page != Page::Party || self.party.lineup.step != step {
                break;
            }
            self.lineup_key(data, usize::from(seat), key);
        }
    }

    fn lineup_key(&mut self, data: &Catalog, seat: usize, key: Key) {
        let delta = if matches!(key, Key::Left | Key::Up | Key::Button(0)) { -1 } else { 1 };
        let step = self.party.lineup.step;
        if seat >= self.party.lineup.seats() || seat > 0 && step != Step::Fighters {
            return;
        }
        match (step, key) {
            (Step::Mode, Key::Up | Key::Down) => {
                let count = MODES.len() - usize::from(data.within.is_none());
                self.party.row = cycle(self.party.row, delta, count);
                audio::step();
            }
            (Step::Mode, Key::Left | Key::Right) if self.party.row < 2 => {
                let cpu = &mut self.party.cpu;
                let players = cpu.iter().filter(|c| !**c).count();
                let players = cycle(players - 1, delta, SEATS) + 1;
                *cpu = std::array::from_fn(|i| i >= players);
                audio::step();
            }
            (Step::Mode, Key::Left | Key::Right) => {}
            (Step::Mode, Key::Back) => {
                audio::cancel();
                self.go(Page::Menu);
            }
            (Step::Mode, _) => {
                audio::enter();
                self.party.raid = self.party.row == 2;
                self.party.rule = if self.party.row == 1 { Rule::All } else { Rule::Teams };
                let next = if self.party.raid { Step::Crew } else { Step::Fighters };
                self.party.row = 0;
                self.lineup(next);
            }
            (Step::Fighters, _) if seat > 0 => self.guest(data, seat, key),
            (Step::Fighters, Key::Back) => {
                audio::cancel();
                let l = &mut self.party.lineup;
                match (0..SEATS).rev().find(|&i| l.ready[i] && !l.here[i]) {
                    Some(last) => l.ready[last] = false,
                    None if self.party.force => self.go(Page::Menu),
                    None => self.modes(),
                }
                self.time = 0;
            }
            (Step::Fighters, _) => {
                if let Some(turn) = self.party.lineup.turn() {
                    self.take(data, turn, key);
                }
            }
            (Step::Stage, Key::Up | Key::Down | Key::Left | Key::Right) => {
                self.party.arena = data.next_stage(self.party.arena, delta);
                audio::step();
            }
            (Step::Stage, Key::Back) => {
                audio::cancel();
                let l = &mut self.party.lineup;
                l.step = Step::Fighters;
                self.time = 0;
                if let Some(last) = (0..SEATS).rev().find(|&i| !l.here[i]) {
                    l.ready[last] = false;
                }
            }
            (Step::Stage, _) => {
                audio::accept();
                self.set_party(data);
                self.lineup(Step::Versus);
            }
            (Step::Versus, Key::Back) => {
                audio::cancel();
                self.party.melee = None;
                self.modes();
            }
            (Step::Versus, Key::Start | Key::Button(_)) => self.fight_party(),
            _ => {}
        }
    }

    fn modes(&mut self) {
        self.party.row = usize::from(self.party.rule == Rule::All);
        self.lineup(Step::Mode);
    }

    // A pad joins its seat with any key. Back leaves it to the computer.
    fn guest(&mut self, data: &Catalog, seat: usize, key: Key) {
        let l = &mut self.party.lineup;
        if !l.here[seat] {
            if key != Key::Back {
                (l.here[seat], l.ready[seat]) = (true, false);
                self.party.cpu[seat] &= self.party.force;
                audio::accept();
            }
            return;
        }
        if key != Key::Back {
            if !l.ready[seat] {
                self.take(data, seat, key);
            }
            return;
        }
        audio::cancel();
        if !std::mem::replace(&mut l.ready[seat], false) {
            l.here[seat] = false;
            self.party.cpu[seat] |= !self.party.force;
        }
    }

    // The keys of the disc's fighter page.
    fn take(&mut self, data: &Catalog, seat: usize, key: Key) {
        let delta = if matches!(key, Key::Left | Key::Up | Key::Button(0)) { -1 } else { 1 };
        let p = &mut self.party.picks[seat];
        let count = data.roster[p.id].count;
        match key {
            Key::Up | Key::Down | Key::Left | Key::Right => {
                p.id = data.next_fighter(p.id, key, delta);
                p.costume = 0;
                audio::step();
            }
            Key::Button(0 | 1) => {
                p.costume = cycle(p.costume, delta, count);
                if count > 1 {
                    audio::step();
                }
            }
            Key::Back => {}
            Key::Start | Key::Button(_) => {
                if key == Key::Button(2) && count > 1 {
                    p.costume = 1;
                }
                audio::accept();
                audio::name(p.id);
                self.party.lineup.ready[seat] = true;
                self.time = 0;
                let l = &self.party.lineup;
                if !l.ready[..l.seats()].iter().all(|r| *r) {
                } else if self.party.force {
                    self.begin_force(data);
                } else {
                    self.lineup(Step::Stage);
                }
            }
        }
    }
}
