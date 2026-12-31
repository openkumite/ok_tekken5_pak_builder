//! Fights between four and network play.
use super::*;
use crate::{
    fight::{
        Phase,
        melee::{Melee, Rule, SEATS},
    },
    online::{Address, Kind, Link as Net, Setup, State},
    within::Run,
};
use glam::Vec2;
use kumite_sdk::net;
use std::{net::UdpSocket, time::Duration};

fn four(rule: Rule) -> Melee {
    let mut m = Melee::new(rule, [0; 4], [false; 4], example(), 0);
    m.f.phase = Phase::Play;
    m
}
fn press(pads: [u16; 4]) -> Input {
    Input { pads, ..Default::default() }
}
// Seats 0 and 1 stand at arm's length. The other two are far away.
fn duel(rule: Rule) -> Melee {
    let mut m = four(rule);
    for (seat, x, z) in [(0, -0.52, 0.), (1, 0.52, 0.), (2, -3., 2.), (3, 3., 2.)] {
        m.seats[seat].player.pos = Vec2::new(x, z);
    }
    m
}

#[test]
fn only_enemies_take_hits() {
    // Seat 2 stands beside seat 1 at the same distance from seat 0.
    let hit = |rule| {
        let mut m = duel(rule);
        m.seats[1].player.pos = Vec2::new(3., -2.);
        m.seats[2].player.pos = Vec2::new(0.52, 0.);
        // Low kick: a standing fighter cannot guard it.
        for t in 0..30 {
            m.seats[0].foe = 2;
            m.tick(&press([if t == 0 { 4 | button::DOWN } else { 0 }, 0, 0, 0]));
        }
        m.seats[2].player.hp
    };
    assert_eq!(hit(Rule::Teams), LIFE);
    assert_eq!(hit(Rule::All), LIFE - 13);
}

#[test]
fn a_fighter_turns_to_the_closest_living_enemy() {
    let mut m = duel(Rule::Teams);
    m.seats[3].player.pos = Vec2::new(-0.52, 2.2);
    m.tick(&press([0; 4]));
    assert_eq!(m.seats[0].foe, 1);
    m.seats[1].player.hp = 0;
    m.tick(&press([0; 4]));
    m.tick(&press([0; 4]));
    assert_eq!(m.seats[0].foe, 3);
    assert_eq!(m.seats[2].foe, 3);
    assert_eq!(m.f.phase, Phase::Play, "one of the blue team still stands");
}

#[test]
fn the_last_team_takes_the_round_and_the_match() {
    for (rule, beaten, winner) in [(Rule::Teams, vec![1, 3], 0_usize), (Rule::All, vec![0, 1, 3], 2)] {
        let mut m = four(rule);
        for round in 1..=2_u8 {
            m.f.phase = Phase::Play;
            for &i in &beaten[1..] {
                m.seats[i].player.hp = 0;
            }
            assert_eq!(m.tick(&press([0; 4])), Event::None);
            m.seats[beaten[0]].player.hp = 0;
            assert_eq!(m.tick(&press([0; 4])), Event::Finish(winner));
            assert_eq!(m.wins[winner], round);
            assert_eq!(m.finished(), round == 2);
            for _ in 0..155 {
                m.tick(&press([0; 4]));
            }
        }
        assert_eq!(m.tick(&key(Key::Start)), Event::Continue);
    }
}

#[test]
fn everybody_enters_once_before_the_first_round() {
    let mut m = Melee::new(Rule::Teams, [0; 4], [false, true, true, true], example(), 0);
    let clip = |frames| Some(crate::arcade::Clip { frames, ..Default::default() });
    m.open([clip(30), clip(50), None, clip(40)]);
    let mut seen = [0; 4];
    // Only a new press skips, and not that of a computer.
    let pads = |t: u16| [if t < 10 || t == 40 { 1 } else { 0 }, t % 2, 0, 0];
    m.seats[0].previous_for_test(1);
    for t in 0..400 {
        let Some((i, _)) = m.entrance() else { break };
        seen[i] += 1;
        m.tick(&press(pads(t)));
    }
    assert_eq!(seen, [30, 11, 120, 40]);
    assert!(matches!(m.f.phase, Phase::Ready(_)));
    m.f.phase = Phase::Result(150);
    m.tick(&press([0; 4]));
    assert!(matches!(m.f.phase, Phase::Ready(_)), "the next round begins at once");
}

