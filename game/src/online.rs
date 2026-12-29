//! Matches over the network. One player hosts and the others join by address.
//! Every computer runs the whole match and only the pads travel. The host puts
//! the pads of a tick together and returns them, so nobody runs ahead with a
//! guess. UDP loses packets: each one repeats what the other side has not
//! confirmed yet. A hash of the state shows if two matches drift apart.
use crate::{Pick, fight::melee::SEATS};
use kumite_sdk::net::{self, Event, Meet};
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

pub const PORT: u16 = 47650;
const PROTOCOL: u32 = 3;
// Ticks without a packet before the player counts as gone.
const PATIENCE: u32 = 480;
const REPEAT: usize = 40;
const HASH_EVERY: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Duel,
    Teams,
    All,
    // Devil Within together. Nobody plays the free seats.
    Within,
    // Tekken Force, in the same way.
    Force,
}
impl Kind {
    pub const ALL: [Self; 5] = [Self::Duel, Self::Teams, Self::All, Self::Within, Self::Force];
    pub fn seats(self) -> usize {
        if self == Self::Duel { 2 } else { SEATS }
    }
    pub fn name(self) -> &'static str {
        match self {
            Self::Duel => "1 VS 1",
            Self::Teams => "2 VS 2",
            Self::All => "FREE FOR ALL",
            Self::Within => "DEVIL WITHIN",
            Self::Force => "TEKKEN FORCE",
        }
    }
}

// What the match starts from. Equal on every computer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Setup {
    pub kind: Kind,
    pub picks: [Pick; SEATS],
    pub human: [bool; SEATS],
    pub arena: u8,
    pub seed: u32,
    // Ticks between a press and its effect.
    pub delay: u8,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
enum Message {
    // From a guest while it is not in a match. ECHO returns the host's clock.
    Hello { protocol: u32, build: u64, pick: Pick, echo: u32 },
    // Pads of the guest from tick FIRST on. It has the host's up to NEXT.
    Pads { game: u32, first: u32, pads: Vec<u16>, next: u32, hash: Option<(u32, u32)> },
    Lobby { seat: u8, setup: Setup, clock: u32 },
    Start { game: u32, setup: Setup },
    // The pads of everybody. The host has this guest's up to NEXT.
    Frames { game: u32, first: u32, frames: Vec<[u16; SEATS]>, next: u32 },
    Refused(Refusal),
    Bye,
}
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
enum Refusal {
    Full,
    Version,
    Busy,
}

#[derive(Clone, Copy, Debug)]
struct Guest {
    peer: u32,
    seat: usize,
    heard: u32,
    // Longest recent way there and back, in ticks.
    trip: u32,
    // First tick of the merged pads that it lacks.
    next: u32,
    playing: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    // A guest that no host has answered yet.
    Calling,
    Lobby,
    Playing,
}

pub struct Link {
    pub host: bool,
    pub seat: usize,
    pub setup: Setup,
    pub state: State,
    build: u64,
    // How many arenas this pak has.
    pub arenas: usize,
    pick: Pick,
    clock: u32,
    heard: u32,
    echo: u32,
    guests: Vec<Guest>,
    game: u32,
    // The next tick to simulate and the first of the kept merged pads.
    pub frame: u32,
    base: u32,
    merged: VecDeque<[u16; SEATS]>,
    // Pads by seat from the first tick that is not merged yet.
    pending: [VecDeque<u16>; SEATS],
    // A guest's own pads that the host has not confirmed.
    sent: VecDeque<u16>,
    first: u32,
    hashes: VecDeque<(u32, u32)>,
    report: Option<(u32, u32)>,
    // Ticks in a row without the other pads.
    pub waiting: u32,
}

fn offered(pick: &Pick, build: u64) -> bool {
    // The build ends with the number of fighters.
    pick.id < ((build & 0xff) as usize).max(crate::FIGHTERS) && pick.costume == 0
}
fn send(peer: u32, m: &Message) {
    if let Ok(bytes) = postcard::to_allocvec(m) {
        net::send(peer, false, &bytes);
    }
}

