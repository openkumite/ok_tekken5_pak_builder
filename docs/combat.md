# Local combat in version 0.6

The USA disc reader lives in [src/combat.rs](../src/combat.rs). It writes a [shared data structure](../game/src/book.rs) into `assets/t5/combat.t5` using Postcard. The converter manifest lists this file under `combat`. Combat format 5 uses pak data version 4. Rebuild older paks from the USA disc. Replacing the WebAssembly alone would leave the new combat tables missing.

## What the builder reads

| Source | Use |
| --- | --- |
| COM blocks 0–4 | Reaction moves, normal and close-range hit records and the first eight pushback samples plus a separate slide speed and duration |
| COM blocks 5–6 and 11 | Directional states, attack inputs, animation IDs, follow-up windows, automatic transitions, active frames and recovery |
| COM blocks 8 and 11 | Front, side and rear throws with damage events on the attacking or receiving track |
| COM blocks 13–14 | Timed strings of direction changes ending in a button press |
| COM blocks 15–18 | English command names, notation, setup commands, defensive training flags, starting distance, pad samples, hold times and icon timing for each recording |
| Fighter motion banks and common bank 18 | Poses, travel and estimated limb positions during an attack |
| Arena MHO section 15 | Wall segments around the fighting area. Twelve stages use boundaries and the remaining six use scrolling space. |

The first costume supplies each fighter’s command data. Repeated animation offsets map to the first GLB clip for that offset. Paired throws use a shared coordinate system and apply the receiving motion to the opponent’s skeleton. A motion slot with bit 15 set refers to the common bank. Numeric move IDs only have meaning within one fighter’s move table.

A strike can have a follow-up that needs no additional button press. When the next active window is later on the same clip, the animation continues and the new strike can connect once. A buffered branch takes priority. Some branches replace a hit before it lands. The simulation can also follow a preparation clip that has no contact window of its own.

The movement graph also tracks directional sequences that start in crouch. A one-tick release between two holds of the same direction counts toward the input limit. A branch can switch to a different clip that contains the same takeoff. The game compares horizontal motion at millimetre precision to avoid repeating the movement. An interrupted string or a blocked attack ends the training hit count for that string.

For Mist Step and the crouch dash, the game reads the forward displacement of each preparation pose, including the first. Some jumping kicks have no horizontal displacement before contact. Those kicks can inherit travel from the jump. The collision test estimates how far a closed fist extends beyond the wrist on a middle punch.

The directional state graph has a close backdash branch. The distance test runs on the second tap. Kazuya can use that branch to throw Spinning Backfist within 1.8 metres. A separate hold condition changes Lightning Uppercut to Lightning Screw Uppercut. Holding back from tick 5 through tick 30 continues the wind-up on the longer clip. Letting go before the last tick keeps the shorter attack. The local guard logic treats hit level 7 as unblockable and Practice draws the exclamation texture from file 17.

A standalone distance condition (32) in the first hit record can select a separate damage value and reaction. The game checks the distance on contact, excluding blocks and airborne targets. Kazuya’s Dragon Uppercut uses a threshold of 1,100 mm and a close damage value of 43. The displayed percentage is an estimate of 150% for this type of hit. More complex conditions and other multipliers are still unverified.

For a basic grab the defender’s facing determines which pair to use. A directional throw takes precedence over a parry on the last button press. A matching parry takes precedence over a plain throw. A reactive branch checks attack level, striking limb and the receiving move’s frame window. In a demonstration with a decoded parry, the dummy times an incoming attack to reach that window. Jin’s demo uses a high kick if the opponent has a suitable move. This scheduling is a local estimate. Live play always uses the actual input timing.

A receiver motion with bit 14 set and bit 15 clear comes from the attacker’s bank. The renderer applies it to the defender’s joints. The simulation uses its horizontal movement, the impact impulse and the slide speed to calculate spacing. The terminal state of the reaction determines whether the defender falls. A knockdown uses a common 24-frame recovery animation.

## Life gauge

The fighters start with 144 life points. In a 1280 × 960 capture, the gold fill spans up to 518 pixels per side. The gauge rounds the remaining life to the nearest of 259 source columns, then scales to the viewport. This keeps the inside edge fixed by the timer and mirrors the loss on the two sides.

| Damage taken | Right player’s gold edge, measured from the left |
| --- | --- |
| 25 | 1142 px |
| 43 | 1078 px |
| 50 | 1052 px |
| 80 | 944 px |
| 113 | 826 px |

