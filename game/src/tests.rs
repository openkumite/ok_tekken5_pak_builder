use super::*;
use crate::book::{Book, Combat, Command, Link, Strike, Wall};
use crate::fight::{Action, LIFE, Phase};
use sdk::Call;
use std::{fs::File, io::BufReader};

fn key(k: Key) -> Input {
    Input { keys: vec![(0, k)], ..Default::default() }
}
fn pads(a: u16, b: u16) -> Input {
    Input { pads: [a, b, 0, 0], ..Default::default() }
}
fn example() -> Rc<Combat> {
    let mut b = Book::default();
    for (id, buttons, directions, level, damage) in
        [(1, 1, 32, 5, 8), (2, 2, 32, 5, 12), (3, 4, 32, 2, 15), (4, 4, 14, 1, 13), (5, 8, 32, 2, 19)]
    {
        b.openers.push(Link { buttons, directions, first: 1, last: 255, switch: 1, to: id });
        b.strikes.insert(id, Strike { first: 8, last: 10, end: 25, damage, level, ..Default::default() });
    }
    b.strikes.get_mut(&1).unwrap().links.push(Link { buttons: 2, directions: 0, first: 1, last: 12, switch: 8, to: 2 });
    b.commands.push(Command {
        name: "Two strikes".into(),
        distance: 1040,
        pads: vec![(1, 1), (0, 4), (2, 1), (0, 34)],
    });
    Rc::new(Combat { fighters: vec![b], arenas: vec![vec![]], common: vec![] })
}
fn close(mode: Mode) -> Fight {
    let mut f = Fight::new(mode, [0, 0], example(), 0);
    f.phase = Phase::Play;
    f.players[0].pos.x = -0.52;
    f.players[1].pos.x = 0.52;
    f
}
#[test]
fn trade_and_guard() {
    let hit = |a, b| {
        let mut f = close(Mode::Versus);
        for _ in 0..40 {
            f.tick(&pads(a, b));
        }
        f.players.map(|p| p.hp)
    };
    assert_eq!(hit(1, 0), [LIFE, LIFE]);
    assert_eq!(hit(4 | button::DOWN, 0), [LIFE, LIFE - 13]);
    assert_eq!(hit(1, 1), [LIFE - 9, LIFE - 9]);
    assert_eq!(hit(1, button::TARGET), [LIFE, LIFE]);
    assert_eq!(hit(4 | button::DOWN, button::TARGET), [LIFE, LIFE - 13]);
    assert_eq!(hit(4 | button::DOWN, button::RIGHT | button::DOWN), [LIFE, LIFE]);
    assert_eq!(hit(4, button::TARGET | button::DOWN), [LIFE, LIFE - 15]);
}
#[test]
fn entrances_skip_and_guard_covers_followups() {
    let mut f = close(Mode::Versus);
    f.phase = Phase::Intro(0);
    assert_eq!(f.entrance(), Some((0, 0)));
    for _ in 0..120 {
        f.tick(&Input::default());
    }
    assert_eq!(f.entrance(), Some((1, 0)));
    f.tick(&key(Key::Start));
    assert!(matches!(f.phase, Phase::Ready(_)) && !f.paused);
    assert_eq!(f.time, fight::CLOCK);
    f.phase = Phase::Play;
    for i in 0..36 {
        f.tick(&pads(
            if i == 0 {
                1
            } else if i == 4 {
                2
            } else {
                0
            },
            button::TARGET,
        ));
    }
    assert_eq!(f.players[1].hp, LIFE);
    assert_eq!(f.players[0].combo, 0);
}
#[test]
fn practice_heals_and_focus_loss_pauses() {
    let mut f = close(Mode::Practice);
    for _ in 0..30 {
        f.tick(&pads(1, 0));
    }
    assert_eq!(f.players[1].hp, LIFE - 8);
    f.tick(&Input { blurred: true, ..Default::default() });
    let ticks = f.ticks;
    for _ in 0..140 {
        f.tick(&Input::default());
    }
    assert_eq!(f.ticks, ticks);
    f.tick(&key(Key::Start));
    for _ in 0..140 {
        f.tick(&Input::default());
    }
    assert_eq!(f.players[1].hp, LIFE);
    assert_eq!(f.time, fight::CLOCK);
}
#[test]
fn dummy_options_and_pause_navigation() {
    let mut f = close(Mode::Practice);
    for k in [Key::Start, Key::Down, Key::Down, Key::Down, Key::Right, Key::Start] {
        f.tick(&key(k));
    }
    assert_eq!(f.training.dummy, 1);
    for _ in 0..30 {
        f.tick(&pads(1, 0));
    }
    assert_eq!(f.players[1].hp, LIFE);
    for k in [Key::Start, Key::Button(2)] {
        f.tick(&key(k));
    }
    assert_eq!(f.training.dummy, 1);
    assert!(!f.paused);
    for k in [Key::Start, Key::Up, Key::Up] {
        f.tick(&key(k));
    }
    assert_eq!(f.tick(&key(Key::Button(3))), Event::Select);
    f.tick(&key(Key::Down));
    assert_eq!(f.tick(&key(Key::Button(3))), Event::Leave);
}
#[test]
fn knockout_and_timeout() {
    let mut f = close(Mode::Versus);
    f.players[1].hp = 1;
    for _ in 0..18 {
        f.tick(&pads(1, button::LEFT));
    }
    assert_eq!(f.wins, [1, 0]);
    assert_eq!(f.players[1].action, Action::Down);
    for _ in 0..280 {
        f.tick(&Input::default());
    }
    assert_eq!((f.round, f.phase), (2, Phase::Play));
    f.time = 1;
    f.players[1].hp = 98;
    assert_eq!(f.tick(&Input::default()), Event::Finish(0));
    for _ in 0..46 {
        f.tick(&Input::default());
    }
    assert_eq!(f.tick(&key(Key::Start)), Event::Continue);
}
#[test]
fn demo_can_be_taken_over_and_stays_in_bounds() {
    let mut f = close(Mode::Demo);
    for _ in 0..16000 {
        if f.tick(&Input::default()) == Event::Leave {
            break;
        }
        assert!(f.players.iter().all(|p| p.pos.length() < 6.5));
    }
    assert!(f.finished());
    let mut f = close(Mode::Demo);
    f.tick(&key(Key::Start));
    assert_eq!(f.mode, Mode::Solo);
}
#[test]
fn practice_plays_button_sequence() {
    let mut f = close(Mode::Practice);
    f.tick(&key(Key::Start));
    f.tick(&key(Key::Button(3)));
    assert_eq!(f.list, Some(0));
    f.tick(&key(Key::Start));
    for _ in 0..52 {
        f.tick(&pads(button::START, 0));
    }
    assert_eq!(f.players[1].hp, LIFE - 20);
    assert_eq!(f.players[0].combo, 2);
    for _ in 0..100 {
        f.tick(&Input::default());
    }
    assert_eq!(f.list, Some(0));
    assert!(f.paused);
    assert_eq!(f.players[1].hp, LIFE);
    assert_eq!(f.ticks, 0);
    f.tick(&key(Key::Button(2)));
    f.tick(&key(Key::Back));
    assert_eq!(f.list, Some(0));
    assert!(f.preview().is_none());
}
#[test]
fn active_window_only_hits_once_and_followups_expire() {
    let mut f = close(Mode::Versus);
    f.players[1].pos.x = 1.1;
    for _ in 0..9 {
        f.tick(&pads(1, 0));
    }
    assert_eq!(f.players[1].hp, LIFE);
    f.players[1].pos.x = 0.5;
    f.tick(&pads(0, button::LEFT));
    for _ in 0..10 {
        f.tick(&Input::default());
    }
    assert_eq!(f.players[1].hp, LIFE - 8);
    f.tick(&pads(2, 0));
    for _ in 0..25 {
        f.tick(&Input::default());
    }
    assert_eq!(f.players[1].hp, LIFE - 8);
}
#[test]
fn relative_inputs_and_stage_geometry() {
    assert_eq!(moves::direction(button::DOWN | button::LEFT, 1), 8);
    assert_eq!(moves::direction(button::DOWN | button::LEFT, 0), 2);
    let mut f = close(Mode::Versus);
    Rc::get_mut(&mut f.data).unwrap().arenas[0].push(Wall { a: [2., -4.], b: [2., 4.], normal: [-1., 0.] });
    for _ in 0..130 {
        f.tick(&pads(0, button::RIGHT));
    }
    assert!((f.players[1].pos.x - 1.72).abs() < 0.01);
    f.tick(&pads(button::RIGHT, 0));
    f.tick(&pads(0, 0));
    f.tick(&pads(button::RIGHT, 0));
    assert_eq!(f.players[0].action, Action::Dash(true));
}
#[test]
fn disc_roster_and_commands() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Rc<Combat> = Rc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let bank = ok_tekken5_converter::motion::Bank::parse(&data.common)?;
    assert_eq!(data.arenas.iter().filter(|a| !a.is_empty()).count(), 12);
    let mut mapped = 0;
    let mut total = 0;
    let mut connected = 0;
    let mut front = 0;
    let mut directional = 0;
    let mut strikes = 0;
    let mut intros = 0;
    for (i, b) in data.fighters.iter().enumerate() {
        let mut f = Fight::new(Mode::Demo, [i, (i + 1) % 33], data.clone(), i % 18);
        for _ in 0..20000 {
            if f.tick(&Input::default()) == Event::Leave {
                break;
            }
            assert!(f.players.iter().all(|p| p.pos.length() < 16.), "out of bounds {i}");
        }
        assert!(f.finished(), "unfinished demo {i}");
        for (hand, buttons) in [5, 10].into_iter().enumerate() {
            let t = &b.throws[moves::Footwork::default().grab(b, buttons, 32).unwrap()];
            assert!(!t.path.is_empty() && !t.victim.is_empty());
            let mut grab = Fight::new(Mode::Practice, [i, (i + 1) % 33], data.clone(), 0);
            grab.players[0].pos.x = -0.53;
            grab.players[1].pos.x = 0.53;
            grab.tick(&pads(buttons, 0));
            for _ in 0..t.first {
                grab.tick(&Input::default());
            }
            assert!(grab.pair.is_some(), "missed throw {hand} for {i}");
            for _ in 0..t.path.len() + 2 {
                grab.tick(&Input::default());
            }
            assert!(grab.pair.is_none());
            assert!(grab.players[1].hp < LIFE, "throw {hand} for {i}");
        }
        for (id, t) in b.throws.iter().enumerate() {
            assert!(!t.path.is_empty() && t.path.len() <= t.victim.len());
            assert!(t.hits.iter().all(|&(tick, damage)| usize::from(tick) < t.path.len() && damage > 0));
            let mut f = Fight::new(Mode::Practice, [i, (i + 1) % 33], data.clone(), 0);
            f.players[0].pos.x = -0.51;
            f.players[1].pos.x = 0.51;
            f.players[0].action = Action::Grab(id);
            let mut caught = false;
            let mut hit = false;
            for _ in 0..t.path.len() + usize::from(t.first) + 2 {
                if f.tick(&Input::default()) == Event::Hit {
                    hit = true;
                }
                caught |= f.pair.is_some();
            }
            assert!(caught && hit && f.pair.is_none(), "throw {id} for {i} did not complete");
        }
        for m in b.strikes.values() {
            assert!(m.first <= m.last && m.last < m.end);
            for l in &m.links {
                assert!(b.strikes.contains_key(&l.to));
            }
            for slot in [m.hit.motion, m.guard.motion, m.counter.motion, m.motion] {
                if slot & 0x8000 != 0 {
                    assert!(((slot & 0x7fff) as usize) < bank.offsets.len());
                }
            }
        }
        strikes += b.strikes.len();
        intros += usize::from(b.intro != b.stand);
        for (row, c) in b.commands.iter().enumerate() {
            total += 1;
            match moves::status(b, c) {
                "Button sequence mapped" => mapped += 1,
                "Front throw input" => front += 1,
                "Directional inputs only" => directional += 1,
                _ => {}
            }
            let mut demo = Fight::new(Mode::Practice, [i, (i + 1) % 33], data.clone(), 0);
            demo.paused = true;
            demo.list = Some(row);
            demo.tick(&key(Key::Start));
            let mut hit = false;
            let duration: usize = c.pads.iter().map(|&(_, n)| usize::from(n)).sum();
            for _ in 0..duration * 8 + 240 {
                if demo.tick(&Input::default()) == Event::Hit {
                    hit = true;
                }
                if demo.playback.is_none() && demo.pair.is_none() && demo.players[0].action == Action::Idle {
                    break;
                }
            }
            assert!(demo.playback.is_none(), "replay stalled at fighter {i}, command {row}");
            assert!(demo.players.iter().all(|p| p.pos.is_finite()));
            connected += usize::from(hit);
        }
    }
    eprintln!(
        "{strikes} strikes, {intros} intros, {total} commands, {mapped} mapped, {front} throw inputs, {directional} directional, {connected} with contact"
    );
    assert_eq!(total, 2971);
    assert!(mapped >= 1800);
    assert!(strikes >= 3400);
    let b = &data.fighters[16];
    let mut steps = moves::Footwork::default();
    for dir in [64, 32, 4] {
        steps.step(b, dir, dir == 64);
    }
    assert_eq!(steps.button(b, 2, 8).unwrap().to, 476);
    assert_eq!(moves::opener(b, 2, 8).unwrap().to, 478);
    let jin = &data.fighters[10];
    let mut evil = moves::Footwork::default();
    for dir in [32, 16, 32, 64] {
        evil.step(jin, dir, dir != 32);
    }
    assert_eq!(evil.button(jin, 2, 64).unwrap().to, 534);
    let row = jin.commands.iter().position(|c| c.name == "Evil Intent").unwrap();
    let mut original = Fight::new(Mode::Practice, [10, 16], data.clone(), 0);
    original.list = Some(row);
    original.tick(&key(Key::Start));
    let mut found = false;
    for _ in 0..120 {
        original.tick(&Input::default());
        found |= original.players[0].action == Action::Attack(534);
    }
    assert!(found, "recorded Evil Intent did not trigger the timed opener");
    assert!(evil.grab(jin, 3, 512).is_some());
    for _ in 0..55 {
        evil.step(jin, 64, false);
    }
    assert_ne!(evil.button(jin, 2, 64).map(|l| l.to), Some(534));
    eprintln!(
        "{} paired throws, {} timed attacks",
        data.fighters.iter().map(|b| b.throws.len()).sum::<usize>(),
        data.fighters.iter().map(|b| b.techniques.len()).sum::<usize>()
    );
    let mut grab = Fight::new(Mode::Versus, [16, 10], data.clone(), 0);
    grab.phase = Phase::Play;
    grab.players[0].pos.x = -0.51;
    grab.players[1].pos.x = 0.51;
    grab.tick(&pads(5, 0));
    for _ in 0..b.throws[moves::Footwork::default().grab(b, 5, 32).unwrap()].first {
        grab.tick(&Input::default());
    }
    assert!(grab.pair.is_some());
    assert_eq!(grab.tick(&pads(0, 1)), Event::Guard);
    assert!(grab.pair.is_none());
    assert_eq!(grab.players[1].hp, LIFE);
    // The opening jab misses. About half a second of walking puts both punches in range.
    for steps in [0, 32] {
        let mut practice = Fight::new(Mode::Practice, [10, 16], data.clone(), 5);
        for _ in 0..steps {
            practice.tick(&pads(button::RIGHT, 0));
        }
        let mut hits = vec![];
        for frame in 0..65 {
            let pad = match frame {
                0 => 1,
                6 => 2,
                _ => 0,
            };
            if practice.tick(&pads(pad, 0)) == Event::Hit {
                hits.push(practice.players[0].last_damage);
            }
        }
        assert_eq!(hits, if steps == 0 { vec![] } else { vec![7, 12] }, "after {steps} steps");
    }
    let mut f = Fight::new(Mode::Practice, [10, 16], data, 0);
    assert_eq!(f.book(0).commands[0].name, "Left Right Combo");
    for k in [Key::Start, Key::Button(3), Key::Start] {
        f.tick(&key(k));
    }
    let mut hits = vec![];
    for _ in 0..65 {
        if f.tick(&Input::default()) == Event::Hit {
            hits.push(f.players[0].last_damage);
        }
    }
    // Practice, Jin vs. Kazuya, Left Right Combo.
    assert_eq!(hits, [7, 12]);
    assert_eq!(f.players[0].damage, 19);
    assert_eq!(f.players[1].hp, LIFE - 19);
    assert_eq!(f.players[0].combo, 2);
    Ok(())
}

