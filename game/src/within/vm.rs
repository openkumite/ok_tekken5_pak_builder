//! The scripts of the rooms, as they are on the disc. A room is a set of
//! states: one runs at a time, first its start and then its body every tick.
//! Everything a script sees or does goes through the calls of `Host`.
use std::collections::BTreeMap;

// More steps than any program needs. Ends one that would never stop.
const STEPS: usize = 20_000;
const SCRATCH: usize = 32;
// Numbers of the calls that the machine answers itself.
const CHANGE: u16 = 0x36;
const PREVIOUS: u16 = 0x39;
const AGE: u16 = 0x3a;
const READ: u16 = 0x3d;
const WRITE: u16 = 0x3e;
const INT_ARGUMENT: u16 = 0x55;
const REAL_ARGUMENT: u16 = 0x56;
const TABLE: u16 = 0x45;
const DIFFICULTY: u16 = 0x3df;
// The second of four rows: a normal game.
const NORMAL: i32 = 1;

#[derive(Default)]
struct Program {
    code: Vec<u8>,
    reals: Vec<f32>,
    texts: Vec<u8>,
    ints: usize,
    floats: usize,
}
#[derive(Default)]
struct State {
    start: Option<usize>,
    run: Option<usize>,
    stop: Option<usize>,
}

/// The programs of a room. Never changes while it runs.
#[derive(Default)]
pub struct Script {
    programs: Vec<Program>,
    states: Vec<State>,
    subs: Vec<usize>,
    // Numbers by difficulty: the length of a row, and all rows.
    tables: Vec<(usize, Vec<i32>)>,
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Value {
    Int(i32),
    Real(f32),
}

pub trait Host {
    /// The answer of a call, or nothing when it has none.
    fn call(&mut self, id: u16, args: &Args<'_>) -> Option<Value>;
}

/// The arguments of a call. The last one has number 0.
pub struct Args<'a> {
    script: &'a Script,
    stack: &'a [u32],
}
impl Args<'_> {
    pub fn int(&self, i: usize) -> i32 {
        self.stack.len().checked_sub(i + 1).map_or(0, |k| self.stack[k] as i32)
    }
    pub fn real(&self, i: usize) -> f32 {
        f32::from_bits(self.int(i) as u32)
    }
    pub fn text(&self, i: usize) -> &str {
        let v = self.int(i) as usize;
        let bytes = self.script.programs.get(v >> 16).and_then(|p| p.texts.get(v & 0xffff..)).unwrap_or(&[]);
        let end = bytes.iter().position(|b| *b == 0).unwrap_or(bytes.len());
        std::str::from_utf8(&bytes[..end]).unwrap_or("")
    }
}

/// Where a room's script stands.
#[derive(Clone, Default)]
pub struct Machine {
    pub state: usize,
    pub previous: usize,
    next: Option<usize>,
    fresh: bool,
    ticks: u32,
    scratch: [i32; SCRATCH],
}

