# Tekken 5 for OpenKumite (alpha)

Build an [OpenKumite](https://github.com/openkumite/openkumite) pak from your own **Tekken 5 USA disc for PlayStation 2 (SLUS-21059)**. The pak includes a motion gallery and experimental 60 Hz local fights. Rust game logic runs as WebAssembly inside OpenKumite. No BIOS or PS2 emulator is required.

**Version 0.2 requires a fresh conversion** (pak data version 2). The builder reads fighter commands, timing, damage, reactions, movement, paired throws, practice recordings and arena boundaries from the disc. OpenKumite simulates the fight. The behavior is experimental and has not been verified frame by frame against the PS2 game.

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

Use the arrows to choose a mode, fighter and arena. Press **Enter** to confirm, **U / I** to switch costumes and **Esc** to go back. At the main menu, **K** starts a quick fight and **J** starts a CPU demo. Press **Enter** during a demo to take control. Matches started through stage selection and Arcade include both fighters’ entrances. Press Start or an attack button to skip them.

- **VS CPU** and **VS Player** let you pick both fighters and the arena. A knockout or a health lead at 60 seconds wins the round. Win two rounds to take the match.
- **Practice** has a stationary opponent who recovers after two seconds without contact. Press **Enter**, then **K** to browse the command list. Up and Down move one row, Left and Right move eight. Press Enter to play the recorded input against the dummy. Use a direction or attack to take control. Jinpachi has no recorded list in this build.
- **Arcade** has eight opponents. Press Enter after each match to advance or retry.
- **Motion Gallery** starts in the selected fighter’s stance. Orbit and zoom with the arrows. Step through clips with U / I and change arena with K. J pauses playback. While paused, U / I jump ten clips and K cycles through the costume’s accessories one at a time. Enter returns to fighter selection.

| Action | Solo keyboard | Pad |
| --- | --- | --- |
| Move toward or away from opponent | Left / Right | Left / Right |
| Dash or backdash | Tap Left or Right twice | Tap Left or Right twice |
| Step around opponent | Up / tap Down | Up / tap Down |
| Punch | U / I | 1 / 2 |
| Kick | J / K | 3 / 4 |
| Basic front throws | U + J or I + K | 1 + 3 or 2 + 4 |
| Break a basic front throw | U or I as the grab starts | 1 or 2 as the grab starts |
| Guard / low guard | Away / Down + away | Away / Down + away |
| Pause or resume | Enter | Start |
| Restart while paused | J | 3 |
| Return to menu | Esc | Back |

For two players on one keyboard, use WASD and F, G, V, B for player one. Player two uses the arrows and the semicolon, quote, period and slash keys. Two gamepads work too.

## What to try

- Choose Jin in Practice. Press U and then I during the first punch to chain two hits. Compare it with the first command list replay. The game displays hit count, total damage and attack height.
- Face right as Kazuya. Try Down + Right + I. Then tap Right, release to neutral, press Down and roll to Down + Right + I. These take different routes through the movement tables.
- Move close and press U + J or I + K to see the two paired throws. A second player can break the corresponding grab by pressing the matching punch on their controller.

Command notation uses **f** for toward the opponent, **b** for away, **d** for down and **u** for up. **df** means down and forward together. Numbers 1 through 4 are the four attack buttons. The compact notation leaves out held durations and neutral frames. The replay includes them.

## What is included

The fighter selector has 33 fighters and 79 named costumes. The converter’s extra placeholder stays in the asset index. The pak also contains 693 customization items, 18 stages including Empty, menu and effect pictures, music, and selected battle voices and sound effects. The renderer blends weighted joints, plays crowd and scenery animations and handles scrolling textures. Life bars, round calls, portraits, arena thumbnails and the animated impact effects use graphics from the local conversion. Some materials, lighting, camera moves, animation transitions and sound cues differ from the original.

The command list has 2,971 named entries across the roster. Each entry plays its first recorded input sequence. “Button sequence mapped” means the input checker found a route for the button presses. It cannot confirm the intended move, contact or damage. “Front throw input” includes the opening grab of some longer sequences. “Partial input support” means at least one step could not be resolved. The [combat notes](docs/combat.md) explain what is decoded and where the simulation still makes estimates.

The pak omits story movies, Devil Within, the bundled arcade games, online play and saves. Use the converter’s standalone viewer to browse additional media.

## Development

- `src/` implements the [shared PakBuilder interface](https://github.com/openkumite/ok_pak_common), CLI, installable module, effects and combat conversion. The builder stages files before writing the pak. The engine manifest and `logic.wasm` are at the root. The converter index is at `assets/manifest.json`, with files under `assets/t5/`.
- `game/` contains the game logic, renderer, controls and menus. Run `sh build_logic.sh` to rebuild the WebAssembly alone.
- To create the installable module with a sibling checkout of `ok_pak_common`, run `CARGO_ARGS=--locked sh ../ok_pak_common/build_module.sh . out`. The output is `out/tekken5.builder`.
- To bundle a local macOS app, put the engine executable at `out/openkumite` beside `out/t5.pak`. With a sibling OpenKumite checkout, run `sh macos/bundle.sh`. This app includes your disc data.

Run `sh check.sh` for formatting, Clippy and tests. The optional variables below also exercise both conversion settings, verify pak checksums and asset references, load all selectable costumes, items and stages, run every practice recording through the simulation, and render match, replay, throw and menu screens using the engine.

```sh
T5_DISC="/path/to/Tekken 5 (USA).iso" \
OK_T5_PAK="$PWD/out/t5.pak" \
OPENKUMITE="$PWD/out/openkumite" sh check.sh
```

The builder and game adapt the MIT-licensed [Last Bronx builder](https://github.com/openkumite/ok_lastbronx_pak_builder). The repository and builder module contain no disc assets. Do not publish the disc, generated pak or bundled app.

[MIT](LICENSE). Unofficial project, unaffiliated with Bandai Namco Entertainment. Tekken is a trademark of Bandai Namco Entertainment Inc.
