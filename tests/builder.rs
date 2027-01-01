//! No image or game data is required by CI. Set T5_DISC to test the real pipeline,
//! and T4_DISC as well to add the arenas of the optional second disc.
use anyhow::Result;
use kumite_pak::Pak;
use ok_pak_common::builder::{Files, InputKind, PakBuilder, Source, Sources};
use ok_pak_common::cli::build_file;
use ok_tekken5_pak_builder::{GAME, Tekken5};
use serde_json::Value;
use std::{
    collections::HashSet,
    fs::{self, File},
    io::BufReader,
    path::Path,
    sync::atomic::AtomicU64,
};

#[allow(dead_code)]
#[path = "../game/src/book.rs"]
mod book;

fn build(id: &str, path: Option<&Path>, dest: &Path, stop: bool, skip: &[&str]) -> Result<()> {
    build_with(id, path, None, dest, stop, skip)
}

fn build_with(
    id: &str,
    path: Option<&Path>,
    arenas: Option<&Path>,
    dest: &Path,
    stop: bool,
    skip: &[&str],
) -> Result<()> {
    let mut from = Sources::new();
    for (input, path) in [(GAME.id, path), ("t4", arenas)] {
        let Some(path) = path else { continue };
        let skip = if input == "t4" { &skip[..0] } else { skip };
        let files = Files::at(path, InputKind::Image)?;
        from.insert(input.into(), Source { files, skip: skip.iter().map(|s| s.to_string()).collect() });
    }
    build_file(&Tekken5, id, &from, dest, &|_| {}, &|| stop, &AtomicU64::default())
}

#[test]
fn describes_the_disc_and_embeds_the_game() {
    let [game] = Tekken5.games() else { panic!("expected a single game") };
    let [disc, arenas, tag, third] = game.inputs else { panic!("expected four images") };
    assert_eq!((game.id, game.data, game.version), ("t5", 15, env!("CARGO_PKG_VERSION")));
    assert_eq!((disc.id, disc.required, disc.kind), ("t5", true, InputKind::Image));
    assert_eq!(disc.optional.iter().map(|o| o.id).collect::<Vec<_>>(), ["music", "unlocks"]);
    assert_eq!((arenas.id, arenas.required, arenas.kind), ("t4", false, InputKind::Image));
    assert_eq!(arenas.optional.iter().map(|o| o.id).collect::<Vec<_>>(), ["music"]);
    for (guests, id) in [(tag, "ttt"), (third, "t3")] {
        assert_eq!((guests.id, guests.required, guests.kind), (id, false, InputKind::Image));
        assert!(guests.optional.is_empty());
    }
    let wasm = Tekken5.logic();
    assert!(wasm.starts_with(b"\0asm"));
    for export in ["kumite_api", "kumite_start", "kumite_tick", "kumite_draw"] {
        assert!(wasm.windows(export.len()).any(|w| w == export.as_bytes()), "missing {export}");
    }
}

#[test]
fn failure_and_cancellation_are_atomic() -> Result<()> {
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("test.pak");
    let bad = tmp.path().join("other.iso");
    let cue = tmp.path().join("other.cue");
    fs::write(&out, b"good")?;
    fs::write(&bad, vec![0; 2048 * 64])?;
    fs::write(tmp.path().join("other.bin"), vec![0; 2352 * 64])?;
    fs::write(&cue, "FILE \"other.bin\" BINARY\n TRACK 01 MODE1/2352\n INDEX 01 00:00:00\n")?;
    for (id, source, stop, skip, msg) in [
        ("other", None, false, &[][..], "no game"),
        ("t5", None, false, &[], "disc is missing"),
        ("t5", Some(bad.as_path()), true, &[], "cancelled"),
        ("t5", Some(&cue), false, &["bogus"], "cannot leave out"),
        ("t5", Some(&bad), false, &[], "not a disc image"),
    ] {
        let err = build(id, source, &out, stop, skip).unwrap_err();
        assert!(format!("{err:#}").contains(msg), "{err:#}");
        assert_eq!(fs::read(&out)?, b"good");
        assert!(!out.with_extension("work").exists() && !out.with_extension("part").exists());
    }
    Ok(())
}

