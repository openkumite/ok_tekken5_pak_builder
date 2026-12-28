//! Disc menus and battle UI use the reference 4:3 viewport.
#[path = "front.rs"]
mod front;
#[path = "letters.rs"]
mod letters;
#[path = "training.rs"]
mod training;
use crate::{
    COLUMNS, Catalog, MENU, Page, Session,
    fight::{Mode, Phase},
};
use kumite_sdk::{Align, Draw, Row};

type Color = [u8; 4];
const WHITE: Color = [255; 4];
const HUD_TINT: Color = [228, 228, 228, 255];
const FULL: [f32; 4] = [0., 0., 1., 1.];

// Life is quantized to 259 columns in the 640-wide game image. Round
// before scaling so that both players lose the same columns on each hit.
fn life_width(hp: f32) -> f32 {
    2. * (259. * hp / f32::from(crate::fight::LIFE)).round()
}
const GOLD: Color = [255, 193, 69, 255];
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
pub const FONT: u32 = 500;
pub const ARENA: u32 = 510;
pub const VS: u32 = 530;
pub const BADGE: u32 = 540;
pub const TEAM: u32 = 620;
pub const VERSUS: u32 = 621;
pub const TRAIN: u32 = 630;
pub const STRIP: u32 = 650;
pub const LEVEL: u32 = 450;
pub const TITLE: u32 = 50;
pub const BACK: u32 = 51;

