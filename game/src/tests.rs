use super::*;
use crate::book::{Book, Combat, Command, Link, Recording, Strike, Wall};
use crate::fight::{Action, LIFE, Phase, PracticeMode};
use sdk::Call;
use std::rc::Rc;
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
fn example() -> Arc<Combat> {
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
            start: 0,
            timing: 0,
            distance: 1040,
            pads: vec![(1, 1), (0, 4), (2, 1), (0, 34)],
            cues: vec![1, 0, 1, 0],
        }],
    });
    Arc::new(Combat { fighters: vec![b], arenas: vec![vec![]], ..Default::default() })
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
        let b = &mut Arc::get_mut(&mut f.data).unwrap().fighters[0];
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
fn closing_the_practice_menu_does_not_attack() {
    // A pad or touch button stays down after the press that closes the menu.
    for (row, button) in [(1, 2), (1, 3), (0, 0), (0, 1)] {
        let mut f = close(Mode::Practice);
        f.paused = true;
        f.training.cursor = row;
        let held = pads(1 << button, 0);
        f.tick(&Input { keys: vec![(0, Key::Button(button))], ..held.clone() });
        assert!(!f.paused, "row {row}, button {button}");
        for _ in 0..12 {
            f.tick(&held);
            assert_eq!(f.players[0].action, Action::Idle, "row {row}, button {button}");
        }
        f.tick(&Input::default());
        f.tick(&held);
        assert!(matches!(f.players[0].action, Action::Attack(_)), "a fresh press still attacks");
    }
}
#[test]
fn a_knockout_on_the_last_tick_is_not_a_timeout() {
    for ticks in [1, 2] {
        let mut f = close(Mode::Versus);
        f.time = ticks;
        f.players[1].hp = 0;
        f.tick(&Input::default());
        assert!(matches!(f.phase, Phase::Result(_)));
        assert_eq!((f.time, f.winner(), f.wins), (1, Some(0), [1, 0]));
    }
    let mut f = close(Mode::Versus);
    f.time = 1;
    f.players[1].hp -= 1;
    f.tick(&Input::default());
    assert!(matches!(f.phase, Phase::Result(_)));
    assert_eq!((f.time, f.winner()), (0, Some(0)));
}
#[test]
fn hit_marks_follow_the_lens_on_any_screen() {
    let f = close(Mode::Practice);
    let h = fight::Impact {
        drift: Default::default(),
        point: glam::Vec2::new(0.4, 0.),
        height: 1.5,
        blocked: false,
        by: None,
        age: 0,
    };
    // Offsets from the centre in pixels of a screen 960 high.
    let offset = |aspect: f32| {
        let (x, y) = f.marker(h, aspect);
        ((x - 640.) * 960. * aspect / 1280., 480. - y)
    };
    let (x, y) = offset(4. / 3.);
    assert!(x > 50. && y > 50.);
    let (wide, tall) = offset(20. / 9.);
    assert!((wide - x).abs() < 0.1 && (tall - y).abs() < 0.1, "{wide}, {tall}");
    // The lens widens on a narrower screen to keep the same width in view.
    let (narrow, short) = offset(1.);
    assert!((narrow - x * 0.75).abs() < 0.1 && (short - y * 0.75).abs() < 0.1, "{narrow}, {short}");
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
fn local_pause_freezes_battle_and_never_restarts_on_confirm() {
    for mode in [Mode::Solo, Mode::Versus, Mode::Arcade] {
        let mut f = close(mode);
        f.time = 1000;
        f.players[0].hp = 70;
        f.wins[1] = 1;
        let ticks = f.ticks;
        f.tick(&key(Key::Start));
        assert!(f.paused);
        assert_eq!(f.pause_items().len(), 5);
        for k in [Key::Down, Key::Button(2), Key::Button(2), Key::Back] {
            assert_eq!(f.tick(&key(k)), Event::None);
        }
        assert!(f.paused && f.list.is_none() && f.preview().is_none());
        assert_eq!((f.menu.row, f.ticks, f.time), (1, ticks, 1000));
        f.tick(&key(Key::Up));
        f.tick(&Input { pads: [4, 0, 0, 0], ..key(Key::Button(2)) });
        assert!(!f.paused);
        assert_eq!((f.time, f.players[0].hp, f.wins), (1000, 70, [0, 1]));
        f.tick(&pads(4, 0));
        assert!(!matches!(f.players[0].action, Action::Attack(_)));
        f.tick(&Input { blurred: true, ..Default::default() });
        assert!(f.paused && f.menu.row == 0);
        // Exit Game is the last row, Return to Mode Select the one above.
        f.tick(&key(Key::Up));
        f.tick(&key(Key::Up));
        f.tick(&key(Key::Button(2)));
        assert_eq!((f.menu.row, f.menu.confirm), (3, Some(false)));
        assert_eq!(f.tick(&key(Key::Button(2))), Event::None);
        assert!(f.paused && f.menu.confirm.is_none());
        f.tick(&key(Key::Button(3)));
        f.tick(&key(Key::Right));
        assert_eq!(f.tick(&key(Key::Button(2))), Event::Leave);
    }
}

#[test]
fn exit_game_leaves_from_the_menu_and_asks_first_in_a_fight() {
    let exits = Rc::new(std::cell::Cell::new(0));
    let count = exits.clone();
    sdk::set_handler(move |call| {
        if let Call::Exit(_) = call {
            count.set(count.get() + 1);
        }
        Some(vec![])
    });
    let data = menu_catalog(false);
    let mut g = Session::default();
    g.tick(&data, &key(Key::Up));
    assert_eq!((g.cursor, MENU[g.cursor]), (EXIT_GAME, "EXIT GAME"));
    assert_eq!(exits.get(), 0);
    g.tick(&data, &key(Key::Start));
    assert_eq!(exits.get(), 1);

    let mut f = close(Mode::Versus);
    // No is the answer until the player changes it.
    for k in [Key::Start, Key::Up, Key::Button(2), Key::Button(2)] {
        f.tick(&key(k));
    }
    assert!(f.paused && exits.get() == 1);
    for k in [Key::Button(2), Key::Right, Key::Button(2)] {
        f.tick(&key(k));
    }
    assert_eq!(exits.get(), 2);
}

#[test]
fn every_menu_row_is_reachable_once() {
    let data = menu_catalog(false);
    let mut g = Session::default();
    let mut seen = vec![];
    for _ in 0..MENU.len() {
        seen.push(g.cursor);
        g.tick(&data, &key(Key::Down));
    }
    assert_eq!((seen.as_slice(), g.cursor), (&ROWS[..], 0));
}

#[test]
fn vs_pause_keeps_each_controllers_bindings_separate() {
    let mut f = close(Mode::Versus);
    for k in [Key::Start, Key::Down, Key::Down, Key::Button(2)] {
        f.tick(&key(k));
    }
    assert_eq!(f.menu.controller, Some([0, 0]));
    f.tick(&Input {
        pads: [0, 1 | button::RIGHT, 0, 0],
        keys: vec![(0, Key::Down), (1, Key::Button(0)), (1, Key::Right)],
        ..Default::default()
    });
    assert_eq!(f.menu.controller, Some([1, 0]));
    assert_eq!(f.controls.map(|c| c.pad(1)), [1, 2]);
    f.tick(&key(Key::Right));
    assert_eq!(f.controls.map(|c| c.vibration), [true, false]);
    f.tick(&pads(0, button::TAG));
    assert!(f.menu.controller.is_none());
    f.tick(&key(Key::Start));
    f.tick(&pads(0, 1));
    assert_eq!(f.players[1].action, Action::Attack(2));
    f.phase = Phase::Result(145);
    f.tick(&Input::default());
    assert_eq!(f.round, 2);
    assert_eq!(f.controls.map(|c| c.pad(1)), [1, 2]);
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
    // Tap twice, then hold: one walk around the opponent, without a jump.
    for dir in [UP, DOWN] {
        let mut f = close(Mode::Versus);
        for (pad, ticks) in [(dir, 3), (0, 4), (dir, 4), (0, 2), (dir, 30)] {
            for _ in 0..ticks {
                f.tick(&pads(pad, 0));
                assert!(!matches!(f.players[0].action, Action::Jump(_)) || f.players[0].frame < 4);
            }
        }
        assert_eq!(f.players[0].action, Action::SideWalk(dir == UP));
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
        let hit = &mut Arc::get_mut(&mut f.data).unwrap().fighters[0].strikes.get_mut(&1).unwrap().hit;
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
    let b = &mut Arc::get_mut(&mut f.data).unwrap().fighters[0];
    b.commands.push(Command {
        name: "Step".into(),
        notation: String::new(),
        prerequisites: vec![],
        drill: 2,
        recordings: vec![
            Recording { setup: 0, start: 0, timing: 0, distance: 1600, pads: vec![(0, 10)], cues: vec![0] },
            Recording {
                setup: 0,
                start: 0,
                timing: 0,
                distance: 1600,
                pads: vec![(RIGHT, 4), (0, 6)],
                cues: vec![1, 0],
            },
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
    for _ in 0..9 {
        f.tick(&pads(1, button::LEFT));
    }
    assert!(matches!(f.players[1].action, Action::Stun(..)));
    for _ in 0..12 {
        f.tick(&Input::default());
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
fn timeout_starts_only_the_winners_clip_after_follow_through() {
    for side in 0..2 {
        let mut f = close(Mode::Versus);
        f.players[1 - side].hp -= 1;
        f.goal = 1;
        f.time = 1;
        f.poses[side].victory = Some(arcade::Clip { slot: 343, frames: 200, ..Default::default() });
        assert_eq!(f.tick(&Input::default()), Event::Finish(side));
        for _ in 0..36 {
            f.tick(&Input::default());
            assert!(f.scene_cue().is_none());
        }
        for n in 0..200 {
            f.tick(&Input::default());
            let (actor, clip, frame) = f.scene_cue().unwrap();
            assert_eq!((actor, clip.slot, frame), (side, 343, n));
            assert_ne!(f.players[1 - side].action, Action::Win);
        }
    }
}

#[test]
fn long_knockout_recoil_finishes_before_victory() {
    let mut f = close(Mode::Versus);
    let r = &mut Arc::get_mut(&mut f.data).unwrap().fighters[0].strikes.get_mut(&1).unwrap().hit;
    r.knockdown = true;
    r.frames = 50;
    r.slide = (48, 25);
    f.players[1].hp = 1;
    for _ in 0..9 {
        f.tick(&pads(1, button::LEFT));
    }
    let start = f.players[1].pos.x;
    for _ in 0..60 {
        f.tick(&Input::default());
    }
    assert!((f.players[1].pos.x - start - 1.2).abs() < 0.001);
    assert_eq!(f.wins, [1, 0]);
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
        let b = &mut Arc::get_mut(&mut f.data).unwrap().fighters[0];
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
    let r = &mut Arc::get_mut(&mut f.data).unwrap().fighters[0].strikes.get_mut(&1).unwrap().hit;
    r.knockdown = true;
    r.frames = 12;
    r.slide = (10, 70);
    let mut actions = vec![];
    for frame in 0..84 {
        f.tick(&pads(if frame == 0 { 1 } else { 0 }, 0));
        actions.push(f.players[1].action);
    }
    assert_eq!(actions.iter().filter(|a| matches!(a, Action::Ground(_))).count(), 21);
    assert_eq!(actions.iter().filter(|&&a| a == Action::Rise).count(), 30);
    assert_eq!(f.players[1].action, Action::Idle);
    assert!((f.players[1].pos.x - 1.22).abs() < 0.001);
}
#[test]
fn crouch_guard_counter_and_normal_hit_use_their_own_reactions() {
    for (dummy, pad, counter, expected) in [
        (0, 4, false, Action::Stun(0x8292, 12, false)),
        (2, 4, false, Action::Stun(0x82bb, 13, false)),
        (2, 4, true, Action::Stun(0x82ac, 14, false)),
        (3, button::DOWN | 4, false, Action::Guard(0x8269, 15, true)),
    ] {
        let mut f = close(Mode::Practice);
        let book = &mut Arc::get_mut(&mut f.data).unwrap().fighters[0];
        let reaction = |motion, frames| crate::book::Reaction { motion, frames, ..Default::default() };
        let mid = book.strikes.get_mut(&3).unwrap();
        mid.hit = reaction(0x8292, 12);
        mid.crouch_hit = reaction(0x82bb, 13);
        mid.crouch_counter = reaction(0x82ac, 14);
        book.strikes.get_mut(&4).unwrap().crouch_guard = reaction(0x8269, 15);
        f.training.dummy = dummy;
        f.training.counter = counter;
        for _ in 0..9 {
            f.tick(&pads(pad, 0));
        }
        assert_eq!(f.players[1].action, expected);
        f.tick(&Input::default());
        assert_eq!(f.players[1].frame, 1);
    }
}

#[test]
fn grounded_hits_keep_the_landing_side_and_full_impulse() {
    for prone in [false, true] {
        let mut f = close(Mode::Practice);
        let b = &mut Arc::get_mut(&mut f.data).unwrap().fighters[0];
        let jab = b.strikes.get_mut(&1).unwrap();
        jab.hit = crate::book::Reaction { motion: 0x8049, frames: 16, knockdown: true, prone, ..Default::default() };
        let low = b.strikes.get_mut(&4).unwrap();
        let slot = if prone { 0x81c6 } else { 0x81c4 };
        let r = &mut low.grounded[usize::from(prone)];
        *r = crate::book::Reaction { motion: slot, frames: 30, knockdown: true, prone, ..Default::default() };
        r.push[18] = 120;
        for tick in 0..26 {
            f.tick(&pads(u16::from(tick == 0), 0));
        }
        assert!(matches!(f.players[1].action, Action::Ground(_)));
        for _ in 0..9 {
            f.tick(&pads(button::DOWN | 4, 0));
        }
        assert_eq!(f.players[1].action, Action::Stun(slot, 30, true));
        assert_eq!(f.players[0].damage_percent, 70);
        let start = f.players[1].pos;
        for _ in 0..18 {
            f.tick(&Input::default());
        }
        assert_eq!(f.players[1].pos, start);
        f.tick(&Input::default());
        assert!((f.players[1].pos.x - start.x - 0.12).abs() < 0.001);
        for _ in 0..if prone { 32 } else { 33 } {
            f.tick(&Input::default());
        }
        assert_eq!(f.players[1].action, if prone { Action::ProneRise } else { Action::Rise });
    }
}

#[test]
fn air_followup_selects_the_attacks_tumble() {
    let mut f = close(Mode::Practice);
    let b = &mut Arc::get_mut(&mut f.data).unwrap().fighters[0];
    let m = b.strikes.get_mut(&1).unwrap();
    m.airborne = Some(crate::book::Reaction { motion: 0x8007, frames: 44, knockdown: true, ..Default::default() });
    f.players[1].action = Action::Jump(0);
    for _ in 0..9 {
        f.tick(&pads(1, 0));
    }
    assert_eq!(f.players[1].action, Action::Stun(0x8007, 44, true));
    assert_eq!(f.players[0].damage_percent, 70);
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
    Arc::get_mut(&mut f.data).unwrap().arenas[0].push(Wall { a: [2., -4.], b: [2., 4.], normal: [-1., 0.] });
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
fn neutral_recovery_finishes_the_clip_but_accepts_a_new_command() {
    for interrupt in [false, true] {
        let mut f = close(Mode::Practice);
        let m = Arc::get_mut(&mut f.data).unwrap().fighters[0].strikes.get_mut(&1).unwrap();
        m.motion = 55;
        m.travel = vec![[0, 0]; 31];
        m.travel[26] = [0, 30];
        for tick in 0..=25 {
            f.tick(&pads(u16::from(tick == 0), 0));
        }
        let p = f.players[0];
        assert_eq!(p.action, Action::Idle);
        assert_eq!(p.motion(f.book(0)), (55, 24, false));
        f.tick(&pads(if interrupt { 4 } else { 0 }, 0));
        if interrupt {
            assert_eq!(f.players[0].action, Action::Attack(3));
            assert_eq!(f.players[0].pos, p.pos);
        } else {
            assert!((p.pos.x - f.players[0].pos.x - 0.03).abs() < 0.001);
            for _ in 0..5 {
                f.tick(&Input::default());
            }
            assert!(!f.players[0].recovering());
            assert_eq!(f.totals[1], 8);
        }
    }
}

#[test]
fn deflected_hits_move_the_receiver_after_contact_on_either_side() {
    for side in 0..2 {
        let mut f = close(Mode::Versus);
        let r = &mut Arc::get_mut(&mut f.data).unwrap().fighters[0].strikes.get_mut(&4).unwrap().hit;
        r.motion = 0x8292;
        r.frames = 10;
        r.push[0] = 200;
        r.angle = -8192;
        for tick in 0..=8 {
            let mut input = [0, 0];
            if tick == 0 {
                input[side] = button::DOWN | 4;
            }
            f.tick(&pads(input[0], input[1]));
        }
        let b = f.players[1 - side];
        assert_eq!(b.frame, 0);
        assert_eq!(b.motion(f.book(1 - side)).0, f.book(1 - side).stand);
        f.tick(&Input::default());
        let p = f.players[1 - side];
        assert_eq!(p.motion(f.book(1 - side)), (0x8292, 0, true));
        let travel = (p.pos - b.pos) * if side == 0 { 1. } else { -1. };
        assert!(travel.distance(glam::Vec2::new(0.14142, -0.14142)) < 0.001);
    }
}

#[test]
fn disc_impact_clocks_spacing_and_face_up_recovery() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let jin = &data.fighters[10];
    let hook = &jin.strikes[&369];
    assert!(jin.strikes[&368].links.iter().any(|l| l.to == 369 && l.switch == 13));
    assert_eq!((hook.first, hook.poses[6], hook.poses[17], hook.poses[18]), (18, 6, 19, 20));
    assert_eq!(hook.poses.len(), hook.travel.len());
    assert!(hook.poses.is_sorted());
    assert_eq!(jin.strikes[&531].disabled, 0xa0);
    assert_eq!(jin.strikes[&531].hit.angle, -8191);
    assert_eq!(jin.strikes[&527].hit.angle, 8191);
    // SLUS-21059, Moonlit Wilderness. Compare hip spacing in millimetres,
    // independent of camera easing and Practice damage text.
    let launcher = button::UP | button::RIGHT | 4;
    let savage = button::DOWN | button::LEFT | 2;
    for (pad, contact, mm) in [
        (1, 10, 1016),
        (4, 14, 1105),
        (button::DOWN | 4, 15, 891),
        (button::DOWN | button::RIGHT | 2, 15, 853),
        (launcher, 21, 741),
        (savage, 16, 791),
    ] {
        let mut f = Fight::new(Mode::Practice, [10, 16], data.clone(), 5);
        f.players[0].pos = glam::Vec2::new(0., -0.091);
        f.players[1].pos = glam::Vec2::new(0., 1.009);
        let mut hits = vec![];
        for t in 0..=124 {
            let input = match t {
                0 => pad,
                7 if pad == savage => 2,
                24 if pad == savage => 4,
                _ => 0,
            };
            if f.tick(&pads(input, 0)) == Event::Hit {
                hits.push((t, f.players[0].last_damage));
            }
            let [a, b] = f.players;
            let gap = (a.pos.distance(b.pos) * 1000.).round() as i32;
            if t == contact {
                assert_eq!(hits[0].0, contact);
                assert!((gap - mm).abs() < 60, "input {pad} at {t}: {gap} mm");
                assert_eq!(b.motion(f.book(1)).0, f.book(1).stand);
            }
            if pad == 1 {
                if t == 10 {
                    assert_eq!(a.motion(jin).1, 9);
                }
                if t == 26 || t == 39 {
                    assert_eq!(a.action, Action::Idle);
                    assert_eq!(a.motion(jin).1, t - 1);
                }
                if t == 40 {
                    assert!(!a.recovering());
                }
                if t == 35 {
                    assert!((gap - 1773).abs() < 50);
                }
            }
            if pad == launcher {
                let pose = b.motion(f.book(1));
                match t {
                    21 => assert!((f.camera().0 - 4.2).abs() < 0.02),
                    49 => assert!(f.camera().1 > 1.30),
                    66 => assert!((gap - 2737).abs() < 60),
                    72 => assert_eq!(pose, (0x8162, 0, true)),
                    92 => assert_eq!(pose, (0x8161, 0, true)),
                    93 => assert_eq!(pose, (0x8173, 0, true)),
                    103 => assert_eq!(pose.0, 0x8174),
                    122 => {
                        assert_eq!(pose.1, 29);
                        assert!((gap - 2634).abs() < 60);
                    }
                    123 => assert_eq!(b.action, Action::Idle),
                    _ => {}
                }
            }
        }
        if pad == savage {
            assert_eq!(hits, [(16, 12), (24, 15), (59, 21)]);
        }
    }
    Ok(())
}

#[test]
fn disc_roster_and_commands() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let bank = ok_tekken5_converter::motion::Bank::parse(&data.common)?;
    // Every wall supporting the ring has the entire rest of the ring on
    // its inner side. One pair of end points has a 4mm seam on the disc.
    for (arena, walls) in data.arenas.iter().enumerate().filter(|(_, w)| !w.is_empty()) {
        use glam::Vec2;
        let mut f = Fight::new(Mode::Versus, [0, 1], data.clone(), arena);
        for w in walls {
            let normal = Vec2::from(w.normal);
            assert!((normal.length() - 1.).abs() < 0.0001);
            for vertex in walls.iter().flat_map(|edge| [edge.a, edge.b]) {
                assert!((Vec2::from(vertex) - Vec2::from(w.a)).dot(normal) >= -0.006, "nonconvex stage {arena}");
            }
            let outside = (Vec2::from(w.a) + Vec2::from(w.b)) * 0.5 - normal * 4.;
            f.players[0].pos = outside - 0.25 * normal.perp();
            f.players[1].pos = outside + 0.25 * normal.perp();
            f.space();
            for player in &f.players {
                for edge in walls {
                    let distance = (player.pos - Vec2::from(edge.a)).dot(Vec2::from(edge.normal));
                    assert!(distance >= 0.2799, "stage {arena} escaped by {}", 0.28 - distance);
                }
            }
            assert!(f.players[0].pos.distance(f.players[1].pos) > 0.769);
        }
    }
    let (own, borrowed) = data.arenas.split_at(crate::ARENAS);
    assert_eq!(own.iter().filter(|a| !a.is_empty()).count(), 12);
    // The optional second disc adds only arenas with a ring.
    assert!(borrowed.iter().all(|a| !a.is_empty()));
    let mut runs = 0;
    let mut setups = 0;
    let mut drills = 0;
    let (mut mapped, mut partial) = (0, 0);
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
            let Some(t) = moves::Footwork::default().grab(b, buttons, 32).map(|t| &b.throws[t]) else {
                // Dr. Bosconovitch has none on his disc.
                assert!(i >= FIGHTERS && b.alternate.as_ref().is_some_and(|s| s.lies), "no throw {hand} for {i}");
                continue;
            };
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
            assert!(!t.path.is_empty() && !t.victim.is_empty());
            assert!(t.hits.iter().all(|&(tick, damage)| usize::from(tick) < t.path.len() && damage > 0));
            let routes = t.next.iter().chain(&t.escapes).map(|c| c.to).chain(t.then.iter().map(|n| n.to));
            assert!(routes.chain(t.around.into_iter().flatten()).all(|to| usize::from(to) < b.throws.len()));
            // The others need an opponent who crouches or lies, or follow another throw.
            if t.target != crate::book::STANDING || t.range == 0 {
                continue;
            }
            let mut f = Fight::new(Mode::Practice, [i, (i + 1) % 33], data.clone(), 0);
            f.players[0].pos.x = -0.51;
            f.players[1].pos.x = 0.51;
            f.players[0].action = Action::Grab(id);
            let mut caught = false;
            let mut hit = false;
            for _ in 0..1200 {
                if f.tick(&Input::default()) == Event::Hit {
                    hit = true;
                }
                caught |= f.pair.is_some();
                if caught && f.pair.is_none() {
                    break;
                }
            }
            // Some holds deal no damage and only lead to other throws.
            let hold = t.hits.is_empty() && !t.next.is_empty();
            assert!(caught && (hit || hold) && f.pair.is_none(), "throw {id} for {i} did not complete");
        }
        if let Some(s) = &b.alternate {
            assert!(b.states.contains_key(&s.state) && !s.body.is_empty());
            assert!(s.after.windows(2).all(|pair| pair[0] < pair[1]));
            assert!(s.after.iter().all(|id| b.strikes.contains_key(id)));
        }
        for (&id, m) in &b.strikes {
            for step in &m.steps {
                let next = &b.strikes[&step.input.to];
                assert!(step.input.first <= step.input.last && step.input.switch <= step.input.last);
                assert!(!step.carry || m.motion == next.motion);
            }
            // Left alone, every move comes to its end.
            let (mut now, mut frame) = (id, 1);
            let ends = (0..2000).any(|_| {
                match moves::transition(b, now, frame, None, 0, 2.) {
                    Some((to, t)) => (now, frame) = (to, t),
                    None if frame >= b.strikes[&now].end => return true,
                    None => {}
                }
                frame += 1;
                false
            });
            assert!(ends, "move {id} of {i} never ends");
            for r in [m.hit, m.guard, m.counter, m.crouch_hit, m.crouch_guard, m.crouch_counter]
                .into_iter()
                .chain(m.grounded)
                .chain(m.airborne)
                .chain(m.clean.map(|c| c.hit))
            {
                if r.motion & 0xc000 != 0 {
                    let clip = &b.reactions[&r.motion];
                    assert!(!clip.travel.is_empty());
                    assert_eq!(clip.frames.is_empty(), r.motion & 0x8000 != 0);
                    assert!(clip.lift.is_none_or(|t| usize::from(t) < clip.travel.len()));
                    if r.knockdown {
                        // Check each unambiguous landing against the final
                        // orientation of the pelvis in the original motion.
                        let last = if r.motion & 0x8000 != 0 {
                            *bank.decode(bank.offsets[usize::from(r.motion & 0x7fff)])?.last().unwrap()
                        } else {
                            *clip.frames.last().unwrap()
                        };
                        let (_, turns) = ok_tekken5_converter::motion::pose(&last, 1.);
                        let up = turns[0].1[1][2];
                        if up.abs() > 0.7 {
                            assert_eq!(r.prone, up < 0., "fighter {i}, landing {:x}", r.motion);
                        }
                    }
                }
            }
            assert!(m.first <= m.last && m.last < m.end);
            // Only the end of a kick from the floor is a shared clip.
            if m.first == 0 && m.automatic.is_none() && m.motion & 0x8000 != 0 {
                let ends = |k: &crate::book::Strike| {
                    let mut ways = k.automatic.into_iter().chain(k.landings.iter().map(|l| l.input));
                    ways.any(|l| std::ptr::eq(&b.strikes[&l.to], m))
                };
                assert!(b.strikes.values().any(ends), "fighter {i} has a strike without a hit");
            }
            for p in &m.parries {
                assert!(p.first <= p.last && b.strikes.contains_key(&p.to));
            }
            for l in m.links.iter().chain(m.landings.iter().map(|l| &l.input)) {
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
            setups += usize::from(i < FIGHTERS && !c.prerequisites.is_empty());
            drills += usize::from(i < FIGHTERS && c.defensive().is_some());
            for run in &c.recordings {
                assert_eq!(run.cues.len(), run.pads.len());
                assert!(!run.pads.is_empty());
                runs += usize::from(i < FIGHTERS);
            }
            let guess = moves::status(b, c);
            throw_inputs += usize::from(guess == "Throw input");
            directional += usize::from(guess == "Directional inputs only");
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
            // Throws have presses of their own while two bodies are paired.
            let pressed = !matches!(guess, "Throw input" | "Directional inputs only");
            mapped += usize::from(pressed && demo.players[0].missed == 0);
            partial += usize::from(pressed && demo.players[0].missed != 0);
        }
    }
    eprintln!(
        "{strikes} strikes, {intros} intros, {total} commands, {mapped} mapped, {partial} partial, {throw_inputs} throw inputs, {directional} directional, {connected} with contact"
    );
    let own: usize = data.fighters.iter().take(FIGHTERS).map(|b| b.commands.len()).sum();
    assert_eq!(own, 2971);
    assert_eq!(total, data.fighters.iter().map(|b| b.commands.len()).sum::<usize>());
    assert_eq!((setups, drills, runs), (469, 2687, 3252));
    // At a 990 mm gap the second punch lands 10 ticks after the jab.
    // The PCSX2 axe and hook kick recordings then take 28 and 21 ticks.
    for (finish, expected) in [(4, [(10, 7), (20, 11), (48, 25)]), (8, [(10, 7), (20, 12), (41, 22)])] {
        let mut live = Fight::new(Mode::Practice, [10, 16], data.clone(), 5);
        live.players[0].pos = glam::Vec2::new(-0.495, 0.);
        live.players[1].pos = glam::Vec2::new(0.495, 0.);
        let mut impacts = Vec::new();
        for tick in 0..60 {
            let pad = match tick {
                0 => 1,
                7 => 2,
                14 => finish,
                _ => 0,
            };
            if live.tick(&pads(pad, 0)) == Event::Hit {
                impacts.push((tick, live.players[0].last_damage));
            }
            if tick == 11 {
                assert_eq!(live.players[1].frame, 1);
            }
        }
        assert_eq!(impacts, expected);
    }
    let jin = &data.fighters[10];
    for command in &jin.commands[30..=33] {
        assert_eq!(command.prerequisites, [29]);
        assert!(command.notation.starts_with("During Mental Alertness (2)"));
    }
    assert_eq!(moves::status(jin, &jin.commands[55]), "Button sequence mapped");
    assert!(mapped >= 2480);
    assert!(throw_inputs >= 303);
    assert!(connected >= 2680);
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
        assert_eq!(moves::transition(b, 437, 31, pending, 16, 2.), (release == 31).then_some((438, 31)));
    }
    // Backdash + right punch has a special command inside 1.8 metres.
    for (gap, expected) in [(1.79, 526), (1.81, 465)] {
        let mut steps = moves::Footwork::default();
        for d in [16, 32, 16] {
            steps.step(b, d, d == 16, gap, 0);
        }
        assert_eq!(steps.button(b, 2, 16).unwrap().to, expected);
    }
    // The spinning kick changes clips partway through the jump.
    // Its next active frame continues from the shared takeoff.
    assert_eq!(moves::status(b, &b.commands[29]), "Button sequence mapped");
    assert_eq!(
        moves::transition(b, 320, 26, b.strikes[&320].links.iter().copied().find(|l| l.to == 430), 32, 2.),
        Some((430, 26))
    );
    // A brief neutral release appears during Gates of Hell on the disc.
    // A prolonged pause must still break the directional sequence.
    for gap in [0, 1, 9] {
        let mut seq = moves::Footwork::default();
        for (d, n) in [(4, 27), (8, 5), (4, 3), (32, gap), (4, 2), (8, 8)] {
            for _ in 0..n {
                seq.step(b, d, false, 2., 0);
            }
        }
        // After the pause the same buttons are a tackle from the crouch.
        let to = seq.grab(b, 3, 8).map(|hand| b.throws[hand].command.input.to);
        assert_eq!(to, Some(if gap <= 1 { 540 } else { 359 }));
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
        steps.step(b, dir, dir == 64, 2., 0);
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
            rising |= b.action == if row == 33 { Action::ProneRise } else { Action::Rise };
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
    // Let a player-controlled receiver finish the extra ten frames
    // of the kick landing. Ranked neutral holds the pose until wake-up.
    let mut down = Fight::new(Mode::Versus, [10, 16], data.clone(), 5);
    down.enable_arcade(fight::ranked::Settings::new(1));
    down.phase = Phase::Play;
    down.players[0].pos.y = -0.54;
    down.players[1].pos.y = 0.54;
    down.tick(&pads(5, 0));
    let kick = moves::Footwork::default().grab(jin, 5, 32).unwrap();
    let track = &jin.throws[kick];
    assert_eq!(track.camera, Some(207));
    assert_eq!(track.victim.len(), track.path.len() + 10);
    for _ in 0..usize::from(track.first) + track.path.len() {
        down.tick(&Input::default());
    }
    assert!(down.pair.is_none());
    assert_eq!(down.players[1].action, Action::Ground(fight::Landing::Throw(kick)));
    assert_eq!(usize::from(down.players[1].frame), track.path.len());
    for _ in 0..40 {
        down.tick(&Input::default());
    }
    assert_eq!(usize::from(down.players[1].frame), track.victim.len() - 1);
    down.tick(&pads(0, button::UP));
    assert_eq!(down.players[1].action, Action::Rise);

    let mut practice = Fight::new(Mode::Practice, [10, 16], data.clone(), 5);
    practice.players[0].pos.y = -0.54;
    practice.players[1].pos.y = 0.54;
    let lift = moves::Footwork::default().grab(jin, 10, 32).unwrap();
    let track = &jin.throws[lift];
    assert_eq!(track.camera, Some(204));
    practice.tick(&pads(10, 0));
    for _ in 0..usize::from(track.first) + track.victim.len() + 22 {
        practice.tick(&Input::default());
    }
    assert_eq!(practice.players[1].action, Action::Ground(fight::Landing::Throw(lift)));
    for frame in 0..30 {
        practice.tick(&Input::default());
        assert_eq!(practice.players[1].action, Action::ProneRise);
        assert_eq!(practice.players[1].slot(practice.book(1)), if frame < 5 { 0x81b4 } else { 0x81b7 });
    }
    practice.tick(&Input::default());
    assert_eq!(practice.players[1].action, Action::Idle);

    // Live Double Face Kick, side and rear throws exchange screen positions.
    // Play the same pads in a live match with each controller in turn.
    for row in [56, 57, 58, 59, 60] {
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
            let switched = row != 57;
            assert_eq!(camera.dot(f.axis()) < 0., switched, "row {row}, attacker {attacker}");
            if row == 57 {
                // 2+4 holds the side view through the lift, then keeps
                // turning for the first half second after release.
                assert!(camera.dot(f.axis()) < 0.85);
                for _ in 0..30 {
                    f.tick(&Input::default());
                    assert!(camera.dot(f.screen_axis()) > 0.96);
                    camera = f.screen_axis();
                }
                assert!(camera.dot(f.axis()) > 0.999);
            }
            if let Action::Ground(fight::Landing::Throw(hand)) = f.players[1 - attacker].action {
                let track = &jin.throws[hand].victim;
                let remaining = track.len() - 1 - usize::from(f.players[1 - attacker].frame);
                for _ in 0..remaining {
                    f.tick(&Input::default());
                }
                assert_eq!(usize::from(f.players[1 - attacker].frame) + 1, track.len());
                f.tick(&Input::default());
                let rise = f.players[1 - attacker].action;
                assert!(matches!(rise, Action::Rise | Action::ProneRise));
                for _ in 0..if rise == Action::ProneRise { 30 } else { 24 } {
                    f.tick(&Input::default());
                }
            }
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
        evil.step(jin, dir, dir != 32, 2., 0);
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
        evil.step(jin, 64, false, 2., 0);
    }
    assert_ne!(evil.button(jin, 2, 64).map(|l| l.to), Some(534));
    eprintln!(
        "{} paired throws, {} timed attacks",
        data.fighters.iter().map(|b| b.throws.len()).sum::<usize>(),
        data.fighters.iter().map(|b| b.techniques.len()).sum::<usize>()
    );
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
    let mut vs =
        Session { cursor: 3, picks: [Pick { id: 16, costume: 1 }, Pick { id: 8, costume: 1 }], ..Default::default() };
    vs.begin(data, Mode::Versus, false);
    for k in [Key::Start, Key::Down, Key::Button(2)] {
        vs.tick(data, &key(k));
    }
    vs.tick(data, &Input { keys: vec![(0, Key::Down), (1, Key::Right)], ..Default::default() });
    let f = vs.game.as_ref().unwrap();
    assert_eq!(f.selected, [1, 3]);
    assert!(f.paused && f.list == Some(1));
    let draw = ui::draw(data, &vs, [640., 480.]);
    for id in [ui::STRIP + 4, ui::STRIP + 5, ui::STRIP + 7, ui::STRIP + 8] {
        assert!(draw.iter().any(|d| matches!(d, sdk::Draw::Image { texture, .. } if *texture == id)));
    }
    vs.tick(data, &key(Key::Back));
    vs.tick(data, &key(Key::Start));
    for (side, wins) in [(0, 1), (0, 2), (1, 1)] {
        let f = vs.game.as_mut().unwrap();
        f.phase = Phase::Play;
        f.wins[side] = f.goal - 1;
        f.time = 1;
        f.players[1 - side].hp -= 1;
        for _ in 0..75 {
            vs.tick(data, &Input::default());
        }
        let draw = ui::draw(data, &vs, [640., 480.]);
        let plate = |id| draw.iter().any(|d| matches!(d, sdk::Draw::Image { texture, .. } if *texture == id));
        assert!(plate(ui::ROUND + if side == 0 { 34 } else { 32 }));
        assert!(plate(ui::HUD + if wins == 1 { 61 } else { 62 }));
        assert!(plate(ui::HUD + 63 + u32::from(wins)));
        vs.tick(data, &key(Key::Start));
        assert_eq!(vs.vs_streak, Some((side, wins)));
    }
    vs.go(Page::Menu);
    assert_eq!(vs.vs_streak, None);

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
    check_story(&app.data);
    render_story(&app.data)?;
    let size = [1280., 720.];
    app.draw(size)?;
    for k in [Key::Up, Key::Up, Key::Up, Key::Start, Key::Start] {
        app.session.tick(&app.data, &key(k));
    }
    assert_eq!(app.session.page, Page::Gallery);
    app.draw(size)?;
    app.session.go(Page::Stage);
    app.draw(size)?;
    app.session.go(Page::Gallery);
    for i in 0..app.data.stages.len() {
        eprintln!("Stage {i}");
        app.session.arena = i;
        app.session.time = 37;
        app.draw(size)?;
    }
    app.session.arena = 17;
    let mut palettes = 0;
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
            // Draw each recorded opening and victory with every real
            // costume. The same COM slots can be aliases in the GLBs.
            let cursor = g.cursor;
            g.cursor = 1;
            g.begin(data, Mode::Arcade, true);
            if let Some(s) = data.arcade.scenes.get(id) {
                for clip in &s.intro {
                    let f = g.game.as_mut().unwrap();
                    f.poses[0].intro = Some(clip.clone());
                    f.phase = Phase::Intro(clip.frames / 2);
                    app.view.draw(data, g, 1.7)?;
                    for &(at, _) in &clip.voice {
                        let f = g.game.as_mut().unwrap();
                        f.phase = Phase::Intro(at);
                        audio::speech(data, f);
                    }
                }
                for clip in &s.victory {
                    let f = g.game.as_mut().unwrap();
                    f.wins = [2, 0];
                    f.players[1].hp = 0;
                    f.phase = Phase::Result(119);
                    let r = f.ranked.as_mut().unwrap();
                    f.poses[0].victory = Some(clip.clone());
                    r.cut = fight::ranked::Cut::Victory(clip.frames / 2);
                    let scene = app.view.draw(data, g, 1.7)?;
                    let has_opponent = scene.meshes.iter().any(|&mesh| mesh / 4096 == 2);
                    assert_eq!(has_opponent, clip.partner.is_some(), "fighter {id}, slot {}", clip.slot);
                    for &(at, _) in &clip.voice {
                        let f = g.game.as_mut().unwrap();
                        f.ranked.as_mut().unwrap().cut = fight::ranked::Cut::Victory(at);
                        audio::speech(data, f);
                    }
                }
                g.go(Page::Continue);
                for t in [16, 400] {
                    g.time = t;
                    app.view.draw(data, g, 1.7)?;
                }
            }
            // Load both standard outfits in the CPU slot too. Only the
            // ranked opponent uses the alternate palette material path.
            if data.arcade.outfit(g.picks[0], 4, c.costume).is_some() {
                palettes += 1;
                g.picks.swap(0, 1);
                g.arcade.rank = 4;
                g.begin(data, Mode::Arcade, false);
                app.view.draw(data, g, 1.7)?;
                g.picks.swap(0, 1);
            }
            g.cursor = cursor;
            g.start(data, Mode::Versus);
            let fight = g.game.as_mut().unwrap();
            fight.phase = Phase::Intro(62);
            app.view.draw(data, g, 1.7)?;
            g.game.as_mut().unwrap().phase = Phase::Play;
            // Mokujin has the strikes of somebody else.
            let book = &data.combat.fighters[g.game.as_ref().unwrap().players[0].style];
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
            .chain(book.strikes.keys().copied().map(Action::Attack))
            {
                let p = &mut g.game.as_mut().unwrap().players[0];
                p.action = action;
                p.frame = if let Action::Attack(a) = action { book.strikes[&a].first } else { 15 };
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
    assert_eq!(palettes, 58);
    Ok(())
}

fn menu_catalog(locked: bool) -> Catalog {
    Catalog {
        within: None,
        force: None,
        land: None,
        arcade: Default::default(),
        pack: "t5".into(),
        format: 1,
        locked,
        fighters: vec![Costume {
            cloth: None,
            loose: None,
            costume: 0,
            name: String::new(),
            file: String::new(),
            portrait: None,
            stance: String::new(),
            clips: vec![(String::new(), 1)],
        }],
        stages: (0..18).map(|_| Stage::default()).collect(),
        items: vec![],
        music: vec![],
        combat_index: None,
        guests: None,
        roster: (0..33).map(|_| Person { name: String::new(), first: 0, count: 2 }).collect(),
        combat: example(),
    }
}

#[test]
fn pause_menus_keep_their_shape_on_wide_screens() {
    sdk::set_handler(|_| Some(vec![]));
    let data = menu_catalog(false);
    // The first row's picture in a menu, and the shade behind it.
    let draws = |mode, size| {
        let mut f = close(mode);
        f.paused = true;
        ui::draw(&data, &Session { page: Page::Battle, game: Some(f), ..Default::default() }, size)
    };
    let images = |list: &[sdk::Draw]| -> Vec<[f32; 4]> {
        list.iter().filter_map(|d| if let sdk::Draw::Image { at, .. } = d { Some(*at) } else { None }).collect()
    };
    for mode in [Mode::Practice, Mode::Versus] {
        let normal = images(&draws(mode, [1280., 960.]));
        let wide = draws(mode, [2400., 1080.]);
        let scaled = images(&wide);
        assert!(!normal.is_empty() && normal.len() == scaled.len());
        for (a, b) in normal.iter().zip(scaled) {
            let want = [480. + a[0] * 1.125, a[1] * 1.125, a[2] * 1.125, a[3] * 1.125];
            assert!(want.iter().zip(b).all(|(x, y)| (x - y).abs() < 0.01), "{want:?}, {b:?}");
        }
        // Nothing hides the fight beside the menu, and the bands reach the edges.
        for d in &wide {
            if let sdk::Draw::Rect { at, color, .. } = d {
                assert!(color[3] < 255 || at[2] < 480.);
                assert!(at[0] != 480. || at[2] < 1440., "{at:?}");
            }
        }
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
        Arc::get_mut(&mut f.data).unwrap().fighters[0].strikes.get_mut(&1).unwrap().damage = damage;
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
fn exit_game_wraps_after_options_and_asks_the_host_to_close_only_on_confirm() {
    let exits = Rc::new(std::cell::Cell::new(0));
    let calls = exits.clone();
    sdk::set_handler(move |call| {
        if let Call::Exit(message) = call {
            assert!(message.is_empty());
            calls.set(calls.get() + 1);
        }
        Some(vec![])
    });
    let data = menu_catalog(false);
    let mut g = Session::default();
    for k in [Key::Up, Key::Down, Key::Up, Key::Up] {
        g.tick(&data, &key(k));
    }
    assert_eq!(MENU[g.cursor], "OPTIONS");
    g.tick(&data, &key(Key::Down));
    assert_eq!(MENU[g.cursor], "EXIT GAME");
    for k in [Key::Button(0), Key::Button(1), Key::Back] {
        g.tick(&data, &key(k));
    }
    assert_eq!(g.page, Page::Title);
    g.tick(&data, &key(Key::Start));
    assert_eq!(exits.get(), 0);
    for (i, k) in [Key::Start, Key::Button(2), Key::Button(3)].into_iter().enumerate() {
        g.tick(&data, &key(k));
        assert_eq!(exits.get(), i + 1);
        assert_eq!(g.page, Page::Menu);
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
    let mut g = Session { cursor: NETWORK, ..Default::default() };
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
fn versus_uses_both_disc_entrances_and_stops_skipped_dialogue() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let calls = Rc::new(std::cell::RefCell::new(Vec::new()));
    let sounds = calls.clone();
    sdk::set_handler(move |call| match call {
        Call::FileSize(path) => postcard::to_allocvec(&pak.size(path)?).ok(),
        Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
        Call::SoundFile(sound) => {
            assert!(pak.size(sound.path).is_some(), "{}", sound.path);
            sounds.borrow_mut().push((sound.path.to_owned(), sound.voice));
            Some(vec![])
        }
        Call::Voice { voice, samples: [] } => {
            sounds.borrow_mut().push((String::new(), Some(voice)));
            Some(vec![])
        }
        _ => Some(vec![]),
    });
    let data = Catalog::load()?;
    let mut g = Session {
        page: Page::Versus(Mode::Versus),
        cursor: 3,
        picks: [Pick { id: 29, costume: 0 }, Pick { id: 8, costume: 1 }],
        ..Default::default()
    };
    g.tick(&data, &key(Key::Start));
    calls.borrow_mut().clear();
    for n in 0..326 {
        let f = g.game.as_ref().unwrap();
        let (side, clip, t) = f.scene_cue().unwrap();
        let expected = if n < 176 { (0, 465, n) } else { (1, 483, n - 176) };
        assert_eq!((side, clip.slot, t), expected);
        assert!(clip.tracks.iter().all(Option::is_some));
        if n == 55 || n == 235 {
            let id = if side == 0 { 177 } else { 56 };
            assert!(clip.text.iter().any(|&(from, to, key)| key == id && (from..to).contains(&t)));
            assert!(data.arcade.subtitles.contains_key(&id));
        }
        let expected = match n {
            26 => vec![("assets/t5/lines/29_00.flac".into(), Some(1))],
            176 => vec![(String::new(), Some(1))],
            186 | 206 | 314 => vec![("assets/t5/effects/35_24.flac".into(), None)],
            192 => vec![("assets/t5/lines/08_00.flac".into(), Some(2))],
            _ => vec![],
        };
        assert_eq!(calls.take(), expected, "entrance tick {n}");
        g.tick(&data, &Input::default());
    }
    assert!(matches!(g.game.as_ref().unwrap().phase, Phase::Ready(_)));
    assert_eq!(calls.take(), vec![(String::new(), Some(2))]);
    g.begin(&data, Mode::Versus, true);
    for side in 0..2 {
        for _ in 0..34 {
            g.tick(&data, &Input::default());
        }
        assert_eq!(g.game.as_ref().unwrap().entrance(), Some((side, 34)));
        calls.borrow_mut().clear();
        g.tick(&data, &key(Key::Start));
        assert_eq!(calls.take(), vec![(String::new(), Some(side as u8 + 1))]);
    }
    assert!(matches!(g.game.as_ref().unwrap().phase, Phase::Ready(_)));
    g.game = None;
    g.page = Page::Versus(Mode::Solo);
    g.tick(&data, &key(Key::Start));
    assert_eq!(g.game.as_ref().unwrap().entrance(), Some((0, 0)));
    Ok(())
}

#[test]
fn move_cues_are_present_and_whiffs_play_once_at_the_active_frame() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let manifest: Catalog = serde_json::from_slice(&pak.read("assets/manifest.json")?)?;
    for (id, book) in data.fighters.iter().enumerate() {
        // The fighters of the Tekken Tag disc have no scenes, and their voices
        // are behind those of the others.
        let scenes = manifest.arcade.scenes.get(id);
        assert!(scenes.is_some() || id >= FIGHTERS);
        let voices = if id < FIGHTERS { id } else { 60 + id - FIGHTERS };
        let clips = scenes.into_iter().flat_map(|s| s.intro.iter().chain(&s.victory));
        for &(_, cue) in book.strikes.values().flat_map(|m| &m.cues).chain(clips.flat_map(|clip| &clip.cues)) {
            let (bank, slot) = match cue {
                book::Cue::Voice(slot) => (voices, slot),
                book::Cue::Beam => (voices, book::BEAM),
                book::Cue::Effect(slot) => (35, slot),
            };
            let path = format!("assets/t5/effects/{bank:02}_{slot:02}.flac");
            assert!(pak.size(&path).is_some(), "{path}");
        }
        // Whatever flies like the laser sounds like it, and nothing else does.
        for m in book.strikes.values() {
            assert_eq!(m.cues.iter().any(|c| c.1 == book::Cue::Beam), m.flight == book::LASER, "{id}");
        }
    }
    let calls = Rc::new(std::cell::RefCell::new(Vec::new()));
    let sounds = calls.clone();
    sdk::set_handler(move |call| {
        if let Call::SoundFile(sound) = call {
            sounds.borrow_mut().push((sound.path.to_owned(), sound.voice));
        }
        Some(vec![])
    });
    // The same two kicks use voice 0 for Devil Jin and neither has
    // a startup shout for Christie. His right kick is not Jin's.
    for (side, pad, active) in [(0, 4, 14), (0, 8, 16), (1, 1, 10), (1, 2, 10), (1, 4, 18), (1, 8, 12)] {
        let mut f = Fight::new(Mode::Versus, [29, 8], data.clone(), 5);
        f.phase = Phase::Play;
        f.players[0].pos.y = -2.;
        f.players[1].pos.y = 2.;
        for tick in 0..=active + 4 {
            let mut held = [0; 2];
            if tick == 0 {
                held[side] = pad;
            }
            audio::tick(&mut f, &pads(held[0], held[1]));
            let expected = if side == 0 && tick == 0 {
                vec![("assets/t5/effects/29_00.flac".to_owned(), Some(1))]
            } else if tick == active {
                let slot = if pad < 4 { 30 } else { 31 };
                vec![(format!("assets/t5/effects/35_{slot}.flac"), None)]
            } else {
                vec![]
            };
            assert_eq!(calls.take(), expected, "side {side}, pad {pad}, tick {tick}");
        }
        assert_eq!(f.totals, [0, 0]);
    }
    Ok(())
}

#[test]
fn guard_retains_the_move_contact_sound_on_either_side() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let calls = Rc::new(std::cell::RefCell::new(Vec::new()));
    let sounds = calls.clone();
    sdk::set_handler(move |call| {
        if let Call::SoundFile(s) = call {
            sounds.borrow_mut().push(s.path.to_string());
        }
        Some(vec![])
    });
    // VS, Kazuya vs Christie. Restore the same position for each input.
    for side in 0..2 {
        for pad in [1, 2, 4, 8] {
            let mut f = Fight::new(Mode::Versus, [16, 8], data.clone(), 4);
            f.phase = Phase::Play;
            for player in &mut f.players {
                player.pos *= 0.55;
            }
            let mut held = [button::TARGET; 2];
            held[side] = pad;
            let mut blocked = 0;
            for _ in 0..30 {
                blocked += usize::from(audio::tick(&mut f, &pads(held[0], held[1])) == Event::Guard);
                held[side] = 0;
            }
            assert_eq!(blocked, 1, "side {side}, pad {pad}");
            assert_eq!(f.totals, [0, 0]);
            let mut expected = Vec::new();
            if side == 0 && pad >= 4 {
                expected.push("16_00");
            }
            expected.push(if pad < 4 { "35_30" } else { "35_31" });
            expected.push("35_18");
            expected.push(if side == 1 && pad == 4 { "35_31" } else { "35_30" });
            assert_eq!(
                calls.take(),
                expected.iter().map(|k| format!("assets/t5/effects/{k}.flac")).collect::<Vec<_>>(),
                "side {side}, pad {pad}"
            );
        }
    }
    Ok(())
}

#[test]
fn the_hurt_cry_with_a_voice_for_the_weight_of_the_blow() {
    let cries = [3, 2];
    assert_eq!([18, 19, 20, 25].map(|damage| audio::cry(Some(&cries), damage).0), [20, 21, 40, 41]);
    // Mokujin and the guests.
    assert_eq!([Some(&[0; 2]), None].map(|c| audio::cry(c, 30).0), [1, 1]);
}

#[test]
fn practice_strikes_use_disc_swing_and_contact_sounds() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let sounds = Rc::new(std::cell::RefCell::new(vec![]));
    let calls = sounds.clone();
    sdk::set_handler(move |call| {
        if let Call::SoundFile(sound) = call {
            assert!(pak.size(sound.path).is_some(), "{}", sound.path);
            calls.borrow_mut().push(sound.path.to_string());
        }
        Some(vec![])
    });
    // Restore the same position before each input, including hit stop.
    for (ids, pad, damage, clips) in [
        ([10, 16], 1, 7, &["35_30", "35_06", "35_30"][..]),
        ([10, 16], 2, 9, &["35_30", "35_07", "35_30"]),
        ([10, 16], 4, 19, &["10_00", "35_31", "35_16", "35_30", "16_21"]),
        ([10, 16], 8, 17, &["10_02", "35_31", "35_16", "35_30"]),
        ([16, 8], 4, 18, &["16_00", "35_31", "35_16", "35_30", "08_23"]),
        ([8, 16], 8, 16, &["35_31", "35_16", "35_30"]),
        ([29, 8], 8, 25, &["29_00", "35_31", "35_17", "35_30", "35_11", "08_41"]),
    ] {
        let mut f = Fight::new(Mode::Practice, ids, data.clone(), 5);
        f.players[0].pos.y = -0.635;
        f.players[1].pos.y = 0.635;
        sounds.borrow_mut().clear();
        for tick in 0..60 {
            audio::tick(&mut f, &pads(if tick == 0 { pad } else { 0 }, 0));
        }
        assert_eq!(f.totals, [0, damage], "{ids:?} input {pad}");
        assert_eq!(
            *sounds.borrow(),
            clips.iter().map(|slot| format!("assets/t5/effects/{slot}.flac")).collect::<Vec<_>>(),
            "{ids:?} input {pad}"
        );
    }
    Ok(())
}

fn arcade_catalog() -> Catalog {
    let mut data = menu_catalog(false);
    data.combat = Arc::new(Combat {
        flashes: Default::default(),
        cries: vec![],
        fighters: (0..33).map(|_| Arc::get_mut(&mut example()).unwrap().fighters.pop().unwrap()).collect(),
        arenas: vec![vec![]; 18],
        solid: vec![],
        props: vec![],
        common: vec![],
    });
    data
}

fn start_arcade(data: &Catalog) -> Session {
    let mut g = Session { cursor: 1, ..Default::default() };
    g.tick(data, &key(Key::Start));
    g.tick(data, &key(Key::Button(2)));
    assert_eq!(g.page, Page::Versus(Mode::Arcade));
    assert_eq!((g.picks.map(|p| p.id), g.arena, g.arcade.rank), ([30, 10], 0, 4));
    g.tick(data, &key(Key::Start));
    assert!(g.game.as_ref().unwrap().ranked.is_some());
    g
}

#[test]
fn arcade_pause_freezes_the_clock_and_changes_level_next_stage() {
    sdk::set_handler(|_| Some(vec![]));
    let data = arcade_catalog();
    let mut g = start_arcade(&data);
    let f = g.game.as_mut().unwrap();
    f.phase = Phase::Intro(0);
    f.tick(&key(Key::Start));
    assert_eq!(f.entrance(), Some((1, 0)));
    f.tick(&key(Key::Button(0)));
    assert_eq!(f.phase, Phase::Ready(fight::ranked::READY_TICKS));
    f.phase = Phase::Play;
    g.tick(&data, &Input::default());
    for k in [Key::Start, Key::Down, Key::Button(2)] {
        g.tick(&data, &key(k));
    }
    assert_eq!(g.game.as_ref().unwrap().list, Some(0));
    for k in [Key::Button(2), Key::Back, Key::Down, Key::Right, Key::Start] {
        g.tick(&data, &key(k));
    }
    assert_eq!(g.elapsed, 1);
    let f = g.game.as_mut().unwrap();
    assert!(!f.paused && f.list.is_none() && f.preview().is_none());
    assert_eq!(f.time, fight::CLOCK - 1);
    assert_eq!(f.difficulty, 1);
    assert_eq!(f.ranked.as_ref().unwrap().settings.level, 2);
    f.players[1].hp = 0;
    g.tick(&data, &Input::default());
    for _ in 0..750 {
        g.tick(&data, &Input::default());
    }
    let f = g.game.as_ref().unwrap();
    assert_eq!((f.round, f.wins, f.difficulty), (2, [1, 0], 1));
    assert_eq!(f.ranked.as_ref().unwrap().settings.level, 2);
}

#[test]
fn arcade_win_replays_once_and_chooses_the_next_opponent() {
    use fight::ranked::Cut;
    let data = arcade_catalog();
    for (choice, expected) in [(Key::Up, Some(12)), (Key::Right, Some(25)), (Key::Down, Some(1)), (Key::Left, None)] {
        let saves = Rc::new(std::cell::Cell::new(0));
        let writes = saves.clone();
        sdk::set_handler(move |call| {
            if let Call::SaveWrite { name: "arcade", .. } = call {
                writes.set(writes.get() + 1);
            }
            Some(vec![])
        });
        let mut g = start_arcade(&data);
        let f = g.game.as_mut().unwrap();
        f.phase = Phase::Play;
        f.wins = [1, 0];
        // Fill the replay history without allowing the CPU to end the round.
        for _ in 0..190 {
            g.tick(&data, &Input::default());
        }
        g.game.as_mut().unwrap().players[1].hp = 0;
        g.tick(&data, &Input::default());
        assert_eq!(g.arcade.award, 1400);
        for _ in 0..120 {
            g.tick(&data, &Input::default());
        }
        let mut last = None;
        for tick in 0..523 {
            let f = g.game.as_ref().unwrap();
            assert_eq!(f.ranked.as_ref().unwrap().cut, Cut::Replay(tick));
            assert_eq!(f.wins, [2, 0]);
            assert_eq!(f.players[1].hp, 0);
            let sample = f.replay_pose().unwrap();
            if let Some(prev) = last {
                assert!((prev..=prev + 1).contains(&sample.ticks), "jump at tick {tick}");
            }
            if tick >= 210 {
                assert_eq!(sample.players[1].hp, 0);
            }
            last = Some(sample.ticks);
            g.tick(&data, &key(Key::Button(1)));
        }
        g.tick(&data, &key(choice));
        for _ in 0..239 {
            g.tick(&data, &Input::default());
        }
        assert_eq!((g.elapsed, saves.get()), (191, 1));
        if let Some(id) = expected {
            assert_eq!(g.page, Page::Versus(Mode::Arcade));
            assert_eq!((g.bout, g.picks[1].id, g.arena), (1, id, 2));
            g.time = g.versus_lead() + g.versus_duration() - 1;
            g.tick(&data, &Input::default());
            assert_eq!(g.game.as_ref().unwrap().entrance(), Some((1, 0)));
        } else {
            assert_eq!(g.page, Page::GameOver);
        }
    }
}

#[test]
fn arcade_timeout_continue_and_game_over() {
    sdk::set_handler(|_| Some(vec![]));
    let data = arcade_catalog();
    let mut g = start_arcade(&data);
    for retry in [true, false] {
        let f = g.game.as_mut().unwrap();
        f.phase = Phase::Play;
        f.time = 1;
        f.wins = [0, 1];
        f.players[0].hp = 64;
        for _ in 0..361 {
            g.tick(&data, &Input::default());
        }
        assert_eq!(g.page, Page::Continue);
        let elapsed = g.elapsed;
        if retry {
            g.tick(&data, &key(Key::Start));
            assert_eq!(g.page, Page::Select(0));
            g.tick(&data, &key(Key::Left));
            g.tick(&data, &key(Key::Button(3)));
            assert_eq!((g.picks[1].id, g.arena, g.bout, g.elapsed), (10, 0, 0, elapsed));
            assert_ne!(g.picks[0].id, 30);
            g.tick(&data, &key(Key::Start));
        } else {
            for _ in 0..arcade::CONTINUE_TICKS {
                g.tick(&data, &Input::default());
            }
            assert_eq!(g.page, Page::GameOver);
            for _ in 0..arcade::GAME_OVER {
                g.tick(&data, &Input::default());
            }
            assert_eq!(g.page, Page::Rankings);
            assert!(g.game.is_none());
            for tick in 0..arcade::RANKING_TICKS {
                if tick % 195 == 105 {
                    assert!(!ui::draw(&data, &g, [1280., 960.]).is_empty());
                }
                g.tick(&data, &Input::default());
            }
            assert_eq!(g.page, Page::Title);
            g.go(Page::Rankings);
            g.tick(&data, &key(Key::Start));
            assert_eq!((g.page, g.cursor), (Page::Menu, 1));
        }
    }
}

#[test]
fn arcade_records_survive_reload_and_progress_beyond_eight_stages() {
    let save = Rc::new(std::cell::RefCell::new(vec![]));
    let saved = save.clone();
    sdk::set_handler(move |call| match call {
        Call::SaveWrite { name: "arcade", data } => {
            saved.replace(data.to_owned());
            Some(vec![])
        }
        Call::SaveRead("arcade") => Some(saved.borrow().clone()),
        _ => Some(vec![]),
    });
    let data = arcade_catalog();
    let mut g = start_arcade(&data);
    for stage in 1..=10 {
        g.arcade.finish(30, g.picks[1].id, true);
        let mut ids = std::collections::HashSet::new();
        for p in &g.arcade.choices {
            assert!(p.rank < 26 && p.id != 30 && p.id != g.picks[1].id && ids.insert(p.id));
        }
        g.advance_arcade(&data, true, 1);
        assert_eq!(g.page, Page::Versus(Mode::Arcade));
        assert_eq!(g.bout, stage);
    }
    let mut fresh = Session::default();
    fresh.arcade.load(FIGHTERS);
    assert_eq!(fresh.arcade.records[30].rank, 3);
    assert_eq!(fresh.arcade.records[10].rank, 0);
    save.replace(b"[1,0,[]]".to_vec());
    fresh.arcade.load(FIGHTERS);
    assert_eq!(fresh.arcade.records[30].rank, 3);
}

#[test]
fn arcade_ko_preserves_hit_stop_recoil_and_a_single_decision() {
    use fight::ranked::{Cut, Settings};
    // Keep both pads under test control, with the Arcade round rules.
    let mut f = close(Mode::Versus);
    f.enable_arcade(Settings::new(1));
    f.phase = Phase::Play;
    f.players[1].hp = 1;
    let m = Arc::get_mut(&mut f.data).unwrap().fighters[0].strikes.get_mut(&4).unwrap();
    m.hit =
        crate::book::Reaction { motion: 0x8140, frames: 50, knockdown: true, slide: (24, 20), ..Default::default() };
    m.travel = vec![[0, 0]; 26];
    m.travel[9] = [0, -12];
    for _ in 0..8 {
        f.tick(&pads(button::DOWN | 4, 0));
    }
    assert_eq!(f.tick(&Input::default()), Event::Finish(0));
    let [a, b] = f.players;
    let time = f.time;
    assert_eq!(b.action, Action::Stun(0x8140, 50, true));
    for _ in 0..4 {
        assert_eq!(f.tick(&pads(2, 5)), Event::None);
        assert_eq!(f.players.map(|p| p.frame), [a.frame, 0]);
    }
    f.tick(&Input::default());
    assert!(f.players[1].pos.x > b.pos.x && f.players[0].pos.x > a.pos.x);
    for _ in 5..120 {
        f.tick(&Input::default());
    }
    assert_eq!(f.players[0].action, Action::Idle);
    assert_eq!(f.players[1].action, b.action);
    assert_ne!(f.replay().unwrap().players[1].hp, 0);
    while f.replay().is_some_and(|frame| frame.players[1].hp != 0) {
        f.tick(&Input::default());
    }
    assert_eq!(f.replay().unwrap().impact.unwrap().age, 0);
    f.tick(&key(Key::Start));
    assert_eq!(f.ranked.as_ref().unwrap().cut, Cut::Victory(0));
    assert_eq!((f.wins, f.time, f.totals), ([1, 0], time, [0, 13]));
}

#[test]
fn arcade_finishing_throw_follows_both_paths_without_scoring_later_hits() {
    use crate::book::{Sequence, Throw};
    let mut f = close(Mode::Versus);
    f.enable_arcade(fight::ranked::Settings::new(1));
    f.phase = Phase::Play;
    f.players[1].hp = 10;
    Arc::get_mut(&mut f.data).unwrap().fighters[0].throws.push(Throw {
        command: Sequence {
            states: vec![],
            prefix: vec![],
            ticks: 0,
            input: Link { buttons: 5, directions: 32, first: 1, last: 255, switch: 1, to: 0 },
        },
        escape: 1,
        grab: 0,
        range: 1300,
        end: 10,
        travel: vec![],
        first: 1,
        last: 5,
        attacker: 0,
        camera: None,
        victim: vec![],
        path: (0..30).map(|n| [[0, 1040 - n * 8], [0, -n * 20]]).collect(),
        hits: vec![(3, 10), (12, 20)],
        flashes: Default::default(),
        target: crate::book::STANDING,
        others: vec![],
        around: [None; 3],
        lead: None,
        clip: 0,
        next: vec![],
        escapes: vec![],
        then: vec![],
    });
    f.tick(&pads(5, 0));
    for _ in 0..3 {
        f.tick(&Input::default());
    }
    assert_eq!(f.tick(&Input::default()), Event::Finish(0));
    let at = f.players.map(|p| p.pos);
    for _ in 0..10 {
        f.tick(&pads(0, 1));
    }
    assert!(f.pair.is_some());
    assert_eq!(f.players.map(|p| p.frame), [13, 13]);
    assert!(f.players[0].pos.x > at[0].x && f.players[1].pos.x > at[1].x);
    assert_eq!(f.totals, [0, 10]);
    for _ in 10..120 {
        f.tick(&Input::default());
    }
    assert!(f.pair.is_none());
    assert_eq!(f.players[1].action, Action::Down);
    let mut seen = false;
    while let Some(sample) = f.replay() {
        seen |= sample.pair.is_some() && sample.players[1].frame == 13;
        f.tick(&Input::default());
    }
    assert!(seen);
    assert_eq!((f.wins, f.totals), ([1, 0], [0, 10]));
}

#[test]
fn arcade_tables_keep_bests_and_count_both_wins_and_losses() {
    use crate::arcade::{Arcade, Table};
    let saved = Rc::new(std::cell::RefCell::new(Vec::new()));
    let bytes = saved.clone();
    sdk::set_handler(move |call| match call {
        Call::SaveWrite { name: "scores", data } => {
            *bytes.borrow_mut() = data.to_vec();
            Some(vec![])
        }
        Call::SaveRead("scores") => Some(bytes.borrow().clone()),
        _ => Some(vec![]),
    });
    let mut arcade = Arcade::default();
    assert_eq!(arcade.standings(Table::Time)[19], (31, 99 * 3600));
    assert_eq!(arcade.standings(Table::Survival)[0], (0, 7));
    for n in 1..=23 {
        arcade.score(Table::Time, 1, n * 600);
        arcade.score(Table::Survival, 2, n);
    }
    arcade.finish(30, 10, false);
    arcade.finish(30, 10, true);
    arcade.finish(10, 30, false);
    assert_eq!(arcade.standings(Table::Usage)[..3], [(30, 667), (10, 333), (0, 0)]);
    let mut reloaded = Arcade::default();
    reloaded.load(FIGHTERS);
    assert_eq!(reloaded.standings(Table::Time)[0], (1, 600));
    assert_eq!(reloaded.standings(Table::Time)[19], (1, 12000));
    assert_eq!(reloaded.standings(Table::Survival)[0], (2, 23));
    assert_eq!(reloaded.standings(Table::Survival)[16], (0, 7));
    *saved.borrow_mut() = br#"[1,{"times":[[999,100]],"streaks":[]}]"#.to_vec();
    reloaded.load(FIGHTERS);
    assert_eq!(reloaded.standings(Table::Time)[0], (1, 600));
}

#[test]
fn arcade_knockdown_waits_for_input_and_only_low_contacts_reach_the_floor() {
    for (wake, action) in [(button::UP, Action::Rise), (1, Action::Roll(false)), (4, Action::Roll(true))] {
        let mut f = close(Mode::Versus);
        f.enable_arcade(fight::ranked::Settings::new(1));
        f.phase = Phase::Play;
        f.players[1].action = Action::Stun(0x8140, 50, true);
        f.players[1].frame = 49;
        for _ in 0..90 {
            f.tick(&Input::default());
        }
        assert_eq!(f.players[1].action, Action::Ground(fight::Landing::Hit(0x8140)));
        assert_eq!(f.players[1].frame, 50);
        for pad in [1, 4, button::DOWN | 4] {
            f.tick(&pads(pad, 0));
            for _ in 0..40 {
                f.tick(&Input::default());
            }
        }
        assert_eq!(f.totals, [0, 9]);
        assert_eq!(f.players[1].action, Action::Ground(fight::Landing::Hit(0x8140)));
        f.tick(&pads(0, wake));
        assert_eq!(f.players[1].action, action);
    }
}

#[test]
fn arcade_replay_plays_the_impact_once_without_repeating_rumble() {
    let counts = Rc::new(std::cell::Cell::new((0, 0)));
    let out = counts.clone();
    sdk::set_handler(move |call| {
        let (hits, buzzes) = out.get();
        match call {
            Call::SoundFile(s) if s.path.ends_with("35_07.flac") => out.set((hits + 1, buzzes)),
            Call::Rumble { .. } => out.set((hits, buzzes + 1)),
            _ => {}
        }
        Some(vec![])
    });
    let mut f = close(Mode::Versus);
    let mut settings = fight::ranked::Settings::new(1);
    settings.vibration = true;
    f.enable_arcade(settings);
    f.phase = Phase::Play;
    f.players[0].hp = 1;
    for _ in 0..45 {
        audio::tick(&mut f, &Input::default());
    }
    audio::tick(&mut f, &pads(0, button::DOWN | 4));
    for _ in 0..120 {
        audio::tick(&mut f, &Input::default());
    }
    assert_eq!(counts.get(), (1, 1));
    for _ in 0..520 {
        audio::tick(&mut f, &Input::default());
    }
    assert_eq!(counts.get(), (2, 1));
    assert_eq!(f.totals, [13, 0]);
}

#[test]
fn arcade_countdown_skips_zero_and_allows_a_last_digit_retry() {
    sdk::set_handler(|_| Some(vec![]));
    let mut g = Session::default();
    g.go(Page::Continue);
    for _ in 0..8 {
        g.continue_tick(&key(Key::Button(0)));
    }
    assert_eq!((g.page, g.time), (Page::Continue, 880));
    for _ in 0..109 {
        g.continue_tick(&Input::default());
    }
    g.continue_tick(&key(Key::Start));
    assert_eq!(g.page, Page::Select(0));
    g.go(Page::Continue);
    for _ in 0..9 {
        g.continue_tick(&key(Key::Button(1)));
    }
    assert_eq!((g.page, g.time), (Page::GameOver, 0));
}

#[test]
fn large_knockbacks_slide_on_closed_walls_and_transfer_blocked_spacing() {
    use glam::Vec2;
    let mut f = close(Mode::Versus);
    Arc::get_mut(&mut f.data).unwrap().arenas[0] = vec![
        Wall { a: [2., -2.], b: [2., 2.], normal: [-1., 0.] },
        Wall { a: [2., 2.], b: [-2., 2.], normal: [0., -1.] },
    ];
    f.players[1].pos = Vec2::new(5., 1.25);
    f.space();
    assert!(f.players[1].pos.distance(Vec2::new(1.72, 1.25)) < 0.0001);
    f.players[1].pos = Vec2::new(6., 7.);
    f.space();
    assert!(f.players[1].pos.distance(Vec2::splat(1.72)) < 0.0001);
    f.players[0].pos = Vec2::new(1.70, 1.72);
    f.space();
    assert!((f.players[0].pos.x - 0.95).abs() < 0.0001);
    let held = f.players.map(|p| p.pos);
    for _ in 0..60 {
        f.space();
    }
    assert_eq!(held, f.players.map(|p| p.pos));
}

#[test]
fn throw_against_a_wall_uses_one_correction_for_both_fighters() {
    use crate::book::{Sequence, Throw};
    let mut f = close(Mode::Versus);
    let data = Arc::get_mut(&mut f.data).unwrap();
    data.arenas[0].push(Wall { a: [1., -4.], b: [1., 4.], normal: [-1., 0.] });
    data.fighters[0].throws.push(Throw {
        command: Sequence {
            states: vec![],
            prefix: vec![],
            ticks: 0,
            input: Link { buttons: 5, directions: 32, first: 1, last: 255, switch: 1, to: 0 },
        },
        escape: 1,
        grab: 0,
        range: 1300,
        end: 10,
        travel: vec![],
        first: 1,
        last: 5,
        attacker: 0,
        camera: None,
        victim: vec![],
        path: vec![[[0, 1040], [0, 0]], [[0, -3500], [0, -4300]], [[0, -3700], [0, -4500]]],
        hits: vec![],
        flashes: Default::default(),
        target: crate::book::STANDING,
        others: vec![],
        around: [None; 3],
        lead: None,
        clip: 0,
        next: vec![],
        escapes: vec![],
        then: vec![],
    });
    f.tick(&pads(5, 0));
    f.tick(&Input::default());
    for _ in 0..2 {
        f.tick(&Input::default());
        assert!(f.pair.is_some());
        assert!((f.players[1].pos.x - 0.72).abs() < 0.0001);
        assert!((f.players[0].pos.x + 0.08).abs() < 0.0001);
    }
}

#[test]
fn story_retry_and_clear_do_not_change_ranked_progress() {
    use fight::ranked::Cut;
    use story::Moment;
    sdk::set_handler(|_| Some(vec![]));
    let mut data = arcade_catalog();
    data.arcade.story = (0..33).map(|_| script::Route::default()).collect();
    let route = &mut data.arcade.story[30];
    route.stages[0].opponent = Some([11, 0]);
    route.stages[0].arena = Some(2);
    route.stages[8].opponent = Some([32, 0]);
    for scenes in &mut route.stages[0].scenes {
        scenes.push(vec![(5, 20, "Cue".to_string())]);
    }
    let mut g = Session::default();
    let enter = key(Key::Start);
    for _ in 0..3 {
        g.tick(&data, &enter);
    }
    assert_eq!(g.page, Page::Dialogue(Moment::Before));
    g.tick(&data, &enter);
    let picks = g.picks;
    let finish = |g: &mut Session, side: usize| {
        let f = g.game.as_mut().unwrap();
        f.phase = Phase::Play;
        f.wins[side] = 1;
        f.players[1 - side].hp = 0;
        g.tick(&data, &Input::default());
        let f = g.game.as_mut().unwrap();
        assert!(f.finished());
        f.phase = Phase::Result(120);
        f.ranked.as_mut().unwrap().cut = Cut::Victory(20);
        g.tick(&data, &enter);
    };
    finish(&mut g, 1);
    assert_eq!(g.page, Page::Dialogue(Moment::Loss));
    g.tick(&data, &enter);
    assert_eq!(g.page, Page::Continue);
    g.tick(&data, &enter);
    assert_eq!(g.page, Page::Versus(Mode::Arcade));
    assert_eq!((g.picks, g.bout, g.arena), (picks, 0, 2));
    g.tick(&data, &enter);
    finish(&mut g, 0);
    assert_eq!(g.page, Page::Dialogue(Moment::Win));
    g.tick(&data, &enter);
    for i in 1..script::BOUTS {
        assert_eq!((g.page, g.bout), (Page::Versus(Mode::Arcade), i));
        g.tick(&data, &enter);
        finish(&mut g, 0);
    }
    assert_eq!(g.page, Page::Clear);
    assert_eq!(g.picks[1].id, 32);
    let record = serde_json::to_value(g.arcade.records[30]).unwrap();
    assert_eq!((record["wins"].as_u64(), record["losses"].as_u64()), (Some(0), Some(0)));
}

fn check_story(data: &Catalog) {
    let start = key(Key::Start);
    let next = key(Key::Button(2));
    for id in 0..data.roster.len() {
        let mut g = Session::default();
        g.tick(data, &start);
        g.picks[0].id = id;
        g.tick(data, &start);
        let guest = id >= FIGHTERS;
        if id != 32 && !guest {
            for i in 0..3 {
                assert_eq!(g.page, Page::Prologue(i));
                g.time = 149;
                g.tick(data, &Input::default());
                let card = g.card(data).unwrap();
                assert!(!card.lines.is_empty());
                assert!(card.lines.iter().all(|(at, y, _)| *at < card.ticks && *y < 448));
                if i == 0 {
                    g.time = card.ticks - 1;
                    g.tick(data, &Input::default());
                } else {
                    g.tick(data, &next);
                }
            }
        }
        assert_eq!(g.page, Page::Versus(Mode::Arcade));
        assert_eq!(g.story.is_none(), guest);
        if guest {
            // Without a story of their own they fight in the arcade.
            continue;
        }
        let mut seen = std::collections::BTreeSet::new();
        let route = &data.arcade.story[id];
        for (i, s) in route.stages.iter().enumerate() {
            g.bout = i;
            g.story_opponent();
            let p = g.picks[1];
            assert_ne!(p.id, id);
            assert!(seen.insert(p.id), "repeated opponent for route {id}");
            assert!(p.costume < data.roster[p.id].count);
            assert!(g.arena < 17);
            if let Some(pair) = s.opponent {
                assert_eq!(pair, [p.id, p.costume]);
            } else {
                assert!(!route.exclude.contains(&p.id));
            }
        }
        // All routes reach a playable movie. Check both natural completion
        // and skipping on the last battle, including Eddy's shared ending.
        g.bout = script::BOUTS - 1;
        g.story_scene(data, story::Moment::Win);
        if matches!(g.page, Page::Dialogue(_)) {
            g.tick(data, &start);
        }
        assert_eq!(g.page, Page::Ending);
        let film = g.ending(data).unwrap();
        assert_eq!(film.hero, if id == 9 { 8 } else { id });
        if id % 2 == 0 {
            g.time = (film.frames * 1001).div_ceil(500) - 1;
            g.tick(data, &Input::default());
        } else {
            g.tick(data, &start);
        }
        assert_eq!(g.page, Page::Clear);
    }
    let mut g = Session::default();
    for _ in 0..3 {
        g.tick(data, &start);
    }
    assert_eq!(g.page, Page::Versus(Mode::Arcade));
    g.bout = 7;
    g.story_opponent();
    g.tick(data, &start);
    for _ in 0..2 {
        assert_eq!(g.page, Page::Dialogue(story::Moment::Before));
        let scene = g.performance(data).unwrap().1;
        assert_eq!(g.time, 0);
        assert_eq!(scene.actors.len(), 2);
        g.time = scene.ticks - 1;
        g.tick(data, &Input::default());
    }
    assert_eq!(g.page, Page::Battle);
    assert!(g.game.as_ref().unwrap().scene_cue().is_none());
}

#[test]
fn disc_hwoarang_reactions_and_kick_recoveries() -> Result<()> {
    use button::*;
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    // PCSX2, Hwoarang vs Feng at a 1.24 m gap. The four standing
    // strikes use two flinch motions with different pushback curves.
    for (pad, contact, motion, damage, sample, gap) in [
        (1, 10, 0x8292, 5, 5, 1338),
        (2, 10, 0x82ac, 12, 5, 1511),
        (4, 14, 0x8292, 15, 5, 1699),
        (8, 11, 0x82ac, 14, 4, 1532),
        (DOWN | 4, 17, 0x82bb, 12, 3, 1741),
        (DOWN | 8, 19, 0x82bb, 7, 7, 1726),
        (DOWN | RIGHT | 2, 15, 0x8007, 15, 5, 1482),
    ] {
        let mut f = Fight::new(Mode::Practice, [6, 31], data.clone(), 5);
        f.players[0].pos.y = -0.62;
        f.players[1].pos.y = 0.62;
        for t in 0..=contact + sample {
            let event = f.tick(&pads(if t < 6 { pad } else { 0 }, 0));
            assert_eq!(event == Event::Hit, t == contact, "pad {pad}, tick {t}");
            let defender = f.players[1].motion(f.book(1));
            if t == contact {
                assert_eq!(defender.0, f.book(1).stand);
                assert_eq!(f.players[0].last_damage, damage);
            } else if t > contact {
                assert_eq!(defender, (motion, t - contact - 1, true));
            }
        }
        let mm = (f.players[0].pos.distance(f.players[1].pos) * 1000.).round() as i32;
        assert!((mm - gap).abs() <= 65, "pad {pad}, {mm} mm vs {gap}");
    }
    // A round kick reaches the side of the head a tick later at
    // spawn. The rising punch still touches Feng's extended elbow.
    for (gap, pad, contact, id, frame) in [
        (1.24, RIGHT | 8, Some(18), 466, 6),
        (2., RIGHT | 8, Some(19), 466, 6),
        (3.33, RIGHT | 8, None, 466, 6),
        (1.24, UP | RIGHT | 4, Some(28), 469, 34),
        (3.33, UP | RIGHT | 4, None, 319, 34),
        (2., DOWN | RIGHT | 2, Some(15), 433, 34),
    ] {
        let mut f = Fight::new(Mode::Practice, [6, 31], data.clone(), 5);
        f.players[0].pos.y = -gap / 2.;
        f.players[1].pos.y = gap / 2.;
        for t in 0..=34 {
            let event = f.tick(&pads(if t < 6 { pad } else { 0 }, 0));
            assert_eq!(event == Event::Hit, Some(t) == contact, "pad {pad}, gap {gap}, tick {t}");
        }
        let p = f.players[0];
        assert_eq!((p.action, p.frame), (Action::Attack(id), frame));
    }
    Ok(())
}

#[test]
fn disc_hwoarang_right_stance_punches_and_kicks() -> Result<()> {
    use button::*;
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let book = &data.fighters[6];
    let right = book.alternate.as_ref().unwrap();
    assert_eq!((right.state, right.stand), (464, 175));
    assert_ne!(right.stand, book.stand);
    // PCSX2 Practice, Hwoarang vs Feng. Wait until the opening
    // forward right kick has ended, then press each single button.
    // Compare spacing on frame 22 of the follow-up (frame 5 of 543).
    for (key, id, hit, damage, reaction, gap) in [
        (1, 536, 10, 10, 0x8292, 1745),
        (2, 538, 10, 6, 0x8292, 1532),
        (4, 542, 16, 18, 0x8292, 1525),
        (8, 546, 12, 15, 0x82ac, 1683),
    ] {
        let mut f = Fight::new(Mode::Practice, [6, 31], data.clone(), 5);
        for t in 0..=153 {
            let pad = match t {
                0..=5 => RIGHT | 8,
                85..=90 => key,
                _ => 0,
            };
            let event = f.tick(&pads(pad, 0));
            let [a, b] = f.players;
            assert_eq!(event == Event::Hit, t == 19 || t == 85 + hit, "button {key}, tick {t}");
            match t {
                79 => assert_eq!(a.motion(book), (right.stand, 5, false)),
                85 => assert_eq!(a.action, Action::Attack(id)),
                t if t == 86 + hit => {
                    assert_eq!(a.last_damage, damage);
                    assert_eq!(b.motion(f.book(1)), (reaction, 0, true));
                }
                107 => {
                    if key == 4 {
                        assert_eq!((a.action, a.frame), (Action::Attack(543), 5));
                    }
                    let mm = (a.pos.distance(b.pos) * 1000.).round() as i32;
                    assert!((mm - gap).abs() <= 80, "button {key}, {mm} vs {gap} mm");
                }
                153 => assert_eq!(a.motion(book).0, if key == 4 { book.stand } else { right.stand }),
                _ => {}
            }
        }
    }
    Ok(())
}

#[test]
fn disc_hwoarang_direction_at_the_end_of_a_kick() -> Result<()> {
    use button::*;
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    // A held back direction bypasses the stance. Back pressed after
    // tick 28 moves away in stance. Forward loops until release.
    for (direction, start, release, checkpoints, gap) in [
        (LEFT, 6, 35, &[(29, 407, 29), (35, 407, 35)][..], None),
        (LEFT, 30, 72, &[(34, 520, 1), (60, 521, 27), (61, 522, 1), (85, 523, 25)][..], Some((110, 2689))),
        (RIGHT, 6, 79, &[(34, 518, 1), (58, 519, 25), (59, 518, 1), (85, 519, 27)][..], Some((103, 938))),
    ] {
        let mut f = Fight::new(Mode::Practice, [6, 31], data.clone(), 5);
        for t in 0..=116 {
            let pad = if t < 6 {
                RIGHT | 8
            } else if (start..release).contains(&t) {
                direction
            } else {
                0
            };
            let event = f.tick(&pads(pad, 0));
            assert_eq!(event == Event::Hit, t == 19);
            let [a, b] = f.players;
            for &(tick, id, frame) in checkpoints {
                if tick == t {
                    assert_eq!((a.action, a.frame), (Action::Attack(id), frame));
                }
            }
            if let Some((tick, mm)) = gap
                && tick == t
            {
                assert!((a.pos.distance(b.pos) * 1000. - mm as f32).abs() < 35.);
            }
        }
        let book = f.book(0);
        let idle = if gap.is_some() { book.alternate.as_ref().unwrap().stand } else { book.stand };
        assert_eq!(f.players[0].motion(book).0, idle);
    }
    Ok(())
}

#[test]
fn disc_hwoarang_stance_switch_on_either_controller() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    for side in 0..2 {
        for (key, id) in [(1, 536), (2, 538), (4, 542), (8, 546), (12, 484)] {
            let mut ids = [31; 2];
            ids[side] = 6;
            let mut f = Fight::new(Mode::Versus, ids, data.clone(), 0);
            f.phase = Phase::Play;
            for t in 0..=68 {
                // Split the second stance switch over adjacent polls.
                let pad = match t {
                    0 => 12,
                    40 if key == 12 => 4,
                    40..=41 => key,
                    _ => 0,
                };
                let input = if side == 0 { pads(pad, 0) } else { pads(0, mirror_pad(pad)) };
                f.tick(&input);
                let p = f.players[side];
                let b = f.book(side);
                match t {
                    32 => assert_eq!(p.motion(b).0, b.alternate.as_ref().unwrap().stand),
                    42 => assert_eq!(p.action, Action::Attack(id), "side {side} button {key}"),
                    68 if key == 12 => assert_eq!(p.motion(b).0, b.stand),
                    _ => {}
                }
            }
        }
    }
    Ok(())
}

#[test]
fn camera_tracks_retreat_and_does_not_overshoot_a_turn() {
    use button::*;
    let mut f = Fight::new(Mode::Practice, [0, 0], example(), 0);
    f.tick(&Input::default());
    // USA Practice at 2 m spacing. After 130 ticks walking back,
    // hold still for 30 ticks to capture the end of the pullback.
    for tick in 1..=160 {
        f.tick(&pads(if tick <= 130 { LEFT } else { 0 }, 0));
        let (distance, focus) = match tick {
            30 => (4.212, -0.129),
            60 => (4.520, -0.328),
            130 => (5.375, -0.788),
            160 => (5.509, -0.871),
            _ => continue,
        };
        assert!((f.camera().0 - distance).abs() < 0.03);
        assert!((f.framing().0.x - focus).abs() < 0.025);
    }
    for (dir, sign) in [(UP, 1.), (DOWN, -1.)] {
        for held in [false, true] {
            let mut f = Fight::new(Mode::Practice, [0, 0], example(), 0);
            let mut yaw = 0.;
            for tick in 1..=151 {
                let pressed = tick <= 3 || held && (7..=81).contains(&tick);
                f.tick(&pads(if pressed { dir } else { 0 }, 0));
                let next = f.screen_axis().to_angle().to_degrees() * sign;
                assert!((-0.01..1.5).contains(&(next - yaw)));
                yaw = next;
                if held && tick == 100 {
                    assert!(f.camera().2 > 1.30);
                }
            }
            let angle = if held { 70.2 } else { 25.1 };
            assert!((yaw - angle).abs() < 3., "{dir}, held={held}, yaw={yaw}");
            assert!((f.camera().2 - 1.10).abs() < 0.025);
        }
    }
}

#[test]
fn disc_jump_camera_follows_the_hips_and_settles_after_landing() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let mut f = Fight::new(Mode::Practice, [10, 16], data, 5);
    // PCSX2, Moonlit Wilderness. Align by the pose of motion 0x813f,
    // then continue tracking after control has returned to the player.
    for t in 0..=81 {
        f.tick(&pads(if t < 30 { button::UP } else { 0 }, 0));
        let (aim, eye) = match t {
            11 => (1.167, 1.130),
            21 => (1.423, 1.315),
            31 => (1.517, 1.293),
            41 => (1.303, 1.049),
            51 => (1.185, 0.987),
            81 => (1.143, 1.064),
            _ => continue,
        };
        let (d, target, y) = f.camera();
        assert!((target - aim).abs() < 0.01 && (y - eye).abs() < 0.012, "tick {t}, target {target}, eye {y}");
        assert!((d.hypot(target - y) - 4.2).abs() < 0.001);
    }
    Ok(())
}

#[test]
fn round_camera_settles_before_play_and_holds_through_ko() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    sdk::set_handler(move |call| match call {
        Call::FileSize(path) => postcard::to_allocvec(&pak.size(path)?).ok(),
        Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
        _ => Some(vec![]),
    });
    let data = Catalog::load()?;
    let mut view = view::View::default();
    for (mode, arena) in [(Mode::Versus, 5), (Mode::Arcade, 0)] {
        let mut g = Session {
            cursor: 1,
            picks: [Pick { id: 10, costume: 0 }, Pick { id: 16, costume: 1 }],
            arena,
            ..Default::default()
        };
        g.begin(&data, mode, false);
        let start = view.draw(&data, &g, 4. / 3.)?;
        if mode == Mode::Arcade {
            assert!(start.eye[1] > 9.);
        } else {
            assert!((start.eye[0].abs() - 9.848).abs() < 0.01);
        }
        let mut last = None;
        for phase in [Phase::Ready(20), Phase::Ready(1), Phase::Play, Phase::Result(0)] {
            g.game.as_mut().unwrap().phase = phase;
            let scene = view.draw(&data, &g, 4. / 3.)?;
            let horizontal = 2. * ((scene.fov * 0.5).tan() * 4. / 3.).atan();
            assert!((horizontal.to_degrees() - 50.).abs() < 0.01);
            let camera = (scene.eye, scene.target);
            if let Some(previous) = last {
                assert_eq!(camera, previous, "{mode:?}, {phase:?}");
            }
            last = Some(camera);
        }
    }
    Ok(())
}

#[test]
fn tracking_eases_a_sidestep_and_survives_a_replay() {
    use glam::Vec2;
    let mut f = close(Mode::Versus);
    f.enable_arcade(fight::ranked::Settings::new(1));
    f.phase = Phase::Play;
    f.tick(&Input::default());
    f.players[1].pos += Vec2::new(0.4, 0.3);
    f.tick(&Input::default());
    let direction = f.screen_axis();
    let (mid, width) = f.framing();
    assert!(direction.y > 0. && direction.y < f.axis().y);
    assert!(mid.x > 0. && mid.x < 0.20 && mid.y > 0. && mid.y < 0.15);
    assert!(width < f.players[0].pos.distance(f.players[1].pos));
    f.players[1].hp = 0;
    f.tick(&Input::default());
    for _ in 0..fight::ranked::KO_TICKS {
        f.tick(&Input::default());
    }
    let mut found = false;
    while let Some(sample) = f.replay_pose() {
        if sample.ticks == 2 {
            assert_eq!(sample.screen_axis(), direction);
            assert_eq!(sample.framing(), (mid, width));
            found = true;
        }
        f.tick(&Input::default());
    }
    assert!(found);
}

#[test]
fn bevelled_wall_keeps_the_nearest_corner_in_either_mesh_order() {
    use glam::Vec2;
    let diag = -std::f32::consts::FRAC_1_SQRT_2;
    let mut walls = vec![
        Wall { a: [2., -1.], b: [2., 1.], normal: [-1., 0.] },
        Wall { a: [2., 1.], b: [1., 2.], normal: [diag, diag] },
    ];
    let corner = Vec2::new(1.72, 3. - 1.72 - 0.28 * std::f32::consts::SQRT_2);
    for _ in 0..2 {
        let mut f = close(Mode::Versus);
        Arc::get_mut(&mut f.data).unwrap().arenas[0] = walls.clone();
        f.players[0].pos = Vec2::ZERO;
        f.players[1].pos = corner + Vec2::new(2., 1.);
        f.space();
        assert!(f.players[1].pos.distance(corner) < 0.0001);
        walls.reverse();
    }
}

fn render_story(data: &Catalog) -> Result<()> {
    use story::Moment;
    let mut count = 0;
    let mut view = view::View::default();
    for (id, route) in data.arcade.story.iter().enumerate() {
        for (bout, stage) in route.stages.iter().enumerate() {
            for moment in [Moment::Before, Moment::Win, Moment::Loss] {
                let parts = &stage.performances[moment as usize];
                if parts.is_empty() {
                    continue;
                }
                let mut g = Session::default();
                g.picks[0].id = id;
                g.start_story(data);
                g.bout = bout;
                g.story_opponent();
                g.story_scene(data, moment);
                for part in parts {
                    assert_eq!(g.page, Page::Dialogue(moment));
                    assert_eq!(g.time, 0);
                    for tick in [0, part.ticks / 2, part.ticks - 1] {
                        g.time = tick;
                        let scene = view.draw(data, &g, 4. / 3.)?;
                        assert!(scene.eye.into_iter().chain(scene.target).all(f32::is_finite));
                        assert!(scene.fov > 0. && scene.fov < std::f32::consts::PI);
                        assert!(!ui::draw(data, &g, [640., 480.]).is_empty());
                    }
                    g.tick(data, &Input::default());
                    count += 1;
                }
                match moment {
                    Moment::Before => {
                        assert_eq!(g.game.as_ref().unwrap().phase, Phase::Ready(fight::ranked::READY_TICKS))
                    }
                    Moment::Win if bout + 1 == script::BOUTS => assert_eq!(g.page, Page::Ending),
                    Moment::Win => assert_eq!(g.page, Page::Versus(Mode::Arcade)),
                    Moment::Loss => assert_eq!(g.page, Page::Continue),
                }
            }
        }
    }
    assert_eq!(count, 133);
    Ok(())
}

#[test]
fn story_result_replaces_stock_victory_and_starts_each_voice_once() {
    use fight::ranked::{Cut, KO_TICKS, REPLAY_TICKS};
    use story::Moment;
    let calls = Rc::new(std::cell::RefCell::new(vec![]));
    let captured = calls.clone();
    sdk::set_handler(move |call| {
        if let Call::SoundFile(s) = call
            && s.path.contains("voice_")
        {
            captured.borrow_mut().push((s.path.to_string(), s.voice));
        }
        Some(vec![])
    });
    let mut data = arcade_catalog();
    data.arcade.story = (0..33).map(|_| script::Route::default()).collect();
    let route = &mut data.arcade.story[30];
    let asset = |file: &str| script::Asset { file: file.into() };
    route.banks = Some(script::Banks { body: asset("body"), acting: asset("acting") });
    let post = &mut route.stages[0].performances[Moment::Win as usize];
    post.push(script::Performance {
        ticks: 4,
        speech: vec![(0, 0, asset("voice_1")), (2, 1, asset("voice_2"))],
        ..Default::default()
    });
    let mut g = Session::default();
    for _ in 0..3 {
        g.tick(&data, &key(Key::Start));
    }
    let fight = g.game.as_mut().unwrap();
    fight.phase = Phase::Result(KO_TICKS);
    fight.wins[0] = fight.goal;
    fight.players[1].hp = 0;
    fight.ranked.as_mut().unwrap().cut = Cut::Replay(REPLAY_TICKS - 1);
    g.tick(&data, &Input::default());
    assert_eq!(g.page, Page::Dialogue(Moment::Win));
    assert_eq!(calls.borrow().len(), 1);
    for _ in 0..4 {
        g.tick(&data, &Input::default());
    }
    assert_eq!(*calls.borrow(), vec![("assets/voice_1".to_owned(), Some(6)), ("assets/voice_2".to_owned(), Some(7))]);
    assert_eq!((g.bout, g.page), (1, Page::Versus(Mode::Arcade)));
}

/// Drive whole sessions with random input. Set OK_T5_SOAK to a number of
/// ticks for a longer run and OK_T5_SEED to repeat or vary it.
#[test]
fn random_sessions_keep_a_valid_state() -> Result<()> {
    use std::{cell::RefCell, collections::HashSet};
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let number = |k: &str| std::env::var(k).ok().and_then(|v| v.parse::<u32>().ok());
    let ticks = number("OK_T5_SOAK").unwrap_or(6000);
    let mut seed = number("OK_T5_SEED").unwrap_or(1).wrapping_mul(0x9e37_79b9) | 1;
    let mut random = move |n: u32| {
        seed ^= seed << 13;
        seed ^= seed >> 17;
        seed ^= seed << 5;
        (seed >> 3) % n
    };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let pictures = Rc::new(RefCell::new(HashSet::new()));
    let loaded = pictures.clone();
    let left = Rc::new(std::cell::Cell::new(false));
    let exit = left.clone();
    sdk::set_handler(move |call| match call {
        Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
        Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
        Call::Texture { id, .. } => {
            loaded.borrow_mut().insert(id);
            Some(vec![])
        }
        Call::Draw(list) => {
            for draw in list {
                if let sdk::Draw::Image { texture, at, from, .. } = draw {
                    assert!(loaded.borrow().contains(&texture), "picture {texture} is not loaded");
                    assert!(at.iter().chain(&from).all(|v| v.is_finite()), "picture {texture} at {at:?}");
                }
            }
            Some(vec![])
        }
        Call::Scene(Some(s)) => {
            assert!(s.eye.iter().chain(&s.target).all(|v| v.is_finite()) && s.fov > 0. && s.fov < 3.1);
            Some(vec![])
        }
        Call::SoundFile(s) => {
            assert!(pak.size(s.path).is_some(), "missing sound {}", s.path);
            Some(vec![])
        }
        Call::MusicFile(m) => {
            assert!(pak.size(m.path).is_some(), "missing music {}", m.path);
            Some(vec![])
        }
        Call::Exit("") => {
            exit.set(true);
            Some(vec![])
        }
        Call::Exit(e) | Call::Log(e) => panic!("{e}"),
        _ => Some(vec![]),
    });
    let mut app = Player::open()?;
    let mut pads = [0u16; 2];
    let mut visited = HashSet::new();
    let directions = [button::UP, button::DOWN, button::LEFT, button::RIGHT];
    for t in 0..ticks {
        let before = pads;
        for pad in &mut pads {
            if random(5) == 0 {
                *pad = if random(3) == 0 { 0 } else { directions[random(4) as usize] };
                if random(4) == 0 {
                    *pad |= directions[random(4) as usize];
                }
                if random(2) == 0 {
                    *pad |= 1 << random(4);
                }
                if random(6) == 0 {
                    *pad |= 1 << random(4);
                }
                if random(12) == 0 {
                    *pad |= [button::TAG, button::TARGET, button::SHOULDERS[random(4) as usize]][random(3) as usize];
                }
            }
        }
        let mut keys = vec![];
        for (player, (pad, old)) in pads.iter().zip(before).enumerate() {
            let press = pad & !old;
            for (bit, k) in directions.into_iter().zip([Key::Up, Key::Down, Key::Left, Key::Right]) {
                if press & bit != 0 {
                    keys.push((player as u8, k));
                }
            }
            for i in 0..4 {
                if press & (1 << i) != 0 {
                    keys.push((player as u8, Key::Button(i)));
                }
            }
        }
        if random(90) == 0 {
            keys.push((0, Key::Start));
        }
        if random(2500) == 0 {
            keys.push((0, Key::Back));
        }
        // Visit every mode and bring matches to a decision.
        if t % 1500 == 0 {
            app.session.go(Page::Menu);
            app.session.cursor = random(EXIT_GAME as u32) as usize;
            keys.push((0, Key::Start));
        }
        if random(500) == 0
            && let Some(f) = &mut app.session.game
        {
            f.players[random(3).min(1) as usize].hp = 1;
        }
        let input = Input { pads: [pads[0], pads[1], 0, 0], keys, blurred: random(3000) == 0, ..Default::default() };
        app.session.tick(&app.data, &input);
        if left.take() {
            app.session.go(Page::Menu);
        }
        let g = &app.session;
        visited.insert((g.cursor, std::mem::discriminant(&g.page)));
        if let Some(f) = &g.game {
            for p in &f.players {
                assert!(p.pos.is_finite() && p.hp <= LIFE, "tick {t}: {:?} {}", p.action, p.hp);
            }
            let gap = f.players[0].pos.distance(f.players[1].pos);
            assert!(gap < 8., "tick {t}: the fighters are {gap} m apart");
        }
        let size = [[960., 720.], [2400., 1080.], [1080., 2400.]][(t / 997 % 3) as usize];
        if t % 37 == 0 {
            app.draw(size)?;
        } else if t % 5 == 0 && !matches!(app.session.page, Page::Ending | Page::Prologue(_)) {
            sdk::draw(ui::draw(&app.data, &app.session, size));
        }
    }
    eprintln!("{} pages in {ticks} ticks", visited.len());
    Ok(())
}

// A receiver between the attacker and a wall one metre behind.
fn cornered(motion: u16, exits: Vec<crate::book::WallExit>, splat: crate::book::Splat) -> Fight {
    use crate::book::{Prop, Receiver};
    let mut f = close(Mode::Versus);
    let data = Arc::get_mut(&mut f.data).unwrap();
    data.arenas[0].push(Wall { a: [0.8, -4.], b: [0.8, 4.], normal: [-1., 0.] });
    data.props = vec![vec![
        Prop { min: [0.9, -0.5], max: [1.5, 0.5], intact: vec![450], broken: vec![451], ..Default::default() },
        Prop { min: [0.9, 2.], max: [1.5, 3.], intact: vec![550], broken: vec![551], ..Default::default() },
    ]];
    let book = &mut data.fighters[0];
    let clip = |travel: i16, frames: usize| Receiver {
        body: vec![],
        heights: vec![1040; frames],
        lift: Some(20),
        frames: vec![],
        travel: vec![[0, travel]; frames],
        flashes: vec![],
    };
    book.reactions.insert(motion, clip(0, 60));
    book.reactions.insert(splat.motion, clip(-10, usize::from(splat.frames)));
    book.exits.insert(7, exits);
    book.splats.insert(9, splat);
    // An idle fighter guards everything but this level.
    let strike = book.strikes.get_mut(&1).unwrap();
    strike.level = 7;
    strike.hit =
        crate::book::Reaction { motion, frames: 50, knockdown: true, slide: (30, 60), wall: 7, ..Default::default() };
    f
}

fn slump() -> crate::book::Splat {
    crate::book::Splat {
        side: crate::book::BACK,
        motion: 0x8321,
        frames: 44,
        rates: [(0, 4096), (15, 8192), (0, 0), (0, 0)],
        cling: None,
        tech: Some((24, 30)),
        fall: true,
        prone: false,
    }
}

#[test]
fn a_launch_into_the_wall_changes_the_fall_and_breaks_one_prop() {
    use crate::book::{BACK, WallExit};
    let exit = WallExit { first: 1, last: 37, side: BACK, again: false, to: 9 };
    let mut f = cornered(0x8140, vec![exit], slump());
    let mut hp = 0;
    for t in 0..200 {
        f.tick(&pads(u16::from(t == 0), 0));
        if f.players[1].stuck.is_some() {
            break;
        }
        hp = f.players[1].hp;
    }
    let p = f.players[1];
    assert_eq!(p.action, Action::Stun(0x8321, 44, true));
    assert_eq!((p.hp, p.frame), (hp, 1), "the wall itself deals no damage");
    assert!((p.pos.x - 0.52).abs() < 0.01 && p.facing(glam::Vec2::X).x < -0.99);
    assert_eq!(f.broken, 1);
    assert_eq!(f.thud.unwrap().prop, Some(0));
    // The clip leads away from the wall and ends on the back. Its clock
    // reaches pose 57 on tick 36 at double speed from pose 15.
    for _ in 1..36 {
        f.tick(&Input::default());
    }
    assert_eq!(f.players[1].motion(f.book(1)), (0x8321, 56, true));
    assert!(f.players[1].pos.x < 0.52 - 0.3);
    f.next_round();
    assert_eq!((f.broken, f.thud), (1, None), "props stay broken in the next round");
}

#[test]
fn a_tough_object_gets_cracks_first() {
    use crate::book::{BACK, WallExit};
    let exit = WallExit { first: 1, last: 37, side: BACK, again: false, to: 9 };
    let mut f = cornered(0x8140, vec![exit], slump());
    Arc::get_mut(&mut f.data).unwrap().props[0][0].tough = true;
    let start = f.players.map(|p| p.pos);
    for want in [(1, 0), (1, 1), (1, 1)] {
        f.phase = Phase::Play;
        for (p, at) in f.players.iter_mut().zip(start) {
            p.pos = at;
        }
        for t in 0..200 {
            f.tick(&pads(u16::from(t == 0), 0));
            if f.players[1].stuck.is_some() {
                break;
            }
        }
        assert!(f.players[1].stuck.is_some());
        assert_eq!((f.cracked, f.broken), want);
        f.next_round();
        assert_eq!((f.cracked, f.broken), want, "in the next round");
    }
}

#[test]
fn an_edge_of_the_ring_without_a_wall_has_no_wall_hit() {
    use crate::book::{BACK, WallExit};
    for (wall, hit) in [([0.9, -4., 0.9, 4.], true), ([0.9, 3., 0.9, 4.], false), ([2.5, -4., 2.5, 4.], false)] {
        let exit = WallExit { first: 1, last: 37, side: BACK, again: false, to: 9 };
        let mut f = cornered(0x8140, vec![exit], slump());
        Arc::get_mut(&mut f.data).unwrap().solid = vec![vec![wall]];
        let mut stuck = false;
        for t in 0..200 {
            f.tick(&pads(u16::from(t == 0), 0));
            stuck |= f.players[1].stuck.is_some();
            assert!(f.players[1].pos.x < 0.54, "the edge still holds the fighters");
        }
        assert_eq!((stuck, f.thud.is_some(), f.broken), (hit, hit, u32::from(hit)));
    }
}

#[test]
fn borrowed_arenas_follow_the_first_disc_and_are_never_locked() {
    let mut data = menu_catalog(false);
    assert_eq!(data.next_stage(17, 1), 0);
    data.stages.extend((0..13).map(|_| Stage { game: Some("Tekken 4".into()), ..Default::default() }));
    data.locked = true;
    assert_eq!((data.next_stage(13, 1), data.next_stage(18, 1), data.next_stage(30, 1)), (18, 19, 0));
    assert_eq!((data.next_stage(0, -1), data.next_stage(18, -1)), (30, 13));
}

#[test]
fn wall_hits_follow_the_window_side_and_combo_rules() {
    use crate::book::{BACK, FRONT, WallExit};
    let hit = |exit: WallExit, walled: bool| {
        let mut f = cornered(0x8140, vec![exit], slump());
        for t in 0..60 {
            if walled {
                f.players[1].mark_walled();
            }
            f.tick(&pads(u16::from(t == 0), 0));
            if f.players[1].stuck.is_some() {
                return true;
            }
        }
        false
    };
    let exit = WallExit { first: 1, last: 37, side: BACK, again: false, to: 9 };
    assert!(hit(exit, false));
    assert!(!hit(WallExit { side: FRONT, ..exit }, false));
    assert!(!hit(WallExit { first: 60, last: 70, ..exit }, false), "the stagger ends before the window");
    assert!(!hit(exit, true), "one wall hit per combo");
    assert!(hit(WallExit { again: true, ..exit }, true));
}

#[test]
fn a_high_body_sticks_to_the_wall_then_falls() {
    use crate::book::{BACK, Cling, WallExit};
    let rates = [(0, 655), (5, 2048), (0, 0), (0, 0)];
    let cling = Some(Cling { motion: 0x8305, rates, hold: 32, rise: 500 });
    let exit = WallExit { first: 1, last: 37, side: BACK, again: false, to: 9 };
    let mut f = cornered(0x8140, vec![exit], crate::book::Splat { cling, ..slump() });
    let (mut held, mut fall) = (0, vec![]);
    for t in 0..200 {
        f.tick(&pads(u16::from(t == 0), 0));
        let p = f.players[1];
        let Some(s) = p.stuck else { continue };
        if !s.clinging {
            break;
        }
        assert_eq!(p.motion(f.book(1)).0, 0x8305);
        if (p.raise() - 1.54).abs() < 0.001 { held += 1 } else { fall.push(p.raise()) }
    }
    assert_eq!(held, 32);
    // 6 mm per tick squared from half a metre: 3 n (n + 1) mm.
    assert_eq!(fall.len(), 12);
    assert!((fall[0] - 1.534).abs() < 0.001 && (fall[11] - (1.54 - 0.468)).abs() < 0.001);
    assert_eq!(f.players[1].action, Action::Stun(0x8321, 44, true));
    assert_eq!(f.players[1].raise(), 0.);
}

#[test]
fn a_press_in_the_window_rolls_off_the_wall() {
    use crate::book::{BACK, WallExit};
    for (press, rolls) in [(10, false), (26, true)] {
        let exit = WallExit { first: 1, last: 37, side: BACK, again: false, to: 9 };
        let mut f = cornered(0x8140, vec![exit], slump());
        for t in 0..60 {
            f.tick(&pads(u16::from(t == 0), 0));
            if f.players[1].stuck.is_some() {
                break;
            }
        }
        for frame in 2..=31 {
            f.tick(&pads(0, u16::from(frame == press)));
        }
        assert_eq!(matches!(f.players[1].action, Action::Roll(_)), rolls, "press at {press}");
    }
}

#[test]
fn disc_wall_hits_work_for_every_fighter_and_arena() -> Result<()> {
    use crate::book::{BACK, FRONT, LEFT_SIDE, RIGHT_SIDE};
    use glam::Vec2;
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let count: Vec<_> = data.props.iter().map(|p| p.iter().filter(|p| !p.floor).count()).collect();
    let floor: Vec<_> = data.props.iter().map(|p| p.iter().filter(|p| p.floor).count()).collect();
    println!("props {count:?}, in the floor {floor:?}");
    assert_eq!(data.props.len(), data.arenas.len());
    assert_eq!(count[..crate::ARENAS], [13, 7, 6, 0, 0, 0, 14, 0, 2, 5, 0, 14, 8, 4, 0, 0, 0, 0]);
    // The panels of the Cove, the frogs of the garden, the floor of the
    // Cathedral, and the lamps and the gratings of Acid Rain.
    let want = [0, 0, 0, 0, 0, 0, 4, 3, 4, 12, 0, 0, 0, 0, 0, 0, 0, 0];
    assert_eq!(floor[..crate::ARENAS], want);
    // The phone booths of Shinjuku and the pillars of the mall need two hits.
    if let [_, _, mall, _, street, _, _, parking, ..] = &data.props[crate::ARENAS..] {
        let tough = |props: &[crate::book::Prop]| props.iter().filter(|p| p.tough).count();
        assert_eq!([(tough(mall), mall.len()), (tough(street), street.len())], [(4, 6), (5, 5)]);
        assert_eq!(tough(parking), 4);
        assert!(street.iter().all(|p| p.fresh.len() == p.cracked.len() && !p.cracked.is_empty()));
        assert!(street.iter().all(|p| !p.chips.is_empty() && !p.pieces.is_empty()));
    }
    let mut kinds = std::collections::BTreeSet::new();
    for (i, book) in data.fighters.iter().enumerate() {
        assert!(book.exits.contains_key(&book.tumble), "fighter {i} has no juggle exits");
        for (id, s) in &book.splats {
            let clip = &book.reactions[&s.motion];
            assert!(s.frames >= 20 && s.frames <= 120, "fighter {i} move {id}: {s:?}");
            assert!(clip.travel.len() >= usize::from(s.frames) || clip.travel.len() >= 20);
            if let Some((first, at)) = s.tech {
                assert!(first < at && at < s.frames, "{s:?}");
            }
            kinds.insert((s.side, s.motion, s.frames, s.tech, s.cling.map(|c| (c.motion, c.hold, c.rise)), s.prone));
        }
    }
    for k in &kinds {
        println!("{k:x?}");
    }
    let (mut hits, mut open, mut broken) = (0, 0, vec![0_u32; data.arenas.len()]);
    for (arena, walls) in data.arenas.iter().enumerate().filter(|(_, w)| !w.is_empty()) {
        for (n, w) in walls.iter().enumerate() {
            let (a, b, normal) = (Vec2::from(w.a), Vec2::from(w.b), Vec2::from(w.normal));
            for (k, side) in [BACK, FRONT, LEFT_SIDE, RIGHT_SIDE].into_iter().enumerate() {
                let fighter = (n * 4 + k + arena) % 33;
                let mut f = Fight::new(Mode::Versus, [fighter, 0], data.clone(), arena);
                f.phase = Phase::Play;
                let facing = match side {
                    BACK => normal,
                    FRONT => -normal,
                    LEFT_SIDE => normal.perp(),
                    _ => -normal.perp(),
                };
                let at = a.lerp(b, 0.5) + normal * 0.3;
                f.players[0].pos = at + normal * 1.2;
                f.players[1].pos = at;
                f.launch_for_test(facing);
                let mut worst = 0_f32;
                for _ in 0..200 {
                    f.tick(&Input::default());
                    for e in walls {
                        worst = worst.max(0.2799 - (f.players[1].pos - Vec2::from(e.a)).dot(Vec2::from(e.normal)));
                    }
                }
                let Some(t) = f.thud else {
                    // Only a borrowed ring has edges without scenery.
                    let bare =
                        arena >= crate::ARENAS && !crate::fight::walls::at_wall(a.lerp(b, 0.5), &data.solid[arena]);
                    assert!(bare && worst < 0.001, "no wall hit in arena {arena}, wall {n}, side {side}");
                    open += 1;
                    continue;
                };
                assert!(worst < 0.001 && t.point.distance(at) < 1.);
                assert!(!matches!(f.players[1].action, Action::Stun(..)), "still falling: {:?}", f.players[1].action);
                hits += 1;
                broken[arena] |= f.broken;
            }
        }
    }
    println!(
        "{hits} wall hits, {open} open edges, props reached {:?}",
        broken.iter().map(|b| b.count_ones()).collect::<Vec<_>>()
    );
    assert!(hits > 1000);
    Ok(())
}

#[path = "group_tests.rs"]
pub mod group;

#[test]
fn devil_fires_from_a_quiet_stand() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    // Only a pak with the Tekken Tag disc has this fighter.
    let fires = |b: &Book| b.techniques.iter().any(|t| t.input.to == 5209);
    let Some(devil) = data.fighters.iter().position(fires) else { return Ok(()) };
    for (pads, to, damage) in [(3_u16, 5208_u16, 40_u8), (12, 5209, 50)] {
        for gap in [0.6_f32, 1.5] {
            let mut f = Fight::new(Mode::Practice, [devil, 16], data.clone(), 0);
            f.players[0].pos = glam::Vec2::new(-gap, 0.);
            f.players[1].pos = glam::Vec2::new(gap, 0.);
            for _ in 0..20 {
                f.tick(&Input::default());
            }
            let mut seen = false;
            // Practice fills the life up again after a hit.
            let mut life = LIFE;
            for n in 0..160 {
                let press = if n < 4 { pads } else { 0 };
                f.tick(&Input { pads: [press, 0, 0, 0], ..Default::default() });
                seen |= f.players[0].action == Action::Attack(to);
                life = life.min(f.players[1].hp);
            }
            eprintln!("{to} from {:.1} m: started {seen}, life left {life}", gap * 2.);
            assert!(seen, "{to} does not start");
            assert_eq!(data.fighters[devil].strikes[&to].damage, damage);
            assert_eq!(life, LIFE - damage, "{to} misses at {gap}");
        }
    }
    Ok(())
}

#[test]
fn a_round_on_the_floor() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    // Only a pak with the Tekken 3 disc has this fighter.
    let lies = |b: &Book| b.alternate.as_ref().is_some_and(|s| s.lies);
    let Some(id) = data.fighters.iter().position(lies) else { return Ok(()) };
    let floor = data.fighters[id].alternate.as_ref().unwrap().stand;
    let start = || {
        let mut f = Fight::new(Mode::Versus, [10, id], data.clone(), 0);
        f.phase = Phase::Play;
        f.players[0].pos = glam::Vec2::new(-0.5, 0.);
        f.players[1].pos = glam::Vec2::new(0.5, 0.);
        f
    };
    let slot = |f: &Fight| f.players[1].slot(&data.fighters[id]);
    let mut f = start();
    for _ in 0..200 {
        f.tick(&pads(0, 0));
        assert_eq!(slot(&f), floor, "does not stay down");
    }
    // Up and forward both end on the feet. Side two faces left.
    for pad in [button::UP, button::LEFT] {
        let mut f = start();
        for n in 0..90 {
            f.tick(&pads(0, if n < 30 { pad } else { 0 }));
        }
        assert_eq!(slot(&f), data.fighters[id].stand, "pad {pad} does not get up");
    }
    // A jab passes over him, and so does a throw. A low kick does not.
    for (pad, hits) in [(1, false), (5, false), (button::DOWN | 8, true)] {
        let mut f = start();
        for n in 0..70 {
            f.tick(&pads(if n < 3 { pad } else { 0 }, 0));
        }
        eprintln!("pad {pad:#x}: life {}", f.players[1].hp);
        assert_eq!(f.players[1].hp < LIFE, hits, "pad {pad:#x}");
    }
    // Each round begins there.
    let mut f = start();
    f.next_round();
    assert_eq!(slot(&f), floor);
    Ok(())
}

// Beams, fire, gas, mist and breath come from the buttons of the lists.
#[test]
fn the_flights_answer_to_their_buttons() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let mut seen = [0; crate::book::FLIGHTS.len()];
    for (id, b) in data.fighters.iter().enumerate().skip(FIGHTERS) {
        for (pad, mode) in [
            (3u16, Mode::Practice),
            (button::DOWN | 3, Mode::Practice),
            (button::LEFT | 8, Mode::Practice),
            // Only a round of VS begins on the floor.
            (1, Mode::Versus),
        ] {
            let mut f = Fight::new(mode, [id, 10], data.clone(), 0);
            f.phase = Phase::Play;
            for n in 0..60 {
                f.tick(&pads(if n < 4 { pad } else { 0 }, 0));
                if let Action::Attack(a) = f.players[0].action {
                    seen[usize::from(b.strikes[&a].flight)] |= 1 << (id - FIGHTERS);
                }
            }
        }
    }
    eprintln!("{seen:?}");
    // They reach a standing opponent at the distance of a round's start.
    for (id, b) in data.fighters.iter().enumerate().skip(FIGHTERS) {
        if b.strikes.values().any(|s| matches!(s.flight, 1 | 2 | 5)) {
            let mut f = Fight::new(Mode::Versus, [id, 10], data.clone(), 0);
            f.phase = Phase::Play;
            let mut life = LIFE;
            for n in 0..170 {
                f.tick(&pads(if n < 4 { 3 } else { 0 }, 0));
                life = life.min(f.players[1].hp);
            }
            eprintln!("{id}: life {life}");
            assert!(life < LIFE, "the flight of {id} misses");
        }
    }
    for (kind, name) in crate::book::FLIGHTS.iter().enumerate().skip(1) {
        let known = data.fighters.iter().any(|b| b.strikes.values().any(|s| usize::from(s.flight) == kind));
        assert_eq!(seen[kind] != 0, known, "{name}");
    }
    Ok(())
}

