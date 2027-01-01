//! Arcade Battle. The CPU's player name is indexed by fighter and rank.
//! A continue preserves the stage, opponent and total time.
use super::*;
use fight::ranked::Settings;

const SAVE: &str = "arcade";
const RANKS: usize = 26;
// The USA countdown shows 9 through 1, 110 ticks per digit.
pub const COUNTDOWN: u32 = 110;
pub const CONTINUE_TICKS: u32 = 9 * COUNTDOWN;
pub const GAME_OVER: u32 = 182;
pub const EXIT: usize = 3;
pub const TABLE_TICKS: u32 = 780;
pub const RANKING_TICKS: u32 = 3 * TABLE_TICKS;
const SCORES: &str = "scores";
const MAX_TIME: u32 = 99 * 3600;
// Order of the stock Time Attack and Greatest Survivors tables in
// a fresh USA profile. Usage sorts by games played, breaking ties by ID.
const DEFAULTS: [usize; 20] = [0, 1, 2, 3, 4, 5, 6, 7, 8, 10, 11, 14, 16, 17, 18, 19, 21, 26, 30, 31];

/// The fighters of this game and the guests of another disc.
pub const SEATS: usize = FIGHTERS + crate::GUESTS;

#[derive(Default, Deserialize, serde::Serialize)]
struct Scores {
    times: Vec<(usize, u32)>,
    streaks: Vec<(usize, u32)>,
}
impl Scores {
    fn valid(&self) -> bool {
        self.times.len() <= 20
            && self.streaks.len() <= 20
            && self.times.iter().all(|&(id, t)| id < SEATS && (1..MAX_TIME).contains(&t))
            && self.streaks.iter().all(|&(id, n)| id < SEATS && n > 7)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Table {
    Time,
    Survival,
    Usage,
}
impl Table {
    pub fn at(t: u32) -> Self {
        match t / TABLE_TICKS {
            0 => Self::Time,
            1 => Self::Survival,
            _ => Self::Usage,
        }
    }
}

#[derive(Default, Deserialize)]
pub struct Labels {
    #[serde(default)]
    pub story: Vec<crate::script::Route>,
    #[serde(default)]
    pub endings: Vec<crate::script::Ending>,
    pub ranks: Vec<String>,
    pub names: Vec<String>,
    #[serde(default)]
    colors: Vec<[u8; 6]>,
    #[serde(default)]
    palettes: Vec<Option<Line>>,
    #[serde(default)]
    pub subtitles: std::collections::BTreeMap<u16, String>,
    #[serde(default)]
    pub speech: Vec<Vec<Line>>,
    #[serde(default)]
    pub scenes: Vec<Scenes>,
}

#[derive(Deserialize)]
pub struct Line {
    pub file: String,
}

#[derive(Clone, Default, Deserialize)]
pub struct Clip {
    pub partner: Option<Partner>,
    #[serde(default)]
    pub tracks: [Option<u16>; 4],
    pub slot: u16,
    pub frames: u16,
    pub text: Vec<(u16, u16, u16)>,
    pub voice: Vec<(u16, usize)>,
    #[serde(default)]
    pub cues: Vec<(u16, book::Cue)>,
    #[serde(default)]
    pub flashes: Vec<book::Flash>,
    /// When a laser begins and when it is let go.
    #[serde(default)]
    pub beam: Option<[u16; 2]>,
}
#[derive(Clone, Deserialize)]
pub struct Partner {
    pub slot: u16,
    pub file: String,
    pub tracks: [Option<u16>; 4],
    #[serde(default)]
    pub flashes: Vec<book::Flash>,
}
#[derive(Deserialize, Default)]
pub struct Scenes {
    pub acting: Option<Line>,
    pub intro: Vec<Clip>,
    pub victory: Vec<Clip>,
    pub round: Option<u16>,
    pub fall: Option<(u16, u16)>,
    pub loss: Option<u16>,
    pub defeated: Option<u16>,
}

#[derive(Default, Clone)]
pub struct Poses {
    pub intro: Option<Clip>,
    pub victory: Option<Clip>,
    pub round: Option<u16>,
    pub fall: Option<(u16, u16)>,
    pub loss: Option<u16>,
    pub defeated: Option<u16>,
}
impl Labels {
    pub fn poses(&self, id: usize, stage: usize) -> Poses {
        let Some(s) = self.scenes.get(id) else { return Poses::default() };
        let pick = |clips: &[Clip]| {
            // The first recorded Raven match uses start D and win D.
            let first = if id == 30 { 3 } else { 0 };
            clips.get((first + stage) % clips.len().max(1)).cloned()
        };
        Poses {
            intro: pick(&s.intro),
            victory: pick(&s.victory),
            round: s.round,
            fall: s.fall,
            loss: s.loss,
            defeated: s.defeated,
        }
    }

    pub fn rank(&self, index: u8) -> &str {
        self.ranks.get(usize::from(index)).map_or("Beginner", String::as_str)
    }

    fn opponent(id: usize, rank: u8) -> usize {
        // The two alternate characters share their main fighter's slot.
        let row = match id {
            9 => 8,
            13 => 11,
            _ => id - usize::from(id > 9) - usize::from(id > 13),
        };
        row * RANKS + usize::from(rank)
    }
    pub fn name(&self, id: usize, rank: u8) -> Option<&str> {
        self.names.get(Self::opponent(id, rank)).filter(|_| id < FIGHTERS).map(String::as_str)
    }
    pub fn outfit(&self, pick: Pick, rank: u8, model: usize) -> Option<([u8; 3], &str)> {
        if pick.id >= FIGHTERS {
            return None;
        }
        let group = self.colors.get(Self::opponent(pick.id, rank))?;
        let file = &self.palettes.get(model)?.as_ref()?.file;
        let shades = group.as_chunks::<3>().0.get(pick.costume)?;
        Some((*shades, file))
    }
}

#[derive(Default, Clone, Copy, Deserialize, serde::Serialize)]
pub struct Record {
    pub rank: u8,
    points: i8,
    wins: u32,
    losses: u32,
}
impl Record {
    // Approximate the rank thresholds until the disc's scoring logic
    // is understood. A promotion or demotion needs a deciding battle.
    pub fn risk(self) -> i8 {
        match self.points {
            2 if self.rank < 25 => 1,
            -2 if self.rank >= 10 => -1,
            _ => 0,
        }
    }

    fn result(&mut self, win: bool) {
        if win {
            self.wins = self.wins.saturating_add(1);
        } else {
            self.losses = self.losses.saturating_add(1);
        }
        let sign = if win { 1 } else { -1 };
        if self.risk() == sign {
            self.rank = self.rank.saturating_add_signed(sign);
            self.points = 0;
        } else {
            self.points = (self.points + sign).clamp(if self.rank < 10 { 0 } else { -2 }, 2);
        }
    }
}

#[derive(Clone, Copy, Default)]
pub struct Opponent {
    pub id: usize,
    pub rank: u8,
}

pub struct Arcade {
    pub records: [Record; SEATS],
    // The fighters of this pak.
    count: usize,
    pub settings: Settings,
    pub rank: u8,
    pub risk: i8,
    pub retry: bool,
    pub choices: [Opponent; 3],
    pub award: u32,
    scores: Scores,
    gold: u32,
    seed: u32,
}

impl Default for Arcade {
    fn default() -> Self {
        Self {
            records: [Record::default(); SEATS],
            count: FIGHTERS,
            settings: Settings::new(1),
            rank: 0,
            risk: 0,
            retry: false,
            choices: Default::default(),
            award: 0,
            scores: Scores::default(),
            gold: 0,
            seed: 0,
        }
    }
}

impl Arcade {
    pub fn load(&mut self, count: usize) {
        self.count = count;
        if let Some(bytes) = sdk::saved(SAVE)
            && let Ok((1, gold, records)) = serde_json::from_slice::<(u8, u32, Vec<Record>)>(&bytes)
            && (FIGHTERS..=SEATS).contains(&records.len())
            && records.iter().all(|r| r.rank < 26 && (-2..=2).contains(&r.points))
        {
            self.records[..records.len()].copy_from_slice(&records);
            self.gold = gold;
        }
        if let Some(bytes) = sdk::saved(SCORES)
            && let Ok((1, scores)) = serde_json::from_slice::<(u8, Scores)>(&bytes)
            && scores.valid()
        {
            self.scores = scores;
        }
    }

    pub fn score(&mut self, table: Table, hero: usize, value: u32) {
        let entries = match table {
            Table::Time if (1..MAX_TIME).contains(&value) => &mut self.scores.times,
            Table::Survival if value > 7 => &mut self.scores.streaks,
            _ => return,
        };
        entries.push((hero, value));
        entries.sort_by_key(|&(_, n)| if table == Table::Time { n } else { u32::MAX - n });
        entries.truncate(20);
        if let Ok(bytes) = serde_json::to_vec(&(1u8, &self.scores)) {
            sdk::save(SCORES, &bytes);
        }
    }

    // Times are in ticks, streaks in wins, usage in tenths of a percent.
    pub fn standings(&self, table: Table) -> [(usize, u32); 20] {
        let (entries, default) = match table {
            Table::Time => (&self.scores.times, MAX_TIME),
            Table::Survival => (&self.scores.streaks, 7),
            Table::Usage => {
                let games = self.records.map(|r| u64::from(r.wins) + u64::from(r.losses));
                let total = games.iter().sum::<u64>().max(1);
                let mut order: Vec<_> = (0..self.count).collect();
                order.sort_by_key(|&i| std::cmp::Reverse(games[i]));
                return std::array::from_fn(|n| {
                    let id = order[n];
                    (id, ((games[id] * 1000 + total / 2) / total) as u32)
                });
            }
        };
        // A guest can be missing from the pak since then.
        let entries: Vec<_> = entries.iter().copied().filter(|e| e.0 < self.count).collect();
        std::array::from_fn(|n| entries.get(n).copied().unwrap_or_else(|| (DEFAULTS[n - entries.len()], default)))
    }

    pub fn start(&mut self, level: usize) {
        self.settings.level = level as u8;
        self.retry = false;
        self.award = 0;
    }

    fn random(&mut self, count: usize) -> usize {
        self.seed = self.seed.wrapping_mul(1664525).wrapping_add(1013904223);
        (self.seed >> 8) as usize % count
    }

    fn opponents(&mut self, hero: usize, last: usize) -> [Opponent; 3] {
        let rank = self.records[hero].rank;
        let mut pool: Vec<_> =
            (0..self.count).filter(|&i| i != hero && i != last && !matches!(i, 9 | 13 | JINPACHI)).collect();
        std::array::from_fn(|_| {
            let id = pool.swap_remove(self.random(pool.len()));
            let offset = self.random(8) as i8 - if rank < 4 { 0 } else { 4 };
            Opponent { id, rank: rank.saturating_add_signed(offset).min(25) }
        })
    }

    // Records of the guests make the list longer than older builds know.
    fn stored(&self) -> usize {
        if self.records[FIGHTERS..].iter().any(|r| r.wins + r.losses > 0) { SEATS } else { FIGHTERS }
    }

    pub fn finish(&mut self, hero: usize, cpu: usize, won: bool) {
        if won {
            self.award = 1000 + 100 * u32::from(self.rank);
            self.gold = self.gold.saturating_add(self.award);
            self.choices = if hero == 30 && cpu == 10 && self.records[hero].wins == 0 && self.rank == 4 {
                // USA first run, following Raven's opening match.
                [Opponent { id: 12, rank: 8 }, Opponent { id: 25, rank: 7 }, Opponent { id: 1, rank: 4 }]
            } else {
                self.opponents(hero, cpu)
            };
        }
        self.records[hero].result(won);
        if let Ok(bytes) = serde_json::to_vec(&(1u8, self.gold, &self.records[..self.stored()])) {
            sdk::save(SAVE, &bytes);
        }
    }
}

impl Session {
    pub fn ranked(&self) -> bool {
        self.cursor == 1
    }

    pub fn prepare_arcade(&mut self, data: &Catalog) {
        let hero = self.picks[0].id;
        let a = &mut self.arcade;
        a.risk = a.records[hero].risk();
        a.award = 0;
        if self.bout == 0 && !a.retry {
            let record = a.records[hero];
            a.seed = (hero as u32).wrapping_mul(7919) ^ record.wins.rotate_left(15) ^ record.losses;
            if hero == 30 && record.wins == 0 && record.losses == 0 {
                self.arena = 0;
                a.rank = 4;
                self.picks[1] = Pick { id: 10, costume: 0 };
                return;
            }
            let opponent = a.opponents(hero, hero)[1];
            self.arena = a.random(14);
            self.picks[1] = Pick { id: opponent.id, costume: a.random(data.roster[opponent.id].count.min(2)) };
            a.rank = opponent.rank;
        }
    }

    pub fn advance_arcade(&mut self, data: &Catalog, won: bool, choice: usize) {
        if !won {
            self.go(Page::Continue);
        } else if let Some(&opponent) = self.arcade.choices.get(choice) {
            self.bout = self.bout.saturating_add(1);
            self.arcade.rank = opponent.rank;
            self.picks[1] =
                Pick { id: opponent.id, costume: self.arcade.random(data.roster[opponent.id].count.min(2)) };
            self.arena =
                if self.bout == 1 && self.arena == 0 { 2 } else { (self.arena + 1 + self.arcade.random(13)) % 14 };
            self.versus(data, Mode::Arcade);
        } else {
            self.go(Page::GameOver);
        }
    }

    pub fn continue_tick(&mut self, input: &Input) {
        self.time = self.time.saturating_add(1);
        let pressed = |k| input.keys.iter().any(|p| p.1 == k);
        if self.page == Page::Rankings {
            if pressed(Key::Start) || pressed(Key::Back) {
                self.go(Page::Menu);
            } else if self.time >= RANKING_TICKS {
                self.go(Page::Title);
            }
        } else if self.page == Page::GameOver {
            if self.time > 30 && (pressed(Key::Start) || pressed(Key::Back)) {
                self.go(Page::Menu);
            } else if self.time >= GAME_OVER {
                self.go(if self.story.is_some() { Page::Menu } else { Page::Rankings });
            }
        } else if pressed(Key::Start) {
            self.arcade.retry = true;
            self.go(if self.story.is_some() { Page::Versus(Mode::Arcade) } else { Page::Select(0) });
        } else if pressed(Key::Back) || self.time >= CONTINUE_TICKS {
            self.go(Page::GameOver);
        } else if input.keys.iter().any(|(_, k)| matches!(k, Key::Button(_))) {
            self.time = (self.time / COUNTDOWN + 1) * COUNTDOWN;
            if self.time >= CONTINUE_TICKS {
                self.go(Page::GameOver);
            }
        }
    }
}
