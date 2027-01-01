//! USA disc, TK5DATA1. Each costume's COM file precedes its motion bank.
//! Offsets in its directory (0x180) and string pool are relative to 0x26c.
//! A motion is a slot of the fighter's bank (0x4000) or file 18 (0x8000).
//! The converter writes a GLB clip only for the first slot at each offset.
use crate::book::{
    BACK, Body, Book, Chain, Cling, Combat, Command, Cue, FRONT, Flash, GROUND, LEFT_SIDE, Link, RIGHT_SIDE, Rates,
    Reaction, Recording, Sequence, Show, Splat, Strike, Then, Throw, Wall, WallExit, pose_at,
};
use anyhow::{Context, Result, ensure};
use ok_pak_common::builder::Vfs;
pub use ok_tekken5_converter::archive::u32_at;
use ok_tekken5_converter::{
    archive::{Disc, sections},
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
pub fn index(data: &[u8], at: usize) -> Result<usize> {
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

// Requirement 141 tests for a fighter by number. Christie and Eddy share one,
// as do Kuma and Panda, and Kazuya and his twin.
const NUMBERS: [u16; 33] = [
    0, 1, 2, 3, 4, 5, 6, 7, 8, 8, 9, 10, 11, 11, 12, 13, 14, 15, 16, 17, 14, 18, 19, 20, 21, 22, 23, 24, 25, 26, 27,
    28, 29,
];
fn number(costume: u32) -> u16 {
    let i = FIGHTERS.iter().position(|(_, range)| range.contains(&costume));
    i.and_then(|i| NUMBERS.get(i)).copied().unwrap_or(u16::MAX)
}

// The file of a fighter's moves, and the number its conditions know them by.
struct List<'a>(&'a [u8], u16);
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
                // Only the beams have this one, on their first active tick.
                0x80a9 if m[64] == 0x75 => cues.push((h(row, 0)? & 0x3fff, Cue::Beam)),
                _ => {}
            }
        }
        Ok(cues)
    }

    // When the laser of a move begins and when it is let go.
    fn beam(&self, m: &[u8]) -> Result<Option<[u16; 2]>> {
        let start = index(m, 48)?;
        let mut from = None;
        if m[64] != 0x75 || start == u32::MAX as usize {
            return Ok(None);
        }
        for row in self.table(8)?.as_chunks::<8>().0.iter().skip(start) {
            let at = h(row, 0)? & 0x3fff;
            match (h(row, 2)?, from) {
                (0, _) => break,
                (0x80a9, _) => from = Some(at),
                (0x80aa, Some(from)) => return Ok(Some([from, at])),
                _ => {}
            }
        }
        Ok(None)
    }

    // The effects of a move at the joints of its fighter. The spray of a
    // hit, 0x801e, is left out: the game shows that at every contact.
    fn flashes(&self, m: &[u8]) -> Result<Vec<Flash>> {
        let start = index(m, 48)?;
        let mut out = vec![];
        let mut way = (0, 0);
        if start == u32::MAX as usize {
            return Ok(out);
        }
        for row in self.table(8)?.as_chunks::<8>().0.iter().skip(start).take(200) {
            let (when, code, value) = (h(row, 0)?, h(row, 2)?, h(row, 4)?);
            if when == 0 || code == 0 {
                break;
            }
            let at = when & 0x3fff;
            // The way of what comes next on the same tick.
            if code == 0x8033 {
                way = (at, value as i16);
                continue;
            }
            let turn = if way.0 == at { way.1 } else { 0 };
            let [low, high] = value.to_le_bytes();
            let (bone, shows) = match code {
                0x8019 | 0x801a => (low, vec![Show::Own(0)]),
                0x801b => (high, vec![Show::Own(low)]),
                0x801c => (low, vec![Show::Theirs(0)]),
                0x801f => (low, vec![Show::Shared(7), Show::Shared(8)]),
                0x8020 => (low, vec![Show::Shared(9)]),
                0x8021 => (low, vec![Show::Shared(5), Show::Shared(6)]),
                0x802b => (high, vec![Show::Shared(low)]),
                0x800d => (GROUND, vec![Show::Floor(blow(low))]),
                0x803a => (high, vec![Show::Floor(blow(low))]),
                0x807f => (GROUND, vec![Show::Landing(blow(low))]),
                _ => continue,
            };
            let joint = if matches!(code, 0x800d | 0x807f) { GROUND } else { joint(bone) };
            out.extend(shows.into_iter().map(|show| Flash { at, joint, turn, show }));
        }
        Ok(out)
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
        Ok(u32_at(c, 0)? >> 20 == 0x200 && self.edge(c)?)
    }
    fn edge(&self, c: &[u8]) -> Result<bool> {
        if h(c, 2)? & 15 == 0 || h(c, 0)? > 0x3ff || h(c, 8)? >= 0x8000 {
            return Ok(false);
        }
        let q = index(c, 4)?;
        // Codes with the top bit set are commands and always pass.
        if q == 0 || self.requirements(q)?.iter().all(|r| r.0 >= 0x8000 || *r == (141, self.1)) {
            return Ok(true);
        }
        match h(self.row(1, q)?, 0)? {
            124 => Ok(true),
            // Shared strings name the fighter who may use the link.
            141 if self.requirements(q)?.as_slice() == [(141, self.1)] => Ok(true),
            141 => Ok(!self.parries(self.row(11, index(c, 8)?)?)?.is_empty()),
            // The standing jump-punch edge has a second variant that also
            // requires condition 55. Only select the ordinary route here.
            149 => Ok(self.requirements(q)?.as_slice() == [(149, 0)]
                || h(c, 0)? & 0x380 != 0 && h(self.row(1, q + 1)?, 0)? == 321),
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
                // Some parries catch a fist at any height but low.
                289 if matches!(h(condition, 2)?, 8 | 12) => crate::book::ANY_LEVEL,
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
    fn taunt(&self, m: &[u8]) -> Result<bool> {
        Ok(self.name(m)?.ends_with("_sFUN00_") && index(self.hit(m)?, 4)? == 0)
    }
    fn playable(&self, id: u16, m: &[u8]) -> Result<bool> {
        if self.taunt(m)? {
            return Ok(true);
        }
        if h(m, 68)? != 0 {
            return self.offensive(m);
        }
        Ok(h(m, 8)? & 0xc000 == 0x4000 || self.preparation(m)?.is_some() || self.automatic(id, m)?.is_some())
    }
    // The first entry that holds is taken. One with no condition keeps
    // what is listed after it back as long as its window is open. Some clips
    // lead to themselves for just that.
    fn opens(&self, from: &[u8], c: &[u8], after: &mut u16) -> Result<u16> {
        let (first, to) = (h(c, 16)?, h(c, 8)?);
        if u32_at(c, 0)? == 0
            && index(c, 4)? == 0
            && to < 0x8000
            && first <= after.saturating_add(1)
            && (h(c, 20)? <= first || std::ptr::eq(self.row(11, usize::from(to))?.as_ptr(), from.as_ptr()))
        {
            *after = (*after).max(h(c, 18)?);
        }
        Ok(first.max(after.saturating_add(1).min(255)))
    }
    fn links(&self, from: &[u8]) -> Result<Vec<Link>> {
        let mut links = vec![];
        let mut after = 0;
        for c in self.cancels(from)? {
            let open = self.opens(from, c, &mut after)?;
            // 0x200 asks for all of the buttons and 0x100 for any.
            let any = u32_at(c, 0)? >> 20 == 0x100;
            if !(any && self.edge(c)?) && !self.button_edge(c)? {
                continue;
            }
            let all = h(c, 2)? & 15;
            let directions = h(c, 0)?;
            let to = h(c, 8)?;
            let m = self.row(11, usize::from(to))?;
            if !self.playable(to, m)? {
                continue;
            }
            let (first, last, mut switch) = (if after == 0 { h(c, 16)? } else { open }, h(c, 18)?, h(c, 20)?);
            let mut to = to;
            if std::ptr::eq(m, from)
                && let Some(next) = self.counted(from, c)?
            {
                (to, switch) = next;
            }
            if first > last || last > 255 || switch > 255 {
                continue;
            }
            let single = [1, 2, 4, 8].into_iter().filter(|b| any && all & b != 0 && all != *b);
            for buttons in std::iter::once(all).chain(single) {
                let link = Link { buttons, directions, first, last, switch, to };
                let same =
                    |l: &Link| l.buttons == buttons && l.directions == directions && l.first == first && l.last == last;
                if links.iter().any(same) {
                    continue;
                }
                // Up starts a jump before the buttons arrive, so that an
                // entry for it is not hidden by one for any direction.
                let up = directions != 0 && directions & !0x380 == 0;
                let hides = |l: &Link| up && l.buttons == buttons && l.directions == 0;
                let place = links.iter().position(hides).unwrap_or(links.len());
                links.insert(place, link);
            }
        }
        Ok(links)
    }
    // Lee's Acid Storm counts the presses during a kick. An entry back to the
    // same move sets flag 0x8048, and requirement 182 asks for the count when
    // the kick lands. Return the next kick and the tick of its switch.
    fn counted(&self, from: &[u8], store: &[u8]) -> Result<Option<(u16, u16)>> {
        let q = index(store, 4)?;
        if q == 0 || self.requirements(q)?.as_slice() != [(0x8048, 1)] {
            return Ok(None);
        }
        for c in self.cancels(from)? {
            let q = index(c, 4)?;
            if u32_at(c, 0)? == 0 && q != 0 && self.requirements(q)?.as_slice() == [(182, 1), (0x8048, 0)] {
                return Ok(Some((h(c, 8)?, h(c, 20)?)));
            }
        }
        Ok(None)
    }
    // Steve's Cyclone turns to the side that is held, without a button. The
    // links are for the left side of the screen, requirement 111. Requirement
    // 112 swaps up and down for the other side.
    fn spins(&self, from: &[u8]) -> Result<Vec<Link>> {
        let mut out = vec![];
        if !self.name(from)?.starts_with("Uk_turn_01") {
            return Ok(out);
        }
        for c in self.cancels(from)? {
            let (code, q) = (u32_at(c, 0)?, index(c, 4)?);
            if !(1..=0x3ff).contains(&code) || q == 0 || self.requirements(q)?.first().map(|r| r.0) != Some(111) {
                continue;
            }
            let (first, last, switch) = (h(c, 16)?, h(c, 18)?, h(c, 20)?);
            out.push(Link { buttons: 0, directions: code as u16, first, last, switch, to: h(c, 8)? });
        }
        Ok(out)
    }
    // Requirements 55 and 70 are an opponent behind the back. 63 and 64 split it
    // into the left and the right. The clips of both sides are alike.
    fn behind(&self, c: &[u8]) -> Result<bool> {
        let mut turned = false;
        for (code, who) in self.requirements(index(c, 4)?)? {
            match code {
                55 | 63 | 70 => turned = true,
                141 if who == self.1 => {}
                149 => {}
                _ => return Ok(false),
            }
        }
        Ok(turned)
    }
    // The attacks of a table for a fighter who shows the back.
    fn turned_links(&self, from: &[u8]) -> Result<Vec<Link>> {
        let mut out: Vec<Link> = vec![];
        for c in self.cancels(from)? {
            let (code, to) = (u32_at(c, 0)?, h(c, 8)?);
            if code >> 20 != 0x200 || h(c, 2)? & 15 == 0 || code & 0xffff > 0x3ff || to >= 0x8000 || !self.behind(c)? {
                continue;
            }
            let link = Link {
                buttons: h(c, 2)? & 15,
                directions: h(c, 0)?,
                first: h(c, 16)?,
                last: h(c, 18)?,
                switch: h(c, 20)?,
                to,
            };
            let known = out.iter().any(|l| (l.buttons, l.directions) == (link.buttons, link.directions));
            if !known && self.playable(to, self.row(11, usize::from(to))?)? {
                out.push(link);
            }
        }
        Ok(out)
    }
    // Attacks with two buttons that only the tables of the jumps have.
    fn jumps(&self, known: &[Link]) -> Result<Vec<Link>> {
        let mut out: Vec<Link> = vec![];
        let moves = self.table(11)?.as_chunks::<76>().0;
        for (name, up) in [("sJUMP_00F", 0x200), ("sJUMP_00B", 0x80), ("sJUMP_00_", 0x100)] {
            let Some(from) = moves.iter().find(|m| self.name(*m).ok() == Some(name)) else { continue };
            for c in self.cancels(from)? {
                let (code, to) = (u32_at(c, 0)?, h(c, 8)?);
                let (buttons, directions) = (h(c, 2)? & 15, h(c, 0)?);
                if code >> 20 != 0x200
                    || buttons.count_ones() < 2
                    || to >= 0x8000
                    || h(c, 16)? != 1
                    || directions != 0 && directions & up == 0
                    || !self.entry(c)?
                    || !self.playable(to, self.row(11, usize::from(to))?)?
                {
                    continue;
                }
                let same = |l: &Link| l.buttons == buttons && l.directions & up != 0;
                if !known.iter().chain(&out).any(same) {
                    out.push(Link { buttons, directions: up, first: 1, last: 255, switch: 1, to });
                }
            }
        }
        Ok(out)
    }
    // The jumps back, up and forward, and the short hop when the pad is let
    // go of early.
    fn leaps(&self) -> Result<[Option<u16>; 4]> {
        let mut moves = self.table(11)?.as_chunks::<76>().0.iter();
        let up = moves.position(|m| matches!(self.name(m), Ok("sJUMP_00_" | "Uk_sJUMP_")));
        let Some(up) = up.map(u16::try_from).transpose()? else { return Ok([None; 4]) };
        let leads = |from: u16, code: u32| -> Result<Option<u16>> {
            for c in self.cancels(self.row(11, usize::from(from))?)? {
                let to = h(c, 8)?;
                if u32_at(c, 0)? == code && to < 0x8000 && self.name(self.row(11, usize::from(to))?)?.contains("JUMP") {
                    return Ok(Some(to));
                }
            }
            Ok(None)
        };
        let ahead = leads(up, 0x248)?;
        let short = ahead.map(|id| leads(id, 0x70)).transpose()?.flatten();
        Ok([leads(up, 0x92)?, Some(up), ahead, short])
    }
    // Attacks after the takeoff, with the ticks that select each of them.
    fn aloft(&self, id: u16, short: bool) -> Result<Vec<Link>> {
        let mut out: Vec<Link> = vec![];
        for c in self.cancels(self.row(11, usize::from(id))?)? {
            let (code, to) = (u32_at(c, 0)?, h(c, 8)?);
            let (buttons, directions) = (h(c, 2)? & 15, h(c, 0)?);
            let (first, last, switch) = (h(c, 16)?, h(c, 18)?, h(c, 20)?);
            if code >> 20 != 0x200 || buttons == 0 || to >= 0x8000 || last > 255 || switch > 255 {
                continue;
            }
            // The openers cover the takeoff of a full jump.
            if !short && last <= 8 {
                continue;
            }
            if self.entry(c)? && self.playable(to, self.row(11, usize::from(to))?)? {
                let first = if short { first } else { first.max(9) };
                out.push(Link { buttons, directions, first, last, switch, to });
            }
        }
        Ok(out)
    }
    // Some clips only carry the fighter into a grab: that one and the ticks.
    fn lead(&self, id: u16) -> Result<Option<(u16, u16)>> {
        if id >= 0x8000 || h(self.row(11, usize::from(id))?, 68)? != 0 {
            return Ok(None);
        }
        for c in self.cancels(self.row(11, usize::from(id))?)? {
            let (to, switch) = (h(c, 8)?, h(c, 20)?);
            // Feng's needs the stick at rest.
            let free = matches!(u32_at(c, 0)?, 0 | 0x20);
            if free && to < 0x8000 && switch > 0 && h(c, 16)? == switch && self.always(c)? {
                let m = self.row(11, usize::from(to))?;
                let grabs = h(m, 68)? != 0 && index(self.row(2, index(m, 32)?)?, 4)? > 255;
                return Ok(grabs.then_some((to, switch)));
            }
        }
        Ok(None)
    }
    // Attacks from the floor, for lying on the back and face down.
    fn floor(&self) -> Result<[[Vec<Link>; 2]; 2]> {
        let mut out = <[[Vec<Link>; 2]; 2]>::default();
        for (name, tables) in ["dwKAM_00U", "dwKAM_00D"].into_iter().zip(&mut out) {
            let moves = self.table(11)?.as_chunks::<76>().0;
            let Some(from) = moves.iter().find(|m| self.name(*m).ok() == Some(name)) else { continue };
            for c in self.cancels(from)? {
                let (code, to) = (u32_at(c, 0)?, h(c, 8)?);
                if !matches!(code >> 24, 0x10 | 0x20) || h(c, 2)? & 15 == 0 || code & 0xffff > 0x3ff || to >= 0x8000 {
                    continue;
                }
                let side = if self.behind(c)? {
                    1
                } else if self.entry(c)? {
                    0
                } else {
                    continue;
                };
                let link = Link {
                    buttons: h(c, 2)? & 15,
                    directions: h(c, 0)?,
                    first: h(c, 16)?,
                    last: h(c, 18)?,
                    switch: h(c, 20)?,
                    to,
                };
                // Left punch rolls aside, which is not an attack.
                let rolls = self.name(self.row(11, usize::from(to))?)?.starts_with("dwMOV");
                if !rolls && self.playable(to, self.row(11, usize::from(to))?)? {
                    tables[side].push(link);
                }
            }
        }
        Ok(out)
    }
    // The clip a run leads to under that requirement.
    fn running(&self, name: &str, requirement: u16) -> Result<u16> {
        let moves = self.table(11)?.as_chunks::<76>().0;
        let Some(from) = moves.iter().find(|m| self.name(*m).ok() == Some(name)) else { return Ok(0) };
        for c in self.cancels(from)? {
            if u32_at(c, 0)? == 0
                && h(c, 8)? < 0x8000
                && self.requirements(index(c, 4)?)?.first().is_some_and(|r| r.0 == requirement)
            {
                return h(c, 8);
            }
        }
        Ok(0)
    }
    // The buttons that do something else during a run than while standing.
    fn run_links(&self, stand: &[u8]) -> Result<Vec<Link>> {
        let moves = self.table(11)?.as_chunks::<76>().0;
        let Some(from) = moves.iter().find(|m| self.name(*m).ok() == Some("sRUN__03F")) else { return Ok(vec![]) };
        let usual = self.links(stand)?;
        let new = |l: &Link| !usual.iter().any(|u| (u.buttons, u.directions, u.to) == (l.buttons, l.directions, l.to));
        Ok(self.links(from)?.into_iter().filter(new).collect())
    }
    // Attacks that only a sidestep has. The common table lists them with
    // the number of their fighter, and sends all others back to standing.
    fn sidestep(&self, id: u16) -> Result<Vec<Link>> {
        let mut out = vec![];
        for c in self.cancels(self.row(11, usize::from(id))?)? {
            let code = u32_at(c, 0)?;
            let to = h(c, 8)?;
            if code >> 20 != 0x200 || h(c, 2)? & 15 == 0 || h(c, 0)? > 0x3ff || to >= 0x8000 {
                continue;
            }
            let own = match self.requirements(index(c, 4)?)?.as_slice() {
                [(141, who)] => usize::from(self.1) == *who as usize,
                _ => index(c, 4)? == 0 && h(c, 0)? != 0,
            };
            if own && self.playable(to, self.row(11, usize::from(to))?)? {
                out.push(Link {
                    buttons: h(c, 2)? & 15,
                    directions: h(c, 0)?,
                    first: h(c, 16)?,
                    last: h(c, 18)?,
                    switch: h(c, 20)?,
                    to,
                });
            }
        }
        Ok(out)
    }
    // The throws in the input table of a move or a stance.
    fn holds(&self, from: &[u8]) -> Result<Vec<Link>> {
        let mut out: Vec<Link> = vec![];
        // The clip after a hit asks which leg is in front, 48 or 49, whether
        // the fighter looks at the opponent, 60, and whether both still
        // stand, 67 and 71. It leads straight to the pair of clips of a
        // throw, some without a button.
        let quiet = h(from, 68)? == 0;
        let sure = |c: &[u8]| -> Result<bool> {
            let (code, q, to) = (u32_at(c, 0)?, index(c, 4)?, h(c, 8)?);
            let button = code >> 20 == 0x200 && code >> 16 & 15 != 0 && code & 0xffff <= 0x3ff;
            if !quiet || q == 0 || to >= 0x8000 || !(button || code == 0) {
                return Ok(false);
            }
            let asks = self.requirements(q)?;
            Ok(asks.iter().any(|r| matches!(r.0, 67 | 71))
                && asks.iter().all(|r| matches!(r.0, 48 | 49 | 60 | 67 | 71))
                && self.name(self.row(11, usize::from(to))?)?.ends_with("_n"))
        };
        for c in self.cancels(from)? {
            if sure(c)? {
                let (buttons, directions) = (h(c, 2)? & 15, h(c, 0)?);
                if !out.iter().any(|l| l.buttons == buttons && l.directions == directions) {
                    let (first, last, switch) = (h(c, 16)?, h(c, 18)?, h(c, 20)?);
                    out.push(Link { buttons, directions, first, last, switch, to: h(c, 8)? });
                }
                continue;
            }
            if !self.button_edge(c)? {
                continue;
            }
            let to = h(c, 8)?;
            let m = self.row(11, usize::from(self.lead(to)?.map_or(to, |(grab, _)| grab)))?;
            let (first, last, switch) = (h(c, 16)?, h(c, 18)?, h(c, 20)?);
            if h(m, 68)? == 0 || first > last || last > 255 || index(self.row(2, index(m, 32)?)?, 4)? <= 255 {
                continue;
            }
            let (buttons, directions) = (h(c, 2)? & 15, h(c, 0)?);
            if !out.iter().any(|l| l.buttons == buttons && l.directions == directions) {
                out.push(Link { buttons, directions, first, last, switch, to });
            }
        }
        Ok(out)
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
            let mut state = crate::book::State {
                step: None,
                body: vec![],
                grabs: vec![],
                attacks: self.links(m)?,
                next: vec![],
                end: 0,
                rest: stand,
                away: false,
            };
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
                let target = self.row(11, usize::from(to))?;
                if h(target, 68)? != 0 {
                    // Jack winds up when his crouch rolls on to forward.
                    if code < 128 && q == 0 && self.offensive(target)? {
                        state.attacks.push(Link { buttons: 0, directions: code as u16, first, last, switch, to });
                    }
                    continue;
                }
                todo.push_back(to);
                state.next.push(crate::book::DirectionChange {
                    directions: code as u16,
                    first,
                    last,
                    within,
                    to,
                    side: 0,
                });
            }
            states.insert(id, state);
        }
        Ok(states)
    }
    // Codes from 0x8000 name the fighter's own basic moves: standing,
    // crouching, and others that have rules of their own here.
    fn resolve(&self, id: u16) -> Result<u16> {
        if matches!(id, 0x8001 | 0x8002) { h(self.0, 0x18 + 4 * usize::from(id & 0x7fff)) } else { Ok(id) }
    }
    fn neutral(&self, id: u16) -> Result<bool> {
        if id == 0 || id >= 0x8000 {
            return Ok(false);
        }
        let m = self.row(11, usize::from(id))?;
        // The sword of Yoshimitsu also cuts while he stands on it.
        Ok(h(m, 68)? == 0 || self.name(m)? == "Ym_jiraibaB")
    }
    fn always(&self, c: &[u8]) -> Result<bool> {
        let q = index(c, 4)?;
        Ok(q == 0 || self.requirements(q)?.iter().all(|(code, _)| *code == 0))
    }
    // Shared tables name the fighter who owns an entry.
    fn entry(&self, c: &[u8]) -> Result<bool> {
        Ok(self.always(c)? || self.requirements(index(c, 4)?)?.as_slice() == [(141, self.1)])
    }
    // Lei drinks in one clip that two moves take turns to play.
    fn takes_turns(&self, id: u16, m: &[u8], to: u16) -> Result<bool> {
        let other = self.row(11, usize::from(to))?;
        for c in self.cancels(other)? {
            if u32_at(c, 0)? == 0 && index(c, 4)? == 0 && h(c, 8)? == id {
                return Ok(h(m, 8)? == h(other, 8)?);
            }
        }
        Ok(false)
    }
    // Where a clip leads without any input, and the tick of the switch.
    // The last part of Steve's Cyclone has a condition with no known meaning.
    // The demonstrations of its later follow-ups all pass through it.
    // Zero stands for the end of the clip.
    fn exit(&self, id: u16, m: &[u8]) -> Result<(u16, u16)> {
        let list = self.cancels(m)?;
        let (end, others) = list.split_last().context("missing exit")?;
        let active = h(m, 70)?.max(h(m, 68)?);
        for c in others {
            let (to, switch) = (self.resolve(h(c, 8)?)?, h(c, 20)?);
            if u32_at(c, 0)? == 0
                && to != id
                && (active.max(1)..=255).contains(&switch)
                && self.neutral(to)?
                && (self.always(c)? || self.name(m)? == "Uk_turn_C")
                && !self.takes_turns(id, m, to)?
            {
                return Ok((to, switch));
            }
        }
        Ok((self.resolve(h(end, 8)?)?, h(end, 20)?))
    }
    // The common poses on the floor have rules of their own, and the side
    // walks belong to standing, except for Kuma on four legs, the slow steps
    // of Feng's Hypnotist, Lei's drunken walk and the walk of Xiaoyu's Phoenix.
    fn ordinary(&self, id: u16) -> Result<bool> {
        let name = self.name(self.row(11, usize::from(id))?)?;
        Ok(id == h(self.0, 0x1c)?
            || name.contains("dwKAM")
            || name.contains("WALK")
                && !["_4WALK", "WALKCp", "_suiWALK", "_SpWALK"].iter().any(|own| name.contains(own))
            || name == "Hw_sKAMR00_")
    }
    // An idle loop with commands of its own, e.g. Lei's animals.
    fn posture(&self, id: u16) -> Result<bool> {
        if !self.neutral(id)? || id == h(self.0, 0x20)? || self.ordinary(id)? {
            return Ok(false);
        }
        let m = self.row(11, usize::from(id))?;
        Ok(self.exit(id, m)?.0 == id && !self.links(m)?.is_empty())
    }
    // The clips reached from a stance by direction or by waiting. Each one
    // has its own table of inputs, like the states of standing.
    fn posture_states(
        &self,
        start: u16,
        known: &BTreeMap<u16, crate::book::State>,
    ) -> Result<Vec<(u16, crate::book::State)>> {
        let (stand, crouch) = (h(self.0, 0x1c)?, h(self.0, 0x20)?);
        let mut todo = VecDeque::from([start]);
        let mut out: Vec<(u16, crate::book::State)> = vec![];
        while let Some(id) = todo.pop_front() {
            if known.contains_key(&id) || out.iter().any(|(k, _)| *k == id) {
                continue;
            }
            let m = self.row(11, usize::from(id))?;
            let (rest, end) = self.exit(id, m)?;
            let rest = if self.neutral(rest)? && (rest == id || rest == crouch || !self.ordinary(rest)?) {
                rest
            } else {
                stand
            };
            let mut state = crate::book::State {
                step: None,
                body: vec![],
                grabs: vec![],
                attacks: self.links(m)?,
                next: vec![],
                end,
                rest,
                away: false,
            };
            todo.push_back(rest);
            for c in self.cancels(m)? {
                let code = u32_at(c, 0)?;
                let to = self.resolve(h(c, 8)?)?;
                let (first, last) = (h(c, 16)?, h(c, 18)?);
                let directions = match code {
                    0x8001 | 0x8002 => code as u16,
                    1..=0x7ff => code as u16 & 0x3ff,
                    _ => 0,
                };
                if directions == 0 || first > last {
                    continue;
                }
                if !self.neutral(to)? {
                    // Off the sword, Yoshimitsu strikes with a direction alone.
                    let own = to < 0x8000 && self.always(c)? && self.name(m)?.starts_with("Ym_jiraiba");
                    if own && self.offensive(self.row(11, usize::from(to))?)? {
                        let switch = h(c, 20)?;
                        state.attacks.push(Link { buttons: 0, directions, first, last, switch, to });
                    }
                    continue;
                }
                // Requirements 111 and 112 name the side of the screen.
                let side = match self.requirements(index(c, 4)?)?.as_slice() {
                    _ if index(c, 4)? == 0 => 0,
                    [(111, _)] => 1,
                    [(112, _)] => 2,
                    _ => continue,
                };
                let to = if to != crouch && to != id && self.ordinary(to)? { stand } else { to };
                todo.push_back(to);
                state.next.push(crate::book::DirectionChange { directions, first, last, within: None, to, side });
            }
            out.push((id, state));
        }
        Ok(out)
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
    // Requirement 40 holds after a hit, 41 after a guarded blow and 103 after a
    // counter hit, whose own moves come first in the list. 48 and 49
    // always come as a pair, 71 is an opponent who stands, and codes with the
    // top bit set are commands. A switch with another requirement is left out.
    fn contact(&self, c: &[u8]) -> Result<u8> {
        let (code, q) = (u32_at(c, 0)?, index(c, 4)?);
        let button = code >> 20 == 0x200 && h(c, 2)? & 15 != 0 && h(c, 0)? <= 0x3ff;
        if q == 0 || h(c, 8)? >= 0x8000 || !(code <= 0x3ff || button) {
            return Ok(0);
        }
        let mut on = 0;
        for (code, _) in self.requirements(q)? {
            match code {
                40 => on |= crate::book::HIT,
                41 => on |= crate::book::GUARDED,
                103 => on |= crate::book::COUNTER,
                0 | 48 | 49 | 71 | 0x8000.. => {}
                _ => return Ok(0),
            }
        }
        Ok(on)
    }
    // Codes up to 0x3ff ask for a direction, those with a digit above bit 20
    // for buttons that are held and above bit 24 for some that are not.
    fn held(&self, c: &[u8]) -> Result<Option<(u8, u16)>> {
        let (code, q) = (u32_at(c, 0)?, index(c, 4)?);
        let open = q == 0 || self.requirements(q)?.iter().all(|r| r.0 >= 0x8000);
        if code == 0 || code & !0xff0_03ff != 0 || h(c, 8)? >= 0x8000 || !open {
            return Ok(None);
        }
        Ok(match ((code >> 20) as u16 & 15, (code >> 24) as u16 & 15) {
            (buttons, 0) => Some((crate::book::HELD, buttons)),
            (0, buttons) => Some((crate::book::RELEASED, buttons)),
            _ => None,
        })
    }
    // Whether the clock goes on in the next clip instead of starting again.
    // Only the first of these modes does so in a different animation.
    fn keeps(&self, from: &[u8], c: &[u8]) -> Result<bool> {
        let row = self.table(7)?.as_chunks::<4>().0.get(index(c, 12)?);
        let mode = row.map_or(0, |p| u32::from_le_bytes(*p));
        let same = h(from, 8)? == h(self.row(11, usize::from(h(c, 8)?))?, 8)?;
        Ok(mode & 0x2_0600 == 0x400 && (mode & 15 == 1 || same))
    }
    // Where a blow leads once it has landed: to a recovery of its own, or to
    // the part of the move that has the next command.
    fn landings(&self, id: u16, m: &[u8]) -> Result<Vec<crate::book::Landing>> {
        let mut out: Vec<crate::book::Landing> = vec![];
        let active = h(m, 68)?;
        let charge = self.charge(m)?.map(|l| l.to);
        let mut after = 0;
        for c in self.cancels(m)? {
            let open = self.opens(m, c, &mut after)?;
            let held = self.held(c)?;
            let (on, buttons) = match self.contact(c)? {
                0 => held.unwrap_or_default(),
                on => (on, h(c, 2)? & 15),
            };
            let to = h(c, 8)?;
            let (first, last, switch) = (if after == 0 { h(c, 16)? } else { open }, h(c, 18)?, h(c, 20)?);
            if on == 0 || to == id || first > last || last > 255 || switch > 255 {
                continue;
            }
            let target = self.row(11, usize::from(to))?;
            if h(target, 68)? != 0 && !self.offensive(target)? {
                continue;
            }
            if held.is_some() {
                // A clip without a blow has to lead to one.
                let goal = self.exit(to, target)?.0;
                let leads = h(target, 68)? != 0 || !self.links(target)?.is_empty() || goal != 0;
                // The demonstration of the Drop Kick shows that a clip
                // without a blow is not cut short to its own ending, and
                // that turned fighters do not crouch first.
                let early = active == 0 && (self.exit(id, m)?.0 == to || goal == h(self.0, 0x20)?);
                // Shared clips without one are the steps of `Footwork`.
                let shared = h(target, 68)? == 0 && h(target, 8)? & 0x8000 != 0;
                if early || shared || charge == Some(to) || !self.playable(to, target)? || !leads {
                    continue;
                }
            } else if active == 0 || last < active {
                continue;
            }
            let input = Link { buttons, directions: h(c, 0)?, first, last, switch, to };
            let same = |l: &&mut crate::book::Landing| {
                let i = l.input;
                (l.on < crate::book::HELD) == (on < crate::book::HELD)
                    && (on < crate::book::HELD || l.on == on)
                    && (i.to, i.buttons, i.directions, i.first, i.last) == (to, buttons, input.directions, first, last)
            };
            match out.iter_mut().find(same) {
                Some(l) => l.on |= on,
                None => out.push(crate::book::Landing { on, keep: self.keeps(m, c)?, input }),
            }
        }
        Ok(out)
    }
    // Zero-input cancels can continue a single animation through several
    // hit records, or start another motion without a new button edge.
    fn automatic(&self, id: u16, m: &[u8]) -> Result<Option<Link>> {
        for c in self.cancels(m)? {
            let code = u32_at(c, 0)?;
            // Codes with the top bit set are commands and always pass.
            if code != 0 || self.requirements(index(c, 4)?)?.iter().any(|r| r.0 < 0x8000) && index(c, 4)? != 0 {
                continue;
            }
            let to = h(c, 8)?;
            let (first, last, switch) = (h(c, 16)?, h(c, 18)?, h(c, 20)?);
            // The window is open on the switch tick, and nothing else is
            // asked for. The parameter index varies by fighter.
            if last != switch && !matches!(index(c, 12)?, 9 | 13 | 14 | 32 | 33) {
                continue;
            }
            if to >= 0x8000 || to == id || switch == 0 || first > last || switch > 255 {
                continue;
            }
            let target = self.row(11, usize::from(to))?;
            // The right-stance mid kick also switches into a separate
            // recovery clip after frame 17, including on a miss.
            let stance = h(target, 68)? == 0
                && ((self.name(m)? == "Hw_kakerkE" && h(m, 8)? == h(target, 8)?)
                    || (self.name(m)? == "Hw_sr_midk" && self.name(target)? == "Hw_sr_midkE"));
            // After a miss Law keeps the second part of the Dragon Knuckle.
            let more = h(m, 68)? != 0 && h(target, 68)? == 0 && first == last && !self.links(target)?.is_empty();
            if !stance && !more && !self.offensive(target)? {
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
    // Millimetres of a tick, negative ahead, and the ticks they last. The
    // jump to the front was measured at 41 mm.
    fn speed(&self, m: &[u8]) -> Result<(f32, u16, u16)> {
        Ok((f32::from(h(m, 30)? as i16) / 360., h(m, 38)?, h(m, 40)?))
    }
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
    // The posture a recording begins in. Only the animals of Lei are
    // stances here: the others are lying down or facing away.
    fn start(&self, code: u16) -> Result<u16> {
        let name = match code {
            3 => "5hebi_p",
            4 => "5ryu_p",
            5 => "5hyou_P",
            6 => "5tora_p",
            7 => "5tsu_P",
            1 => return Ok(crate::book::TURNED | h(self.0, 0x1c)?),
            2 | 9 => return Ok(crate::book::ON_BACK),
            8 => return Ok(crate::book::FACE_DOWN),
            _ => return Ok(0),
        };
        let moves = self.table(11)?.as_chunks::<76>().0;
        let row = |name| moves.iter().position(|m| self.name(m).ok() == Some(name));
        // Three recordings of Paul ask for the crane, and he stands.
        if row("5hebi_p").is_none() {
            return Ok(0);
        }
        Ok(u16::try_from(row(name).with_context(|| format!("missing stance {name}"))?)?)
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

        Ok(Recording { setup: h(play, 0)?, start: self.start(h(play, 6)?)?, timing: h(play, 8)?, distance, pads, cues })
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
    pub shafts: Vec<[[i16; 3]; 2]>,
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

// The smaller angle between two directions, in degrees.
fn apart(a: f32, b: f32) -> f32 {
    let d = (a - b).rem_euclid(360.);
    d.min(360. - d)
}

// The strengths of a blow to the floor. Any other number is none.
fn blow(kind: u8) -> u8 {
    [60, 40, 20].get(usize::from(kind)).copied().unwrap_or(0)
}

// The joint of an effect. The moves count the bones of the body as the game
// orders them. Numbers over 100 are points of a weapon or of the hands.
fn joint(bone: u8) -> u8 {
    match bone {
        0 | 13 | 17 | 21 => 0,
        1 | 2 => 3,
        3 => 6,
        4 => 5,
        5..=12 => bone + 2,
        14..=16 => bone + 1,
        18..=20 => bone,
        _ => 14,
    }
}

// The joints behind a limb of the move table, and how far, in millimetres,
// the body reaches past them. BLADE lists the joints of a sword in hand.
fn joints(limb: u8, blade: &[usize]) -> (Vec<usize>, f32) {
    match limb {
        0 => (vec![], 0.),
        1 | 0x71 => (vec![0], 0.),
        2 | 4 => (vec![5], 0.),
        3 | 0xff => (vec![6], 60.),
        5..=12 => (vec![usize::from(limb) + 2], 0.),
        13..=16 => (vec![usize::from(limb) + 1], 0.),
        17..=20 => (vec![usize::from(limb)], 0.),
        // A headbutt lands with the forehead.
        22 => (vec![6], 150.),
        // Toes and shins.
        21 | 23..=25 | 0x6e => (vec![17, 20], 0.),
        0x6c | 0x6d => (blade.to_vec(), 0.),
        // The shoulders of a tackle and of a ram with the back.
        0x6f | 0x70 => (vec![7, 11], 100.),
        _ => (vec![], 0.),
    }
}
// Yoshimitsu holds his sword in the left hand: a chain of long joints.
fn blade(bones: &[skeleton::Bone]) -> Vec<usize> {
    let child = |parent: usize| {
        let long = |b: &&skeleton::Bone| b.parent == Some(parent) && b.t[0] > 300.;
        bones.iter().position(|b| long(&b))
    };
    let grips = (21..bones.len()).filter(|&i| bones[i].parent == Some(14));
    for grip in grips {
        if let Some(middle) = child(grip) {
            return [Some(grip), Some(middle), child(middle)].into_iter().flatten().collect();
        }
    }
    vec![]
}
// The limbs of a strike come in two pairs: the tip alone, then most often the
// tip and the joint behind it. Such a pair is the whole shin or forearm.
fn shaft(limbs: [u8; 4]) -> Option<[usize; 2]> {
    let pairs = [[limbs[2], limbs[3]], [limbs[0], limbs[1]]];
    pairs.into_iter().filter(|[a, b]| *a != 0 && *b != 0 && a != b).find_map(|pair| {
        let [a, b] = pair.map(|l| joints(l, &[]).0.first().copied());
        Some([a?, b?])
    })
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
    let mut out = Baked { travel: vec![[0, 0]], lean: vec![[0, 0]], contacts: vec![], shafts: vec![], body: vec![] };
    let mut previous = None;
    let mut rig = bones[..21].to_vec();
    let blade: Vec<usize> = blade(bones)
        .into_iter()
        .map(|i| {
            let mut bone = bones[i].clone();
            if bone.parent != Some(14) {
                bone.parent = Some(rig.len() - 1);
            }
            rig.push(bone);
            rig.len() - 1
        })
        .collect();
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
        let mut best = [0., 0., f32::MIN];
        for limb in limbs {
            let (joints, more) = joints(limb, &blade);
            for w in joints.into_iter().filter_map(|b| world.get(b)) {
                let xyz = [w[12] - p[0], w[13], w[14] - p[2] + more];
                if xyz[2] > best[2] {
                    best = xyz
                }
            }
        }
        // The limb can be behind the hips. Its height still counts.
        let best = if best[2] == f32::MIN { [0.; 3] } else { [best[0], best[1], best[2].max(0.)] };
        let point = best.map(|x| x.round() as i16);
        let ends = shaft(limbs).map(|pair| {
            pair.map(|b| [world[b][12] - p[0], world[b][13], world[b][14] - p[2]].map(|v| v.round() as i16))
        });
        for _ in 0..if first == 1 && t == 1 { 2 } else { 1 } {
            out.contacts.push(point);
            out.shafts.extend(ends);
        }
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
    Ok(crate::book::Receiver { body: shapes, frames: vec![], travel, lift, heights, flashes: vec![] })
}

// The clips after a tap of forward that carry a fighter in, and the crouching
// dashes out of them.
const STEP_IN: [&str; 11] = [
    "_shoryu01",
    "_shoryu02",
    "_shoryuLw",
    "_shoryuRw",
    "_shoryu_w",
    "_shoryu2w",
    "_shoryu3w",
    "_tsshoryu",
    "_tshoryu2",
    "_tsshoryG",
    "_step_F00",
];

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
    // How far a clip goes forward with every tick.
    fn walk(&self, m: &[u8]) -> Result<Vec<i16>> {
        let slot = self.motion(m)?;
        let bank = if slot & 0x8000 != 0 { self.common } else { &self.own };
        let frames = bank.decode(bank.offsets[usize::from(slot & 0x7fff)])?;
        let mut prev = 0.;
        let step = |f| {
            let z = motion::pose(f, self.scale).0[2];
            (std::mem::replace(&mut prev, z) - z).round() as i16
        };
        Ok(frames.iter().map(step).collect())
    }
    fn stance_body(&self, m: &[u8]) -> Result<Vec<Body>> {
        let slot = self.motion(m)?;
        let bank = if slot & 0x8000 != 0 { self.common } else { &self.own };
        let frames = bank.decode(bank.offsets[(slot & 0x7fff) as usize])?;
        stance(&self.bones, self.scale, &frames)
    }
    // The clip and the body of a state away from standing and crouching.
    fn settle(&self, id: u16, state: &mut crate::book::State) -> Result<()> {
        let m = self.list.row(11, usize::from(id))?;
        let slot = self.motion(m)?;
        let bank = if slot & 0x8000 != 0 { self.common } else { &self.own };
        let frames = bank.decode(bank.offsets[usize::from(slot & 0x7fff)])?;
        let places: Vec<_> = frames.iter().map(|f| motion::pose(f, self.scale).0).collect();
        let step = |i: usize| {
            let (now, prev) = (places[i], places[i.saturating_sub(1)]);
            [(prev[0] - now[0]).round() as i16, (prev[2] - now[2]).round() as i16]
        };
        let length = u16::try_from(frames.len())?;
        state.end = if state.end == 0 { length } else { state.end.min(length) };
        state.step = Some(crate::book::StepMotion { slot, travel: (0..places.len()).map(step).collect() });
        state.body = stance(&self.bones, self.scale, &frames)?;
        Ok(())
    }
    // Where the hips and shoulders face in each pose, in degrees.
    fn yaw(&self, id: u16) -> Result<Vec<f32>> {
        let slot = self.motion(self.list.row(11, usize::from(id))?)?;
        let bank = if slot & 0x8000 != 0 { self.common } else { &self.own };
        let mut rig = self.bones[..21].to_vec();
        let frames = bank.decode(bank.offsets[usize::from(slot & 0x7fff)])?;
        let face = |f: &motion::Frame| {
            let (p, rot) = motion::pose(f, self.scale);
            turn(&mut rig, p, rot);
            let w = skeleton::world(&rig);
            let line = |k: usize| w[18][k] - w[15][k] + w[11][k] - w[7][k];
            line(14).atan2(line(12)).to_degrees()
        };
        let out: Vec<f32> = frames.iter().map(face).collect();
        ensure!(!out.is_empty(), "empty clip");
        Ok(out)
    }
    // Standing with the back turned, and the steps and turns out of it.
    fn turned(&self, other: Option<u16>) -> Result<BTreeMap<u16, crate::book::State>> {
        use crate::book::{DirectionChange, State, TURNED};
        let l = &self.list;
        let (base, crouch) = (h(l.0, 0x1c)?, h(l.0, 0x20)?);
        let stand = l.row(11, usize::from(base))?;
        let usual = l.turned_links(stand)?;
        let mut out = BTreeMap::new();
        let mut todo = VecDeque::from([base]);
        todo.extend(other);
        while let Some(id) = todo.pop_front() {
            if out.contains_key(&(id | TURNED)) {
                continue;
            }
            let m = l.row(11, usize::from(id))?;
            let yaw = self.yaw(id)?;
            let (rest, end) = if id == base { (base, 0) } else { l.exit(id, m)? };
            let home = other.filter(|&o| o == rest).unwrap_or(base);
            let front = self.yaw(home)?[0];
            let away = apart(yaw[0], front) < 90.;
            let last = yaw[yaw.len() - 1] + if away { 180. } else { 0. };
            let rest = if rest == id {
                id | TURNED
            } else if apart(last, front) > 90. {
                home | TURNED
            } else {
                home
            };
            let mut attacks = l.turned_links(m)?;
            if attacks.is_empty() {
                attacks.clone_from(&usual);
            }
            let mut state = State { step: None, body: vec![], grabs: vec![], attacks, next: vec![], end, rest, away };
            if rest != home {
                for c in l.cancels(m)? {
                    let code = u32_at(c, 0)?;
                    let directions = match code {
                        0x8001 | 0x8002 => code as u16,
                        1..=0x3ff => code as u16,
                        _ => continue,
                    };
                    let to = l.resolve(h(c, 8)?)?;
                    // Crouching with the back turned is not a state here.
                    if !l.behind(c)? || !l.neutral(to)? || l.exit(to, l.row(11, usize::from(to))?)?.0 == crouch {
                        continue;
                    }
                    let (first, last) = (h(c, 16)?, h(c, 18)?);
                    if first > last || to == id {
                        continue;
                    }
                    todo.push_back(to);
                    state.next.push(DirectionChange {
                        directions,
                        first,
                        last,
                        within: None,
                        to: to | TURNED,
                        side: 0,
                    });
                }
            }
            self.settle(id, &mut state)?;
            if away && let Some(step) = &mut state.step {
                step.travel.iter_mut().flatten().for_each(|v| *v = -*v);
            }
            out.insert(id | TURNED, state);
        }
        Ok(out)
    }
    // Follow the body through every string. A clip that starts the other
    // way round continues with the back to the opponent, and a move can
    // leave the fighter like that.
    fn follow_turns(
        &self,
        strikes: &mut BTreeMap<u16, Strike>,
        states: &BTreeMap<u16, crate::book::State>,
        openers: &[Link],
        floor: &[[Vec<Link>; 2]; 2],
        other: Option<u16>,
    ) -> Result<()> {
        use crate::book::TURNED;
        let base = h(self.list.0, 0x1c)?;
        let front = self.yaw(base)?[0];
        let ahead = states.iter().filter(|(_, s)| !s.away).flat_map(|(_, s)| &s.attacks).chain(openers);
        let behind = states.iter().filter(|(k, _)| **k & TURNED != 0).flat_map(|(_, s)| &s.attacks);
        let mut todo: VecDeque<(u16, Option<f32>)> = ahead.map(|l| (l.to, None)).collect();
        let mut later: VecDeque<_> = behind.map(|l| (l.to, Some(front + 180.))).collect();
        // From the floor only the limb tells where the opponent is.
        let front_floor = floor.iter().flat_map(|side| side[0].iter().map(|l| (l.to, None)));
        let back_floor = floor.iter().flat_map(|side| side[1].iter().map(|l| (l.to, Some(f32::NAN))));
        later.extend(front_floor.chain(back_floor));
        let mut seen = std::collections::BTreeSet::new();
        let known: std::collections::BTreeSet<u16> = strikes.keys().copied().collect();
        while let Some((id, before)) = todo.pop_front().or_else(|| later.pop_front()) {
            if !seen.insert(id) {
                continue;
            }
            let Some(m) = strikes.get_mut(&id) else { continue };
            let yaw = self.yaw(id)?;
            // An active limb tells it better than the twist of the body.
            let ahead: i32 = m.contacts.iter().map(|c| i32::from(c[2])).sum();
            let ahead = ahead / i32::try_from(m.contacts.len().max(1))?;
            m.away = before.is_some_and(|v| if ahead.abs() > 150 { ahead < 0 } else { apart(v, yaw[0]) > 120. });
            let turn = if m.away { 180. } else { 0. };
            let at = |t: u16| {
                let pose = m.poses.get(usize::from(t)).copied().unwrap_or(t).saturating_sub(1);
                yaw[usize::from(pose).min(yaw.len() - 1)] + turn
            };
            // A turn without a blow leads to the attacks of a turned fighter.
            if m.contacts.is_empty() && apart(at(m.end), front) > 115. {
                let mut links = self.list.turned_links(self.list.row(11, usize::from(id))?)?;
                links.retain(|l| known.contains(&l.to));
                let new = |l: &Link| !links.iter().any(|t| (t.buttons, t.directions) == (l.buttons, l.directions));
                let usual: Vec<_> = m.links.drain(..).filter(new).collect();
                m.links = links.into_iter().chain(usual).collect();
            }
            for link in m.links.iter().chain(&m.automatic).chain(m.landings.iter().map(|l| &l.input)) {
                todo.push_back((link.to, Some(at(link.switch.max(1)))));
            }
            let finish = at(m.end);
            if m.automatic.is_none() && m.rest == 0 {
                let goal = self.list.exit(id, self.list.row(11, usize::from(id))?)?.0;
                let home = other.filter(|&o| o == goal).unwrap_or(base);
                if apart(finish, self.yaw(home)?[0]) > 115. {
                    m.rest = home | TURNED;
                }
            }
            if m.away {
                m.travel.iter_mut().flatten().for_each(|v| *v = -*v);
                let ends = m.shafts.iter_mut().flatten();
                m.contacts.iter_mut().chain(ends).for_each(|c| (c[0], c[2]) = (-c[0], -c[2]));
            }
        }
        Ok(())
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
        let (first, last) = if l.taunt(m)? { (0, 0) } else { (h(m, 68)?, h(m, 70)?) };
        let last = last.max(first);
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
        // Devil Jin's beam and the fire of Jinpachi leave the body. They
        // reach further with every tick.
        let flight = match m[64] {
            0x75 => crate::book::LASER,
            0x72 => crate::book::FIREBALL,
            _ => 0,
        };
        let Baked { mut travel, lean, mut contacts, mut shafts, body: body_frames } =
            bake(&self.bones, self.scale, &frames, &poses, (first, last), m[64..68].try_into()?)?;
        // A leap has a speed of its own on top of the clip.
        let (speed, from, to) = l.speed(m)?;
        let mut done = 0;
        for (n, t) in (tick(from)..tick(to)).enumerate() {
            let Some(step) = travel.get_mut(usize::from(t)) else { break };
            let sum = (speed * (n + 1) as f32).round() as i16;
            step[1] += sum - done;
            done = sum;
        }
        if flight != 0 {
            shafts.clear();
        }
        // One of the beams is for an opponent on the floor.
        let height = if l.name(m)?.ends_with("beam_dw") { 250 } else { 1100 };
        // In a video of the disc the beam leaves the brow eight ticks after its event, 70 cm long, and grows by 50 cm a tick.
        let begun = l.beam(m)?.map_or(first, |b| b[0]);
        for (n, c) in contacts.iter_mut().enumerate().filter(|_| flight != 0) {
            let reach = if flight == crate::book::LASER {
                (usize::from(first) + n).checked_sub(usize::from(begun) + 8).map_or(300, |t| 700 + 500 * t)
            } else {
                (600 + 100 * n).min(3500)
            };
            *c = [0, height, reach.min(12000) as i16];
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
        links.extend(l.spins(m)?);
        links.iter_mut().for_each(remap);
        let mut motions = self.motions(m)?;
        motions.iter_mut().for_each(|t| remap(&mut t.input));
        let mut charge = l.charge(m)?;
        if let Some(link) = &mut charge {
            remap(link);
        }
        let mut steps = l.stance_steps(m)?;
        for step in &mut steps {
            remap(&mut step.input);
        }
        let mut landings = l.landings(id, m)?;
        // The steps in a stance have their own rules.
        landings.retain(|l| l.on < crate::book::HELD || !steps.iter().any(|s| s.input.to == l.input.to));
        landings.iter_mut().for_each(|l| remap(&mut l.input));
        let mut automatic = l.automatic(id, m)?;
        if let Some(link) = &mut automatic {
            remap(link);
        }
        let mut end = end;
        let mut rest = 0;
        if let Some(to) = l.preparation(m)? {
            let switch = end.saturating_sub(1);
            automatic = Some(Link { buttons: 0, directions: 0, first: switch, last: switch, switch, to });
        } else if automatic.is_none() {
            let (to, at) = l.exit(id, m)?;
            let switch = if at == 0 { end } else { tick(at).min(end) };
            if to == h(l.0, 0x20)? || l.neutral(to)? && l.posture(to)? {
                (end, rest) = (switch.max(last + 1), to);
            } else if to != id && l.neutral(to)? && !l.ordinary(to)? {
                // Something held on the pad is looked at first.
                let asks = landings.iter().any(|l| {
                    let i = l.input;
                    l.on >= crate::book::HELD && i.switch == switch && (i.first..=i.last).contains(&switch)
                });
                let switch = switch.saturating_sub(u16::from(!asks)).max(last);
                automatic = Some(Link { buttons: 0, directions: 0, first: switch, last: switch, switch, to });
            }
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
        let mut flashes = l.flashes(m)?;
        for flash in &mut flashes {
            flash.at = tick(flash.at);
        }
        Ok(Strike {
            away: false,
            flight,
            cues,
            flashes,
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
            motions,
            charge,
            landings,
            steps,
            automatic,
            rest,
            grabs: vec![],
            travel,
            contacts,
            shafts,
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
        // The last part can be a direction, held or, with one more bit, new.
        let turned = code >> 16 == 0x4000 && !prefix.is_empty() || code >> 16 == 0 && prefix.is_empty();
        let stick = turned && directions & 0x3ff != 0 && directions < 2 * crate::book::NEWLY;
        if !stick && (code >> 20 != 0x200 || buttons == 0 || directions > 0x3ff) {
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
    // The follow-ups of a move on a motion of the stick or on a direction that
    // begins during it. Those that are only held are with the landings.
    fn motions(&self, m: &[u8]) -> Result<Vec<Sequence>> {
        let l = &self.list;
        let mut out = vec![];
        let mut after = 0;
        for c in l.cancels(m)? {
            let open = l.opens(m, c, &mut after)?;
            let (code, to) = (u32_at(c, 0)?, h(c, 8)?);
            let timed = (0x8007..0x9000).contains(&code) || code >> 10 == 1;
            if !timed || to >= 0x8000 || h(c, 16)? > h(c, 18)? || h(c, 18)? > 255 || h(c, 20)? > 255 {
                continue;
            }
            // Requirement 149 with a zero is an ordinary fight.
            let q = index(c, 4)?;
            let asks = if q == 0 { vec![] } else { l.requirements(q)? };
            if !asks.iter().all(|r| r.0 >= 0x8000 || matches!(r, (0 | 149, 0)) || *r == (141, l.1))
                || !l.playable(to, l.row(11, usize::from(to))?)?
            {
                continue;
            }
            if let Some(mut t) = self.sequence(c)? {
                t.input.first = if after == 0 { t.input.first } else { open };
                if t.input.first <= t.input.last {
                    out.push(t);
                }
            }
        }
        Ok(out)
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
            let clip = h(c, 8)?;
            if clip >= 0x8000 {
                continue;
            }
            let Some(part) = self.part(clip, None, true)? else { continue };
            let decode = |slot: u16| {
                let bank = if slot & 0x8000 != 0 { self.common } else { &self.own };
                bank.decode(bank.offsets[(slot & 0x7fff) as usize])
            };
            let ground = |f: &motion::Frame| {
                let (p, _) = motion::pose(f, self.scale);
                [p[0].round() as i16, p[2].round() as i16]
            };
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
                // Some have a throw of their own for an escape.
                escape: if part.escapes.is_empty() { escape } else { 4 },
                grab: slot,
                range: h(condition, 2)?,
                travel,
                end: l.duration(grab)?.min(600).max(h(grab, 70)?.saturating_add(1)),
                first: h(grab, 68)?,
                last: h(grab, 70)?,
                target: if approach == 20 { crate::book::STANDING } else { approach as u8 },
                ..part
            }));
        }
        Ok(None)
    }
    // The clip of the one who is held. Most pairs share a name. A blow in a
    // tackle names the clip as its reaction.
    fn receiver(&self, clip: u16) -> Result<Option<u16>> {
        let l = &self.list;
        let m = l.row(11, usize::from(clip))?;
        let name = l.name(m)?;
        // Both halves of King's stf_n1 and leg4_en1 have numbers.
        let numbered = |n, y| name.rsplit_once(n).map(|(base, part)| format!("{base}{y}{part}"));
        let names = [victim_name(name), Some(format!("{name}_y")), numbered("_n", "_y"), numbered("_en", "_ey")];
        for want in names.iter().flatten() {
            for id in clip + 1..=clip + 6 {
                if l.row(11, usize::from(id)).is_ok_and(|r| l.name(r).ok() == Some(want.as_str())) {
                    return Ok(Some(id));
                }
            }
        }
        if index(m, 32)? == 0 {
            return Ok(None);
        }
        let id = h(l.row(0, index(l.hit(m)?, 8)?)?, 52)?;
        Ok((id != 0 && id < 0x8000 && l.name(l.row(11, usize::from(id))?)?.ends_with('y')).then_some(id))
    }
    // Where the clip of the one who is held stops in the air, or folded up,
    // another one lets the body down: hp_y goes on as hp_yE.
    fn tail(&self, id: u16) -> Result<Option<u16>> {
        let l = &self.list;
        let m = l.row(11, usize::from(id))?;
        // Jack-5's longest toss has no end of its own, but comes down as his others.
        if l.name(m)? == "houriG_yBr" {
            return Ok(Some(id + 1));
        }
        let to = h(l.cancels(m)?.last().context("no end entry")?, 8)?;
        let goes_on = to < 0x8000 && l.name(l.row(11, usize::from(to))?)?.strip_suffix('E') == Some(l.name(m)?);
        Ok(goes_on.then_some(to))
    }
    // The chords of an input inside a throw, the direction and the time for all.
    fn keys(&self, code: u32) -> Result<Option<(Vec<u16>, u16, u16)>> {
        let l = &self.list;
        if !(0x8007..0x9000).contains(&code) {
            let buttons = if code >> 16 == 0x30 { 3 } else { (code >> 16) as u16 & 15 };
            let directions = code as u16 & 0x3ff;
            let direct = matches!(code >> 24, 0x10 | 0x20) || code >> 16 == 0x30 || (1..0x800).contains(&code);
            let keys = if buttons == 0 { vec![] } else { vec![buttons] };
            return Ok((direct && (buttons != 0 || directions != 0)).then_some((keys, directions, 0)));
        }
        let header = l.row(13, (code - 0x8007) as usize)?;
        let (ticks, count, start) = (h(header, 0)?, usize::from(h(header, 2)?), index(header, 4)?);
        let (mut keys, mut directions) = (vec![], 0);
        for i in 0..count {
            let key = u32_at(l.row(14, start + i)?, 0)?;
            if key >> 28 == 4 {
                continue;
            }
            let buttons = (key >> 16) as u16 & 15;
            if buttons == 0 {
                return Ok(None);
            }
            keys.push(buttons);
            directions = if key & 0x3ff == 32 { 0 } else { key as u16 & 0x3ff };
        }
        Ok((!keys.is_empty() && keys.len() <= 8).then_some((keys, directions, ticks)))
    }
    // What follows a clip of a throw. The targets are move IDs until
    // `chains` turns them into places.
    fn followers(&self, clip: u16, victim: Option<u16>) -> Result<(Vec<Chain>, Vec<Chain>, Vec<Then>)> {
        let l = &self.list;
        let (mut next, mut escapes, mut then) = (vec![], vec![], vec![]);
        for c in l.cancels(l.row(11, usize::from(clip))?)? {
            let (code, to) = (u32_at(c, 0)?, h(c, 8)?);
            if to >= 0x8000 || to == clip || l.ordinary(to)? {
                continue;
            }
            let guard = match l.requirements(index(c, 4)?)?.as_slice() {
                _ if l.always(c)? => None,
                // The side the victim guards.
                [(183, side), ..] => Some(*side as u8),
                [(109, _)] => Some(crate::book::HELPLESS),
                all if all.iter().all(|r| *r == (141, l.1)) => None,
                _ => continue,
            };
            let switch = h(c, 20)?;
            if matches!(code, 0 | 0x8000) {
                then.push(Then { at: switch, to, guard });
            } else if let Some((keys, directions, ticks)) = self.keys(code)?
                && guard.is_none()
            {
                next.push(Chain { keys, directions, ticks, first: h(c, 16)?, last: h(c, 18)?, switch, to });
            }
        }
        let table = victim.map(|id| l.cancels(l.row(11, usize::from(id))?)).transpose()?;
        for c in table.into_iter().flatten() {
            let to = h(c, 8)?;
            let to = if (0x8000..0x8020).contains(&to) { h(l.0, 0x18 + 4 * usize::from(to & 0x7fff))? } else { to };
            let requirements = l.requirements(index(c, 4)?)?;
            // 104 and 105 are a press of the left and the right hand, 106 of
            // both, 107 any input of the one who is held. The clips of the
            // grabs agree: 104 answers those named L, 105 those named R.
            if to >= 0x8000
                || l.ordinary(to)?
                || requirements.is_empty()
                || !requirements.iter().all(|r| matches!(r.0, 104..=107))
            {
                continue;
            }
            let input = match (u32_at(c, 0)?, requirements[0].0) {
                (0, 104) => Some((vec![1], 0, 0)),
                (0, 105) => Some((vec![2], 0, 0)),
                (0, 106) => Some((vec![3], 0, 0)),
                (0, _) => None,
                (code, _) => self.keys(code)?,
            };
            if let Some((keys, directions, ticks)) = input {
                let (first, last, switch) = (h(c, 16)?, h(c, 18)?, h(c, 20)?);
                // The original buffers the input for a moment.
                let last = last.max((last + 8).min(switch));
                escapes.push(Chain { keys, directions, ticks, first, last, switch, to });
            }
        }
        Ok((next, escapes, then))
    }
    // One clip of a throw with both of its actors. Without a clip for the
    // victim the pose before goes on.
    fn part(&self, clip: u16, held: Option<&motion::Frame>, opening: bool) -> Result<Option<Throw>> {
        let l = &self.list;
        let m = l.row(11, usize::from(clip))?;
        let receiver = self.receiver(clip)?;
        let decode = |slot: u16| {
            let bank = if slot & 0x8000 != 0 { self.common } else { &self.own };
            bank.decode(bank.offsets[(slot & 0x7fff) as usize])
        };
        let attacker = self.motion(m)?;
        let body = decode(attacker)?;
        let mut victim = match (receiver, held) {
            (Some(id), _) => decode(self.motion(l.row(11, usize::from(id))?)?)?,
            (None, Some(pose)) => vec![*pose],
            (None, None) => return Ok(None),
        };
        let tail = receiver.map(|id| self.tail(id)).transpose()?.flatten();
        let landing = victim.len() as u16;
        if let Some(id) = tail {
            let [x, z] = victim.last().map(|f| [0, 2].map(|k| f[0][k] + f[1][k])).context("empty throw")?;
            // It starts at the place where the clip before has ended.
            victim.extend(decode(self.motion(l.row(11, usize::from(id))?)?)?.into_iter().map(|mut f| {
                f[0][0] += x;
                f[0][2] += z;
                f
            }));
        }
        let (next, escapes, then) = self.followers(clip, receiver)?;
        let ground = |f: &motion::Frame| {
            let (p, _) = motion::pose(f, self.scale);
            [p[0].round() as i16, p[2].round() as i16]
        };
        // A throw that goes on holds the last pose of the shorter clip.
        let whole = !next.is_empty() || !then.is_empty() || receiver.is_none();
        let last = victim.last().context("empty throw")?;
        let count = if whole { body.len() } else { body.len().min(victim.len()) };
        let path: Vec<_> = body
            .iter()
            .take(count)
            .enumerate()
            .map(|(i, a)| [ground(a), ground(victim.get(i).unwrap_or(last))])
            .collect();
        ensure!(!path.is_empty(), "empty throw");
        let base = if index(m, 32)? == 0 { 0 } else { u8::try_from(index(l.hit(m)?, 4)?).unwrap_or(0) };
        let mut hits = vec![];
        // Basic throws often carry damage on the attacking track.
        // Rear grabs and some special throws use the receiving track.
        let other = receiver.map(|id| l.row(11, usize::from(id))).transpose()?;
        let after = tail.map(|id| l.row(11, usize::from(id))).transpose()?;
        for (track, opcode, start) in [(Some(m), 0x803b, 0), (other, 0x803c, 0), (after, 0x803c, landing)] {
            let Some(track) = track.filter(|t| index(t, 48).is_ok_and(|i| i != u32::MAX as usize)) else { continue };
            for cmd in l.table(8)?.as_chunks::<8>().0.iter().skip(index(track, 48)?) {
                let frame = h(cmd, 0)?;
                if frame == 0 {
                    break;
                }
                let frame = frame.saturating_add(start);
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
        if hits.is_empty() && (base > 0 || opening && next.is_empty() && then.is_empty()) {
            // A later part can cut the clip short.
            let switches = next.iter().map(|c| c.switch).chain(then.iter().map(|t| t.at));
            let cut = switches.filter(|&t| t != 0).min().map_or(path.len(), |t| path.len().min(usize::from(t)));
            hits.push(((cut * 2 / 3) as u16, if base == 0 { 35 } else { base }));
        }
        // COM 0x8153 selects the shared throw camera. Read it
        // independently of damage, which may live on the other actor.
        let mut camera = None;
        if index(m, 48)? != u32::MAX as usize {
            for row in l.table(8)?.as_chunks::<8>().0.iter().skip(index(m, 48)?) {
                if h(row, 0)? == 0 {
                    break;
                }
                if h(row, 2)? == 0x8153 {
                    camera = Some(h(row, 4)?);
                    break;
                }
            }
        }
        let flashes = [l.flashes(m)?, other.map_or(Ok(vec![]), |m| l.flashes(m))?];
        let input = Link { buttons: 0, directions: 0, first: 0, last: 0, switch: 0, to: clip };
        Ok(Some(Throw {
            flashes,
            command: Sequence { states: vec![], prefix: vec![], ticks: 0, input },
            escape: 4,
            grab: attacker,
            range: 0,
            end: 1,
            travel: vec![],
            first: 0,
            last: 0,
            attacker,
            camera,
            victim,
            path,
            hits,
            target: crate::book::STANDING,
            others: vec![],
            around: [None; 3],
            lead: None,
            clip,
            next,
            escapes,
            then,
        }))
    }
    // Add the throws that follow another one, and the pairs a grab has for
    // the back and the sides.
    fn chains(&self, throws: &mut Vec<Throw>) -> Result<()> {
        let l = &self.list;
        let mut sides = BTreeMap::new();
        for k in 0..throws.len() {
            let grab = throws[k].command.input.to;
            if throws[k].target != crate::book::STANDING {
                continue;
            }
            for slot in 0..3u16 {
                for approach in [3 + slot, 21 + slot] {
                    let key = (grab, approach);
                    let place = match sides.entry(key) {
                        std::collections::btree_map::Entry::Occupied(known) => *known.get(),
                        std::collections::btree_map::Entry::Vacant(new) => {
                            let command = throws[k].command.clone();
                            let found = self.throw(l.row(11, usize::from(grab))?, command, approach)?;
                            let place = found.map(|mut t| -> Result<u16> {
                                t.command.input.buttons = 0;
                                throws.push(t);
                                Ok(u16::try_from(throws.len() - 1)?)
                            });
                            *new.insert(place.transpose()?)
                        }
                    };
                    let around = &mut throws[k].around[usize::from(slot)];
                    *around = around.or(place);
                }
            }
        }
        let mut known: BTreeMap<(u16, Option<usize>), Option<u16>> = BTreeMap::new();
        // The throw whose last pose a part without a victim holds. Such parts
        // can lead to each other.
        let mut roots: Vec<usize> = (0..throws.len()).collect();
        let mut k = 0;
        while k < throws.len() {
            let root = roots[k];
            let mut place = |to: u16, at: u16, last: Option<u16>, throws: &mut Vec<Throw>| -> Result<Option<u16>> {
                if let Some(&place) = known.get(&(to, None)).or_else(|| known.get(&(to, Some(root)))) {
                    return Ok(place);
                }
                let (mut part, mut key) = (self.part(to, None, false)?, (to, None));
                if part.is_none() {
                    // Only a body on the floor stays as it is.
                    let body = &throws[k].victim;
                    let end = body.len().min(throws[k].path.len());
                    let at = if at == 0 { end } else { usize::from(at).min(end) };
                    let pose = body[at.saturating_sub(1)];
                    if pose[0][1] + pose[1][1] < 550. {
                        part = self.part(to, Some(&pose), false)?;
                    }
                    key = (to, Some(root));
                }
                let place = part.map(|mut t| -> Result<u16> {
                    // The last hand of the input is the one to catch.
                    t.escape = match last.map(|b| b & 3) {
                        _ if !t.escapes.is_empty() => 4,
                        None => 4,
                        Some(0) => 3,
                        Some(hand) => hand,
                    };
                    roots.push(if key.1.is_some() { root } else { throws.len() });
                    throws.push(t);
                    Ok(u16::try_from(throws.len() - 1)?)
                });
                let place = place.transpose()?;
                known.insert(key, place);
                Ok(place)
            };
            let mut next = vec![];
            for mut c in std::mem::take(&mut throws[k].next) {
                if let Some(to) = place(c.to, c.switch, c.keys.last().copied(), throws)? {
                    c.to = to;
                    next.push(c);
                }
            }
            let mut escapes = vec![];
            for mut c in std::mem::take(&mut throws[k].escapes) {
                if let Some(to) = place(c.to, c.switch, None, throws)? {
                    c.to = to;
                    escapes.push(c);
                }
            }
            let mut then = vec![];
            for mut c in std::mem::take(&mut throws[k].then) {
                if let Some(to) = place(c.to, c.at, None, throws)? {
                    c.to = to;
                    then.push(c);
                }
            }
            let t = &mut throws[k];
            (t.next, t.escapes, t.then) = (next, escapes, then);
            k += 1;
        }
        Ok(())
    }
    // All pairs of a grab from the front. The first is the usual one.
    fn throws(&self, id: u16, command: &Sequence) -> Result<Vec<Throw>> {
        use crate::book::{CROUCHING, FALLING, FLOOR, STANDING};
        // A run can come before the grab.
        let lead = self.list.lead(id)?;
        let grab = self.list.row(11, usize::from(lead.map_or(id, |(grab, _)| grab)))?;
        let mut out = vec![];
        // After a hit the pair starts at once, and nothing breaks it.
        if lead.is_none() && h(grab, 68)? == 0 {
            out.extend(self.part(id, None, true)?.map(|part| Throw {
                command: command.clone(),
                escape: 4,
                grab: part.attacker,
                range: 10_000,
                travel: vec![[0; 2]; 3],
                first: 0,
                last: 1,
                end: 2,
                target: STANDING,
                ..part
            }));
            return Ok(out);
        }
        // 20 is a tackle from the front.
        for target in [STANDING, 20, CROUCHING].into_iter().chain(FLOOR).chain([FALLING]) {
            out.extend(self.throw(grab, command.clone(), u16::from(target))?);
        }
        if let Some((_, ticks)) = lead {
            let from = self.list.row(11, usize::from(id))?;
            let slot = self.motion(from)?;
            let run = self.walk(from)?;
            for t in &mut out {
                let run = run.iter().chain(run.last()).cycle().take(usize::from(ticks));
                t.travel = run.map(|&z| [0, -z]).chain(std::mem::take(&mut t.travel)).collect();
                (t.first, t.last, t.end) = (t.first + ticks, t.last + ticks, t.end + ticks);
                t.lead = Some((slot, ticks));
            }
        }
        Ok(out)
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
            let mut clip = json!({"slot":slot,"frames":frames,"voice":voice,"cues":cues,"text":subtitles,"tracks":tracks,"flashes":l.flashes(m)?,"beam":l.beam(m)?});
            if let Some(&other) = partners.get(name) {
                let id = self.motion(other)?;
                let bank = if id & 0x8000 != 0 { self.common } else { &self.own };
                let body = bank.decode(bank.offsets[usize::from(id & 0x7fff)])?;
                ensure!(body.len() == frames && frames > 0, "mismatched partner motion for {name}");
                let file = format!("t5/victory/{fighter:02}_{slot:04}.t5");
                let mut payload = b"T5VP".to_vec();
                payload.extend(postcard::to_allocvec(&body)?);
                files.write(&file, &payload)?;
                clip["partner"] = json!({"slot":h(other,8)?, "file":file, "tracks":l.scene_tracks(other)?, "flashes":l.flashes(other)?});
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
        let mut openers = l.links(stand)?;
        openers.splice(0..0, l.jumps(&openers)?);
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
            if !STEP_IN.iter().any(|suffix| name.ends_with(suffix)) && !name.contains("_hadoh") {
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
                    [0, step]
                })
                .collect();
            state.step = Some(crate::book::StepMotion { slot, travel });
        }
        // A tap of forward or back goes on as a step of that many ticks.
        let stride = |code: u32| -> Result<u16> {
            let c = cancels.iter().rev().find(|c| u32_at(c, 0).ok() == Some(code)).context("missing movement")?;
            for c in l.cancels(l.row(11, index(c, 8)?)?)? {
                if u32_at(c, 0)? == 0x20 && h(c, 8)? < 0x8000 && l.name(l.row(11, index(c, 8)?)?)?.ends_with("Mv") {
                    return Ok(h(c, 18)? + 1);
                }
            }
            Ok(0)
        };
        let stride = [stride(0x40)?, stride(0x10)?];
        // The first steps and those that repeat.
        let pace = |code: u32| -> Result<[Vec<i16>; 2]> {
            let c = cancels.iter().rev().find(|c| u32_at(c, 0).ok() == Some(code)).context("missing movement")?;
            let m = l.row(11, index(c, 8)?)?;
            let next = l.cancels(m)?.last().map(|c| h(c, 8)).transpose()?.filter(|&id| id < 0x8000);
            let next = next.map(|id| self.walk(l.row(11, usize::from(id))?)).transpose()?;
            Ok([self.walk(m)?, next.unwrap_or_default()])
        };
        let pace = [pace(0x40)?, pace(0x10)?];
        let side = |code: u32| -> Result<Vec<Link>> {
            // Requirement 115 is standing on the left of the screen.
            for c in &cancels {
                if u32_at(c, 0)? == code && l.requirements(index(c, 4)?)?.first().is_some_and(|q| q.0 == 115) {
                    return l.sidestep(l.resolve(h(c, 8)?)?);
                }
            }
            Ok(vec![])
        };
        let sidestep = [side(0x8004)?, side(0x8003)?];
        let mut jump: [Vec<Link>; 4] = Default::default();
        for (n, id) in l.leaps()?.into_iter().enumerate() {
            if let Some(id) = id {
                jump[n] = l.aloft(id, n == 3)?;
            }
        }
        states.extend(self.turned(other)?);
        let mut todo: VecDeque<_> = states.values().flat_map(|s| s.attacks.iter().map(|l| l.to)).collect();
        todo.extend(sidestep.iter().chain(&jump).flatten().map(|l| l.to));
        todo.extend(openers.iter().map(|l| l.to));
        let floor = l.floor()?;
        todo.extend(floor.iter().flatten().flatten().map(|l| l.to));
        let mut run = crate::book::Run {
            links: l.run_links(stand)?,
            tackle: None,
            ram: l.running("sRUN__03F", 32)?,
            stomp: l.running("sRUN__03F", 101)?,
        };
        todo.extend(run.links.iter().map(|l| l.to).chain([run.ram, run.stomp].into_iter().filter(|&id| id != 0)));
        let mut techniques = vec![];
        let mut throws = vec![];
        // A timed command can belong to a walking or crouching state.
        // Preserve those restrictions while sharing the paired motion data.
        let mut entries = BTreeMap::new();
        let mut sequences: Vec<Sequence> = Vec::new();
        let base = h(l.0, 0x1c)?;
        let own = states.keys().copied().filter(|&k| k != base && k & crate::book::TURNED == 0);
        for state in std::iter::once(base).chain(own) {
            for c in l.cancels(l.row(11, usize::from(state))?)? {
                let code = u32_at(c, 0)?;
                if !l.entry(c)? || h(c, 8)? >= 0x8000 {
                    continue;
                }
                // Plain inputs of the other states are in their own tables,
                // except for the grabs of a crouching fighter.
                if state != base && !(0x8007..0x9000).contains(&code) {
                    let id = h(c, 8)?;
                    let m = l.row(11, usize::from(l.lead(id)?.map_or(id, |(grab, _)| grab)))?;
                    if h(m, 68)? == 0 || index(l.row(2, index(m, 32)?)?, 4)? <= 255 {
                        continue;
                    }
                    // An earlier input of the same table comes first.
                    let list = l.cancels(l.row(11, usize::from(state))?)?;
                    let covers = |e: &&[u8]| -> Result<bool> {
                        let (a, b) = (code & 0x3ff, u32_at(e, 0)? & 0x3ff);
                        let same = u32_at(e, 0)? >> 16 == code >> 16 && (a == 0 || b == 0 || a & b != 0);
                        Ok(same && l.entry(e)?)
                    };
                    let earlier = list.iter().take_while(|e| e.as_ptr() != c.as_ptr());
                    if earlier.map(covers).collect::<Result<Vec<_>>>()?.contains(&true) {
                        continue;
                    }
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
            // A motion alone is for the states that list it.
            if command.states.first() == Some(&base) && command.input.buttons != 0 {
                command.states.clear();
            }
            let id = l.lead(command.input.to)?.map_or(command.input.to, |(grab, _)| grab);
            let m = l.row(11, usize::from(id))?;
            // A motion alone can begin a wind-up or a step.
            if command.input.buttons == 0 {
                if !command.prefix.is_empty() && l.playable(id, m)? {
                    todo.push_back(id);
                    techniques.push(command);
                }
                continue;
            }
            if h(m, 68)? == 0 {
                continue;
            }
            if index(l.row(2, index(m, 32)?)?, 4)? > 255 {
                let mut pairs = self.throws(command.input.to, &command)?.into_iter();
                if let Some(t) = pairs.next() {
                    throws.push((t, pairs.collect::<Vec<_>>()))
                }
            } else if !command.prefix.is_empty() {
                todo.push_back(id);
                techniques.push(command);
            }
        }
        // Test the most specific input before the catch-all front grab.
        throws.sort_by_key(|(t, _)| {
            let c = &t.command;
            std::cmp::Reverse((c.prefix.len(), c.input.directions != 0, !c.states.is_empty()))
        });
        let (mut throws, others): (Vec<_>, Vec<_>) = throws.into_iter().unzip();
        for (k, pairs) in others.into_iter().enumerate() {
            for t in pairs {
                let place = u16::try_from(throws.len())?;
                throws[k].others.push(place);
                throws.push(t);
            }
        }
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
            todo.extend(strike.motions.iter().map(|t| t.input.to));
            todo.extend(strike.steps.iter().map(|step| step.input.to));
            todo.extend(strike.parries.iter().map(|p| p.to));
            todo.extend(strike.landings.iter().map(|l| l.input.to));
            for link in [strike.automatic, strike.charge].into_iter().flatten() {
                todo.push_back(link.to);
            }
            if strike.rest != 0 && !states.contains_key(&strike.rest) {
                for (id, mut state) in l.posture_states(strike.rest, &states)? {
                    todo.extend(state.attacks.iter().map(|l| l.to));
                    self.settle(id, &mut state)?;
                    states.insert(id, state);
                }
            }
            strikes.insert(id, strike);
        }
        ensure!(!strikes.is_empty(), "no strikes");
        let mut known = BTreeMap::new();
        let mut hold = |id: u16| -> Result<Vec<Link>> {
            let mut out = vec![];
            for mut link in l.holds(l.row(11, usize::from(id))?)? {
                let hand = match known.get(&link.to) {
                    Some(&hand) => hand,
                    None => {
                        let command = Sequence { states: vec![], prefix: vec![], ticks: 0, input: link };
                        let mut hand = None;
                        for mut t in self.throws(link.to, &command)? {
                            // No press alone can start it.
                            t.command.input.buttons = 0;
                            let place = u16::try_from(throws.len())?;
                            match hand {
                                None => hand = Some(place),
                                Some(first) => throws[usize::from(first)].others.push(place),
                            }
                            throws.push(t);
                        }
                        known.insert(link.to, hand);
                        hand
                    }
                };
                if let Some(hand) = hand {
                    link.to = hand;
                    out.push(link);
                }
            }
            Ok(out)
        };
        self.follow_turns(&mut strikes, &states, &openers, &floor, other)?;
        for (&id, strike) in &mut strikes {
            strike.grabs = hold(id)?;
        }
        for (&id, state) in states.iter_mut().filter(|(k, s)| !s.body.is_empty() && **k & crate::book::TURNED == 0) {
            state.grabs = hold(id)?;
        }
        let tackle = l.running("sRUN__01F", 97)?;
        if tackle != 0 {
            let input = Link { buttons: 0, directions: 0, first: 0, last: 0, switch: 0, to: tackle };
            let command = Sequence { states: vec![], prefix: vec![], ticks: 0, input };
            for t in self.throws(tackle, &command)? {
                let place = u16::try_from(throws.len())?;
                match run.tackle {
                    None => run.tackle = Some(place),
                    Some(first) => throws[usize::from(first)].others.push(place),
                }
                throws.push(t);
            }
        }
        self.chains(&mut throws)?;
        let alternate = if let Some(state) = other {
            let idle = l.row(11, usize::from(state))?;
            let graph = states.get(&state).context("missing alternate stance")?;
            let walk = |direction| -> Result<_> {
                let link = graph.next.iter().find(|c| c.directions == direction).context("missing stance walk")?;
                Ok((link.to, self.motion(l.row(11, usize::from(link.to))?)?))
            };
            let mut after = Vec::new();
            for (&id, strike) in &strikes {
                if strike.rest & crate::book::TURNED != 0 {
                    continue;
                }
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
        // What the receiver of a blow shows, by the motion of the reaction.
        let mut marks = BTreeMap::new();
        for m in l.table(11)?.as_chunks::<76>().0 {
            let list = l.flashes(m)?;
            if !list.is_empty()
                && let Ok(motion) = self.motion(m)
            {
                marks.entry(motion).or_insert(list);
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
                clip.flashes = marks.get(&id).cloned().unwrap_or_default();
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
            stride,
            pace,
            dash: [movement(0x8001)?, movement(0x8002)?],
            win: special("_Win_A")?,
            win_flight: Default::default(),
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
            sidestep,
            jump,
            floor,
            run,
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
    let source = Source { list: List(&data, number(n)), own, common, slots, scale: skeleton::scale(model[3])?, bones };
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
    let mut flashes = crate::flashes::add(disc, &fighters, &scenes, files)?;
    let mut arenas = vec![];
    let mut props = vec![];
    for i in 0..arena::ARENAS {
        let stage = file(disc, 1113 + i * 4)?;
        let s = sections(&stage)?;
        let wall = s.get(15).context("no collision section")?;
        arenas.push(if s.get(16) == Some(wall) { vec![] } else { walls(wall)? });
        let glb = files.read(&format!("t5/arenas/{i:02}.glb"))?;
        let places = s.get(6).context("no break scripts")?;
        props.push(crate::props::read(places, wall, &glb).with_context(|| format!("reading props of arena {i}"))?);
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
        let mut books = crate::guests::add(from, files, &common, like, &mut index, &mut flashes)?;
        fighters.append(&mut books);
    }
    if let Some(from) = guests.1 {
        let like = fighters.first().context("no fighters")?;
        let mut books = crate::guests::visitors(from, files, &common, like, &mut index, &mut flashes)?;
        fighters.append(&mut books);
    }
    let combat = Combat { fighters, arenas, solid, props, common: bytes, flashes, cries: crate::effects::cries(disc)? };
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
    let list = List(&data, u16::MAX);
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
    /// `OK_T5_ISO` is the disc. Whoever is thrown must not stop in the air or folded up.
    #[test]
    fn thrown_bodies_come_down() -> Result<()> {
        let Some(path) = std::env::var_os("OK_T5_ISO") else { return Ok(()) };
        let image = ok_converter_common::disc::Disc::open_path(std::path::Path::new(&path))?;
        let disc = Disc::open(image.data()?)?;
        let bytes = common(&disc)?;
        let common = Bank::parse(&bytes)?;
        let files = ok_converter_common::io::StdFs(std::env::temp_dir().join("ok_t5_throws"));
        for (name, range) in FIGHTERS {
            let (book, _) = fighter(&disc, &common, range.start, &files)?;
            for t in &book.throws {
                let hips = t.victim.last().map_or(0., |f| f[0][1] + f[1][1]);
                // A throw that goes on may hold the body up. 550 is where a crouch begins.
                let goes_on = !t.next.is_empty() || !t.then.is_empty();
                ensure!(goes_on || !(230. ..550.).contains(&hips) && hips < 1200., "{name} {}: {hips}", t.clip);
                // Nobody lies still through a whole clip while the other one works. Lei staggers beside them.
                ensure!(goes_on || t.victim.len() > 1 || t.path.len() < 100, "{name} {} has no victim", t.clip);
            }
        }
        Ok(())
    }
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
        assert!(List(&[], 0).table(11).is_err());
        let mut data = vec![0; BASE + 75];
        data[0x180 + 11 * 8 + 4] = 1;
        assert!(List(&data, 0).row(11, 0).is_err());
        data.push(0);
        assert_eq!(List(&data, 0).row(11, 0).ok().map(|r| r.len()), Some(76));
        assert!(List(&data, 0).row(11, 1).is_err());
        assert!(walls(b"MHO").is_err());
    }
}