// A lesson of the command list, from its first tick to its last.
fn lesson(data: &Arc<Combat>, fighter: usize, row: usize) -> (Vec<u8>, bool, Vec<Action>) {
    let mut f = Fight::new(Mode::Practice, [fighter, 16], data.clone(), 0);
    f.paused = true;
    f.list = Some(row);
    f.tick(&key(Key::Start));
    let (mut targets, mut hit, mut actions) = (vec![], false, vec![]);
    for _ in 0..900 {
        hit |= f.tick(&Input::default()) == Event::Hit;
        if let Some(pair) = f.pair {
            targets.push(f.book(pair.attacker).throws[pair.hand].target);
        }
        if actions.last() != Some(&f.players[0].action) {
            actions.push(f.players[0].action);
        }
        if f.list.is_some() {
            break;
        }
    }
    targets.dedup();
    (targets, hit, actions)
}

// King and Craig Marduk take hold of opponents who crouch or lie down.
#[test]
fn throws_fit_the_posture_of_the_opponent() -> Result<()> {
    use crate::book::{CROUCHING, FLOOR};
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let mut counts = [0; 3];
    for fighter in [3, 8, 9, 11, 19] {
        for (row, c) in data.fighters[fighter].commands.iter().enumerate() {
            let (kind, fits): (usize, fn(u8) -> bool) = match c.demo().setup {
                2 if c.notation.contains("crouching") => (0, |t| t == CROUCHING),
                5 if c.notation.contains("on back") => (1, |t| (10..14).contains(&t)),
                6 => (2, |t| (14..=17).contains(&t)),
                _ => continue,
            };
            let (targets, _, _) = lesson(&data, fighter, row);
            assert!(targets.first().is_some_and(|&t| fits(t)), "{fighter}:{row} {:?} {targets:?}", c.notation);
            counts[kind] += 1;
        }
    }
    assert!(counts.iter().all(|&n| n > 0), "{counts:?}");
    let known = data.fighters.iter().flat_map(|b| &b.throws).filter(|t| FLOOR.contains(&t.target)).count();
    assert!(known >= 32, "{known} floor throws");
    Ok(())
}

