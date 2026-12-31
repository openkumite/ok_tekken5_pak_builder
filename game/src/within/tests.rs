//! The rules of the campaign in a small room of our own.
use super::{
    solid::tests::block,
    stage::{Kind, Watch},
    vm::tests::{program, script},
    *,
};
use crate::book::{Blow, Clip, Foe, Point, Thing, Trick, Zone};
use glam::Mat4;

pub use super::body::Action;

fn thing(name: &str, at: Vec3, solid: Vec<[[f32; 3]; 3]>, values: &[(u16, u32)]) -> Thing {
    Thing {
        name: name.into(),
        at: Mat4::from_translation(at).to_cols_array(),
        solid,
        values: values.iter().copied().collect(),
        room: None,
        point: None,
    }
}

fn brawler(code: &str) -> Brawler {
    let clip =
        |ticks: u16, stride: i16| Clip { ticks, way: (1..=ticks as i16 / 6 + 1).map(|i| [0, i * stride]).collect() };
    let clips = [
        ("run", clip(36, 40)),
        ("stand", clip(60, 0)),
        ("walk", clip(36, 10)),
        ("punch", clip(30, 5)),
        ("kick", clip(36, 8)),
    ];
    let mut common = vec![String::from("stand"); 27];
    common[9] = "walk".into();
    common[11] = "run".into();
    common[12] = "run".into();
    let blow = |clip: &str, foot, next: Vec<u8>| Blow {
        clip: clip.into(),
        foot,
        damage: 40,
        first: 10,
        last: 14,
        cancel: 16,
        end: u16::MAX,
        next,
        ..Default::default()
    };
    Brawler {
        code: code.into(),
        common,
        blows: vec![Blow::default(), blow("punch", false, vec![2, 2]), blow("kick", true, vec![0, 0])],
        starts: vec![1, 2, 0, 2, 1, 2, 1, 2, 1, 2, 1, 2],
        tricks: vec![Trick { blow: 1, near: 0., far: 9., weights: vec![10] }],
        clips: clips.into_iter().map(|(n, c)| (n.to_string(), c)).collect(),
    }
}

/// A hall of 40 metres. A key in a statue opens the door in its middle wall.
/// Behind it wait two enemies, and a gate leads to a second hall.
pub fn example() -> (Rc<Data>, Area) {
    let mut solid = block([0., -1., 0.], [40., 0., 10.]);
    solid.extend(block([20., 0., 0.], [21., 5., 4.]));
    solid.extend(block([20., 0., 6.], [21., 5., 10.]));
    let halls = solid.len() as u32;
    // A shelf four metres up in the second hall, too high for one jump.
    solid.extend(block([112., 0., 0.], [120., 4., 10.]));
    solid.extend(block([100., -1., 0.], [120., 0., 10.]));
    let one = 1_f32.to_bits();
    let crate_box = || block([-0.5, 0., -0.5], [0.5, 1., 0.5]);
    let mut gate = thing("gim_lab_doorA_wap_p00_000009", Vec3::new(36., 0., 4.5), vec![], &[(0xbd, 90_f32.to_bits())]);
    gate.point = Some("point_two".into());
    let area = Area {
        ledges: vec![[[112., 4., 0.], [112., 4., 10.], [-1., 0., 0.]]],
        chambers: vec![("chamber1".into(), 0), ("chamber_b".into(), halls)],
        solid,
        fence: vec![],
        things: vec![
            thing("gim_lab_boxA_col_p00_000001", Vec3::new(5., 0., 8.), crate_box(), &[(0x1e2, 2164)]),
            thing("gim_lab_statue_keyA_p00_000002", Vec3::new(8., 0., 5.), crate_box(), &[(0x1e6, 100)]),
            thing(
                "gim_lab_doorA_key_p00_000003",
                Vec3::new(18.5, 0., 4.5),
                block([1.6, 0., -0.5], [2.4, 4., 1.5]),
                &[(0x1e6, 100), (0x1d6, 1)],
            ),
            thing("gim_lab_switchA_p00_000004", Vec3::new(12., 0., 2.), vec![], &[(0x1e6, 101)]),
            thing("gim_lab_boxD_mov_p00_000005", Vec3::new(9., 0., 2.), block([-1., 0., -1.], [1., 2., 1.]), &[]),
            thing(
                "gim_lab_floorA_fal_p00_000006",
                Vec3::new(3., 0.2, 2.),
                block([-1., -0.1, -1.], [1., 0., 1.]),
                &[(0x102, one), (0x1d2, one)],
            ),
            gate,
        ],
        zones: vec![Zone {
            name: "zone".into(),
            into: Mat4::from_translation(Vec3::new(-30., 0., -5.)).to_cols_array(),
            round: false,
        }],
        foes: (0..2)
            .map(|i| Foe {
                name: format!("chr_tk_standard1_lv1_00000{i}"),
                group: "guards".into(),
                pos: [30. + i as f32 * 2., 0., 5.],
                facing: [-1., 0.],
                values: [(0x3d, 100), (0x3c, 100), (0x3a, 0)].into_iter().collect(),
            })
            .collect(),
        points: vec![
            Point { name: "point_one".into(), chamber: "chamber_a".into(), pos: [2., 0., 5.], facing: [1., 0.] },
            Point { name: "point_two".into(), chamber: "chamber_b".into(), pos: [105., 0., 5.], facing: [1., 0.] },
        ],
        // Every tick: two of the guards may be active.
        script: script(&[program(b"RUN ", 0, b"guards\0", &[0x31, 0, 0x2b, 2, 8, 0x16, 2, 0x12, 0x2a, 0xf])], &[]),
    };
    let data = Data { fighters: vec![brawler("jin"), brawler("tk_standard1")], stages: vec![vec!["hall".into()]] };
    (Rc::new(data), area)
}

