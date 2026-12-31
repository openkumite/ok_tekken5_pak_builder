//! Four fighters in one arena, two against two or everyone for themselves.
//! Each one faces an opponent of its own. Movement, contacts and throws of
//! such a couple run through the rules of the ordinary fight. Tekken 5 has no
//! mode for more than two at once, so everything about the group is our own.
use super::*;
use crate::arcade::Clip;

pub const SEATS: usize = 4;
// The fighters stay on the screen in arenas with no walls.
const LEASH: f32 = 4.2;
const OUTCOME: u16 = 150;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Teams,
    All,
}

#[derive(Clone, Copy)]
pub struct Seat {
    pub player: Player,
    pub team: u8,
    pub foe: usize,
    pub cpu: bool,
    pub controls: ranked::Settings,
    // Whose combo a hit into the wall extends.
    hitter: usize,
    previous: u16,
    command: u16,
    think: u8,
    settled: u8,
}

#[derive(Clone, Copy)]
pub struct Grip {
    pub attacker: usize,
    pub victim: usize,
    pub pair: Pair,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Blow {
    pub attacker: usize,
    pub victim: usize,
    // None: the victim guarded.
    pub damage: Option<u8>,
}

#[cfg(test)]
impl Seat {
    pub fn previous_for_test(&mut self, pad: u16) {
        self.previous = pad;
    }
}

// The picture turns slowly to the direction in which the group is widest.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Lens {
    pub mid: Vec2,
    pub right: Vec2,
    pub width: f32,
}

// The last two opponents. The picture and their sides follow them by the
// rules of a duel until the round ends.
#[derive(Clone, Copy)]
pub struct Duel {
    pub seats: [usize; 2],
    pub age: u16,
    // Who fell last. The picture of the group lets go of that place slowly.
    fallen: Option<usize>,
    swapped: bool,
    settle: Option<(Vec2, u32)>,
    tracking: Option<Tracking>,
}
impl Duel {
    // Whether I is on the right of the picture, if I and J are the two.
    fn turned(&self, i: usize, j: usize) -> Option<bool> {
        let [a, b] = self.seats;
        if (i, j) == (a, b) { Some(self.swapped) } else { ((i, j) == (b, a)).then_some(!self.swapped) }
    }
}

pub struct Melee {
    // The arena, clock, phase and marks. Its two players are the couple
    // that moves at the moment.
    pub f: Fight,
    pub seats: [Seat; SEATS],
    pub rule: Rule,
    pub grips: Vec<Grip>,
    pub wins: [u8; SEATS],
    pub lens: Lens,
    pub blows: Vec<Blow>,
    // Online players cannot stop the clock.
    pub online: bool,
    // The entrances of the disc before the first round.
    pub opening: [Option<Clip>; SEATS],
    pub duel: Option<Duel>,
    // Who stood on the tick before.
    stood: [bool; SEATS],
}

fn places(arena: usize) -> [Vec2; SEATS] {
    let along = match arena {
        5 => Vec2::Y,
        6 => Vec2::from_angle(std::f32::consts::FRAC_PI_4),
        _ => Vec2::X,
    };
    let across = along.perp() * 0.8;
    [-along * 1.2 - across, along * 1.2 - across, -along * 1.2 + across, along * 1.2 + across]
}