// Devil Jin's laser and the fire of Jinpachi cross the distance of a round's start.
#[test]
fn lasers_and_fire_reach_the_opponent() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    for (fighter, kind) in [(29, crate::book::LASER), (32, crate::book::FIREBALL)] {
        let blows: Vec<u16> =
            data.fighters[fighter].strikes.iter().filter(|(_, m)| m.flight == kind).map(|(&id, _)| id).collect();
        assert!(!blows.is_empty(), "{fighter} has none");
        let hits = blows.iter().filter(|&&id| {
            let mut f = Fight::new(Mode::Practice, [fighter, 16], data.clone(), 0);
            f.phase = Phase::Play;
            f.players[0].action = Action::Attack(id);
            (0..160).any(|_| f.tick(&pads(0, 0)) == Event::Hit)
        });
        assert!(hits.count() > 0, "nothing hits for {fighter}");
    }
    Ok(())
}

// Drunken, animal and handstand stances, and attacks out of a sidestep.
#[test]
fn lessons_begin_in_their_stance() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let mut stances = 0;
    for (fighter, b) in data.fighters.iter().enumerate().take(FIGHTERS) {
        for (row, c) in b.commands.iter().enumerate().filter(|(_, c)| c.demo().start != 0) {
            let lies = matches!(c.demo().start, crate::book::ON_BACK | crate::book::FACE_DOWN);
            assert!(lies || b.states.contains_key(&c.demo().start), "{fighter}:{row} begins nowhere");
            stances += 1;
        }
        let side = b.sidestep.iter().flatten().all(|l| b.strikes.contains_key(&l.to));
        assert!(side, "{fighter} has a sidestep attack without a strike");
    }
    assert!(stances > 0);
    assert!(data.fighters.iter().take(FIGHTERS).any(|b| b.sidestep.iter().any(|l| !l.is_empty())));
    // Forward and up with a button on the same tick leaves the ground forward.
    let mut f = Fight::new(Mode::Practice, [7, 16], data, 0);
    f.phase = Phase::Play;
    let start = f.players[0].pos.x;
    for n in 0..40 {
        f.tick(&pads(if n < 3 { button::UP | button::RIGHT | 4 } else { 0 }, 0));
    }
    assert!(f.players[0].pos.x - start > 0.5, "the jump kick stays in place");
    Ok(())
}

