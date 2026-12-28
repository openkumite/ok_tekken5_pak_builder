//! Costume section 18 links three groups of materials to ranges of
//! palette-only TIM2 pictures. Store one index map and eight CLUTs per
//! material, so a ranked opponent need not duplicate the costume GLB.
use crate::book::Swatch;
use anyhow::{Context, Result, ensure};
use ok_pak_common::builder::Vfs;
use ok_tekken5_converter::{
    archive::{Disc, sections, u32_at},
    character::COSTUMES,
    tim2,
};
use std::collections::BTreeMap;

fn half(data: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(*data.get(at..).and_then(|s| s.first_chunk()).context("short palette header")?))
}

fn bitmap(data: &[u8], at: usize) -> Result<(&[u8], &[u8])> {
    let h = data.get(at..).context("missing TIM2 header")?;
    let start = usize::from(half(h, 12)?);
    let pixels = u32_at(h, 8)? as usize;
    let bytes = u32_at(h, 4)? as usize;
    let tail = h.get(start..).context("short TIM2 image")?;
    let (image, rest) = tail.split_at_checked(pixels).context("short TIM2 pixels")?;
    Ok((image, rest.get(..bytes).context("short TIM2 palette")?))
}

fn palette(data: &[u8], at: usize, out: &mut Vec<[u8; 4]>) -> Result<()> {
    let (_, colors) = bitmap(data, at)?;
    ensure!(half(data, at + 14)? == 256 && matches!(colors.len(), 768 | 1024), "expected a 256-color palette");
    let stride = colors.len() / 256;
    let csm1 = data[at + 18] & 0x80 == 0;
    for i in 0..256 {
        // GS CSM1 swaps the middle two sets of eight in each block of 32.
        let k = if csm1 && matches!(i & 24, 8 | 16) { i ^ 24 } else { i };
        let c = &colors[k * stride..][..stride];
        let alpha = if stride == 4 { (u16::from(c[3]) * 255 / 128).min(255) as u8 } else { 255 };
        out.push([c[0], c[1], c[2], alpha]);
    }
    Ok(())
}

fn costume(raw: &[u8], config: &[u8]) -> Result<Vec<Swatch>> {
    let pictures: BTreeMap<_, _> = tim2::scan(raw).into_iter().filter_map(|(at, p)| Some((p.id?, at))).collect();
    let mut out = Vec::new();
    for group in 0..3 {
        let offset = 4 + group * 136;
        let default = half(config, offset)?;
        let count = half(config, offset + 2)?;
        let start = u32_at(config, offset + 4)?;
        ensure!(default <= 8 && count <= 32, "bad color group");
        for n in 0..count {
            let texture = u32_at(config, offset + 8 + 4 * usize::from(n))?;
            let &at = pictures.get(&texture).context("missing color group texture")?;
            // Three small 4-bit details have mixed palette formats.
            // Leave them in their original colors.
            if raw[at + 19] != 5 {
                continue;
            }
            let width = half(raw, at + 20)?;
            let height = half(raw, at + 22)?;
            let (pixels, _) = bitmap(raw, at)?;
            ensure!(pixels.len() == usize::from(width) * usize::from(height), "unexpected costume map size");
            let mut colors = Vec::with_capacity(8 * 256);
            for shade in 0..8 {
                let id = start.checked_add(u32::from(n) * 8 + shade).context("invalid palette ID")?;
                palette(raw, *pictures.get(&id).context("missing color choice")?, &mut colors)?;
            }
            out.push(Swatch {
                texture,
                group: group as u8,
                default: default as u8,
                width,
                height,
                indices: pixels.to_vec(),
                colors,
            });
        }
    }
    Ok(out)
}

pub fn add(disc: &Disc, files: &dyn Vfs) -> Result<serde_json::Value> {
    let mut slots = vec![serde_json::Value::Null; COSTUMES as usize];
    for n in 0..COSTUMES {
        let Some(model) = disc.read(240 + 11 * n)? else { continue };
        let parts = sections(&model)?;
        let Some(&config) = parts.get(18).filter(|s| !s.is_empty()) else { continue };
        let maps = costume(parts[1], config).with_context(|| format!("reading costume {n} colors"))?;
        if !maps.is_empty() {
            let file = format!("t5/colors/{n:02}.t5");
            let mut data = b"T5CL".to_vec();
            data.extend(postcard::to_allocvec(&maps)?);
            files.write(&file, &data)?;
            slots[n as usize] = serde_json::json!({"file":file});
        }
    }
    Ok(serde_json::Value::Array(slots))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tim2_palette_swaps_csm1_blocks_and_expands_ps2_alpha() -> Result<()> {
        for (stride, mode) in [(4u32, 0), (3, 0x80)] {
            let mut raw = vec![0; 48];
            raw[4..8].copy_from_slice(&(stride * 256).to_le_bytes());
            raw[12..14].copy_from_slice(&48u16.to_le_bytes());
            raw[14..16].copy_from_slice(&256u16.to_le_bytes());
            raw[18] = mode;
            for i in 0..=255u8 {
                raw.extend_from_slice(&[i, 1, 2, i][..stride as usize]);
            }
            let mut out = vec![];
            palette(&raw, 0, &mut out)?;
            assert_eq!(out.len(), 256);
            assert_eq!(out[255], [255, 1, 2, 255]);
            if mode == 0 {
                assert_eq!(out[0][3], 0);
                assert_eq!(out[8][0], 16);
                assert_eq!(out[48][0], 40);
                assert_eq!(out[64][3], 127);
                assert_eq!(out[128][3], 255);
            } else {
                assert_eq!(out[8], [8, 1, 2, 255]);
                assert_eq!(out[16], [16, 1, 2, 255]);
            }
            raw.pop();
            assert!(palette(&raw, 0, &mut out).is_err());
        }
        Ok(())
    }
}
