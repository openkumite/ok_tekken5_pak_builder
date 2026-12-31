//! Disc effects. Only play menu sounds for accepted actions. Announcer
//! lines share a voice so a quick second selection interrupts the first.
use super::*;
use fight::{
    Action, Phase,
    melee::Melee,
    raid::{self, Raid},
    ranked::{Cut, READY_TICKS},
};
use std::sync::atomic::{AtomicU8, Ordering};

pub(super) fn play(bank: usize, slot: usize, volume: f32, voice: Option<u8>) {
    pitched(bank, slot, volume, 1., voice)
}

fn pitched(bank: usize, slot: usize, volume: f32, speed: f32, voice: Option<u8>) {
    let file = format!("assets/t5/effects/{bank:02}_{slot:02}.flac");
    sdk::sound_file(sdk::SoundFile { path: &file, volume, speed, voice, loop_at: None });
}

fn menu(slot: usize) {
    // Stereo pitch and levels are already applied by the builder.
    play(33, slot, 1., None);
}

pub(super) fn step() {
    menu(5);
}
pub(super) fn accept() {
    menu(6);
}
pub(super) fn cancel() {
    menu(3);
}

/// The sound of a mode that leads to the fighters.
pub(super) fn enter() {
    sdk::sound_file(sdk::SoundFile {
        path: "assets/t5/effects/33_select.flac",
        volume: 1.,
        speed: 1.,
        voice: None,
        loop_at: None,
    });
}
/// "Choose your fighter", and the call of the VS screen.
pub(super) fn choose() {
    announce(54, 0);
}
pub(super) fn battle() {
    menu(8);
    announce(54, 1);
}
pub(super) fn name(id: usize) {
    // Bank 53 follows the announcer's order, not the model index.
    const NAME: [usize; 33] = [
        21, 13, 15, 11, 27, 19, 6, 26, 0, 2, 8, 9, 12, 20, 32, 5, 10, 14, 24, 16, 17, 7, 22, 28, 25, 4, 29, 31, 30, 1,
        18, 3, 33,
    ];
    // The announcer does not know the guests.
    if let Some(&slot) = NAME.get(id) {
        announce(53, slot);
    }
}

fn announce(bank: usize, slot: usize) {
    let gain = if bank == 53 { 12024. } else { 12217. };
    play(bank, slot, gain / 16384., Some(0));
}

impl Session {
    // On the first arcade pick, the name plays before the battle call
    // at tick 121. The VS flash follows 52 ticks later. The player can
    // still skip the transition at any point.
    pub(super) fn versus_lead(&self) -> u32 {
        if self.page != Page::Versus(Mode::Arcade) {
            return 0;
        }
        if self.story.is_some() {
            return 88;
        }
        if self.bout == 0 || self.arcade.retry {
            161
        } else if self.ranked() {
            88
        } else {
            0
        }
    }

    pub(super) fn versus_duration(&self) -> u32 {
        if self.story.is_some() {
            return 160;
        }
        if self.ranked() { if self.bout == 0 || self.arcade.retry { 310 } else { 160 } } else { VS_TICKS }
    }

    pub(super) fn menu_audio(&mut self) {
        let finishing = self.name_ticks == 1;
        self.name_ticks = self.name_ticks.saturating_sub(1);
        if self.page == Page::Select(0) && self.time == 69 && self.team_slot == 0 && self.name_ticks == 0 {
            announce(54, 0);
        }
        if matches!(self.page, Page::Versus(_)) {
            let lead = self.versus_lead();
            if self.time == lead + 12 {
                menu(8);
            }
            let call = if lead > 0 { lead - 40 } else { 12 };
            if (self.time == call && self.name_ticks == 0) || (self.time > call && finishing) {
                announce(54, 1);
            }
        }
    }

