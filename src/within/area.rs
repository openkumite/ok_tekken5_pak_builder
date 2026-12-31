//! What the player walks on, touches and meets in a room of Devil Within.
use super::{Files, Node, models, text, u32_at};
use crate::book::{Area, Foe, Point, Thing, Zone};
use anyhow::{Context, Result, ensure};

type Triangle = [[f32; 3]; 3];
// Layout keys whose value is the place of a text in the record.
const ROOM: u32 = 0x1b4;
const POINT: u32 = 0x1ed;
const PATH: u32 = 0x1cb;
const PARENT: u32 = 0x32;
const TEXTS: [u32; 4] = [PARENT, ROOM, PATH, POINT];

/// The collision shape at the end of a model, in millimetres.
#[derive(Default)]
struct Shape {
    solid: Vec<Triangle>,
    // Ends and direction of the edges on which somebody can hang.
    ledges: Vec<Triangle>,
}
fn shape(d: &[u8]) -> Result<Shape> {
    let Some(start) = d.windows(4).rposition(|w| w == b"HD51") else { return Ok(Shape::default()) };
    let (mut places, mut corners, mut ends) = (vec![], vec![], vec![]);
    let mut o = start + 8;
    const TAGS: [&[u8]; 5] = [b"INFO", b"BSP ", b"TRI ", b"AEG ", b"PNT "];
    while let Some(tag) = d.get(o..o + 4).filter(|t| TAGS.contains(t)) {
        let n = u32_at(d, o + 4)? as usize;
        let body = d.get(o + 8..o + 8 + n).context("collision shape is cut off")?;
        let real = |b: &[u8]| f32::from_le_bytes([b[0], b[1], b[2], b[3]]);
        let corner = |t: &[u8], i: usize| usize::from(u16::from_le_bytes([t[2 * i], t[2 * i + 1]]));
        match tag {
            b"PNT " => {
                places =
                    body.as_chunks::<12>().0.iter().map(|p| [real(p), real(&p[4..]), real(&p[8..])]).collect::<Vec<_>>()
            }
            b"TRI " => {
                corners = body.as_chunks::<8>().0.iter().map(|t| [0, 1, 2].map(|i| corner(t, i))).collect();
            }
            // Their number, then two corners, a direction and a kind for each.
            b"AEG " if n > 8 => {
                let all = body[2..].as_chunks::<8>().0.iter().take(corner(body, 0));
                ends = all.filter(|e| corner(*e, 3) == 3).map(|e| [0, 1, 2].map(|i| corner(e, i))).collect();
            }
            _ => {}
        }
        o += 8 + n;
    }
    let place = |i: usize| places.get(i).copied().context("collision corner is missing");
    let all = |list: Vec<[usize; 3]>| -> Result<Vec<Triangle>> {
        list.into_iter().map(|t| Ok([place(t[0])?, place(t[1])?, place(t[2])?])).collect()
    };
    Ok(Shape { solid: all(corners)?, ledges: all(ends)? })
}

/// The matrix of a record with its place in metres.
fn matrix(node: &Node) -> [f32; 16] {
    std::array::from_fn(|k| node.float(k as u32 + 1) * if (12..15).contains(&k) { 0.001 } else { 1. })
}
fn place(m: &[f32; 16], p: [f32; 3]) -> [f32; 3] {
    std::array::from_fn(|i| p[0] * m[i] + p[1] * m[4 + i] + p[2] * m[8 + i] + m[12 + i])
}
// Back into the space of a matrix, whose axes are then divided by `half`.
fn inverse(m: &[f32; 16], half: [f32; 3]) -> Result<[f32; 16]> {
    let a = |r: usize, c: usize| m[4 * (r % 3) + c % 3];
    let minor = |r: usize, c: usize| a(r + 1, c + 1) * a(r + 2, c + 2) - a(r + 1, c + 2) * a(r + 2, c + 1);
    let size: f32 = (0..3).map(|c| a(0, c) * minor(0, c)).sum();
    ensure!(size.abs() > 1e-9 && half.iter().all(|h| *h > 0.), "a zone without a size");
    let mut out = [0.; 16];
    for r in 0..3 {
        for c in 0..3 {
            out[4 * r + c] = minor(c, r) / size / half[c];
        }
    }
    for c in 0..3 {
        out[12 + c] = -(0..3).map(|r| m[12 + r] * out[4 * r + c]).sum::<f32>();
    }
    out[15] = 1.;
    Ok(out)
}

