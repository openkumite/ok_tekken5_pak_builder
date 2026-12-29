//! OpenKumite darkens only solid scenery. Ice, haze and light sheets lie
//! over the floor in several arenas and would hide the fighters' shadows.
//! Draw the part of the shadow each sheet covers again, on that sheet.
use super::{Filter, Scene, Shadow, Surface, Vec2, Vec3, Vertex, scene};
use anyhow::{Result, ensure};

// Past the five model slots and the hit effects.
const SHADE: u32 = 6 * 4096;
// Metres a texel, and the reach of the engine's own shadow picture.
const TEXEL: f32 = 0.03;
const REACH: f32 = 2.9;
// Clear of the sheet, too little to see from the side.
const LIFT: f32 = 0.004;

/// A corner of a floor sheet and how much of the floor it hides there.
pub(super) type Corner = (Vec3, f32);

/// The level triangles of a translucent mesh at the fighters' feet.
pub(super) fn level(vertices: &[Vertex], indices: &[u32], opacity: f32) -> Vec<[Corner; 3]> {
    let corner = |i: u32| {
        let v = &vertices[i as usize];
        (Vec3::from(v.pos), (v.color[3] * opacity).clamp(0., 1.))
    };
    let mut out = Vec::new();
    for t in indices.as_chunks::<3>().0 {
        let t = t.map(corner);
        let normal = (t[1].0 - t[0].0).cross(t[2].0 - t[0].0).normalize_or_zero();
        let near = t.iter().all(|(p, _)| (-0.4..=0.12).contains(&p.y));
        if near && normal.y.abs() > 0.8 && t.iter().any(|(_, a)| *a > 0.02) {
            out.push(t);
        }
    }
    out
}

/// The fighters' silhouette along the light, on the plane at height zero.
struct Mask {
    origin: Vec2,
    size: [usize; 2],
    cover: Vec<u8>,
}

// The whole reach on a grid. Whole texels keep the edge from crawling as the
// fighters move, and only the part they cover goes to the engine.
//
// `f32::min` and `max` are library calls in WebAssembly. Tens of thousands of
// triangles pass here in every frame, so compare the numbers instead.
struct Grid {
    corner: Vec2,
    cover: Vec<u8>,
    lo: [i32; 2],
    hi: [i32; 2],
}

// Empty texels around the silhouette, for the soft edge.
const MARGIN: i32 = 3;
const SIDE: i32 = (2. * REACH / TEXEL) as i32 + 2 * MARGIN;

impl Grid {
    fn new(centre: Vec2) -> Self {
        let corner = (centre / TEXEL).round() - (SIDE / 2) as f32;
        Self { corner, cover: vec![0; (SIDE * SIDE) as usize], lo: [SIDE; 2], hi: [0; 2] }
    }

    // A corner of a triangle in texels from the first centre.
    fn texel(&self, p: Vec2) -> [f32; 2] {
        [p.x / TEXEL - self.corner.x - 0.5, p.y / TEXEL - self.corner.y - 0.5]
    }

