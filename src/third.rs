//! The fighters of the Tekken 3 disc, in the tables of the Tekken Tag disc.
//! Both games describe a move alike. Here its blow is a part of it, and the
//! moves that all share are in a file of their own.
use anyhow::{Context, Result};
use ok_converter_common::io::{Ctx, DiscFile, Vfs};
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

// Who may use a move. The two games number this in their own ways, and this
// is the way of the Tekken Tag disc. The last number lets nobody pass, such
// as what asks for a certain opponent.
fn need(entry: &Value) -> u64 {
    let who = &entry["req_decoded"];
    let first = match who["kind"].as_str() {
        None | Some("any") => return 0,
        Some("moveset_is") => 0x01,
        Some("moveset_is_not") => 0x22,
        Some("character_is") => 0x85,
        Some("character_is_not") => 0xc9,
        _ => return 0xff,
    };
    first + number(&who["value"])
}

// Codes with a table behind them start at another place.
fn code(entry: &Value) -> Value {
    let mut c = entry.clone();
    let cmd = number(&c["cmd"]);
    if cmd >= 0xc000 {
        c["cmd"] = json!(cmd - 0x4000);
    }
    c["req"] = json!(need(entry));
    // With a button, these two are the moves of a fighter who shows the back.
    if cmd < 0x4000 && cmd & 15 != 0 && matches!(number(&c["cond"]), 37 | 38) {
        c["cond"] = json!(36);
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

pub struct Visitor {
    pub name: &'static str,
    pub plate: &'static str,
    pub tag: &'static str,
    pub character: usize,
    pub moveset: usize,
    pub models: [u16; 2],
    // His usual stance is to lie on the floor.
    pub lies: bool,
}
pub const VISITORS: [Visitor; 2] = [
    Visitor { name: "Gon", plate: "GON", tag: "GON", character: 17, moveset: 19, models: [239, 243], lies: false },
    Visitor {
        name: "Dr. Bosconovitch",
        plate: "DOCTOR B",
        tag: "DRB",
        character: 19,
        moveset: 18,
        models: [247, 251],
        lies: true,
    },
];

/// Convert the two fighters, the sounds and the tables. The other bodies,
/// the arenas, the music and the movies stay on the disc.
pub fn convert(ctx: &Ctx, disc: &dyn DiscFile) -> Result<()> {
    use ok_tekken3_converter::{export_effects, export_gamedata, export_gltf, export_media, export_pictures};
    let models = VISITORS.iter().flat_map(|v| v.models).map(usize::from).collect();
    export_gltf::run(ctx, disc, "characters", Some(models), true, false).context("bodies")?;
    export_pictures::run(ctx, disc, "pictures").context("pictures")?;
    export_media::run(ctx, disc, None, &["sfx"], &|p| format!("audio/{p}")).context("sounds")?;
    export_gamedata::run(ctx, disc, "").context("tables")?;
    // It reads the pictures again.
    export_effects::run(ctx, disc, "pictures/effects").context("effects")
}

/// The steps of the converter read their tables and pictures again, so
/// these all stay in its folder. The pak takes none of them.
pub fn wanted(path: &str) -> Option<String> {
    let sound = path.strip_prefix("audio/sfx/");
    let sound = sound.is_none_or(|p| VISITORS.iter().any(|v| p.starts_with(&format!("m{}/", v.models[0]))));
    sound.then(|| path.into())
}

pub fn voices(sounds: &Value, character: usize) -> Result<crate::guests::Voices> {
    let rows = list(&sounds["voice_rows"]["rows"], "voices")?;
    let row = rows.iter().find(|r| r["character"] == character).context("fighter without voices")?;
    let voices = json!({"row": character, "counts": row["counts"], "codes": row["codes"],
        "attack": row["attack"]["entries"], "hurt": [row["hurt"]["light"], row["hurt"]["heavy"]]});
    serde_json::from_value(voices).context("unexpected voices")
}

// Some words of the lists are pictures. These are the ones that Gon and
// Dr. Bosconovitch use, by their code.
const WORDS: [(u64, &str); 16] = [
    (3, "From"),
    (4, "[Throw]"),
    (7, "Arm"),
    (10, "During"),
    (11, "crouch"),
    (15, "Punch"),
    (16, "Kick"),
    (18, "Combo"),
    (20, "While"),
    (28, "Spin"),
    (30, "copter"),
    (162, "opponent"),
    (178, "Head"),
    (182, "stance"),
    (185, "Crush"),
    (189, "Attack"),
];
// Two letters make a number in a ring. It marks a move that others follow.
const MARKS: [&str; 3] = ["@#", "\\$", "^%"];

/// The command list, in the letters of the Tekken Tag disc.
pub fn commands(files: &dyn Vfs, model: u16) -> Result<crate::lists::Lists> {
    let screens: Value = serde_json::from_slice(&files.read("gamedata/screens.json")?)?;
    let rows = list(&screens["hud"]["commands"]["lists"][model.to_string()], "commands")?;
    let text = |v: &Value| -> Result<String> {
        let mut out = String::new();
        for code in list(v, "text")?.iter().map(number) {
            match code {
                0x20..=0x7e => out.push(code as u8 as char),
                // A new line in the narrow panel, and what indents it.
                0xfb..=0xfd => out.push(' '),
                // The arrows have the same order in both games. Here a held
                // one comes first.
                0x80..=0x8f => out.extend(char::from_u32(0xdc + (code as u32 & 15 ^ 8))),
                0x90 => out.push('\u{db}'),
                0x92..=0xa0 => out.extend(char::from_u32(0xec + code as u32 - 0x91)),
                _ => out.push_str(
                    WORDS
                        .iter()
                        .find(|w| w.0 == code)
                        .with_context(|| format!("unknown word {code} in a command list"))?
                        .1,
                ),
            }
        }
        Ok(out)
    };
    let plain = |name: &str| {
        MARKS.iter().fold(name.to_owned(), |n, m| n.replace(m, "")).split_whitespace().collect::<Vec<_>>().join(" ")
    };
    let names = rows.iter().map(|r| text(&r[0])).collect::<Result<Vec<_>>>()?;
    let mut out = vec![];
    for (name, row) in names.iter().zip(rows) {
        let mut keys = text(&row[1])?;
        for m in MARKS {
            if let Some(first) = names.iter().find(|n| n.contains(m)) {
                keys = keys.replace(m, &plain(first));
            }
        }
        keys = keys.replace("During crouch", "While crouching").replace(',', "");
        // The second of two ways is a remark.
        if !keys.contains('(')
            && let Some((one, other)) = keys.split_once(" or ")
        {
            keys = format!("{one} (or {other})");
        }
        // This mark stands between the words and the keys.
        if let Some(at) = keys.find(|c| c >= '\u{db}') {
            keys.insert_str(at, "\u{ff}n");
        }
        let throw = name.contains("[Throw]");
        out.push((if throw { 2 } else { 0 }, plain(&name.replace("[Throw]", "")), keys));
    }
    Ok(crate::lists::Lists::one(out))
}

/// The file of a voice: its code names a program and a key.
pub fn sample(index: &Value, model: u16, code: u16) -> Result<String> {
    let dir = format!("m{model}/");
    let (program, key) = (u64::from(code >> 4 & 3), u64::from(code & 15) + 60);
    let banks = list(&index["sfx"], "sounds")?;
    let all = banks.iter().flat_map(|b| b["samples"].as_array().into_iter().flatten());
    let file = all.filter(|s| s["file"].as_str().is_some_and(|f| f.starts_with(&dir))).find(|s| {
        let tones = s["tones"].as_array().into_iter().flatten();
        tones.into_iter().any(|t| number(&t[0]) == program && (number(&t[1])..=number(&t[2])).contains(&key))
    });
    let file = file.and_then(|s| s["file"].as_str()).with_context(|| format!("no voice {code} of model {model}"))?;
    Ok(format!("audio/sfx/{file}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ok_converter_common::{disc::Disc, io::StdFs};
    use ok_pak_common::builder::Renamed;

    // OK_T3_DISC is the folder of the image. The files go to OK_T3_FRESH.
    #[test]
    fn the_disc_converts_with_the_filter() -> Result<()> {
        let (Ok(disc), Ok(to)) = (std::env::var("OK_T3_DISC"), std::env::var("OK_T3_FRESH")) else { return Ok(()) };
        let name = std::fs::read_dir(&disc)?.flatten().filter_map(|e| e.file_name().into_string().ok());
        let name = name.into_iter().find(|n| n.ends_with(".cue")).context("no image")?;
        let folder = ok_converter_common::disc::StdFolder(disc.into());
        let disc = Disc::open(&folder, &name)?;
        let to = StdFs(to.into());
        let out = Renamed { to: &to, name: &wanted };
        convert(&Ctx { out: &out, log: &|_| {}, jobs: 6 }, disc.data()?)?;
        for v in &VISITORS {
            for file in [
                format!("characters/model_{}.glb", v.models[1]),
                format!("gamedata/movesets/moveset_{}.json", v.moveset),
                format!("pictures/portraits/{:02}.png", v.character),
                "pictures/effects/atlas.png".into(),
                "gamedata/screens.json".into(),
                "audio/index.json".into(),
            ] {
                assert!(to.exists(&file), "no {file}");
            }
            commands(&to, v.models[0])?;
        }
        Ok(())
    }
}