impl Melee {
    // CPU marks the seats that nobody plays. Seats 0 and 2 are one team.
    pub fn new(rule: Rule, ids: [usize; SEATS], cpu: [bool; SEATS], data: Arc<Combat>, arena: usize) -> Self {
        let mut f = Fight::new(Mode::Versus, [ids[0], ids[1]], data, arena);
        f.melee = true;
        let at = places(arena);
        let seats = std::array::from_fn(|i| Seat {
            player: Player::new(ids[i], at[i]),
            team: if rule == Rule::Teams { i as u8 % 2 } else { i as u8 },
            foe: i ^ 1,
            cpu: cpu[i],
            controls: ranked::Settings::new(1),
            hitter: i ^ 1,
            previous: 0,
            command: 0,
            think: 0,
            settled: 0,
        });
        let mut seats: [Seat; SEATS] = seats;
        for s in &mut seats {
            if let Some(book) = f.data.fighters.get(s.player.style) {
                s.player.settle_down(book);
            }
        }
        let right = (at[1] - at[0]).normalize_or(Vec2::X);
        let lens = Lens { mid: Vec2::ZERO, right, width: 2.4 };
        let mut m = Self {
            f,
            seats,
            rule,
            grips: vec![],
            wins: [0; SEATS],
            lens,
            blows: vec![],
            online: false,
            opening: Default::default(),
            duel: None,
            stood: [true; SEATS],
        };
        for i in 0..SEATS {
            m.seats[i].player.by = ids[i ^ 1];
            m.seats[i].player.locked = m.toward(i);
        }
        m
    }

    /// Draws the styles of the fighters who copy others.
    pub fn draw(&mut self, luck: u32) {
        self.f.draw(luck);
        self.restyle();
    }
    // The styles of this round.
    fn restyle(&mut self) {
        for i in 0..SEATS {
            let p = &mut self.seats[i].player;
            let style = mimic::style(p.fighter, self.f.luck, self.f.round, i);
            if style != p.style {
                p.style = style;
                p.settle_down(&self.f.data.fighters[style]);
            }
        }
        for i in 0..SEATS {
            self.seats[i].player.by = self.seats[i ^ 1].player.style;
        }
    }

    /// Begins with the entrance of each fighter, one after another.
    pub fn open(&mut self, clips: [Option<Clip>; SEATS]) {
        self.opening = clips;
        self.f.phase = Phase::Intro(0);
    }
    pub fn span(&self, i: usize) -> u16 {
        self.opening[i].as_ref().map_or(120, |c| c.frames.clamp(1, 1200))
    }
    /// Whose entrance is on, and its tick.
    pub fn entrance(&self) -> Option<(usize, u16)> {
        let Phase::Intro(mut n) = self.f.phase else { return None };
        for i in 0..SEATS {
            if n < self.span(i) {
                return Some((i, n));
            }
            n -= self.span(i);
        }
        None
    }
    // A press of any player goes on to the next entrance.
    fn introduce(&mut self, input: &Input) {
        let Phase::Intro(n) = self.f.phase else { return };
        let mut skip = !self.online && input.keys.iter().any(|v| v.1 == Key::Start);
        for (s, &pad) in self.seats.iter_mut().zip(&input.pads) {
            skip |= !s.cpu && pad & !s.previous & 15 != 0;
            s.previous = pad;
        }
        let left = self.entrance().map_or(1, |(i, t)| if skip { self.span(i) - t } else { 1 });
        self.f.phase = Phase::Intro(n.saturating_add(left));
        if self.entrance().is_none() {
            self.f.phase = Phase::Ready(READY);
        }
    }

    pub fn book(&self, i: usize) -> &Book {
        &self.f.data.fighters[self.seats[i].player.style]
    }
    pub fn toward(&self, i: usize) -> Vec2 {
        let s = &self.seats[i];
        (self.seats[s.foe].player.pos - s.player.pos).normalize_or(s.player.locked)
    }
    pub fn alive(&self, i: usize) -> bool {
        self.seats[i].player.hp > 0
    }
    fn enemies(&self, i: usize, j: usize) -> bool {
        self.seats[i].team != self.seats[j].team
    }
    pub fn held(&self, i: usize) -> Option<&Grip> {
        self.grips.iter().find(|g| g.attacker == i || g.victim == i)
    }
    // The team that is ahead: the most fighters standing, then life.
    pub fn winner(&self) -> Option<u8> {
        let score = |team: u8| {
            let mine = || self.seats.iter().filter(move |s| s.team == team && s.player.hp > 0);
            (mine().count(), mine().map(|s| u32::from(s.player.hp)).sum::<u32>())
        };
        let teams = if self.rule == Rule::Teams { 2 } else { SEATS as u8 };
        let best = (0..teams).max_by_key(|&t| score(t))?;
        (score(best).0 > 0 && (0..teams).all(|t| t == best || score(t) != score(best))).then_some(best)
    }
    pub fn finished(&self) -> bool {
        self.wins.contains(&self.f.goal)
    }

