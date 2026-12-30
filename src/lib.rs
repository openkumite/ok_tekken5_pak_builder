//! The CLI and OpenKumite's installable module share one disc-to-pak pipeline.
mod arcade;
mod arenas4;
mod assault;
#[path = "../game/src/book.rs"]
mod book;
mod cloth;
mod colors;
mod combat;
#[path = "../game/src/drape.rs"]
mod drape;
mod effects;
mod ending;
mod flashes;
mod glb;
mod guests;
mod lists;
mod third;
// The pads of the engine. The builder does without its SDK.
mod button {
    pub const ATTACKS: [u16; 4] = [1, 2, 4, 8];
    pub const UP: u16 = 1 << 4;
    pub const DOWN: u16 = 1 << 5;
    pub const LEFT: u16 = 1 << 6;
    pub const RIGHT: u16 = 1 << 7;
}
#[path = "../game/src/moves.rs"]
#[allow(dead_code)]
mod moves;
mod plates;
mod props;
mod ring;
#[path = "../game/src/script.rs"]
mod script;
mod soldiers;
mod story;
mod within;
use anyhow::{Context, Result, ensure};
use ok_converter_common::io::{DiscFile, Vfs};
use ok_pak_common::builder::{Game, Input, InputKind, Job, Out, Pak, PakBuilder, Part, Renamed, Sources};
use ok_tekken5_converter::{archive::Disc, pack};

const LOGIC: &[u8] = include_bytes!("../logic/tekken5.wasm");
const UNLOCKS: &str = "unlocks";
const MUSIC_BYTES: u64 = 524_000_000;

const ARENAS: &str = "t4";
const FIGHTERS: &str = "ttt";
const VISITORS: &str = "t3";

pub const GAME: Game = Game {
    id: pack::KIND,
    name: "Tekken 5",
    version: env!("CARGO_PKG_VERSION"),
    data: 8,
    stage: Some("ALPHA"),
    inputs: &[
        Input {
            id: pack::KIND,
            name: "Tekken 5",
            about: "PlayStation 2, USA (SLUS-21059). Story Battle, Arcade, local fights, practice, motion gallery and the opening of Devil Within and its five stages to explore.",
            choose: "Choose the USA disc image (.iso, .chd, .cue with .bin), or a .zip or .7z containing it.",
            required: true,
            kind: InputKind::Image,
            types: &[],
            bytes: 4_050_000_000,
            optional: &[
                Part { id: pack::OPTIONAL[0].0, name: "Music", bytes: MUSIC_BYTES },
                Part { id: UNLOCKS, name: "Unlock all characters and arenas", bytes: 0 },
            ],
        },
        Input {
            id: ARENAS,
            name: "Tekken 4",
            about: "PlayStation 2, Europe (SCES-50878) or USA (SLUS-20328). Adds its 13 arenas with their crowds and breakable objects, and the four stages of Tekken Force. Tekken 5 is complete without it.",
            choose: "Choose the disc image (.iso, .chd, .cue with .bin), or a .zip or .7z containing it.",
            required: false,
            kind: InputKind::Image,
            types: &[],
            // Arenas and Tekken Force, which pass through files of their own first.
            bytes: 870_000_000,
            optional: &[Part { id: "music", name: "Music", bytes: 200_000_000 }],
        },
        Input {
            id: FIGHTERS,
            name: "Tekken Tag Tournament",
            about: "PlayStation 2, USA v2.00 (SLUS-20001). Adds Jun Kazama, Unknown, Ogre, True Ogre, Kunimitsu, Michelle Chang and Devil with Angel as a costume, and Alex as a costume of Roger Jr. Tekken 5 is complete without it.",
            choose: "Choose the disc image (.iso, .chd, .cue with .bin), or a .zip or .7z containing it.",
            required: false,
            kind: InputKind::Image,
            types: &[],
            // The fighters, which pass through files of their own first.
            bytes: 400_000_000,
            optional: &[],
        },
        Input {
            id: VISITORS,
            name: "Tekken 3",
            about: "PlayStation, USA (SLUS-00402). Adds Gon and Dr. Bosconovitch. Tekken 5 is complete without it.",
            choose: "Choose the disc image (.cue with .bin, .chd, .iso), or a .zip or .7z containing it.",
            required: false,
            kind: InputKind::Image,
            types: &[],
            bytes: 120_000_000,
            optional: &[],
        },
    ],
};

pub struct Tekken5;

// The arenas and the manifest entry of Tekken Force.
type Levels = (Vec<arenas4::Level>, serde_json::Value);

// Pak::take adds assets/ itself. Keep the converter's manifest separate from
// the engine manifest that Pak::new writes at the root.
fn destination(path: &str) -> Option<String> {
    match path {
        "manifest.json" => Some(path.to_owned()),
        _ => path.strip_prefix("assets/").map(str::to_owned),
    }
}

impl Tekken5 {
    // The converter of the second disc has no switch for the arenas alone.
    // Let it run, but keep nothing else of what it writes.
    fn arenas(&self, from: &Sources, job: &Job, to: &dyn Vfs, common: &[u8]) -> Result<Levels> {
        let source = from.get(ARENAS).context("the t4 disc is missing")?;
        let mut skip: Vec<_> = source.skip.iter().map(String::as_str).collect();
        skip.push("movies");
        let disc = job.disc(from, ARENAS)?;
        let files = job.folder(ARENAS);
        let dest = Renamed { to: &files, name: &arenas4::wanted };
        (job.log)("[t4] Converting the Tekken 4 disc for its arenas. This takes a few minutes");
        ok_tekken4_converter::pack::convert(&job.ctx(&dest), disc.data()?, &skip)?;
        if !skip.contains(&"music") {
            arenas4::endings(disc.data()?, &files)?;
        }
        (job.log)("[t4] Preparing the arenas for Tekken 5");
        let levels = arenas4::add(&files, to, || job.go())?;
        (job.log)("[t4] Preparing Tekken Force");
        let force = assault::add(&files, to, common, || job.go())?;
        files.remove_all("")?;
        Ok((levels, force))
    }

