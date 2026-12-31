//! Setup pages of four-player and network fights, and the meters of the first.
use super::*;
use crate::{
    fight::melee::{Melee, Rule, SEATS},
    lineup::{MODES, Step},
    online::{Kind, State},
    party::Row as Line,
    within::{Crew, LIFE, overhead},
};

const PALE: Color = [203, 207, 222, 255];
const GREEN: Color = [52, 255, 22, 255];
const TEAMS: [Color; 2] = [[255, 74, 58, 255], [74, 150, 255, 255]];
pub(super) const SOLO: [Color; SEATS] =
    [[255, 74, 58, 255], [74, 150, 255, 255], [70, 220, 90, 255], [255, 206, 60, 255]];

fn tint(teams: bool, seat: usize) -> Color {
    if teams { TEAMS[seat % 2] } else { SOLO[seat] }
}

const TITLES: [&str; SEATS] = ["PLAYER 1", "PLAYER 2", "PLAYER 3", "PLAYER 4"];

impl Screen {
    // The modes look like the rows of Mode Select.
    fn modes(&mut self, data: &Catalog, g: &Session) {
        self.background(g.time);
        self.pic(MODE + 3, [12., -13., 400., 102.]);
        let row = g.party.row;
        for (i, title) in MODES.iter().enumerate().take(MODES.len() - usize::from(data.within.is_none())) {
            self.row(i, i == row, title);
        }
        if row < 2 {
            let players = g.party.cpu.iter().filter(|c| !**c).count();
            let text = format!("{players} PLAYER{}", if players == 1 { "" } else { "S" });
            self.letters(1212., 102. + 55.7 * row as f32, &text, GREEN, Align::Right);
        }
        self.bar([0., 787., 1280., 173.], [0, 0, 0, 144]);
        self.bar([0., 786., 1280., 1.], [255, 255, 255, 55]);
        self.letters(46., 810., MODES[row], [255, 140, 23, 255], Align::Left);
        let caption = [
            "Two teams of two fight in one arena. The last team standing wins.\nLeft or Right sets the number of players.",
            "Four fighters, everyone for themselves. The last one standing wins.\nLeft or Right sets the number of players.",
            "Enter Laboratory A with up to four players or CPU partners.",
        ][row];
        for (j, line) in caption.lines().enumerate() {
            self.body(45., 849. + 38. * j as f32, 30., Align::Left, WHITE, line);
        }
    }

    // Four portraits side by side, each cut to its own strip. The red team
    // stands on the left and the blue team on the right, face to face.
    fn portraits(&mut self, data: &Catalog, g: &Session, versus: bool) {
        let p = &g.party;
        let teams = p.rule == Rule::Teams && !p.force;
        // Fewer players stand in the middle.
        let seats = p.lineup.seats();
        let order = &if teams { [0, 2, 1, 3] } else { [0, 1, 2, 3] }[..seats];
        let edge = 640. - 160. * seats as f32;
        for (column, &seat) in order.iter().enumerate() {
            if !versus && !p.lineup.ready[seat] && !p.lineup.choosing(seat) {
                continue;
            }
            let pick = p.picks[seat];
            let left = edge + 320. * column as f32;
            let x = left + 160.;
            let turned = column * 2 >= seats.max(2);
            let w = 890.;
            let strip = self.rect([left, 0., 320., 960.]);
            self.out.push(Draw::Clip(Some(strip)));
            if data.model(pick).portrait.is_some() {
                let shift = if turned { -0.095 } else { 0.095 } * w;
                let uv = if turned { [1., 0., -1., 1.] } else { FULL };
                let at = [x + shift - w / 2., 17., w, w * 1.06];
                self.image(data.look(pick) as u32, at, uv, [238, 238, 238, 255]);
            } else {
                self.pic(front::face(pick.id), [x - 130., 150., 260., 278.]);
            }
            self.out.push(Draw::Clip(None));
            if column > 0 {
                self.bar([left - 1.5, 0., 3., if versus { 960. } else { 529. }], [0, 0, 0, 170]);
            }
        }
        for (column, &seat) in order.iter().enumerate() {
            if !versus && !p.lineup.ready[seat] && !p.lineup.choosing(seat) {
                continue;
            }
            let x = edge + 160. + 320. * column as f32;
            let y = if versus { 821. } else { 420. };
            let id = data.look(p.picks[seat]);
            self.nameplate(id, x, y, 0.72);
            let who = if p.cpu[seat] && !p.force { "CPU".to_owned() } else { format!("{}P", seat + 1) };
            self.body(x, y + 80., 26., Align::Center, tint(teams, seat), &who);
        }
    }

