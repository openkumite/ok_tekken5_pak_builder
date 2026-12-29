//! USA disc, TK5DATA1. Each costume's COM file precedes its motion bank.
//! Offsets in its directory (0x180) and string pool are relative to 0x26c.
//! A motion is a slot of the fighter's bank (0x4000) or file 18 (0x8000).
//! The converter writes a GLB clip only for the first slot at each offset.
use crate::book::{
    BACK, Body, Book, Cling, Combat, Command, Cue, FRONT, LEFT_SIDE, Link, RIGHT_SIDE, Rates, Reaction, Recording,
    Sequence, Splat, Strike, Throw, Wall, WallExit, pose_at,
};
use anyhow::{Context, Result, ensure};
use ok_pak_common::builder::Vfs;
use ok_tekken5_converter::{
    archive::{Disc, sections, u32_at},
    arena,
    character::FIGHTERS,
    helpers, lz,
    motion::{self, Bank},
    skeleton,
};
use std::collections::{BTreeMap, VecDeque};

const BASE: usize = 0x26c;
const SIZES: [usize; 19] = [80, 4, 12, 12, 2, 24, 24, 4, 8, 0, 0, 76, 2, 8, 4, 2, 20, 4, 44];
fn h(data: &[u8], at: usize) -> Result<u16> {
    Ok(u16::from_le_bytes(*data.get(at..).and_then(|v| v.first_chunk()).context("truncated halfword")?))
}
fn index(data: &[u8], at: usize) -> Result<usize> {
    Ok(u32_at(data, at)? as usize)
}
fn file(disc: &Disc, id: u32) -> Result<Vec<u8>> {
    disc.read(id)?.with_context(|| format!("missing asset {id}"))
}

// COM uses the same bank tags in move sound lists and timed 0x814e
// events. Never truncate an unknown code (e.g. 0x23e7) into a sample.
fn sound(code: u16) -> Option<Cue> {
    match code {
        0x1000..=0x1024 | 0x601e..=0x601f => Some(Cue::Effect(code as u8)),
        0x2000..=0x200c => Some(Cue::Voice(code as u8)),
        _ => None,
    }
}

