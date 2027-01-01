# Local combat in version 0.11

The USA disc reader lives in [src/combat.rs](../src/combat.rs). It writes a [shared data structure](../game/src/book.rs) into `assets/t5/combat.t5` using Postcard. The converter manifest lists this file under `combat`. Combat format 25 uses pak data version 15. Raise both whenever `Book` changes: OpenKumite swaps only the logic of a pak whose data version is the same. Rebuild older paks from the USA disc. Replacing the WebAssembly alone would leave the new combat tables missing.

## What the builder reads

| Source | Use |
| --- | --- |
| COM blocks 0–4 | Reaction moves, normal and close-range hit records signed deflection, and up to 19 pushback samples plus a separate slide speed and duration |
| COM blocks 5–6 and 11 | Directional states, attack inputs, animation IDs, follow-up windows, automatic transitions, active frames and recovery |
| COM blocks 8 and 11 | Attack playback rates, body collision flags and throws with damage events on the attacking or receiving track |
| COM blocks 8 and 12 | Timed sounds, attack voices and additional contact effects |
| COM blocks 13–14 | Timed strings of direction changes ending in a button press |
| COM blocks 15–18 | English command names, notation, setup commands, defensive training flags, starting distance, pad samples, hold times and icon timing for each recording |
| Fighter motion banks and common bank 18 | Poses, travel and estimated limb positions during an attack |
| Arena MHO section 15 | Wall segments around the fighting area. Twelve stages use boundaries and the remaining six use scrolling space. |

The first costume supplies each fighter’s command data. Repeated animation offsets map to the first GLB clip for that offset. Paired throws use a shared coordinate system and apply the receiving motion to the opponent’s skeleton. A motion slot with bit 15 set refers to the common bank. Numeric move IDs only have meaning within one fighter’s move table.

A strike can have a follow-up that needs no additional button press. When the next active window is later on the same clip, the animation continues and the new strike can connect once. A buffered branch takes priority. Some branches replace a hit before it lands. The simulation can also follow a preparation clip that has no contact window of its own.

The movement graph also tracks directional sequences that start in crouch. A one-tick release between two holds of the same direction counts toward the input limit. A branch can switch to a different clip that contains the same takeoff. The game compares horizontal motion at millimetre precision to avoid repeating the movement. An interrupted string or a blocked attack ends the training hit count for that string.

A move can also wait for a motion of the stick. Codes from 0x8007 name a timed list of directions, and bit 0x400 asks for a direction that begins on this very tick. Law’s feints, Lee’s Mist Step after a punch, Jack’s Gigaton wind-up and Christie’s Bencao Fake-out work like this. The directions entered before the move count too, so the history of the stick continues from one move to the next. A button pressed before the switch replaces a motion that is waiting for it.

Lee’s Acid Storm counts presses. Flag 0x8048 stores a press of the button during a kick, and requirement 182 asks for the count when the kick lands. The builder writes this as one link from each kick to the next.

For Mist Step and the crouch dash, the game reads the forward displacement of each preparation pose, including the first. Some jumping kicks have no horizontal displacement before contact. Those kicks can inherit travel from the jump. The collision test estimates how far a closed fist extends beyond the wrist on a middle or high punch. The foot and the toes, limbs 16, 17, 20, 21 and 110, are all measured at the ankle and get the same extension.

The directional state graph has a close backdash branch. The distance test runs on the second tap. Kazuya can use that branch to throw Spinning Backfist within 1.8 metres. A separate hold condition changes Lightning Uppercut to Lightning Screw Uppercut. Holding back from tick 5 through tick 30 continues the wind-up on the longer clip. Letting go before the last tick keeps the shorter attack. The local guard logic treats hit level 7 as unblockable and Practice draws the exclamation texture from file 17.

A standalone distance condition (32) in the first hit record can select a separate damage value and reaction. The game checks the distance on contact, excluding blocks and airborne targets. Kazuya’s Dragon Uppercut uses a threshold of 1,100 mm and a close damage value of 43. The displayed percentage is an estimate of 150% for this type of hit. More complex conditions and other multipliers are still unverified.

For a basic grab the defender’s facing determines which pair to use. A directional throw takes precedence over a parry on the last button press. A matching parry takes precedence over a plain throw. A reactive branch checks attack level, striking limb and the receiving move’s frame window. In a demonstration with a decoded parry, the dummy times an incoming attack to reach that window. Jin’s demo uses a high kick if the opponent has a suitable move. This scheduling is a local estimate. Live play always uses the actual input timing.

A grab can have several pairs. Requirements 2 to 5 are for an opponent who stands, seen from the front, the rear, the left and the right. Requirement 6 is for one who crouches and 24 for one in the air. Requirements 10 to 17 are for the floor: on the back at the feet, at the head and at either side, then face down at the head, at the feet and at either side. Their parameter is the greatest distance in millimetres. King and Craig Marduk have pairs for the floor. Requirement 141 names the fighter who may use an entry of a shared table.

A stance whose own table leads back to itself is a state of its own, with sampled poses and travel. Attacks and throws come from that table until a move ends elsewhere. The left and right sidesteps have separate tables. The third halfword after the setup of a recording gives the stance it begins in, and the setup value can ask for an opponent who crouches (2), guards (3), attacks (7 to 9) or lies on the back (5) or face down (6).

Limb codes above 20 name a headbutt, the toes, a sword, a shoulder or the back. Code 0x75 is Devil Jin’s laser and 0x72 the fire of Jinpachi. The reach of both grows with every tick at an estimated speed. Their pictures are in file 17, with the hit effects.

A strike against a body on the floor measures the distance to its nearest part, with an estimated length for the trunk and the legs.

The clip of the one who is held names the break: requirement 104 is the left punch, 105 the right punch and 106 both. Throws can lead to more throws. The table of a grab lists button edges and timed sequences with their window, and each part has its own pair of clips, damage events and escapes. The victim of a chained part is stored as one pose per clip where the disc holds it. Some grabs begin with a clip that carries the fighter in, such as King’s crouching run. That clip plays before the reach is tested.

