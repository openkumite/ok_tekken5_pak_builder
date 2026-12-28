// Disc menu coordinates normalized to the 1280 by 960 emulator viewport.
use super::*;
use crate::{DIFFICULTIES, GRID, VS_TICKS, grid_index};

const FACES: [u32; 33] = [
    120, 114, 116, 112, 126, 119, 106, 125, 101, 0, 108, 110, 113, 0, 100, 105, 111, 115, 123, 117, 118, 107, 95, 96,
    124, 104, 97, 99, 98, 102, 122, 103, 109,
];
const NAMES: [(u32, u16); 33] = [
    (26, 96),
    (22, 80),
    (24, 72),
    (21, 96),
    (30, 208),
    (25, 96),
    (16, 200),
    (29, 136),
    (14, 160),
    (50, 104),
    (18, 72),
    (19, 120),
    (40, 112),
    (49, 120),
    (13, 120),
    (39, 168),
    (20, 152),
    (23, 72),
    (28, 120),
    (31, 152),
    (45, 160),
    (17, 128),
    (48, 168),
    (42, 104),
    (47, 112),
    (43, 152),
    (12, 120),
    (41, 128),
    (46, 104),
    (44, 168),
    (27, 120),
    (15, 96),
    (51, 168),
];
const CAPTION: [&str; 11] = [
    "Fight through eight stages with your character.\nStory movies are unavailable in this build.",
    "Face a series of computer-controlled opponents.",
    "Defeat eight opponents as quickly as possible.",
    "Fight another player. Press Left or Right to change the opponent.",
    "Choose three fighters per side. The last team standing wins.",
    "Defeat as many opponents as you can with one life bar.",
    "Practice different moves and techniques.\nPress START during play to change various functions and settings.",
    "The action adventure is unavailable in this build.",
    "The original arcade games are unavailable in this build.",
    "View fighter costumes, accessories and animations.",
    "Set the computer opponent's difficulty.",
];
pub(super) fn face(id: usize) -> u32 {
    match id {
        9 => EDDY,
        13 => PANDA,
        _ => SELECT + FACES[id],
    }
}
fn glyph(c: char) -> Option<(u16, u16, u16, u16)> {
    // Ink bounds within texture 12/2, excluding the outline.
    let x = match c {
        'V' => return Some((147, 54, 10, 9)),
        'B' => 162,
        'C' => 176,
        'P' => 190,
        'R' => 204,
        'A' => 220,
        'D' => 234,
        'M' => 248,
        'G' => 262,
        'S' => 296,
        'T' => 310,
        'U' => 324,
        'X' => 338,
        'Y' => 363,
        'O' => 378,
        'Q' => 396,
        'E' => 436,
        'F' => 449,
        'J' => 462,
        'L' => 475,
        'Z' => 488,
        'I' => return Some((288, 56, 2, 8)),
        'W' => return Some((88, 43, 14, 9)),
        'K' => return Some((47, 43, 11, 9)),
        'N' => return Some((165, 43, 11, 9)),
        'H' => return Some((489, 43, 11, 9)),
        '1' => return Some((44, 56, 2, 8)),
        '2' => return Some((77, 56, 10, 8)),
        _ => return None,
    };
    Some((x, 56, if x >= 410 { 9 } else { 10 }, 8))
}
impl Screen {
    pub(super) fn letters(&mut self, x: f32, y: f32, s: &str, color: Color, align: Align) {
        let advance = |c| glyph(c).map_or(14., |(_, _, w, _)| f32::from(w) * 2.08 + 6.);
        let width = s.chars().map(advance).sum::<f32>();
        let mut x = match align {
            Align::Left => x,
            Align::Center => x - width / 2.,
            Align::Right => x - width,
        };
        for c in s.chars() {
            if let Some((u, v, w, h)) = glyph(c) {
                let uv = [(u - 2) as f32 / 504., (v - 1) as f32 / 80., (w + 4) as f32 / 504., (h + 2) as f32 / 80.];
                let r = [x - 4., y - 14., (w + 4) as f32 * 2.08, 27.];
                self.image(FONT, r, uv, color);
            } else if c != ' ' {
                self.label(x, y, 29., Align::Left, color, c.to_string());
            }
            x += advance(c);
        }
    }
    pub(super) fn background(&mut self, t: u32) {
        self.pic(ARENA + 13, [0., -36., 1280., 1019.]);
        self.bar([0., 0., 1280., 960.], [72, 81, 116, 20]);
        self.image(ARENA + 12, [287., 581., 705., 120.], [0., 0., 1., 1.], [192, 209, 255, 202]);
        let a = t as f32 * 0.016 + 0.93;
        for i in 0..2 {
            let sign = if i == 0 { 1. } else { -1. };
            self.image(
                ARENA + 3,
                [if i == 0 { -165. } else { 1000. }, 72., 454., 454.],
                [0., 0., 1., 1.],
                [255, 246, 217, (208. + 46. * (a * sign).sin()) as u8],
            );
            let x = 640. + sign * 520. * a.sin();
            let end = 640. + sign * 400. * (a - 0.89).sin();
            let corners =
                vec![self.xy(x - 8., 0.), self.xy(x + 8., 0.), self.xy(end + 1., 641.), self.xy(end - 1., 641.)];
            let halo =
                vec![self.xy(x - 45., 0.), self.xy(x + 45., 0.), self.xy(end + 3., 641.), self.xy(end - 3., 641.)];
            self.out.push(Draw::Polygon { corners: halo, color: [38, 179, 248, 28] });
            self.out.push(Draw::Polygon { corners, color: [97, 219, 255, 67] });
            self.image(ARENA + 5, [x - 194., 0., 388., 495.], [0., 0., 1., 1.], [255, 255, 255, 131]);
            self.image(
                ARENA + 7 + i,
                [if i == 0 { -75. } else { 1030. }, 4., 334., 342.],
                [0., 0., 1., 1.],
                [255, 225, 190, (199. + 55. * a.cos()) as u8],
            );
        }
    }
    pub(super) fn row(&mut self, i: usize, selected: bool, text: &str) {
        let y = 102. + 55.7 * i as f32;
        self.image(MODE + 2, [80., y - 34., 1200., 69.], [0., 0., 1., 1.], [255, 255, 255, 200]);
        if selected {
            self.image(MODE + 4, [80., y - 50., 1200., 100.], [0., 0., 1., 1.], [255, 255, 255, 226]);
        }
        self.letters(110., y, text, if selected { [255, 239, 0, 255] } else { [203, 207, 222, 255] }, Align::Left);
    }
    pub(super) fn menu(&mut self, g: &Session) {
        let options = g.page == Page::Options;
        self.background(g.time);
        if options {
            self.pic(MODE + 5, [13., -13., 576., 102.]);
        } else {
            self.pic(MODE + 3, [12., -13., 400., 102.]);
        }
        let (rows, cursor): (&[&str], _) = if options { (&DIFFICULTIES, g.pending_level) } else { (&MENU, g.cursor) };
        for (i, text) in rows.iter().enumerate() {
            self.row(i, i == cursor, text);
        }
        if !options && g.cursor == 3 {
            self.letters(1212., 269., if g.solo { "CPU" } else { "PLAYER" }, [52, 255, 22, 255], Align::Right);
        }
        self.bar([0., 787., 1280., 173.], [0, 0, 0, 144]);
        self.bar([0., 786., 1280., 1.], [255, 255, 255, 55]);
        let description;
        let caption = if options {
            let level = ["Easy", "Medium", "Hard", "Very Hard", "Ultra Hard"][cursor];
            let detail =
                ["for beginners", "for intermediates", "for experienced players", "for experts", "maximum difficulty"]
                    [cursor];
            description = format!(
                "Set CPU difficulty by pressing Up or Down.\nBegin game on {level} ({detail}).\nPress Enter to apply.\nYou can change this setting in Options."
            );
            description.as_str()
        } else {
            CAPTION[cursor]
        };
        if !options {
            self.letters(46., 810., rows[cursor], [255, 140, 23, 255], Align::Left);
        }
        for (j, line) in caption.lines().enumerate() {
            self.body(
                45.,
                if options { 811. } else { 849. } + 38. * j as f32,
                30.,
                Align::Left,
                if g.unavailable { GOLD } else { WHITE },
                line,
            );
        }
    }
    pub(super) fn roster(&mut self, data: &Catalog, g: &Session) {
        let versus = matches!(g.page, Page::Versus(_));
        let vs_time = g.time.saturating_sub(g.versus_lead());
        let stage = g.page == Page::Stage;
        let side = if let Page::Select(i) = g.page { i } else { 1 };
        self.background(g.time);
        for (i, &p) in g.picks.iter().enumerate().take(side + 1) {
            let x = if i == 0 { 320. } else { 960. };
            let w = if versus { 1140. } else { 964. };
            let shift = if i == 0 { 81. } else { -97. };
            let uv = if i == 0 { [0., 0., 1., 1.] } else { [1., 0., -1., 1.] };
            if data.model(p).portrait.is_some() {
                self.image(
                    p.id as u32,
                    [x + shift - w / 2., if versus { -68. } else { 2. }, w, w * 1.06],
                    uv,
                    [238, 238, 238, 255],
                );
            } else {
                self.pic(face(p.id), [x - 184., 72., 368., 394.]);
            }
            let (id, width) = NAMES[p.id];
            let w = f32::from(width) * 2.;
            if !versus || vs_time >= 24 {
                self.pic(SELECT + id, [x - w / 2., if versus { 821. } else { 405. }, w, 69.]);
            }
        }
        if versus {
            if g.time < g.versus_lead() {
                // Hold the paired portraits during the announcer lines.
                self.bar([0., 0., 1280., 960.], [0, 0, 0, ((g.time as f32 / g.versus_lead() as f32) * 190.) as u8]);
                return;
            }
            let t = vs_time as f32 / VS_TICKS as f32;
            let scale = 1. + (1. - (t * 5.).min(1.)).powi(3);

            let flash = (1. - (t - 0.14).abs() / 0.12).clamp(0., 1.);
            if flash > 0. {
                self.bar([0., 0., 1280., 960.], [255, 255, 255, (235. * flash) as u8]);
            }
            // The white transition washes out the portraits behind the badge.
            self.pic(VS, [640. - 256. * scale, 480. - 162. * scale, 512. * scale, 324. * scale]);
            let mode = match g.cursor {
                0 => 71,
                1 => 63,
                2 => 62,
                5 => 61,
                _ => 0,
            };
            if g.cursor == 6 {
                self.body(640., 122., 43., Align::Center, WHITE, "PRACTICE");
            } else if mode != 0 {
                self.pic(BADGE + mode, [456., 61., 368., 103.]);
            } else {
                self.pic(if g.cursor == 4 { TEAM } else { VERSUS }, [461., 61., 358., 103.]);
            }
            return;
        }
        self.pic(SELECT + 1, [400., 44., 480., 34.]);
        let time = (if stage {
            10u32
        } else if side == 1 {
            20
        } else {
            30
        })
        .saturating_sub(g.time / 60);
        for (x, n) in [(576., time / 10), (640., time % 10)] {
            self.pic(SELECT + 2 + n, [x, 91., 64., 69.]);
        }
        if stage {
            let n = g.arena;
            let frame = [173., 553., 304., 274.];
            if n < 15 {
                self.pic(SELECT + 52 + n as u32, frame);
            } else {
                // The disc has a second Final Stage card. Keep its frame
                // for the two extra arenas which have no selection card.
                self.pic(SELECT + 94, frame);
                if n == 17 {
                    self.bar([201., 575., 248., 226.], [30, 32, 42, 255]);
                    self.out.push(Draw::Polygon {
                        corners: vec![
                            self.xy(255., 663.),
                            self.xy(395., 663.),
                            self.xy(423., 731.),
                            self.xy(227., 731.),
                        ],
                        color: [127, 125, 128, 255],
                    });
                }
            }
            let (id, w) = match n {
                0..=14 => (
                    [67, 69, 68, 70, 71, 72, 73, 74, 75, 76, 77, 78, 79, 80, 81][n],
                    [152., 136., 80., 112., 112., 152., 104., 112., 88., 88., 120., 88., 144., 72., 96.][n],
                ),
                _ => (93, 104.),
            };
            if n < 16 {
                self.pic(SELECT + id, [325. - w, 756., w * 2., 68.]);
            } else {
                self.body(325., 792., 27., Align::Center, WHITE, &data.stages[n].name);
            }
            for (x, uv) in [(79., [1., 0., -1., 1.]), (485., [0., 0., 1., 1.])] {
                self.image(SELECT + 89, [x, 664., 80., 51.], uv, WHITE);
            }
            return;
        }
        let pos = |n: usize| (104. + (n % COLUMNS) as f32 * 96., 529. + (n / COLUMNS) as f32 * 114.);
        let cur = grid_index(g.picks[side].id);
        for (n, &id) in GRID.iter().enumerate() {
            if !data.selectable(n) && matches!(n, 0 | 10) {
                continue;
            }
            let (x, y) = pos(n);
            let hidden = !data.selectable(n);
            let tint = if n == cur { WHITE } else { [231, 231, 231, 255] };
            self.image(if hidden { SELECT + 127 } else { face(id) }, [x, y, 112., 120.], [0., 0., 1., 1.], tint);
        }
        let (x, y) = pos(cur);
        let cpu = side == 1 && (g.cursor == 6 || g.solo);
        let (frame, glow) = if cpu {
            (91, 92)
        } else if side == 0 {
            (33, 36)
        } else {
            (34, 37)
        };
        let r = [x, y - 34., 112., 154.];
        self.pic(SELECT + frame, r);
        self.image(
            SELECT + glow,
            r,
            [0., 0., 1., 1.],
            [255, 255, 255, (185. + 68. * (g.time as f32 * 0.125).sin()) as u8],
        );
        let who = g.picks[side];
        if g.cursor == 4 || who.costume > 0 {
            let info = if g.cursor == 4 {
                format!("TEAM   {} / 3", g.team_slot + 1)
            } else {
                format!("COSTUME   {}", who.costume + 1)
            };
            self.body(640., 496., 24., Align::Center, GOLD, &info);
        }
    }
}