fn modes(data: &Catalog) {
    let mut ids = GRID;
    ids.sort_unstable();
    assert_eq!(ids, std::array::from_fn(|i| i));
    let mut g = Session { cursor: 6, ..Default::default() };
    for k in [Key::Start, Key::Down, Key::Right, Key::Right, Key::Button(2), Key::Left, Key::Left, Key::Button(2)] {
        g.tick(data, &key(k));
    }
    assert_eq!(g.page, Page::Stage);
    assert_eq!(g.arena, 9);
    assert_eq!(g.picks.map(|p| (p.id, p.costume)), [(10, 1), (16, 1)]);
    for _ in 0..4 {
        g.tick(data, &key(Key::Left));
    }
    assert_eq!(g.arena, 5);
    g.time = 599;
    g.tick(data, &Input::default());
    assert_eq!(g.page, Page::Versus(Mode::Practice));
    for _ in 0..VS_TICKS {
        g.tick(data, &Input::default());
    }
    assert_eq!(g.game.unwrap().phase, Phase::Play);
    for cursor in [4, 5] {
        let mut g = Session { cursor, ..Default::default() };
        let start = key(Key::Start);
        for _ in 0..if cursor == 4 { 9 } else { 3 } {
            g.tick(data, &start);
        }
        assert_eq!(g.page, Page::Battle);
        let f = g.game.as_mut().unwrap();
        assert_eq!(f.goal, 1);
        f.phase = Phase::Result(60);
        f.wins = [1, 0];
        f.players[0].hp = 50;
        g.tick(data, &start);
        g.tick(data, &start);
        if cursor == 4 {
            assert_eq!(g.team, [0, 1]);
            assert_eq!(g.picks[1].id, g.team_picks[1][1].id);
        } else {
            assert_eq!(g.bout, 1);
            assert_eq!(g.game.unwrap().players[0].hp, 78);
        }
    }
}
#[test]
fn load_every_stage_and_costume() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    sdk::set_handler(move |call| match call {
        Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
        Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
        Call::Scene(Some(s)) => {
            assert!(!s.meshes.is_empty());
            Some(vec![])
        }
        Call::MeshMove { vertices, .. } | Call::Mesh { vertices, .. } => {
            assert!(vertices.as_chunks::<4>().0.iter().all(|v| f32::from_le_bytes(*v).is_finite()));
            Some(vec![])
        }
        Call::SoundFile(s) => {
            assert!(pak.size(s.path).is_some());
            Some(vec![])
        }
        Call::MusicFile(m) => {
            assert!(pak.size(m.path).is_some());
            Some(vec![])
        }
        Call::Exit(e) | Call::Log(e) => panic!("{e}"),
        _ => Some(vec![]),
    });
    let mut app = Player::open()?;
    modes(&app.data);
    let size = [1280., 720.];
    app.draw(size)?;
    for k in [Key::Up, Key::Up, Key::Start, Key::Start] {
        app.session.tick(&app.data, &key(k));
    }
    assert_eq!(app.session.page, Page::Gallery);
    app.draw(size)?;
    app.session.go(Page::Stage);
    app.draw(size)?;
    app.session.go(Page::Gallery);
    for i in 0..18 {
        eprintln!("Stage {i}");
        app.session.arena = i;
        app.session.time = 37;
        app.draw(size)?;
    }
    app.session.arena = 17;
    for id in 0..app.data.roster.len() {
        let data = &app.data;
        let g = &mut app.session;
        for costume in 0..data.roster[id].count {
            g.picks[0] = Pick { id, costume };
            let c = data.model(g.picks[0]);
            eprintln!("{}", c.name);
            g.go(Page::Gallery);
            g.clip = c.clips.len() - 1;
            for index in 1..=data.items(g.picks[0]).count() {
                g.item = index;
                app.view.draw(data, g, 1.7)?;
            }
            g.item = 0;
            app.view.draw(data, g, 1.7)?;
            g.picks[1] = Pick { id: (id + 1) % data.roster.len(), costume: 0 };
            g.start(data, Mode::Versus);
            let fight = g.game.as_mut().unwrap();
            fight.phase = Phase::Intro(62);
            app.view.draw(data, g, 1.7)?;
            g.game.as_mut().unwrap().phase = Phase::Play;
            for action in [
                Action::Idle,
                Action::Step(true),
                Action::Step(false),
                Action::Block(true),
                Action::Block(false),
                Action::Stun(0x8292, 22, false),
                Action::Dash(true),
                Action::Dash(false),
                Action::Side(true),
                Action::Side(false),
                Action::Win,
                Action::Down,
            ]
            .into_iter()
            .chain(data.combat.fighters[id].strikes.keys().copied().map(Action::Attack))
            {
                let p = &mut g.game.as_mut().unwrap().players[0];
                p.action = action;
                p.frame = if let Action::Attack(a) = action { data.combat.fighters[id].strikes[&a].first } else { 15 };
                app.view.draw(data, g, 1.7)?;
            }
        }
        g.bout = 0;
        g.start(data, Mode::Arcade);
        let mut seen = std::collections::HashSet::new();
        for _ in 0..LADDER {
            assert_ne!(g.picks[0].id, g.picks[1].id);
            assert!(seen.insert(g.picks[1].id));
            let f = g.game.as_mut().unwrap();
            f.phase = Phase::Result(60);
            f.wins = [2, 0];
            g.tick(data, &key(Key::Start));
            if matches!(g.page, Page::Versus(_)) {
                g.tick(data, &key(Key::Start));
            }
        }
        assert_eq!(g.page, Page::Clear);
    }
    Ok(())
}