#[test]
fn the_group_camera_never_looks_past_the_floor_of_the_cathedral() -> Result<()> {
    let Some(data) = disc_combat()? else { return Ok(()) };
    let aspect = 20. / 9.;
    // Two at the window and two farther in.
    for (z, x) in [(-9.4, 0.), (-8.6, 1.), (-9., -3.)] {
        let mut m = Melee::new(Rule::Teams, [0, 1, 2, 3], [true; 4], data.clone(), 8);
        for (i, s) in m.seats.iter_mut().enumerate() {
            s.player.pos = Vec2::new(x + (i % 2) as f32 * 2., z + (i / 2) as f32 * 1.5);
        }
        m.lens.mid = Vec2::new(x + 1., z + 0.75);
        m.lens.right = -Vec2::X;
        let l = crate::view::group_lens(&m, aspect);
        assert!(l.eye.z < -11., "the camera is behind the window: {}", l.eye.z);
        let forward = (l.target - l.eye).normalize();
        let right = forward.cross(glam::Vec3::Y).normalize();
        let slope = (l.fov * 0.5).tan();
        for side in [-1., 0., 1.] {
            let v = forward - right.cross(forward) * slope + right * (slope * aspect * side);
            let at = l.eye - v * (l.eye.y / v.y);
            assert!(at.z > -10.08, "no floor at {at}");
        }
    }
    Ok(())
}

#[test]
fn the_last_two_opponents_get_the_camera_of_a_duel() -> Result<()> {
    let data = disc_combat()?.unwrap_or_else(example);
    let all = data.fighters.len();
    let arena = 9.min(data.arenas.len() - 1);
    let aspect = 20. / 9.;
    for (rule, fallen) in [(Rule::Teams, [0, 1]), (Rule::Teams, [2, 1]), (Rule::All, [0, 2])] {
        let mut m = Melee::new(rule, [0, 1, 2, 3].map(|i| i % all), [true; 4], data.clone(), arena);
        m.f.phase = Phase::Play;
        for _ in 0..60 {
            m.tick(&Input::default());
        }
        for i in fallen {
            assert!(m.duel.is_none(), "three are left");
            m.seats[i].player.hp = 0;
            m.tick(&Input::default());
        }
        let (mut last, mut full) = (None, 0);
        for t in 0..1200 {
            m.tick(&Input::default());
            if m.f.phase != Phase::Play {
                break;
            }
            let Some(d) = m.duel else { continue };
            assert!(d.seats.iter().all(|&i| m.alive(i)) && d.seats.iter().all(|i| !fallen.contains(i)));
            let lens = crate::view::group_lens(&m, aspect);
            for i in d.seats {
                let p = m.seats[i].player.pos;
                let [x, _] = lens.project(glam::Vec3::new(p.x, 1.2, p.y), aspect).context("behind the camera")?;
                assert!((0. ..1280.).contains(&x), "tick {t} seat {i} at {x}");
            }
            if d.age >= 60 && m.grips.is_empty() {
                full += 1;
                // The same distance and height as in VS Battle.
                let d = Vec2::new(lens.eye.x - lens.target.x, lens.eye.z - lens.target.z).length();
                assert!((lens.target.y - m.f.camera().1).abs() < 0.05 && d >= 4.09, "tick {t}: {d}");
            }
            let held = m.grips.is_empty();
            if let Some((old, free)) = last.replace((lens.eye, held))
                && free == held
            {
                assert!(lens.eye.distance(old) < 0.35, "jumps by {} at {t}", lens.eye.distance(old));
            }
        }
        assert!(full > 60, "{full}");
    }
    Ok(())
}

#[test]
fn every_winner_who_stands_celebrates_to_the_end() {
    for (rule, beaten, winners) in [(Rule::Teams, vec![1, 3], vec![0, 2]), (Rule::All, vec![0, 1, 3], vec![2])] {
        let mut m = duel(rule);
        // One of them lies on the floor and gets up for it.
        m.seats[2].player.action = Action::Ground(crate::fight::Landing::Hit(0x8140));
        for i in beaten {
            m.seats[i].player.hp = 0;
        }
        m.tick(&press([0; 4]));
        let mut last = [0; 4];
        for t in 0..150 {
            assert!(matches!(m.f.phase, Phase::Result(_)));
            m.tick(&press([0; 4]));
            for &i in winners.iter().filter(|_| (100..148).contains(&t)) {
                let p = &m.seats[i].player;
                assert_eq!(p.action, Action::Win, "seat {i} at {t}");
                assert!(p.frame > last[i], "seat {i} holds its pose at {t}");
                last[i] = p.frame;
            }
        }
    }
}

