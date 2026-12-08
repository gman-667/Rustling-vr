//! `SwimTracker`: breaststroke in water pushes the player the way the arms and head point.

use glam::Vec3;

use super::teleport_tracker::{VRData, mc_normalize};
use crate::settings::VRSettings;

/// What `SwimTracker` reads of the game and does to it.
pub trait SwimWorld {
    /// `mc.screen != null`.
    fn screen_open(&self) -> bool;
    /// `p != null && p.isAlive()`.
    fn player_alive(&self) -> bool;
    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    fn is_in_water(&self) -> bool;
    fn is_in_lava(&self) -> bool;
    /// `player.zza` (forward input).
    fn zza(&self) -> f32;
    /// `player.xxa` (strafe input).
    fn xxa(&self) -> f32;
    fn set_swimming(&mut self, swimming: bool);
    fn set_sprinting(&mut self, sprinting: bool);
    /// `player.push(x, y, z)`: adds to the player's motion.
    fn push(&mut self, v: Vec3);
}

/// `SwimTracker`.
#[derive(Clone, Debug)]
pub struct SwimTracker {
    motion: Vec3,
    friction: f64,
    last_dist: f64,
    swimspeed: f64,
}

impl Default for SwimTracker {
    fn default() -> Self {
        Self { motion: Vec3::ZERO, friction: f64::from(0.9f32), last_dist: 0.0, swimspeed: f64::from(1.3f32) }
    }
}

impl SwimTracker {
    /// `riseSpeed`: never used in Vivecraft.
    pub const RISE_SPEED: f64 = 0.005f32 as f64;

    /// `isActive(p)`.
    pub fn is_active(&self, w: &impl SwimWorld, settings: &VRSettings) -> bool {
        if settings.seated {
            false
        } else if !settings.realistic_swim_enabled {
            false
        } else if w.screen_open() {
            false
        } else if w.player_alive() {
            if !w.has_game_mode() {
                false
            } else if !w.is_in_water() && !w.is_in_lava() {
                false
            } else if w.zza() > 0.0 {
                false
            } else {
                !(w.xxa() > 0.0)
            }
        } else {
            false
        }
    }

    /// `doProcess(player)`: `world_pre` is `vrPlayer.vrdata_world_pre`.
    pub fn do_process(&mut self, w: &mut impl SwimWorld, world_pre: &VRData) {
        let vec3 = world_pre.get_controller(0).position();
        let vec31 = world_pre.get_controller(1).position();
        let vec32 = (vec31 - vec3) * 0.5 + vec3;
        let vec33 = world_pre.get_head_pivot() - Vec3::new(0.0, 0.3, 0.0);
        let vec34 = (mc_normalize(vec32 - vec33) + world_pre.hmd.direction()) * 0.5;
        let vec35 = (world_pre.get_controller(0).custom_vector(Vec3::NEG_Z)
            + world_pre.get_controller(1).custom_vector(Vec3::NEG_Z))
            * 0.5;
        let d0 = f64::from((vec35 + vec34).length()) / 2.0;
        let d1 = f64::from(vec33.distance(vec32));
        let d2 = self.last_dist - d1;

        if d2 > 0.0 {
            let vec36 = vec34 * (d2 * self.swimspeed * d0) as f32;
            self.motion += vec36 * 0.15;
        }

        self.last_dist = d1;
        w.set_swimming(f64::from(self.motion.length()) > f64::from(0.3f32));
        w.set_sprinting(self.motion.length() > 1.0);
        w.push(self.motion);
        self.motion *= self.friction as f32;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::utils::math::DevicePose;
    use glam::Quat;

    #[derive(Default)]
    struct Pool {
        pushed: Vec3,
    }
    impl SwimWorld for Pool {
        fn screen_open(&self) -> bool { false }
        fn player_alive(&self) -> bool { true }
        fn has_game_mode(&self) -> bool { true }
        fn is_in_water(&self) -> bool { true }
        fn is_in_lava(&self) -> bool { false }
        fn zza(&self) -> f32 { 0.0 }
        fn xxa(&self) -> f32 { 0.0 }
        fn set_swimming(&mut self, _: bool) {}
        fn set_sprinting(&mut self, _: bool) {}
        fn push(&mut self, v: Vec3) { self.pushed = v; }
    }

    fn data(hand_z: f32) -> VRData {
        let pose = |x: f32, z: f32| DevicePose { position: Vec3::new(x, 1.4, z), rotation: Quat::IDENTITY };
        VRData {
            hmd: pose(0.0, 0.0),
            c0: pose(0.2, hand_z),
            c1: pose(-0.2, hand_z),
            origin: Vec3::ZERO,
            rotation_radians: 0.0,
            world_scale: 1.0,
        }
    }

    #[test]
    fn pulling_hands_in_pushes_forward() {
        let mut t = SwimTracker::default();
        let mut w = Pool::default();
        t.do_process(&mut w, &data(-0.7));
        t.do_process(&mut w, &data(-0.3));
        // Arms ahead (-z) drawn back toward the head: pushed ahead.
        assert!(w.pushed.z < 0.0);
    }
}
