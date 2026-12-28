# Local combat in version 0.3

The USA disc reader lives in [src/combat.rs](../src/combat.rs). It writes a [shared data structure](../game/src/book.rs) into `assets/t5/combat.t5` using Postcard. The converter manifest lists this file under `combat`. Paks built before 0.2 need a fresh conversion. The 0.3 update keeps the same disc data.

## What the builder reads

| Source | Use |
| --- | --- |
| COM blocks 0–4 | Reaction moves, normal hit records and the first eight pushback samples |
| COM blocks 5–6 and 11 | Directional states, attack inputs, animation IDs, follow-up windows, active frames and recovery |
| COM blocks 8 and 11 | Paired front throws and their damage events |
| COM blocks 13–14 | Timed strings of direction changes ending in a button press |
| COM blocks 15–18 | English command names, starting distance, button states and hold times for the first recording of each entry |
| Fighter motion banks and common bank 18 | Poses, travel and estimated limb positions during an attack |
| Arena MHO section 15 | Wall segments around the fighting area. Twelve stages use boundaries and the remaining six use scrolling space. |

The first costume supplies each fighter’s command data. Repeated animation offsets map to the first GLB clip for that offset. Paired throws use a shared coordinate system and apply the receiving motion to the opponent’s skeleton. A motion slot with bit 15 set refers to the common bank. Numeric move IDs only have meaning within one fighter’s move table.

## PCSX2 comparison

Tested the USA disc in PCSX2 2.8.2 at 4:3. Mode Select, fighter selection, stage selection, VS, practice, pause, the command list and a demonstration were compared visually with local OpenKumite captures. The reference session used Jin and Kazuya in their second costumes on Moonlit Wilderness. The reference captures and game data stay outside this repository.

To repeat the comparison, select Practice. From Raven move Down, Right, Right and confirm with J, then move Left twice and confirm with J. From Acid Rain move Left four times and confirm. Test these cases from a fresh start.

| Input | Observed outcome |
| --- | --- |
| Punch with 1 then 2 from the starting gap | No damage |
| Walk toward Kazuya for about half a second, release the direction, then press 1 and 2 in sequence | 7 damage, then 12, two hits for 19 |
| Start, command list, first entry | Left Right Combo against a jointed target, followed by a return to the list |

The automated test uses 32 movement ticks and six ticks between punch inputs. These are local test timings. Emulator inputs were sent in real time. The two runs are not frame synchronized. The opening distance, stride, lateral sway and how much hip motion to carry into a follow-up after a missed jab are estimates. The demonstration uses a locally drawn practice floor and segmented target animated on the opponent's skeleton.

## Local checks

The SLUS-21059 conversion used for testing produced 3,454 strike records and 184 paired throw entries. Several commands can lead to one strike. A combination can also use several strikes. Throw entries include different ways of starting the same throw.

The practice test ran all 2,971 recordings against a standing dummy. The input checker classified 1,806 as mapped button sequences, 293 as front throw inputs, 15 as directional inputs only and 857 as partially supported. In the simulation, 2,283 recordings produced at least one damaging contact. A single hit can be part of an incomplete string, and some recordings demonstrate movement or defensive actions. These counts cannot establish a percentage match to the original game.

Run the checks on an existing local pak from the repository root.

```sh
OK_T5_PAK="$PWD/out/t5.pak" cargo test --release --locked -p tekken5_pak -- --nocapture
```

Tests include both basic grabs for every fighter, all extracted throw pairs, a throw break, Kazuya’s directional punch, Jin’s recorded Evil Intent opener and Left Right Combo, guard during a string, trades, knockouts and timeouts. The renderer test checks every selectable costume and stage for missing resources and non-finite vertices. See the [full checks](../README.md#development) to test conversion and the actual engine.

## Remaining differences

- The 60 Hz simulation interprets a subset of the direction, button and cancel conditions. Special stances, held or released buttons, extended throw chains, parries, reversals, multi-hit behavior, ground attacks and airborne combat are incomplete. An unsupported input can fall back to an ordinary attack.
- Strike reach uses animated joints and an estimated target volume. Collision, side tracking, blocking, throw range, escape buttons and timing, wall response and knockdowns use local rules. Some attack and throw damage events need fallbacks.
- The game uses 140 life points, an estimated counter-hit bonus, custom CPU decisions, a fixed arcade ladder and its own camera paths. Animation blending, effects and sound cue timing are approximate.
- The limited practice comparison does not establish frame accuracy, identical inputs across the full roster or a match for other modes. The renderer uses different lighting, font rendering and post-processing.
