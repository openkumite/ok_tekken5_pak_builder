//! The command lists of Tekken Tag Tournament for the practice mode. Its
//! disc has names and keys only. The demonstrations are made here and tried
//! with the rules that the game itself reads the pads with.
use crate::book::{Book, Command, Recording};
use crate::button::{DOWN, LEFT, RIGHT, UP};
use crate::moves;
use anyhow::{Context, Result, ensure};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Lists {
    lists: Vec<List>,
}
#[derive(Deserialize)]
struct List {
    moves: Vec<(u8, String, String)>,
}

impl Lists {
    /// The list of one fighter. Throws have the group 2.
    pub fn one(moves: Vec<(u8, String, String)>) -> Self {
        Self { lists: vec![List { moves }] }
    }
}

const DB: u16 = DOWN | LEFT;
const DF: u16 = DOWN | RIGHT;
const ARROWS: [u16; 8] = [DB, DOWN, DF, LEFT, RIGHT, UP | LEFT, UP, UP | RIGHT];
// The end of a move plays out before the next demonstration.
const REST: u8 = 90;
const SURE: &[&str] = &["Button sequence mapped", "Throw input"];

/// One arrow, or one press of buttons.
#[derive(Clone, Copy, PartialEq)]
enum Key {
    Neutral,
    Way { pad: u16, held: bool },
    Press(u16),
}

// The text before the keys, the notation of Tekken 5 and the keys.
fn notation(text: &str) -> (String, String, Vec<Key>) {
    let (mut words, mut out, mut keys) = (String::new(), String::new(), vec![]);
    let mut chars = text.chars();
    // An alternative in brackets is text to the demonstration.
    let mut aside = false;
    while let Some(c) = chars.next() {
        let code = c as u32;
        let key = match code {
            0xfc => continue,
            0xff => {
                // 0xff 'n' ends the words. The other marks have no letter.
                if chars.clone().next() == Some('n') {
                    chars.next();
                }
                continue;
            }
            0xdb => {
                out.push('☆');
                Key::Neutral
            }
            0xdc..=0xeb => {
                let n = code - 0xdc;
                out.extend(char::from_u32(0xe000 + n));
                Key::Way { pad: ARROWS[n as usize % 8], held: n > 7 }
            }
            0xed..=0xfb => {
                out.extend(char::from_u32(0xe014 + code - 0xec));
                Key::Press((code - 0xec) as u16)
            }
            _ => {
                aside |= c == '(';
                if keys.is_empty() && !aside {
                    words.push(c);
                }
                out.push(c);
                continue;
            }
        };
        if !aside {
            keys.push(key);
        }
    }
    (words.trim().into(), out.trim().into(), keys)
}

#[derive(Clone, Default)]
struct Tape {
    pads: Vec<(u16, u8)>,
    cues: Vec<u8>,
}
impl Tape {
    fn add(&mut self, pad: u16, ticks: u8, cues: u8) {
        self.pads.push((pad, ticks));
        self.cues.push(cues);
    }
    fn command(self, name: &str, notation: &str, prerequisites: Vec<u16>, distance: u16) -> Command {
        let run = Recording { setup: 0, start: 0, timing: 0, distance, pads: self.pads, cues: self.cues };
        Command { name: name.into(), notation: notation.into(), prerequisites, drill: 0, recordings: vec![run] }
    }
    // Everything here reads as the game wants it.
    fn works(&self, book: &Book, distance: u16) -> bool {
        let mut t = self.clone();
        t.add(0, REST, 0);
        SURE.contains(&moves::status(book, &t.command("", "", vec![], distance)))
    }
}

// What the body does before the first key.
fn setup(words: &str) -> Option<Tape> {
    let mut t = Tape::default();
    t.add(0, 2, 0);
    match words {
        "" | "Approach enemy" | "Back towards enemy" | "During enemy's attack" => {}
        w if w.starts_with("From ") => {}
        "While crouching" => t.add(DOWN, 17, 0),
        "While rising" => {
            t.add(DOWN, 17, 0);
            t.add(0, 3, 0);
        }
        "During sidestep" => {
            t.add(UP, 2, 0);
            t.add(0, 8, 0);
        }
        _ => return None,
    }
    Some(t)
}