    // Run a rule of the two-player fight for I facing J.
    fn couple<R>(&mut self, i: usize, j: usize, act: impl FnOnce(&mut Fight) -> R) -> R {
        let (a, b) = (self.seats[i], self.seats[j]);
        let f = &mut self.f;
        f.players = [a.player, b.player];
        f.previous = [a.previous, b.previous];
        f.cpu = [a.command, b.command];
        f.think = [a.think, b.think];
        let duel = self.duel.and_then(|d| Some((d, d.turned(i, j)?)));
        f.swapped = duel.map_or_else(|| (b.player.pos - a.player.pos).dot(self.lens.right) < 0., |d| d.1);
        f.pair = None;
        f.settle = duel.and_then(|d| d.0.settle);
        f.tracking = duel.and_then(|d| d.0.tracking);
        let out = act(f);
        if let (Some(d), Some((_, turned))) = (&mut self.duel, duel) {
            d.swapped ^= f.swapped != turned;
            (d.settle, d.tracking) = (f.settle, f.tracking);
        }
        for (seat, k) in [(i, 0), (j, 1)] {
            let s = &mut self.seats[seat];
            s.player = f.players[k];
            s.command = f.cpu[k];
            s.think = f.think[k];
        }
        out
    }

    // Keep the opponent until another is clearly closer. A running move, a
    // stagger or a grip never changes its target.
    fn choose(&mut self, i: usize) {
        let me = self.seats[i];
        let near = |j: usize| self.seats[j].player.pos.distance(me.player.pos);
        let open = |j: &usize| *j != i && self.enemies(i, *j) && self.alive(*j);
        let Some(best) = (0..SEATS).filter(open).min_by(|&a, &b| near(a).total_cmp(&near(b))) else { return };
        let gone = !self.alive(me.foe);
        let free = matches!(me.player.action, Action::Idle | Action::Step(_) | Action::Block(_));
        let closer = best != me.foe && near(best) < near(me.foe) * 0.7;
        let s = &mut self.seats[i];
        s.settled = if closer { s.settled.saturating_add(1) } else { 0 };
        if gone || free && s.settled >= 12 {
            s.foe = best;
            s.settled = 0;
        }
    }

    fn separate(&mut self) {
        let data = self.f.data.clone();
        let walls = data.arenas[self.f.arena].as_slice();
        // Nobody bumps into a body on the floor or into a running throw.
        let solid: [bool; SEATS] = std::array::from_fn(|i| {
            let p = &self.seats[i].player;
            self.held(i).is_none() && (p.hp > 0 || !matches!(p.action, Action::Ground(_) | Action::Down))
        });
        let limit = |p: Vec2| p + wall_shift(&[p], walls);
        for _ in 0..6 {
            let mut moved = false;
            for i in 0..SEATS {
                for j in i + 1..SEATS {
                    let (a, b) = (self.seats[i].player.pos, self.seats[j].player.pos);
                    let gap = a.distance(b);
                    if gap >= GAP - 0.0001 || !(solid[i] && solid[j]) {
                        continue;
                    }
                    let axis = (b - a).normalize_or(self.lens.right);
                    let half = axis * ((GAP - gap) * 0.5);
                    let (left, right) = (limit(a - half), limit(b + half));
                    let blocked = ((left - a) + (right - b)).dot(axis);
                    self.seats[i].player.pos = left + axis * blocked.min(0.);
                    self.seats[j].player.pos = right + axis * blocked.max(0.);
                    moved = true;
                }
            }
            if !moved {
                break;
            }
        }
        if walls.is_empty() {
            for i in (0..SEATS).filter(|&i| solid[i]) {
                let p = &mut self.seats[i].player.pos;
                *p = p.clamp_length_max(LEASH);
            }
        } else {
            for i in (0..SEATS).filter(|&i| self.held(i).is_none()).collect::<Vec<_>>() {
                let p = &mut self.seats[i].player.pos;
                *p = limit(*p);
            }
        }
    }

