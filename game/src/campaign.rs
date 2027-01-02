//! The meters of Tekken Force, its stage cards and its clear screens. The
//! pictures and their places are those of Tekken 4, measured on 640 by 448.
use super::*;
use crate::fight::raid::{ASK, BOSS, FULL as LIFE, HEROES, Raid, STAGES, Scene, What};
use glam::Vec3;

const X: f32 = 2.;
const Y: f32 = 960. / 448.;
const BLUE: Color = [128, 144, 255, 255];
const ORANGE: Color = [255, 140, 23, 255];
// The best score of a fresh save.
const RECORD: u32 = 30_000;
const DIGITS: u32 = FORCE + 18;

// The colours that lines of text go through.
fn cycling(t: u32) -> Color {
    let list = [WHITE, GOLD, ORANGE, [255, 74, 58, 255], [255, 120, 220, 255], [110, 160, 255, 255]];
    list[(t / 4) as usize % list.len()]
}

impl Screen {
    fn part(&mut self, k: u32, [x, y, w, h]: [f32; 4], uv: [f32; 4], tint: Color) {
        self.image(FORCE + k, [x * X, y * Y, w * X, h * Y], uv, tint);
    }

    pub(super) fn campaign(&mut self, data: &Catalog, g: &Session, aspect: f32) {
        let Some(r) = g.raid() else { return };
        if r.f.paused {
            return self.battle_pause(&r.f);
        }
        let card = data.force.as_ref().is_some_and(|f| f.stages[r.stage].card.is_some());
        match r.scene {
            Scene::Card => self.mission_card(g, r, card),
            Scene::Play | Scene::Down(_) => {
                let (scale, left) = (self.scale, self.left);
                self.meters(data, g, r, aspect);
                (self.scale, self.left) = (scale, left);
            }
            Scene::Clear => self.stage_clear(r, card),
            Scene::Continue => self.ask(r, card),
            Scene::Over => {
                self.bar([0., 0., 1280., 960.], [0, 0, 0, 255]);
                self.announced("GAME OVER", 440., WHITE);
                self.body(640., 540., 34., Align::Center, GOLD, &format!("TOTAL SCORE   {}", r.total()));
            }
            Scene::Won => self.all_clear(r, card),
        }
        self.waiting(g);
    }

    fn announced(&mut self, text: &str, y: f32, color: Color) {
        self.body(643., y + 3., 64., Align::Center, [0, 0, 0, 255], text);
        self.body(640., y, 64., Align::Center, color, text);
    }

    fn backdrop(&mut self, light: u8, card: bool) {
        self.bar([0., 0., 1280., 960.], [0, 0, 0, 255]);
        if card {
            self.image(CARD, [0., 116., 1280., 728.], FULL, [light, light, light, 255]);
        }
    }

    fn mission_card(&mut self, g: &Session, r: &Raid, card: bool) {
        // The picture has the number and the name of the stage on it.
        let light = if g.loading { 255 } else { 255 - (r.clock.saturating_sub(200) * 8).min(255) as u8 };
        self.backdrop(light, card);
        if !card {
            self.announced(&format!("STAGE {}", r.stage + 1), 440., [light, light, light, 255]);
        }
        if g.loading {
            self.body(1220., 900., 30., Align::Right, GOLD, "LOADING");
        }
    }

    // One and two are beside the clock. The others have a row above them.
    fn force_bar(&mut self, seat: usize, life: f32) {
        let (right, y) = (seat % 2 == 1, 405. - 42. * (seat / 2) as f32);
        let uv = if right { [1., 0., -1., 1.] } else { FULL };
        self.part(4, [if right { 352. } else { 24. }, y, 264., 20.], uv, WHITE);
        let fill = life.clamp(0., 1.);
        if fill > 0. {
            let x = if right { 363. } else { 29. + 248. * (1. - fill) };
            let uv = if right { [1., 0., -fill, 1.] } else { [1. - fill, 0., fill, 1.] };
            self.part(1, [x, y + 6., 248. * fill, 8.], uv, WHITE);
        }
    }

    fn who(&self, data: &Catalog, r: &Raid, i: usize) -> String {
        let id = r.seats[i].player.fighter;
        data.roster.get(id).map_or("TEKKEN FORCE".into(), |p| p.name.to_uppercase())
    }