pub fn run(crew: [Crew; 4]) -> Run {
    let (data, area) = example();
    let mut run = Run::group(crew, data);
    let way = Way { room: None, chamber: None, pos: None, facing: Vec2::X };
    assert!(run.settle("hall", area, &way));
    run
}
/// The same for a network game.
pub fn online(human: [bool; 4], seat: usize) -> Run {
    let (data, area) = example();
    let mut run = Run::online(human, seat, data);
    let way = Way { room: None, chamber: None, pos: None, facing: Vec2::X };
    assert!(run.settle("hall", area, &way));
    run
}
fn put(run: &mut Run, x: f32, y: f32, z: f32, facing: Vec2) {
    let jin = &mut run.heroes[0].jin;
    *jin = Body::new(Vec3::new(x, y, z), facing, jin.hp, false);
    run.heroes[0].camera = facing;
    run.heroes[0].heading = facing;
}
fn hold(run: &mut Run, pad: u16, ticks: usize) {
    for _ in 0..ticks {
        run.play([pad, 0, 0, 0]);
    }
}
fn mode(run: &Run, name: &str) -> i32 {
    run.place.as_ref().unwrap().pieces.iter().find(|p| p.name.contains(name)).unwrap().mode
}
fn shift(run: &Run, name: &str) -> Vec3 {
    run.place.as_ref().unwrap().pieces.iter().find(|p| p.name.contains(name)).unwrap().shift
}

#[test]
fn a_statue_gives_the_key_of_the_door() {
    let mut r = run(ALONE);
    // The door is shut: he stops in front of it.
    put(&mut r, 17., 0., 5., Vec2::X);
    hold(&mut r, button::UP, 120);
    assert!(r.heroes[0].jin.pos.x < 20.2, "{}", r.heroes[0].jin.pos);
    put(&mut r, 6.6, 0., 5., Vec2::X);
    hold(&mut r, PUNCH, 30);
    assert_eq!(mode(&r, "statue"), 3);
    assert_eq!(r.globals.get(&100), Some(&1));
    // Nobody behind it this time.
    r.place.as_mut().unwrap().watch.fill(Watch::Dead);
    r.foes.clear();
    put(&mut r, 17.5, 0., 5., Vec2::X);
    hold(&mut r, 0, 60);
    assert!(shift(&r, "doorA_key").y > 4.);
    hold(&mut r, button::UP, 90);
    println!(
        "# {} {:?} {:?} shift {}",
        r.heroes[0].jin.pos,
        r.heroes[0].jin.action,
        r.heroes[0].camera,
        shift(&r, "doorA_key")
    );
    assert!(r.heroes[0].jin.pos.x > 21.5, "{}", r.heroes[0].jin.pos);
}