// Kicks from the floor, the tackle of a run and throws that lead to more.
#[test]
fn floor_kicks_tackles_and_throw_chains_come_from_the_disc() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let (mut kicks, mut chained, mut tackles) = (0, 0, 0);
    for (fighter, b) in data.fighters.iter().enumerate().take(FIGHTERS) {
        let known = b.floor.iter().flatten().flatten().chain(&b.run.links).all(|l| b.strikes.contains_key(&l.to));
        assert!(known, "{fighter} has an attack without a strike");
        kicks += usize::from(b.floor.iter().all(|side| !side[0].is_empty()));
        chained += b.throws.iter().map(|t| t.next.len()).sum::<usize>();
        tackles += usize::from(b.run.tackle.is_some());
        // Every chain comes out when it is entered in time.
        for (id, t) in b.throws.iter().enumerate().filter(|(_, t)| t.range > 0 && t.target == crate::book::STANDING) {
            for c in t.next.iter().filter(|c| c.directions == 0) {
                let mut f = Fight::new(Mode::Versus, [fighter, 16], data.clone(), 0);
                f.phase = Phase::Play;
                f.players[0].pos.x = -0.51;
                f.players[1].pos.x = 0.51;
                f.players[0].action = Action::Grab(id);
                let mut reached = false;
                for _ in 0..1200 {
                    let at = f.pair.filter(|p| p.hand == id).and_then(|p| (p.frame + 1).checked_sub(c.first.max(2)));
                    let key = at.filter(|n| n % 5 == 0).and_then(|n| c.keys.get(usize::from(n / 5)));
                    f.tick(&pads(key.copied().unwrap_or(0), 0));
                    reached |= f.pair.is_some_and(|p| p.hand == usize::from(c.to));
                }
                assert!(reached, "{fighter}: throw {id} does not lead to {}", c.to);
                assert!(f.pair.is_none(), "{fighter}: throw {id} never ends");
            }
        }
    }
    println!("{kicks} with floor kicks, {chained} chains, {tackles} tackles");
    assert!(kicks >= 30 && chained > 100 && tackles >= 30, "{kicks} {chained} {tackles}");
    Ok(())
}

