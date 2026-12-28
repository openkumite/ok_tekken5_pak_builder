//! No image or game data is required by CI. Set T5_DISC to test the real pipeline.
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

fn build(id: &str, path: Option<&Path>, dest: &Path, stop: bool, skip: &[&str]) -> Result<()> {
    let mut from = Sources::new();
    if let Some(path) = path {
        let files = Files::at(path, InputKind::Image)?;
        from.insert(GAME.id.into(), Source { files, skip: skip.iter().map(|s| s.to_string()).collect() });
    }
    build_file(&Tekken5, id, &from, dest, &|_| {}, &|| stop, &AtomicU64::default())
}

#[test]
fn describes_the_disc_and_embeds_the_game() {
    let [game] = Tekken5.games() else { panic!("expected a single game") };
    let [disc] = game.inputs else { panic!("expected one image") };
    assert_eq!((game.id, game.data, game.version), ("t5", 4, env!("CARGO_PKG_VERSION")));
    assert_eq!((disc.id, disc.required, disc.kind), ("t5", true, InputKind::Image));
    assert_eq!(disc.optional.iter().map(|o| o.id).collect::<Vec<_>>(), ["music", "unlocks"]);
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

fn verify(path: &Path, music: bool, locked: Option<bool>) -> Result<()> {
    let mut pak = Pak::open(BufReader::new(File::open(path)?))?;
    pak.verify()?;
    assert_eq!(pak.manifest().id, GAME.id);
    assert_eq!(pak.manifest().version, GAME.version);
    assert_eq!(pak.manifest().data, GAME.data);
    assert!(pak.logic()? == Tekken5.logic(), "the pak was built with different game logic");
    let index: Value = serde_json::from_slice(&pak.read("assets/manifest.json")?)?;
    assert_eq!(index["pack"], GAME.id);
    assert!(index["locked"].is_boolean());
    if let Some(locked) = locked {
        assert_eq!(index["locked"], locked);
    }
    assert_eq!(index["combat"]["version"], 5);
    assert_eq!(index["combat"]["file"], "t5/combat.t5");
    assert_eq!(index["format"], ok_tekken5_converter::pack::FORMAT);
    assert_eq!(index["source"]["disc"], "SLUS-21059");
    for (key, count) in [
        ("stages", 18),
        ("fighters", 80),
        ("items", 693),
        ("pictures", 123),
        ("effects", 170),
        ("music", if music { 42 } else { 0 }),
    ] {
        assert_eq!(index[key].as_array().unwrap().len(), count, "{key}");
    }
    for slot in ["03", "05", "06", "08", "select"] {
        let file = format!("assets/t5/effects/33_{slot}.flac");
        let info = pak.read_part(&file, 18, 4)?;
        let format = u32::from_be_bytes(info.try_into().unwrap());
        // FLAC STREAMINFO includes a 20-bit rate and channel count minus one.
        assert_eq!(format >> 12, 48000);
        assert_eq!((format >> 9) & 7, 1);
    }
    let mut paths = HashSet::new();
    fn collect(v: &Value, paths: &mut HashSet<String>) {
        match v {
            Value::Array(list) => list.iter().for_each(|x| collect(x, paths)),
            Value::Object(map) => {
                for (key, x) in map {
                    if matches!(key.as_str(), "file" | "portrait" | "parts")
                        && let Some(path) = x.as_str()
                    {
                        assert!(path.starts_with("t5/"), "{path}");
                        paths.insert(format!("assets/{path}"));
                    } else {
                        collect(x, paths);
                    }
                }
            }
            _ => {}
        }
    }
    collect(&index, &mut paths);
    for path in &paths {
        if path == "assets/t5/combat.t5" {
            assert!(pak.size(path).is_some());
            continue;
        }
        let magic = match path.rsplit('.').next().unwrap() {
            "glb" => b"glTF",
            "png" => b"\x89PNG",
            "flac" => b"fLaC",
            _ => panic!("unexpected resource {path}"),
        };
        assert_eq!(pak.read_part(path, 0, 4)?, magic, "{path}");
    }
    paths.extend(["manifest.json".into(), "logic.wasm".into(), "assets/manifest.json".into()]);
    assert_eq!(pak.names()?.into_iter().collect::<HashSet<_>>(), paths);
    Ok(())
}

#[test]
fn optional_disc_builds() -> Result<()> {
    let Some(disc) = std::env::var_os("T5_DISC") else { return Ok(()) };
    let tmp = tempfile::tempdir()?;
    let out = tmp.path().join("t5.pak");
    for skip in [&["music", "unlocks"][..], &[]] {
        build(GAME.id, Some(Path::new(&disc)), &out, false, skip)?;
        verify(&out, !skip.contains(&"music"), Some(skip.contains(&"unlocks")))?;
        // Release the temporary pak before staging the next disc conversion.
        fs::remove_file(&out)?;
    }
    Ok(())
}

#[test]
fn local_pak() -> Result<()> {
    if let Some(path) = std::env::var_os("OK_T5_PAK") {
        let pak = Pak::open(BufReader::new(File::open(&path)?))?;
        let music = pak.size("assets/t5/music/30.flac").is_some();
        verify(Path::new(&path), music, None)?;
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
    for (screen, ticks, pads) in [
        // Exercise first run and confirmation before loading the saved level.
        ("setup", "6", "0"),
        ("apply", "31", "256"),
        ("menu", "5", "0"),
        ("select", "10", "256"),
        ("battle", "137", "520,0,1"),
        ("pause", "202", "520,0,1,256"),
        ("gallery", "320", "16,0,16,256,0,256"),
        ("intro", "458", "256,0,256,0,0,0,0"),
        ("difficulty", "145", "16,256,32"),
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