impl Link {
    pub fn host(setup: Setup, build: u64) -> Result<Self, String> {
        net::open(Meet::Host { port: PORT })?;
        Ok(Self::new(true, setup, build))
    }
    pub fn join(address: &str, pick: Pick, setup: Setup, build: u64) -> Result<Self, String> {
        net::open(Meet::Join { address })?;
        let mut link = Self::new(false, setup, build);
        link.pick = pick;
        Ok(link)
    }
    fn new(host: bool, mut setup: Setup, build: u64) -> Self {
        setup.human = [host, false, false, false];
        Self {
            host,
            seat: 0,
            setup,
            state: if host { State::Lobby } else { State::Calling },
            build,
            arenas: crate::ARENAS,
            pick: setup.picks[0],
            clock: 0,
            heard: 0,
            echo: 0,
            guests: vec![],
            game: 0,
            frame: 0,
            base: 0,
            merged: VecDeque::new(),
            pending: Default::default(),
            sent: VecDeque::new(),
            first: 0,
            hashes: VecDeque::new(),
            report: None,
            waiting: 0,
        }
    }
    pub fn ready(&self) -> bool {
        self.host && self.state == State::Lobby && !self.guests.is_empty()
    }
    pub fn choose(&mut self, pick: Pick) {
        self.pick = pick;
        self.setup.picks[self.seat] = pick;
    }
    // The host changed the mode. Guests without a seat in it must leave.
    pub fn set_kind(&mut self, kind: Kind) {
        if self.guests.iter().all(|g| g.seat < kind.seats()) {
            self.setup.kind = kind;
        }
    }

    pub fn start(&mut self, seed: u32) {
        if !self.ready() {
            return;
        }
        let trip = self.guests.iter().map(|g| g.trip).max().unwrap_or(0);
        self.setup.seed = seed;
        self.setup.delay = (trip + 2).clamp(3, 14) as u8;
        self.game = self.game.wrapping_add(1);
        self.enter();
        for g in &mut self.guests {
            g.next = 0;
            g.playing = false;
        }
    }
    fn enter(&mut self) {
        self.state = State::Playing;
        self.frame = 0;
        self.base = 0;
        self.first = 0;
        self.waiting = 0;
        self.merged.clear();
        self.sent.clear();
        self.hashes.clear();
        self.report = None;
        // Nobody can act in the first DELAY ticks.
        let lead = usize::from(self.setup.delay);
        for (i, p) in self.pending.iter_mut().enumerate() {
            p.clear();
            if self.setup.human[i] {
                p.extend(std::iter::repeat_n(0, lead));
            }
        }
        self.sent.extend(std::iter::repeat_n(0, lead));
    }
    // The match is over on every computer at the same tick.
    pub fn back_to_lobby(&mut self) {
        self.state = State::Lobby;
        self.heard = self.clock;
        for g in &mut self.guests {
            g.heard = self.clock;
        }
    }

    // Take what arrived and send what is due. An error ends the connection.
    pub fn poll(&mut self) -> Result<(), String> {
        self.clock += 1;
        for event in net::take() {
            match event {
                Event::Got { peer, data, .. } => {
                    // Anybody can send to an open port. Skip what does not read.
                    if let Ok(m) = postcard::from_bytes::<Message>(&data) {
                        if self.host { self.hear_guest(peer, m)? } else { self.hear_host(m)? }
                    }
                }
                Event::Failed(why) => return Err(why),
                Event::Joined(_) | Event::Left(_) => {}
            }
        }
        if self.host {
            let gone = |g: &Guest, clock: u32| clock.saturating_sub(g.heard) > PATIENCE;
            if self.state == State::Playing && self.guests.iter().any(|g| gone(g, self.clock)) {
                return Err("A PLAYER LOST THE CONNECTION".into());
            }
            for g in self.guests.iter().filter(|g| gone(g, self.clock)) {
                self.setup.human[g.seat] = false;
            }
            let clock = self.clock;
            self.guests.retain(|g| !gone(g, clock));
        } else if self.clock.saturating_sub(self.heard) > PATIENCE {
            return Err(
                if self.state == State::Calling { "NO ANSWER FROM THIS ADDRESS" } else { "THE HOST IS GONE" }.into()
            );
        }
        self.talk();
        Ok(())
    }

    fn talk(&self) {
        let slow = self.clock.is_multiple_of(10);
        if !self.host {
            if self.state != State::Playing {
                if slow {
                    send(
                        0,
                        &Message::Hello { protocol: PROTOCOL, build: self.build, pick: self.pick, echo: self.echo },
                    );
                }
                return;
            }
            let next = self.base + self.merged.len() as u32;
            let pads = self.sent.iter().take(REPEAT).copied().collect();
            send(0, &Message::Pads { game: self.game, first: self.first, pads, next, hash: self.report });
            return;
        }
        for g in &self.guests {
            if self.state != State::Playing {
                if slow {
                    send(g.peer, &Message::Lobby { seat: g.seat as u8, setup: self.setup, clock: self.clock });
                }
            } else if !g.playing {
                send(g.peer, &Message::Start { game: self.game, setup: self.setup });
            } else {
                let skip = (g.next - self.base) as usize;
                let frames = self.merged.iter().skip(skip).take(REPEAT).copied().collect();
                let next = self.base + (self.merged.len() + self.pending[g.seat].len()) as u32;
                send(g.peer, &Message::Frames { game: self.game, first: g.next, frames, next });
            }
        }
    }

