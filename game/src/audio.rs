//! Disc effects. Only play menu sounds for accepted actions. Announcer
//! lines share a voice so a quick second selection interrupts the first.
use super::*;
use fight::{Action, Phase};

fn play(bank: usize, slot: usize, volume: f32, voice: Option<u8>) {
    let file = format!("assets/t5/effects/{bank:02}_{slot:02}.flac");
    sdk::sound_file(sdk::SoundFile { path: &file, volume, speed: 1., voice, loop_at: None });
}

fn menu(slot: usize) {
    // Stereo pitch and levels are already applied by the builder.
    play(33, slot, 1., None);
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
        if self.page == Page::Versus(Mode::Arcade) && self.bout == 0 { 161 } else { 0 }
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
            let call = if lead > 0 { 121 } else { 12 };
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
                s.solo,
                s.team_slot,
                s.picks,
                s.arena,
                s.clip,
                s.item,
                s.paused,
                s.unavailable,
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
                    sdk::sound_file(sdk::SoundFile {
                        path: "assets/t5/effects/33_select.flac",
                        volume: 1.,
                        speed: 1.,
                        voice: None,
                        loop_at: None,
                    });
                } else {
                    menu(6);
                }
                if let Some(id) = pick {
                    // Bank 53 follows the announcer's order, not the model index.
                    const NAME: [usize; 33] = [
                        21, 13, 15, 11, 27, 19, 6, 26, 0, 2, 8, 9, 12, 20, 32, 5, 10, 14, 24, 16, 17, 7, 22, 28, 25, 4,
                        29, 31, 30, 1, 18, 3, 33,
                    ];
                    announce(53, NAME[id]);
                    // Longest clip in bank 53 is just under 1.28 seconds.
                    self.name_ticks = 78;
                }
            }
        }
    }
}

fn round(f: &Fight) {
    match f.phase {
        Phase::Ready(113) => {
            let last = f.goal > 1 && f.wins == [f.goal - 1; 2];
            announce(54, if last { 19 } else { 9 + usize::from(f.round.clamp(1, 9)) });
        }
        Phase::Ready(29) => announce(35, 37),
        Phase::Result(0) => announce(
            35,
            match f.winner() {
                _ if f.time == 0 => 45,
                None => 42,
                Some(i) if f.players[i].hp == fight::LIFE => 39,
                Some(_) => 64,
            },
        ),
        Phase::Result(48) if f.mode == Mode::Solo || f.mode == Mode::Arcade => announce(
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

pub fn tick(f: &mut Fight, input: &Input) -> Event {
    let ui = |f: &Fight| (f.paused, f.list, f.training, f.difficulty, f.drill.choices.len(), f.preview());
    let previous = ui(f);
    let phase = f.phase;
    let run = f.playback;
    let before = f.players.map(|p| (p.action, p.frame));
    let totals = f.totals;
    let event = f.tick(input);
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
    for (side, p) in f.players.iter().enumerate() {
        let (action, frame) = before[side];
        if (action, frame) != (p.action, p.frame)
            && let Action::Attack(id) = p.action
        {
            let m = &f.book(side).strikes[&id];
            if m.first > 0 && p.frame == m.first.saturating_sub(4) {
                play(35, 30, 3497. / 16384., None);
                if kick(m) {
                    play(35, 31, 4679. / 16384., None);
                    if m.damage >= 13 && (f.preview().is_none() || side == 0) {
                        let (voice, gain) = if m.limbs[0] == 20 { (0, 11928.) } else { (2, 11736.) };
                        play(p.fighter, voice, gain / 16384., Some(1 + side as u8));
                    }
                }
            }
        }
        // Practice keeps the target alive even at one remaining point.
        if f.totals[side] > totals[side] {
            let other = 1 - side;
            let attacker = f.players[other];
            let damage = attacker.last_damage;
            let strike = match attacker.action {
                Action::Attack(id) => Some(&f.book(other).strikes[&id]),
                _ => None,
            };
            let leg = strike.is_some_and(kick);
            // The two standing punches have distinct impact samples.
            // Limb 12 is the left hand, 8 the right.
            let hand = strike.filter(|m| m.level == 5 && m.first <= 12 && !leg).map(|m| m.limbs[0]);
            let effect = match (leg, damage) {
                (false, 6..=10) if hand == Some(12) => 6,
                (false, 6..=10) if hand == Some(8) => 7,
                (_, 0..=5) => 2,
                (true, 6..=12) => 15,
                (true, 13..=20) => 16,
                (true, _) => 17,
                (false, 6..=10) => 5,
                (false, 11..=18) => 7,
                (false, _) => 11,
            };
            let gain = if leg { 5905. } else { 5087. };
            play(35, effect, gain / 16384., None);
            if hand.is_some() {
                play(35, 30, 3679. / 16384., None);
            }
            if damage >= 18 && (f.preview().is_none() || side == 0) {
                let (voice, gain) =
                    if p.fighter == book::KAZUYA { (book::KAZUYA_HURT, 11832. / 16384.) } else { (1, 0.54) };
                play(p.fighter, voice, gain, Some(1 + side as u8));
            }
            sdk::rumble(side as u8, 0.35, 0.35);
        }
    }
    if event == Event::Guard {
        play(35, 20, 0.36, None);
    }
    event
}