A cancel can also depend on what the blow did or on the pad at its switch. Requirement 40 is a hit, 41 a guard and 103 a counter hit. In the input code, bits 20 to 23 name buttons that must be held and bits 24 to 27 buttons that must be up. `0x200` before the buttons asks that all of them are down and at least one is new. Other buttons may go with them, so 1+2 also starts what asks for 1. `0x100` asks for any of them. The first entry that fits wins, so an entry without a condition closes the later ones while its window is open. A clip that takes over the clock of the one before ignores the windows that have already passed. The clip after a hit can lead into a throw, on a button or by itself. Requirements 48 and 49 ask which leg is in front, 60 whether the fighter looks at the opponent, and 67 and 71 whether the fighter and the opponent stand. Such an entry names the thrower’s clip of the pair, so there is no reach that could miss.

A run has a table of its own: attacks, a tackle, and the ram or stomp at the end of a long run. The common table of the poses on the floor holds the kicks for a fighter who lies on the back or face down, with one list for each side the opponent can be on. A fighter who shows the back uses the entries with requirement 55.

A full jump reads its attacks from `sJUMP_00_`, `sJUMP_00F` or `sJUMP_00B`. The tick of the press selects the clip, and the last entries are for the landing. Letting go of up and forward within eight ticks turns the jump into `sJUMP_00_SF`, a hop of 35 ticks with more attacks. Halfword 15 of a move is a speed on top of the root motion, between the ticks in halfwords 19 and 20. The unit is an estimate from the travel of the common jump. Walking uses the root motion of the first and the repeated step.

## Reactions and timing

A receiver motion with bit 14 set and bit 15 clear comes from the attacker’s bank. Bit 15 selects the shared motion bank. Both drive the defender’s joints. The defender holds the contact pose for the impact tick. The next tick applies the receiving hip height and first impulse. The limbs blend into the flinch over two ticks. The impulse follows the line between the hips, rotated by the reaction record’s signed angle in units of 1/65536 turn. The motion itself retains the defender’s heading. This lets a string push the receiver sideways and then back in the other direction.

In PCSX2 Practice, Hwoarang’s left punch and standing left kick against Feng used the same receiving motion (0x8292) with different impulses. The right punch and standing right kick used 0x82ac. The tests start at a 1.24 m gap and compare the hit tick, damage, motion and spacing. A high kick clears the overlapping ankle and neck along the fight axis. A low kick can push both fighters apart during the first sideways flinch (0x82bb).

Hwoarang’s forward right kick connects on tick 18 from 1.24 m and tick 19 from 2 m. For high kicks with multiple active frames, the contact check uses the ankle’s lateral offset and an estimated combined radius of 44 cm for the head and foot. A mid punch can catch the leading elbow before reaching the torso, as Hwoarang’s rising right punch does against Feng at 2 m.

The limbs of a strike come in two pairs. Most often the first pair is the tip alone and the second the tip with the joint behind it, such as 20, 0, 20 and 19 for a right foot and its shin. The builder stores both ends of such a shin or forearm as `shafts`, next to the tip in `contacts`. The game tests both against the same balls around the neck, elbows, hips, knees and ankles that keep the fighters apart. A high strike only looks for the head. The ankle and the knee add 14.4 cm of their own, the elbow and the fist 11.5 cm.

Each demonstration of the command list stores the distance at which the fighters begin. A first strike that misses from there is a sign of a wrong reach.

A body that falls out of the air counts as lying once it has reached the floor, for strikes with a reaction on the floor. A fall that began on the floor does not, or a stomp could repeat without end.

### Hwoarang against Feng in Practice

Hwoarang’s forward right kick checks the held direction at tick 28. Mask `0x3ee` includes neutral and excludes back. Holding back at this point keeps move 407 in left stance. Releasing the direction switches to move 466 on tick 29 even on a miss. Move 467 continues the recovery on the same clock. After the clip ends, the terminal cancel takes Hwoarang to right stance (464). Pressing both kicks together also changes stance. The input reader keeps the initial stance for an extra poll in case the buttons arrive one tick apart.

Holding forward starts move 518 at tick 34. Move 519 keeps its clock, then a continued forward input restarts 518. Pressing back after the stance change steps away instead. For these steps, the collision check uses the upper body while the moving leg crosses the other fighter’s shin. In the two-step sequence with forward released at tick 79, the final gap at tick 103 was 932 mm here and 938 mm in PCSX2.

The USA Practice comparison starts at the opening distance. The second attack starts on tick 85 after the forward right kick. Hit ticks below count from that second input. The final two columns give the gap in millimetres at tick 22 of the follow-up.

| Right stance input | Move | Hit tick | Damage | Feng motion | PCSX2 gap | Pak gap |
| --- | --- | --- | --- | --- | --- | --- |
| Left punch | 536 | 10 | 10 | 0x8292 | 1745 | 1805 |
| Right punch | 538 | 10 | 6 | 0x8292 | 1532 | 1594 |
| Left kick | 542 | 16 | 18 | 0x8292 | 1525 | 1522 |
| Right kick | 546 | 12 | 15 | 0x82ac | 1683 | 1610 |

The left kick switches to recovery 543 after tick 17 and returns to left stance. The other three attacks return to right stance. The timing and damage agree in these four samples. Spacing still differs by up to 73 mm. The tests also check the stance switch and follow-up inputs on both controllers. Other stance transitions, including parts of Flamingo, remain unverified.

### Jumping attacks and other reactions

Hwoarang’s jumping left kick uses the paired conditions 40 and 41. A hit switches from move 319 to pose 29 of move 469. A miss stays on move 319. The builder recognizes this landing in the Hw_jplk00F motion family. Other conditional stance transitions need separate verification.

The builder samples the neck, elbows, pelvis, knees and ankles. The game uses these points to separate the fighters during close attacks. Savage Sword’s first punch disables the forward knee and ankle with bits 9 and 11 of the word at move offset 72. The striking limb still uses an approximate contact volume. Follow-ups can turn with a staggered opponent until control returns.

An attack can become interruptible before the animation ends. For example, Jin’s jab allows the next input at tick 26. Without an input, its recovery continues through tick 39. That tail has no new attack frames. The next move starts from the moving origin of the previous clip, excluding the old hip sway.