// The tape after these keys. Each press waits as long as its move needs.
fn play(book: &Book, start: &Tape, keys: &[Key], crouched: bool, distance: u16) -> Tape {
    let mut tape = start.clone();
    let mut way = 0;
    let mut fresh = 0;
    let mut pressed = false;
    let mut last = 0;
    for (i, &key) in keys.iter().enumerate() {
        match key {
            Key::Neutral => {
                tape.add(0, 3, 0);
                (way, fresh) = (0, 0);
            }
            Key::Way { pad, held } => {
                if fresh > 0 || way != 0 {
                    // The same arrow twice is a dash.
                    if way == pad {
                        tape.add(0, 4, 0);
                    }
                }
                way = pad;
                fresh = 1;
                let next = matches!(keys.get(i + 1), Some(Key::Press(_)));
                // A direction in a string comes with its button.
                if !next || !pressed {
                    tape.add(pad, if held { 5 } else { 3 }, 1);
                    fresh = 0;
                }
            }
            Key::Press(buttons) => {
                let mut best: Option<Tape> = None;
                let waits = if pressed { 5..=60 } else { 0..=0u8 };
                let mut good = 0;
                // Some strings want the direction of the press before again,
                // which the list does not repeat.
                let again = (way == 0 && last != 0).then_some(last);
                for (way, wait) in
                    [Some(way), again].into_iter().flatten().flat_map(|w| waits.clone().map(move |t| (w, t)))
                {
                    if best.as_ref().is_some_and(|b: &Tape| b.pads.last().is_some_and(|p| p.0 != way | buttons)) {
                        break;
                    }
                    let mut t = tape.clone();
                    if wait > 0 {
                        t.add(if crouched && !pressed { DOWN } else { 0 }, wait, 0);
                    }
                    t.add(way | buttons, 4, fresh + 1);
                    if t.works(book, distance) {
                        // Not at the very edge of the window.
                        good += 1;
                        best = Some(t);
                        if good == 3 {
                            break;
                        }
                    } else if good > 0 {
                        break;
                    }
                }
                tape = best.unwrap_or_else(|| {
                    if pressed {
                        tape.add(0, 8, 0);
                    }
                    tape.add(way | buttons, 4, fresh + 1);
                    tape
                });
                last = tape.pads.last().map_or(0, |p| p.0 & !15);
                (way, fresh, pressed) = (0, 0, true);
            }
        }
    }
    tape
}

pub fn commands(lists: &Lists, body: usize, book: &Book) -> Result<Vec<Command>> {
    let list = lists.lists.get(body).context("fighter without a command list")?;
    let mut out: Vec<Command> = vec![];
    for (group, name, text) in &list.moves {
        let (words, notation, keys) = notation(text);
        if name.trim().is_empty() || keys.is_empty() {
            continue;
        }
        let throw = *group == 2;
        let distance = if throw { 900 } else { 1300 };
        // Some moves follow another one of the list.
        let from = words.rsplit("uring ").next().unwrap_or_default();
        let before = out.iter().position(|c| !from.is_empty() && c.name == from);
        let mut start = match before {
            Some(n) => {
                let d = out[n].demo();
                Some(Tape { pads: d.pads.clone(), cues: d.cues.clone() })
            }
            None => setup(&words),
        };
        let mut prior = vec![];
        let mut tape = match (&mut start, before) {
            (Some(s), Some(n)) => {
                // Without its rest. The first key waits for its window then.
                s.pads.pop();
                s.cues.pop();
                prior.extend(u16::try_from(n));
                let mut best = None;
                for wait in 5..=60 {
                    let mut t = s.clone();
                    t.add(0, wait, 0);
                    let t = play(book, &t, &keys, false, distance);
                    if t.works(book, distance) {
                        best = Some(t);
                        break;
                    }
                }
                best.unwrap_or_else(|| play(book, s, &keys, false, distance))
            }
            (Some(s), None) => play(book, s, &keys, words == "While crouching", distance),
            (None, _) => play(book, &setup("").unwrap_or_default(), &keys, false, distance),
        };
        let sure = words.is_empty() && !throw && tape.works(book, distance);
        tape.add(0, REST, 0);
        let mut c = tape.command(name.trim(), &notation, prior, distance);
        // The dummy and the opponents of the arcade fight with these.
        c.drill = u16::from(sure);
        out.push(c);
    }
    ensure!(!out.is_empty(), "empty command list");
    Ok(out)
}
