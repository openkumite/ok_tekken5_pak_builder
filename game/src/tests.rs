use super::*;
use crate::book::{Book, Combat, Command, Link, Strike, Wall};
use crate::fight::{Action, LIFE, Phase, PracticeMode};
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
    b.commands.push(Command { name: "Step".into(), distance: 1600, pads: vec![(RIGHT, 4), (0, 6)] });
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
                assert!(m.automatic.is_some());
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
        (10, &[5, 5, 5, 7]),
        (19, &[15]),
        (39, &[15]),
        (55, &[12, 7, 7, 10, 8, 8, 8, 10, 18, 25]),
    ] {
        let mut f = Fight::new(Mode::Practice, [10, 16], data.clone(), 5);
        f.paused = true;
        f.list = Some(row);
        f.tick(&key(Key::Start));
        let mut hits = vec![];
        let mut rising = false;
        let mut distance = 0.0_f32;
        for _ in 0..600 {
            let event = f.tick(&Input::default());
            if f.list.is_some() {
                break;
            }
            let [a, b] = f.players;
            rising |= b.action == Action::Rise;
            distance = distance.max(a.pos.distance(b.pos));
            if event == Event::Hit {
                hits.push(a.last_damage);
                // A ten-hit string has gaps in which the target can recover.
                if row != 55 {
                    assert_eq!(usize::from(a.combo), hits.len(), "Jin row {row}");
                    assert_eq!(a.damage, hits.iter().copied().map(u16::from).sum::<u16>());
                }
                if hits.len() == expected.len() && matches!(row, 1 | 2 | 19) {
                    assert_eq!(matches!(b.action, Action::Stun(_, _, true)), matches!(row, 1 | 2));
                }
            }
        }
        assert_eq!(hits, expected, "Jin row {row}");
        assert_eq!(f.list, Some(row));
        assert!(f.paused);
        match row {
            1 | 2 => assert!(rising),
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