These positions come from practice captures on the USA disc. The red segment starts at the previous life value and recedes over 30 ticks, including hit stop. Another hit replaces it. Pausing holds the trail in place. The timing estimate uses Kazuya’s Spinning Backfist and Lightning Screw Uppercut. The display filter, flashing colors and transparency are approximate.

## Audio

The builder decodes the disc’s PS-ADPCM sound banks. It renders paired menu voices to stereo FLAC at 48 kHz. PCSX2 2.8.2 states supplied the following pitch steps and left and right channel gains. Pitch uses 4096 units per source sample per output frame. The gain denominator is 16384.

The last two columns show the measured time between the left and right voices in two stereo recordings. A single press triggers both channels. The right channel starts later.

| Action | Bank 33 slot | Pitch L / R | Gain L / R | PCSX2 delay | OpenKumite delay |
| --- | --- | --- | --- | --- | --- |
| Move | 5 (same sample as 2) | 0x555 / 0x4B2 | 6617 / 5653 | 83.5 ms | 83.5 ms |
| Confirm Options | 6 | 0x5A6 / 0x545 | 4754 / 6617 | 81.0 ms | 81.0 ms |
| Enter fighter selection | 6 | 0x5A6 / 0x545 | 4754 / 6617 | 67.2 ms | 67.2 ms |
| Cancel | 3 | 0x4C0 / 0x4B2 | 5653 / 5653 | 86.0 ms | 86.1 ms |
| VS flash | 8 | 0x759 / 0x743 | 7902 / 7902 | 82.8 ms | 83.0 ms |

The comparison used PCSX2's 48 kHz WAV capture and the audio track of OpenKumite's video output. Correlating each channel against the same pitched sample without leading silence gave the onset differences above. Five more cursor presses measured between 83.4 and 83.6 ms. Delays vary slightly between runs. The builder uses fixed values. Different menu transitions can trigger different delays for the same sample. The selection delay was measured when entering Arcade Battle and is also used by the other fighter selection modes.

The menu sends one sound per accepted action. Entering Practice settings by losing focus is silent. Bank 53 contains the fighter names. Banks 54 and 35 provide transition, round and result calls. In an OpenKumite recording using masks `16,256,1,0,0`, the cursor, accept and cancel effects began at 0, 1 and 2 seconds. In Arcade Battle, `32,256,0,0,0,0,8,0,0,0,0,0` played the selection announcement at 2.15 seconds, Raven’s name at 6, the battle announcement at 8.017 and the VS effect at 8.883. In PCSX2, the selection announcement followed confirmation by 1.145 seconds. The battle announcement followed Raven’s name by 2.017 seconds and the VS effect followed another 0.868 seconds later. The local build uses 69, 121 and 52 ticks respectively. The opening VS portraits and fade approximate the transition. It can be skipped.

A second test restored a close-range Practice state separately for each face button. Jin faced Kazuya in Moonlit Wilderness. The values below are the numbers shown in PCSX2 and reproduced by the local test. The last column gives the impact time from the OpenKumite recording, measured from the attack input. The reference was not frame-synchronized.

| PS2 button | OpenKumite key | Attack | Damage | Impact sample | Local impact |
| --- | --- | --- | --- | --- | --- |
| Square | U | Left punch | 7 | 35 / 6 | 10 ticks |
| Triangle | I | Right punch | 9 | 35 / 7 | 10 ticks |
| Cross | J | Left kick | 19 | 35 / 16 | 14 ticks |
| Circle | K | Right kick | 17 | 35 / 16 | 12 ticks |

The two punches also used bank 35 slot 30. Both kicks used slots 30 and 31. The left kick played Jin’s voice 0 and Kazuya’s voice 8. The right kick played Jin’s voice 2. Other fighters and moves may use different voices.

These measurements check routing and playback. Sample interpolation, envelopes, reverb, voice priorities and the final mix differ from the PS2. The game estimates the wind-up, impact and fighter voice cues from the strike, limb and damage.

## PCSX2 comparison

Tested the USA disc in PCSX2 2.8.2 at 4:3. Mode Select, fighter selection, stage selection, VS, practice, pause, the command list and several command demonstrations were compared visually with local OpenKumite captures. The reference session used Jin and Kazuya in their second costumes on Moonlit Wilderness. The reference captures and game data stay outside this repository.

To repeat the comparison with the default unlocked roster, select Practice. From Raven move Down, Right, Right and confirm with J, then move Left twice and confirm with J. From Acid Rain move Left four times and confirm. Test these cases from a fresh start.