struct List<'a>(&'a [u8]);
impl<'a> List<'a> {
    fn table(&self, k: usize) -> Result<&'a [u8]> {
        let d = 0x180 + 8 * k;
        let start = BASE.checked_add(index(self.0, d)?).context("table offset")?;
        let bytes = index(self.0, d + 4)?.checked_mul(SIZES[k]).context("table size")?;
        self.0.get(start..).and_then(|s| s.get(..bytes)).with_context(|| format!("bad COM table {k}"))
    }
    fn row(&self, k: usize, id: usize) -> Result<&'a [u8]> {
        let offset = id.checked_mul(SIZES[k]).context("record offset")?;
        self.table(k)?.get(offset..).and_then(|s| s.get(..SIZES[k])).with_context(|| format!("bad COM record {k}/{id}"))
    }
    fn pool(&self, offset: usize) -> Result<&'a [u8]> {
        self.0.get(BASE..).and_then(|s| s.get(offset..)).context("bad COM string")
    }
    fn name(&self, m: &[u8]) -> Result<&'a str> {
        let s = self.pool(index(m, 0)?)?;
        Ok(std::str::from_utf8(s.split(|&b| b == 0).next().unwrap_or_default()).unwrap_or_default())
    }
    fn scene_tracks(&self, m: &[u8]) -> Result<[Option<u16>; 4]> {
        // Indices into the three additional v1 animation banks. The
        // first face has a shorthand (1). Some fighters (e.g. King)
        // have a lens command but no face bank at all.
        let mut tracks = [None; 4];
        for row in self.table(8)?.as_chunks::<8>().0.iter().skip(index(m, 48)?) {
            let value = h(row, 4)?;
            match h(row, 2)? {
                0 => break,
                0x814c if value == 1 => tracks[1] = Some(0),
                0x814c if value & 0xc000 == 0x4000 => tracks[1] = Some(value & 0x3fff),
                0x8147 if value & 0xc000 == 0x4000 => tracks[0] = Some(value & 0x3fff),
                0x8144 if value & 0xc000 == 0x4000 => tracks[2] = Some(value & 0x3fff),
                0x8143 if value & 0xc000 == 0x4000 => tracks[3] = Some(value & 0x3fff),
                _ => {}
            }
        }
        Ok(tracks)
    }

    fn timed_sounds(&self, m: &[u8]) -> Result<Vec<(u16, Cue)>> {
        let mut cues = Vec::new();
        for row in self.table(8)?.as_chunks::<8>().0.iter().skip(index(m, 48)?) {
            match h(row, 2)? {
                0 => break,
                0x814e => {
                    if let Some(cue) = sound(h(row, 4)?) {
                        cues.push((h(row, 0)? & 0x7fff, cue));
                    }
                }
                _ => {}
            }
        }
        Ok(cues)
    }

    // Offset 44 indexes table 12, in halfwords. A missing list is
    // 0xffffffff. Voice entries trigger on entry, even on a whiff.
    fn move_sounds(&self, m: &[u8]) -> Result<impl Iterator<Item = u16> + 'a> {
        let start = index(m, 44)?;
        let words = self.table(12)?.as_chunks::<2>().0;
        let list = if start == u32::MAX as usize {
            &[][..]
        } else {
            let tail = words.get(start..).context("bad sound list")?;
            let end = tail.iter().position(|v| *v == [255, 255]).context("unterminated sound list")?;
            &tail[..end]
        };
        Ok(list.iter().copied().map(u16::from_le_bytes))
    }

    // 0x8005 splices a group from block 6. Its switch field holds the group length.
    fn cancels(&self, m: &[u8]) -> Result<Vec<&'a [u8]>> {
        let mut out: Vec<&[u8]> = vec![];
        for c in self.table(5)?.as_chunks::<24>().0.iter().skip(index(m, 20)?) {
            match u32_at(c, 0)? {
                0x8000 => {
                    out.push(c);
                    return Ok(out);
                }
                0x8005 => {
                    for g in self.table(6)?.as_chunks::<24>().0.iter().skip(index(c, 8)?).take(h(c, 20)? as usize) {
                        if u32_at(g, 0)? == 0x8006 {
                            break;
                        }
                        out.push(g);
                    }
                }
                _ => out.push(c),
            }
            ensure!(out.len() < 4096, "excessive cancel list");
        }
        anyhow::bail!("unterminated cancels")
    }
    fn duration(&self, m: &[u8]) -> Result<u16> {
        let end = self.cancels(m)?;
        h(end.last().context("no end entry")?, 20)
    }
    // A string may pass through a clip with no active frame, e.g. the
    // preparation before the fourth kick in Jin's ten-hit command. Only
    // follow these if the terminal record points directly to a strike.
    fn preparation(&self, m: &[u8]) -> Result<Option<u16>> {
        if h(m, 68)? != 0 {
            return Ok(None);
        }
        let list = self.cancels(m)?;
        let end = list.last().context("missing exit")?;
        let to = h(end, 8)?;
        if to == 0 || to >= 0x8000 {
            return Ok(None);
        }
        let next = self.row(11, usize::from(to))?;
        Ok(self.offensive(next)?.then_some(to))
    }
    fn button_edge(&self, c: &[u8]) -> Result<bool> {
        let code = u32_at(c, 0)?;
        if code >> 20 != 0x200 || h(c, 2)? & 15 == 0 || h(c, 0)? > 0x3ff || h(c, 8)? >= 0x8000 {
            return Ok(false);
        }
        let q = index(c, 4)?;
        if q == 0 {
            return Ok(true);
        }
        match h(self.row(1, q)?, 0)? {
            124 => Ok(true),
            141 => Ok(!self.parries(self.row(11, index(c, 8)?)?)?.is_empty()),
            // The standing jump-punch edge has a second variant that also
            // requires condition 55. Only select the ordinary route here.
            149 if h(c, 0)? & 0x380 != 0 => Ok(h(self.row(1, q + 1)?, 0)? == 321),
            _ => Ok(false),
        }
    }
    // Reactive cancels name the incoming hit level and limb. The
    // receiving move chooses its own left/right response animation.
    fn parries(&self, m: &[u8]) -> Result<Vec<crate::book::Parry>> {
        let mut out = vec![];
        if h(m, 68)? != 0 {
            return Ok(out);
        }
        for c in self.cancels(m)? {
            if u32_at(c, 0)? != 0 || h(c, 8)? >= 0x8000 {
                continue;
            }
            let condition = self.row(1, index(c, 4)?)?;
            let level = match h(condition, 0)? {
                304 => 5,
                305 => 2,
                _ => continue,
            };
            ensure!(h(c, 16)? <= h(c, 18)?, "inverted parry window");
            let limb = u8::try_from(h(condition, 2)?)?;
            out.push(crate::book::Parry { first: h(c, 16)?, last: h(c, 18)?, level, limb, to: h(c, 8)? });
        }
        Ok(out)
    }
    fn offensive(&self, m: &[u8]) -> Result<bool> {
        if h(m, 68)? == 0 || index(m, 32)? == 0 {
            return Ok(false);
        }
        Ok((1..=255).contains(&index(self.hit(m)?, 4)?))
    }
    // A button may initiate a stance, taunt or charge with no hit
    // record. Its animation can stand alone or lead into further moves.
    // Exclude common locomotion and unrelated system actions.
    fn playable(&self, id: u16, m: &[u8]) -> Result<bool> {
        if h(m, 68)? != 0 {
            return self.offensive(m);
        }
        Ok(h(m, 8)? & 0xc000 == 0x4000 || self.preparation(m)?.is_some() || self.automatic(id, m)?.is_some())
    }
    fn links(&self, from: &[u8]) -> Result<Vec<Link>> {
        let mut links = vec![];
        for c in self.cancels(from)? {
            if !self.button_edge(c)? {
                continue;
            }
            let buttons = h(c, 2)? & 15;
            let directions = h(c, 0)?;
            let to = h(c, 8)?;
            let m = self.row(11, usize::from(to))?;
            if !self.playable(to, m)? {
                continue;
            }
            let (first, last, switch) = (h(c, 16)?, h(c, 18)?, h(c, 20)?);
            if first > last || last > 255 || switch > 255 {
                continue;
            }
            let link = Link { buttons, directions, first, last, switch, to };
            if !links.iter().any(|l: &Link| {
                l.buttons == buttons && l.directions == directions && l.first == first && l.last == last
            }) {
                links.push(link);
            }
        }
        Ok(links)
    }
    // Walk the directional part of the command graph starting at standing
    // and crouching. A directional transition changes the input table used
    // on the next tick. This distinguishes f,n,d,df+2 from a bare df+2.
    fn footwork(&self, alternate: Option<u16>) -> Result<BTreeMap<u16, crate::book::State>> {
        let stand = h(self.0, 0x1c)?;
        let mut todo = VecDeque::from([stand, h(self.0, 0x20)?]);
        todo.extend(alternate);
        let mut states = BTreeMap::new();
        let resolve = |id: u16| -> Result<u16> {
            if (0x8000..0x8024).contains(&id) { h(self.0, 0x18 + 4 * (id & 0x7fff) as usize) } else { Ok(id) }
        };
        while let Some(id) = todo.pop_front() {
            if states.contains_key(&id) || id >= 0x8000 || id == 0 {
                continue;
            }
            let m = self.row(11, id as usize)?;
            if h(m, 68)? != 0 {
                continue;
            }
            let mut state =
                crate::book::State { step: None, attacks: self.links(m)?, next: vec![], end: 0, rest: stand };
            for c in self.cancels(m)? {
                let code = u32_at(c, 0)?;
                let first = h(c, 16)?;
                let last = h(c, 18)?;
                let to = resolve(h(c, 8)?)?;
                let switch = h(c, 20)?;
                if code == 0x8000 {
                    let rest = if switch == 0 { resolve(h(m, 24)?)? } else { to };
                    state.end = if switch == 0 { 30 } else { switch };
                    state.rest = rest;
                    if rest < 0x8000 {
                        todo.push_back(rest)
                    }
                    break;
                }
                if !(matches!(code, 0x8001 | 0x8002) || (1..128).contains(&code))
                    || to >= 0x8000
                    || to == 0
                    || first > last
                    || switch > 255
                {
                    continue;
                }
                // At close range the backdash can select its own command
                // table. Evaluate this before falling back to ordinary walking.
                let q = index(c, 4)?;
                let within = if q == 0 {
                    None
                } else if code == 0x8002 && h(self.row(1, q)?, 0)? == 32 && h(self.row(1, q + 1)?, 0)? == 321 {
                    Some(h(self.row(1, q)?, 2)?)
                } else {
                    continue;
                };
                if h(self.row(11, to as usize)?, 68)? != 0 {
                    continue;
                }
                todo.push_back(to);
                state.next.push(crate::book::DirectionChange { directions: code as u16, first, last, within, to });
            }
            states.insert(id, state);
        }
        Ok(states)
    }
    // A directional hold can extend the wind-up into a later active
    // window. The last tick of the hold is the clip switch point.
    fn charge(&self, m: &[u8]) -> Result<Option<Link>> {
        let active = h(m, 68)?;
        if active == 0 {
            return Ok(None);
        }
        for c in self.cancels(m)? {
            let code = u32_at(c, 0)?;
            if !matches!(code, 16 | 64) || index(c, 4)? != 0 {
                continue;
            }
            let (first, last, switch, to) = (h(c, 16)?, h(c, 18)?, h(c, 20)?, h(c, 8)?);
            if to >= 0x8000 || first == 0 || first >= last || last != switch || switch >= active {
                continue;
            }
            let target = self.row(11, usize::from(to))?;
            if h(target, 68)? > active && self.offensive(target)? {
                return Ok(Some(Link { buttons: 0, directions: code as u16, first, last, switch, to }));
            }
        }
        Ok(None)
    }
    // In Hwoarang's command table 0x3ee means every direction
    // except back. Unlike an automatic chain this checks the pad at
    // the switch, even when the kick missed. The dash loop then
    // alternates a clock-preserving edge (parameter 32) and a restart.
    fn stance_steps(&self, m: &[u8]) -> Result<Vec<crate::book::StanceStep>> {
        let name = self.name(m)?;
        if !name.starts_with("Hw_") {
            return Ok(vec![]);
        }
        let mut out = Vec::new();
        for c in self.cancels(m)? {
            let code = u32_at(c, 0)?;
            let to = h(c, 8)?;
            if !matches!(code, 0x3ee | 16 | 32 | 64) || to >= 0x8000 {
                continue;
            }
            let target = self.row(11, usize::from(to))?;
            if code != 0x3ee
                && (!(name == "Hw_kakerkE" || name.starts_with("Hw_srpD") || name == "Hw_sr_rk00")
                    || !self.name(target)?.starts_with("Hw_srpD"))
            {
                continue;
            }
            let q = index(c, 4)?;
            let beyond = if q == 0 {
                0
            } else if h(self.row(1, q)?, 0)? == 33 && h(self.row(1, q + 1)?, 0)? == 321 {
                h(self.row(1, q)?, 2)?
            } else {
                continue;
            };
            let (first, last, switch) = (h(c, 16)?, h(c, 18)?, h(c, 20)?);
            if first > last || switch == 0 || switch > last || last > 255 || h(target, 68)? != 0 {
                continue;
            }
            out.push(crate::book::StanceStep {
                input: Link { buttons: 0, directions: code as u16, first, last, switch, to },
                carry: index(c, 12)? == 32 && h(m, 8)? == h(target, 8)?,
                beyond,
            });
        }
        Ok(out)
    }
    // Hwoarang's jumping left kick keeps its clock on contact. Conditions
    // 40 and 41 both select the same landing, while a miss stays on the
    // original motion. Require the pair before treating them alike.
    fn contact_landing(&self, m: &[u8]) -> Result<Option<Link>> {
        if h(m, 68)? == 0 || !self.name(m)?.starts_with("Hw_jplk00F") {
            return Ok(None);
        }
        let mut conditions = BTreeMap::new();
        for c in self.cancels(m)? {
            let to = h(c, 8)?;
            let q = index(c, 4)?;
            if u32_at(c, 0)? != 0 || q == 0 || to >= 0x8000 || h(self.row(11, usize::from(to))?, 68)? != 0 {
                continue;
            }
            let test = h(self.row(1, q)?, 0)?;
            if !matches!(test, 40 | 41) || h(self.row(1, q + 1)?, 0)? != 321 {
                continue;
            }
            let (first, last, switch) = (h(c, 16)?, h(c, 18)?, h(c, 20)?);
            let mask = conditions.entry((to, first, last, switch)).or_insert(0u8);
            *mask |= 1 << (test - 40);
            if *mask == 3 {
                return Ok(Some(Link { buttons: 0, directions: 0, first, last, switch, to }));
            }
        }
        Ok(None)
    }
    // Zero-input cancels can continue a single animation through several
    // hit records, or start another motion without a new button edge.
    fn automatic(&self, id: u16, m: &[u8]) -> Result<Option<Link>> {
        for c in self.cancels(m)? {
            let code = u32_at(c, 0)?;
            if code != 0 || index(c, 4)? != 0 {
                continue;
            }
            let to = h(c, 8)?;
            let (first, last, switch) = (h(c, 16)?, h(c, 18)?, h(c, 20)?);
            // A single unconditional switch tick also links parts of
            // multi-hit moves. The block 7 parameter index varies by fighter.
            if !(first == last && last == switch || matches!(index(c, 12)?, 9 | 13 | 14 | 32 | 33)) {
                continue;
            }
            if to >= 0x8000 || to == id || switch == 0 || first > last || switch < h(m, 68)? || switch > 255 {
                continue;
            }
            let target = self.row(11, usize::from(to))?;
            // The right-stance mid kick also switches into a separate
            // recovery clip after frame 17, including on a miss.
            let stance = h(target, 68)? == 0
                && ((self.name(m)? == "Hw_kakerkE" && h(m, 8)? == h(target, 8)?)
                    || (self.name(m)? == "Hw_sr_midk" && self.name(target)? == "Hw_sr_midkE"));
            if !stance && !self.offensive(target)? {
                continue;
            }
            return Ok(Some(Link { buttons: 0, directions: 0, first, last, switch, to }));
        }
        Ok(None)
    }
    fn reaction(&self, r: &[u8], slot: usize, push: usize) -> Result<Reaction> {
        let n = h(r, slot)?;
        if n == 0 || n >= 0x8000 {
            return Ok(Reaction::default());
        }
        let m = self.row(11, n as usize)?;
        let motion = h(m, 8)?;
        // Terminal state aliases 4..14 lead to face-up/down poses. Several
        // reactions with names starting in "sDw" actually return to standing.
        let end = self.cancels(m)?;
        let terminal = h(end.last().context("reaction without a terminal state")?, 8)?;
        let knockdown = (0x8004..=0x800e).contains(&terminal);
        let p = self.row(3, index(r, push)?)?;
        let mut delta = [0; crate::book::IMPULSE_TICKS];
        ensure!(index(p, 4)? <= delta.len(), "pushback record too long");
        for (i, d) in delta.iter_mut().enumerate().take(index(p, 4)?) {
            *d = h(self.row(4, index(p, 8)?.saturating_add(i))?, 0)? as i16;
        }
        Ok(Reaction {
            motion,
            frames: self.duration(m)?,
            angle: if push < 24 { h(r, 28 + push / 2)? as i16 } else { 0 },
            push: delta,
            slide: (h(p, 0)?, h(p, 2)? as i16),
            knockdown,
            prone: matches!(terminal, 0x8008..=0x800e),
            wall: if self.wall_exits(n)?.is_empty() { 0 } else { n },
        })
    }
    fn requirements(&self, id: usize) -> Result<Vec<(u16, u16)>> {
        let mut out = vec![];
        for r in self.table(1)?.as_chunks::<4>().0.iter().skip(id).take(32) {
            if h(r, 0)? == 321 {
                break;
            }
            out.push((h(r, 0)?, h(r, 2)?));
        }
        Ok(out)
    }
    // Requirement 133 tests the side of the body against the wall and 134
    // only its first contact. 184 holds until the first wall hit of a
    // combo. Codes with the top bit set are commands and always pass.
    fn wall_exits(&self, id: u16) -> Result<Vec<WallExit>> {
        let mut out = vec![];
        for c in self.cancels(self.row(11, usize::from(id))?)? {
            let to = h(c, 8)?;
            if u32_at(c, 0)? != 0 || to >= 0x8000 {
                continue;
            }
            let needs = self.requirements(index(c, 4)?)?;
            let Some(&(_, side)) = needs.iter().find(|(code, _)| matches!(code, 133 | 134)) else { continue };
            if !needs.iter().all(|(code, _)| *code & 0x8000 != 0 || matches!(code, 133 | 134 | 140 | 184)) {
                continue;
            }
            let Some(to) = self.wall_move(to, side as u8)? else { continue };
            let again = !needs.iter().any(|(code, _)| *code == 184);
            out.push(WallExit { first: h(c, 16)?, last: h(c, 18)?, side: side as u8, again, to });
        }
        Ok(out)
    }
    // Paired throws and a few single moves use their own wall clips. Those
    // depend on the partner, so use the common move for that side.
    fn wall_move(&self, id: u16, side: u8) -> Result<Option<u16>> {
        if self.splat(id)?.is_some() {
            return Ok(Some(id));
        }
        let kind = if self.name(self.row(11, usize::from(id))?)?.contains("Gnd") { "Gnd" } else { "Air" };
        let letter = match side {
            FRONT => 'F',
            BACK => 'B',
            LEFT_SIDE => 'L',
            RIGHT_SIDE => 'R',
            _ => return Ok(None),
        };
        let name = format!("wDm_{kind}{letter}_00");
        for (i, m) in self.table(11)?.as_chunks::<76>().0.iter().enumerate() {
            if self.name(m)? == name {
                let id = u16::try_from(i)?;
                return Ok(self.splat(id)?.map(|_| id));
            }
        }
        Ok(None)
    }
    // Timed command 0x8092 sets the clip's speed. 0x8001 means on entry
    // and 0x4000 marks times that count poses of a continued move.
    fn rates(&self, m: &[u8]) -> Result<Vec<(u16, u16)>> {
        let start = index(m, 48)?;
        let mut out = vec![];
        if start == u32::MAX as usize {
            return Ok(out);
        }
        for e in self.table(8)?.as_chunks::<8>().0.iter().skip(start).take(128) {
            let (when, code) = (h(e, 0)?, h(e, 2)?);
            if code == 0 {
                break;
            }
            if code == 0x8092 {
                out.push((if when == 0x8001 { 0 } else { when & 0x3fff }, h(e, 4)?));
            }
        }
        Ok(out)
    }
    fn splat(&self, id: u16) -> Result<Option<Splat>> {
        let m = self.row(11, usize::from(id))?;
        let motion = h(m, 8)?;
        if motion & 0x8000 == 0 {
            return Ok(None);
        }
        let name = self.name(m)?;
        let side =
            ["wDm_Air", "wDm_Gnd", "wDm_Kao", "wDm_KAO"].iter().find_map(|p| name.strip_prefix(p)).map_or(0, |rest| {
                match rest.as_bytes().first() {
                    Some(b'F') => FRONT,
                    Some(b'B') => BACK,
                    Some(b'L') => LEFT_SIDE,
                    Some(b'R') => RIGHT_SIDE,
                    _ => 0,
                }
            });
        let mut last = m;
        let mut speeds = self.rates(m)?;
        let mut cling = None;
        for c in self.cancels(m)? {
            let to = h(c, 8)?;
            if u32_at(c, 0)? != 0 || to >= 0x8000 {
                continue;
            }
            let needs = self.requirements(index(c, 4)?)?;
            let next = self.row(11, usize::from(to))?;
            if needs.iter().any(|(code, _)| matches!(code, 263 | 266)) {
                // Requirements 263 and 266 test for the floor. Command
                // 0x80bd shifts the body on impact. Only an upward shift
                // leaves the feet clear of it.
                let rates = pack(&speeds)?;
                let rise = self.timed(m, 0x80bd)?.map_or(0, |v| v as i16);
                if rise > 0 {
                    // Command 0x80a3 releases the body at pose five.
                    cling = Some(Cling { motion, rates, hold: tick_of(&rates, 5), rise });
                }
                speeds = self.rates(next)?;
                last = next;
                break;
            }
            // Half of a wall slump runs at double speed. The second half
            // continues the same clip at its normal rate.
            if needs.iter().all(|(code, _)| *code == 0) && h(next, 8)? == motion && h(c, 20)? > 0 {
                let seam = h(c, 20)?;
                speeds.retain(|(at, _)| *at < seam);
                speeds.push((seam, 4096));
                speeds.extend(self.rates(next)?.into_iter().filter(|(at, _)| *at > seam));
                last = next;
                break;
            }
        }
        let motion = h(last, 8)?;
        let cancels = self.cancels(last)?;
        let end = cancels.last().context("wall move without an exit")?;
        let (terminal, pose) = (h(end, 8)?, h(end, 20)?);
        if motion & 0x8000 == 0 || pose == 0 || !(0x8001..=0x800e).contains(&terminal) {
            return Ok(None);
        }
        let rates = pack(&speeds)?;
        let mut tech = None;
        for c in &cancels {
            if u32_at(c, 0)? == 0x1003_0000 {
                tech = Some((tick_of(&rates, h(c, 16)?), tick_of(&rates, h(c, 20)?)));
                break;
            }
        }
        Ok(Some(Splat {
            side,
            motion,
            frames: tick_of(&rates, pose),
            rates,
            cling,
            tech,
            fall: terminal >= 0x8004,
            prone: terminal >= 0x8008,
        }))
    }
    fn timed(&self, m: &[u8], code: u16) -> Result<Option<u16>> {
        let start = index(m, 48)?;
        if start == u32::MAX as usize {
            return Ok(None);
        }
        for e in self.table(8)?.as_chunks::<8>().0.iter().skip(start).take(128) {
            match h(e, 2)? {
                0 => break,
                c if c == code => return Ok(Some(h(e, 4)?)),
                _ => {}
            }
        }
        Ok(None)
    }
    // A hit list can begin with conditional (e.g. airborne) records.
    // 321 terminates a requirement list; use the normal standing record.
    fn hit(&self, m: &[u8]) -> Result<&'a [u8]> {
        let start = index(m, 32)?;
        for r in self.table(2)?.as_chunks::<12>().0.iter().skip(start).take(32) {
            let q = index(r, 0)?;
            if q == 0 || h(self.row(1, q)?, 0)? == 321 {
                return Ok(r);
            }
        }
        self.row(2, start)
    }
    // COMMAND LIST: UTF-16 English names in block 18, a list of demo
    // indices in 15, play headers in 16 and run-length PS2 pads in 17.
    fn command_text(&self, row: &[u8], at: usize) -> Result<String> {
        let units: Vec<_> = self
            .pool(index(row, at)?)?
            .as_chunks::<2>()
            .0
            .iter()
            .take(512)
            .map(|s| u16::from_le_bytes(*s))
            .take_while(|&u| u != 0)
            .collect();
        Ok(String::from_utf16_lossy(&units))
    }
    fn prerequisites(&self, row: &[u8]) -> Result<Vec<u16>> {
        let mut next = h(row, 32)?;
        let mut chain = vec![];
        if next != u16::MAX {
            for _ in 0..32 {
                let entry = h(self.row(15, usize::from(next))?, 0)?;
                if entry == 0 {
                    return Ok(chain);
                }
                chain.push(entry);
                next = next.checked_add(1).context("command chain overflow")?;
            }
            anyhow::bail!("unterminated command chain");
        }
        Ok(chain)
    }
    fn recording(&self, start: usize) -> Result<Recording> {
        let play = self.row(16, h(self.row(15, start)?, 0)? as usize)?;
        let distance = h(play, 2)?;
        let mut pads = vec![];
        let mut cues = vec![];
        for step in self.table(17)?.as_chunks::<4>().0.iter().skip(index(play, 16)?).take(h(play, 14)? as usize) {
            let raw = h(step, 0)?;
            let mut pad = 0;
            for (bit, sdk) in
                [(0x80, 1), (0x10, 2), (0x40, 4), (0x20, 8), (0x1000, 16), (0x4000, 32), (0x8000, 64), (0x2000, 128)]
            {
                if raw & bit != 0 {
                    pad |= sdk;
                }
            }
            if step[2] != 0 {
                pads.push((pad, step[2]));
                cues.push(step[3]);
            }
        }

        Ok(Recording { setup: h(play, 0)?, timing: h(play, 8)?, distance, pads, cues })
    }
    fn commands(&self) -> Result<Vec<Command>> {
        let mut commands = vec![];
        let mut ids = BTreeMap::new();
        for row in self.table(18)?.as_chunks::<44>().0.iter().skip(1) {
            let start = h(row, 28)? as usize;
            if start == 65535 || h(row, 30)? == 0 {
                continue;
            }
            let name = self.command_text(row, 0)?;
            if name.trim().is_empty() {
                continue;
            }
            let count = usize::from(h(row, 30)?);
            ensure!(count <= 16, "too many command recordings");
            let recordings = (start..start + count).map(|i| self.recording(i)).collect::<Result<Vec<_>>>()?;
            let command = Command {
                name,
                notation: self.command_text(row, 8)?,
                prerequisites: self.prerequisites(row)?,
                drill: h(row, 40)?,
                recordings,
            };
            if !command.demo().pads.is_empty() {
                ids.insert(h(row, 42)?, u16::try_from(commands.len())?);
                ensure!(command.drill == 0 || command.defensive().is_some(), "missing defensive recording");
                commands.push(command);
            }
        }
        for c in &mut commands {
            for id in &mut c.prerequisites {
                *id = *ids.get(id).context("unknown prerequisite command")?;
            }
        }
        Ok(commands)
    }
}

