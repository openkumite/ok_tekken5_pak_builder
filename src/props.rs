//! Breakable objects along the arena walls. The disc keeps both states of an
//! object at the same coordinates. A display ID (`DSNID`) ends in the state
//! and `DRWOFF` marks parts that start hidden.
use crate::book::Prop;
use anyhow::{Context, Result, ensure};
use serde_json::Value;
use std::collections::BTreeMap;

struct Item {
    hidden: bool,
    min: [f32; 3],
    max: [f32; 3],
}

pub fn id(name: &str) -> Option<u16> {
    let digits = name.split_once("_DSNID")?.1;
    let end = digits.find(|c: char| !c.is_ascii_digit()).unwrap_or(digits.len());
    digits[..end].parse().ok()
}

// Parts of the three arenas that keep both states visible in the file.
fn state(arena: usize, id: u16) -> Option<bool> {
    match (arena, id) {
        (1, 1050..=1651) if id % 100 == 50 || id % 100 == 51 => Some(id % 10 == 1),
        (6, 850 | 851 | 950 | 951) => Some(id % 10 == 1),
        (6, 1450..=2053) if matches!(id % 100, 50 | 51 | 53) => Some(!id.is_multiple_of(10)),
        // Hell's Gate numbers its pairs from 0, 2 or 5.
        (11, 310..=391) => Some(matches!(id % 10, 1 | 3 | 6)),
        _ => None,
    }
}

// The key gathers all parts of one object.
fn group(arena: usize, id: u16) -> u16 {
    match (arena, id) {
        // Each dish of the stair rail has its broken state ten IDs later.
        (9, 850..=852 | 860..=862) => 8500 + id % 10,
        (11, 310..=391) => 3000 + id - u16::from(matches!(id % 10, 1 | 3 | 6)),
        _ => id / 10,
    }
}

