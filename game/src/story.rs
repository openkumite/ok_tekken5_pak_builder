//! A Story Battle run owns its opponents. A continue replays the same
//! match without rolling a new route or changing Arcade records.
use super::*;
use script::{BOUTS, Card, Route};

const NARRATOR: u8 = 6;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    Before,
    Win,
    Loss,
}

pub struct Run {
    bouts: [(Pick, usize); BOUTS],
    part: usize,
    pub settings: fight::ranked::Settings,
}

impl Run {
    fn new(data: &Catalog, route: &Route, hero: usize, seed: u32, level: u8) -> Self {
        let mut seed = seed;
        let mut draw = |count: usize| {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 8) as usize % count
        };
        let mut pool: Vec<_> = (0..32)
            .filter(|&id| {
                id != hero
                    && !matches!(id, 9 | 13 | 29)
                    && !route.exclude.contains(&id)
                    && !route.stages.iter().any(|stage| stage.opponent.is_some_and(|[rival, _]| id == rival))
            })
            .collect();
        let mut arenas: Vec<_> = (0..14).filter(|&id| !route.stages.iter().any(|s| s.arena == Some(id))).collect();
        let bouts = std::array::from_fn(|i| {
            let stage = &route.stages[i];
            let [id, costume] = stage.opponent.unwrap_or_else(|| {
                let id = pool.swap_remove(draw(pool.len()));
                [id, draw(data.roster[id].count.min(2))]
            });
            let arena =
                stage.arena.unwrap_or_else(|| if i + 1 == BOUTS { 14 } else { arenas.swap_remove(draw(arenas.len())) });
            (Pick { id, costume }, arena)
        });
        Self { bouts, part: 0, settings: fight::ranked::Settings::new(level) }
    }
}

impl Session {
    pub fn start_story(&mut self, data: &Catalog) {
        let hero = self.picks[0].id;
        let route = &data.arcade.story[hero];
        let seed = self.time ^ (hero as u32).wrapping_mul(7919);
        self.story = Some(Run::new(data, route, hero, seed, self.difficulty as u8));
        self.arcade.retry = false;
        if route.cards.is_empty() {
            self.versus(data, Mode::Arcade);
        } else {
            self.go(Page::Prologue(0));
        }
    }