pub fn read(evb: &[u8], nodes: &[Node], meshes: &Files, bare: &Files, script: &[u8]) -> Result<Area> {
    let mut area = Area { script: script.to_vec(), ..Default::default() };
    let mut chamber = String::new();
    for node in nodes {
        if node.kind == 1 && node.name.starts_with("chamber") {
            chamber = node.name.clone();
        }
        let at = matrix(node);
        let pos = [at[12], at[13], at[14]];
        let facing = [at[8], at[10]];
        let values = || {
            let numbers = node.values.iter().filter(|(k, _)| **k > 16 && !TEXTS.contains(k));
            numbers.map(|(k, v)| (*k as u16, *v)).collect()
        };
        let label = |key| {
            let place = node.values.get(&key).map(|v| text(evb, node.at + *v as usize)).transpose();
            place.map(|t| t.filter(|t| !t.is_empty()))
        };
        // Some doors have a shape of their own beside the one of the model.
        let shape = || -> Result<Shape> {
            let mut all = Shape::default();
            for model in models(node, meshes) {
                // Only the seat of a pendulum is in anybody's way.
                if model.contains("pendulum") && model.contains("_a00") {
                    continue;
                }
                let s = shape(bare.get(&model).unwrap_or(&meshes[&model])).with_context(|| model.clone())?;
                all.solid.extend(s.solid);
                all.ledges.extend(s.ledges);
            }
            Ok(all)
        };
        match node.kind {
            2 | 3 => {
                let shape = shape()?;
                let world = shape.solid.into_iter().map(|t| t.map(|p| place(&at, p.map(|v| v * 0.001))));
                // A fence around the middle of the fourth boss room keeps only the enemies in.
                if node.name.contains("Enemy") || node.name.contains("hitBoss") {
                    area.fence.extend(world);
                    continue;
                }
                let owner = if node.kind == 2 { chamber.as_str() } else { "" };
                if area.chambers.last().is_none_or(|(name, _)| name != owner) {
                    area.chambers.push((owner.into(), area.solid.len() as u32));
                }
                area.solid.extend(world);
                area.ledges.extend(shape.ledges.into_iter().map(|[a, b, out]| {
                    let far = place(&at, out);
                    let way = [0, 1, 2].map(|i| far[i] - at[12 + i]);
                    [place(&at, a.map(|v| v * 0.001)), place(&at, b.map(|v| v * 0.001)), way]
                }));
            }
            4 => area.things.push(Thing {
                name: node.name.clone(),
                at,
                solid: shape()?.solid.into_iter().map(|t| t.map(|p| p.map(|v| v * 0.001))).collect(),
                values: values(),
                room: label(ROOM)?,
                // A platform moves along a path, whose points have its name.
                point: label(POINT)?.or(label(PATH)?),
            }),
            12 => {
                let round = node.name.contains("cylinder");
                let half = if round {
                    [node.float(0xee) * 0.5, node.float(0xed), node.float(0xed)]
                } else {
                    [0xef, 0xf0, 0xf1].map(|k| node.float(k) * 0.5)
                };
                let into = inverse(&at, half).with_context(|| node.name.clone())?;
                area.zones.push(Zone { name: node.name.clone(), into, round });
            }
            16 => area.points.push(Point { name: node.name.clone(), chamber: node.parent.clone(), pos, facing }),
            17 => area.foes.push(Foe {
                name: node.name.clone(),
                group: node.parent.clone(),
                pos,
                facing,
                values: values(),
            }),
            _ => {}
        }
    }
    ensure!(!area.solid.is_empty() && !area.points.is_empty(), "a room without a floor or an entrance");
    Ok(area)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_zone_knows_what_lies_inside() {
        // turned a quarter, 4 by 2 by 6 metres
        let m = [0., 0., 2., 0., 0., 1., 0., 0., -1., 0., 0., 0., 10., 5., 7., 1.];
        let into = inverse(&m, [1., 1., 3.]).unwrap();
        assert_eq!(place(&into, [10., 5., 7.]), [0.; 3]);
        assert_eq!(place(&into, [10., 6., 9.]), [1., 1., 0.]);
        assert_eq!(place(&into, [7., 4., 7.]), [0., -1., 1.]);
        assert!(inverse(&[0.; 16], [1.; 3]).is_err());
    }

    #[test]
    fn a_shape_is_read_from_the_end_of_a_model() {
        let mut d = b"NUDP....HD51\0\0\0\0".to_vec();
        d.extend(b"TRI \x08\0\0\0\x02\0\0\0\x01\0\0\0PNT \x24\0\0\0");
        for v in [0f32, 0., 0., 1., 2., 3., 4., 5., 6.] {
            d.extend(v.to_le_bytes());
        }
        assert_eq!(shape(&d).unwrap().solid, [[[4., 5., 6.], [0., 0., 0.], [1., 2., 3.]]]);
        assert!(shape(b"NUDP").unwrap().solid.is_empty());
        let end = d.len() - 4;
        assert!(shape(&d[..end]).is_err());
    }
}
