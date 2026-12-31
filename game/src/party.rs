//! Setup pages of the four-player fight and of network play, and the match
//! that both run. Every seat has its own fighter.
use crate::{
    Catalog, DIFFICULTIES, FIRST_STAGE, Page, Pick, Session, audio, cycle,
    fight::{
        self, Event, Fight, Mode, Phase,
        melee::{Melee, Rule, SEATS},
        raid::{Raid, Scene},
    },
    lineup::{Lineup, Step},
    online::{Address, Kind, Link, Setup, State},
    within::{self, Crew, Entry},
};
use kumite_sdk::{self as sdk, Input, Key};

const ADDRESS_SAVE: &str = "address";
// The result stays up this long before an online match returns to its room.
const REST: u16 = 330;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Row {
    Rule,
    Fighter(usize),
    Arena,
    Fight,
    Host,
    Address,
    Join,
    Leave,
}

pub struct Party {
    pub rule: Rule,
    pub picks: [Pick; SEATS],
    pub cpu: [bool; SEATS],
    // Devil Within in place of a fight, and who plays there.
    pub raid: bool,
    // Tekken Force, how many play it, and the seats of those.
    pub force: bool,
    pub players: usize,
    pub order: Vec<usize>,
    pub assault: Option<Raid>,
    pub lineup: Lineup,
    pub crew: [Crew; SEATS],
    pub arena: usize,
    pub row: usize,
    pub kind: Kind,
    pub address: Address,
    pub editing: bool,
    pub link: Option<Link>,
    pub notice: String,
    // The online duel, or the fight of four.
    pub melee: Option<Melee>,
}
impl Default for Party {
    fn default() -> Self {
        Self {
            rule: Rule::Teams,
            picks: [10, 16, 26, 30].map(|id| Pick { id, costume: 0 }),
            cpu: [false, true, true, true],
            raid: false,
            force: false,
            players: 1,
            order: vec![],
            assault: None,
            lineup: Lineup::default(),
            crew: [Crew::Player, Crew::Computer, Crew::Nobody, Crew::Nobody],
            arena: FIRST_STAGE,
            row: 0,
            kind: Kind::Duel,
            address: Address::default(),
            editing: false,
            link: None,
            notice: String::new(),
            melee: None,
        }
    }
}

impl Party {
    /// The VS screen of four shows, and the models may load.
    pub fn set(&self, page: Page) -> bool {
        page == Page::Party && self.lineup.step == Step::Versus && self.melee.is_some()
    }
    pub fn rows(&self, page: Page) -> Vec<Row> {
        if page == Page::Party {
            return (0..SEATS).map(Row::Fighter).chain([Row::Fight]).collect();
        }
        match &self.link {
            None => vec![Row::Fighter(0), Row::Host, Row::Address, Row::Join],
            Some(l) if l.setup.kind == Kind::Within => {
                if l.host {
                    vec![Row::Rule, Row::Fight, Row::Leave]
                } else {
                    vec![Row::Leave]
                }
            }
            Some(l) if l.host && l.setup.kind == Kind::Force => {
                vec![Row::Rule, Row::Fighter(0), Row::Fight, Row::Leave]
            }
            Some(l) if l.host => vec![Row::Rule, Row::Fighter(0), Row::Arena, Row::Fight, Row::Leave],
            Some(l) => vec![Row::Fighter(l.seat), Row::Leave],
        }
    }
    fn setup(&self) -> Setup {
        Setup {
            kind: self.kind,
            picks: self.picks,
            human: [true, false, false, false],
            arena: self.arena as u8,
            seed: 0,
            delay: 4,
        }
    }
}

// Both players must simulate the same moves.
pub fn build(data: &Catalog) -> u64 {
    let size = |file: &str| sdk::file_size(&format!("assets/{file}")).unwrap_or(0);
    let force = data.force.as_ref().map_or(0, |f| size(&f.file));
    let combat = size("t5/combat.t5").wrapping_add(force << 24);
    combat << 16 | u64::from(crate::book::VERSION) << 8 | data.roster.len() as u64
}

impl Session {
    pub(super) fn open_party(&mut self, page: Page) {
        self.party.row = 0;
        self.party.notice.clear();
        self.party.editing = false;
        if page == Page::Network
            && let Some(a) = sdk::saved(ADDRESS_SAVE).as_deref().and_then(Address::read)
        {
            self.party.address = a;
        }
        self.party.force &= page == Page::Party;
        self.party.lineup.here = [false; SEATS];
        self.lineup(if self.party.force {
            Step::Fighters
        } else if self.party.raid {
            Step::Crew
        } else {
            Step::Mode
        });
        self.go(page);
    }
    // Ends an online connection too.
    pub(super) fn close_party(&mut self) {
        self.party.link = None;
        self.party.melee = None;
        self.party.assault = None;
    }

