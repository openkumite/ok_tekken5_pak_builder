//! Menu pictures for the fighters of another disc, in the style of this
//! game: their names in its own letters, their faces in its frames.
use anyhow::{Context, Result, ensure};
use ok_pak_common::builder::Vfs;

#[derive(Clone, Default)]
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub px: Vec<[u8; 4]>,
}

impl Picture {
    fn new(w: usize, h: usize) -> Self {
        Self { w, h, px: vec![[0; 4]; w * h] }
    }
    pub fn read(bytes: &[u8]) -> Result<Self> {
        let mut d = png::Decoder::new(std::io::Cursor::new(bytes));
        d.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = d.read_info()?;
        let mut data = vec![0; r.output_buffer_size().context("picture too large")?];
        let info = r.next_frame(&mut data)?;
        let px: Vec<[u8; 4]> = match info.color_type {
            png::ColorType::Rgba => data.as_chunks::<4>().0.to_vec(),
            png::ColorType::Rgb => data.as_chunks::<3>().0.iter().map(|&[r, g, b]| [r, g, b, 255]).collect(),
            _ => anyhow::bail!("unexpected picture"),
        };
        let (w, h) = (info.width as usize, info.height as usize);
        ensure!(px.len() == w * h && w > 0 && h > 0, "truncated picture");
        Ok(Self { w, h, px })
    }
    pub fn write(&self) -> Result<Vec<u8>> {
        let mut out = vec![];
        let mut e = png::Encoder::new(&mut out, self.w as u32, self.h as u32);
        e.set_color(png::ColorType::Rgba);
        e.set_depth(png::BitDepth::Eight);
        let mut w = e.write_header()?;
        w.write_image_data(self.px.as_flattened())?;
        w.finish()?;
        Ok(out)
    }
    /// These cells of a sheet, each made as large as SIZE, in rows of eight.
    pub fn cells(&self, cell: usize, cells: impl ExactSizeIterator<Item = usize>, size: usize) -> Result<Self> {
        let across = self.w / cell;
        let mut out = Self::new(8 * size, cells.len().div_ceil(8) * size);
        for (n, c) in cells.enumerate() {
            let (left, top) = (c % across * cell, c / across * cell);
            ensure!(top + cell <= self.h, "no picture {c} on this sheet");
            let mut one = Self::new(cell, cell);
            for y in 0..cell {
                let from = (top + y) * self.w + left;
                one.px[y * cell..][..cell].copy_from_slice(&self.px[from..][..cell]);
            }
            let step = cell as f32 / size as f32;
            for y in 0..size {
                for x in 0..size {
                    let p = one.sample((x as f32 + 0.5) * step - 0.5, (y as f32 + 0.5) * step - 0.5);
                    out.px[(n / 8 * size + y) * out.w + n % 8 * size + x] = p.map(|v| v.clamp(0., 255.) as u8);
                }
            }
        }
        Ok(out)
    }
    // The color between pixels. Clear ones do not tint their neighbours.
    fn sample(&self, x: f32, y: f32) -> [f32; 4] {
        let (x, y) = (x.clamp(0., self.w as f32 - 1.), y.clamp(0., self.h as f32 - 1.));
        let (u, v) = (x as usize, y as usize);
        let (fx, fy) = (x - u as f32, y - v as f32);
        let mut out = [0.; 4];
        for (dx, dy, k) in
            [(0, 0, (1. - fx) * (1. - fy)), (1, 0, fx * (1. - fy)), (0, 1, (1. - fx) * fy), (1, 1, fx * fy)]
        {
            let p = self.px[(v + dy).min(self.h - 1) * self.w + (u + dx).min(self.w - 1)].map(f32::from);
            let a = k * p[3];
            for c in 0..3 {
                out[c] += a * p[c];
            }
            out[3] += a;
        }
        if out[3] > 0. {
            for c in 0..3 {
                out[c] /= out[3];
            }
        }
        out
    }
}

// The picture inside the metal frame of a face.
const WINDOW: [usize; 4] = [10, 7, 37, 42];

/// A face in the frame of the select screen. ANY is a face of this game.
pub fn face(any: &Picture, art: &Picture) -> Picture {
    let mut out = any.clone();
    let [left, top, w, h] = WINDOW;
    let scale = (art.w as f32 / w as f32).min(art.h as f32 / h as f32);
    let edge = (art.w as f32 - w as f32 * scale) / 2.;
    for y in 0..h {
        for x in 0..w {
            let at = |v: usize| (v as f32 + 0.5) * scale - 0.5;
            let mut p = art.sample(edge + at(x), at(y));
            p[3] = 255.;
            if let Some(o) = out.px.get_mut((top + y) * any.w + left + x) {
                *o = p.map(|v| v.round() as u8);
            }
        }
    }
    out
}

