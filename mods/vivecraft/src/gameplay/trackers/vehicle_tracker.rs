//! `VehicleTracker`: turning the world with the vehicle the player rides (Vehicle Rotation),
//! steering, and the mount/dismount bookkeeping.

use glam::Vec3;

use super::horse_tracker::HorseTracker;
use super::sneak_tracker::SneakTracker;
use super::teleport_tracker::{VRData, mc_normalize};
use crate::settings::VRSettings;
use crate::settings::vr_settings::FreeMove;

/// What kind of entity a vehicle is, as Vivecraft's `instanceof` checks see it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VehicleKind {
    /// An `AbstractHorse` (a `Mob` too).
    AbstractHorse,
    Boat,
    Minecart,
    /// Any other `Mob` (a pig, a strider...).
    Mob,
    Other,
}

/// The player's vehicle (`player.getVehicle()`), as the tracker reads it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Vehicle {
    pub kind: VehicleKind,
    /// `getYRot()`, degrees.
    pub y_rot: f32,
    /// `yBodyRot` (mobs only).
    pub y_body_rot: f32,
    /// `position()`.
    pub position: Vec3,
    /// `xOld`, `yOld`, `zOld`.
    pub old_position: Vec3,
    /// `getDeltaMovement()`.
    pub delta_movement: Vec3,
    /// `isOnGround()`.
    pub on_ground: bool,
    /// `Mob.canBeControlledByRider()`.
    pub can_be_controlled_by_rider: bool,
    /// `AbstractHorse.isSaddled()`.
    pub saddled: bool,
}

/// What `VehicleTracker` reads of the game and does to it.
pub trait VehicleWorld {
    /// `p != null`.
    fn has_player(&self) -> bool;
    /// `mc.gameMode != null`.
    fn has_game_mode(&self) -> bool;
    fn is_alive(&self) -> bool;
    /// `mc.isPaused()`.
    fn is_paused(&self) -> bool;
    /// `player.getVehicle()`; `Some` is `isPassenger()`.
    fn vehicle(&self) -> Option<Vehicle>;
    /// `player.zza` (forward input).
    fn zza(&self) -> f32;
    /// `player.xxa` (strafe input).
    fn xxa(&self) -> f32;
    /// `player.getMainHandItem().getItem() instanceof FoodOnAStickItem`.
    fn main_hand_food_on_a_stick(&self) -> bool;
    /// `mc.swingTracker.disableSwing = ticks`.
    fn set_swing_disable(&mut self, ticks: i32);
    /// `mc.vr.seatedRot = degrees`.
    fn set_seated_rot(&mut self, degrees: f32);
}

/// `VRPlayer.rotDiff_Degrees(start, end)`: `end - start`, wrapped to -180..180.
pub fn rot_diff_degrees(start: f32, end: f32) -> f32 {
    let d0 = f64::from(end).to_radians();
    let d1 = f64::from(start).to_radians();
    (d0 - d1).sin().atan2((d0 - d1).cos()).to_degrees() as f32
}

/// `VRDevicePose.getYaw()`: degrees, Minecraft's way (0 is +z).
fn pose_yaw(direction: Vec3) -> f32 {
    (-direction.x).atan2(direction.z).to_degrees()
}

/// `VehicleTracker`.
#[derive(Clone, Debug, Default)]
pub struct VehicleTracker {
    /// `PreMount_World_Rotation`: set, never read in Vivecraft.
    pub pre_mount_world_rotation: f32,
    pub premount_pos_room: Vec3,
    pub vehicle_initial_rotation: f32,
    pub rotation_cooldown: i32,
    rotation_target: f64,
    minecart_stupidity_counter: i32,
    pub dismount_cooldown: i32,
}

impl VehicleTracker {
    /// `isActive(p)`.
    pub fn is_active(&self, w: &impl VehicleWorld) -> bool {
        if !w.has_player() {
            false
        } else if !w.has_game_mode() {
            false
        } else {
            w.is_alive()
        }
    }