    fn drop_link(&mut self, why: String) {
        self.close_party();
        self.party.row = 0;
        self.party.notice = why;
        self.go(Page::Network);
    }

    pub(super) fn party_tick(&mut self, data: &Catalog, input: &Input) {
        self.time = self.time.wrapping_add(1);
        if let Some(link) = &mut self.party.link {
            if let Err(why) = link.poll() {
                return self.drop_link(why);
            }
            if !link.host && link.state == State::Lobby {
                self.party.arena = usize::from(link.setup.arena);
                self.party.kind = link.setup.kind;
            }
            if link.state == State::Playing {
                return self.begin_online(data);
            }
        }
        if self.page == Page::Party && self.party.lineup.step != Step::Crew {
            return self.lineup_tick(data, input);
        }
        for &(player, key) in &input.keys {
            if self.page != Page::Party && self.page != Page::Network {
                break;
            }
            let player = usize::from(player);
            // Another pad takes its seat with any key and then picks.
            if self.page == Page::Party && player > 0 && player < SEATS {
                self.party_guest(player, key);
            } else {
                self.party_key(data, key);
            }
        }
    }

    fn party_guest(&mut self, seat: usize, key: Key) {
        let crew = &mut self.party.crew[seat];
        match (*crew, key) {
            (Crew::Player, Key::Back) => *crew = Crew::Nobody,
            (Crew::Player, _) => return,
            _ => *crew = Crew::Player,
        }
        audio::accept();
    }

    fn party_pick(&mut self, data: &Catalog, seat: usize, key: Key) {
        let delta = if matches!(key, Key::Left | Key::Up) { -1 } else { 1 };
        // Online this is the player's own fighter, whatever the seat.
        let seat = if self.party.link.is_some() { 0 } else { seat };
        let pick = &mut self.party.picks[seat];
        // Left and right walk through the whole roster in reading order.
        let mut slot = data.slot_of(pick.id);
        for _ in 0..data.slots() {
            slot = cycle(slot, delta, data.slots());
            if data.selectable(slot) && data.shown(slot) {
                break;
            }
        }
        *pick = Pick { id: data.fighter_at(slot), costume: 0 };
        let pick = *pick;
        if let Some(l) = &mut self.party.link {
            l.choose(pick);
        }
    }

