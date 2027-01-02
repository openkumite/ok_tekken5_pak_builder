//! The four Tekken Force stages of the Tekken 4 disc: scenery, walls, floors,
//! doors and breakable objects, with the script, pictures and songs.
use crate::{
    arenas4::{Scenery, air, number, vec3},
    book::{Barrier, Ground, Wall},
    glb::Source,
    soldiers,
};
use anyhow::{Context, Result, ensure};
use ok_converter_common::io::Vfs;
use serde_json::{Value, json};

const FILE: &str = "t4/force.t5";
// Stages are arenas 12 to 15 on the disc.
const FIRST: usize = 12;
const STAGES: usize = 4;
const HUD: usize = 18;

/// Returns the manifest entry of the mode.
pub fn add(from: &dyn Vfs, to: &dyn Vfs, common: &[u8], mut go: impl FnMut() -> Result<()>) -> Result<Value> {
    let (mut force, models) = soldiers::add(from, to, common)?;
    go()?;
    let songs = match from.read("t4/front/front.json") {
        Ok(bytes) => serde_json::from_slice::<Value>(&bytes)?["music"].clone(),
        Err(_) => Value::Null,
    };
    let copy = |path: &str| -> Result<()> { to.write(path, &from.read(path)?) };
    // A song can be missing when the disc was converted without music.
    let song = |key: &str| -> Result<Value> {
        let entry = &songs[key];
        match entry["file"].as_str() {
            Some(path) if from.read(path).is_ok() => copy(path).map(|()| entry.clone()),
            _ => Ok(Value::Null),
        }
    };
    let mut stages = vec![];
    for k in 0..STAGES {
        go()?;
        let id = FIRST + k;
        let bytes = from.read(&format!("t4/force/stage_{id}.glb"))?;
        let source = Source::open(&bytes)?;
        let scene = &source.doc["scenes"][0]["extras"];
        force.stages.push(ground(scene).with_context(|| format!("Tekken Force stage {}", k + 1))?);
        let mut scenery = Scenery::new(&source, 0.)?;
        scenery.long = true;
        scenery.read()?;
        let file = format!("t4/force/scene_{k}.glb");
        to.write(&file, &scenery.finish()?)?;
        let (script, card) = (format!("t4/force/stage_{id}.json"), format!("t4/front/force_card_{k}.png"));
        copy(&script)?;
        // The converter has the cards of the European disc only.
        let card = from.exists(&card).then_some(card);
        card.as_deref().map_or(Ok(()), copy)?;
        stages.push(json!({
            "file": file, "script": script, "card": card, "air": air(scene),
            "music": song(&format!("force_{}", k + 1))?,
        }));
    }
    let hud: Vec<String> = (0..HUD).map(|k| format!("t4/ui/force_{k:02}.png")).collect();
    for path in hud.iter().map(String::as_str).chain(["t4/ui/hud_00.png"]) {
        copy(path)?;
    }
    let sounds: Vec<String> = ["se_110", "se_111", "se_112", "se_115", "door_0", "door_1"]
        .map(|n| format!("t4/force/{n}.flac"))
        .into_iter()
        .filter(|path| copy(path).is_ok())
        .collect();
    to.write(FILE, &postcard::to_allocvec(&force)?)?;
    Ok(json!({
        "file": FILE, "soldiers": models, "stages": stages, "hud": hud, "digits": "t4/ui/hud_00.png",
        "sounds": sounds, "boss_music": song("force_boss")?,
    }))
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn ground(scene: &Value) -> Result<Ground> {
    let walls = list(&scene["t4_walls"]).iter().map(|w| {
        let n = [0, 1, 2, 3, 4, 5].map(|k| number(&w[k]));
        Wall { a: [n[0], n[1]], b: [n[2], n[3]], normal: [n[4], n[5]] }
    });
    let mut out = Ground { walls: walls.collect(), ..Ground::default() };
    ensure!(!out.walls.is_empty(), "no walls");
    for f in list(&scene["t4_floor"]) {
        let v: Vec<[f32; 3]> = list(&f["v"]).iter().map(|v| vec3(v).to_array()).collect();
        out.floor.extend((2..v.len()).map(|k| [v[0], v[k - 1], v[k]]));
    }
    ensure!(!out.floor.is_empty(), "no floor");
    let breaks = &scene["t4_breaks"];
    let id = |v: &Value| v.as_u64().and_then(|v| u16::try_from(v).ok());
    for r in list(&breaks["records"]) {
        let mut b = Barrier {
            id: r["object"].as_i64().and_then(|v| i16::try_from(v).ok()).context("unnumbered barrier")?,
            locked: r["locked"] == true,
            walls: list(&r["walls"]).iter().filter_map(id).collect(),
            ..Barrier::default()
        };
        ensure!(b.walls.iter().all(|&w| usize::from(w) < out.walls.len()), "bad barrier wall");
        // The script waits for damage, then shows and hides nodes.
        for key in list(&r["keys"]).iter().flat_map(list) {
            let value = id(&key[1]).unwrap_or_default();
            match key[0].as_u64() {
                Some(0) => b.health = b.health.saturating_add(value),
                Some(1) if value >= 100 => {
                    let debris = list(&breaks["debris"]).iter().filter(|d| id(&d["id"]) == Some(value - 100));
                    b.pieces.extend(debris.flat_map(|d| list(&d["nodes"])).filter_map(|n| id(&n[0])));
                }
                Some(2) => b.broken.push(value),
                Some(3) => b.intact.push(value),
                _ => {}
            }
        }
        out.barriers.push(b);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ok_converter_common::io::StdFs;

    /// OK_T4_ASSETS holds the assets of a converted disc, OK_T4_OUT an
    /// empty folder.
    #[test]
    fn every_stage_of_the_disc_converts() -> Result<()> {
        let vars = ["OK_T4_ASSETS", "OK_T4_OUT", "OK_T5_COMBAT"].map(std::env::var_os);
        let [Some(from), Some(out), Some(combat)] = vars else { return Ok(()) };
        let combat: crate::book::Combat = postcard::from_bytes(&std::fs::read(combat)?)?;
        let to = StdFs(out.into());
        let entry = add(&StdFs(from.into()), &to, &combat.common, || Ok(()))?;
        let force: crate::book::Force = postcard::from_bytes(&to.read(FILE)?)?;
        assert_eq!((force.soldiers.len(), force.stages.len()), (soldiers::TYPES, STAGES));
        for (g, s) in force.stages.iter().zip(list(&entry["stages"])) {
            let scene = to.read(s["file"].as_str().context("no file")?)?;
            let scene = Source::open(&scene)?;
            let names: Vec<&str> = scene.list("nodes").iter().filter_map(|n| n["name"].as_str()).collect();
            println!(
                "{}: {} walls, {} triangles, {} barriers, {} nodes, {} materials, {} music",
                s["file"],
                g.walls.len(),
                g.floor.len(),
                g.barriers.len(),
                names.len(),
                scene.list("materials").len(),
                s["music"]["file"]
            );
            for b in &g.barriers {
                assert!(!b.walls.is_empty() && b.health > 0);
                // The pieces of a door have nodes of their own.
                for id in &b.intact {
                    assert!(names.contains(&format!("t4_DSNID{id}").as_str()), "node {id}");
                }
            }
        }
        to.write("force.json", &serde_json::to_vec(&entry)?)
    }
}