#[test]
fn a_broken_crate_leaves_gold_and_stays_broken() {
    let mut r = run(ALONE);
    put(&mut r, 5., 0., 6.6, Vec2::Y);
    hold(&mut r, KICK, 30);
    assert_eq!(mode(&r, "boxA"), 3);
    assert_eq!(r.place.as_ref().unwrap().loot.len(), 1);
    hold(&mut r, 0, 30);
    hold(&mut r, button::UP, 40);
    assert_eq!((r.gold, r.place.as_ref().unwrap().loot.len()), (500, 0));
    r.remember();
    let gone = r.gone["hall"].clone();
    assert!(gone.iter().any(|n| n.contains("boxA")) && gone.len() == 1);
    let again = Place::new("hall", example().1, None, 1, &gone).unwrap();
    assert!(!again.pieces[0].shown());
}

#[test]
fn a_block_slides_onto_the_switch_and_holds_it_down() {
    let mut r = run(ALONE);
    put(&mut r, 7.4, 0., 2., Vec2::X);
    let mut ticks = 0;
    while r.globals.get(&101) != Some(&1) {
        hold(&mut r, button::UP, 1);
        ticks += 1;
        assert!(ticks < 200, "block at {}", shift(&r, "boxD"));
    }
    put(&mut r, 2., 0., 8., Vec2::X);
    hold(&mut r, 0, 10);
    assert_eq!(r.globals.get(&101), Some(&1));
    // The wall in the middle stops it.
    let x = 7.4 + shift(&r, "boxD").x;
    put(&mut r, x, 0., 2., Vec2::X);
    hold(&mut r, button::UP, 300);
    let end = 9. + shift(&r, "boxD").x + 1.;
    assert!((19.5..20.1).contains(&end), "{end}");
    assert_eq!(r.globals.get(&101), Some(&0));
    // Its time is up some seconds after the first push.
    put(&mut r, 2., 0., 8., Vec2::X);
    hold(&mut r, 0, 300);
    assert_eq!(shift(&r, "boxD"), Vec3::ZERO);
}

#[test]
fn a_block_falls_over_an_edge() {
    let mut r = run(ALONE);
    let place = r.place.as_mut().unwrap();
    let i = place.pieces.iter().position(|p| p.name.contains("boxD")).unwrap();
    // Up on the shelf, whose edge is at 112.
    place.pieces[i].shift = Vec3::new(113.5, 4., 5.) - place.pieces[i].at;
    let at = |r: &Run| r.place.as_ref().unwrap().pieces[i].place();
    put(&mut r, 115.2, 4., 5., -Vec2::X);
    let mut ticks = 0;
    while at(&r).y == 4. {
        hold(&mut r, button::UP, 1);
        ticks += 1;
        assert!(ticks < 200, "{}", at(&r));
    }
    // Only when nothing of it is on the shelf any more.
    assert!(at(&r).x < 111.1, "{}", at(&r));
    hold(&mut r, 0, 90);
    let end = at(&r);
    assert!(end.y.abs() < 0.01 && (106. ..110.9).contains(&end.x), "{end}");
}

#[test]
fn a_loose_floor_falls_and_comes_back() {
    let mut r = run(ALONE);
    put(&mut r, 3., 0.2, 2., Vec2::X);
    hold(&mut r, 0, 30);
    assert_eq!(shift(&r, "floorA_fal"), Vec3::ZERO);
    assert!((r.heroes[0].jin.pos.y - 0.2).abs() < 0.01);
    hold(&mut r, 0, 60);
    assert!(shift(&r, "floorA_fal").y < -0.5);
    assert!(r.heroes[0].jin.pos.y.abs() < 0.01, "{}", r.heroes[0].jin.pos);
    put(&mut r, 2., 0., 8., Vec2::X);
    hold(&mut r, 0, 90);
    assert_eq!(shift(&r, "floorA_fal"), Vec3::ZERO);
}

#[test]
fn a_gate_leads_to_the_other_hall_and_brings_everybody() {
    use Crew::{Computer, Nobody, Player};
    let mut r = run([Player, Computer, Nobody, Player]);
    r.heroes[1].jin.hp = 0;
    put(&mut r, 37., 0., 5., Vec2::X);
    hold(&mut r, button::UP, 20);
    assert_eq!(r.place.as_ref().unwrap().chamber, "chamber_b");
    for h in &r.heroes {
        assert!(h.jin.hp > 0 && h.jin.pos.distance(Vec3::new(105., 0., 5.)) < 4., "{}", h.jin.pos);
    }
    assert_eq!(r.start.chamber.as_deref(), Some("point_two"));
}