    pub(super) fn press(&mut self, data: &Catalog, key: Key, select: bool) {
        let state = |s: &Session| {
            (
                s.page,
                s.cursor,
                s.pending_level,
                (s.solo, s.party.players),
                s.team_slot,
                s.picks,
                s.arena,
                s.clip,
                s.item,
                s.paused,
                s.unavailable,
                s.entry,
            )
        };
        let before = state(self);
        let page = self.page;
        let pick = if let Page::Select(side) = page { Some(self.picks[side].id) } else { None };
        self.press_inner(data, key, select);
        if state(self) == before {
            return;
        }
        match key {
            Key::Back => menu(3),
            Key::Button(0 | 1) if page == Page::Options => menu(3),
            Key::Up | Key::Down | Key::Left | Key::Right => menu(5),
            Key::Button(0 | 1) if matches!(page, Page::Select(_) | Page::Gallery) => menu(5),
            _ => {
                if page == Page::Menu && self.page == Page::Select(0) {
                    enter();
                } else {
                    menu(6);
                }
                if let Some(id) = pick {
                    name(id);
                    // Longest clip in bank 53 is just under 1.28 seconds.
                    self.name_ticks = 78;
                }
            }
        }
    }
}

// The seats whose costume has a voice of its own.
static OTHERS: AtomicU8 = AtomicU8::new(0);
pub(super) fn wear(data: &Catalog, picks: &[crate::Pick]) {
    let mask = picks.iter().enumerate().filter(|(_, p)| data.look(**p) == crate::OTHER).fold(0, |m, (i, _)| m | 1 << i);
    OTHERS.store(mask, Ordering::Relaxed);
}
fn speaker(fighter: usize, seat: usize) -> usize {
    if OTHERS.load(Ordering::Relaxed) >> seat & 1 == 1 { crate::OTHER } else { fighter }
}

// The voices of the guests come behind all banks of this disc.
fn bank(fighter: usize) -> usize {
    if fighter < crate::FIGHTERS { fighter } else { 60 + fighter - crate::FIGHTERS }
}

/// How loud a fighter speaks, and what else their moves sound like.
pub(super) const VOICE: f32 = 11832. / 16384.;
pub(super) const EFFECT: f32 = 0.25;

fn cue(fighter: usize, side: usize, cue: book::Cue, at: u16, allow_voice: bool) {
    match cue {
        // The bank of Mokujin is empty on the disc: wood does not shout.
        book::Cue::Voice(_) if fighter == mimic::MOKUJIN => {}
        book::Cue::Voice(slot) if allow_voice => {
            play(bank(fighter), usize::from(slot), VOICE, Some(1 + side as u8));
        }
        book::Cue::Voice(_) => {}
        book::Cue::Beam => play(bank(fighter), book::BEAM.into(), VOICE, None),
        book::Cue::Effect(24) => {
            // Quiet steps under the entrance dialogue. The SPU2 varies
            // pitch between steps. Use a repeatable set for replays.
            let (pitch, gain) = [(0x4cb, 1181.), (0x486, 1271.), (0x510, 1271.)][usize::from(at / 10) % 3];
            pitched(35, 24, gain / 16384., pitch as f32 / 0x555 as f32, None);
        }
        book::Cue::Effect(slot) => play(35, usize::from(slot), EFFECT, None),
    }
}

pub(super) fn speech(data: &Catalog, f: &Fight) {
    if let Some((side, clip, n)) = f.scene_cue() {
        say(data, f.players[side].fighter, side, side, clip, n);
    }
}

/// The voice and the steps of an entrance before a fight of four.
pub(super) fn entrance(data: &Catalog, m: &Melee) {
    if let Some((i, n)) = m.entrance()
        && let Some(clip) = &m.opening[i]
    {
        say(data, m.seats[i].player.fighter, i, i % 2, clip, n);
    }
}

fn say(data: &Catalog, fighter: usize, seat: usize, side: usize, clip: &crate::arcade::Clip, n: u16) {
    for &(frame, sound) in &clip.cues {
        if frame == n {
            cue(speaker(fighter, seat), side, sound, n, true);
        }
    }
    for &(frame, slot) in &clip.voice {
        if n == frame
            && let Some(line) = data.arcade.speech.get(fighter).and_then(|lines| lines.get(slot))
        {
            sdk::sound_file(sdk::SoundFile {
                path: &format!("assets/{}", line.file),
                volume: 0.74,
                speed: 1.,
                voice: Some(1 + side as u8),
                loop_at: None,
            });
        }
    }
}

