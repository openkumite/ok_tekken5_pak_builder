//! Lay out HUD and selection screens in a centered 1280 x 720 safe area.
use crate::{
    COLUMNS, Catalog, MENU, Page, Session,
    fight::{Mode, Phase},
};
use kumite_sdk::{Align, Draw, Row};

type Color = [u8; 4];
const WHITE: Color = [255; 4];
const GOLD: Color = [255, 193, 69, 255];
const GREY: Color = [187, 191, 206, 255];
const INK: Color = [10, 11, 18, 235];
const RED: Color = [209, 40, 32, 255];
const BLUE: Color = [29, 114, 212, 255];
pub const HUD: u32 = 100;
pub const ROUND: u32 = 200;
pub const SELECT: u32 = 300;
pub const PAUSE: u32 = 430;
pub const LIST: u32 = 431;
pub const EDDY: u32 = 432;
pub const PANDA: u32 = 433;
pub const MODE: u32 = 440;
pub const LEVEL: u32 = 450;
pub const TITLE: u32 = 50;
pub const BACK: u32 = 51;

struct Screen {
    out: Vec<Draw>,
    scale: f32,
    left: f32,
    top: f32,
}
impl Screen {
    fn xy(&self, x: f32, y: f32) -> [f32; 2] {
        [self.left + x * self.scale, self.top + y * self.scale]
    }
    fn rect(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let [x, y] = self.xy(x, y);
        [x, y, w * self.scale, h * self.scale]
    }
    fn bar(&mut self, r: [f32; 4], color: Color) {
        self.out.push(Draw::Rect { at: self.rect(r), round: 0., color });
    }
    fn slash(&mut self, [x, y, w, h]: [f32; 4], bias: f32, color: Color) {
        let corners = vec![self.xy(x + bias, y), self.xy(x + w + bias, y), self.xy(x + w, y + h), self.xy(x, y + h)];
        self.out.push(Draw::Polygon { corners, color });
    }
    fn image(&mut self, i: u32, r: [f32; 4], from: [f32; 4], tint: Color) {
        self.out.push(Draw::Image { texture: i, at: self.rect(r), from, tint });
    }
    fn label(&mut self, x: f32, y: f32, size: f32, align: Align, color: Color, text: impl Into<String>) {
        self.out.push(Draw::Text {
            text: text.into(),
            at: self.xy(x, y),
            size: size * self.scale,
            align,
            row: Row::Middle,
            mono: false,
            color,
        });
    }
    fn center(&mut self, y: f32, size: f32, color: Color, text: impl Into<String>) {
        self.label(640., y, size, Align::Center, color, text);
    }
    fn footer(&mut self, text: &str) {
        self.bar([0., 662., 1280., 58.], INK);
        self.bar([0., 662., 1280., 1.], [255, 255, 255, 60]);
        self.center(690., 20., WHITE, text);
    }
    fn menu(&mut self, g: &Session) {
        self.image(TITLE, [0., 0., 840., 662.], [0., 0., 1., 1.], WHITE);
        self.bar([840., 0., 4., 662.], RED);

        self.pic(MODE + 3, [880., 86., 361., 88.]);
        for (i, name) in MENU.iter().enumerate() {
            let active = i == g.cursor;
            let y = 225. + 67. * i as f32;
            let x = 915. - 10. * i as f32;
            if active {
                self.slash([x - 12., y - 28., 435., 56.], 13., RED);
                self.slash([x - 19., y - 28., 5., 56.], 13., GOLD);
            }
            self.label(x + 12., y, 17., Align::Left, if active { WHITE } else { GREY }, format!("0{}", i + 1));
            self.label(x + 56., y, 26., Align::Left, if active { WHITE } else { GREY }, *name);
        }
        self.label(909., 591., 19., Align::Left, GOLD, "ENTER    Select mode");
        self.footer("Arrows    Change mode          /          K    Quick fight          /          J    Watch demo");
    }
    fn pic(&mut self, id: u32, r: [f32; 4]) {
        self.image(id, r, [0., 0., 1., 1.], WHITE);
    }
    fn select(&mut self, data: &Catalog, g: &Session, side: usize) {
        // File 81 has its own order. The two alternate fighters use their
        // independent theater portraits, absent from the select atlas.
        let faces = [
            120, 114, 116, 112, 126, 119, 106, 125, 101, 0, 108, 110, 113, 0, 100, 105, 111, 115, 123, 117, 118, 107,
            95, 96, 124, 104, 97, 99, 98, 102, 122, 103, 109,
        ];
        let who = g.picks[side];
        self.image(BACK, [0., 0., 1280., 720.], [0., 0., 1., 1.], [140, 160, 192, 255]);
        self.bar([0., 0., 1280., 720.], [0, 0, 8, 85]);
        self.pic(SELECT + 1, [396., 34., 488., 34.]);
        for i in 0..2 {
            let p = g.picks[i];
            let on = i == side || side == 1;
            let x = if i == 0 { -55. } else { 824. };
            let r = [x, 110., 510., 530.];
            let fighter = &data.roster[p.id];
            if data.model(p).portrait.is_some() {
                let uv = if i == 0 { [0., 0., 1., 1.] } else { [1., 0., -1., 1.] };
                self.image(p.id as u32, r, uv, if on { WHITE } else { [85, 94, 112, 210] });
            } else {
                self.pic(SELECT + 109, [x + 125., 192., 260., 260.]);
            }
            let left = if i == 0 { 28. } else { 914. };
            let color = if i == 0 { RED } else { BLUE };
            self.slash([left, 511., 326., 92.], 19., INK);
            self.slash([left, 510., 326., 5.], 19., color);
            self.label(left + 171., 544., 26., Align::Center, WHITE, fighter.name.to_uppercase());
            self.label(
                left + 169.,
                580.,
                18.,
                Align::Center,
                if on { GOLD } else { GREY },
                format!(
                    "{}    /    COSTUME  {:02} / {:02}",
                    if i == 0 {
                        "P1"
                    } else if g.cursor == 1 {
                        "P2"
                    } else {
                        "CPU"
                    },
                    p.costume + 1,
                    fighter.count
                ),
            );
        }
        let base = |i: usize| {
            (393. + (i % COLUMNS) as f32 * 83. + if i >= 30 { 124.5 } else { 0. }, 100. + (i / COLUMNS) as f32 * 86.)
        };
        for (i, face) in faces.into_iter().enumerate() {
            let (x, y) = base(i);
            let pic = if face == 0 { if i == 9 { EDDY } else { PANDA } } else { SELECT + face };
            self.image(pic, [x, y, 79., 79.], [0., 0., 1., 1.], if i == who.id { WHITE } else { [222, 229, 248, 255] });
        }
        for i in 0..=side {
            let (x, y) = base(g.picks[i].id);
            let offset = if i == 0 {
                0
            } else if g.cursor == 1 {
                1
            } else {
                58
            };
            let blink = (g.time as f32 * 0.16).sin() * 37. + 204.;
            self.image(
                SELECT + 36 + i as u32,
                [x - 10., y - 15., 100., 109.],
                [0., 0., 1., 1.],
                [255, 255, 255, blink as u8],
            );
            self.pic(SELECT + 33 + offset, [x - 9., y - 20., 96., 112.]);
        }
        self.center(638., 21., WHITE, format!("{}     /     CHOOSE P{}", MENU[g.cursor], side + 1));
        self.footer("Arrows    Fighter          /          U  I    Costume          /          Enter    Confirm          /          Esc    Back");
    }
    fn gauge(&mut self, f: &crate::fight::Fight, i: usize) {
        let p = f.players[i];
        let flip = i == 1;
        let uv = if flip { [1., 0., -1., 1.] } else { [0., 0., 1., 1.] };
        let x = if flip { 690. } else { 30. };
        self.image(HUD + 11, [x, 17., 560., 64.], uv, WHITE);
        for (value, tex) in [(p.trail, 12), (p.hp, 13)] {
            let fill = f32::from(value) / f32::from(crate::fight::LIFE);
            let width = 516. * fill;
            let left = if flip { x + 8. } else { x + 552. - width };
            let uv = if flip { [0.99, 0., -fill * 0.98, 1.] } else { [0.99 - fill * 0.98, 0., fill * 0.98, 1.] };
            let (y, h) = if tex == 12 { (37., 32.) } else { (29., 48.) };
            if width > 0. {
                self.image(HUD + tex, [left, y, width, h], uv, WHITE)
            }
        }
        self.image(HUD + 15, [if flip { x + 8. } else { x + 344. }, 71., 208., 48.], uv, WHITE);
        for n in 0..f.wins[i] {
            let x = if flip { x + 2. + 32. * f32::from(n) } else { x + 510. - 32. * f32::from(n) };
            self.pic(HUD + 19, [x, 69., 46., 46.]);
        }
        // Eddy follows Mokujin in the gauge file.
        let n = match p.fighter {
            9 => 20,
            10..=20 => p.fighter - 1,
            k => k,
        };
        let widths = [
            48, 40, 32, 48, 96, 48, 96, 64, 80, 32, 48, 56, 64, 56, 88, 64, 32, 56, 72, 80, 64, 64, 88, 56, 64, 80, 56,
            64, 56, 88, 56, 48, 88,
        ];
        let tall = matches!(n, 11 | 12 | 14 | 19 | 20 | 22 | 23 | 24 | 25 | 27 | 28 | 29 | 32);
        let w = widths[n] as f32 * 2.;
        self.pic(
            HUD + 22 + n as u32,
            [if flip { 1207. - w } else { 73. }, if tall { 72. } else { 76. }, w, if tall { 48. } else { 32. }],
        );
        let start = if flip { 1200. } else { 80. };
        let align = if flip { Align::Right } else { Align::Left };
        if p.combo > 1 || f.mode == Mode::Practice && p.combo != 0 {
            self.slash([if flip { 952. } else { 60. }, 124., 260., 40.], 9., [0, 0, 0, 152]);
            self.label(
                start,
                144.,
                21.,
                align,
                GOLD,
                format!("{} HIT{}     {} DAMAGE", p.combo, if p.combo > 1 { "S" } else { "" }, p.damage),
            );
        }
        if f.mode == Mode::Practice
            && p.combo != 0
            && let Some(level) = p.level
        {
            let id = match level {
                1 => 2,
                5 => 0,
                _ => 1,
            };
            self.pic(LEVEL + id, [if flip { 828. } else { 328. }, 112., 124., 62.]);
        }
        if p.counter {
            self.label(start, 185., 20., align, GOLD, "COUNTER HIT");
        }
    }
    fn announce(&mut self, id: u32, w: f32, h: f32, t: f32) {
        let z = 1. + (1. - (t / 7.).min(1.)).powi(2) * 0.7;
        let (w, h) = (w * z, h * z);
        self.image(ROUND + id, [640. - w / 2. + 3., 343. - h / 2. + 7., w, h], [0., 0., 1., 1.], [0, 0, 0, 166]);
        self.pic(ROUND + id, [640. - w / 2., 343. - h / 2., w, h]);
    }
    fn battle(&mut self, data: &Catalog, g: &Session) {
        let Some(f) = &g.game else { return };
        if let Some((side, frame)) = f.entrance()
            && !f.paused
        {
            let x = if side == 0 { 42. } else { 750. };
            let t = (f32::from(frame) / 16.).min(1.);
            let x = x + if side == 0 { -1. } else { 1. } * (1. - t).powi(2) * 555.;
            self.slash([x, 566., 466., 68.], 18., INK);
            self.slash([x + 18., 562., 466., 5.], 3., if side == 0 { RED } else { BLUE });
            self.label(
                x + 243.,
                601.,
                31.,
                Align::Center,
                WHITE,
                data.roster[f.players[side].fighter].name.to_uppercase(),
            );
            self.label(1230., 680., 17., Align::Right, WHITE, "START    Skip");
            return;
        }
        for i in 0..2 {
            self.gauge(f, i);
        }
        if f.mode == Mode::Practice {
            self.pic(HUD + 10, [583., 29., 114., 63.]);
        } else {
            let n = f.time.div_ceil(60);
            for (x, d) in [(578., n / 10), (637., n % 10)] {
                self.pic(HUD + u32::from(d), [x, 23., 66., 68.]);
            }
        }
        if let Some(row) = f.list {
            let b = f.book(0);
            let cmd = &b.commands[row];
            self.bar([0., 0., 1280., 720.], [4, 7, 15, 196]);
            self.pic(LIST, [435., 42., 410., 61.]);
            let top = row.saturating_sub(3).min(b.commands.len().saturating_sub(8));
            for (j, c) in b.commands.iter().enumerate().skip(top).take(8) {
                let y = 142. + (j - top) as f32 * 54.;
                self.slash([146., y - 24., 965., 49.], 12., if j == row { RED } else { INK });
                self.label(184., y, 18., Align::Left, GOLD, format!("{:03}", j + 1));
                self.label(249., y, 22., Align::Left, WHITE, &c.name);
                let line = crate::moves::notation(c);
                self.label(
                    1086.,
                    y,
                    19.,
                    Align::Right,
                    WHITE,
                    if line.len() > 34 { format!("{}...", &line[..31]) } else { line },
                );
            }
            self.center(
                600.,
                21.,
                GOLD,
                format!("{}    /    {}     •     {}", row + 1, b.commands.len(), crate::moves::status(b, cmd)),
            );
            self.footer(
                "Arrows    Browse          /          Enter    Play recorded inputs          /          Esc    Back",
            );
            return;
        }
        if f.paused {
            self.bar([0., 0., 1280., 720.], [0, 0, 0, 106]);
            self.pic(PAUSE, [472., 270., 336., 110.]);
            if f.mode == Mode::Practice && !f.book(0).commands.is_empty() {
                self.footer("Enter    Resume          /          K    Command list          /          J    Restart          /          Esc    Menu");
            } else {
                self.footer("Enter    Resume          /          J    Restart          /          Esc    Main menu");
            }
            return;
        }
        match f.phase {
            Phase::Ready(n) if n > 68 => {
                if f.wins == [1, 1] {
                    self.pic(ROUND + 64, [322., 303., 296., 76.]);
                    self.pic(ROUND + 63, [632., 303., 342., 76.]);
                } else {
                    self.pic(ROUND + 63, [385., 295., 406., 92.]);
                    self.pic(ROUND + 53 + u32::from(f.round.min(9)), [806., 282., 118., 118.]);
                }
            }
            Phase::Ready(n) if n > 29 => self.announce(52, 620., 120., f32::from(68 - n)),
            Phase::Ready(n) => self.announce(51, 578., 142., f32::from(29 - n)),
            Phase::Result(n) => {
                if n < 48 {
                    let (id, w, h) = if f.time == 0 {
                        (3, 630., 147.)
                    } else if f.winner().is_none() {
                        (28, 774., 125.)
                    } else if f.players.iter().any(|p| p.hp == crate::fight::LIFE) {
                        (5, 707., 151.)
                    } else {
                        (27, 451., 180.)
                    };
                    self.announce(id, w, h, f32::from(n));
                } else if let Some(i) = f.winner() {
                    let label = if f.mode == Mode::Solo || f.mode == Mode::Arcade {
                        if i == 0 { "YOU WIN".to_string() } else { "YOU LOSE".to_string() }
                    } else {
                        format!("{} WINS", data.roster[f.players[i].fighter].name.to_uppercase())
                    };
                    if label == "YOU WIN" || label == "YOU LOSE" {
                        self.pic(ROUND + if i == 0 { 12 } else { 50 }, [360., 480., 260., 94.]);
                        self.pic(ROUND + if i == 0 { 13 } else { 14 }, [634., 480., 286., 94.]);
                    } else {
                        self.slash([335., 475., 600., 82.], 20., INK);
                        self.center(516., 36., GOLD, label);
                    }
                } else {
                    self.announce(4, 498., 123., f32::from(n))
                }
            }
            Phase::Play | Phase::Intro(_) => {}
        }
        if f.finished() && matches!(f.phase, Phase::Result(45..)) {
            self.footer("Enter    Continue          /          Esc    Main menu");
        } else if f.mode == Mode::Demo {
            self.footer("DEMO          /          Enter    Take control          /          Esc    Main menu");
        } else if f.mode == Mode::Practice {
            if let Some((row, _, _)) = f.playback {
                self.footer(&format!(
                    "REPLAY     /     {}        •        Any move to take over",
                    f.book(0).commands[row].name
                ))
            } else if f.book(0).commands.is_empty() {
                self.footer("U  I    Punch          /          J  K    Kick          /          Enter    Pause")
            } else {
                self.footer("1  2  3  4    U  I  J  K          /          Enter then K    Command list          /          Esc    Main menu")
            }
        } else if f.mode == Mode::Arcade {
            self.label(640., 688., 19., Align::Center, WHITE, format!("FIGHT   {} / {}", g.bout + 1, crate::LADDER));
        }
    }
}