fn verify(path: &Path, music: bool, arenas: bool, locked: Option<bool>) -> Result<()> {
    let mut pak = Pak::open(BufReader::new(File::open(path)?))?;
    pak.verify()?;
    assert_eq!(pak.manifest().id, GAME.id);
    assert_eq!(pak.manifest().version, GAME.version);
    assert_eq!(pak.manifest().data, GAME.data);
    assert!(pak.logic()? == Tekken5.logic(), "the pak was built with different game logic");
    let index: Value = serde_json::from_slice(&pak.read("assets/manifest.json")?)?;
    assert_eq!(index["pack"], GAME.id);
    let within = &index["within"];
    let actors = within["actors"].as_object().unwrap();
    assert_eq!(actors.len(), 18);
    for (name, file) in actors {
        assert_eq!(*file, format!("t5/within/{name}.glb"));
        assert!(pak.size(&format!("assets/t5/within/{name}.glb")).is_some(), "{name}");
    }
    for file in ["moves", "items"].map(|k| within[k].as_str().unwrap()) {
        assert!(pak.size(&format!("assets/{file}")).is_some(), "{file}");
    }
    // Its songs belong to the part with the music.
    assert_eq!(within["music"].as_object().unwrap().is_empty(), !music);
    let levels = index["within"]["stages"].as_array().unwrap();
    let expected = [("lab_A", 6, 179), ("lab_B", 6, 211), ("egy_A", 7, 260), ("blu_A", 9, 278), ("blu_B", 9, 296)];
    assert_eq!(levels.len(), expected.len());
    for (stage, (code, count, enemies)) in levels.iter().zip(expected) {
        let rooms = stage["rooms"].as_array().unwrap();
        assert_eq!(rooms.len(), count);
        assert_eq!(rooms.iter().map(|r| r["enemies"].as_u64().unwrap()).sum::<u64>(), enemies);
        for (index, room) in rooms.iter().enumerate() {
            assert_eq!(room["file"], format!("t5/within/{code}_{:03}.glb", index + 1));
            let layout = format!("t5/within/{code}_{:03}.room", index + 1);
            assert_eq!(room["layout"], layout);
            assert!(pak.size(&format!("assets/{layout}")).is_some());
            assert_eq!(room["start"].as_array().unwrap().len(), 3);
            assert_eq!(room["facing"].as_array().unwrap().len(), 2);
        }
    }
    assert_eq!(index["arcade"]["names"].as_array().unwrap().len(), 780);
    assert_eq!(index["arcade"]["ranks"].as_array().unwrap().len(), 26);
    assert_eq!(index["arcade"]["ranks"][0], "Beginner");
    assert_eq!(index["arcade"]["ranks"][4], "6th kyu");
    let arcade = &index["arcade"];
    assert_eq!(arcade["names"][9 * 26 + 4], "Mangetsu-360");
    assert_eq!(arcade["names"][23 * 26 + 7], "YxxKxxL");
    assert_eq!(arcade["colors"].as_array().unwrap().len(), 780);
    assert_eq!(arcade["colors"][9 * 26 + 4], serde_json::json!([4, 4, 4, 4, 4, 4]));
    assert_eq!(arcade["palettes"][25]["file"], "t5/colors/25.t5");
    let story = arcade["story"].as_array().unwrap();
    assert_eq!(story.len(), 33);
    assert_eq!(arcade["endings"].as_array().unwrap().len(), 32);
    assert_eq!(story[0]["stages"][3]["scenes"][1][0][0][0], 77);
    assert_eq!(story[0]["stages"][3]["scenes"][1][0][4][0], 854);
    assert_eq!(story[30]["stages"][7]["performances"][0][0]["speech"][0][2]["file"], "t5/story/voice_9301.flac");
    for (id, route) in story.iter().enumerate() {
        assert_eq!(route["cards"].as_array().unwrap().len(), if id == 32 { 0 } else { 3 });
        assert_eq!(route["stages"].as_array().unwrap().len(), 9);
        assert_eq!(route["stages"][8]["opponent"][0], if id == 32 { 24 } else { 32 });
    }
    assert_eq!(story[30]["cards"][0]["ticks"], 945);
    assert_eq!(story[30]["cards"][0]["lines"][0][0], 150);
    assert_eq!(story[30]["stages"][7]["opponent"][0], 15);
    assert_eq!(story[30]["stages"][7]["arena"], 12);
    assert_eq!(story[30]["stages"][7]["scenes"][0].as_array().unwrap().len(), 2);
    assert_eq!(story[3]["stages"][6]["opponent"][0], 19);
    assert_eq!(story[3]["stages"][6]["arena"], 3);
    assert_eq!(story[3]["stages"][8]["opponent"][1], 3);
    let scenes = arcade["scenes"].as_array().unwrap();
    assert_eq!(scenes.len(), 33);
    assert_eq!(scenes[3]["intro"][0]["tracks"], serde_json::json!([0, null, 0, 1]));
    assert_eq!(scenes[32]["intro"][0]["tracks"], serde_json::json!([6, 2, 12, 13]));
    for (id, frames, at) in [(29, 176, 26), (8, 150, 16)] {
        let clip = &scenes[id]["intro"][0];
        assert_eq!(clip["frames"], frames);
        assert_eq!(clip["voice"][0], serde_json::json!([at, 0]));
    }
    assert_eq!(scenes[8]["intro"][0]["cues"].as_array().unwrap().len(), 3);
    // Jack-5 fires from both hands in his first entrance.
    let shots = scenes[21]["intro"][0]["flashes"].as_array().unwrap();
    assert_eq!(shots.len(), 6);
    assert_eq!(shots[0], serde_json::json!({"at":102,"joint":9,"turn":-10924,"show":{"Own":6}}));
    let paired: Vec<_> = scenes
        .iter()
        .enumerate()
        .flat_map(|(id, s)| {
            s["victory"]
                .as_array()
                .unwrap()
                .iter()
                .enumerate()
                .filter(|(_, clip)| clip["partner"].is_object())
                .map(move |(slot, _)| (id, slot))
        })
        .collect();
    assert_eq!(
        paired,
        [(5, 7), (6, 3), (6, 8), (7, 2), (14, 0), (15, 0), (16, 0), (17, 4), (20, 0), (23, 2), (23, 5), (26, 3)]
    );
    assert_eq!(scenes[16]["victory"][0]["partner"]["slot"], 0x4158);
    assert_eq!(scenes[15]["victory"][0]["partner"]["tracks"], serde_json::json!([null, null, 20, 21]));
    assert_eq!(scenes[10]["intro"][0]["tracks"], serde_json::json!([0, 0, 0, 1]));
    assert_eq!(scenes[30]["intro"][3]["tracks"], serde_json::json!([3, 3, 6, 7]));
    for (id, s) in scenes.iter().enumerate() {
        assert!(
            s["fall"][1].as_u64().is_some_and(|n| n > 0) && s["loss"].is_number(),
            "missing Continue pose for {id}"
        );
    }
    assert!(
        scenes.iter().all(|s| ["intro", "victory"].iter().all(|&k| s[k].as_array().is_some_and(|a| !a.is_empty())))
    );
    assert_eq!(scenes[30]["intro"][3]["text"][0], serde_json::json!([30, 150, 181]));
    assert_eq!(scenes[10]["intro"][0]["voice"][0], serde_json::json!([111, 0]));
    assert_eq!(arcade["speech"].as_array().unwrap().iter().map(|s| s.as_array().unwrap().len()).sum::<usize>(), 181);
    assert!(index["locked"].is_boolean());
    if let Some(locked) = locked {
        assert_eq!(index["locked"], locked);
    }
    assert_eq!(index["combat"]["version"], 25);
    assert_eq!(index["combat"]["file"], "t5/combat.t5");
    assert_eq!(index["format"], ok_tekken5_converter::pack::FORMAT);
    assert_eq!(index["source"]["disc"], "SLUS-21059");
    // The guests' costumes follow those of the disc, each from its own disc.
    let fighters = index["fighters"].as_array().unwrap();
    let from = |disc: &str| fighters.iter().filter(|f| f["file"].as_str().unwrap().starts_with(disc)).count();
    let guests = [from("ttt/"), from("t3/")];
    assert!([0, 23].contains(&guests[0]) && [0, 4].contains(&guests[1]), "{guests:?}");
    assert_eq!(index["guests"].is_object(), guests != [0, 0]);
    for (key, count) in [
        ("stages", if arenas { 31 } else { 18 }),
        ("fighters", 80 + guests[0] + guests[1]),
        ("items", 693),
        ("pictures", 123),
        // 201 of them are the cries of the hurt, one is the laser of Devil Jin.
        ("effects", 721),
        ("music", if music { 42 } else { 0 }),
    ] {
        assert_eq!(index[key].as_array().unwrap().len(), count, "{key}");
    }
    for (id, stage) in index["stages"].as_array().unwrap().iter().enumerate() {
        let file = stage["file"].as_str().unwrap();
        assert_eq!(file.starts_with("t4/arenas/"), id >= 18, "{file}");
        assert_eq!(stage["air"].is_object(), id >= 18, "{file}");
    }
    let cloth: Vec<_> = index["fighters"].as_array().unwrap().iter().filter_map(|c| c.get("cloth")).collect();
    assert_eq!(cloth.len(), 74);
    assert_eq!(cloth.iter().map(|rig| rig["joints"].as_array().unwrap().len()).sum::<usize>(), 1507);
    assert_eq!(cloth.iter().map(|rig| rig["shapes"].as_array().unwrap().len()).sum::<usize>(), 717);
    for slot in ["03", "05", "06", "08", "select"] {
        let file = format!("assets/t5/effects/33_{slot}.flac");
        let info = pak.read_part(&file, 18, 4)?;
        let format = u32::from_be_bytes(info.try_into().unwrap());
        // FLAC STREAMINFO includes a 20-bit rate and channel count minus one.
        assert_eq!(format >> 12, 48000);
        assert_eq!((format >> 9) & 7, 1);
    }
    const PLACES: [&str; 5] = ["t5/", "t4/", "pictures/t4/", "ttt/", "t3/"];
    let mut paths = HashSet::new();
    fn collect(v: &Value, paths: &mut HashSet<String>) {
        match v {
            Value::Array(list) => list.iter().for_each(|x| collect(x, paths)),
            Value::Object(map) => {
                for (key, x) in map {
                    if matches!(key.as_str(), "file" | "portrait" | "parts" | "picture" | "music")
                        && let Some(path) = x.as_str()
                    {
                        assert!(PLACES.iter().any(|p| path.starts_with(p)), "{path}");
                        paths.insert(format!("assets/{path}"));
                    } else {
                        collect(x, paths);
                    }
                }
            }
            // (lists of files, such as the guests' faces)
            Value::String(path) if PLACES.iter().any(|p| path.starts_with(p)) => {
                paths.insert(format!("assets/{path}"));
            }
            _ => {}
        }
    }
    collect(&index, &mut paths);
    // The pictures of the hit effects are in the combat data instead.
    let combat: book::Combat = postcard::from_bytes(&pak.read("assets/t5/combat.t5")?)?;
    let cases = [6, 7].map(|effect| &combat.flashes.things[&(21, effect)][0]);
    assert!(cases.iter().all(|c| c.path.len() == 32 && c.parts.len() == 1 && !c.added && !c.back));
    assert_eq!(cases.map(|c| c.path[3][0][0]), [-268, 233]);
    paths.extend(combat.flashes.things.values().flatten().map(|t| format!("assets/{}", t.file)));
    let flashes = &combat.flashes;
    let layers = flashes.own.iter().chain([&flashes.alex]).flat_map(|own| own.values().flatten());
    let aura = flashes.aura.iter().flat_map(|a| a.1.iter().map(|h| &h.layer));
    paths.extend(layers.chain(flashes.shared.values()).chain(aura).map(|l| format!("assets/{}", l.file)));
    for path in &paths {
        if path.ends_with(".mot") {
            assert_eq!(pak.read_part(path, 0, 2)?, 100u16.to_le_bytes());
            continue;
        }
        if matches!(path.as_str(), "assets/t5/combat.t5" | "assets/t4/force.t5" | "assets/t5/within/moves.t5")
            || path.ends_with(".room")
        {
            assert!(pak.size(path).is_some_and(|n| n > 0));
            continue;
        }
        if path.ends_with(".json") {
            serde_json::from_slice::<Value>(&pak.read(path)?)?;
            continue;
        }
        let magic = match path.rsplit('.').next().unwrap() {
            "glb" => b"glTF",
            "m2v" => b"\0\0\x01\xb3",
            "png" => b"\x89PNG",
            "flac" => b"fLaC",
            "t5" if path.starts_with("assets/t5/acting/") => b"T5AC",
            "t5" if path.starts_with("assets/t5/victory/") => b"T5VP",
            "t5" => b"T5CL",
            _ => panic!("unexpected resource {path}"),
        };
        assert_eq!(pak.read_part(path, 0, 4)?, magic, "{path}");
    }
    paths.extend(["manifest.json".into(), "logic.wasm".into(), "assets/manifest.json".into()]);
    let names: HashSet<_> = pak.names()?.into_iter().collect();
    // The game finds the guests' voices and effect pictures by name, not through the index.
    let voice = |name: &str| {
        let bank = name.strip_prefix("assets/t5/effects/").and_then(|n| n.split('_').next()?.parse::<u32>().ok());
        bank.is_some_and(|b| (60..70).contains(&b))
    };
    let by_name = |name: &str| guests != [0, 0] && (voice(name) || name.starts_with("assets/flights/"));
    let apart: Vec<_> = names.symmetric_difference(&paths).filter(|n| paths.contains(*n) || !by_name(n)).collect();
    assert!(apart.is_empty(), "{} files only in the pak or only in its index: {apart:?}", apart.len());
    if guests[0] > 0 {
        assert!(names.contains("assets/t5/effects/69_03.flac"), "Angel's own voice is missing");
    }
    Ok(())
}

