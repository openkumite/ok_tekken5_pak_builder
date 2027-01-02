//! A motion gallery and experimental local matches for the player's disc.
#![cfg_attr(not(feature = "game"), allow(dead_code))]
mod ambience;
mod arcade;
mod audio;
pub mod book;
mod drape;
mod ending;
pub mod fight;
mod force;
mod glb;
mod lineup;
mod mimic;
mod mission;
mod moves;
mod online;
mod party;
mod script;
mod story;
mod terrain;
mod ui;
pub mod view;
mod within;

use anyhow::{Context, Result, ensure};
use fight::{
    Event, Fight, Mode,
    raid::{BOSS, HEROES, STAGES, Scene as Moment},
};
use kumite_sdk::{self as sdk, Game, Input, Key, MusicFile, button};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

const MENU: [&str; 15] = [
    "STORY BATTLE",
    "ARCADE BATTLE",
    "TIME ATTACK",
    "VS BATTLE",
    "TEAM BATTLE",
    "SURVIVAL",
    "PRACTICE",
    "TEKKEN DEVIL WITHIN",
    "ARCADE HISTORY",
    "CUSTOMIZE",
    "OPTIONS",
    "4 PLAYERS",
    "NETWORK PLAY",
    "TEKKEN FORCE",
    "EXIT GAME",
];
// Rows of the menu from the top.
const ROWS: [usize; MENU.len()] = [0, 1, 2, 3, 4, 5, FOUR_PLAYERS, NETWORK, 6, 7, FORCE, 8, 9, 10, EXIT_GAME];
const FOUR_PLAYERS: usize = 11;
const NETWORK: usize = 12;
const FORCE: usize = 13;
const EXIT_GAME: usize = MENU.len() - 1;
const GRID: [usize; 33] = [
    9, 27, 23, 25, 22, 20, 28, 24, 12, 29, 13, 19, 1, 6, 3, 30, 32, 26, 31, 8, 0, 21, 2, 5, 18, 7, 16, 15, 10, 17, 11,
    4, 14,
];
const LADDER: usize = 8;
const COLUMNS: usize = 11;
const DIFFICULTIES: [&str; 5] = ["EASY", "MEDIUM", "HARD", "VERY HARD", "ULTRA HARD"];
const VS_TICKS: u32 = 105;
const LEVEL_SAVE: &str = "difficulty";
const JIN: usize = 10;
const FIRST_STAGE: usize = 9; // Acid Rain
// Fighters of this game. The guests of other discs follow them, and stand
// in columns of their own on either side of the others.
const FIGHTERS: usize = GRID.len();
const COSTUMES: usize = 80;
// From left to right. A fighter alone in a column stands in its middle row.
const LEFT: [[&str; 3]; 2] = [["DEV", "GON", ""], ["JUN", "MIC", "KUN"]];
const RIGHT: [[&str; 3]; 2] = [["UNK", "OGR", "TOG"], ["", "DRB", ""]];
// The most guests a pak can have.
const GUESTS: usize = 9;
// The number of a costume that shows as another fighter.
const OTHER: usize = FIGHTERS + GUESTS;
const JINPACHI: usize = 32;
const ROGER: usize = 22;
// Stands for him among the fighters when his costume is Alex.
const ALEX: usize = 63;

#[derive(Deserialize)]
struct CombatIndex {
    version: u32,
}
#[derive(Deserialize)]
pub struct Catalog {
    pack: String,
    format: u32,
    #[serde(default)]
    locked: bool,
    #[serde(default)]
    arcade: arcade::Labels,
    within: Option<within::Assets>,
    // Tekken Force needs the Tekken 4 disc too.
    force: Option<ForceIndex>,
    // Fighters of Tekken Tag Tournament and Tekken 3 need those discs.
    guests: Option<Guests>,
    fighters: Vec<Costume>,
    stages: Vec<Stage>,
    items: Vec<Item>,
    music: Vec<Song>,
    #[serde(rename = "combat")]
    combat_index: Option<CombatIndex>,
    #[serde(skip)]
    roster: Vec<Person>,
    #[serde(skip)]
    combat: Arc<book::Combat>,
    #[serde(skip)]
    land: Option<Arc<fight::raid::Land>>,
}
#[derive(Deserialize)]
struct ForceIndex {
    file: String,
    soldiers: Vec<String>,
    stages: Vec<ForceStage>,
    hud: Vec<String>,
    digits: String,
    sounds: Vec<String>,
    boss_music: Option<Tune>,
}
#[derive(Deserialize)]
struct ForceStage {
    file: String,
    script: String,
    // Missing when the second disc is the USA one.
    card: Option<String>,
    air: Air,
    music: Option<Tune>,
}
#[derive(Deserialize)]
struct Tune {
    file: String,
    loop_start: Option<f64>,
}
#[derive(Deserialize)]
struct Guests {
    // Three letters for each.
    tags: Vec<String>,
    faces: Vec<String>,
    names: Vec<Plate>,
    wins: Vec<Plate>,
    // One more costume for Roger Jr.
    alex: Option<Costume>,
    // A costume with a name and a portrait of its own.
    other: Option<Other>,
    // The pictures of beams and breath, by the number of the effect.
    #[serde(default)]
    flights: Vec<(u8, String)>,
}
#[derive(Deserialize)]
struct Other {
    costume: usize,
    name: Plate,
    win: Plate,
}
#[derive(Deserialize)]
struct Plate {
    file: String,
    width: f32,
}
struct Person {
    name: String,
    first: usize,
    count: usize,
}
#[derive(Deserialize)]
struct Item {
    file: String,
    costume: usize,
    code: String,
    hides: Vec<String>,
}
#[derive(Clone, Deserialize)]
struct Costume {
    cloth: Option<drape::Rig>,
    // That of the fighters of Tekken Tag Tournament.
    loose: Option<drape::Loose>,
    costume: usize,
    name: String,
    file: String,
    portrait: Option<String>,
    stance: String,
    clips: Vec<(String, u32)>,
}
#[derive(Default, Deserialize)]
struct Stage {
    name: String,
    file: String,
    // The rest is there only for arenas of another disc.
    game: Option<String>,
    picture: Option<String>,
    music: Option<String>,
    loop_start: Option<f64>,
    // The end of the song, for a knockout.
    finish: Option<String>,
    air: Option<Air>,
    #[serde(default)]
    sounds: Vec<ambience::Sound>,
    vapor: Option<view::Vapor>,
}
// The light on the fighters and the fog of a borrowed arena.
#[derive(Deserialize)]
struct Air {
    ambient: [f32; 3],
    lights: [Lamp; 3],
    shadow: [f32; 3],
    dark: f32,
    fog: Option<([f32; 3], [f32; 3])>,
}
#[derive(Deserialize)]
struct Lamp {
    color: [f32; 3],
    toward: [f32; 3],
}
// Arenas of the Tekken 5 disc. Those of a second disc follow them.
const ARENAS: usize = 18;
#[derive(Deserialize)]
struct Song {
    id: usize,
    file: String,
    loop_start: Option<f64>,
}

