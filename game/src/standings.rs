//! Arcade attract tables. The rows sweep in from the right, bottom first.
use super::*;
use crate::arcade::{RANKING_TICKS, TABLE_TICKS, Table};

const TAGS: [&str; crate::FIGHTERS] = [
    "PAU", "LAW", "LEI", "KIN", "YOS", "NIN", "HWO", "XIA", "CHR", "EDD", "JIN", "JUL", "KUM", "PAN", "BRY", "HEI",
    "KAZ", "LEE", "STE", "MAR", "MOK", "JAC", "ROG", "ANN", "WAN", "GAN", "ASK", "BRU", "BAE", "DVJ", "RAV", "FEN",
    "JNP",
];

impl Screen {
    pub(super) fn rankings(&mut self, data: &Catalog, g: &Session) {
        let table = Table::at(g.time);
        let guest = |id: usize| data.guests.as_ref()?.tags.get(id - TAGS.len()).map(String::as_str);
        let tag = |id: usize| TAGS.get(id).copied().or_else(|| guest(id)).unwrap_or_default();
        self.credits(g.time);
        self.letters(42., 29., if g.time % 170 < 85 { "PRESS P1 START" } else { "FREE PLAY" }, WHITE, Align::Left);
        self.slash([-99., 54., 1215., 118.], 99., [4, 4, 6, 235]);
        self.slash([-80., 60., 1194., 103.], 92., [106, 111, 119, 215]);
        self.slash([-71., 67., 1181., 87.], 83., [21, 27, 39, 238]);
        self.pic(TITLE + 3, [28., 48., 326., 130.]);
        let (id, w) = match table {
            Table::Time => (22, 492.),
            Table::Survival => (23, 780.),
            Table::Usage => (21, 666.),
        };
        self.pic(BOARD + id, [720. - w / 2., 41., w, 142.]);

        let standings = g.arcade.standings(table);
        let page = TABLE_TICKS / 4;
        let first = 15 - 5 * ((g.time % TABLE_TICKS) / page) as usize;
        let tick = g.time % page;
        for row in 0..5 {
            let i = first + row;
            let (id, value) = standings[i];
            let t = tick as f32 - 12. * (4 - row) as f32;
            let opacity = (t / 26.).min((144. - t) / 25.).clamp(0., 1.);
            if opacity == 0. {
                continue;
            }
            let x = 1260. * (1. - opacity).powi(2);
            let y = 246. + row as f32 * 140.;
            let tint = [255, 255, 255, (opacity * 255.) as u8];
            let at = self.rect([x + 36., y - 65., 1310., 130.]);
            self.out.push(Draw::Rect { at, round: 64. * self.sy, color: [5, 5, 9, (opacity * 154.) as u8] });
            self.bar([x + 98., y - 56., 1182., 4.], [152, 158, 169, (opacity * 90.) as u8]);
            self.bar([x + 98., y + 50., 1182., 4.], [152, 158, 169, (opacity * 78.) as u8]);
            let ordinal = match i {
                0 | 1 => i,
                2 => 69,
                _ => i - 1,
            };
            self.image(BOARD + ordinal as u32, [x + 74., y - 51., 133., 102.], FULL, tint);
            let pic = x + if table == Table::Usage { 240. } else { 808. };
            self.image(front::face(id), [pic, y - 51., 92., 101.], [0.09, 0.09, 0.82, 0.82], tint);
            self.body(pic + 76., y + 36., 23., Align::Center, tint, tag(id));
            if table == Table::Usage {
                self.body(x + 586., y, 41., Align::Right, tint, &format!("{}.{}%", value / 10, value % 10));
                let width = (value as f32 * 0.606).max(4.);
                self.image(
                    BOARD + 19,
                    [x + 1280. - width, y - 40., width, 80.],
                    FULL,
                    [255, 255, 255, (opacity * 205.) as u8],
                );
            } else {
                self.body(x + 220., y, 44., Align::Left, tint, tag(id));
                if table == Table::Time {
                    let time = format!("{:02}'{:02}''{:02}", value / 3600, value / 60 % 60, value % 60 * 100 / 60);
                    self.body(x + 1058., y, 42., Align::Center, tint, &time);
                } else {
                    self.body(x + 1042., y, 44., Align::Right, tint, &value.to_string());
                    self.body(x + 1051., y + 6., 30., Align::Left, tint, "WINS");
                }
            }
        }
        let fade = g.time.min(RANKING_TICKS.saturating_sub(g.time));
        if fade < 25 {
            self.bar([0., 0., 1280., 960.], [0, 0, 0, 255 - (10 * fade) as u8]);
        }
    }
}