    fn fill(&mut self, [a, b, c]: [[f32; 2]; 3]) {
        let (mut from, mut to) = ([0; 2], [0; 2]);
        for k in 0..2 {
            let (mut lo, mut hi) = if a[k] < b[k] { (a[k], b[k]) } else { (b[k], a[k]) };
            if c[k] < lo {
                lo = c[k];
            }
            if c[k] > hi {
                hi = c[k];
            }
            from[k] = (lo.ceil() as i32).max(MARGIN);
            to[k] = (hi.floor() as i32).min(SIDE - 1 - MARGIN);
            // Most triangles are smaller than a texel and miss every centre.
            if from[k] > to[k] {
                return;
            }
        }
        let area = (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        if area == 0. || !area.is_finite() {
            return;
        }
        let [a, b, c] = if area > 0. { [a, b, c] } else { [a, c, b] };
        // The distance to an edge at the first texel, and its steps.
        let edge = |a: [f32; 2], b: [f32; 2]| {
            let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
            (dx * (from[1] as f32 - a[1]) - dy * (from[0] as f32 - a[0]), -dy, dx)
        };
        let edges = [edge(a, b), edge(b, c), edge(c, a)];
        for y in from[1]..=to[1] {
            let down = (y - from[1]) as f32;
            let [mut u, mut v, mut w] = edges.map(|(start, _, dy)| start + dy * down);
            let row = (y * SIDE) as usize;
            for cover in &mut self.cover[row + from[0] as usize..=row + to[0] as usize] {
                if u >= 0. && v >= 0. && w >= 0. {
                    *cover = 255;
                }
                u += edges[0].1;
                v += edges[1].1;
                w += edges[2].1;
            }
        }
        for k in 0..2 {
            self.lo[k] = self.lo[k].min(from[k]);
            self.hi[k] = self.hi[k].max(to[k]);
        }
    }

    // None: nobody is in reach.
    fn finish(self) -> Option<Mask> {
        if self.lo[0] > self.hi[0] {
            return None;
        }
        let [x, y] = self.lo.map(|v| v - MARGIN);
        let size = [0, 1].map(|k| (self.hi[k] - self.lo[k] + 1 + 2 * MARGIN) as usize);
        let mut cover = Vec::with_capacity(size[0] * size[1]);
        for row in y..y + size[1] as i32 {
            let from = (row * SIDE + x) as usize;
            cover.extend_from_slice(&self.cover[from..from + size[0]]);
        }
        let origin = (self.corner + Vec2::new(x as f32, y as f32)) * TEXEL;
        Some(Mask { origin, size, cover: soften(&cover, size[0]) })
    }
}

impl Mask {
    fn extent(&self) -> Vec2 {
        Vec2::new(self.size[0] as f32, self.size[1] as f32) * TEXEL
    }
}

// A 1-2-1 filter each way. The outer texels are always empty.
fn soften(cover: &[u8], width: usize) -> Vec<u8> {
    let pass = |src: &[u8], step: usize| -> Vec<u8> {
        let at = |i: Option<usize>| i.and_then(|i| src.get(i)).map_or(0, |v| u16::from(*v));
        (0..src.len())
            .map(|i| ((at(i.checked_sub(step)) + 2 * at(Some(i)) + at(i.checked_add(step))) / 4) as u8)
            .collect()
    };
    pass(&pass(cover, 1), width)
}

// Cut a polygon to a box in the plane of the mask.
fn clip(mut shape: Vec<(Vec2, Corner)>, lo: Vec2, hi: Vec2) -> Vec<(Vec2, Corner)> {
    for (axis, limit, sign) in [(0, lo.x, 1.), (0, hi.x, -1.), (1, lo.y, 1.), (1, hi.y, -1.)] {
        let depth = |p: &(Vec2, Corner)| (p.0[axis] - limit) * sign;
        let mut out = Vec::with_capacity(shape.len() + 1);
        for (i, b) in shape.iter().enumerate() {
            let a = &shape[(i + shape.len() - 1) % shape.len()];
            let (da, db) = (depth(a), depth(b));
            if (da < 0.) != (db < 0.) {
                let t = da / (da - db);
                let (pa, pb) = (a.1, b.1);
                out.push((a.0.lerp(b.0, t), (pa.0.lerp(pb.0, t), pa.1 + (pb.1 - pa.1) * t)));
            }
            if db >= 0. {
                out.push(*b);
            }
        }
        shape = out;
    }
    shape
}

// A sheet of opacity `a` leaves `(1 - a) * k + a` of the light where the
// floor alone would have `k`. The rest of the way is this layer's share.
fn missing(a: f32, k: f32) -> f32 {
    1. - k / ((1. - a) * k + a).max(0.001)
}

#[derive(Default)]
pub(super) struct Shade {
    kept: u32,
    // The last picture's tick, and each sheet with its layer.
    last: Option<(u32, Vec<(u32, u32)>)>,
}

// Each layer goes right after its sheet, before anything that lies above it.
fn cover(meshes: &mut Vec<u32>, layers: &[(u32, u32)]) {
    for &(sheet, id) in layers {
        let at = meshes.iter().position(|v| *v == sheet).map_or(meshes.len(), |i| i + 1);
        meshes.insert(at, id);
    }
}

impl Shade {
    /// The arena changed: draw the next shadow anew.
    pub(super) fn reset(&mut self) {
        self.last = None;
    }