    fn contacts(&mut self) {
        let before = self.seats.map(|s| s.player);
        let gripped: [bool; SEATS] = std::array::from_fn(|i| self.held(i).is_some());
        for i in 0..SEATS {
            for j in 0..SEATS {
                if !self.enemies(i, j) || gripped[i] || gripped[j] || before[i].hp == 0 || before[j].hp == 0 {
                    continue;
                }
                if !matches!(before[i].action, Action::Attack(_)) {
                    break;
                }
                let away = before[i].pos - before[j].pos;
                let face = before[j].facing(self.toward(j));
                self.f.exposed = face.dot(away) < 0.;
                let event = self.couple(i, j, |f| f.strike(0, &[before[i], before[j]]));
                self.f.exposed = false;
                let damage = match event {
                    Event::Hit => Some(self.seats[i].player.last_damage),
                    Event::Guard => None,
                    _ => continue,
                };
                self.seats[j].hitter = i;
                self.blows.push(Blow { attacker: i, victim: j, damage });
            }
        }
    }

    fn walls(&mut self) {
        for i in 0..SEATS {
            if self.held(i).is_none() && matches!(self.seats[i].player.action, Action::Stun(..)) {
                let hitter = self.seats[i].hitter;
                self.couple(i, hitter, |f| f.hit_wall(0));
                if let Some(t) = &mut self.f.thud
                    && t.tick == self.f.ticks
                    && t.side < SEATS
                {
                    t.side = i;
                }
            }
        }
    }

    fn grabs(&mut self, press: [u16; SEATS]) {
        for i in 0..SEATS {
            let j = self.seats[i].foe;
            if !matches!(self.seats[i].player.action, Action::Grab(_))
                || self.held(i).is_some()
                || self.held(j).is_some()
                || !self.alive(i)
                || !self.alive(j)
            {
                continue;
            }
            let pair = self.couple(i, j, |f| {
                if f.grab(0, press[j])
                    && let Some(pair) = f.pair
                {
                    f.throw_frame(pair, [0; 2]);
                }
                f.pair.take()
            });
            if let Some(pair) = pair {
                self.seats[j].hitter = i;
                self.grips.push(Grip { attacker: i, victim: j, pair });
            }
        }
    }

    fn hold(&mut self, pads: [u16; SEATS]) {
        for mut g in std::mem::take(&mut self.grips) {
            let hp = self.seats[g.victim].player.hp;
            let pair = self.couple(g.attacker, g.victim, |f| {
                f.pair = Some(g.pair);
                f.throw_frame(g.pair, [pads[g.attacker], pads[g.victim]]);
                f.pair.take()
            });
            let damage = hp.saturating_sub(self.seats[g.victim].player.hp);
            if damage > 0 {
                self.blows.push(Blow { attacker: g.attacker, victim: g.victim, damage: Some(damage) });
            }
            if let Some(pair) = pair {
                g.pair = pair;
                self.grips.push(g);
            }
        }
    }

    // A beaten fighter finishes the fall and stays on the floor.
    fn collapse(&mut self, i: usize) {
        let foe = self.seats[i].foe;
        self.couple(i, foe, |f| f.settle_body(0));
    }