#[test]
fn he_pulls_himself_up_to_a_high_edge() {
    let mut r = run(ALONE);
    put(&mut r, 111., 0., 5., Vec2::X);
    hold(&mut r, button::UP | JUMP, 60);
    assert_eq!(r.heroes[0].jin.action, Action::Hang, "{}", r.heroes[0].jin.pos);
    hold(&mut r, 0, 30);
    assert_eq!(r.heroes[0].jin.action, Action::Hang);
    hold(&mut r, button::UP, 60);
    let jin = &r.heroes[0].jin;
    assert!(jin.ground && jin.pos.y == 4. && jin.pos.x > 112., "{}", jin.pos);
    // Down again lets go.
    put(&mut r, 111., 0., 5., Vec2::X);
    hold(&mut r, button::UP | JUMP, 60);
    hold(&mut r, 0, 12);
    hold(&mut r, button::DOWN, 60);
    assert!(r.heroes[0].jin.ground && r.heroes[0].jin.pos.y == 0.);
}

#[test]
fn a_second_jump_goes_higher_and_there_is_no_third() {
    let mut r = run(ALONE);
    put(&mut r, 5., 0., 5., Vec2::X);
    let mut top = [0_f32; 2];
    for (again, top) in [false, true].into_iter().zip(&mut top) {
        hold(&mut r, JUMP, 26);
        for _ in 0..70 {
            hold(&mut r, 0, 1);
            hold(&mut r, if again { JUMP } else { 0 }, 1);
            *top = top.max(r.heroes[0].jin.pos.y);
        }
        hold(&mut r, 0, 60);
    }
    assert!((2.8..3.1).contains(&top[0]) && (5.0..5.4).contains(&top[1]), "{top:?}");
}

#[test]
fn guards_fight_and_fall() {
    let mut r = run(ALONE);
    put(&mut r, 26., 0., 5., Vec2::X);
    hold(&mut r, 0, 60);
    assert_eq!(r.foes.len(), 2);
    hold(&mut r, 0, 500);
    assert!(r.heroes[0].jin.hp < LIFE, "nobody attacked");
    r.heroes[0].jin.hp = LIFE;
    for t in 0..4000 {
        r.heroes[0].jin.hp = LIFE;
        let near = r.foes.iter().filter(|e| e.body.hp > 0 && !e.body.fallen());
        let jin = r.heroes[0].jin.pos;
        let near = near.map(|e| e.body.pos - jin).min_by(|a, b| a.length().total_cmp(&b.length()));
        let Some(d) = near else {
            if r.place.as_ref().unwrap().watch.iter().all(|w| *w == Watch::Dead) {
                break;
            }
            hold(&mut r, 0, 1);
            continue;
        };
        let h = &mut r.heroes[0];
        if h.jin.free() {
            (h.camera, h.heading) = (d.xz().normalize_or(Vec2::X), d.xz().normalize_or(Vec2::X));
        }
        let pad = if d.length() > 1.3 { button::UP } else { u16::from(t % 20 == 0) * PUNCH };
        hold(&mut r, pad, 1);
    }
    assert!(r.place.as_ref().unwrap().watch.iter().all(|w| *w == Watch::Dead));
    assert_eq!(r.gold, 200);
}

#[test]
fn a_fall_out_of_the_room_costs_life_and_returns_him() {
    let mut r = run(ALONE);
    put(&mut r, 2., 0., 1., -Vec2::Y);
    hold(&mut r, 0, 10);
    hold(&mut r, button::UP, 30);
    assert!(!r.heroes[0].jin.ground);
    hold(&mut r, 0, 120);
    let jin = &r.heroes[0].jin;
    assert!(jin.ground && jin.hp == LIFE - LIFE / 10 && jin.pos.z > 0.6, "{}", jin.pos);
}

#[test]
fn a_partner_helps_him_up_and_nobody_left_is_the_end() {
    use Crew::{Nobody, Player};
    let mut r = run([Player, Player, Nobody, Nobody]);
    r.heroes[1].jin.hp = 0;
    r.heroes[1].jin.set(Action::Down);
    r.heroes[1].jin.pos = r.heroes[0].jin.pos + Vec3::Z;
    hold(&mut r, 0, 300);
    assert!(r.heroes[1].jin.hp > 0);
    for h in &mut r.heroes {
        h.jin.hp = 0;
    }
    hold(&mut r, 0, 1);
    assert_eq!(r.state, State::Defeat);
}

