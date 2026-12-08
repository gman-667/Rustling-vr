//! `RowTracker`: in a boat, swinging the arms rows (each arm its oar).

use glam::{Quat, Vec3};

use super::teleport_tracker::{block_pos, mc_normalize};
use crate::settings::VRSettings;

/// Vivecraft's `new Quaternion(pitch, yaw, roll)`: degrees, turned yaw then pitch then roll
/// (`Angle.Order.YXZ`).
pub fn quaternion_pyr(pitch: f32, yaw: f32, roll: f32) -> Quat {
    Quat::from_rotation_y(yaw.to_radians())
        * Quat::from_rotation_x(pitch.to_radians())
        * Quat::from_rotation_z(roll.to_radians())
}

/// What `RowTracker` reads of the game.
pub trait RowWorld {
    /// `p != null && p.isAlive()`.
    fn player_alive(&self) -> bool;
    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    /// `mc.options.keyUp.isDown()`.
    fn key_up_down(&self) -> bool;
    /// `p.getVehicle() instanceof Boat`.
    fn vehicle_is_boat(&self) -> bool;
    /// `mc.bowTracker.isNotched()`.
    fn bow_notched(&self) -> bool;
    /// `mc.vr.controllerHistory[c].averageSpeed(seconds)`.
    fn controller_average_speed(&self, c: usize, seconds: f64) -> f64;
    /// `mc.vr.controllerHistory[c].averagePosition(seconds)`, in the room.
    fn controller_average_position(&self, c: usize, seconds: f64) -> Vec3;
    /// `VRPlayer.get().roomOrigin`.
    fn room_origin(&self) -> Vec3;
    /// The boat's `getXRot()`, `getYRot()` (degrees).
    fn boat_rot(&self) -> (f32, f32);
    /// The boat's `position()`.
    fn boat_position(&self) -> Vec3;
    /// The boat's `getDeltaMovement()`.
    fn boat_delta_movement(&self) -> Vec3;
    /// `boat.level.getBlockState(pos).getMaterial().isLiquid()`.
    fn is_liquid(&self, pos: glam::IVec3) -> bool;
}

/// `RowTracker`.
#[derive(Clone, Debug)]
pub struct RowTracker {
    last_uwps: [Option<Vec3>; 2],
    pub forces: [f64; 2],
    transmission_efficiency: f64,
    pub l_oar: f32,
    pub r_oar: f32,
    pub f_oar: f32,
}

impl Default for RowTracker {
    fn default() -> Self {
        Self {
            last_uwps: [None; 2],
            forces: [0.0, 0.0],
            transmission_efficiency: 0.9,
            l_oar: 0.0,
            r_oar: 0.0,
            f_oar: 0.0,
        }
    }
}

impl RowTracker {
    /// `isActive(p)`.
    pub fn is_active(&self, w: &impl RowWorld, settings: &VRSettings) -> bool {
        if settings.seated {
            false
        } else if !settings.realistic_row_enabled {
            false
        } else if w.player_alive() {
            if !w.has_game_mode() {
                false
            } else if w.key_up_down() {
                false
            } else if !w.vehicle_is_boat() {
                false
            } else {
                !w.bow_notched()
            }
        } else {
            false
        }
    }

    /// `isRowing()`.
    pub fn is_rowing(&self) -> bool {
        self.r_oar + self.l_oar + self.f_oar > 0.0
    }

    /// `reset(player)`.
    pub fn reset(&mut self) {
        self.l_oar = 0.0;
        self.r_oar = 0.0;
        self.f_oar = 0.0;
    }

    /// `doProcess(player)`: each oar's pull is its hand's speed over 0.5 m/s, at most 2.
    pub fn do_process(&mut self, w: &impl RowWorld) {
        let d0 = w.controller_average_speed(0, 0.5);
        let d1 = w.controller_average_speed(1, 0.5);
        let f = 0.5f32;
        let f1 = 2.0f32;
        self.r_oar = (d0 - f64::from(f)).max(0.0) as f32;
        self.l_oar = (d1 - f64::from(f)).max(0.0) as f32;
        self.f_oar = if self.r_oar > 0.0 && self.l_oar > 0.0 { (self.r_oar + self.l_oar) / 2.0 } else { 0.0 };
        if self.f_oar > f1 {
            self.f_oar = f1;
        }
        if self.r_oar > f1 {
            self.r_oar = f1;
        }
        if self.l_oar > f1 {
            self.l_oar = f1;
        }
    }

