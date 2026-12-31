//! Drawing rules for the arenas of a second disc. The builder joins what is
//! still and leaves the rules that depend on the eye in the nodes' extras.
use super::*;
use crate::{Air, book::Prop};
use serde_json::Value;

/// The arenas that come from another disc.
pub(super) fn is(file: &str) -> bool {
    file.starts_with("t4/")
}

fn list<const N: usize>(v: &Value) -> Option<[f32; N]> {
    let v = v.as_array().filter(|v| v.len() == N)?;
    let mut out = [0.; N];
    out.iter_mut().zip(v).for_each(|(o, v)| *o = v.as_f64().unwrap_or_default() as f32);
    Some(out)
}

/// A texture that shows the surroundings from the direction of the eye.
#[derive(Clone, Copy)]
struct Mirror {
    flat: bool,
    scale: f32,
    map: [f32; 4],
}
impl Mirror {
    fn uv(&self, p: Vec3, normal: Vec3, eye: Vec3) -> [f32; 2] {
        let mut view = p - eye;
        if self.flat {
            view.y *= 3.;
        }
        let view = view.normalize_or_zero();
        let n = normal * self.scale;
        let r = view - n * (2. * view.dot(n));
        let uv = if self.flat {
            Vec2::new(0.5 + 0.5 * r.x, 0.5 + 0.5 * r.z)
        } else {
            Vec2::new(0.75 - r.x.atan2(r.z) / std::f32::consts::TAU, -0.5 * r.y - 0.5)
        };
        [uv.x * self.map[0] + self.map[2], uv.y * self.map[1] + self.map[3]]
    }
}

/// What the eye changes about one part.
#[derive(Clone, Copy, Default)]
pub(super) struct Rules {
    // Gone while it stands between the eye and the fight.
    front: bool,
    // Turned to the eye, or moved along with it.
    face: bool,
    eye: bool,
    // The direction of its front on X and Z and the range of the cosine.
    angle: Option<[f32; 4]>,
    // Its middle and the range of the distance.
    distance: Option<[f32; 5]>,
    // Its middle and radius, for the order of the see-through parts.
    sort: Option<[f32; 4]>,
    mirror: Option<Mirror>,
    solid: bool,
    // Opacity of the vertices for one in the file.
    pub gain: f32,
    // The eye, the way of a stream and the opacity in the vertices now.
    seen: Option<(Vec3, Vec3, f32)>,
    // How far a stream carried the part.
    way: Vec3,
    stream: bool,
}

/// A moving picture that says how strongly each corner of a light shows. On
/// the disc it is a pass of its own that nobody sees.
pub(super) struct Veil {
    size: [usize; 2],
    alpha: Vec<f32>,
    scroll: Vec2,
    // The place on the picture and the strength, by the vertex.
    at: Vec<[f32; 3]>,
}
impl Veil {
    pub(super) fn read(node: &Value) -> Option<Self> {
        let m = &node["mask"];
        let size = list(&m["size"])?.map(|v| v as usize);
        let alpha: Vec<_> =
            m["alpha"].as_array()?.iter().map(|v| v.as_f64().unwrap_or_default() as f32 / 255.).collect();
        let at = m["at"].as_array()?.iter().map(list).collect::<Option<_>>()?;
        (size[0] > 0 && size[0].checked_mul(size[1]) == Some(alpha.len()) && !alpha.is_empty()).then_some(Self {
            size,
            alpha,
            scroll: list(&m["scroll"])?.into(),
            at,
        })
    }
    /// Its strength on the average.
    pub(super) fn mean(&self) -> f32 {
        self.alpha.iter().sum::<f32>() / self.alpha.len() as f32
    }
    pub(super) fn shows(&self, vertex: usize, seconds: f32) -> f32 {
        let Some(&[u, v, strength]) = self.at.get(vertex) else { return 0. };
        let [w, h] = self.size;
        let texels = |v: f32, n: usize| {
            let v = v.rem_euclid(1.) * n as f32 + n as f32 - 0.5;
            (v as usize % n, v.fract())
        };
        let (x, fx) = texels(u + self.scroll.x * seconds, w);
        let (y, fy) = texels(v + self.scroll.y * seconds, h);
        let row = |y: usize| self.alpha[y * w + x] * (1. - fx) + self.alpha[y * w + (x + 1) % w] * fx;
        (row(y) * (1. - fy) + row((y + 1) % h) * fy) * strength
    }
}

