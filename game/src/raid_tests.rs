//! Tekken Force from the pak, played by a simple program.
use crate::{
    Catalog,
    fight::{
        Event,
        raid::{BOSS, HEROES, Raid, Scene},
    },
    online::{Kind, Link as Net, State},
    raid_bot::walker,
    tests::group::{setup, wire},
};

use kumite_sdk::{self as sdk, Call, Input};
use std::{fs::File, io::BufReader, time::Duration};

fn catalog() -> Option<Catalog> {
    let path = std::env::var_os("OK_T5_PAK")?;
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path).ok()?)).ok()?;
    sdk::set_handler(move |call| match call {
        Call::FileSize(name) => postcard::to_allocvec(&pak.size(name)?).ok(),
        Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
        Call::Exit(e) | Call::Log(e) => panic!("{e}"),
        _ => Some(vec![]),
    });
    let data = Catalog::load().expect("catalog");
    data.land.is_some().then_some(data)
}

fn play(r: &mut Raid, limit: u32, mut each: impl FnMut(&Raid)) -> u32 {
    let stage = r.stage;
    let mut paths = [const { None }; HEROES];
    for t in 0..limit {
        let mut input = Input::default();
        for i in 0..r.heroes {
            input.pads[i] =
                if r.scene == Scene::Play { walker(r, i, t, &mut paths[i]) } else { u16::from(t % 8 == 0) * 4 };
        }
        if r.scene == Scene::Play {
            for s in &mut r.seats[HEROES..=BOSS] {
                (s.player.hp, s.reserve) = (s.player.hp.min(25), 0);
            }
            for s in &mut r.seats[..HEROES] {
                (s.player.hp, s.reserve) = (200, 30);
            }
            r.rules.timer = r.rules.timer.max(1800);
        }
        let event = r.tick(&input);
        each(r);
        if r.stage != stage || event == Event::Continue || matches!(r.scene, Scene::Clear | Scene::Won) {
            return t;
        }
    }
    limit
}

// The bot fells a soldier with a few blows and cannot lose.
fn campaign(runs: std::ops::Range<u32>) {
    if catalog().is_none() {
        return;
    }
    let play_one = |n: u32| {
        let data = catalog().unwrap();
        let (stage, count) = (n as usize % 4, 1 + n as usize / 4 % HEROES);
        let heroes = &[10, 16, 26, 30][..count];
        let mut r = Raid::new(
            heroes,
            crate::mission::bosses(&data, n << 8),
            data.combat.clone(),
            data.land.clone().unwrap(),
            5000 + n * 1977,
        );
        r.enter(stage);
        let (mut all, mut tight) = (0, 0);
        let t = play(&mut r, 60 * 60 * 12, |r| {
            for s in r.seats.iter().filter(|s| s.present) {
                assert!(s.player.pos.is_finite() && s.floor.is_finite(), "a body is nowhere");
            }
            all += u32::from(r.scene == Scene::Play);
            tight += u32::from(r.scene == Scene::Play && r.lens.exit < 4.);
        });
        let place = r.seats[r.lead()].player.pos;
        println!(
            "run {n}: stage {} with {count}: {:?} after {} s, {} felled, lens behind a wall {}%, at {place:.1}, {} left, flags {:?}",
            stage + 1,
            r.scene,
            t / 60,
            r.rules.kills,
            tight * 100 / all.max(1),
            r.rules.living(),
            r.rules.flags
        );
        let done = matches!(r.scene, Scene::Clear | Scene::Won);
        if !done {
            println!("run {n} waits: {}", r.rules.waits(&r.field));
        }
        done
    };
    let next = std::sync::atomic::AtomicU32::new(runs.start);
    let failed: Vec<u32> = std::thread::scope(|s| {
        let work = || {
            let mut failed = vec![];
            loop {
                let n = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                if n >= runs.end {
                    return failed;
                }
                if !play_one(n) {
                    failed.push(n);
                }
            }
        };
        let workers: Vec<_> = (0..8).map(|_| s.spawn(work)).collect();
        workers.into_iter().flat_map(|w| w.join().unwrap()).collect()
    });
    assert!(failed.is_empty(), "runs without an end: {failed:?}");
}