    /// `reset(player)`.
    pub fn reset(&mut self) {
        self.minecart_stupidity_counter = 2;
    }

    /// `getVehicleFloor(vehicle, original)`.
    pub fn get_vehicle_floor(&self, _vehicle: &Vehicle, original: f64) -> f64 {
        original
    }

    /// `getSteeringDirection(player)`: `world_pre` is `vrPlayer.vrdata_world_pre`.
    pub fn get_steering_direction(w: &impl VehicleWorld, settings: &VRSettings, world_pre: &VRData) -> Option<Vec3> {
        let vec3 = None;
        let entity = w.vehicle();
        let kind = entity.map(|e| e.kind);
        if kind != Some(VehicleKind::AbstractHorse) && kind != Some(VehicleKind::Boat) {
            if let Some(entity) = entity
                && entity.kind == VehicleKind::Mob
                && entity.can_be_controlled_by_rider
            {
                let i = if w.main_hand_food_on_a_stick() { 0 } else { 1 };
                let pose = world_pre.get_controller(i);
                return Some(mc_normalize(pose.position() + pose.direction() * 0.3 - entity.position));
            }
        } else if w.zza() > 0.0 {
            if settings.vr_free_move_mode == FreeMove::Hmd {
                return Some(world_pre.hmd.direction());
            }
            return Some(world_pre.get_controller(0).direction());
        }
        vec3
    }

    /// `doProcess(player)`: turns `settings.world_rotation` with the vehicle.
    pub fn do_process(&mut self, w: &mut impl VehicleWorld, settings: &mut VRSettings, horse: &HorseTracker) {
        if w.is_paused() {
            return;
        }
        if self.dismount_cooldown > 0 {
            self.dismount_cooldown -= 1;
        }
        if self.rotation_cooldown > 0 {
            self.rotation_cooldown -= 1;
        }

        let vehicle = w.vehicle();
        if let Some(entity) = vehicle
            && settings.vehicle_rotation
            && self.rotation_cooldown == 0
        {
            self.rotation_target = f64::from(entity.y_rot);
            if entity.kind == VehicleKind::AbstractHorse && !horse.is_active() {
                if entity.can_be_controlled_by_rider && entity.saddled {
                    return;
                }
                self.rotation_target = f64::from(entity.y_body_rot);
            } else if matches!(entity.kind, VehicleKind::Mob | VehicleKind::AbstractHorse) {
                if entity.can_be_controlled_by_rider {
                    return;
                }
                self.rotation_target = f64::from(entity.y_body_rot);
            }

            let flag = true;
            let mut smoothed = 10.0f32;

            if entity.kind == VehicleKind::Minecart {
                if self.should_minecart_turn_view(&entity) {
                    if self.minecart_stupidity_counter > 0 {
                        self.minecart_stupidity_counter -= 1;
                    }
                } else {
                    self.minecart_stupidity_counter = 3;
                }
                self.rotation_target = f64::from(self.get_minecart_render_yaw(&entity));
                if self.minecart_stupidity_counter > 0 {
                    self.vehicle_initial_rotation = self.rotation_target as f32;
                }
                let d0 = self.mine_cart_speed(&entity);
                smoothed = 200.0 * (d0 * d0) as f32;
                if smoothed < 10.0 {
                    smoothed = 10.0;
                }
            }

            let mut f1 = rot_diff_degrees(self.rotation_target as f32, self.vehicle_initial_rotation);
            if flag {
                if f1 > smoothed {
                    f1 = smoothed;
                }
                if f1 < -smoothed {
                    f1 = -smoothed;
                }
            }

            settings.world_rotation += f1;
            settings.world_rotation %= 360.0;
            w.set_seated_rot(settings.world_rotation);
            self.vehicle_initial_rotation -= f1;
            self.vehicle_initial_rotation %= 360.0;
        } else {
            self.minecart_stupidity_counter = 3;
            if let Some(entity) = vehicle {
                self.vehicle_initial_rotation = entity.y_rot;
            }
        }
    }