/// Keys of water or sand that slides along X: time, way and height. A part
/// outside the stream waits deep below it.
pub(super) fn flow(node: &Value) -> Vec<[f32; 3]> {
    node["flow"].as_array().into_iter().flatten().filter_map(list).collect()
}

/// Where the stream carries a part. None: it is out of the stream.
pub(super) fn drift(keys: &[[f32; 3]], seconds: f32) -> Option<Vec3> {
    let t = seconds % keys.last()?[0].max(0.01);
    let k = keys.iter().rposition(|k| k[0] <= t)?;
    let ([a, x, y], [b, to, down]) = (keys[k], *keys.get(k + 1).unwrap_or(&keys[k]));
    let f = if b > a { (t - a) / (b - a) } else { 0. };
    // Between two keys it is either in the stream or jumps.
    (y > -0.5 && down > -0.5 && (to - x).abs() <= 4. * (b - a)).then(|| Vec3::X * (x + (to - x) * f))
}

impl Rules {
    pub(super) fn read(node: &Value, material: &Value) -> Self {
        let m = &material["mirror"];
        Self {
            front: node["front"] == true,
            face: node["face"] == true,
            eye: node["eye"] == true,
            angle: list(&node["fade"]["angle"]),
            distance: list(&node["fade"]["distance"]),
            sort: list(&node["sort"]),
            mirror: list(&m["map"]).map(|map| Mirror {
                flat: m["flat"] == true,
                scale: m["scale"].as_f64().unwrap_or(1.) as f32,
                map,
            }),
            solid: false,
            gain: 1.,
            seen: None,
            way: Vec3::ZERO,
            stream: node["flow"].is_array(),
        }
    }
    /// Somebody of the crowd, who never stands before the lens.
    pub(super) fn person(self) -> Self {
        Self { front: true, ..self }
    }
    pub(super) fn solid(self, solid: bool) -> Self {
        Self { solid, ..self }
    }
    /// The part needs new vertices when the eye moves.
    pub(super) fn moves(&self) -> bool {
        self.face
            || self.stream
            || self.eye
            || self.mirror.is_some()
            || (!self.solid && (self.angle.is_some() || self.distance.is_some()))
    }

    /// Neither the eye nor the fight changes the part.
    pub(super) fn steady(&self) -> bool {
        !self.moves() && !self.front && self.angle.is_none() && self.distance.is_none()
    }

    pub(super) fn still(&self) -> bool {
        !self.face && !self.eye
    }

    /// It does not walk along with the eye.
    pub(super) fn stays(&self) -> bool {
        !self.eye
    }
    /// A stream carried it so far.
    pub(super) fn carry(&mut self, way: Vec3) {
        self.way = way;
    }
    pub(super) fn way(&self) -> Vec3 {
        self.way
    }
    /// The vertices changed in another way.
    pub(super) fn forget(&mut self) {
        self.seen = None;
    }

    /// How far a see-through part is, to draw the farthest first. Something
    /// as large as the sky counts with its radius.
    pub(super) fn far(&self, eye: Vec3) -> Option<f32> {
        let [x, y, z, radius] = self.sort?;
        let d = (Vec3::new(x, y, z) + self.way).distance(eye);
        Some(if radius > 25. { d.max(radius) } else { d })
    }

    /// How much of the part shows, 0 to 1.
    pub(super) fn opacity(&self, s: &Scene, centre: Option<Vec2>, plane: Option<(Vec2, Vec2)>, wide: f32) -> f32 {
        let eye = Vec3::from(s.eye);
        if let (true, Some(at), Some((mid, toward))) = (self.front, centre, plane) {
            let d = at - mid;
            if d.dot(toward) > 0.6 && d.perp_dot(toward).abs() < 3.5 {
                return 0.;
            }
        }
        let mut f = 1.;
        if let Some([x, z, a, b]) = self.angle {
            let back = eye - Vec3::from(s.target);
            let d = Vec2::new(back.x, back.z).normalize_or_zero().dot(Vec2::new(x, z).normalize_or_zero());
            // A front goes when the lens looks past it. Here the picture
            // still shows it at its edge then.
            let d = if a > b { (d.clamp(-1., 1.).acos() - wide).max(0.).cos() } else { d };
            f = ramp(d, a, b);
        }
        if let Some([x, y, z, near, far]) = self.distance
            && f >= 1.
        {
            f = ramp(eye.distance(Vec3::new(x, y, z) + self.way), near, far);
        }
        if self.solid { f32::from(f >= 0.5) } else { f }
    }

