//! Cracks in the floor. Most arenas hold an object for them, which the
//! original program lays down where a body or a fist hits the floor hard. The
//! hits come from what is on the screen, so the fight knows nothing of them.
use super::*;
use crate::book::Prop;

const MESH: u32 = IMPACT + 3 * 1024;
// So many cracks stay, and an object has up to two layers.
const MOST: usize = 8;
const LAYERS: usize = 2;
const SEATS: usize = 6;
// A landing without a strength of its own.
const USUAL: u8 = 40;
// The strength that lays the object down in full size. How the size depends
// on the strength is an estimate.
const FULL: f32 = 60.;

/// Whether a part of an arena is the object of its cracks. That is number 150
/// except in two of them.
pub(super) fn is_crack(file: &str, name: &str) -> bool {
    let number = match file.rsplit('/').next().and_then(|f| f.get(..2)) {
        Some("07") => "1000",
        Some("12") => "500",
        _ => "150",
    };
    let digits = name.contains("O_MATRIX").then(|| name.rsplit_once("ID").map(|v| v.1)).flatten();
    digits.is_some_and(|d| d.split(|c: char| !c.is_ascii_digit()).next() == Some(number))
}

struct Shape {
    surface: Surface,
    size: [u32; 2],
    picture: Vec<u8>,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Crack {
    tick: u32,
    at: Vec2,
    strength: u8,
}

#[derive(Default)]
pub(super) struct Ground {
    file: String,
    shapes: Vec<Shape>,
    cracks: Vec<Crack>,
    // The props of the floor that broke, with the round and the tick.
    holes: Vec<(u8, u16, u32)>,
    // Whether a body is in the air, and how hard it will land.
    falls: [bool; SEATS],
    landing: [Option<u8>; SEATS],
    tick: u32,
    // What the renderer holds in each place.
    laid: [Option<Crack>; MOST],
}

fn load(file: &str) -> Result<Vec<Shape>> {
    if file.is_empty() || borrowed::is(file) {
        return Ok(vec![]);
    }
    // The object lies with the loose parts, but only if no part of the arena
    // took it by mistake.
    for file in [file.replace(".glb", "_parts.glb"), file.to_owned()] {
        let Ok(mut bytes) = read(&file) else { continue };
        let info = glb::prepare(&mut bytes)?;
        let m = ModelData::from_glb(&bytes).map_err(|e| anyhow!("{file}: {e}"))?;
        // The Cathedral has two. The first shows the pattern of its floor.
        let Some(node) = m.nodes.iter().position(|n| is_crack(&file, &n.name)) else { continue };
        let back = Mat4::from_scale(Vec3::splat(0.001)) * model::rest_globals(&m.nodes)[node].inverse();
        let mut out = vec![];
        for p in m.prims.iter().filter(|p| p.node as usize == node).take(LAYERS) {
            let texture = p.texture.context("a crack without a picture")?;
            let look = info
                .materials
                .iter()
                .find(|m| m["pbrMetallicRoughness"]["baseColorTexture"]["index"].as_u64() == Some(texture as u64));
            let added = look.is_some_and(|m| m["extras"]["blend"] == "additive");
            let (source, indices, _) = gather(&m, &[m.prims.iter().position(|q| std::ptr::eq(p, q)).unwrap_or(0)])?;
            let vertices = source.iter().map(|&i| {
                let v = &m.vertices[i];
                let mut color = v.color;
                for x in &mut color[..3] {
                    *x = x.max(0.).powf(1. / 2.2);
                }
                let pos = back.transform_point3(v.pos.into()).into();
                Vertex { pos, uv: v.uv, color, material: [1.; 4], ..Default::default() }
            });
            let image = m.images.get(texture).context("a crack without a picture")?;
            out.push(Shape {
                surface: if added { Surface::Additive } else { Surface::Translucent },
                size: [image.width, image.height],
                picture: image.rgba.clone(),
                vertices: vertices.collect(),
                indices,
            });
        }
        return Ok(out);
    }
    Ok(vec![])
}

impl Ground {
    pub fn begin(&mut self, file: &str, ticks: u32) -> Result<()> {
        if self.file != file {
            self.shapes = load(file)?;
            self.file = file.into();
            self.cracks.clear();
            self.holes.clear();
            for (k, s) in self.shapes.iter().enumerate() {
                ensure!(
                    scene::material(MESH + k as u32, s.size, Filter::Smooth, &s.picture),
                    "Cannot load a crack of {file}"
                );
            }
            self.laid = [None; MOST];
        }
        // Another round. A replay goes back too, but not to the start.
        if ticks < self.tick && ticks < 60 {
            self.cracks.clear();
        }
        if ticks.abs_diff(self.tick) > 60 {
            (self.falls, self.landing) = Default::default();
        }
        self.tick = ticks;
        Ok(())
    }

    /// The endless arenas move under the fighters.
    pub fn shift(&mut self, by: Vec2) {
        for c in &mut self.cracks {
            c.at += by;
        }
    }

