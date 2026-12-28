# Tekken 5 for OpenKumite (alpha)

Build an [OpenKumite](https://github.com/openkumite/openkumite) pak from your own **Tekken 5 USA disc for PlayStation 2 (SLUS-21059)**. The pak includes a motion gallery and experimental 60 Hz local fights. Rust game logic runs as WebAssembly inside OpenKumite. No BIOS or PS2 emulator is required.

**Version 0.5 can update a 0.4 pak without reading the disc again.** Older paks need a fresh conversion for pak data version 3. Keep a copy of the previous pak if you want to compare them. The [combat notes](docs/combat.md) cover the PCSX2 comparison, tested inputs and known differences.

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

On first launch, choose a difficulty with Up or Down and press **Enter**. The game saves the level locally. Later launches open at **Mode Select**. Move with the arrows and confirm with **Enter**, **J** or **K**. **Esc** goes back. Press **J** at fighter selection for the second outfit, or **U / I** to browse costumes and Enter to choose one. Hidden roster slots reveal their fighters when selected. The first fighter, second fighter and stage have 30, 20 and 10 second timers.

- **Story Battle** and **Arcade Battle** share an eight-match CPU ladder. Enter advances or retries after a match. Story movies, rival events and ranking are absent.
- **Time Attack** tracks fighting time on the ladder. **Survival** carries health between single-round bouts, restoring up to 28 points per win.
- **VS Battle** starts with two local players. Use Left or Right on the menu row to switch to the CPU. Choose both fighters and the arena. Win two rounds by knockout or leading on health when time runs out.
- **Team Battle** takes three picks per side. The losing side sends in its next fighter after each round.
- **Practice** starts in Freestyle. See the controls below.
- **Customize** opens the motion gallery. Orbit and zoom with the arrows. U / I step through clips, K changes arena and J pauses. While paused, U / I jump ten clips and K cycles through accessories. Enter returns to fighter selection.
- **Options** sets CPU difficulty. **Tekken Devil Within** and **Arcade History** are visible but unavailable.

On the first row, hold **H** and press **K** for a quick fight or **J** for a CPU demo. Press Enter to take control during a demo. Press Start or an attack button during the VS screen or entrances to skip to the round.

### Practice

Press **Enter** to pause or resume. Use Up and Down to move, Left and Right to change a value, and J or K to confirm. The top row switches between three modes.

- **Freestyle** offers standing and crouching dummies with or without guard, Guard All, Auto Guard and two Quick Roll directions. Enable Command Capture to record up to 30 seconds. Hold H and tap K to start or stop recording. Tap H alone to replay. Moving or attacking interrupts playback.
- **VS CPU Training** lets you change the opponent’s difficulty for this session.
- **Defensive Training** opens the opponent’s Command List. J, K or Enter adds or removes a move. Press U or I to return, resume, then tap H to start or stop the sequence. Interval controls the wait between moves.

H and L share the Select shortcut. The default gamepad binding is R1. Use R1 and attack 4 for the record shortcut. Recordings last until you leave the match. On the top row, J resets the positions and K opens the list.

In Freestyle and VS CPU Training, Up and Down move one command and Left and Right move six. Enter, J or K plays the recorded inputs on a separate practice floor. Press Esc to end a demo early, then Esc, U or I to close the list. Command Capture also shows input notation and mapping status in the Freestyle list. Jinpachi has no recorded list.

**Counter Attack** applies counter damage to the opening hit. **Hit Analysis** colors fighters during impact freeze. **Attack Data** shows health meters in Type 1 and damage received by each player in Type 2. Health recovers after two seconds without contact. The numerical totals remain until reset.

### Fight controls

| Action | Solo keyboard | Pad |
| --- | --- | --- |
| Move toward or away from opponent | Left / Right | Left / Right |
| Dash or backdash | Tap Left or Right twice | Tap Left or Right twice |
| Step around opponent | Tap Up or Down | Tap Up or Down |
| Jump | Hold Up or an upward diagonal | Hold Up or an upward diagonal |
| Crouch / crouch walk | Hold Down / Down + forward | Hold Down / Down + forward |
| Punch | U / I | 1 / 2 |
| Kick | J / K | 3 / 4 |
| Basic front throws | U + J or I + K | 1 + 3 or 2 + 4 |
| Break a basic front throw | U or I as the grab starts | 1 or 2 as the grab starts |
| Guard / low guard | Neutral or away / Down + away | Neutral or away / Down + away |
| Pause or resume | Enter | Start |
| Restart while paused | J | 3 |
| Return to menu | Esc | Back |

For two players on one keyboard, use WASD and F, G, V, B for player one. Player two uses the arrows and the semicolon, quote, period and slash keys. Two gamepads work too.

## What to try

- Choose Jin and Kazuya in Practice. Walk forward for about half a second, release Right, then press U followed quickly by I. The two hits should deal 7 and 12 damage. Compare with the first command list replay. The game displays hit count, total damage and attack height.
- With Jin in range, press U and I together for Median Line Destruction. The four hits deal 22 in total. Compare that with pressing U, I and then J in quick succession for Left Right Axe Kick. That sequence deals 43. Substituting K for J gives the spinning hook kick sequence for 41.
- Face right as Kazuya. Try Down + Right + I. Then tap Right, release to neutral, press Down and roll to Down + Right + I. These take different routes through the movement tables.
- Move close and press U + J or I + K to see the two paired throws. A second player can break the corresponding grab by pressing the matching punch on their controller.

Command notation uses **f** for toward the opponent, **b** for away, **d** for down and **u** for up. **df** means down and forward together. Numbers 1 through 4 are the four attack buttons. The compact notation leaves out held durations and neutral frames. The replay includes them.

## What is included

The fighter selector has 33 fighters and 79 named costumes. The converter’s extra placeholder stays in the asset index. The pak also contains 693 customization items, 18 stages including Empty, menu and effect pictures, music, and selected battle voices and sound effects. The renderer blends weighted joints, plays crowd and scenery animations and handles scrolling textures. Menu lettering, command icons, life bars, round calls, portraits, arena thumbnails and the animated impact effects use graphics from the local conversion. Some materials, lighting, camera moves, animation transitions and sound cues differ from the original.

The command list has 2,971 named entries across the roster. Each entry plays its first recorded input sequence. “Button sequence mapped” means the input checker found a route for the button presses. It cannot confirm the intended move, contact or damage. “Front throw input” includes the opening grab of some longer sequences. “Partial input support” means at least one step could not be resolved. The [combat notes](docs/combat.md) explain what is decoded and where the simulation still makes estimates.

The pak omits story movies, Devil Within, the bundled arcade games, online play and progression saves. It skips the PS2 startup and memory card screens. Use the converter’s standalone viewer to browse additional media.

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