fn tick_of(rates: &Rates, pose: u16) -> u16 {
    (0..2000).find(|&t| pose_at(rates, t) >= pose).unwrap_or(2000)
}

fn pack(speeds: &[(u16, u16)]) -> Result<Rates> {
    let mut rates = Rates::default();
    ensure!(speeds.len() <= rates.len(), "too many speed changes in a wall move");
    rates[..speeds.len()].copy_from_slice(speeds);
    Ok(rates)
}

// Numbered variants may end in e.g. _00n. Some _n tracks carry
// an additional variant letter while sharing one _y track.
fn victim_name(name: &str) -> Option<String> {
    if let Some(base) = name.strip_suffix('n') {
        Some(format!("{base}y"))
    } else {
        name.rsplit_once("_n").map(|(base, _)| format!("{base}_y"))
    }
}

struct Source<'a> {
    list: List<'a>,
    own: Bank<'a>,
    common: &'a Bank<'a>,
    slots: Vec<u16>,
    scale: f32,
    bones: Vec<skeleton::Bone>,
}
fn body(world: &[[f32; 16]], root: [f32; 3]) -> Result<Body> {
    ensure!(world.len() >= 21, "missing fighter joints");
    Ok([5, 13, 9, 0, 19, 16, 20, 17].map(|i| {
        let w = world[i];
        [w[12] - root[0], w[13], w[14] - root[2]].map(|v| v.round() as i16)
    }))
}

