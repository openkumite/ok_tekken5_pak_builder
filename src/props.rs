//! Breakable objects of the arenas. The disc keeps every state of an object at
//! the same coordinates and tells them apart by a display ID (`DSNID`). A
//! script says which IDs to show and to hide when an object takes a hit, and
//! the surfaces that take the hits name their script.
//!
//! The scripts are in section 6 ("POS"): +0x58 count, +0x5C the first one; a
//! script is u32 id, stages, next script; a stage is u32 commands, next stage
//! and the commands, u32 kind and value: 0 how much the stage endures, 1 an
//! effect, 2 show, 3 hide, 6 and 7 sounds. The last stage repeats.
//! The surfaces are in section 15 ("MHO"): +0x34 count, +0x38 the first of
//! 0x60 bytes: +0x40 kind (9 takes hits), +0x44 its squares, +0x58 script. The
//! squares are a u32 count and, from +16, 80 bytes each: 4 corners of four
//! floats in millimetres and the normal.
use crate::book::Prop;
use crate::combat::{index, u32_at};
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;

fn id(name: &str) -> Option<u16> {
    let digits = name.split_once("_DSNID")?.1;
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse().ok()
}

// The IDs that the first hit shows and hides, for each script.
type Scripts = BTreeMap<usize, [Vec<u16>; 2]>;

fn scripts(data: &[u8]) -> Result<Scripts> {
    ensure!(data.starts_with(b"POS"), "missing POS");
    let mut out = Scripts::new();
    let mut at = index(data, 0x5C)?;
    for _ in 0..index(data, 0x58)? {
        let (id, stages, next) = (index(data, at)?, index(data, at + 4)?, index(data, at + 8)?);
        let mut ids = [vec![], vec![]];
        if stages > 0 {
            for k in 0..index(data, at + 12)? {
                let command = at + 20 + 8 * k;
                let list = match u32_at(data, command)? {
                    2 => &mut ids[0],
                    3 => &mut ids[1],
                    _ => continue,
                };
                list.push(u16::try_from(u32_at(data, command + 4)?).context("odd display ID")?);
            }
        }
        out.insert(id, ids);
        at = next;
    }
    Ok(out)
}

struct Surface {
    script: usize,
    floor: bool,
    min: [f32; 2],
    max: [f32; 2],
}

fn surfaces(data: &[u8]) -> Result<Vec<Surface>> {
    ensure!(data.starts_with(b"MHO"), "missing MHO");
    let mut out: Vec<Surface> = vec![];
    let first = index(data, 0x38)?;
    for k in 0..index(data, 0x34)? {
        let object = first + 0x60 * k;
        if u32_at(data, object + 0x40)? != 9 {
            continue;
        }
        let (squares, script) = (index(data, object + 0x44)?, index(data, object + 0x58)?);
        for q in 0..index(data, squares)? {
            let float = |i: usize| Ok::<_, anyhow::Error>(f32::from_bits(u32_at(data, squares + 16 + 80 * q + 4 * i)?));
            let floor = float(17)?.abs() > 0.7;
            let mut s = Surface { script, floor, min: [f32::INFINITY; 2], max: [f32::NEG_INFINITY; 2] };
            for corner in 0..4 {
                for (k, axis) in [0, 2].into_iter().enumerate() {
                    let v = float(4 * corner + axis)? / 1000.;
                    s.min[k] = s.min[k].min(v);
                    s.max[k] = s.max[k].max(v);
                }
            }
            match out.iter_mut().find(|o| o.script == script && o.floor == floor) {
                Some(o) => {
                    for k in 0..2 {
                        o.min[k] = o.min[k].min(s.min[k]);
                        o.max[k] = o.max[k].max(s.max[k]);
                    }
                }
                None => out.push(s),
            }
        }
    }
    Ok(out)
}

// The IDs in the file of the arena, and whether all their parts start hidden.
fn shown(glb: &[u8]) -> Result<BTreeMap<u16, bool>> {
    let len = u32::from_le_bytes(*glb.get(12..).and_then(|b| b.first_chunk()).context("short arena file")?);
    let json: Value = serde_json::from_slice(glb.get(20..20 + len as usize).context("short arena index")?)?;
    let mut out = BTreeMap::new();
    for node in json["nodes"].as_array().context("arena without nodes")? {
        let name = node["name"].as_str().unwrap_or_default();
        if let Some(id) = id(name) {
            *out.entry(id).or_insert(true) &= name.contains("DRWOFF");
        }
    }
    Ok(out)
}