    /// How hard this body will land.
    pub fn expect(&mut self, seat: usize, strength: u8) {
        if let Some(landing) = self.landing.get_mut(seat) {
            *landing = Some(strength);
        }
    }

    /// Notes the end of a fall: the body comes down with the hips low.
    pub fn land(&mut self, seat: usize, joints: &[Vec3]) {
        let (Some(&hips), Some(falls)) = (joints.first(), self.falls.get_mut(seat)) else { return };
        let low = joints.iter().map(|j| j.y).fold(f32::INFINITY, f32::min);
        if low > 0.25 {
            *falls = true;
        } else if low < 0.15 && *falls {
            *falls = false;
            let strength = self.landing[seat].take().unwrap_or(USUAL);
            if hips.y < 0.6 {
                self.hit(hips, strength);
            }
        }
    }

    pub fn hit(&mut self, at: Vec3, strength: u8) {
        if strength == 0 {
            return;
        }
        let new = Crack { tick: self.tick, at: Vec2::new(at.x, at.z), strength };
        // One blow can have a cue of its own and end a fall as well. A
        // replay shows the same blows again.
        let same = |c: &&mut Crack| c.tick.abs_diff(new.tick) < 20 && c.at.distance(new.at) < 1.;
        if let Some(c) = self.cracks.iter_mut().find(same) {
            c.strength = c.strength.max(strength);
            return;
        }
        if self.cracks.len() == MOST {
            self.cracks.remove(0);
        }
        self.cracks.push(new);
    }

    /// What the hard landings broke in the floor of this arena until now, a
    /// bit for each prop. It stays that way for the rest of the match.
    pub fn holes(&mut self, file: &str, props: &[Prop], (round, ticks): (u16, u32)) -> u32 {
        if self.file != file {
            return 0;
        }
        // Another match begins, or the same round again.
        let again = ticks < self.tick && ticks < 60;
        self.holes.retain(|h| h.1 < round || h.1 == round && !again);
        for c in self.cracks.iter().filter(|c| !again && c.strength >= USUAL) {
            for (k, p) in props.iter().enumerate().take(32).filter(|(_, p)| p.floor) {
                let inside = c.at.cmpge(p.min.into()).all() && c.at.cmple(p.max.into()).all();
                if inside && !self.holes.iter().any(|h| usize::from(h.0) == k) {
                    self.holes.push((k as u8, round, c.tick));
                }
            }
        }
        let open = self.holes.iter().filter(|h| h.1 < round || h.2 <= ticks);
        open.fold(0, |all, h| all | 1 << h.0)
    }

