//! Practice overlays and command playback.
use super::*;
use crate::{
    book::Command,
    fight::{Fight, Training},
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
    "Have the standing dummy try a jab after taking a hit.",
    "Show the most recent inputs.",
    "Show damage or additional attack information.",
    "Display distance and animation frame.",
    "Choose both characters again.",
    "End practice and return to Mode Select.",
];
impl Screen {
    pub(super) fn training(&mut self, f: &Fight) {
        let t = f.training;
        self.bar([0., 0., 1280., 960.], [0, 0, 0, 58]);
        self.pic(TRAIN + [4, 3, 5][t.mode], [12., -13., 352., 103.]);
        let flag = |b| if b { "ON" } else { "OFF" };
        for (i, &text) in ITEMS.iter().enumerate() {
            self.row(i, i == t.cursor, text);
            let v = match i {
                0 if t.mode != 0 => Training::MODES[t.mode],
                3 => Training::DUMMIES[t.dummy],
                4 => flag(t.respond),
                5 => flag(t.inputs),
                6 => ["OFF", "TYPE 1", "TYPE 2"][t.stats],
                7 => flag(t.analysis),
                _ => continue,
            };
            self.letters(1228., 102. + i as f32 * 55.7, v, [58, 255, 0, 255], Align::Right);
        }
        self.tile(592., 755., 428, 0, 22, 22);
        self.letters(652., 755., "SELECT", WHITE, Align::Left);
        self.buttons(820., 755., true);
        self.letters(898., 755., "OK", WHITE, Align::Left);
        self.buttons(982., 755., false);
        self.letters(1060., 755., "CANCEL", WHITE, Align::Left);
        self.bar([0., 787., 1280., 173.], [0, 0, 0, 137]);
        for (i, line) in HELP[t.cursor].lines().enumerate() {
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
        let b = f.book(0);
        let cmds = &b.commands;
        self.bar([0., 0., 1280., 960.], [0, 0, 0, 64]);
        self.pic(LIST, [10., -13., 448., 103.]);
        self.bar([0., 88., 278., 380.], [0, 0, 0, 130]);
        self.image(STRIP + 7, [0., 77., 300., 408.], [0., 0., 1., 1.], [255, 255, 255, 132]);
        self.pic(front::face(f.players[0].fighter), [92., 164., 112., 120.]);
        self.body(154., 358., 30., Align::Center, WHITE, &format!("{} / {}", row + 1, cmds.len()));
        let start = (row / 6) * 6;
        for (j, c) in cmds.iter().skip(start).take(6).enumerate() {
            let y = 86. + j as f32 * 128.;
            let selected = row == start + j;
            let color = if selected { [170, 15, 14, 141] } else { [0, 0, 0, 143] };
            let rim = if selected { [244, 95, 95, 140] } else { [138, 138, 138, 75] };
            self.bar([296., y, 953., 127.], color);
            for r in [[296., y, 953., 3.], [296., y + 124., 953., 3.], [296., y, 3., 127.], [1246., y, 3., 127.]] {
                self.bar(r, rim);
            }
            self.body(354., y + 24., 31., Align::Left, WHITE, &c.name);
            self.icons(c, y + 63.);
        }
        let c = &cmds[row];
        self.bar([0., 877., 1280., 52.], [0, 0, 0, 161]);
        self.buttons(350., 904., true);
        self.letters(430., 904., "PLAY DEMO", WHITE, Align::Left);
        self.buttons(690., 904., false);
        self.letters(770., 904., "CANCEL", WHITE, Align::Left);
        if f.training.inputs {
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
                self.body(98., 552., 29., Align::Left, GOLD, "COUNTER HIT");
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
            self.body(64., 248., 25., Align::Left, WHITE, &format!("TOTAL   {}   /   LIFE   {}", p.damage, q.hp));
        }
        if t.inputs {
            let inputs: Vec<_> = f.history.iter().copied().filter(|&x| x != 0).map(moves::describe).collect();
            self.body(54., 875., 26., Align::Left, WHITE, &inputs.join("    "));
        }
        if t.analysis {
            self.body(
                64.,
                303.,
                24.,
                Align::Left,
                WHITE,
                &format!("DISTANCE   {:.2}      FRAME   {}", p.pos.distance(q.pos), p.frame),
            );
        }
    }
}