#[test]
fn the_clock_gives_the_round_to_the_healthier_side() {
    let mut m = four(Rule::Teams);
    m.seats[0].player.hp = 20;
    m.f.time = 1;
    assert_eq!(m.tick(&press([0; 4])), Event::Finish(1));
    let mut m = four(Rule::All);
    m.f.time = 1;
    assert_eq!(m.tick(&press([0; 4])), Event::None);
    assert!(matches!(m.f.phase, Phase::Result(_)) && m.wins == [0; 4], "equal life is a draw");
}

#[test]
fn a_guard_covers_the_front_only() {
    let hit = |foe: usize| {
        let mut m = duel(Rule::All);
        m.seats[2].player.pos = Vec2::new(1.56, 0.);
        for t in 0..14 {
            // Seat 1 watches seat 0 in front or seat 2 behind.
            m.seats[1].foe = foe;
            m.tick(&press([u16::from(t == 0), 0, 0, 0]));
        }
        m.seats[1].player.hp
    };
    assert_eq!(hit(0), LIFE);
    assert_eq!(hit(2), LIFE - 8);
}

pub fn setup(kind: Kind) -> Setup {
    let picks = [0; 4].map(|id| Pick { id, costume: 0 });
    Setup { kind, picks, human: [true, false, false, false], arena: 0, seed: 0, delay: 0 }
}

// Serve the network calls of this thread with a socket of its own. Every
// LOST-th packet disappears on the way out.
pub fn wire(port: u16, lost: u32) {
    let mut socket: Option<UdpSocket> = None;
    let mut peers = vec![];
    let mut count = 0;
    let mut guest = false;
    sdk::set_handler(move |call| match call {
        Call::NetOpen(meet) => {
            guest = matches!(meet, net::Meet::Join { .. });
            let s = UdpSocket::bind(("127.0.0.1", if guest { 0 } else { port })).ok()?;
            s.set_nonblocking(true).ok()?;
            peers = if guest { vec![std::net::SocketAddr::from(([127, 0, 0, 1], port))] } else { vec![] };
            socket = Some(s);
            postcard::to_allocvec(&Ok::<u64, String>(1)).ok()
        }
        Call::NetSend { peer, data, .. } => {
            count += 1;
            if lost == 0 || count % lost != 0 {
                let _ = socket.as_ref()?.send_to(data, peers.get(peer as usize)?);
            }
            Some(vec![])
        }
        Call::NetTake => {
            let mut out = vec![];
            let mut buf = [0; 4096];
            while let Ok((n, from)) = socket.as_ref()?.recv_from(&mut buf) {
                let known = peers.iter().position(|p| *p == from);
                if known.is_none() && guest {
                    continue;
                }
                let peer = known.unwrap_or_else(|| {
                    peers.push(from);
                    peers.len() - 1
                });
                out.push(net::Event::Got { peer: peer as u32, sure: false, data: buf[..n].to_vec() });
            }
            postcard::to_allocvec(&out).ok()
        }
        Call::NetClose => {
            socket = None;
            Some(vec![])
        }
        _ => Some(vec![]),
    });
}

enum Match {
    Melee(Box<Melee>),
    Within(Box<Run>),
}
impl Match {
    fn hash(&self) -> u32 {
        match self {
            Self::Melee(m) => m.hash(),
            Self::Within(r) => r.hash(),
        }
    }
    fn tick(&mut self, pads: [u16; 4]) {
        match self {
            Self::Melee(m) => drop(m.tick(&press(pads))),
            Self::Within(r) => r.step(pads),
        }
    }
}

