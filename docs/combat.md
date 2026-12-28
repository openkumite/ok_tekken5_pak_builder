# Local combat in version 0.5

The USA disc reader lives in [src/combat.rs](../src/combat.rs). It writes a [shared data structure](../game/src/book.rs) into `assets/t5/combat.t5` using Postcard. The converter manifest lists this file under `combat`. Combat format 2 uses pak data version 3. Version 0.4 already contains these data. Rebuild paks from 0.3 and earlier from the disc so it includes the receiving animations, slide data and follow-up records.

## What the builder reads

| Source | Use |
| --- | --- |
| COM blocks 0–4 | Reaction moves, normal hit records and the first eight pushback samples plus a separate slide speed and duration |
| COM blocks 5–6 and 11 | Directional states, attack inputs, animation IDs, follow-up windows, automatic transitions, active frames and recovery |
| COM blocks 8 and 11 | Paired front throws and their damage events |
| COM blocks 13–14 | Timed strings of direction changes ending in a button press |
| COM blocks 15–18 | English command names, starting distance, button states and hold times for the first recording of each entry |
| Fighter motion banks and common bank 18 | Poses, travel and estimated limb positions during an attack |
| Arena MHO section 15 | Wall segments around the fighting area. Twelve stages use boundaries and the remaining six use scrolling space. |

The first costume supplies each fighter’s command data. Repeated animation offsets map to the first GLB clip for that offset. Paired throws use a shared coordinate system and apply the receiving motion to the opponent’s skeleton. A motion slot with bit 15 set refers to the common bank. Numeric move IDs only have meaning within one fighter’s move table.

A strike can have a follow-up that needs no additional button press. When the next active window is later on the same clip, the animation continues and the new strike can connect once. A buffered branch takes priority. Some branches replace a hit before it lands. The simulation can also follow a preparation clip that has no contact window of its own.

A receiver motion with bit 14 set and bit 15 clear comes from the attacker’s bank. The renderer applies it to the defender’s joints. The simulation uses its horizontal movement, the impact impulse and the slide speed to calculate spacing. The terminal state of the reaction determines whether the defender falls. A knockdown uses a common 24-frame recovery animation.

## PCSX2 comparison

Tested the USA disc in PCSX2 2.8.2 at 4:3. Mode Select, fighter selection, stage selection, VS, practice, pause, the command list and several command demonstrations were compared visually with local OpenKumite captures. The reference session used Jin and Kazuya in their second costumes on Moonlit Wilderness. The reference captures and game data stay outside this repository.

To repeat the comparison, select Practice. From Raven move Down, Right, Right and confirm with J, then move Left twice and confirm with J. From Acid Rain move Left four times and confirm. Test these cases from a fresh start.

| Input | Observed outcome |
| --- | --- |
| Punch with 1 then 2 from the starting gap | No damage |
| Walk toward Kazuya for about half a second, release the direction, then press 1 and 2 in sequence | 7 damage, then 12, two hits for 19 |
| Repeat the two punches at close range with Counter Attack on and Attack Data at Type 2 | 8 then 12, two hits for 20 and 20 damage received by Kazuya |
| Hold Up, hold Down, then try short taps from neutral | Jump, crouch and sidestep respectively |
| Switch from Freestyle one step right, then one more | VS CPU Training with CPU Level, followed by Defensive Training with Interval |
| Open the list in Defensive Training | 61 Kazuya commands from Flash Punch Combo to Gates of Hell. Multiple entries can be selected. |
| Start, command list, first entry | Left Right Combo against a jointed target, followed by a return to the list |

