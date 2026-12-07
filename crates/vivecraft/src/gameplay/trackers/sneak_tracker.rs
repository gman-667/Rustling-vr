//! `SneakTracker`: ducking in the room sneaks.

use crate::settings::VRSettings;

/// `AutoCalibration.getPlayerHeight()`: 1.52 m, or the manual calibration (standing only).
/// Ported here for the trackers that read it.
pub fn get_player_height(settings: &VRSettings) -> f32 {
    let mut f = 1.52f32;
    if settings.seated {
        f
    } else {
        if settings.manual_calibration != -1.0 {
            f = settings.manual_calibration;
        }
        f
    }
}

/// What `SneakTracker` reads of the game.
pub trait SneakWorld {
    /// `vrPlayer.getFreeMove()`.
    fn free_move(&self) -> bool;
    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    /// `p != null && p.isAlive()`.
    fn player_alive(&self) -> bool;
    fn on_ground(&self) -> bool;
    fn is_passenger(&self) -> bool;
    /// `mc.isPaused()`.
    fn is_paused(&self) -> bool;
    /// `mc.vr.hmdPivotHistory.latest()`'s y, in the room.
    fn hmd_pivot_latest_y(&self) -> f64;
}

/// `SneakTracker`.
#[derive(Clone, Debug, Default)]
pub struct SneakTracker {
    pub sneak_override: bool,
    pub sneak_counter: i32,
}

impl SneakTracker {
    /// `isActive(p)`.
    pub fn is_active(&self, w: &impl SneakWorld, settings: &VRSettings) -> bool {
        if settings.seated {
            false
        } else if !w.free_move() && !settings.simulate_falling {
            false
        } else if !settings.realistic_sneak_enabled {
            false
        } else if !w.has_game_mode() {
            false
        } else if w.player_alive() && w.on_ground() {
            !w.is_passenger()
        } else {
            false
        }
    }

    /// `reset(player)`.
    pub fn reset(&mut self) {
        self.sneak_override = false;
    }

    /// `doProcess(player)`.
    pub fn do_process(&mut self, w: &impl SneakWorld, settings: &VRSettings) {
        if !w.is_paused() && self.sneak_counter > 0 {
            self.sneak_counter -= 1;
        }
        self.sneak_override = f64::from(get_player_height(settings)) - w.hmd_pivot_latest_y()
            > f64::from(settings.sneak_threshold);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn player_height() {
        let mut s = VRSettings::default();
        assert_eq!(get_player_height(&s), 1.52);
        s.manual_calibration = 1.8;
        assert_eq!(get_player_height(&s), 1.8);
        s.seated = true;
        assert_eq!(get_player_height(&s), 1.52);
    }
}
