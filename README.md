# Tekken 5 for OpenKumite (alpha)

Build an [OpenKumite](https://github.com/openkumite/openkumite) pak from your own **Tekken 5 USA disc for PlayStation 2 (SLUS-21059)**. The pak includes a motion gallery and experimental 60 Hz local fights. Rust game logic runs as WebAssembly inside OpenKumite. No BIOS or PS2 emulator is required.

**Rebuild your pak from the disc.** The builder now uses pak data version 15, so OpenKumite asks for a fresh conversion of older paks. It pairs the updated logic with combat format 25, wall hits and breakable scenery, Story and Arcade data and all 37 Devil Within rooms. Save the new pak separately to keep your previous build.

- An optional **Tekken 4** disc adds its 13 arenas, with their crowds, breakable objects, flowing water, steam, mist, ambient sounds and music that ends with a knockout, and [Tekken Force](#tekken-force) with all four stages. See [the Tekken 4 disc](#tekken-4-disc).
- An optional **Tekken Tag Tournament** disc adds seven fighters, with Angel as a costume of Devil and Alex as one of Roger Jr. See [the Tekken Tag disc](#tekken-tag-tournament-disc).
- An optional **Tekken 3** disc adds Gon and Dr. Bosconovitch. See [the Tekken 3 disc](#tekken-3-disc).
- **Devil Within** runs all five stages from the data of the disc, for one to four players: enemies, doors and keys, switches, moving blocks, falling floors, save rooms, bosses and the devil form. See [controls](#tekken-devil-within).
- VS Battle and 4 Players play disc camera, face, hand, speech and subtitle tracks for the entrance of every fighter. The camera follows launches and lateral movement, fighters track their opponent, and loose clothing moves during fights, Story scenes and gallery playback.
- Hard falls and slams crack the floor and the ice, and hits into the wall break the objects of the arena.
- Every fighter of Tekken 5 shows their own effect on strong hits, such as the fire of Paul and the lightning of Jin and Kazuya, and moves show theirs at the hands and feet. Pictures, sizes and timing come from the disc. The guests from Tekken Tag Tournament and Tekken 3 show those of their own discs, and lights burn around Unknown's wolf.
- Combat format 19 lets strings go on after a hit, a guard or a counter hit, and with a direction or button that is held or let go, as on the disc.
- Combat format 17 adds stances with their own movement and attacks, attacks out of a sidestep, throws out of strings, throws on crouching, lying and falling opponents, Devil Jin’s lasers and the fire of Jinpachi. Throws lead into their follow-ups, a run ends in a tackle, fighters kick from the floor and with the back turned, and a short hop and every jump have their own attacks. Yoshimitsu’s sword has its real reach.
- Combat format 11 adds Hwoarang’s right stance and follow-ups. Press both kicks together to switch stances. Hold back through a forward right kick to stay in left stance.
- Arcade Battle uses opponent names, ranks and costume palettes. Story Battle includes rival routes, narrated prologues, animated encounters and character endings. The [combat notes](docs/combat.md) cover PCSX2 comparisons and remaining differences.

## Build a pak

In OpenKumite, open **Game data → Pak builders**, add `tekken5.builder` from a file, and select your disc image. Use an ISO, a CHD, a CUE with the BIN beside it, or a ZIP or 7z archive containing the image. Keep the finished pak on your device.

To build directly from this repository, use stable Rust and a shell with `sh`. Cargo compiles the embedded game automatically.

```sh
rustup target add wasm32-wasip1
mkdir -p out
cargo run --locked --release -- t5 out/t5.pak --t5 "/path/to/Tekken 5 (USA).iso"
openkumite out/t5.pak
```

### Tekken 4 disc

A second disc is optional. **Tekken 4** for PlayStation 2, Europe (SCES-50878) or USA (SLUS-20328), adds its 13 arenas to every mode where you choose an arena: VS and Team Battle, Practice, Four players and Network play. It also adds the [Tekken Force](#tekken-force) mode with its soldiers. Everything else comes from the Tekken 5 disc, which is complete without it. From the USA disc the arenas have no steam or mist, and the stages of Tekken Force have no title picture and doors that vanish instead of moving. The second disc adds about 0.9 GB to the pak.

```sh
cargo run --locked --release -- t5 out/t5.pak --t5 "/path/to/Tekken 5 (USA).iso" --t4 "/path/to/Tekken 4.iso"
```

Add `--without t4/music` to leave out its music. For a network match, build the pak on both devices from the same discs. The [combat notes](docs/combat.md#arenas-from-tekken-4) list what differs from the original.

### Tekken Tag Tournament disc

A third disc is optional too. **Tekken Tag Tournament** for PlayStation 2, USA v2.00 (SLUS-20001), adds seven fighters: Jun Kazama, Unknown, Ogre, True Ogre, Kunimitsu, Michelle Chang and Devil. They stand in a column on each side of the selection screen, with their own moves, voices and command lists. Angel is the third costume of Devil, with a name and portrait of their own. Alex becomes the last costume of Roger Jr. Tekken 5 is complete without this disc.

```sh
cargo run --locked --release -- t5 out/t5.pak --t5 "/path/to/Tekken 5 (USA).iso" --ttt "/path/to/Tekken Tag Tournament (USA) (v2.00).cue"
```

The added fighters have no story: Story Battle takes them through the arcade matches, without prologue or ending. For a network match, build the pak on both devices from the same discs.

### Tekken 3 disc

A fourth disc is optional as well. **Tekken 3** for PlayStation, USA (SLUS-00402), adds Gon and Dr. Bosconovitch. Tekken 5 is complete without this disc.

```sh
cargo run --locked --release -- t5 out/t5.pak --t5 "/path/to/Tekken 5 (USA).iso" --t3 "/path/to/Tekken 3 (USA).cue"
```

Add `--t4` and `--ttt` as well to use all four discs. Dr. Bosconovitch starts each round lying on the floor. Press forward or up to stand. High attacks and throws miss him while he lies there.

**All 33 fighters and 18 arenas are unlocked by default.** For the starting selection from a fresh USA save, turn off **Unlock all characters and arenas** in the builder or add `--without t5/unlocks` to the conversion command. This leaves 20 fighters and 13 arenas selectable. The restriction applies to both players, Team Battle and the gallery. Arcade opponents and stage assignments stay intact. The selection is fixed when you build the pak. Arcade rank changes leave these unlock settings alone.

The full pak takes about 4.3 GB. Add `--without t5/music` to omit the 42 music tracks and the five songs of Devil Within and save about 667 MB. Voices, sound effects and the stereo audio in ending movies remain available. Conversion uses temporary files next to the pak. An archive needs another 4.5 GB for the unpacked image. A failed conversion leaves an existing finished pak intact.

## Play

Open the finished pak in OpenKumite. You can add it in **Game data** or pass the pak directly to your existing engine with `openkumite /path/to/t5.pak`. The latter leaves your saved main game unchanged.

On first launch, choose a difficulty with Up or Down and press **Enter**. The game saves the level locally. Later launches open at **Mode Select**. Move with the arrows and confirm with **Enter**, **J** or **K**. **Esc** goes back. Choose **Exit Game** at the bottom and press **Enter**, **J** or **K** to leave Tekken 5. Press **J** at fighter selection for the second outfit, or **U / I** to browse costumes and Enter to choose one. The first fighter, second fighter and stage have 30, 20 and 10 second timers.

- **Story Battle** has nine fights per run. The disc sets each fighter’s rivals, their outfits and key arenas. Other matchups vary between runs.
- **Arcade Battle** runs a series of ranked CPU matches. Choose the next opponent during the victory pose. After a loss, press Enter during the countdown to change fighters and retry the same stage.
- **Time Attack** tracks fighting time on the ladder. **Survival** carries health between single-round bouts, restoring up to 28 points per win.
- **VS Battle** starts with two local players. Use Left or Right on the menu row to switch to the CPU. Choose both fighters and the arena. Win two rounds by knockout or leading on health when time runs out.
- **Team Battle** takes three picks per side. The losing side sends in its next fighter after each round.
- **4 Players** puts four fighters in one arena, two against two or everyone for themselves. See [Four players](#four-players).
- **Network Play** runs a 1 VS 1, 2 VS 2 or Free for All match, Devil Within or Tekken Force, between devices. See [Network play](#network-play).
- **Practice** starts in Freestyle. See the controls below.
- **Tekken Force** needs the Tekken 4 disc. Use Left or Right on its menu row to set one to four players. See [Tekken Force](#tekken-force).
- **Tekken Devil Within** starts in Laboratory A. Use Left or Right on its menu row to choose a new game, the saved game, Co-op or one of the five stages.
- **Customize** opens the motion gallery. Orbit and zoom with the arrows. U / I step through clips, K changes arena and J pauses. While paused, U / I jump ten clips and K cycles through accessories. Enter returns to fighter selection.
- **Options** sets CPU difficulty. **Arcade History** is still unavailable.

On the first row, hold **H** and press **K** for a quick fight or **J** for a CPU demo. Press Enter to take control during a demo. In VS Battle, press Start or an attack button to advance past the matchup screen. Each further press skips one entrance.

### Tekken Force

The four stages of Tekken 4, played with the fighters of Tekken 5: Military Installation, Temple Ruins, Corridor and Mishima Fortress. Defeat the soldiers of each area before time runs out. A boss ends every stage: any other fighter in the first, then Kuma, Kazuya and Heihachi.

- Fighters keep their own moves. L1 and R1 turn to the next opponent and holding R2 guards, unless your button settings give these an attack.
- Cases on the floor restore life, charge the next blow or give points. The time and life left and the cases found count as a bonus at the end of a stage.
- One to four players share a picture, or play over the network with a picture each. The number of soldiers stays the same, so a group has it easier.
- After a defeat or when time runs out, press a button during the countdown to repeat the stage.

The [combat notes](docs/combat.md#tekken-force) list what differs from the original.

### Tekken Devil Within

#### Play together

The original is for one player, so the rules for a group are our own. Choose **Co-op** with Left or Right and press **Enter**, or pick **Devil Within** as the mode in **4 Players** or **Network Play**. Everybody plays Jin, each in another shade. On one device every seat is a player with a controller, the CPU or empty. In a network game free seats stay empty.

- Each player beyond the first brings one more guard. Guards go for the closest player. Blows pass through partners.
- Whoever loses all life stays down until a partner stands beside him for two seconds. The game is over when nobody stands.
- On one device all players share a picture that follows player one, or the next one standing. Whoever stays behind for a second returns to the leader. In a network game each player has a camera of their own.
- Start on any controller pauses on one device. Nobody can pause a network game.

#### Play the campaign

| Stage | Location | Rooms |
| --- | --- | ---: |
| 1 | Laboratory A | 6 |
| 2 | Laboratory B | 6 |
| 3 | Egypt | 7 |
| 4 | Blue Ruins A | 9 |
| 5 | Blue Ruins B | 9 |

Highlight **Tekken Devil Within** and press **Left** or **Right** to choose **New Game**, **Continue**, **Co-op** or a stage, then press **Enter**. Continue appears once you have saved in a save room.

Move with **WASD** or the arrows. A held direction stays steady as the chase camera turns. Release and press again to move in the new camera direction.

| Action | Keyboard | Pad |
| --- | --- | --- |
| Punch | U or F | Square |
| Guard | Hold I or G | Triangle |
| Kick | J or V | Cross |
| Jump, and again in the air | K or B | Circle |
| Lock on | Hold H or L | Hold R1 |
| Switch target while locked on | O or Tab | L2 |
| Become the devil, or Jin again | O or Tab with Guard | R2 with Triangle |
| Beam of the devil | O or Tab with Punch or Kick | R2 with Square or Cross |

- Hits fill the devil gauge. When it is full, Jin can change into the devil. The gauge runs down, and each beam takes some of it.
- Break statues and crates for keys, life and gold. A key opens the door that belongs to it. Push blocks onto switches by walking into them.
- Jump at a high edge to hang from it and pull yourself up. Whoever falls out of a room loses some life and returns.
- In the fourth boss room, jump from the outer stones onto the circling platforms. A crystal can be hit while its barrier is down.

**Enter** pauses and resumes. **Esc** from pause or the result screen returns to Mode Select. Every stage can be finished. How the enemies fight and how hard they are is still approximate. See the [implementation notes](docs/combat.md#tekken-devil-within).

### Story Battle

Choose a fighter to play their narrated opening. **J** or **K** advances one picture or one scripted scene. **Enter** skips the whole opening or encounter. Either control skips the ending film. Jinpachi has no prologue on the disc and goes straight to the first match.

Wins advance the story automatically. After a loss, press **Enter** during Continue to retry with the same fighter, opponent and arena. Story Battle keeps Arcade ranks, gold and match records unchanged.

The pak plays all 96 illustrated prologue pages with narration and timed text. The 133 scripted segments use the disc’s body and camera motion, facial and hand tracks, voice cues and English captions where present. A final win starts the character’s ending inside OpenKumite. There are 32 films for the 33 routes. Eddy shares Christie’s film. See the [Story Battle notes](docs/combat.md#story-battle) for route details.

### Arcade Battle

Use **Enter** or an attack to skip an entrance. During the round, Enter opens the pause menu. J or K confirms a selection and Esc, U or I returns. Use the command list to review moves. Difficulty changes take effect on the next stage. In Controller Setup, hold the button to change and tap Left or Right to cycle through assignments. Press H to leave button assignment.

After a knockdown or a throw that leaves you on the floor, leave the controls neutral to stay down. Press Up or a horizontal direction to rise, or use an attack button to roll. Low strikes can still reach you on the floor.

A knockout replays the last exchange once, slowing down around the impact. Enter skips the replay. A timeout goes directly to the result. On a match win, press **Up**, **Right** or **Down** to highlight an opponent or **Left** for Exit. The highlighted choice takes effect when the pose ends. Right is the default. The Continue timer runs from 9 to 1 over about 16.5 seconds. Press an attack to advance the countdown or Esc to end the run.

Game Over leads to the Time Attack, Greatest Survivors and Character Usage tables. Enter or Esc returns to Mode Select. The tables use your local times, Survival streaks and Arcade match records.

The engine saves each fighter's rank and match record locally, along with the gold total. Gold has no shop integration. Opponent selection, prize calculations, rank scoring and CPU decisions are approximations. See the [Arcade comparison](docs/combat.md#arcade-battle) for the recorded match and remaining differences.

### Four players

Tekken 5 has no such mode, so its rules are our own. The pages follow the original ones. Choose **2 vs 2** or **Free for all** in the list. Left and Right set the number of players there. Then come the fighters, the stage and the VS screen. The first player chooses for every seat, as in VS Battle. A press on controllers two to four while the fighters are chosen gives that seat a cursor of its own, and **Back** returns it to the CPU. Seats one and three form the red team, two and four the blue. The first two have the life gauges of the disc, the others the same ones in a smaller size.

The entrances of all four fighters come first. Press Start or an attack to go on to the next one. At the end every winner who still stands celebrates.

Every fighter faces the closest living enemy and turns to another when it comes clearly closer. Moves hit every enemy in reach and pass through partners. A guard covers the front only. Others cannot interrupt a throw. The last team standing takes the round, and two rounds win the match. When time runs out, the side with more fighters standing wins, then the side with more life. When only two opponents are left, the camera moves in and shows them as in VS Battle.

### Network play

One player chooses **Host a Game** and the others enter the address of that device, which its Wi-Fi settings show. All devices need the same version of the pak. On the **Address** row press a button, change digits with Up and Down, move with Left and Right, and press a button again. The game remembers the address. The host picks the mode and the arena and starts the match. The CPU plays the free seats in the modes for four.

The game connects devices on the same network directly over UDP port 47650. Over the internet, the host has to forward that port, or everybody joins one VPN. There is no public server and no search for opponents. Each device plays one seat.

Every device simulates the whole match and only the buttons travel, so a slow connection delays both sides alike. The host sets the input delay from the measured connection, between 3 and 14 ticks. Nobody can pause an online match. **Back** leaves it.

### Practice

Press **Enter** to pause or resume. Use Up and Down to move, Left and Right to change a value, and J or K to confirm. The top row switches between three modes.

- **Freestyle** offers standing and crouching dummies with or without guard, Guard All, Auto Guard and two Quick Roll directions. Enable Command Capture to record up to 30 seconds. Hold H and tap K to start or stop recording. Tap H alone to replay. Moving or attacking interrupts playback.
- **VS CPU Training** lets you change the opponent’s difficulty for this session.
- **Defensive Training** opens the opponent’s Command List. J, K or Enter adds or removes a move. Press U or I to return, resume, then tap H to start or stop the sequence. Interval controls the wait between moves.

H and L share the Select shortcut. The default gamepad binding is R1. Use R1 and attack 4 for the record shortcut. Recordings last until you leave the match. On the top row, J resets the positions and K opens the list.

In Freestyle and VS CPU Training, Up and Down move one command and Left and Right move six. A demonstration shows the required stance or earlier move above the current command. Icons light up as the recording plays. Enter, J or K plays the recorded inputs on a separate practice floor. Press Esc to end a demo early, then Esc, U or I to close the list. Command Capture also shows input notation and mapping status in the Freestyle list. Jinpachi has no recorded list.

**Counter Attack** applies counter damage to the opening hit. **Hit Analysis** colors fighters for the first four ticks of an impact. **Attack Data** shows health meters in Type 1 and damage received by each player in Type 2. Health recovers after two seconds without contact. The numerical totals remain until reset.

### Fight controls

| Action | Solo keyboard | Pad |
| --- | --- | --- |
| Move toward or away from opponent | Left / Right | Left / Right |
| Dash or backdash | Tap Left or Right twice | Tap Left or Right twice |
| Step around opponent | Tap Up or Down | Tap Up or Down |
| Circle the opponent | Tap Up or Down twice and hold the second press | Tap Up or Down twice and hold the second press |
| Jump | Hold Up or an upward diagonal | Hold Up or an upward diagonal |
| Crouch / crouch walk | Hold Down / Down + forward | Hold Down / Down + forward |
| Punch | U / I | 1 / 2 |
| Kick | J / K | 3 / 4 |
| Basic throws | U + J or I + K | 1 + 3 or 2 + 4 |
| Break a basic front throw | U against U + J, I against I + K, as the grab starts | 1 against 1 + 3, 2 against 2 + 4, as the grab starts |
| Guard / low guard | Neutral or away / Down + away | Neutral or away / Down + away |
| Pause or resume | Enter | Start |
| Confirm a pause menu choice | J / K | 3 / 4 |
| Back out of a pause menu | Esc / U / I | Back / 1 / 2 |
| Return to menu | Esc | Back |

For two players on one keyboard, use WASD and F, G, V, B for player one. Player two uses the arrows and the semicolon, quote, period and slash keys. Two gamepads work too.

In VS Battle, pause with **Enter** or **Start**. Both players can scroll their own half of **Command List**. In **Controller Setup**, hold the button to reassign and press Left or Right. Each player has separate bindings and vibration settings. Select **Return to Mode Select**, switch **No** to **Yes**, and confirm to leave the match. **Exit Game** below it closes Tekken 5 in the same way.

## What to try

- Choose Jin and Kazuya in Practice. Walk forward for about half a second, release Right, then press U followed quickly by I. The two hits should deal 7 and 12 damage. Compare with the first command list replay. The game displays hit count, total damage and attack height.
- With Jin in range, press U and I together for Median Line Destruction. The four hits deal 22 in total. Compare that with pressing U, I and then J in quick succession for Left Right Axe Kick. That sequence deals 43. Substituting K for J gives the spinning hook kick sequence for 41.
- Try Kazuya’s Lightning Uppercut with Back + U + K. Tap briefly for 40 damage or hold Back through the charge for 80. Compare command entries 26 and 27. For Spinning Backfist at close range, tap Back twice and press I during the backdash.
- Face right as Kazuya. Try Down + Right + I. Then tap Right, release to neutral, press Down and roll to Down + Right + I. The latter uses a crouch dash. For Mist Step, omit the separate Down input. Compare entries 35 and 40 in the command list. Both Rising Uppercut recordings should deal 23. In entry 43 the close Dragon Uppercut should show CLEAN and 43 damage.
- Move close and press U + J or I + K. Circle a stationary opponent before grabbing to see the side and rear throws. A second player can break the corresponding grab by pressing the matching punch on their controller. If the throw switches sides, forward and back follow the new positions.
- In Jin’s command list, try entries 31 through 34 for four follow-ups to Mental Alertness (2). Entry 46 demonstrates airborne damage scaling. Entry 56 should show ten hits for 113 damage. Entries 59 to 61 demonstrate two side throws and a rear throw. Entry 64 shows a parry against a high kick when the opponent has a suitable move.

The optional compact command notation uses **f** for toward the opponent, **b** for away, **d** for down and **u** for up. **df** means down and forward together. Numbers 1 through 4 are the four attack buttons. The compact notation leaves out held durations and neutral frames. The replay includes them.

## What is included

The fighter selector has 33 fighters and 79 named costumes. The converter’s extra placeholder stays in the asset index. The pak also contains 693 customization items, 18 stages including Empty, menu and effect pictures, music, and selected battle voices and sound effects. The renderer blends weighted joints, plays crowd and scenery animations and handles scrolling textures. Menu lettering, command icons, life bars, round calls, portraits, arena thumbnails and the animated impact effects use graphics from the local conversion. The menu cursor, confirm, cancel and VS effects use the pitch, gain and stereo timing measured in PCSX2. Some materials, lighting, camera moves, animation transitions and sound cues differ from the original.

The command list has 2,971 named entries and 3,252 recorded input sequences. Demonstrations use the first recording. Defensive Training offers 2,687 entries, including 131 that use a different recording for the drill. The label comes from playing the demonstration against a dummy. “Button sequence mapped” means that every button press took effect. It does not confirm that the moves match the original. “Throw input” includes positional grabs and the opening grab of some longer sequences. “Partial input support” means that at least one press came to nothing. The [combat notes](docs/combat.md) explain what is decoded and where the simulation still makes estimates.

The pak omits the bundled arcade games, online play and PS2 memory card import. It skips the PS2 startup and memory card screens. Use the converter’s standalone viewer to browse additional media.

## Development

- `src/` implements the [shared PakBuilder interface](https://github.com/openkumite/ok_pak_common), CLI, installable module, effects and combat conversion. The builder stages files before writing the pak. The engine manifest and `logic.wasm` are at the root. The converter index is at `assets/manifest.json`, with files under `assets/t5/`. The arenas of the second disc are under `assets/t4/`.
- `game/` contains the game logic, renderer, controls and menus. Run `sh build_logic.sh` to rebuild the WebAssembly alone.
- To create the installable module with a sibling checkout of `ok_pak_common`, run `CARGO_ARGS=--locked sh ../ok_pak_common/build_module.sh . out`. The output is `out/tekken5.builder`.

Run `sh check.sh` for formatting, Clippy and tests. The optional variables below also exercise both conversion settings, verify pak checksums and asset references, load all selectable costumes, items and stages, run every practice recording through the simulation, and render match, replay, throw and menu screens using the engine.

```sh
T5_DISC="/path/to/Tekken 5 (USA).iso" \
T4_DISC="/path/to/Tekken 4.iso" \
OK_T5_PAK="$PWD/out/t5.pak" \
OPENKUMITE="$PWD/out/openkumite" sh check.sh
```

The builder and game adapt the MIT-licensed [Last Bronx builder](https://github.com/openkumite/ok_lastbronx_pak_builder). The repository and builder module contain no disc assets. Keep the disc and generated pak local.

[MIT](LICENSE). Unofficial project, unaffiliated with Bandai Namco Entertainment. Tekken is a trademark of Bandai Namco Entertainment Inc.