    fn party_key(&mut self, data: &Catalog, key: Key) {
        let page = self.page;
        if self.party.editing {
            let a = &mut self.party.address;
            match key {
                Key::Left => a.shift(-1),
                Key::Right => a.shift(1),
                Key::Up => a.turn(1),
                Key::Down => a.turn(-1),
                _ => {
                    self.party.editing = false;
                    sdk::save(ADDRESS_SAVE, &self.party.address.digits);
                    audio::accept();
                    return;
                }
            }
            audio::step();
            return;
        }
        let rows = self.party.rows(page);
        self.party.row = self.party.row.min(rows.len() - 1);
        let row = rows[self.party.row];
        let delta = if matches!(key, Key::Left | Key::Up) { -1 } else { 1 };
        match key {
            Key::Up | Key::Down => {
                self.party.row = cycle(self.party.row, delta, rows.len());
                audio::step();
            }
            Key::Left | Key::Right => {
                match row {
                    Row::Rule => {
                        let here = |k: &Kind| match k {
                            Kind::Within => data.within.is_some(),
                            Kind::Force => data.land.is_some(),
                            _ => true,
                        };
                        let kinds: Vec<_> = Kind::ALL.into_iter().filter(here).collect();
                        let at = kinds.iter().position(|k| *k == self.party.kind).unwrap_or(0);
                        let kind = kinds[cycle(at, delta, kinds.len())];
                        if let Some(l) = &mut self.party.link {
                            l.set_kind(kind);
                            self.party.kind = l.setup.kind;
                        }
                    }
                    Row::Fighter(0) if page == Page::Party => return,
                    Row::Fighter(seat) if page == Page::Party => {
                        let crew = &mut self.party.crew[seat];
                        let at = Crew::ALL.iter().position(|c| c == crew).unwrap_or(0);
                        *crew = Crew::ALL[cycle(at, delta, Crew::ALL.len())];
                    }
                    Row::Fighter(seat) => self.party_pick(data, seat, key),
                    Row::Arena => {
                        self.party.arena = data.next_stage(self.party.arena, delta);
                        if let Some(l) = &mut self.party.link {
                            l.setup.arena = self.party.arena as u8;
                        }
                    }
                    _ => return,
                }
                audio::step();
            }
            Key::Back => {
                audio::cancel();
                if self.party.link.is_some() {
                    self.close_party();
                    self.party.row = 0;
                } else if page == Page::Party && self.entry != Entry::Group {
                    self.party.row = 2;
                    self.lineup(Step::Mode);
                } else {
                    self.go(Page::Menu);
                }
            }
            Key::Start | Key::Button(_) => {
                self.party.notice.clear();
                match row {
                    _ if page == Page::Party && key == Key::Start => self.begin_raid(data),
                    Row::Fight if page == Page::Party => self.begin_raid(data),
                    Row::Fight => {
                        if let Some(l) = &mut self.party.link {
                            if l.ready() {
                                l.start(sdk::random() as u32);
                            } else {
                                self.party.notice = "NOBODY HAS JOINED YET".into();
                            }
                        }
                    }
                    Row::Fighter(seat) if page == Page::Party && seat > 0 => {
                        let crew = &mut self.party.crew[seat];
                        *crew = if *crew == Crew::Player { Crew::Computer } else { Crew::Player };
                    }
                    Row::Host => {
                        let mut setup = self.party.setup();
                        setup.kind = self.party.kind;
                        match Link::host(setup, build(data)) {
                            Ok(mut l) => {
                                l.arenas = data.stages.len();
                                self.party.link = Some(l);
                            }
                            Err(e) => self.party.notice = e.to_uppercase(),
                        }
                        self.party.row = 0;
                    }
                    Row::Join => {
                        let (address, pick) = (self.party.address.text(), self.party.picks[0]);
                        match Link::join(&address, pick, self.party.setup(), build(data)) {
                            Ok(mut l) => {
                                l.arenas = data.stages.len();
                                self.party.link = Some(l);
                            }
                            Err(e) => self.party.notice = e.to_uppercase(),
                        }
                        self.party.row = 0;
                    }
                    Row::Address => self.party.editing = true,
                    Row::Leave => {
                        self.close_party();
                        self.party.row = 0;
                    }
                    _ => return,
                }
                audio::accept();
            }
        }
    }

    fn begin_raid(&mut self, data: &Catalog) {
        self.entry = Entry::Group;
        let ready = data.within.as_ref().is_some_and(|a| self.enter_within(a, self.party.crew));
        self.go(if ready { Page::Within } else { Page::Menu });
        sdk::share_keyboard(self.party.crew[1] == Crew::Player);
    }

    // The match is ready before the VS screen, which loads its models.
    pub(super) fn set_party(&mut self, data: &Catalog) {
        let p = &mut self.party;
        let ids = p.picks.map(|p| p.id);
        let mut m = Melee::new(p.rule, ids, p.cpu, data.combat.clone(), p.arena);
        for (seat, c) in m.seats.iter_mut().zip(self.controls) {
            seat.controls = c;
        }
        m.f.controls = self.controls;
        m.f.difficulty = self.difficulty.min(DIFFICULTIES.len() - 1) as u8;
        m.draw(sdk::random() as u32);
        m.open(p.picks.map(|p| data.arcade.poses(p.id, 0).intro));
        self.arena = p.arena;
        p.melee = Some(m);
    }

    pub(super) fn fight_party(&mut self) {
        self.go(Page::Melee);
        sdk::share_keyboard(!self.party.cpu[1]);
    }

    fn begin_online(&mut self, data: &Catalog) {
        let Some(link) = &self.party.link else { return };
        let setup = link.setup;
        if setup.kind == Kind::Within {
            let Some(all) = data.within.as_ref().and_then(within::Run::read) else {
                return self.drop_link("DEVIL WITHIN IS NOT IN THIS PAK".into());
            };
            self.within = within::Run::online(setup.human, link.seat, all);
            self.within.begin(within::Run::stage_start(0));
            return self.go(Page::Within);
        }
        if setup.kind == Kind::Force {
            return self.begin_force_online(data, setup.human, setup.seed);
        }
        self.arena = usize::from(setup.arena);
        let ids = setup.picks.map(|p| p.id);
        if setup.kind == Kind::Duel {
            self.picks = [setup.picks[0], setup.picks[1]];
            let mut f = Fight::new(Mode::Versus, [ids[0], ids[1]], data.combat.clone(), self.arena);
            f.poses = self.picks.map(|p| data.arcade.poses(p.id, 0));
            f.set_seed(setup.seed);
            f.draw(setup.seed);
            f.phase = Phase::Intro(0);
            self.game = Some(f);
            self.go(Page::Battle);
        } else {
            let rule = if setup.kind == Kind::Teams { Rule::Teams } else { Rule::All };
            let mut m = Melee::new(rule, ids, setup.human.map(|h| !h), data.combat.clone(), self.arena);
            m.f.set_seed(setup.seed);
            m.draw(setup.seed);
            m.online = true;
            m.open(setup.picks.map(|p| data.arcade.poses(p.id, 0).intro));
            self.party.melee = Some(m);
            self.go(Page::Melee);
        }
    }