    fn advance(&mut self, pads: [u16; SEATS]) {
        let mut pads: [u16; SEATS] = std::array::from_fn(|i| self.seats[i].controls.pad(pads[i]));
        let playing = self.f.phase == Phase::Play;
        for (i, pad) in pads.iter_mut().enumerate() {
            if !playing || !self.alive(i) {
                *pad = 0;
            } else if self.seats[i].cpu {
                let foe = self.seats[i].foe;
                *pad = self.couple(i, foe, |f| f.ai(0));
            }
        }
        let press: [u16; SEATS] = std::array::from_fn(|i| pads[i] & !self.seats[i].previous);
        let frozen = self.f.freeze > 0;
        for i in 0..SEATS {
            let turned = self.duel.and_then(|d| d.turned(i, self.seats[i].foe));
            let side = usize::from(turned.unwrap_or_else(|| self.toward(i).dot(self.lens.right) < 0.));
            self.seats[i].player.queue(pads[i], press[i], side, frozen);
            self.seats[i].previous = pads[i];
        }
        if frozen {
            self.f.freeze -= 1;
            return;
        }
        self.hold(pads);
        let prior = self.seats.map(|s| s.player);
        let gripped: [bool; SEATS] = std::array::from_fn(|i| self.held(i).is_some());
        for i in 0..SEATS {
            let foe = self.seats[i].foe;
            if gripped[i] {
                continue;
            }
            if prior[i].hp == 0 {
                self.collapse(i);
                continue;
            }
            // Two that face each other clear their overlap once.
            let mutual = self.seats[foe].foe == i;
            let uncross = !gripped[foe] && prior[foe].hp > 0 && (!mutual || i < foe);
            let axis = (prior[foe].pos - prior[i].pos).normalize_or(prior[i].locked);
            let couple = [prior[i], prior[foe]];
            self.couple(i, foe, |f| {
                if uncross {
                    f.uncross(&couple);
                }
                f.step(0, pads[i], press[i], &couple, axis);
            });
        }
        self.separate();
        if playing {
            self.contacts();
            self.separate();
        }
        self.walls();
        if playing && self.blows.is_empty() {
            self.grabs(press);
        }
        for i in 0..SEATS {
            if self.alive(i) {
                self.choose(i);
            }
        }
    }

    /// Whether the picture of the group has to show I.
    pub fn shown(&self, i: usize) -> bool {
        self.alive(i) || self.duel.is_some_and(|d| d.fallen == Some(i))
    }

    // Once two opponents remain, F follows them like the fighters of a duel.
    fn face_off(&mut self) -> bool {
        let now = std::array::from_fn(|i| self.alive(i));
        let stood = std::mem::replace(&mut self.stood, now);
        if self.duel.is_none() {
            let mut left = (0..SEATS).filter(|&i| self.alive(i));
            let (Some(a), Some(b), None) = (left.next(), left.next(), left.next()) else { return false };
            // A throw on the one who fell runs to its end first.
            if !self.enemies(a, b) || self.held(a).is_some() || self.held(b).is_some() {
                return false;
            }
            let across = (self.seats[b].player.pos - self.seats[a].player.pos).dot(self.lens.right);
            let Lens { mid, right, width } = self.lens;
            let tracking = Tracking {
                mid,
                width,
                right,
                heading: right,
                orbit: false,
                sweep: 0,
                rise: 0.,
                distance: Fight::camera_distance(width),
                height: 1.14,
                pitch: 0.04,
            };
            self.duel = Some(Duel {
                seats: if across < 0. { [b, a] } else { [a, b] },
                age: 0,
                fallen: (0..SEATS).find(|&i| stood[i] && !self.alive(i)),
                swapped: false,
                settle: None,
                tracking: Some(tracking),
            });
        }
        let Some(mut d) = self.duel else { return false };
        let pair = self.held(d.seats[0]).map(|g| Pair { attacker: usize::from(g.attacker == d.seats[1]), ..g.pair });
        let f = &mut self.f;
        f.players = d.seats.map(|i| self.seats[i].player);
        (f.pair, f.swapped, f.settle, f.tracking) = (pair, d.swapped, d.settle, d.tracking);
        f.track_camera();
        d.tracking = f.tracking;
        d.age = d.age.saturating_add(1);
        let (mid, width) = f.framing();
        self.lens = Lens { mid, right: f.screen_axis(), width };
        self.duel = Some(d);
        true
    }

