//! `HorseTracker`: riding a horse by the reins (flick both to speed up, pull both to slow,
//! pull one to turn). Vivecraft never turns it on (`isActive` is always false); ported as is.

use glam::Vec3;

use super::row_tracker::quaternion_pyr;
use crate::settings::VRSettings;

/// `Utils.lerpMod(from, to, percent, mod)`: lerp the short way round a circle of `mod`.
pub fn lerp_mod(from: f64, to: f64, percent: f64, modulo: f64) -> f64 {
    if (to - from).abs() < modulo / 2.0 {
        from + (to - from) * percent
    } else {
        from + (to - from - (to - from).signum() * modulo) * percent
    }
}

/// What `HorseTracker` reads of the game and does to it. "The horse" is the player's vehicle
/// (`(Horse) player.getVehicle()`) in `do_process`, and the one it last rode in `reset`.
pub trait HorseWorld {
    fn horse_y_rot(&self) -> f32;
    fn set_horse_y_rot(&mut self, y_rot: f32);
    /// `horse.yBodyRot`.
    fn horse_y_body_rot(&self) -> f32;
    fn set_horse_y_body_rot(&mut self, y_body_rot: f32);
    /// `horse.yHeadRot = y`.
    fn set_horse_y_head_rot(&mut self, y_head_rot: f32);
    fn horse_delta_movement(&self) -> Vec3;
    fn set_horse_delta_movement(&mut self, v: Vec3);
    /// `horse.setNoAi(no_ai)`.
    fn set_horse_no_ai(&mut self, no_ai: bool);
    /// `mc.vr.controllerHistory[c].netMovement(seconds)`, in the room.
    fn controller_net_movement(&self, c: usize, seconds: f64) -> Vec3;
    /// `mc.vr.controllerHistory[c].latest()`, in the room.
    fn controller_latest(&self, c: usize) -> Vec3;
    /// `VRPlayer.get().roomOrigin`.
    fn room_origin(&self) -> Vec3;
}

/// `HorseTracker.ModelInfo`: where the reins are, in the world (set by the horse's renderer).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ModelInfo {
    pub left_rein_pos: Vec3,
    pub right_rein_pos: Vec3,
}

/// `HorseTracker`.
#[derive(Clone, Debug)]
pub struct HorseTracker {
    boost_trigger: f64,
    pull_trigger: f64,
    speed_level: i32,
    max_speed_level: i32,
    cool_down_millis: i32,
    last_boost_millis: i64,
    turnspeed: f64,
    bodyturnspeed: f64,
    base_speed: f64,
    /// `horse != null`: it has ridden one.
    has_horse: bool,
    info: ModelInfo,
}

impl Default for HorseTracker {
    fn default() -> Self {
        Self {
            boost_trigger: 1.4,
            pull_trigger: 0.8,
            speed_level: 0,
            max_speed_level: 3,
            cool_down_millis: 500,
            last_boost_millis: -1,
            turnspeed: 6.0,
            bodyturnspeed: 0.2,
            base_speed: 0.2,
            has_horse: false,
            info: ModelInfo::default(),
        }
    }
}

impl HorseTracker {
    /// `isActive(p)`: always false in Vivecraft.
    pub fn is_active(&self) -> bool {
        false
    }

    /// `reset(player)`.
    pub fn reset(&mut self, w: &mut impl HorseWorld) {
        if self.has_horse {
            w.set_horse_no_ai(false);
        }
    }