| Input | Observed outcome |
| --- | --- |
| Punch with 1 then 2 from the starting gap | No damage |
| Walk toward Kazuya for about half a second, release the direction, then press 1 and 2 in sequence | 7 damage, then 12, two hits for 19 |
| Repeat the two punches at close range with Counter Attack on and Attack Data at Type 2 | 8 then 12, two hits for 20 and 20 damage received by Kazuya |
| Hold Up, hold Down, then try short taps from neutral | Jump, crouch and sidestep respectively |
| Switch from Freestyle one step right, then one more | VS CPU Training with CPU Level, followed by Defensive Training with Interval |
| Open the list in Defensive Training | 61 Kazuya commands from Flash Punch Combo to Gates of Hell. Multiple entries can be selected. |
| Start, command list, first entry | Left Right Combo against a jointed target, followed by a return to the list |

Additional command demonstrations were checked in PCSX2 with the same fighters and stage. The table uses the displayed damage counters. Button numbers refer to the [fight controls](../README.md#fight-controls).

| Jin command | Input | Damage on each hit | Total |
| --- | --- | --- | --- |
| Left Right Axe Kick | 1, 2, 3 | 7, 11, 25 | 43 |
| Left Right to Spinning Hook Kick | 1, 2, 4 | 7, 12, 22 | 41 |
| Median Line Destruction | 1 + 2 together | 5, 5, 5, 7 | 22 |
| Uppercut | Down and forward + 2 | 15 | 15 |
| Savage Sword | Entry 27 | 12, 15, then a separate 21 | 27 followed by 21 |
| Left Drill Punch | Back + 1, then 1 | 22 middle | 22 |
| Suigetsu Strike | Back + 1, then 2 | 24 middle | 24 |
| Spinning High Kick | Back + 1, then 3 | 30 high | 30 |
| Right Sweep (2) | Back + 1, then 4 | 15 low | 15 |
| Evading Middle Strike | Up and forward + 2 | 18 middle | 18 |
| Spinning High Kick | Up and forward + 3 | 30 high | 30 |
| Kazama Style 6 Hit Combo | Entry 46 | 25, 4, 5 | 34 |
| 10 Hit Combo | Entry 56 | 12, 7, 7, 10, 8, 8, 8, 10, 18, 25 | 113 |

The reference for Savage Sword resets the combo before the last kick. The local simulation now starts a new count there. A flag in the attack record allows the longer ten-hit string to keep counting across a gap in hit stun.

The throw comparisons below use the displayed total on landing. The middle column gives the damage events in the local simulation. The PS2 pictures verify the totals. The throw display shows accumulated damage without a hit count.

| Jin throw | Local damage | Total | Jin after release |
| --- | --- | --- | --- |
| Double Face Kick | 12, 23 | 35 | Left |
| Shoulder Flip | 12, 12, 19 | 43 | Right |
| Over the Limit | 40 | 40 | Right |
| Pivoting Hip Throw | 50 | 50 | Right |
| Tidal Wave | 2, 2, 2, 2, 4, 28 | 40 | Left |
| Complicated Wire | 35 | 35 | Left |

The first pose of each throw aligns its recorded separation to the actual grip. The camera turns toward the landing along a short arc. If the two fighters change sides, directional inputs, CPU movement and defensive recordings use the new screen positions. The local tests run Jin’s front, side and rear grabs using each controller in turn and check movement and low guard after release. Camera height, throw break timing and several recovery poses remain estimates.

The second punch in the axe kick string deals 11. It deals 12 in the other two sequences starting with 1, 2. The uppercut caused a standing recoil. Both kick finishers knocked the target down.

The six-hit demonstration connects three times. The first airborne follow-up shows 70% damage, the next 50%. The remaining inputs play as the target falls. The ten-hit demonstration shows cumulative totals of 19, 36, 44, 60 and 113 at hits two, four, five, seven and ten. The table gives the local per-hit sequence. The PCSX2 captures verify the visible checkpoints. They do not show every intervening tick.

The automated test for the opening punches uses 32 movement ticks and six ticks between punch inputs. These are local test timings. Emulator inputs were sent in real time. The two runs are not frame synchronized. The opening distance, stride, lateral sway and how much hip motion to carry into a follow-up after a missed jab are estimates. The demonstration uses a locally drawn practice floor and segmented target animated on the opponent's skeleton.

### Kazuya against Jin

The second set of demonstrations uses Kazuya on the left, with both fighters in their second outfits. The reference and OpenKumite paused on different stages. Opening the command demonstration switches to the training floor in both. The following damage readings matched the PCSX2 display.

| Entry | Command | Damage |
| --- | --- | --- |
| 22 | Skull Splitter | 18 middle |
| 26 | Lightning Uppercut | 40, red exclamation mark |
| 27 | Lightning Screw Uppercut | 80, red exclamation mark |
| 28 | Searing Edge | 25 middle |
| 33 | Spinning Backfist | 25 high |
| 35 and 40 | Rising Uppercut from Mist Step and from a crouch dash | 23 high |
| 37 and 42 | Hell Lancer from the same two approaches | 35 high |
| 43 | Dragon Uppercut to Middle Kick | 43 middle, CLEAN at 150%. The kick misses. |

Tests also send the above ten recordings through each controller in a versus match against a standing or crouching opponent. Separate tests cover an interrupted charge and the distance boundary for the backdash. The emulator screenshots establish visible damage and labels. They do not verify every guard interaction or frame in those tests. Lightning effects on the charged attacks are missing.

## Movement and practice

A vertical tap released within six simulation ticks steps around the opponent. Holding Up plays common motion 0x13f, with a 46-tick cycle. Holding Down and forward plays 0x34. Common sidesteps 0x2c and 0x2e supply the sampled travel used to approximate movement in the fight plane. Pressing the direction again and holding it during the sidestep continues around the opponent using common motions 0x2d and 0x2f. The jump height comes from the skeleton. The simulation estimates how long each launch or fall stays airborne from its common motion. The tap threshold, horizontal jump speed, low evasion window, roll travel and camera follow are estimates.

In Defensive Training, the second fighter mirrors the horizontal directions in recorded commands. The drill field in block 18 selects the first recording for values 1 and 3, the second for 2 and 4, and excludes the entry for 0. This gives Kazuya 61 choices. The CPU cycles through selected commands in selection order and waits 15, 45 or 90 simulation ticks between recordings. The order and delays are local choices.

Live capture stores one pad mask per tick, including hit stop, with a 30-second limit. A command demonstration uses the disc recording on a separate floor. The paused match, recorded inputs and settings are restored when the demo ends.

## Local checks

The SLUS-21059 conversion produced 4,418 strike, stance and preparation records, 429 automatic transitions, 619 fighter-specific receiver clips and 298 paired throw entries. Several commands can lead to one strike. A combination can also use several strikes. Throw entries include different ways of starting the same throw.

The disc contains 2,971 named commands and 3,252 recordings. Of the named commands, 469 have prerequisites and 2,687 offer defensive drills. Among the drills, 131 use a second recording.

The practice test ran the first recording of every named command against the next fighter in roster order. The input checker reported 2,360 mapped button sequences, 303 throw inputs, 15 directional inputs and 293 partial sequences. In 2,531 demonstrations the player dealt damage at least once. Hits by the dummy are excluded. A single hit can be part of an incomplete string. Stances and parries can succeed without damaging the opponent. These counts do not measure fidelity.

Run the checks on an existing local pak from the repository root.

```sh
OK_T5_PAK="$PWD/out/t5.pak" cargo test --release --locked -p tekken5_pak -- --nocapture
```

Additional local tests check Jin’s Savage Sword, the two side throws, a rear throw, Tidal Wave, Complicated Wire and both parry chords. They exercise the first and last parry frames, a punch just outside each boundary and demonstrations against three different opponents. Kazuya’s tests cover the shared takeoff in Roundhouse to Triple Spin Kick and the two damage events in Gates of Hell. Those Kazuya cases still need independent emulator comparisons.

Tests include both basic grabs for every fighter, all extracted throw pairs, a throw break, Kazuya’s directional punch, Jin’s recorded Evil Intent opener and Left Right Combo, guard during a string, trades, knockouts and timeouts. Other tests check automatic branches, live simultaneous punches, presses one tick apart, the axe kick, jump kick, knockback and recovery. The renderer test checks every selectable costume and stage for missing resources and non-finite vertices. See the [full checks](../README.md#development) to test conversion and the actual engine.

## Remaining differences

- The 60 Hz simulation interprets a subset of the direction, button and cancel conditions. Special stances, held or released buttons, extended throw chains, parries, reversals, multi-hit behavior, ground attacks and airborne combat are incomplete. An unsupported input can fall back to an ordinary attack.
- Strike reach uses animated joints and an estimated target volume. Collision, side tracking, blocking, throw range, escape buttons and timing, wall response and knockdowns use local rules. Some attack and throw damage events need fallbacks.
- The game uses an estimated counter-hit bonus, custom CPU decisions, a fixed arcade ladder and its own camera paths. Animation blending, effects and sound cue timing are approximate.
- The limited practice comparison does not establish frame accuracy, identical inputs across the full roster or a match for other modes. The renderer uses different lighting, font rendering and post-processing.
