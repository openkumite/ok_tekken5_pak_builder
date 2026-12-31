//! The moves of Jin and his enemies in Devil Within, from the tables of the
//! script `mo_main` and those of the enemies' scripts.
use super::{Files, u32_at};
use crate::book::{Blow, Brawler, Trick};
use anyhow::{Context, Result, ensure};
use std::collections::{BTreeMap, HashMap};

// Code of the model, name in the tables, script of its mind and its tables.
const WHO: [(&str, &str, &str); 13] = [
    ("jin", "JIN", ""),
    ("tk_standard1", "STANDARD1", "bhb_ai_standard1"),
    ("tk_standard2", "STANDARD2", "bhb_ai_standard2"),
    ("tk_tricky1", "TRICKY1", "bhb_ai_tricky"),
    ("tk_speed1", "SPEED1", "bhb_ai_speed"),
    ("tk_power1", "POWER1", "bhb_ai_power1"),
    ("tk_power2", "POWER2", "bhb_ai_power2"),
    ("mon_power2", "POWER2_MONSTER", "bhb_ai_power2"),
    ("boss1", "BOSS1", "bhb_ai_boss1"),
    ("boss2", "BOSS2", "bhb_ai_boss2"),
    ("boss3", "BOSS3", "bhb_ai_boss3"),
    ("boss5", "BOSS5", "bhb_ai_boss5_lv1"),
    ("devil", "JIN_DEVIL", ""),
];
/// Monsters with the moves of a soldier.
pub const SAME: [(&str, &str); 5] = [
    ("mon_standard1", "tk_standard1"),
    ("mon_standard2", "tk_standard2"),
    ("mon_tricky1", "tk_tricky1"),
    ("mon_speed1", "tk_speed1"),
    ("mon_power1", "tk_power1"),
];
const MOTION: usize = 17;
const ATTACK: usize = 14;
// The columns that start a blow, by the flag of the trick.
const FLAGS: [u32; 16] = [
    0x20_0000,
    0x40_0000,
    0x80_0000,
    0x100_0000,
    0x200_0000,
    0x400_0000,
    0x800_0000,
    0x1000_0000,
    0x2000_0000,
    0x4000_0000,
    0x10_0000,
    0x8_0000,
    0x4_0000,
    0x2_0000,
    0x1_0000,
    0x8000_0000,
];
const FOOT: f32 = 1024.;
const BEAM: f32 = 3.;
// How far a beam goes. What flies off at a speed is of the same kind, with other numbers.
const ENDLESS: f32 = 30000.;
// At the end of the motion.
const NEVER: f32 = 9999.;

type Tables<'a> = HashMap<String, &'a [u8]>;

/// The tables of a script by name. A size with bit 0 set holds more chunks.
pub fn tables(d: &[u8]) -> Result<Tables<'_>> {
    fn walk<'a>(d: &'a [u8], out: &mut Tables<'a>, mut name: String) -> Result<()> {
        let mut o = 0;
        while o + 8 <= d.len() {
            let n = u32_at(d, o + 4)? as usize;
            let body = d.get(o + 8..o + 8 + (n & !1)).context("script chunk is cut off")?;
            match &d[o..o + 4] {
                b"NAME" => {
                    let end = body.iter().position(|b| *b == 0).unwrap_or(body.len());
                    name = String::from_utf8_lossy(&body[..end]).into_owned();
                }
                tag if n & 1 != 0 || tag == b"PROG" => walk(body, out, name.clone())?,
                b"DATA" => {
                    out.insert(name.clone(), body);
                }
                _ => {}
            }
            o += 8 + (n & !1);
        }
        Ok(())
    }
    let mut out = HashMap::new();
    walk(d, &mut out, String::new())?;
    Ok(out)
}

fn reals(d: &[u8]) -> Vec<f32> {
    d.as_chunks::<4>().0.iter().map(|b| f32::from_le_bytes(*b)).collect()
}
fn whole(v: f32) -> u16 {
    if (0. ..NEVER).contains(&v) { v as u16 } else { u16::MAX }
}

