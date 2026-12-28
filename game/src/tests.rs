use super::*;
use crate::fight::{Action, Phase};
use sdk::Call;
use std::{fs::File, io::BufReader};

fn key(k: Key) -> Input {
    Input { keys: vec![(0, k)], ..Default::default() }
}
fn pads(a: u16, b: u16) -> Input {
    Input { pads: [a, b, 0, 0], ..Default::default() }
}
fn close(mode: Mode) -> Fight {
    let mut f = Fight::new(mode, [0, 0]);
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
    assert_eq!(hit(1, 1), [92, 92]);
    assert_eq!(hit(1, button::TARGET), [100, 100]);
    assert_eq!(hit(4 | button::DOWN, button::TARGET), [100, 87]);
    assert_eq!(hit(4 | button::DOWN, button::RIGHT | button::DOWN), [100, 100]);
    assert_eq!(hit(4, button::TARGET | button::DOWN), [100, 85]);
}
#[test]
fn practice_heals_and_focus_loss_pauses() {
    let mut f = close(Mode::Practice);
    for _ in 0..30 {
        f.tick(&pads(1, 0));
    }
    assert_eq!(f.players[1].hp, 92);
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
    assert_eq!(f.players[1].hp, 100);
    assert_eq!(f.time, fight::CLOCK);
}
#[test]
fn knockout_and_timeout() {
    let mut f = close(Mode::Versus);
    f.players[1].hp = 1;
    for _ in 0..18 {
        f.tick(&pads(1, 0));
    }
    assert_eq!(f.wins, [1, 0]);
    assert_eq!(f.players[1].action, Action::Down);
    for _ in 0..250 {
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
    for i in 0..moves::STYLES.len() {
        let mut f = Fight::new(Mode::Demo, [i, (i + 1) % moves::STYLES.len()]);
        for _ in 0..16000 {
            if f.tick(&Input::default()) == Event::Leave {
                break;
            }
            assert!(f.players.iter().all(|p| p.pos.length() <= fight::RADIUS + 0.001));
        }
        assert!(f.finished(), "fighter {i}");
        let mut f = Fight::new(Mode::Demo, [i, 0]);
        f.tick(&key(Key::Start));
        assert_eq!(f.mode, Mode::Solo);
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
    let size = [1280., 720.];
    app.draw(size)?;
    for k in [Key::Up, Key::Start, Key::Start] {
        app.session.tick(&app.data, &key(k));
    }
    assert_eq!(app.session.page, Page::Gallery);
    app.draw(size)?;
    app.session.go(Page::Stage);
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
            for action in [
                Action::Idle,
                Action::Step(true),
                Action::Step(false),
                Action::Block(true),
                Action::Block(false),
                Action::Hit,
                Action::Down,
            ]
            .into_iter()
            .chain(moves::ATTACKS.map(Action::Attack))
            {
                let p = &mut g.game.as_mut().unwrap().players[0];
                p.action = action;
                p.frame = if let Action::Attack(a) = action { p.style().attack(a).startup } else { 15 };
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
        }
        assert_eq!(g.page, Page::Clear);
    }
    Ok(())
}
