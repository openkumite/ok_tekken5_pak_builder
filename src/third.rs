//! The fighters of the Tekken 3 disc, in the tables of the Tekken Tag disc.
//! Both games describe a move alike. Here its blow is a part of it, and the
//! moves that all share are in a file of their own.
use anyhow::{Context, Result};
use ok_converter_common::io::Vfs;
use serde_json::{Value, json};

/// Shared motions are behind those of the fighter.
pub const SHARED: u64 = 1000;

/// The files that `guests` reads, made from those of one fighter.
pub struct Tables {
    pub moves: Value,
    pub cancels: Value,
    pub hits: Value,
    pub reactions: Value,
    pub aliases: Vec<Option<usize>>,
}

fn list<'a>(v: &'a Value, what: &str) -> Result<&'a Vec<Value>> {
    v.as_array().with_context(|| format!("no {what} on the Tekken 3 disc"))
}
fn number(v: &Value) -> u64 {
    v.as_u64().unwrap_or_default()
}

// Codes with a table behind them start at another place.
fn code(entry: &Value) -> Value {
    let mut c = entry.clone();
    let cmd = number(&c["cmd"]);
    if cmd >= 0xc000 {
        c["cmd"] = json!(cmd - 0x4000);
    }
    c
}

pub fn motion(anim: &Value) -> Result<u64> {
    let name = anim.as_str().context("move without a motion")?;
    let (bank, n) = name.split_once('_').context("bad motion name")?;
    let n: u64 = n.parse().with_context(|| format!("bad motion {name}"))?;
    Ok(if bank == "common" { SHARED + n } else { n })
}

pub fn tables(files: &dyn Vfs, moveset: usize) -> Result<Tables> {
    let open = |name: &str| -> Result<Value> {
        let bytes = files.read(&format!("gamedata/{name}.json"))?;
        serde_json::from_slice(&bytes).with_context(|| format!("unexpected {name}"))
    };
    let own = open(&format!("movesets/moveset_{moveset:02}"))?;
    let common = open("movesets/common")?;
    let shared = open("shared")?;
    let mut table = open("reactions")?;

    let victims = list(&table["throw_victims"]["entries"], "victims")?.clone();
    let count = list(&table["entries"], "reactions")?.len() as u64;
    let (mut moves, mut hits, mut cancels) = (vec![], vec![], vec![]);
    for bank in [&own, &common] {
        let first = cancels.len() as u64;
        cancels.extend(list(&bank["cancels"], "cancels")?.iter().map(code));
        for m in list(&bank["moves"], "moves")? {
            let reaction = &m["reaction"];
            let thrown = reaction["table"] == "throw_victims";
            let record = number(&reaction["index"]) + if thrown { count } else { 0 };
            let mut out = m.clone();
            out["anim"] = json!(format!("motion_{}", motion(&m["anim"])?));
            out["cancel_start"] = json!(first + number(&m["cancel_start"]));
            out["hit"] = json!(hits.len());
            // Their codes have another meaning here.
            out["sounds"] = Value::Null;
            moves.push(out);
            hits.push(json!({"gate": null, "damage": m["damage"], "damage_type": m["damage_type"],
                "reaction": record, "close_reaction": record, "close_distance": 0}));
        }
    }
    let behind = list(&own["moves"], "moves")?.len();
    let aliases = list(&own["aliases"], "shortcuts")?
        .iter()
        .map(|a| {
            let k = a["move"].as_u64()? as usize;
            match a["bank"].as_str()? {
                "own" => Some(k),
                "common" => Some(behind + k),
                _ => None,
            }
        })
        .collect();

    // A push lasts while its count is above zero, so these have none.
    for c in table["pushback_curves"]["entries"].as_array_mut().into_iter().flatten() {
        if c["constant_frames"].as_i64().is_some_and(|n| n < 0) {
            c["constant_frames"] = json!(0);
        }
    }
    let entries = table["entries"].as_array_mut().context("no reactions")?;
    for e in entries.iter_mut() {
        // The curves of a push are named by ten times their place.
        for k in [1, 3, 5, 6] {
            if let Some(v) = e["params"][k].as_i64() {
                e["params"][k] = json!(v / 10);
            }
        }
    }
    entries.extend(victims.iter().map(|v| json!({"victims": vec![v; 14], "params": vec![0; 7]})));

    let steps = list(&shared["sequences"]["entries"], "sequences")?.iter().map(|s| {
        let mut s = code(s);
        s["steps"].as_array_mut().into_iter().flatten().for_each(|s| s["tag"] = json!(false));
        s
    });
    let calls: Vec<Value> = list(&shared["shared_cancels"]["entries"], "shared cancels")?.iter().map(code).collect();
    Ok(Tables {
        moves: json!({"moves": moves}),
        cancels: json!({"cancels": {"entries": cancels}, "shared_cancels": {"entries": calls},
            "sequences": {"entries": steps.collect::<Vec<_>>()}}),
        hits: json!({"records": hits}),
        reactions: table,
        aliases,
    })
}