    fn hear_guest(&mut self, peer: u32, m: Message) -> Result<(), String> {
        let known = self.guests.iter().position(|g| g.peer == peer);
        match m {
            Message::Hello { protocol, build, pick, echo } => {
                if (protocol, build) != (PROTOCOL, self.build) {
                    send(peer, &Message::Refused(Refusal::Version));
                    return Ok(());
                }
                // The pages offer first costumes only. Another number would
                // point past the lists of the game.
                if !offered(&pick, self.build) {
                    return Ok(());
                }
                let Some(k) = known else {
                    let seats = self.setup.kind.seats();
                    let free = (1..seats).find(|i| self.guests.iter().all(|g| g.seat != *i));
                    match free {
                        _ if self.state == State::Playing => send(peer, &Message::Refused(Refusal::Busy)),
                        None => send(peer, &Message::Refused(Refusal::Full)),
                        Some(seat) => {
                            self.guests.push(Guest { peer, seat, heard: self.clock, trip: 0, next: 0, playing: false });
                            self.setup.human[seat] = true;
                            self.setup.picks[seat] = pick;
                        }
                    }
                    return Ok(());
                };
                let g = &mut self.guests[k];
                g.heard = self.clock;
                // The match began before this guest learned its seat. It takes
                // the start of the match only after that.
                if self.state == State::Playing && !g.playing {
                    let seat = g.seat as u8;
                    send(peer, &Message::Lobby { seat, setup: self.setup, clock: self.clock });
                }
                if self.state == State::Lobby {
                    self.setup.picks[g.seat] = pick;
                    if echo > 0 && echo <= self.clock {
                        // Lobby messages leave every ten ticks. Take that wait off.
                        let trip = (self.clock - echo).saturating_sub(5).min(60);
                        g.trip = if g.trip == 0 { trip } else { (g.trip * 3 + trip) / 4 };
                    }
                }
            }
            Message::Pads { game, first, pads, next, hash } if game == self.game => {
                let Some(k) = known else { return Ok(()) };
                self.guests[k].heard = self.clock;
                if self.state != State::Playing {
                    return Ok(());
                }
                let end = self.base + self.merged.len() as u32;
                let g = &mut self.guests[k];
                g.playing = true;
                if (g.next..=end).contains(&next) {
                    g.next = next;
                }
                let queue = &mut self.pending[g.seat];
                let have = end + queue.len() as u32;
                if first <= have {
                    let room = (REPEAT * 2).saturating_sub(queue.len());
                    queue.extend(pads.into_iter().skip((have - first) as usize).take(room));
                }
                if let Some(theirs) = hash {
                    self.agree(theirs)?;
                }
                self.merge();
            }
            Message::Bye => {
                let Some(k) = known else { return Ok(()) };
                let g = self.guests.remove(k);
                self.setup.human[g.seat] = false;
                if self.state == State::Playing {
                    return Err("A PLAYER LEFT THE MATCH".into());
                }
            }
            _ => {}
        }
        Ok(())
    }

    fn hear_host(&mut self, m: Message) -> Result<(), String> {
        let fits = |setup: &Setup| {
            usize::from(setup.arena) < self.arenas && setup.picks.iter().all(|p| offered(p, self.build))
        };
        match m {
            Message::Lobby { seat, setup, clock } if self.state != State::Playing && usize::from(seat) < SEATS => {
                if !fits(&setup) {
                    return Ok(());
                }
                self.heard = self.clock;
                self.echo = clock;
                self.seat = usize::from(seat);
                self.setup = setup;
                self.setup.picks[self.seat] = self.pick;
                self.state = State::Lobby;
            }
            Message::Start { game, setup } if self.state == State::Lobby && game != self.game && fits(&setup) => {
                self.heard = self.clock;
                self.game = game;
                self.setup = setup;
                self.enter();
            }
            Message::Frames { game, first, frames, next } if game == self.game && self.state == State::Playing => {
                self.heard = self.clock;
                let have = self.base + self.merged.len() as u32;
                if first <= have {
                    self.merged.extend(frames.into_iter().skip((have - first) as usize));
                }
                while self.first < next && !self.sent.is_empty() {
                    self.sent.pop_front();
                    self.first += 1;
                }
            }
            Message::Refused(why) if self.state == State::Calling => {
                return Err(match why {
                    Refusal::Full => "THE GAME IS FULL",
                    Refusal::Version => "THE HOST HAS ANOTHER VERSION",
                    Refusal::Busy => "A MATCH IS RUNNING",
                }
                .into());
            }
            Message::Bye => return Err("THE HOST LEFT".into()),
            _ => {}
        }
        Ok(())
    }

