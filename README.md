# Tekken 5 for OpenKumite (alpha)

Build an [OpenKumite](https://github.com/openkumite/openkumite) pak from your own **Tekken 5 USA disc for PlayStation 2 (SLUS-21059)**. The pak includes a motion gallery and experimental 60 Hz local fights. Rust game logic runs as WebAssembly inside OpenKumite. No BIOS or PS2 emulator is required.

**Combat is approximate.** The [converter](https://github.com/openkumite/ok_tekken5_converter) supplies models, motion clips, stages and media. The original command lists, hit data, wall data and CPU rules remain undecoded. This project supplies its own small set of attacks, guard rules, timing, movement, camera, damage and opponent behavior.

## Build a pak

In OpenKumite, open **Game data → Pak builders**, add `tekken5.builder` from a file, and select your disc image. Use an ISO, a CHD, a CUE with the BIN beside it, or a ZIP or 7z archive containing the image. Keep the finished pak on your device.

To build directly from this repository, use stable Rust and a shell with `sh`. Cargo compiles the embedded game automatically.

```sh
rustup target add wasm32-wasip1
mkdir -p out
cargo run --locked --release -- t5 out/t5.pak --t5 "/path/to/Tekken 5 (USA).iso"
openkumite out/t5.pak
```

The full pak takes about 2.4 GB. Add `--without t5/music` to omit the 42 music tracks and save about 524 MB. Voices and sound effects remain available. Conversion uses temporary files next to the pak. An archive needs another 4.5 GB for the unpacked image. A failed conversion leaves an existing finished pak intact.

## Play

Use the arrows to choose a mode, fighter and arena. Press **Enter** to confirm, **U / I** to switch costumes and **Esc** to go back. At the main menu, **K** starts a quick fight and **J** starts a CPU demo. Press **Enter** during a demo to take control.

- **VS CPU** and **VS Player** let you pick both fighters and the arena. A knockout or a health lead at 60 seconds wins the round. Win two rounds to take the match.
- **Practice** has a stationary opponent who recovers after two seconds without contact.
- **Arcade** has eight opponents. Press Enter after each match to advance or retry.
- **Motion Gallery** starts in the selected fighter’s stance. Orbit and zoom with the arrows. Step through clips with U / I and change arena with K. J pauses playback. While paused, U / I jump ten clips and K cycles through the costume’s accessories one at a time. Enter returns to fighter selection.

| Action | Solo keyboard | Pad |
| --- | --- | --- |
| Move toward or away from opponent | Left / Right | Left / Right |
| Step around opponent | Up / Down | Up / Down |
| Punch | U / I | 1 / 2 |
| Kick | J / K | 3 / 4 |
| Low kick | Down + J or K | Down + 3 or 4 |
| Guard / low guard | Away / Down + away | Away / Down + away |
| Pause or resume | Enter | Start |
| Restart while paused | J | 3 |
| Return to menu | Esc | Back |

For two players on one keyboard, use WASD and F, G, V, B for player one. Player two uses the arrows and the semicolon, quote, period and slash keys. Two gamepads work too.

## What is included

The fighter selector has 33 fighters and 79 named costumes. The converter’s extra placeholder stays in the asset index. The pak also contains 693 customization items, 18 stages including Empty, menu and effect pictures, music, and selected battle voices and sound effects. The renderer blends weighted joints, plays crowd and scenery animations and handles scrolling textures. Some PS2 material effects, lighting, animation transitions and camera-facing particles differ from the original. Sound cues and attack assignments are estimates.

The pak omits story movies, Devil Within, the bundled arcade games, online play and saves. Use the converter’s standalone viewer to browse additional media.

## Development

- `src/` implements the [shared PakBuilder interface](https://github.com/openkumite/ok_pak_common), CLI, installable module and effect conversion. The builder stages files before writing the pak. The engine manifest and `logic.wasm` are at the root. The converter index is at `assets/manifest.json`, with files under `assets/t5/`.
- `game/` contains the game logic, renderer, controls and menus. Run `sh build_logic.sh` to rebuild the WebAssembly alone.
- To create the installable module with a sibling checkout of `ok_pak_common`, run `CARGO_ARGS=--locked sh ../ok_pak_common/build_module.sh . out`. The output is `out/tekken5.builder`.
- To bundle a local macOS app, put the engine executable at `out/openkumite` beside `out/t5.pak`. With a sibling OpenKumite checkout, run `sh macos/bundle.sh`. This app includes your disc data.

Run `sh check.sh` for formatting, Clippy and tests. The optional variables below also exercise both conversion settings, verify pak checksums and asset references, load all selectable costumes, items and stages, and render screens using the engine.

```sh
T5_DISC="/path/to/Tekken 5 (USA).iso" \
OK_T5_PAK="$PWD/out/t5.pak" \
OPENKUMITE="$PWD/out/openkumite" sh check.sh
```

The builder and game adapt the MIT-licensed [Last Bronx builder](https://github.com/openkumite/ok_lastbronx_pak_builder). The repository and builder module contain no disc assets. Do not publish the disc, generated pak or bundled app.

[MIT](LICENSE). Unofficial project, unaffiliated with Bandai Namco Entertainment. Tekken is a trademark of Bandai Namco Entertainment Inc.