// The short hop of every fighter, its attacks, and stances that strike with
// a direction alone.
#[test]
fn a_short_hop_has_attacks_of_its_own() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    for (fighter, b) in data.fighters.iter().enumerate().take(FIGHTERS) {
        assert!(b.jump.iter().all(|links| !links.is_empty()), "{fighter} has no attacks in the air");
        assert!(b.jump.iter().flatten().all(|l| b.strikes.contains_key(&l.to)), "{fighter}: no strike in the air");
        // Held, the jump takes 46 ticks; let go at once, 35.
        for (held, length) in [(12, 46), (4, 39)] {
            let mut f = Fight::new(Mode::Practice, [fighter, 16], data.clone(), 0);
            f.phase = Phase::Play;
            f.players[1].pos.x = 4.;
            let landed = (0..80).position(|n| {
                f.tick(&pads(if n < held { button::UP | button::RIGHT } else { 0 }, 0));
                n > held && f.players[0].action == Action::Idle
            });
            let landed = landed.unwrap_or(usize::MAX);
            assert!(landed.abs_diff(length) <= 3, "{fighter}: held {held}, lands after {landed}");
        }
        let mut f = Fight::new(Mode::Practice, [fighter, 16], data.clone(), 0);
        f.phase = Phase::Play;
        f.players[1].pos.x = 4.;
        let start = f.players[0].pos.x;
        let mut struck = false;
        for n in 0..60 {
            let pad = match n {
                0..4 => button::UP | button::RIGHT,
                16..20 => 1,
                _ => 0,
            };
            f.tick(&pads(pad, 0));
            struck |= matches!(f.players[0].action, Action::Attack(id) if b.jump[3].iter().any(|l| l.to == id));
        }
        assert!(struck && f.players[0].pos.x - start > 0.4, "{fighter} does not strike out of the hop");
    }
    let alone = |b: &crate::book::Book| b.states.values().flat_map(|s| &s.attacks).filter(|l| l.buttons == 0).count();
    assert!(alone(&data.fighters[4]) >= 4, "the Flea does not jump");
    Ok(())
}