pub fn draw(data: &Catalog, g: &Session, [w, h]: [f32; 2]) -> Vec<Draw> {
    let scale = (w / 1280.).min(h / 720.);
    let mut s = Screen { out: vec![], scale, left: (w - scale * 1280.) * 0.5, top: (h - scale * 720.) * 0.5 };
    if matches!(g.page, Page::Menu | Page::Select(_) | Page::Clear) {
        s.out.push(Draw::Rect { at: [0., 0., w, h], round: 0., color: [10, 10, 15, 255] });
    }
    match g.page {
        Page::Menu => s.menu(g),
        Page::Select(side) => s.select(data, g, side),
        Page::Stage => {
            s.slash([290., 34., 700., 80.], 18., INK);
            s.center(
                75.,
                32.,
                WHITE,
                format!("<    {:02}     {}    >", g.arena + 1, data.stages[g.arena].name.to_uppercase()),
            );
            for delta in -3..=3 {
                let index = crate::cycle(g.arena, delta, data.stages.len());
                let x = 635. + delta as f32 * 124.;
                let id = SELECT
                    + match index {
                        0..=14 => 52 + index as u32,
                        15 | 16 => 94,
                        _ => 127,
                    };
                let size = if delta == 0 { 135. } else { 102. };
                let rect = [x - size / 2., 589. - size * 0.42, size, size * 0.84];
                s.image(id, rect, [0., 0., 1., 1.], if delta == 0 { WHITE } else { [166, 180, 203, 235] });
                if delta == 0 {
                    s.out.push(Draw::Frame { at: s.rect(rect), width: 3. * s.scale, color: GOLD, round: 3. * s.scale });
                }
            }
            s.footer("Arrows    Arena          /          Enter    Fight          /          Esc    Back");
        }
        Page::Gallery => {
            let fighter = data.model(g.picks[0]);
            let (name, frames) = &fighter.clips[g.clip];
            s.slash([-40., 30., 394., 114.], 24., INK);
            s.label(34., 66., 26., Align::Left, WHITE, &fighter.name);
            s.label(
                34.,
                108.,
                19.,
                Align::Left,
                GOLD,
                format!("{name}     {} frames     {} / {}", frames, g.clip + 1, fighter.clips.len()),
            );
            if let Some(item) = data.worn(g) {
                s.slash([990., 30., 320., 62.], 18., INK);
                s.label(1234., 61., 21., Align::Right, WHITE, format!("ITEM   {}", item.code));
            }
            s.bar([0., 656., 1280., 6.], INK);
            let length = frames.saturating_sub(1).max(1);
            s.bar([0., 656., 1280. * (g.time % length) as f32 / length as f32, 6.], GOLD);
            if g.paused {
                s.footer("PAUSED       /       U  I    Skip 10 clips       /       J    Play       /       K    Item       /       Enter    Back");
            } else {
                s.footer("Arrows    Camera       /       U  I    Motion       /       J    Pause       /       K    Arena       /       Enter    Back");
            }
        }
        Page::Battle => s.battle(data, g),
        Page::Clear => {
            s.image(BACK, [0., 0., 1280., 720.], [0., 0., 1., 1.], WHITE);
            s.center(282., 40., GOLD, "ARCADE CLEAR");
            s.center(402., 63., WHITE, data.roster[g.picks[0].id].name.to_uppercase());
            s.footer("Enter    Return to main menu");
        }
    }
    s.out
}
