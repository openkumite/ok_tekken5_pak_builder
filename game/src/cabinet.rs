//! Arcade screens use the original 4:3 coordinates and disc sprites.
use super::*;
use crate::{
    arcade,
    fight::{
        Fight,
        ranked::{Cut, READY_TICKS, Ranked},
    },
};

const YELLOW: Color = [255, 242, 8, 255];
const GREEN: Color = [55, 255, 12, 255];

fn rank_color(rank: u8) -> Color {
    match rank {
        0..=4 => [183, 238, 247, 255],
        5..=9 => [20, 224, 253, 255],
        10..=14 => GREEN,
        15..=19 => GOLD,
        _ => [255, 100, 80, 255],
    }
}

impl Screen {
    pub(super) fn credits(&mut self, t: u32) {
        let text = if t % 210 < 108 { "INSERT COIN" } else { "CREDIT(S)  0" };
        self.letters(1241., 29., text, WHITE, Align::Right);
    }
    pub(super) fn player_card(&mut self, data: &Catalog, g: &Session, y: f32) {
        let rank = g.arcade.records[g.picks[0].id].rank;
        self.body(31., y, 31., Align::Left, WHITE, "Unknown");
        self.body(31., y + 39., 44., Align::Left, rank_color(rank), data.arcade.rank(rank));
    }
    pub(super) fn stage_title(&mut self, g: &Session) {
        self.body(640., 122., 44., Align::Center, WHITE, &format!("STAGE   {}", g.bout + 1));
    }
    fn score(&mut self, data: &Catalog, g: &Session, f: &Fight) {
        self.letters(43., 29., "STAGE", WHITE, Align::Left);
        self.letters(225., 29., &format!("{}", g.bout + 1), WHITE, Align::Left);
        let t = g.elapsed;
        self.letters(
            305.,
            29.,
            &format!("{:02}:{:02}:{:02}", t / 3600 % 100, t / 60 % 60, t % 60 * 100 / 60),
            WHITE,
            Align::Left,
        );
        if g.story.is_some() {
            return;
        }
        self.credits(f.ticks);
        self.player_card(data, g, 135.);
        let rank = g.arcade.rank;
        let cpu = g.picks[1].id;
        let name = data.arcade.name(cpu, rank).unwrap_or(&data.roster[cpu].name);
        self.body(1250., 135., 31., Align::Right, YELLOW, name);
        self.body(1250., 174., 44., Align::Right, rank_color(rank), data.arcade.rank(rank));
    }
    fn next_opponent(&mut self, data: &Catalog, g: &Session, state: &Ranked) {
        let tint = |i| if state.choice == i { [255, 10, 0, 255] } else { WHITE };
        self.pic(ROUND + 83, [500., 519., 784., 348.]);
        self.body(643., 690., 31., Align::Center, tint(arcade::EXIT), "EXIT");
        for (i, p) in g.arcade.choices.iter().enumerate() {
            let y = 562. + i as f32 * 110.;
            self.body(1150., y, 31., Align::Center, tint(i), data.arcade.rank(p.rank));
            let name = &data.roster[p.id].name;
            let short = match p.id {
                1 => "LAW",
                2 => "LEI",
                7 => "XIAOYU",
                19 => "MARDUK",
                22 => "ROGER JR.",
                29 => "DEVIL JIN",
                _ => name.split_whitespace().next().unwrap_or(name),
            };
            self.body(1150., y + 39., 30., Align::Center, tint(i), &short.to_uppercase());
        }
    }

    pub(super) fn game_end(&mut self, g: &Session) {
        if g.page == Page::Continue {
            self.letters(42., 29., if g.time % 170 < 85 { "PRESS P1 START" } else { "FREE PLAY" }, WHITE, Align::Left);
            self.letters(1241., 29., "PLEASE WAIT", WHITE, Align::Right);
            self.pic(ROUND + 15, [311., 422., 658., 130.]);
            let digit = 9_u32.saturating_sub(g.time / arcade::COUNTDOWN);
            let age = (g.time % arcade::COUNTDOWN) as f32;
            let zoom = 1. + 1.65 * (1. - age / 15.).max(0.).powi(2);
            let alpha = (age / 8.).min((100. - age) / 10.).clamp(0., 1.);
            self.image(
                ROUND + 17 + digit,
                [640. - 62. * zoom, 612. - 62.5 * zoom, 124. * zoom, 125. * zoom],
                FULL,
                [255, 255, 255, (alpha * 255.) as u8],
            );
        } else {
            for (x, side) in [(42., Align::Left), (1241., Align::Right)] {
                self.letters(x, 29., "GAME OVER", WHITE, side);
            }
            let t = g.time as f32;
            let zoom = 0.80 + 1.38 * (1. - t / 20.).max(0.).powi(2) + 0.44 * t / arcade::GAME_OVER as f32;
            let alpha = (t / 12.).min(1.);
            self.image(
                ROUND + 8,
                [640. - 337. * zoom, 482. - 62. * zoom, 674. * zoom, 124. * zoom],
                FULL,
                [255, 255, 255, (alpha * 255.) as u8],
            );
        }
    }

