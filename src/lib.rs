//! The CLI and OpenKumite's installable module share one disc-to-pak pipeline.
mod effects;
use anyhow::{Context, Result, ensure};
use ok_pak_common::builder::{Game, Input, InputKind, Job, Out, Pak, PakBuilder, Part, Renamed, Sources};
use ok_tekken5_converter::{archive::Disc, pack};

const LOGIC: &[u8] = include_bytes!("../logic/tekken5.wasm");
const MUSIC_BYTES: u64 = 524_000_000;

pub const GAME: Game = Game {
    id: pack::KIND,
    name: "Tekken 5",
    version: env!("CARGO_PKG_VERSION"),
    data: 1,
    stage: Some("ALPHA"),
    inputs: &[Input {
        id: pack::KIND,
        name: "Tekken 5",
        about: "PlayStation 2, USA (SLUS-21059). Motion gallery and experimental local fights.",
        choose: "Choose the USA disc image (.iso, .chd, .cue with .bin), or a .zip or .7z containing it.",
        required: true,
        kind: InputKind::Image,
        types: &[],
        bytes: 2_410_000_000,
        optional: &[Part { id: pack::OPTIONAL[0].0, name: "Music", bytes: MUSIC_BYTES }],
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
        let skip: Vec<_> = source.skip.iter().map(String::as_str).collect();
        let disc = job.disc(from, game)?;
        let files = job.folder(game);
        let dest = Renamed { to: &files, name: &destination };
        (job.log)("[t5] Converting the USA disc");
        pack::convert(&job.ctx(&dest), disc.data()?, &skip)?;
        (job.log)("[t5] Decoding battle voices and sound effects");
        effects::add(&Disc::open(disc.data()?)?, &files)?;
        (job.log)("[t5] Writing the OpenKumite pak");
        let pak = Pak::new(&GAME, LOGIC, job, out)?;
        pak.take(&files)?;
        pak.finish()
    }
}
