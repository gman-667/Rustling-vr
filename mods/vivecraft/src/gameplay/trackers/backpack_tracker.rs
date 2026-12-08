//! `BackpackTracker`: reaching over the shoulder, hand pointing down, behind the head: the
//! main hand toggles between hotbar slot 0 and the slot it was on, the offhand swaps the
//! held items between hands.

use glam::Vec3;

use crate::gameplay::trackers::interact_tracker::VRData;
use crate::settings::VRSettings;

/// What `BackpackTracker` reads of the player and does.
pub trait BackpackGame {
    /// `mc.player != null`.
    fn has_player(&self) -> bool;
    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    /// `isAlive()`.
    fn is_alive(&self) -> bool;
    /// `isSleeping()`.
    fn is_sleeping(&self) -> bool;
    /// `climbTracker.isGrabbingLadder()`: either hand.
    fn is_grabbing_ladder(&self) -> bool;
    /// `climbTracker.isClaws(player.getMainHandItem())`.
    fn main_hand_is_claws(&self) -> bool;
    /// `climbTracker.isClaws(player.getOffhandItem())`.
    fn offhand_is_claws(&self) -> bool;
    /// `player.getInventory().selected`.
    fn selected_slot(&self) -> i32;
    /// `player.getInventory().selected = slot`.
    fn set_selected_slot(&mut self, slot: i32);
    /// Sends `ServerboundPlayerActionPacket(SWAP_ITEM_WITH_OFFHAND, BlockPos.ZERO, DOWN)`.
    fn swap_item_with_offhand(&mut self);
    /// `mc.vr.triggerHapticPulse(controller, duration)`, in microseconds.
    fn trigger_haptic_pulse(&mut self, controller: usize, duration: i32);
}

/// `BackpackTracker`'s fields.
#[derive(Clone, Debug)]
pub struct BackpackTracker {
    pub was_in: [bool; 2],
    pub previous_slot: i32,
    down: Vec3,
}

impl Default for BackpackTracker {
    fn default() -> Self {
        Self {
            was_in: [false; 2],
            previous_slot: 0,
            down: Vec3::new(0.0, -1.0, 0.0),
        }
    }
}

/// Where a hand is against the backpack: `(in, out)`, `doProcess`'s `flag5` and
/// `flag3 || flag4`.
fn backpack_zone(head_rear: Vec3, hmd_dir: Vec3, controller: Vec3, hand_dir: Vec3, down: Vec3) -> (bool, bool) {
    let vec34 = head_rear - controller;
    let d0 = f64::from(hand_dir.dot(down));
    let d1 = f64::from(vec34.dot(hmd_dir));
    let flag = (head_rear.y - controller.y).abs() < 0.25;
    let flag1 = d1 > 0.0 && vec34.length() > 0.05;
    let flag2 = d0 > 0.6;
    let flag3 = d1 < 0.0 && vec34.length() > 0.25;
    let flag4 = d0 < 0.0;
    (flag && flag1 && flag2, flag3 || flag4)
}

impl BackpackTracker {
    /// `isActive`: `bow_drawing` is `bowTracker.isDrawing`.
    pub fn is_active<G: BackpackGame>(&self, game: &G, settings: &VRSettings, bow_drawing: bool) -> bool {
        if settings.seated {
            false
        } else if !settings.backpack_switching {
            false
        } else if !game.has_player() {
            false
        } else if !game.has_game_mode() {
            false
        } else if !game.is_alive() {
            false
        } else if game.is_sleeping() {
            false
        } else {
            !bow_drawing
        }
    }

    /// `doProcess`: `room_pre` is `vrPlayer.vrdata_room_pre`.
    pub fn do_process<G: BackpackGame>(&mut self, game: &mut G, settings: &VRSettings, room_pre: &VRData) {
        let vec3 = room_pre.get_head_rear();
        for i in 0..2 {
            let vec31 = room_pre.get_controller(i).position();
            let vec32 = room_pre.get_hand(i).direction();
            let vec33 = room_pre.hmd.direction();
            let (flag5, out) = backpack_zone(vec3, vec33, vec31, vec32, self.down);
            if flag5 {
                if !self.was_in[i] {
                    if i == 0 {
                        if !game.is_grabbing_ladder() || !game.main_hand_is_claws() {
                            if game.selected_slot() != 0 {
                                self.previous_slot = game.selected_slot();
                                game.set_selected_slot(0);
                            } else {
                                game.set_selected_slot(self.previous_slot);
                                self.previous_slot = 0;
                            }
                        }
                    } else if !game.is_grabbing_ladder() || !game.offhand_is_claws() {
                        if settings.physical_gui_enabled {
                            // `physicalGuiManager.toggleInventoryBag()`, commented out in
                            // Vivecraft 1.18: nothing.
                        } else {
                            game.swap_item_with_offhand();
                        }
                    }
                    game.trigger_haptic_pulse(i, 1500);
                    self.was_in[i] = true;
                }
            } else if out {
                self.was_in[i] = false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hand_behind_the_head_pointing_down_is_in() {
        let down = Vec3::NEG_Y;
        let rear = Vec3::new(0.0, 1.4, 0.2);
        // Head looking -z; hand just behind the rear point (further +z), pointing down.
        let (inside, _) = backpack_zone(rear, Vec3::NEG_Z, Vec3::new(0.0, 1.4, 0.4), down, down);
        assert!(inside);
        // In front of the face, pointing forward: out.
        let (inside, out) =
            backpack_zone(rear, Vec3::NEG_Z, Vec3::new(0.0, 1.4, -0.4), Vec3::NEG_Z, down);
        assert!(!inside && out);
    }
}