    fn ready_arcade(&mut self, f: &Fight, n: u16) {
        let t = READY_TICKS.saturating_sub(n);
        if t < 8 {
            return;
        }
        if n > 50 {
            if f.wins == [1, 1] {
                self.pic(ROUND + 64, [351., 364., 287., 75.]);
                self.pic(ROUND + 63, [644., 364., 287., 75.]);
            } else {
                self.pic(ROUND + 63, [466., 363., 295., 73.]);
                self.pic(ROUND + 53 + u32::from(f.round.min(9)), [755., 363., 64., 73.]);
            }
        }
        if t < 68 {
            let z = 1. + 2.5 * (1. - (f32::from(t - 8) / 14.).min(1.)).powi(2);
            let opacity = (f32::from(t - 8) * 28.).min(f32::from(68 - t) * 26.).min(255.) as u8;
            self.image(
                ROUND + 52,
                [640. - 288. * z, 483. - 61. * z, 576. * z, 122. * z],
                FULL,
                [255, 255, 255, opacity],
            );
        }
        if n <= 58 {
            let z = 1. + 1.2 * (1. - (f32::from(58 - n) / 9.).min(1.)).powi(2);
            let alpha = (u32::from(n) * 9).min(255) as u8;
            self.image(ROUND + 10, [0., 355., 1280., 251.], FULL, [255, 255, 255, alpha]);
            self.image(ROUND + u32::from(n / 2 % 3), [0., 403., 1280., 155.], FULL, [255, 255, 255, alpha]);
            self.image(ROUND + 51, [640. - 280. * z, 480. - 76. * z, 560. * z, 152. * z], FULL, [255, 255, 255, alpha]);
        }
    }

    pub(super) fn scene_subtitles(&mut self, data: &Catalog, f: &Fight) {
        if let Some((_, clip, n)) = f.scene_cue() {
            self.subtitles(data, clip, n);
        }
    }
    pub(super) fn subtitles(&mut self, data: &Catalog, clip: &crate::arcade::Clip, n: u16) {
        for &(from, to, id) in &clip.text {
            if (from..to).contains(&n)
                && let Some(s) = data.arcade.subtitles.get(&id)
            {
                self.body(640., 879., 31., Align::Center, WHITE, s);
            }
        }
    }