/// A bust on a canvas of the size of this game's portraits. Its lower edge
/// fades out, for the picture ends at the chest.
pub fn portrait(art: &Picture) -> Picture {
    let mut out = Picture::new(456, 448);
    const SCALE: f32 = 1.55;
    const FADE: f32 = 64.;
    let left = 172. - art.w as f32 * SCALE / 2.;
    let bottom = art.h as f32 * SCALE;
    for y in 0..out.h {
        for x in 0..out.w {
            let (u, v) = (x as f32 - left, y as f32 - 14.);
            if u < 0. || v < 0. || v >= bottom || u >= art.w as f32 * SCALE {
                continue;
            }
            let mut p = art.sample((u + 0.5) / SCALE - 0.5, (v + 0.5) / SCALE - 0.5);
            p[3] *= ((bottom - v) / FADE).clamp(0., 1.);
            out.px[y * out.w + x] = p.map(|v| v.round() as u8);
        }
    }
    out
}

/// The two sizes of name plates.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Font {
    Name,
    Winner,
}
// Where a letter is: the picture, and which of its shapes from the left. A
// shape can hold two letters that touch. Then cut it along a slanted line
// through this place of the middle row and keep the left or the right side.
type Glyph = (char, u32, usize, Option<(f32, bool)>);
const NAMES: [Glyph; 20] = [
    ('J', 19, 0, None),
    ('U', 19, 1, None),
    ('L', 19, 2, None),
    ('I', 19, 3, None),
    ('N', 25, 0, None),
    ('K', 21, 0, None),
    ('G', 21, 3, None),
    ('M', 31, 0, None),
    ('T', 28, 1, None),
    ('S', 28, 0, None),
    ('E', 28, 2, None),
    ('C', 14, 0, None),
    ('H', 14, 1, None),
    ('R', 14, 2, None),
    ('O', 30, 1, None),
    ('W', 16, 1, None),
    ('D', 44, 0, None),
    ('B', 13, 0, None),
    ('V', 44, 2, None),
    ('A', 46, 1, None),
];
const WINNERS: [Glyph; 20] = [
    ('J', 40, 0, None),
    ('U', 40, 1, None),
    ('L', 40, 2, None),
    ('I', 40, 3, None),
    ('N', 47, 2, None),
    ('K', 31, 3, None),
    ('G', 41, 3, None),
    ('M', 29, 5, None),
    ('T', 38, 0, Some((40., false))),
    ('S', 29, 2, None),
    ('E', 46, 1, None),
    ('C', 32, 0, None),
    ('H', 32, 1, None),
    ('R', 32, 2, None),
    ('O', 29, 1, None),
    ('W', 44, 1, None),
    ('D', 31, 1, None),
    ('B', 36, 0, None),
    ('V', 38, 2, None),
    ('A', 42, 1, None),
];

struct Letter {
    // Each pixel of the letter and its outline, with the distance to the
    // letter itself. The place is that of the upright letter.
    dots: Vec<(i32, i32, [u8; 4], f32)>,
    width: i32,
}