pub fn read(places: &[u8], collision: &[u8], glb: &[u8]) -> Result<Vec<Prop>> {
    let (scripts, ids) = (scripts(places)?, shown(glb)?);
    let mut out = vec![];
    for s in surfaces(collision)? {
        let Some([show, hide]) = scripts.get(&s.script) else { continue };
        let known = |list: &[u16]| list.iter().copied().filter(|id| ids.contains_key(id)).collect::<Vec<_>>();
        let (intact, broken) = (known(hide), known(show));
        // The floor of the last stage starts hidden. The scene of the boss
        // brings it, and the hits do not count before.
        let staged = !intact.is_empty() && intact.iter().all(|id| ids[id]);
        if staged || intact.is_empty() && broken.is_empty() {
            continue;
        }
        out.push(Prop { min: s.min, max: s.max, floor: s.floor, intact, broken, ..Default::default() });
    }
    // The game counts them in 32 bits.
    ensure!(out.len() <= 32, "{} breakable objects", out.len());
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put(data: &mut Vec<u8>, at: usize, words: &[u32]) {
        data.resize(data.len().max(at + 4 * words.len()), 0);
        for (k, w) in words.iter().enumerate() {
            data[at + 4 * k..][..4].copy_from_slice(&w.to_le_bytes());
        }
    }

    fn places() -> Vec<u8> {
        let mut pos = b"POS".to_vec();
        put(&mut pos, 0x58, &[3, 0x60]);
        // Two stages: the second one only repeats an effect.
        put(&mut pos, 0x60, &[5, 2, 0xC0, 5, 0xA0, 0, 0, 2, 611, 3, 610, 3, 613, 3, 999]);
        put(&mut pos, 0xA0, &[1, 0xC0, 2, 700]);
        put(&mut pos, 0xC0, &[6, 1, 0xF0, 2, 0xF0, 2, 1001, 3, 1000]);
        put(&mut pos, 0xF0, &[7, 1, 0, 1, 0, 1, 40]);
        pos
    }

    fn collision(squares: &[(u32, bool, [f32; 4])]) -> Vec<u8> {
        let mut mho = b"MHO".to_vec();
        put(&mut mho, 0x34, &[squares.len() as u32 + 1, 0x40]);
        // Walls that take no hits have no script.
        put(&mut mho, 0x40 + 0x40, &[5, 0, 0, 0, 0, 0, u32::MAX]);
        for (k, &(script, floor, [x0, z0, x1, z1])) in squares.iter().enumerate() {
            let (object, square) = (0xA0 + 0x60 * k, 0x400 + 0x80 * k);
            put(&mut mho, object + 0x40, &[9, square as u32, 0, 0, 0, 0, script]);
            put(&mut mho, square, &[1]);
            for (c, v) in [[x0, z0], [x1, z0], [x1, z1], [x0, z1]].into_iter().enumerate() {
                let y = if floor || c < 2 { 0. } else { 8000. };
                put(&mut mho, square + 16 + 16 * c, &[v[0], y, v[1], 1.].map(f32::to_bits));
            }
            let up = f32::from(u8::from(floor));
            put(&mut mho, square + 80, &[1. - up, up, 0., 0.].map(f32::to_bits));
        }
        mho
    }

    fn scene(names: &[&str]) -> Vec<u8> {
        let nodes: Vec<_> = names.iter().map(|n| serde_json::json!({"name": n})).collect();
        let json = serde_json::to_vec(&serde_json::json!({ "nodes": nodes })).unwrap();
        let mut glb = vec![0; 12];
        glb.extend((json.len() as u32).to_le_bytes());
        glb.extend(*b"JSON");
        glb.extend(json);
        glb
    }

    #[test]
    fn the_script_of_a_surface_names_the_parts() -> Result<()> {
        let walls = collision(&[
            (5, false, [-5000., 8000., -4400., 8700.]),
            (5, false, [-6000., 8000., -5000., 8000.]),
            (6, true, [3000., -1000., 5000., 1000.]),
            (7, true, [0., 0., 9000., 9000.]),
        ]);
        let names = ["a_DSNID610_", "b_DSNID611__DRWOFF__", "c_DSNID613_", "d_DSNID1000_x", "e_DSNID1001_", "f"];
        let props = read(&places(), &walls, &scene(&names))?;
        assert_eq!(props.len(), 2);
        assert_eq!((props[0].intact.as_slice(), props[0].broken.as_slice()), (&[610, 613][..], &[611][..]));
        assert_eq!((props[0].min, props[0].max, props[0].floor), ([-6., 8.], [-4.4, 8.7], false));
        assert_eq!((props[1].intact.as_slice(), props[1].broken.as_slice()), (&[1000][..], &[1001][..]));
        assert_eq!((props[1].min, props[1].max, props[1].floor), ([3., -1.], [5., 1.], true));
        Ok(())
    }

    #[test]
    fn objects_that_only_a_scene_shows_do_not_break() -> Result<()> {
        let floor = collision(&[(6, true, [0., 0., 3000., 3000.])]);
        let glb = scene(&["__O_OBJ__DSNID1000__DRWOFF_", "__O_OBJ__DSNID1001__DRWOFF_"]);
        assert!(read(&places(), &floor, &glb)?.is_empty());
        assert!(read(b"MHO", &floor, &glb).is_err());
        Ok(())
    }
}