fn word(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl Script {
    /// Nothing if the script is damaged.
    pub fn new(d: &[u8]) -> Option<Self> {
        let mut s = Self::default();
        s.chunks(d, b"", None)?;
        (!s.states.is_empty()).then_some(s)
    }

    // A chunk with bit 0 of its size set holds others, and PROG always does.
    fn chunks(&mut self, d: &[u8], parent: &[u8], program: Option<usize>) -> Option<()> {
        let mut o = 0;
        while o + 8 <= d.len() {
            let tag = &d[o..o + 4];
            if tag == [0; 4] {
                o += 4;
                continue;
            }
            let size = word(d, o + 4)? as usize;
            let body = d.get(o + 8..o + 8 + (size & !1))?;
            let ours = |p: Option<usize>| p.filter(|_| parent == b"AAS2");
            match tag {
                b"STRT" | b"RUN " | b"STOP" | b"SUB " => {
                    let id = self.programs.len();
                    self.programs.push(Program::default());
                    match (tag, self.states.last_mut()) {
                        (b"SUB ", _) => self.subs.push(id),
                        (b"STRT", Some(s)) => s.start = Some(id),
                        (b"RUN ", Some(s)) => s.run = Some(id),
                        (_, Some(s)) => s.stop = Some(id),
                        _ => return None,
                    }
                    self.chunks(body, tag, Some(id))?;
                }
                b"STAT" => {
                    self.states.push(State::default());
                    self.chunks(body, tag, None)?;
                }
                b"INFO" => {
                    if let Some(p) = ours(program) {
                        self.programs[p].ints = word(body, 4)? as usize;
                        self.programs[p].floats = word(body, 8)? as usize;
                    }
                }
                b"CODE" => {
                    if let Some(p) = ours(program) {
                        self.programs[p].code = body.to_vec();
                    }
                }
                b"FTBL" => {
                    if let Some(p) = ours(program) {
                        self.programs[p].reals =
                            (0..body.len() / 4).filter_map(|i| word(body, 4 * i)).map(f32::from_bits).collect();
                    }
                }
                b"CTBL" => {
                    if let Some(p) = ours(program) {
                        self.programs[p].texts = body.to_vec();
                    }
                }
                b"IFDT" if parent == b"AAS2" => self.tables.push((word(body, 12)? as usize, vec![])),
                b"DATA" if parent == b"AAS2" => {
                    if let Some((_, all)) = self.tables.last_mut() {
                        *all = body.as_chunks::<4>().0.iter().map(|b| i32::from_le_bytes(*b)).collect();
                    }
                }
                _ if size & 1 != 0 || tag == b"PROG" => self.chunks(body, tag, program)?,
                _ => {}
            }
            o += 8 + (size & !1);
        }
        Some(())
    }

    /// One tick of the room.
    pub fn tick(&self, m: &mut Machine, host: &mut impl Host) {
        let Some(state) = self.states.get(m.state) else { return };
        if !m.fresh {
            m.fresh = true;
            m.ticks = 0;
            self.enter(state.start, m, host);
        } else {
            m.ticks = m.ticks.wrapping_add(1);
        }
        if m.next.is_none() {
            self.enter(state.run, m, host);
        }
        if let Some(next) = m.next.take() {
            self.enter(state.stop, m, host);
            m.next = None;
            m.previous = m.state;
            m.state = next;
            m.fresh = false;
        }
    }

    fn enter(&self, program: Option<usize>, m: &mut Machine, host: &mut impl Host) {
        let mut steps = STEPS;
        if let Some(p) = program {
            self.run(p, &mut vec![], m, host, &mut steps, 0);
        }
    }

    // Nothing: the program is damaged, and the room goes on without it.
    fn run(
        &self,
        id: usize,
        stack: &mut Vec<u32>,
        m: &mut Machine,
        host: &mut impl Host,
        steps: &mut usize,
        depth: usize,
    ) -> Option<(u32, f32)> {
        let p = self.programs.get(id)?;
        // Some have a name and nothing in them.
        if p.code.is_empty() {
            return Some((0, 0.));
        }
        let mut r = vec![0u32; 4 + p.ints.min(256)];
        let mut f = vec![0f32; 4 + p.floats.min(256)];
        let (base, mut pc) = (stack.len(), 0usize);
        loop {
            *steps = steps.checked_sub(1)?;
            let op = *p.code.get(pc)?;
            pc += 1;
            let size = match op {
                1 | 2 | 4 | 0x2b | 0x30..=0x33 | 0x35 | 0x37 | 0x39 | 0x3c | 0x3e | 0x40 => 1,
                5..=8 | 0x2c | 0x34 | 0x36 | 0x38 | 0x3a | 0x3b | 0x3d | 0x3f | 0x41 => 2,
                3 | 0xa..=0xd | 0x10 => 4,
                _ => 0,
            };
            let raw = p.code.get(pc..pc + size)?;
            let v = match *raw {
                [a] => i32::from(a as i8),
                [a, b] => i32::from(i16::from_le_bytes([a, b])),
                [a, b, c, d] => i32::from_le_bytes([a, b, c, d]),
                _ => 0,
            };
            pc += size;
            let jump = |to: i32| usize::try_from(to).ok();
            let mut push = |bits: u32| {
                r[0] = bits;
                stack.push(bits);
            };
            match op {
                0 | 9 => {}
                1 => stack.truncate(stack.len().checked_sub(jump(v)?)?),
                0x11..=0x18 => stack.truncate(stack.len().checked_sub(usize::from(op - 0x10))?),
                // What was pushed last is also the value that is looked at next.
                2 | 0x19..=0x20 => {
                    let i = if op == 2 { jump(v)? } else { usize::from(op - 0x19) };
                    r[0] = *r.get(i)?;
                    stack.push(r[0]);
                }
                4 | 0x21..=0x28 => {
                    let i = if op == 4 { jump(v)? } else { usize::from(op - 0x21) };
                    f[0] = *f.get(i)?;
                    stack.push(f[0].to_bits());
                }
                3 | 0x2b | 0x2c | 0x32 => push(v as u32),
                0x29 => push(0),
                0x2a => push(1),
                6 | 7 | 0x31 => push((id as u32) << 16 | v as u32 & 0xffff),
                5 | 0x30 => {
                    f[0] = *p.reals.get(jump(v)?)?;
                    stack.push(f[0].to_bits());
                }
                0x2d..=0x2f => {
                    f[0] = [0., 1., -1.][usize::from(op - 0x2d)];
                    stack.push(f[0].to_bits());
                }
                0xe => r[1] = r[0],
                // The cases of a switch. The number under test stays.
                0xd | 0x33 | 0x34 => r[0] = r[1].wrapping_sub(v as u32),
                0xa | 0x35 | 0x36 => pc = jump(v)?,
                0xb | 0x37 | 0x38 if r[0] == 0 => pc = jump(v)?,
                0xc | 0x39 | 0x3a if r[0] != 0 => pc = jump(v)?,
                0x3b | 0x3c => pc = jump(pc as i32 + v)?,
                0x3d | 0x3e if r[0] == 0 => pc = jump(pc as i32 + v)?,
                0x3f | 0x40 if r[0] != 0 => pc = jump(pc as i32 + v)?,
                0xb | 0xc | 0x37..=0x3a | 0x3d..=0x40 => {}
                0xf => break,
                8 if v < 0x30 => sum(v, stack, &mut r, &mut f)?,
                8 => {
                    let id = (v - 0x30) as u16;
                    let args = Args { script: self, stack };
                    let (i, first) = (args.int(0), args.int(1));
                    let answer = match id {
                        CHANGE => {
                            m.next = jump(i).filter(|n| *n < self.states.len());
                            None
                        }
                        PREVIOUS => Some(Value::Int(m.previous as i32)),
                        AGE => Some(Value::Real(m.ticks as f32)),
                        READ => Some(Value::Int(*m.scratch.get(jump(i)?)?)),
                        WRITE => {
                            *m.scratch.get_mut(jump(first)?)? = i;
                            None
                        }
                        INT_ARGUMENT | REAL_ARGUMENT => {
                            let bits = stack.get(base.checked_sub(1 + jump(i)?)?)?;
                            Some(if id == INT_ARGUMENT {
                                Value::Int(*bits as i32)
                            } else {
                                Value::Real(f32::from_bits(*bits))
                            })
                        }
                        DIFFICULTY => Some(Value::Int(NORMAL)),
                        TABLE => {
                            let (width, all) = self.tables.get(jump(args.int(2))?)?;
                            Some(Value::Int(*all.get(jump(first)? * width + jump(i)?)?))
                        }
                        _ => host.call(id, &args),
                    };
                    match answer {
                        Some(Value::Int(v)) => r[0] = v as u32,
                        Some(Value::Real(v)) => f[0] = v,
                        None => {}
                    }
                }
                0x41 if depth < 8 => {
                    let sub = *self.subs.get(jump(v - 0x30)?)?;
                    let kept = stack.len();
                    (r[0], f[0]) = self.run(sub, stack, m, host, steps, depth + 1)?;
                    stack.truncate(kept);
                }
                _ => return None,
            }
        }
        Some((r[0], f[0]))
    }
}

// The answer goes to the first register. The numbers stay on the stack.
fn sum(op: i32, stack: &[u32], r: &mut [u32], f: &mut [f32]) -> Option<()> {
    let top = *stack.last()?;
    let below = if stack.len() > 1 { stack[stack.len() - 2] } else { 0 };
    let (a, b) = (below as i32, top as i32);
    let (x, y) = (f32::from_bits(below), f32::from_bits(top));
    let place = top as usize;
    let int = match op {
        0 => return Some(()),
        1 => a.wrapping_add(b),
        2 => a.wrapping_sub(b),
        3 => a.wrapping_mul(b),
        4 => a.checked_div(b)?,
        5 => b.wrapping_neg(),
        6 => i32::from(a == b),
        7 => i32::from(a > b),
        8 => i32::from(a >= b),
        9 => i32::from(a < b),
        0xa => i32::from(a <= b),
        0xb => i32::from(a != b),
        0xc => {
            *r.get_mut(below as usize)? = top;
            b
        }
        // Before and after counting up, then down.
        0xd..=0x10 => {
            let old = *r.get(place)? as i32;
            let new = if op < 0xf { old.wrapping_add(1) } else { old.wrapping_sub(1) };
            r[place] = new as u32;
            if op & 1 == 1 { new } else { old }
        }
        0x11 => a.checked_rem(b)?,
        0x12 => a & b,
        0x13 => a | b,
        0x14 => a ^ b,
        0x15 => a.wrapping_shl(top),
        0x16 => a.wrapping_shr(top),
        0x17 => !b,
        0x18 => i32::from(b == 0),
        0x19 => i32::from(a != 0 && b != 0),
        0x1a => i32::from(a != 0 || b != 0),
        0x1b => y as i32,
        0x27 => i32::from(x == y),
        0x28 => i32::from(x > y),
        0x29 => i32::from(x >= y),
        0x2a => i32::from(x < y),
        0x2b => i32::from(x <= y),
        0x2c => i32::from(x != y),
        0x2d => i32::from(x != 0. && y != 0.),
        0x2e => i32::from(x != 0. || y != 0.),
        0x2f => i32::from(y == 0.),
        0x1c..=0x26 => {
            f[0] = match op {
                0x1c => b as f32,
                0x1d => x + y,
                0x1e => x - y,
                0x1f => x * y,
                0x20 if y != 0. => x / y,
                0x21 => -y,
                0x22 => {
                    *f.get_mut(below as usize)? = y;
                    y
                }
                0x23..=0x26 => {
                    let old = *f.get(place)?;
                    let new = if op < 0x25 { old + 1. } else { old - 1. };
                    f[place] = new;
                    if op & 1 == 1 { new } else { old }
                }
                _ => return None,
            };
            return Some(());
        }
        _ => return None,
    };
    r[0] = int as u32;
    Some(())
}

impl Machine {
    /// Folded into the check of a network game.
    pub fn mark(&self) -> u32 {
        let scratch = self.scratch.iter().fold(0u32, |h, v| h.rotate_left(5) ^ *v as u32);
        scratch ^ (self.state as u32) << 16 ^ self.ticks
    }
}

/// The shared numbers of the campaign: work of a room, keys and what is done.
pub type Globals = BTreeMap<i32, i32>;

#[cfg(test)]
pub mod tests {
    use super::*;

    fn chunk(tag: &[u8; 4], open: bool, body: &[u8]) -> Vec<u8> {
        let mut body = body.to_vec();
        body.resize(body.len().next_multiple_of(4), 0);
        let mut d = tag.to_vec();
        d.extend((body.len() as u32 | u32::from(open)).to_le_bytes());
        d.extend(body);
        d
    }
    pub fn program(tag: &[u8; 4], ints: u32, texts: &[u8], code: &[u8]) -> Vec<u8> {
        let info: Vec<u8> = [u32::MAX, ints, 0, 0].iter().flat_map(|v| v.to_le_bytes()).collect();
        let parts = [chunk(b"INFO", false, &info), chunk(b"CTBL", false, texts), chunk(b"CODE", false, code)].concat();
        chunk(tag, true, &chunk(b"PROG", false, &chunk(b"AAS2", true, &parts)))
    }
    pub fn script(states: &[Vec<u8>], subs: &[Vec<u8>]) -> Vec<u8> {
        let states = states.iter().flat_map(|s| chunk(b"STAT", true, s));
        chunk(b"BHEV", true, &states.chain(subs.concat()).collect::<Vec<_>>())
    }

    #[derive(Default)]
    struct Heard(Vec<(u16, String, i32)>);
    impl Host for Heard {
        fn call(&mut self, id: u16, args: &Args<'_>) -> Option<Value> {
            self.0.push((id, args.text(1).into(), args.int(0)));
            Some(Value::Int(7))
        }
    }

    #[test]
    fn states_change_and_calls_get_their_arguments() {
        // first: push "door", push 3, call 0x22c, pop 2, then to state 1
        let first = program(b"RUN ", 0, b"door\0", &[0x31, 0, 0x2b, 3, 8, 0x5c, 2, 0x12, 0x2a, 8, 0x66, 0, 0x11, 0xf]);
        // second: scratch[2] = sub(5)
        let second =
            program(b"RUN ", 0, b"", &[0x2b, 5, 0x41, 0x30, 0, 0x11, 0xe, 0x2b, 2, 0x1a, 8, 0x6e, 0, 0x12, 0xf]);
        // sub: r4 = argument 0; answers r4 * 2
        let double = [0x2b, 4, 0x29, 8, 0x85, 0, 0x11, 0x19, 8, 0xc, 0, 0x12, 2, 4, 0x2b, 2, 8, 3, 0, 0x12, 0xf];
        let d = script(&[first, second], &[program(b"SUB ", 1, b"", &double)]);
        let s = Script::new(&d).unwrap();
        let (mut m, mut heard) = (Machine::default(), Heard::default());
        s.tick(&mut m, &mut heard);
        assert_eq!(heard.0, [(0x22c, "door".to_string(), 3)]);
        assert_eq!((m.state, m.previous), (1, 0));
        s.tick(&mut m, &mut heard);
        assert_eq!(m.scratch[2], 10);
        assert_eq!(heard.0.len(), 1);
        assert!(Script::new(&d[..d.len() - 9]).is_none());
    }

    #[test]
    fn a_program_without_an_end_is_stopped() {
        let forever = program(b"RUN ", 0, b"", &[0x3c, 0xfe, 0xf]);
        let s = Script::new(&script(&[forever], &[])).unwrap();
        s.tick(&mut Machine::default(), &mut Heard::default());
    }

    #[test]
    fn a_switch_finds_its_third_case() {
        // switch (2) { case 0: call 1; case 1: call 2; case 2: call 0x22c }
        let code = [
            0x2b, 2, 0xe, 0x11, 0x33, 0, 0x3e, 8, 0x33, 1, 0x3e, 4, 0x33, 2, 0x3e, 1, 0xf, 0x31, 0, 0x2b, 3, 8, 0x5c,
            2, 0x12, 0xf,
        ];
        let d = script(&[program(b"RUN ", 0, b"door\0", &code)], &[]);
        let s = Script::new(&d).unwrap();
        let mut heard = Heard::default();
        s.tick(&mut Machine::default(), &mut heard);
        assert_eq!(heard.0, [(0x22c, "door".to_string(), 3)]);
    }

    #[test]
    fn a_pushed_register_is_what_a_switch_looks_at() {
        // r4 = 2; r0 = 9; switch (r4) { case 2: call 0x22c }
        let code = [
            0x2b, 4, 0x2b, 2, 8, 0xc, 0, 0x12, 0x2b, 9, 0x11, 0x1d, 0x11, 0xe, 0x33, 2, 0x3e, 1, 0xf, 0x31, 0, 0x2b, 3,
            8, 0x5c, 2, 0x12, 0xf,
        ];
        let d = script(&[program(b"RUN ", 1, b"door\0", &code)], &[]);
        let mut heard = Heard::default();
        Script::new(&d).unwrap().tick(&mut Machine::default(), &mut heard);
        assert_eq!(heard.0, [(0x22c, "door".to_string(), 3)]);
    }

    #[test]
    fn sums_take_the_deeper_number_first() {
        let mut r = [0; 6];
        let mut f = [0.; 6];
        for (op, want) in [(1, 9), (2, 5), (4, 3), (7, 1), (9, 0), (0x11, 1), (0x15, 28), (0x12, 2)] {
            sum(op, &[7, 2], &mut r, &mut f).unwrap();
            assert_eq!(r[0], want, "{op:x}");
        }
        sum(0xc, &[5, 8], &mut r, &mut f).unwrap();
        assert_eq!(r[5], 8);
        sum(0x1e, &[3f32.to_bits(), 1f32.to_bits()], &mut r, &mut f).unwrap();
        assert_eq!(f[0], 2.);
        assert!(sum(4, &[7, 0], &mut r, &mut f).is_none());
    }
}