impl ForceIndex {
    // The soldiers follow the fighters. An arena without walls of its own
    // stands for the stages, whose walls are in the script.
    fn load(&self, combat: &mut book::Combat) -> Result<fight::raid::Land> {
        let read = |file: &str| sdk::file(&format!("assets/{file}")).with_context(|| format!("Missing {file}"));
        let mut force: book::Force = postcard::from_bytes(&read(&self.file)?)?;
        ensure!(
            force.soldiers.len() == self.soldiers.len()
                && [force.stages.len(), self.stages.len()] == [fight::raid::STAGES; 2]
                && self.hud.len() == 18
                && self.sounds.len() == 6,
            "Incomplete Tekken Force data"
        );
        let scripts = self.stages.iter().map(|s| Ok(Arc::new(serde_json::from_slice(&read(&s.script)?)?)));
        let scripts = scripts.collect::<Result<_>>()?;
        // Their blows count on the health of Tekken 4.
        for m in force.soldiers.iter_mut().flat_map(|b| b.strikes.values_mut()).filter(|m| m.damage > 0) {
            m.damage = fight::raid::scaled(m.damage.into()) as u8;
        }
        let first = combat.fighters.len();
        combat.fighters.append(&mut force.soldiers);
        combat.arenas.push(vec![]);
        combat.solid.push(vec![]);
        combat.props.push(vec![]);
        Ok(fight::raid::Land { force, scripts, first })
    }
}