#[test]
fn lessons_on_the_floor_start_with_a_lying_body() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let mut seen = 0;
    for (fighter, b) in data.fighters.iter().enumerate().take(FIGHTERS) {
        for (row, prone) in b.commands.iter().enumerate().filter_map(|(row, c)| match c.demo().setup {
            5 => Some((row, false)),
            6 => Some((row, true)),
            _ => None,
        }) {
            let mut f = Fight::new(Mode::Practice, [fighter, 16], data.clone(), 0);
            f.phase = Phase::Play;
            f.list = Some(row);
            f.tick(&key(Key::Start));
            if f.playback.is_none() {
                continue;
            }
            let p = &f.players[1];
            assert!(matches!(p.action, Action::Ground(_)), "{fighter}:{row} does not lie down");
            assert!(p.frame >= 20, "{fighter}:{row} (prone {prone}) lies at frame {}", p.frame);
            seen += 1;
        }
    }
    assert!(seen > 40, "only {seen} lessons on the floor");
    Ok(())
}

#[test]
fn a_take_down_drives_into_a_close_opponent() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    // Marduk's rush with both arms.
    let marduk = &data.fighters[19].throws;
    let rush = marduk.iter().position(|t| t.command.input.to == 847).context("no take-down")?;
    for half in [0.4, 0.51, 0.7, 1.1, 1.4] {
        let mut f = Fight::new(Mode::Practice, [19, 20], data.clone(), 0);
        f.players[0].pos.x = -half;
        f.players[1].pos.x = half;
        f.players[0].action = Action::Grab(rush);
        let caught = (0..40).any(|_| {
            f.tick(&Input::default());
            f.pair.is_some()
        });
        assert!(caught, "it misses from {} m", 2. * half);
    }
    Ok(())
}

