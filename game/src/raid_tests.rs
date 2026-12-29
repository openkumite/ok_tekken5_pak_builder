//! Tekken Force from the pak, played by a simple program.
use crate::{
    Catalog,
    fight::{
        Action, Event,
        raid::{BOSS, HEROES, Raid, Scene},
    },
    raid_bot::{Path, cell, walker},
};
use anyhow::Result;
use glam::Vec2;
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

fn play(r: &mut Raid, limit: u32, immortal: bool, mut each: impl FnMut(&Raid)) -> u32 {
    let stage = r.stage;
    let mut paths = [const { None }; HEROES];
    for t in 0..limit {
        let mut input = Input::default();
        for i in 0..r.heroes {
            input.pads[i] =
                if r.scene == Scene::Play { walker(r, i, t, &mut paths[i]) } else { u16::from(t % 8 == 0) * 4 };
        }
        if immortal && r.scene == Scene::Play {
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

// What stands around a place.
fn around(r: &Raid) {
    let p = r.seats[r.lead()].player.pos;
    let ground = &r.land.force.stages[r.stage];
    let path = Path::new(r, Vec2::new(r.rules.look.x, r.rules.look.z) * 0.001);
    println!("  path here {:?} of {}, flags {:?}", path.steps.get(&cell(p)), path.steps.len(), r.rules.flags);
    for s in r.seats[HEROES..=BOSS].iter().filter(|s| s.present) {
        println!(
            "  foe at {:.1} floor {:.1} life {} {:?}, lead {:?}",
            s.player.pos,
            s.floor,
            s.life(),
            s.player.action,
            r.terrain.lead(s.player.pos)
        );
    }
    for (i, w) in ground.walls.iter().enumerate() {
        let (a, b) = (Vec2::from(w.a), Vec2::from(w.b));
        let t = ((p - a).dot(b - a) / (b - a).length_squared().max(1e-6)).clamp(0., 1.);
        let d = (a + (b - a) * t).distance(p);
        if d < 1.5 {
            let door = r.rules.stage.objects.iter().zip(&r.rules.doors).find(|(o, _)| o.quads.contains(&i));
            let door =
                door.map(|(o, d)| (o.id, d.swing, r.rules.stands(o.id), r.rules.breakable(o.id), o.open.is_some()));
            let barrier = ground.barriers.iter().find(|b| b.walls.contains(&(i as u16))).map(|b| (b.id, b.locked));
            println!("  wall {i} {a:.1} {b:.1} at {d:.2} door {door:?} barrier {barrier:?}");
        }
    }
}

fn campaign(stage: usize, heroes: &[usize]) -> Result<()> {
    let Some(data) = catalog() else { return Ok(()) };
    let land = data.land.clone().unwrap();
    {
        {
            let mut r = Raid::new(heroes, [3, 26, 14, 8], data.combat.clone(), land.clone(), 7);
            r.enter(stage);
            let began = std::time::Instant::now();
            let (mut most, mut lost, mut low, mut off) = (0, 0, f32::MAX, 0);
            let mut kills = 0;
            let mut stuck = (r.seats[0].player.pos, 0, 0);
            let mut falls = 0;
            let t = play(&mut r, 60 * 60 * 8, true, |r| {
                most = most.max((HEROES..=BOSS).filter(|&k| r.seats[k].present).count());
                kills = kills.max(r.rules.kills);
                lost += u32::from(r.scene == Scene::Continue && r.clock == 1);
                for s in r.seats.iter().filter(|s| s.present) {
                    assert!(s.player.pos.is_finite(), "a body is nowhere");
                    low = low.min(s.floor);
                    off += u32::from(r.terrain.height(s.player.pos).is_none());
                    falls += u32::from(matches!(s.player.action, Action::Stun(_, _, true)) && s.player.frame == 1);
                }
                let p = r.seats[0].player.pos;
                stuck = if p.distance(stuck.0) > 0.5 || r.scene != Scene::Play {
                    (p, 0, stuck.2)
                } else {
                    (stuck.0, stuck.1 + 1, stuck.2.max(stuck.1))
                };
            });
            println!(
                "stage {} with {}: {:?} after {} s, {most} at once, {} felled, {lost} lost, {falls} falls, score {}, off floor {off}, still {} s, clock {}, {:.2} ms a tick, at {:?} look {:?} living {} boss {}",
                stage + 1,
                heroes.len(),
                r.scene,
                t / 60,
                kills,
                r.rules.score,
                stuck.2 / 60,
                r.rules.timer / 60,
                began.elapsed().as_secs_f64() * 1000. / f64::from(t.max(1)),
                r.seats[0].player.pos,
                r.rules.look,
                r.rules.living(),
                r.rules.boss
            );
            around(&r);
        }
    }
    Ok(())
}
#[test]
fn stage_1_alone() -> Result<()> {
    campaign(0, &[10])
}
#[test]
fn stage_1_with_four() -> Result<()> {
    campaign(0, &[10, 16, 26, 30])
}
#[test]
fn stage_2_alone() -> Result<()> {
    campaign(1, &[10])
}
#[test]
fn stage_2_with_four() -> Result<()> {
    campaign(1, &[10, 16, 26, 30])
}
#[test]
fn stage_3_alone() -> Result<()> {
    campaign(2, &[10])
}
#[test]
fn stage_3_with_four() -> Result<()> {
    campaign(2, &[10, 16, 26, 30])
}
#[test]
fn stage_4_alone() -> Result<()> {
    campaign(3, &[10])
}
#[test]
fn stage_4_with_four() -> Result<()> {
    campaign(3, &[10, 16, 26, 30])
}