    pub(super) fn arcade_battle(&mut self, data: &Catalog, g: &Session, f: &Fight, state: &Ranked) {
        self.scene_subtitles(data, f);
        if state.story {
            self.letters(1241., 29., "STORY BATTLE", WHITE, Align::Right);
        }
        if matches!(f.phase, Phase::Intro(_)) {
            if !state.story {
                self.credits(f.ticks);
            }
            return;
        }
        if !state.story && g.arcade.award > 0 {
            self.body(309., 918., 42., Align::Right, WHITE, &g.arcade.award.to_string());
            self.pic(ROUND + 99, [310., 893., 49., 50.]);
        }
        match state.cut {
            Cut::Replay(t) => {
                if !state.story {
                    if f.wins[1] >= f.goal {
                        self.letters(1241., 29., "PLEASE WAIT", WHITE, Align::Right);
                    } else {
                        self.credits(f.ticks);
                    }
                }
                let a = 128. + (f32::from(t) * 0.106).cos() * 123.;
                self.image(ROUND + 11, [938., 784., 313., 68.], FULL, [255, 255, 255, a as u8]);
                return;
            }
            Cut::Victory(n) => {
                if !state.story {
                    if f.wins[1] >= f.goal {
                        self.letters(1241., 29., "PLEASE WAIT", WHITE, Align::Right);
                    } else {
                        self.credits(f.ticks);
                    }
                }
                if !state.story && f.wins[0] >= f.goal {
                    self.next_opponent(data, g, state);
                }
                if n >= 32 {
                    if let Some(i) = f.winner() {
                        self.victory(f, i);
                        if !state.story && i == 0 && f.finished() && g.arcade.risk == 1 {
                            self.pic(ROUND + 67, [380., 294., 275., 53.]);
                            let rank = g.arcade.records[g.picks[0].id].rank;
                            self.body(681., 320., 43., Align::Left, rank_color(rank), data.arcade.rank(rank));
                        }
                    } else {
                        self.announce(4, 480., 132., f32::from(n - 32));
                    }
                }
                return;
            }
            Cut::Finish => {}
        }
        for i in 0..2 {
            self.gauge(f, i);
        }
        let time = f.time / 60;
        for (x, d) in [(575., time / 10), (639., time % 10)] {
            self.image(HUD + u32::from(d), [x, 43., 70., 76.], FULL, HUD_TINT);
        }
        self.score(data, g, f);
        match f.phase {
            Phase::Ready(n) => {
                if !state.story && g.arcade.risk != 0 && f.round == 1 {
                    self.pic(ROUND + if g.arcade.risk > 0 { 86 } else { 87 }, [22., 211., 399., 42.]);
                }
                self.ready_arcade(f, n);
            }
            Phase::Result(n) if n < 105 => {
                let (id, w, h) = if f.time == 0 {
                    (3, 630., 147.)
                } else if f.winner().is_none() {
                    (28, 774., 125.)
                } else if f.players.iter().any(|p| p.hp == crate::fight::LIFE) {
                    (5, 707., 151.)
                } else {
                    (27, 371., 149.)
                };
                if f.time > 0
                    && n < 51
                    && let Some(winner) = f.winner()
                {
                    let x = if winner == 0 {
                        551. - 32. * f32::from(f.wins[0].saturating_sub(1))
                    } else {
                        725. + 32. * f32::from(f.wins[1].saturating_sub(1))
                    };
                    let size = 236. * (1. - f32::from(n) / 51.);
                    self.pic(ROUND + 49, [x - size / 2., 129. - size / 2., size, size]);
                }
                self.announce(id, w, h, f32::from(n));
            }
            _ => {}
        }
    }
}

impl Screen {
    pub(super) fn battle_pause(&mut self, f: &Fight) {
        let menu = f.menu;
        if let Some(rows) = menu.controller {
            self.pic(PAD + 5, [0., -10., 544., 103.]);
            self.bar([0., 787., 1280., 173.], [0, 0, 0, 137]);
            let settings = f.ranked.as_ref().map_or(f.controls[0], |r| r.settings);
            self.controller(0., rows[0], settings);
            if f.two_pads() {
                self.controller(617., rows[1], f.controls[1]);
            } else {
                self.body(659., 813., 31., Align::Left, WHITE, "Player 1");
            }
            return;
        }
        use crate::fight::ranked::Item;
        self.pic(PAUSE, [3., -11., 224., 106.]);
        let mut help = "";
        for (i, item) in f.pause_items().iter().enumerate() {
            let y = 102. + 55.7 * i as f32;
            let (title, description) = match item {
                Item::Resume => ("RETURN TO GAME PLAY", "Exit settings and return to game play."),
                Item::Commands => ("COMMAND LIST", "Display the Command List for your character."),
                Item::Difficulty => {
                    ("DIFFICULTY LEVEL", "Changes to the difficulty level take effect in the next stage.")
                }
                Item::Controller => ("CONTROLLER SETUP", "Adjust controller setting."),
                Item::Exit => ("RETURN TO MODE SELECT", "End game and return to Mode Select Screen."),
                Item::Quit => ("EXIT GAME", "Exit Tekken 5."),
            };
            self.image(MODE + 2, [80., y - 34., 1200., 69.], FULL, [255, 255, 255, 200]);
            let color = if i == menu.row {
                help = description;
                self.image(MODE + 4, [76., y - 50., 1204., 100.], FULL, [255, 255, 255, 160]);
                YELLOW
            } else {
                [203, 207, 222, 255]
            };
            self.spaced_letters(111., y, title, color, Align::Left, 7.);
            if *item == Item::Difficulty
                && let Some(state) = &f.ranked
            {
                self.letters(1221., y, crate::DIFFICULTIES[usize::from(state.settings.level)], GREEN, Align::Right);
            }
        }
        self.pause_footer();
        if let Some(yes) = menu.confirm {
            let y = 102. + 55.7 * menu.row as f32;
            self.letters(1221., y, if yes { "YES" } else { "NO" }, [255, 138, 0, 255], Align::Right);
            let quit = f.pause_items()[menu.row] == Item::Quit;
            let help = match (quit, yes) {
                (false, true) => "End game and return to Mode Select Screen? [Yes].",
                (false, false) => "End game and return to Mode Select Screen? [No].",
                (true, true) => "Exit Tekken 5? [Yes].",
                (true, false) => "Exit Tekken 5? [No].",
            };
            self.body(43., 813., 31., Align::Left, WHITE, help);
            let mut cues = usize::MAX;
            self.prompts("Press \u{e003}\u{e004} to select.", 852., false, &mut cues);
        } else {
            self.body(43., 813., 31., Align::Left, WHITE, help);
        }
    }