fn round(f: &Fight) {
    match f.phase {
        Phase::Ready(n) if n == if f.ranked.is_some() { READY_TICKS - 1 } else { 113 } => {
            let last = f.goal > 1 && f.wins == [f.goal - 1; 2];
            announce(54, if last { 19 } else { 9 + usize::from(f.round.clamp(1, 9)) });
        }
        Phase::Ready(n) if n == if f.ranked.is_some() { 55 } else { 29 } => announce(35, 37),
        Phase::Result(0) => announce(
            35,
            match f.winner() {
                _ if f.time == 0 => 45,
                None => 42,
                Some(i) if f.players[i].hp == fight::LIFE => 39,
                Some(_) => 64,
            },
        ),
        Phase::Result(48) if f.ranked.is_none() && (f.mode == Mode::Solo || f.mode == Mode::Arcade) => announce(
            35,
            match f.winner() {
                Some(0) => 43,
                Some(_) => 44,
                None => 46,
            },
        ),
        _ => {}
    }
}

fn kick(m: &book::Strike) -> bool {
    m.limbs.iter().any(|&v| matches!(v, 16 | 20))
}

fn layer(strike: &book::Strike) -> Option<(usize, f32)> {
    let layer = strike.contact_sound?;
    Some((usize::from(layer), if layer == 31 { 4679. } else { 3679. } / 16384.))
}
fn contact_layer(strike: &book::Strike) {
    if let Some((slot, gain)) = layer(strike) {
        play(35, slot, gain, None);
    }
}
/// What moves through the air at the first active frame.
pub(super) fn whoosh(m: &book::Strike) -> (usize, f32) {
    if kick(m) { (31, 4679. / 16384.) } else { (30, 3407. / 16384.) }
}
fn swing(book: &book::Book, who: usize, side: usize, p: &fight::Player, before: (Action, u16), voice: bool) {
    let (action, frame) = before;
    let Action::Attack(id) = p.action else { return };
    if (action, frame) == (p.action, p.frame) {
        return;
    }
    let m = &book.strikes[&id];
    // A linked attack may enter on tick 1. A branch that keeps
    // the current clock must not repeat the startup voice.
    for &(at, sound) in &m.cues {
        if at == p.frame || (at == 0 && p.frame == 1 && action != p.action) {
            let who = if matches!(sound, book::Cue::Beam) { p.moves(who) } else { who };
            cue(who, side, sound, at, voice);
        }
    }
    // Whiffs in VS trigger one whoosh at the first active frame.
    if m.first > 0 && p.frame == m.first {
        let (slot, gain) = whoosh(m);
        play(35, slot, gain, None);
    }
}

fn impact(strike: Option<&book::Strike>, damage: u8) {
    for (slot, gain) in blow(strike, damage, false) {
        play(35, slot, gain, None);
    }
}
/// What of bank 35 is heard where a blow lands, or a throw hurts, and how loud.
pub(super) fn blow(strike: Option<&book::Strike>, damage: u8, blocked: bool) -> impl Iterator<Item = (usize, f32)> {
    let leg = strike.is_some_and(kick);
    // The two standing punches have distinct impact samples.
    // Limb 12 is the left hand, 8 the right.
    let hand = strike.filter(|m| m.level == 5 && m.first <= 12 && !leg).map(|m| m.limbs[0]);
    let effect = match (leg, damage) {
        _ if blocked => 18,
        (false, _) if hand == Some(12) => 6,
        (false, _) if hand == Some(8) => 7,
        (_, 0..=5) => 2,
        (true, 6..=12) => 15,
        (true, 13..=21) => 16,
        (true, _) => 17,
        (false, 6..=10) => 5,
        (false, 11..=18) => 7,
        (false, _) => 11,
    };
    let gain = match effect {
        15 => 6814.,
        16 => 5905.,
        _ => 5087.,
    };
    let heavy = (leg && damage > 20 && !blocked).then_some((11, 5087. / 16384.));
    std::iter::once((effect, gain / 16384.)).chain(strike.and_then(layer)).chain(heavy)
}

