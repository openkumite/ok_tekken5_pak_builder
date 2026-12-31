//! Practice overlays and command playback.
use super::*;
use crate::{
    book::Command,
    fight::{Fight, PracticeMode::*, Training},
    moves,
};
const ITEMS: [&str; 10] = [
    "MODE SELECT",
    "RETURN TO GAME PLAY",
    "COMMAND LIST",
    "TRAINING DUMMY",
    "COUNTER ATTACK",
    "COMMAND CAPTURE",
    "ATTACK DATA",
    "HIT ANALYSIS",
    "CHARACTER SELECT",
    "RETURN TO MODE SELECT",
];
const HELP: [&str; 10] = [
    "Basic Practice Mode.\nIt is possible to adjust training dummy settings.\nPress \u{e003}\u{e004} to select another mode.",
    "Exit settings and return to game play.",
    "Browse the fighter's moves. Press J or K to play recorded inputs.",
    "Set the behavior of the training dummy in Freestyle.",
    "Choose normal or counter damage on the first hit.",
    "Record and replay your inputs. Hold H and press K to start or stop recording.\nTap H to play.",
    "Choose the health meters, numerical damage totals or no attack data.",
    "Use color to show the freeze period on impact.",
    "Choose both characters again.",
    "End practice and return to Mode Select.",
];
impl Screen {
    pub(super) fn training(&mut self, f: &Fight) {
        let t = f.training;
        self.bar([0., 0., 1280., 960.], [0, 0, 0, 58]);
        let (title, width) = match t.mode {
            Freestyle => (4, 352.),
            Cpu => (5, 512.),
            Defensive => (3, 564.),
        };
        self.pic(TRAIN + title, [12., -13., width, 103.]);
        let flag = |b| if b { "ON" } else { "OFF" };
        for (i, &text) in ITEMS.iter().enumerate() {
            let name = match (i, t.mode) {
                (3, Cpu) => "CPU LEVEL",
                (3, Defensive) => "INTERVAL",
                _ if !t.enabled(i) => "",
                _ => text,
            };
            self.row(i, i == t.cursor, name);
            if !t.enabled(i) {
                continue;
            }
            let y = 102. + i as f32 * 55.7;
            let mut right = 1228.;
            let (v, changed) = match i {
                3 if t.mode == Cpu => (crate::DIFFICULTIES[f.difficulty as usize], f.difficulty != 1),
                3 if t.mode == Defensive => (Training::INTERVALS[t.interval], t.interval != 0),
                3 => {
                    if t.dummy >= 6 {
                        self.tile(1185., y, if t.dummy == 6 { 486 } else { 37 }, 22, 19, 20);
                        right -= 44.;
                    }
                    (Training::DUMMIES[t.dummy], t.dummy != 0)
                }
                4 => (flag(t.counter), t.counter),
                5 => (flag(t.capture), t.capture),
                6 => (["OFF", "TYPE 1", "TYPE 2"][t.stats], t.stats != 1),
                7 => (flag(t.analysis), t.analysis),
                8 | 9 if i == t.cursor && t.confirm.is_some() => {
                    (if t.confirm == Some(true) { "YES" } else { "NO" }, true)
                }
                _ => continue,
            };
            self.letters(right, y, v, if changed { [255, 131, 12, 255] } else { [58, 255, 0, 255] }, Align::Right);
        }
        self.pause_footer();
        let help = match (t.cursor, t.mode) {
            (0, Cpu) => {
                "Practice against the CPU. Adjust the difficulty with CPU Level.\nPress \u{e003}\u{e004} to select another mode."
            }
            (0, Defensive) => {
                "Practice defense against moves from the opponent's Command List.\nPress \u{e003}\u{e004} to select another mode."
            }
            (2, Defensive) => self.hint(
                "Select the moves the CPU will use.\nTap H during practice to start or stop the drill.",
                "Select the moves the CPU will use.\nTap R1 during practice to start or stop the drill.",
            ),
            (3, Defensive) => "Change the time between the opponent's attacks.",
            (3, Cpu) => "Choose the difficulty of the CPU opponent.",
            (3, Freestyle) => [
                "Stand without guarding.",
                "Guard while standing.",
                "Crouch without guarding.",
                "Guard while crouching.",
                "Guard against high, middle and low attacks.",
                "Use standard auto guard.",
                "Roll toward the foreground after a knockdown.",
                "Roll toward the background after a knockdown.",
            ][t.dummy],
            (2, _) => self.hint(HELP[2], "Browse the fighter's moves. Press Cross or Circle to play recorded inputs."),
            (5, _) => self.hint(
                HELP[5],
                "Record and replay your inputs. Hold R1 and press Circle to start or stop recording.\nTap R1 to play.",
            ),
            _ => HELP[t.cursor],
        };
        let mut cues = usize::MAX;
        for (i, line) in help.lines().enumerate() {
            self.prompts(line, 811. + 39. * i as f32, false, &mut cues);
        }
    }
    pub(super) fn pause_footer(&mut self) {
        self.tile(598., 758., 428, 0, 22, 22);
        self.letters(646., 758., ":SELECT", WHITE, Align::Left);
        self.buttons(842., 758., true);
        self.letters(911., 758., ":OK", WHITE, Align::Left);
        self.buttons(996., 758., false);
        self.letters(1065., 758., ":CANCEL", WHITE, Align::Left);
        self.bar([0., 787., 1280., 173.], [0, 0, 0, 137]);
    }
    pub(super) fn buttons(&mut self, x: f32, y: f32, confirm: bool) {
        // Cross and circle to accept, square and triangle to return.
        for (i, u) in if confirm { [328, 345] } else { [452, 361] }.into_iter().enumerate() {
            let v = if u == 452 { 39 } else { 23 };
            self.image(
                FONT,
                [x + 36. * i as f32, y - 18., 36., 37.],
                [u as f32 / 504., v as f32 / 80., 16. / 504., 15. / 80.],
                WHITE,
            );
        }
    }
    pub(super) fn tile(&mut self, x: f32, y: f32, u: u16, v: u16, w: u16, h: u16) {
        self.image(
            FONT,
            [x, y - 22., 46., 47.],
            [u as f32 / 504., v as f32 / 80., w as f32 / 504., h as f32 / 80.],
            WHITE,
        );
    }
    // The notation is a line of text from the disc. It distinguishes
    // taps from held directions, and includes the setup for each move.
    pub(super) fn prompts(&mut self, text: &str, y: f32, right: bool, cues: &mut usize) {
        let line = text.chars().map(Prompt::new);
        let width: f32 = line.clone().map(|p| p.width()).sum();
        let available = if right { 868. } else { 1180. };
        let scale = (available / width.max(1.)).min(1.);
        let mut x = if right { 1213. - width * scale } else { 45. };
        for (p, ch) in line.zip(text.chars()) {
            let mut tint = WHITE;
            if ('\u{e000}'..='\u{e023}').contains(&ch) {
                if *cues == 0 {
                    tint = [59, 59, 59, 255];
                } else {
                    *cues -= 1;
                }
            }
            let w = p.width() * scale;
            match p {
                Prompt::Text(ch) => self.body(x, y, 31. * scale, Align::Left, WHITE, ch.encode_utf8(&mut [0; 4])),
                Prompt::Tile([u, v, du, dv]) => {
                    let h = f32::from(dv) * 2.16 * scale;
                    self.image(
                        FONT,
                        [x, y - h * 0.5, w, h],
                        [f32::from(u) / 504., f32::from(v) / 80., f32::from(du) / 504., f32::from(dv) / 80.],
                        tint,
                    );
                }
                Prompt::Square => self.bar([x + 2., y - w * 0.4, w * 0.8, w * 0.8], WHITE),
            }
            x += w;
        }
    }

