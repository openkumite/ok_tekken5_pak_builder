//! Fewer and larger meshes. The engine sets up every mesh anew, and an arena
//! has up to two thousand pieces but few textures. Join pieces with the same
//! texture, and leave out what the lens cannot see. A piece the camera hides
//! alone keeps its own mesh for that moment.
use super::*;
use std::collections::{HashMap, HashSet};

/// A sphere around a piece.
#[derive(Clone, Copy, Debug)]
pub(super) struct Ball {
    pub at: Vec3,
    pub radius: f32,
}
impl Ball {
    pub(super) fn around(points: impl Iterator<Item = Vec3>) -> Option<Self> {
        let (lo, hi) = points
            .fold((Vec3::splat(f32::INFINITY), Vec3::splat(-f32::INFINITY)), |(lo, hi), p| (lo.min(p), hi.max(p)));
        let ball = Self { at: (lo + hi) * 0.5, radius: (hi - lo).length() * 0.5 };
        (ball.at.is_finite() && ball.radius.is_finite()).then_some(ball)
    }
}

/// What the lens can see, with some room at the edges.
pub(super) struct Sight {
    eye: Vec3,
    axes: [Vec3; 3],
    slopes: [f32; 2],
}
impl Sight {
    const ROOM: f32 = 1.12;

    /// None: the picture needs everything.
    pub(super) fn new(s: &Scene, aspect: f32) -> Option<Self> {
        let eye = Vec3::from(s.eye);
        let forward = (Vec3::from(s.target) - eye).normalize_or_zero();
        let right = forward.cross(Vec3::Y).normalize_or_zero();
        let up = (s.fov * 0.5).tan() * Self::ROOM;
        let fits = s.mirror.is_none() && right != Vec3::ZERO && up > 0. && up < 10. && aspect > 0. && aspect < 10.;
        fits.then(|| Self { eye, axes: [right, right.cross(forward), forward], slopes: [up * aspect.max(0.25), up] })
    }

    pub(super) fn sees(&self, ball: Ball) -> bool {
        let [x, y, z] = self.axes.map(|a| a.dot(ball.at - self.eye));
        let inside = |v: f32, slope: f32| v.abs() - z * slope <= ball.radius * (1. + slope * slope).sqrt();
        z > -ball.radius && inside(x, self.slopes[0]) && inside(y, self.slopes[1])
    }
}

/// Where a piece is and the planes of its triangles.
pub(super) struct Shape {
    lo: Vec3,
    hi: Vec3,
    planes: HashSet<[i32; 4]>,
}
impl Shape {
    pub(super) fn new(points: &[Vec3], indices: &[u32]) -> Self {
        let mut this =
            Self { lo: Vec3::splat(f32::INFINITY), hi: Vec3::splat(-f32::INFINITY), planes: HashSet::default() };
        for t in indices.as_chunks::<3>().0 {
            let [a, b, c] = t.map(|i| points[i as usize]);
            this.lo = this.lo.min(a).min(b).min(c);
            this.hi = this.hi.max(a).max(b).max(c);
            let mut n = (b - a).cross(c - a).normalize_or_zero();
            // Both sides of a sheet lie in the same plane.
            if [n.x, n.y, n.z].into_iter().find(|v| v.abs() > 0.01).is_some_and(|v| v < 0.) {
                n = -n;
            }
            let [x, y, z] = [n.x, n.y, n.z].map(|v| (v * 24.).round() as i32);
            // Two cells, so that a number near an edge finds its neighbour.
            let d = (n.dot(a) * 100.).floor() as i32;
            this.planes.extend([[x, y, z, d], [x, y, z, d + 1]]);
        }
        this
    }

    // Both can cover the same point at the same depth. The first drawn wins.
    fn touches(&self, other: &Self) -> bool {
        let gap = Vec3::splat(0.01);
        self.lo.cmple(other.hi + gap).all()
            && other.lo.cmple(self.hi + gap).all()
            && self.planes.iter().any(|p| other.planes.contains(p))
    }
}

/// Which pieces to join, the first member of each group first. A piece
/// without a key stays alone. Joining draws a piece earlier than before, so
/// it may not overtake one that lies in its plane.
pub(super) fn plan<K: Eq + std::hash::Hash + Clone>(pieces: &[(Option<K>, Shape)]) -> Vec<Vec<usize>> {
    let mut groups: Vec<Vec<usize>> = Vec::new();
    let mut open = HashMap::<K, usize>::new();
    let mut start = Vec::with_capacity(pieces.len());
    for (i, (key, shape)) in pieces.iter().enumerate() {
        let group = key.as_ref().and_then(|k| open.get(k).copied());
        if let Some(g) = group {
            let first = groups[g][0];
            let overtakes = (first..i).any(|q| start[q] > first && shape.touches(&pieces[q].1));
            if !overtakes {
                groups[g].push(i);
                start.push(first);
                continue;
            }
        }
        if let Some(k) = key {
            open.insert(k.clone(), groups.len());
        }
        groups.push(vec![i]);
        start.push(i);
    }
    groups
}