fn groan(data: &book::Combat, fighter: usize, side: usize, damage: u8) {
    if fighter == mimic::MOKUJIN {
        return;
    }
    let (voice, gain) = cry(data.cries.get(fighter), damage);
    play(bank(fighter), voice, gain, Some(1 + side as u8));
}
/// What somebody hurt this much says, from 18 on. The disc draws lots among
/// the cries for light or heavy hits. Every replay has to choose the same.
/// The guests have one cry.
pub(super) fn cry(cries: Option<&[u8; 2]>, damage: u8) -> (usize, f32) {
    let heavy = usize::from(damage >= 20);
    match cries.map(|c| c[heavy]) {
        Some(n) if n > 0 => (usize::from(book::CRIES[heavy] + damage % n), VOICE),
        _ => (1, 0.54),
    }
}

// The same sounds for four fighters. Voices two and three share the
// channels of the first two.
pub fn melee(m: &mut Melee, input: &Input) -> Event {
    let menus = |m: &Melee| (m.f.paused, m.f.menu, m.f.controls);
    let (menu_state, phase) = (menus(m), m.f.phase);
    let before = m.seats.map(|s| (s.player.action, s.player.frame));
    let thud = m.f.thud.map(|t| (t.tick, t.side));
    let actor = m.entrance().map(|(i, _)| i);
    let event = m.tick(input);
    if let Some(i) = actor
        && (event == Event::Leave || m.entrance().is_none_or(|(next, _)| next != i))
    {
        sdk::voice(1 + (i % 2) as u8, &[]);
    }
    let left = matches!(event, Event::Leave | Event::Continue | Event::Select);
    if let Some(&(_, key)) = input.keys.first()
        && (menus(m) != menu_state || left)
    {
        menu(match key {
            Key::Back | Key::Button(0 | 1) => 3,
            Key::Left | Key::Right | Key::Up | Key::Down => 5,
            _ => 6,
        });
    }
    if m.f.paused || left {
        return event;
    }
    if phase != m.f.phase {
        match m.f.phase {
            Phase::Ready(113) => announce(54, 9 + usize::from(m.f.round.clamp(1, 9))),
            Phase::Ready(29) => announce(35, 37),
            Phase::Result(0) => announce(35, if m.f.time == 0 { 45 } else { 64 }),
            _ => {}
        }
    }
    if m.f.thud.is_some_and(|t| Some((t.tick, t.side)) != thud) {
        play(35, 11, 5087. / 16384., None);
    }
    for (i, seat) in m.seats.iter().enumerate() {
        swing(m.book(i), speaker(seat.player.fighter, i), i % 2, &seat.player, before[i], true);
    }
    for b in &m.blows {
        let strike = match m.seats[b.attacker].player.action {
            Action::Attack(id) => Some(&m.book(b.attacker).strikes[&id]),
            _ => None,
        };
        let Some(damage) = b.damage else {
            play(35, if strike.is_some() { 18 } else { 20 }, 5087. / 16384., None);
            strike.into_iter().for_each(contact_layer);
            continue;
        };
        impact(strike, damage);
        if damage >= 18 {
            groan(&m.f.data, speaker(m.seats[b.victim].player.fighter, b.victim), b.victim % 2, damage);
        }
    }
    event
}