// What a strike does to the bodies, baked from its animation.
pub(crate) struct Baked {
    pub travel: Vec<[i16; 2]>,
    pub lean: Vec<[i16; 2]>,
    pub contacts: Vec<[i16; 3]>,
    pub body: Vec<Body>,
}

fn turn(rig: &mut [skeleton::Bone], root: [f32; 3], turns: Vec<(usize, ok_tekken5_converter::math::M3)>) {
    rig[0].t = root;
    for (i, r) in turns {
        if let Some(b) = rig.get_mut(i) {
            b.turn = Some(r)
        }
    }
}

pub(crate) fn stance(bones: &[skeleton::Bone], scale: f32, frames: &[motion::Frame]) -> Result<Vec<Body>> {
    let mut rig = bones[..21].to_vec();
    frames
        .iter()
        .map(|frame| {
            let (p, rot) = motion::pose(frame, scale);
            turn(&mut rig, p, rot);
            body(&skeleton::world(&rig), p)
        })
        .collect()
}

// Preserve root travel. Bake the furthest striking joint for each
// active frame relative to the hips, in the fighter's coordinates.
pub(crate) fn bake(
    bones: &[skeleton::Bone],
    scale: f32,
    frames: &[motion::Frame],
    poses: &[u16],
    (first, last): (u16, u16),
    limbs: [u8; 4],
) -> Result<Baked> {
    let mut out = Baked { travel: vec![[0, 0]], lean: vec![[0, 0]], contacts: vec![], body: vec![] };
    let mut previous = None;
    let mut rig = bones[..21].to_vec();
    // Combat ticks start at one. The first tick displays pose zero.
    let duration = if poses.is_empty() { frames.len() } else { poses.len() - 1 };
    for t in 1..=duration {
        let frame = poses.get(t).copied().map(usize::from).unwrap_or(t).saturating_sub(1);
        let (p, rot) = motion::pose(&frames[frame], scale);
        let offset = frames[frame][1];
        out.lean.push([(offset[0] * scale).round() as i16, (-offset[2] * scale).round() as i16]);
        let origin = if p[0].hypot(p[2]) < 250. { [0.; 3] } else { p };
        let prev = previous.replace(p).unwrap_or(origin);
        out.travel.push([(p[0] - prev[0]).round() as i16, (p[2] - prev[2]).round() as i16]);
        if t > usize::from(last) + 4 && first != 0 {
            continue;
        }
        turn(&mut rig, p, rot);
        let world = skeleton::world(&rig);
        out.body.push(body(&world, p)?);
        if first == 0 || !(first.saturating_sub(1)..=last).contains(&(t as u16)) {
            continue;
        }
        let mut best = [0.; 3];
        for bone in limbs.into_iter().filter(|&b| b != 0) {
            let b = match bone {
                5..=12 => bone + 2,
                13..=16 => bone + 1,
                // The head, which only the fighters of another disc name.
                0xff => 6,
                _ => bone,
            };
            if let Some(w) = world.get(b as usize) {
                let xyz = [w[12] - p[0], w[13], w[14] - p[2]];
                if xyz[2] > best[2] {
                    best = xyz
                }
            }
        }
        let point = best.map(|x| x.round() as i16);
        if first == 1 && t == 1 {
            out.contacts.push(point);
        }
        out.contacts.push(point);
    }
    Ok(out)
}

// The neutral face-up wake-up switches clips without restarting
// the frame counter. Keep the displacement across the seam.
pub(crate) fn rise(common: &Bank, scale: f32) -> Result<Vec<[i16; 2]>> {
    let mut rise = Vec::new();
    let mut previous = [0.; 3];
    for (slot, range) in [(0x173, 0..10), (0x174, 10..30)] {
        let clip = common.decode(common.offsets[slot])?;
        for f in clip.get(range).context("short get-up clip")? {
            let (pos, _) = motion::pose(f, scale);
            rise.push([(pos[0] - previous[0]).round() as i16, (pos[2] - previous[2]).round() as i16]);
            previous = pos;
        }
    }
    Ok(rise)
}

// WALL is set for a clip that starts at a wall, and tells if it falls.
pub(crate) fn receive(
    bones: &[skeleton::Bone],
    scale: f32,
    frames: &[motion::Frame],
    wall: Option<bool>,
) -> Result<crate::book::Receiver> {
    let start = motion::pose(frames.first().context("empty reaction")?, scale).0;
    // Model::place strips horizontal root travel. Preserve it
    // for the simulation even when the shared bank draws the pose.
    let end = motion::pose(frames.last().context("empty reaction")?, scale).0;
    let mut previous = None;
    let mut travel = Vec::with_capacity(frames.len());
    let mut shapes = vec![];
    let mut heights = Vec::with_capacity(frames.len());
    let mut rig = bones[..21].to_vec();
    let mut peak = 0_f32;
    let mut lift = None;
    for (tick, frame) in frames.iter().enumerate() {
        let (pos, turns) = motion::pose(frame, scale);
        heights.push(pos[1].round() as i16);
        if tick < 4 {
            turn(&mut rig, pos, turns);
            shapes.push(body(&skeleton::world(&rig), pos)?);
        }
        // The first pose of a flinch is displaced relative to
        // the impact origin. Apply it on the same tick as the
        // first impulse. Large lateral steps keep their own base.
        // A wall clip starts with the body already in contact.
        let origin = if wall.is_some() {
            start
        } else {
            [
                if end[0].abs() < start[0].abs() { 0. } else { start[0] },
                0.,
                if end[2].abs() < start[2].abs() { 0. } else { start[2].max(0.) },
            ]
        };
        let prev = previous.replace(pos).unwrap_or(origin);
        travel.push([(pos[0] - prev[0]).round() as i16, (pos[2] - prev[2]).round() as i16]);
        // Root heights above a standing hip signal a launcher.
        // Ignore the small rebound already on the floor.
        let height = pos[1] / scale;
        peak = peak.max(height);
        if (peak > 1250. || wall == Some(true)) && height >= 500. {
            lift = Some(tick as u16);
        }
    }
    Ok(crate::book::Receiver { body: shapes, frames: vec![], travel, lift, heights })
}

