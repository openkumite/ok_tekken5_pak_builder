use super::*;
use crate::book::{Book, Combat, Command, Link, Recording, Strike, Wall};
use crate::fight::{Action, LIFE, Phase, PracticeMode};
use sdk::Call;
use std::{fs::File, io::BufReader};

fn key(k: Key) -> Input {
    Input { keys: vec![(0, k)], ..Default::default() }
}
fn pads(a: u16, b: u16) -> Input {
    Input { pads: [a, b, 0, 0], ..Default::default() }
}
fn mirror_pad(pad: u16) -> u16 {
    (pad & !(button::LEFT | button::RIGHT)) | ((pad & button::LEFT) << 1) | ((pad & button::RIGHT) >> 1)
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
        notation: String::new(),
        prerequisites: vec![],
        drill: 1,
        recordings: vec![Recording {
            setup: 0,
            timing: 0,
            distance: 1040,
            pads: vec![(1, 1), (0, 4), (2, 1), (0, 34)],
            cues: vec![1, 0, 1, 0],
        }],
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
fn clean_hit_uses_the_close_record_only_in_range() {
    for (gap, expected) in [(1.04, (12, 150)), (1.14, (8, 100))] {
        let mut f = close(Mode::Practice);
        f.players[1].pos.x = f.players[0].pos.x + gap;
        let b = &mut Rc::get_mut(&mut f.data).unwrap().fighters[0];
        b.strikes.get_mut(&1).unwrap().clean =
            Some(crate::book::CleanHit { distance: 1100, damage: 12, hit: Default::default() });
        f.tick(&pads(1, 0));
        for _ in 0..10 {
            f.tick(&Input::default());
        }
        let p = f.players[0];
        assert_eq!((p.last_damage, p.damage_percent), expected, "gap {gap}");
    }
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
    f.tick(&key(Key::Start));
    assert_eq!(f.training.cursor, 3);
    for _ in 0..3 {
        f.tick(&key(Key::Up));
    }
    f.tick(&key(Key::Button(2)));
    assert_eq!(f.training.dummy, 1);
    assert!(!f.paused);
    for k in [Key::Start, Key::Up, Key::Up] {
        f.tick(&key(k));
    }
    for event in [Event::Select, Event::Leave] {
        assert_eq!(f.tick(&key(Key::Button(3))), Event::None);
        assert_eq!(f.training.confirm, Some(false));
        assert_eq!(f.tick(&key(Key::Button(3))), Event::None);
        assert_eq!(f.training.confirm, None);
        for k in [Key::Button(2), Key::Right] {
            f.tick(&key(k));
        }
        assert_eq!(f.tick(&key(Key::Button(3))), event);
        f.tick(&key(Key::Down));
    }
}

#[test]
fn practice_modes_skip_inactive_settings() {
    let mut f = close(Mode::Practice);
    for k in [Key::Start, Key::Right, Key::Down, Key::Down, Key::Down, Key::Right, Key::Down] {
        f.tick(&key(k));
    }
    assert_eq!(f.training.mode, PracticeMode::Cpu);
    assert_eq!(f.difficulty, 2);
    assert_eq!(f.training.cursor, 6);
    for _ in 0..4 {
        f.tick(&key(Key::Up));
    }
    for k in [Key::Right, Key::Down, Key::Down, Key::Down, Key::Left, Key::Down, Key::Down] {
        f.tick(&key(k));
    }
    assert_eq!(f.training.mode, PracticeMode::Defensive);
    assert_eq!((f.training.interval, f.training.cursor), (2, 6));
    f.tick(&key(Key::Up));
    assert_eq!(f.training.cursor, 4);
}

#[test]
fn jumps_crouches_and_vertical_taps() {
    use button::*;
    for dir in [UP, DOWN] {
        let mut f = close(Mode::Versus);
        for _ in 0..3 {
            f.tick(&pads(dir, 0));
        }
        for _ in 0..10 {
            f.tick(&Input::default());
        }
        assert_eq!(f.players[0].action, Action::Side(dir == UP));
        assert!(f.players[0].pos.y.abs() > 0.65);
        for _ in 0..20 {
            f.tick(&Input::default());
        }
        assert_eq!(f.players[0].action, Action::Idle);
    }
    let mut f = close(Mode::Versus);
    for _ in 0..20 {
        f.tick(&pads(UP, DOWN | 4));
    }
    assert_eq!(f.players[0].hp, LIFE);
    assert_eq!(f.players[0].action, Action::Jump(0));
    for _ in 0..27 {
        f.tick(&Input::default());
    }
    assert_eq!(f.players[0].action, Action::Idle);
    let mut f = close(Mode::Versus);
    for _ in 0..16 {
        f.tick(&pads(DOWN, DOWN | LEFT));
    }
    assert_eq!(f.players[0].action, Action::Block(true));
    assert_eq!(f.players[1].action, Action::CrouchWalk);
    assert!(f.players[1].pos.x < 0.35);
    f.tick(&Input::default());
    assert_eq!(f.players[0].action, Action::Idle);
    for _ in 0..4 {
        f.tick(&pads(UP, 0));
    }
    f.tick(&pads(UP | 8, 0));
    assert_eq!(f.players[0].action, Action::Attack(5));
}

#[test]
fn freestyle_guard_levels_and_quick_rolls() {
    for (dummy, attack, expect) in [
        (1, 4 | button::DOWN, 13),
        (2, 4 | button::DOWN, 13),
        (2, 1, 0),
        (3, 4 | button::DOWN, 0),
        (3, 4, 15),
        (4, 4 | button::DOWN, 0),
        (4, 4, 0),
        (5, 1, 0),
    ] {
        let mut f = close(Mode::Practice);
        f.training.dummy = dummy;
        for _ in 0..35 {
            f.tick(&pads(attack, 0));
        }
        assert_eq!(f.totals, [0, expect], "dummy {dummy}, input {attack}");
    }
    for dummy in [6, 7] {
        let mut f = close(Mode::Practice);
        f.training.dummy = dummy;
        let hit = &mut Rc::get_mut(&mut f.data).unwrap().fighters[0].strikes.get_mut(&1).unwrap().hit;
        hit.knockdown = true;
        hit.frames = 12;
        for _ in 0..40 {
            f.tick(&pads(1, 0));
        }
        assert_eq!(f.players[1].action, Action::Roll(dummy == 6));
        assert_eq!(f.players[1].pos.y > 0., dummy == 6);
        for _ in 0..40 {
            f.tick(&Input::default());
        }
        assert_eq!(f.players[1].action, Action::Idle);
    }
}

#[test]
fn capture_replays_hit_stop_and_ignores_menu_controls() {
    use button::*;
    let mut f = close(Mode::Practice);
    f.training.capture = true;
    f.training.analysis = true;
    for pad in [TAG, TAG | 8, TAG | 8, 8, 0] {
        f.tick(&pads(pad, 0));
    }
    assert!(f.drill.recording);
    assert_eq!(f.players[0].action, Action::Idle);
    for t in 0..48 {
        if f.tick(&pads(
            match t {
                0 => 1,
                4 => 2,
                _ => 0,
            },
            0,
        )) == Event::Hit
        {
            assert_ne!(f.analysis_tint(0), f.analysis_tint(1));
        }
    }
    for k in [Key::Start, Key::Start] {
        f.tick(&key(k));
    }
    f.tick(&pads(TAG | 8, 0));
    f.tick(&Input::default());
    assert_eq!(f.drill.tape.len(), 48);
    assert!(!f.drill.recording);
    assert_eq!(f.analysis_tint(0), None);
    assert_eq!(f.totals, [0, 20]);
    f.tick(&pads(TAG, 0));
    for _ in 0..180 {
        f.tick(&Input::default());
    }
    assert_eq!(f.drill.playing, None);
    assert_eq!(f.totals, [0, 40]);
    assert_eq!(f.players[1].hp, LIFE);
    f.tick(&pads(TAG, 0));
    f.tick(&Input::default());
    f.tick(&pads(LEFT, 0));
    assert!(f.drill.playing.is_none());
}

#[test]
fn defensive_drill_waits_for_select_and_mirrors_input() {
    use button::*;
    let mut f = close(Mode::Practice);
    let b = &mut Rc::get_mut(&mut f.data).unwrap().fighters[0];
    b.commands.push(Command {
        name: "Step".into(),
        notation: String::new(),
        prerequisites: vec![],
        drill: 2,
        recordings: vec![
            Recording { setup: 0, timing: 0, distance: 1600, pads: vec![(0, 10)], cues: vec![0] },
            Recording { setup: 0, timing: 0, distance: 1600, pads: vec![(RIGHT, 4), (0, 6)], cues: vec![1, 0] },
        ],
    });
    f.drill.rows.push(1);
    for k in [Key::Start, Key::Left, Key::Button(3), Key::Down, Key::Button(2), Key::Up, Key::Button(3)] {
        f.tick(&key(k));
    }
    assert_eq!(f.list, Some(0));
    assert_eq!(f.drill.choices, [1, 0]);
    for k in [Key::Button(2), Key::Button(2), Key::Button(0), Key::Start] {
        f.tick(&key(k));
    }
    assert_eq!(f.drill.choices, [1, 0]);
    for _ in 0..120 {
        f.tick(&Input::default());
    }
    assert_eq!(f.players[1].pos.x, 0.52);
    f.tick(&pads(TAG, 0));
    assert_eq!(f.players[1].action, Action::Step(true));
    assert!(f.players[1].pos.x < 0.52);
    for _ in 0..100 {
        f.tick(&pads(button::LEFT, 0));
    }
    assert!(f.drill.running);
    f.tick(&pads(TAG, 0));
    assert!(!f.drill.running);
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
    f.tick(&key(Key::Button(0)));
    assert!(f.paused && f.list.is_none());
    f.tick(&key(Key::Button(3)));
    f.tick(&key(Key::Button(2)));
    f.tick(&key(Key::Back));
    assert_eq!(f.list, Some(0));
    assert!(f.preview().is_none());
}
#[test]
fn automatic_hit_keeps_time_and_buffered_input_takes_priority() {
    for (branch, second_frame, damage) in [(false, 15, 15), (true, 8, 12)] {
        let mut f = close(Mode::Practice);
        let b = &mut Rc::get_mut(&mut f.data).unwrap().fighters[0];
        b.strikes.get_mut(&1).unwrap().automatic =
            Some(Link { buttons: 0, directions: 0, first: 8, last: 8, switch: 8, to: 3 });
        let m = b.strikes.get_mut(&3).unwrap();
        m.first = 15;
        m.last = 16;
        let mut hits = vec![];
        for frame in 0..40 {
            let pad = if frame == 0 {
                1
            } else if branch && frame == 4 {
                2
            } else {
                0
            };
            if f.tick(&pads(pad, 0)) == Event::Hit {
                let p = f.players[0];
                hits.push((p.frame, p.last_damage));
            }
        }
        assert_eq!(hits, [(8, 8), (second_frame, damage)]);
        assert_eq!(f.players[1].hp, LIFE - 8 - damage);
        assert_eq!(f.marks.iter().flatten().count(), 2);
        for _ in 0..60 {
            f.tick(&Input::default());
        }
        assert!(f.marks.iter().all(Option::is_none));
    }
}
#[test]
fn knockdown_slides_and_plays_a_get_up_before_control_returns() {
    let mut f = close(Mode::Practice);
    let r = &mut Rc::get_mut(&mut f.data).unwrap().fighters[0].strikes.get_mut(&1).unwrap().hit;
    r.knockdown = true;
    r.frames = 12;
    r.slide = (10, 70);
    let mut actions = vec![];
    for frame in 0..64 {
        f.tick(&pads(if frame == 0 { 1 } else { 0 }, 0));
        actions.push(f.players[1].action);
    }
    assert_eq!(actions.iter().filter(|&&a| a == Action::Rise).count(), 24);
    assert_eq!(f.players[1].action, Action::Idle);
    assert!((f.players[1].pos.x - 1.22).abs() < 0.001);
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
    let mut runs = 0;
    let mut setups = 0;
    let mut drills = 0;
    let mut mapped = 0;
    let mut total = 0;
    let mut connected = 0;
    let mut throw_inputs = 0;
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
            let mut seen = std::collections::BTreeSet::new();
            let mut next = m.automatic;
            while let Some(l) = next {
                assert!(seen.insert(l.to), "automatic loop at {i} {}", l.to);
                next = b.strikes[&l.to].automatic;
            }
            for r in [m.hit, m.guard, m.counter] {
                if r.motion & 0xc000 == 0x4000 {
                    assert!(!b.reactions[&r.motion].frames.is_empty());
                }
            }
            assert!(m.first <= m.last && m.last < m.end);
            if m.first == 0 {
                assert!(m.automatic.is_some() || m.motion & 0x8000 == 0);
            }
            for p in &m.parries {
                assert!(p.first <= p.last && b.strikes.contains_key(&p.to));
            }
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
            assert!(!c.notation.trim().is_empty());
            assert!(c.prerequisites.iter().all(|&n| usize::from(n) < b.commands.len()));
            setups += usize::from(!c.prerequisites.is_empty());
            drills += usize::from(c.defensive().is_some());
            for run in &c.recordings {
                assert_eq!(run.cues.len(), run.pads.len());
                assert!(!run.pads.is_empty());
                runs += 1;
            }
            match moves::status(b, c) {
                "Button sequence mapped" => mapped += 1,
                "Throw input" => throw_inputs += 1,
                "Directional inputs only" => directional += 1,
                _ => {}
            }
            let mut demo = Fight::new(Mode::Practice, [i, (i + 1) % 33], data.clone(), 0);
            demo.paused = true;
            demo.list = Some(row);
            demo.tick(&key(Key::Start));
            let mut hit = false;
            let duration: usize = c.demo().pads.iter().map(|&(_, n)| usize::from(n)).sum();
            for _ in 0..duration * 8 + 240 {
                let before = demo.totals[1];
                if demo.tick(&Input::default()) == Event::Hit && demo.totals[1] > before {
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
        "{strikes} strikes, {intros} intros, {total} commands, {mapped} mapped, {throw_inputs} throw inputs, {directional} directional, {connected} with contact"
    );
    assert_eq!(total, 2971);
    assert_eq!((setups, drills, runs), (469, 2687, 3252));
    let jin = &data.fighters[10];
    for command in &jin.commands[30..=33] {
        assert_eq!(command.prerequisites, [29]);
        assert!(command.notation.starts_with("During Mental Alertness (2)"));
    }
    assert_eq!(moves::status(jin, &jin.commands[55]), "Button sequence mapped");
    assert!(mapped >= 2360);
    assert!(throw_inputs >= 303);
    assert!(connected >= 2531);
    assert!(strikes >= 3400);
    let b = &data.fighters[16];
    // Kazuya against Jin. The two Rising Uppercut and Hell Lancer
    // recordings approach through different directional states.
    for (row, damage) in
        [(21, 18), (25, 40), (26, 80), (27, 25), (32, 25), (34, 23), (36, 35), (39, 23), (41, 35), (42, 43)]
    {
        let mut preview = Fight::new(Mode::Practice, [16, 10], data.clone(), 5);
        preview.paused = true;
        preview.list = Some(row);
        preview.tick(&key(Key::Start));
        let mut hits = vec![];
        let mut approach = false;
        for _ in 0..360 {
            let event = preview.tick(&Input::default());
            if preview.list.is_some() {
                break;
            }
            let p = preview.players[0];
            approach |= matches!(p.action, Action::Approach(_));
            if event == Event::Hit {
                hits.push((p.last_damage, p.damage_percent));
            }
        }
        let percent = if row == 42 { 150 } else { 100 };
        assert_eq!(hits, [(damage, percent)], "Kazuya row {row}");
        assert_eq!(preview.list, Some(row));
        if row >= 34 {
            assert!(approach, "Kazuya row {row} skipped the dash");
        }

        // Feed both live controllers independently of the demonstration
        // code. Neutral guards the blockable strikes. Crouching avoids
        // the highs. Both versions of Lightning Uppercut bypass guard.
        let r = b.commands[row].demo();
        for attacker in 0..2 {
            for defender in [0, button::DOWN] {
                let mut ids = [10, 10];
                ids[attacker] = 16;
                let mut live = Fight::new(Mode::Versus, ids, data.clone(), 0);
                live.phase = Phase::Play;
                let d = f32::from(r.distance) * 0.0005;
                live.players[0].pos.x = -d;
                live.players[1].pos.x = d;
                let mut guarded = false;
                for mask in r.pads.iter().flat_map(|&(p, len)| std::iter::repeat_n(p, usize::from(len))).take(80) {
                    let input = if attacker == 0 { pads(mask, defender) } else { pads(defender, mirror_pad(mask)) };
                    guarded |= live.tick(&input) == Event::Guard;
                }
                let unblockable = matches!(row, 25 | 26);
                assert_eq!(guarded, !unblockable && defender == 0, "Kazuya row {row}, P{}", attacker + 1);
                let expected = if unblockable || defender != 0 && matches!(row, 21 | 27 | 42) { damage } else { 0 };
                assert_eq!(LIFE - live.players[1 - attacker].hp, expected, "Kazuya row {row}, P{}", attacker + 1);
            }
        }
    }
    // Releasing back during the charge cancels the extension. Holding
    // through its final frame continues the wind-up without starting over.
    let uppercut = &b.strikes[&437];
    let charge = uppercut.charge.unwrap();
    assert_eq!((charge.first, charge.last, charge.to), (5, 30, 438));
    for release in [5, 15, 30, 31] {
        let mut pending = None;
        for t in 1..=31 {
            moves::hold(uppercut, t, if t < release { 16 } else { 32 }, &mut pending);
        }
        assert_eq!(moves::transition(b, 437, 31, pending), (release == 31).then_some((438, 31)));
    }
    // Backdash + right punch has a special command inside 1.8 metres.
    for (gap, expected) in [(1.79, 526), (1.81, 465)] {
        let mut steps = moves::Footwork::default();
        for d in [16, 32, 16] {
            steps.step(b, d, d == 16, gap);
        }
        assert_eq!(steps.button(b, 2, 16).unwrap().to, expected);
    }
    // The spinning kick changes clips partway through the jump.
    // Its next active frame continues from the shared takeoff.
    assert_eq!(moves::status(b, &b.commands[29]), "Button sequence mapped");
    assert_eq!(
        moves::transition(b, 320, 26, b.strikes[&320].links.iter().copied().find(|l| l.to == 430)),
        Some((430, 26))
    );
    // A brief neutral release appears during Gates of Hell on the disc.
    // A prolonged pause must still break the directional sequence.
    for gap in [0, 1, 9] {
        let mut seq = moves::Footwork::default();
        for (d, n) in [(4, 27), (8, 5), (4, 3), (32, gap), (4, 2), (8, 8)] {
            for _ in 0..n {
                seq.step(b, d, false, 2.);
            }
        }
        assert_eq!(seq.grab(b, 3, 8).is_some(), gap <= 1);
    }
    let mut gates = Fight::new(Mode::Practice, [16, 10], data.clone(), 5);
    gates.list = Some(64);
    gates.tick(&key(Key::Start));
    let mut hits = vec![];
    for _ in 0..300 {
        if gates.tick(&Input::default()) == Event::Hit {
            hits.push(gates.players[0].last_damage);
        }
    }
    assert_eq!(hits, [20, 20]);
    let mut steps = moves::Footwork::default();
    for dir in [64, 32, 4] {
        steps.step(b, dir, dir == 64, 2.);
    }
    assert_eq!(steps.button(b, 2, 8).unwrap().to, 476);
    assert_eq!(moves::opener(b, 2, 8).unwrap().to, 478);
    eprintln!(
        "{} automatic links, {} target poses",
        data.fighters.iter().flat_map(|b| b.strikes.values()).filter(|s| s.automatic.is_some()).count(),
        data.fighters.iter().map(|b| b.reactions.len()).sum::<usize>()
    );
    // The command list and ordinary pad input must use the same combat rules.
    // Compare individual damage events as well as the final counter. A late
    // second button in the axe kick path replaces the second punch.
    for (row, expected) in [
        (0, &[7u8, 12][..]),
        (1, &[7, 11, 25]),
        (2, &[7, 12, 22]),
        (3, &[6, 10, 10, 10, 10]),
        (9, &[28]),
        (10, &[5, 5, 5, 7]),
        (19, &[15]),
        (26, &[12, 15, 21]),
        (29, &[]),
        (30, &[22]),
        (31, &[24]),
        (32, &[30]),
        (33, &[15]),
        (37, &[]),
        (39, &[15]),
        (40, &[18]),
        (41, &[30]),
        (45, &[25, 4, 5]),
        (54, &[]),
        (55, &[12, 7, 7, 10, 8, 8, 8, 10, 18, 25]),
        (56, &[12, 23]),
        (57, &[6, 9, 20]),
        (58, &[12, 12, 19]),
        (59, &[40]),
        (60, &[50]),
        (61, &[2, 2, 2, 2, 4, 28]),
        (62, &[35]),
        (63, &[]),
    ] {
        let mut f = Fight::new(Mode::Practice, [10, 16], data.clone(), 5);
        f.paused = true;
        f.list = Some(row);
        f.tick(&key(Key::Start));
        let mut hits = vec![];
        let mut rising = false;
        let mut opener = None;
        let mut parried = false;
        let mut distance = 0.0_f32;
        for _ in 0..600 {
            let event = f.tick(&Input::default());
            if f.list.is_some() {
                break;
            }
            let [a, b] = f.players;
            parried |= event == Event::Guard && matches!(a.action, Action::Attack(719..=722));
            if let Action::Attack(id) = a.action {
                opener.get_or_insert(id);
            }
            rising |= b.action == Action::Rise;
            distance = distance.max(a.pos.distance(b.pos));
            if event == Event::Hit {
                hits.push(a.last_damage);
                if row == 26 && hits.len() == 3 {
                    assert_eq!(f.marks.iter().flatten().count(), 1);
                }
                let chain = if row == 26 && hits.len() == 3 { &hits[2..] } else { &hits[..] };
                assert_eq!(usize::from(a.combo), chain.len(), "Jin row {row} at {hits:?}");
                assert_eq!(a.throw_damage, (56..=62).contains(&row));
                assert_eq!(a.damage, chain.iter().copied().map(u16::from).sum::<u16>());
                let level = match row {
                    30 | 31 | 40 => Some(2),
                    32 | 41 => Some(5),
                    33 => Some(1),
                    45 => Some([2, 5, 5][hits.len() - 1]),
                    55 => Some([5, 1, 2, 5, 2, 2, 2, 5, 1, 5][hits.len() - 1]),
                    _ => None,
                };
                if let Some(level) = level {
                    assert_eq!(f.marks[3].map(|(_, height)| height), Some(level), "Jin row {row}");
                }
                let percent = if row == 45 { [100, 70, 50][hits.len() - 1] } else { 100 };
                assert_eq!(a.damage_percent, percent, "Jin row {row}");
                if hits.len() == expected.len() && matches!(row, 1 | 2 | 19) {
                    assert_eq!(matches!(b.action, Action::Stun(_, _, true)), matches!(row, 1 | 2));
                }
            }
        }
        assert_eq!(hits, expected, "Jin row {row}");
        assert_eq!(f.list, Some(row));
        assert!(f.paused);
        match row {
            1 | 2 | 33 => assert!(rising),
            29..=32 => assert_eq!(opener, Some(352)),
            37 => assert_eq!(opener, Some(622)),
            54 => assert_eq!(opener, Some(437)),
            63 => assert!(parried, "parry demo did not intercept the attack"),
            19 => assert!(!rising),
            10 => assert!(distance > 1.85),
            _ => {}
        }
        if row == 2 {
            assert!(distance > 3.5);
        }
    }
    for (gap, inputs, expected) in [
        (1.3, &[(0, 3)][..], &[5u8, 5, 5, 7][..]),
        (1.3, &[(0, 1), (1, 3)], &[5, 5, 5, 7]),
        (1.5, &[(0, 1), (9, 2), (15, 4)], &[7, 11, 25]),
        (1.5, &[(0, 8), (1, 8), (2, 8), (3, 8), (4, 8), (5, 12)], &[28]),
        (1.4, &[(0, button::LEFT | 1), (37, 1)], &[22]),
    ] {
        let mut f = Fight::new(Mode::Practice, [10, 16], data.clone(), 5);
        f.players[0].pos.y = -gap * 0.5;
        f.players[1].pos.y = gap * 0.5;
        let mut hits = vec![];
        for t in 0..110 {
            let pad = inputs.iter().find(|(when, _)| *when == t).map_or(0, |&(_, pad)| pad);
            if f.tick(&pads(pad, 0)) == Event::Hit {
                hits.push(f.players[0].last_damage);
            }
        }
        assert_eq!(hits, expected);
    }
    for side in [0, 1] {
        for gap in [1.6, 2.6] {
            let mut f = Fight::new(Mode::Versus, [10, 10], data.clone(), 0);
            f.phase = Phase::Play;
            f.players[0].pos.x = -gap * 0.5;
            f.players[1].pos.x = gap * 0.5;
            let mut controls = [0; 2];
            controls[side] = 5;
            f.tick(&pads(controls[0], controls[1]));
            let mut caught = false;
            for _ in 0..28 {
                f.tick(&Input::default());
                caught |= f.pair.is_some();
            }
            assert_eq!(caught, gap < 2., "side {side}, gap {gap}");
        }
    }
    // Side and rear grabs in the PS2 demos exchange screen positions.
    // Play the same pads in a live match with each controller in turn.
    for row in [56, 58, 59, 60] {
        for attacker in 0..2 {
            let mut f = Fight::new(Mode::Versus, [10, 10], data.clone(), 0);
            f.phase = Phase::Play;
            let r = jin.commands[row].demo();
            let d = (f32::from(r.distance) * 0.0005).clamp(0.45, 2.);
            f.players[0].pos.x = -d;
            f.players[1].pos.x = d;
            let mut paired = false;
            let mut camera = f.screen_axis();
            for pad in r
                .pads
                .iter()
                .flat_map(|&(p, len)| std::iter::repeat_n(p, usize::from(len)))
                .chain(std::iter::repeat(0))
                .take(450)
            {
                let input = if attacker == 0 { pads(pad, 0) } else { pads(0, mirror_pad(pad)) };
                f.tick(&input);
                if paired || f.pair.is_some() {
                    assert!(camera.dot(f.screen_axis()) > 0.96, "camera jumped in row {row}");
                }
                camera = f.screen_axis();
                if paired && f.pair.is_none() {
                    break;
                }
                paired |= f.pair.is_some();
            }
            assert!(paired && f.pair.is_none(), "missing throw {row}, attacker {attacker}");
            let switched = row != 56;
            assert_eq!(camera.dot(f.axis()) < 0., switched, "row {row}, attacker {attacker}");
            let (forward, back) = if switched { (button::LEFT, button::RIGHT) } else { (button::RIGHT, button::LEFT) };
            f.tick(&pads(forward, back));
            assert!(f.players.iter().all(|p| p.action == Action::Step(true)));
            f.tick(&pads(back, forward));
            assert!(f.players.iter().all(|p| p.action == Action::Step(false)));
            f.tick(&pads(back | button::DOWN, forward | button::DOWN));
            assert!(f.players.iter().all(|p| p.action == Action::Block(true)));
        }
    }
    // The demo must cope with different start-up windows.
    for opponent in [11, 16, 12] {
        let mut f = Fight::new(Mode::Practice, [10, opponent], data.clone(), 0);
        f.list = Some(63);
        f.tick(&key(Key::Start));
        let mut parried = false;
        for _ in 0..55 {
            parried |=
                f.tick(&Input::default()) == Event::Guard && matches!(f.players[0].action, Action::Attack(719..=722));
        }
        assert!(parried, "demo vs {opponent}");
        assert_eq!(f.totals, [0, 0]);
    }
    // Kazuya's jab reaches Jin at frame ten. The disc parry is
    // active on frames 2 through 8, inclusive. Try both input chords.
    for chord in [5, 10] {
        for delay in [1, 2, 8, 9] {
            let mut f = Fight::new(Mode::Versus, [10, 16], data.clone(), 0);
            f.phase = Phase::Play;
            f.players[0].pos.x = -0.75;
            f.players[1].pos.x = 0.75;
            let mut outcome = Event::None;
            for t in 0..15 {
                let event = f.tick(&pads(if t == delay { button::LEFT | chord } else { 0 }, u16::from(t == 0)));
                if event != Event::None {
                    outcome = event;
                }
            }
            let expected = if (2..=8).contains(&delay) { Event::Guard } else { Event::Hit };
            assert_eq!(outcome, expected, "parry {chord} at tick {delay}");
        }
    }
    let mut evil = moves::Footwork::default();
    for dir in [32, 16, 32, 64] {
        evil.step(jin, dir, dir != 32, 2.);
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
        evil.step(jin, 64, false, 2.);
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
    for (steps, counter) in [(0, false), (32, false), (32, true)] {
        let mut practice = Fight::new(Mode::Practice, [10, 16], data.clone(), 5);
        practice.training.counter = counter;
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
        let expected = if steps == 0 {
            vec![]
        } else if counter {
            vec![8, 12]
        } else {
            vec![7, 12]
        };
        assert_eq!(hits, expected, "after {steps} steps");
        assert_eq!(practice.players[0].counter, counter);
        assert_eq!(practice.totals, [0, hits.iter().map(|&d| u32::from(d)).sum()]);
    }
    let mut drill = Fight::new(Mode::Practice, [10, 16], data.clone(), 5);
    for k in [Key::Start, Key::Left, Key::Button(3), Key::Button(2), Key::Button(0), Key::Start] {
        drill.tick(&key(k));
    }
    assert_eq!(drill.book(drill.list_side()).commands[0].name, "Flash Punch Combo");
    assert_eq!(drill.list_len(), 61);
    assert_eq!(drill.book(1).commands[drill.command_id(52)].name, "10 Hit Combo 1");
    assert_eq!(drill.book(1).commands[drill.command_id(57)].name, "Stonehead");
    assert_eq!(drill.book(1).commands[drill.command_id(60)].name, "Gates of Hell");
    drill.tick(&pads(button::TAG, 0));
    let mut guarded = 0;
    for _ in 0..400 {
        guarded += usize::from(drill.tick(&pads(button::TARGET, 0)) == Event::Guard);
    }
    assert!(guarded >= 3, "only {guarded} blocked hits");
    assert_eq!(drill.totals, [0, 0]);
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
    assert_eq!(g.picks.map(|p| (p.id, p.costume)), [(if data.locked { 17 } else { 10 }, 1), (16, 1)]);
    for _ in 0..4 {
        g.tick(data, &key(Key::Left));
    }
    assert_eq!(g.arena, if data.locked { 4 } else { 5 });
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
    assert_eq!(app.session.page, Page::Options);
    app.session.tick(&app.data, &key(Key::Down));
    app.session.tick(&app.data, &key(Key::Start));
    assert_eq!(app.session.page, Page::Menu);
    assert_eq!(app.session.difficulty, 2);
    let mut g = Session::default();
    g.tick(&app.data, &key(Key::Button(3)));
    assert_eq!(g.page, Page::Select(0));
    let mut quick = Session::default();
    quick.tick(&app.data, &Input { pads: [button::TAG | 8, 0, 0, 0], ..key(Key::Button(3)) });
    assert_eq!(quick.game.unwrap().mode, Mode::Solo);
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
                Action::SideWalk(true),
                Action::SideWalk(false),
                Action::Side(false),
                Action::Jump(0),
                Action::Roll(true),
                Action::Roll(false),
                Action::CrouchWalk,
                Action::Win,
                Action::Rise,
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

fn menu_catalog(locked: bool) -> Catalog {
    Catalog {
        pack: "t5".into(),
        format: 1,
        locked,
        fighters: vec![Costume {
            costume: 0,
            name: String::new(),
            file: String::new(),
            portrait: None,
            stance: String::new(),
            clips: vec![(String::new(), 1)],
        }],
        stages: (0..18).map(|_| Stage { name: String::new(), file: String::new() }).collect(),
        items: vec![],
        music: vec![],
        combat_index: None,
        roster: (0..33).map(|_| Person { name: String::new(), first: 0, count: 2 }).collect(),
        combat: example(),
    }
}

#[test]
fn roster_and_arena_selection_respect_the_builder_flag() {
    use std::collections::BTreeSet;
    sdk::set_handler(|_| Some(vec![]));
    for locked in [false, true] {
        let data = menu_catalog(locked);
        let mut g = Session { cursor: 3, ..Default::default() };
        g.tick(&data, &key(Key::Start));
        for side in 0..2 {
            assert_eq!(g.page, Page::Select(side));
            let images = ui::draw(&data, &g, [1280., 960.]);
            let questions = images
                .iter()
                .filter(|d| matches!(d, sdk::Draw::Image { texture, .. } if *texture == ui::SELECT + 127))
                .count();
            assert_eq!(questions, if locked { 11 } else { 0 });
            let mut seen = BTreeSet::new();
            for _ in 0..3 {
                for _ in 0..COLUMNS {
                    let id = g.picks[side].id;
                    seen.insert(id);
                    for (a, b) in [(Key::Up, Key::Down), (Key::Right, Key::Left)] {
                        g.tick(&data, &key(a));
                        g.tick(&data, &key(b));
                        assert_eq!(g.picks[side].id, id);
                    }
                    g.tick(&data, &key(Key::Right));
                }
                g.tick(&data, &key(Key::Down));
            }
            let expected =
                (0..33).filter(|id| !locked || !matches!(id, 9 | 12 | 13 | 15 | 20 | 22..=25 | 27..=29 | 32));
            assert_eq!(seen, expected.collect());
            g.tick(&data, &key(Key::Start));
        }
        assert_eq!(g.page, Page::Stage);
        for (page, button) in [(Page::Stage, Key::Left), (Page::Stage, Key::Right), (Page::Gallery, Key::Button(3))] {
            g.go(page);
            let mut stages = BTreeSet::new();
            while stages.insert(g.arena) {
                g.tick(&data, &key(button));
            }
            assert_eq!(g.arena, FIRST_STAGE);
            assert_eq!(stages, (0..18).filter(|id| !locked || !matches!(id, 8 | 14..=17)).collect());
        }
        // Let the clock select Raven. Check the next pick across the
        // central locked cell, then wrap from the very last slot.
        let mut team = Session { cursor: 4, ..Default::default() };
        team.tick(&data, &key(Key::Start));
        team.time = 1799;
        team.tick(&data, &Input::default());
        assert_eq!(team.picks[0].id, if locked { 26 } else { 32 });
        team.picks[0].id = GRID[32];
        team.tick(&data, &key(Key::Start));
        assert_eq!(team.picks[0].id, if locked { GRID[11] } else { GRID[0] });
    }
}

#[test]
fn damage_trail_runs_through_hit_stop_and_stops_on_pause() {
    for damage in [25, 80] {
        let mut f = close(Mode::Practice);
        Rc::get_mut(&mut f.data).unwrap().fighters[0].strikes.get_mut(&1).unwrap().damage = damage;
        for _ in 0..15 {
            f.tick(&pads(1, 0));
            if f.players[1].hp != LIFE {
                break;
            }
        }
        assert_eq!(f.players[1].hp, LIFE - damage);
        assert_eq!(f.players[1].trail(), Some((144., 1.)));
        f.tick(&key(Key::Start));
        f.tick(&Input::default());
        f.tick(&key(Key::Start));
        assert_eq!(f.players[1].trail(), Some((144., 1.)));
        for _ in 0..15 {
            f.tick(&Input::default());
        }
        assert_eq!(f.players[1].trail(), Some((144. - f32::from(damage) / 2., 0.5)));
        for _ in 0..15 {
            f.tick(&Input::default());
        }
        assert_eq!(f.players[1].trail(), None);
    }
}

#[test]
fn menu_cues_follow_accepted_actions() {
    let audio = Rc::new(std::cell::RefCell::new(vec![]));
    let captured = audio.clone();
    sdk::set_handler(move |call| {
        if let Call::SoundFile(s) = call {
            captured.borrow_mut().push((s.path.to_string(), s.voice));
        }
        Some(vec![])
    });
    let data = menu_catalog(false);
    let mut g = Session { cursor: 5, ..Default::default() };
    for k in [Key::Left, Key::Down, Key::Start, Key::Down, Key::Right, Key::Right, Key::Button(2), Key::Back] {
        g.tick(&data, &key(k));
    }
    let mut f = close(Mode::Practice);
    audio::tick(&mut f, &Input { blurred: true, ..Default::default() });
    for k in [Key::Button(3), Key::Up, Key::Button(0), Key::Start] {
        audio::tick(&mut f, &key(k));
    }
    let expected = [
        ("33_05", None),
        ("33_select", None),
        ("33_05", None),
        ("33_05", None),
        ("33_05", None),
        ("33_06", None),
        ("53_08", Some(0)),
        ("33_03", None),
        ("33_06", None),
        ("33_03", None),
        ("33_06", None),
    ];
    assert_eq!(*audio.borrow(), expected.map(|(name, voice)| (format!("assets/t5/effects/{name}.flac"), voice)));
    audio.borrow_mut().clear();
    let mut solo = Session::default();
    solo.tick(&data, &key(Key::Start));
    for tick in 1..=69 {
        solo.tick(&data, &Input::default());
        assert_eq!(audio.borrow().len(), if tick < 69 { 1 } else { 2 });
    }
    assert!(audio.borrow().last().unwrap().0.ends_with("54_00.flac"));
    solo.tick(&data, &key(Key::Start));
    assert_eq!(solo.page, Page::Versus(Mode::Arcade));
    audio.borrow_mut().clear();
    for tick in 1..=173 {
        solo.tick(&data, &Input::default());
        let expected = match tick {
            121 => "54_01.flac",
            173 => "33_08.flac",
            _ => "",
        };
        let calls = audio.take();
        if expected.is_empty() {
            assert!(calls.is_empty());
        } else {
            assert_eq!(calls.len(), 1);
            assert!(calls[0].0.ends_with(expected));
        }
    }
}

#[test]
fn practice_strikes_use_disc_swing_and_contact_sounds() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Rc<Combat> = Rc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let sounds = Rc::new(std::cell::RefCell::new(vec![]));
    let calls = sounds.clone();
    sdk::set_handler(move |call| {
        if let Call::SoundFile(sound) = call {
            assert!(pak.size(sound.path).is_some(), "{}", sound.path);
            calls.borrow_mut().push(sound.path.to_string());
        }
        Some(vec![])
    });
    // Jin against Kazuya at close range. The reference used PS2
    // Square, Triangle, Cross and Circle from the same saved position.
    for (pad, damage, clips) in [
        (1, 7, &["35_30", "35_06", "35_30"][..]),
        (2, 9, &["35_30", "35_07", "35_30"]),
        (4, 19, &["35_30", "35_31", "10_00", "35_16", "16_08"]),
        (8, 17, &["35_30", "35_31", "10_02", "35_16"]),
    ] {
        let mut f = Fight::new(Mode::Practice, [10, 16], data.clone(), 5);
        f.players[0].pos.y = -0.635;
        f.players[1].pos.y = 0.635;
        sounds.borrow_mut().clear();
        for tick in 0..60 {
            audio::tick(&mut f, &pads(if tick == 0 { pad } else { 0 }, 0));
        }
        assert_eq!(f.totals, [0, damage]);
        assert_eq!(
            *sounds.borrow(),
            clips.iter().map(|slot| format!("assets/t5/effects/{slot}.flac")).collect::<Vec<_>>(),
            "input {pad}"
        );
    }
    Ok(())
}