    pub fn draw(&mut self) -> Result<Vec<u32>> {
        let mut shown = vec![];
        for (n, laid) in self.laid.iter_mut().enumerate() {
            let Some(c) = self.cracks.get(n).copied() else { continue };
            for (k, s) in self.shapes.iter().enumerate() {
                let id = MESH + (LAYERS * (n + 1) + k) as u32;
                if *laid != Some(c) {
                    // Newer ones lie on top. Each has a turn of its own.
                    let up = Vec3::new(c.at.x, 0.003 * n as f32, c.at.y);
                    let turn = Quat::from_rotation_y(c.tick as f32 * 2.4);
                    let size = Vec3::splat(f32::from(c.strength) / FULL);
                    let place = Mat4::from_scale_rotation_translation(size, turn, up);
                    let vertices: Vec<_> = s
                        .vertices
                        .iter()
                        .map(|v| Vertex { pos: place.transform_point3(v.pos.into()).into(), ..*v })
                        .collect();
                    ensure!(
                        scene::mesh(id, MESH + k as u32, s.surface, false, &vertices, &s.indices),
                        "Cannot draw a crack"
                    );
                }
                if c.tick <= self.tick {
                    shown.push(id);
                }
            }
            *laid = Some(c);
        }
        Ok(shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::book::Show;

    fn body(low: f32, hips: f32) -> [Vec3; 2] {
        [Vec3::new(1., hips, 2.), Vec3::new(1., low, 2.)]
    }

    #[test]
    fn only_the_numbers_of_the_cracks_count() {
        for (file, name, crack) in [
            ("10_parts", "object_10__O_OBJ__O_MATRIX__DSNID150__O_CUL__ZOFFSETm3m___O_ODISTU8_9_", true),
            ("03_parts", "object_03__O_OBJ__O_MATRIX__ID150__O_CUL__ZOFFSETm1m_", true),
            ("11", "__O_OBJ__O_MATRIX__DSNID150_group", true),
            ("12_parts", "object_05__O_OBJ__O_MATRIX__ID500_", true),
            ("07_parts", "object_10__O_OBJ__O_MATRIX__DSNID1000___ZOFFSET10m_", true),
            ("01_parts", "object_05__O_OBJ__O_MATRIX__DSNID500_", false),
            ("00_parts", "object_18__O_OBJ__O_MATRIX__DSNID1500__", false),
            ("06", "__O_OBJ__DSNID1000__off_O_CUL", false),
            ("10", "_O_OBJ__DSNID150_", false),
        ] {
            assert_eq!(is_crack(&format!("t5/arenas/{file}.glb"), name), crack, "{file} {name}");
        }
    }

    #[test]
    fn a_fall_cracks_the_floor_and_a_jump_does_not() {
        let mut g = Ground { tick: 100, ..Default::default() };
        for (low, hips) in [(0.1, 1.), (0.6, 1.4), (0.1, 0.9)] {
            g.land(0, &body(low, hips));
        }
        assert!(g.cracks.is_empty());
        for (low, hips) in [(0.6, 1.4), (0.3, 0.7), (0.1, 0.3), (0.1, 0.2)] {
            g.land(0, &body(low, hips));
        }
        assert_eq!(g.cracks, [Crack { tick: 100, at: Vec2::new(1., 2.), strength: 40 }]);
        // The cue of the same blow makes it stronger. Some landings are soft.
        g.hit(Vec3::new(1.2, 0., 2.), 60);
        g.tick = 300;
        g.land(1, &body(0.6, 1.));
        g.expect(1, 0);
        g.land(1, &body(0.1, 0.3));
        assert_eq!(g.cracks.iter().map(|c| c.strength).collect::<Vec<_>>(), [60]);
    }

    #[test]
    fn cracks_stay_for_the_round_and_a_replay_shows_them_in_time() -> Result<()> {
        let mut g = Ground { tick: 500, ..Default::default() };
        g.hit(Vec3::ZERO, 40);
        g.begin("", 420)?;
        assert_eq!((g.cracks.len(), g.cracks[0].tick <= g.tick), (1, false));
        g.begin("", 501)?;
        g.hit(Vec3::ZERO, 40);
        assert_eq!(g.cracks.len(), 1);
        for n in 0..20 {
            g.hit(Vec3::X * 3. * n as f32, 40);
        }
        assert_eq!(g.cracks.len(), MOST);
        g.begin("", 0)?;
        assert!(g.cracks.is_empty());
        Ok(())
    }

    #[test]
    fn the_floors_of_the_disc_crack() -> Result<()> {
        let Some(data) = super::super::tests::disc_catalog()? else { return Ok(()) };
        let mut without = vec![];
        for (arena, stage) in data.stages.iter().take(crate::ARENAS).enumerate() {
            let shapes = load(&stage.file)?;
            if shapes.is_empty() {
                without.push(arena);
            }
            let ends: Vec<_> = shapes.iter().flat_map(|s| s.vertices.iter().map(|v| Vec3::from(v.pos))).collect();
            let (low, high) = ends.iter().fold((Vec3::MAX, Vec3::MIN), |(lo, hi), &p| (lo.min(p), hi.max(p)));
            if !ends.is_empty() {
                println!("arena {arena}: {} layers, {low:.2} to {high:.2}", shapes.len());
                // It lies flat around its own middle.
                assert!((1.3..3.1).contains(&high.x.max(-low.x)) && low.y > -0.06 && high.y < 0.21);
            }
        }
        assert_eq!(without, [0, 5, 6, 14, 17]);
        let blows = data.combat.fighters.iter().take(33).map(|b| {
            let throws = b.throws.iter().flat_map(|t| t.flashes.iter().flatten());
            let moves = b.strikes.values().flat_map(|m| &m.flashes);
            let all = throws.chain(moves).chain(b.reactions.values().flat_map(|r| &r.flashes));
            all.filter(|f| matches!(f.show, Show::Floor(_))).count()
        });
        println!("blows to the floor: {:?}", blows.collect::<Vec<_>>());
        Ok(())
    }

    #[test]
    fn a_panel_breaks_below_the_blow_and_stays_broken() -> Result<()> {
        let panel = |min, max, floor| Prop { min, max, floor, ..Default::default() };
        let props = [
            panel([-9., -9.], [9., 9.], false),
            panel([-6., -2.], [-2., 2.], true),
            panel([2., -2.], [6., 2.], true),
            panel([-2., 2.], [2., 6.], true),
        ];
        let mut g = Ground { file: "a".into(), tick: 90, ..Default::default() };
        g.hit(Vec3::new(1.9, 0., 0.5), 60);
        g.hit(Vec3::new(4.5, 0., 0.5), 20);
        assert_eq!(g.holes("a", &props, (1, 90)), 0);
        g.hit(Vec3::new(-2.4, 0., 0.5), 40);
        g.hit(Vec3::new(0.5, 0., 5.), 60);
        assert_eq!((g.holes("a", &props, (1, 89)), g.holes("a", &props, (1, 90))), (0, 0b1010));
        // Of another arena, before it is loaded.
        assert_eq!(g.holes("b", &props, (1, 90)), 0);
        // The next round begins with new cracks and the old holes.
        assert_eq!(g.holes("a", &props, (2, 0)), 0b1010);
        g.shapes.clear();
        g.cracks.clear();
        g.tick = 0;
        g.hit(Vec3::new(3., 0., 0.), 60);
        assert_eq!(g.holes("a", &props, (2, 5)), 0b1110);
        // Another match.
        g.cracks.clear();
        g.tick = 300;
        assert_eq!(g.holes("a", &props, (1, 0)), 0);
        Ok(())
    }
}