/// Several parts of a model in one mesh.
pub(super) struct Batch {
    pub id: u32,
    pub parts: Vec<usize>,
}

/// The meshes to draw in place of the `shown` ones. The parts are in the order
/// of their numbers.
pub(super) fn pack(shown: &[u32], parts: &[Part], batches: &[Batch], sight: Option<&Sight>) -> Vec<u32> {
    let place = |id: u32| parts.binary_search_by_key(&id, |p| p.id).ok();
    let mut on = vec![false; parts.len()];
    for i in shown.iter().filter_map(|id| place(*id)) {
        on[i] = true;
    }
    let sees = |i: usize| match (sight, parts[i].ball) {
        (Some(sight), Some(ball)) => parts[i].away || sight.sees(ball),
        _ => true,
    };
    // The state of each batch: whole, and drawn already.
    let mut whole: Vec<_> = batches.iter().map(|b| (b.parts.iter().all(|i| on[*i]), false)).collect();
    let mut out = Vec::with_capacity(shown.len());
    for &id in shown {
        let Some(i) = place(id) else {
            out.push(id);
            continue;
        };
        match parts[i].batch.map(|b| (&batches[b], &mut whole[b])) {
            Some((batch, (true, done))) => {
                if !std::mem::replace(done, true) && batch.parts.iter().any(|i| sees(*i)) {
                    out.push(batch.id);
                }
            }
            _ => {
                if sees(i) {
                    out.push(id);
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sheet(x: f32, height: f32) -> Shape {
        Shape::new(&[[0., 0.], [1., 0.], [0., 1.]].map(|[a, b]| Vec3::new(x + a, height, b)), &[0, 1, 2])
    }

    #[test]
    fn pieces_join_by_texture_but_never_overtake_one_in_their_plane() {
        // The third piece may pass the second one: another place.
        let apart = [(Some(1), sheet(0., 0.)), (Some(2), sheet(5., 0.)), (Some(1), sheet(9., 0.))];
        assert_eq!(plan(&apart), [vec![0, 2], vec![1]]);
        // It would hide the second one here.
        let covered = [(Some(1), sheet(0., 0.)), (Some(2), sheet(5., 0.)), (Some(1), sheet(5.2, 0.))];
        assert_eq!(plan(&covered), [vec![0], vec![1], vec![2]]);
        // Another height keeps the depth apart.
        let above = [(Some(1), sheet(0., 0.)), (Some(2), sheet(5., 0.)), (Some(1), sheet(5.2, 0.5))];
        assert_eq!(plan(&above), [vec![0, 2], vec![1]]);
        // Drawn with the first piece, the second cannot be overtaken again.
        let alone = [(Some(1), sheet(0., 0.)), (None, sheet(5., 0.)), (Some(1), sheet(5.2, 0.))];
        assert_eq!(plan(&alone).len(), 3);
    }

    #[test]
    fn the_lens_sees_what_reaches_into_the_picture() {
        let s = Scene::new([0., 1., 5.], [0., 1., 0.], 0.7);
        let sight = Sight::new(&s, 2.).unwrap();
        let ball = |x: f32, y: f32, z: f32, radius: f32| Ball { at: Vec3::new(x, y, z), radius };
        assert!(sight.sees(ball(0., 1., 0., 0.1)));
        assert!(!sight.sees(ball(0., 1., 8., 1.)), "behind the eye");
        assert!(sight.sees(ball(0., 1., 8., 4.)), "around the eye");
        assert!(!sight.sees(ball(9., 1., 0., 1.)) && !sight.sees(ball(-9., 1., 0., 1.)));
        assert!(sight.sees(ball(9., 1., 0., 6.)));
        assert!(!sight.sees(ball(0., 9., 0., 1.)));
        // Every point of the picture itself.
        for k in 0..100 {
            let (x, y) = ((k % 10) as f32 / 4.5 - 1., (k / 10) as f32 / 4.5 - 1.);
            let up = 0.35_f32.tan();
            for far in [0.1, 3., 90.] {
                assert!(sight.sees(ball(x * up * 2. * far, 1. + y * up * far, 5. - far, 0.)));
            }
        }
    }
}