impl Source<'_> {
    fn motion(&self, m: &[u8]) -> Result<u16> {
        let id = h(m, 8)?;
        if id & 0x8000 != 0 {
            ensure!((id & 0x7fff) < self.common.offsets.len() as u16, "bad shared motion");
            Ok(id)
        } else {
            self.slots.get((id & 0x3fff) as usize).copied().context("missing motion slot")
        }
    }
    fn stance_body(&self, m: &[u8]) -> Result<Vec<Body>> {
        let slot = self.motion(m)?;
        let bank = if slot & 0x8000 != 0 { self.common } else { &self.own };
        let frames = bank.decode(bank.offsets[(slot & 0x7fff) as usize])?;
        stance(&self.bones, self.scale, &frames)
    }
    // 0x8092 changes the animation clock in units of 1/4096 of a frame.
    // Bake the clock once so pad windows, movement and drawing agree.
    fn clock(&self, m: &[u8], count: usize) -> Result<Vec<u16>> {
        let start = index(m, 48)?;
        if start == u32::MAX as usize {
            return Ok(Vec::new());
        }
        let mut changes = Vec::new();
        for command in self.list.table(8)?.as_chunks::<8>().0.iter().skip(start).take(128) {
            let when = h(command, 0)?;
            if when == 0 {
                break;
            }
            if h(command, 2)? != 0x8092 {
                continue;
            }
            let rate = u32_at(command, 4)?;
            ensure!((256..=16384).contains(&rate), "bad attack playback rate");
            // Two PCSX2 recordings show the spin begins after the full
            // 13-tick cancel. Its first three frames run at normal speed.
            let at = if when == 10 && self.list.name(m)? == "Jz_rp_2_rk" {
                3
            } else if when == 0x8001 {
                0
            } else {
                when
            };
            changes.push((at, rate));
        }
        if changes.is_empty() {
            return Ok(Vec::new());
        }
        let mut poses = vec![0];
        let mut frame = 0_u32;
        let mut rate = 4096;
        let mut changes = changes.into_iter().peekable();
        while (frame >> 12) < count as u32 {
            while let Some(&(_, r)) = changes.peek().filter(|(at, _)| u32::from(*at) <= frame >> 12) {
                rate = r;
                changes.next();
            }
            frame += rate;
            poses.push((frame >> 12).min(count as u32) as u16);
            ensure!(poses.len() < 20000, "attack playback too long");
        }
        Ok(poses)
    }
    fn strike(&self, id: u16) -> Result<Strike> {
        let l = &self.list;
        let m = l.row(11, id as usize)?;
        let motion = self.motion(m)?;
        let bank = if motion & 0x8000 != 0 { self.common } else { &self.own };
        let frames = bank.decode(bank.offsets[(motion & 0x7fff) as usize])?;
        let first = h(m, 68)?;
        let last = h(m, 70)?.max(first);
        ensure!(last < 20000, "invalid active frame");
        let end = l.duration(m)?;
        let end = if end == 0 || end > 600 { frames.len() as u16 } else { end }.max(last + 1);
        let hit = l.hit(m)?;
        let reaction = l.row(0, index(hit, 8)?)?;
        let level = m[17] & 7;
        let guard = if level == 1 { 74 } else { 72 };
        let poses = self.clock(m, frames.len())?;
        let tick = |n: u16| {
            if poses.is_empty() || n == 0 || usize::from(n) > frames.len() {
                n
            } else {
                poses.partition_point(|&v| v < n) as u16
            }
        };
        let (first, last, end) = (tick(first), tick(last), tick(end));
        let Baked { travel, lean, contacts, body: body_frames } =
            bake(&self.bones, self.scale, &frames, &poses, (first, last), m[64..68].try_into()?)?;
        // Requirement 32 gives the clean-hit range in millimetres.
        // Only use a standalone distance test and its own damage record.
        let conditional = l.row(2, index(m, 32)?)?;
        let q = index(conditional, 0)?;
        let clean = if q != 0
            && h(l.row(1, q)?, 0)? == 32
            && h(l.row(1, q + 1)?, 0)? == 321
            && let Ok(damage) = u8::try_from(index(conditional, 4)?)
            && damage > 0
        {
            let alt = l.row(0, index(conditional, 8)?)?;
            Some(crate::book::CleanHit { distance: h(l.row(1, q)?, 2)?, damage, hit: l.reaction(alt, 52, 0)? })
        } else {
            None
        };
        // Requirement 280 selects the airborne receiving motion. Other
        // conditions can use the same move and must not override it.
        let airborne = if q != 0 && h(l.row(1, q)?, 0)? == 280 && h(l.row(1, q + 1)?, 0)? == 321 {
            let alt = l.row(0, index(conditional, 8)?)?;
            Some(l.reaction(alt, 52, 0)?).filter(|r| r.motion != 0)
        } else {
            None
        };
        let remap = |l: &mut Link| {
            l.first = tick(l.first);
            l.last = tick(l.last);
            l.switch = tick(l.switch);
        };
        let mut links = l.links(m)?;
        links.iter_mut().for_each(remap);
        let mut charge = l.charge(m)?;
        if let Some(link) = &mut charge {
            remap(link);
        }
        let mut steps = l.stance_steps(m)?;
        for step in &mut steps {
            remap(&mut step.input);
        }
        let mut on_contact = l.contact_landing(m)?;
        if let Some(link) = &mut on_contact {
            remap(link);
        }
        let mut automatic = l.automatic(id, m)?;
        if let Some(link) = &mut automatic {
            remap(link);
        }
        let mut parries = l.parries(m)?;
        for parry in &mut parries {
            parry.first = tick(parry.first);
            parry.last = tick(parry.last);
        }
        let mut cues = Vec::new();
        let mut contact_sound = None;
        for code in l.move_sounds(m)? {
            match code {
                0x601e | 0x601f => contact_sound = Some(code as u8),
                _ => {
                    if let Some(cue) = sound(code) {
                        cues.push((0, cue));
                    }
                }
            }
        }
        for (at, cue) in l.timed_sounds(m)? {
            cues.push((tick(at), cue));
        }
        Ok(Strike {
            flight: 0,
            cues,
            contact_sound,
            lean,
            // Bits 8..11 mask the two knees and two ankles, in body order.
            // Jz_new_com1 and its hit-confirm branch set 0x0a00.
            disabled: (m[73] & 15) << 4,
            poses,
            body: body_frames,
            clean,
            airborne,
            // The long combo continuations carry this flag even on
            // preparation frames. Ordinary cancellable strings do not.
            extended_string: m[62] & 0x10 != 0,
            limbs: m[64..68].try_into()?,
            parries,
            motion,
            first,
            last,
            end,
            level,
            damage: u8::try_from(index(hit, 4)?).unwrap_or(0),
            links,
            charge,
            on_contact,
            steps,
            automatic: if let Some(to) = l.preparation(m)? {
                let switch = end.saturating_sub(1);
                Some(Link { buttons: 0, directions: 0, first: switch, last: switch, switch, to })
            } else {
                automatic
            },
            travel,
            contacts,
            hit: l.reaction(reaction, 52, 0)?,
            counter: l.reaction(reaction, 56, 16)?,
            guard: l.reaction(reaction, guard, 24)?,
            crouch_hit: l.reaction(reaction, 54, 0)?,
            crouch_counter: l.reaction(reaction, 58, 16)?,
            crouch_guard: l.reaction(reaction, 74, 24)?,
            grounded: [l.reaction(reaction, 76, 20)?, l.reaction(reaction, 78, 20)?],
        })
    }
    // 0x8007 and up refer to timed input strings in blocks 13/14. Read
    // strings consisting of directional changes and a final button edge.
    fn sequence(&self, entry: &[u8]) -> Result<Option<Sequence>> {
        let l = &self.list;
        let mut code = u32_at(entry, 0)?;
        let mut prefix = vec![];
        let mut ticks = 0;
        if (0x8007..0x9000).contains(&code) {
            let header = l.row(13, (code - 0x8007) as usize)?;
            ticks = h(header, 0)?;
            let n = usize::from(h(header, 2)?);
            if ticks == 0 || !(2..=8).contains(&n) {
                return Ok(None);
            }
            let start = index(header, 4)?;
            for i in 0..n {
                code = u32_at(l.row(14, start.saturating_add(i))?, 0)?;
                if i + 1 < n {
                    if code >> 16 != 0x4000 || code & 0xffff > 0x3ff {
                        return Ok(None);
                    }
                    prefix.push(code as u16);
                }
            }
        }
        let buttons = (code >> 16) as u16 & 15;
        let directions = code as u16;
        if code >> 20 != 0x200 || buttons == 0 || directions > 0x3ff {
            return Ok(None);
        }
        let input = Link {
            buttons,
            directions,
            first: h(entry, 16)?,
            last: h(entry, 18)?,
            switch: h(entry, 20)?,
            to: h(entry, 8)?,
        };
        Ok(Some(Sequence { states: vec![], prefix, ticks, input }))
    }
    fn throw(&self, grab: &[u8], command: Sequence, approach: u16) -> Result<Option<Throw>> {
        let l = &self.list;
        let name = l.name(grab)?;
        let escape = match command.input.buttons {
            5 => 1,
            10 => 2,
            _ if name.contains("B0") => 1,
            _ if name.contains("B1") => 2,
            _ => 3,
        };
        for c in l.cancels(grab)? {
            // Predicates 2 through 5 are front, rear, left and right. The _y track
            // faces back toward _n. Both use a single coordinate system.
            let condition = l.row(1, index(c, 4)?)?;
            if u32_at(c, 0)? != 0 || h(condition, 0)? != approach {
                continue;
            }
            let id = index(c, 8)?;
            let m = l.row(11, id)?;
            let name = l.name(m)?;
            let Some(pair) = victim_name(name) else { continue };
            let Some(v) = l
                .table(11)?
                .as_chunks::<76>()
                .0
                .iter()
                .skip(id + 1)
                .take(6)
                .find(|r| l.name(*r).ok() == Some(pair.as_str()))
            else {
                continue;
            };
            let attacker = self.motion(m)?;
            let decode = |slot: u16| {
                let bank = if slot & 0x8000 != 0 { self.common } else { &self.own };
                bank.decode(bank.offsets[(slot & 0x7fff) as usize])
            };
            let body = decode(attacker)?;
            let victim = decode(self.motion(v)?)?;
            let ground = |f: &motion::Frame| {
                let (p, _) = motion::pose(f, self.scale);
                [p[0].round() as i16, p[2].round() as i16]
            };
            let path: Vec<_> = body.iter().zip(&victim).map(|(a, b)| [ground(a), ground(b)]).collect();
            ensure!(!path.is_empty(), "empty throw");
            let base = u8::try_from(index(l.hit(m)?, 4)?).unwrap_or(0);
            let mut hits = vec![];
            // Basic throws often carry damage on the attacking track.
            // Rear grabs and some special throws use the receiving track.
            for (track, opcode) in [(m, 0x803b), (v, 0x803c)] {
                for cmd in l.table(8)?.as_chunks::<8>().0.iter().skip(index(track, 48)?) {
                    let frame = h(cmd, 0)?;
                    if frame == 0 {
                        break;
                    }
                    if h(cmd, 2)? == opcode && usize::from(frame) < path.len() {
                        let d = if h(cmd, 4)? == 0 { base } else { cmd[4] };
                        if d > 0 {
                            hits.push((frame, d));
                        }
                    }
                }
                if !hits.is_empty() {
                    break;
                }
            }
            if hits.is_empty() {
                hits.push(((path.len() * 2 / 3) as u16, if base == 0 { 35 } else { base }));
            }
            // COM 0x8153 selects the shared throw camera. Read it
            // independently of damage, which may live on the other actor.
            let mut camera = None;
            for row in l.table(8)?.as_chunks::<8>().0.iter().skip(index(m, 48)?) {
                if h(row, 0)? == 0 {
                    break;
                }
                if h(row, 2)? == 0x8153 {
                    camera = Some(h(row, 4)?);
                    break;
                }
            }
            let slot = self.motion(grab)?;
            let mut previous = None;
            let travel = decode(slot)?
                .iter()
                .map(|f| {
                    let p = ground(f);
                    let prev = previous.replace(p).unwrap_or(p);
                    [p[0].saturating_sub(prev[0]), p[1].saturating_sub(prev[1])]
                })
                .collect();
            return Ok(Some(Throw {
                command,
                escape,
                grab: slot,
                range: h(condition, 2)?,
                travel,
                end: l.duration(grab)?.min(600).max(h(grab, 70)?.saturating_add(1)),
                first: h(grab, 68)?,
                last: h(grab, 70)?,
                attacker,
                camera,
                victim,
                path,
                hits,
            }));
        }
        Ok(None)
    }
    // The entrance and victory COM entries refer to the same animation
    // slots as the attack table. Block 8 contains the timed events.
    fn scenes(&self, files: &dyn Vfs, fighter: u32) -> Result<serde_json::Value> {
        use serde_json::json;
        let mut intros = vec![];
        let mut victories = vec![];
        let mut round = None;
        let mut fall = None;
        let mut loss = None;
        let mut defeated = None;
        let l = &self.list;
        let moves = l.table(11)?.as_chunks::<76>().0;
        // The losing actor's motion belongs to the winner's bank. Match
        // by full COM name, independent of table order or GLB aliases.
        let mut partners = BTreeMap::new();
        for m in moves {
            if let Some(base) = l.name(m)?.strip_suffix("_y")
                && base.contains("_Win_")
            {
                partners.insert(base, m);
            }
        }
        for m in moves {
            let name = l.name(m)?;
            if name.ends_with("_Win_Round") {
                round = Some(self.motion(m)?);
                continue;
            }
            // Prefer the common seated pose when available. Eddy
            // and Christie only have their own numbered pair.
            if name.ends_with("_Cnt_1") {
                let slot = self.motion(m)?;
                let bank = if slot & 0x8000 != 0 { self.common } else { &self.own };
                let frames = bank.decode(bank.offsets[usize::from(slot & 0x7fff)])?.len();
                fall = Some((slot, frames));
                continue;
            }
            if name.ends_with("_Cnt_1E") {
                loss = Some(self.motion(m)?);
                continue;
            }
            if name.ends_with("_Rnd_Lose1") && defeated.is_none() {
                defeated = Some(self.motion(m)?);
                continue;
            }
            let target = if name.rsplit_once("_Start_").is_some_and(|(_, s)| s.len() == 1) {
                &mut intros
            } else if name.rsplit_once("_Win_").is_some_and(|(_, s)| s.len() == 1) {
                &mut victories
            } else {
                continue;
            };
            let slot = self.motion(m)?;
            let bank = if slot & 0x8000 != 0 { self.common } else { &self.own };
            let frames = bank.decode(bank.offsets[usize::from(slot & 0x7fff)])?.len();
            let tracks = l.scene_tracks(m)?;
            let mut subtitles = vec![];
            let mut voice = vec![];
            let mut current = None;
            for row in l.table(8)?.as_chunks::<8>().0.iter().skip(index(m, 48)?) {
                let at = h(row, 0)? & 0x7fff;
                let value = h(row, 4)?;
                match h(row, 2)? {
                    0 => break,
                    0x8152 => voice.push((at, value & 255)),
                    0x80d8 => current = Some((at, value)),
                    0x80d9 => {
                        if let Some((start, id)) = current.take() {
                            subtitles.push((start, at, id))
                        }
                    }
                    _ => {}
                }
            }
            let cues = l.timed_sounds(m)?;
            let mut clip =
                json!({"slot":slot,"frames":frames,"voice":voice,"cues":cues,"text":subtitles,"tracks":tracks});
            if let Some(&other) = partners.get(name) {
                let id = self.motion(other)?;
                let bank = if id & 0x8000 != 0 { self.common } else { &self.own };
                let body = bank.decode(bank.offsets[usize::from(id & 0x7fff)])?;
                ensure!(body.len() == frames && frames > 0, "mismatched partner motion for {name}");
                let file = format!("t5/victory/{fighter:02}_{slot:04}.t5");
                let mut payload = b"T5VP".to_vec();
                payload.extend(postcard::to_allocvec(&body)?);
                files.write(&file, &payload)?;
                clip["partner"] = json!({"slot":h(other,8)?, "file":file, "tracks":l.scene_tracks(other)?});
            }
            target.push(clip);
        }
        Ok(json!({"intro":intros,"victory":victories,"round":round,"fall":fall,"loss":loss,"defeated":defeated}))
    }

    fn build(&self, model: &[&[u8]]) -> Result<Book> {
        let l = &self.list;
        let pose = |offset| l.row(11, index(l.0, offset)?);
        let stand = pose(0x1c)?;
        let cancels = l.cancels(stand)?;
        let movement = |code: u32| -> Result<u16> {
            let c = cancels.iter().rev().find(|c| u32_at(c, 0).ok() == Some(code)).context("missing movement")?;
            self.motion(l.row(11, index(c, 8)?)?)
        };
        let special = |suffix: &str| -> Result<u16> {
            for m in l.table(11)?.as_chunks::<76>().0.iter().rev() {
                if l.name(m)?.ends_with(suffix) {
                    return self.motion(m);
                }
            }
            self.motion(stand)
        };
        let openers = l.links(stand)?;
        // This stance is entered by an attack or a stance switch. It is
        // not reachable by walking the normal directional graph alone.
        let other = l.table(11)?.as_chunks::<76>().0.iter().position(|m| l.name(m).ok() == Some("Hw_sKAMR00_"));
        let other = other.map(u16::try_from).transpose()?;
        let mut states = l.footwork(other)?;
        // The command graph can move the player before an attack starts.
        // The first sample is already displaced from the starting pose.
        for (&id, state) in &mut states {
            let m = l.row(11, usize::from(id))?;
            let name = l.name(m)?;
            if !["_shoryu01", "_shoryu02", "_shoryuLw", "_shoryuRw"].iter().any(|suffix| name.ends_with(suffix)) {
                continue;
            }
            let slot = self.motion(m)?;
            let bank = if slot & 0x8000 != 0 { self.common } else { &self.own };
            let poses = bank.decode(bank.offsets[(slot & 0x7fff) as usize])?;
            let mut prev = 0.;
            let travel = poses
                .iter()
                .map(|f| {
                    let z = motion::pose(f, self.scale).0[2];
                    let step = (prev - z).round() as i16;
                    prev = z;
                    step
                })
                .collect();
            state.step = Some(crate::book::StepMotion { slot, travel });
        }
        let mut todo: VecDeque<_> = states.values().flat_map(|s| s.attacks.iter().map(|l| l.to)).collect();
        todo.extend(openers.iter().map(|l| l.to));
        let mut techniques = vec![];
        let mut throws = vec![];
        // A timed command can belong to a walking or crouching state.
        // Preserve those restrictions while sharing the paired motion data.
        let mut entries = BTreeMap::new();
        let mut sequences: Vec<Sequence> = Vec::new();
        let base = h(l.0, 0x1c)?;
        for state in std::iter::once(base).chain(states.keys().copied().filter(|&k| k != base)) {
            for c in l.cancels(l.row(11, usize::from(state))?)? {
                let code = u32_at(c, 0)?;
                if (state != base && !(0x8007..0x9000).contains(&code)) || index(c, 4)? != 0 || h(c, 8)? >= 0x8000 {
                    continue;
                }
                let Some(command) = self.sequence(c)? else { continue };
                let key = (code, command.input.to);
                let i = *entries.entry(key).or_insert_with(|| {
                    sequences.push(command);
                    sequences.len() - 1
                });
                let allowed = &mut sequences[i].states;
                if allowed.last() != Some(&state) {
                    allowed.push(state);
                }
            }
        }
        for mut command in sequences {
            if command.states.first() == Some(&base) {
                command.states.clear();
            }
            let id = command.input.to;
            let m = l.row(11, usize::from(id))?;
            if h(m, 68)? == 0 {
                continue;
            }
            if index(l.row(2, index(m, 32)?)?, 4)? > 255 {
                if let Some(t) = self.throw(m, command, 2)? {
                    throws.push(t)
                }
            } else if !command.prefix.is_empty() {
                todo.push_back(id);
                techniques.push(command);
            }
        }
        // Test the most specific input before the catch-all front grab.
        throws.sort_by_key(|t| std::cmp::Reverse((t.command.prefix.len(), t.command.input.directions != 0)));
        // Both standard throw buttons share the side and rear pairs.
        // Attach those once, after front grabs so ordinary input continues
        // to pick the correct starting animation.
        let mut positional = [None; 3];
        if let Some(front) = throws
            .iter()
            .find(|t| t.command.input.directions == 0 && t.command.input.buttons == 5 && t.command.prefix.is_empty())
        {
            let command = front.command.clone();
            let grab = l.row(11, usize::from(command.input.to))?;
            for (slot, approach) in positional.iter_mut().zip(3..=5) {
                if let Some(t) = self.throw(grab, command.clone(), approach)? {
                    *slot = Some(throws.len());
                    throws.push(t);
                }
            }
        }
        let mut strikes = BTreeMap::new();
        while let Some(id) = todo.pop_front() {
            if strikes.contains_key(&id) {
                continue;
            }
            let strike = self.strike(id).with_context(|| format!("strike {id}"))?;
            todo.extend(strike.links.iter().map(|l| l.to));
            todo.extend(strike.steps.iter().map(|step| step.input.to));
            todo.extend(strike.parries.iter().map(|p| p.to));
            for link in [strike.automatic, strike.charge, strike.on_contact].into_iter().flatten() {
                todo.push_back(link.to);
            }
            strikes.insert(id, strike);
        }
        ensure!(!strikes.is_empty(), "no strikes");
        let alternate = if let Some(state) = other {
            let idle = l.row(11, usize::from(state))?;
            let graph = states.get(&state).context("missing alternate stance")?;
            let walk = |direction| -> Result<_> {
                let link = graph.next.iter().find(|c| c.directions == direction).context("missing stance walk")?;
                Ok((link.to, self.motion(l.row(11, usize::from(link.to))?)?))
            };
            let mut after = Vec::new();
            for &id in strikes.keys() {
                let m = l.row(11, usize::from(id))?;
                let cancels = l.cancels(m)?;
                let end = cancels.last().context("missing stance exit")?;
                if h(end, 8)? == state {
                    after.push(id);
                }
            }
            Some(crate::book::Stance {
                state,
                stand: self.motion(idle)?,
                body: self.stance_body(idle)?,
                walk: [walk(64)?, walk(16)?],
                after,
                lies: false,
            })
        } else {
            None
        };
        let mut wanted = Vec::new();
        let mut exits = BTreeMap::new();
        let mut splats = BTreeMap::new();
        let mut tumble = 0;
        for (i, m) in l.table(11)?.as_chunks::<76>().0.iter().enumerate() {
            let id = u16::try_from(i)?;
            if h(m, 8)? == 0x8140 && !l.wall_exits(id)?.is_empty() {
                tumble = id;
                break;
            }
        }
        for attack in strikes.values() {
            for r in [
                attack.hit,
                attack.guard,
                attack.counter,
                attack.crouch_hit,
                attack.crouch_counter,
                attack.crouch_guard,
            ]
            .into_iter()
            .chain(attack.grounded)
            .chain(attack.airborne)
            .chain(attack.clean.map(|c| c.hit))
            {
                wanted.push((r.motion, None));
                for wall in [r.wall, tumble] {
                    if wall == 0 || exits.contains_key(&wall) {
                        continue;
                    }
                    let list = l.wall_exits(wall)?;
                    for exit in &list {
                        let splat = l.splat(exit.to)?.context("missing wall move")?;
                        wanted.push((splat.motion, Some(splat)));
                        splats.insert(exit.to, splat);
                    }
                    exits.insert(wall, list);
                }
            }
        }
        let mut reactions = BTreeMap::new();
        {
            for (id, wall) in wanted {
                let shared = id & 0x8000 != 0;
                if id & 0xc000 == 0 || reactions.contains_key(&id) {
                    continue;
                }
                let (bank, slot) = if shared { (self.common, id & 0x7fff) } else { (&self.own, id & 0x3fff) };
                let off = bank.offsets.get(usize::from(slot)).context("invalid reaction index")?;
                let mut frames = bank.decode(*off)?;
                // Wall moves change speed. Bake their clock into the path.
                if let Some(splat) = wall {
                    frames = (1..=splat.frames)
                        .map(|t| usize::from(pose_at(&splat.rates, t)).clamp(1, frames.len()) - 1)
                        .map(|i| frames[i])
                        .collect();
                }
                let mut clip = receive(&self.bones, self.scale, &frames, wall.map(|s| s.fall))?;
                if !shared {
                    clip.frames = frames;
                }
                reactions.insert(id, clip);
            }
        }
        let rise = rise(self.common, self.scale)?;
        Ok(Book {
            rise,
            skeleton: model[3].to_vec(),
            helpers: helpers::params(model[8])?,
            stand: self.motion(stand)?,
            standing_body: self.stance_body(stand)?,
            alternate,
            crouching_body: self.stance_body(pose(0x20)?)?,
            crouch: self.motion(pose(0x20)?)?,
            walk: [movement(0x40)?, movement(0x10)?],
            dash: [movement(0x8001)?, movement(0x8002)?],
            win: special("_Win_A")?,
            intro: special("_Start_A")?,
            reactions,
            exits,
            splats,
            tumble,
            throws,
            positional,
            techniques,
            base: h(l.0, 0x1c)?,
            states,
            openers,
            strikes,
            commands: l.commands()?,
        })
    }
}

