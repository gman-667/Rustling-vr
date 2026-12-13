//! Starling VR: Vivecraft's trackers (`VRPlayer.doLiving` / `LocalPlayer.aiStep`), once a client
//! tick for the local player, before it moves. Each group lives in its own file.
use super::*;

/// `MCVR.triggerHapticPulse(controller, strength)`: `micros` of vibration on Vivecraft's
/// controller `controller` (0 the main hand, `RIGHT`; 1 the other, `LEFT`). As Vivecraft's
/// legacy pulse: `triggerHapticPulse(controller, strength / 1000000f, 160, 1)`, nothing under
/// 1 µs, none while seated, and the hands swapped with `reverseHands`.
pub(in crate::game) fn vivecraft_haptic_pulse(controller: usize, micros: i32) {
    if micros < 1 || controller > 1 {
        return;
    }
    let settings = mod_vivecraft::settings::shared();
    if settings.seated {
        return;
    }
    let right = (controller == 0) != settings.reverse_hands;
    drop(settings);
    // horizon_xr's hands: 0 left, 1 right.
    horizon_xr::haptic_pulse(usize::from(right), micros as f32 / 1_000_000.0, 160.0, 1.0, 0.0);
}

impl Game<'_> {
    /// Every tracker, in Vivecraft's order (`VRPlayer.trackers`).
    pub(in crate::game) fn vivecraft_trackers_tick(&mut self) {
        self.vivecraft_body_tick();
        self.vivecraft_teleport_tick();
        // VRPlayer.teleported: no swing for a few ticks after a teleport.
        let ticks = super::fnr_vivecraft_teleport::vivecraft_take_swing_disable();
        if ticks > 0 {
            super::fnr_vivecraft_hands::vivecraft_disable_swing(ticks);
        }
        self.vivecraft_hands_tick();
        // `LocalPlayer.moveRelative`/`move`'s VR walk, just before the player moves.
        self.vivecraft_movement_tick();
        // Starling VR (temporary): body.rs's `GroundTrace`.
        super::fnr_vivecraft_body::vivecraft_ground_trace(
            "trackers end",
            self.player.as_ref().map(|p| p.ground.on_ground),
        );
    }
}