// One computer of an online match: the ticks it played and all its hashes.
fn computer(
    kind: Kind,
    port: u16,
    seat: usize,
    guests: usize,
    lost: u32,
    ticks: u32,
    skew: u32,
) -> Result<Vec<u32>, String> {
    wire(port, lost);
    let setup = setup(kind);
    let mut net = if seat == 0 {
        Net::host(setup, 7)?
    } else {
        std::thread::sleep(Duration::from_millis(30 * seat as u64));
        Net::join("host", setup.picks[0], setup, 7)?
    };
    let mut m: Option<Match> = None;
    let mut hashes = vec![];
    let mut seed = 77 + seat as u32;
    for t in 0..ticks * 6 {
        std::thread::sleep(Duration::from_micros(1500));
        // This computer hangs for a while now and then.
        if skew > 0 && t % 400 == 399 {
            std::thread::sleep(Duration::from_millis(u64::from(skew)));
        }
        net.poll()?;
        if net.state == State::Lobby && net.setup.human.iter().filter(|h| **h).count() == guests + 1 && t > 80 {
            net.start(99);
        }
        if net.state != State::Playing {
            continue;
        }
        let m = m.get_or_insert_with(|| {
            if kind == Kind::Within {
                return Match::Within(Box::new(crate::within::tests::online(net.setup.human, net.seat)));
            }
            let mut m = Melee::new(Rule::All, [0; 4], net.setup.human.map(|h| !h), example(), 0);
            m.online = true;
            m.f.reseed(net.setup.seed);
            Match::Melee(Box::new(m))
        });
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        // Fights read the attack bits, Devil Within the directions as well.
        net.press(if kind == Kind::Within { (seed >> 14) as u16 | button::UP } else { (seed >> 20) as u16 & 0xff });
        for _ in 0..if net.behind() { 2 } else { 1 } {
            let Some(pads) = net.next(|| m.hash()) else { break };
            m.tick(pads);
            hashes.push(m.hash());
        }
        if hashes.len() as u32 >= ticks {
            // Let the others finish on repeats of the last packets.
            for _ in 0..150 {
                std::thread::sleep(Duration::from_millis(2));
                if net.poll().is_err() {
                    break;
                }
            }
            return Ok(hashes);
        }
    }
    Err(format!("seat {seat} stopped at {} in state {:?}", hashes.len(), net.state))
}

#[test]
fn computers_play_the_same_match_over_a_poor_network() {
    use Kind::{All, Within};
    for (kind, port, guests, lost, skew) in [
        (All, 47_711, 1, 0, 0),
        (All, 47_712, 1, 5, 0),
        (All, 47_713, 3, 7, 60),
        (Within, 47_717, 1, 5, 0),
        (Within, 47_718, 3, 7, 60),
    ] {
        let ticks = 900;
        let runs: Vec<_> = (0..=guests)
            .map(|seat| {
                let skew = if seat == 1 { skew } else { 0 };
                std::thread::spawn(move || computer(kind, port, seat, guests, lost, ticks, skew))
            })
            .collect();
        let runs: Vec<_> = runs.into_iter().map(|t| t.join().unwrap().unwrap()).collect();
        let n = runs.iter().map(Vec::len).min().unwrap();
        assert!(n >= ticks as usize);
        for run in &runs {
            assert!(run[..n] == runs[0][..n], "{guests} guests with {lost} drift apart");
        }
        let changing = runs[0][..n].iter().collect::<std::collections::BTreeSet<_>>().len();
        assert!(changing > n / 2);
    }
}

#[test]
fn different_versions_and_strangers_stay_out() {
    let port = 47_714;
    let host = std::thread::spawn(move || {
        wire(port, 0);
        let mut net = Net::host(setup(Kind::Duel), 7).unwrap();
        for _ in 0..200 {
            std::thread::sleep(Duration::from_millis(2));
            net.poll().unwrap();
        }
        net.setup.human
    });
    let noise = UdpSocket::bind("127.0.0.1:0").unwrap();
    std::thread::sleep(Duration::from_millis(40));
    noise.send_to(&[255; 300], ("127.0.0.1", port)).unwrap();
    wire(port, 0);
    let mut net = Net::join("host", Pick::default(), setup(Kind::Duel), 8).unwrap();
    let refused = (0..150).find_map(|_| {
        std::thread::sleep(Duration::from_millis(2));
        net.poll().err()
    });
    assert_eq!(refused.as_deref(), Some("THE HOST HAS ANOTHER VERSION"));
    assert_eq!(host.join().unwrap(), [true, false, false, false]);
}