#[test]
fn every_kind_of_object_is_known() {
    let kinds = example().1.things.len();
    let r = run(ALONE);
    let still = r.place.as_ref().unwrap().pieces.iter().filter(|p| p.kind == Kind::Still).count();
    assert_eq!((kinds, still), (7, 0));
}

// The hall with a Jin whose other form has a beam.
fn haunted() -> Run {
    let (data, area) = example();
    let mut fighters = data.fighters.clone();
    let mut other = brawler("devil");
    other.blows.resize_with(26, Blow::default);
    other.blows[13] = Blow {
        clip: "punch".into(),
        damage: 90,
        first: 5,
        last: 20,
        end: u16::MAX,
        // Straight ahead from the height of his eyes, a little downwards.
        beam: vec![[0, 140, 0, 0, -3]; 15],
        ..Default::default()
    };
    fighters.push(other);
    let mut run = Run::group(ALONE, Rc::new(Data { fighters, stages: data.stages.clone() }));
    let way = Way { room: None, chamber: None, pos: None, facing: Vec2::X };
    assert!(run.settle("hall", area, &way));
    run
}

#[test]
fn a_full_gauge_calls_the_devil_who_leaves_when_it_is_empty() {
    let mut run = haunted();
    run.heroes[0].devil.fill(FULL - 1.);
    hold(&mut run, POWER, 2);
    hold(&mut run, POWER | GUARD, 2);
    assert!(!run.heroes[0].devil.on, "not yet full");
    run.heroes[0].devil.fill(1.);
    hold(&mut run, POWER, 2);
    hold(&mut run, POWER | GUARD, 1);
    assert!(run.heroes[0].devil.on);
    assert_eq!(run.data.form(&run.heroes[0]), 2);
    hold(&mut run, 0, 1750);
    assert!(run.heroes[0].devil.on);
    hold(&mut run, 0, 60);
    assert!(!run.heroes[0].devil.on);
    // Half a minute costs a hundred of life.
    let life = run.heroes[0].jin.hp;
    assert!((LIFE - 101..=LIFE - 98).contains(&life), "{life}");
    // And back by the buttons, before the gauge is empty.
    run.heroes[0].devil.fill(FULL);
    hold(&mut run, POWER | GUARD, 2);
    hold(&mut run, 0, 20);
    assert!(run.heroes[0].devil.on);
    hold(&mut run, POWER | GUARD, 2);
    assert!(!run.heroes[0].devil.on && run.heroes[0].devil.gauge > 900.);
}

#[test]
fn a_beam_costs_gauge_and_burns_everybody_on_its_way() {
    let mut run = haunted();
    put(&mut run, 26., 0., 5., Vec2::X);
    hold(&mut run, 0, 30);
    assert_eq!(run.foes.len(), 2);
    let before: Vec<_> = run.foes.iter().map(|e| e.body.hp).collect();
    // As Jin the same buttons strike.
    run.heroes[0].devil.fill(500.);
    hold(&mut run, POWER | PUNCH, 4);
    hold(&mut run, 0, 40);
    assert!(run.heroes[0].devil.gauge >= 500. && run.heroes[0].devil.beam.is_none());
    put(&mut run, 24., 0., 5., Vec2::X);
    for (i, e) in run.foes.iter_mut().enumerate() {
        (e.body.pos, e.body.hp) = (Vec3::new(28. + 3. * i as f32, 0., 5.), before[i]);
    }
    run.heroes[0].devil.on = true;
    let gauge = run.heroes[0].devil.gauge;
    hold(&mut run, POWER | PUNCH, 4);
    let mut seen = false;
    for _ in 0..40 {
        hold(&mut run, 0, 1);
        seen |= run.heroes[0].devil.beam.is_some();
    }
    assert!(seen);
    let left = run.heroes[0].devil.gauge;
    assert!(left < gauge - 70., "{left} of {gauge}");
    for (e, hp) in run.foes.iter().zip(before) {
        assert!(e.body.hp <= hp - 90, "{} of {hp}", e.body.hp);
    }
}