/// The sounds of Tekken Force. Those of its script are from Tekken 4.
pub fn raid(data: &Catalog, r: &mut Raid, input: &Input) -> Event {
    use raid::{BREAK, HEROES, KNOCK, Scene};
    let menus = |r: &Raid| (r.f.paused, r.f.menu, r.f.controls);
    let (menu_state, scene, stage) = (menus(r), r.scene, r.stage);
    let before: Vec<_> = r.seats.iter().map(|s| (s.player.action, s.player.frame)).collect();
    let thud = r.f.thud.map(|t| (t.tick, t.side));
    let event = r.tick(input);
    let left = matches!(event, Event::Leave | Event::Select);
    if let Some(&(_, key)) = input.keys.first()
        && (menus(r) != menu_state || left)
    {
        menu(match key {
            Key::Back | Key::Button(0 | 1) => 3,
            Key::Left | Key::Right | Key::Up | Key::Down => 5,
            _ => 6,
        });
    }
    if r.f.paused || left {
        return event;
    }
    if (scene, stage) != (r.scene, r.stage) {
        match r.scene {
            Scene::Play => announce(35, 37),
            Scene::Down(true) => announce(35, 64),
            Scene::Down(false) => announce(35, if r.rules.timer == 0 { 45 } else { 64 }),
            Scene::Card | Scene::Won => menu(6),
            _ => {}
        }
    }
    if let Some(force) = &data.force {
        let effect = |k: usize, volume: f32| {
            let file = format!("assets/{}", force.sounds[k]);
            sdk::sound_file(sdk::SoundFile { path: &file, volume, speed: 1., voice: None, loop_at: None });
        };
        for code in &r.sounds {
            match *code {
                0x110..=0x112 => effect(usize::from(code - 0x110), 0.7),
                0x115 => effect(3, 0.7),
                // The heavy contact of a wall.
                BREAK => play(35, 11, 5087. / 16384., None),
                KNOCK => play(35, 18, 5087. / 16384., None),
                _ => {}
            }
        }
        if r.door {
            effect(4, 0.5);
            effect(5, 0.5);
        }
    }
    if r.f.thud.is_some_and(|t| Some((t.tick, t.side)) != thud) {
        play(35, 11, 5087. / 16384., None);
    }
    // The channels of a fight have room for two voices.
    let speaks = |r: &Raid, i: usize| r.seats[i].player.fighter < r.land.first;
    for (i, seat) in r.seats.iter().enumerate().take(raid::BOSS + 1) {
        if seat.present {
            swing(
                r.book(i),
                if i < 4 { speaker(seat.player.fighter, i) } else { seat.player.fighter },
                i % 2,
                &seat.player,
                before[i],
                speaks(r, i),
            );
        }
    }
    for b in &r.blows {
        let strike = match r.seats[b.attacker].player.action {
            Action::Attack(id) => Some(&r.book(b.attacker).strikes[&id]),
            _ => None,
        };
        let Some(damage) = b.damage else {
            play(35, if strike.is_some() { 18 } else { 20 }, 5087. / 16384., None);
            strike.into_iter().for_each(contact_layer);
            continue;
        };
        impact(strike, damage);
        if damage >= 18 && speaks(r, b.victim) {
            groan(
                &r.f.data,
                if b.victim < 4 {
                    speaker(r.seats[b.victim].player.fighter, b.victim)
                } else {
                    r.seats[b.victim].player.fighter
                },
                b.victim % 2,
                damage,
            );
        }
        if b.victim < HEROES && !r.online && r.seats[b.victim].controls.vibration {
            sdk::rumble(b.victim as u8, 0.35, 0.35);
        }
    }
    event
}