impl Catalog {
    fn vapor(&self, arena: usize) -> Option<&view::Vapor> {
        self.stages.get(arena)?.vapor.as_ref()
    }
    /// Reads what the converter lists.
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let mut data: Self = serde_json::from_slice(bytes)?;
        ensure!(
            data.pack == "t5" && data.format == 1 && data.stages.len() >= ARENAS && data.fighters.len() >= COSTUMES,
            "Rebuild this pak from the Tekken 5 USA disc"
        );
        if let Some(assets) = &data.within {
            ensure!(assets.stages.iter().all(|s| !s.rooms.is_empty()), "Empty Devil Within stage");
        }
        for (i, c) in data.fighters.iter().enumerate() {
            if c.name == "Placeholder" {
                continue;
            }
            let (name, number) = c.name.rsplit_once(' ').context("Missing costume number")?;
            if number == "1" {
                data.roster.push(Person { name: name.into(), first: i, count: 0 });
            }
            let fighter = data.roster.last_mut().context("Missing first costume")?;
            fighter.count += 1;
            ensure!(
                name == fighter.name
                    && fighter.first + fighter.count == i + 1
                    && number.parse::<usize>()? == fighter.count,
                "Unexpected costume order"
            );
            ensure!(c.clips.iter().any(|(n, _)| n == &c.stance), "Missing stance for {}", c.name);
        }
        ensure!(
            data.combat_index.as_ref().is_some_and(|c| c.version == book::VERSION),
            "Rebuild the pak from the disc for the new combat data"
        );
        Ok(data)
    }
    fn load() -> Result<Self> {
        let mut data = Self::parse(&sdk::file("assets/manifest.json").context("Missing converter manifest")?)?;
        let bytes = sdk::file("assets/t5/combat.t5")
            .context("Rebuild the pak with builder v0.6 or later for disc fight data")?;
        let mut combat: book::Combat = postcard::from_bytes(&bytes)?;
        ensure!(
            data.roster.len() == FIGHTERS + data.guests.as_ref().map_or(0, |g| g.tags.len())
                && combat.fighters.len() == data.roster.len()
                && [combat.arenas.len(), combat.solid.len(), combat.props.len()] == [data.stages.len(); 3],
            "Incomplete combat data"
        );
        if let Some(g) = &data.guests {
            let count = g.tags.len();
            ensure!(
                count <= GUESTS && [g.faces.len(), g.names.len(), g.wins.len()] == [count; 3],
                "Incomplete guest fighters"
            );
            data.roster[ROGER].count += usize::from(g.alex.is_some());
        }
        if let Some(index) = &data.force {
            data.land = Some(Arc::new(index.load(&mut combat)?));
        }
        data.combat = Arc::new(combat);
        Ok(data)
    }
    // These positions are unavailable on a fresh USA save. Use the same
    // predicate to draw the grid and to advance either player's cursor.
    fn selectable(&self, slot: usize) -> bool {
        let own = GRID.iter().position(|&id| id == self.fighter_at(slot));
        !self.locked || own.is_none_or(|slot| slot >= COLUMNS && !matches!(slot, 16 | 27))
    }
    fn guest(&self, tag: &str) -> Option<usize> {
        Some(FIGHTERS + self.guests.as_ref()?.tags.iter().position(|t| t == tag)?)
    }
    // The columns of the discs that this pak has.
    fn side(&self, of: &'static [[&'static str; 3]; 2]) -> impl Iterator<Item = [Option<usize>; 3]> {
        of.iter().filter_map(|c| {
            let ids = c.map(|tag| self.guest(tag));
            let mut there = ids.into_iter().flatten();
            let first = there.next()?;
            Some(if there.next().is_some() { ids } else { [None, Some(first), None] })
        })
    }
    // Some places at the sides are empty.
    fn shown(&self, slot: usize) -> bool {
        self.column(slot % self.columns())[slot / self.columns()].is_some()
    }
    fn columns(&self) -> usize {
        COLUMNS + self.side(&LEFT).count() + self.side(&RIGHT).count()
    }
    fn slots(&self) -> usize {
        self.columns() * (GRID.len() / COLUMNS)
    }
    fn column(&self, n: usize) -> [Option<usize>; 3] {
        let left = self.side(&LEFT).count();
        match n.checked_sub(left) {
            None => self.side(&LEFT).nth(n),
            Some(c) if c >= COLUMNS => self.side(&RIGHT).nth(c - COLUMNS),
            Some(c) => return std::array::from_fn(|row| Some(GRID[row * COLUMNS + c])),
        }
        .unwrap_or_default()
    }
    // An empty place leads to the fighter next to it.
    fn fighter_at(&self, slot: usize) -> usize {
        let column = self.column(slot % self.columns());
        column[slot / self.columns()].or(column[1]).or(column[0]).unwrap_or(0)
    }
    fn slot_of(&self, id: usize) -> usize {
        (0..self.slots()).find(|&n| self.fighter_at(n) == id && self.shown(n)).unwrap_or(0)
    }
    fn next_fighter(&self, id: usize, key: Key, delta: isize) -> usize {
        let mut slot = self.slot_of(id);
        let columns = self.columns();
        let rows = GRID.len() / COLUMNS;
        for _ in 0..self.slots() {
            slot = match key {
                Key::Up | Key::Down => cycle(slot / columns, delta, rows) * columns + slot % columns,
                Key::Left | Key::Right => slot / columns * columns + cycle(slot % columns, delta, columns),
                // Team Battle advances through the whole roster in reading order.
                _ => cycle(slot, 1, self.slots()),
            };
            // From the side, every row leads to someone.
            let there = self.shown(slot) || matches!(key, Key::Left | Key::Right);
            if there && self.selectable(slot) {
                return self.fighter_at(slot);
            }
        }
        id
    }
    fn next_stage(&self, mut arena: usize, delta: isize) -> usize {
        for _ in 0..self.stages.len() {
            arena = cycle(arena, delta, self.stages.len());
            if !self.locked || matches!(arena, 0..=7 | 9..=13 | ARENAS..) {
                break;
            }
        }
        arena
    }
    fn items(&self, p: Pick) -> impl Iterator<Item = &Item> {
        let costume = self.model(p).costume;
        self.items.iter().filter(move |i| i.costume == costume)
    }
    fn worn(&self, g: &Session) -> Option<&Item> {
        self.items(g.picks[0]).nth(g.item.checked_sub(1)?)
    }
    // Whose name and portrait to show.
    fn look(&self, p: Pick) -> usize {
        let other = self.guests.as_ref().and_then(|g| g.other.as_ref());
        let own = other.is_some_and(|o| self.roster[p.id].first + p.costume == o.costume);
        if own { OTHER } else { p.id }
    }
    // Whose effects a costume shows.
    fn flair(&self, id: usize, costume: &Costume) -> usize {
        let alex = self.guests.as_ref().and_then(|g| g.alex.as_ref());
        if alex.is_some_and(|a| a.file == costume.file) { ALEX } else { id }
    }
    fn model(&self, p: Pick) -> &Costume {
        let person = &self.roster[p.id];
        match self.guests.as_ref().and_then(|g| g.alex.as_ref()) {
            Some(alex) if p.id == ROGER && p.costume + 1 == person.count => alex,
            _ => &self.fighters[person.first + p.costume],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
struct Pick {
    id: usize,
    costume: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Page {
    Menu,
    Title,
    Options,
    Versus(Mode),
    Select(usize),
    Stage,
    Gallery,
    Within,
    Prologue(usize),
    Dialogue(story::Moment),
    Ending,
    Battle,
    Party,
    Network,
    Melee,
    Force,
    Continue,
    GameOver,
    Rankings,
    Clear,
}
struct Session {
    party: party::Party,
    // The controls are on the screen. Name the pad's buttons in the hints.
    touch: bool,
    within: within::Run,
    // What the menu row of Devil Within starts.
    entry: within::Entry,
    story: Option<story::Run>,
    arcade: arcade::Arcade,
    page: Page,
    cursor: usize,
    difficulty: usize,
    pending_level: usize,
    elapsed: u32,
    remaining: u8,
    vs_streak: Option<(usize, u16)>,
    controls: [fight::ranked::Settings; 2],
    team: [usize; 2],
    team_picks: [[Pick; 3]; 2],
    team_slot: usize,
    solo: bool,
    unavailable: bool,
    picks: [Pick; 2],
    arena: usize,
    bout: usize,
    game: Option<Fight>,
    time: u32,
    // Of the next fight. The styles of Mokujin come from it.
    luck: u32,
    clip: usize,
    item: usize,
    paused: bool,
    yaw: f32,
    zoom: f32,
    track: Option<usize>,
    name_ticks: u8,
    // The picture still lacks a model.
    loading: bool,
}
fn cycle(n: usize, delta: isize, len: usize) -> usize {
    (n as isize + delta).rem_euclid(len as isize) as usize
}
impl Default for Session {
    fn default() -> Self {
        Self {
            party: Default::default(),
            touch: false,
            within: Default::default(),
            entry: Default::default(),
            story: None,
            arcade: Default::default(),
            page: Page::Menu,
            cursor: 0,
            difficulty: 1,
            pending_level: 1,
            elapsed: 0,
            remaining: fight::LIFE,
            vs_streak: None,
            controls: [fight::ranked::Settings::new(1); 2],
            team: [0; 2],
            team_picks: [[Pick::default(); 3]; 2],
            team_slot: 0,
            solo: false,
            unavailable: false,
            picks: [Pick { id: 10, costume: 0 }, Pick { id: 16, costume: 0 }],
            arena: 0,
            bout: 0,
            game: None,
            time: 0,
            luck: 0,
            clip: 0,
            item: 0,
            paused: false,
            yaw: 0.34,
            zoom: 4.65,
            track: None,
            name_ticks: 0,
            loading: false,
        }
    }
}
// Disc IDs, including the alternate takes and stage-specific loops.
const TRACK: [usize; ARENAS] = [32, 33, 34, 35, 36, 37, 38, 39, 40, 41, 43, 44, 45, 46, 48, 49, 49, 30];

impl Session {
    fn next_vs_streak(&self, side: usize) -> (usize, u16) {
        let previous = self.vs_streak.filter(|&(winner, _)| winner == side).map_or(0, |(_, count)| count);
        (side, previous.saturating_add(1))
    }

    fn go(&mut self, page: Page) {
        self.stop_narration();
        if matches!(page, Page::Menu | Page::Title) {
            self.story = None;
            self.vs_streak = None;
        }
        self.page = page;
        self.time = 0;
        self.paused = false;
        if !matches!(page, Page::Battle | Page::Continue | Page::GameOver | Page::Dialogue(_)) {
            self.game = None;
            sdk::share_keyboard(false);
        }
        if !matches!(page, Page::Party | Page::Network | Page::Melee | Page::Battle | Page::Within | Page::Force) {
            self.close_party();
        }
        sdk::duck(false);
        sdk::release_keys();
    }
    // Somebody lost the round by a knockout. Both at once, or the end of the
    // time, leave the song running, as on the Tekken 4 disc.
    fn knockout(&self) -> bool {
        let over = |f: &Fight| matches!(f.phase, fight::Phase::Result(_));
        if self.page == Page::Melee {
            return self.party.melee.as_ref().is_some_and(|m| over(&m.f) && m.f.time != 0 && m.winner().is_some());
        }
        let ended = |f: &Fight| over(f) && f.players.iter().filter(|p| p.hp == 0).count() == 1;
        self.page == Page::Battle && self.game.as_ref().is_some_and(ended)
    }
    fn music(&mut self, data: &Catalog) {
        const BORROWED: usize = 1000;
        const FORCED: usize = 2000;
        const FINISH: usize = 3000;
        const ROOMS: usize = 4000;
        let id = match self.page {
            Page::Menu | Page::Title | Page::Options => 60,
            Page::Party if matches!(self.party.lineup.step, lineup::Step::Mode | lineup::Step::Crew) => 60,
            Page::Party | Page::Network => 30,
            Page::Force => match &self.party.assault {
                Some(r) => match r.scene {
                    Moment::Continue => 62,
                    Moment::Over => 63,
                    Moment::Clear | Moment::Won => 64,
                    _ if r.seats[BOSS].present => FORCED + STAGES,
                    _ => FORCED + r.stage,
                },
                None => 60,
            },
            Page::Select(_) | Page::Stage | Page::Versus(_) => 30,
            Page::Continue => 62,
            Page::GameOver => 63,
            Page::Within => {
                let songs = data.within.as_ref().map(|a| &a.music);
                let id = self.within.song.as_ref().and_then(|s| songs?.keys().position(|k| k == s));
                match id {
                    Some(id) => ROOMS + id,
                    None => {
                        if self.track.take().is_some() {
                            sdk::music_file(None);
                        }
                        return;
                    }
                }
            }
            Page::Rankings | Page::Prologue(_) | Page::Dialogue(_) => {
                if self.track.take().is_some() {
                    sdk::music_file(None);
                }
                return;
            }
            Page::Ending => {
                if let Some(movie) = self.ending(data) {
                    let track = 100 + movie.hero;
                    if self.track != Some(track) {
                        self.track = Some(track);
                        sdk::music_file(Some(MusicFile {
                            path: &format!("assets/{}", movie.audio.file),
                            gain: 0.8,
                            looped: false,
                            start: 0.,
                            loop_at: 0.,
                        }));
                    }
                }
                return;
            }
            Page::Clear => 64,
            _ => match TRACK.get(self.arena) {
                Some(&id) => id,
                // The songs of borrowed arenas are not in the list.
                None if self.knockout() && data.stages.get(self.arena).is_some_and(|s| s.finish.is_some()) => {
                    FINISH + self.arena
                }
                None => BORROWED + self.arena,
            },
        };
        if self.track == Some(id) {
            return;
        }
        self.track = Some(id);
        if let Some(tune) =
            id.checked_sub(ROOMS).and_then(|n| data.within.as_ref().and_then(|a| a.music.values().nth(n)))
        {
            sdk::music_file(Some(MusicFile {
                path: &format!("assets/{}", tune.file),
                gain: 0.45,
                looped: true,
                start: 0.,
                loop_at: tune.loop_start.unwrap_or_default(),
            }));
            return;
        }
        let end = id.checked_sub(FINISH).and_then(|n| data.stages.get(n)?.finish.as_ref());
        if let Some(file) = end {
            sdk::music_file(Some(MusicFile {
                path: &format!("assets/{file}"),
                gain: 0.45,
                looped: false,
                start: 0.,
                loop_at: 0.,
            }));
            return;
        }
        if let (Some(k), Some(force)) = (id.checked_sub(FORCED), &data.force) {
            let tune = force.stages.get(k).map_or(&force.boss_music, |s| &s.music);
            match tune {
                Some(t) => sdk::music_file(Some(MusicFile {
                    path: &format!("assets/{}", t.file),
                    gain: 0.45,
                    looped: true,
                    start: 0.,
                    loop_at: t.loop_start.unwrap_or_default(),
                })),
                None => sdk::music_file(None),
            }
            return;
        }
        if let Some(stage) = id.checked_sub(BORROWED).and_then(|n| data.stages.get(n)) {
            // Without its own music the arena plays that of the last one.
            let file = stage.music.as_ref().or(data.music.iter().find(|s| s.id == 30).map(|s| &s.file));
            if let Some(file) = file {
                sdk::music_file(Some(MusicFile {
                    path: &format!("assets/{file}"),
                    gain: 0.45,
                    looped: true,
                    start: 0.,
                    loop_at: stage.loop_start.filter(|_| stage.music.is_some()).unwrap_or_default(),
                }));
            }
            return;
        }
        if let Some(song) = data.music.iter().find(|song| song.id == id) {
            sdk::music_file(Some(MusicFile {
                path: &format!("assets/{}", song.file),
                gain: 0.45,
                looped: id != 63,
                start: 0.,
                loop_at: song.loop_start.unwrap_or_default(),
            }));
        } else {
            sdk::music_file(None);
        }
    }
    fn start(&mut self, data: &Catalog, mode: Mode) {
        self.prepare(data, mode);
        self.begin(data, mode, false);
    }
    fn versus(&mut self, data: &Catalog, mode: Mode) {
        self.prepare(data, mode);
        self.go(Page::Versus(mode));
        self.luck = sdk::random() as u32;
    }
    fn prepare(&mut self, data: &Catalog, mode: Mode) {
        if mode == Mode::Arcade && self.ranked() {
            self.prepare_arcade(data);
        } else if mode == Mode::Arcade && self.story.is_some() {
            self.story_opponent();
        } else if mode == Mode::Arcade {
            let hero = self.picks[0].id;
            let last = data.roster.len() - 1;
            let boss = if hero == JINPACHI { JINPACHI - 1 } else { JINPACHI };
            let id = if self.bout == LADDER - 1 {
                boss
            } else {
                (1..=last)
                    .map(|i| (hero + 5 * i) % data.roster.len())
                    .filter(|&i| i != boss)
                    .nth(self.bout % (last - 1))
                    .unwrap_or(boss)
            };
            self.picks[1] = Pick { id, costume: 0 };
            self.arena = if self.bout == LADDER - 1 { 14 } else { (hero + self.bout * 3) % 14 };
        }
        if self.picks[0] == self.picks[1] {
            let p = &mut self.picks[1];
            p.costume = (p.costume + 1) % data.roster[p.id].count;
        }
    }
    fn begin(&mut self, data: &Catalog, mode: Mode, entrances: bool) {
        let mut fight = Fight::new(mode, self.picks.map(|p| p.id), data.combat.clone(), self.arena);
        // The VS screen has drawn the styles and loaded their motions.
        if !matches!(self.page, Page::Versus(_)) {
            self.luck = sdk::random() as u32;
        }
        fight.draw(self.luck);
        fight.difficulty = self.difficulty as u8;
        fight.controls = self.controls;
        let arcade = self.ranked() && mode == Mode::Arcade;
        if arcade || self.story.is_some() {
            fight.enable_arcade(self.story.as_ref().map_or(self.arcade.settings, |s| s.settings));
            fight.set_opponent(if arcade { self.arcade.rank } else { 0 });
            if let Some(r) = &mut fight.ranked {
                r.story = self.story.is_some();
                if r.story {
                    let stage = &data.arcade.story[self.picks[0].id].stages[self.bout];
                    r.scripted =
                        [story::Moment::Win, story::Moment::Loss].map(|m| !stage.performances[m as usize].is_empty());
                }
            }
        }
        if mode != Mode::Practice {
            fight.poses = self.picks.map(|p| data.arcade.poses(p.id, self.bout));
        }
        if mode == Mode::Arcade && self.cursor == 5 {
            fight.players[0].hp = self.remaining;
            fight.goal = 1;
        }
        if mode == Mode::Versus && self.cursor == 4 {
            fight.goal = 1;
        }
        if entrances && mode != Mode::Practice {
            let second = arcade && self.bout != 0 && !self.arcade.retry;
            fight.phase = fight::Phase::Intro(if second { fight.intro_span(0) } else { 0 });
        }
        self.arcade.retry = false;
        self.name_ticks = 0;
        audio::speech(data, &fight);
        self.game = Some(fight);
        sdk::share_keyboard(mode == Mode::Versus);
        self.go(Page::Battle);
    }
    // Who sits where in the current match.
    fn seated(&self) -> Vec<Pick> {
        let party = self.party.link.as_ref().map_or(self.party.picks, |l| l.setup.picks);
        match self.page {
            Page::Force => self.party.order.iter().map(|&seat| party[seat]).collect(),
            Page::Melee => party.to_vec(),
            _ if self.party.link.is_some() => party.to_vec(),
            _ => self.picks.to_vec(),
        }
    }
    fn tick(&mut self, data: &Catalog, input: &Input) {
        audio::wear(data, &self.seated());
        if matches!(self.page, Page::Party | Page::Network) {
            self.party_tick(data, input);
        } else if matches!(self.page, Page::Battle | Page::Melee | Page::Within | Page::Force)
            && self.online_tick(data, input)
        {
        } else if self.page == Page::Force {
            self.force_tick(data, input);
        } else if self.page == Page::Melee {
            self.melee_tick(data, input);
        } else if self.page == Page::Within {
            self.within_tick(input);
        } else if matches!(self.page, Page::Continue | Page::GameOver | Page::Rankings) {
            self.continue_tick(input);
        } else if matches!(self.page, Page::Prologue(_) | Page::Dialogue(_) | Page::Ending) {
            self.story_tick(data, input);
        } else if let Some(f) = self.game.as_mut() {
            let was = f.paused;
            let list = f.list.is_some();
            let playing = !f.paused && f.phase == fight::Phase::Play;
            let event = audio::tick(f, input);
            if was && f.ranked.is_none() {
                self.controls = f.controls;
            }
            if !was && !f.paused && event == Event::None {
                audio::speech(data, f);
            }
            if playing && !f.paused && !input.blurred && event != Event::Leave {
                self.elapsed = self.elapsed.saturating_add(1);
            }
            if was != f.paused || list != f.list.is_some() {
                sdk::duck(f.paused);
                sdk::release_keys();
            }
            match event {
                Event::Finish(i) if self.cursor == 1 && f.ranked.is_some() && f.finished() => {
                    self.arcade.finish(self.picks[0].id, self.picks[1].id, i == 0);
                }
                Event::Leave => self.go(Page::Menu),
                Event::Select => self.go(Page::Select(0)),
                Event::Continue => {
                    let mode = f.mode;
                    let victor = usize::from(f.wins[1] >= f.goal);
                    if let (Some(run), Some(state)) = (&mut self.story, &f.ranked) {
                        run.settings = state.settings;
                        self.story_scene(data, if victor == 0 { story::Moment::Win } else { story::Moment::Loss });
                    } else if let Some(state) = &f.ranked {
                        self.arcade.settings = state.settings;
                        let choice = state.choice;
                        self.advance_arcade(data, victor == 0, choice);
                    } else if self.cursor == 4 && mode == Mode::Versus {
                        let loser = 1 - victor;
                        self.team[loser] += 1;
                        if self.team[loser] >= 3 {
                            self.go(Page::Clear);
                        } else {
                            self.picks[loser] = self.team_picks[loser][self.team[loser]];
                            self.versus(data, mode);
                        }
                    } else if mode == Mode::Arcade {
                        if victor == 0 {
                            self.bout += 1;
                            if self.cursor == 5 {
                                self.remaining = f.players[0].hp.saturating_add(28).min(fight::LIFE);
                            }
                        } else if self.cursor == 5 || self.cursor == 2 {
                            if self.cursor == 5 {
                                self.arcade.score(arcade::Table::Survival, self.picks[0].id, self.bout as u32);
                            }
                            self.go(Page::Clear);
                            return;
                        }
                        if self.bout >= LADDER && self.cursor != 5 {
                            if self.cursor == 2 {
                                self.arcade.score(arcade::Table::Time, self.picks[0].id, self.elapsed);
                            }
                            self.go(Page::Clear)
                        } else {
                            self.versus(data, mode);
                        }
                    } else {
                        if mode == Mode::Versus && self.cursor == 3 {
                            self.vs_streak = Some(self.next_vs_streak(victor));
                        }
                        self.start(data, mode);
                    }
                }
                _ => {}
            }
        } else {
            if self.page == Page::Gallery {
                let held = |b| f32::from(u8::from(input.pads.iter().any(|p| p & b != 0)));
                self.yaw += (held(button::RIGHT) - held(button::LEFT)) * 0.045;
                self.zoom = (self.zoom + (held(button::DOWN) - held(button::UP)) * 0.06).clamp(1.6, 9.);
                if input.blurred {
                    self.paused = true;
                }
            }
            if !self.paused {
                self.time = self.time.wrapping_add(1);
            }
            self.menu_audio();
            let limit = match self.page {
                Page::Select(0) => 30,
                Page::Select(_) => 20,
                Page::Stage => 10,
                _ => 0,
            };
            if limit > 0 && self.time >= limit * 60 {
                self.time = 0;
                self.press(data, Key::Start, false);
            } else if let Page::Versus(mode) = self.page
                && self.time >= self.versus_lead() + self.versus_duration()
            {
                if self.story.is_some() && !self.arcade.retry {
                    self.story_scene(data, story::Moment::Before);
                } else {
                    self.begin(data, mode, true);
                }
            } else if let Some(&(_, key)) = input.keys.first() {
                self.press(data, key, input.pads[0] & button::TAG != 0);
            }
        }
        self.music(data);
    }
    fn press_inner(&mut self, data: &Catalog, key: Key, select: bool) {
        let delta = if matches!(key, Key::Up | Key::Left | Key::Button(0)) { -1 } else { 1 };
        let confirm = matches!(key, Key::Start | Key::Button(_));
        match self.page {
            Page::Title => match key {
                Key::Back => sdk::exit(""),
                _ if confirm => self.go(Page::Menu),
                _ => {}
            },
            Page::Options => match key {
                Key::Up | Key::Down | Key::Left | Key::Right => {
                    self.pending_level = cycle(self.pending_level, delta, DIFFICULTIES.len())
                }
                Key::Back | Key::Button(0 | 1) => {
                    self.pending_level = self.difficulty;
                    self.go(Page::Menu);
                }
                Key::Start | Key::Button(_) => {
                    self.difficulty = self.pending_level;
                    sdk::save(LEVEL_SAVE, &[self.difficulty as u8]);
                    self.go(Page::Menu);
                }
            },
            Page::Menu => match key {
                Key::Up | Key::Down => {
                    self.entry = Default::default();
                    let row = ROWS.iter().position(|&r| r == self.cursor).unwrap_or(0);
                    self.cursor = ROWS[cycle(row, delta, ROWS.len())];
                    self.unavailable = false;
                }
                Key::Left | Key::Right if self.cursor == 7 => {
                    if let Some(assets) = &data.within {
                        self.choose_entry(assets, delta);
                        self.unavailable = false;
                    }
                }
                Key::Left | Key::Right if self.cursor == FORCE && data.force.is_some() => {
                    self.party.players = cycle(self.party.players - 1, delta, HEROES) + 1;
                }
                Key::Left | Key::Right if self.cursor == 3 => self.solo = !self.solo,
                Key::Back => {
                    self.go(Page::Title);
                }
                Key::Start | Key::Button(2 | 3) if self.cursor == EXIT_GAME => sdk::exit(""),
                Key::Button(_) if self.cursor == EXIT_GAME => {}
                Key::Button(2 | 3) if self.cursor == 0 && select => {
                    self.bout = 0;
                    self.arena = 0;
                    self.picks = Session::default().picks;
                    self.start(data, if key == Key::Button(2) { Mode::Demo } else { Mode::Solo });
                }
                _ if confirm => {
                    self.bout = 0;
                    self.arena = FIRST_STAGE;
                    self.elapsed = 0;
                    if self.ranked() {
                        self.arcade.start(self.difficulty);
                    }
                    self.remaining = fight::LIFE;
                    self.team = [0; 2];
                    self.team_slot = 0;
                    match self.cursor {
                        7 if data.within.is_some() && self.entry == within::Entry::Group => {
                            (self.party.raid, self.party.force) = (true, false);
                            self.open_party(Page::Party);
                        }
                        7 if data.within.is_some() => {
                            let ready = data.within.as_ref().is_some_and(|a| self.enter_within(a, within::ALONE));
                            if ready {
                                self.go(Page::Within);
                            } else {
                                self.unavailable = true;
                            }
                        }
                        FORCE if data.land.is_some() => {
                            self.party.force = true;
                            self.open_party(Page::Party);
                        }
                        7 | 8 | FORCE => self.unavailable = true,
                        10 => self.go(Page::Options),
                        FOUR_PLAYERS => {
                            (self.party.raid, self.party.force) = (false, false);
                            self.open_party(Page::Party);
                        }
                        NETWORK => self.open_party(Page::Network),
                        _ => {
                            self.picks = [Pick { id: 30, costume: 0 }, Pick { id: 26, costume: 0 }];
                            self.go(Page::Select(0));
                        }
                    }
                }
                _ => {}
            },
            Page::Select(side) => {
                let p = &mut self.picks[side];
                match key {
                    Key::Up | Key::Down | Key::Left | Key::Right => {
                        p.id = data.next_fighter(p.id, key, delta);
                        p.costume = 0;
                    }
                    Key::Button(0 | 1) => p.costume = cycle(p.costume, delta, data.roster[p.id].count),
                    Key::Back => {
                        self.team_slot = 0;
                        self.go(if side == 0 { Page::Menu } else { Page::Select(0) })
                    }
                    _ if confirm => {
                        // Cross stands for the second costume, unless another is chosen.
                        if key == Key::Button(2) && p.costume == 0 && data.roster[p.id].count > 1 {
                            p.costume = 1;
                        }
                        if self.cursor == 9 {
                            let c = data.model(*p);
                            self.clip = c.clips.iter().position(|(n, _)| *n == c.stance).unwrap_or(0);
                            self.item = 0;
                            self.go(Page::Gallery);
                        } else if self.cursor == 0 && data.arcade.story.get(p.id).is_some() {
                            self.start_story(data);
                        } else if matches!(self.cursor, 0..=2 | 5) {
                            self.versus(data, Mode::Arcade);
                        } else {
                            if self.cursor == 4 {
                                self.team_picks[side][self.team_slot] = *p;
                                self.team_slot += 1;
                                self.time = 0;
                                if self.team_slot < 3 {
                                    p.id = data.next_fighter(p.id, key, 1);
                                    p.costume = 0;
                                    return;
                                }
                                self.team_slot = 0;
                                *p = self.team_picks[side][0];
                            }
                            if side == 0 {
                                if self.cursor == 6 {
                                    self.picks[1] = Pick { id: p.id, costume: 0 };
                                }
                                self.go(Page::Select(1));
                            } else {
                                self.go(Page::Stage);
                            }
                        }
                    }
                    _ => {}
                }
            }
            Page::Stage => match key {
                Key::Left | Key::Right | Key::Up | Key::Down => self.arena = data.next_stage(self.arena, delta),
                Key::Back => self.go(Page::Select(1)),
                _ if confirm => self.versus(
                    data,
                    match self.cursor {
                        6 => Mode::Practice,
                        3 if self.solo => Mode::Solo,
                        _ => Mode::Versus,
                    },
                ),
                _ => {}
            },
            Page::Prologue(_) | Page::Dialogue(_) | Page::Ending => {}
            Page::Versus(mode) => match key {
                Key::Back => self.go(Page::Menu),
                _ if confirm && self.story.is_some() && !self.arcade.retry => {
                    self.story_scene(data, story::Moment::Before)
                }
                _ if confirm => self.begin(data, mode, matches!(mode, Mode::Versus | Mode::Solo)),
                _ => {}
            },
            Page::Gallery => match key {
                Key::Back | Key::Start => self.go(Page::Select(0)),
                Key::Button(0 | 1) => {
                    let stride = if self.paused { 10 } else { 1 };
                    self.clip = cycle(self.clip, delta * stride, data.model(self.picks[0]).clips.len());
                    self.time = 0;
                }
                Key::Button(2) => self.paused = !self.paused,
                Key::Button(3) if self.paused => self.item = cycle(self.item, 1, 1 + data.items(self.picks[0]).count()),
                Key::Button(3) => self.arena = data.next_stage(self.arena, 1),
                _ => {}
            },
            Page::Clear => self.go(Page::Menu),
            Page::Within
            | Page::Battle
            | Page::Party
            | Page::Network
            | Page::Melee
            | Page::Force
            | Page::Continue
            | Page::GameOver
            | Page::Rankings => {}
        }
    }
}

// The menus take the same buttons as the fights, so the on-screen pad never
// rests. Its two spare corners hold the shortcuts that need a shoulder button:
// R1 is the H key: it records and locks on. R2 guards and changes the target.
fn touch_pad() {
    // Bits follow the engine's order of pad buttons.
    const R1: u16 = 1 << 5;
    const R2: u16 = 1 << 7;
    let button = |place, label: &str, buttons| sdk::TouchButton { place, label: label.into(), buttons };
    sdk::touch_pad(vec![button(sdk::TouchPlace::TopRight, "R1", R1), button(sdk::TouchPlace::BottomLeft, "R2", R2)]);
}

struct Player {
    data: Catalog,
    session: Session,
    view: view::View,
    picture: Option<String>,
    // The arena card of another disc in the texture slot.
    card: Option<String>,
    // The meters of Tekken Force are loaded.
    meters: bool,
    movie: Option<Box<ending::Player>>,
    // The versus screen is loading the fight.
    staging: bool,
    ambience: ambience::Ambience,
}
impl Player {
    fn tick(&mut self, input: &Input) -> Result<()> {
        self.session.tick(&self.data, input);
        let g = &self.session;
        let f = match g.page {
            Page::Battle => g.game.as_ref(),
            Page::Melee => g.party.melee.as_ref().map(|m| &m.f),
            _ => None,
        };
        // The sounds wait for the first picture of the arena.
        let here = f.and_then(|f| {
            let stage = self.data.stages.get(f.arena)?;
            Some((f, stage, self.view.lens(&stage.file)?))
        });
        let Some((f, stage, (eye, forward))) = here else { return self.ambience.enter("", &[]) };
        self.ambience.enter(&stage.file, &stage.sounds)?;
        let life = |f: &Fight| f.players.map(|p| p.hp).to_vec();
        let life = g
            .party
            .melee
            .as_ref()
            .filter(|_| g.page == Page::Melee)
            .map_or_else(|| life(f), |m| m.seats.iter().map(|s| s.player.hp).collect());
        let cheers = self.ambience.cheers(life.into_iter(), f.phase);
        let place = |name: &str| self.view.place(name);
        let ears = ambience::Ears { eye, forward, place: &place, replay: f.playback.is_some() };
        self.ambience.tick(&ears, cheers);
        Ok(())
    }
    fn open() -> Result<Self> {
        let data = Catalog::load()?;
        view::portraits(&data)?;
        let mut session = Session { touch: sdk::preferences().touch, ..Session::default() };
        touch_pad();
        session.arcade.load(data.roster.len());
        if let Some([level]) = sdk::saved(LEVEL_SAVE).as_deref()
            && usize::from(*level) < DIFFICULTIES.len()
        {
            session.difficulty = usize::from(*level);
            session.pending_level = session.difficulty;
            session.go(Page::Menu);
        } else {
            session.go(Page::Options);
        }
        session.music(&data);
        Ok(Self {
            data,
            session,
            view: Default::default(),
            picture: None,
            card: None,
            meters: false,
            movie: None,
            staging: false,
            ambience: Default::default(),
        })
    }
    fn draw(&mut self, size: [f32; 2]) -> Result<()> {
        let g = &self.session;
        if g.page == Page::Ending {
            let film = g.ending(&self.data).context("missing ending")?;
            if self.movie.as_ref().is_none_or(|p| p.hero != film.hero || p.time > g.time) {
                self.view = Default::default();
                sdk::scene::show(None);
                self.movie = Some(Box::new(ending::Player::new(film)));
            }
            return self.movie.as_mut().context("missing player")?.draw(film, g.time, size);
        }
        self.movie = None;
        if let Some(card) = g.card(&self.data)
            && self.picture.as_ref() != Some(&card.picture.file)
        {
            view::picture(crate::ui::STORY, &card.picture.file)?;
            self.picture = Some(card.picture.file.clone());
        }
        if let Some(arena) = g.stage_card()
            && let Some(file) = &self.data.stages[arena].picture
            && self.card.as_ref() != Some(file)
        {
            view::picture(crate::ui::CARD, file)?;
            self.card = Some(file.clone());
        }
        if let (Some(r), Some(force)) = (g.raid(), &self.data.force) {
            if !std::mem::replace(&mut self.meters, true) {
                for (i, file) in force.hud.iter().chain([&force.digits]).enumerate() {
                    view::picture(crate::ui::FORCE + i as u32, file)?;
                }
            }
            if let Some(card) = &force.stages[r.stage].card
                && self.card.as_ref() != Some(card)
            {
                view::picture(crate::ui::CARD, card)?;
                self.card = Some(card.clone());
            }
            self.staging = false;
            let ready = self.view.prepare(&self.data, g)?;
            if ready && view::raid_shows(r) {
                self.view.draw(&self.data, g, size[0] / size[1].max(1.))?;
            } else {
                sdk::scene::show(None);
            }
            sdk::draw(ui::draw(&self.data, g, size));
            self.session.loading = !ready;
            return Ok(());
        }
        if g.performance(&self.data).is_some()
            || g.page == Page::Melee
            || g.game.is_some() && !matches!(g.page, Page::Dialogue(_))
            || matches!(g.page, Page::Within | Page::Gallery | Page::Rankings)
        {
            self.staging = false;
            if !self.view.prepare(&self.data, g)? {
                sdk::scene::show(None);
                sdk::draw(vec![sdk::Draw::Rect { at: [0., 0., size[0], size[1]], round: 0., color: [0, 0, 0, 255] }]);
                self.session.loading = g.page == Page::Within;
                return Ok(());
            }
            self.view.draw(&self.data, g, size[0] / size[1].max(1.))?;
            sdk::draw(ui::draw(&self.data, g, size));
            self.session.loading = false;
            return Ok(());
        } else {
            // Show the versus screen once, then load behind it.
            if std::mem::replace(&mut self.staging, matches!(g.page, Page::Versus(_)) || g.party.set(g.page))
                && self.staging
            {
                self.view.prepare(&self.data, g)?;
            } else {
                self.view = Default::default();
            }
            sdk::scene::show(None);
        }
        sdk::draw(ui::draw(&self.data, g, size));
        Ok(())
    }
}
struct App(Option<Player>);
impl Game for App {
    fn new() -> Self {
        match Player::open() {
            Ok(g) => Self(Some(g)),
            Err(e) => {
                sdk::exit(&format!("Tekken 5: {e:#}"));
                Self(None)
            }
        }
    }
    fn tick(&mut self, input: &Input) {
        if let Some(p) = &mut self.0
            && let Err(e) = p.tick(input)
        {
            sdk::exit(&format!("Tekken 5: {e:#}"));
            self.0 = None;
        }
    }
    fn draw(&mut self, size: [f32; 2]) {
        if let Some(p) = &mut self.0
            && let Err(e) = p.draw(size)
        {
            sdk::exit(&format!("Tekken 5: {e:#}"));
            self.0 = None;
        }
    }
}
#[cfg(feature = "game")]
sdk::game!(App);

#[cfg(test)]
mod raid_bot;
#[cfg(test)]
mod raid_tests;
#[cfg(test)]
mod tests;