    // Advance the online match by the pads of everybody. True: the page
    // handled this tick. Menus and the pause work on one computer only.
    pub(super) fn online_tick(&mut self, data: &Catalog, input: &Input) -> bool {
        let loading =
            self.loading && (self.page == Page::Within || self.raid().is_some_and(|r| r.scene == Scene::Card));
        let Some(link) = &mut self.party.link else { return false };
        if let Err(why) = link.poll() {
            self.drop_link(why);
            return true;
        }
        if input.keys.iter().any(|(_, k)| *k == Key::Back) {
            self.drop_link("YOU LEFT THE MATCH".into());
            return true;
        }
        // The other side sees only the moves, never this player's buttons.
        // Everybody waits for the slowest to load a stage.
        if loading {
            return true;
        }
        let raid = self.page == Page::Within;
        let force = self.page == Page::Force;
        let pad = match input.pads[0] {
            _ if input.blurred => 0,
            pad if raid => pad,
            pad if force => crate::mission::online_pad(self.controls[0], pad),
            pad => self.controls[0].pad(pad),
        };
        link.press(pad);
        for _ in 0..if link.behind() { 2 } else { 1 } {
            let state = || match (&self.game, &self.party.melee) {
                _ if raid => self.within.hash(),
                _ if force => self.party.assault.as_ref().map_or(0, Raid::hash),
                (Some(f), _) => f.hash(),
                (_, Some(m)) => m.hash(),
                _ => 0,
            };
            let Some(link) = &mut self.party.link else { return true };
            let Some(pads) = link.next(state) else { break };
            let step = Input { pads, ..Default::default() };
            let phase = if raid {
                self.within.step(pads);
                (self.within.over > 0).then_some(Phase::Result(self.within.over))
            } else if let Some(r) = &mut self.party.assault {
                let pads = std::array::from_fn(|i| self.party.order.get(i).map_or(0, |&seat| pads[seat]));
                let end = audio::raid(data, r, &Input { pads, ..Default::default() }) == Event::Continue;
                end.then_some(Phase::Result(REST))
            } else if let Some(f) = &mut self.game {
                audio::tick(f, &step);
                audio::speech(data, f);
                f.finished().then_some(f.phase)
            } else if let Some(m) = &mut self.party.melee {
                audio::melee(m, &step);
                audio::entrance(data, m);
                m.finished().then_some(m.f.phase)
            } else {
                None
            };
            if matches!(phase, Some(Phase::Result(n)) if n >= REST) {
                if let Some(l) = &mut self.party.link {
                    l.back_to_lobby();
                }
                self.party.melee = None;
                self.party.assault = None;
                self.party.row = 0;
                self.go(Page::Network);
                break;
            }
        }
        true
    }

    pub(super) fn melee_tick(&mut self, data: &Catalog, input: &Input) {
        let Some(m) = &mut self.party.melee else { return self.go(Page::Menu) };
        let paused = m.f.paused;
        let event = audio::melee(m, input);
        if !paused && !m.f.paused && event == Event::None {
            audio::entrance(data, m);
        }
        if paused != m.f.paused {
            sdk::duck(m.f.paused);
            sdk::release_keys();
        }
        match event {
            Event::Leave => {
                self.party.melee = None;
                self.lineup(Step::Fighters);
                self.go(Page::Party);
            }
            Event::Continue => {
                self.set_party(data);
                self.fight_party();
            }
            _ => {}
        }
    }
}
impl Fight {
    // The two CPU seats of an online match must not repeat every time.
    pub(crate) fn set_seed(&mut self, seed: u32) {
        self.reseed(seed);
        self.difficulty = 1;
        self.controls = [fight::ranked::Settings::new(1); 2];
    }
}
