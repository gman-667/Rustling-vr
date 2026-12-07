//! `JumpTracker`: jumping in the room jumps; with Jump Boots (on a server that allows them),
//! holding the jump button and swinging both arms down flings the player.

use glam::Vec3;

use super::climb_tracker::{ClimbTracker, ItemInfo};
use super::sneak_tracker::get_player_height;
use super::teleport_tracker::{VRData, y_rot};
use crate::settings::VRSettings;

/// What `JumpTracker` reads of the game and does to it.
pub trait JumpWorld {
    /// `vrPlayer.getFreeMove()`.
    fn free_move(&self) -> bool;
    /// `p != null && p.isAlive()`.
    fn player_alive(&self) -> bool;
    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    fn is_in_water(&self) -> bool;
    fn is_in_lava(&self) -> bool;
    fn on_ground(&self) -> bool;
    fn set_on_ground(&mut self, on_ground: bool);
    fn is_shift_key_down(&self) -> bool;
    fn is_passenger(&self) -> bool;
    /// `NetworkHelper.serverAllowsClimbey`.
    fn server_allows_climbey(&self) -> bool;
    /// `player.isClimbeyJumpEquipped()`: Jump Boots (`JumpTracker::is_boots`) worn.
    fn climbey_jump_equipped(&self) -> bool;
    /// `mc.vr.getInputAction(keyClimbeyJump).setEnabled(enabled)`.
    fn set_climbey_jump_enabled(&mut self, enabled: bool);
    /// `keyClimbeyJump.isDown()`.
    fn climbey_jump_down(&self) -> bool;
    /// `mc.vr.triggerHapticPulse(controller, micros)`.
    fn trigger_haptic_pulse(&mut self, controller: usize, micros: i32);
    /// `mc.vr.controllerHistory[c].netMovement(seconds)`, in the room.
    fn controller_net_movement(&self, c: usize, seconds: f64) -> Vec3;
    /// `mc.vr.controllerHistory[c].averageSpeed(seconds)`.
    fn controller_average_speed(&self, c: usize, seconds: f64) -> f64;
    /// `mc.vr.hmdPivotHistory.netMovement(seconds)`.
    fn hmd_pivot_net_movement(&self, seconds: f64) -> Vec3;
    /// `mc.vr.hmdPivotHistory.latest()`.
    fn hmd_pivot_latest(&self) -> Vec3;
    /// `player.getEffect(MobEffects.JUMP).getAmplifier()`, `None` without the effect.
    fn jump_effect_amplifier(&self) -> Option<i32>;
    fn position(&self) -> Vec3;
    fn set_pos(&mut self, pos: Vec3);
    /// `player.xOld`, `yOld`, `zOld` = pos.
    fn set_old_pos(&mut self, pos: Vec3);
    fn delta_movement(&self) -> Vec3;
    fn set_delta_movement(&mut self, v: Vec3);
    fn cause_food_exhaustion(&mut self, amount: f32);
    /// `player.jumpFromGround()`.
    fn jump_from_ground(&mut self);
    /// `vrPlayer.snapRoomOriginToPlayerEntity(player, reset, instant)`.
    fn snap_room_origin_to_player_entity(&mut self, reset: bool, instant: bool);
    /// `vrPlayer.setRoomOrigin(x, y, z, reset)`.
    fn set_room_origin(&mut self, origin: Vec3, reset: bool);
}

/// `JumpTracker`.
#[derive(Clone, Debug, Default)]
pub struct JumpTracker {
    pub latch_start: [Vec3; 2],
    pub latch_start_origin: [Vec3; 2],
    pub latch_start_player: [Vec3; 2],
    c0_latched: bool,
    c1_latched: bool,
}

impl JumpTracker {
    /// `isClimbeyJump()`.
    pub fn is_climbey_jump(&self, w: &impl JumpWorld, settings: &VRSettings) -> bool {
        if !self.is_active(w, settings) { false } else { self.is_climbey_jump_equipped(w) }
    }

    /// `isClimbeyJumpEquipped()`.
    pub fn is_climbey_jump_equipped(&self, w: &impl JumpWorld) -> bool {
        w.server_allows_climbey() && w.climbey_jump_equipped()
    }

    /// `isActive(p)`.
    pub fn is_active(&self, w: &impl JumpWorld, settings: &VRSettings) -> bool {
        if settings.seated {
            false
        } else if !w.free_move() && !settings.simulate_falling {
            false
        } else if !settings.realistic_jump_enabled {
            false
        } else if w.player_alive() {
            if !w.has_game_mode() {
                false
            } else if !w.is_in_water() && !w.is_in_lava() && w.on_ground() {
                !w.is_shift_key_down() && !w.is_passenger()
            } else {
                false
            }
        } else {
            false
        }
    }

    /// `isjumping()`.
    pub fn isjumping(&self) -> bool {
        self.c1_latched || self.c0_latched
    }

    /// `idleTick(player)`: `climbey_climb_grabbing` is
    /// `climbTracker.isClimbeyClimbEquipped() && climbTracker.isGrabbingLadder()`.
    pub fn idle_tick(&mut self, w: &mut impl JumpWorld, settings: &VRSettings, climbey_climb_grabbing: bool) {
        let enabled = self.is_climbey_jump_equipped(w) && (self.is_active(w, settings) || climbey_climb_grabbing);
        w.set_climbey_jump_enabled(enabled);
    }