    /// `onStartRiding(vehicle, player)`: `room_pre` and `world_pre` are
    /// `vrPlayer.vrdata_room_pre` and `vrdata_world_pre`.
    pub fn on_start_riding(
        &mut self,
        w: &mut impl VehicleWorld,
        settings: &mut VRSettings,
        vehicle: &Vehicle,
        room_pre: &VRData,
        world_pre: &VRData,
    ) {
        self.pre_mount_world_rotation = world_pre.rotation_radians;
        let vec3 = room_pre.get_head_pivot();
        self.premount_pos_room = Vec3::new(vec3.x, 0.0, vec3.z);
        self.dismount_cooldown = 5;

        if settings.vehicle_rotation {
            let f = pose_yaw(world_pre.hmd.direction());
            let f1 = vehicle.y_rot % 360.0;
            self.vehicle_initial_rotation = settings.world_rotation;
            self.rotation_cooldown = 2;
            if vehicle.kind == VehicleKind::Minecart {
                return;
            }
            let f2 = rot_diff_degrees(f1, f);
            settings.world_rotation = (f64::from(world_pre.rotation_radians).to_degrees() + f64::from(f2)) as f32;
            settings.world_rotation %= 360.0;
            w.set_seated_rot(settings.world_rotation);
        }
    }

    /// `onStopRiding(player)`.
    pub fn on_stop_riding(&mut self, w: &mut impl VehicleWorld, sneak: &mut SneakTracker) {
        w.set_swing_disable(10);
        sneak.sneak_counter = 0;
        // `if (vehicleRotation) {}`: empty in Vivecraft.
    }

    /// `getMinecartRenderYaw(entity)`.
    fn get_minecart_render_yaw(&self, entity: &Vehicle) -> f32 {
        let vec3 = entity.position - entity.old_position;
        let f = (-vec3.x).atan2(vec3.z).to_degrees();
        if self.should_minecart_turn_view(entity) { -180.0 + f } else { self.vehicle_initial_rotation }
    }

    /// `mineCartSpeed(entity)`.
    fn mine_cart_speed(&self, entity: &Vehicle) -> f64 {
        f64::from(Vec3::new(entity.delta_movement.x, 0.0, entity.delta_movement.z).length())
    }

    /// `shouldMinecartTurnView(entity)`.
    fn should_minecart_turn_view(&self, entity: &Vehicle) -> bool {
        f64::from((entity.position - entity.old_position).length()) > 0.001
    }

    /// `canRoomscaleDismount(player)`.
    pub fn can_roomscale_dismount(&self, w: &impl VehicleWorld) -> bool {
        w.zza() == 0.0
            && w.xxa() == 0.0
            && w.vehicle().is_some_and(|v| v.on_ground)
            && self.dismount_cooldown == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rot_diff_wraps() {
        assert!((rot_diff_degrees(350.0, 10.0) - 20.0).abs() < 1e-4);
        assert!((rot_diff_degrees(10.0, 350.0) + 20.0).abs() < 1e-4);
    }

    #[test]
    fn minecart_yaw_follows_its_travel() {
        let t = VehicleTracker::default();
        let cart = Vehicle {
            kind: VehicleKind::Minecart,
            y_rot: 0.0,
            y_body_rot: 0.0,
            position: Vec3::new(0.0, 0.0, 1.0),
            old_position: Vec3::ZERO,
            delta_movement: Vec3::new(0.3, 0.0, 0.4),
            on_ground: true,
            can_be_controlled_by_rider: false,
            saddled: false,
        };
        // Travelling +z is yaw 0: the view turns to -180.
        assert_eq!(t.get_minecart_render_yaw(&cart), -180.0);
        assert!((t.mine_cart_speed(&cart) - 0.5).abs() < 1e-6);
    }
}