    /// `doProcess(player)`: `now_millis` is `System.currentTimeMillis()`.
    pub fn do_process(&mut self, w: &mut impl HorseWorld, settings: &VRSettings, now_millis: i64) {
        self.has_horse = true;
        w.set_horse_no_ai(true);
        let f = (w.horse_y_rot() + 360.0) % 360.0;
        let f1 = (w.horse_y_body_rot() + 360.0) % 360.0;
        let vec3 = w.controller_net_movement(1, 0.1) * 10.0;
        let vec31 = w.controller_net_movement(0, 0.1) * 10.0;
        let d0 = f64::from((-vec3.y).min(-vec31.y));

        if d0 > self.boost_trigger {
            self.boost(now_millis);
        }

        let quaternion = quaternion_pyr(0.0, -w.horse_y_body_rot(), 0.0);
        let vec32 = quaternion * Vec3::NEG_Z;
        let vec33 = quaternion * Vec3::X;
        let vec34 = quaternion * Vec3::NEG_X;
        let quaternion1 = quaternion_pyr(0.0, settings.world_rotation, 0.0);
        let vec35 = w.room_origin() + quaternion1 * w.controller_latest(1);
        let vec36 = w.room_origin() + quaternion1 * w.controller_latest(0);
        let d1 = f64::from((vec35 - self.info.left_rein_pos).dot(vec32) + (vec35 - self.info.left_rein_pos).dot(vec33));
        let d2 = f64::from((vec36 - self.info.right_rein_pos).dot(vec32) + (vec36 - self.info.right_rein_pos).dot(vec34));

        if self.speed_level < 0 {
            self.speed_level = 0;
        }

        if d1 > self.pull_trigger + 0.3 && d2 > self.pull_trigger + 0.3 && (d2 - d1).abs() < 0.1 {
            if self.speed_level <= 0 && now_millis > self.last_boost_millis + i64::from(self.cool_down_millis) {
                self.speed_level = -1;
            } else {
                self.do_break(now_millis);
            }
        } else {
            let mut d3 = 0.0;
            let mut d4 = 0.0;
            if d1 > self.pull_trigger {
                d3 = d1 - self.pull_trigger;
            }
            if d2 > self.pull_trigger {
                d4 = d2 - self.pull_trigger;
            }
            w.set_horse_y_rot((f64::from(f) + (d4 - d3) * self.turnspeed) as f32);
        }

        w.set_horse_y_body_rot(lerp_mod(f64::from(f1), f64::from(f), self.bodyturnspeed, 360.0) as f32);
        w.set_horse_y_head_rot(f);
        let vec37 = quaternion * Vec3::new(0.0, 0.0, (f64::from(self.speed_level) * self.base_speed) as f32);
        let y = w.horse_delta_movement().y;
        w.set_horse_delta_movement(Vec3::new(vec37.x, y, vec37.z));
    }

    /// `boost()`.
    fn boost(&mut self, now_millis: i64) -> bool {
        if self.speed_level >= self.max_speed_level {
            false
        } else if now_millis < self.last_boost_millis + i64::from(self.cool_down_millis) {
            false
        } else {
            self.speed_level += 1;
            self.last_boost_millis = now_millis;
            true
        }
    }

    /// `doBreak()`: Vivecraft prints "Breaking" to stdout; kept.
    fn do_break(&mut self, now_millis: i64) -> bool {
        if self.speed_level <= 0 {
            false
        } else if now_millis < self.last_boost_millis + i64::from(self.cool_down_millis) {
            false
        } else {
            println!("Breaking");
            self.speed_level -= 1;
            self.last_boost_millis = now_millis;
            true
        }
    }

    /// `getModelInfo()`.
    pub fn get_model_info(&mut self) -> &mut ModelInfo {
        &mut self.info
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lerp_mod_goes_the_short_way() {
        assert_eq!(lerp_mod(10.0, 20.0, 0.5, 360.0), 15.0);
        // 350 to 10 goes up through 360, not down through 180.
        assert_eq!(lerp_mod(350.0, 10.0, 0.5, 360.0), 360.0);
    }

    #[test]
    fn boosts_wait_for_the_cooldown() {
        let mut h = HorseTracker::default();
        assert!(h.boost(1000));
        assert!(!h.boost(1200));
        assert!(h.boost(1600));
        assert!(!h.do_break(1700));
        assert!(h.do_break(2200));
        assert_eq!(h.speed_level, 1);
    }
}
