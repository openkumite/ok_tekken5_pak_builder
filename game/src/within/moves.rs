//! Contact and recovery are separate from animation length. The first
//! few keys of a string's next move overlap the preceding recovery.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Strike {
    P,
    P2,
    P3,
    P4,
    PK,
    K,
    K2,
    K3,
    K4,
    Slide,
    AirP,
    AirK,
    Jab,
    Mid,
}

pub(super) struct Move {
    pub clip: &'static str,
    pub contact: u32,
    pub cancel: u32,
    pub end: u32,
    pub damage: u8,
    // Forward travel in cm relative to key zero, sampled every six ticks
    // from GYM track 0. Body and wall collision can cut the travel short.
    forward: &'static [i16],
}

impl Move {
    pub fn travel(&self, frame: u32) -> f32 {
        let i = (frame / 6) as usize;
        self.forward.get(i).map_or(0., |&cm| {
            let last = if i == 0 { 0 } else { self.forward[i - 1] };
            f32::from(cm - last) / 600.
        })
    }
}

impl Strike {
    pub fn data(self) -> Move {
        use Strike::*;
        let (clip, contact, cancel, end, damage, forward): (_, _, _, _, _, &[i16]) = match self {
            P => ("amjz_p", 10, 16, 40, 10, &[32, 55, 58, 58, 56, 58, 60]),
            P2 => ("amjz_pp", 8, 14, 34, 10, &[18, 21, 21, 21, 20, 20]),
            P3 => ("amjz_ppp", 18, 24, 48, 14, &[20, 73, 91, 91, 91, 91, 92]),
            P4 => ("amjz_pppp", 24, 48, 66, 22, &[20, 41, 63, 80, 88, 87, 86]),
            PK => ("amjz_pk", 21, 37, 52, 21, &[32, 66, 84, 95, 92, 92, 99, 112, 121]),
            K => ("amjz_k", 12, 19, 48, 14, &[50, 95, 100, 93, 89, 89, 89, 86]),
            K2 => ("amjz_kk", 10, 16, 44, 14, &[26, 38, 43, 47, 48, 56, 65, 73]),
            K3 => ("amjz_kkk", 12, 20, 50, 16, &[11, 25, 39, 51, 55, 55, 53, 51]),
            K4 => ("amjz_kkkk", 30, 52, 79, 24, &[7, 16, 25, 34, 53, 60, 53, 50]),
            Slide => ("amjz_dashk", 21, 43, 55, 19, &[48, 114, 154, 189, 221, 250, 273, 291, 301]),
            AirP => ("amjz_jumppunch", 10, 30, 40, 14, &[]),
            AirK => ("amjz_jumpkick", 10, 30, 40, 19, &[]),
            Jab => ("ygbx_lp00", 8, 32, 36, 8, &[38, 49, 50, 49, 47]),
            Mid => ("nat1_midtukikick", 18, 48, 58, 12, &[70, 99, 106, 103, 98, 94, 90, 86, 83]),
        };
        Move { clip, contact, cancel, end, damage, forward }
    }
    pub fn kick(self) -> bool {
        !matches!(self, Self::P | Self::P2 | Self::P3 | Self::P4 | Self::Jab | Self::AirP)
    }
    pub fn follow(self, kick: bool) -> Option<Self> {
        use Strike::*;
        Some(match (self, kick) {
            (P, false) => P2,
            (P2, false) => P3,
            (P3, false) => P4,
            (P, true) => PK,
            (K, true) => K2,
            (K2, true) => K3,
            (K3, true) => K4,
            _ => return None,
        })
    }
}
