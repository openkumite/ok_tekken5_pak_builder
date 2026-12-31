//! Disc menus and battle UI use the reference 4:3 viewport.
#[path = "cabinet.rs"]
mod cabinet;
#[path = "campaign.rs"]
mod campaign;
#[path = "front.rs"]
mod front;
#[path = "group.rs"]
mod group;
#[path = "letters.rs"]
mod letters;
#[path = "standings.rs"]
mod standings;
#[path = "training.rs"]
mod training;
use crate::{
    Catalog, MENU, Page, Session,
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
pub const PAD: u32 = 670;
pub const BOARD: u32 = 700;
pub const LEVEL: u32 = 450;
pub const TITLE: u32 = 50;
pub const BACK: u32 = 51;
pub const STORY: u32 = 770;
pub const CARD: u32 = 771;
pub const WITHIN: u32 = 780;
pub const FORCE: u32 = 850;
// Faces, names and names of winners, ten each.
pub const GUEST: u32 = 910;

struct Screen {
    // Whether a side wears a costume with a name of its own.
    other: [bool; 2],
    out: Vec<Draw>,
    scale: f32,
    sy: f32,
    left: f32,
    top: f32,
    touch: bool,
    // How wide the names of the guests are.
    guests: Vec<[f32; 2]>,
}
// Where a life gauge is and what belongs to it.
struct Gauge {
    flip: bool,
    size: f32,
    top: f32,
    lightning: bool,
    // The name stays clear of the buttons on a touch screen.
    indent: f32,
    // The lamps for the rounds of a match.
    lamps: Option<u8>,
    wins: u8,
    name: bool,
    // The costume has a name of its own.
    other: bool,
    tint: Color,
}
impl Screen {
    // The plate of a guest, or that of a winner, and its width.
    fn guest(&self, id: usize, kind: usize) -> (u32, f32) {
        let k = id.saturating_sub(crate::FIGHTERS);
        (GUEST + 10 + 10 * kind as u32 + k as u32, self.guests.get(k).map_or(0., |w| w[kind]))
    }
    // The keyboard's keys, or the names of the buttons on a touch screen.
    fn hint(&self, keys: &'static str, pad: &'static str) -> &'static str {
        if self.touch { pad } else { keys }
    }
    fn xy(&self, x: f32, y: f32) -> [f32; 2] {
        [self.left + x * self.scale, self.top + y * self.sy]
    }
    fn rect(&self, [x, y, w, h]: [f32; 4]) -> [f32; 4] {
        let [x, y] = self.xy(x, y);
        [x, y, w * self.scale, h * self.sy]
    }
    fn bar(&mut self, r: [f32; 4], color: Color) {
        let mut at = self.rect(r);
        // A band across the picture reaches the edges of a wider screen.
        if r[0] == 0. && r[2] == 1280. {
            at[0] = 0.;
            at[2] += 2. * self.left;
        }
        if r[1] == 0. && r[3] == 960. {
            at[1] = 0.;
            at[3] += 2. * self.top;
        }
        self.out.push(Draw::Rect { at, round: 0., color });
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
    fn boss_life(&mut self, y: f32, life: f32) {
        self.pic(WITHIN + 43, [360., y - 4., 576., 24.]);
        if life > 0. {
            self.image(WITHIN + 42, [371., y - 4., 552. * life, 24.], [0., 0., life, 1.], WHITE);
        }
    }
    fn laboratory(&mut self, r: &crate::within::Run) {
        use crate::within::{FULL as FULL_GAUGE, LIFE, State, stage::MAP};
        use glam::Vec3Swizzles;
        let me = r.me();
        self.pic(WITHIN + 15, [0., 22., 564., 172.]);
        let life = f32::from(me.jin.hp) / f32::from(LIFE);
        if life > 0. {
            self.image(WITHIN + 12, [139., 61., 402. * life, 25.], [0., 0., life, 1.], WHITE);
        }
        let devil = me.devil.gauge / FULL_GAUGE;
        if devil > 0. {
            // A full gauge calls.
            let glow = devil >= 1. && !me.devil.on && r.ticks % 40 < 20;
            let tint = if glow { [255, 255, 255, 150] } else { WHITE };
            self.image(WITHIN + 30, [139., 86.8, 402. * devil, 25.], [0., 0., devil, 1.], tint);
        }
        self.pic(WITHIN + 41, [235., 134., 48., 48.]);
        self.pic(WITHIN + 45, [280., 146., 23., 23.]);
        for (i, b) in format!("{:06}", r.gold.min(999_999)).bytes().enumerate() {
            self.pic(WITHIN + 40 - u32::from(b - b'0'), [307. + 29. * i as f32, 144., 32., 28.]);
        }
        if me.hits >= 2 {
            self.image(WITHIN + 16, [976., 12., 296., 300.], FULL, [255, 255, 255, 100]);
            for (i, b) in me.hits.to_string().bytes().rev().enumerate() {
                self.pic(WITHIN + 26 - u32::from(b - b'0'), [1090. - 42. * i as f32, 104., 74., 108.]);
            }
            self.pic(WITHIN + 27, [1150., 143., 87., 58.]);
        }
        let (eye, target, fov) = r.lens();
        let lens = crate::view::Lens { eye: eye.into(), target: target.into(), fov, near: 0. };
        for s in &r.shots {
            if let Some([x, y]) = lens.project(s.pos, 4. / 3.) {
                let size = (150. / s.pos.distance(eye.into()).max(1.)).clamp(6., 60.);
                for (k, color) in [(1., [255, 150, 40, 170]), (0.55, [255, 244, 200, 255])] {
                    let k = k * size;
                    let corners = [(0., -k), (k, 0.), (0., k), (-k, 0.)].map(|(a, b)| self.xy(x + a, y + b)).to_vec();
                    self.out.push(Draw::Polygon { corners, color });
                }
            }
        }
        for h in &r.heroes {
            if let Some([from, to]) = h.devil.beam {
                self.beam(&lens, from, to);
            }
            // The change of form goes off like a flash around him.
            if h.devil.flash > 0
                && let Some([x, y]) = lens.project(h.jin.pos + glam::Vec3::Y * 1.05, 4. / 3.)
            {
                let k = f32::from(h.devil.flash) / 24.;
                let w = 1500. * (1.3 - k) / h.jin.pos.distance(eye.into()).max(1.);
                let tint = [255, 255, 255, (k * 255.) as u8];
                self.image(WITHIN + 29, [x - w * 0.5, y - w * 0.5, w, w], FULL, tint);
            }
        }
        if let Some(e) = me.target(&r.foes)
            && let Some([x, y]) = lens.project(e.body.pos + glam::Vec3::Y * 1.17, 4. / 3.)
        {
            let w = 182.;
            self.pic(WITHIN + 11, [x - w * 0.5, y - w * 0.5, w, w]);
        }
        if let Some(r) = r.place.as_ref().and_then(|p| p.reactor.as_ref()) {
            for (at, size) in r.souls() {
                if let Some([x, y]) = lens.project(at, 4. / 3.) {
                    let w = size * 1900. / at.distance(eye.into()).max(1.);
                    self.image(WITHIN + 29, [x - w * 0.5, y - w * 0.5, w, w], FULL, [160, 220, 255, 230]);
                }
            }
            self.boss_life(880., r.life());
        }
        // A boss shows what is left of him.
        for (i, e) in r.foes.iter().filter(|e| e.boss).take(2).enumerate() {
            self.boss_life(880. - 34. * i as f32, f32::from(e.body.hp) / f32::from(e.life));
        }
        // The floor plan stays north-up around the player. Other floors are left out.
        let here = me.jin.pos;
        let (size, half) = (4.2, 108.);
        for &[x, y, z, n] in &r.map {
            if (f32::from(y) - here.y).abs() > 2.6 {
                continue;
            }
            let left = ((f32::from(x) * MAP - here.x) * size).clamp(-half, half);
            let right = ((f32::from(x + n) * MAP - here.x) * size).clamp(-half, half);
            let top = (f32::from(z) * MAP - here.z) * size;
            if right > left && top.abs() < half {
                self.bar([1140. + left, 756. + top, right - left, MAP * size], [210, 214, 220, 86]);
            }
        }
        let on = |p: glam::Vec3| {
            let d = (p - here).xz() * size;
            (d.abs().max_element() < half && (p.y - here.y).abs() < 2.6).then_some([1140. + d.x, 756. + d.y])
        };
        for e in r.foes.iter().filter(|e| e.body.hp > 0) {
            if let Some([x, y]) = on(e.body.pos) {
                self.bar([x - 4., y - 4., 8., 8.], [240, 60, 44, 255]);
            }
        }
        for h in &r.heroes {
            let Some([x, y]) = on(h.jin.pos) else { continue };
            let dir = h.jin.facing;
            let corners = [dir * 12., -dir * 8. + dir.perp() * 8., -dir * 8. - dir.perp() * 8.]
                .into_iter()
                .map(|p| self.xy(x + p.x, y + p.y))
                .collect();
            self.out.push(Draw::Polygon { corners, color: group::SOLO[h.seat] });
        }
        if r.heroes.len() > 1 {
            self.partners(r);
        }
        if r.saved > 0 && r.state == State::Play {
            self.center(560., 40., GOLD, "GAME SAVED");
        }
        if r.blank > 0 {
            self.bar([-640., 0., 2560., 960.], [0, 0, 0, (r.blank * 12).min(255) as u8]);
        }
        let (title, action) = match r.state {
            State::Play => return,
            State::Paused => ("PAUSE", "RESUME"),
            State::Defeat => ("GAME OVER", "RETRY"),
            State::Clear if r.last() => ("DEVIL WITHIN CLEAR", "MODE SELECT"),
            State::Clear => ("STAGE CLEAR", "NEXT STAGE"),
        };
        self.bar([0., 0., 1280., 960.], [0, 0, 0, 110]);
        self.bar([0., 392., 1280., 172.], INK);
        self.center(453., 54., GOLD, title);
        self.center(
            524.,
            24.,
            WHITE,
            format!("START   {action}           {}   MODE SELECT", if self.touch { "SELECT" } else { "BACK" }),
        );
    }

    // From the eyes to where it burns, with the glow of the disc at both ends.
    fn beam(&mut self, lens: &crate::view::Lens, from: glam::Vec3, to: glam::Vec3) {
        // What lies behind the picture has no place in it.
        let ahead = (lens.target - lens.eye).normalize_or_zero();
        let depth = |p: glam::Vec3| (p - lens.eye).dot(ahead);
        let (mut a, mut b) = (from, to);
        let close = 0.3;
        if depth(a) < close && depth(b) < close {
            return;
        }
        if depth(a) < close {
            a = a.lerp(b, (close - depth(a)) / (depth(b) - depth(a)));
        } else if depth(b) < close {
            b = b.lerp(a, (close - depth(b)) / (depth(a) - depth(b)));
        }
        let (Some(p), Some(q)) = (lens.project(a, 4. / 3.), lens.project(b, 4. / 3.)) else { return };
        let (p, q) = (glam::Vec2::from(p), glam::Vec2::from(q));
        let side = (q - p).normalize_or(glam::Vec2::X).perp();
        let width = |v: glam::Vec3| (70. / depth(v).max(close)).clamp(2., 60.);
        let (wide, thin) = (width(a), width(b));
        for (k, color) in [(1., [190, 20, 90, 110]), (0.55, [240, 60, 140, 190]), (0.2, [255, 235, 245, 255])] {
            let corners = [p + side * wide * k, q + side * thin * k, q - side * thin * k, p - side * wide * k];
            let corners = corners.map(|c| self.xy(c.x, c.y)).to_vec();
            self.out.push(Draw::Polygon { corners, color });
        }
        for (at, w) in [(p, wide * 5.), (q, thin * 7.)] {
            self.pic(WITHIN + 29, [at.x - w * 0.5, at.y - w * 0.5, w, w]);
        }
    }

    fn gauge(&mut self, f: &crate::fight::Fight, i: usize) {
        self.life(
            &f.players[i],
            &Gauge {
                flip: i == 1,
                size: 1.,
                top: 40.5,
                lightning: f.ranked.is_none(),
                indent: 0.,
                lamps: (f.mode != Mode::Practice).then_some(f.goal),
                wins: f.wins[i],
                name: f.ranked.as_ref().is_none_or(|s| s.story),
                other: self.other[i],
                tint: HUD_TINT,
            },
        );
    }

    fn life(&mut self, p: &crate::fight::Player, g: &Gauge) {
        let flip = g.flip;
        // A smaller gauge keeps its outer end at the same distance.
        let at = |[x, y, w, h]: [f32; 4]| {
            let end = if flip { 1262. } else { 18. };
            [end + (x - end) * g.size, g.top + (y - 40.5) * g.size, w * g.size, h * g.size]
        };
        let uv = if flip { [1., 0., -1., 1.] } else { FULL };
        let x = if flip { 702. } else { 18. };
        let below = |r: [f32; 4]| {
            let [x, y, w, h] = at(r);
            [if flip { x - g.indent } else { x + g.indent }, y, w, h]
        };
        if g.lightning {
            let r = [if flip { 1084. } else { -16. }, 99., 212., 87.];
            self.image(HUD + 20 + u32::from(flip), below(r), FULL, g.tint);
        }
        self.image(HUD + 11, at([x, 40.5, 560., 69.]), uv, HUD_TINT);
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
            self.image(HUD + slot, at([left, 65., width, 34.]), uv, tint);
        };
        let hp = life_width(f32::from(p.hp));
        if let Some((edge, t)) = p.trail() {
            let alpha = (t * 430.).min(255.) as u8;
            let green = (t * 190. + 64.) as u8;
            // The outermost column is part of the bevel.
            fill(12, hp, life_width(edge) - 2., [5. / 264., 0., 259. / 264., 1.], [228, green, 228, alpha]);
        }
        fill(13, 0., hp, [3. / 264., 3.5 / 24., 257. / 264., 15.4 / 24.], HUD_TINT);
        if let Some(goal) = g.lamps {
            let w = 176. + 32. * f32::from(goal - 1);
            let r = [if flip { 707. } else { 573. - w }, 104., w, 52.];
            self.image(HUD + 13 + u32::from(goal), at(r), uv, HUD_TINT);
        }
        for n in 0..g.wins {
            let x = if flip { 701. + 32. * f32::from(n) } else { 527. - 32. * f32::from(n) };
            self.image(HUD + 19, at([x, 103., 48., 52.]), FULL, HUD_TINT);
        }
        if !g.name {
            return;
        }
        if p.fighter >= crate::FIGHTERS {
            // The letters of the select screen at half their size.
            let (plate, w) = self.guest(if g.other { crate::OTHER } else { p.fighter }, 0);
            self.image(plate, below([if flip { 1239. - w } else { 45. }, 112.5, w, 36.]), FULL, g.tint);
            return;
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
            below([
                if flip { 1239. - w } else { 45. },
                if tall { 104. } else { 112.5 },
                w,
                if tall { 54. } else { 36. },
            ]),
            FULL,
            g.tint,
        );
    }
    fn continue_hint(&mut self) {
        let text = self
            .hint("Enter    Continue          Esc    Mode Select", "START    Continue          SELECT    Mode Select");
        self.body(640., 894., 25., Align::Center, WHITE, text);
    }
    fn announce(&mut self, id: u32, w: f32, h: f32, t: f32) {
        let z = 1. + (1. - (t / 7.).min(1.)).powi(2) * 0.7;
        let (w, h) = (w * z, h * z);
        self.image(ROUND + id, [640. - w / 2. + 3., 460. - h / 2. + 7., w, h], [0., 0., 1., 1.], [0, 0, 0, 166]);
        self.pic(ROUND + id, [640. - w / 2., 460. - h / 2., w, h]);
    }
    fn victory(&mut self, f: &crate::fight::Fight, side: usize) {
        if matches!(f.mode, Mode::Solo | Mode::Arcade) {
            self.pic(ROUND + if side == 0 { 12 } else { 50 }, [385., 428., 264., 103.]);
            self.pic(ROUND + if side == 0 { 13 } else { 14 }, [673., 428., 281., 103.]);
            return;
        }
        // Bank 1230 stores the VS winner lettering separately from the
        // gauge names. The plate widths vary and WINS is centred below.
        const NAMES: [(u32, u16); 33] = [
            (42, 120),
            (44, 120),
            (48, 80),
            (45, 120),
            (29, 280),
            (43, 120),
            (30, 264),
            (33, 176),
            (32, 216),
            (70, 144),
            (47, 88),
            (40, 136),
            (72, 152),
            (80, 168),
            (36, 160),
            (81, 232),
            (34, 176),
            (46, 96),
            (38, 152),
            (31, 208),
            (77, 224),
            (39, 176),
            (79, 224),
            (74, 144),
            (69, 176),
            (75, 208),
            (37, 160),
            (73, 176),
            (78, 144),
            (76, 224),
            (35, 160),
            (41, 128),
            (71, 232),
        ];
        let id = if self.other[side] { crate::OTHER } else { f.players[side].fighter };
        let (plate, width) =
            NAMES.get(id).map_or_else(|| self.guest(id, 1), |&(n, width)| (ROUND + n, f32::from(width)));
        let w = width * 2.55;
        self.pic(plate, [640. - w * 0.5, 420., w, 128.]);
        self.pic(ROUND + 16, [512., 538., 256., 80.]);
    }
    fn vs_streak(&mut self, side: usize, count: u16) {
        let digits = count.to_string();
        let label = if count == 1 { 112. } else { 128. };
        let width = label + 40. * digits.len() as f32;
        let x = if side == 0 { 54. } else { 1226. - width };
        self.image(HUD + if count == 1 { 61 } else { 62 }, [x, 804., label, 52.], FULL, HUD_TINT);
        for (i, digit) in digits.bytes().enumerate() {
            self.pic(HUD + 63 + u32::from(digit - b'0'), [x + label - 10. + 40. * i as f32, 789., 64., 68.]);
        }
    }
    fn battle(&mut self, data: &Catalog, g: &Session) {
        self.waiting(g);
        let Some(f) = &g.game else { return };
        if f.arena == 5 && f.preview().is_none() {
            // The original night scene has a blue haze in front of the actors.
            self.bar([0., 0., 1280., 960.], [53, 65, 106, 43]);
        }
        if let Some(row) = f.list {
            self.commands(f, row);
            return;
        }
        if f.paused {
            if f.mode == Mode::Practice {
                self.training(f);
            } else {
                self.battle_pause(f);
            }
            return;
        }
        if let Some(state) = &f.ranked {
            self.arcade_battle(data, g, f, state);
            return;
        }
        if g.cursor == 3 && f.mode == Mode::Versus {
            // Show the new streak as the final victory begins. Continue
            // records it once, even if the player skips the shot.
            let streak = if f.finished()
                && let Some((side, _, _)) = f.scene_cue()
            {
                Some(g.next_vs_streak(side))
            } else {
                g.vs_streak
            };
            if let Some((side, wins)) = streak {
                self.vs_streak(side, wins);
            }
        }
        if f.entrance().is_some() {
            self.scene_subtitles(data, f);
            return;
        }
        if let Some((side, clip, t)) = f.scene_cue() {
            self.scene_subtitles(data, f);
            if t >= 32 {
                self.victory(f, side);
            }
            if t >= clip.frames && f.mode != Mode::Demo {
                self.continue_hint();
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
                    self.victory(f, i);
                } else {
                    self.announce(4, 498., 123., f32::from(n))
                }
            }
            Phase::Play | Phase::Intro(_) => {}
        }
        if f.finished() && matches!(f.phase, Phase::Result(45..)) {
            self.continue_hint();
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
    let touch = g.touch;
    let plates = |g: &crate::Guests| g.names.iter().zip(&g.wins).map(|(n, w)| [n.width, w.width]).collect();
    let other = g.picks.map(|p| data.look(p) == crate::OTHER);
    let mut guests: Vec<[f32; 2]> = data.guests.as_ref().map(plates).unwrap_or_default();
    if let Some(o) = data.guests.as_ref().and_then(|g| g.other.as_ref()) {
        guests.resize(crate::GUESTS, [0.; 2]);
        guests.push([o.name.width, o.win.width]);
    }
    let scale = (w / 1280.).min(h / 720.);
    // The pause menus and the command list keep their shape over the fight. The
    // meters span the screen.
    let menu = g.page == Page::Battle && g.game.as_ref().is_some_and(|f| f.paused || f.list.is_some())
        || g.page == Page::Melee && g.party.melee.as_ref().is_some_and(|m| m.f.paused)
        || g.raid().is_some_and(|r| r.f.paused);
    let action = g.raid().is_some_and(crate::view::raid_shows);
    let mut s = if g.page == Page::Gallery || g.page == Page::Clear {
        Screen {
            other,
            out: vec![],
            scale,
            sy: scale,
            left: (w - scale * 1280.) * 0.5,
            top: (h - scale * 720.) * 0.5,
            touch,
            guests,
        }
    } else if !menu
        && (action || matches!(g.page, Page::Battle | Page::Melee | Page::Continue | Page::GameOver | Page::Rankings))
    {
        Screen { other, out: vec![], scale: w / 1280., sy: h / 960., left: 0., top: 0., touch, guests }
    } else {
        let scale = (w / 1280.).min(h / 960.);
        Screen {
            other,
            out: vec![],
            scale,
            sy: scale,
            left: (w - scale * 1280.) * 0.5,
            top: (h - scale * 960.) * 0.5,
            touch,
            guests,
        }
    };
    match g.page {
        Page::Title => {
            s.pic(TITLE, [0., 0., 1280., 960.]);
            if g.time % 75 < 55 {
                s.pic(TITLE + 2, [280., 752., 720., 69.]);
            }
        }
        Page::Menu | Page::Options => s.menu(data, g),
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
                let text = s.hint("PAUSED       /       U  I    Skip 10 clips       /       J    Play       /       K    Item       /       Enter    Back", "PAUSED       /       Square  Triangle    Skip 10 clips       /       Cross    Play       /       Circle    Item       /       START    Back");
                s.footer(text);
            } else {
                let text = s.hint("Arrows    Camera       /       U  I    Motion       /       J    Pause       /       K    Arena       /       Enter    Back", "D-pad    Camera       /       Square  Triangle    Motion       /       Cross    Pause       /       Circle    Arena       /       START    Back");
                s.footer(text);
            }
        }
        Page::Party | Page::Network => s.party(data, g),
        Page::Force => s.campaign(data, g, w / h.max(1.)),
        Page::Melee => s.melee(data, g, w / h.max(1.)),
        Page::Prologue(_) | Page::Dialogue(_) => s.story(data, g),
        Page::Within => {
            s.laboratory(&g.within);
            s.waiting(g);
        }
        Page::Battle => s.battle(data, g),
        Page::Continue | Page::GameOver => s.game_end(g),
        Page::Rankings => s.rankings(data, g),
        Page::Ending => {}
        Page::Clear => {
            s.image(BACK, [0., 0., 1280., 720.], [0., 0., 1., 1.], WHITE);
            s.center(
                282.,
                40.,
                GOLD,
                match g.cursor {
                    0 => "STORY BATTLE CLEAR".to_owned(),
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
            {
                let text = s.hint("Enter    Return to main menu", "START    Return to main menu");
                s.footer(text);
            }
        }
    }
    // Large portraits extend beyond the virtual screen. Mask them at its edge.
    if !menu && (s.left > 0. || s.top > 0.) {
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
