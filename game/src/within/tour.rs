//! Free camera for inspecting the converted campaign. The encounter
//! simulation and its actors are never run over a different area's mesh.
use super::Assets;
use crate::{Page, Session, cycle};
use glam::Vec3;
use kumite_sdk::{Input, Key, button};

#[derive(serde::Deserialize)]
pub struct Stage {
    pub name: String,
    pub rooms: Vec<Room>,
}

#[derive(serde::Deserialize)]
pub struct Room {
    pub file: String,
    pub start: [f32; 3],
    pub facing: [f32; 2],
    pub enemies: usize,
    pub fog: Option<[f32; 5]>,
}

pub struct Tour {
    pub stage: usize,
    pub area: usize,
    pub eye: Vec3,
    yaw: f32,
    pitch: f32,
}

impl Tour {
    fn enter(assets: &Assets, stage: usize, area: usize) -> Self {
        let room = &assets.stages[stage].rooms[area];
        let [x, z] = room.facing;
        Self { stage, area, eye: Vec3::from(room.start) + Vec3::Y * 1.65, yaw: x.atan2(z), pitch: -0.09 }
    }

    pub fn room<'a>(&self, assets: &'a Assets) -> &'a Room {
        &assets.stages[self.stage].rooms[self.area]
    }

    pub fn label(&self) -> String {
        match self.area + 1 {
            5 => "Boss room".into(),
            6 => "Save room".into(),
            n if n > 6 => format!("Side room {}", n - 6),
            n => format!("Room {n}"),
        }
    }

    pub fn forward(&self) -> Vec3 {
        let (x, z) = self.yaw.sin_cos();
        let (y, flat) = self.pitch.sin_cos();
        Vec3::new(flat * x, y, flat * z)
    }

    fn change(&mut self, assets: &Assets, delta: isize) {
        let stage = |step| cycle(self.stage, step, assets.stages.len());
        let (next, area) = match self.area as isize + delta {
            n if n < 0 => (stage(-1), assets.stages[stage(-1)].rooms.len() - 1),
            n if n as usize >= assets.stages[self.stage].rooms.len() => (stage(1), 0),
            n => (self.stage, n as usize),
        };
        *self = Self::enter(assets, next, area);
    }

    fn fly(&mut self, pad: u16) {
        let key = |bit| f32::from(u8::from(pad & bit != 0));
        let vertical = key(button::UP) - key(button::DOWN);
        let horizontal = key(button::RIGHT) - key(button::LEFT);
        let lift = key(8) - key(4);
        if pad & (button::TAG | button::SHOULDERS[2]) != 0 {
            self.pitch = (self.pitch + vertical * 0.023).clamp(-1.48, 1.48);
            let right = self.forward().cross(Vec3::Y).normalize();
            self.eye += right * horizontal * 0.15;
        } else {
            self.yaw -= horizontal * 0.037;
            // Looking down should not sink through the floor during travel.
            let (x, z) = self.yaw.sin_cos();
            self.eye += Vec3::new(x, 0., z) * vertical * 0.15;
        }
        self.eye.y += lift * 0.12;
    }
}

impl Session {
    pub(crate) fn choose_within_stage(&mut self, assets: &Assets, delta: isize) {
        // The playable opening, alone and together. The rest follow disc order.
        let slot = self.tour.as_ref().map_or(usize::from(self.coop), |t| t.stage + 2);
        let next = cycle(slot, delta, assets.stages.len() + 2);
        self.coop = next == 1;
        self.tour = next.checked_sub(2).map(|stage| Tour::enter(assets, stage, 0));
    }

    pub(crate) fn tour_tick(&mut self, assets: &Assets, input: &Input) {
        let Some(tour) = &mut self.tour else { return };
        if input.blurred {
            return;
        }
        for &(player, key) in &input.keys {
            if player != 0 {
                continue;
            }
            match key {
                Key::Back => {
                    self.go(Page::Menu);
                    return;
                }
                Key::Start => tour.change(assets, 0),
                Key::Button(0) => tour.change(assets, -1),
                Key::Button(1) => tour.change(assets, 1),
                _ => continue,
            }
            return;
        }
        tour.fly(input.pads[0]);
    }
}