#[test]
fn every_stage_can_be_finished_alone_and_together() {
    campaign(0..16);
}
#[test]
#[ignore = "takes minutes"]
fn many_more_campaigns() {
    let from = std::env::var("RUNS").ok().and_then(|v| v.parse().ok()).unwrap_or(32);
    let count = std::env::var("COUNT").ok().and_then(|v| v.parse().ok()).unwrap_or(96);
    campaign(from..from + count);
}

// How far a mortal player comes that only presses a few buttons.
#[test]
#[ignore = "a measurement"]
fn how_hard_the_stages_are() {
    if catalog().is_none() {
        return;
    }
    std::thread::scope(|s| {
        for n in 0..8usize {
            s.spawn(move || {
                let data = catalog().unwrap();
                let heroes = &[10, 16, 26, 30][..1 + n / 4 * 3];
                let mut r = Raid::new(
                    heroes,
                    crate::mission::bosses(&data, 0),
                    data.combat.clone(),
                    data.land.clone().unwrap(),
                    77,
                );
                r.enter(n % 4);
                let (mut lost, mut t) = (vec![], 0u32);
                let mut paths = [const { None }; HEROES];
                while t < 60 * 60 * 15 && !matches!(r.scene, Scene::Clear | Scene::Won) && lost.len() < 12 {
                    let mut input = Input::default();
                    for i in 0..r.heroes {
                        let play = r.scene == Scene::Play;
                        input.pads[i] =
                            if play { walker(&r, i, t, &mut paths[i]) } else { u16::from(t.is_multiple_of(8)) * 4 };
                    }
                    let before = r.scene;
                    r.tick(&input);
                    if matches!(r.scene, Scene::Continue) && before != r.scene {
                        lost.push((t / 60, r.rules.kills, r.rules.timer / 60));
                    }
                    t += 1;
                }
                println!(
                    "stage {} with {}: {:?} after {} s, lost at (s, kills, clock) {lost:?}",
                    n % 4 + 1,
                    r.heroes,
                    r.scene,
                    t / 60
                );
            });
        }
    });
}

// One device of an online game: the bot of its seat plays a real stage.
fn device(stage: usize, port: u16, seat: usize, guests: usize, lost: u32, ready: &std::sync::Barrier) -> Vec<u32> {
    let ticks = 3000u32;
    let data = catalog().unwrap();
    let land = data.land.clone().unwrap();
    wire(port, lost);
    ready.wait();
    let setup = setup(Kind::Force);
    let mut net = if seat == 0 {
        Net::host(setup, 7).unwrap()
    } else {
        std::thread::sleep(Duration::from_millis(40 * seat as u64));
        Net::join("host", setup.picks[0], setup, 7).unwrap()
    };
    let mut raid: Option<Raid> = None;
    let mut path = None;
    let mut hashes = vec![];
    for t in 0..ticks * 6 {
        std::thread::sleep(Duration::from_micros(1500));
        net.poll().unwrap();
        if net.state == State::Lobby && net.setup.human.iter().filter(|h| **h).count() == guests + 1 && t > 80 {
            net.start(99);
        }
        if net.state != State::Playing {
            continue;
        }
        let r = raid.get_or_insert_with(|| {
            let mut r = Raid::new(
                &[10, 16, 26, 30][..=guests],
                crate::mission::bosses(&data, net.setup.seed),
                data.combat.clone(),
                land.clone(),
                net.setup.seed,
            );
            r.enter(stage);
            r
        });
        // Players stand in the order of their seats here.
        let play = r.scene == Scene::Play;
        net.press(if play { walker(r, net.seat, r.clock, &mut path) } else { u16::from(t.is_multiple_of(8)) * 4 });
        for _ in 0..if net.behind() { 2 } else { 1 } {
            let Some(pads) = net.next(|| r.hash()) else { break };
            r.tick(&Input { pads, ..Input::default() });
            hashes.push(r.hash());
        }
        if hashes.len() as u32 >= ticks {
            for _ in 0..150 {
                std::thread::sleep(Duration::from_millis(2));
                if net.poll().is_err() {
                    break;
                }
            }
            println!("seat {seat}: {} felled, score {}", r.rules.kills, r.rules.score);
            return hashes;
        }
    }
    panic!("seat {seat} stopped at {} in state {:?}", hashes.len(), net.state)
}

