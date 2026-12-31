//! What a room is made of: triangles to stand on, to be stopped by and to
//! look past. Metres, with several floors above each other.
use glam::{Mat4, Vec2, Vec3, Vec3Swizzles};

const CELL: f32 = 2.;
// A ledge up to here is climbed in passing.
pub const STEP: f32 = 0.42;
// Steeper than this is a wall.
const FLAT: f32 = 0.55;

#[derive(Clone)]
struct Tri {
    p: [Vec3; 3],
    n: Vec3,
    lo: Vec3,
    hi: Vec3,
}

#[derive(Clone, Default)]
pub struct Solid {
    tris: Vec<Tri>,
    lo: Vec3,
    hi: Vec3,
    // Cells across and along, with the triangles over each.
    size: [usize; 2],
    cells: Vec<Vec<u32>>,
}

impl Solid {
    pub fn new(list: &[[[f32; 3]; 3]], at: Mat4) -> Self {
        let mut s = Self { lo: Vec3::splat(f32::MAX), hi: Vec3::splat(f32::MIN), ..Default::default() };
        for t in list {
            let p = t.map(|v| at.transform_point3(v.into()));
            let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
            if n == Vec3::ZERO {
                continue;
            }
            let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
            (s.lo, s.hi) = (s.lo.min(lo), s.hi.max(hi));
            s.tris.push(Tri { p, n, lo, hi });
        }
        // Small shapes, like a door, are searched whole.
        if s.tris.len() > 40 {
            s.size = [s.hi.x - s.lo.x, s.hi.z - s.lo.z].map(|w| (w / CELL) as usize + 1);
            s.cells = vec![vec![]; s.size[0] * s.size[1]];
            for (i, t) in s.tris.iter().enumerate() {
                let ([x0, z0], [x1, z1]) = (s.cell(t.lo), s.cell(t.hi));
                for z in z0..=z1 {
                    for x in x0..=x1 {
                        s.cells[z * s.size[0] + x].push(i as u32);
                    }
                }
            }
        }
        s
    }

    fn cell(&self, p: Vec3) -> [usize; 2] {
        let at = |v: f32, n: usize| ((v / CELL).max(0.) as usize).min(n - 1);
        [at(p.x - self.lo.x, self.size[0]), at(p.z - self.lo.z, self.size[1])]
    }

    // Every triangle whose box meets this one. One can come up twice.
    fn near(&self, lo: Vec3, hi: Vec3, mut f: impl FnMut(&Tri)) {
        let apart = |a: Vec3, b: Vec3| a.cmpgt(hi).any() || b.cmplt(lo).any();
        if self.tris.is_empty() || apart(self.lo, self.hi) {
            return;
        }
        if self.cells.is_empty() {
            self.tris.iter().filter(|t| !apart(t.lo, t.hi)).for_each(f);
            return;
        }
        let ([x0, z0], [x1, z1]) = (self.cell(lo), self.cell(hi));
        for z in z0..=z1 {
            for x in x0..=x1 {
                for &i in &self.cells[z * self.size[0] + x] {
                    let t = &self.tris[i as usize];
                    if !apart(t.lo, t.hi) {
                        f(t);
                    }
                }
            }
        }
    }

    /// The highest surface to stand on between these heights over a place.
    /// The disc winds the triangles so that the normal of a floor points down.
    pub fn floor(&self, at: Vec2, low: f32, high: f32) -> Option<f32> {
        let mut best = None;
        self.near(Vec3::new(at.x, low, at.y), Vec3::new(at.x, high, at.y), |t| {
            if t.n.y <= -FLAT
                && let Some(y) = t.over(at)
                && (low..=high).contains(&y)
                && best.is_none_or(|b| y > b)
            {
                best = Some(y);
            }
        });
        best
    }

    /// The lowest surface above, which stops a jump.
    pub fn roof(&self, at: Vec2, low: f32, high: f32) -> Option<f32> {
        let mut best = None;
        self.near(Vec3::new(at.x, low, at.y), Vec3::new(at.x, high, at.y), |t| {
            if t.n.y.abs() >= FLAT
                && let Some(y) = t.over(at)
                && (low..=high).contains(&y)
                && best.is_none_or(|b| y < b)
            {
                best = Some(y);
            }
        });
        best
    }

    /// Move an upright cylinder out of the walls. True: it touched one.
    pub fn push(&self, p: &mut Vec3, radius: f32, tall: f32) -> bool {
        let (low, high) = (p.y + STEP, p.y + tall);
        let reach = Vec3::new(radius, 0., radius);
        let mut touched = false;
        let start = *p;
        self.near((start - reach).with_y(low), (start + reach).with_y(high), |t| {
            if t.n.y.abs() >= FLAT {
                return;
            }
            let Some(q) = t.nearest(p.xz(), low, high) else { return };
            let d = p.xz() - q;
            let gap = d.length();
            if gap >= radius {
                return;
            }
            let side = t.n.xz().normalize_or_zero();
            let away = if gap > 0.001 { d / gap } else { side };
            *p += Vec3::new(away.x, 0., away.y) * (radius - gap);
            touched = true;
        });
        touched
    }

    /// How far along the way the first surface is, from 0 to 1.
    pub fn ray(&self, from: Vec3, to: Vec3) -> f32 {
        let d = to - from;
        let mut best = 1.;
        self.near(from.min(to), from.max(to), |t| {
            let slope = t.n.dot(d);
            if slope.abs() < 1e-9 {
                return;
            }
            let k = t.n.dot(t.p[0] - from) / slope;
            if !(0. ..best).contains(&k) {
                return;
            }
            let q = from + d * k;
            let inside = (0..3).all(|i| (t.p[(i + 1) % 3] - t.p[i]).cross(q - t.p[i]).dot(t.n) >= -1e-5);
            if inside {
                best = k;
            }
        });
        best
    }
}