fn fighter(disc: &Disc, common: &Bank, n: u32, files: &dyn Vfs) -> Result<(Book, serde_json::Value)> {
    let id = 230 + 11 * n;
    let data = lz::unpack(&file(disc, id)?)?;
    ensure!(data.get(4..8) == Some(b"COM\0"), "invalid move list");
    let body = file(disc, id + 1)?;
    let banks = sections(&body)?;
    let own = Bank::parse(banks.first().context("no body motions")?)?;
    let mut first = BTreeMap::new();
    let slots = own.offsets.iter().enumerate().map(|(i, &offset)| *first.entry(offset).or_insert(i as u16)).collect();
    let chr = file(disc, id + 10)?;
    let model = sections(&chr)?;
    ensure!(model.len() > 8, "short model");
    let bones = skeleton::parse(model[3])?;
    ensure!(!bones.is_empty(), "empty skeleton");
    let source = Source { list: List(&data), own, common, slots, scale: skeleton::scale(model[3])?, bones };
    let mut scenes = source.scenes(files, n)?;
    let file = format!("t5/acting/{n:02}.t5");
    write_acting(files, &file, &banks)?;
    scenes["acting"] = serde_json::json!({"file":file});
    Ok((source.build(&model)?, scenes))
}

// MHO 0.005, section 15. Strip out horizontal ground and overhead
// geometry. Section 16 is a repeated test enclosure, also used as a
// placeholder for the open field in Moonlit Wilderness.
fn walls(data: &[u8]) -> Result<Vec<Wall>> {
    ensure!(data.starts_with(b"MHO"), "missing MHO");
    let mut out = vec![];
    let mut pos = index(data, 0x68)?;
    for _ in 0..index(data, 0x64)? {
        let count = index(data, pos)?;
        pos += 16;
        for _ in 0..count {
            let q = data.get(pos..).and_then(|d| d.get(..80)).context("truncated wall")?;
            pos += 80;
            let mut v = [0.; 20];
            for (i, x) in v.iter_mut().enumerate() {
                *x = f32::from_bits(u32_at(q, 4 * i)?)
            }
            if v[17].abs() > 0.1 || (0..4).all(|i| v[4 * i + 1] < 400.) || (0..4).all(|i| v[4 * i + 1] > 600.) {
                continue;
            }
            let a = [v[0], v[2]];
            let mut b = a;
            for k in [4, 8, 12] {
                if (v[k] - a[0]).abs() + (v[k + 2] - a[1]).abs() > (b[0] - a[0]).abs() + (b[1] - a[1]).abs() {
                    b = [v[k], v[k + 2]];
                }
            }
            if a != b && v[16] * a[0] + v[18] * a[1] < -4000. {
                out.push(Wall { a: a.map(|x| x * 0.001), b: b.map(|x| x * 0.001), normal: [v[16], v[18]] });
            }
        }
    }
    Ok(out)
}