    fn lineup(&mut self, data: &Catalog, g: &Session) {
        let p = &g.party;
        let step = p.lineup.step;
        if step == Step::Mode {
            return self.modes(data, g);
        }
        self.background(g.time);
        self.portraits(data, g, step == Step::Versus);
        if step == Step::Versus {
            let t = g.time as f32 / crate::VS_TICKS as f32;
            let scale = 1. + (1. - (t * 5.).min(1.)).powi(3);
            let flash = (1. - (t - 0.14).abs() / 0.12).clamp(0., 1.);
            if flash > 0. {
                self.bar([0., 0., 1280., 960.], [255, 255, 255, (235. * flash) as u8]);
            }
            self.pic(VS, [640. - 256. * scale, 480. - 162. * scale, 512. * scale, 324. * scale]);
            self.pic(if p.rule == Rule::Teams { TEAM } else { VERSUS }, [461., 61., 358., 103.]);
            return;
        }
        self.countdown(p.lineup.left(g.time));
        if step == Step::Stage {
            self.stage_card(data, p.arena, 315.);
            return;
        }
        let active: Vec<_> = (0..SEATS).filter(|&i| p.lineup.choosing(i)).collect();
        let slot = |seat: usize| data.slot_of(p.picks[seat].id);
        self.faces(data, &active.iter().map(|&i| slot(i)).collect::<Vec<_>>());
        for &seat in &active {
            self.cursor(data, slot(seat), if p.cpu[seat] && !p.force { 2 } else { seat % 2 }, g.time);
            if seat > 1 && (p.force || !p.cpu[seat]) {
                // The disc has frames for two players only.
                let [x, y] = front::place(data, slot(seat));
                self.bar([x + 3., y - 32., 46., 24.], tint(p.rule == Rule::Teams && !p.force, seat));
                self.body(x + 26., y - 20., 22., Align::Center, WHITE, &format!("P{}", seat + 1));
            }
        }
    }

