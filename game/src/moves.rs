//! A small sparring vocabulary, independent of the game's undecoded command tables.
//! Clip numbers address bank A by slot, not by index in the deduplicated clip list.
//! Estimate contact from the forward extension of the wrists and ankles.
use crate::fight::Action;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Attack {
    Jab,
    Cross,
    Kick,
    Power,
    Sweep,
}

pub const ATTACKS: [Attack; 5] = [Attack::Jab, Attack::Cross, Attack::Kick, Attack::Power, Attack::Sweep];

pub struct Move {
    pub startup: u16,
    pub reach: f32,
    pub recovery: u16,
    pub damage: u8,
}

pub struct Style {
    attacks: [u16; 5],
    peaks: [u16; 5],
    // Advance, retreat, guard, crouch, stagger, fall.
    other: [u16; 6],
}
impl Style {
    const fn new(attacks: [u16; 5], peaks: [u16; 5], other: [u16; 6]) -> Self {
        Self { attacks, peaks, other }
    }
    pub fn attack(&self, a: Attack) -> Move {
        let (reach, recovery, damage) = match a {
            Attack::Jab => (1.23, 14, 8),
            Attack::Cross => (1.33, 19, 12),
            Attack::Kick => (1.53, 23, 15),
            Attack::Power => (1.48, 29, 19),
            Attack::Sweep => (1.42, 27, 13),
        };
        Move { startup: self.peaks[a as usize], reach, recovery, damage }
    }
    pub fn slot(&self, action: Action) -> Option<u16> {
        Some(match action {
            Action::Idle => return None,
            Action::Attack(a) => self.attacks[a as usize],
            Action::Step(forward) => self.other[usize::from(!forward)],
            Action::Block(low) => self.other[2 + usize::from(low)],
            Action::Hit => self.other[4],
            Action::Down => self.other[5],
        })
    }
}

#[rustfmt::skip]
pub const STYLES: [Style;33] = [
    Style::new([103, 227, 208, 291, 139], [9, 13, 15, 14, 15], [27, 23, 20, 33, 112, 4]), // Paul Phoenix
    Style::new([305, 141, 166, 167, 250], [12, 12, 19, 15, 23], [26, 21, 18, 33, 329, 0]), // Marshall Law
    Style::new([98, 111, 144, 145, 167], [9, 12, 18, 15, 20], [27, 24, 20, 33, 76, 0]), // Lei Wulong
    Style::new([224, 134, 104, 161, 107], [10, 10, 13, 14, 15], [18, 15, 13, 24, 192, 1]), // King
    Style::new([130, 123, 78, 139, 159], [9, 15, 8, 13, 15], [50, 46, 26, 56, 138, 0]), // Yoshimitsu
    Style::new([151, 152, 136, 388, 275], [9, 12, 16, 14, 19], [37, 33, 29, 43, 316, 3]), // Nina Williams
    Style::new([262, 113, 118, 158, 247], [9, 11, 17, 14, 16], [30, 26, 21, 37, 379, 3]), // Hwoarang
    Style::new([122, 123, 172, 115, 153], [7, 10, 13, 14, 15], [40, 35, 27, 25, 86, 10]), // Ling Xiaoyu
    Style::new([108, 110, 114, 115, 149], [9, 11, 19, 14, 23], [65, 63, 27, 131, 354, 18]), // Christie Monteiro
    Style::new([102, 104, 108, 109, 246], [9, 11, 19, 14, 16], [59, 57, 21, 155, 142, 18]), // Eddy Gordo
    Style::new([330, 357, 148, 77, 174], [9, 13, 15, 14, 18], [23, 20, 17, 29, 388, 2]), // Jin Kazama
    Style::new([101, 102, 62, 113, 137], [11, 11, 8, 18, 19], [35, 31, 27, 41, 145, 9]), // Julia Chang
    Style::new([167, 195, 44, 59, 127], [7, 16, 8, 10, 22], [17, 12, 8, 24, 276, 316]), // Kuma
    Style::new([167, 195, 44, 59, 127], [7, 16, 8, 10, 22], [17, 12, 8, 24, 276, 316]), // Panda
    Style::new([96, 170, 115, 229, 222], [7, 12, 15, 14, 18], [33, 29, 20, 39, 122, 4]), // Bryan Fury
    Style::new([99, 323, 151, 121, 192], [9, 13, 17, 15, 15], [24, 21, 17, 30, 133, 2]), // Heihachi Mishima
    Style::new([157, 156, 160, 87, 98], [13, 11, 17, 15, 15], [22, 18, 15, 28, 246, 3]), // Kazuya Mishima
    Style::new([174, 89, 214, 206, 118], [12, 12, 13, 16, 17], [26, 23, 19, 33, 228, 0]), // Lee Chaolan
    Style::new([220, 9, 53, 52, 381], [8, 13, 12, 12, 18], [65, 61, 58, 97, 262, 52]), // Steve Fox
    Style::new([219, 128, 211, 130, 133], [8, 12, 16, 13, 15], [33, 29, 26, 24, 354, 20]), // Craig Marduk
    Style::new([157, 156, 160, 87, 98], [13, 11, 17, 15, 15], [22, 18, 15, 28, 246, 3]), // Mokujin
    Style::new([170, 185, 53, 137, 133], [15, 15, 8, 15, 17], [23, 19, 16, 29, 300, 4]), // Jack-5
    Style::new([89, 221, 97, 96, 213], [10, 13, 9, 14, 18], [30, 27, 25, 36, 209, 0]), // Roger Jr.
    Style::new([114, 115, 140, 229, 175], [9, 12, 13, 10, 22], [36, 32, 28, 42, 202, 0]), // Anna Williams
    Style::new([99, 221, 187, 135, 195], [7, 13, 13, 15, 17], [29, 25, 22, 35, 167, 1]), // Wang Jinrei
    Style::new([274, 276, 59, 156, 146], [10, 13, 8, 13, 19], [26, 21, 15, 13, 108, 1]), // Ganryu
    Style::new([99, 256, 102, 308, 154], [9, 13, 14, 14, 17], [34, 30, 27, 40, 258, 0]), // Asuka Kazama
    Style::new([148, 158, 153, 267, 196], [7, 12, 14, 15, 20], [79, 76, 64, 85, 308, 48]), // Bruce Irvin
    Style::new([96, 233, 165, 121, 163], [9, 13, 15, 15, 11], [24, 21, 18, 30, 253, 1]), // Baek Doo San
    Style::new([89, 328, 55, 388, 196], [9, 13, 8, 14, 20], [26, 23, 19, 32, 219, 3]), // Devil Jin
    Style::new([126, 315, 200, 185, 168], [8, 13, 15, 14, 17], [32, 22, 18, 44, 84, 3]), // Raven
    Style::new([105, 324, 71, 314, 268], [9, 13, 8, 14, 18], [41, 25, 21, 48, 145, 16]), // Feng Wei
    Style::new([80, 114, 125, 141, 142], [9, 12, 15, 17, 15], [19, 15, 10, 8, 151, 200]), // Jinpachi Mishima
];