impl Font {
    fn slant(self) -> f32 {
        if self == Font::Name { 0.2 } else { 0.4 }
    }
    fn gap(self) -> i32 {
        if self == Font::Name { 3 } else { 5 }
    }
    fn file(self, slot: u32) -> String {
        format!("t5/textures/{}_{slot:02}.png", if self == Font::Name { "0081" } else { "1230" })
    }
    fn inside(self, [r, g, _, a]: [u8; 4]) -> bool {
        if self == Font::Name { a > 200 && r > 150 } else { (121..215).contains(&a) && r < 150 && g < 100 }
    }
    // Cut a letter out of a plate of the disc.
    fn letter(self, files: &dyn Vfs, (name, slot, shape, cut): Glyph) -> Result<Letter> {
        let p = Picture::read(&files.read(&self.file(slot))?)?;
        let ink: Vec<bool> = p.px.iter().map(|&c| self.inside(c)).collect();
        let mut owner = vec![usize::MAX; ink.len()];
        let mut shapes: Vec<Vec<usize>> = vec![];
        for x in 0..p.w {
            for y in 0..p.h {
                let start = y * p.w + x;
                if !ink[start] || owner[start] != usize::MAX {
                    continue;
                }
                let (mut todo, mut all) = (vec![start], vec![]);
                owner[start] = shapes.len();
                while let Some(i) = todo.pop() {
                    all.push(i);
                    let (x, y) = (i % p.w, i / p.w);
                    let near = [
                        (x > 0).then(|| i - 1),
                        (x + 1 < p.w).then(|| i + 1),
                        (y > 0).then(|| i - p.w),
                        (y + 1 < p.h).then(|| i + p.w),
                    ];
                    for n in near.into_iter().flatten() {
                        if ink[n] && owner[n] == usize::MAX {
                            owner[n] = shapes.len();
                            todo.push(n);
                        }
                    }
                }
                // Specks are no letters.
                if all.len() > 12 {
                    shapes.push(all);
                } else {
                    all.iter().for_each(|&i| owner[i] = usize::MAX - 1);
                }
            }
        }
        let upright = |i: usize| (i % p.w) as f32 + self.slant() * ((i / p.w) as f32 - p.h as f32 / 2.);
        let mine = |i: usize| cut.is_none_or(|(at, left)| (upright(i) < at) == left);
        let own: Vec<usize> = shapes
            .get(shape)
            .with_context(|| format!("no letter {name}"))?
            .iter()
            .copied()
            .filter(|&i| mine(i))
            .collect();
        let place = |i: usize| ((i % p.w) as f32, (i / p.w) as f32);
        let far = |i: usize, ink: &mut dyn Iterator<Item = usize>| {
            let (x, y) = place(i);
            ink.map(|k| {
                let (u, v) = place(k);
                (x - u).hypot(y - v)
            })
            .fold(f32::MAX, f32::min)
        };
        let start = own.iter().map(|&i| upright(i)).fold(f32::MAX, f32::min).floor() as i32;
        let end = own.iter().map(|&i| upright(i)).fold(f32::MIN, f32::max).ceil() as i32;
        let mut dots = vec![];
        for (i, &c) in p.px.iter().enumerate().filter(|(_, c)| c[3] > 0) {
            let near = far(i, &mut own.iter().copied());
            // The outline belongs to the closest letter.
            let others = shapes.iter().enumerate().filter(|(k, _)| *k != shape).flat_map(|(_, s)| s.iter().copied());
            let rest = shapes[shape].iter().copied().filter(|&i| !mine(i));
            if near <= 7. && near <= far(i, &mut others.chain(rest)) {
                dots.push(((i % p.w) as i32 - start, (i / p.w) as i32, c, near));
            }
        }
        Ok(Letter { dots, width: end - start })
    }
    /// WORD in the letters of the name plates.
    pub fn plate(self, files: &dyn Vfs, word: &str) -> Result<Picture> {
        let list = if self == Font::Name { NAMES } else { WINNERS };
        let (height, margin) = if self == Font::Name { (32, 8) } else { (48, 14) };
        let mut x = margin;
        let mut dots = vec![];
        for c in word.chars() {
            if c == ' ' {
                x += 8 + self.gap();
                continue;
            }
            let g = list.into_iter().find(|g| g.0 == c).with_context(|| format!("no letter {c}"))?;
            let letter = self.letter(files, g)?;
            dots.extend(letter.dots.into_iter().map(|(u, v, p, near)| (u + x, v, p, near)));
            x += letter.width + self.gap();
        }
        let width = ((x - self.gap() + margin) as usize).next_multiple_of(8);
        let mut out = Picture::new(width, height);
        let mut best = vec![f32::MAX; width * height];
        for (u, v, p, near) in dots {
            if (0..width as i32).contains(&u) && (0..height as i32).contains(&v) {
                let i = v as usize * width + u as usize;
                if near < best[i] {
                    (best[i], out.px[i]) = (near, p);
                }
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_reads_back() -> Result<()> {
        let mut p = Picture::new(3, 2);
        p.px[4] = [1, 2, 3, 200];
        let back = Picture::read(&p.write()?)?;
        assert_eq!((back.w, back.h, back.px), (3, 2, p.px));
        Ok(())
    }

    /// OK_T5_PICTURES is the assets folder of a pak with t5/textures, and
    /// OK_OUT a folder for the results.
    #[test]
    fn plates_of_the_guests() -> Result<()> {
        let (Some(from), Some(to)) = (std::env::var_os("OK_T5_PICTURES"), std::env::var_os("OK_OUT")) else {
            return Ok(());
        };
        let [from, to] = [from, to].map(|p| ok_converter_common::io::StdFs(p.into()));
        let words = crate::guests::GUESTS
            .iter()
            .map(|g| g.plate)
            .chain(["ANGEL"])
            .chain(crate::third::VISITORS.iter().map(|v| v.plate));
        for (k, word) in words.enumerate() {
            for (kind, font) in [("name", Font::Name), ("win", Font::Winner)] {
                let p = font.plate(&from, word)?;
                assert!(p.w < 512);
                to.write(&format!("{kind}_{k}.png"), &p.write()?)?;
            }
        }
        Ok(())
    }
}
