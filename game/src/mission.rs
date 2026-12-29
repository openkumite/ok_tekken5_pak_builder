//! Tekken Force between the menu and the stages: who plays, the bosses and
//! the way back. The stages themselves are in `raid`.
use crate::{
    Catalog, Page, Pick, Session, audio,
    fight::{
        Event,
        raid::{BOSS, HEROES, Raid, STAGES, Scene},
    },
    lineup::Step,
};
use kumite_sdk::{self as sdk, Input, button};

/// Who waits at the end of each stage. The first is anybody but the others.
pub fn bosses(data: &Catalog, seed: u32) -> [usize; STAGES] {
    // The roster has full names, like KAZUYA MISHIMA.
    let called = |p: &str, name: &str| p.split(' ').next().is_some_and(|first| first.eq_ignore_ascii_case(name));
    let find = |name: &str| data.roster.iter().position(|p| called(&p.name, name)).unwrap_or(0);
    let known = ["Kuma", "Kazuya", "Heihachi"].map(find);
    // Jinpachi would be far too strong for the first stage.
    let last = data.roster.len().saturating_sub(1);
    let others: Vec<_> = (0..last).filter(|i| !known.contains(i)).collect();
    let first = others.get((seed >> 8) as usize % others.len().max(1)).copied().unwrap_or(0);
    [first, known[0], known[1], known[2]]
}

/// The shoulder buttons without an attack of their own turn to the next
/// opponent and guard, so these travel beside the player's own mapping.
pub fn online_pad(controls: crate::fight::ranked::Settings, pad: u16) -> u16 {
    let free = (0..4).filter(|k| controls.mapping[4 + k] == 0).map(|k| button::SHOULDERS[k]);
    controls.pad(pad) | pad & free.fold(0, |all, b| all | b)
}

impl Session {
    pub fn raid(&self) -> Option<&Raid> {
        self.party.assault.as_ref().filter(|_| self.page == Page::Force)
    }
    /// The seat on the pages of everybody in the stages.
    pub fn raid_seat(&self, hero: usize) -> usize {
        self.party.order.get(hero).copied().unwrap_or(hero)
    }
    pub fn raid_pick(&self, r: &Raid, i: usize) -> Pick {
        if i == BOSS {
            return Pick { id: r.bosses[r.stage], costume: 0 };
        }
        let picks = self.party.link.as_ref().map_or(self.party.picks, |l| l.setup.picks);
        picks[self.raid_seat(i).min(HEROES - 1)]
    }

    pub(super) fn begin_force(&mut self, data: &Catalog) {
        self.party.order = (0..self.party.players).collect();
        let Some(mut r) = self.mission(data, sdk::random() as u32) else { return };
        for (s, c) in r.seats.iter_mut().zip(self.controls) {
            s.controls = c;
        }
        r.f.controls = self.controls;
        r.f.difficulty = self.difficulty as u8;
        r.enter(0);
        self.party.assault = Some(r);
        self.loading = true;
        self.go(Page::Force);
        sdk::share_keyboard(self.party.players > 1);
    }

    pub(super) fn begin_force_online(&mut self, data: &Catalog, human: [bool; HEROES], seed: u32) {
        self.party.order = (0..HEROES).filter(|&i| human[i]).collect();
        let Some(mut r) = self.mission(data, seed) else { return };
        r.online = true;
        r.f.difficulty = 1;
        r.enter(0);
        self.party.assault = Some(r);
        self.loading = true;
        self.go(Page::Force);
    }

    fn mission(&self, data: &Catalog, seed: u32) -> Option<Raid> {
        let picks = self.party.link.as_ref().map_or(self.party.picks, |l| l.setup.picks);
        let heroes: Vec<_> = self.party.order.iter().map(|&i| picks[i].id).collect();
        Some(Raid::new(&heroes, bosses(data, seed), data.combat.clone(), data.land.clone()?, seed))
    }

    pub(super) fn force_tick(&mut self, data: &Catalog, input: &Input) {
        // The card of a stage waits for the models.
        let loading = self.loading;
        let Some(r) = &mut self.party.assault else { return self.go(Page::Menu) };
        if loading && r.scene == Scene::Card {
            if input.keys.iter().any(|(_, k)| *k == sdk::Key::Back) {
                self.leave_force(data);
            }
            return;
        }
        let paused = r.f.paused;
        let event = audio::raid(data, r, input);
        if paused != r.f.paused {
            if paused {
                self.controls = r.f.controls;
            }
            sdk::duck(r.f.paused);
            sdk::release_keys();
        }
        match event {
            Event::Leave => self.leave_force(data),
            Event::Continue => self.go(Page::Menu),
            _ => {}
        }
    }

    fn leave_force(&mut self, _: &Catalog) {
        self.party.assault = None;
        self.lineup(Step::Fighters);
        self.go(Page::Party);
    }
}