    /// Lay the shadow of the `casters` on the floor `sheets` in the scene.
    pub(super) fn draw<'a>(
        &mut self,
        s: &mut Scene,
        sheets: impl Iterator<Item = (u32, &'a [[Corner; 3]])>,
        casters: impl Iterator<Item = (&'a [Vertex], &'a [u32])>,
    ) -> Result<()> {
        let Some(Shadow { toward, alpha, around, .. }) = s.shadow else { return Ok(()) };
        // The pass costs a phone several milliseconds. Keep each shadow for
        // a second frame, unless the scene cut to another moment.
        if let Some((tick, layers)) = self.last.take()
            && s.tick.checked_sub(tick).is_some_and(|t| t <= 3)
        {
            cover(&mut s.meshes, &layers);
            return Ok(());
        }
        let lean = Vec2::new(toward[0], toward[2]) / toward[1].max(0.1);
        let flat = |p: Vec3| Vec2::new(p.x, p.z) - lean * p.y;
        let sheets: Vec<_> = sheets.filter(|(id, t)| !t.is_empty() && s.meshes.contains(id)).collect();
        if sheets.is_empty() {
            return Ok(());
        }
        let [a, b] = around.map(Vec3::from);
        let mut grid = Grid::new(flat((a + b) * 0.5));
        let mut points = Vec::new();
        for (vertices, indices) in casters {
            points.clear();
            points.extend(vertices.iter().map(|v| grid.texel(flat(v.pos.into()))));
            for t in indices.as_chunks::<3>().0 {
                grid.fill(t.map(|i| points[i as usize]));
            }
        }
        let Some(mask) = grid.finish() else { return Ok(()) };
        let mut texels = vec![0; mask.cover.len() * 4];
        for (texel, a) in texels.as_chunks_mut::<4>().0.iter_mut().zip(&mask.cover) {
            texel[3] = *a;
        }
        let size = mask.size.map(|v| v as u32);
        ensure!(scene::material(SHADE, size, Filter::Smooth, &texels), "Cannot load the floor shadow");
        let (lo, extent) = (mask.origin, mask.extent());
        let mut layers = Vec::new();
        for (sheet, triangles) in sheets {
            let (mut vertices, mut indices) = (Vec::new(), Vec::new());
            for t in triangles {
                let t = t.map(|c| (flat(c.0), c));
                let [a, b, c] = t.map(|v| v.0);
                let (from, to) = (a.min(b).min(c), a.max(b).max(c));
                if from.cmpgt(lo + extent).any() || to.cmplt(lo).any() {
                    continue;
                }
                let shape = clip(t.to_vec(), lo, lo + extent);
                let first = vertices.len() as u32;
                for i in 2..shape.len() as u32 {
                    indices.extend([first, first + i - 1, first + i]);
                }
                vertices.extend(shape.into_iter().map(|(q, (p, a))| Vertex {
                    pos: (p + Vec3::Y * LIFT).into(),
                    normal: [0., 1., 0., 0.],
                    uv: ((q - lo) / extent).into(),
                    color: [1., 1., 1., missing(a, 1. - alpha)],
                    material: [1.; 4],
                }));
            }
            if indices.is_empty() {
                continue;
            }
            let id = SHADE + layers.len() as u32;
            ensure!(scene::mesh(id, SHADE, Surface::Translucent, false, &vertices, &indices), "Cannot shade the floor");
            layers.push((sheet, id));
        }
        cover(&mut s.meshes, &layers);
        let count = layers.len() as u32;
        for id in count..self.kept {
            scene::mesh(SHADE + id, 0, Surface::Scenery, false, &[], &[]);
        }
        self.kept = count;
        self.last = Some((s.tick, layers));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_covered_floor_ends_as_dark_as_a_bare_one() {
        for k in [0.45, 0.48, 0.9] {
            assert!(missing(0., k).abs() < 1e-6);
            for a in [0.1, 0.5, 1.] {
                let seen = (1. - a) * k + a;
                assert!((seen * (1. - missing(a, k)) - k).abs() < 1e-5);
            }
        }
    }

    fn mask(triangles: &[[Vec2; 3]], centre: Vec2) -> Option<Mask> {
        let mut grid = Grid::new(centre);
        for t in triangles {
            let t = t.map(|p| grid.texel(p));
            grid.fill(t);
        }
        grid.finish()
    }

    #[test]
    fn overlapping_limbs_cover_the_floor_once_with_a_clear_border() {
        let t = [Vec2::ZERO, Vec2::new(0.6, 0.), Vec2::new(0., 0.6)];
        let one = mask(&[t], Vec2::ZERO).unwrap();
        let two = mask(&[t, [t[0], t[2], t[1]], t], Vec2::ZERO).unwrap();
        assert_eq!(one.cover, two.cover);
        let [w, h] = one.size;
        for (i, v) in one.cover.iter().enumerate() {
            let (x, y) = (i % w, i / w);
            assert!(*v == 0 || (x > 0 && y > 0 && x + 1 < w && y + 1 < h));
            // Dark inside the triangle, clear outside it.
            let p = one.origin + (Vec2::new(x as f32, y as f32) + 0.5) * TEXEL;
            let depth = p.x.min(p.y).min((0.6 - p.x - p.y) * 0.707);
            assert!(depth < 2. * TEXEL || *v == 255, "{p}");
            assert!(depth > -2. * TEXEL || *v == 0, "{p}");
        }
        assert!(mask(&[], Vec2::ZERO).is_none());
        assert!(mask(&[t], Vec2::splat(50.)).is_none());
        assert!(mask(&[[Vec2::NAN; 3]], Vec2::ZERO).is_none());
        // A shape past the reach is cut, still with a clear border.
        let far = mask(&[t.map(|p| p * 90. - 20.)], Vec2::ZERO).unwrap();
        assert_eq!(far.size, [SIDE as usize; 2]);
        assert!(far.cover[..far.size[0]].iter().all(|v| *v == 0));
    }

    #[test]
    fn sheets_are_cut_to_the_mask() {
        let c = |x: f32, z: f32| (Vec2::new(x, z), (Vec3::new(x, 0., z), 0.5));
        let shape = clip(vec![c(-9., -9.), c(9., -9.), c(0., 9.)], Vec2::splat(-1.), Vec2::splat(1.));
        assert_eq!(shape.len(), 4);
        for (q, (p, a)) in shape {
            assert!(q.abs().max_element() < 1.0001 && (a - 0.5).abs() < 1e-5);
            assert!((p.x - q.x).abs() < 1e-5 && (p.z - q.y).abs() < 1e-5);
        }
        assert!(clip(vec![c(5., 5.), c(6., 5.), c(5., 6.)], Vec2::splat(-1.), Vec2::splat(1.)).is_empty());
    }

    #[test]
    fn a_shadow_lasts_two_frames_and_ends_at_a_cut() {
        use std::{cell::Cell, rc::Rc};
        let drawn = Rc::new(Cell::new(0));
        let seen = drawn.clone();
        kumite_sdk::set_handler(move |call| {
            if let kumite_sdk::Call::Mesh { .. } = call {
                seen.set(seen.get() + 1);
            }
            Some(vec![])
        });
        let v = |x: f32, y: f32, z: f32| Vertex { pos: [x, y, z], color: [1.; 4], ..Default::default() };
        let ground = level(&[v(-9., 0., -9.), v(9., 0., -9.), v(0., 0., 9.)], &[0, 1, 2], 0.5);
        let body = [v(0., 0., 0.), v(0.5, 1., 0.), v(0., 1., 0.5)];
        let mut shade = Shade::default();
        let mut draw = |tick: u32, reset: bool| {
            let mut s = Scene::new([0., 1., 4.], [0.; 3], 0.6);
            s.tick = tick;
            s.meshes = vec![7, 8, 9];
            s.shadow = Some(Shadow { toward: [0.36, 0.84, 0.4], floor: 0., alpha: 0.52, around: [[0.; 3]; 2] });
            if reset {
                shade.reset();
            }
            shade.draw(&mut s, [(8, &ground[..])].into_iter(), [(&body[..], &[0, 1, 2][..])].into_iter()).unwrap();
            assert_eq!(s.meshes, [7, 8, SHADE, 9]);
            drawn.get()
        };
        assert_eq!([(10, false), (11, false), (12, false), (13, false)].map(|(t, r)| draw(t, r)), [1, 1, 2, 2]);
        assert_eq!([(14, false), (2, false), (60, false), (61, true)].map(|(t, r)| draw(t, r)), [3, 4, 5, 6]);
    }

    #[test]
    fn only_level_sheets_at_the_feet_take_the_shadow() {
        let v = |pos: [f32; 3]| Vertex { pos, color: [1.; 4], ..Default::default() };
        let at = |y: f32| [v([0., y, 0.]), v([1., y, 0.]), v([0., y, 1.])];
        assert_eq!(level(&at(-0.02), &[0, 1, 2], 0.5)[0][0].1, 0.5);
        assert!(level(&at(1.), &[0, 1, 2], 0.5).is_empty());
        assert!(level(&at(0.), &[0, 1, 2], 0.).is_empty());
        let wall = [v([0., 0., 0.]), v([1., 0., 0.]), v([0., 0.1, 0.])];
        assert!(level(&wall, &[0, 1, 2], 1.).is_empty());
    }
}