    fn follow(&mut self) {
        if self.face_off() {
            return;
        }
        let shown: Vec<Vec2> = (0..SEATS).filter(|&i| self.alive(i)).map(|i| self.seats[i].player.pos).collect();
        if shown.is_empty() {
            return;
        }
        let n = shown.len() as f32;
        let (min, max) = shown.iter().fold((Vec2::INFINITY, Vec2::NEG_INFINITY), |(lo, hi), &p| (lo.min(p), hi.max(p)));
        let mean = shown.iter().sum::<Vec2>() / n;
        // The main axis of the positions. A round group has none.
        let (mut xx, mut xy, mut yy) = (0., 0., 0.);
        for p in &shown {
            let d = *p - mean;
            xx += d.x * d.x;
            xy += d.x * d.y;
            yy += d.y * d.y;
        }
        let spread = (4. * xy * xy + (xx - yy) * (xx - yy)).sqrt();
        if spread > 0.35 * (xx + yy) && xx + yy > 0.2 {
            let mut axis = Vec2::from_angle(0.5 * (2. * xy).atan2(xx - yy));
            if axis.dot(self.lens.right) < 0. {
                axis = -axis;
            }
            let turn = self.lens.right.angle_to(axis);
            self.lens.right = Vec2::from_angle((turn * 0.03).clamp(-0.008, 0.008)).rotate(self.lens.right).normalize();
        }
        self.lens.mid = self.lens.mid.lerp((min + max) * 0.5, 0.06);
        self.lens.width += ((max - min).length() - self.lens.width) * 0.06;
    }

    fn next_round(&mut self) {
        let ids = self.seats.map(|s| s.player.fighter);
        let mut next = Self::new(self.rule, ids, self.seats.map(|s| s.cpu), self.f.data.clone(), self.f.arena);
        for (new, old) in next.seats.iter_mut().zip(&self.seats) {
            new.controls = old.controls;
        }
        next.f.difficulty = self.f.difficulty;
        next.f.goal = self.f.goal;
        next.f.broken = self.f.broken;
        next.f.cracked = self.f.cracked;
        next.f.seed = self.f.seed;
        next.f.round = self.f.round.saturating_add(1);
        next.wins = self.wins;
        next.online = self.online;
        next.f.luck = self.f.luck;
        next.restyle();
        *self = next;
    }

    // KEYS drive the pause and the end of the match and are empty online.
    pub fn tick(&mut self, input: &Input) -> Event {
        let key = |k| input.keys.iter().any(|v| v.1 == k);
        self.blows.clear();
        if self.f.paused {
            let event = self.f.battle_menu(input);
            if !self.f.paused {
                for (s, c) in self.seats.iter_mut().zip(self.f.controls) {
                    s.controls = c;
                }
                for s in &mut self.seats {
                    s.previous = u16::MAX;
                }
            }
            return event;
        }
        let over = matches!(self.f.phase, Phase::Result(n) if n >= 45) && self.finished();
        if !self.online {
            if key(Key::Back) {
                return Event::Leave;
            }
            if over && key(Key::Start) {
                return Event::Continue;
            }
            if input.blurred || key(Key::Start) && !matches!(self.f.phase, Phase::Result(_) | Phase::Intro(_)) {
                self.f.paused = true;
                self.f.menu = ranked::Menu::default();
                return Event::None;
            }
        }
        self.f.ticks = self.f.ticks.wrapping_add(1);
        for s in &mut self.seats {
            s.player.trail_ticks = s.player.trail_ticks.saturating_sub(1);
        }
        if let Some(h) = &mut self.f.impact {
            h.age += 1;
            if h.age >= if h.blocked { 15 } else { 26 } {
                self.f.impact = None;
            }
        }
        match self.f.phase {
            Phase::Intro(_) => self.introduce(input),
            Phase::Ready(n) => {
                self.f.phase = if n <= 1 { Phase::Play } else { Phase::Ready(n - 1) };
                for s in &mut self.seats {
                    s.player.frame += 1;
                }
            }
            Phase::Play => {
                self.advance(input.pads);
                self.follow();
                let ko = self.seats.iter().filter(|s| s.player.hp > 0).all(|s| Some(s.team) == self.first_team());
                self.f.time = self.f.time.saturating_sub(1).max(u16::from(ko));
                if ko || self.f.time == 0 {
                    self.f.phase = Phase::Result(0);
                    if let Some(team) = self.winner() {
                        self.wins[usize::from(team)] += 1;
                        return Event::Finish(usize::from(team));
                    }
                }
                if self.blows.iter().any(|b| b.damage.is_some()) {
                    return Event::Hit;
                }
                if !self.blows.is_empty() {
                    return Event::Guard;
                }
            }
            Phase::Result(n) => {
                self.advance([0; SEATS]);
                self.follow();
                if n >= 50
                    && let Some(team) = self.winner()
                {
                    let held: [bool; SEATS] = std::array::from_fn(|i| self.held(i).is_some());
                    for (s, _) in self.seats.iter_mut().zip(held).filter(|(s, held)| s.team == team && !held) {
                        if s.player.hp > 0 {
                            s.player.celebrate(&self.f.data.fighters[s.player.origin()]);
                        }
                    }
                }
                self.f.phase = Phase::Result(n.saturating_add(1));
                if n >= OUTCOME && !self.finished() {
                    self.next_round();
                }
            }
        }
        Event::None
    }
    fn first_team(&self) -> Option<u8> {
        self.seats.iter().find(|s| s.player.hp > 0).map(|s| s.team)
    }