#[test]
fn the_matching_punch_breaks_a_basic_throw() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    for (fighter, b) in data.fighters.iter().enumerate().take(FIGHTERS) {
        // Left punch and kick give way to the left punch, the right pair to the right.
        for (buttons, answer) in [(5, 1), (10, 2)] {
            let hand = moves::Footwork::default().grab(b, buttons, 32).context("no basic throw")?;
            for key in 0..=2 {
                let mut f = Fight::new(Mode::Versus, [fighter, 10], data.clone(), 0);
                f.phase = Phase::Play;
                f.players[0].pos.x = -0.51;
                f.players[1].pos.x = 0.51;
                f.tick(&pads(buttons, 0));
                for _ in 0..b.throws[hand].first {
                    f.tick(&Input::default());
                }
                assert!(f.pair.is_some(), "{fighter} misses with {buttons}");
                f.tick(&pads(0, key));
                for _ in 0..600 {
                    if f.pair.is_none() {
                        break;
                    }
                    f.tick(&Input::default());
                }
                let whole = f.players[1].hp == LIFE;
                assert_eq!(whole, key == answer, "{fighter}: {buttons} against {key}");
            }
        }
    }
    Ok(())
}

// Every recording of every command list, on the real screen.
#[test]
fn every_command_plays_and_draws() -> Result<()> {
    use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let (next, played, drawn) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let work = || -> Result<Vec<String>> {
        let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(&path)?))?;
        sdk::set_handler(move |call| match call {
            Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
            Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
            Call::Scene(Some(s)) => {
                assert!(!s.meshes.is_empty() && s.eye.iter().chain(&s.target).all(|v| v.is_finite()));
                Some(vec![])
            }
            Call::MeshMove { vertices, .. } | Call::Mesh { vertices, .. } => {
                assert!(vertices.as_chunks::<4>().0.iter().all(|v| f32::from_le_bytes(*v).is_finite()));
                Some(vec![])
            }
            Call::Exit(e) | Call::Log(e) => panic!("{e}"),
            _ => Some(vec![]),
        });
        let mut app = Player::open()?;
        let mut wrong = vec![];
        loop {
            let id = next.fetch_add(1, Relaxed);
            let Some(book) = app.data.combat.fighters.get(id) else { return Ok(wrong) };
            for row in 0..book.commands.len() {
                app.session.picks = [Pick { id, costume: 0 }, Pick { id: 16, costume: 0 }];
                app.session.begin(&app.data, Mode::Practice, false);
                let f = app.session.game.as_mut().context("no fight")?;
                (f.paused, f.list) = (true, Some(row));
                app.session.tick(&app.data, &key(Key::Start));
                let mut ended = false;
                for t in 0..1500 {
                    app.session.tick(&app.data, &Input::default());
                    let f = app.session.game.as_ref().context("the fight is gone")?;
                    if let Some(p) = f.players.iter().find(|p| !p.pos.is_finite() || p.pos.length() > 40.) {
                        wrong.push(format!("{id}, {row}: a body at {} on tick {t}", p.pos));
                        break;
                    }
                    ended = f.list.is_some();
                    if ended {
                        break;
                    }
                    if t % 8 == 4 {
                        app.draw([1280., 720.]).with_context(|| format!("{id}, {row}, tick {t}"))?;
                        drawn.fetch_add(1, Relaxed);
                    }
                }
                if !ended {
                    wrong.push(format!("{id}, {row}: the recording does not end"));
                }
                played.fetch_add(1, Relaxed);
            }
        }
    };
    let wrong = std::thread::scope(|s| -> Result<Vec<String>> {
        let all: Vec<_> = (0..6).map(|_| s.spawn(work)).collect();
        Ok(all.into_iter().map(|t| t.join().unwrap()).collect::<Result<Vec<_>>>()?.concat())
    })?;
    eprintln!("{} commands, {} pictures", played.load(Relaxed), drawn.load(Relaxed));
    assert!(wrong.is_empty(), "{wrong:#?}");
    assert!(played.load(Relaxed) > 2900);
    Ok(())
}