    fn command_row(&mut self, c: &Command, y: f32, h: f32, selected: bool, cues: &mut usize) {
        let color = if selected { [170, 15, 14, 141] } else { [0, 0, 0, 143] };
        let rim = if selected { [244, 95, 95, 140] } else { [138, 138, 138, 75] };
        self.bar([296., y, 956., h], color);
        for r in [[296., y, 956., 3.], [296., y + h - 3., 956., 3.], [296., y, 3., h], [1249., y, 3., h]] {
            self.bar(r, rim);
        }
        self.body(356., y + 22., 31., Align::Left, WHITE, &c.name);
        self.prompts(&c.notation, y + 61., true, cues);
    }

    pub(super) fn preview_commands(&mut self, f: &Fight, row: usize) {
        let commands = &f.book(0).commands;
        let Some(current) = commands.get(row) else { return };
        // Each marked pad run lights the next indicated number of icons.
        // Advance them with the replay clock, including its hit-stop pauses.
        let mut cues = f.playback.map_or(usize::MAX, |(_, run, held)| {
            current.demo().cues.iter().take(run + usize::from(held > 0)).map(|&n| usize::from(n)).sum()
        });
        let count = (current.prerequisites.len() + 1) as f32;
        let h = (640. / count).min(128.);
        let mut y = 858. - h * count;
        for &prior in &current.prerequisites {
            if let Some(c) = commands.get(usize::from(prior)) {
                self.command_row(c, y, h, false, &mut cues);
                y += h;
            }
        }
        self.command_row(current, y, h, false, &mut cues);
    }
    pub(super) fn commands(&mut self, f: &Fight, row: usize) {
        self.bar([0., 0., 1280., 960.], [0, 0, 0, 64]);
        self.pic(LIST, [10., -13., 448., 103.]);
        self.bar([0., 877., 1280., 52.], [0, 0, 0, 161]);
        if f.mode != Mode::Practice {
            self.body(882., 904., 30., Align::Right, WHITE, "When character is facing right.");
            self.buttons(902., 904., false);
            self.letters(982., 904., "CANCEL", WHITE, Align::Left);
        }
        if f.two_pads() {
            for (side, &selected) in f.selected.iter().enumerate() {
                let cmds = &f.book(side).commands;
                let y = side as f32 * 384.;
                self.image(STRIP + 7 + side as u32, [0., 77. + y, 300., 408.], FULL, [255, 255, 255, 174]);
                self.pic(front::face(f.players[side].fighter), [92., 164. + y, 112., 120.]);
                if cmds.is_empty() {
                    continue;
                }
                self.body(154., 358. + y, 30., Align::Center, WHITE, &format!("{} / {}", selected + 1, cmds.len()));
                let start = selected.saturating_sub(2).min(cmds.len().saturating_sub(3));
                let mut cues = usize::MAX;
                for (j, c) in cmds.iter().skip(start).take(3).enumerate() {
                    let top = y + 86. + j as f32 * 128.;
                    let plate = if start + j == selected { 4 + side as u32 } else { 1 };
                    self.image(STRIP + plate, [282., top - 10., 982., 148.], FULL, [255, 255, 255, 174]);
                    self.body(356., top + 22., 31., Align::Left, WHITE, &c.name);
                    self.prompts(&c.notation, top + 61., true, &mut cues);
                }
            }
            return;
        }
        let side = f.list_side();
        let b = f.book(side);
        let cmds = &b.commands;
        self.bar([0., 88., 278., 380.], [0, 0, 0, 130]);
        self.image(STRIP + 7, [0., 77., 300., 408.], [0., 0., 1., 1.], [255, 255, 255, 132]);
        self.pic(front::face(f.players[side].fighter), [92., 164., 112., 120.]);
        self.body(154., 358., 30., Align::Center, WHITE, &format!("{} / {}", row + 1, f.list_len()));
        let mut cues = usize::MAX;
        let start = row.saturating_sub(4).min(f.list_len().saturating_sub(6));
        for (j, visible) in (start..f.list_len()).take(6).enumerate() {
            let id = f.command_id(visible);
            let c = &cmds[id];
            let y = 86. + j as f32 * 128.;
            self.command_row(c, y, 128., row == visible, &mut cues);
            if side == 1 && !f.drill.choices.contains(&id) {
                self.bar([300., y + 3., 945., 121.], [0, 0, 0, 96]);
            }
        }
        let c = &cmds[f.command_id(row)];
        if side == 1 {
            self.body(46., 904., 30., Align::Left, WHITE, "Select moves CPU will use.");
            self.buttons(455., 904., true);
            let verb = if f.drill.choices.contains(&f.command_id(row)) { "DELETE" } else { "SELECT" };
            self.letters(535., 904., verb, WHITE, Align::Left);
            if f.drill.choices.is_empty() {
                return;
            }
            self.buttons(790., 904., false);
            self.letters(870., 904., "SET", WHITE, Align::Left);
            self.body(974., 904., 29., Align::Center, WHITE, "&");
            self.letters(1002., 904., "EXIT", WHITE, Align::Left);
            return;
        }
        if f.mode != Mode::Practice {
            return;
        }
        self.buttons(350., 904., true);
        self.letters(430., 904., "PLAY DEMO", WHITE, Align::Left);
        self.buttons(690., 904., false);
        self.letters(770., 904., "CANCEL", WHITE, Align::Left);
        if f.training.capture && f.training.mode == Freestyle {
            self.body(150., 478., 19., Align::Center, WHITE, f.verdict.map_or("", |v| v.2));
            self.body(150., 436., 20., Align::Center, GOLD, &moves::notation(c));
        }
    }
    pub(super) fn stats(&mut self, f: &Fight) {
        let t = f.training;
        let p = f.players[0];
        let orange = [255, 131, 12, 255];
        if t.stats != 0 {
            self.body(64., 199., 34., Align::Left, orange, "DAMAGE");
            if p.last_damage > 0 {
                self.body(337., 199., 36., Align::Right, orange, &p.last_damage.to_string());
            }
            self.body(
                447.,
                199.,
                34.,
                Align::Center,
                orange,
                &if p.last_damage > 0 { format!("( {:3} % )", p.damage_percent) } else { "(          % )".to_owned() },
            );
            if p.throw_damage && p.combo > 0 {
                self.body(90., 506., 36., Align::Left, orange, &format!("{}  DAMAGE", p.damage));
            } else if p.combo > 1 {
                self.body(108., 458., 43., Align::Left, [255, 255, 0, 255], &format!("{}  HIT COMBO", p.combo));
                self.body(90., 506., 36., Align::Left, orange, &format!("{}  DAMAGE", p.damage));
            }
            if p.damage_percent == 150 {
                self.body(64., 261., 33., Align::Left, [255, 19, 13, 255], "CLEAN");
            } else if p.counter {
                self.body(64., 261., 33., Align::Left, [255, 19, 13, 255], "COUNTER");
            }
            if f.thud.is_some_and(|t| t.side == 1 && f.ticks.wrapping_sub(t.tick) < 120) {
                self.body(64., 304., 33., Align::Left, [255, 255, 0, 255], "WALL HIT");
            }
            for &(h, level) in f.marks.iter().flatten() {
                let tex = match level {
                    1 => 2,
                    5 => 0,
                    7 => 3,
                    _ => 1,
                };
                let (x, y) = f.marker(h, self.scale / self.sy * (4. / 3.));
                let opacity = (54 - h.age).saturating_mul(13);
                let tint = [255, 255, 255, opacity];
                let uv = [0., 0., 1., 1.];
                let glow = if level == 7 { 0 } else { tex };
                self.image(LEVEL + 4 + glow, [x - 100., y - 100., 200., 200.], uv, tint);
                self.image(LEVEL + tex, [x - 78., y - 72., 156., 144.], uv, tint);
            }
        }
        if t.stats == 2 {
            for (i, amount) in f.totals.iter().enumerate() {
                let x = 45. + i as f32 * 640.;
                self.body(x, 83., 33., Align::Left, WHITE, "TOTAL DAMAGE");
                self.body(x + 265., 83., 31., Align::Left, WHITE, ":");
                self.body(x + 429., 83., 35., Align::Right, WHITE, &amount.to_string());
            }
        }
        if t.mode == Freestyle && t.capture {
            self.letters(1234., 818., "COMMAND CAPTURE", WHITE, Align::Right);
            let (hint, color) = if f.drill.recording {
                (self.hint("Recording    Stop   H + K", "Recording    Stop   R1 + Circle"), [255, 45, 30, 255])
            } else if f.drill.playing.is_some() {
                (self.hint("Playing    Stop   H", "Playing    Stop   R1"), WHITE)
            } else if f.drill.tape.is_empty() {
                (self.hint("Record   H + K", "Record   R1 + Circle"), WHITE)
            } else {
                (self.hint("Play   H      Record   H + K", "Play   R1      Record   R1 + Circle"), WHITE)
            };
            self.body(1234., 862., 30., Align::Right, color, hint);
        } else if t.mode == Defensive && !f.drill.choices.is_empty() {
            let text =
                if f.drill.running { self.hint("Stop   H", "Stop   R1") } else { self.hint("Play   H", "Play   R1") };
            self.body(1234., 876., 31., Align::Right, WHITE, text);
        }
    }
}