    /// New vertices for this eye. False: the last ones still serve.
    pub(super) fn bend(
        &mut self,
        vertices: &mut [Vertex],
        source: &[usize],
        data: &ModelData,
        place: Mat4,
        eye: Vec3,
        opacity: f32,
    ) -> bool {
        if let Some((old, way, shown)) = self.seen
            && old.distance_squared(eye) < 0.02 * 0.02
            && way.distance_squared(self.way) < 0.004 * 0.004
            && (shown - opacity).abs() < 0.02
        {
            return false;
        }
        self.seen = Some((eye, self.way, opacity));
        let at = place.w_axis.truncate();
        let turn = if self.face {
            let d = eye - at;
            Mat4::from_translation(at) * Mat4::from_rotation_y(d.x.atan2(d.z)) * Mat4::from_translation(-at)
        } else if self.eye {
            Mat4::from_translation(Vec3::new(eye.x, 0., eye.z))
        } else {
            Mat4::from_translation(self.way)
        };
        for (v, &i) in vertices.iter_mut().zip(source) {
            let rest = &data.vertices[i];
            let p = turn.transform_point3(rest.pos.into());
            v.pos = p.into();
            v.color[3] = rest.color[3] * self.gain * opacity;
            if let Some(m) = self.mirror {
                v.uv = m.uv(p, rest.normal.into(), eye);
            }
        }
        true
    }
}

// The PS2's fades run from full at one end to nothing at the other. With
// the ends swapped they run the other way.
fn ramp(v: f32, full: f32, gone: f32) -> f32 {
    if full == gone {
        return f32::from(v >= full);
    }
    ((v - gone) / (full - gone)).clamp(0., 1.)
}

/// Some passes multiply the picture behind them. The engine can only mix
/// and add, so turn them into black with an alpha and a white light.
pub(super) fn texels(kind: &str, rgba: &mut [u8]) {
    for t in rgba.as_chunks_mut::<4>().0 {
        let a = f32::from(t[3]);
        *t = match kind {
            "shade" => [0, 0, 0, 255 - t[3]],
            "full" => [t[0], t[1], t[2], 255],
            "shade_raw" => [0, 0, 0, (255. - a * 255. / 128.).max(0.) as u8],
            _ => [255, 255, 255, ((a - 128.) * 255. / 128. * 0.5).max(0.) as u8],
        };
    }
}

/// The engine draws light that adds to the picture last, over the fighters'
/// shadows. Turn a reflection on the floor into a sheet that shadows can
/// cover: its own brightness becomes its opacity.
pub(super) fn screen(rgba: &mut [u8], gain: f32) {
    for t in rgba.as_chunks_mut::<4>().0 {
        let most = t[0].max(t[1]).max(t[2]);
        if most == 0 {
            t[3] = 0;
            continue;
        }
        t[3] = (f32::from(t[3]) * f32::from(most) / 255. * gain).min(255.) as u8;
        for c in &mut t[..3] {
            *c = (u16::from(*c) * 255 / u16::from(most)) as u8;
        }
    }
}

/// The average color of a picture times its alpha, and the average alpha.
pub(super) fn average(rgba: &[u8]) -> (f32, f32) {
    let (mut light, mut alpha) = (0u64, 0u64);
    let texels = rgba.as_chunks::<4>().0;
    for t in texels {
        light += (u64::from(t[0]) + u64::from(t[1]) + u64::from(t[2])) * u64::from(t[3]);
        alpha += u64::from(t[3]);
    }
    let n = texels.len().max(1) as f32;
    (light as f32 / (3. * 255. * 255. * n), alpha as f32 / (255. * n))
}

/// The strongest color of a mesh.
pub(super) fn strength(vertices: &[Vertex]) -> f32 {
    vertices.iter().flat_map(|v| &v.color[..3]).fold(0.01, |a: f32, b| a.max(*b))
}