#[test]
fn a_guest_with_an_unknown_fighter_gets_no_seat() {
    for (port, pick) in [(47_715, Pick { id: 33, costume: 0 }), (47_716, Pick { id: 2, costume: 900 })] {
        let host = std::thread::spawn(move || {
            wire(port, 0);
            let mut net = Net::host(setup(Kind::Duel), 7).unwrap();
            for _ in 0..150 {
                std::thread::sleep(Duration::from_millis(2));
                net.poll().unwrap();
            }
            net.setup.human
        });
        std::thread::sleep(Duration::from_millis(40));
        wire(port, 0);
        let mut net = Net::join("host", pick, setup(Kind::Duel), 7).unwrap();
        for _ in 0..100 {
            std::thread::sleep(Duration::from_millis(2));
            net.poll().unwrap();
        }
        assert_eq!(net.state, State::Calling);
        assert_eq!(host.join().unwrap(), [true, false, false, false]);
    }
}

#[test]
fn an_address_never_leaves_its_range() {
    let mut a = Address::default();
    assert_eq!(a.text(), "192.168.1.2:47650");
    for caret in 0..12 {
        a.caret = caret;
        for delta in [1, -1] {
            for _ in 0..11 {
                a.turn(delta);
                assert!(a.octets().iter().all(|o| *o < 256));
            }
        }
    }
    assert_eq!(Address::read(&a.digits).unwrap().octets(), a.octets());
    assert_eq!(Address::read(&[9; 12]), None);
    assert_eq!(Address::read(&[1; 5]), None);
}

fn disc_combat() -> Result<Option<Arc<Combat>>> {
    let Some(path) = std::env::var_os("OK_T5_PAK") else { return Ok(None) };
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(path)?))?;
    Ok(Some(Arc::new(postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?)))
}

#[test]
fn disc_fighters_finish_every_four_player_match() -> Result<()> {
    let Some(data) = disc_combat()? else { return Ok(()) };
    finish(data, 0..crate::ARENAS)
}

#[test]
fn the_group_camera_stays_near_a_borrowed_ring_and_shows_everybody() -> Result<()> {
    let Some(data) = disc_combat()? else { return Ok(()) };
    let aspect = 20. / 9.;
    for arena in crate::ARENAS..data.arenas.len() {
        let mut m = Melee::new(Rule::Teams, [0, 1, 2, 3], [true; 4], data.clone(), arena);
        let (mut last, mut widest, mut highest) = (None, 0_f32, 960_f32);
        let mut held = false;
        for t in 0..1500 {
            m.tick(&Input::default());
            let lens = crate::view::group_lens(&m, aspect);
            let eye = Vec2::new(lens.eye.x, lens.eye.z);
            widest = widest.max(lens.fov);
            // The near plane never leaves a gap below the floor.
            let forward = (lens.target - lens.eye).normalize();
            let up = forward.cross(glam::Vec3::Y).normalize().cross(forward);
            let edge = forward - up * (lens.fov * 0.5).tan();
            assert!(lens.eye.y + edge.y * lens.near > 0., "arena {arena} tick {t}: no floor below");
            if m.f.phase != Phase::Play {
                last = None;
                continue;
            }
            for (i, s) in m.seats.iter().enumerate().filter(|(i, _)| m.alive(*i)) {
                let p = s.player.pos;
                let [x, y] = lens.project(glam::Vec3::new(p.x, 1.85, p.y), aspect).context("behind the camera")?;
                assert!((-40. ..1320.).contains(&x), "arena {arena} tick {t} seat {i} at {x}");
                highest = highest.min(y);
            }
            // The last two fight as in a duel, where a throw has a closer
            // lens of its own. It cuts to that one and back.
            let throw = m.duel.is_some() && m.f.pair.is_some();
            if std::mem::replace(&mut held, throw) != throw {
                last = None;
            }
            if let Some((old, fov)) = last.replace((eye, lens.fov)) {
                assert!(eye.distance(old) < 0.6 && (lens.fov - fov).abs() < 0.12, "arena {arena} jumps at {t}");
            }
        }
        println!("{arena}: lens {widest}, highest head at {highest}");
        assert!(widest < 1.35 && highest > 0., "arena {arena}: {widest} {highest}");
    }
    Ok(())
}

#[test]
fn borrowed_arenas_finish_every_four_player_match() -> Result<()> {
    let Some(data) = disc_combat()? else { return Ok(()) };
    let all = data.arenas.len();
    if all == crate::ARENAS { Ok(()) } else { finish(data, crate::ARENAS..all) }
}