struct Screen {
    out: Vec<Draw>,
    scale: f32,
    sy: f32,
    left: f32,
    top: f32,
}
impl Screen {
    fn xy(&self, x: f32, y: f32) -> [f32; 2] {
        [self.left + x * self.scale, self.top + y * self.sy]
    }
    fn rect(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let [x, y] = self.xy(x, y);
        [x, y, w * self.scale, h * self.sy]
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
            size: size * self.sy,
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
    fn pic(&mut self, id: u32, r: [f32; 4]) {
        self.image(id, r, FULL, WHITE);
    }
    fn gauge(&mut self, f: &crate::fight::Fight, i: usize) {
        let p = f.players[i];
        let flip = i == 1;
        let uv = if flip { [1., 0., -1., 1.] } else { FULL };
        let x = if flip { 702. } else { 18. };
        self.image(HUD + 20 + i as u32, [if flip { 1084. } else { -16. }, 99., 212., 87.], FULL, HUD_TINT);
        self.image(HUD + 11, [x, 40.5, 560., 69.], uv, HUD_TINT);
        // The two fills have different transparent borders. Keep the
        // texture fixed relative to the clock and clip at the outside edge.
        let mut fill = |slot, inner: f32, outer: f32, [u, v, du, dv]: [f32; 4], tint| {
            if outer <= inner {
                return;
            }
            let width = outer - inner;
            let start = u + du * (1. - inner / 518.);
            let span = du * width / 518.;
            let (left, uv) =
                if flip { (714. + inner, [start, v, -span, dv]) } else { (566. - outer, [start - span, v, span, dv]) };
            self.image(HUD + slot, [left, 65., width, 34.], uv, tint);
        };
        let hp = life_width(f32::from(p.hp));
        if let Some((edge, t)) = p.trail() {
            let alpha = (t * 430.).min(255.) as u8;
            let green = (t * 190. + 64.) as u8;
            // The outermost column is part of the bevel.
            fill(12, hp, life_width(edge) - 2., [5. / 264., 0., 259. / 264., 1.], [228, green, 228, alpha]);
        }
        fill(13, 0., hp, [3. / 264., 3.5 / 24., 257. / 264., 15.4 / 24.], HUD_TINT);
        if f.mode != Mode::Practice {
            let w = 176. + 32. * f32::from(f.goal - 1);
            self.image(HUD + 13 + u32::from(f.goal), [if flip { 707. } else { 573. - w }, 104., w, 52.], uv, HUD_TINT);
        }
        for n in 0..f.wins[i] {
            let x = if flip { 701. + 32. * f32::from(n) } else { 527. - 32. * f32::from(n) };
            self.image(HUD + 19, [x, 103., 48., 52.], FULL, HUD_TINT);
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
        self.image(
            HUD + 22 + n as u32,
            [if flip { 1239. - w } else { 45. }, if tall { 104. } else { 112.5 }, w, if tall { 54. } else { 36. }],
            FULL,
            HUD_TINT,
        );
    }
    fn announce(&mut self, id: u32, w: f32, h: f32, t: f32) {
        let z = 1. + (1. - (t / 7.).min(1.)).powi(2) * 0.7;
        let (w, h) = (w * z, h * z);
        self.image(ROUND + id, [640. - w / 2. + 3., 460. - h / 2. + 7., w, h], [0., 0., 1., 1.], [0, 0, 0, 166]);
        self.pic(ROUND + id, [640. - w / 2., 460. - h / 2., w, h]);
    }
    fn battle(&mut self, data: &Catalog, g: &Session) {
        let Some(f) = &g.game else { return };
        if f.arena == 5 && f.preview().is_none() {
            // The original night scene has a blue haze in front of the actors.
            self.bar([0., 0., 1280., 960.], [53, 65, 106, 43]);
        }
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
        if let Some(row) = f.list {
            self.commands(f, row);
            return;
        }
        if f.paused {
            if f.mode == Mode::Practice {
                self.training(f);
            } else {
                self.bar([0., 0., 1280., 960.], [0, 0, 0, 116]);
                self.pic(PAUSE, [24., -14., 290., 102.]);
                self.body(
                    640.,
                    848.,
                    25.,
                    Align::Center,
                    WHITE,
                    "Enter    Resume          J    Restart          Esc    Mode Select",
                );
            }
            return;
        }
        let numeric = f.mode == Mode::Practice && f.training.stats == 2;
        if !numeric {
            for i in 0..2 {
                self.gauge(f, i);
            }
        }
        if f.mode == Mode::Practice {
            if !numeric {
                self.image(HUD + 10, [583., 46., 124., 77.], FULL, HUD_TINT);
            }
            self.stats(f);
        } else {
            let n = f.time.div_ceil(60);
            for (x, d) in [(575., n / 10), (639., n % 10)] {
                self.image(HUD + u32::from(d), [x, 43., 70., 76.], FULL, HUD_TINT);
            }
        }
        match f.phase {
            Phase::Ready(n) if n > 68 => {
                if f.wins == [1, 1] {
                    self.pic(ROUND + 64, [322., 423., 296., 76.]);
                    self.pic(ROUND + 63, [632., 423., 342., 76.]);
                } else {
                    self.pic(ROUND + 63, [385., 415., 406., 92.]);
                    self.pic(ROUND + 53 + u32::from(f.round.min(9)), [806., 402., 118., 118.]);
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
            self.body(640., 894., 25., Align::Center, WHITE, "Enter    Continue          Esc    Mode Select");
        } else if f.mode == Mode::Demo {
            self.body(640., 906., 24., Align::Center, GOLD, "DEMO");
        } else if let Some(row) = f.preview() {
            self.preview_commands(f, row);
        } else if f.mode == Mode::Arcade {
            let caption = match g.cursor {
                2 => format!("{}   {:02}.{:02}", g.bout + 1, g.elapsed / 60, (g.elapsed % 60) * 100 / 60),
                5 => format!("WINS  {}", g.bout),
                _ => format!("STAGE   {}", g.bout + 1),
            };
            self.body(640., 171., 23., Align::Center, WHITE, &caption);
        }
    }
}

pub fn draw(data: &Catalog, g: &Session, [w, h]: [f32; 2]) -> Vec<Draw> {
    let scale = (w / 1280.).min(h / 720.);
    let mut s = if g.page == Page::Gallery || g.page == Page::Clear {
        Screen { out: vec![], scale, sy: scale, left: (w - scale * 1280.) * 0.5, top: (h - scale * 720.) * 0.5 }
    } else if g.page == Page::Battle {
        Screen { out: vec![], scale: w / 1280., sy: h / 960., left: 0., top: 0. }
    } else {
        let scale = (w / 1280.).min(h / 960.);
        Screen { out: vec![], scale, sy: scale, left: (w - scale * 1280.) * 0.5, top: (h - scale * 960.) * 0.5 }
    };
    match g.page {
        Page::Title => {
            s.pic(TITLE, [0., 0., 1280., 960.]);
            if g.time % 75 < 55 {
                s.pic(TITLE + 2, [280., 752., 720., 69.]);
            }
        }
        Page::Menu | Page::Options => s.menu(g),
        Page::Select(_) | Page::Stage | Page::Versus(_) => s.roster(data, g),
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
            s.center(
                282.,
                40.,
                GOLD,
                match g.cursor {
                    4 => format!("TEAM {} WINS", if g.team[0] >= 3 { 2 } else { 1 }),
                    5 => format!("SURVIVAL    {} WINS", g.bout),
                    2 => format!("TIME ATTACK   {} WINS   {:.2} SEC", g.bout, g.elapsed as f32 / 60.),
                    _ => "BATTLE CLEAR".to_owned(),
                },
            );
            s.center(
                402.,
                63.,
                WHITE,
                data.roster[g.picks[usize::from(g.cursor == 4 && g.team[0] >= 3)].id].name.to_uppercase(),
            );
            s.footer("Enter    Return to main menu");
        }
    }
    // Large portraits extend beyond the virtual screen. Mask them at its edge.
    if s.left > 0. || s.top > 0. {
        for at in [[0., 0., s.left, h], [w - s.left, 0., s.left, h], [0., 0., w, s.top], [0., h - s.top, w, s.top]] {
            if at[2] > 0. && at[3] > 0. {
                s.out.push(Draw::Rect { at, round: 0., color: [0, 0, 0, 255] });
            }
        }
    }
    s.out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gauge_edges_at_measured_damage_totals() {
        for (damage, edge) in [
            (0, 1232),
            (22, 1152),
            (25, 1142),
            (35, 1106),
            (43, 1078),
            (44, 1074),
            (50, 1052),
            (80, 944),
            (113, 826),
            (144, 714),
        ] {
            let width = life_width(f32::from(crate::fight::LIFE - damage));
            assert_eq!(714. + width, edge as f32);
            assert_eq!(566. - width, (1280 - edge) as f32);
        }
    }
}
