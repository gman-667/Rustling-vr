//! `RunTracker`: Run In Place free move (pumping both arms walks the way the hands point).

use glam::Vec3;

use super::teleport_tracker::VRData;
use crate::settings::VRSettings;
use crate::settings::vr_settings::FreeMove;

/// What `RunTracker` reads of the game.
pub trait RunWorld {
    /// `vrPlayer.getFreeMove()`.
    fn free_move(&self) -> bool;
    /// `p != null && p.isAlive()`.
    fn player_alive(&self) -> bool;
    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    fn on_ground(&self) -> bool;
    fn is_in_water(&self) -> bool;
    fn is_in_lava(&self) -> bool;
    /// `onClimbable()`.
    fn on_climbable(&self) -> bool;
    /// `mc.bowTracker.isNotched()`.
    fn bow_notched(&self) -> bool;
    /// `mc.vr.controllerHistory[c].averageSpeed(seconds)`.
    fn controller_average_speed(&self, c: usize, seconds: f64) -> f64;
}

/// `RunTracker`.
#[derive(Clone, Debug, Default)]
pub struct RunTracker {
    direction: f64,
    speed: f64,
    /// `movedir`: never set or read in Vivecraft.
    pub movedir: Option<Vec3>,
}

impl RunTracker {
    /// `isActive(p)`.
    pub fn is_active(&self, w: &impl RunWorld, settings: &VRSettings) -> bool {
        if w.free_move() && !settings.seated {
            if settings.vr_free_move_mode != FreeMove::RunInPlace {
                false
            } else if w.player_alive() {
                if !w.has_game_mode() {
                    false
                } else if w.on_ground() || !w.is_in_water() && !w.is_in_lava() {
                    if w.on_climbable() { false } else { !w.bow_notched() }
                } else {
                    false
                }
            } else {
                false
            }
        } else {
            false
        }
    }

    /// `getYaw()`: degrees.
    pub fn get_yaw(&self) -> f64 {
        self.direction
    }

    /// `getSpeed()`.
    pub fn get_speed(&self) -> f64 {
        self.speed
    }

    /// `reset(player)`.
    pub fn reset(&mut self) {
        self.speed = 0.0;
    }

    /// `doProcess(player)`: `world_pre` is `vrPlayer.vrdata_world_pre`. (Vivecraft also reads
    /// both controllers' positions and uses neither.)
    pub fn do_process(&mut self, w: &impl RunWorld, world_pre: &VRData) {
        let d0 = w.controller_average_speed(0, 0.33);
        let d1 = w.controller_average_speed(1, 0.33);

        if self.speed > 0.0 {
            if d0 < 0.1 && d1 < 0.1 {
                self.speed = 0.0;
                return;
            }
        } else if d0 < 0.6 && d1 < 0.6 {
            self.speed = 0.0;
            return;
        }

        if (d0 - d1).abs() > 0.5 {
            self.speed = 0.0;
        } else {
            let vec32 = (world_pre.get_controller(0).direction() + world_pre.get_controller(1).direction()) * 0.5;
            self.direction = f64::from((-vec32.x).atan2(vec32.z).to_degrees());
            let d2 = (d0 + d1) / 2.0;
            self.speed = d2 * 1.0 * 1.3;
            // Anything over 0.1 runs at 1, so the 1.3 below never happens; kept.
            if self.speed > 0.1 {
                self.speed = 1.0;
            }
            if self.speed > 1.0 {
                self.speed = f64::from(1.3f32);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::math::DevicePose;
    use glam::Quat;

    struct Arms(f64, f64);
    impl RunWorld for Arms {
        fn free_move(&self) -> bool { true }
        fn player_alive(&self) -> bool { true }
        fn has_game_mode(&self) -> bool { true }
        fn on_ground(&self) -> bool { true }
        fn is_in_water(&self) -> bool { false }
        fn is_in_lava(&self) -> bool { false }
        fn on_climbable(&self) -> bool { false }
        fn bow_notched(&self) -> bool { false }
        fn controller_average_speed(&self, c: usize, _: f64) -> f64 {
            if c == 0 { self.0 } else { self.1 }
        }
    }

    #[test]
    fn pumping_arms_runs_where_they_point() {
        let pose = DevicePose { position: Vec3::ZERO, rotation: Quat::from_rotation_y(-std::f32::consts::FRAC_PI_2) };
        let data = VRData { hmd: pose, c0: pose, c1: pose, origin: Vec3::ZERO, rotation_radians: 0.0, world_scale: 1.0 };
        let mut t = RunTracker::default();
        t.do_process(&Arms(0.5, 0.5), &data);
        assert_eq!(t.get_speed(), 0.0, "under 0.6 m/s doesn't start");
        t.do_process(&Arms(0.8, 0.9), &data);
        assert_eq!(t.get_speed(), 1.0);
        // Pointing +x: Minecraft's yaw -90.
        assert!((t.get_yaw() + 90.0).abs() < 1e-3);
        t.do_process(&Arms(0.2, 0.05), &data);
        assert_eq!(t.get_speed(), 1.0, "keeps running above 0.1 m/s");
    }
}