/// All fighters. `motions` gives the name of a motion by number.
pub fn read(all: &Files, motions: &BTreeMap<u32, String>) -> Result<Vec<Brawler>> {
    let script = tables(all.get("bhb_mo_main").context("no move script")?)?;
    let table = |kind: &str, who: &str| {
        let name = format!("{kind}_{who}");
        script.get(&name).map(|d| reals(d)).with_context(|| format!("no table {name}"))
    };
    let clip = |v: f32| {
        let name = motions.get(&(v as u32)).with_context(|| format!("no motion {v}"))?;
        Ok(name.trim_start_matches("gym_").to_string())
    };
    let mut out = vec![];
    for (code, who, mind) in WHO {
        let hero = mind.is_empty();
        let common = table("MOTION_COMMON", who)?;
        // What follows is uncleared memory of the original tool.
        let rows = if hero { 27 } else { 22 };
        let common = common
            .as_chunks::<MOTION>()
            .0
            .iter()
            .take(rows)
            .map(|r| if r[1] > 0. { clip(r[1]) } else { Ok(String::new()) });
        let common = common.collect::<Result<Vec<_>>>()?;
        let (motion, attack) = (table("MOTION", who)?, table("ATTACK", who)?);
        let sequence = table("SEQUENCE", who.trim_end_matches("_MONSTER"))?;
        let wide = if hero { 14 } else { 22 };
        // The first two columns are not inputs.
        let inputs = |i: usize| -> Vec<u8> {
            let row = sequence.get(i * wide + 2..(i + 1) * wide).unwrap_or(&[]);
            row.iter().map(|v| if *v > 0. { *v as u8 } else { 0 }).collect()
        };
        let mut blows = vec![];
        for (i, m) in motion.as_chunks::<MOTION>().0.iter().enumerate() {
            let a = attack.get(i * ATTACK..(i + 1) * ATTACK).unwrap_or(&[0.; ATTACK]);
            blows.push(if m[1] <= 0. {
                Blow::default()
            } else {
                // A beam has no limb. It says when it starts and how long it lasts.
                let beam = a[0] == BEAM && a[7] == ENDLESS;
                let ticks = if beam { [a[8], a[8] + a[11]] } else { [a[7], a[8]] };
                Blow {
                    clip: clip(m[1])?,
                    foot: a[1] == FOOT,
                    kind: a[2] as u32,
                    damage: a[3] as u16,
                    joints: [a[5] as u8, a[6] as u8],
                    first: whole(ticks[0]),
                    last: whole(ticks[1]),
                    cancel: whole(m[8]),
                    buffer: whole(m[9]),
                    end: whole(m[10]),
                    // The rows of the enemies name their own columns.
                    next: if hero { inputs(i) } else { vec![] },
                    beam: vec![[0; 5]; if beam { a[11] as usize } else { 0 }],
                }
            });
        }
        let starts = inputs(0);
        ensure!(starts.iter().all(|&b| usize::from(b) < blows.len()), "{who} starts an unknown blow");
        let mut tricks = vec![];
        if !hero {
            let mind = tables(all.get(mind).with_context(|| format!("no script {mind}"))?)?;
            // Weights by level, and the length of a record. Bosses have tables for the
            // parts of the fight, of which the first is the one they begin with.
            let lists =
                [("TRICK_NORMAL", 10, 13), ("TRICK_NORMAL_1ST", 4, 7), ("TRICK_MODE_1", 4, 7), ("TRICK_MODE_2", 4, 13)];
            let list = lists.iter().find_map(|&(name, n, width)| Some((mind.get(name)?, n, width)));
            let (list, levels, width) = list.with_context(|| format!("{who} has no tricks"))?;
            let words: Vec<u32> = (0..list.len() / 4).map(|i| u32_at(list, 4 * i)).collect::<Result<_>>()?;
            for r in words.chunks_exact(width) {
                let Some(column) = FLAGS.iter().position(|f| *f == r[0]) else { break };
                let blow = starts[column];
                if blow > 0 && blows[usize::from(blow)].damage > 0 {
                    let weights = r[3..3 + levels].iter().map(|w| *w as u8).collect();
                    tricks.push(Trick { blow, near: r[1] as f32 * 0.001, far: r[2] as f32 * 0.001, weights });
                }
            }
            ensure!(!tricks.is_empty(), "{who} never attacks");
        }
        out.push(Brawler { code: code.into(), common, blows, starts, tricks, ..Default::default() });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tables_are_found_by_name_in_nested_chunks() {
        let chunk = |tag: &[u8], open: u32, body: &[u8]| {
            let mut d = tag.to_vec();
            d.extend((body.len() as u32 | open).to_le_bytes());
            d.extend(body);
            d
        };
        let program = chunk(b"PROG", 0, &chunk(b"AAS2", 1, &chunk(b"DATA", 0, &[1, 0, 0, 0])));
        let table = [chunk(b"NAME", 0, b"WAIT\0\0\0\0"), program].concat();
        let d = chunk(b"BHEV", 1, &[chunk(b"NAME", 0, b"ai\0\0"), chunk(b"DATA", 1, &table)].concat());
        let found = tables(&d).unwrap();
        assert_eq!(found["WAIT"], [1, 0, 0, 0]);
        assert_eq!(found.len(), 1);
        assert!(tables(&d[..d.len() - 2]).is_err());
    }
}