    fn meters(&mut self, data: &Catalog, g: &Session, r: &Raid, aspect: f32) {
        let lens = crate::view::raid_lens(r, aspect);
        self.over_heads(g, r, &lens, aspect);
        // The buttons of a touch screen take both sides. Stay between them.
        if self.touch && aspect > 4. / 3. {
            let whole = 1280. * self.scale;
            self.scale = 960. * self.sy * 4. / 3. / 1280.;
            self.left += (whole - 1280. * self.scale) * 0.5;
        }
        let coop = r.heroes > 1;
        // The counters stay above the names of a group.
        let lift = if coop { 22. + 42. * ((r.heroes - 1) / 2) as f32 } else { 0. };
        self.part(15, [34., 381.8 - lift, 136. * 0.917, 24. * 0.8], FULL, BLUE);
        for (i, c) in format!("{:06}", r.rules.score.min(999_999)).bytes().enumerate() {
            let at = [113.3 + 15.6 * i as f32, 385.2 - lift, 16. * 0.917, 19. * 0.8];
            self.part(5 + u32::from(c - b'0'), at, FULL, BLUE);
        }
        let share = |life: u16, full: u16| f32::from(life) / f32::from(full.max(1));
        if coop {
            for i in 0..r.heroes {
                let life = r.seats[i].life();
                self.force_bar(i, share(life, LIFE));
                let (right, y) = (i % 2 == 1, 398. - 42. * (i / 2) as f32);
                let (x, align) = if right { (606., Align::Right) } else { (34., Align::Left) };
                let seat = g.raid_seat(i);
                let text = format!("{}P  {}", seat + 1, self.who(data, r, i));
                self.body(x * X, y * Y, 26., align, group::SOLO[seat.min(HEROES - 1)], &text);
                if life == 0 {
                    let x = if right { 484. } else { 156. };
                    self.body(x * X, (y + 17.) * Y, 30., Align::Center, WHITE, "KO");
                }
            }
        } else {
            self.force_bar(0, share(r.seats[0].life(), LIFE));
            if let Some(t) = r.target() {
                self.force_bar(1, share(r.seats[t].life(), r.seats[t].full));
                self.body(606. * X, 398. * Y, 24., Align::Right, WHITE, &self.who(data, r, t));
            }
        }
        let n = (r.rules.timer.div_ceil(60)).min(99);
        for (i, d) in [n / 10, n % 10].into_iter().enumerate() {
            let at = [(289. + 27. * i as f32) * X, 393. * Y, 30. * X, 32. * Y];
            let flash = n <= 10 && (r.f.ticks / 8).is_multiple_of(2);
            let tint = if flash { [255, 90, 70, 255] } else { WHITE };
            self.image(DIGITS, at, [d as f32 / 12., 0., 1. / 12., 1.], tint);
        }
        // A large gold figure for ten soldiers and a small one for each more.
        // Alone, they stand above the opponent's name.
        let lift = if coop { lift } else { 15. };
        let mut x = 598.3;
        for (k, count, [w, h], step) in
            [(2, r.rules.kills / 10, [24., 48.], 16.), (3, r.rules.kills % 10, [16., 32.], 12.)]
        {
            for _ in 0..count {
                self.part(k, [x - w / 2., 401.5 - lift - h * 0.933, w, h * 0.933], FULL, WHITE);
                x -= step;
            }
            x += 4.;
        }
        if r.chain.links > 0 {
            let t = f32::from(r.chain.flash.clamp(0, 128)) / 128.;
            let tint = [255, (128. + 127. * t) as u8, (255. * t) as u8, 255];
            let dx = f32::from(r.chain.slide);
            self.part(17, [34. + dx, 362.3 - lift, 136. * 0.917, 24. * 0.8], FULL, tint);
            let links = r.chain.links.min(99);
            for (d, x) in [(links / 10, 124.3), (links % 10, 140.9)] {
                self.part(16, [x + dx, 365. - lift, 16.5, 16.], [d as f32 / 12., 0., 1. / 12., 1.], tint);
            }
        }
        for e in &r.extras {
            let left = f32::from(e.left);
            let slide = 20. * ((left - 55.).max(0.) + (13. - left).max(0.));
            let (x, y) = ((608. + slide) * X, (107. + 20. * f32::from(e.row)) * Y);
            self.body(x, y, 34., Align::Right, WHITE, &format!("+{} SEC.", e.seconds));
        }
        if !r.extras.is_empty() {
            self.body(608. * X, 86. * Y, 34., Align::Right, GOLD, "TIME BONUS");
        }
        match r.scene {
            Scene::Play if r.clock < 70 => self.announced("FIGHT!", 400., WHITE),
            Scene::Down(true) if r.clock > 20 => self.announced("K.O.", 400., WHITE),
            Scene::Down(false) => {
                let text = if r.rules.timer == 0 { "TIME UP" } else { "K.O." };
                self.announced(text, 400., WHITE);
            }
            _ => {}
        }
    }

