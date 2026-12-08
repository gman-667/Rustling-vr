//! Starling VR: Vivecraft's trackers (`VRPlayer.doLiving` / `LocalPlayer.aiStep`), once a client
//! tick for the local player, before it moves. Each group lives in its own file.
#![cfg(all(target_os = "android", feature = "xr"))]
use super::*;

impl Game<'_> {
    /// Every tracker, in Vivecraft's order (`VRPlayer.trackers`).
    pub(in crate::game) fn vivecraft_trackers_tick(&mut self) {
        self.vivecraft_body_tick();
        self.vivecraft_teleport_tick();
        self.vivecraft_hands_tick();
    }
}