pub fn tick(f: &mut Fight, input: &Input) -> Event {
    let ui = |f: &Fight| {
        (
            f.paused,
            f.list,
            f.training,
            f.difficulty,
            f.drill.choices.len(),
            f.preview(),
            (f.menu, f.controls, f.selected),
            f.ranked.as_ref().map(|r| (r.settings, r.choice)),
        )
    };
    let before_cut = f.ranked.as_ref().map(|r| r.cut);
    let previous = ui(f);
    let phase = f.phase;
    let run = f.playback;
    let last = f.replay();
    let before = last.as_ref().map_or(&f.players, |s| &s.players).map(|p| (p.action, p.frame));
    let totals = last.as_ref().map_or(f.totals, |s| s.totals);
    let thud = last.as_ref().map_or(f.thud, |s| s.thud);
    let actor = f.scene_cue().map(|(side, _, _)| side);
    let event = f.tick(input);
    if let Some(side) = actor
        && (matches!(event, Event::Leave | Event::Continue | Event::Select)
            || f.scene_cue().is_none_or(|(next, _, _)| next != side))
    {
        sdk::voice(1 + side as u8, &[]);
    }
    if !input.blurred
        && let Some(&(_, key)) = input.keys.first()
        && (ui(f) != previous || matches!(event, Event::Leave | Event::Select | Event::Continue))
    {
        menu(match key {
            Key::Back | Key::Button(0 | 1) => 3,
            Key::Left | Key::Right | Key::Up | Key::Down => 5,
            _ => 6,
        });
    }
    if f.paused || previous.0 || input.blurred || matches!(event, Event::Leave | Event::Continue | Event::Select) {
        return event;
    }
    if before_cut != Some(Cut::Victory(0)) && f.ranked.as_ref().is_some_and(|r| r.cut == Cut::Victory(0)) {
        announce(
            35,
            match f.winner() {
                Some(0) => 43,
                Some(_) => 44,
                None => 46,
            },
        );
    }
    if phase != f.phase {
        round(f);
    }
    // Sound the highlighted command once, even when a freeze holds it.
    if let Some((row, index, 0)) = run
        && run != f.playback
        && f.book(0).commands[row].demo().cues.get(index).is_some_and(|&v| v > 0)
    {
        play(35, 67, 4047. / 16384., None);
    }
    // Compare the two *displayed* poses. This plays each recorded cue
    // once even when the replay holds a hit frame for four ticks.
    let replay = f.replay();
    let (players, damage_totals, guard) = match (&last, &replay) {
        (Some(a), Some(b)) if a.ticks != b.ticks => {
            (&b.players, b.totals, b.impact.is_some_and(|h| h.blocked && h.age == 0))
        }
        (None, None) => (&f.players, f.totals, event == Event::Guard),
        _ => return event,
    };
    let wall = replay.as_ref().map_or(f.thud, |s| s.thud);
    if wall.is_some() && wall.map(|t| t.tick) != thud.map(|t| t.tick) {
        // Every wall move starts sample 11 through timed command 0x814e.
        play(35, 11, 5087. / 16384., None);
    }
    for (side, p) in players.iter().enumerate() {
        swing(f.book(side), speaker(p.fighter, side), side, p, before[side], f.preview().is_none() || side == 0);
    }
    for (side, p) in players.iter().enumerate() {
        // Practice keeps the target alive even at one remaining point.
        if damage_totals[side] > totals[side] {
            let other = 1 - side;
            let attacker = players[other];
            let damage = attacker.last_damage;
            let strike = match attacker.action {
                Action::Attack(id) => Some(&f.book(other).strikes[&id]),
                _ => None,
            };
            impact(strike, damage);
            if damage >= 18 && (f.preview().is_none() || side == 0) {
                groan(&f.data, speaker(p.fighter, side), side, damage);
            }
            let vibration = f.ranked.as_ref().map_or_else(
                || f.mode == Mode::Practice || f.controls[side].vibration,
                |r| r.settings.vibration && side == 0,
            );
            if replay.is_none() && vibration {
                sdk::rumble(side as u8, 0.35, 0.35);
            }
        }
    }
    if guard {
        // A blocked strike keeps its extra contact sample. Throw escapes
        // and parries also emit Guard but have no receiving guard pose.
        if let Some(defender) = players.iter().position(|p| matches!(p.action, Action::Guard(..)))
            && let Action::Attack(id) = players[1 - defender].action
        {
            play(35, 18, 5087. / 16384., None);
            contact_layer(&f.book(1 - defender).strikes[&id]);
        } else {
            play(35, 20, 0.36, None);
        }
    }
    event
}