The reaction table supplies standing and crouching hit, counter and guard poses. Ground hits select a separate record for each landing side. For a standalone leading requirement 280, an airborne target uses that record’s receiving move. Other air hits use the common tumble. For launchers without a known air window, the simulation estimates the final airborne tick from hip height. Contact still uses an approximate capsule. If a follow-up misses a standing stagger or guard, the striking limb is swept against joints from the receiving pose. The radii, air windows and push distances have not been verified across all fighters.

Ordinary hits and blocks advance on the next tick. A knockout holds the impact and then continues the finishing attack and recoil or paired throw. A commanded face-up get-up takes 24 ticks. The face-down version uses a five-tick push-up followed by 25 ticks to stand. After a face-up knockdown the neutral Practice dummy settles for 20 ticks in slot `0x8162` and one in `0x8161`. Its 30-tick rise starts in `0x8173` and continues from tick 11 in `0x8174`. A ground hit can interrupt this wait. Quick rolls and Arcade wake-up commands have separate timing.

### Jin against Kazuya at Moonlit Wilderness

In USA Practice captures from PCSX2, frame zero is the first visible loss of life. OpenKumite uses the corresponding contact event. The local test starts at a 990 mm gap with inputs on ticks 0, 7 and 14.

| String | PCSX2 hit frames | OpenKumite hit ticks relative to first contact | Damage |
| --- | --- | --- | --- |
| Left Right Axe Kick | 0, 10, 38 | 0, 10, 38 | 7, 11, 25 |
| Left Right to Spinning Hook Kick | 0, 10, 31 | 0, 10, 31 | 7, 12, 22 |
| Savage Sword | 0, 8, 43 | 0, 8, 43 | 12, 15, 21 |

For Savage Sword the inputs are down-back + 2, then 2 and 3. The three contacts also occurred at these intervals after backing away in PCSX2. The automated live test for this string starts at 1.10 m and sends input on ticks 0, 7 and 24.

The hook kick branches from `Jz_lprpF` after tick 13. PCSX2 frame stepping showed three normal ticks in `Jz_rp_2_rk`, followed by a rate of 4710/4096 from COM event `0x8092`. The kick reaches animation tick 20 on simulation tick 18. The three-tick offset is specific to this measured move. Other clock events, late inputs and whiffs need more comparisons.

A separate check used an initial spacing of 1.10 m and compared the distance between the two hip joints on 173 sampled frames starting at contact. Mean absolute error was 18 mm across these eight sequences. The previous local build measured 221 mm on the same samples. These frames were also used for tuning. The measurement covers neither joint rotations nor rendering fidelity.

| Attack | Samples | Mean absolute spacing error |
| --- | ---: | ---: |
| Jab | 18 | 22 mm |
| Standing left kick | 14 | 27 mm |
| Down-forward + 2 | 17 | 11 mm |
| Up-forward + 3 | 24 | 7 mm |
| Left Right Axe Kick | 38 | 8 mm |
| Left Right to Spinning Hook Kick | 31 | 23 mm |
| Down + 3 | 12 | 37 mm |
| Savage Sword | 19 | 30 mm |

After tuning, a separate check of the standing right punch and kick measured a mean error of 24.52 mm over 50 additional frames. The punch landed at tick 10 for 9 damage and averaged 43 mm of spacing error over 26 frames. The kick landed at tick 12 for 17 damage and averaged 5 mm over 24 frames. These measurements cover one matchup and stage.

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

The two punches also used bank 35 slot 30. Both kicks used slots 30 and 31. The left kick played Jin’s voice 0 and Kazuya’s voice 8. The right kick played Jin’s voice 2.

### VS entrances and attack sounds

The VS matchup screen leads into two separate entrance clips. The disc supplies the motion length, camera, face, hands, dialogue and subtitle intervals. Pressing Start advances one clip and stops the outgoing voice. Bit 15 on a dialogue time is a flag. In the first Devil Jin and Christie pairing, Devil Jin’s clip runs for 176 ticks and his line begins at tick 26. Christie’s first clip runs for 150 ticks with speech at 16 and three movement sounds at 10, 30 and 138. The game counts from zero.

A fight of four begins with the entrances of all four fighters, one after another, with the same clips, cameras, voices and subtitles. A press of any player goes on to the next one. Later rounds begin at once. Tekken 5 has no fight of four, so the order is our own. A duel over the network begins with both entrances as well. At the end every fighter of the winning team who still stands takes the victory pose, and one who lies on the floor gets up for it.

When the last two standing are opponents, the camera leaves the group view and takes the one of VS Battle within a second. They then keep their sides of the picture and circle each other as in a duel.

In a PCSX2 VS recording of Kazuya and Christie, her first entrance used move 1015. At move counter 31 the camera eye was (0.12730, 1.23078, 0.47777) metres. The test checks this position and the target against clip 483 at index 30. Devil Jin was locked in that save. His entrance and attack voice checks use the disc records and OpenKumite playback.

Each move’s word at byte 44 points into COM table 12. The list ends at `0xffff`. Entries in bank 2 select fighter voices. Codes `0x601e` and `0x601f` select an extra sample on contact. The builder also reads timed `0x814e` events from table 8 and converts their animation times with the move’s playback clock. Sound triggers follow the displayed frame during hit stop and replay.

The number of a voice is not the number of a sample. File 7 lists the samples of each fighter with the kinds of voice they serve: attacks, cries and the numbered codes. They differ for Devil Jin and Jack-5. The first sample of Devil Jin’s bank is his laser, which belongs to no kind. It plays with event `0x80a9`, on the first active tick of a beam and in one victory pose.

| Standing move | Voice at startup | Whoosh on a miss | First active tick |
| --- | --- | --- | --- |
| Devil Jin left kick | 29 / 0 | 35 / 31 | 14 |
| Devil Jin right kick | 29 / 0 | 35 / 31 | 16 |
| Christie left punch | None | 35 / 30 | 10 |
| Christie right punch | None | 35 / 30 | 10 |
| Christie left kick | None | 35 / 31 | 18 |
| Christie right kick | None | 35 / 31 | 12 |