    pub(super) fn party(&mut self, data: &Catalog, g: &Session) {
        let p = &g.party;
        let network = g.page == Page::Network;
        if !network && p.lineup.step != Step::Crew {
            return self.lineup(data, g);
        }
        self.background(g.time);
        let title = match network {
            true => "NETWORK PLAY",
            false => "TEKKEN DEVIL WITHIN",
        };
        self.letters(46., 40., title, [255, 140, 23, 255], Align::Left);
        let link = p.link.as_ref();
        let kind = link.map(|l| l.setup.kind);
        let teams = kind.map_or(p.rule == Rule::Teams, |k| k == Kind::Teams);
        let seats = match (network, kind) {
            (true, None) => 1,
            (true, Some(k)) => k.seats(),
            _ => SEATS,
        };
        let mut picks = link.map_or(p.picks, |l| l.setup.picks);
        // Everybody is Jin in Devil Within.
        let raid = if network { kind == Some(Kind::Within) } else { true };
        if raid {
            picks = [crate::Pick { id: crate::JIN, costume: 0 }; SEATS];
        }
        for (i, &pick) in picks.iter().enumerate().take(seats) {
            let x = 640. + (i as f32 - (seats as f32 - 1.) * 0.5) * 300.;
            let color = tint(!raid && kind != Some(Kind::Force) && (teams || kind == Some(Kind::Duel)), i);
            self.bar([x - 132., 78., 264., 312.], [color[0] / 3, color[1] / 3, color[2] / 3, 190]);
            self.bar([x - 132., 78., 264., 5.], color);
            self.pic(front::face(pick.id), [x - 118., 90., 236., 252.]);
            let who = match link {
                Some(l) if i == l.seat => "YOU".to_owned(),
                Some(l) if l.setup.human[i] => format!("PLAYER {}", i + 1),
                Some(_) if kind == Some(Kind::Duel) => "WAITING".to_owned(),
                Some(_) if raid || kind == Some(Kind::Force) => "NOBODY".to_owned(),
                Some(_) => "CPU".to_owned(),
                None if network => "YOU".to_owned(),
                None if p.crew[i] != Crew::Player => p.crew[i].name().to_owned(),
                None => format!("PLAYER {}", i + 1),
            };
            self.letters(
                x,
                368.,
                &who,
                if ["CPU", "WAITING", "NOBODY"].contains(&who.as_str()) { PALE } else { WHITE },
                Align::Center,
            );
        }
        let rows = p.rows(g.page);
        let mut help = "";
        for (i, line) in rows.iter().enumerate() {
            let y = 440. + 48. * i as f32;
            let selected = i == p.row;
            let (title, value, text) = match *line {
                Line::Rule => {
                    let value = match kind {
                        Some(k) => k.name(),
                        None => Kind::Within.name(),
                    };
                    let text = if raid {
                        "Enter Laboratory A together. Stand by a fallen partner to help."
                    } else if kind == Some(Kind::Force) {
                        "Fight your way through four stages of soldiers together."
                    } else {
                        "Two teams, or everyone for themselves. The last one standing wins."
                    };
                    ("MODE", value.to_owned(), text)
                }
                Line::Fighter(seat) if raid => (
                    TITLES[seat],
                    p.crew[seat].name().to_owned(),
                    if seat == 0 { "The picture follows this player." } else { "A player, the CPU, or nobody." },
                ),
                Line::Fighter(seat) => {
                    let name = data.roster[picks[seat].id].name.to_uppercase();
                    ("FIGHTER", name, "Left or Right changes your fighter.")
                }
                Line::Arena => ("ARENA", data.stages[p.arena].name.to_uppercase(), "Left or Right changes the arena."),
                Line::Fight => ("FIGHT", String::new(), "Start the match."),
                Line::Host => ("HOST A GAME", String::new(), "Wait for others. They enter the address of this device."),
                Line::Address => (
                    "ADDRESS",
                    if p.editing { String::new() } else { p.address.text() },
                    "The address of the host. It is in the Wi-Fi settings of that device.",
                ),
                Line::Join => ("JOIN A GAME", String::new(), "Connect to the host at this address."),
                Line::Leave => ("LEAVE", String::new(), "Close the connection."),
            };
            self.row_at(y, selected, title);
            if selected {
                help = text;
            }
            self.letters(1212., y, &value, if selected { GREEN } else { PALE }, Align::Right);
            if *line == Line::Address && p.editing {
                self.address(&p.address, y);
            }
        }
        self.bar([0., 787., 1280., 173.], [0, 0, 0, 144]);
        self.bar([0., 786., 1280., 1.], [255, 255, 255, 55]);
        if p.editing {
            help = "Up and Down change the digit. Left and Right move. Any button finishes.";
        }
        self.body(45., 826., 30., Align::Left, WHITE, help);
        let status = match link {
            _ if !p.notice.is_empty() => p.notice.clone(),
            Some(l) if l.state == State::Calling => "CALLING THE HOST".to_owned(),
            Some(l) if l.host && l.ready() => "A PLAYER IS HERE. CHOOSE FIGHT TO START.".to_owned(),
            Some(l) if l.host => "WAITING FOR PLAYERS".to_owned(),
            Some(_) => "CONNECTED. THE HOST STARTS THE MATCH.".to_owned(),
            None => String::new(),
        };
        self.body(45., 880., 30., Align::Left, GOLD, &status);
    }