    // Keep the fighters of the third disc in a folder until the others are read.
    fn guests(&self, from: &Sources, job: &Job, files: &dyn Vfs) -> Result<()> {
        let disc = job.disc(from, FIGHTERS)?;
        let dest = Renamed { to: files, name: &guests::wanted };
        (job.log)("[ttt] Converting the Tekken Tag Tournament disc for its fighters. This takes a few minutes");
        let skip = ["endings", "opening", "movies", "music"];
        ok_tekken_tag_converter::pack::convert(&job.ctx(&dest), disc.data()?, false, &skip)?;
        job.go()
    }
}

impl Tekken5 {
    fn visitors(&self, from: &Sources, job: &Job, files: &dyn Vfs) -> Result<()> {
        let disc = job.disc(from, VISITORS)?;
        let dest = Renamed { to: files, name: &third::wanted };
        (job.log)("[t3] Converting the Tekken 3 disc for its fighters. This takes a few minutes");
        third::convert(&job.ctx(&dest), disc.data()?)?;
        job.go()
    }
}

// Another pak with these fighters has its own menus. It shows the portraits
// and the impact sprites, and has no Customize.
fn shared(path: &str) -> Option<String> {
    destination(path).filter(|file| match file.strip_prefix("t5/textures/") {
        // (the first is Jinpachi, who has no portrait)
        Some(picture) => {
            picture == "0082_42.png" || picture.starts_with("0017_") || ("0187".."0230").contains(&picture)
        }
        None => !file.starts_with("t5/items/") && !file.ends_with("_parts.glb"),
    })
}

/// The fighters and arenas for another pak, into `files`, which reads back what it has. Each fighter's moves have a
/// file of their own there.
pub fn convert(image: &dyn DiscFile, job: &Job, files: &dyn Vfs) -> Result<()> {
    (job.log)("[t5] Fighters, arenas and music");
    pack::convert(&job.ctx(&Renamed { to: files, name: &shared }), image, &[])?;
    let disc = Disc::open(image)?;
    effects::add(&disc, files)?;
    job.go()?;
    (job.log)("[t5] Moves and voices");
    let labels = serde_json::json!({ "ranks": [], "names": [], "speech": arcade::speech(&disc, files)? });
    combat::add(&disc, files, false, labels, None, Default::default(), (None, None))
}

impl PakBuilder for Tekken5 {
    fn games(&self) -> &'static [Game] {
        &[GAME]
    }

    fn logic(&self) -> &'static [u8] {
        LOGIC
    }

    fn build(&self, game: &str, from: &Sources, job: &Job, out: &mut dyn Out) -> Result<()> {
        ensure!(game == GAME.id, "no game {game}");
        job.go()?;
        let source = from.get(game).context("the t5 disc is missing")?;
        // Unlocks change the selection rules only. Arcade opponents and stages
        // still require the complete disc data in a restricted pak.
        let locked = source.skip.iter().any(|id| id == UNLOCKS);
        let skip: Vec<_> = source.skip.iter().map(String::as_str).filter(|&id| id != UNLOCKS).collect();
        let disc = job.disc(from, game)?;
        let files = job.folder(game);
        let dest = Renamed { to: &files, name: &destination };
        (job.log)("[t5] Converting the USA disc");
        pack::convert(&job.ctx(&dest), disc.data()?, &skip)?;
        (job.log)("[t5] Decoding battle voices and sound effects");
        let image = disc.data()?;
        let disc = Disc::open(image)?;
        effects::add(&disc, &files)?;
        job.go()?;
        (job.log)("[t5] Reading fighter commands, attack frames and arena walls");
        let mut labels = arcade::labels(&disc, image, &files)?;
        labels["speech"] = arcade::speech(&disc, &files)?;
        (job.log)("[t5] Reading Arcade Battle costume palettes");
        labels["palettes"] = colors::add(&disc, &files)?;
        job.go()?;
        (job.log)("[t5] Preparing Story Battle endings");
        labels["endings"] = serde_json::to_value(ending::add(&disc, &files, job)?)?;
        job.go()?;
        (job.log)("[t5] Converting all five Devil Within stages");
        let within = within::add(&disc, &files, || job.go())?;
        let (levels, force) = if from.contains_key(ARENAS) {
            self.arenas(from, job, &files, &combat::common(&disc)?)?
        } else {
            Default::default()
        };
        let others = job.folder(FIGHTERS);
        let guests = from.contains_key(FIGHTERS);
        if guests {
            self.guests(from, job, &others)?;
            (job.log)("[ttt] Preparing the fighters for Tekken 5");
        }
        let guests = guests.then_some(&others as &dyn Vfs);
        let third = job.folder(VISITORS);
        let visitors = from.contains_key(VISITORS);
        if visitors {
            self.visitors(from, job, &third)?;
            (job.log)("[t3] Preparing the fighters for Tekken 5");
        }
        let guests = (guests, visitors.then_some(&third as &dyn Vfs));
        combat::add(&disc, &files, locked, labels, Some(within), (levels, force), guests)?;
        others.remove_all("")?;
        third.remove_all("")?;
        (job.log)("[t5] Writing the OpenKumite pak");
        let pak = Pak::new(&GAME, LOGIC, job, out)?;
        pak.take(&files)?;
        pak.finish()
    }
}
