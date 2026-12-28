//! The CLI and OpenKumite's installable module share one disc-to-pak pipeline.
mod arcade;
#[path = "../game/src/book.rs"]
mod book;
mod cloth;
mod colors;
mod combat;
#[path = "../game/src/drape.rs"]
mod drape;
mod effects;
mod ending;
#[path = "../game/src/script.rs"]
mod script;
mod story;
mod within;
use anyhow::{Context, Result, ensure};
use ok_pak_common::builder::{Game, Input, InputKind, Job, Out, Pak, PakBuilder, Part, Renamed, Sources};
use ok_tekken5_converter::{archive::Disc, pack};

const LOGIC: &[u8] = include_bytes!("../logic/tekken5.wasm");
const UNLOCKS: &str = "unlocks";
const MUSIC_BYTES: u64 = 524_000_000;

pub const GAME: Game = Game {
    id: pack::KIND,
    name: "Tekken 5",
    version: env!("CARGO_PKG_VERSION"),
    data: 4,
    stage: Some("ALPHA"),
    inputs: &[Input {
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
    }],
};

pub struct Tekken5;

// Pak::take adds assets/ itself. Keep the converter's manifest separate from
// the engine manifest that Pak::new writes at the root.
fn destination(path: &str) -> Option<String> {
    match path {
        "manifest.json" => Some(path.to_owned()),
        _ => path.strip_prefix("assets/").map(str::to_owned),
    }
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
        combat::add(&disc, &files, locked, labels, within)?;
        (job.log)("[t5] Writing the OpenKumite pak");
        let pak = Pak::new(&GAME, LOGIC, job, out)?;
        pak.take(&files)?;
        pak.finish()
    }
}
