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
    "Basic Practice Mode.\nIt is possible to adjust training dummy settings.\nPress Left or Right to select another mode.",
    "Resume training.",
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
        self.tile(592., 755., 428, 0, 22, 22);
        self.letters(652., 755., "SELECT", WHITE, Align::Left);
        self.buttons(820., 755., true);
        self.letters(898., 755., "OK", WHITE, Align::Left);
        self.buttons(982., 755., false);
        self.letters(1060., 755., "CANCEL", WHITE, Align::Left);
        self.bar([0., 787., 1280., 173.], [0, 0, 0, 137]);
        let help = match (t.cursor, t.mode) {
            (0, Cpu) => {
                "Practice against the CPU. Adjust the difficulty with CPU Level.\nPress Left or Right to select another mode."
            }
            (0, Defensive) => {
                "Practice defense against moves from the opponent's Command List.\nPress Left or Right to select another mode."
            }
            (2, Defensive) => "Select the moves the CPU will use.\nTap H during practice to start or stop the drill.",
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
            _ => HELP[t.cursor],
        };
        for (i, line) in help.lines().enumerate() {
            self.body(45., 811. + 39. * i as f32, 30., Align::Left, WHITE, line);
        }
    }
    fn buttons(&mut self, x: f32, y: f32, confirm: bool) {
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
    fn tile(&mut self, x: f32, y: f32, u: u16, v: u16, w: u16, h: u16) {
        self.image(
            FONT,
            [x, y - 22., 46., 47.],
            [u as f32 / 504., v as f32 / 80., w as f32 / 504., h as f32 / 80.],
            WHITE,
        );
    }
    pub(super) fn icons(&mut self, c: &Command, y: f32) {
        let mut before = 0;
        let mut inputs = vec![];
        for (i, &(pad, ticks)) in c.pads.iter().enumerate() {
            if pad & !before != 0 {
                let arrow = match moves::direction(pad, 0) {
                    128 => Some((470, 22)),
                    256 => Some((37, 22)),
                    512 => Some((383, 22)),
                    16 => Some((141, 22)),
                    64 => Some((231, 22)),
                    2 => Some((450, 0)),
                    4 => Some((486, 22)),
                    8 => Some((450, 21)),
                    _ => None,
                };
                // Some recordings roll through a cardinal for just one tick
                // before a diagonal. Show the resulting diagonal once.
                let roll = ticks == 1
                    && pad & 15 == 0
                    && c.pads.get(i + 1).is_some_and(|&(next, _)| next & pad == pad && (next & !15).count_ones() == 2);
                if let Some((u, v)) = arrow
                    && !roll
                    && pad & !before & !15 != 0
                {
                    inputs.push((u, v, 19, 20));
                }
                if pad & 15 != 0 {
                    inputs.push(((pad & 15) * 24, 0, 24, 22));
                }
            }
            before = pad;
        }
        for (i, (u, v, w, h)) in inputs.into_iter().rev().take(19).enumerate() {
            self.tile(1168. - i as f32 * 44., y, u, v, w, h);
        }
    }
    pub(super) fn commands(&mut self, f: &Fight, row: usize) {
        let side = f.list_side();
        let b = f.book(side);
        let cmds = &b.commands;
        self.bar([0., 0., 1280., 960.], [0, 0, 0, 64]);
        self.pic(LIST, [10., -13., 448., 103.]);
        self.bar([0., 88., 278., 380.], [0, 0, 0, 130]);
        self.image(STRIP + 7, [0., 77., 300., 408.], [0., 0., 1., 1.], [255, 255, 255, 132]);
        self.pic(front::face(f.players[side].fighter), [92., 164., 112., 120.]);
        self.body(154., 358., 30., Align::Center, WHITE, &format!("{} / {}", row + 1, f.list_len()));
        let start = row.saturating_sub(4).min(f.list_len().saturating_sub(6));
        for (j, visible) in (start..f.list_len()).take(6).enumerate() {
            let id = f.command_id(visible);
            let c = &cmds[id];
            let y = 86. + j as f32 * 128.;
            let selected = row == visible;
            let color = if selected { [170, 15, 14, 141] } else { [0, 0, 0, 143] };
            let rim = if selected { [244, 95, 95, 140] } else { [138, 138, 138, 75] };
            self.bar([296., y, 953., 127.], color);
            for r in [[296., y, 953., 3.], [296., y + 124., 953., 3.], [296., y, 3., 127.], [1246., y, 3., 127.]] {
                self.bar(r, rim);
            }
            self.body(354., y + 24., 31., Align::Left, WHITE, &c.name);
            self.icons(c, y + 63.);
            if side == 1 && !f.drill.choices.contains(&id) {
                self.bar([300., y + 3., 945., 121.], [0, 0, 0, 96]);
            }
        }
        let c = &cmds[f.command_id(row)];
        self.bar([0., 877., 1280., 52.], [0, 0, 0, 161]);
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
        self.buttons(350., 904., true);
        self.letters(430., 904., "PLAY DEMO", WHITE, Align::Left);
        self.buttons(690., 904., false);
        self.letters(770., 904., "CANCEL", WHITE, Align::Left);
        if f.training.capture && f.training.mode == Freestyle {
            self.body(150., 478., 19., Align::Center, WHITE, moves::status(b, c));
            self.body(150., 436., 20., Align::Center, GOLD, &moves::notation(c));
        }
    }
    pub(super) fn stats(&mut self, f: &Fight) {
        let t = f.training;
        let [p, q] = f.players;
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
                if p.last_damage > 0 { "( 100 % )" } else { "(          % )" },
            );
            if p.combo > 1 {
                self.body(108., 458., 43., Align::Left, [255, 255, 0, 255], &format!("{}  HIT COMBO", p.combo));
                self.body(90., 506., 36., Align::Left, orange, &format!("{}  DAMAGE", p.damage));
            }
            if p.counter {
                self.body(64., 261., 33., Align::Left, [255, 19, 13, 255], "COUNTER");
            }
            for &(h, level) in f.marks.iter().flatten() {
                let tex = match level {
                    1 => 2,
                    5 => 0,
                    _ => 1,
                };
                let scale = 320. * (3.75 / (1.77 + p.pos.distance(q.pos))).min(1.);
                let x = 640. + (h.point - (p.pos + q.pos) * 0.5).dot(f.axis()) * scale;
                let y = 480. - (h.height - 1.12) * scale;
                let opacity = (54 - h.age).saturating_mul(13);
                let tint = [255, 255, 255, opacity];
                let uv = [0., 0., 1., 1.];
                self.image(LEVEL + 3 + tex, [x - 84., y - 84., 168., 168.], uv, tint);
                self.image(LEVEL + tex, [x - 75., y - 47., 150., 94.], uv, tint);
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
                ("Recording    Stop   H + K", [255, 45, 30, 255])
            } else if f.drill.playing.is_some() {
                ("Playing    Stop   H", WHITE)
            } else if f.drill.tape.is_empty() {
                ("Record   H + K", WHITE)
            } else {
                ("Play   H      Record   H + K", WHITE)
            };
            self.body(1234., 862., 30., Align::Right, color, hint);
        } else if t.mode == Defensive && !f.drill.choices.is_empty() {
            self.body(1234., 876., 31., Align::Right, WHITE, if f.drill.running { "Stop   H" } else { "Play   H" });
        }
    }
}
