//! Carry the model's OPTINFO and MOP settings into fights. The converter
//! bakes them into individual GLB clips, but common moves, reactions and
//! Story performances are decoded separately at runtime.
use crate::drape::{Joint, Rig, Shape};
use anyhow::{Context, Result, ensure};
use ok_tekken5_converter::{
    archive::{Disc, sections, u32_at},
    character::COSTUMES,
    helpers, math, mif, skeleton,
};

pub fn add(disc: &Disc, index: &mut serde_json::Value) -> Result<()> {
    // The last entry is the placeholder, with no model of its own.
    for n in 0..COSTUMES - 1 {
        let model = disc.read(240 + 11 * n)?.with_context(|| format!("missing model {n}"))?;
        let parts = sections(&model)?;
        let ids = mif::joints(parts.get(4).context("missing material table")?)?;
        if ids.is_empty() {
            continue;
        }
        let bones = helpers::rehang(&skeleton::parse(parts[3])?);
        // A few strands are detached, with no parent in the exported rig.
        let mut attached = Vec::new();
        for (id, bone) in ids {
            if let Some(parent) = bones.get(bone).context("bad cloth bone")?.parent {
                attached.push((id, bone, parent));
            }
        }
        let rig = parse(parts.get(13).context("missing MOP section")?, &attached, bones.len())
            .with_context(|| format!("cloth for costume {n}"))?;
        let costume = &mut index["fighters"][n as usize];
        ensure!(costume["costume"] == n, "unexpected costume order");
        costume["cloth"] = serde_json::to_value(rig)?;
    }
    Ok(())
}

fn parse(d: &[u8], ids: &[(u32, usize, usize)], bones: usize) -> Result<Rig> {
    let mut rig = Rig {
        joints: ids
            .iter()
            .map(|&(_, bone, parent)| Joint {
                bone,
                parent,
                drop: 5.,
                keep: 0.987_654,
                stiff: 0.032_258,
                length: 100.,
                limits: [0.; 4],
                flags: 0,
                shapes: vec![],
            })
            .collect(),
        shapes: vec![],
    };
    let head = u32_at(d, 0)?;
    if head & 0xff_ffff != 0x50_4f4d {
        return Ok(rig);
    }
    let version = head >> 24;
    let find = |id| ids.iter().position(|j| j.0 == id);
    let float = |p| -> Result<f32> {
        let f = f32::from_bits(u32_at(d, p)?);
        ensure!(f.is_finite(), "non-finite MOP setting");
        Ok(f)
    };
    let xyz = |p: usize| -> Result<_> { Ok([float(p)?, float(p + 4)?, float(p + 8)?]) };
    let mut p = 4;
    while u32_at(d, p)? == 0 {
        let (kind, on) = (u32_at(d, p + 4)?, u32_at(d, p + 8)?);
        // MOP v3 strings reference OPTINFO IDs instead of array indices.
        let on = if kind == 5 && version > 2 { find(on).unwrap_or(ids.len()) } else { on as usize };
        rig.shapes.push(Shape {
            kind,
            on,
            place: math::trs(xyz(p + 28)?, math::euler_zyx(xyz(p + 12)?)),
            size: xyz(p + 44)?,
        });
        p += 60;
    }
    p += 4;
    while u32_at(d, p)? == 0 {
        let tail = u32_at(d, p + 48)?;
        let count = u32_at(d, p + 52)? as usize;
        let start = p + 56;
        ensure!(count <= (d.len() - start) / 4, "truncated MOP shape list");
        if let Some(i) = find(tail >> 16) {
            let j = &mut rig.joints[i];
            j.drop = float(p + 4)?;
            j.keep = float(p + 8)?;
            j.stiff = float(p + 12)?;
            j.length = float(p + 16)?;
            j.limits = [float(p + 20)?, float(p + 24)?, float(p + 28)?, float(p + 32)?];
            j.flags = tail as u8;
            for k in 0..count {
                let q = u32_at(d, start + k * 4)? as usize;
                let s = rig.shapes.get(q).context("bad MOP shape")?;
                ensure!(s.on < if s.kind == 5 { ids.len() } else { bones }, "bad MOP attachment");
                j.shapes.push(q);
            }
        }
        p = start + 4 * count;
    }
    Ok(rig)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn strings_use_versioned_ids_and_missing_rows_keep_defaults() -> Result<()> {
        let ids = [(8, 2, 0), (13, 3, 2)];
        for (version, target) in [(2, 1), (3, 13)] {
            let mut words = vec![0x50_4f4du32 | version << 24, 0, 5, target];
            words.extend([0; 12]);
            words.extend([u32::MAX, 0, 24f32.to_bits()]);
            words.extend([0; 10]);
            words.extend([8 << 16 | 0x60, 1, 0, u32::MAX - 1]);
            let bytes: Vec<_> = words.into_iter().flat_map(u32::to_le_bytes).collect();
            let rig = parse(&bytes, &ids, 4)?;
            assert_eq!(rig.shapes[0].on, 1);
            assert_eq!(rig.joints[0].shapes, [0]);
            assert_eq!(rig.joints[0].drop, 24.);
            assert_eq!(rig.joints[1].drop, 5.);
            assert_eq!(rig.joints[1].parent, 2);
            assert!(parse(&bytes[..bytes.len() - 8], &ids, 4).is_err());
        }
        Ok(())
    }
}