#[test]
fn optional_disc_builds() -> Result<()> {
    let Some(disc) = std::env::var_os("T5_DISC") else { return Ok(()) };
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("t5.pak");
    for skip in [&["music", "unlocks"][..], &[]] {
        build(GAME.id, Some(Path::new(&disc)), &out, false, skip)?;
        verify(&out, !skip.contains(&"music"), false, Some(skip.contains(&"unlocks")))?;
        // Release the temporary pak before staging the next disc conversion.
        fs::remove_file(&out)?;
    }
    if let Some(arenas) = std::env::var_os("T4_DISC") {
        build_with(GAME.id, Some(Path::new(&disc)), Some(Path::new(&arenas)), &out, false, &["music"])?;
        verify(&out, false, true, Some(false))?;
    }
    Ok(())
}

#[test]
fn local_pak() -> Result<()> {
    if let Some(path) = std::env::var_os("OK_T5_PAK") {
        let pak = Pak::open(BufReader::new(File::open(&path)?))?;
        let music = pak.size("assets/t5/music/30.flac").is_some();
        let arenas = pak.names()?.iter().any(|n| n.starts_with("assets/t4/arenas/"));
        verify(Path::new(&path), music, arenas, None)?;
    }
    Ok(())
}

/// Pass the actual engine and a local pak to exercise the WebAssembly game
/// boundary, input translation, file services, GPU resources and overlays.
#[test]
fn render_in_openkumite() -> Result<()> {
    let (Some(engine), Some(pak)) = (std::env::var_os("OPENKUMITE"), std::env::var_os("OK_T5_PAK")) else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    let mut pictures = HashSet::new();
    // Each mask lasts one second. Select Practice, Jin and Kazuya in
    // second outfits, then move four stages left from Acid Rain.
    let practice = "32,0,32,0,32,0,32,0,32,0,32,256,32,128,0,128,4,64,0,64,4,0,0,64,0,64,0,64,0,64,256,0,0";
    // VS Battle, Devil Jin and Christie, City at Sunset. Wait for both
    // entrance shots using the stock pad path and the packaged module.
    let duel =
        "32,0,32,0,32,256,16,128,0,128,0,128,0,128,0,128,8,128,0,128,4,64,0,64,0,64,0,64,0,64,256,0,0,0,0,0,0,0,0,0";
    let lab = "32,0,32,0,32,0,32,0,32,0,32,0,32,256,0,16,64,16,17,16,16,16,128,528,528,513,516,513";
    let idle = format!("32,256,0,4,256{}", ",0".repeat(166));
    for (screen, ticks, pads) in [
        // Exercise first run and confirmation before loading the saved level.
        ("setup", "6", "0"),
        ("apply", "31", "256"),
        ("menu", "5", "0"),
        ("select", "10", "256"),
        ("battle", "137", "520,0,1"),
        ("pause", "202", "520,0,1,256"),
        ("exit_game", "18", "16"),
        ("within_entry", "834", "32,0,32,0,32,0,32,0,32,0,32,0,32,256"),
        ("within_last_stage", "990", "32,0,32,0,32,0,32,0,32,0,32,0,32,64,0,256,0"),
        ("within_guards", "1425", lab),
        ("within_attack", "1512", lab),
        ("gallery", "440", "16,0,16,0,16,256,0,256"),
        ("story_opening", "420", "256,0,4,0,0,0,0"),
        ("story_next", "540", "256,0,4,0,8,0,0,0,0"),
        ("story_versus", "421", "256,0,4,0,256,0,0,0"),
        ("story_intro", "407", "256,0,4,0,256,0,256"),
        ("story_camera", "610", "256,0,4,0,256,0,256,0,256,0,256"),
        ("story_battle", "835", "256,0,4,0,256,0,256,0,256,0,256,0,0,0"),
        ("arcade_versus", "422", "32,256,0,4,0,0,0,0"),
        ("arcade_entrance", "740", "32,256,0,4,0,0,0,0,0,0,0,0,0"),
        ("arcade_dialogue", "923", "32,256,0,4,0,0,0,0,0,0,0,0,0,0,0,0"),
        ("arcade_round_open", "963", "32,256,0,4,0,0,0,0,0,0,0,0,0,0,0,0,0"),
        ("arcade_fight", "455", "32,256,0,4,256,0,0,0"),
        ("arcade_pause", "503", "32,256,0,4,256,0,0,0,256"),
        ("arcade_commands", "642", "32,256,0,4,256,0,0,0,256,32,8"),
        ("arcade_controller", "892", "32,256,0,4,256,0,0,0,256,32,0,32,0,32,8"),
        ("arcade_ground", "1820", &idle),
        ("arcade_replay", "2850", &idle),
        ("arcade_continue", "6726", &idle),
        ("arcade_game_over", "7609", &idle),
        ("arcade_times", "7806", &idle),
        ("arcade_survivors", "8586", &idle),
        ("arcade_usage", "9951", &idle),
        ("difficulty", "145", "16,256,32"),
        ("devil_jin_entrance", "1966", duel),
        ("christie_entrance", "2139", duel),
        ("practice_stage", "1751", practice),
        ("practice_vs", "1836", practice),
        ("practice", "1942", practice),
        ("practice_pause", "2010", &format!("{practice},256")),
        ("jump", "2002", &format!("{practice},16")),
        ("crouch", "2002", &format!("{practice},32")),
        ("cpu_training", "2060", &format!("{practice},256,128")),
        ("defensive_list", "2180", &format!("{practice},256,64,8,4")),
        ("defensive_drill", "2360", &format!("{practice},256,64,8,4,1,256,512,0")),
        ("numerical", "2790", &format!("{practice},256,32,0,32,0,32,0,32,128,32,128,32,128,256")),
        ("list", "2067", &format!("{practice},256,8")),
        ("practice_combo", "2132", &format!("{practice},256,8,256")),
        ("practice_four", "2110", &format!("{practice},128,3,0")),
        ("practice_axe", "2242", &format!("{practice},256,8,32,256,0")),
        ("practice_rise", "2291", &format!("{practice},256,8,32,256,0,0")),
        ("throw", "2068", &format!("{practice},128,10")),
        ("throw_lift", "2134", &format!("{practice},128,10,0,0")),
        ("throw_landing", "2170", &format!("{practice},128,10,0,0")),
        ("throw_push_up", "2194", &format!("{practice},128,10,0,0")),
        ("throw_stand", "2205", &format!("{practice},128,10,0,0")),
        ("throw_switch", "2155", &format!("{practice},128,5,0,0")),
        ("stance", "2708", &format!("{practice},256,8,128,0,128,0,128,0,128,0,128,256,0")),
        ("juggle", "3333", &format!("{practice},256,8,128,0,128,0,128,0,128,0,128,0,128,0,128,32,0,32,0,32,256,0")),
        (
            "ten_hit",
            "3586",
            &format!("{practice},256,8,128,0,128,0,128,0,128,0,128,0,128,0,128,0,128,0,128,32,256,0,0,0,0,0"),
        ),
    ] {
        if screen == "menu" {
            // The engine deliberately disables writes during screenshot runs.
            fs::write(tmp.path().join("openkumite_pak_t5-difficulty"), "01")?;
        }
        let file = tmp.path().join(format!("{screen}.png"));
        let result = std::process::Command::new(&engine)
            .arg(&pak)
            .args(["--size", "960x720", "--frames", ticks, "--pads", pads, "--shot"])
            .arg(&file)
            .env("OPENKUMITE_SAVE_DIR", tmp.path())
            .output()?;
        assert!(result.status.success(), "{screen}: {}", String::from_utf8_lossy(&result.stderr));
        let bytes = fs::read(file)?;
        assert!(bytes.starts_with(b"\x89PNG") && bytes.len() > 20_000, "empty {screen}");
        assert!(pictures.insert(bytes), "unchanged {screen}");
    }
    Ok(())
}