These additional command demonstrations were checked against the same PCSX2 session. The table uses the displayed damage counters. Button numbers refer to the [fight controls](../README.md#fight-controls).

| Jin command | Input | Damage on each hit | Total |
| --- | --- | --- | --- |
| Left Right Axe Kick | 1, 2, 3 | 7, 11, 25 | 43 |
| Left Right to Spinning Hook Kick | 1, 2, 4 | 7, 12, 22 | 41 |
| Median Line Destruction | 1 + 2 together | 5, 5, 5, 7 | 22 |
| Uppercut | Down and forward + 2 | 15 | 15 |

The second punch in the axe kick string deals 11. It deals 12 in the other two sequences starting with 1, 2. The uppercut caused a standing recoil. Both kick finishers knocked the target down.

The automated test for the opening punches uses 32 movement ticks and six ticks between punch inputs. These are local test timings. Emulator inputs were sent in real time. The two runs are not frame synchronized. The opening distance, stride, lateral sway and how much hip motion to carry into a follow-up after a missed jab are estimates. The demonstration uses a locally drawn practice floor and segmented target animated on the opponent's skeleton.

## Movement and practice

A vertical tap released within five simulation ticks steps around the opponent. Holding Up plays common motion 0x13f, with a 46-tick cycle. Holding Down and forward plays 0x34. Common sidesteps 0x2c and 0x2e supply the sampled travel used to approximate movement in the fight plane. The jump height comes from the skeleton. The tap threshold, horizontal jump speed, low evasion window, roll travel and camera follow are estimates.

In Defensive Training, the second fighter mirrors the horizontal directions in recorded commands. In the PS2 Kazuya list the standing drill omits Oni Stomp, Steel Pedal Drop, Skull Smash and Reverse Neck Throw. The local filter recognizes the three positional grabs by the long vertical approach before the grab input. Other fighters can have different restrictions. The CPU cycles picks in selection order and waits 15, 45 or 90 simulation ticks between recordings. The order and delays are local choices.

Live capture stores one pad mask per tick, including hit stop, with a 30-second limit. A command demonstration uses the disc recording on a separate floor. The paused match, recorded inputs and settings are restored when the demo ends.

## Local checks

The SLUS-21059 conversion used for testing produced 3,686 attack and preparation records, 236 automatic transitions, 573 fighter-specific receiver clips and 184 paired throw entries. Several commands can lead to one strike. A combination can also use several strikes. Throw entries include different ways of starting the same throw.

The practice test ran all 2,971 recordings against a standing dummy. The input checker classified 1,895 as mapped button sequences, 293 as front throw inputs, 15 as directional inputs only and 768 as partially supported. In the simulation, 2,340 recordings produced at least one damaging contact. A single hit can be part of an incomplete string, and some recordings demonstrate movement or defensive actions. These counts cannot establish a percentage match to the original game.

Run the checks on an existing local pak from the repository root.

```sh
OK_T5_PAK="$PWD/out/t5.pak" cargo test --release --locked -p tekken5_pak -- --nocapture
```

Jin’s ten-hit recording now produces ten contacts in the local simulation. The defender recovers between parts of the string. This test checks individual hits and does not assume an uninterrupted combo or a matching ten-hit PCSX2 replay.

Tests include both basic grabs for every fighter, all extracted throw pairs, a throw break, Kazuya’s directional punch, Jin’s recorded Evil Intent opener and Left Right Combo, guard during a string, trades, knockouts and timeouts. Other tests check automatic branches, live simultaneous punches, presses one tick apart, the axe kick, jump kick, knockback and recovery. The renderer test checks every selectable costume and stage for missing resources and non-finite vertices. See the [full checks](../README.md#development) to test conversion and the actual engine.

## Remaining differences

- The 60 Hz simulation interprets a subset of the direction, button and cancel conditions. Special stances, held or released buttons, extended throw chains, parries, reversals, multi-hit behavior, ground attacks and airborne combat are incomplete. An unsupported input can fall back to an ordinary attack.
- Strike reach uses animated joints and an estimated target volume. Collision, side tracking, blocking, throw range, escape buttons and timing, wall response and knockdowns use local rules. Some attack and throw damage events need fallbacks.
- The game uses 140 life points, an estimated counter-hit bonus, custom CPU decisions, a fixed arcade ladder and its own camera paths. Animation blending, effects and sound cue timing are approximate.
- The limited practice comparison does not establish frame accuracy, identical inputs across the full roster or a match for other modes. The renderer uses different lighting, font rendering and post-processing.