#[test]
fn devices_stay_together_in_tekken_force() {
    if catalog().is_none() {
        return;
    }
    for (stage, port, guests, lost) in [(0, 47_721, 1, 0), (1, 47_722, 3, 7), (3, 47_723, 2, 5)] {
        let ready = std::sync::Barrier::new(guests + 1);
        let runs: Vec<_> = std::thread::scope(|s| {
            let ready = &ready;
            let seats = (0..=guests).map(|seat| s.spawn(move || device(stage, port, seat, guests, lost, ready)));
            seats.collect::<Vec<_>>().into_iter().map(|t| t.join().unwrap()).collect()
        });
        for run in &runs {
            let same = run.iter().zip(&runs[0]).position(|(a, b)| a != b);
            assert_eq!(same, None, "stage {} with {guests} guests drifts apart", stage + 1);
        }
    }
}

// A guest for the real game on the same device, which hosts Tekken Force.
#[test]
#[ignore = "needs the game as host"]
fn join_the_game() {
    let data = catalog().unwrap();
    let build = crate::party::build(&data);
    let land = data.land.clone().unwrap();
    wire(47_650, 0);
    let mine = crate::Pick { id: 16, costume: 0 };
    let mut net = Net::join("host", mine, setup(Kind::Force), build).unwrap();
    let mut raid: Option<Raid> = None;
    let mut path = None;
    let seconds: u64 = std::env::var("SECONDS_TO_PLAY").ok().and_then(|v| v.parse().ok()).unwrap_or(60);
    let began = std::time::Instant::now();
    let mut n = 0u32;
    while began.elapsed().as_secs() < seconds {
        std::thread::sleep(Duration::from_micros(16_600));
        net.poll().unwrap();
        if net.state != State::Playing {
            continue;
        }
        let r = raid.get_or_insert_with(|| {
            let s = &net.setup;
            let heroes: Vec<_> = (0..HEROES).filter(|&i| s.human[i]).map(|i| s.picks[i].id).collect();
            println!("starts with {heroes:?}, delay {}", s.delay);
            let bosses = crate::mission::bosses(&data, s.seed);
            let mut r = Raid::new(&heroes, bosses, data.combat.clone(), land.clone(), s.seed);
            r.online = true;
            r.f.difficulty = 1;
            r.enter(0);
            r
        });
        net.press(if r.scene == Scene::Play { walker(r, 1, r.clock, &mut path) } else { 0 });
        for _ in 0..if net.behind() { 2 } else { 1 } {
            let Some(pads) = net.next(|| r.hash()) else { break };
            r.tick(&Input { pads, ..Input::default() });
            n += 1;
            if n.is_multiple_of(600) {
                println!(
                    "tick {n}: {:?}, {} felled, lives {} {}",
                    r.scene,
                    r.rules.kills,
                    r.seats[0].life(),
                    r.seats[1].life()
                );
            }
        }
    }
    assert!(n > 0, "the match never began");
}

#[test]
fn the_right_bosses_wait() {
    let Some(data) = catalog() else { return };
    let names: Vec<_> = data.roster.iter().map(|p| p.name.as_str()).collect();
    println!("{names:?}");
    for seed in 0..200u32 {
        let ids = crate::mission::bosses(&data, seed << 8);
        let [first, second, third, last] = ids.map(|i| names[i].to_uppercase());
        assert!(second.starts_with("KUMA"), "{second}");
        assert!(third.starts_with("KAZUYA"), "{third}");
        assert!(last.starts_with("HEIHACHI"), "{last}");
        assert!(!["KUMA", "KAZUYA", "HEIHACHI", "JINPACHI"].iter().any(|n| first.starts_with(n)), "{first}");
    }
}