#[test]
fn a_knockout_plays_the_end_of_the_song_in_borrowed_arenas() -> Result<()> {
    let Some(data) = view::tests::disc_catalog()? else { return Ok(()) };
    let songs = Rc::new(std::cell::RefCell::new(Vec::new()));
    let heard = songs.clone();
    sdk::set_handler(move |call| {
        if let Call::MusicFile(m) = call {
            heard.borrow_mut().push((m.path.to_owned(), m.looped));
        }
        Some(vec![])
    });
    let ends: Vec<_> = data.stages.iter().map(|s| s.finish.is_some()).collect();
    assert_eq!(ends.iter().filter(|e| **e).count(), 7, "{ends:?}");
    for (arena, stage) in data.stages.iter().enumerate().skip(ARENAS) {
        let fight = Fight::new(Mode::Versus, [16, 10], data.combat.clone(), arena);
        let mut s = Session { page: Page::Battle, arena, game: Some(fight), ..Session::default() };
        songs.borrow_mut().clear();
        for (phase, hp) in [
            (Phase::Play, [100, 100]),
            (Phase::Result(0), [0, 100]),
            (Phase::Result(90), [0, 100]),
            (Phase::Ready(60), [100, 100]),
            (Phase::Result(0), [0, 0]),
            (Phase::Result(0), [40, 100]),
        ] {
            let f = s.game.as_mut().unwrap();
            f.phase = phase;
            f.players[0].hp = hp[0];
            f.players[1].hp = hp[1];
            s.music(&data);
        }
        let song = |f: &Option<String>, looped| (format!("assets/{}", f.as_ref().unwrap()), looped);
        let mut want = vec![song(&stage.music, true)];
        if stage.finish.is_some() {
            want.extend([song(&stage.finish, false), song(&stage.music, true)]);
        }
        assert_eq!(*songs.borrow(), want, "{}", stage.name);
    }
    Ok(())
}

#[test]
fn a_held_pad_or_a_landed_blow_leads_on() {
    use crate::book::{COUNTER, GUARDED, HELD, HIT, Landing, Link, RELEASED, Strike};
    let link = |buttons, directions, first, last, to| Link { buttons, directions, first, last, switch: last, to };
    let way = |on, input| Landing { on, keep: false, input };
    let m = Strike {
        landings: vec![
            way(HIT | COUNTER, link(2, 0, 10, 12, 1)),
            way(COUNTER, link(0, 0, 10, 12, 2)),
            way(GUARDED, link(0, 0, 10, 12, 3)),
            way(HELD, link(0, 16, 5, 15, 4)),
            way(RELEASED, link(2, 0, 20, 20, 5)),
        ],
        ..Default::default()
    };
    let to = |t, on, held, key| moves::landing(&m, t, on, held, key).map(|(l, pressed)| (l.to, pressed));
    let right = Some(moves::Buffered::new(2, 2, 0));
    assert_eq!(to(10, HIT, (2, 32), right), Some((1, true)));
    assert_eq!(to(10, HIT, (2, 32), None), None);
    assert_eq!(to(10, HIT | COUNTER, (0, 32), None), Some((2, false)));
    assert_eq!(to(10, GUARDED, (0, 32), None), Some((3, false)));
    // The pad is read at the switch, not when the window opens.
    assert_eq!(to(14, 0, (0, 16), None), None);
    assert_eq!(to(15, 0, (0, 16), None), Some((4, false)));
    assert_eq!(to(15, 0, (0, 32), None), None);
    assert_eq!(to(20, 0, (2, 32), None), None);
    assert_eq!(to(20, 0, (1, 32), None), Some((5, false)));
}
#[test]
fn a_press_on_the_switch_tick_is_in_time() {
    use crate::book::Link;
    let link = |last, switch| Link { buttons: 1, directions: 0, first: 1, last, switch, to: 7 };
    let key = moves::Buffered::new(1, 1, 0);
    for (l, frame, taken) in [(link(10, 10), 10, true), (link(10, 10), 11, true), (link(10, 10), 12, false)] {
        assert_eq!(key.follow(&[l], frame).is_some(), taken);
    }
    // This one has switched long before.
    assert!(key.follow(&[link(10, 5)], 11).is_none());
}
// The moves that a demonstration has to pass through.
#[test]
fn stances_and_branches_reach_their_own_moves() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(std::io::BufReader::new(std::fs::File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    for (who, name, wanted) in [
        // Lei keeps walking drunk, and Xiaoyu keeps her Phoenix.
        (2, "Staggering Slide", vec![544]),
        (2, "Tiger Sip", vec![426]),
        (7, "Flower Garden", vec![600, 601]),
        // Up picks the fans, and both kicks end them.
        (7, "Ginger Snap", vec![514, 517]),
        // Held back at the right moment.
        (4, "Kamikaze Feint", vec![752]),
        (30, "Skull Smasher Feint", vec![434]),
        // Held on after the takeoff.
        (1, "Somersault Fake", vec![474, 565]),
        // The button is let go early.
        (29, "Infinite Power", vec![364, 366]),
    ] {
        let row = data.fighters[who].commands.iter().position(|c| c.name.trim() == name);
        let row = row.with_context(|| format!("no {name}"))?;
        let mut demo = Fight::new(Mode::Practice, [who, (who + 1) % 33], data.clone(), 0);
        demo.paused = true;
        demo.list = Some(row);
        demo.tick(&key(Key::Start));
        let mut seen = vec![];
        for _ in 0..600 {
            demo.tick(&Input::default());
            if let Action::Attack(id) = demo.players[0].action
                && seen.last() != Some(&id)
            {
                seen.push(id);
            }
        }
        assert!(wanted.iter().all(|id| seen.contains(id)), "{name}: {seen:?}");
        assert_eq!(crate::fight::judge(&data, who, row), "Button sequence mapped", "{name}");
    }
    Ok(())
}
// Jun, Unknown and Michelle have presses in their lists that nothing on the
// disc answers.
#[test]
fn commands_of_the_guests_play_to_the_end() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(std::io::BufReader::new(std::fs::File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let mut lost = vec![];
    for (who, book) in data.fighters.iter().enumerate().skip(33) {
        for (row, c) in book.commands.iter().enumerate() {
            if crate::fight::judge(&data, who, row) == "Partial input support" {
                lost.push(c.name.as_str());
            }
        }
    }
    assert!(lost.iter().all(|n| ["10 Hit Combo 2", "Slash Upper Bow & Arrow Kick"].contains(n)), "{lost:?}");
    assert!(lost.len() <= 3, "{lost:?}");
    Ok(())
}

// Heihachi's Demon Executioner asks for 1 and is played with 1+2.
#[test]
fn a_chord_presses_each_of_its_buttons() {
    use crate::{book::Link, moves::Buffered};
    let link = |buttons, to| Link { buttons, directions: 0, first: 1, last: 14, switch: 14, to };
    let to = |links: &[Link], pad, press| Buffered::new(pad, press, 0).follow(links, 9).map(|l| l.to);
    assert_eq!(to(&[link(1, 5)], 3, 3), Some(5));
    // The entry for the whole chord is the better one.
    assert_eq!(to(&[link(1, 5), link(3, 6)], 3, 3), Some(6));
    // A button that was already down starts nothing.
    assert_eq!(to(&[link(1, 5)], 3, 2), None);
    // One button is not a chord.
    assert_eq!(to(&[link(3, 6)], 1, 1), None);
}

// King's Hi-Jack Backbreaker waits for the tick after its window.
#[test]
fn a_press_lasts_until_a_switch_behind_the_window() {
    use crate::{book::Link, moves::Buffered};
    let link = |switch| [Link { buttons: 3, directions: 0, first: 1, last: 49, switch, to: 7 }];
    let to = |switch, frame| Buffered::new(3, 3, 0).follow(&link(switch), frame).map(|l| l.to);
    assert_eq!(to(50, 49), Some(7));
    assert_eq!(to(50, 50), Some(7));
    assert_eq!(to(50, 51), None);
    assert_eq!(to(20, 50), None);
}

// Law stops a punch with back and forward, and Jack winds his arm up with turns
// of the stick. Neither needs a button.
#[test]
fn a_motion_of_the_stick_changes_a_move() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let play = |who: usize, script: &[(u16, usize)]| {
        let mut f = Fight::new(Mode::Practice, [who, 0], data.clone(), 5);
        f.phase = Phase::Play;
        f.players[0].pos.x = -2.;
        f.players[1].pos.x = 2.;
        let mut seen = vec![];
        for (pad, ticks) in script.iter().chain(&[(0, 60)]) {
            for _ in 0..*ticks {
                f.tick(&pads(*pad, 0));
                if let Action::Attack(id) = f.players[0].action
                    && seen.last() != Some(&id)
                {
                    seen.push(id);
                }
            }
        }
        seen
    };
    let (back, forward) = (button::LEFT, button::RIGHT);
    let punches = play(1, &[(0, 5), (1, 3), (0, 4), (2, 3)]);
    assert!(punches.contains(&350) && !punches.contains(&356), "{punches:?}");
    let feint = play(1, &[(0, 5), (1, 3), (0, 4), (2, 3), (0, 4), (back, 4), (0, 3), (forward, 6)]);
    assert!(feint.contains(&356), "{feint:?}");
    // Forward has to begin during the move, and the motion has a time limit.
    let slow = play(1, &[(0, 5), (1, 3), (0, 4), (2, 3), (back, 3), (0, 70), (forward, 6)]);
    assert!(!slow.contains(&356), "{slow:?}");
    let down = button::DOWN;
    let wind = play(21, &[(0, 5), (back, 5), (back | down, 3), (down, 3), (down | forward, 3), (forward, 5)]);
    assert!(wind.contains(&495), "{wind:?}");
    Ok(())
}

// Lee kicks on for as long as the button is pressed during each kick. The
// fourth and the fifth kick strike with the toes, which reach like the foot.
#[test]
fn acid_storm_lands_all_six_kicks() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    let row = data.fighters[17].commands.iter().position(|c| c.name == "Acid Storm").unwrap();
    let mut f = Fight::new(Mode::Practice, [17, 18], data, 0);
    f.paused = true;
    f.list = Some(row);
    f.tick(&key(Key::Start));
    let mut kicks = vec![];
    for _ in 0..120 {
        if f.tick(&Input::default()) == Event::Hit
            && let Action::Attack(id) = f.players[0].action
        {
            kicks.push(id);
        }
    }
    assert_eq!(kicks, [373, 374, 375, 377, 379, 380]);
    Ok(())
}

// The disc stores how far apart the fighters of a demonstration begin. The
// first strikes of these land from there with an elbow, a fist near the
// floor, the head ball and the shin. The last one catches a landed body.
#[test]
fn demonstrations_land_from_their_distance() -> Result<()> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(()) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    let data: Arc<Combat> = Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?);
    for (fighter, name, strike) in [
        (26, "Heart Stopper", 354),
        (8, "Mao Esquerda", 397),
        (2, "Low Back Spin", 376),
        (12, "Double Hammer", 390),
        (8, "Wheel Kicks", 554),
        (20, "Roundhouse to Triple Spin Kick", 435),
    ] {
        let row = data.fighters[fighter].commands.iter().position(|c| c.name.starts_with(name));
        let row = row.unwrap_or_else(|| panic!("no {name}"));
        let mut f = Fight::new(Mode::Practice, [fighter, fighter + 1], data.clone(), 0);
        f.paused = true;
        f.list = Some(row);
        f.tick(&key(Key::Start));
        let hit =
            (0..200).any(|_| f.tick(&Input::default()) == Event::Hit && f.players[0].action == Action::Attack(strike));
        assert!(hit, "{name} misses");
    }
    Ok(())
}