PCSX2 showed one sample on Christie’s missed jab and missed right kick at ticks 10 and 12. On a hit her right kick added 35 / 16 and 35 / 30. Her left kick used 35 / 31 for the extra layer. Blocking all four standing attacks from both Christie and Kazuya produced 35 / 18 with the move’s contact layer. A hit from Kazuya’s standing left kick played Christie’s receiving voice 10, one of five that file 7 lists for hits under 20 damage. Heavier hits have a list of their own. The game takes both lists for all fighters from 18 damage on. The original draws lots for the cry and is silent half the time. The primary impact and hurt sound selection still rely on estimates outside the sampled moves. Sample interpolation, envelope, reverb, pitch variation and voice priority can also change the mix.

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

The first pose of each throw aligns its recorded separation to the actual grip. The camera follows both fighters through the lift and turn. COM event 0x8153 selects the throw camera. The pak estimates the movement from PCSX2 captures for cues 204 and 207 and uses the last impact and landing direction for the other throws. If the two fighters change sides, directional inputs, CPU movement and defensive recordings use the new screen positions. The local tests run Jin’s front, side and rear grabs using each controller in turn and check movement and low guard after release. Camera height, throw break timing and several recovery poses remain estimates.

In live Practice at Moonlit Wilderness, Jin’s Double Face Kick crossed the screen, leaving him on the right. The command demonstration above finished on the left. The receiving motion lasts 138 frames and the attack lasts 128. The receiver now finishes the last ten frames independently. The 2+4 throw has a later camera turn that continues for 30 ticks after release. The replay stores the direction and release tick so it can finish that turn too. Arcade holds a grounded landing until the defender chooses to get up or roll. The neutral Practice dummy waits about 22 ticks. A face-down receiver uses common motions 0x81b4 and 0x81b7 to push up and stand, while a face-up receiver uses 0x8174. A recorded finish and its replay retain that landing without scoring additional damage.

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

