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
        self.label(920., 100., 18., Align::Left, GOLD, "OPENKUMITE    /    ALPHA");
        self.label(920., 153., 40., Align::Left, WHITE, "GAME MODE");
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
    fn select(&mut self, data: &Catalog, g: &Session, side: usize) {
        let who = g.picks[side];
        let color = if side == 0 { RED } else { BLUE };
        self.image(BACK, [0., 0., 1280., 720.], [0., 0., 1., 1.], [140, 140, 145, 255]);
        self.bar([0., 0., 1280., 720.], [2, 4, 15, 152]);
        self.slash([-48., 35., 665., 59.], 16., color);
        self.label(60., 64., 30., Align::Left, WHITE, format!("{}    /    CHOOSE P{}", MENU[g.cursor], side + 1));
        for (i, f) in data.roster.iter().enumerate() {
            let x = 56. + (i % COLUMNS) as f32 * 111.;
            let y = 121. + (i / COLUMNS) as f32 * 86.;
            let selected = i == who.id;
            let r = [x, y, 105., 80.];
            self.bar(r, if selected { color } else { [27, 34, 50, 240] });
            if data.fighters[f.first].portrait.is_some() {
                self.image(i as u32, r, [0., 0., 0.78, 0.6], if selected { WHITE } else { [195, 205, 220, 255] });
            } else {
                self.label(x + 52., y + 40., 17., Align::Center, WHITE, "JINPACHI");
            }
            if selected {
                self.out.push(Draw::Frame { at: self.rect(r), width: 4. * self.scale, color: GOLD, round: 0. });
            }
        }
        let f = &data.roster[who.id];
        if data.model(who).portrait.is_some() {
            self.image(who.id as u32, [744., 42., 594., 584.], [0., 0., 1., 1.], WHITE);
        }
        self.slash([711., 515., 632., 122.], 27., INK);
        self.slash([711., 515., 7., 122.], 27., color);
        self.label(766., 554., 36., Align::Left, WHITE, f.name.to_uppercase());
        self.label(
            758.,
            601.,
            20.,
            Align::Left,
            GOLD,
            format!("COSTUME   {:02} / {:02}       {} MOTIONS", who.costume + 1, f.count, data.model(who).clips.len()),
        );
        self.footer("Arrows    Fighter          /          U  I    Costume          /          Enter    Confirm          /          Esc    Back");
    }
    fn battle(&mut self, data: &Catalog, g: &Session) {
        let Some(f) = &g.game else { return };
        for i in 0..2 {
            let p = f.players[i];
            let x = if i == 0 { 55. } else { 709. };
            let align = if i == 0 { Align::Left } else { Align::Right };
            let left = if i == 0 { x + 22. } else { x + 498. };
            self.slash([x - 8., 22., 532., 76.], 18., INK);
            self.label(left, 44., 23., align, WHITE, data.roster[p.fighter].name.to_uppercase());
            self.bar([x, 66., 516., 20.], [68, 43, 48, 255]);
            let w = f32::from(p.hp) * 5.16;
            let start = if i == 0 { x + 516. - w } else { x };
            self.bar([start, 66., w, 20.], if i == 0 { RED } else { BLUE });
            self.bar([start, 66., w, 5.], [255, 255, 255, 100]);
            for k in 0..2 {
                let x = if i == 0 { x + 454. + k as f32 * 25. } else { x + 10. + k as f32 * 25. };
                self.slash([x, 38., 16., 12.], 4., if f.wins[i] > k { GOLD } else { [72, 72, 85, 255] });
            }
            if p.combo > 1 {
                self.label(left, 140., 28., align, GOLD, format!("{} HITS", p.combo));
            }
        }
        self.bar([588., 20., 104., 82.], INK);
        let timer = if f.mode == Mode::Practice { "--".into() } else { format!("{:02}", f.time.div_ceil(60)) };
        self.center(60., 52., WHITE, timer);
        let message = if f.paused {
            Some("PAUSED".into())
        } else {
            match f.phase {
                Phase::Ready(n) => Some(if n > 24 { format!("ROUND {}", f.round) } else { "FIGHT".into() }),
                Phase::Result(_) => Some(f.winner().map_or_else(
                    || "DRAW".to_string(),
                    |i| format!("{} WINS", data.roster[f.players[i].fighter].name.to_uppercase()),
                )),
                Phase::Play => None,
            }
        };
        if let Some(title) = message {
            self.slash([310., 286., 640., 91.], 24., INK);
            self.center(330., 44., GOLD, title);
        }
        if f.paused {
            self.footer("Enter    Resume          /          J    Restart          /          Esc    Main menu");
        } else if f.finished() && matches!(f.phase, Phase::Result(45..)) {
            self.footer("Enter    Continue          /          Esc    Main menu");
        } else if f.mode == Mode::Demo {
            self.footer("DEMO          /          Enter    Take control          /          Esc    Main menu");
        } else if f.mode == Mode::Practice {
            self.footer("U  I    Punch          /          J  K    Kick          /          Down + kick    Low          /          Back    Guard");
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
