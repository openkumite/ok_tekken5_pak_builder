//! Without MSAA, mipmapped translucent sheets show their triangle edges on
//! Metal. Use OpenKumite's base-level sampler in the Original preset. It
//! repeats horizontally but clamps vertically, so pack all visible vertical
//! repeats into one image and remap V without breaking interpolation.
use super::{Filter, Vec2, model};
use anyhow::{Context, Result};
use std::ops::Range;

#[derive(Clone, Copy, Default)]
pub(super) struct Layer {
    origin: f32,
    periods: u32,
}

// One texture can serve several meshes. Measure only referenced vertices.
pub(super) fn ranges(
    m: &model::ModelData,
    moonlit: bool,
    looks: &[Option<&serde_json::Value>],
) -> Result<Vec<Option<Range<f32>>>> {
    let mut ranges = vec![None; looks.len()];
    for p in &m.prims {
        let texture = p.texture.context("untextured surface")?;
        let mat = looks.get(texture).copied().flatten().context("missing material")?;
        let grass = moonlit && m.nodes[p.node as usize].name.contains("MATRIX");
        if !grass && mat["alphaMode"] != "BLEND" {
            continue;
        }
        let start = p.first_index as usize;
        for &i in m.indices.get(start..start + p.count as usize).context("bad triangle list")? {
            let v = m.vertices.get(i as usize).context("bad vertex")?.uv[1];
            let span = ranges[texture].get_or_insert(v..v);
            span.start = span.start.min(v);
            span.end = span.end.max(v);
        }
    }
    Ok(ranges)
}

impl Layer {
    pub(super) fn prepare(image: &mut model::Image, span: Range<f32>, scrolling: bool) -> Self {
        // Extra period for any phase of a moving sheet. Limit allocation
        // even for extreme coordinates such as Acid Rain's effect meshes.
        let origin = span.start.floor();
        let count = (span.end.ceil() - origin).max(1.) + f32::from(scrolling);
        if !(1.0..=16.0).contains(&count) || image.height > 4096 / count as u32 {
            return Self::default();
        }
        let periods = count as u32;
        // Pre-interpolate small cloud and mist textures for the nearest
        // sampler. Cap the expansion on already detailed stage pictures.
        let scale = match image.width.max(image.height) {
            0..=128 => 3,
            129..=512 => 2,
            _ => 1,
        };
        if scale > 1 && image.height * periods * scale <= 4096 {
            let src = image::ImageBuffer::<image::Rgba<u8>, _>::from_raw(image.width, image.height, &image.rgba[..]);
            if let Some(src) = src {
                image.width *= scale;
                image.height *= scale;
                image.rgba =
                    image::imageops::resize(&src, image.width, image.height, image::imageops::FilterType::Triangle)
                        .into_raw();
            }
        }
        if periods > 1 {
            image.rgba = image.rgba.repeat(periods as usize);
            image.height *= periods;
        }
        Self { origin, periods }
    }

    pub(super) fn filter(self) -> Filter {
        if self.periods == 0 { Filter::Smooth } else { Filter::Sharp }
    }

    pub(super) fn uv(self, uv: [f32; 2], offset: Vec2) -> [f32; 2] {
        if self.periods == 0 {
            return (Vec2::from(uv) + offset).into();
        }
        // Wrap the shared scroll, never the individual vertices. Opposite
        // corners at V=0 and V=1 must still span an entire texture.
        [uv[0] + offset.x, (uv[1] - self.origin + offset.y.rem_euclid(1.)) / self.periods as f32]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> model::Image {
        model::Image { name: String::new(), width: 1, height: 2, rgba: vec![0, 0, 0, 0, 255, 255, 255, 255] }
    }

    #[test]
    fn ice_keeps_three_repeats_through_negative_scroll() {
        let mut image = sample();
        let layer = Layer::prepare(&mut image, -3.0..0.0, true);
        assert_eq!(layer.filter(), Filter::Sharp);
        assert_eq!((image.width, image.height), (3, 24));
        let tile = image.rgba.len() / 4;
        assert!(image.rgba.chunks_exact(tile).all(|copy| copy == &image.rgba[..tile]));
        for phase in [-12.25, -0.25, 0.75, 3.75] {
            let shift = Vec2::new(0.25, phase);
            assert_eq!(layer.uv([0., -3.], shift), [0.25, 0.1875]);
            assert_eq!(layer.uv([2., 0.], shift), [2.25, 0.9375]);
        }
    }

    #[test]
    fn cloud_sheet_spans_the_full_image_and_extreme_ranges_fall_back() {
        let mut image = sample();
        let layer = Layer::prepare(&mut image, 0.0..1.0, false);
        assert_eq!(layer.filter(), Filter::Sharp);
        assert_eq!(layer.uv([1., 1.], Vec2::ZERO), [1., 1.]);
        let mut image = sample();
        let huge = Layer::prepare(&mut image, 0.0..1.4e11, false);
        assert_eq!(huge.filter(), Filter::Smooth);
        assert_eq!(huge.uv([1., -2.], Vec2::Y), [1., -1.]);
        assert_eq!(image.rgba, sample().rgba);
    }
}