    /// `reset(player)`.
    pub fn reset(&mut self) {
        self.c1_latched = false;
        self.c0_latched = false;
    }

    /// `doProcess(player)`: `room_pre` and `world_pre` are `vrPlayer.vrdata_room_pre` and
    /// `vrdata_world_pre`; `climb` is `mc.climbTracker`.
    pub fn do_process(
        &mut self,
        w: &mut impl JumpWorld,
        settings: &VRSettings,
        room_pre: &VRData,
        world_pre: &VRData,
        climb: &mut ClimbTracker,
    ) {
        if self.is_climbey_jump_equipped(w) {
            let mut aboolean = [false; 2];
            for b in &mut aboolean {
                *b = w.climbey_jump_down();
            }
            let mut flag = false;

            if !aboolean[0] && self.c0_latched {
                w.trigger_haptic_pulse(0, 200);
                flag = true;
            }

            let vec3 = room_pre.get_controller(0).position();
            let vec31 = room_pre.get_controller(1).position();
            let vec32 = (vec3 + vec31) * 0.5;

            if aboolean[0] && !self.c0_latched {
                self.latch_start[0] = vec32;
                self.latch_start_origin[0] = world_pre.origin;
                self.latch_start_player[0] = w.position();
                w.trigger_haptic_pulse(0, 1000);
            }

            if !aboolean[1] && self.c1_latched {
                w.trigger_haptic_pulse(1, 200);
                flag = true;
            }

            if aboolean[1] && !self.c1_latched {
                self.latch_start[1] = vec32;
                self.latch_start_origin[1] = world_pre.origin;
                self.latch_start_player[1] = w.position();
                w.trigger_haptic_pulse(1, 1000);
            }

            self.c0_latched = aboolean[0];
            self.c1_latched = aboolean[1];
            let j = 0;
            let mut vec33 = vec32 - self.latch_start[j];
            vec33 = y_rot(vec33, world_pre.rotation_radians);

            if !flag && self.isjumping() {
                w.trigger_haptic_pulse(0, 200);
                w.trigger_haptic_pulse(1, 200);
            }

            if flag {
                climb.force_activate = true;
                let mut vec34 = w.controller_net_movement(0, 0.3) + w.controller_net_movement(1, 0.3);
                let d0 = (w.controller_average_speed(0, 0.3) + w.controller_average_speed(1, 0.3)) / 2.0;
                vec34 *= (f64::from(0.33f32) * d0) as f32;
                let f = 0.66f32;
                if vec34.length() > f {
                    vec34 *= f / vec34.length();
                }
                if let Some(amplifier) = w.jump_effect_amplifier() {
                    vec34 *= (f64::from(amplifier) + 1.5) as f32;
                }
                vec34 = y_rot(vec34, world_pre.rotation_radians);
                let mut vec35 = w.position() - vec33;

                if vec33.y < 0.0 && vec34.y < 0.0 {
                    let mut d2 = -vec34.x;
                    let d1 = w.delta_movement().x + d2 * 1.25;
                    d2 = -vec34.y;
                    let d3 = -vec34.z;
                    let z = w.delta_movement().z + d3 * 1.25;
                    w.set_delta_movement(Vec3::new(d1, d2, z));
                    w.set_old_pos(vec35);
                    vec35 += w.delta_movement();
                    w.set_pos(vec35);
                    w.snap_room_origin_to_player_entity(false, true);
                    w.cause_food_exhaustion(0.3);
                    w.set_on_ground(false);
                } else {
                    w.snap_room_origin_to_player_entity(false, true);
                }
            } else if self.isjumping() {
                let vec36 = self.latch_start_origin[0] - self.latch_start_player[0] + w.position() - vec33;
                w.set_room_origin(vec36, false);
            }
        } else if f64::from(w.hmd_pivot_net_movement(0.25).y) > 0.1
            && f64::from(w.hmd_pivot_latest().y) - f64::from(get_player_height(settings))
                > f64::from(settings.jump_threshold)
        {
            w.jump_from_ground();
        }
    }

    /// `isBoots(item)`: unbreakable leather boots named Jump Boots.
    pub fn is_boots(i: &ItemInfo) -> bool {
        if i.empty {
            false
        } else if !i.has_custom_hover_name {
            false
        } else if i.item_id != "minecraft:leather_boots" {
            false
        } else if !i.unbreakable {
            false
        } else {
            i.hover_name_key == Some("vivecraft.item.jumpboots") || i.hover_name == "Jump Boots"
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boots_by_key_or_name() {
        let item = ItemInfo {
            has_custom_hover_name: true,
            item_id: "minecraft:leather_boots",
            unbreakable: true,
            hover_name_key: Some("vivecraft.item.jumpboots"),
            hover_name: "Stiefel",
            ..ItemInfo::default()
        };
        assert!(JumpTracker::is_boots(&item));
        let shears = ItemInfo { item_id: "minecraft:shears", ..item };
        assert!(!JumpTracker::is_boots(&shears));
    }
}