    // Points, items and the life of the opponent at their places.
    fn over_heads(&mut self, g: &Session, r: &Raid, lens: &crate::view::Lens, aspect: f32) {
        for n in &r.notes {
            let Some([x, y]) = lens.project(n.at, aspect) else { continue };
            let (text, color) = match n.what {
                What::Points(p) => (p.to_string(), GOLD),
                What::Life(_) => ("LIFE UP".into(), [90, 255, 110, 255]),
                What::Charge => ("CHARGE".into(), ORANGE),
                What::Bonus => ("BONUS".into(), [110, 190, 255, 255]),
            };
            self.body(x + 2., y + 2., 30., Align::Center, [0, 0, 0, 255], &text);
            self.body(x, y, 30., Align::Center, color, &text);
        }
        if r.heroes < 2 {
            return;
        }
        for (i, seat) in r.seats[..r.heroes].iter().enumerate().filter(|(_, s)| s.alive()) {
            let head = |s: &crate::fight::raid::Seat| Vec3::new(s.player.pos.x, s.floor + 2.02, s.player.pos.y);
            let number = g.raid_seat(i);
            let color = group::SOLO[number.min(HEROES - 1)];
            if let Some([x, y]) = lens.project(head(seat), aspect) {
                let corners = vec![self.xy(x - 13., y - 20.), self.xy(x + 13., y - 20.), self.xy(x, y)];
                self.out.push(Draw::Polygon { corners, color });
                self.label(x, y - 34., 24., Align::Center, WHITE, format!("{}P", number + 1));
            }
            let Some(foe) = r.seats.get(seat.foe).filter(|s| seat.foe <= BOSS && s.alive()) else { continue };
            if let Some([x, y]) = lens.project(head(foe), aspect) {
                let fill = (f32::from(foe.life()) / f32::from(foe.full.max(1))).clamp(0., 1.);
                let y = y - 9. * (i as f32);
                self.bar([x - 46., y - 2., 92., 9.], [0, 0, 0, 190]);
                self.image(FORCE + 1, [x - 44., y, 88. * fill, 5.], [1. - fill, 0., fill, 1.], WHITE);
                self.bar([x - 52., y - 2., 5., 9.], color);
            }
        }
    }

    fn line(&mut self, x: f32, y: f32, color: Color, text: &str) {
        self.body(x * X + 3., y * Y + 3., 38., Align::Left, [0, 0, 0, 255], text);
        self.body(x * X, y * Y, 38., Align::Left, color, text);
    }

    fn stage_clear(&mut self, r: &Raid, card: bool) {
        self.backdrop(70, card);
        // One line after the other.
        let shown = r.clock / 24;
        let bonus = r.bonus();
        self.line(112., 104.6, GOLD, &format!("STAGE {} CLEAR", r.stage + 1));
        let mut rows = vec![
            (169., 136., format!("TIME BONUS   {}", bonus[0])),
            (169., 159., format!("LIFE BONUS   {}", bonus[1])),
        ];
        let names = ["SMALL LIFE", "LIFE", "FULL LIFE", "CHARGE", "BONUS"];
        for (row, k) in (0..5).filter(|&k| r.taken[k] > 0).enumerate() {
            let y = 187.5 + 28.1 * row as f32;
            rows.push((169., y, format!("{}  X {}   {}", names[k], r.taken[k], bonus[2 + k])));
        }
        rows.push((240., 327.6, format!("TOTAL   {}", r.totals[r.stage])));
        let count = rows.len() as u32;
        for (x, y, text) in rows.into_iter().take(shown.saturating_sub(1) as usize) {
            self.line(x, y, WHITE, &text);
        }
        if shown > count + 1 && r.stage + 1 < STAGES {
            self.line(180., 361., cycling(r.clock), "ADVANCE TO THE NEXT STAGE");
        }
    }

    fn ask(&mut self, r: &Raid, card: bool) {
        self.backdrop(60, card);
        self.announced("CONTINUE?", 380., WHITE);
        let left = ASK.saturating_sub(r.clock).div_ceil(60).min(10).saturating_sub(1);
        self.announced(&left.to_string(), 500., GOLD);
        let text = self.hint("Enter    Try the stage again", "START    Try the stage again");
        self.body(640., 640., 30., Align::Center, WHITE, text);
    }

    fn all_clear(&mut self, r: &Raid, card: bool) {
        self.backdrop(70, card);
        let shown = (r.clock / 30) as usize;
        self.line(112., 104.6, GOLD, "ALL STAGE CLEAR");
        for (k, total) in r.totals.iter().enumerate().take(shown.saturating_sub(1)) {
            self.line(182., 144. + 40. * k as f32, WHITE, &format!("STAGE {}   {total}", k + 1));
        }
        if shown > STAGES + 1 {
            self.line(182., 305., WHITE, &format!("TOTAL SCORE   {}", r.total()));
            if r.total() > RECORD {
                self.line(290., 344.4, cycling(r.clock), "NEW RECORD!");
            }
        }
    }
}