    fn address(&mut self, a: &crate::online::Address, y: f32) {
        let start = 1212. - 15. * 34.;
        for (i, d) in a.digits.iter().enumerate() {
            let x = start + 34. * (i + i / 3) as f32;
            if i == a.caret {
                self.bar([x - 5., y - 20., 34., 40.], [255, 140, 23, 190]);
            }
            self.letters(x, y, &d.to_string(), WHITE, Align::Left);
            if i % 3 == 2 && i < 11 {
                self.bar([x + 38., y + 8., 6., 6.], WHITE);
            }
        }
    }

    // The other players of Devil Within: life, a marker and a call for help.
    pub(super) fn partners(&mut self, r: &crate::within::Run) {
        let (eye, target, fov) = r.lens();
        let lens = crate::view::Lens { eye: eye.into(), target: target.into(), fov, near: 0. };
        let me = r.me().seat;
        // Below the buttons of a touch screen.
        let (left, mut y) = (0., if self.touch { 262. } else { 190. });
        for h in &r.heroes {
            let color = SOLO[h.seat];
            let name = if h.crew == Crew::Computer { "CPU".to_owned() } else { format!("{}P", h.seat + 1) };
            if h.seat != me {
                // The gauge of the disc at half its size.
                let life = f32::from(h.jin.hp) / f32::from(LIFE);
                self.pic(WITHIN + 15, [left, y, 282., 86.]);
                if life > 0. {
                    self.image(WITHIN + 12, [left + 69.5, y + 19.5, 201. * life, 12.5], [0., 0., life, 1.], WHITE);
                }
                let devil = h.devil.gauge / crate::within::FULL;
                if devil > 0. {
                    self.image(WITHIN + 30, [left + 69.5, y + 32.4, 201. * devil, 12.5], [0., 0., devil, 1.], WHITE);
                }
                self.body(left + 78., y + 46., 24., Align::Left, color, &name);
                y += 66.;
            }
            let p = h.jin.pos;
            let Some([x, y]) = lens.project(p.with_y(overhead(&h.jin)), 4. / 3.) else {
                continue;
            };
            let corners = vec![self.xy(x - 13., y - 20.), self.xy(x + 13., y - 20.), self.xy(x, y)];
            self.out.push(Draw::Polygon { corners, color });
            if h.jin.hp > 0 && h.crew == Crew::Computer {
                continue;
            }
            if h.jin.hp > 0 {
                self.label(x, y - 34., 24., Align::Center, WHITE, name);
            } else {
                self.label(x, y - 36., 24., Align::Center, GOLD, "HELP");
                self.bar([x - 52., y - 66., 104., 14.], [0, 0, 0, 200]);
                self.bar([x - 50., y - 64., 100. * h.helped(), 10.], color);
            }
        }
        if r.me().jin.hp == 0 && r.state == crate::within::State::Play {
            self.bar([340., 610., 600., 60.], INK);
            self.body(640., 640., 30., Align::Center, WHITE, "A PARTNER BESIDE YOU CAN HELP YOU UP");
        }
    }

    pub(super) fn waiting(&mut self, g: &Session) {
        if g.party.link.as_ref().is_some_and(|l| l.waiting > 45) {
            self.bar([380., 610., 520., 60.], INK);
            self.body(640., 640., 30., Align::Center, WHITE, "WAITING FOR THE OTHER PLAYER");
        }
    }