impl Tri {
    // The height of the plane where the triangle covers this place.
    fn over(&self, at: Vec2) -> Option<f32> {
        let side = self.n.y.signum();
        for i in 0..3 {
            let (a, b) = (self.p[i].xz(), self.p[(i + 1) % 3].xz());
            // A hair over the edge, so that nobody falls through a seam.
            if (b - a).perp_dot(at - a) * side > 0.0005 * (b - a).length() {
                return None;
            }
        }
        let d = at - self.p[0].xz();
        Some(self.p[0].y - (self.n.x * d.x + self.n.z * d.y) / self.n.y)
    }

    // The closest place, seen from above, of the part between two heights.
    fn nearest(&self, at: Vec2, low: f32, high: f32) -> Option<Vec2> {
        let mut cut = [Vec3::ZERO; 9];
        cut[..3].copy_from_slice(&self.p);
        let mut n = 3;
        for (edge, sign) in [(low, 1.), (high, -1.)] {
            let mut next = [Vec3::ZERO; 9];
            let mut m = 0;
            for i in 0..n {
                let (a, b) = (cut[i], cut[(i + 1) % n]);
                let (da, db) = ((a.y - edge) * sign, (b.y - edge) * sign);
                if da >= 0. {
                    next[m] = a;
                    m += 1;
                }
                if (da >= 0.) != (db >= 0.) {
                    next[m] = a + (b - a) * (da / (da - db));
                    m += 1;
                }
            }
            (cut, n) = (next, m);
        }
        let mut best: Option<(f32, Vec2)> = None;
        for i in 0..n {
            let (a, b) = (cut[i].xz(), cut[(i + 1) % n].xz());
            let ab = b - a;
            let k = ((at - a).dot(ab) / ab.length_squared().max(1e-9)).clamp(0., 1.);
            let q = a + ab * k;
            let gap = q.distance_squared(at);
            if best.is_none_or(|(g, _)| gap < g) {
                best = Some((gap, q));
            }
        }
        best.map(|(_, q)| q)
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// A box of twelve triangles.
    pub fn block(lo: [f32; 3], hi: [f32; 3]) -> Vec<[[f32; 3]; 3]> {
        let v = |i: usize| [0, 1, 2].map(|k| if i >> k & 1 == 0 { lo[k] } else { hi[k] });
        [[0, 1, 3, 2], [4, 6, 7, 5], [0, 4, 5, 1], [2, 3, 7, 6], [0, 2, 6, 4], [1, 5, 7, 3]]
            .iter()
            .flat_map(|q| [[v(q[0]), v(q[1]), v(q[2])], [v(q[0]), v(q[2]), v(q[3])]])
            .collect()
    }

    #[test]
    fn floors_lie_above_each_other_and_edges_end_them() {
        let mut list = block([0., -1., 0.], [10., 0., 10.]);
        list.extend(block([0., 3., 0.], [5., 4., 10.]));
        for extra in 0..5 {
            list.extend(block([20. + extra as f32, 0., 0.], [21. + extra as f32, 1., 1.]));
        }
        let s = Solid::new(&list, Mat4::IDENTITY);
        assert!(!s.cells.is_empty());
        let at = Vec2::new(2., 5.);
        assert_eq!(s.floor(at, -0.5, 1.), Some(0.));
        assert_eq!(s.floor(at, 0., 6.), Some(4.));
        assert_eq!(s.roof(at, 0.5, 6.), Some(3.));
        assert_eq!(s.floor(Vec2::new(12., 5.), -9., 9.), None);
        // on the seam between the two halves of the floor
        assert_eq!(s.floor(Vec2::new(5., 5.), -0.5, 1.), Some(0.));
    }

    #[test]
    fn a_wall_stops_and_lets_slide_but_a_step_does_not() {
        let mut list = block([4., 0., -5.], [5., 3., 5.]);
        list.extend(block([-5., 0., -5.], [-4., 0.3, 5.]));
        let s = Solid::new(&list, Mat4::IDENTITY);
        let mut p = Vec3::new(3.8, 0., 1.);
        assert!(s.push(&mut p, 0.35, 1.8));
        assert!((p - Vec3::new(3.65, 0., 1.)).length() < 0.001, "{p}");
        let mut p = Vec3::new(-4.1, 0., 1.);
        assert!(!s.push(&mut p, 0.35, 1.8));
        // over the top of the wall
        let mut p = Vec3::new(3.8, 3., 1.);
        assert!(!s.push(&mut p, 0.35, 1.8));
    }

    #[test]
    fn a_ray_ends_at_the_first_wall_of_a_moved_shape() {
        let s = Solid::new(&block([0.; 3], [1.; 3]), Mat4::from_translation(Vec3::new(4., 0., 0.)));
        let k = s.ray(Vec3::new(0., 0.5, 0.5), Vec3::new(8., 0.5, 0.5));
        assert!((k - 0.5).abs() < 1e-5);
        assert_eq!(s.ray(Vec3::new(0., 2., 0.5), Vec3::new(8., 2., 0.5)), 1.);
        assert_eq!(Solid::default().ray(Vec3::ZERO, Vec3::ONE), 1.);
    }
}