fn finish(data: Arc<Combat>, arenas: std::ops::Range<usize>) -> Result<()> {
    let (mut throws, mut walls, mut kos, mut longest) = (0, 0, 0, 0);
    for arena in arenas {
        for rule in [Rule::Teams, Rule::All] {
            let ids: [usize; SEATS] =
                std::array::from_fn(|i| (arena * 7 + i * 9 + usize::from(rule == Rule::All)) % 33);
            let mut runs = [0, 1].map(|_| Melee::new(rule, ids, [true; 4], data.clone(), arena));
            let mut n = 0;
            while !runs[0].finished() {
                n += 1;
                assert!(n < 60 * 60 * 9, "arena {arena} {rule:?} never ends: {:?}", runs[0].wins);
                for m in &mut runs {
                    m.tick(&press([0; 4]));
                }
                assert_eq!(runs[0].hash(), runs[1].hash(), "arena {arena} tick {n}");
                let m = &runs[0];
                throws += usize::from(m.grips.iter().any(|g| m.seats[g.attacker].player.frame == 3));
                walls += usize::from(m.f.thud.is_some_and(|t| t.tick == m.f.ticks));
                for (i, s) in m.seats.iter().enumerate() {
                    // The picture needs the clip of every reaction.
                    let source = &data.fighters[s.player.origin()];
                    let (slot, _, receiving) = s.player.motion(m.book(i));
                    if receiving && slot & 0xc000 == 0x4000 {
                        assert!(source.reactions.contains_key(&slot), "arena {arena} tick {n}: no clip {slot:x}");
                    }
                    if let Action::Ground(crate::fight::Landing::Throw(hand)) = s.player.action {
                        assert!(source.throws.get(hand).is_some_and(|t| !t.victim.is_empty()));
                    }
                    let p = s.player.pos;
                    assert!(p.is_finite() && p.length() < 30.);
                    for w in &data.arenas[arena] {
                        let gap = (p - Vec2::from(w.a)).dot(Vec2::from(w.normal));
                        assert!(
                            gap > 0.27,
                            "arena {arena} tick {n}: seat {i} is {gap} from a wall, {:?}",
                            s.player.action
                        );
                    }
                }
            }
            kos += runs[0].seats.iter().filter(|s| s.player.hp == 0).count();
            longest = longest.max(n);
        }
    }
    println!("{throws} throws, {walls} wall hits, {kos} fallen, longest {longest} ticks");
    // How many reach a wall is up to the matches: from one to eleven over
    // twelve sets of fighters.
    assert!(throws > 5 && walls > 0 && kos > 40);
    Ok(())
}

