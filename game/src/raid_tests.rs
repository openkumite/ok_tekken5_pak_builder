//! Tekken Force from the pak, played by a simple program.
use crate::{
    Catalog,
    fight::{
        Event,
        raid::{BOSS, HEROES, Raid, Scene},
    },
    raid_bot::walker,
};

use kumite_sdk::{self as sdk, Call, Input};
use std::{fs::File, io::BufReader};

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
        let mut r = Raid::new(heroes, [3, 26, 14, 8], data.combat.clone(), data.land.clone().unwrap(), 5000 + n * 1977);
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
                let mut r = Raid::new(heroes, [3, 26, 14, 8], data.combat.clone(), data.land.clone().unwrap(), 77);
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