pub fn read(arena: usize, glb: &[u8]) -> Result<Vec<Prop>> {
    let len = u32::from_le_bytes(*glb.get(12..).and_then(|b| b.first_chunk()).context("short arena file")?);
    let json: Value = serde_json::from_slice(glb.get(20..20 + len as usize).context("short arena index")?)?;
    let nodes = json["nodes"].as_array().context("arena without nodes")?;
    let mut items: BTreeMap<u16, Item> = BTreeMap::new();
    for node in nodes {
        let name = node["name"].as_str().unwrap_or_default();
        let (Some(id), Some(mesh)) = (id(name), node["mesh"].as_u64()) else { continue };
        // Loose pieces and lights that follow a matrix have no fixed place.
        if name.contains("O_MATRIX") {
            continue;
        }
        ensure!(["matrix", "translation", "rotation", "scale"].iter().all(|k| node[k].is_null()), "moved prop {name}");
        let item =
            items.entry(id).or_insert(Item { hidden: false, min: [f32::INFINITY; 3], max: [f32::NEG_INFINITY; 3] });
        item.hidden |= name.contains("DRWOFF");
        for p in json["meshes"][mesh as usize]["primitives"].as_array().context("prop without a mesh")? {
            let at = p["attributes"]["POSITION"].as_u64().context("prop without vertices")? as usize;
            let bound = |key: &str, k: usize| -> Result<f32> {
                Ok(json["accessors"][at][key][k].as_f64().context("prop without bounds")? as f32 * 0.001)
            };
            for k in 0..3 {
                item.min[k] = item.min[k].min(bound("min", k)?);
                item.max[k] = item.max[k].max(bound("max", k)?);
            }
        }
    }
    let mut groups: BTreeMap<u16, Vec<(u16, &Item)>> = BTreeMap::new();
    for (&id, item) in &items {
        // The two statues stay up. Only the beast in front breaks off.
        if arena == 8 && !matches!(id % 1000, 1 | 2) {
            continue;
        }
        // Floor panels of the Cove. Nothing falls on them from a wall.
        if arena == 6 && (1000..=1007).contains(&id) {
            continue;
        }
        groups.entry(group(arena, id)).or_default().push((id, item));
    }
    let mut out = vec![];
    for parts in groups.values() {
        let damaged = |id: u16, item: &Item| item.hidden || state(arena, id) == Some(true);
        let (broken, intact): (Vec<_>, Vec<_>) = parts.iter().copied().partition(|&(id, item)| damaged(id, item));
        if broken.is_empty() || intact.is_empty() {
            continue;
        }
        // Shadows on the floor reach far from the object itself.
        let solid = |item: &Item| item.max[1] - item.min[1] > 0.2;
        let mut min = [f32::INFINITY; 3];
        let mut max = [f32::NEG_INFINITY; 3];
        for (_, item) in parts.iter().filter(|(_, item)| solid(item)) {
            for k in 0..3 {
                min[k] = min[k].min(item.min[k]);
                max[k] = max[k].max(item.max[k]);
            }
        }
        if min[0] > max[0] {
            continue;
        }
        let ids = |list: &[(u16, &Item)]| list.iter().map(|&(id, _)| id).collect();
        out.push(Prop {
            min: [min[0], min[2]],
            max: [max[0], max[2]],
            height: (min[1] + max[1]) * 0.5,
            intact: ids(&intact),
            broken: ids(&broken),
            ..Default::default()
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scene(parts: &[(&str, [f32; 3], [f32; 3])]) -> Vec<u8> {
        let json = serde_json::json!({
            "nodes": parts.iter().enumerate().map(|(i, p)| serde_json::json!({"name": p.0, "mesh": i})).collect::<Vec<_>>(),
            "meshes": (0..parts.len())
                .map(|i| serde_json::json!({"primitives": [{"attributes": {"POSITION": i}}]}))
                .collect::<Vec<_>>(),
            "accessors": parts.iter().map(|p| serde_json::json!({"min": p.1, "max": p.2})).collect::<Vec<_>>(),
        });
        let json = serde_json::to_vec(&json).unwrap();
        let mut glb = vec![0; 12];
        glb.extend((json.len() as u32).to_le_bytes());
        glb.extend(*b"JSON");
        glb.extend(json);
        glb
    }

    #[test]
    fn both_states_of_an_object_form_one_prop() -> Result<()> {
        let glb = scene(&[
            ("__O_OBJ__DSNID610_Middle1_", [-5000., 500., 8000.], [-4400., 3600., 8800.]),
            ("__O_OBJ__DSNID611_Middle1_Sashikae__DRWOFF__", [-5000., 500., 8000.], [-4400., 1300., 8800.]),
            ("shadow_DSNID613_", [-9000., 0., 0.], [-1000., 0., 8000.]),
            ("piece_DSNID620___O_MATRIX_DRWOFF", [0.; 3], [9.; 3]),
            ("plain_DSNID700_", [0.; 3], [900.; 3]),
        ]);
        let props = read(13, &glb)?;
        assert_eq!(props.len(), 1);
        assert_eq!((props[0].intact.as_slice(), props[0].broken.as_slice()), (&[610, 613][..], &[611][..]));
        assert_eq!((props[0].min, props[0].max), ([-5., 8.], [-4.4, 8.8]));
        Ok(())
    }

    #[test]
    fn unmarked_pairs_follow_the_numbers_of_their_arena() -> Result<()> {
        let names = [310, 311, 315, 316, 372, 373, 850, 851, 1000].map(|id| format!("part_DSNID{id}_"));
        let parts: Vec<_> = names.iter().map(|n| (n.as_str(), [0.; 3], [900.; 3])).collect();
        let glb = scene(&parts);
        let pairs =
            |arena| -> Result<Vec<_>> { Ok(read(arena, &glb)?.into_iter().map(|p| (p.intact, p.broken)).collect()) };
        assert_eq!(pairs(11)?, [(vec![310], vec![311]), (vec![315], vec![316]), (vec![372], vec![373])]);
        assert_eq!(pairs(6)?, [(vec![850], vec![851])]);
        Ok(())
    }
}