// Play against a running game: T5_BOT is the address of the host. Set
// OK_T5_PAK to the same pak and start this test by name.
#[test]
#[ignore = "needs a host on the network"]
fn bot_joins_a_running_host() -> Result<()> {
    let address = std::env::var("T5_BOT").context("T5_BOT is not set")?;
    let mut pak = kumite_pak::Pak::open(BufReader::new(File::open(std::env::var_os("OK_T5_PAK").context("no pak")?)?))?;
    let mut socket: Option<UdpSocket> = None;
    sdk::set_handler(move |call| match call {
        Call::FileSize(path) => postcard::to_allocvec(&pak.size(path)?).ok(),
        Call::FileRead { path, from, len } => pak.read_part(path, from, len).ok(),
        Call::NetOpen(net::Meet::Join { address }) => {
            let s = UdpSocket::bind("0.0.0.0:0").ok()?;
            s.connect(address).ok()?;
            s.set_nonblocking(true).ok()?;
            socket = Some(s);
            postcard::to_allocvec(&Ok::<u64, String>(1)).ok()
        }
        Call::NetSend { data, .. } => {
            let _ = socket.as_ref()?.send(data);
            Some(vec![])
        }
        Call::NetTake => {
            let (mut out, mut buf) = (vec![], [0; 4096]);
            while let Ok(n) = socket.as_ref()?.recv(&mut buf) {
                out.push(net::Event::Got { peer: 0, sure: false, data: buf[..n].to_vec() });
            }
            postcard::to_allocvec(&out).ok()
        }
        _ => Some(vec![]),
    });
    let data = Catalog::load()?;
    let mut g = Session::default();
    g.open_party(Page::Network);
    let digits: Vec<u8> = address
        .split('.')
        .flat_map(|o| format!("{:03}", o.parse::<u8>().unwrap()).into_bytes())
        .map(|b| b - b'0')
        .collect();
    g.party.address = Address::read(&digits).context("bad address")?;
    g.party.row = 3;
    g.party.picks[0] = Pick { id: 8, costume: 0 };
    g.tick(&data, &key(Key::Start));
    let (mut seed, mut page, mut stalls) = (5_u32, None, 0);
    let seconds: u64 = std::env::var("T5_BOT_SECONDS").ok().and_then(|s| s.parse().ok()).unwrap_or(60);
    let begin = std::time::Instant::now();
    let mut n = 0_u64;
    while begin.elapsed().as_secs() < seconds {
        n += 1;
        std::thread::sleep(Duration::from_micros(n * 16_667).saturating_sub(begin.elapsed()));
        if n.is_multiple_of(9) {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        }
        let pad =
            [button::LEFT, 1, button::LEFT | 2, 4, button::DOWN | 8, 0, 8, button::LEFT][(seed >> 20) as usize % 8];
        g.tick(&data, &Input { pads: [pad, 0, 0, 0], ..Default::default() });
        stalls += u32::from(
            g.party.link.as_ref().is_some_and(|l| l.state == State::Playing && l.frame > 60 && l.waiting > 0),
        );
        if page != Some(g.page) || !g.party.notice.is_empty() {
            page = Some(g.page);
            let link = g.party.link.as_ref().map(|l| (l.state, l.seat, l.frame, l.setup.kind, l.setup.delay));
            println!("{:>5.1} s {:?} {link:?} {}", begin.elapsed().as_secs_f32(), g.page, g.party.notice);
        }
        if g.party.link.is_none() {
            break;
        }
    }
    let frame = g.party.link.as_ref().map(|l| l.frame);
    println!("end: {:?} frame {frame:?}, {stalls} stalled ticks, {}", g.page, g.party.notice);
    Ok(())
}

#[test]
fn four_players_choose_on_the_pages_of_the_disc() -> Result<()> {
    use crate::lineup::Step;
    let Some(data) = crate::view::tests::disc_catalog()? else { return Ok(()) };
    let mut g = Session::default();
    let press = |seat, k| Input { keys: vec![(seat, k)], ..Default::default() };
    g.open_party(Page::Party);
    assert_eq!(g.party.lineup.step, Step::Mode);
    // Everyone for themselves, two of them players.
    g.tick(&data, &press(0, Key::Down));
    g.tick(&data, &press(0, Key::Right));
    assert_eq!(g.party.cpu, [false, false, true, true]);
    g.tick(&data, &press(0, Key::Start));
    assert_eq!((g.party.lineup.step, g.party.rule), (Step::Fighters, Rule::All));
    // The first player chooses for the seats without a pad, one by one.
    assert_eq!(g.party.lineup.turn(), Some(0));
    let old = g.party.picks[0];
    g.tick(&data, &press(0, Key::Right));
    assert_ne!(g.party.picks[0], old);
    g.tick(&data, &press(0, Key::Start));
    assert_eq!(g.party.lineup.turn(), Some(1));
    // Another pad takes its seat and moves a cursor of its own.
    g.tick(&data, &press(2, Key::Up));
    assert!(g.party.lineup.here[2] && !g.party.cpu[2]);
    let old = g.party.picks[2];
    g.tick(&data, &press(2, Key::Left));
    assert_ne!(g.party.picks[2], old);
    g.tick(&data, &press(0, Key::Start));
    assert_eq!(g.party.lineup.turn(), Some(3));
    // Back returns to the last choice of the first player alone.
    g.tick(&data, &press(0, Key::Back));
    assert_eq!(g.party.lineup.ready, [true, false, false, false]);
    g.tick(&data, &press(0, Key::Start));
    g.tick(&data, &press(0, Key::Start));
    assert_eq!(g.party.lineup.step, Step::Fighters, "seat three has not chosen");
    // The counter chooses for it.
    for _ in 0..30 * 60 + 1 {
        g.tick(&data, &Input::default());
    }
    assert_eq!(g.party.lineup.step, Step::Stage);
    let old = g.party.arena;
    g.tick(&data, &press(0, Key::Right));
    assert_ne!(g.party.arena, old);
    assert_eq!(g.stage_card(), Some(g.party.arena));
    g.tick(&data, &press(0, Key::Back));
    assert_eq!((g.party.lineup.step, g.party.lineup.turn()), (Step::Fighters, Some(3)));
    g.tick(&data, &press(0, Key::Start));
    g.tick(&data, &press(0, Key::Start));
    assert_eq!(g.party.lineup.step, Step::Versus);
    assert!(g.party.set(g.page));
    for _ in 0..crate::VS_TICKS + 1 {
        g.tick(&data, &Input::default());
    }
    assert_eq!(g.page, Page::Melee);
    let m = g.party.melee.as_ref().context("no match")?;
    assert_eq!(m.seats.iter().map(|s| s.cpu).collect::<Vec<_>>(), [false, false, false, true]);
    assert_eq!(std::array::from_fn(|i| m.seats[i].player.fighter), g.party.picks.map(|p| p.id));
    // A pad that leaves gives the seat to the computer.
    g.open_party(Page::Party);
    g.tick(&data, &press(0, Key::Start));
    g.tick(&data, &press(1, Key::Start));
    assert!(!g.party.cpu[1]);
    g.tick(&data, &press(1, Key::Back));
    assert!(g.party.cpu[1] && !g.party.lineup.here[1]);
    g.tick(&data, &press(0, Key::Back));
    assert_eq!(g.party.lineup.step, Step::Mode);
    g.tick(&data, &press(0, Key::Back));
    assert_eq!(g.page, Page::Menu);
    Ok(())
}