#[derive(Clone, Copy)]
enum Prompt {
    Text(char),
    Tile([u16; 4]),
    Square,
}

impl Prompt {
    fn new(c: char) -> Self {
        // Outline arrows are taps, solid arrows are holds. The next
        // bank uses the four attack bits as an index into the atlas.
        const ARROWS: [[u16; 4]; 16] = [
            [450, 0, 19, 20],
            [486, 22, 18, 20],
            [450, 21, 19, 20],
            [140, 22, 22, 18],
            [231, 22, 20, 18],
            [469, 21, 19, 20],
            [37, 22, 17, 20],
            [383, 22, 20, 19],
            [404, 22, 18, 19],
            [54, 22, 17, 19],
            [423, 22, 18, 19],
            [252, 23, 22, 16],
            [275, 23, 22, 16],
            [0, 22, 19, 19],
            [71, 22, 16, 19],
            [19, 22, 18, 19],
        ];
        match c {
            '\u{e000}'..='\u{e00f}' => Self::Tile(ARROWS[c as usize - 0xe000]),
            '\u{e015}'..='\u{e023}' => Self::Tile([(c as u16 - 0xe014) * 24, 0, 24, 22]),
            '☆' => Self::Tile([300, 39, 16, 15]),
            '【' => Self::Tile([86, 22, 10, 19]),
            '】' => Self::Tile([169, 22, 9, 19]),
            '■' => Self::Square,
            '（' => Self::Text('('),
            '）' => Self::Text(')'),
            '～' => Self::Text('~'),
            '・' => Self::Text('.'),
            _ => Self::Text(c),
        }
    }
    fn width(self) -> f32 {
        match self {
            Self::Text(c) => letters::small_width(c, 31.),
            Self::Square => 24.,
            Self::Tile([_, _, w, _]) => {
                if w >= 17 {
                    46.
                } else {
                    f32::from(w) * 2.2
                }
            }
        }
    }
}
