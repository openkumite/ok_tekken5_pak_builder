// Disc menu coordinates normalized to the 1280 by 960 emulator viewport.
use super::*;
use crate::{DIFFICULTIES, ROWS, VS_TICKS};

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
const CAPTION: [&str; MENU.len()] = [
    "Follow your character's story through nine stages.\nFace their rivals and the final boss.",
    "Face a series of computer-controlled opponents.",
    "Defeat eight opponents as quickly as possible.",
    "Fight another player. Press Left or Right to change the opponent.",
    "Choose three fighters per side. The last team standing wins.",
    "Defeat as many opponents as you can with one life bar.",
    "Practice different moves and techniques.\nPress START during play to change various functions and settings.",
    "Enter Laboratory A as Jin and fight your way past the guards.\nLeft or Right selects co-op or a stage to explore with a free camera.",
    "The original arcade games are unavailable in this build.",
    "View fighter costumes, accessories and animations.",
    "Set the computer opponent's difficulty.",
    "Four fighters in one arena, in two teams or everyone for themselves.\nThe computer takes the seats without a controller.",
    "Play with others over the network. One player hosts.\nThe others enter the address of that device.",
    "Fight through four stages of soldiers and beat each boss.\nLeft or Right sets the number of players.",
    "Exit Tekken 5.",
];
pub(super) fn face(id: usize) -> u32 {
    match id {
        9 => EDDY,
        13 => PANDA,
        _ => FACES.get(id).map_or(GUEST + id as u32 - FACES.len() as u32, |n| SELECT + n),
    }
}
// The corner of a face on the page.
pub(super) fn place(data: &Catalog, n: usize) -> [f32; 2] {
    let (columns, size) = (data.columns(), face_size(data));
    let x = 632. + (-48. * columns as f32 + (n % columns) as f32 * 96.) * size;
    [x, 529. + (n / columns) as f32 * 114. * size]
}
// More than thirteen columns only fit on the page in a smaller size.
pub(super) fn face_size(data: &Catalog) -> f32 {
    (13. / data.columns() as f32).min(1.)
}
// Texture 12/2 holds this alphabet twice, and its letters start on different
// rows. Entries give x, the first row of ink and the width without the outline.
// Those of the larger alphabet are nine rows high.
const CHARS: &str = "0123456789():ABCDEFGHIJKLMNOPQRSTUVWXYZ";
#[rustfmt::skip]
const GLYPHS: [(u16, u16, u16); CHARS.len()] = [
    (378,55,10), (319,41,4), (77,56,10), (410,56,10), (3,44,10), (92,56,10), (105,56,10),
    (119,56,10), (133,56,10), (423,56,10), (14,57,4), (22,57,4), (222,67,3), (414,43,11),
    (162,56,10), (176,56,10), (17,44,11), (436,56,9), (449,56,9), (32,44,11), (489,43,11),
    (288,56,2), (462,56,9), (47,44,11), (475,56,9), (429,43,11), (165,43,11), (378,55,10),
    (190,56,10), (396,56,10), (204,56,10), (296,56,10), (310,56,10), (324,56,10), (147,54,10),
    (88,43,14), (341,55,11), (363,55,11), (488,56,9),
];
const INK: f32 = 9.;
fn glyph(c: char) -> Option<(u16, u16, u16)> {
    CHARS.find(c).map(|i| GLYPHS[i])
}
impl Screen {
    pub(super) fn letters(&mut self, x: f32, y: f32, s: &str, color: Color, align: Align) {
        self.spaced_letters(x, y, s, color, align, 6.);
    }
    pub(super) fn spaced_letters(&mut self, x: f32, y: f32, s: &str, color: Color, align: Align, spacing: f32) {
        let advance = |c: char| {
            if c.is_ascii_digit() { 28. } else { glyph(c).map_or(14., |(_, _, w)| f32::from(w) * 2.08 + spacing) }
        };
        let width = s.chars().map(advance).sum::<f32>();
        let mut x = match align {
            Align::Left => x,
            Align::Center => x - width / 2.,
            Align::Right => x - width,
        };
        for c in s.chars() {
            if let Some((u, v, w)) = glyph(c) {
                // One more row above and below for the outline.
                let uv = [(u - 2) as f32 / 504., (v - 1) as f32 / 80., (w + 4) as f32 / 504., (INK + 2.) / 80.];
                let r = [x - 4. + if c == '1' { 6. } else { 0. }, y - 14., (w + 4) as f32 * 2.08, (INK + 2.) * 2.7];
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
        self.row_at(102. + 55.7 * i as f32, selected, text);
    }
    pub(super) fn row_at(&mut self, y: f32, selected: bool, text: &str) {
        self.image(MODE + 2, [80., y - 34., 1200., 69.], [0., 0., 1., 1.], [255, 255, 255, 200]);
        if selected {
            self.image(MODE + 4, [80., y - 50., 1200., 100.], [0., 0., 1., 1.], [255, 255, 255, 226]);
        }
        self.letters(110., y, text, if selected { [255, 239, 0, 255] } else { [203, 207, 222, 255] }, Align::Left);
    }
    pub(super) fn menu(&mut self, data: &Catalog, g: &Session) {
        let options = g.page == Page::Options;
        self.background(g.time);
        if options {
            self.pic(MODE + 5, [13., -13., 576., 102.]);
        } else {
            self.pic(MODE + 3, [12., -13., 400., 102.]);
        }
        let (rows, cursor): (&[&str], _) = if options { (&DIFFICULTIES, g.pending_level) } else { (&MENU, g.cursor) };
        // The disc's menu has fewer rows. Move them closer together.
        let height = |id: usize| 96. + 46. * ROWS.iter().position(|&r| r == id).unwrap_or(0) as f32;
        for (i, text) in rows.iter().enumerate() {
            if options {
                self.row(i, i == cursor, text);
            } else {
                self.row_at(height(i), i == cursor, text);
            }
        }
        if !options && g.cursor == 3 {
            self.letters(1212., height(3), if g.solo { "CPU" } else { "PLAYER" }, [52, 255, 22, 255], Align::Right);
        }
        if !options && cursor == crate::FORCE && data.force.is_some() {
            let n = g.party.players;
            let text = format!("{n} PLAYER{}", if n == 1 { "" } else { "S" });
            self.letters(1212., height(cursor), &text, [52, 255, 22, 255], Align::Right);
        }
        if !options && cursor == 7 && data.within.as_ref().is_some_and(|a| !a.stages.is_empty()) {
            let choice = g
                .tour
                .as_ref()
                .map_or_else(|| if g.coop { "CO-OP" } else { "PLAY" }.to_owned(), |t| format!("STAGE {}", t.stage + 1));
            self.letters(1212., height(7), &choice, [52, 255, 22, 255], Align::Right);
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
                "Set CPU difficulty by pressing Up or Down.\nBegin game on {level} ({detail}).\nPress {} to apply.\nYou can change this setting in Options.",
                self.hint("Enter", "START")
            );
            description.as_str()
        } else if cursor == 7
            && let (Some(t), Some(assets)) = (&g.tour, &data.within)
        {
            let stage = &assets.stages[t.stage];
            description = format!(
                "Explore {} with a free camera. {} rooms.\nLeft or Right changes stage. Select Play to return to the fight.",
                stage.name,
                stage.rooms.len()
            );
            description.as_str()
        } else if cursor == 7 && g.coop {
            "Enter Laboratory A with up to four players or CPU partners.\nNetwork Play has this mode too."
        } else if cursor == 7 && g.unavailable {
            "Rebuild the pak from your disc to play Laboratory A."
        } else if cursor == crate::FORCE && g.unavailable {
            "Add a Tekken 4 disc in the pak builder to play Tekken Force."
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
    pub(super) fn stage_card(&mut self, data: &Catalog, n: usize, shift: f32) {
        let frame = [shift + 173., 553., 304., 274.];
        if let Some(game) = &data.stages[n].game {
            self.bar(frame, [18, 20, 28, 255]);
            if data.stages[n].picture.is_some() {
                // A wider card than those of the first disc.
                self.pic(CARD, [shift + 173., 590., 304., 171.]);
            } else {
                self.body(shift + 325., 675., 60., Align::Center, GOLD, "4");
            }
            self.body(shift + 325., 572., 22., Align::Center, GOLD, &game.to_uppercase());
        } else if n < 15 {
            self.pic(SELECT + 52 + n as u32, frame);
        } else {
            // The disc has a second Final Stage card. Keep its frame
            // for the two extra arenas which have no selection card.
            self.pic(SELECT + 94, frame);
            if n == 17 {
                self.bar([shift + 201., 575., 248., 226.], [30, 32, 42, 255]);
                self.out.push(Draw::Polygon {
                    corners: vec![
                        self.xy(shift + 255., 663.),
                        self.xy(shift + 395., 663.),
                        self.xy(shift + 423., 731.),
                        self.xy(shift + 227., 731.),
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
            self.pic(SELECT + id, [shift + 325. - w, 756., w * 2., 68.]);
        } else {
            self.body(shift + 325., 792., 27., Align::Center, WHITE, &data.stages[n].name);
        }
        for (x, uv) in [(79., [1., 0., -1., 1.]), (485., [0., 0., 1., 1.])] {
            self.image(SELECT + 89, [shift + x, 664., 80., 51.], uv, WHITE);
        }
    }
    pub(super) fn faces(&mut self, data: &Catalog, chosen: &[usize]) {
        let size = face_size(data);
        for n in 0..data.slots() {
            let id = data.fighter_at(n);
            if !data.shown(n) || !data.selectable(n) && matches!(id, 9 | 13) {
                continue;
            }
            let [x, y] = place(data, n);
            let hidden = !data.selectable(n);
            let tint = if chosen.contains(&n) { WHITE } else { [231, 231, 231, 255] };
            self.image(
                if hidden { SELECT + 127 } else { face(id) },
                [x, y, 112. * size, 120. * size],
                [0., 0., 1., 1.],
                tint,
            );
        }
    }
    // The frame around a face: red, blue or the computer's.
    pub(super) fn cursor(&mut self, data: &Catalog, n: usize, kind: usize, time: u32) {
        let (frame, glow) = [(33, 36), (34, 37), (91, 92)][kind];
        let [x, y] = place(data, n);
        let size = face_size(data);
        let r = [x, y - 34. * size, 112. * size, 154. * size];
        self.pic(SELECT + frame, r);
        self.image(
            SELECT + glow,
            r,
            [0., 0., 1., 1.],
            [255, 255, 255, (185. + 68. * (time as f32 * 0.125).sin()) as u8],
        );
    }
    fn plate(&self, id: usize) -> (u32, f32) {
        match NAMES.get(id) {
            Some(&(n, width)) => (SELECT + n, f32::from(width)),
            None => self.guest(id, 0),
        }
    }
    pub(super) fn nameplate(&mut self, id: usize, x: f32, y: f32, size: f32) {
        let (texture, width) = self.plate(id);
        let w = width * 2. * size;
        self.pic(texture, [x - w / 2., y + 34.5 * (1. - size), w, 69. * size]);
    }
    pub(super) fn countdown(&mut self, left: u32) {
        self.pic(SELECT + 1, [400., 44., 480., 34.]);
        for (x, n) in [(576., left / 10), (640., left % 10)] {
            self.pic(SELECT + 2 + n, [x, 91., 64., 69.]);
        }
    }
    pub(super) fn roster(&mut self, data: &Catalog, g: &Session) {
        let versus = matches!(g.page, Page::Versus(_));
        let vs_time = g.time.saturating_sub(g.versus_lead());
        let stage = g.page == Page::Stage;
        let side = if let Page::Select(i) = g.page { i } else { 1 };
        self.background(g.time);
        if (g.ranked() || g.story.is_some()) && versus && g.time < g.versus_lead() {
            let start = g.versus_lead() - 40;
            if g.time + 40 > start {
                self.stage_title(g);
            }
            if g.time + 6 >= start {
                self.pic(VS + 1, [88., 394., 1104., 172.]);
            }
            return;
        }
        let count = if g.ranked() && g.arcade.retry { 2 } else { side + 1 };
        for (i, &p) in g.picks.iter().enumerate().take(count) {
            let x = if i == 0 { 320. } else { 960. };
            let w = if versus { 1140. } else { 964. };
            let shift = if i == 0 { 81. } else { -97. };
            let uv = if i == 0 { [0., 0., 1., 1.] } else { [1., 0., -1., 1.] };
            let small = !versus && p.id >= FACES.len();
            if data.model(p).portrait.is_some() {
                self.image(
                    data.look(p) as u32,
                    if small {
                        // The close pictures of the guests end above the faces.
                        [x + shift * 0.55 - 265., 0., 530., 562.]
                    } else {
                        [x + shift - w / 2., if versus { -68. } else { 2. }, w, w * 1.06]
                    },
                    uv,
                    [238, 238, 238, 255],
                );
            } else {
                self.pic(face(p.id), [x - 184., 72., 368., 394.]);
            }
            let (plate, width) = self.plate(data.look(p));
            let w = width * 2.;
            if (!g.ranked() && (!versus || (g.story.is_none() && vs_time >= 24))) || (g.ranked() && !versus && i == 1) {
                self.pic(plate, [x - w / 2., if versus { 821. } else { 405. }, w, 69.]);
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
            if g.ranked() || g.story.is_some() {
                self.stage_title(g);
                if g.ranked() {
                    self.player_card(data, g, 591.);
                }
                let tail = g.versus_duration().saturating_sub(vs_time);
                if tail < 60 {
                    self.bar([0., 0., 1280., 960.], [0, 0, 0, ((60 - tail) * 8).min(255) as u8]);
                }
                return;
            }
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
        if g.ranked() {
            self.credits(g.time);
            self.player_card(data, g, 403.);
        }
        self.countdown(
            (if stage {
                10u32
            } else if side == 1 {
                20
            } else {
                30
            })
            .saturating_sub(g.time / 60),
        );
        if stage {
            self.stage_card(data, g.arena, 0.);
            return;
        }
        let cur = data.slot_of(g.picks[side].id);
        self.faces(data, &[cur]);
        let cpu = side == 1 && (g.cursor == 6 || g.solo);
        self.cursor(data, cur, if cpu { 2 } else { side }, g.time);
        let who = g.picks[side];
        if g.cursor == 4 || (!g.ranked() && who.costume > 0) {
            let info = if g.cursor == 4 {
                format!("TEAM   {} / 3", g.team_slot + 1)
            } else {
                format!("COSTUME   {}", who.costume + 1)
            };
            self.body(640., 496., 24., Align::Center, GOLD, &info);
        }
    }
}

impl Screen {
    pub(super) fn story(&mut self, data: &Catalog, g: &Session) {
        if let Some(card) = g.card(data) {
            self.pic(STORY, [0., 0., 1280., 960.]);
            for (start, y, line) in &card.lines {
                if g.time >= *start {
                    let a = (g.time - start).min(8) * 255 / 8;
                    self.body(140., (*y as f32 + 13.) * 960. / 448., 31., Align::Left, [255, 255, 255, a as u8], line);
                }
            }
            let fade = g.time.min(card.ticks.saturating_sub(g.time)).min(30);
            self.bar([0., 0., 1280., 960.], [0, 0, 0, (255 - 255 * fade / 30) as u8]);
        } else if let Page::Dialogue(when) = g.page {
            if g.performance(data).is_some() {
                // The USA scene is masked to 320 of the 448 source lines.
                // Keep the caption in the bottom matte, even on wide screens.
                let x = self.left / self.scale;
                let y = self.top / self.sy;
                let black = [0, 0, 0, 255];
                self.bar([-x, -y, 1280. + 2. * x, 137. + y], black);
                self.bar([-x, 823., 1280. + 2. * x, 137. + y], black);
                if x > 0. {
                    self.bar([-x, 137., x, 686.], black);
                    self.bar([1280., 137., x, 686.], black);
                }
                self.letters(1241., 29., "STORY BATTLE", WHITE, Align::Right);
                if let Some((_, _, text)) =
                    g.lines(data, when).iter().find(|(start, end, _)| (*start..*end).contains(&g.time))
                {
                    let top = 881. - 21. * text.lines().count().saturating_sub(1) as f32;
                    for (i, line) in text.lines().enumerate() {
                        self.body(640., top + i as f32 * 42., 30., Align::Center, WHITE, line);
                    }
                }
                return;
            }
            self.background(g.time);
            for (i, p) in g.picks.iter().enumerate() {
                if data.model(*p).portrait.is_some() {
                    let (x, uv) = if i == 0 { (-160., FULL) } else { (480., [1., 0., -1., 1.]) };
                    self.image(data.look(*p) as u32, [x, 40., 960., 1017.], uv, WHITE);
                } else {
                    self.pic(face(p.id), [i as f32 * 640. + 100., 180., 440., 470.]);
                }
            }
            self.bar([0., 650., 1280., 310.], [0, 0, 0, 192]);
            self.stage_title(g);
            let lines = g.lines(data, when);
            if let Some((_, _, text)) = lines.iter().find(|(from, to, _)| (*from..*to).contains(&g.time)) {
                for (i, line) in text.lines().enumerate() {
                    self.body(640., 694. + i as f32 * 46., 31., Align::Center, WHITE, line);
                }
            }
        }
        self.bar([0., 876., 1280., 52.], [0, 0, 0, 105]);
        self.pic(PAD + 12, [876., 884., 37., 38.]);
        self.letters(918., 902., "NEXT", WHITE, Align::Left);
        self.body(1052., 905., 20., Align::Left, WHITE, "START");
        self.letters(1241., 902., "SKIP", WHITE, Align::Right);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Letters of one line must neither jump nor lose a row.
    #[test]
    fn the_letters_of_the_menus_stand_on_one_line() -> anyhow::Result<()> {
        if crate::view::tests::disc_catalog()?.is_none() {
            return Ok(());
        }
        let sheet = image::load_from_memory(&crate::view::read("t5/textures/0012_02.png")?)?.to_rgba8();
        for (c, (u, v, w)) in CHARS.chars().zip(GLYPHS).filter(|(c, _)| *c != ':') {
            let ink = |y: u16| {
                (u..u + w).any(|x| {
                    let [r, g, b, a] = sheet.get_pixel(x.into(), y.into()).0;
                    r.max(g).max(b) > 130 && a > 130
                })
            };
            assert!((v..v + INK as u16).all(ink), "{c} has a gap");
            assert!(!ink(v - 1) && !ink(v + INK as u16), "{c} is cut");
        }
        Ok(())
    }
}