    fn controller(&mut self, x: f32, row: usize, settings: crate::fight::ranked::Settings) {
        for (i, name) in ["SETTINGS", "VIBRATION", "DEFAULT", "EXIT"].into_iter().enumerate() {
            let y = 101. + 56. * i as f32;
            let h = if i == row { 94. } else { 69. };
            self.image(
                PAD + if row == i { 4 } else { 3 },
                [x + 12., y - h / 2., 630., h],
                FULL,
                [255, 255, 255, if i == row { 118 } else { 210 }],
            );
            let tint = if i == row {
                YELLOW
            } else if i == 2 {
                GREEN
            } else {
                WHITE
            };
            self.letters(x + 46., y, name, tint, Align::Left);
        }
        self.letters(x + 600., 157., if settings.vibration { "ON" } else { "OFF" }, GREEN, Align::Right);
        // Square, triangle, cross, circle, L1/R1 and L2/R2.
        let slots = [
            (14, 66., 582.),
            (11, 224., 507.),
            (12, 224., 669.),
            (13, 352., 582.),
            (7, 40., 421.),
            (6, 332., 421.),
            (8, 40., 347.),
            (9, 332., 347.),
        ];
        for ((icon, offset, y), mask) in slots.into_iter().zip(settings.mapping) {
            let width = if icon < 10 { 96. } else { 48. };
            self.pic(PAD + icon, [x + offset, y - 25., width, 51.]);
            let label = x + offset + width + 13.;
            self.image(PAD + 10, [label, y - 25., 182., 51.], FULL, [255, 255, 255, 135]);
            let mut line = String::new();
            for (i, part) in ["LP", "RP", "LK", "RK"].into_iter().enumerate() {
                if mask & (1 << i) != 0 {
                    if !line.is_empty() {
                        line.push('+');
                    }
                    line.push_str(part);
                }
            }
            if line.is_empty() {
                line.push_str("OFF");
            }
            if line.len() <= 3 {
                self.letters(label + 12., y, &line, GREEN, Align::Left);
            } else {
                self.body(label + 9., y, if line.len() > 8 { 18. } else { 26. }, Align::Left, GREEN, &line);
            }
        }
        if row == 0 {
            self.body(x + 46., 762., 21., Align::Left, WHITE, "SELECT");
            self.letters(x + 138., 758., "CANCEL", WHITE, Align::Left);
        } else {
            self.buttons(x + 46., 758., true);
            self.letters(x + 128., 758., "OK", WHITE, Align::Left);
            self.buttons(x + 203., 758., false);
            self.letters(x + 284., 758., "CANCEL", WHITE, Align::Left);
        }
        let lines = [
            "Press and hold the button\nyou want to change and\nselect by pressing",
            if settings.vibration { "Vibration function [on]." } else { "Vibration function [off]." },
            "Restore the default\ncontroller settings.",
            "Exit controller setup.",
        ];
        for (i, line) in lines[row].lines().enumerate() {
            self.body(x + 43., 813. + 39. * i as f32, 31., Align::Left, WHITE, line);
        }
        if row <= 1 {
            let (left, y) = if row == 0 {
                (x + 364., 891.)
            } else {
                self.body(x + 43., 852., 31., Align::Left, WHITE, "Press");
                self.body(x + 235., 852., 31., Align::Left, WHITE, "to select.");
                (x + 141., 852.)
            };
            self.tile(left, y, 140, 22, 22, 18);
            self.tile(left + 42., y, 231, 22, 20, 18);
        }
    }
}