/// The motions all fighters share.
pub fn common(disc: &Disc) -> Result<Vec<u8>> {
    file(disc, 18)
}

pub fn add(
    disc: &Disc,
    files: &dyn Vfs,
    locked: bool,
    mut arcade: serde_json::Value,
    // Without it the fighters are for another pak, which loads them singly.
    within: Option<serde_json::Value>,
    (levels, force): (Vec<crate::arenas4::Level>, serde_json::Value),
    guests: (Option<&dyn Vfs>, Option<&dyn Vfs>),
) -> Result<()> {
    let bytes = common(disc)?;
    let common = Bank::parse(&bytes)?;
    let mut fighters = vec![];
    let mut scenes = vec![];
    for (name, range) in FIGHTERS {
        let (book, actor) = fighter(disc, &common, range.start, files).with_context(|| format!("reading {name}"))?;
        fighters.push(book);
        scenes.push(actor);
    }
    let mut arenas = vec![];
    let mut props = vec![];
    for i in 0..arena::ARENAS {
        let stage = file(disc, 1113 + i * 4)?;
        let s = sections(&stage)?;
        let wall = s.get(15).context("no collision section")?;
        arenas.push(if s.get(16) == Some(wall) { vec![] } else { walls(wall)? });
        let glb = files.read(&format!("t5/arenas/{i:02}.glb"))?;
        props.push(crate::props::read(i as usize, &glb).with_context(|| format!("reading props of arena {i}"))?);
    }
    if within.is_none() {
        for (n, book) in fighters.drain(..).enumerate() {
            files.write(&format!("t5/books/{n:02}.t5"), &postcard::to_allocvec(&book)?)?;
        }
    }
    let mut index: serde_json::Value = serde_json::from_slice(&files.read("manifest.json")?)?;
    let stages = index["stages"].as_array_mut().context("no arena list")?;
    ensure!(stages.len() == arenas.len(), "arena list and walls differ");
    let mut solid = vec![vec![]; arenas.len()];
    for level in levels {
        stages.push(level.entry);
        arenas.push(level.ring);
        solid.push(level.solid);
        props.push(level.props);
    }
    crate::cloth::add(disc, &mut index)?;
    if let Some(from) = guests.0 {
        let like = fighters.first().context("no fighters")?;
        let mut books = crate::guests::add(from, files, &common, like, &mut index)?;
        fighters.append(&mut books);
    }
    if let Some(from) = guests.1 {
        let like = fighters.first().context("no fighters")?;
        let mut books = crate::guests::visitors(from, files, &common, like, &mut index)?;
        fighters.append(&mut books);
    }
    let combat = Combat { fighters, arenas, solid, props, common: bytes };
    files.write("t5/combat.t5", &postcard::to_allocvec(&combat)?)?;
    arcade["scenes"] = serde_json::json!(scenes);
    index["arcade"] = arcade;
    index["within"] = serde_json::json!(within);
    index["force"] = force;
    index["locked"] = locked.into();
    index["combat"] = serde_json::json!({"file":"t5/combat.t5","version":crate::book::VERSION});
    files.write("manifest.json", &serde_json::to_vec(&index)?)
}