    pub(super) fn melee(&mut self, data: &Catalog, g: &Session, aspect: f32) {
        let Some(m) = &g.party.melee else { return };
        let f = &m.f;
        if f.paused {
            self.battle_pause(f);
            return;
        }
        if let Some((i, n)) = m.entrance() {
            if let Some(clip) = &m.opening[i] {
                self.subtitles(data, clip, n);
            }
            return;
        }
        if f.arena == 5 {
            self.bar([0., 0., 1280., 960.], [53, 65, 106, 43]);
        }
        let picks = g.party.link.as_ref().map_or(g.party.picks, |l| l.setup.picks);
        // The markers pass behind the gauges.
        for i in (0..SEATS).filter(|&i| m.alive(i) && matches!(f.phase, Phase::Ready(_) | Phase::Play)) {
            self.tag(m, i, aspect);
        }
        for i in 0..SEATS {
            self.meter(m, i);
        }
        let n = f.time.div_ceil(60);
        for (x, d) in [(575., n / 10), (639., n % 10)] {
            self.image(HUD + u32::from(d), [x, 43., 70., 76.], FULL, HUD_TINT);
        }
        match f.phase {
            Phase::Ready(n) if n > 68 => {
                self.pic(ROUND + 63, [385., 415., 406., 92.]);
                self.pic(ROUND + 53 + u32::from(f.round.min(9)), [806., 402., 118., 118.]);
            }
            Phase::Ready(n) if n > 29 => self.announce(52, 620., 120., f32::from(68 - n)),
            Phase::Ready(n) => self.announce(51, 578., 142., f32::from(29 - n)),
            Phase::Result(n) if n < 48 => {
                let (id, w, h) = if f.time == 0 { (3, 630., 147.) } else { (27, 451., 180.) };
                self.announce(id, w, h, f32::from(n));
            }
            Phase::Result(n) => match m.winner() {
                None => self.announce(4, 498., 123., f32::from(n)),
                Some(team) => {
                    let (text, color) = if m.rule == Rule::Teams {
                        (["RED TEAM WINS", "BLUE TEAM WINS"][usize::from(team)].to_owned(), TEAMS[usize::from(team)])
                    } else {
                        let seat = usize::from(team);
                        (format!("{} WINS", data.roster[picks[seat].id].name.to_uppercase()), SOLO[seat])
                    };
                    self.bar([0., 420., 1280., 100.], INK);
                    self.body(640., 470., 62., Align::Center, color, &text);
                    if m.finished() && !m.online {
                        self.continue_hint();
                    }
                }
            },
            _ => {}
        }
        self.waiting(g);
    }

    // Seats one and two have the gauges of the disc. The other two have the
    // same ones below them, a size smaller.
    fn meter(&mut self, m: &Melee, i: usize) {
        let p = &m.seats[i].player;
        let teams = m.rule == Rule::Teams;
        let right = i % 2 == 1;
        let (size, top) = if i < 2 { (1., 40.5) } else { (0.72, 152.) };
        let indent = if i > 1 && self.touch { 133. } else { 0. };
        // A team has one row of lamps.
        let lamps = !teams || i < 2;
        let tint = if p.hp > 0 { HUD_TINT } else { [96, 96, 96, 255] };
        self.life(
            p,
            &Gauge {
                flip: right,
                size,
                top,
                // The disc has red and blue lightning.
                lightning: teams || i < 2,
                indent,
                lamps: lamps.then_some(m.f.goal),
                wins: if lamps { m.wins[usize::from(m.seats[i].team)] } else { 0 },
                name: true,
                other: false,
                tint,
            },
        );
        let who = if m.seats[i].cpu { "CPU".to_owned() } else { format!("{}P", i + 1) };
        let (x, align) = if right { (960., Align::Right) } else { (320., Align::Left) };
        let end = if right { 1262. } else { 18. };
        let x = end + (x - end) * size + if right { -indent } else { indent };
        let color = self::tint(teams, i);
        self.body(x, top + 91. * size, 26. * size.max(0.85), align, if p.hp > 0 { color } else { tint }, &who);
    }

    // A small arrow over each head, since four fighters are easy to lose.
    fn tag(&mut self, m: &Melee, i: usize, aspect: f32) {
        let lens = crate::view::group_lens(m, aspect);
        let p = m.seats[i].player.pos;
        let Some([x, y]) = lens.project(glam::Vec3::new(p.x, 2.02 + m.seats[i].player.raise(), p.y), aspect) else {
            return;
        };
        let color = tint(m.rule == Rule::Teams, i);
        let corners = vec![self.xy(x - 13., y - 20.), self.xy(x + 13., y - 20.), self.xy(x, y)];
        self.out.push(Draw::Polygon { corners, color });
        if !m.seats[i].cpu {
            self.label(x, y - 34., 24., Align::Center, WHITE, format!("{}P", i + 1));
        }
    }
}