/// All pictures of a film on one sheet, in rows from the top left.
pub(super) fn film(images: &[&model::Image]) -> Option<(model::Image, [u32; 2])> {
    let (w, h) = images.first().map(|i| (i.width, i.height))?;
    let whole = |n: usize| {
        let fits = |&c: &u32| (n as u32).is_multiple_of(c) && c * w <= 4096 && n as u32 / c * h <= 4096;
        (1..=n as u32).filter(fits).min_by_key(|c| (c * w).max(n as u32 / c * h)).map(|c| (n, [c, n as u32 / c]))
    };
    let (n, grid) = (1..=images.len()).rev().find_map(whole)?;
    let mut sheet = image::RgbaImage::new(grid[0] * w, grid[1] * h);
    for (k, im) in images.iter().take(n).enumerate() {
        let im =
            image::RgbaImage::from_raw(im.width, im.height, im.rgba.clone()).filter(|i| i.dimensions() == (w, h))?;
        image::imageops::replace(&mut sheet, &im, i64::from(k as u32 % grid[0] * w), i64::from(k as u32 / grid[0] * h));
    }
    let (width, height) = sheet.dimensions();
    Some((model::Image { name: String::new(), width, height, rgba: sheet.into_raw() }, grid))
}

pub(super) fn light(s: &mut Scene, air: &Air) {
    // The engine tints the scenery by the hue of the ambient light, but
    // these arenas have it in their colors already.
    let [r, g, b] = air.ambient;
    s.ambient = [(r + g + b) / 3.; 3];
    s.lights = [0, 1, 2].map(|k| Light { color: air.lights[k].color, toward: air.lights[k].toward });
    s.background = Some([0; 3]);
    s.fog = air.fog;
    // Passes of the PS2 lie a fraction of a millimetre above each other.
    // A farther near plane gives the depth more steps to tell them apart.
    s.clip = [s.clip[0].max(NEAR), 1500.];
}
pub(super) const NEAR: f32 = 0.25;

/// The shadow of a fighter in this light: its direction and strength.
pub(super) fn shadow(air: Option<&Air>) -> ([f32; 3], f32) {
    air.map_or(([0.36, 0.84, 0.4], 0.52), |a| {
        // A low light would stretch it beyond the engine's picture.
        let [x, y, z] = a.shadow;
        (Vec3::new(x, y.max(0.6), z).normalize().into(), a.dark.clamp(0.4, 0.7))
    })
}

pub(super) fn states(name: &str, props: &[Prop]) -> Vec<State> {
    let Some(id) = scenery::id(name) else { return vec![State::Always] };
    let props = &props[..props.len().min(32)];
    // Props of one kind share their fragments.
    let bits = |list: fn(&Prop) -> &Vec<u16>| -> u32 {
        props.iter().enumerate().filter(|(_, p)| list(p).contains(&id)).map(|(k, _)| 1 << k).sum()
    };
    let (chips, pieces) = (bits(|p| &p.chips), bits(|p| &p.pieces));
    let thrown = (chips | pieces != 0).then_some(State::Piece(chips, pieces));
    let find = |list, state: fn(u8) -> State| match bits(list) {
        0 => None,
        set => Some(state(set.trailing_zeros() as u8)),
    };
    let home = if name.contains("DRWOFF") {
        find(|p| &p.broken, State::Broken).or(find(|p| &p.cracked, State::Cracked))
    } else {
        find(|p| &p.intact, State::Intact)
            .or(find(|p| &p.fresh, State::Fresh))
            .or(Some(thrown.map_or(State::Always, |_| State::Whole(chips | pieces))))
    };
    home.into_iter().chain(thrown).collect()
}

/// Whether what stops the lens here comes from the other game's arena.
pub(super) fn walled(data: &crate::book::Combat, arena: usize) -> bool {
    data.solid.get(arena).is_some_and(|s| !s.is_empty())
}

/// How far this picture reaches past the side of the original's, an angle.
pub(super) fn wide(fov: f32, aspect: f32) -> f32 {
    let half = ((fov * 0.5).tan() * aspect.clamp(0.25, 10.)).atan();
    (half - 25_f32.to_radians()).clamp(0., 0.4)
}