fn write_acting(files: &dyn Vfs, file: &str, banks: &[&[u8]]) -> Result<()> {
    let parts = [5usize, 2, 1].map(|k| banks.get(k).copied().unwrap_or_default());
    let mut payload = b"T5AC".to_vec();
    payload.extend(postcard::to_allocvec(&parts)?);
    files.write(file, &payload)
}

// The second COM contains paired stage-space performances. The voice
// command's high byte identifies the script's speech bank, while the low
// byte selects the sample. Some sequences share a bank across two cuts.
pub(crate) struct Take {
    pub bank: Option<u8>,
    pub scene: crate::script::Performance,
    pub voices: Vec<(u16, u8, u16)>,
}

pub(crate) fn story_takes(disc: &Disc, hero: usize, files: &dyn Vfs) -> Result<(crate::script::Banks, Vec<Take>)> {
    use crate::script::{Actor, Asset, Banks, Performance};
    // Roger Jr.'s bank holds both sides of his encounter with Mokujin.
    let model = FIGHTERS[if hero == 20 { 22 } else { hero }].1.start;
    let id = 232 + 11 * model;
    let data = lz::unpack(&file(disc, id)?)?;
    let list = List(&data);
    let body = file(disc, id + 1)?;
    let parts = sections(&body)?;
    let motions = *parts.first().context("missing story motion bank")?;
    let bank = Bank::parse(motions)?;
    let moves = list.table(11)?.as_chunks::<76>().0;
    let events = list.table(8)?.as_chunks::<8>().0;
    let mut takes = vec![];
    for (k, m) in moves.iter().enumerate() {
        let name = list.name(m)?;
        if !name.contains("_START") && !name.contains("_WIN") && !name.contains("_LOSE") {
            continue;
        }
        if name.ends_with("_y") {
            continue;
        }
        let mut scene = Performance::default();
        let mut voices = Vec::new();
        for (side, row) in moves[k..].iter().take(2).enumerate() {
            if side == 1 && list.name(row)? != format!("{name}_y") {
                break;
            }
            let mut actor = Actor::default();
            for event in events.iter().skip(index(row, 48)?) {
                let at = (h(event, 0)? & 0x7fff).saturating_sub(1);
                let value = h(event, 4)?;
                let track = match h(event, 2)? {
                    0 => break,
                    0x8147 => 0,
                    0x814c => 1,
                    0x8144 => 2,
                    0x8143 => 3,
                    0x8152 => {
                        voices.push((at, side as u8, value));
                        continue;
                    }
                    _ => continue,
                };
                if value & 0xc000 == 0x4000 || (track == 1 && value == 1) {
                    actor.tracks[track].push((at, if value == 1 { 0 } else { value & 0x3fff }));
                }
            }
            if side == 0 && actor.tracks[0].is_empty() {
                break;
            }
            let slot = h(row, 8)?;
            ensure!(slot & 0xc000 == 0x4000, "unexpected story motion {name}");
            actor.slot = slot & 0x3fff;
            let offset = *bank.offsets.get(usize::from(actor.slot)).context("missing story motion")?;
            let frames = u32::from(h(motions, offset)?);
            if side == 0 {
                scene.ticks = frames;
            }
            for track in &mut actor.tracks {
                track.sort_by_key(|x| x.0);
            }
            scene.actors.push(actor);
        }
        if scene.actors.is_empty() {
            continue;
        }
        let bank = voices.first().map(|e| (e.2 >> 8) as u8);
        takes.push(Take { bank, scene, voices });
    }
    let body = Asset { file: format!("t5/story/{model:02}.mot") };
    files.write(&body.file, motions)?;
    let acting = Asset { file: format!("t5/acting/story_{model:02}.t5") };
    write_acting(files, &acting.file, &parts)?;
    Ok((Banks { body, acting }, takes))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn paired_motion_names() {
        for (input, expected) in
            [("example_n", "example_y"), ("example_nA", "example_y"), ("example_00n", "example_00y")]
        {
            assert_eq!(victim_name(input).as_deref(), Some(expected));
        }
        assert!(victim_name("example").is_none());
    }
    #[test]
    fn truncated_tables_are_rejected() {
        assert!(List(&[]).table(11).is_err());
        let mut data = vec![0; BASE + 75];
        data[0x180 + 11 * 8 + 4] = 1;
        assert!(List(&data).row(11, 0).is_err());
        data.push(0);
        assert_eq!(List(&data).row(11, 0).ok().map(|r| r.len()), Some(76));
        assert!(List(&data).row(11, 1).is_err());
        assert!(walls(b"MHO").is_err());
    }
}
