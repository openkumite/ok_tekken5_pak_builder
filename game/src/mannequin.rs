//! Command demonstrations use a neutral backdrop and a jointed practice target.
//! Pose the segments on the opponent's animated joints, including throw reactions.
use super::*;

const WHITE: u32 = IMPACT + 40;
const FLOOR: u32 = WHITE + 1;
const DUMMY: u32 = WHITE + 2;
const SKY: [u8; 3] = [10, 60, 73];
const SIDES: u32 = 8;
#[derive(Default)]
pub(super) struct Studio {
    floor: bool,
    dummy: bool,
}

impl Studio {
    pub fn backdrop(&mut self, s: &mut Scene) -> Result<()> {
        if !self.floor {
            ensure!(scene::material(WHITE, [1, 1], Filter::Sharp, &[255; 4]), "Missing studio material");
            let mut vs = Vec::new();
            let mut ix = Vec::new();
            // The fight axis can rotate through a full turn. Fade the
            // grid on all sides beyond the camera and fighter bounds.
            const PITCH: f32 = 0.92;
            for row in -16..16 {
                let mut quad = |x: f32, z: f32, w: f32, h: f32, shade: f32, top: f32| {
                    let i = vs.len() as u32;
                    for (x, z) in [(x, z), (x, z + h), (x + w, z + h), (x + w, z)] {
                        let fade = ((x.hypot(z) - 4.) / 6.).clamp(0., 1.);
                        let [r, g, b] = SKY.map(|c| shade * (1. - fade) + fade * f32::from(c) / 255.);
                        vs.push(Vertex {
                            pos: [x, top, z],
                            normal: [0., 1., 0., 0.],
                            color: [r, g, b, 1.],
                            ..Default::default()
                        });
                    }
                    ix.extend([i, i + 1, i + 2, i, i + 2, i + 3]);
                };
                let z = row as f32 * PITCH;
                for col in -16..16 {
                    let x = col as f32 * PITCH;
                    quad(x, z, PITCH, PITCH, 0.61, -0.002);
                    quad(x + 0.084, z + 0.084, PITCH - 0.168, PITCH - 0.168, 0.47, 0.);
                }
            }
            ensure!(scene::mesh(FLOOR, WHITE, Surface::Scenery, false, &vs, &ix), "Missing practice floor");
            self.floor = true;
        }
        s.background = Some(SKY);
        s.meshes.push(FLOOR);
        Ok(())
    }
    pub fn draw(&mut self, s: &mut Scene, model: &ModelData, bones: &[Mat4], facing: Vec2) -> Result<()> {
        ensure!(bones.len() >= 23, "Incomplete training skeleton");
        let at = |i: usize| (bones[i] * model.inverse_bind[i].inverse()).w_axis.truncate();
        let mut vs = Vec::with_capacity(2048);
        let mut ix = Vec::new();
        // The blue panels follow the target as it turns. Use its animated
        // shoulders so that the front and back stay distinct during throws.
        let up = (at(5) - at(0)).normalize_or(Vec3::Y);
        let forward = Vec3::new(facing.x, 0., facing.y);
        let across = (at(8) - at(12)).normalize_or(Vec3::Z);
        let front = up.cross(across).normalize_or(forward);
        let mut segment = |start: Vec3, end: Vec3, r: f32| {
            let axis = (end - start).normalize_or(Vec3::Y);
            let u = axis.cross(front).normalize_or(axis.any_orthonormal_vector());
            let v = axis.cross(u);
            let ring = |i: u32| {
                let (a, b) = (std::f32::consts::TAU * i as f32 / SIDES as f32).sin_cos();
                u * b + v * a
            };
            for i in 0..SIDES {
                let a = ring(i);
                let b = ring(i + 1);
                let n = (a + b).normalize();
                let p = vs.len() as u32;
                let color = if n.dot(across) > 0.3 { [0.14, 0.49, 0.66, 1.] } else { [0.72, 0.72, 0.72, 1.] };
                for (pos, normal) in [
                    (start + a * r, n),
                    (start + b * r, n),
                    (end + b * r, n),
                    (end + a * r, n),
                    (start, -axis),
                    (start + b * r, -axis),
                    (start + a * r, -axis),
                    (end, axis),
                    (end + a * r, axis),
                    (end + b * r, axis),
                ] {
                    vs.push(Vertex {
                        pos: pos.into(),
                        color,
                        material: [0.06, 12., 0., 1.],
                        normal: normal.extend(0.).into(),
                        ..Default::default()
                    });
                }
                if !self.dummy {
                    ix.extend([0, 1, 2, 0, 2, 3, 4, 5, 6, 7, 8, 9].map(|j| j + p));
                }
            }
        };
        let head = at(6) + up * 0.097;
        segment(at(0) - up * 0.16, at(5) + up * 0.01, 0.204);
        segment(at(5), at(6) + up * 0.22, 0.121);
        segment(head, head + front * 0.198, 0.025);
        for (arm, hip, toe) in [(8, 15, 21), (12, 18, 22)] {
            let hand = at(arm + 2);
            let forearm = (hand - at(arm + 1)).normalize_or(forward);
            segment(at(arm), at(arm + 1), 0.071);
            segment(at(arm + 1), hand, 0.063);
            segment(hand - forearm * 0.01, hand + forearm * 0.137, 0.09);
            segment(at(hip), at(hip + 1), 0.084);
            segment(at(hip + 1), at(hip + 2), 0.074);
            segment(at(hip + 2) - forward * 0.06, at(toe) + forward * 0.055, 0.074);
        }
        if self.dummy {
            ensure!(scene::mesh_move(DUMMY, &vs), "Cannot pose practice dummy");
        } else {
            ensure!(scene::mesh(DUMMY, WHITE, Surface::Actor, true, &vs, &ix), "Missing practice dummy");
            self.dummy = true;
        }
        s.meshes.push(DUMMY);
        Ok(())
    }
}