    // Everything the next tick reads and that two computers could disagree on.
    pub fn hash(&self) -> u32 {
        let mut h = Fold::default();
        for s in &self.seats {
            h.player(&s.player);
            h.add(s.foe as u32 | u32::from(s.previous) << 8);
        }
        h.add(self.duel.map_or(0, |d| 1 + u32::from(d.swapped)));
        h.add(self.f.seed);
        h.add(self.f.ticks);
        h.add(u32::from(self.f.time) << 8 | self.grips.len() as u32);
        h.0
    }
}

// FNV-1a over words.
pub struct Fold(pub u32);
impl Default for Fold {
    fn default() -> Self {
        Self(0x811c_9dc5)
    }
}
impl Fold {
    pub fn add(&mut self, v: u32) {
        for b in v.to_le_bytes() {
            self.0 = (self.0 ^ u32::from(b)).wrapping_mul(0x0100_0193);
        }
    }
    pub fn player(&mut self, p: &Player) {
        self.add(p.pos.x.to_bits());
        self.add(p.pos.y.to_bits());
        self.add(u32::from(p.hp) << 16 | u32::from(p.frame));
        self.add(p.locked.x.to_bits() ^ p.impulse.y.to_bits().rotate_left(7));
    }
}
impl Fight {
    pub fn hash(&self) -> u32 {
        let mut h = Fold::default();
        for p in &self.players {
            h.player(p);
        }
        h.add(self.seed);
        h.add(self.ticks);
        h.add(u32::from(self.time));
        h.0
    }
    // One tick of a body that no longer fights.
    pub(super) fn settle_body(&mut self, i: usize) {
        let source = &self.data.fighters[self.players[i].by];
        let p = &mut self.players[i];
        p.frame = p.frame.saturating_add(1);
        match p.action {
            Action::Stun(slot, duration, fall) => {
                if p.slide_down() {
                    return;
                }
                if p.frame <= duration {
                    p.recoil(source, slot);
                }
                // A standing flinch normally ends in recovery. A KO
                // instead carries that initial impulse into a fall.
                if !fall && p.frame >= duration.min(8) {
                    p.set(Action::Down);
                }
            }
            Action::Attack(id) => {
                let m = &self.data.fighters[p.style].strikes[&id];
                p.strike_travel(m);
                if p.frame >= m.end {
                    p.set(Action::Idle);
                }
            }
            Action::Ground(landing) => {
                if !matches!(landing, Landing::Throw(hand) if p.follow_landing(&source.throws[hand])) {
                    p.frame -= 1;
                }
            }
            _ if p.hp == 0 => p.set(Action::Down),
            _ => p.set(Action::Idle),
        }
    }
}