    pub fn ending<'a>(&self, data: &'a Catalog) -> Option<&'a script::Ending> {
        let hero = match self.picks[0].id {
            9 => 8,
            id => id,
        };
        data.arcade.endings.iter().find(|e| e.hero == hero)
    }

    pub fn story_opponent(&mut self) {
        if let Some(run) = &self.story {
            (self.picks[1], self.arena) = run.bouts[self.bout];
        }
    }

    pub fn card<'a>(&self, data: &'a Catalog) -> Option<&'a Card> {
        let Page::Prologue(i) = self.page else { return None };
        data.arcade.story.get(self.picks[0].id)?.cards.get(i)
    }

    pub fn lines<'a>(&self, data: &'a Catalog, when: Moment) -> &'a [(u32, u32, String)] {
        let stage = &data.arcade.story[self.picks[0].id].stages[self.bout];
        let part = self.story.as_ref().map_or(0, |s| s.part);
        stage.scenes[when as usize].get(part).map_or(&[], Vec::as_slice)
    }

    pub fn performance<'a>(&self, data: &'a Catalog) -> Option<(&'a script::Banks, &'a script::Performance)> {
        let Page::Dialogue(when) = self.page else { return None };
        let route = data.arcade.story.get(self.picks[0].id)?;
        let part = self.story.as_ref()?.part;
        Some((route.banks.as_ref()?, route.stages.get(self.bout)?.performances[when as usize].get(part)?))
    }

    pub fn story_actor(&self, side: usize) -> Pick {
        // The first of these two-part confrontations shows the preceding
        // encounter. The playable matchup resumes with the second shot.
        let part = self.story.as_ref().map(|run| run.part);
        if self.page == Page::Dialogue(Moment::Before) && part == Some(0) {
            match (self.picks[0].id, self.bout, side) {
                (26, 8, 0) => return Pick { id: 29, costume: 0 },
                (29, 7, 1) => return Pick { id: 32, costume: 0 },
                _ => {}
            }
        }
        self.picks[side]
    }

    fn dialogue_audio(&self, data: &Catalog) {
        if let Some((_, scene)) = self.performance(data) {
            for (at, side, sample) in &scene.speech {
                if u32::from(*at) == self.time {
                    sdk::sound_file(sdk::SoundFile {
                        path: &format!("assets/{}", sample.file),
                        volume: 0.8,
                        speed: 1.,
                        voice: Some(NARRATOR + side),
                        loop_at: None,
                    });
                }
            }
        }
    }

    pub fn story_scene(&mut self, data: &Catalog, when: Moment) {
        if let Some(run) = &mut self.story {
            run.part = 0;
        }
        self.dialogue_part(data, when);
    }

    fn dialogue_part(&mut self, data: &Catalog, when: Moment) {
        let lines = self.lines(data, when);
        let stage = &data.arcade.story[self.picks[0].id].stages[self.bout];
        let part = self.story.as_ref().map_or(0, |r| r.part);
        if stage.performances[when as usize].get(part).is_some() {
            self.go(Page::Dialogue(when));
            self.dialogue_audio(data);
        } else if lines.is_empty() {
            self.after_scene(data, when);
        } else {
            self.go(Page::Dialogue(when));
            // Omit the stretch of action before the first caption
            // when there is no corresponding movie to display.
            self.time = lines[0].0.saturating_sub(25);
        }
    }

    fn after_scene(&mut self, data: &Catalog, when: Moment) {
        match when {
            Moment::Before => {
                let stage = &data.arcade.story[self.picks[0].id].stages[self.bout];
                self.begin(data, Mode::Arcade, stage.performances[when as usize].is_empty());
            }
            Moment::Loss => self.go(Page::Continue),
            Moment::Win => {
                self.bout += 1;
                if self.bout == BOUTS {
                    self.go(if self.ending(data).is_some() { Page::Ending } else { Page::Clear });
                } else {
                    self.versus(data, Mode::Arcade);
                }
            }
        }
    }

    pub fn story_tick(&mut self, data: &Catalog, input: &Input) {
        self.time = self.time.saturating_add(1);
        let key = input.keys.first().map(|k| k.1);
        if key == Some(Key::Back) {
            self.go(Page::Menu);
            return;
        }
        let skip = key == Some(Key::Start);
        let next = matches!(key, Some(Key::Button(2 | 3)));
        match self.page {
            Page::Prologue(page) => {
                let Some(card) = self.card(data) else {
                    self.versus(data, Mode::Arcade);
                    return;
                };
                if skip || next || self.time >= card.ticks {
                    if !skip && page + 1 < data.arcade.story[self.picks[0].id].cards.len() {
                        self.go(Page::Prologue(page + 1));
                    } else {
                        self.versus(data, Mode::Arcade);
                    }
                } else if self.time == 150 {
                    sdk::sound_file(sdk::SoundFile {
                        path: &format!("assets/{}", card.narration.file),
                        volume: 0.8,
                        speed: 1.,
                        voice: Some(NARRATOR),
                        loop_at: None,
                    });
                }
            }
            Page::Ending => {
                if skip || next || self.ending(data).is_none_or(|e| ending::frame(self.time) >= e.frames) {
                    self.go(Page::Clear);
                }
            }
            Page::Dialogue(when) => {
                let lines = self.lines(data, when);
                let scene = self.performance(data);
                let end = scene.map_or_else(|| lines.last().map_or(0, |line| line.1 + 20), |(_, s)| s.ticks);
                if skip {
                    self.after_scene(data, when);
                } else if next
                    && scene.is_none()
                    && let Some(line) = lines.iter().find(|line| line.0 > self.time)
                {
                    self.time = line.0;
                } else if next || self.time >= end {
                    if let Some(run) = &mut self.story {
                        run.part += 1;
                    }
                    self.dialogue_part(data, when);
                } else {
                    self.dialogue_audio(data);
                }
            }
            _ => {}
        }
    }

    pub fn stop_narration(&self) {
        if matches!(self.page, Page::Prologue(_) | Page::Dialogue(_)) {
            sdk::voice(NARRATOR, &[]);
            sdk::voice(NARRATOR + 1, &[]);
        }
    }
}