    /// `doProcessFinaltransmithastofixthis(player)`: the paddles' pull, unused in Vivecraft
    /// (its name says it isn't finished).
    pub fn do_process_finaltransmithastofixthis(&mut self, w: &impl RowWorld, settings: &VRSettings) {
        let (x_rot, y_rot) = w.boat_rot();
        let quaternion = quaternion_pyr(x_rot, -(y_rot % 360.0), 0.0).normalize();
        for i in 0..=1 {
            if !self.is_paddle_under_water(w, settings, i) {
                self.forces[i] = 0.0;
                self.last_uwps[i] = None;
            } else {
                let vec3 = self.get_arm_to_paddle_vector(w, settings, i);
                let vec31 = self.get_attachment_point(w, i);
                let vec32 = vec31 + mc_normalize(vec3) - w.boat_position();
                if let Some(last) = self.last_uwps[i] {
                    let mut vec33 = last - vec32;
                    vec33 -= w.boat_delta_movement();
                    let vec34 = quaternion * Vec3::Z;
                    let d0 = f64::from(vec33.dot(vec34)) * self.transmission_efficiency / 5.0;
                    if (!(d0 < 0.0) || !(self.forces[i] > 0.0)) && (!(d0 > 0.0) || !(self.forces[i] < 0.0)) {
                        self.forces[i] = d0.clamp(-0.1, 0.1);
                    } else {
                        self.forces[i] = 0.0;
                    }
                }
                self.last_uwps[i] = Some(vec32);
            }
        }
    }

    /// `getArmToPaddleVector(paddle, boat)`.
    fn get_arm_to_paddle_vector(&self, w: &impl RowWorld, settings: &VRSettings, paddle: usize) -> Vec3 {
        let vec3 = self.get_attachment_point(w, paddle);
        let vec31 = self.get_abs_arm_pos(w, settings, if paddle == 0 { 1 } else { 0 });
        vec3 - vec31
    }

    /// `getAttachmentPoint(paddle, boat)`.
    fn get_attachment_point(&self, w: &impl RowWorld, paddle: usize) -> Vec3 {
        let vec3 = Vec3::new((if paddle == 0 { 9.0f32 } else { -9.0 }) / 16.0, 0.625, 0.1875);
        let (x_rot, y_rot) = w.boat_rot();
        let quaternion = quaternion_pyr(x_rot, -(y_rot % 360.0), 0.0).normalize();
        w.boat_position() + quaternion * vec3
    }

    /// `getAbsArmPos(side)`.
    fn get_abs_arm_pos(&self, w: &impl RowWorld, settings: &VRSettings, side: usize) -> Vec3 {
        let vec3 = w.controller_average_position(side, 0.1);
        let quaternion = quaternion_pyr(0.0, settings.world_rotation, 0.0);
        w.room_origin() + quaternion * vec3
    }

    /// `isPaddleUnderWater(paddle, boat)`.
    fn is_paddle_under_water(&self, w: &impl RowWorld, settings: &VRSettings, paddle: usize) -> bool {
        let vec3 = self.get_attachment_point(w, paddle);
        let vec31 = mc_normalize(self.get_arm_to_paddle_vector(w, settings, paddle));
        w.is_liquid(block_pos(vec3 + vec31))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quaternion_is_yaw_then_pitch() {
        let q = quaternion_pyr(90.0, 90.0, 0.0);
        // Pitch 90 takes -z up to +y; the yaw about +y leaves it there.
        assert!((q * Vec3::NEG_Z - Vec3::Y).length() < 1e-5);
        // Yaw 90 alone takes -z to -x.
        assert!((quaternion_pyr(0.0, 90.0, 0.0) * Vec3::NEG_Z - Vec3::NEG_X).length() < 1e-5);
    }
}