#[test]
fn a_crystal_breaks_only_without_its_barrier_and_partners_help() {
    let (data, mut area) = example();
    let name = |end: &str| format!("gim_blu_BossStage04_{end}");
    let post = || block([-0.8, 0., -0.8], [0.8, 3., 0.8]);
    let crystals = ["Cry_p00_000000", "Cry_p00_000001", "Cry_p00_000002", "Cry_p01_000000"];
    // The first crystal is near the middle of the hall and the others far away.
    area.things = vec![thing(&name("Core_p00_000000"), Vec3::new(10., 30., 5.), vec![], &[])];
    for (n, end) in crystals.iter().enumerate() {
        area.things.push(thing(&name(end), Vec3::new(10., 0., 5. + 40. * n as f32), post(), &[]));
    }
    for n in 0..4 {
        let at = Vec3::new(10., 0., 5. + 40. * [1., 3., 2., 0.][n]);
        let ring = [(0x112, 0f32.to_bits()), (0x114, 0f32.to_bits())];
        area.things.push(thing(&name(&format!("Sat_p00_00000{n}")), at, vec![], &ring));
    }
    let mut r = Run::group([Crew::Player, Crew::Computer, Crew::Nobody, Crew::Nobody], data);
    let way = Way { room: None, chamber: None, pos: None, facing: Vec2::X };
    assert!(r.settle("hall", area, &way));
    // Without his guards, whom the partner would fight first.
    r.place.as_mut().unwrap().watch.fill(Watch::Dead);
    r.foes.clear();
    let life = |r: &Run| r.place.as_ref().unwrap().reactor.as_ref().unwrap().lives[0];
    put(&mut r, 7.5, 0., 5., Vec2::X);
    r.heroes[1].jin = Body::new(Vec3::new(7.5, 0., 6.5), Vec2::X, LIFE, false);
    hold(&mut r, 0, 120);
    assert_eq!(life(&r), 80, "the barrier holds");
    let crystal = r.place.as_mut().unwrap().pieces.iter_mut().find(|p| p.name.ends_with(crystals[0])).unwrap();
    crystal.mode = 7;
    crystal.frame = 0;
    hold(&mut r, 0, 80);
    assert_eq!(life(&r), 80, "it is still going down");
    hold(&mut r, 0, 400);
    assert_eq!(life(&r), 0, "partner at {}", r.heroes[1].jin.pos);
    assert_eq!(r.place.as_ref().unwrap().prize(r.heroes[1].jin.pos), None);
}

#[test]
fn the_beaten_stay_beaten_when_another_needs_the_body() {
    let mut r = run(ALONE);
    put(&mut r, 26., 0., 5., Vec2::X);
    hold(&mut r, 0, 60);
    assert_eq!(r.foes.len(), 2);
    // There is one body only. The first guard, of a fight that is over, lies in it.
    r.foes.truncate(1);
    r.cast.truncate(1);
    r.foes[0].slot = 0;
    let (first, second) = (r.foes[0].index, 1 - r.foes[0].index);
    r.foes[0].body.hp = 0;
    r.foes[0].body.set(Action::Down);
    r.beaten(0);
    r.place.as_mut().unwrap().foes[first].group = "others".into();
    hold(&mut r, 0, 3);
    assert_eq!(r.foes.iter().map(|e| e.index).collect::<Vec<_>>(), [second]);
    assert_eq!(r.place.as_ref().unwrap().watch[first], Watch::Dead);
}

#[test]
fn an_enemy_knocked_into_the_depth_is_beaten() {
    let mut r = run(ALONE);
    put(&mut r, 26., 0., 5., Vec2::X);
    hold(&mut r, 0, 60);
    let index = r.foes[0].index;
    // Down on his back he slides over the edge.
    let body = &mut r.foes[0].body;
    body.set(Action::Down);
    body.ground = false;
    body.pos = Vec3::new(60., -1., 5.);
    hold(&mut r, 0, 200);
    assert_eq!(r.place.as_ref().unwrap().watch[index], Watch::Dead);
    assert!(r.foes.iter().all(|e| e.index != index));
    assert_eq!((r.gold, r.score), (100, 500));
}

#[test]
fn an_enemy_who_drops_in_shows_a_motion_that_he_has() {
    let foe = Foe {
        name: "chr_tk_standard1_lv1_000000".into(),
        group: "guards".into(),
        pos: [30., 9., 5.],
        facing: [-1., 0.],
        values: Default::default(),
    };
    let mut who = brawler("tk_standard1");
    let mut e = Enemy::new(0, &foe, std::slice::from_ref(&who)).unwrap();
    e.body.frame = 20;
    assert_eq!(e.body.action, Action::Fall);
    assert_eq!(e.body.motion(&who), ("stand", 20, true));
    who.clips.insert("naco_chaku".into(), Clip::default());
    assert_eq!(e.body.motion(&who), ("naco_chaku", 0, false));
}
