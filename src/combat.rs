//! USA disc, TK5DATA1. Each costume's COM file precedes its motion bank.
//! Offsets in its directory (0x180) and string pool are relative to 0x26c.
//! A motion is a slot of the fighter's bank (0x4000) or file 18 (0x8000).
//! The converter writes a GLB clip only for the first slot at each offset.
use crate::book::{Book, Combat, Command, Link, Reaction, Recording, Sequence, Strike, Throw, Wall};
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
    fn footwork(&self) -> Result<BTreeMap<u16, crate::book::State>> {
        let stand = h(self.0, 0x1c)?;
        let mut todo = VecDeque::from([stand, h(self.0, 0x20)?]);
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
    // Zero-input cancels can continue a single animation through several
    // hit records, or start another motion without a new button edge.
    fn automatic(&self, id: u16, m: &[u8]) -> Result<Option<Link>> {
        for c in self.cancels(m)? {
            if u32_at(c, 0)? != 0 || index(c, 4)? != 0 {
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
            if !self.offensive(target)? {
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
        let mut delta = [0; 8];
        for (i, d) in delta.iter_mut().enumerate().take(index(p, 4)?) {
            *d = h(self.row(4, index(p, 8)?.saturating_add(i))?, 0)? as i16;
        }
        Ok(Reaction { motion, frames: self.duration(m)?, push: delta, slide: (h(p, 0)?, h(p, 2)? as i16), knockdown })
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
        let mut travel = vec![];
        let mut contacts = vec![];
        let mut previous = None;
        // Preserve root travel. Bake the furthest striking joint for each
        // active frame relative to the hips, in the fighter's coordinates.
        let mut rig = self.bones.clone();
        for (t, f) in frames.iter().take(usize::from(end) + 1).enumerate() {
            let (p, rot) = motion::pose(f, self.scale);
            let prev = previous.unwrap_or(p);
            previous = Some(p);
            travel.push([(p[0] - prev[0]).round() as i16, (p[2] - prev[2]).round() as i16]);
            if first == 0 || !(first.saturating_sub(1)..=last).contains(&(t as u16)) {
                continue;
            }
            rig[0].t = p;
            for (i, r) in rot {
                if let Some(b) = rig.get_mut(i) {
                    b.turn = Some(r)
                }
            }
            let world = skeleton::world(&rig);
            let mut best = [0.; 3];
            for bone in m[64..68].iter().copied().filter(|&b| b != 0) {
                let b = match bone {
                    5..=12 => bone + 2,
                    13..=16 => bone + 1,
                    _ => bone,
                };
                if let Some(w) = world.get(b as usize) {
                    let xyz = [w[12] - p[0], w[13], w[14] - p[2]];
                    if xyz[2] > best[2] {
                        best = xyz
                    }
                }
            }
            contacts.push(best.map(|x| x.round() as i16));
        }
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
        Ok(Strike {
            clean,
            // The long combo continuations carry this flag even on
            // preparation frames. Ordinary cancellable strings do not.
            extended_string: m[62] & 0x10 != 0,
            limbs: m[64..68].try_into()?,
            parries: l.parries(m)?,
            motion,
            first,
            last,
            end,
            level,
            damage: u8::try_from(index(hit, 4)?).unwrap_or(0),
            links: l.links(m)?,
            charge: l.charge(m)?,
            automatic: if let Some(to) = l.preparation(m)? {
                let switch = end.saturating_sub(1);
                Some(Link { buttons: 0, directions: 0, first: switch, last: switch, switch, to })
            } else {
                l.automatic(id, m)?
            },
            travel,
            contacts,
            hit: l.reaction(reaction, 52, 0)?,
            counter: l.reaction(reaction, 56, 16)?,
            guard: l.reaction(reaction, guard, 24)?,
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
                victim,
                path,
                hits,
            }));
        }
        Ok(None)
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
        let mut states = l.footwork()?;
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
            todo.extend(strike.parries.iter().map(|p| p.to));
            for link in [strike.automatic, strike.charge].into_iter().flatten() {
                todo.push_back(link.to);
            }
            strikes.insert(id, strike);
        }
        ensure!(!strikes.is_empty(), "no strikes");
        let mut reactions = BTreeMap::new();
        for attack in strikes.values() {
            for r in [attack.hit, attack.guard, attack.counter].into_iter().chain(attack.clean.map(|c| c.hit)) {
                if r.motion & 0xc000 == 0x4000 && !reactions.contains_key(&r.motion) {
                    let off = self.own.offsets.get((r.motion & 0x3fff) as usize).context("invalid reaction index")?;
                    let frames = self.own.decode(*off)?;
                    ensure!(!frames.is_empty(), "empty reaction");
                    // Model placement removes ground motion. Keep the motion
                    // of the receiver in the simulation, like the attacker's.
                    let mut previous = None;
                    let travel = frames
                        .iter()
                        .map(|frame| {
                            let (pos, _) = motion::pose(frame, self.scale);
                            let prev = previous.replace(pos).unwrap_or(pos);
                            [(pos[0] - prev[0]).round() as i16, (pos[2] - prev[2]).round() as i16]
                        })
                        .collect();
                    reactions.insert(r.motion, crate::book::Receiver { frames, travel });
                }
            }
        }
        Ok(Book {
            skeleton: model[3].to_vec(),
            helpers: helpers::params(model[8])?,
            stand: self.motion(stand)?,
            crouch: self.motion(pose(0x20)?)?,
            walk: [movement(0x40)?, movement(0x10)?],
            dash: [movement(0x8001)?, movement(0x8002)?],
            win: special("_Win_A")?,
            intro: special("_Start_A")?,
            reactions,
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

fn fighter(disc: &Disc, common: &Bank, n: u32) -> Result<Book> {
    let id = 230 + 11 * n;
    let data = lz::unpack(&file(disc, id)?)?;
    ensure!(data.get(4..8) == Some(b"COM\0"), "invalid move list");
    let body = file(disc, id + 1)?;
    let own = Bank::parse(sections(&body)?.first().context("no body motions")?)?;
    let mut first = BTreeMap::new();
    let slots = own.offsets.iter().enumerate().map(|(i, &offset)| *first.entry(offset).or_insert(i as u16)).collect();
    let chr = file(disc, id + 10)?;
    let model = sections(&chr)?;
    ensure!(model.len() > 8, "short model");
    let bones = skeleton::parse(model[3])?;
    ensure!(!bones.is_empty(), "empty skeleton");
    Source { list: List(&data), own, common, slots, scale: skeleton::scale(model[3])?, bones }.build(&model)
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

pub fn add(disc: &Disc, files: &dyn Vfs, locked: bool) -> Result<()> {
    let bytes = file(disc, 18)?;
    let common = Bank::parse(&bytes)?;
    let mut fighters = vec![];
    for (name, range) in FIGHTERS {
        fighters.push(fighter(disc, &common, range.start).with_context(|| format!("reading {name}"))?);
    }
    let mut arenas = vec![];
    for i in 0..arena::ARENAS {
        let stage = file(disc, 1113 + i * 4)?;
        let s = sections(&stage)?;
        let wall = s.get(15).context("no collision section")?;
        arenas.push(if s.get(16) == Some(wall) { vec![] } else { walls(wall)? });
    }
    let combat = Combat { fighters, arenas, common: bytes };
    files.write("t5/combat.t5", &postcard::to_allocvec(&combat)?)?;
    let mut index: serde_json::Value = serde_json::from_slice(&files.read("manifest.json")?)?;
    index["locked"] = locked.into();
    index["combat"] = serde_json::json!({"file":"t5/combat.t5","version":crate::book::VERSION});
    files.write("manifest.json", &serde_json::to_vec(&index)?)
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