/// Look for dark one- or two-pixel lines in uninterrupted sky. Comparing
/// neighbours instead of a golden image tolerates different GPU rounding.
#[test]
fn arena_sky_is_continuous_without_msaa() -> Result<()> {
    let (Some(engine), Some(pak)) = (std::env::var_os("OPENKUMITE"), std::env::var_os("OK_T5_PAK")) else {
        return Ok(());
    };
    let tmp = tempfile::tempdir()?;
    fs::write(tmp.path().join("openkumite_pak_t5-difficulty"), "01")?;
    // VS, Kazuya and Christie. Alternate Left and Up to reach Dragon's
    // Nest before stage selection times out. Right selects Polar Paradise.
    for (arena, movement, x, y, w, h) in
        [("dragons_nest", "64,16,64,16,64,16,64,16,64", 369, 204, 95, 92), ("polar_paradise", "128", 145, 142, 177, 68)]
    {
        let pads = format!("32,0,32,0,32,256,32,4,128,0,128,4,{movement},256,0,256,0,256,0,0,0,0");
        let ticks = (pads.matches(',').count() * 60 + 25).to_string();
        let file = tmp.path().join(format!("{arena}.png"));
        let result = std::process::Command::new(&engine)
            .arg(&pak)
            .args([
                "--size", "960x720", "--look", "original", "--aa", "off", "--frames", &ticks, "--pads", &pads, "--shot",
            ])
            .arg(&file)
            .env("OPENKUMITE_SAVE_DIR", tmp.path())
            .output()?;
        assert!(result.status.success(), "{arena}: {}", String::from_utf8_lossy(&result.stderr));
        let sky = image::open(file)?.crop_imm(x, y, w, h).to_rgb8();
        let mut seams = 0;
        for row in sky.as_raw().as_chunks::<3>().0.chunks_exact(w as usize) {
            for band in row.windows(5) {
                if (0..3).any(|c| band[2][c].saturating_add(8) < band[0][c].min(band[4][c])) {
                    seams += 1;
                }
            }
        }
        let blue = sky.pixels().map(|p| u32::from(p[2])).sum::<u32>() / (w * h);
        assert!(blue > 180, "{arena}: expected bright sky");
        assert!(seams < 10, "{arena}: found {seams} dark pixels along the cloud seams");
    }
    Ok(())
}
