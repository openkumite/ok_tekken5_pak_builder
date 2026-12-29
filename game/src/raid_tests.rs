//! Tekken Force from the pak, played by a simple program.
use crate::terrain::Terrain;
use crate::{
    Catalog,
    fight::{
        Action, Event,
        raid::{BOSS, HEROES, Raid, Scene},
    },
};
use anyhow::Result;
use glam::Vec2;
use kumite_sdk::{self as sdk, Call, Input, button};
use std::{
    collections::{HashMap, VecDeque},
    fs::File,
    io::BufReader,
};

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

const GUARD: u16 = button::SHOULDERS[3];

// Walk to the opponent and hit it with a few buttons in turn.
fn walker(r: &Raid, i: usize, t: u32, paths: &mut Option<Path>) -> u16 {
    let s = &r.seats[i];
    if !s.alive() {
        return 0;
    }
    let side = r.toward(i).dot(r.right);
    let fore = if side < 0. { button::LEFT } else { button::RIGHT };
    let foe = &r.seats[s.foe];
    let gap = foe.player.pos.distance(s.player.pos);
    // Guard some of the attacks that are on their way.
    let threat = |k: usize| {
        let e = &r.seats[k];
        matches!(e.player.action, Action::Attack(_)) && e.alive() && e.player.pos.distance(s.player.pos) < 1.8
    };
    let busy = matches!(s.player.action, Action::Attack(_));
    if !busy && t / 64 % 3 != 0 && (HEROES..=BOSS).any(threat) {
        return GUARD;
    }
    if s.foe <= BOSS && gap < 1.5 {
        let strike = [1u16, 4, 8, 2, 1 | button::DOWN, 8][(t / 24) as usize % 6];
        return if t % 24 < 3 { strike } else { 0 };
    }
    if s.foe <= BOSS {
        // Two taps start a run.
        return if t % 90 == 1 || t % 90 == 3 { 0 } else { fore };
    }
    // Along the way around the walls. What can break is beaten.
    let to = Vec2::new(r.rules.look.x, r.rules.look.z) * 0.001;
    let way = paths.get_or_insert_with(|| Path::new(r, to));
    if way.to != to || t % 120 == 0 {
        *way = Path::new(r, to);
    }
    let dir = way.next(s.player.pos) - s.player.pos;
    let ahead = s.player.pos + dir.normalize_or(Vec2::X) * 0.9;
    if r.terrain.blocked(s.player.pos, ahead) {
        return if t % 30 < 3 {
            4
        } else if t % 30 > 26 {
            0
        } else {
            steer(r, dir)
        };
    }
    steer(r, dir)
}
fn steer(r: &Raid, dir: Vec2) -> u16 {
    let mut pad = 0;
    let (along, across) = (dir.dot(r.onward()), dir.dot(r.aside()));
    let size = dir.length() * 0.38;
    let ahead = r.onward().dot(r.right) > 0.;
    if along.abs() > size {
        pad |= if (along > 0.) == ahead { button::RIGHT } else { button::LEFT };
    }
    if across.abs() > size {
        pad |= if across > 0. { button::UP } else { button::DOWN };
    }
    pad
}

// Steps to a place over a grid of the floor.
struct Path {
    to: Vec2,
    steps: HashMap<(i32, i32), u32>,
}
const GRID: f32 = 0.4;
fn cell(p: Vec2) -> (i32, i32) {
    ((p.x / GRID).round() as i32, (p.y / GRID).round() as i32)
}
fn spot((x, y): (i32, i32)) -> Vec2 {
    Vec2::new(x as f32, y as f32) * GRID
}
impl Path {
    fn new(r: &Raid, to: Vec2) -> Self {
        let ground = &r.land.force.stages[r.stage];
        let mut t = Terrain::new(ground);
        t.follow(ground, &r.rules.stage, &r.rules);
        for b in ground.barriers.iter().filter(|b| r.rules.breakable(b.id)) {
            t.open(&b.walls);
        }
        let free = |c: (i32, i32)| t.height(spot(c)).is_some() && t.walk(spot(c), spot(c)).distance(spot(c)) < 0.02;
        let start = cell(to);
        // The target itself may be in a wall.
        let start = (-6..=6).flat_map(|x| (-6..=6).map(move |y| (start.0 + x, start.1 + y))).filter(|c| free(*c));
        let start = start.min_by(|a, b| spot(*a).distance(to).total_cmp(&spot(*b).distance(to)));
        let mut steps = HashMap::new();
        let mut queue = VecDeque::new();
        if let Some(c) = start {
            steps.insert(c, 0);
            queue.push_back(c);
        }
        while let Some(c) = queue.pop_front() {
            let n = steps[&c];
            for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                let next = (c.0 + dx, c.1 + dy);
                if n < 4000 && !steps.contains_key(&next) && free(next) && !t.blocked(spot(c), spot(next)) {
                    steps.insert(next, n + 1);
                    queue.push_back(next);
                }
            }
        }
        Self { to, steps }
    }
    fn next(&self, p: Vec2) -> Vec2 {
        let mut at = cell(p);
        let near = |c: (i32, i32)| (-2..=2).flat_map(move |x| (-2..=2).map(move |y| (c.0 + x, c.1 + y)));
        for _ in 0..2 {
            let best = near(at).filter_map(|c| Some((*self.steps.get(&c)?, c))).min();
            at = best.map_or(at, |b| b.1);
        }
        if self.steps.contains_key(&at) { spot(at) } else { self.to }
    }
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

#[test]
fn trace() {
    let Some(data) = catalog() else { return };
    let mut r = Raid::new(&[10], [3, 26, 14, 8], data.combat.clone(), data.land.clone().unwrap(), 7);
    r.enter(0);
    let mut n = 0;
    play(&mut r, 2400, false, |r| {
        for b in &r.blows {
            n += 1;
            let (a, v) = (&r.seats[b.attacker], &r.seats[b.victim]);
            println!(
                "{} {}->{} {:?} {:?}/{} gap {:.2} life {} victim {:?} lvl",
                r.clock,
                b.attacker,
                b.victim,
                b.damage,
                a.player.action,
                a.player.frame,
                a.player.pos.distance(v.player.pos),
                v.life(),
                v.player.action
            );
        }
        if r.clock % 15 == 0 && r.scene == Scene::Play && r.clock < 1400 {
            let s = &r.seats[0];
            println!(
                "   {} {:?}/{} foe {} gap {:.2} at {:.1} axis {:.2} right {:.2} turned {} foes {:?}",
                r.clock,
                s.player.action,
                s.player.frame,
                s.foe,
                s.player.pos.distance(r.seats[s.foe].player.pos),
                s.player.pos,
                r.toward(0),
                r.right,
                r.toward(0).dot(r.right) < 0.,
                (HEROES..=BOSS)
                    .filter(|&k| r.seats[k].alive())
                    .map(|k| (k, format!("{:?}", r.seats[k].player.action), r.seats[k].life()))
                    .collect::<Vec<_>>()
            );
        }
    });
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