    // Join the pads of the ticks for which every player's are here.
    fn merge(&mut self) {
        while (0..SEATS).all(|i| !self.setup.human[i] || !self.pending[i].is_empty()) {
            let pads = std::array::from_fn(|i| self.pending[i].pop_front().unwrap_or(0));
            self.merged.push_back(pads);
        }
        // Drop what this computer played and every guest confirmed.
        let kept = self.guests.iter().map(|g| g.next).min().unwrap_or(self.frame).min(self.frame);
        while self.base < kept {
            self.merged.pop_front();
            self.base += 1;
        }
    }

    fn agree(&mut self, (frame, hash): (u32, u32)) -> Result<(), String> {
        match self.hashes.iter().find(|h| h.0 == frame) {
            Some(h) if h.1 != hash => Err("THE TWO GAMES DISAGREE".into()),
            _ => Ok(()),
        }
    }

    // One tick of this player's pad, once per tick of the engine.
    pub fn press(&mut self, pad: u16) {
        // Do not run ahead of the match while it waits.
        let lead = u32::from(self.setup.delay);
        if self.host {
            let end = self.base + (self.merged.len() + self.pending[0].len()) as u32;
            if end <= self.frame + lead {
                self.pending[0].push_back(pad);
            }
            self.merge();
        } else if self.first + self.sent.len() as u32 <= self.frame + lead {
            self.sent.push_back(pad);
        }
    }
    // The pads of the next tick, if everybody's are here. HASH is the state
    // before that tick.
    pub fn next(&mut self, hash: impl FnOnce() -> u32) -> Option<[u16; SEATS]> {
        let Some(&pads) = self.merged.get((self.frame - self.base) as usize) else {
            self.waiting += 1;
            return None;
        };
        self.waiting = 0;
        if self.frame.is_multiple_of(HASH_EVERY) {
            let now = (self.frame, hash());
            if self.host {
                self.hashes.push_back(now);
                if self.hashes.len() > 64 {
                    self.hashes.pop_front();
                }
            } else {
                self.report = Some(now);
            }
        }
        self.frame += 1;
        if !self.host {
            while self.base < self.frame {
                self.merged.pop_front();
                self.base += 1;
            }
        }
        Some(pads)
    }
    // Whether this guest should play an extra tick. The delay leaves room for
    // late packets on both ways. Half of it stays here as a buffer, and a
    // guest that holds more makes the host wait. The host needs no such rule.
    pub fn behind(&self) -> bool {
        let buffer = self.merged.len() as u32 + self.base - self.frame;
        !self.host && self.clock.is_multiple_of(8) && buffer > u32::from(self.setup.delay) / 2 + 1
    }
}
impl Drop for Link {
    fn drop(&mut self) {
        // One of three gets through on a poor network.
        for _ in 0..3 {
            if self.host {
                for g in &self.guests {
                    send(g.peer, &Message::Bye);
                }
            } else {
                send(0, &Message::Bye);
            }
        }
        net::close();
    }
}

// An IPv4 address that a pad can enter digit by digit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address {
    pub digits: [u8; 12],
    pub caret: usize,
}
impl Default for Address {
    fn default() -> Self {
        Self { digits: [1, 9, 2, 1, 6, 8, 0, 0, 1, 0, 0, 2], caret: 11 }
    }
}
impl Address {
    pub fn read(bytes: &[u8]) -> Option<Self> {
        let digits: [u8; 12] = bytes.try_into().ok()?;
        let a = Self { digits, caret: 11 };
        (digits.iter().all(|d| *d < 10) && a.octets().iter().all(|o| *o < 256)).then_some(a)
    }
    pub fn octets(&self) -> [u16; 4] {
        std::array::from_fn(|i| self.digits[i * 3..i * 3 + 3].iter().fold(0, |n, d| n * 10 + u16::from(*d)))
    }
    pub fn text(&self) -> String {
        let [a, b, c, d] = self.octets();
        format!("{a}.{b}.{c}.{d}:{PORT}")
    }
    // Skip the digits that would take a number past 255.
    pub fn turn(&mut self, delta: isize) {
        loop {
            let d = &mut self.digits[self.caret];
            *d = crate::cycle(usize::from(*d), delta, 10) as u8;
            if self.octets()[self.caret / 3] < 256 {
                return;
            }
        }
    }
    pub fn shift(&mut self, delta: isize) {
        self.caret = crate::cycle(self.caret, delta, 12);
    }
}