Tests also send the above ten recordings through each controller in a versus match against a standing or crouching opponent. Separate tests cover an interrupted charge and the distance boundary for the backdash. The emulator screenshots establish visible damage and labels. They do not verify every guard interaction or frame in those tests. The lightning on the charged attacks comes from the timed effects of their moves, see [Effects](#effects).

## Effects

[src/flashes.rs](../src/flashes.rs) reads the effects of blows and [game/src/flashes.rs](../game/src/flashes.rs) draws them. Each model file of the USA disc has those of its fighter:

| Section | Contents |
| --- | --- |
| 14 | 16 records of 128 bytes: how particles move, their color, size, alpha and life |
| 15 | 16 rows of 16 bytes: a bit mask of the records that make up an effect, its light |
| 16 | The films of these records: picture numbers, recorded paths and TIM2 pictures |

Record *k* plays film *k* of its fighter. Files 15 and 17 hold the records and films all fighters share. The side of a sprite is 64 mm × size × 10 / lens. An alpha of 128 in a picture is its full light and 255 nearly twice that, so sheets of added light hold half of it. A recorded path gives the place, size and alpha of every particle for each tick. The other particles take their first place, direction, life and angle by chance within the limits of the record.

A hit with 21 or more damage shows effect 0 of the attacker at the contact, with the shared effects 2, 60 and 61. Timed events of the moves show others at a joint:

| Event | Effect |
| --- | --- |
| `0x8019`, `0x801a` | Effect 0 of the fighter |
| `0x801b` | The effect in the low byte, at the joint in the high byte |
| `0x801c` | Effect 0 of the opponent, on the body of this fighter |
| `0x801e` | The spray of a hit. Not read: the game shows that at every contact |
| `0x801f`, `0x8021` | A parry, a guard |
| `0x8020` | Dust from the floor |
| `0x802b` | The shared effect in the low byte, at the joint in the high byte |
| `0x8033` | The way of the effects that follow on the same tick, as a turn from where the fighter looks. 65,536 is a whole one |

The same events run in entrances and victory poses.

The second number of a row in section 15 is not -1 for effects that throw a model: the cartridge cases of Jack-5, the rays of Steve’s strong hits and two of Jinpachi’s. Files 6 and 7 of a costume hold these. File 7 has eight rows of four times a number, a thing or -1, its way and its delay. File 6 has pictures, models, materials, pairs of flight and model, and flights. A flight gives every part twelve numbers per tick: place, turn about X, Y and Z, size and alpha in thousandths. The last two are unused. Jack-5’s cases fly for 32 ticks, in his entrance and with his gun punches.

The effects belong to the picture, not to the simulation, so they cannot change a network game.

The fighters of the other discs bring their own. The Tekken Tag converter gives the sheet of each fighter with the path, size, fade and picture of every particle. Alex shows his own effect in place of that of Roger Jr., and lights burn around the wolf of Unknown. Tekken 3 has one spark of 32 by 32 texels for a fighter, drawn 754 mm wide, which fades over its last ten ticks. Both games show it from 21 damage on, as this one does. Their timed events 4 and 6 to 11 name the dust, the own effect, that of the opponent, the spray, the parry, the dust at a joint and the guard. Tekken 3 has damage in event 11. The spray, dust, parry and guard use the pictures of Tekken 5.

## Movement and practice

A vertical tap released within six simulation ticks steps around the opponent. Holding Up plays common motion 0x13f, with a 46-tick cycle. Holding Down and forward plays 0x34. Common sidesteps 0x2c and 0x2e supply the sampled travel used to approximate movement in the fight plane. Pressing the direction again and holding it during the sidestep continues around the opponent using common motions 0x2d and 0x2f. The jump height comes from the skeleton. The simulation estimates how long each launch or fall stays airborne from its common motion. The tap threshold, horizontal jump speed, low evasion window, roll travel and camera follow are estimates.

In Defensive Training, the second fighter mirrors the horizontal directions in recorded commands. The drill field in block 18 selects the first recording for values 1 and 3, the second for 2 and 4, and excludes the entry for 0. This gives Kazuya 61 choices. The CPU cycles through selected commands in selection order and waits 15, 45 or 90 simulation ticks between recordings. The order and delays are local choices.

Live capture stores one pad mask per tick, including hit stop, with a 30-second limit. A command demonstration uses the disc recording on a separate floor. The paused match, recorded inputs and settings are restored when the demo ends.

### The styles of Mokujin

The disc file of Mokujin holds a copy of Kazuya's moves, which the original never uses. For character 18 the program takes the style from a table with nine entries for each side, one for each round (`0x215c40`, `0x219250`). `0x219280` fills it before a match with an even choice of the 29 styles, without Heihachi and Devil Jin until they are open. Nobody copies Jinpachi, and Eddy and Panda share the moves of Christie and Kuma.

Everybody is open here, so all 29 take part. The styles come from a number that is drawn before the VS screen, or from the seed of a network match. The body, the scenes and the gauge stay those of Mokujin. The moves, reactions and effects are those of the style, and so is the command list in Practice. Each stage of Tekken Force counts as a round. The game reads only the motions from the model of the other fighter and scales their root to the size of Mokujin. The voice group of Mokujin is empty on the disc, so the shouts of the copied moves stay silent.

## Local checks

The SLUS-21059 conversion produced 4,438 strike, stance and preparation records, 432 automatic transitions, 28 directional stance transitions, 2,022 receiving clips across the fighter tables and 298 paired throw entries. Several commands can lead to one strike. A combination can also use several strikes. Throw entries include different ways of starting the same throw.

The disc contains 2,971 named commands and 3,252 recordings. Of the named commands, 469 have prerequisites and 2,687 offer defensive drills. Among the drills, 131 use a second recording.

Forty-five demonstrations begin with the opponent on the floor. The game takes the lying pose from the end of a knockdown clip of the demonstrating fighter.

A wind-up without a blow follows an unconditional link even when its window covers several ticks. This gives Kuma's Hunting Hip Smash its blow. The Cyclone of Steve turns left or right with up or down alone, and the two are swapped on the right side of the screen. Its last part has an unknown condition, which the game takes as met because the recorded follow-ups pass through it.

The practice test ran the first recording of every named command against Kazuya. Of all 3,357 commands with the guests, every button press took effect in 2,832. Another 474 are throw inputs and 16 directional inputs. In 35 a press came to nothing. Some of these are extra presses in the recording that have no move to start, and others need an input or condition that the game does not read yet. In 3,082 demonstrations the player dealt damage at least once. Hits by the dummy are excluded. A single hit can be part of an incomplete string. Stances and parries can succeed without damaging the opponent. These counts do not measure fidelity.

The nine fighters of the Tekken Tag and Tekken 3 discs have 386 commands. In three of them a press comes to nothing: “10 Hit Combo 2” of Jun and Unknown and “Slash Upper Bow & Arrow Kick” of Michelle. The lists print these presses, but the cancels of the disc have no move for them.

Run the checks on an existing local pak from the repository root.

```sh
OK_T5_PAK="$PWD/out/t5.pak" cargo test --release --locked -p tekken5_pak -- --nocapture
```

Additional local tests check Jin’s Savage Sword, the two side throws, a rear throw, Tidal Wave, Complicated Wire and both parry chords. They exercise the first and last parry frames, a punch just outside each boundary and demonstrations against three different opponents. Kazuya’s tests cover the shared takeoff in Roundhouse to Triple Spin Kick and the two damage events in Gates of Hell. Those Kazuya cases still need independent emulator comparisons.

Tests include both basic grabs for every fighter, all extracted throw pairs, a throw break, Kazuya’s directional punch, Jin’s recorded Evil Intent opener and Left Right Combo, guard during a string, trades, knockouts and timeouts. Other tests check automatic branches, live simultaneous punches, presses one tick apart, the axe kick, jump kick, knockback and recovery. The renderer test checks every selectable costume and stage for missing resources and non-finite vertices. See the [full checks](../README.md#development) to test conversion and the actual engine.

### Head movement

During the countdown and live rounds, [head tracking](../game/src/gaze.rs) uses both fighters’ current poses after placement. The target moves from the face toward the chest as the opponent’s spine becomes horizontal. At the fighter’s side, the head can turn up to 58 degrees before the correction fades behind the shoulder. When a roll takes the other fighter underneath the chin, horizontal tracking eases off while the head keeps looking down. The neck and head share the rotation. The renderer moves their child joints, including the face, hair and headwear, before simulating loose clothing. The collision volumes and combat inputs stay unchanged.

Tracking continues through attacks, guard and recovery. The correction eases out while the observer flinches, falls or rolls. Paired throws, entrances, story scenes and victories retain their recorded poses. A disc test checks Hwoarang’s gaze against Feng’s position through a launch, landing and wake-up. Instant replay reuses the recorded turn and a paused frame holds its angle. The neck share, turn limits and response speed are visual estimates. The disc test checks the attachment transforms on all 79 outfits.

## Arena boundaries and camera

The 12 enclosed arenas in the USA data have convex collision rings in section 15 of the stage file. Their inward normals define the playable area. The test checks every edge against the other vertices, allowing a 6 mm tolerance for seams. Section 16 also appears as a placeholder on an open stage.

The game projects each root inside the ring with 28 cm of clearance, including large single-tick movements. A fighter pinned against a wall transfers the remaining separation to the free fighter. At an angled corner, the game compares the nearest valid points on the surrounding walls. This keeps a long knockback from sliding along a second wall just because it was processed last. A throw shifts the grip origin and both roots by a shared correction, preserving the recorded distance between them. Grounded hits resolve before hit stop. The KO follow-through uses the same constraints. The next section covers what a wall does to a falling fighter.

### Wall hits

Reactions in the [move list](../src/combat.rs) name their own wall exits. Requirement 133 tests which side of the body touches (1 back, 2 right, 4 front, 8 left) inside a window of ticks, and 134 tests only the first contact. Requirement 184 allows one wall hit in a combo. A few staggers omit it and can repeat. The exit leads to one of the shared `wDm_` moves. A standing hit leads to a slump down the wall, a launch or juggle to a drop along it, and an ordinary hit with the back to the wall to a short stagger on the feet. The builder stores the clip, its speed changes, the roll window and the pose on the floor for each. The disc gives the wall itself no damage, so the game adds none.

`wDm_AirF_Up` lifts the body by 500 mm and holds it on the wall until pose five. It then falls 6 mm per tick faster on every tick, as in the program. Other launches start low enough to go straight to the landing clip. Exits that lead to one fighter's own wall clip use the shared clip for that side. Turning the receiver square to the wall, and a contact margin of 2 cm, are estimates.

The [prop reader](../src/props.rs) pairs the two states of an object by display ID. `DRWOFF` marks the state that starts hidden. Burning Temple, Pirate’s Cove and Hell’s Gate also hold pairs without that mark. There the last digits of the ID give the state. A wall hit breaks the nearest prop within 60 cm of the contact point, and the prop stays broken for the match. Collision walls run along the front of these props, but no record ties a wall to a prop, so this rule is an estimate. The loose fragments come from the disc. Their flight, the dust and the size of the camera shake are estimates.

### Cracks in the floor

Thirteen arenas hold an object for a cracked floor: number 150, or 1000 in arena 07 and 500 in arena 12. In Polar Paradise it is a sheet of broken ice. Arenas 00, 05, 06, 14 and 17 have none. The program lays it down for these reasons:

- Event 0x800d: the body hits the floor. Value 0 has the strength 60 and value 1 has 40. Throws have it at the tick of the slam.
- Event 0x803a: a blow of a limb to the floor. The high byte is the bone. The low byte gives the strength: 60, 40 or 20.
- Every landing after a fall, with the strength 40. Event 0x807f changes that to 60, 40, 20 or none for the next landing.

The [cracks](../game/src/cracks.rs) belong to the picture, as the effects do, so they do not touch the simulation or a network game. A landing is seen from the joints of the body. The size of the object for each strength, its turn, and the limit of eight cracks in a round are estimates. Such a blow also breaks the prop of the floor below it, by the same scripts as the objects at the walls. The prop stays broken for the rest of the match. The strength that needs, 40, is an estimate too. The guests from the other discs crack the floor by their landings only.

Camera position, distance and direction update on simulation ticks and travel with the replay sample. The level round opening starts about 9.85 m away with a 50° horizontal field of view at 4:3. The close fight camera settles at 4.2 m and 50° in the sampled USA Practice fights. It follows the midpoint and hip heights over successive simulation ticks. The camera eases around lateral attacks and pulls back on longer knockbacks. The opening and the first knockout frames use the same lens as free play. A jump uses hip height from common motion 0x813f. The target follows 10% of the remaining height change per tick and the pitch follows 5%. During a long sideways walk, the camera can settle about 25° away from square. The yaw limits and smoothing are estimates.

In Moonlit Wilderness, 130 ticks walking back from a 2 m gap followed by 30 neutral ticks left the PCSX2 camera about 5.51 m away. The simulation uses 13.4 mm per tick walking back. The quick step continues into sideways walking without restarting its initial burst. These speeds approximate the measured motion. Throws and replays have their own camera paths. The first Arcade round keeps its overhead opening. In the PCSX2 Paul run, Dragon’s Nest, The Final Frontier and Pirate’s Cove also opened overhead. The Pirate’s Cove camera settles on a diagonal across the floor tiles. The pak uses these observations as stage defaults and leaves more room when a bear is in the fight. During a fight, the camera clips foreground scenery when it passes the ring, omits obstructing stage parts and rises slightly. The cutaway uses part bounds, so low details and objects spanning multiple sides can still intersect a fighter.

In Pirate’s Cove the camera keeps the ship, cave walls and light sheets visible, including the glow over the treasure along the left wall. Only perimeter objects in layers 2 and 3 can obstruct the camera. They stay visible when crossing the fight plane. The near plane advances as the lens comes within 1.25 m of the collision wall. The renderer then removes props near the lens while leaving 1.15 m of clearance in front of the nearest fighter. The renderer skips `DRWOFF` meshes and draws the intact variants of the treasure chests, barrels and crates by the ship. Drawing the damaged versions at the same time caused bright stripes as the camera moved. A hit into the wall switches the nearest prop to its broken state.

### Arenas from Tekken 4

The [arena builder](../src/arenas4.rs) reads the scenes that the Tekken 4 converter writes and joins their still parts into a few hundred meshes. What depends on the camera stays a rule in the nodes' extras, and the [game](../game/src/borrowed.rs) applies it: fades by angle and distance, reflections, billboards and the order of the see-through layers.

Tekken 4 fights on uneven ground. This game needs a flat ring with straight edges, so the [ring finder](../src/ring.rs) takes the largest convex area of level ground around the start position. An edge along a wall or an object causes wall hits. An edge where only the level ground ends holds the fighters without one. Objects break as in the arenas of Tekken 5, and their own fragments fly from where they were in the object. Most go in one hit. The phone booths of Shinjuku, the pillars of Mall and four objects of Parking Area get cracks from the first hit and break at the second, by the steps of the disc's break scripts.

The songs of seven arenas have an ending on the disc: Building, Mall, Shinjuku, Beach, Laboratory, Parking Area and Underground. It plays when a knockout ends the round, and the next round starts the song again. A double knockout or the end of the time leaves the song running. This rule comes from the program, at 0x1bbee8 of the European disc.

These points are simplified:

- A blow uses up the budget of an object by its strength on the disc. Here every hit into the wall counts as one whole step.
- Layers that multiply the picture behind them become black or white sheets. The PS2 masks some lights, such as the pattern in the waves of Beach, with the alpha of the frame. The engine cannot read that back, so the builder puts the mask into the vertices of the light.
- Members of a large crowd take turns to move, each at 20 poses a second.

The [vapor](../game/src/vapor.rs) module draws steam, fountains and floor mist from the numbers of the disc. They follow from the tick, so a replay shows the same. The [ambience](../game/src/ambience.rs) module plays the sea, the city, planes, helicopters and the cheers of a crowd. A crowd cheers when a hit takes 22 of 165 points, the share of a Tekken 4 life bar.

## Tekken Force

The [builder](../src/assault.rs) copies the four Tekken Force stages that the Tekken 4 converter writes and collects their walls, floors, barriers and event scripts in `assets/t4/force.t5`. The [soldier reader](../src/soldiers.rs) turns the six kinds of soldiers into the move tables of this game, with their strikes, reactions and motions from the Tekken 4 disc.

The [script](../game/src/force.rs) runs the areas, triggers, doors, items and entrances of the disc at 60 ticks a second. The [simulation](../game/src/raid.rs) places up to four players, twelve soldiers and a boss on the uneven floor and fights every pair with the rules of this game. The [bot](../game/src/raid_bot.rs) of the tests plays all four stages to the end with one to four players.

These points differ from the original:

- Life and the soldiers' damage are scaled to the life bars of Tekken 5.
- The bosses are the fighters of Tekken 5 with their own moves and CPU.
- Items appear as plain cases, because the converter does not write their models.
- The camera is our own. It keeps every player in the picture and swings away from walls.
- A soldier or player that a door cuts off is brought back, and a door that locked a player out opens again. This keeps a group from getting stuck.

The network game sends pads through the same link as the fights and compares a hash of the players, soldiers, clock, score and random seed.

## Belts and clothing

The [costume reader](../src/cloth.rs) matches the material file’s OPTINFO joint list to section 13 of each model. The USA disc supplies 1,507 attached joints across 74 of the 79 outfits. Four detached joints are skipped and 77 joints use the default settings. MOP version 2 connects panels by array index. Version 3 uses joint IDs.

The [renderer](../game/src/cloth.rs) runs the same joint chains in fights, the gallery and Story performances. It takes the blended body pose in stage space and replaces only the loose joints. This prevents a baked clip from adding a second swing. A common move or a receiving pose can inherit motion from the previous clip. Body shapes and the floor redirect a strand that makes contact. Ties pull on both ends when stretched.

Repeated frames hold still during pause and hit stop. The renderer interpolates the driving bones for short gaps between draws. A cut, teleport or gap of more than eight ticks starts with a settled pose. Arcade replay stores local cloth rotations for rendered ticks. Where a tick was never drawn, it simulates from the available poses. Wind, stretch along a strand and contact with the other fighter are outside this model.

## Tekken Devil Within

The [builder](../src/within.rs) reads the TK5DATA2 index from part 4 of TK5DATA3. It exports the 37 campaign rooms, Jin, the devil, the enemies and the bosses as separate GLBs in `t5/within/`, with the pictures of the gauges, life bars and items and, with the music part, the five songs. Each room has a second file, `.room`, with its floors and walls, objects, zones, enemy placements, points and event script. `moves.t5` holds the attack tables, motion lengths and travel of every fighter in the mode. The builder requires every room and checks for cancellation between them.

The game logic is our own. The content that it runs comes from the disc:

- The [room](../game/src/within/stage.rs) moves doors, lifts, blocks, falling floors, pendulums and lasers, and counts keys and switches. Whoever stands on something moves with it.
- The [events](../game/src/within/vm.rs) of a room are short programs on the disc. They say which enemies appear, when a door opens and when a stage is over.
- The [body](../game/src/within/body.rs) runs, jumps twice, hangs from edges and climbs up. Walls and floors come from the collision data of the room.
- [Enemies](../game/src/within/foes.rs) choose between the attacks that the disc lists for them, by distance. Their waiting times and turns are estimates.
- The [devil](../game/src/within/devil.rs) form has its own attacks and three beams. The gauge fills with hits.
- The [energy core](../game/src/within/reactor.rs) of the fourth stage feeds on four crystals that circle around the room. The script decides what it does. Its flight between two places is an estimate.

[Several players](../game/src/within/crew.rs) share one simulation. Each has their own camera, lock-on, attack buffer and turn order of guards. The network game sends pads through the same link as the fights and compares a hash of every body, camera and object. CPU partners fight, help others up, use the devil form and strike an open crystal. They follow the leader in a straight line around corners and do not solve puzzles.

A save room keeps the stage, room, keys, gold and gauges. Enemy tactics, drops, scoring and the camera remain approximate, and analog speed and the independent right-stick camera are missing.

## Story Battle

The [builder](../src/story.rs) reads nine-stage routes from the 64-byte records at 0x3ab708. The opponent entries use the costume map at 0x465b68. Each route has fixed opponents, fixed arenas, exclusions and scene lists indexed by fight and result. King faces Marduk on stage seven. Raven faces Heihachi on stage eight and Jinpachi on stage nine. The playable Jinpachi route ends against Wang. The game draws unassigned opponents and venues locally and keeps the complete draw on a retry.

Files 83–114 contain the three prologue pictures per fighter, 115–146 contain PS-ADPCM narration, and 147–178 contain the timed TK5RESU1 captions. Jinpachi is the exception. The prologue has separate next-page and skip controls. The runtime reuses one picture texture and stops the narrator on a skip. The PCSX2 reference for Raven shows the first two lines at vertical coordinates 230 and 264 of the 448-line picture.

The second COM and motion file of each fighter supply 133 scripted segments. Roger Jr.’s bank contains the tracks for both routes through the Mokujin encounter. A segment can have a single actor, two actors, or a camera or face track that changes mid-shot. The player keeps the stage-space roots, samples each track on its own clock, and masks the picture to the middle 320 of 448 source lines. The two actors use independent speech channels. A scripted entrance replaces the usual introductions. After the replay, a scripted result replaces the stock victory pose.

The USA subtitle table at `0x47efa0` selects both the English resource and a starting time. Four script IDs have no caption file. In Paul’s win against Kuma the timer starts 232 ticks ahead, with three more ticks added by the common setup. The first caption therefore starts at tick 77 of the animation. Using the raw timestamp of 312 leaves it almost four seconds late.

The [ending converter](../src/ending.rs) demultiplexes DATA0 files 5 through 36. It keeps the original MPEG-2 stream, divides it at sequence headers and converts the stereo samples to FLAC. The [player](../game/src/ending.rs) retains the decoder’s reference pictures across parts. It presents frames in display order at 30000/1001 Hz, including the last delayed frame. The 640 × 448 films use 4:3. The 640 × 320 boss film uses 16:9. Eddy shares Christie’s ending in the pak.

With `OK_T5_PAK` set, the tests sample every scripted tick, render three poses from each segment, check the final win and exit for every route, and decode every ending. The PCSX2 comparison covers Paul’s opening, fight and win against Kuma. Other scenes have automated checks and selected visual spot checks. Special effects, incidental sounds, cloth movement, stage lighting, transition timing and the exact choice of round camera still need comparison across the roster.

## Arcade Battle

The reference was a USA disc in PCSX2, using an isolated profile without a memory card. The OpenKumite checks used the same disc through the builder. The two runs cover the same screens with different input timing. Only the local review folder contains captures.

| Observation | Implementation |
| --- | --- |
| First Raven run | Dragon's Nest against Jin, 6th kyu. The clock counts active fight time across rounds. The default OpenKumite selection grid includes all fighters. |
| Win | The observed reward was 1,400 G. The pose offered Kuma at 2nd kyu, Ganryu at 3rd kyu, Law at 6th kyu and Exit. The default was Ganryu at Waterfall. Only the new opponent had an entrance. |
| Knockdowns | Raven stayed down with neutral input in the PCSX2 recording. Arcade now holds the landing pose until a rise or roll. Ground hits use a 0.53 m height limit and 70% damage as estimates. High strikes and standing grabs miss. |
| Finish | Four PCSX2 knockouts showed one continuous replay lasting 523 frames at 59.94 Hz. Timeouts skipped the replay. The pak captures up to 180 ticks before the decision, the finishing contact and 78 ticks of follow-through. An early knockout shortens the lead-in. |
| Loss | Continue showed 9 through 1 with 110 frames between digit changes. The camera pulled back. Start reopened selection with the same opponent. The next fight retained the stage and accumulated time. |
| Game Over | After about three seconds, the game showed Time Attack, Greatest Survivors and Character Usage. Start returned to Mode Select with Arcade highlighted. The pak cycles the three tables and returns to the title when idle. |
| Pause | Return, Command List, Difficulty Level, Controller Setup and Mode Select. The list is read-only. The new difficulty applies at the next stage. |

The replay preserves hit stop, knockback, throw paths, spark timing and stage motion. It compares consecutive displayed samples to trigger attack and contact sounds once during slow motion. No replay tick can deal damage, change the match clock, award gold or trigger controller vibration. The slowdown curve and camera are estimates. PCSX2 audio from the countdown and Game Over matched disc tracks 62 and 63. The start of the rankings was silent.

The builder reads 780 opponent labels across 30 rows of 26 ranks. It reads rank titles and English subtitles from file 13. The character COM records identify 290 entrance and victory poses. Block 8 associates them with timed voice events (0x8152) and subtitle start and end events (0x80d8 and 0x80d9). The disc yielded 181 spoken clips. A cue with no associated sound or text is skipped. The game uses the event frames for each selected pose.

[Cinematic playback](../game/src/acting.rs) reads the v1 motion banks from sections 5, 2 and 1 beside the body animation. COM event 0x8147 selects a camera, 0x814c selects the face, and 0x8144 and 0x8143 select hands. The camera stores per-axis scales and origins before the first shot. Its eye, target and horizontal field of view are sampled on the same tick as the actor. The original horizontal root travel is preserved during these shots.

Twelve victory entries on the USA disc have a second role. For example, Kazuya’s `Kz_Win_A` and `Kz_Win_A_y` run together for 200 frames. The builder pairs entries by name and writes the second body motion to `t5/victory/` with the `T5VP` header. Both tracks come from the winner’s bank. The renderer applies the second track to the losing fighter’s selected costume, keeps each actor’s own hand tracks and uses a single clock and camera. Solo shots and scripted story results keep their own cast.

The Poolside regression checks Christie’s hip position against PCSX2 at COM frames 8, 71, 95 and 168, plus the camera position and target at frame 95. It exercises Arcade with Kazuya on the left and VS with Kazuya on the right. VS displays the winner’s name from bank 1230 and the consecutive match count from bank 1231. The counter carries through rematches and resets on returning to the menu. Finger presets, lighting and background motion still differ from the reference.

On the USA disc, 290 clips have cameras, 236 have a face track and 200 have both hands. The face channels drive the jaw, lips, eyelids and brows. A missing track leaves the costume’s pose intact. The local pak test samples all 61,525 body frames. The overhead round opening and the move into play use estimated timing. The console can also open with a wide side view.

Each 12-byte opponent record ends with six 5-bit color selections, three per standard costume. [The palette reader](../src/colors.rs) uses section 18 of each costume to find the base colors and alternate TIM2 palettes. The USA build stores 426 indexed material maps for 58 costumes. Three small 4-bit details retain their stock textures. The renderer applies the selections to the CPU only in Arcade. Jin at 6th kyu now has the gold gloves and trousers visible in the first Raven match. Other combinations still need visual checks.

The local rankings store up to 20 completed Time Attack times and 20 Survival streaks longer than seven wins, separately from the Arcade rank save. Character Usage counts completed Arcade wins and losses per fighter. The stock rows come from a fresh USA profile. The table timing and rules for adding local scores are estimates.

The opening Raven pairing and first choices reproduce the recorded run. Later selections use a local generator. The CPU can use a fighter's recorded strings in addition to neutral decisions. The rank system uses a local points threshold, with promotion and demotion chances before the deciding match. The exact CPU policy, ranking formula, gold rules, camera paths, transition timing and attract sequence after the tables remain unverified or incomplete.

## Remaining differences

- The 60 Hz simulation interprets a subset of the direction, button and cancel conditions. Some conditions of attacks with the back turned, held or released buttons, some parries and reversals and multi-hit behavior are incomplete. Some attacks end short of the opponent at the distance of their recording. An unsupported input can fall back to an ordinary attack.
- Strike reach uses animated joints and an estimated target volume. Collision, side tracking, blocking, throw range, escape buttons and timing, wall response and knockdowns use local rules. Some attack and throw damage events need fallbacks.
- The game uses an estimated counter-hit bonus, custom CPU decisions, local draws for unscripted Story opponents and estimated gameplay and replay cameras. Animation blending, effects and sound cue timing are approximate.
- Particles of the effects that depend on chance do not repeat the numbers of the original. Their direction along the blow is an estimate. The common spray of a hit follows video captures, and effects of a weapon show at the hand.
- The fighters of the Tekken Tag and Tekken 3 discs keep their own moves, damage and reactions, under the rules of this simulation. Beams, breath, gas and mist use the pictures of their disc. Their paths, sizes and timing are approximate, and burning opponents show no flames.
- Dr. Bosconovitch starts a round on the floor, as on his disc. There, high attacks and throws miss him and holding back guards. Forward, up or a button without a floor attack gets him up. Practice starts him on his feet for the demonstrations.
- The limited practice comparison does not establish frame accuracy, identical inputs across the full roster or a match for other modes. The renderer uses different lighting, font rendering and post-processing.