/// How far the view is free from the middle of the fight to the eye.
pub(super) fn exit(solid: &[[f32; 4]], from: &[Vec2], ray: Vec2) -> f32 {
    let toward = ray.normalize_or_zero();
    let mut exit = f32::INFINITY;
    for w in solid {
        let (a, b) = (Vec2::new(w[0], w[1]), Vec2::new(w[2], w[3]));
        for p in from {
            let side = toward.perp_dot(b - a);
            if side.abs() < 1e-6 {
                continue;
            }
            let along = (a - *p).perp_dot(b - a) / side;
            let across = (a - *p).perp_dot(toward) / side;
            if along > 0. && (0. ..=1.).contains(&across) {
                exit = exit.min(along);
            }
        }
    }
    exit
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fades_run_both_ways() {
        assert_eq!([4., 5., 6., 9.].map(|v| ramp(v, 4., 6.)), [1., 0.5, 0., 0.]);
        assert_eq!([1., 2., 3., 4.].map(|v| ramp(v, 3., 1.)), [0., 0.5, 1., 1.]);
    }

    #[test]
    fn a_moving_mask_fades_the_corners_of_a_light() {
        let node = serde_json::json!({"mask": {
            "size": [2, 2], "alpha": [0, 0, 255, 255], "scroll": [0., 0.5], "at": [[0.5, 0.25, 1.], [0.5, 0.75, 0.5]],
        }});
        let veil = Veil::read(&node).unwrap();
        let shows = |k, t| (veil.shows(k, t) * 100.).round();
        assert_eq!([0., 0.5, 1., 2.].map(|t| shows(0, t)), [0., 50., 100., 0.]);
        assert_eq!([0., 1., 2.].map(|t| shows(1, t)), [50., 0., 50.]);
        assert_eq!((veil.shows(2, 0.), veil.mean()), (0., 0.5));
        assert!(Veil::read(&serde_json::json!({})).is_none());
    }

    #[test]
    fn a_stream_carries_its_parts_and_brings_them_back() {
        let node = serde_json::json!({
            "flow": [[0., 0., -1000.], [2., 0., -1000.], [2.02, 9., 0.], [6., 3., 0.], [6.02, 0., -1000.], [10., 0., -1000.]],
            "sort": [1., 0., 0., 2.],
        });
        let keys = flow(&node);
        let at = |t: f32| drift(&keys, t).map(|v| v.x);
        assert_eq!([1., 2.01, 6.01, 8.].map(at), [None; 4]);
        assert!((at(4.01).unwrap() - 6.).abs() < 0.01 && (at(14.01).unwrap() - 6.).abs() < 0.01);
        // The end of one way and the start of the next.
        let keys = [[0., 0., 0.], [5., 5., 0.], [5.02, -1., 0.], [6., 0., 0.]];
        assert_eq!([2.5, 5.01, 6.].map(|t| drift(&keys, t).map(|v| v.x)), [Some(2.5), None, Some(0.)]);
        assert_eq!(drift(&[], 1.), None);
        let mut r = Rules::read(&node, &Value::Null);
        assert!(r.moves() && r.stays() && r.still());
        r.carry(Vec3::X * 3.);
        assert_eq!(r.far(Vec3::ZERO), Some(4.));
    }

    #[test]
    fn a_front_stays_in_a_wider_picture() {
        // Seen until the lens turns 109 degrees away, then its other side.
        let part = |angle| Rules { solid: true, angle: Some(angle), ..Rules::read(&Value::Null, &Value::Null) };
        let front = part([1., 0., 104_f32.to_radians().cos(), 114_f32.to_radians().cos()]);
        let back = part([1., 0., 114_f32.to_radians().cos(), 104_f32.to_radians().cos()]);
        let shown = |part: &Rules, turn: f32, wide| {
            let eye = Vec2::from_angle(turn.to_radians()) * 4.;
            part.opacity(&Scene::new([eye.x, 1., eye.y], [0., 1., 0.], 0.7), None, None, wide)
        };
        let much = wide(2. * (25_f32.to_radians().tan() * 0.75).atan(), 20. / 9.);
        assert!((0.2..0.3).contains(&much) && wide(0.7, 4. / 3.) < 0.02);
        assert_eq!([100., 107., 112.].map(|t| shown(&front, t, 0.)), [1., 1., 0.]);
        assert_eq!([112., 120., 126.].map(|t| shown(&front, t, much)), [1., 1., 0.]);
        assert_eq!([107., 112.].map(|t| shown(&back, t, much)), [0., 1.]);
    }

    #[test]
    fn multiplied_layers_become_black_or_white_sheets() {
        let half = |kind: &str| {
            let mut t = [9, 9, 9, 64, 9, 9, 9, 128, 9, 9, 9, 255];
            texels(kind, &mut t);
            [t[3], t[7], t[11]]
        };
        assert_eq!(half("shade"), [191, 127, 0]);
        assert_eq!(half("shade_raw"), [127, 0, 0]);
        assert_eq!(half("shine"), [0, 0, 126]);
    }

    #[test]
    fn a_reflection_keeps_its_light_as_a_sheet() {
        for (from, gain) in [([10, 40, 80, 200], 1.), ([90, 90, 30, 128], 1.5), ([0, 0, 0, 255], 1.)] {
            let mut t = from;
            screen(&mut t, gain);
            for k in 0..3 {
                let added = f32::from(from[k]) * f32::from(from[3]) / 255. * gain;
                let sheet = f32::from(t[k]) * f32::from(t[3]) / 255.;
                assert!((added - sheet).abs() < 2., "{from:?} {t:?}");
            }
        }
        let (light, alpha) = average(&[255, 255, 255, 255, 255, 0, 0, 0]);
        assert_eq!((light, alpha), (0.5, 0.5));
    }

    #[test]
    fn a_film_fills_its_sheet() {
        let im = model::Image { name: String::new(), width: 64, height: 32, rgba: vec![7; 64 * 32 * 4] };
        for (n, grid) in [(32, [4, 8]), (100, [5, 20]), (3, [1, 3])] {
            let (sheet, found) = film(&vec![&im; n]).unwrap();
            assert_eq!(found, grid);
            assert_eq!((sheet.width, sheet.height), (64 * grid[0], 32 * grid[1]));
            assert!(sheet.rgba.iter().all(|&v| v == 7));
        }
    }

    #[test]
    fn numbered_nodes_follow_the_break_scripts() {
        let prop = |intact, broken| Prop { intact, broken, pieces: vec![9, 301], ..Default::default() };
        let tough =
            Prop { tough: true, fresh: vec![20], cracked: vec![21], chips: vec![22, 23], ..prop(vec![23], vec![]) };
        let props = [prop(vec![3, 9], vec![4]), prop(vec![5], vec![]), tough];
        for (name, want) in [
            ("t4", vec![State::Always]),
            ("t4_DSNID3", vec![State::Intact(0)]),
            ("t4_DSNID4_DRWOFF", vec![State::Broken(0)]),
            ("t4_DSNID9", vec![State::Intact(0), State::Piece(0, 7)]),
            ("t4_DSNID301", vec![State::Whole(7), State::Piece(0, 7)]),
            ("t4_DSNID301_DRWOFF", vec![State::Piece(0, 7)]),
            ("t4_DSNID77_DRWOFF", vec![]),
            ("t4_DSNID77", vec![State::Always]),
            ("t4_DSNID20", vec![State::Fresh(2)]),
            ("t4_DSNID21_DRWOFF", vec![State::Cracked(2)]),
            ("t4_DSNID22_DRWOFF", vec![State::Piece(4, 0)]),
            ("t4_DSNID23", vec![State::Intact(2), State::Piece(4, 0)]),
        ] {
            assert_eq!(states(name, &props), want, "{name}");
        }
        // A part of a cracked object stays while its chips fly.
        let mut wear = Wear { cracked: 4, burst: Some((Vec3::ZERO, Vec2::X, 0)), prop: 2, ..Default::default() };
        let shown = |wear: &Wear| -> Vec<bool> {
            let all = [State::Fresh(2), State::Cracked(2), State::Intact(2), State::Piece(4, 0), State::Piece(0, 4)];
            all.map(|s| wear.shows(s)).to_vec()
        };
        assert_eq!(shown(&wear), [false, true, true, true, false]);
        wear.broken = 4;
        assert_eq!(shown(&wear), [false, false, false, false, true]);
    }

    #[test]
    fn only_a_wall_in_the_way_shortens_the_view() {
        let walls = [[-1., 3., 1., 3.], [4., 1., 4., -1.]];
        assert_eq!(exit(&walls, &[Vec2::ZERO], Vec2::Y * 5.), 3.);
        assert_eq!(exit(&walls, &[Vec2::X * 2.], Vec2::Y * 5.), f32::INFINITY);
        assert_eq!(exit(&walls, &[Vec2::ZERO], -Vec2::Y * 5.), f32::INFINITY);
    }
}