#[test]
fn an_entrance_never_cuts_the_fighter_open() -> Result<()> {
    let Some(data) = crate::view::tests::disc_catalog()? else { return Ok(()) };
    let mut view = crate::view::View::default();
    let mut g = crate::Session { page: crate::Page::Melee, ..Default::default() };
    g.party.picks = [0, 3, 12, 6].map(|id| crate::Pick { id, costume: 0 });
    g.party.cpu = [true; 4];
    // Where a wall can stand between the lens and the four.
    for arena in [0, 6, 22] {
        g.party.arena = arena;
        g.set_party(&data);
        let mut seen = [0; 4];
        for t in 0..4000 {
            let Some((i, _)) = g.party.melee.as_ref().and_then(Melee::entrance) else { break };
            if t % 30 == 0 {
                let s = view.draw(&data, &g, 16. / 9.)?;
                assert!(
                    s.clip[0] <= if arena < 18 { 0.05 } else { 0.25 },
                    "arena {arena}, fighter {i}: cut at {}",
                    s.clip[0]
                );
                seen[i] += 1;
            }
            g.party.melee.as_mut().unwrap().tick(&Input::default());
        }
        assert!(seen.iter().all(|&n| n > 0), "{seen:?}");
    }
    Ok(())
}

#[test]
fn the_floor_fills_the_picture_of_a_duel_at_every_borrowed_wall() -> Result<()> {
    let Some(data) = disc_combat()? else { return Ok(()) };
    let mut raised = 0;
    for arena in crate::ARENAS..data.arenas.len() {
        for wall in &data.arenas[arena] {
            for side in 0..12 {
                let mut m = Melee::new(Rule::Teams, [0, 1, 2, 3], [true; 4], data.clone(), arena);
                let across = Vec2::from_angle(side as f32 * std::f32::consts::TAU / 12.);
                for (i, s) in m.seats.iter_mut().enumerate() {
                    s.player.pos = Vec2::from(wall.a) * 0.8 + across * [-0.8, 0.8][usize::from(i > 1)];
                    s.player.hp = if i % 2 == 0 { s.player.hp } else { 0 };
                }
                for _ in 0..90 {
                    m.tick(&Input::default());
                }
                for aspect in [4. / 3., 20. / 9.] {
                    let l = crate::view::group_lens(&m, aspect);
                    let forward = (l.target - l.eye).normalize();
                    let up = forward.cross(glam::Vec3::Y).normalize().cross(forward);
                    let edge = forward - up * (l.fov * 0.5).tan();
                    raised += usize::from(l.near > 1.);
                    let depth = if edge.y < 0. { (l.eye.y - 0.22) / -edge.y } else { f32::INFINITY };
                    assert!(depth >= l.near, "arena {arena}: the floor at {depth} is cut at {}", l.near);
                }
            }
        }
    }
    assert!(raised > 100, "only {raised} lenses stood at a wall");
    Ok(())
}
